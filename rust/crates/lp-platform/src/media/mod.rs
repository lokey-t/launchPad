pub mod video;
pub mod video_gen;

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use image::AnimationDecoder;
use image::codecs::gif::GifDecoder;
use image::imageops::FilterType;
use parking_lot::{Condvar, Mutex};

pub use video::VideoPlayer;
pub use video_gen::generate_test_mp4;

pub const GIF_CACHE_LIMIT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_GIF_FRAMES: usize = 3000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    StaticImage,
    AnimatedGif,
    Video,
}

pub fn classify_media_path(path: &Path) -> MediaKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "wmv" | "avi" | "mov" | "m4v" => MediaKind::Video,
        "gif" => MediaKind::AnimatedGif,
        _ => MediaKind::StaticImage,
    }
}

/// Computes `(crop_x, crop_y, crop_w, crop_h, out_w, out_h)` for `UniformToFill` scaling
/// bounded to `(target_w, target_h)` so oversized 4K assets are center-cropped and downscaled once.
pub fn uniform_to_fill_crop(
    src_w: u32,
    src_h: u32,
    target_w: u32,
    target_h: u32,
) -> (u32, u32, u32, u32, u32, u32) {
    let sw = src_w.max(1);
    let sh = src_h.max(1);
    let tw = target_w.clamp(1, 2560);
    let th = target_h.clamp(1, 1600);

    let lhs = u64::from(sw) * u64::from(th);
    let rhs = u64::from(tw) * u64::from(sh);
    let (crop_x, crop_y, crop_w, crop_h) = if lhs > rhs {
        let cw = ((u64::from(sh) * u64::from(tw)) / u64::from(th)).clamp(1, u64::from(sw)) as u32;
        ((sw - cw) / 2, 0, cw, sh)
    } else if lhs < rhs {
        let ch = ((u64::from(sw) * u64::from(th)) / u64::from(tw)).clamp(1, u64::from(sh)) as u32;
        (0, (sh - ch) / 2, sw, ch)
    } else {
        (0, 0, sw, sh)
    };

    let (out_w, out_h) = if crop_w > tw || crop_h > th {
        (tw, th)
    } else {
        (crop_w, crop_h)
    };
    (crop_x, crop_y, crop_w, crop_h, out_w, out_h)
}

pub fn scale_rgba_uniform_to_fill(
    img: &image::RgbaImage,
    target_w: u32,
    target_h: u32,
) -> egui::ColorImage {
    let (sw, sh) = img.dimensions();
    let (cx, cy, cw, ch, ow, oh) = uniform_to_fill_crop(sw, sh, target_w, target_h);
    let cropped = image::imageops::crop_imm(img, cx, cy, cw, ch).to_image();
    let final_rgba = if cw != ow || ch != oh {
        image::imageops::resize(&cropped, ow, oh, FilterType::Triangle)
    } else {
        cropped
    };
    egui::ColorImage::from_rgba_unmultiplied([ow as usize, oh as usize], final_rgba.as_raw())
}

/// Decodes a static PNG/JPG/BMP background image and scales it once (`UniformToFill`) to window pixel size.
pub fn decode_static_background(
    path: &Path,
    target_w: u32,
    target_h: u32,
) -> Result<egui::ColorImage> {
    let dyn_img = image::open(path)
        .with_context(|| format!("failed to decode static background '{}'", path.display()))?;
    let rgba = dyn_img.to_rgba8();
    if rgba.width() == 0 || rgba.height() == 0 {
        return Err(anyhow!("empty image dimensions"));
    }
    Ok(scale_rgba_uniform_to_fill(&rgba, target_w, target_h))
}

/// Normalizes a raw GIF frame delay `(numer_ms, denom_ms)` into practical milliseconds (`>= 20ms`, `0 -> 100ms`).
pub fn normalize_gif_delay_ms(numer_ms: u32, denom_ms: u32) -> u32 {
    let raw = if denom_ms == 0 {
        numer_ms
    } else {
        ((u64::from(numer_ms) + u64::from(denom_ms) / 2) / u64::from(denom_ms)) as u32
    };
    if raw == 0 { 100 } else { raw.max(20) }
}

/// Pure, deterministic GIF frame scheduler supporting arbitrary frame delays, pause/resume, and multi-frame catch-up.
#[derive(Debug, Clone)]
pub struct GifFrameScheduler {
    delays_ms: Vec<u32>,
    current_index: usize,
    subframe_elapsed_ms: u64,
    last_tick: Option<Instant>,
}

impl GifFrameScheduler {
    pub fn new(delays_ms: Vec<u32>) -> Self {
        let normalized: Vec<u32> = if delays_ms.is_empty() {
            vec![100]
        } else {
            delays_ms
                .into_iter()
                .map(|d| if d == 0 { 100 } else { d.max(20) })
                .collect()
        };
        Self {
            delays_ms: normalized,
            current_index: 0,
            subframe_elapsed_ms: 0,
            last_tick: None,
        }
    }

