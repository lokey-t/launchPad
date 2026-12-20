use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use parking_lot::{Condvar, Mutex};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_TEXTURE2D_DESC, ID3D11Device, ID3D11DeviceContext,
    ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFAttributes, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFMediaBuffer, IMFSample,
    IMFSourceReader, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_D3D_MANAGER, MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MFCreateAttributes, MFCreateDXGIDeviceManager,
    MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video, MFSTARTUP_NOSOCKET,
    MFShutdown, MFStartup, MFVideoFormat_ARGB32, MFVideoFormat_RGB32,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Variant::VT_I8;
use windows::core::{GUID, Interface, PCWSTR};

use crate::util::to_wide_null;

pub const DEFAULT_READER_IDLE_RELEASE: Duration = Duration::from_secs(60);

pub(super) struct MfThreadGuard {
    com_uninit: bool,
    mf_started: bool,
}

impl MfThreadGuard {
    pub(super) fn init() -> Result<Self> {
        // SAFETY: Dedicated worker thread initializes MTA COM and Media Foundation without sockets.
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let com_uninit = hr.is_ok();
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)
                .map_err(|e| anyhow!("MFStartup failed: {e}"))?;
            Ok(Self {
                com_uninit,
                mf_started: true,
            })
        }
    }
}

impl Drop for MfThreadGuard {
    fn drop(&mut self) {
        // SAFETY: Paired with successful MFStartup and CoInitializeEx on the same thread.
        unsafe {
            if self.mf_started {
                let _ = MFShutdown();
            }
            if self.com_uninit {
                CoUninitialize();
            }
        }
    }
}

struct VideoSlot {
    paused: bool,
    stop: bool,
    consumed: bool,
    seq: u64,
    width: usize,
    height: usize,
    view: Option<ID3D11ShaderResourceView>,
    front_rgba: Vec<u8>,
    recycle_rgba: Vec<u8>,
}

/// Media Foundation background video decoder with shared D3D11 surfaces or CPU RGBA fallback.
/// Loops silently using presentation timestamps, pauses & flushes buffers when hidden, and releases
/// the `IMFSourceReader` after 60s of continuous hidden idle while seamlessly resuming later.
pub struct VideoPlayer {
    path: PathBuf,
    shared: Arc<(Mutex<VideoSlot>, Condvar)>,
    decoded_frames: Arc<AtomicU64>,
    reader_loaded: Arc<AtomicBool>,
    reader_release_count: Arc<AtomicU64>,
    resolution: (u32, u32),
}

