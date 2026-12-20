use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::Sender;
use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, Rgba, RgbaImage};
use lp_core::config::ThemeProfile;
use lp_platform::media::generate_test_mp4;
use lp_platform::system::{memory_stats, process_cpu_time_us};
use lp_render::Renderer;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};

use super::{PopupCaptureKind, SelfTestCmd, SelfTestPreset};
use crate::app::popups::PopupsManager;
use crate::app::{LaunchPadApp, UserEvent};
use crate::ui::icon_appearance::IconAppearanceDialogState;
use crate::ui::theme_center::ThemeScope;
use crate::widgets::color_picker::HsvColorPickerState;

#[derive(Debug, Clone, Copy)]
pub(crate) enum ThemeCenterShotKind {
    GlobalSolid,
    GlobalFrosted,
    CategorySolid,
    CategoryFrosted,
    ShadowDirectionModal,
    HsvColorPickerModal,
}

#[derive(Debug, Clone)]
pub(crate) struct MediaStatusSnapshot {
    pub(crate) loaded: bool,
    pub(crate) video_decoded: u64,
    pub(crate) video_gpu: bool,
    pub(crate) video_res: Option<(u32, u32)>,
    pub(crate) gif_progress: Option<u64>,
}

pub(super) fn synthesize_selftest_wallpaper_png(path: &Path) -> anyhow::Result<()> {
    let (w, h) = (960u32, 680u32);
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        let yf = y as f32 / h as f32;
        for x in 0..w {
            let xf = x as f32 / w as f32;
            let wave = ((xf * 7.5 + yf * 4.0).sin() * 0.5 + 0.5) * 48.0;
            let r = (36.0 + xf * 115.0 + wave * 0.6).clamp(0.0, 255.0) as u8;
            let g = (78.0 + (1.0 - yf) * 112.0 + wave * 0.8).clamp(0.0, 255.0) as u8;
            let b = (148.0 + yf * 86.0).clamp(0.0, 255.0) as u8;
            img.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    img.save(path)?;
    Ok(())
}

pub(super) fn synthesize_selftest_animated_gif(path: &Path) -> anyhow::Result<()> {
    let (w, h, frames) = (480u32, 340u32, 10usize);
    let file = File::create(path)?;
    let mut encoder = GifEncoder::new(file);
    encoder.set_repeat(Repeat::Infinite)?;
    for f in 0..frames {
        let mut img = RgbaImage::new(w, h);
        let band_center = ((f * (w as usize)) / frames) as i32;
        for y in 0..h {
            for x in 0..w {
                let dist = ((x as i32) - band_center).abs();
                let highlight = (90 - dist).max(0) as u8;
                let r = (28u16 + (x * 90 / w) as u16 + u16::from(highlight)).min(255) as u8;
                let g = (92u16 + (y * 95 / h) as u16 + u16::from(highlight / 2)).min(255) as u8;
                let b = (135u16 + ((f as u16) * 10)).min(255) as u8;
                img.put_pixel(x, y, Rgba([r, g, b, 255]));
            }
        }
        let frame = Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(70, 1));
        encoder.encode_frame(frame)?;
    }
    Ok(())
}

