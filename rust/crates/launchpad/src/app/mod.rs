mod backups;
mod category_pages;
mod floating_button;
mod hotkeys;
mod pipe;
mod popup_host;
mod popups;
mod popups_theme;
mod runner;
mod self_test;
mod tray;
mod updates;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use lp_core::config::{AppItem, LauncherConfig};
use lp_core::i18n::{set_language, t};
use lp_platform::args::StartupArgs;
use lp_platform::drop_target::DropTargetHost;
use lp_platform::explorer::register_shell_integrations;
use lp_platform::gamepad::{GamepadAction, GamepadService};
use lp_platform::hotkey::HotkeyService;
use lp_platform::launch::{double_click_time_ms, drag_threshold_px};
use lp_platform::single_instance::PipeServer;
use lp_platform::startup::set_enabled_async;
use lp_platform::system::{animations_enabled, system_dark_mode};
use lp_platform::tray::TrayService;
use lp_platform::window::{PositionMode, WindowHandle, WindowMaterial};
use parking_lot::Mutex;
use winit::event_loop::EventLoopProxy;
use winit::window::WindowId;

use crate::anim::{AnimKind, WindowAnim};
use crate::icon_loader::IconLoader;
use crate::launcher::{AppLauncher, ShellLauncher};
use crate::saver::ConfigSaver;
use crate::ui::main_window::{HostRequest, HostUiEnv, MainWindowState};
use lp_plugins::PluginHost;
use lp_services::backup::Action as BackupAction;

pub use runner::AppRunner;

pub(crate) const WINDOW_WIDTH_DIP: f32 = 900.0;
pub(crate) const WINDOW_HEIGHT_DIP: f32 = 640.0;

#[derive(Debug, Clone)]
pub enum UserEvent {
    RequestRepaint {
        window_id: WindowId,
        delay: Duration,
        pass_nr: u64,
    },
    BackgroundWake,
    SelfTestWake,
}

#[derive(Debug, Clone, Copy)]
pub struct PositionSnapshot {
    pub mode: PositionMode,
    pub last_left: Option<f64>,
    pub last_top: Option<f64>,
}

impl PositionSnapshot {
    pub fn from_config(config: &LauncherConfig) -> Self {
        Self {
            mode: PositionMode::from_config(&config.position),
            last_left: config.last_left,
            last_top: config.last_top,
        }
    }
}

pub(crate) struct GuardedShellLauncher {
    inner: ShellLauncher,
    dialog_active: Arc<AtomicBool>,
    dialog_guard_until: Arc<Mutex<Option<Instant>>>,
}

impl GuardedShellLauncher {
    fn with_guard<T>(
        dialog_active: &AtomicBool,
        dialog_guard_until: &Mutex<Option<Instant>>,
        f: impl FnOnce() -> T,
    ) -> T {
        dialog_active.store(true, Ordering::Release);
        let out = f();
        *dialog_guard_until.lock() = Some(Instant::now() + Duration::from_millis(300));
        dialog_active.store(false, Ordering::Release);
        out
    }
}

impl AppLauncher for GuardedShellLauncher {
    fn launch_item(&mut self, item: &AppItem) -> anyhow::Result<()> {
        self.inner.launch_item(item)
    }

    fn open_location(&mut self, path: &Path) -> anyhow::Result<()> {
        self.inner.open_location(path)
    }

    fn open_in_terminal(&mut self, path: &Path) -> anyhow::Result<()> {
        self.inner.open_in_terminal(path)
    }

    fn show_properties(&mut self, path: &Path, hwnd_raw: isize) -> anyhow::Result<()> {
        Self::with_guard(&self.dialog_active, &self.dialog_guard_until, || {
            self.inner.show_properties(path, hwnd_raw)
        })
    }

    fn move_to_recycle_bin(&mut self, path: &Path) -> anyhow::Result<()> {
        self.inner.move_to_recycle_bin(path)
    }

    fn pick_app_files(&mut self, hwnd_raw: isize) -> anyhow::Result<Vec<PathBuf>> {
        Self::with_guard(&self.dialog_active, &self.dialog_guard_until, || {
            self.inner.pick_app_files(hwnd_raw)
        })
    }

    fn pick_icon_file(&mut self, hwnd_raw: isize) -> anyhow::Result<Option<PathBuf>> {
        Self::with_guard(&self.dialog_active, &self.dialog_guard_until, || {
            self.inner.pick_icon_file(hwnd_raw)
        })
    }