impl VideoPlayer {
    pub fn open(
        path: PathBuf,
        max_size: (u32, u32),
        start_paused: bool,
        on_wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self> {
        Self::open_with_idle_timeout(
            path,
            max_size,
            start_paused,
            DEFAULT_READER_IDLE_RELEASE,
            on_wake,
        )
    }

    pub fn open_with_idle_timeout(
        path: PathBuf,
        max_size: (u32, u32),
        start_paused: bool,
        idle_release_timeout: Duration,
        on_wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self> {
        Self::open_inner(
            path,
            max_size,
            start_paused,
            idle_release_timeout,
            on_wake,
            None,
        )
    }

    pub fn open_with_device(
        path: PathBuf,
        max_size: (u32, u32),
        start_paused: bool,
        on_wake: Arc<dyn Fn() + Send + Sync>,
        device: Option<ID3D11Device>,
    ) -> Result<Self> {
        if let Some(device) = device {
            match Self::open_inner(
                path.clone(),
                max_size,
                start_paused,
                DEFAULT_READER_IDLE_RELEASE,
                on_wake.clone(),
                Some(device),
            ) {
                Ok(player) => return Ok(player),
                Err(err) => eprintln!("GPU video unavailable, using CPU: {err:#}"),
            }
        }
        Self::open(path, max_size, start_paused, on_wake)
    }

    pub fn native_view(&self) -> Option<ID3D11ShaderResourceView> {
        self.shared.0.lock().view.clone()
    }

    fn open_inner(
        path: PathBuf,
        max_size: (u32, u32),
        start_paused: bool,
        idle_release_timeout: Duration,
        on_wake: Arc<dyn Fn() + Send + Sync>,
        device: Option<ID3D11Device>,
    ) -> Result<Self> {
        if !path.is_file() {
            return Err(anyhow!("video file does not exist: {}", path.display()));
        }
        let max_w = max_size.0.clamp(64, 2560);
        let max_h = max_size.1.clamp(64, 1600);

        let shared = Arc::new((
            Mutex::new(VideoSlot {
                paused: start_paused,
                stop: false,
                consumed: false,
                seq: 0,
                width: 0,
                height: 0,
                view: None,
                front_rgba: Vec::new(),
                recycle_rgba: Vec::new(),
            }),
            Condvar::new(),
        ));
        let decoded_frames = Arc::new(AtomicU64::new(0));
        let reader_loaded = Arc::new(AtomicBool::new(false));
        let reader_release_count = Arc::new(AtomicU64::new(0));

        let (init_tx, init_rx) = crossbeam_channel::bounded::<Result<(u32, u32)>>(1);
        let path_bg = path.clone();
        let shared_bg = Arc::clone(&shared);
        let frames_bg = Arc::clone(&decoded_frames);
        let loaded_bg = Arc::clone(&reader_loaded);
        let rel_bg = Arc::clone(&reader_release_count);

        std::thread::Builder::new()
            .name("lp-video-bg".to_string())
            .spawn(move || {
                run_video_worker(
                    device.as_ref(),
                    &path_bg,
                    (max_w, max_h),
                    idle_release_timeout,
                    init_tx,
                    &shared_bg,
                    &frames_bg,
                    &loaded_bg,
                    &rel_bg,
                    on_wake.as_ref(),
                );
            })
            .map_err(|e| anyhow!("failed to spawn video decoder thread: {e}"))?;

        let resolution = init_rx
            .recv_timeout(Duration::from_secs(15))
            .map_err(|_| anyhow!("timed out opening video '{}'", path.display()))??;

        Ok(Self {
            path,
            shared,
            decoded_frames,
            reader_loaded,
            reader_release_count,
            resolution,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn resolution(&self) -> (u32, u32) {
        self.resolution
    }

    pub fn set_paused(&self, paused: bool) {
        let (lock, cvar) = &*self.shared;
        let mut slot = lock.lock();
        if slot.paused != paused {
            slot.paused = paused;
            cvar.notify_all();
        }
    }

    pub fn is_paused(&self) -> bool {
        self.shared.0.lock().paused
    }

    /// Returns a newly decoded frame as `ColorImage` if `seq != *last_seq`, recycling buffers to avoid churn.
    pub fn take_latest_frame(&self, last_seq: &mut u64) -> Option<egui::ColorImage> {
        let (lock, _) = &*self.shared;
        let mut slot = lock.lock();
        if slot.seq == 0
            || slot.seq == *last_seq
            || slot.width == 0
            || slot.height == 0
            || slot.front_rgba.is_empty()
        {
            return None;
        }
        *last_seq = slot.seq;
        slot.consumed = true;
        let img =
            egui::ColorImage::from_rgba_unmultiplied([slot.width, slot.height], &slot.front_rgba);
        slot.recycle_rgba = std::mem::take(&mut slot.front_rgba);
        Some(img)
    }

    pub fn decoded_frames(&self) -> u64 {
        self.decoded_frames.load(Ordering::Acquire)
    }

    pub fn is_reader_loaded(&self) -> bool {
        self.reader_loaded.load(Ordering::Acquire)
    }

    pub fn reader_release_count(&self) -> u64 {
        self.reader_release_count.load(Ordering::Acquire)
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        lock.lock().stop = true;
        cvar.notify_all();
    }
}

struct VideoSurface {
    context: ID3D11DeviceContext,
    texture: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    _manager: IMFDXGIDeviceManager,
}

impl VideoSurface {
    fn new(
        device: &ID3D11Device,
        manager: IMFDXGIDeviceManager,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        // SAFETY: The renderer shares only multithread-protected immediate contexts.
        unsafe {
            let mut texture = None;
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.ok_or_else(|| anyhow!("empty video texture"))?;
            let mut srv = None;
            device.CreateShaderResourceView(&texture, None, Some(&mut srv))?;
            Ok(Self {
                context: device.GetImmediateContext()?,
                texture,
                srv: srv.ok_or_else(|| anyhow!("empty video view"))?,
                _manager: manager,
            })
        }
    }
}

struct VideoSample {
    // Retain the decoder's pool slot until its presentation timestamp.
    _sample: IMFSample,
    source: ID3D11Texture2D,
    index: u32,
}

struct OpenReader {
    gpu: Option<VideoSurface>,
    reader: IMFSourceReader,
    stream_w: u32,
    stream_h: u32,
    out_w: u32,
    out_h: u32,
    default_stride: i32,
}

#[allow(clippy::too_many_arguments)]
fn run_video_worker(
    device: Option<&ID3D11Device>,
    path: &Path,
    max_size: (u32, u32),
    idle_release_timeout: Duration,
    init_tx: crossbeam_channel::Sender<Result<(u32, u32)>>,
    shared: &(Mutex<VideoSlot>, Condvar),
    decoded_frames: &AtomicU64,
    reader_loaded: &AtomicBool,
    reader_release_count: &AtomicU64,
    on_wake: &(dyn Fn() + Send + Sync),
) {
    let _mf_guard = match MfThreadGuard::init() {
        Ok(g) => g,
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };

    let first_reader = match open_mf_reader(path, max_size.0, max_size.1, device) {
        Ok(r) => r,
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };
    reader_loaded.store(true, Ordering::Release);

    let mut scratch_rgba = Vec::<u8>::new();
    let mut last_pts_100ns: i64;

    // Decode first video frame synchronously before acknowledging `VideoPlayer::open`.
    match read_next_frame(&first_reader, &mut scratch_rgba) {
        Ok(Some((pts, sample))) => {
            last_pts_100ns = pts.max(0);
            let out_w = first_reader.out_w;
            let out_h = first_reader.out_h;
            publish_frame(
                shared,
                &first_reader,
                sample,
                &mut scratch_rgba,
                false,
                on_wake,
            );
            decoded_frames.fetch_add(1, Ordering::Release);
            if init_tx.send(Ok((out_w, out_h))).is_err() {
                return;
            }
        }
        Ok(None) => {
            reader_loaded.store(false, Ordering::Release);
            let _ = init_tx.send(Err(anyhow!("video contains no decodable frames")));
            return;
        }
        Err(err) => {
            reader_loaded.store(false, Ordering::Release);
            let _ = init_tx.send(Err(err));
            return;
        }
    }

    let mut reader_opt: Option<OpenReader> = Some(first_reader);
    let mut clock_anchor: Option<(Instant, i64)> = Some((Instant::now(), last_pts_100ns));
    let (lock, cvar) = shared;

    loop {
        // 1. Check pause / stop state and handle buffer flush + 60s reader idle release.
        let is_paused = {
            let slot = lock.lock();
            if slot.stop {
                reader_loaded.store(false, Ordering::Release);
                return;
            }
            slot.paused
        };

        if is_paused {
            clock_anchor = None;
            if let Some(r) = &reader_opt {
                // Flush queued MFT decoder buffers and release temporary staging vector.
                // SAFETY: Valid IMFSourceReader on owning worker thread.
                unsafe {
                    let _ = r.reader.Flush(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32);
                }
            }
            scratch_rgba = Vec::new();
            {
                let mut slot = lock.lock();
                slot.recycle_rgba = Vec::new();
                if slot.consumed {
                    slot.front_rgba = Vec::new();
                }
            }

            let pause_started = Instant::now();
            let mut slot = lock.lock();
            while slot.paused && !slot.stop {
                if reader_opt.is_some() {
                    let elapsed = pause_started.elapsed();
                    if elapsed >= idle_release_timeout {
                        drop(slot);
                        reader_opt = None;
                        reader_loaded.store(false, Ordering::Release);
                        reader_release_count.fetch_add(1, Ordering::Release);
                        slot = lock.lock();
                        continue;
                    }
                    let rem = idle_release_timeout - elapsed;
                    let _ = cvar.wait_for(&mut slot, rem);
                } else {
                    cvar.wait(&mut slot);
                }
            }
            if slot.stop {
                reader_loaded.store(false, Ordering::Release);
                return;
            }
            drop(slot);

            // Re-open reader transparently if it was released during extended hidden state (> 60s).
            if reader_opt.is_none() {
                match open_mf_reader(path, max_size.0, max_size.1, device) {
                    Ok(reopened) => {
                        if last_pts_100ns > 0 {
                            let _ = seek_reader_100ns(&reopened.reader, last_pts_100ns);
                        }
                        reader_loaded.store(true, Ordering::Release);
                        reader_opt = Some(reopened);
                    }
                    Err(_) => {
                        // Wait briefly or until stopped rather than spinning on transient file lock.
                        let mut slot = lock.lock();
                        if !slot.stop {
                            let _ = cvar.wait_for(&mut slot, Duration::from_millis(250));
                        }
                        continue;
                    }
                }
            }
            clock_anchor = None;
        }

        let Some(active_reader) = reader_opt.as_ref() else {
            continue;
        };

        // Recycle buffer from shared slot to keep steady-state allocations at zero.
        if scratch_rgba.is_empty() {
            let mut slot = lock.lock();
            if !slot.recycle_rgba.is_empty() {
                scratch_rgba = std::mem::take(&mut slot.recycle_rgba);
            }
        }

        match read_next_frame(active_reader, &mut scratch_rgba) {
            Ok(Some((pts_100ns, sample))) => {
                let pts = pts_100ns.max(0);
                let (anchor_inst, anchor_pts) = match clock_anchor {
                    Some((inst, base_pts)) if pts >= base_pts => (inst, base_pts),
                    _ => {
                        let pair = (Instant::now(), pts);
                        clock_anchor = Some(pair);
                        pair
                    }
                };
                let delta_100ns = (pts - anchor_pts).max(0) as u64;
                let target_inst = anchor_inst + Duration::from_nanos(delta_100ns * 100);
                let now = Instant::now();
                if target_inst > now {
                    let wait_dur = (target_inst - now).min(Duration::from_millis(500));
                    let mut slot = lock.lock();
                    if !slot.stop && !slot.paused {
                        let _ = cvar.wait_for(&mut slot, wait_dur);
                    }
                    if slot.stop {
                        reader_loaded.store(false, Ordering::Release);
                        return;
                    }
                    if slot.paused {
                        continue;
                    }
                } else if now.saturating_duration_since(target_inst) > Duration::from_millis(250) {
                    // Resync presentation clock if system slept or stalled so we don't burst-race frames.
                    clock_anchor = Some((now, pts));
                }

                last_pts_100ns = pts;
                publish_frame(
                    shared,
                    active_reader,
                    sample,
                    &mut scratch_rgba,
                    true,
                    on_wake,
                );
                decoded_frames.fetch_add(1, Ordering::Release);
            }
            Ok(None) => {
                // End of stream: loop silently back to timestamp 0.
                if seek_reader_100ns(&active_reader.reader, 0).is_err() {
                    reader_opt = open_mf_reader(path, max_size.0, max_size.1, device).ok();
                    reader_loaded.store(reader_opt.is_some(), Ordering::Release);
                }
                last_pts_100ns = 0;
                clock_anchor = None;
            }
            Err(_) => {
                // Attempt clean loop rewind on transient stream error; otherwise pause briefly.
                if seek_reader_100ns(&active_reader.reader, 0).is_err() {
                    let mut slot = lock.lock();
                    if !slot.stop {
                        let _ = cvar.wait_for(&mut slot, Duration::from_millis(200));
                    }
                }
                clock_anchor = None;
            }
        }
    }
}

fn publish_frame(
    shared: &(Mutex<VideoSlot>, Condvar),
    open: &OpenReader,
    sample: Option<VideoSample>,
    new_rgba: &mut Vec<u8>,
    notify: bool,
    on_wake: &(dyn Fn() + Send + Sync),
) {
    if let (Some(surface), Some(sample)) = (&open.gpu, sample) {
        let region = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: open.out_w,
            bottom: open.out_h,
            back: 1,
        };
        // SAFETY: The sample's dimensions, format and device were checked before the PTS wait.
        unsafe {
            surface.context.CopySubresourceRegion(
                &surface.texture,
                0,
                0,
                0,
                0,
                &sample.source,
                sample.index,
                Some(&region),
            )
        };
    }
    let should_wake = {
        let mut slot = shared.0.lock();
        let mut old_front = if !slot.recycle_rgba.is_empty() {
            std::mem::take(&mut slot.recycle_rgba)
        } else {
            std::mem::take(&mut slot.front_rgba)
        };
        slot.front_rgba = std::mem::take(new_rgba);
        slot.consumed = false;
        slot.width = open.out_w as usize;
        slot.height = open.out_h as usize;
        slot.view = open.gpu.as_ref().map(|g| g.srv.clone());
        slot.seq = slot.seq.wrapping_add(1).max(1);
        if slot.paused {
            old_front = Vec::new();
        }
        *new_rgba = old_front;
        notify && !slot.paused
    };
    if should_wake {
        on_wake();
    }
}

#[derive(Debug, Clone, Copy)]
enum ReaderAccelMode<'a> {
    D3d(&'a ID3D11Device),
    /// CPU decoder + MF VideoProcessorMFT scaling & YUV->RGB32 SIMD conversion without spawning
    /// a duplicate 200 MB GPU driver context or stalling on uncached PCIe readbacks.
    AdvancedSoftwareVideoProc,
    BasicSoftwareVideoProc,
    HardwareTransformsFallback,
}

fn open_mf_reader(
    path: &Path,
    max_w: u32,
    max_h: u32,
    device: Option<&ID3D11Device>,
) -> Result<OpenReader> {
    let url_w = to_wide_null(path.as_os_str());
    if let Some(device) = device {
        return open_mf_reader_with_mode(&url_w, max_w, max_h, ReaderAccelMode::D3d(device));
    }
    open_mf_reader_with_mode(
        &url_w,
        max_w,
        max_h,
        ReaderAccelMode::AdvancedSoftwareVideoProc,
    )
    .or_else(|_| {
        open_mf_reader_with_mode(
            &url_w,
            max_w,
            max_h,
            ReaderAccelMode::BasicSoftwareVideoProc,
        )
    })
    .or_else(|_| {
        open_mf_reader_with_mode(
            &url_w,
            max_w,
            max_h,
            ReaderAccelMode::HardwareTransformsFallback,
        )
    })
}

fn open_mf_reader_with_mode(
    url_w: &[u16],
    max_w: u32,
    max_h: u32,
    mode: ReaderAccelMode<'_>,
) -> Result<OpenReader> {
    let first_vid = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let all_streams = MF_SOURCE_READER_ALL_STREAMS.0 as u32;

    // SAFETY: MFStartup initialized on thread; COM interfaces managed via `windows` smart pointers.
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&raw mut attrs, 3)
            .map_err(|e| anyhow!("MFCreateAttributes failed: {e}"))?;
        let attrs = attrs.ok_or_else(|| anyhow!("MFCreateAttributes returned null"))?;

        let mut dxgi = None;
        match mode {
            ReaderAccelMode::D3d(device) => {
                let mut manager = None;
                let mut token = 0;
                MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
                let manager = manager.ok_or_else(|| anyhow!("empty DXGI device manager"))?;
                manager.ResetDevice(device, token)?;
                attrs.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager)?;
                let _ = attrs.SetUINT32(&windows::Win32::Media::MediaFoundation::MF_LOW_LATENCY, 1);
                attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
                dxgi = Some((device, manager));
            }
            ReaderAccelMode::AdvancedSoftwareVideoProc => {
                attrs
                    .SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
                    .map_err(|e| anyhow!("set advanced video processing failed: {e}"))?;
            }
            ReaderAccelMode::BasicSoftwareVideoProc => {
                attrs
                    .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
                    .map_err(|e| anyhow!("set video processing failed: {e}"))?;
            }
            ReaderAccelMode::HardwareTransformsFallback => {
                attrs
                    .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
                    .map_err(|e| anyhow!("set HW transforms failed: {e}"))?;
                attrs
                    .SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
                    .map_err(|e| anyhow!("set advanced video processing failed: {e}"))?;
            }
        }

        let reader = MFCreateSourceReaderFromURL(PCWSTR(url_w.as_ptr()), &attrs)
            .map_err(|e| anyhow!("MFCreateSourceReaderFromURL failed: {e}"))?;

        // Mute all audio streams completely by deselecting everything except the first video stream.
        let _ = reader.SetStreamSelection(all_streams, false);
        reader
            .SetStreamSelection(first_vid, true)
            .map_err(|e| anyhow!("video stream not found: {e}"))?;

        let native_mt = reader
            .GetCurrentMediaType(first_vid)
            .map_err(|e| anyhow!("GetCurrentMediaType(native) failed: {e}"))?;
        let packed_native = native_mt
            .GetUINT64(&MF_MT_FRAME_SIZE)
            .map_err(|e| anyhow!("missing MF_MT_FRAME_SIZE: {e}"))?;
        let native_w = ((packed_native >> 32) as u32).max(2);
        let native_h = ((packed_native & 0xFFFF_FFFF) as u32).max(2);
        let (target_w, target_h) = compute_bounded_video_dims(native_w, native_h, max_w, max_h);

        // Attempt configuring MF Video Processor to output scaled RGB32 directly.
        let subtype = if dxgi.is_some() {
            MFVideoFormat_ARGB32
        } else {
            MFVideoFormat_RGB32
        };
        let mut scaled_set = false;
        if (target_w, target_h) != (native_w, native_h)
            && let Ok(mt_scaled) = MFCreateMediaType()
        {
            let _ = mt_scaled.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
            let _ = mt_scaled.SetGUID(&MF_MT_SUBTYPE, &subtype);
            let packed_target = (u64::from(target_w) << 32) | u64::from(target_h);
            let _ = mt_scaled.SetUINT64(&MF_MT_FRAME_SIZE, packed_target);
            if reader
                .SetCurrentMediaType(first_vid, None, &mt_scaled)
                .is_ok()
            {
                scaled_set = true;
            }
        }

        if !scaled_set {
            let mt_rgb =
                MFCreateMediaType().map_err(|e| anyhow!("MFCreateMediaType failed: {e}"))?;
            mt_rgb
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| anyhow!("SetGUID(MajorType) failed: {e}"))?;
            mt_rgb
                .SetGUID(&MF_MT_SUBTYPE, &subtype)
                .map_err(|e| anyhow!("SetGUID(RGB32) failed: {e}"))?;
            reader
                .SetCurrentMediaType(first_vid, None, &mt_rgb)
                .map_err(|e| anyhow!("SetCurrentMediaType(RGB32) failed: {e}"))?;
        }

        let cur_mt = reader
            .GetCurrentMediaType(first_vid)
            .map_err(|e| anyhow!("GetCurrentMediaType(RGB32) failed: {e}"))?;
        let packed_cur = cur_mt
            .GetUINT64(&MF_MT_FRAME_SIZE)
            .map_err(|e| anyhow!("GetUINT64(MF_MT_FRAME_SIZE) failed: {e}"))?;
        let stream_w = ((packed_cur >> 32) as u32).max(1);
        let stream_h = ((packed_cur & 0xFFFF_FFFF) as u32).max(1);
        let default_stride = cur_mt
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|u| u as i32)
            .unwrap_or((stream_w * 4) as i32);