    pub fn frame_count(&self) -> usize {
        self.delays_ms.len()
    }

    pub fn current_index(&self) -> usize {
        self.current_index
    }

    pub fn pause(&mut self) {
        self.last_tick = None;
    }

    pub fn is_paused(&self) -> bool {
        self.last_tick.is_none()
    }

    /// Steps the scheduler by an explicit `elapsed` duration, returning `(active_frame_index, delay_until_next_frame)`.
    pub fn advance_by(&mut self, elapsed: Duration) -> (usize, Duration) {
        if self.delays_ms.len() <= 1 {
            return (0, Duration::MAX);
        }
        let total_cycle_ms: u64 = self.delays_ms.iter().map(|&d| u64::from(d)).sum();
        let add_ms = if total_cycle_ms > 0 {
            (elapsed.as_millis() as u64) % total_cycle_ms
        } else {
            0
        };
        self.subframe_elapsed_ms += add_ms;

        loop {
            let cur_delay = u64::from(self.delays_ms[self.current_index]);
            if self.subframe_elapsed_ms < cur_delay {
                let rem_ms = cur_delay - self.subframe_elapsed_ms;
                return (self.current_index, Duration::from_millis(rem_ms.max(1)));
            }
            self.subframe_elapsed_ms -= cur_delay;
            self.current_index = (self.current_index + 1) % self.delays_ms.len();
        }
    }

    /// Steps using wall-clock `now`. First call after construction or `pause()` anchors `now` without jumping frames.
    pub fn tick(&mut self, now: Instant) -> (usize, Duration) {
        if self.delays_ms.len() <= 1 {
            return (0, Duration::MAX);
        }
        match self.last_tick {
            None => {
                self.last_tick = Some(now);
                let cur_delay = u64::from(self.delays_ms[self.current_index]);
                let rem_ms = cur_delay.saturating_sub(self.subframe_elapsed_ms).max(1);
                (self.current_index, Duration::from_millis(rem_ms))
            }
            Some(prev) => {
                self.last_tick = Some(now);
                self.advance_by(now.saturating_duration_since(prev))
            }
        }
    }
}

pub enum LoadedGif {
    Cached {
        frames: Vec<Arc<egui::ColorImage>>,
        scheduler: GifFrameScheduler,
    },
    Streaming(StreamingGifPlayer),
}

impl LoadedGif {
    pub fn is_streaming(&self) -> bool {
        matches!(self, Self::Streaming(_))
    }

    pub fn set_paused(&mut self, paused: bool) {
        match self {
            Self::Cached { scheduler, .. } => {
                if paused {
                    scheduler.pause();
                }
            }
            Self::Streaming(player) => player.set_paused(paused),
        }
    }
}

pub fn load_gif_background(
    path: &Path,
    target_w: u32,
    target_h: u32,
    start_paused: bool,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) -> Result<LoadedGif> {
    load_gif_with_cache_limit(
        path,
        target_w,
        target_h,
        GIF_CACHE_LIMIT_BYTES,
        start_paused,
        on_wake,
    )
}

pub fn load_gif_with_cache_limit(
    path: &Path,
    target_w: u32,
    target_h: u32,
    cache_limit_bytes: usize,
    start_paused: bool,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) -> Result<LoadedGif> {
    let file =
        File::open(path).with_context(|| format!("failed to open GIF '{}'", path.display()))?;
    let decoder = GifDecoder::new(BufReader::new(file))
        .with_context(|| format!("invalid GIF header '{}'", path.display()))?;

    let mut frames = Vec::<Arc<egui::ColorImage>>::new();
    let mut delays_ms = Vec::<u32>::new();
    let mut total_bytes: usize = 0;

    for (idx, frame_res) in decoder.into_frames().enumerate() {
        if idx >= MAX_GIF_FRAMES {
            return Err(anyhow!(
                "GIF exceeds maximum frame count ({MAX_GIF_FRAMES})"
            ));
        }
        let frame = frame_res.with_context(|| format!("corrupt GIF frame {idx}"))?;
        let (num, den) = frame.delay().numer_denom_ms();
        let delay = normalize_gif_delay_ms(num, den);
        let scaled = scale_rgba_uniform_to_fill(frame.buffer(), target_w, target_h);
        let frame_bytes = scaled.pixels().len().saturating_mul(4);

        if !frames.is_empty() && total_bytes.saturating_add(frame_bytes) > cache_limit_bytes {
            let first_frame = Arc::clone(&frames[0]);
            drop(frames);
            drop(delays_ms);
            let player = StreamingGifPlayer::spawn(
                path.to_path_buf(),
                target_w,
                target_h,
                first_frame,
                start_paused,
                on_wake,
            );
            return Ok(LoadedGif::Streaming(player));
        }

        total_bytes = total_bytes.saturating_add(frame_bytes);
        frames.push(Arc::new(scaled));
        delays_ms.push(delay);
    }

    if frames.is_empty() {
        return Err(anyhow!("GIF contains no frames"));
    }

    let mut scheduler = GifFrameScheduler::new(delays_ms);
    if start_paused {
        scheduler.pause();
    }
    Ok(LoadedGif::Cached { frames, scheduler })
}