    fn import_app(
        &mut self,
        src: &Path,
        data_dir: &Path,
        resolve_shortcuts: bool,
    ) -> anyhow::Result<AppItem> {
        self.inner.import_app(src, data_dir, resolve_shortcuts)
    }

    fn import_icon(&mut self, src: &Path, data_dir: &Path) -> anyhow::Result<String> {
        self.inner.import_icon(src, data_dir)
    }
}

#[derive(Debug, Clone)]
pub struct ThemeCenterOpenRequest {
    pub initial_category_id: Option<String>,
    pub import_preset_path: Option<PathBuf>,
}

pub(crate) fn is_theme_preset_archive(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("qdtstylebackup"))
}

pub(crate) fn is_plugin_package(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("qdtplugin"))
}

pub struct AppBootstrap {
    pub config: LauncherConfig,
    pub config_path: PathBuf,
    pub save_blocked: bool,
    pub args: StartupArgs,
    pub pipe_name: String,
    pub startup_instant: Instant,
    pub assets_ico: &'static [u8],
}

pub struct LaunchPadApp {
    pub(crate) state: MainWindowState,
    pub(crate) env: HostUiEnv,
    pub(crate) launcher: GuardedShellLauncher,
    dialog_active: Arc<AtomicBool>,
    dialog_guard_until: Arc<Mutex<Option<Instant>>>,
    pub(crate) saver: ConfigSaver,
    pub(crate) config_path: PathBuf,
    pub(crate) main_ctx: egui::Context,
    pub(crate) handle: WindowHandle,
    pos_snapshot: Arc<Mutex<PositionSnapshot>>,
    pub(crate) hotkey: Option<HotkeyService>,
    pub(crate) hotkeys_suspended: bool,
    main_hotkey_registered: bool,
    pub(crate) category_hotkey_map: HashMap<i32, String>,
    pub(crate) tray: Option<TrayService>,
    pub(crate) pending_open_settings: bool,
    pub(crate) pending_open_plugin_settings: bool,
    backups: backups::Backups,
    updates: updates::Updates,
    pub(crate) pending_import_plugin_file: Option<PathBuf>,
    pub(crate) plugin_host: std::sync::Arc<PluginHost>,
    pub(crate) plugin_hotkey_ids: Vec<i32>,
    pub(crate) plugin_hotkey_map: HashMap<i32, String>,
    pub(crate) last_plugin_hotkey_generation: u64,
    pub(crate) pending_open_theme_center: Option<ThemeCenterOpenRequest>,
    pub(crate) pending_open_tray_menu: Option<(i32, i32)>,
    pub(crate) pending_open_onboarding: bool,
    pub(crate) secondary_window_open: bool,
    pub(crate) pipe_server: Option<PipeServer>,
    pub(crate) drop_target: Option<DropTargetHost>,
    gamepad: Option<GamepadService>,
    pub(crate) queued_actions: Vec<GamepadAction>,
    pub(crate) icon_loader: IconLoader,
    pub(crate) anim: WindowAnim,
    pub(crate) visible_logical: bool,
    pub(crate) ui_render_count: Arc<AtomicU64>,
    pub(crate) hide_gen: Arc<AtomicU64>,
    shown_at: Option<Instant>,
    was_focused: bool,
    pub(crate) is_quitting: bool,
    material: WindowMaterial,
    material_warning: bool,
    pub(crate) self_test: Option<self_test::SelfTestRunner>,
    pub(crate) pending_screen_capture: Option<self_test::PendingScreenCapture>,
    pub(crate) pending_hide_after_capture: bool,
    pub(crate) synthetic_events: Vec<egui::Event>,
}

