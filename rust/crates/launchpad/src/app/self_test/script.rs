use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use egui::Pos2;
use lp_platform::system::{memory_stats, process_cpu_time_us};
use winit::event_loop::EventLoopProxy;

use super::{PopupCaptureKind, SelfTestCmd, SelfTestDragLayout, SelfTestPreset};
use crate::app::{LaunchPadApp, UserEvent};
use crate::ui::settings::SettingsPage;

impl LaunchPadApp {
    pub(crate) fn maybe_start_self_test(&mut self, proxy: &EventLoopProxy<UserEvent>) {
        let Some(st) = self.self_test.as_mut() else {
            return;
        };
        if let Some(t) = st.wake_start.take() {
            st.report_lines.lock().push(format!(
                "wake_frame_ms={:.3}",
                t.elapsed().as_secs_f64() * 1000.
            ));
        }
        if st.first_frame_ms.is_none() {
            st.first_frame_ms = Some(st.started.elapsed().as_secs_f64() * 1000.0);
        }
        if st.phase == 0 && !self.anim.is_active() && self.visible_logical {
            st.phase = 1;
            let tx = st.tx.clone();
            let proxy_bg = proxy.clone();
            let ui_ref = Arc::clone(&st.ui_count_ref);
            let idle_out = Arc::clone(&st.idle_delta_visible);
            let out_dir = st.out_dir.clone();
            let hide_gen_ref = Arc::clone(&self.hide_gen);
            let report_lines = Arc::clone(&st.report_lines);

            std::thread::Builder::new()
                .name("lp-selftest".to_string())
                .spawn(move || {
                    let send_preset = |preset: SelfTestPreset| {
                        let (atx, arx) = crossbeam_channel::bounded(1);
                        let _ = tx.send(SelfTestCmd::ApplyPreset { preset, ack: atx });
                        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                        let _ = arx.recv_timeout(Duration::from_secs(5));
                    };
                    let capture = |filename: &str, label: &str| {
                        let (atx, arx) = crossbeam_channel::bounded(1);
                        let _ = tx.send(SelfTestCmd::CaptureNamed {
                            filename: filename.to_string(),
                            label: label.to_string(),
                            ack: atx,
                        });
                        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                        let _ = arx.recv_timeout(Duration::from_secs(5));
                    };

                    let search_cases=||{
                        let disk=lp_platform::paths::local_dir().join("SearchFixture");
                        let _=std::fs::create_dir_all(disk.join("记事本归档"));
                        for name in ["记事本.txt","记事本使用说明.md","团队记事本.csv","记事本归档/计划.txt","记事本归档/周报.html"]{
                            let _=std::fs::write(disk.join(name),"LaunchPad 文件搜索验证");
                        }
                        send_preset(SelfTestPreset::ShowcaseLight);
                        send_preset(SelfTestPreset::M8Files(disk));
                        capture("m8_indexing.png","m8_indexing");
                        std::thread::sleep(Duration::from_millis(1400));
                        capture("m8_results.png","m8_results");
                        send_preset(SelfTestPreset::ShowcaseLight);
                    };
                    if std::env::var_os("LAUNCHPAD_SELF_TEST_M8_ONLY").is_some(){
                        search_cases();
                        let _=std::fs::write(out_dir.join("selftest_report.txt"),report_lines.lock().join("\n"));
                        let _=tx.send(SelfTestCmd::FinishAndQuit);
                        let _=proxy_bg.send_event(UserEvent::SelfTestWake);
                        return;
                    }
                    if std::env::var_os("LAUNCHPAD_SELF_TEST_M5_ONLY").is_some(){
                        super::m5_cases::run_m5_selftest_sequence(&out_dir,&tx,&proxy_bg,&ui_ref,&hide_gen_ref);
                        let _=std::fs::write(out_dir.join("selftest_report.txt"),report_lines.lock().join("\n"));
                        let _=tx.send(SelfTestCmd::FinishAndQuit);
                        let _=proxy_bg.send_event(UserEvent::SelfTestWake);
                        return;
                    }
                    if std::env::var_os("LAUNCHPAD_SELF_TEST_M7_ONLY").is_some(){
                        super::m7_cases::run(&tx,&proxy_bg);
                        let _=std::fs::create_dir_all(&out_dir);
                        let _=std::fs::write(out_dir.join("selftest_report.txt"),report_lines.lock().join("\n"));
                        let _=tx.send(SelfTestCmd::FinishAndQuit);
                        let _=proxy_bg.send_event(UserEvent::SelfTestWake);
                        return;
                    }
                    let send_ev = |event: egui::Event| {
                        let (atx, arx) = crossbeam_channel::bounded(1);
                        let _ = tx.send(SelfTestCmd::InjectEvent {
                            event,
                            ack: Some(atx),
                        });
                        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                        arx.recv_timeout(Duration::from_secs(2)).unwrap_or(0.0)
                    };
                    let query_layout = || -> SelfTestDragLayout {
                        let (atx, arx) = crossbeam_channel::bounded(1);
                        let _ = tx.send(SelfTestCmd::QueryDragLayout { ack: atx });
                        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                        arx.recv_timeout(Duration::from_secs(3))
                            .unwrap_or(SelfTestDragLayout {
                                tile_rects: Vec::new(),
                                folder_tile_centers: Vec::new(),
                                folder_open: false,
                                reorder_matched: false,
                                merge_active: false,
                                entry_count: 0,
                                first_folder_item_count: 0,
                            })
                    };
                    let perf=std::env::var_os("LAUNCHPAD_PERF_COUNT").is_some();
                    if !perf{
                    // 1) Initial visible idle measurement (M1b verification)
                    std::thread::sleep(Duration::from_millis(900));
                    let ui_idle_start = ui_ref.load(Ordering::Acquire);
                    std::thread::sleep(Duration::from_secs(2));
                    let ui_idle_end = ui_ref.load(Ordering::Acquire);
                    idle_out.store(ui_idle_end.saturating_sub(ui_idle_start), Ordering::Release);

                    let (ack_tx, ack_rx) = crossbeam_channel::bounded(1);
                    let _ = tx.send(SelfTestCmd::CaptureVisible { ack: ack_tx });
                    let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                    let _ = ack_rx.recv_timeout(Duration::from_secs(5));

                    let (resize_tx, resize_rx) = crossbeam_channel::bounded(1);
                    let _ = tx.send(SelfTestCmd::ResizeWindow { ack: resize_tx });
                    let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                    let _ = resize_rx.recv_timeout(Duration::from_secs(3));
                    std::thread::sleep(Duration::from_millis(250));

                    let (hide_ack_tx, hide_ack_rx) = crossbeam_channel::bounded(1);
                    let _ = tx.send(SelfTestCmd::CaptureResizedAndHide { ack: hide_ack_tx });
                    let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                    let _ = hide_ack_rx.recv_timeout(Duration::from_secs(5));

                    // 2) Light showcase captures
                    send_preset(SelfTestPreset::ShowcaseLight);
                    std::thread::sleep(Duration::from_millis(500));
                    capture("m2_light_all.png", "screenshot_light_all");
                    send_preset(SelfTestPreset::SelectCategory(Some("常用".to_string())));
                    std::thread::sleep(Duration::from_millis(120));
                    capture("m2_light_category.png", "screenshot_light_category");
                    send_preset(SelfTestPreset::SelectCategory(None));
                    search_cases();
                    send_preset(SelfTestPreset::SetSearch("notepad".to_string()));
                    std::thread::sleep(Duration::from_millis(120));
                    capture("m2_light_search.png", "screenshot_light_search");
                    send_preset(SelfTestPreset::OpenDemoFolder);
                    std::thread::sleep(Duration::from_millis(120));
                    capture("m2_light_folder.png", "screenshot_light_folder");
                    send_preset(SelfTestPreset::OpenDemoContextMenu);
                    std::thread::sleep(Duration::from_millis(120));
                    capture("m2_light_menu.png", "screenshot_light_menu");
                    send_preset(SelfTestPreset::CloseOverlays);

                    // 3) Dark showcase captures
                    send_preset(SelfTestPreset::ShowcaseDark);
                    std::thread::sleep(Duration::from_millis(500));
                    capture("m2_dark_all.png", "screenshot_dark_all");
                    send_preset(SelfTestPreset::SelectCategory(Some("常用".to_string())));
                    std::thread::sleep(Duration::from_millis(120));
                    capture("m2_dark_category.png", "screenshot_dark_category");
                    send_preset(SelfTestPreset::SelectCategory(None));
                    send_preset(SelfTestPreset::SetSearch("notepad".to_string()));
                    std::thread::sleep(Duration::from_millis(120));
                    capture("m2_dark_search.png", "screenshot_dark_search");
                    send_preset(SelfTestPreset::OpenDemoFolder);
                    std::thread::sleep(Duration::from_millis(120));
                    capture("m2_dark_folder.png", "screenshot_dark_folder");
                    send_preset(SelfTestPreset::OpenDemoContextMenu);
                    std::thread::sleep(Duration::from_millis(120));
                    capture("m2_dark_menu.png", "screenshot_dark_menu");
                    send_preset(SelfTestPreset::CloseOverlays);

                    // 3b) M3 scripted drag replay (reorder -> merge preview -> hover-open folder -> drop)


                    send_preset(SelfTestPreset::ShowcaseDrag);
                    std::thread::sleep(Duration::from_millis(350));
                    let drag_layout = query_layout();
                    let note = |line: String| {
                        let (ntx, nrx) = crossbeam_channel::bounded(1);
                        let _ = tx.send(SelfTestCmd::RecordNote { line, ack: ntx });
                        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                        let _ = nrx.recv_timeout(Duration::from_secs(2));
                    };
                    if drag_layout.tile_rects.len() >= 5 {
                        let t0_r = drag_layout.tile_rects[0];
                        let t2_r = drag_layout.tile_rects[2];
                        let t3_r = drag_layout.tile_rects[3];
                        let t4_r = drag_layout.tile_rects[4];
                        let start_p = t4_r.center();

                        send_ev(egui::Event::PointerMoved(start_p));
                        send_ev(egui::Event::PointerButton {
                            pos: start_p,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: egui::Modifiers::NONE,
                        });
                        let p_thresh = Pos2::new(start_p.x - 16.0, start_p.y);
                        send_ev(egui::Event::PointerMoved(p_thresh));
                        let p_reorder = Pos2::new(t2_r.left() + 8.0, t2_r.center().y);
                        send_ev(egui::Event::PointerMoved(Pos2::new(
                            (p_thresh.x + p_reorder.x) * 0.5,
                            p_reorder.y,
                        )));
                        send_ev(egui::Event::PointerMoved(p_reorder));
                        std::thread::sleep(Duration::from_millis(120));
                        let reorder_layout = query_layout();
                        capture("m3_drag_reorder.png", "screenshot_drag_reorder");

                        let p_merge =
                            Pos2::new(t3_r.left() + t3_r.width() * 0.66, t3_r.top() + 34.0);
                        send_ev(egui::Event::PointerMoved(p_merge));
                        std::thread::sleep(Duration::from_millis(680));
                        let merge_layout = query_layout();
                        capture("m3_drag_merge.png", "screenshot_drag_merge");

                        let p_folder = t0_r.center();
                        send_ev(egui::Event::PointerMoved(Pos2::new(
                            (p_merge.x + p_folder.x) * 0.5,
                            p_folder.y,
                        )));
                        send_ev(egui::Event::PointerMoved(p_folder));
                        std::thread::sleep(Duration::from_millis(950));
                        let open_layout = query_layout();
                        let drop_pt = open_layout
                            .folder_tile_centers
                            .get(1)
                            .copied()
                            .unwrap_or(Pos2::new(450.0, 320.0));
                        send_ev(egui::Event::PointerMoved(drop_pt));
                        std::thread::sleep(Duration::from_millis(160));
                        capture("m3_drag_folder_open.png", "screenshot_drag_folder_open");

                        send_ev(egui::Event::PointerButton {
                            pos: drop_pt,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: egui::Modifiers::NONE,
                        });
                        std::thread::sleep(Duration::from_millis(320));
                        capture("m3_drag_dropped.png", "screenshot_drag_dropped");
                        let after_layout = query_layout();
                        let verified = reorder_layout.reorder_matched
                            && merge_layout.merge_active
                            && open_layout.folder_open
                            && after_layout.first_folder_item_count
                                > drag_layout.first_folder_item_count
                            && after_layout.entry_count + 1 == drag_layout.entry_count;
                        note(format!(
                            "m3_drag_drop_verified={verified} reorder_ok={} merge_ok={} folder_hover_opened={} before_entries={} after_entries={} folder_items={}",
                            reorder_layout.reorder_matched,
                            merge_layout.merge_active,
                            open_layout.folder_open,
                            drag_layout.entry_count,
                            after_layout.entry_count,
                            after_layout.first_folder_item_count
                        ));
                    }

                    let capture_popup = |kind: PopupCaptureKind, filename: &str, label: &str| {
                        let (atx, arx) = crossbeam_channel::bounded(1);
                        let _ = tx.send(SelfTestCmd::CapturePopup {
                            kind,
                            filename: filename.to_string(),
                            label: label.to_string(),
                            ack: atx,
                        });
                        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                        let _ = arx.recv_timeout(Duration::from_secs(5));
                    };

                    let pages = [
                        (SettingsPage::General, "general"),
                        (SettingsPage::Hotkey, "hotkey"),
                        (SettingsPage::Appearance, "appearance"),
                        (SettingsPage::Manage, "manage"),
                        (SettingsPage::Backup, "backup"),
                        (SettingsPage::Plugins, "plugins"),
                        (SettingsPage::About, "about"),
                    ];
                    for (page, slug) in pages {
                        capture_popup(
                            PopupCaptureKind::Settings {
                                theme: "Light",
                                lang: "zh-CN",
                                page,
                            },
                            &format!("m4_settings_light_{slug}.png"),
                            &format!("screenshot_m4_settings_light_{slug}"),
                        );
                    }
                    for (page, slug) in pages {
                        capture_popup(
                            PopupCaptureKind::Settings {
                                theme: "Dark",
                                lang: "zh-CN",
                                page,
                            },
                            &format!("m4_settings_dark_{slug}.png"),
                            &format!("screenshot_m4_settings_dark_{slug}"),
                        );
                    }
                    capture_popup(
                        PopupCaptureKind::Settings {
                            theme: "Light",
                            lang: "en-US",
                            page: SettingsPage::General,
                        },
                        "m4_settings_en_general.png",
                        "screenshot_m4_settings_en_general",
                    );
                    capture_popup(
                        PopupCaptureKind::HotkeyDialog { theme: "Light" },
                        "m4_hotkey_dialog.png",
                        "screenshot_m4_hotkey_dialog",
                    );
                    capture_popup(
                        PopupCaptureKind::OnboardingStep1,
                        "m4_onboarding_step1.png",
                        "screenshot_m4_onboarding_step1",
                    );
                    capture_popup(
                        PopupCaptureKind::TrayMenu { theme: "Light" },
                        "m4_tray_menu_light.png",
                        "screenshot_m4_tray_menu_light",
                    );
                    capture_popup(
                        PopupCaptureKind::TrayMenu { theme: "Dark" },
                        "m4_tray_menu_dark.png",
                        "screenshot_m4_tray_menu_dark",
                    );

                    // 3d) M5 Theme Center, Presets, Media (Image/GIF/1080p MP4), Border Modes & Shadow Sun Dialog
                    super::m5_cases::run_m5_selftest_sequence(
                        &out_dir,
                        &tx,
                        &proxy_bg,
                        &ui_ref,
                        &hide_gen_ref,
                    );

                    // 3e) M6 Plugin dock, host panel, plugin settings (v1 card), import confirm, declarative icon hover
                    super::m6_cases::run_m6_selftest_sequence(&out_dir, &tx, &proxy_bg);

                    }else{
                        std::thread::sleep(Duration::from_secs(1));
                        let start=ui_ref.load(Ordering::Acquire);
                        std::thread::sleep(Duration::from_secs(5));
                        let idle=ui_ref.load(Ordering::Acquire).saturating_sub(start);
                        report_lines.lock().push(format!("idle_5s={idle}"));
                        let (ack,done)=crossbeam_channel::bounded(1);
                        let _=tx.send(SelfTestCmd::CaptureVisible{ack});
                        let _=proxy_bg.send_event(UserEvent::SelfTestWake);
                        let _=done.recv_timeout(Duration::from_secs(4));
                    }
                    // 4) 5000-entry drag CPU benchmark (M3 §5.3)
                    send_preset(SelfTestPreset::Load5kDragBenchmark);
                    std::thread::sleep(Duration::from_millis(350));
                    let b5k_layout = query_layout();
                    let mut drag_samples_ms = Vec::with_capacity(40);
                    if b5k_layout.tile_rects.len() >= 5 {
                        let origin_p = b5k_layout.tile_rects[0].center();
                        send_ev(egui::Event::PointerMoved(origin_p));
                        send_ev(egui::Event::PointerButton {
                            pos: origin_p,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: egui::Modifiers::NONE,
                        });
                        let _ = send_ev(egui::Event::PointerMoved(Pos2::new(
                            origin_p.x + 14.0,
                            origin_p.y,
                        )));
                        for step in 0..40usize {
                            let col = step % 8;
                            let row = (step / 8) % 4;
                            let target = Pos2::new(
                                b5k_layout.tile_rects[0].left() + (col as f32) * 82.0 + 14.0,
                                b5k_layout.tile_rects[0].top() + (row as f32) * 112.0 + 40.0,
                            );
                            let ms = send_ev(egui::Event::PointerMoved(target));
                            drag_samples_ms.push(ms);
                        }
                        let _ = send_ev(egui::Event::Key {
                            key: egui::Key::Escape,
                            physical_key: Some(egui::Key::Escape),
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                    let b5k_after = query_layout();
                    drag_samples_ms.sort_by(f64::total_cmp);
                    let drag_p50_ms = drag_samples_ms
                        .get(drag_samples_ms.len() / 2)
                        .copied()
                        .unwrap_or(0.0);
                    let drag_p95_idx = ((drag_samples_ms.len() * 95) / 100)
                        .min(drag_samples_ms.len().saturating_sub(1));
                    let drag_p95_ms = drag_samples_ms.get(drag_p95_idx).copied().unwrap_or(0.0);
                    let (dtx, drx) = crossbeam_channel::bounded(1);
                    let _ = tx.send(SelfTestCmd::Record5kDragStats {
                        p50_ms: drag_p50_ms,
                        p95_ms: drag_p95_ms,
                        entry_count: b5k_after.entry_count,
                        ack: dtx,
                    });
                    let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                    let _ = drx.recv_timeout(Duration::from_secs(3));

                    // 4b) 5000-entry scroll CPU & visible idle benchmark
                    send_preset(SelfTestPreset::Load5kBenchmark);
                    std::thread::sleep(Duration::from_millis(400));
                    let mut samples_ms = Vec::with_capacity(45);
                    for i in 0..45usize {
                        let (stx, srx) = crossbeam_channel::bounded(1);
                        let _ = tx.send(SelfTestCmd::Scroll5kStep {
                            offset: if std::env::var("LAUNCHPAD_PERF_COUNT").as_deref()==Ok("100"){((i%20) as f32)*24.}else{(i as f32) * 320.0},
                            ack: stx,
                        });
                        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                        if let Ok(ms) = srx.recv_timeout(Duration::from_secs(2)) {
                            samples_ms.push(ms);
                        }
                    }
                    samples_ms.sort_by(f64::total_cmp);
                    let p50_ms = samples_ms.get(samples_ms.len() / 2).copied().unwrap_or(0.0);
                    let p95_idx = ((samples_ms.len() * 95) / 100).min(samples_ms.len().saturating_sub(1));
                    let p95_ms = samples_ms.get(p95_idx).copied().unwrap_or(0.0);

                    std::thread::sleep(Duration::from_millis(400));
                    let b5k_idle_start = ui_ref.load(Ordering::Acquire);
                    std::thread::sleep(Duration::from_secs(2));
                    let b5k_idle_end = ui_ref.load(Ordering::Acquire);
                    let b5k_idle_delta = b5k_idle_end.saturating_sub(b5k_idle_start);

                    let (rtx, rrx) = crossbeam_channel::bounded(1);
                    let _ = tx.send(SelfTestCmd::Record5kStats {
                        p50_ms,
                        p95_ms,
                        idle_delta: b5k_idle_delta,
                        ack: rtx,
                    });
                    let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                    let _ = rrx.recv_timeout(Duration::from_secs(3));

                    // 5) Hide window and measure hidden memory / CPU / idle repaints
                    let prev_hide_gen = hide_gen_ref.load(Ordering::Acquire);
                    let (htx, hrx) = crossbeam_channel::bounded(1);
                    let _ = tx.send(SelfTestCmd::HideNow { ack: htx });
                    let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                    let _ = hrx.recv_timeout(Duration::from_secs(3));

                    let start_wait = Instant::now();
                    while hide_gen_ref.load(Ordering::Acquire) == prev_hide_gen
                        && start_wait.elapsed() < Duration::from_secs(3)
                    {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    std::thread::sleep(Duration::from_millis(2400));

                    let hidden_mem = memory_stats();
                    let ui_hidden_start = ui_ref.load(Ordering::Acquire);
                    let cpu_start = process_cpu_time_us();
                    let seconds=if perf{30}else{3};
                    std::thread::sleep(Duration::from_secs(seconds));
                    let cpu_end = process_cpu_time_us();
                    let ui_hidden_end = ui_ref.load(Ordering::Acquire);

                    {
                        let mut lines = report_lines.lock();
                        lines.push(format!(
                            "hidden_mem: PrivateUsage={:.2} MB WorkingSet={:.2} MB PrivateWS={:.2} MB",
                            hidden_mem.private_usage as f64 / 1048576.0,
                            hidden_mem.working_set as f64 / 1048576.0,
                            hidden_mem.private_working_set as f64 / 1048576.0
                        ));
                        lines.push(format!(
                            "hidden_{seconds}s_cpu_us={}",
                            cpu_end.saturating_sub(cpu_start)
                        ));
                        lines.push(format!(
                            "hidden_{seconds}s_ui_delta={}",
                            ui_hidden_end.saturating_sub(ui_hidden_start)
                        ));
                    }
                    let _ = std::fs::create_dir_all(&out_dir);
                    if perf {
                        let (ack,done)=crossbeam_channel::bounded(1);
                        let _=tx.send(SelfTestCmd::ShowNow{ack});
                        let _=proxy_bg.send_event(UserEvent::SelfTestWake);
                        let _=done.recv_timeout(Duration::from_secs(4));
                        std::thread::sleep(Duration::from_millis(400));
                    }
                    let report = report_lines.lock().join("\n") + "\n";
                    let _ = std::fs::write(out_dir.join("selftest_report.txt"), report);

                    let _ = tx.send(SelfTestCmd::FinishAndQuit);
                    let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
                })
                .ok();
        }
    }
}