impl PopupsManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn selftest_capture_theme_center(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        shot: ThemeCenterShotKind,
        bg_hint_path: Option<&Path>,
        out_path: &Path,
    ) -> anyhow::Result<()> {
        // Prepare showcase category override on "常用" when testing Category scope
        let first_cat_id = app.state.config.categories.first().map(|c| c.id.clone());
        if matches!(
            shot,
            ThemeCenterShotKind::CategorySolid | ThemeCenterShotKind::CategoryFrosted
        ) && let Some(cat) = app.state.config.categories.first_mut()
        {
            let mut ov = lp_core::theme::presets()[2].clone(); // 海盐
            ov.override_colors = true;
            ov.override_background = false;
            ov.override_material = Some(true);
            ov.material = if matches!(shot, ThemeCenterShotKind::CategoryFrosted) {
                "Frosted".to_string()
            } else {
                "Solid".to_string()
            };
            cat.theme_override = Some(ov);
        }

        let init_cat = match shot {
            ThemeCenterShotKind::CategorySolid | ThemeCenterShotKind::CategoryFrosted => {
                first_cat_id.as_deref()
            }
            _ => None,
        };

        self.close_theme_center();
        self.open_theme_center(event_loop, renderer, app, proxy, init_cat, None)?;

        if let Some(tc) = self.theme_center.as_mut() {
            if let Some(bgp) = bg_hint_path {
                tc.state.draft.background_path = Some(bgp.to_string_lossy().to_string());
            }
            match shot {
                ThemeCenterShotKind::GlobalSolid => {
                    tc.state
                        .load_scope(&app.state.config, ThemeScope::Global, false);
                    tc.state.select_material("Solid", &app.state.config, false);
                }
                ThemeCenterShotKind::GlobalFrosted => {
                    tc.state
                        .load_scope(&app.state.config, ThemeScope::Global, false);
                    if let Some(bgp) = bg_hint_path {
                        tc.state.draft.background_path = Some(bgp.to_string_lossy().to_string());
                    }
                    tc.state
                        .select_material("Frosted", &app.state.config, false);
                    tc.state.draft.glass_blur_strength = 0.7;
                    tc.state.draft.glass_color_depth = 0.7;
                }
                ThemeCenterShotKind::CategorySolid => {
                    tc.state.select_material("Solid", &app.state.config, false);
                }
                ThemeCenterShotKind::CategoryFrosted => {
                    if let Some(bgp) = bg_hint_path {
                        tc.state.draft.background_path = Some(bgp.to_string_lossy().to_string());
                    }
                    tc.state
                        .select_material("Frosted", &app.state.config, false);
                }
                ThemeCenterShotKind::ShadowDirectionModal => {
                    tc.state.select_material("Solid", &app.state.config, false);
                    let mut prof = tc.state.effective_profile(&app.state.config, false);
                    prof.icon_background = "#FFFFFF".to_string();
                    prof.icon_opacity = 0.82;
                    prof.icon_border_mode = "Shadow".to_string();
                    prof.icon_shadow_direction = 310.0;
                    prof.icon_shadow_depth = 4.5;
                    prof.icon_shadow_strength = 0.52;
                    let mut dlg =
                        IconAppearanceDialogState::new_for_theme(prof, &app.state.config.icon_size);
                    dlg.open_shadow_subdialog();
                    tc.state.icon_appearance_dialog = Some(dlg);
                }
                ThemeCenterShotKind::HsvColorPickerModal => {
                    tc.state.select_material("Solid", &app.state.config, false);
                    tc.state.color_picker =
                        Some(HsvColorPickerState::new("强调色", "Accent", "#2E6D99"));
                }
            }
        }

        // Warm-up layout pass + capture pass
        let _ = self.render_theme_center(Some(event_loop), renderer, app, None)?;
        let _ = self.render_theme_center(Some(event_loop), renderer, app, Some(out_path))?;
        self.close_theme_center();
        Ok(())
    }
}