impl LaunchPadApp {
    pub fn new(
        ctx: egui::Context,
        handle: WindowHandle,
        boot: AppBootstrap,
        proxy: EventLoopProxy<UserEvent>,
        is_warp: bool,
    ) -> Self {
        let system_dark = system_dark_mode();
        let initial_pos = PositionSnapshot::from_config(&boot.config);
        let pos_snapshot = Arc::new(Mutex::new(initial_pos));

        handle.apply_position(
            initial_pos.mode,
            initial_pos.last_left,
            initial_pos.last_top,
            (f64::from(WINDOW_WIDTH_DIP), f64::from(WINDOW_HEIGHT_DIP)),
        );

        let start_hidden = (boot.args.autostart && boot.config.minimize_to_tray
            || boot.config.onboarding_pending)
            && !boot.args.self_test
            && boot.args.add_to_launchpad.is_none();
        let pending_open_onboarding = boot.config.onboarding_pending && !boot.args.self_test;

        let hotkey = hotkeys::setup_hotkeys(&proxy);
        let tray = tray::setup_tray(boot.assets_ico, &proxy);
        let (pipe_server, drop_target) = pipe::setup_pipe_and_drop(&boot.pipe_name, handle, &proxy);

        if !boot.args.self_test {
            let idle_auto = boot.config.auto_start;
            let idle_admin = boot.config.auto_start_as_administrator;
            let menu_label = t("添加到 LaunchPad").to_string();
            let _ = std::thread::Builder::new()
                .name("lp-idle-register".to_string())
                .spawn(move || {
                    std::thread::sleep(Duration::from_millis(120));
                    set_enabled_async(idle_auto, idle_admin);
                    let _ = register_shell_integrations(&menu_label);
                });
        }

        let proxy_pad = proxy.clone();
        let gamepad = Some(GamepadService::start(move |_| {
            let _ = proxy_pad.send_event(UserEvent::BackgroundWake);
        }));

        let config_path = boot.config_path.clone();
        let saver = ConfigSaver::new(boot.config_path, boot.save_blocked);
        let icon_loader = IconLoader::new(ctx.clone());
        let ui_render_count = Arc::new(AtomicU64::new(0));

        let mut anim = WindowAnim::new_hidden();
        if !start_hidden {
            anim.start_open(&boot.config.animation_mode, animations_enabled());
        }

        let self_test_runner = if boot.args.self_test {
            Some(self_test::SelfTestRunner::new(
                boot.startup_instant,
                Arc::clone(&ui_render_count),
                is_warp,
            ))
        } else {
            None
        };

        let dialog_active = Arc::new(AtomicBool::new(false));
        let dialog_guard_until = Arc::new(Mutex::new(None));
        let mut launcher = GuardedShellLauncher {
            inner: ShellLauncher,
            dialog_active: Arc::clone(&dialog_active),
            dialog_guard_until: Arc::clone(&dialog_guard_until),
        };

        let (dx, dy) = drag_threshold_px();
        let mut env = HostUiEnv {
            hwnd_raw: handle.raw_hwnd(),
            data_dir: lp_platform::paths::data_dir(),
            system_dark,
            system_animations: animations_enabled(),
            double_click_ms: double_click_time_ms(),
            drag_threshold: (dx, dy),
            is_self_test: boot.args.self_test,
            card_opacity: 1.0,
            card_scale: 1.0,
            plugins: None,
        };
        let plugin_host = PluginHost::new(&env.data_dir);
        env.plugins = Some(Arc::clone(&plugin_host));

        let mut state = MainWindowState::new(boot.config, system_dark);
        if !boot.args.self_test {
            state.search.files.source = Some(lp_search::Source {
                cache: lp_platform::paths::local_dir().join("SearchIndex"),
                roots: None,
            });
        }
        if start_hidden {
            state.background.set_paused(true);
        } else {
            state.on_window_shown();
        }
        if let Some(add_path) = boot.args.add_to_launchpad {
            state.import_explorer_or_dialog_paths(&[add_path], true, &mut launcher, &env);
            if state.take_config_dirty() {
                saver.queue_save(&state.config);
            }
        }
        let mut backups = backups::Backups::new(env.data_dir.clone());
        let mut pending_import_plugin_file = None;
        let mut pending_open_settings = false;
        let mut pending_open_plugin_settings = false;
        let pending_open_theme_center = if !boot.args.self_test
            && let Some(assoc_path) = boot.args.associated_file
        {
            if is_theme_preset_archive(&assoc_path) {
                Some(ThemeCenterOpenRequest {
                    initial_category_id: None,
                    import_preset_path: Some(assoc_path),
                })
            } else if is_plugin_package(&assoc_path) {
                pending_import_plugin_file = Some(assoc_path);
                pending_open_settings = true;
                pending_open_plugin_settings = true;
                None
            } else {
                pending_open_settings = true;
                backups.enqueue(BackupAction::Import(assoc_path));
                None
            }
        } else {
            None
        };

        let mut app = Self {
            state,
            env,
            launcher,
            dialog_active,
            dialog_guard_until,
            saver,
            config_path,
            main_ctx: ctx,
            handle,
            pos_snapshot,
            hotkey,
            hotkeys_suspended: false,
            main_hotkey_registered: false,
            category_hotkey_map: HashMap::new(),
            tray,
            pending_open_settings,
            pending_open_plugin_settings,
            backups,
            updates: updates::Updates::default(),
            pending_import_plugin_file,
            plugin_host,
            plugin_hotkey_ids: Vec::new(),
            plugin_hotkey_map: HashMap::new(),
            last_plugin_hotkey_generation: 0,
            pending_open_theme_center,
            pending_open_tray_menu: None,
            pending_open_onboarding,
            secondary_window_open: false,
            pipe_server,
            drop_target,
            gamepad,
            queued_actions: Vec::new(),
            icon_loader,
            anim,
            visible_logical: !start_hidden,
            ui_render_count,
            hide_gen: Arc::new(AtomicU64::new(0)),
            shown_at: (!start_hidden).then(Instant::now),
            was_focused: false,
            is_quitting: false,
            material: WindowMaterial::default(),
            material_warning: false,
            self_test: self_test_runner,
            pending_screen_capture: None,
            pending_hide_after_capture: false,
            synthetic_events: Vec::new(),
        };
        app.reregister_hotkeys();
        if !start_hidden {
            app.check_main_hotkey(false);
        }
        app.last_plugin_hotkey_generation = app.plugin_host.generation();
        app
    }

