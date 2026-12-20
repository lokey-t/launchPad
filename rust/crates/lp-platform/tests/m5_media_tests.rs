use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, Rgba, RgbaImage};
use lp_core::config::new_id;
use lp_platform::media::video::compute_bounded_video_dims;
use lp_platform::media::{
    GifFrameScheduler, LoadedGif, MediaKind, VideoPlayer, classify_media_path,
    decode_static_background, generate_test_mp4, load_gif_with_cache_limit, normalize_gif_delay_ms,
    uniform_to_fill_crop,
};

struct TempMediaDir(PathBuf);

impl TempMediaDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("launchpad_{tag}_{}", new_id()));
        fs::create_dir_all(&dir).expect("create temp media dir");
        Self(dir)
    }
}

impl Drop for TempMediaDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_test_animated_gif(path: &PathBuf, width: u32, height: u32, delays_ms: &[u32]) {
    let file = File::create(path).expect("create test gif");
    let mut encoder = GifEncoder::new(file);
    encoder.set_repeat(Repeat::Infinite).expect("set repeat");
    for (idx, &ms) in delays_ms.iter().enumerate() {
        let px = Rgba([
            ((idx * 60) % 255) as u8,
            ((idx * 95 + 40) % 255) as u8,
            ((idx * 130 + 80) % 255) as u8,
            255,
        ]);
        let img = RgbaImage::from_pixel(width, height, px);
        let frame = Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(ms, 1));
        encoder.encode_frame(frame).expect("encode gif frame");
    }
}

#[test]
fn gif_frame_scheduler_pure_timing_and_streaming_threshold_switch() {
    // 1. Media classification & UniformToFill bounding math
    assert_eq!(
        classify_media_path(&PathBuf::from("wall.PNG")),
        MediaKind::StaticImage
    );
    assert_eq!(
        classify_media_path(&PathBuf::from("anim.GIF")),
        MediaKind::AnimatedGif
    );
    assert_eq!(
        classify_media_path(&PathBuf::from("clip.MP4")),
        MediaKind::Video
    );

    // 4K (3840x2160) -> 900x640 UniformToFill crops width cleanly and downscales once to 900x640
    let (cx, cy, cw, ch, ow, oh) = uniform_to_fill_crop(3840, 2160, 900, 640);
    assert!(cx > 0 && cy == 0 && cw < 3840 && ch == 2160);
    assert_eq!((ow, oh), (900, 640));

    let (vw, vh) = compute_bounded_video_dims(3840, 2160, 900, 640);
    assert!(vw <= 900 && vh <= 640 && vw % 2 == 0 && vh % 2 == 0);

    // 2. GIF delay normalization (`0 -> 100ms`, `<20ms -> 20ms`)
    assert_eq!(normalize_gif_delay_ms(0, 1), 100);
    assert_eq!(normalize_gif_delay_ms(10, 1), 20);
    assert_eq!(normalize_gif_delay_ms(80, 1), 80);

    // 3. Deterministic `GifFrameScheduler` stepping, multi-frame catch-up, loop wrap, and pause/resume
    let mut sched = GifFrameScheduler::new(vec![50, 80, 120]);
    assert_eq!(sched.frame_count(), 3);
    assert_eq!(sched.current_index(), 0);

    let (idx, rem) = sched.advance_by(Duration::from_millis(30));
    assert_eq!((idx, rem), (0, Duration::from_millis(20)));

    // Advance 20ms -> crosses boundary to frame 1 with full 80ms remaining
    let (idx, rem) = sched.advance_by(Duration::from_millis(20));
    assert_eq!((idx, rem), (1, Duration::from_millis(80)));

    // Multi-frame jump (80 + 120 + 15 = 215ms) wraps back to frame 0 with 35ms remaining
    let (idx, rem) = sched.advance_by(Duration::from_millis(215));
    assert_eq!((idx, rem), (0, Duration::from_millis(35)));

    // Wall-clock `tick()` anchors after `pause()` without advancing frames while hidden
    sched.pause();
    assert!(sched.is_paused());
    let t0 = Instant::now();
    let (idx_anchor, rem_anchor) = sched.tick(t0);
    assert_eq!((idx_anchor, rem_anchor), (0, Duration::from_millis(35)));
    assert!(!sched.is_paused());
    let (idx_next, _) = sched.tick(t0 + Duration::from_millis(40));
    assert_eq!(idx_next, 1);

    // 4. Cached vs Streaming GIF switch & pause stops decoding
    let dir = TempMediaDir::new("m5_gif");
    let png_path = dir.0.join("static.png");
    RgbaImage::from_pixel(320, 240, Rgba([20, 80, 160, 255]))
        .save(&png_path)
        .expect("save static png");
    let static_img = decode_static_background(&png_path, 160, 100).expect("decode static");
    assert_eq!(static_img.resolution(), [160, 100]);

    let gif_path = dir.0.join("loop.gif");
    write_test_animated_gif(&gif_path, 64, 64, &[40, 40, 40, 40]);

    // Under 64 MiB limit -> Cached
    let cached =
        load_gif_with_cache_limit(&gif_path, 64, 64, 64 * 1024 * 1024, false, Arc::new(|| {}))
            .expect("load cached gif");
    assert!(!cached.is_streaming());

    // Force tiny cache limit (smaller than 2 frames: 64*64*4 = 16384 bytes) -> Streaming fallback!
    let mut streaming =
        load_gif_with_cache_limit(&gif_path, 64, 64, 16_384, false, Arc::new(|| {}))
            .expect("load streaming gif");
    assert!(streaming.is_streaming());
    if let LoadedGif::Streaming(ref player) = streaming {
        let start = Instant::now();
        while player.decoded_frames() < 3 && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(player.decoded_frames() >= 3);
    }

    // Pause streaming GIF and verify decoding stops
    streaming.set_paused(true);
    std::thread::sleep(Duration::from_millis(80));
    if let LoadedGif::Streaming(ref player) = streaming {
        let snap = player.decoded_frames();
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(
            player.decoded_frames(),
            snap,
            "streaming GIF decoder must stop advancing while paused"
        );
    }
}

