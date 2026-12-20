mod fixtures;
mod m5_cases;
mod m6_cases;
mod m7_cases;
mod script;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{Pos2, Rect, Vec2};
use lp_core::config::AppEntry;
use lp_platform::system::{animations_enabled, memory_stats};
use lp_render::Renderer;
use parking_lot::Mutex;
use winit::dpi::LogicalSize;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::Window;

use self::fixtures::{build_5000_benchmark_config, build_showcase_config};
use self::m5_cases::{MediaStatusSnapshot, ThemeCenterShotKind};
use super::popups::PopupsManager;
use super::runner::AppRunner;
use super::{LaunchPadApp, UserEvent, WINDOW_HEIGHT_DIP, WINDOW_WIDTH_DIP};
use crate::launcher::AppLauncher;
use crate::ui::main_window::MainWindowState;
use crate::ui::menu::build_entry_menu;
use crate::ui::settings::SettingsPage;

pub(crate) enum PopupCaptureKind {
    PagePicker,
    Settings {
        theme: &'static str,
        lang: &'static str,
        page: SettingsPage,
    },
    HotkeyDialog {
        theme: &'static str,
    },
    OnboardingStep1,
    TrayMenu {
        theme: &'static str,
    },
    ThemeCenter {
        shot: ThemeCenterShotKind,
        bg_hint: Option<PathBuf>,
    },
    PluginImportConfirm {
        theme: &'static str,
        package: PathBuf,
    },
}

pub(crate) struct PendingPopupCapture {
    pub(crate) kind: PopupCaptureKind,
    pub(crate) path: PathBuf,
    pub(crate) label: String,
    pub(crate) ack: Sender<()>,
}

pub(crate) struct PendingScreenCapture {
    pub(crate) path: PathBuf,
    pub(crate) ack: Sender<()>,
    pub(crate) report_lines: Arc<Mutex<Vec<String>>>,
}