    pub(crate) fn with_os_dialog<T>(&self, f: impl FnOnce() -> T) -> T {
        GuardedShellLauncher::with_guard(&self.dialog_active, &self.dialog_guard_until, f)
    }

    pub(crate) fn take_synthetic_events(&mut self) -> Vec<egui::Event> {
        std::mem::take(&mut self.synthetic_events)
    }

    pub(crate) fn icon_loader_ctx(&self) -> &egui::Context {
        &self.main_ctx
    }

    pub(crate) fn apply_language_from_config(&mut self, ctx: &egui::Context) {
        set_language(&self.state.config.language);
        self.saver.save_now_sync(&self.state.config);
        if !self.env.is_self_test {
            let menu_label = t("添加到 LaunchPad").to_string();
            let _ = std::thread::Builder::new()
                .name("lp-lang-shell".to_string())
                .spawn(move || {
                    let _ = register_shell_integrations(&menu_label);
                });
        }
        ctx.request_repaint();
    }

    pub(crate) fn apply_position_from_config(&self) {
        let snap = PositionSnapshot::from_config(&self.state.config);
        self.sync_pos_snapshot();
        if self.handle.is_minimized() {
            return;
        }
        self.handle.apply_position(
            snap.mode,
            snap.last_left,
            snap.last_top,
            (f64::from(WINDOW_WIDTH_DIP), f64::from(WINDOW_HEIGHT_DIP)),
        );
    }

    pub(crate) fn refresh_main_after_settings(&mut self, ctx: &egui::Context) {
        if let Some(active) = self.state.active_category_id.as_deref()
            && !self.state.config.categories.iter().any(|c| c.id == active)
        {
            self.state.active_category_id = None;
        }
        self.state.invalidate_entry_cache();
        ctx.request_repaint();
    }

    pub(crate) fn handle_system_theme_change(&mut self, ctx: &egui::Context) {
        self.env.system_dark = system_dark_mode();
        self.env.system_animations = animations_enabled();
        ctx.request_repaint();
    }

    pub(crate) fn apply_onboarding_config(
        &mut self,
        ctx: &egui::Context,
        cfg: LauncherConfig,
    ) -> Result<(), String> {
        self.saver.save_now_checked(&cfg)?;
        self.state.config = cfg;
        set_language(&self.state.config.language);
        set_enabled_async(
            self.state.config.auto_start,
            self.state.config.auto_start_as_administrator,
        );
        let _ = self.reregister_hotkeys();
        self.refresh_main_after_settings(ctx);
        self.apply_position_from_config();
        self.show_main(ctx);
        Ok(())
    }

    pub(crate) fn config(&self) -> &LauncherConfig {
        &self.state.config
    }

    pub(crate) fn take_pending_hide_after_capture(&mut self) -> bool {
        std::mem::take(&mut self.pending_hide_after_capture)
    }

    pub(crate) fn should_render(&self) -> bool {
        self.visible_logical || self.anim.is_active()
    }