pub(super) fn run_m5_selftest_sequence(
    out_dir: &Path,
    tx: &Sender<SelfTestCmd>,
    proxy_bg: &EventLoopProxy<UserEvent>,
    ui_ref: &Arc<AtomicU64>,
    hide_gen_ref: &Arc<AtomicU64>,
) {
    let send_preset = |preset: SelfTestPreset| {
        let (atx, arx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::ApplyPreset { preset, ack: atx });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        let _ = arx.recv_timeout(Duration::from_secs(6));
    };
    let capture = |filename: &str, label: &str| {
        let (atx, arx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::CaptureNamed {
            filename: filename.to_string(),
            label: label.to_string(),
            ack: atx,
        });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        let _ = arx.recv_timeout(Duration::from_secs(6));
    };
    let capture_popup = |kind: PopupCaptureKind, filename: &str, label: &str| {
        let (atx, arx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::CapturePopup {
            kind,
            filename: filename.to_string(),
            label: label.to_string(),
            ack: atx,
        });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        let _ = arx.recv_timeout(Duration::from_secs(6));
    };
    let note = |line: String| {
        let (ntx, nrx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::RecordNote { line, ack: ntx });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        let _ = nrx.recv_timeout(Duration::from_secs(3));
    };
    let query_media = || -> MediaStatusSnapshot {
        let (mtx, mrx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::QueryMediaStatus { ack: mtx });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        mrx.recv_timeout(Duration::from_secs(3))
            .unwrap_or(MediaStatusSnapshot {
                loaded: false,
                video_decoded: 0,
                video_gpu: false,
                video_res: None,
                gif_progress: None,
            })
    };
    let show_main_now = || {
        let (stx, srx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::ShowNow { ack: stx });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        let _ = srx.recv_timeout(Duration::from_secs(3));
    };
    let hide_main_now = || {
        let prev_gen = hide_gen_ref.load(Ordering::Acquire);
        let (htx, hrx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::HideNow { ack: htx });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        let _ = hrx.recv_timeout(Duration::from_secs(3));
        let start = std::time::Instant::now();
        while hide_gen_ref.load(Ordering::Acquire) == prev_gen
            && start.elapsed() < Duration::from_secs(3)
        {
            std::thread::sleep(Duration::from_millis(30));
        }
    };

    let media_dir = out_dir.join("m5_assets");
    let _ = std::fs::create_dir_all(&media_dir);
    let wall_png = media_dir.join("m5_wallpaper.png");
    let anim_gif = media_dir.join("m5_animated.gif");
    let video_1080p = media_dir.join("m5_1080p_bg.mp4");

    let _ = synthesize_selftest_wallpaper_png(&wall_png);
    let _ = synthesize_selftest_animated_gif(&anim_gif);
    let mp4_ok = generate_test_mp4(&video_1080p, 1920, 1080, 30, 60).is_ok();
    note(format!("m5_synth_1080p_mp4_ok={mp4_ok}"));

    // 1. Theme Center popup captures (Global/Category × Solid/Frosted + Shadow Sun + HSV Picker)
    let hint_bg: Option<PathBuf> = wall_png.is_file().then(|| wall_png.clone());
    for (shot, fname, lbl) in [
        (
            ThemeCenterShotKind::GlobalSolid,
            "m5_theme_center_global_solid.png",
            "screenshot_m5_tc_global_solid",
        ),
        (
            ThemeCenterShotKind::GlobalFrosted,
            "m5_theme_center_global_frosted.png",
            "screenshot_m5_tc_global_frosted",
        ),
        (
            ThemeCenterShotKind::CategorySolid,
            "m5_theme_center_category_solid.png",
            "screenshot_m5_tc_category_solid",
        ),
        (
            ThemeCenterShotKind::CategoryFrosted,
            "m5_theme_center_category_frosted.png",
            "screenshot_m5_tc_category_frosted",
        ),
        (
            ThemeCenterShotKind::ShadowDirectionModal,
            "m5_shadow_direction_dialog.png",
            "screenshot_m5_shadow_dialog",
        ),
        (
            ThemeCenterShotKind::HsvColorPickerModal,
            "m5_hsv_color_picker.png",
            "screenshot_m5_hsv_picker",
        ),
    ] {
        capture_popup(
            PopupCaptureKind::ThemeCenter {
                shot,
                bg_hint: hint_bg.clone(),
            },
            fname,
            lbl,
        );
    }

    // 2. Six built-in color presets on Main Window
    let preset_slugs = [
        "cloud_white",
        "midnight",
        "sea_salt",
        "moss_green",
        "dusk_purple",
        "rose",
    ];
    for (idx, preset) in lp_core::theme::presets().iter().enumerate() {
        let mut p = preset.clone();
        p.material = "Solid".to_string();
        send_preset(SelfTestPreset::ApplyGlobalTheme(Box::new(p)));
        std::thread::sleep(Duration::from_millis(120));
        let slug = preset_slugs.get(idx).copied().unwrap_or("preset");
        capture(
            &format!("m5_preset_{idx}_{slug}.png"),
            &format!("screenshot_m5_preset_{slug}"),
        );
    }

    // 3. Three icon border modes (None / Shadow / Line) on Main Window
    for (mode, slug) in [("None", "none"), ("Shadow", "shadow"), ("Line", "line")] {
        let mut p = lp_core::theme::presets()[2].clone(); // 海盐 light backdrop makes borders & shadows pop clearly
        p.material = "Solid".to_string();
        p.icon_background = "#FFFFFF".to_string();
        p.icon_opacity = 0.85;
        p.icon_border_mode = mode.to_string();
        p.icon_shadow_direction = 310.0;
        p.icon_shadow_depth = 4.5;
        p.icon_shadow_strength = 0.55;
        p.icon_border_color = "#28648E".to_string();
        p.icon_border_width = 2.0;
        send_preset(SelfTestPreset::ApplyGlobalTheme(Box::new(p)));
        std::thread::sleep(Duration::from_millis(120));
        capture(
            &format!("m5_border_{slug}.png"),
            &format!("screenshot_m5_border_{slug}"),
        );
    }

    // 4. Static Image Background + BackgroundDim (38%)
    if wall_png.is_file() {
        let mut p = lp_core::theme::presets()[1].clone();
        p.material = "Solid".to_string();
        p.background_path = Some(wall_png.to_string_lossy().to_string());
        p.background_dim = 0.38;
        send_preset(SelfTestPreset::ApplyGlobalTheme(Box::new(p)));
        let wait = std::time::Instant::now();
        while !query_media().loaded && wait.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(30));
        }
        std::thread::sleep(Duration::from_millis(80));
        capture("m5_bg_image_dim.png", "screenshot_m5_bg_image_dim");
    }

    // 5. GIF Background playback, frame capture, CPU/memory & pause-on-hide verification
    if anim_gif.is_file() {
        let mut p = lp_core::theme::presets()[1].clone();
        p.material = "Solid".to_string();
        p.background_path = Some(anim_gif.to_string_lossy().to_string());
        p.background_dim = 0.28;
        send_preset(SelfTestPreset::ApplyGlobalTheme(Box::new(p)));
        let wait = std::time::Instant::now();
        while !query_media().loaded && wait.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(30));
        }

        let cpu_g0 = process_cpu_time_us();
        let ui_g0 = ui_ref.load(Ordering::Acquire);
        std::thread::sleep(Duration::from_millis(1500));
        let cpu_g1 = process_cpu_time_us();
        let ui_g1 = ui_ref.load(Ordering::Acquire);
        let gif_mem = memory_stats();
        let gif_snap = query_media();
        capture("m5_bg_gif_frame.png", "screenshot_m5_bg_gif_frame");

        hide_main_now();
        std::thread::sleep(Duration::from_millis(250));
        let cpu_gh0 = process_cpu_time_us();
        let ui_gh0 = ui_ref.load(Ordering::Acquire);
        std::thread::sleep(Duration::from_millis(1500));
        let cpu_gh1 = process_cpu_time_us();
        let ui_gh1 = ui_ref.load(Ordering::Acquire);

        note(format!(
            "m5_gif_play_1500ms: cpu_us={} ui_frames={} active_frame={:?} PrivateUsage={:.2} MB PrivateWS={:.2} MB",
            cpu_g1.saturating_sub(cpu_g0),
            ui_g1.saturating_sub(ui_g0),
            gif_snap.gif_progress,
            gif_mem.private_usage as f64 / 1048576.0,
            gif_mem.private_working_set as f64 / 1048576.0
        ));
        note(format!(
            "m5_gif_hidden_1500ms: cpu_us={} ui_delta={}",
            cpu_gh1.saturating_sub(cpu_gh0),
            ui_gh1.saturating_sub(ui_gh0)
        ));
        show_main_now();
        std::thread::sleep(Duration::from_millis(150));
    }

    // 6. 1080p MP4 Background playback, frame capture, CPU/memory delta & hidden decoder halt proof
    if mp4_ok && video_1080p.is_file() {
        let solid_base = ThemeProfile {
            material: "Solid".to_string(),
            ..ThemeProfile::default()
        };
        send_preset(SelfTestPreset::ApplyGlobalTheme(Box::new(solid_base)));
        std::thread::sleep(Duration::from_millis(200));
        let base_mem = memory_stats();

        let mut p = lp_core::theme::presets()[1].clone();
        p.material = "Solid".to_string();
        p.background_path = Some(video_1080p.to_string_lossy().to_string());
        p.background_dim = 0.25;
        send_preset(SelfTestPreset::ApplyGlobalTheme(Box::new(p)));

        let wait = std::time::Instant::now();
        while !query_media().loaded && wait.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(30));
        }
        std::thread::sleep(Duration::from_millis(180));

        let snap0 = query_media();
        let cpu_v0 = process_cpu_time_us();
        let ui_v0 = ui_ref.load(Ordering::Acquire);
        std::thread::sleep(Duration::from_secs(2));
        let cpu_v1 = process_cpu_time_us();
        let ui_v1 = ui_ref.load(Ordering::Acquire);
        let snap1 = query_media();
        let vid_mem = memory_stats();

        capture("m5_bg_video_frame.png", "screenshot_m5_bg_video_frame");

        // Hide window while 1080p video background stays configured -> wait for 2s WS trim, then prove 0 decoded frames & 0 CPU!
        hide_main_now();
        std::thread::sleep(Duration::from_millis(2350));
        let hidden_vid_mem = memory_stats();
        let snap_h0 = query_media();
        let cpu_vh0 = process_cpu_time_us();
        let ui_vh0 = ui_ref.load(Ordering::Acquire);
        std::thread::sleep(Duration::from_secs(2));
        let cpu_vh1 = process_cpu_time_us();
        let ui_vh1 = ui_ref.load(Ordering::Acquire);
        let snap_h1 = query_media();

        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let play_cpu_us = cpu_v1.saturating_sub(cpu_v0);
        let single_core_pct = (play_cpu_us as f64 / 2_000_000.0) * 100.0;
        let total_sys_pct = single_core_pct / (cores as f64);
        let priv_usage_delta_mb =
            (vid_mem.private_usage as f64 - base_mem.private_usage as f64) / 1048576.0;
        let priv_ws_delta_mb =
            (vid_mem.private_working_set as f64 - base_mem.private_working_set as f64) / 1048576.0;

        note(format!(
            "m5_video_1080p_baseline_mem: PrivateUsage={:.2} MB WorkingSet={:.2} MB PrivateWS={:.2} MB",
            base_mem.private_usage as f64 / 1048576.0,
            base_mem.working_set as f64 / 1048576.0,
            base_mem.private_working_set as f64 / 1048576.0
        ));
        note(format!(
            "m5_video_1080p_play_2s: cpu_us={} single_core_pct={:.2}% system_pct={:.2}% (cores={}) decoded_delta={} ui_frames={} scaled_res={:?} gpu={} PrivateUsage={:.2} MB (delta {:+.2} MB) PrivateWS={:.2} MB (delta {:+.2} MB)",
            play_cpu_us,
            single_core_pct,
            total_sys_pct,
            cores,
            snap1.video_decoded.saturating_sub(snap0.video_decoded),
            ui_v1.saturating_sub(ui_v0),
            snap1.video_res,
            snap1.video_gpu,
            vid_mem.private_usage as f64 / 1048576.0,
            priv_usage_delta_mb,
            vid_mem.private_working_set as f64 / 1048576.0,
            priv_ws_delta_mb
        ));
        note(format!(
            "m5_video_1080p_hidden_2s: cpu_us={} decoded_delta={} ui_delta={} PrivateUsage={:.2} MB WorkingSet={:.2} MB PrivateWS={:.2} MB",
            cpu_vh1.saturating_sub(cpu_vh0),
            snap_h1.video_decoded.saturating_sub(snap_h0.video_decoded),
            ui_vh1.saturating_sub(ui_vh0),
            hidden_vid_mem.private_usage as f64 / 1048576.0,
            hidden_vid_mem.working_set as f64 / 1048576.0,
            hidden_vid_mem.private_working_set as f64 / 1048576.0
        ));

        show_main_now();
        std::thread::sleep(Duration::from_millis(150));
    }
}