#[derive(Debug, Clone)]
pub(crate) enum SelfTestPreset {
    ShowcaseLight,
    ShowcaseDark,
    ShowcaseDrag,
    SelectCategory(Option<String>),
    SetSearch(String),
    M8Files(PathBuf),
    OpenDemoFolder,
    OpenDemoContextMenu,
    CloseOverlays,
    ApplyGlobalTheme(Box<lp_core::config::ThemeProfile>),
    Load5kBenchmark,
    Load5kDragBenchmark,
    PrepareM6Plugins,
    M6DockShowcase,
    M6PanelShowcase,
    M6DeclarativeShowcase,
    M6Cleanup,
    M7Desk(&'static str),
    M7Fallback,
}

#[derive(Debug, Clone)]
pub(crate) struct SelfTestDragLayout {
    pub(crate) tile_rects: Vec<Rect>,
    pub(crate) folder_tile_centers: Vec<Pos2>,
    pub(crate) folder_open: bool,
    pub(crate) reorder_matched: bool,
    pub(crate) merge_active: bool,
    pub(crate) entry_count: usize,
    pub(crate) first_folder_item_count: usize,
}

pub(crate) enum SelfTestCmd {
    CaptureVisible {
        ack: Sender<()>,
    },
    ResizeWindow {
        ack: Sender<()>,
    },
    CaptureResizedAndHide {
        ack: Sender<()>,
    },
    ApplyPreset {
        preset: SelfTestPreset,
        ack: Sender<()>,
    },
    CaptureNamed {
        filename: String,
        label: String,
        ack: Sender<()>,
    },
    CapturePopup {
        kind: PopupCaptureKind,
        filename: String,
        label: String,
        ack: Sender<()>,
    },
    InjectEvent {
        event: egui::Event,
        ack: Option<Sender<f64>>,
    },
    QueryDragLayout {
        ack: Sender<SelfTestDragLayout>,
    },
    Scroll5kStep {
        offset: f32,
        ack: Sender<f64>,
    },
    Record5kStats {
        p50_ms: f64,
        p95_ms: f64,
        idle_delta: u64,
        ack: Sender<()>,
    },
    Record5kDragStats {
        p50_ms: f64,
        p95_ms: f64,
        entry_count: usize,
        ack: Sender<()>,
    },
    RecordNote {
        line: String,
        ack: Sender<()>,
    },
    QueryMediaStatus {
        ack: Sender<MediaStatusSnapshot>,
    },
    QueryPage {
        ack: Sender<Option<lp_plugins::pages::browser::PageStatus>>,
    },
    ShowNow {
        ack: Sender<()>,
    },
    HideNow {
        ack: Sender<()>,
    },
    FinishAndQuit,
}

pub(crate) struct SelfTestRunner {
    pub(crate) started: Instant,
    pub(crate) first_frame_ms: Option<f64>,
    pub(super) wake_start: Option<Instant>,
    pub(crate) phase: u8,
    pub(crate) rx: Receiver<SelfTestCmd>,
    pub(crate) tx: Sender<SelfTestCmd>,
    pub(crate) ui_count_ref: Arc<AtomicU64>,
    pub(crate) out_dir: PathBuf,
    pub(crate) idle_delta_visible: Arc<AtomicU64>,
    pub(crate) pending_surface_capture: Option<(PathBuf, Option<Sender<()>>)>,
    pub(crate) pending_popup_captures: Vec<PendingPopupCapture>,
    pub(crate) report_lines: Arc<Mutex<Vec<String>>>,
    pub(crate) measure_next_frame_cpu: Option<Sender<f64>>,
    pub(crate) last_frame_cpu_ms: f64,
}

impl SelfTestRunner {
    pub(crate) fn new(started: Instant, ui_count_ref: Arc<AtomicU64>, is_warp: bool) -> Self {
        let (tx, rx) = unbounded();
        let out_dir = std::env::var_os("LAUNCHPAD_SELF_TEST_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| lp_platform::paths::data_dir().join("selftest"));
        Self {
            started,
            first_frame_ms: None,
            wake_start: None,
            phase: 0,
            rx,
            tx,
            ui_count_ref,
            out_dir,
            idle_delta_visible: Arc::new(AtomicU64::new(0)),
            pending_surface_capture: None,
            pending_popup_captures: Vec::new(),
            report_lines: Arc::new(Mutex::new(vec![format!("is_warp={is_warp}")])),
            measure_next_frame_cpu: None,
            last_frame_cpu_ms: 0.0,
        }
    }
}

pub(crate) fn selftest_packages_dir() -> Option<PathBuf> {
    if let Ok(value) = std::env::var("LAUNCHPAD_PLUGIN_PACKAGES_DIR")
        && !value.is_empty()
    {
        let dir = PathBuf::from(value);
        if dir.is_dir() {
            return Some(dir);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let target = exe.parent()?.parent()?;
    if target.file_name()? != "target" {
        return None;
    }
    let dir = target.join("plugins");
    dir.is_dir().then_some(dir)
}

impl LaunchPadApp {
    pub(crate) fn process_self_test_cmds(
        &mut self,
        ctx: &egui::Context,
        window: &Window,
        surface_px: (u32, u32),
    ) {
        let cmds: Vec<SelfTestCmd> = {
            let Some(st) = self.self_test.as_mut() else {
                return;
            };
            st.rx.try_iter().collect()
        };

        for cmd in cmds {
            match cmd {
                SelfTestCmd::CaptureVisible { ack } => {
                    if let Some(st) = self.self_test.as_mut() {
                        let _ = std::fs::create_dir_all(&st.out_dir);
                        let surface_path = st.out_dir.join("selftest_visible.png");
                        let screen_path = st.out_dir.join("selftest_screen.png");
                        let vis_mem = memory_stats();
                        let perf = std::env::var_os("LAUNCHPAD_PERF_COUNT").is_some();
                        let idle_delta = st.idle_delta_visible.load(Ordering::Acquire);
                        {
                            let mut lines = st.report_lines.lock();
                            lines.push(format!(
                                "first_frame_ms={:.2}",
                                st.first_frame_ms.unwrap_or(0.0)
                            ));
                            if !perf {
                                lines.push(format!("visible_idle_2s_ui_delta={idle_delta}"));
                            }
                            lines.push(format!(
                                "state: visible_logical={} hwnd_visible={} focused={} opacity={:.3} active={} surface_px={}x{}",
                                self.visible_logical,
                                self.handle.is_visible(),
                                ctx.input(|i| i.focused),
                                self.anim.opacity,
                                self.anim.is_active(),
                                surface_px.0,
                                surface_px.1
                            ));
                            if !perf {
                                lines.push(format!(
                                    "capture_surface_path={}",
                                    surface_path.display()
                                ));
                            }
                            lines.push(format!(
                                "visible_mem: PrivateUsage={:.2} MB WorkingSet={:.2} MB PrivateWS={:.2} MB",
                                vis_mem.private_usage as f64 / 1048576.0,
                                vis_mem.working_set as f64 / 1048576.0,
                                vis_mem.private_working_set as f64 / 1048576.0
                            ));
                        }
                        if perf {
                            let _ = ack.send(());
                            continue;
                        }
                        st.pending_surface_capture = Some((surface_path, None));
                        self.pending_screen_capture = Some(PendingScreenCapture {
                            path: screen_path,
                            ack,
                            report_lines: Arc::clone(&st.report_lines),
                        });
                    }
                }
                SelfTestCmd::ResizeWindow { ack } => {
                    let _ = window.request_inner_size(LogicalSize::new(980.0, 680.0));
                    let _ = ack.send(());
                }
                SelfTestCmd::CaptureResizedAndHide { ack } => {
                    if let Some(st) = self.self_test.as_mut() {
                        let resized_path = st.out_dir.join("selftest_resized.png");
                        st.report_lines.lock().push(format!(
                            "resized_surface_px={}x{} resized_capture_path={}",
                            surface_px.0,
                            surface_px.1,
                            resized_path.display()
                        ));
                        st.pending_surface_capture = Some((resized_path, Some(ack)));
                    }
                }
                SelfTestCmd::ApplyPreset { preset, ack } => {
                    self.apply_self_test_preset(preset, window, ctx);
                    let _ = ack.send(());
                }
                SelfTestCmd::QueryPage { ack } => {
                    let _ = ack.send(self.state.page.status);
                }
                SelfTestCmd::CaptureNamed {
                    filename,
                    label,
                    ack,
                } => {
                    if let Some(st) = self.self_test.as_mut() {
                        let _ = std::fs::create_dir_all(&st.out_dir);
                        let p = st.out_dir.join(&filename);
                        st.report_lines
                            .lock()
                            .push(format!("{label}={}", p.display()));
                        if filename.starts_with("m7_desk_") {
                            st.pending_surface_capture = Some((p.with_extension("base.png"), None));
                            self.pending_screen_capture = Some(PendingScreenCapture {
                                path: p,
                                ack,
                                report_lines: st.report_lines.clone(),
                            });
                        } else {
                            st.pending_surface_capture = Some((p, Some(ack)));
                        }
                    } else {
                        let _ = ack.send(());
                    }
                }
                SelfTestCmd::CapturePopup {
                    kind,
                    filename,
                    label,
                    ack,
                } => {
                    if let Some(st) = self.self_test.as_mut() {
                        let _ = std::fs::create_dir_all(&st.out_dir);
                        let p = st.out_dir.join(&filename);
                        st.pending_popup_captures.push(PendingPopupCapture {
                            kind,
                            path: p,
                            label,
                            ack,
                        });
                    } else {
                        let _ = ack.send(());
                    }
                }
                SelfTestCmd::InjectEvent { event, ack } => {
                    self.synthetic_events.push(event);
                    if let Some(tx) = ack {
                        if let Some(st) = self.self_test.as_mut() {
                            st.measure_next_frame_cpu = Some(tx);
                        } else {
                            let _ = tx.send(0.0);
                        }
                    }
                }
                SelfTestCmd::QueryDragLayout { ack } => {
                    let mut tile_rects = Vec::new();
                    for i in 0..8usize {
                        if let Some(r) = self.state.grid_tile_rect(i) {
                            tile_rects.push(r);
                        } else {
                            break;
                        }
                    }
                    let mut folder_tile_centers = Vec::new();
                    for i in 0..8usize {
                        if let Some(c) = self.state.folder_tile_center(i) {
                            folder_tile_centers.push(c);
                        } else {
                            break;
                        }
                    }
                    let entries = self.state.collected_entries();
                    let first_folder_item_count = entries
                        .iter()
                        .find_map(|e| match e {
                            AppEntry::Folder(f) => Some(f.items.len()),
                            _ => None,
                        })
                        .unwrap_or(0);
                    let _ = ack.send(SelfTestDragLayout {
                        tile_rects,
                        folder_tile_centers,
                        folder_open: self.state.folder.is_open_or_animating(),
                        reorder_matched: self.state.drag_session.as_ref().is_some_and(|s| {
                            s.dragged_id().is_some()
                                && s.grid_preview_order().get(2).map(String::as_str)
                                    == s.dragged_id()
                        }),
                        merge_active: self
                            .state
                            .drag_session
                            .as_ref()
                            .is_some_and(|s| s.merge_target_id().is_some()),
                        entry_count: entries.len(),
                        first_folder_item_count,
                    });
                }
                SelfTestCmd::Scroll5kStep { offset, ack } => {
                    self.state.grid_scroll.set_immediate(offset);
                    if let Some(st) = self.self_test.as_mut() {
                        st.measure_next_frame_cpu = Some(ack);
                    } else {
                        let _ = ack.send(0.0);
                    }
                }
                SelfTestCmd::Record5kStats {
                    p50_ms,
                    p95_ms,
                    idle_delta,
                    ack,
                } => {
                    let vis_5k_mem = memory_stats();
                    if let Some(st) = self.self_test.as_ref() {
                        let mut lines = st.report_lines.lock();
                        lines.push(format!("bench_5k_scroll_p50_ms={p50_ms:.3}"));
                        lines.push(format!("bench_5k_scroll_p95_ms={p95_ms:.3}"));
                        lines.push(format!("bench_5k_idle_2s_ui_delta={idle_delta}"));
                        lines.push(format!(
                            "bench_5k_mem: PrivateUsage={:.2} MB WorkingSet={:.2} MB PrivateWS={:.2} MB",
                            vis_5k_mem.private_usage as f64 / 1048576.0,
                            vis_5k_mem.working_set as f64 / 1048576.0,
                            vis_5k_mem.private_working_set as f64 / 1048576.0
                        ));
                    }
                    let _ = ack.send(());
                }
                SelfTestCmd::Record5kDragStats {
                    p50_ms,
                    p95_ms,
                    entry_count,
                    ack,
                } => {
                    if let Some(st) = self.self_test.as_ref() {
                        let mut lines = st.report_lines.lock();
                        lines.push(format!("bench_5k_drag_p50_ms={p50_ms:.3}"));
                        lines.push(format!("bench_5k_drag_p95_ms={p95_ms:.3}"));
                        lines.push(format!("bench_5k_drag_final_entries={entry_count}"));
                    }
                    let _ = ack.send(());
                }
                SelfTestCmd::RecordNote { line, ack } => {
                    if let Some(st) = self.self_test.as_ref() {
                        st.report_lines.lock().push(line);
                    }
                    let _ = ack.send(());
                }
                SelfTestCmd::QueryMediaStatus { ack } => {
                    let vp = self.state.background.active_video_player();
                    let _ = ack.send(MediaStatusSnapshot {
                        loaded: self.state.background.has_loaded_media(),
                        video_decoded: vp.map(|v| v.decoded_frames()).unwrap_or(0),
                        video_gpu: vp.is_some_and(|v| v.native_view().is_some()),
                        video_res: vp.map(|v| v.resolution()),
                        gif_progress: self.state.background.active_gif_progress(),
                    });
                }
                SelfTestCmd::ShowNow { ack } => {
                    if let Some(st) = &mut self.self_test {
                        st.wake_start = Some(Instant::now());
                    }
                    self.show_main(ctx);
                    let _ = ack.send(());
                }
                SelfTestCmd::HideNow { ack } => {
                    self.hide_animated(ctx);
                    let _ = ack.send(());
                }
                SelfTestCmd::FinishAndQuit => {
                    self.request_exit();
                    return;
                }
            }
        }
    }

    fn apply_self_test_preset(
        &mut self,
        preset: SelfTestPreset,
        window: &Window,
        ctx: &egui::Context,
    ) {
        let now = Instant::now();
        match preset {
            SelfTestPreset::ShowcaseLight => {
                self.env.system_animations = animations_enabled();
                let mut cfg = build_showcase_config("Light");
                cfg.animation_mode = "Off".to_string();
                self.state = MainWindowState::new(cfg, false);
                let _ = window.request_inner_size(LogicalSize::new(
                    f64::from(WINDOW_WIDTH_DIP),
                    f64::from(WINDOW_HEIGHT_DIP),
                ));
            }
            SelfTestPreset::ShowcaseDark => {
                self.env.system_animations = animations_enabled();
                let mut cfg = build_showcase_config("Dark");
                cfg.animation_mode = "Off".to_string();
                self.state = MainWindowState::new(cfg, true);
            }
            SelfTestPreset::ShowcaseDrag => {
                self.env.system_animations = true;
                let mut cfg = build_showcase_config("Light");
                cfg.animation_mode = "Balanced".to_string();
                cfg.folder_hover_seconds = 0.5;
                self.state = MainWindowState::new(cfg, false);
                let _ = window.request_inner_size(LogicalSize::new(
                    f64::from(WINDOW_WIDTH_DIP),
                    f64::from(WINDOW_HEIGHT_DIP),
                ));
            }
            SelfTestPreset::SelectCategory(cat_name) => {
                let id = cat_name.and_then(|name| {
                    self.state
                        .config
                        .categories
                        .iter()
                        .find(|c| c.name == name)
                        .map(|c| c.id.clone())
                });
                self.state
                    .select_category(id, self.env.system_dark, false, now);
            }
            SelfTestPreset::M8Files(disk) => {
                self.state.search.files.source = Some(lp_search::Source {
                    cache: lp_platform::paths::local_dir().join("SearchIndex"),
                    roots: Some(vec![disk]),
                });
                self.state.search.query = "记事本".into();
                self.state
                    .search
                    .refresh_results(&self.state.config, "Off", false, now);
            }
            SelfTestPreset::SetSearch(q) => {
                self.state.search.query = q;
                self.state
                    .search
                    .refresh_results(&self.state.config, "Off", false, now);
            }
            SelfTestPreset::OpenDemoFolder => {
                self.state.search.reset();
                self.state.context_menu.close();
                if let Some(folder_id) =
                    self.state
                        .collected_entries()
                        .into_iter()
                        .find_map(|e| match e {
                            AppEntry::Folder(f) => Some(f.id),
                            _ => None,
                        })
                {
                    let r = Rect::from_min_size(Pos2::new(28.0, 62.0), Vec2::new(82.0, 112.0));
                    self.state
                        .open_folder_by_id(&folder_id, r, r, &self.env, now);
                }
            }
            SelfTestPreset::OpenDemoContextMenu => {
                self.state.folder.close_now();
                self.state.search.reset();
                if let Some(entry) = self.state.collected_entries().into_iter().nth(1) {
                    let rows = build_entry_menu(
                        &self.state.config,
                        &entry,
                        false,
                        &|p| self.launcher.path_exists_local(p),
                        &[],
                    );
                    self.state
                        .context_menu
                        .open_at(Pos2::new(220.0, 140.0), rows);
                }
            }
            SelfTestPreset::CloseOverlays => {
                self.state.folder.close_now();
                self.state.context_menu.close();
                self.state.search.reset();
                self.state.reset_plugin_search();
                self.state.dialog = None;
                if let Some(plugins) = self.state.plugins.as_mut() {
                    plugins.panel = None;
                }
            }
            SelfTestPreset::ApplyGlobalTheme(profile) => {
                self.env.system_animations = false;
                let mode = if profile.base_theme == "Dark" {
                    "Dark"
                } else {
                    "Light"
                };
                let mut cfg = build_showcase_config(mode);
                cfg.animation_mode = "Off".to_string();
                cfg.global_theme = Some(*profile);
                self.state = MainWindowState::new(cfg, false);
                let _ = window.request_inner_size(LogicalSize::new(
                    f64::from(WINDOW_WIDTH_DIP),
                    f64::from(WINDOW_HEIGHT_DIP),
                ));
            }
            SelfTestPreset::Load5kBenchmark => {
                self.env.system_animations = animations_enabled();
                let mut cfg = build_5000_benchmark_config();
                cfg.animation_mode = "Off".to_string();
                self.state = MainWindowState::new(cfg, false);
            }
            SelfTestPreset::Load5kDragBenchmark => {
                self.env.system_animations = true;
                let mut cfg = build_5000_benchmark_config();
                cfg.animation_mode = "Balanced".to_string();
                self.state = MainWindowState::new(cfg, false);
            }
            SelfTestPreset::PrepareM6Plugins => self.prepare_m6_plugins(),
            SelfTestPreset::M6DockShowcase => {
                self.env.system_animations = false;
                let mut cfg = build_showcase_config("Light");
                cfg.animation_mode = "Off".to_string();
                self.state = MainWindowState::new(cfg, false);
                self.state.attach_plugin_host(Arc::clone(&self.plugin_host));
                let _ = window.request_inner_size(LogicalSize::new(
                    f64::from(WINDOW_WIDTH_DIP),
                    f64::from(WINDOW_HEIGHT_DIP),
                ));
            }
            SelfTestPreset::M6PanelShowcase => {
                self.env.system_animations = false;
                let mut cfg = build_showcase_config("Light");
                cfg.animation_mode = "Off".to_string();
                self.state = MainWindowState::new(cfg, false);
                self.state.attach_plugin_host(Arc::clone(&self.plugin_host));
                self.state.ensure_plugins(&self.env);
                self.state
                    .open_plugin_from_dock("sample.calculator", ctx, &self.env);
            }
            SelfTestPreset::M6DeclarativeShowcase => {
                self.env.system_animations = true;
                let mut cfg = build_showcase_config("Light");
                cfg.animation_mode = "Balanced".to_string();
                let mode = "plugin:launchpad.creative-icon-effects:soft-neon".to_string();
                if let Some(profile) = cfg.global_theme.as_mut() {
                    profile.icon_border_mode = mode.clone();
                    profile.icon_effects.entry(mode).or_default().strength = 0.95;
                }
                self.state = MainWindowState::new(cfg, false);
                self.state.attach_plugin_host(Arc::clone(&self.plugin_host));
                let _ = window.request_inner_size(LogicalSize::new(
                    f64::from(WINDOW_WIDTH_DIP),
                    f64::from(WINDOW_HEIGHT_DIP),
                ));
            }
            SelfTestPreset::M7Desk(theme) => self.show_test_desk(theme),
            SelfTestPreset::M7Fallback => {
                let _ = self
                    .plugin_host
                    .set_enabled("launchpad.category-desk", false);
            }
            SelfTestPreset::M6Cleanup => {
                self.plugin_host.stop();
            }
        }
    }

    pub(crate) fn finish_pending_screen_capture(&mut self, _surface_px: (u32, u32)) {
        let Some(pending) = self.pending_screen_capture.take() else {
            return;
        };
        let cap_res = if pending
            .path
            .file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with("m7_desk_"))
            && !self.handle.is_foreground()
        {
            Err(anyhow::anyhow!("Test window is not in foreground"))
        } else {
            self.handle.capture_screen_region_png(&pending.path)
        };
        pending.report_lines.lock().push(format!(
            "capture_screen={cap_res:?} path={}",
            pending.path.display()
        ));
        let _ = pending.ack.send(());
    }
}

fn wheel_scroll_event() -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::Vec2::new(0.0, -3.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::default(),
    }
}

impl PopupsManager {
    fn selftest_capture_settings_page(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        page: SettingsPage,
        out_path: &Path,
    ) -> anyhow::Result<()> {
        if self.settings.is_none() {
            self.open_settings(event_loop, renderer, app, proxy)?;
        }
        if let Some(s) = self.settings.as_mut() {
            s.state.active_page = page;
            s.state.refresh_text_for_language();
            if page == SettingsPage::Plugins {
                // Scroll the plugins page to the end so the v1 "needs migration" card is captured.
                s.popup
                    .host
                    .push_synthetic_event(egui::Event::PointerMoved(egui::Pos2::new(400.0, 420.0)));
                for _ in 0..6 {
                    s.popup.host.push_synthetic_event(wheel_scroll_event());
                }
            }
        }
        let _ = self.render_settings(Some(event_loop), renderer, app, proxy, None)?;
        if let Some(s) = self.settings.as_mut()
            && s.state.active_page == SettingsPage::Plugins
        {
            for _ in 0..6 {
                s.popup.host.push_synthetic_event(wheel_scroll_event());
            }
        }
        let _ = self.render_settings(Some(event_loop), renderer, app, proxy, Some(out_path))?;
        Ok(())
    }