    pub(crate) fn has_pending_self_test_capture(&self) -> bool {
        self.self_test
            .as_ref()
            .is_some_and(|st| st.pending_surface_capture.is_some())
    }

    fn sync_pos_snapshot(&self) {
        *self.pos_snapshot.lock() = PositionSnapshot::from_config(&self.state.config);
    }

    pub(crate) fn show_main(&mut self, ctx: &egui::Context) {
        self.check_main_hotkey(true);
        self.hide_gen.fetch_add(1, Ordering::Release);
        self.env.system_dark = system_dark_mode();
        self.env.system_animations = animations_enabled();

        if !self.visible_logical || self.anim.is_closing() {
            if !self.handle.is_visible() {
                self.handle.show();
            } else {
                self.handle.activate();
            }
            if !self.visible_logical {
                self.apply_position_from_config();
            }
            self.visible_logical = true;
            self.state.on_window_shown();
            self.shown_at = Some(Instant::now());
            self.anim.start_open(
                &self.state.config.animation_mode,
                self.env.system_animations,
            );
            ctx.request_repaint();
        } else {
            self.handle.activate();
        }
    }

    fn save_last_position_if_needed(&mut self) {
        if self.visible_logical
            && self.state.config.position == "Last"
            && let Some((left, top)) = self.handle.position_dip()
        {
            self.state.config.last_left = Some(left);
            self.state.config.last_top = Some(top);
            self.sync_pos_snapshot();
        }
    }

    pub(crate) fn hide_animated(&mut self, ctx: &egui::Context) {
        if !self.visible_logical || self.anim.is_closing() {
            return;
        }
        self.state.cancel_drag_now();
        if let Some(pad) = &self.gamepad {
            pad.set_active(false);
        }
        self.save_last_position_if_needed();
        if self.state.config.position == "Last" {
            self.saver.queue_save(&self.state.config);
        }
        if self.handle.is_minimized() {
            // Explorer already minimized the HWND. There will be no animation frames.
            self.anim = WindowAnim::new_hidden();
            self.finish_hide();
        } else if self
            .anim
            .start_close(&self.state.config.animation_mode, animations_enabled())
        {
            self.finish_hide();
        } else {
            ctx.request_repaint();
        }
    }