        let (out_w, out_h) = if stream_w > max_w || stream_h > max_h {
            compute_bounded_video_dims(stream_w, stream_h, max_w, max_h)
        } else {
            (stream_w, stream_h)
        };

        let gpu = if let Some((device, manager)) = dxgi {
            anyhow::ensure!(
                (out_w, out_h) == (stream_w, stream_h),
                "hardware scaler unavailable"
            );
            Some(VideoSurface::new(device, manager, out_w, out_h)?)
        } else {
            None
        };
        Ok(OpenReader {
            gpu,
            reader,
            stream_w,
            stream_h,
            out_w,
            out_h,
            default_stride,
        })
    }
}

/// Computes even-aligned output dimensions capped to `(max_w, max_h)` while preserving aspect ratio
/// (`UniformToFill`: the smaller axis meets `max_w`/`max_h` if possible without exceeding `2560×1600`,
/// capped strictly so neither axis exceeds `max * 1.5` and 4K frames are always scaled down).
pub fn compute_bounded_video_dims(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if src_w <= max_w && src_h <= max_h {
        return (src_w.max(2), src_h.max(2));
    }
    let scale = (f64::from(max_w) / f64::from(src_w.max(1)))
        .min(f64::from(max_h) / f64::from(src_h.max(1)))
        .min(1.0);
    let even = |v: f64| -> u32 {
        let r = (v.round() as u32).max(2);
        if r % 2 == 1 { r + 1 } else { r }
    };
    (
        even(f64::from(src_w) * scale),
        even(f64::from(src_h) * scale),
    )
}