    fn selftest_close_settings(&mut self) {
        self.settings = None;
    }

    fn selftest_capture_plugin_import(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        package: &Path,
        out_path: &Path,
    ) -> anyhow::Result<()> {
        if self.settings.is_none() {
            self.open_settings(event_loop, renderer, app, proxy)?;
        }
        if let Some(s) = self.settings.as_mut() {
            s.state.active_page = crate::ui::settings::SettingsPage::Plugins;
            s.state.notice = None;
            s.state.modal = None;
            s.state.request_plugin_import(package.to_path_buf());
        }
        let _ = self.render_settings(Some(event_loop), renderer, app, proxy, None)?;
        let _ = self.render_settings(Some(event_loop), renderer, app, proxy, Some(out_path))?;
        if let Some(s) = self.settings.as_mut() {
            s.state.plugin_confirm = None;
            s.state.notice = None;
            s.state.modal = None;
        }
        Ok(())
    }

    fn selftest_capture_hotkey_dialog(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        out_path: &Path,
    ) -> anyhow::Result<()> {
        if self.settings.is_none() {
            self.open_settings(event_loop, renderer, app, proxy)?;
        }
        if let Some(s) = self.settings.as_mut() {
            s.state.active_page = SettingsPage::Hotkey;
            s.state.open_global_hotkey_capture(&app.state.config);
        }
        let _ = self.render_settings(Some(event_loop), renderer, app, proxy, None)?;
        let _ = self.render_settings(Some(event_loop), renderer, app, proxy, Some(out_path))?;
        if let Some(s) = self.settings.as_mut() {
            s.state.capture_dialog = None;
        }
        Ok(())
    }