    fn finish_hide(&mut self) {
        self.visible_logical = false;
        self.was_focused = false;
        self.state.on_window_hidden();
        if let Some(pad) = &self.gamepad {
            pad.set_active(false);
        }
        if !self.handle.is_minimized() {
            self.handle.minimize();
        }

        let hide_generation = self.hide_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let gen_ref = Arc::clone(&self.hide_gen);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            if gen_ref.load(Ordering::Acquire) == hide_generation {
                WindowHandle::trim_working_set();
            }
        });
    }

    pub(crate) fn toggle_main(&mut self, ctx: &egui::Context) {
        if self.visible_logical && !self.anim.is_closing() {
            self.hide_animated(ctx);
        } else {
            self.show_main(ctx);
        }
    }

    pub(super) fn sync_taskbar_state(&mut self, ctx: &egui::Context) {
        if self.handle.is_minimized() && self.visible_logical {
            if self.anim.is_closing() {
                self.anim = WindowAnim::new_hidden();
                self.finish_hide();
            } else {
                self.hide_animated(ctx);
            }
        } else if !self.visible_logical && self.handle.is_visible() {
            self.show_main(ctx);
        }
    }

    pub(crate) fn request_exit(&mut self) {
        if let Some(pad) = &self.gamepad {
            pad.set_active(false);
        }
        self.save_last_position_if_needed();
        self.is_quitting = true;
        self.saver.save_now_sync(&self.state.config);
        self.plugin_host.stop();
    }

    pub(crate) fn on_exit(&mut self) {
        self.is_quitting = true;
        self.plugin_host.stop();
        if let Some(pad) = &self.gamepad {
            pad.set_active(false);
        }
        self.saver.save_now_sync(&self.state.config);
        if let Some(hk) = &self.hotkey {
            hk.unregister_all();
        }
    }

    pub(crate) fn poll_background_events(&mut self, ctx: &egui::Context) {
        let generation = self.plugin_host.generation();
        if generation != self.last_plugin_hotkey_generation {
            self.last_plugin_hotkey_generation = generation;
            self.register_plugin_hotkeys();
        }
        self.poll_hotkeys(ctx);
        self.poll_tray(ctx);
        if self.poll_pipe_and_drop(ctx) {
            return;
        }

        let mut pad_actions: Vec<GamepadAction> = self
            .gamepad
            .as_ref()
            .map(|g| g.receiver().try_iter().collect())
            .unwrap_or_default();
        pad_actions.append(&mut self.queued_actions);
        for act in pad_actions {
            self.state
                .handle_gamepad_action(act, &mut self.launcher, &self.env);
        }
        if self.state.take_config_dirty() {
            self.saver.queue_save(&self.state.config);
        }
    }

    pub(crate) fn ui(&mut self, ui: &mut egui::Ui) {
        self.ui_render_count.fetch_add(1, Ordering::Relaxed);
        let ctx = ui.ctx().clone();

        let focused =
            ctx.input(|i| i.focused) || (self.state.page.focused && self.handle.is_foreground());
        if let Some(pad) = &self.gamepad {
            let allow_pad = self.visible_logical
                && focused
                && !self.anim.is_closing()
                && !self.dialog_active.load(Ordering::Acquire);
            pad.set_active(allow_pad);
        }

        let in_os_dialog = self.dialog_active.load(Ordering::Acquire)
            || self
                .dialog_guard_until
                .lock()
                .is_some_and(|until| Instant::now() < until);

        if self.visible_logical
            && self.self_test.is_none()
            && !self.anim.is_closing()
            && !self.state.is_dragging()
            && !in_os_dialog
            && !self.secondary_window_open
            && self.state.config.hide_on_focus_lost
            && self.was_focused
            && !focused
            // The shell can take focus on button-down before the tray click arrives.
            && !self.tray.as_ref().is_some_and(TrayService::cursor_over_icon)
            && self
                .shown_at
                .is_some_and(|t| t.elapsed() > Duration::from_millis(120))
        {
            self.hide_animated(&ctx);
        }
        self.was_focused = focused;

        if !self.env.is_self_test && self.state.is_internal_dragging() {
            let still_held_without_release =
                ctx.input(|i| i.pointer.primary_down() && !i.pointer.primary_released());
            if still_held_without_release && (!focused || !self.handle.has_mouse_capture()) {
                self.state.cancel_drag(&self.env, Instant::now());
            }
        }

        let (dx, dy) = drag_threshold_px();
        let ppp = ctx.pixels_per_point().max(1.0);
        self.env.drag_threshold = ((dx / ppp).max(2.0), (dy / ppp).max(2.0));

        if let Some(finished) = self.anim.step(Instant::now())
            && finished == AnimKind::Closing
        {
            self.finish_hide();
            return;
        }
        if self.anim.is_active() {
            ctx.request_repaint();
        }

        if !self.visible_logical {
            return;
        }

        self.env.card_opacity = self.anim.opacity.clamp(0.0, 1.0);
        self.env.card_scale = self.anim.scale.clamp(0.9, 1.05);

        let host_req = self
            .state
            .ui(ui, &mut self.launcher, &self.env, &mut self.icon_loader);
        let style = self.state.style_transition.current();
        let ok = self.material.sync(
            self.handle,
            style.is_dark,
            style.blur_per_mille as f32 / 1000.,
            self.env.card_opacity,
        );
        if !ok && !self.material_warning {
            self.state.show_toast(
                t("当前系统无法启用窗口玻璃效果。"),
                self.env.system_animations,
            );
        }
        self.material_warning = !ok;
        let plugin_generation = self.plugin_host.generation();
        if plugin_generation != self.last_plugin_hotkey_generation {
            self.last_plugin_hotkey_generation = plugin_generation;
            self.register_plugin_hotkeys();
        }
        if self.state.take_config_dirty() {
            self.saver.queue_save(&self.state.config);
        }

        match host_req {
            HostRequest::HideWindow => self.hide_animated(&ctx),
            HostRequest::ExitApp => self.request_exit(),
            HostRequest::StartDragMove => {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            HostRequest::SaveConfig => self.saver.queue_save(&self.state.config),
            HostRequest::OpenSettings => {
                self.pending_open_settings = true;
            }
            HostRequest::OpenPluginSettings => {
                self.pending_open_plugin_settings = true;
                self.pending_open_settings = true;
            }
            HostRequest::OpenThemeCenter => {
                self.pending_open_theme_center = Some(ThemeCenterOpenRequest {
                    initial_category_id: self.state.active_category_id.clone(),
                    import_preset_path: None,
                });
            }
            HostRequest::None => {}
        }
    }
}