struct StreamState {
    paused: bool,
    stop: bool,
    latest: Arc<egui::ColorImage>,
    seq: u64,
}

/// On-demand streaming GIF decoder used when `total_pixels * frames * 4 > 64 MiB`.
/// Holds only 1 decoded frame in RAM at a time and blocks on `Condvar` when paused/hidden.
pub struct StreamingGifPlayer {
    shared: Arc<(Mutex<StreamState>, Condvar)>,
    decoded_count: Arc<AtomicU64>,
    stopped: Arc<AtomicBool>,
}

impl StreamingGifPlayer {
    fn spawn(
        path: PathBuf,
        target_w: u32,
        target_h: u32,
        initial_frame: Arc<egui::ColorImage>,
        start_paused: bool,
        on_wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let shared = Arc::new((
            Mutex::new(StreamState {
                paused: start_paused,
                stop: false,
                latest: initial_frame,
                seq: 1,
            }),
            Condvar::new(),
        ));
        let decoded_count = Arc::new(AtomicU64::new(1));
        let stopped = Arc::new(AtomicBool::new(false));

        let shared_bg = Arc::clone(&shared);
        let count_bg = Arc::clone(&decoded_count);
        let stopped_bg = Arc::clone(&stopped);
        let _ = std::thread::Builder::new()
            .name("lp-gif-stream".to_string())
            .spawn(move || {
                run_streaming_gif_loop(
                    &path,
                    target_w,
                    target_h,
                    &shared_bg,
                    &count_bg,
                    on_wake.as_ref(),
                );
                stopped_bg.store(true, Ordering::Release);
            });

        Self {
            shared,
            decoded_count,
            stopped,
        }
    }

    pub fn set_paused(&self, paused: bool) {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock();
        if st.paused != paused {
            st.paused = paused;
            cvar.notify_all();
        }
    }

    pub fn latest_frame(&self, last_seq: &mut u64) -> Option<Arc<egui::ColorImage>> {
        let (lock, _) = &*self.shared;
        let st = lock.lock();
        if st.seq != *last_seq {
            *last_seq = st.seq;
            Some(Arc::clone(&st.latest))
        } else {
            None
        }
    }

    pub fn decoded_frames(&self) -> u64 {
        self.decoded_count.load(Ordering::Acquire)
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

impl Drop for StreamingGifPlayer {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        lock.lock().stop = true;
        cvar.notify_all();
    }
}

fn run_streaming_gif_loop(
    path: &Path,
    target_w: u32,
    target_h: u32,
    shared: &(Mutex<StreamState>, Condvar),
    decoded_count: &AtomicU64,
    on_wake: &(dyn Fn() + Send + Sync),
) {
    let (lock, cvar) = shared;
    loop {
        {
            let mut st = lock.lock();
            while st.paused && !st.stop {
                cvar.wait(&mut st);
            }
            if st.stop {
                return;
            }
        }

        let Ok(file) = File::open(path) else {
            return;
        };
        let Ok(decoder) = GifDecoder::new(BufReader::new(file)) else {
            return;
        };

        for (idx, frame_res) in decoder.into_frames().enumerate() {
            if idx >= MAX_GIF_FRAMES {
                break;
            }
            {
                let mut st = lock.lock();
                while st.paused && !st.stop {
                    cvar.wait(&mut st);
                }
                if st.stop {
                    return;
                }
            }

            let decode_started = Instant::now();
            let Ok(frame) = frame_res else {
                return;
            };
            let (num, den) = frame.delay().numer_denom_ms();
            let delay_ms = normalize_gif_delay_ms(num, den);
            let img = Arc::new(scale_rgba_uniform_to_fill(
                frame.buffer(),
                target_w,
                target_h,
            ));

            let should_wake = {
                let mut st = lock.lock();
                if st.stop {
                    return;
                }
                st.latest = img;
                st.seq = st.seq.wrapping_add(1);
                !st.paused
            };
            decoded_count.fetch_add(1, Ordering::Release);
            if should_wake {
                on_wake();
            }

            let wait_dur =
                Duration::from_millis(u64::from(delay_ms)).saturating_sub(decode_started.elapsed());
            if !wait_dur.is_zero() {
                let mut st = lock.lock();
                if !st.stop && !st.paused {
                    let _ = cvar.wait_for(&mut st, wait_dur);
                }
                if st.stop {
                    return;
                }
            }
        }
    }
}
