use std::path::Path;
use std::ptr;

use anyhow::{Result, anyhow};
use windows::Win32::Media::MediaFoundation::{
    IMFMediaBuffer, IMFMediaType, IMFSample, IMFSinkWriter, MF_MT_AVG_BITRATE,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFMediaType_Video, MFVideoFormat_H264, MFVideoFormat_RGB32,
    MFVideoInterlace_Progressive,
};
use windows::core::PCWSTR;

use super::video::MfThreadGuard;
use crate::util::to_wide_null;

/// Synthesizes a valid H.264 `.mp4` video file on disk using Windows Media Foundation `IMFSinkWriter`
/// (used for deterministic `--self-test` screenshots, 1080p MP4 CPU/memory benchmarking, and tests).
pub fn generate_test_mp4(
    output_path: &Path,
    width: u32,
    height: u32,
    fps: u32,
    frame_count: u32,
) -> Result<()> {
    let _mf_guard = MfThreadGuard::init()?;
    let w = (width.max(64) & !1).max(64);
    let h = (height.max(64) & !1).max(64);
    let fps = fps.clamp(1, 60);
    let frames = frame_count.max(1);

    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let _ = std::fs::remove_file(output_path);
    let url_w = to_wide_null(output_path.as_os_str());
    let packed_size = (u64::from(w) << 32) | u64::from(h);
    let packed_rate = (u64::from(fps) << 32) | 1u64;
    let frame_dur_100ns = (10_000_000i64 / i64::from(fps)).max(1);
    let bitrate: u32 = if w >= 1280 { 4_500_000 } else { 1_200_000 };

    // SAFETY: MFStartup active on thread; all COM buffers and media types follow MF SinkWriter contract.
    unsafe {
        let writer: IMFSinkWriter =
            MFCreateSinkWriterFromURL(PCWSTR(url_w.as_ptr()), None, None)
                .map_err(|e| anyhow!("MFCreateSinkWriterFromURL failed: {e}"))?;

        let out_mt: IMFMediaType = MFCreateMediaType()?;
        out_mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        out_mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        out_mt.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
        out_mt.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        out_mt.SetUINT64(&MF_MT_FRAME_SIZE, packed_size)?;
        out_mt.SetUINT64(&MF_MT_FRAME_RATE, packed_rate)?;
        let stream_idx = writer.AddStream(&out_mt)?;

        let in_mt: IMFMediaType = MFCreateMediaType()?;
        in_mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        in_mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        in_mt.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        in_mt.SetUINT64(&MF_MT_FRAME_SIZE, packed_size)?;
        in_mt.SetUINT64(&MF_MT_FRAME_RATE, packed_rate)?;
        in_mt.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?;
        writer.SetInputMediaType(stream_idx, &in_mt, None)?;

        writer.BeginWriting()?;

        let frame_bytes = (w as usize) * (h as usize) * 4;
        for f in 0..frames {
            let buf: IMFMediaBuffer = MFCreateMemoryBuffer(frame_bytes as u32)?;
            let mut ptr: *mut u8 = ptr::null_mut();
            buf.Lock(&raw mut ptr, None, None)?;
            if !ptr.is_null() {
                let slice = std::slice::from_raw_parts_mut(ptr, frame_bytes);
                fill_animated_test_bgrx(slice, w as usize, h as usize, f as usize, frames as usize);
            }
            buf.Unlock()?;
            buf.SetCurrentLength(frame_bytes as u32)?;

            let sample: IMFSample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(i64::from(f) * frame_dur_100ns)?;
            sample.SetSampleDuration(frame_dur_100ns)?;
            writer.WriteSample(stream_idx, &sample)?;
        }

        writer.Finalize()?;
    }
    Ok(())
}

fn fill_animated_test_bgrx(
    buf: &mut [u8],
    width: usize,
    height: usize,
    frame_idx: usize,
    total_frames: usize,
) {
    let phase = ((frame_idx * 256) / total_frames.max(1)) as u32;
    let w_div = width.max(1) as u32;
    let h_div = height.max(1) as u32;
    let band_x_min = ((frame_idx * width) / total_frames.max(1)).saturating_sub(width / 12);
    let band_x_max = band_x_min + (width / 6).max(16);

    for y in 0..height {
        let v = ((y as u32) * 180) / h_div;
        let row = &mut buf[y * width * 4..(y + 1) * width * 4];
        let (pixels, _) = row.as_chunks_mut::<4>();
        for (x, px) in pixels.iter_mut().enumerate() {
            let u = ((x as u32) * 200) / w_div;
            let highlight = if x >= band_x_min && x <= band_x_max {
                55u32
            } else {
                0u32
            };
            let b = (70 + (v * 3) / 4 + ((phase / 3) % 45) + highlight).min(245) as u8;
            let g = (48 + (u / 2) + (v / 3) + highlight).min(235) as u8;
            let r = (36 + ((u * 3) / 4) + ((256 - (phase % 256)) / 5) + highlight).min(240) as u8;
            *px = [b, g, r, 255];
        }
    }
}