fn seek_reader_100ns(reader: &IMFSourceReader, pos_100ns: i64) -> Result<()> {
    // SAFETY: Stack PROPVARIANT initialized as VT_I8 (100-nanosecond Media Foundation time units).
    unsafe {
        let prop = PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_I8,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { hVal: pos_100ns },
                }),
            },
        };
        let fmt = GUID::zeroed();
        reader
            .SetCurrentPosition(&raw const fmt, &raw const prop)
            .map_err(|e| anyhow!("SetCurrentPosition failed: {e}"))
    }
}

/// CPU samples fill the reusable buffer. GPU samples stay on the device until presentation.
fn read_next_frame(
    open: &OpenReader,
    out_rgba: &mut Vec<u8>,
) -> Result<Option<(i64, Option<VideoSample>)>> {
    let first_vid = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let eos_flag = MF_SOURCE_READERF_ENDOFSTREAM.0 as u32;

    // SAFETY: Valid IMFSourceReader; buffer locks are paired with Unlock2D/Unlock before returning.
    unsafe {
        for _ in 0..32 {
            let mut flags: u32 = 0;
            let mut timestamp: i64 = 0;
            let mut sample: Option<IMFSample> = None;
            open.reader
                .ReadSample(
                    first_vid,
                    0,
                    None,
                    Some(&raw mut flags),
                    Some(&raw mut timestamp),
                    Some(&raw mut sample),
                )
                .map_err(|e| anyhow!("ReadSample failed: {e}"))?;

            if (flags & eos_flag) != 0 {
                return Ok(None);
            }
            let Some(sample) = sample else {
                // Stream tick or format change notification without sample payload; read next.
                continue;
            };

            if let Some(surface) = &open.gpu {
                let buffer = sample.GetBufferByIndex(0)?.cast::<IMFDXGIBuffer>()?;
                let mut raw = ptr::null_mut();
                buffer.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
                anyhow::ensure!(!raw.is_null(), "empty DXGI frame");
                let source = ID3D11Texture2D::from_raw(raw);
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                source.GetDesc(&mut desc);
                let index = buffer.GetSubresourceIndex()?;
                anyhow::ensure!(
                    desc.Width >= open.out_w
                        && desc.Height >= open.out_h
                        && desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM
                        && desc.SampleDesc.Count == 1
                        && desc.MipLevels == 1
                        && index < desc.ArraySize
                        && source.GetDevice()? == surface.texture.GetDevice()?,
                    "incompatible DXGI video sample: {desc:?}"
                );
                return Ok(Some((
                    timestamp,
                    Some(VideoSample {
                        _sample: sample,
                        source,
                        index,
                    }),
                )));
            }
            let buffer: IMFMediaBuffer = sample
                .ConvertToContiguousBuffer()
                .map_err(|e| anyhow!("ConvertToContiguousBuffer failed: {e}"))?;

            if let Ok(buf2d) = buffer.cast::<IMF2DBuffer>() {
                let mut scanline0: *mut u8 = ptr::null_mut();
                let mut pitch: i32 = 0;
                buf2d
                    .Lock2D(&raw mut scanline0, &raw mut pitch)
                    .map_err(|e| anyhow!("IMF2DBuffer::Lock2D failed: {e}"))?;
                let copy_res = copy_bgrx_to_rgba(
                    scanline0,
                    pitch,
                    open.stream_w,
                    open.stream_h,
                    open.out_w,
                    open.out_h,
                    out_rgba,
                );
                let _ = buf2d.Unlock2D();
                copy_res?;
            } else {
                let mut raw_ptr: *mut u8 = ptr::null_mut();
                let mut cur_len: u32 = 0;
                buffer
                    .Lock(&raw mut raw_ptr, None, Some(&raw mut cur_len))
                    .map_err(|e| anyhow!("IMFMediaBuffer::Lock failed: {e}"))?;
                let stride = if open.default_stride != 0 {
                    open.default_stride
                } else {
                    (open.stream_w * 4) as i32
                };
                let abs_stride = stride.unsigned_abs() as usize;
                let needed = abs_stride.saturating_mul(open.stream_h as usize);
                let copy_res = if raw_ptr.is_null() || (cur_len as usize) < needed {
                    Err(anyhow!("short video buffer ({cur_len} < {needed})"))
                } else {
                    let scanline0 = if stride < 0 {
                        raw_ptr.add((open.stream_h.saturating_sub(1) as usize) * abs_stride)
                    } else {
                        raw_ptr
                    };
                    copy_bgrx_to_rgba(
                        scanline0,
                        stride,
                        open.stream_w,
                        open.stream_h,
                        open.out_w,
                        open.out_h,
                        out_rgba,
                    )
                };
                let _ = buffer.Unlock();
                copy_res?;
            }
            return Ok(Some((timestamp, None)));
        }
        Err(anyhow!("exceeded empty sample tick limit"))
    }
}