#[test]
#[ignore = "Requires Windows Media Foundation H.264 encoder/decoder MFTs; run with `cargo test -- --ignored`"]
fn video_player_mf_decode_loop_pause_and_idle_reader_release() {
    let dir = TempMediaDir::new("m5_video");
    let mp4_path = dir.0.join("synth_test.mp4");

    generate_test_mp4(&mp4_path, 1280, 720, 30, 18)
        .expect("synthesize H.264 MP4 via Media Foundation IMFSinkWriter");
    assert!(mp4_path.is_file());

    let player = VideoPlayer::open_with_idle_timeout(
        mp4_path,
        (640, 400),
        false,
        Duration::from_millis(300),
        Arc::new(|| {}),
    )
    .expect("open VideoPlayer");

    // 720p input must be downscaled to fit within `(640, 400)`
    let (rw, rh) = player.resolution();
    assert!(rw <= 640 && rh <= 400, "unexpected output size: {rw}x{rh}");
    assert!(player.is_reader_loaded());

    // Wait for silent loop past 18 frames and verify RGBA frames arrive
    let mut seq = 0u64;
    let mut got_frame = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if let Some(img) = player.take_latest_frame(&mut seq) {
            assert_eq!(img.resolution(), [rw as usize, rh as usize]);
            got_frame = true;
        }
        if player.decoded_frames() >= 22 && got_frame {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(got_frame, "expected at least one decoded RGBA frame");
    assert!(
        player.decoded_frames() >= 22,
        "expected silent loop past 18 frames, got {}",
        player.decoded_frames()
    );

    // Pause (simulating window hide): decoding must halt AND reader must auto-release after 300ms idle timeout!
    player.set_paused(true);
    std::thread::sleep(Duration::from_millis(80));
    let paused_count = player.decoded_frames();
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(
        player.decoded_frames(),
        paused_count,
        "VideoPlayer must decode 0 frames while hidden/paused"
    );
    assert!(
        !player.is_reader_loaded() && player.reader_release_count() >= 1,
        "IMFSourceReader should release after idle timeout while hidden"
    );

    // Resume (simulating window re-open): reader transparently re-opens and decoding resumes!
    player.set_paused(false);
    let resume_deadline = Instant::now() + Duration::from_secs(3);
    while player.decoded_frames() <= paused_count + 2 && Instant::now() < resume_deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(player.is_reader_loaded());
    assert!(player.decoded_frames() > paused_count + 2);
}