    fn selftest_capture_onboarding_step1(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        out_path: &Path,
    ) -> anyhow::Result<()> {
        self.open_onboarding(event_loop, renderer, app, proxy, false)?;
        let _ = self.render_onboarding(Some(event_loop), renderer, app, Some(out_path))?;
        self.onboarding = None;
        Ok(())
    }

    fn selftest_capture_tray_menu(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        out_path: &Path,
    ) -> anyhow::Result<()> {
        self.open_tray_menu(event_loop, renderer, app, proxy, 1600, 960)?;
        let _ = self.render_tray_menu(Some(event_loop), renderer, app, proxy, Some(out_path))?;
        self.tray_menu = None;
        Ok(())
    }
}

impl AppRunner {
    pub(super) fn process_selftest_popup_captures(
        &mut self,
        event_loop: &ActiveEventLoop,
        caps: Vec<PendingPopupCapture>,
    ) -> anyhow::Result<()> {
        let (Some(renderer), Some(app)) = (self.renderer.as_mut(), self.app.as_mut()) else {
            return Ok(());
        };
        let saved_theme = app.state.config.theme.clone();
        let saved_global_theme = app.state.config.global_theme.clone();
        let saved_categories = app.state.config.categories.clone();
        let saved_lang = app.state.config.language.clone();

        for cap in caps {
            match cap.kind {
                PopupCaptureKind::PagePicker => {
                    self.popups
                        .open_settings(event_loop, renderer, app, &self.proxy)?;
                    if let Some(settings) = self.popups.settings.as_mut()
                        && let Some(category) = app.state.active_category()
                    {
                        settings.state.open_page_picker(category);
                    }
                    self.popups.selftest_capture_settings_page(
                        event_loop,
                        renderer,
                        app,
                        &self.proxy,
                        SettingsPage::Manage,
                        &cap.path,
                    )?;
                }
                PopupCaptureKind::Settings { theme, lang, page } => {
                    app.state.config.theme = theme.to_string();
                    app.state.config.global_theme = None;
                    app.state.config.language = lang.to_string();
                    lp_core::i18n::set_language(lang);
                    self.popups.selftest_capture_settings_page(
                        event_loop,
                        renderer,
                        app,
                        &self.proxy,
                        page,
                        &cap.path,
                    )?;
                }
                PopupCaptureKind::HotkeyDialog { theme } => {
                    app.state.config.theme = theme.to_string();
                    app.state.config.global_theme = None;
                    app.state.config.language = "zh-CN".to_string();
                    lp_core::i18n::set_language("zh-CN");
                    self.popups.selftest_capture_hotkey_dialog(
                        event_loop,
                        renderer,
                        app,
                        &self.proxy,
                        &cap.path,
                    )?;
                }
                PopupCaptureKind::OnboardingStep1 => {
                    app.state.config.theme = "Light".to_string();
                    app.state.config.global_theme = None;
                    app.state.config.language = "zh-CN".to_string();
                    lp_core::i18n::set_language("zh-CN");
                    self.popups.selftest_capture_onboarding_step1(
                        event_loop,
                        renderer,
                        app,
                        &self.proxy,
                        &cap.path,
                    )?;
                }
                PopupCaptureKind::TrayMenu { theme } => {
                    app.state.config.theme = theme.to_string();
                    app.state.config.global_theme = None;
                    app.state.config.language = "zh-CN".to_string();
                    lp_core::i18n::set_language("zh-CN");
                    self.popups.selftest_capture_tray_menu(
                        event_loop,
                        renderer,
                        app,
                        &self.proxy,
                        &cap.path,
                    )?;
                }
                PopupCaptureKind::PluginImportConfirm { theme, package } => {
                    app.state.config.theme = theme.to_string();
                    app.state.config.global_theme = None;
                    app.state.config.language = "zh-CN".to_string();
                    lp_core::i18n::set_language("zh-CN");
                    self.popups.selftest_capture_plugin_import(
                        event_loop,
                        renderer,
                        app,
                        &self.proxy,
                        &package,
                        &cap.path,
                    )?;
                }
                PopupCaptureKind::ThemeCenter { shot, bg_hint } => {
                    app.state.config = build_showcase_config("Light");
                    app.state.config.global_theme = None;
                    app.state.config.language = "zh-CN".to_string();
                    lp_core::i18n::set_language("zh-CN");
                    self.popups.selftest_capture_theme_center(
                        event_loop,
                        renderer,
                        app,
                        &self.proxy,
                        shot,
                        bg_hint.as_deref(),
                        &cap.path,
                    )?;
                }
            }
            if let Some(st) = app.self_test.as_ref() {
                st.report_lines
                    .lock()
                    .push(format!("{}={}", cap.label, cap.path.display()));
            }
            let _ = cap.ack.send(());
        }

        self.popups.selftest_close_settings();
        app.state.config.theme = saved_theme;
        app.state.config.global_theme = saved_global_theme;
        app.state.config.categories = saved_categories;
        app.state.config.language = saved_lang.clone();
        lp_core::i18n::set_language(&saved_lang);
        app.secondary_window_open = self.popups.any_open();
        Ok(())
    }
}