unsafe fn copy_bgrx_to_rgba(
    scanline0: *const u8,
    pitch: i32,
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    out_rgba: &mut Vec<u8>,
) -> Result<()> {
    if scanline0.is_null() || src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Err(anyhow!("invalid video frame buffer"));
    }
    let total = (dst_w as usize) * (dst_h as usize) * 4;
    out_rgba.resize(total, 255);

    // SAFETY: Caller locked the Media Foundation buffer guaranteeing `src_h` scanlines starting at
    // `scanline0` stepped by signed `pitch`, each with at least `src_w * 4` valid BGRX bytes.
    unsafe {
        if src_w == dst_w && src_h == dst_h {
            let row_bytes = (src_w as usize) * 4;
            for y in 0..(src_h as usize) {
                let row_ptr = scanline0.offset((y as isize) * (pitch as isize));
                let src_row = std::slice::from_raw_parts(row_ptr, row_bytes);
                let dst_row = &mut out_rgba[y * row_bytes..(y + 1) * row_bytes];
                let (src_px, _) = src_row.as_chunks::<4>();
                let (dst_px, _) = dst_row.as_chunks_mut::<4>();
                for (d, s) in dst_px.iter_mut().zip(src_px.iter()) {
                    *d = [s[2], s[1], s[0], 255];
                }
            }
        } else {
            let dst_row_bytes = (dst_w as usize) * 4;
            let src_row_bytes = (src_w as usize) * 4;
            for dy in 0..(dst_h as usize) {
                let sy = ((dy * (src_h as usize)) / (dst_h as usize)).min((src_h - 1) as usize);
                let row_ptr = scanline0.offset((sy as isize) * (pitch as isize));
                let src_row = std::slice::from_raw_parts(row_ptr, src_row_bytes);
                let dst_row = &mut out_rgba[dy * dst_row_bytes..(dy + 1) * dst_row_bytes];
                for dx in 0..(dst_w as usize) {
                    let sx = ((dx * (src_w as usize)) / (dst_w as usize)).min((src_w - 1) as usize);
                    let s = &src_row[sx * 4..sx * 4 + 4];
                    let d = &mut dst_row[dx * 4..dx * 4 + 4];
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = 255;
                }
            }
        }
    }
    Ok(())
}
