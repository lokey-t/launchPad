use std::path::Path;
use std::time::{Duration, Instant};

use lp_core::i18n::t;
use lp_platform::startup::StartupError;
use lp_platform::window::{PositionMode, compute_popup_position, cursor_position_px};
use lp_render::Renderer;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::WindowId;

use crate::ui::onboarding::{
    ONBOARDING_HEIGHT_DIP, ONBOARDING_WIDTH_DIP, OnboardingHostAction, OnboardingWindowState,
};
use crate::ui::settings::{
    SETTINGS_HEIGHT_DIP, SETTINGS_WIDTH_DIP, SettingsHostAction, SettingsPage, SettingsWindowState,
};
use crate::ui::tray_menu::{
    TRAY_MENU_HEIGHT_DIP, TRAY_MENU_WIDTH_DIP, TrayMenuAction, TrayMenuState,
};

use super::popup_host::{CLEAR_TRANSPARENT, PopupHost, StartupJob};
use super::popups_theme::ThemeCenterPopup;
use super::{LaunchPadApp, ThemeCenterOpenRequest, UserEvent};

pub struct SettingsPopup {
    pub(crate) popup: PopupHost,
    pub state: SettingsWindowState,
    startup_job: Option<StartupJob>,
}

pub struct OnboardingPopup {
    pub(crate) popup: PopupHost,
    pub state: OnboardingWindowState,
}

pub struct TrayMenuPopup {
    pub(crate) popup: PopupHost,
    pub state: TrayMenuState,
}

#[derive(Default)]
pub struct PopupsManager {
    pub settings: Option<SettingsPopup>,
    pub theme_center: Option<ThemeCenterPopup>,
    pub onboarding: Option<OnboardingPopup>,
    pub tray_menu: Option<TrayMenuPopup>,
}

impl PopupsManager {
    pub fn any_open(&self) -> bool {
        self.settings.is_some()
            || self.theme_center.is_some()
            || self.onboarding.is_some()
            || self.tray_menu.is_some()
    }

    pub fn owns_window(&self, window_id: WindowId) -> bool {
        self.settings
            .as_ref()
            .is_some_and(|s| s.popup.host.window_id() == window_id)
            || self
                .theme_center
                .as_ref()
                .is_some_and(|t| t.popup.host.window_id() == window_id)
            || self
                .onboarding
                .as_ref()
                .is_some_and(|o| o.popup.host.window_id() == window_id)
            || self
                .tray_menu
                .as_ref()
                .is_some_and(|m| m.popup.host.window_id() == window_id)
    }

    pub fn open_settings(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
    ) -> anyhow::Result<()> {
        let wants_plugins = std::mem::take(&mut app.pending_open_plugin_settings);
        if let Some(existing) = self.settings.as_mut() {
            if wants_plugins {
                existing.state.active_page = SettingsPage::Plugins;
            }
            existing.popup.handle.show();
            existing.popup.handle.activate();
            existing.popup.schedule_at(Instant::now());
            return Ok(());
        }
        let mut popup = PopupHost::new(
            event_loop,
            renderer,
            proxy,
            "LaunchPad",
            SETTINGS_WIDTH_DIP,
            SETTINGS_HEIGHT_DIP,
        )?;
        popup.handle.apply_position(
            PositionMode::Center,
            None,
            None,
            (
                f64::from(SETTINGS_WIDTH_DIP),
                f64::from(SETTINGS_HEIGHT_DIP),
            ),
        );
        popup.sync_backdrop(&app.state.config, app.env.system_dark);
        let mut state = SettingsWindowState::default();
        if wants_plugins {
            state.active_page = SettingsPage::Plugins;
        }
        state.plugin_host = Some(std::sync::Arc::clone(&app.plugin_host));
        self.settings = Some(SettingsPopup {
            popup,
            state,
            startup_job: None,
        });
        let _ = self.render_settings(Some(event_loop), renderer, app, proxy, None)?;
        if let Some(s) = &self.settings {
            s.popup.handle.show();
            s.popup.handle.activate();
        }
        Ok(())
    }

    pub fn open_onboarding(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        revisit: bool,
    ) -> anyhow::Result<()> {
        if let Some(existing) = self.onboarding.as_mut() {
            existing.popup.handle.show();
            existing.popup.handle.activate();
            existing.popup.schedule_at(Instant::now());
            return Ok(());
        }
        let mut popup = PopupHost::new(
            event_loop,
            renderer,
            proxy,
            "LaunchPad",
            ONBOARDING_WIDTH_DIP,
            ONBOARDING_HEIGHT_DIP,
        )?;
        popup.handle.apply_position(
            PositionMode::Center,
            None,
            None,
            (
                f64::from(ONBOARDING_WIDTH_DIP),
                f64::from(ONBOARDING_HEIGHT_DIP),
            ),
        );
        let state = OnboardingWindowState::new(&app.state.config, revisit);
        popup.sync_backdrop(&state.draft, app.env.system_dark);
        self.onboarding = Some(OnboardingPopup { popup, state });
        let _ = self.render_onboarding(Some(event_loop), renderer, app, None)?;
        if let Some(ob) = &self.onboarding {
            ob.popup.handle.show();
            ob.popup.handle.activate();
        }
        Ok(())
    }

    pub fn open_tray_menu(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        x_px: i32,
        y_px: i32,
    ) -> anyhow::Result<()> {
        self.tray_menu = None;
        let anchor = cursor_position_px().unwrap_or((x_px, y_px));
        let mut popup = PopupHost::new(
            event_loop,
            renderer,
            proxy,
            "LaunchPad Tray",
            TRAY_MENU_WIDTH_DIP,
            TRAY_MENU_HEIGHT_DIP,
        )?;
        let pos = compute_popup_position(
            anchor,
            (
                f64::from(TRAY_MENU_WIDTH_DIP),
                f64::from(TRAY_MENU_HEIGHT_DIP),
            ),
        );
        popup.handle.move_to_px(pos.left_px, pos.top_px);
        popup.sync_backdrop(&app.state.config, app.env.system_dark);
        self.tray_menu = Some(TrayMenuPopup {
            popup,
            state: TrayMenuState::default(),
        });
        let _ = self.render_tray_menu(Some(event_loop), renderer, app, proxy, None)?;
        if let Some(menu) = &self.tray_menu {
            menu.popup.handle.show_topmost();
        }
        Ok(())
    }

    pub fn handle_user_event(&mut self, event: &UserEvent, app: &mut LaunchPadApp) {
        match event {
            UserEvent::RequestRepaint {
                window_id,
                delay,
                pass_nr,
            } => {
                if let Some(s) = self.settings.as_mut()
                    && s.popup.host.window_id() == *window_id
                {
                    s.popup.on_repaint_request(*delay, *pass_nr);
                } else if let Some(tc) = self.theme_center.as_mut()
                    && tc.popup.host.window_id() == *window_id
                {
                    tc.popup.on_repaint_request(*delay, *pass_nr);
                } else if let Some(o) = self.onboarding.as_mut()
                    && o.popup.host.window_id() == *window_id
                {
                    o.popup.on_repaint_request(*delay, *pass_nr);
                } else if let Some(m) = self.tray_menu.as_mut()
                    && m.popup.host.window_id() == *window_id
                {
                    m.popup.on_repaint_request(*delay, *pass_nr);
                }
            }
            UserEvent::BackgroundWake => {
                self.poll_startup_job(app);
            }
            UserEvent::SelfTestWake => {}
        }
    }

    pub fn poll_startup_job(&mut self, app: &mut LaunchPadApp) {
        let Some(s) = self.settings.as_mut() else {
            return;
        };
        let Some(job) = s.startup_job.take() else {
            return;
        };
        match job.rx.try_recv() {
            Ok(Ok(())) => {
                s.state.startup_busy = false;
                app.saver.queue_save(&app.state.config);
                s.popup.schedule_at(Instant::now());
            }
            Ok(Err(StartupError::Cancelled)) => {
                app.state.config.auto_start = job.prev_auto_start;
                app.state.config.auto_start_as_administrator = job.prev_admin;
                s.state.startup_busy = false;
                s.popup.schedule_at(Instant::now());
            }
            Ok(Err(StartupError::AccessDenied | StartupError::Message(_))) => {
                app.state.config.auto_start = job.prev_auto_start;
                app.state.config.auto_start_as_administrator = job.prev_admin;
                s.state.startup_busy = false;
                s.state.notice = Some((
                    "LaunchPad".to_string(),
                    t("无法修改自启设置。请使用当前 Windows 管理员账户授权，并确认任务计划程序服务可用。")
                        .to_string(),
                ));
                s.popup.schedule_at(Instant::now());
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                s.startup_job = Some(job);
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                s.state.startup_busy = false;
                s.popup.schedule_at(Instant::now());
            }
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        let mut out: Option<Instant> = None;
        for d in [
            self.settings.as_ref().and_then(|s| s.popup.next_repaint_at),
            self.theme_center
                .as_ref()
                .and_then(|t| t.popup.next_repaint_at),
            self.onboarding
                .as_ref()
                .and_then(|o| o.popup.next_repaint_at),
            self.tray_menu
                .as_ref()
                .and_then(|m| m.popup.next_repaint_at),
        ]
        .into_iter()
        .flatten()
        {
            out = Some(match out {
                Some(prev) => prev.min(d),
                None => d,
            });
        }
        out
    }

    pub fn request_due_redraws(&mut self, now: Instant) {
        if let Some(s) = self.settings.as_mut() {
            s.popup.request_due_redraw(now);
        }
        if let Some(tc) = self.theme_center.as_mut() {
            tc.popup.request_due_redraw(now);
        }
        if let Some(o) = self.onboarding.as_mut() {
            o.popup.request_due_redraw(now);
        }
        if let Some(m) = self.tray_menu.as_mut() {
            m.popup.request_due_redraw(now);
        }
    }

    pub fn recreate_surfaces(&mut self, renderer: &Renderer) -> anyhow::Result<()> {
        if let Some(s) = self.settings.as_mut() {
            s.popup.recreate_surface(renderer)?;
        }
        if let Some(tc) = self.theme_center.as_mut() {
            tc.popup.recreate_surface(renderer)?;
        }
        if let Some(o) = self.onboarding.as_mut() {
            o.popup.recreate_surface(renderer)?;
        }
        if let Some(m) = self.tray_menu.as_mut() {
            m.popup.recreate_surface(renderer)?;
        }
        Ok(())
    }

    /// Handles a Win32/winit event for an open secondary window.
    /// Returns `Ok((device_lost, system_theme_changed, main_repaint_needed))`.
    pub fn handle_window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        window_id: WindowId,
        event: &WindowEvent,
    ) -> anyhow::Result<(bool, bool, bool)> {
        if let Some(s) = self.settings.as_mut()
            && s.popup.host.window_id() == window_id
        {
            if matches!(event, WindowEvent::RedrawRequested) {
                s.popup.redraw_pending = false;
                let (lost, main_need) =
                    self.render_settings(Some(event_loop), renderer, app, proxy, None)?;
                return Ok((lost, false, main_need));
            }
            let outcome = s.popup.forward_window_event(renderer, event)?;
            if outcome.device_lost {
                return Ok((true, false, false));
            }
            if outcome.close_requested {
                self.close_settings(app);
                return Ok((false, false, true));
            }
            return Ok((false, outcome.theme_changed, outcome.theme_changed));
        }

        if let Some(tc) = self.theme_center.as_mut()
            && tc.popup.host.window_id() == window_id
        {
            if matches!(event, WindowEvent::RedrawRequested) {
                tc.popup.redraw_pending = false;
                let (lost, main_need) =
                    self.render_theme_center(Some(event_loop), renderer, app, None)?;
                return Ok((lost, false, main_need));
            }
            let outcome = tc.popup.forward_window_event(renderer, event)?;
            if outcome.device_lost {
                return Ok((true, false, false));
            }
            if outcome.close_requested {
                self.close_theme_center();
                return Ok((false, false, false));
            }
            return Ok((false, outcome.theme_changed, outcome.theme_changed));
        }

        if let Some(o) = self.onboarding.as_mut()
            && o.popup.host.window_id() == window_id
        {
            if matches!(event, WindowEvent::RedrawRequested) {
                o.popup.redraw_pending = false;
                let (lost, main_need) =
                    self.render_onboarding(Some(event_loop), renderer, app, None)?;
                return Ok((lost, false, main_need));
            }
            let outcome = o.popup.forward_window_event(renderer, event)?;
            if outcome.device_lost {
                return Ok((true, false, false));
            }
            if outcome.close_requested {
                self.close_onboarding_defaults(app);
                return Ok((false, false, true));
            }
            return Ok((false, outcome.theme_changed, outcome.theme_changed));
        }

        if let Some(m) = self.tray_menu.as_mut()
            && m.popup.host.window_id() == window_id
        {
            if matches!(event, WindowEvent::RedrawRequested) {
                m.popup.redraw_pending = false;
                let (lost, main_need) =
                    self.render_tray_menu(Some(event_loop), renderer, app, proxy, None)?;
                return Ok((lost, false, main_need));
            }
            if let WindowEvent::Focused(focused) = event {
                if *focused {
                    m.popup.was_focused = true;
                } else if !app.env.is_self_test
                    && (m.popup.was_focused
                        || m.popup.created_at.elapsed() > Duration::from_millis(350))
                {
                    self.tray_menu = None;
                    return Ok((false, false, false));
                }
            }
            let outcome = m.popup.forward_window_event(renderer, event)?;
            if outcome.device_lost {
                return Ok((true, false, false));
            }
            if outcome.close_requested {
                self.tray_menu = None;
                return Ok((false, false, false));
            }
            return Ok((false, outcome.theme_changed, outcome.theme_changed));
        }

        Ok((false, false, false))
    }

    pub fn repaint_all_theme(&mut self) {
        let now = Instant::now();
        if let Some(s) = self.settings.as_mut() {
            s.popup.schedule_at(now);
        }
        if let Some(tc) = self.theme_center.as_mut() {
            tc.popup.schedule_at(now);
        }
        if let Some(o) = self.onboarding.as_mut() {
            o.popup.schedule_at(now);
        }
        if let Some(m) = self.tray_menu.as_mut() {
            m.popup.schedule_at(now);
        }
    }

    fn close_settings(&mut self, app: &mut LaunchPadApp) {
        if let Some(s) = &self.settings
            && s.state.capture_dialog.is_some()
        {
            let _ = app.reregister_hotkeys();
        }
        app.saver.queue_save(&app.state.config);
        let _ = app.reregister_hotkeys();
        let main_ctx = app.icon_loader_ctx().clone();
        app.refresh_main_after_settings(&main_ctx);
        self.settings = None;
    }

    fn close_onboarding_defaults(&mut self, app: &mut LaunchPadApp) {
        let Some(ob) = self.onboarding.take() else {
            return;
        };
        if app.hotkeys_suspended {
            let _ = app.reregister_hotkeys();
        }
        if !ob.state.revisit {
            app.state.config.onboarding_pending = false;
            app.saver.save_now_sync(&app.state.config);
            let main_ctx = app.icon_loader_ctx().clone();
            app.show_main(&main_ctx);
        }
    }

    pub(crate) fn render_settings(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        capture_path: Option<&Path>,
    ) -> anyhow::Result<(bool, bool)> {
        let Some(s) = self.settings.as_mut() else {
            return Ok((false, false));
        };
        if s.state.plugin_host.is_none() {
            s.state.plugin_host = Some(std::sync::Arc::clone(&app.plugin_host));
        }
        s.popup
            .sync_backdrop(&app.state.config, app.env.system_dark);

        let mut action = SettingsHostAction::None;
        let system_dark = app.env.system_dark;
        let win_held = s.popup.win_modifier_held;
        let config_path = app.config_path.clone();

        let frame_out = s.popup.host.run_frame(
            renderer,
            event_loop,
            CLEAR_TRANSPARENT,
            capture_path,
            |ui| {
                action = s.state.ui(
                    ui,
                    &mut app.state.config,
                    &config_path,
                    system_dark,
                    win_held,
                );
            },
        )?;

        if frame_out.device_lost {
            return Ok((true, false));
        }

        let mut close_now = false;
        let mut main_repaint = false;
        let mut reopen_ob = false;
        let mut open_tc = false;
        let main_ctx = app.icon_loader_ctx().clone();

        match action {
            SettingsHostAction::CheckUpdates
            | SettingsHostAction::DownloadUpdate
            | SettingsHostAction::CancelUpdate
            | SettingsHostAction::Later
            | SettingsHostAction::IgnoreVersion(_) => {
                app.updates.command = Some(action);
            }
            SettingsHostAction::None => {}
            SettingsHostAction::StartDragMove => {
                if let Some(s) = &self.settings {
                    s.popup
                        .host
                        .egui_ctx()
                        .send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            }
            SettingsHostAction::SuspendHotkeys => {
                app.suspend_hotkeys();
            }
            SettingsHostAction::ReRegisterHotkeys => {
                let _ = app.reregister_hotkeys();
                app.saver.queue_save(&app.state.config);
                app.refresh_main_after_settings(&main_ctx);
                main_repaint = true;
            }
            SettingsHostAction::CommitGlobalHotkey {
                prev_mods,
                prev_key,
            } => {
                let ok = app.reregister_hotkeys();
                if !ok {
                    app.state.config.hotkey_modifiers = prev_mods;
                    app.state.config.hotkey_key = prev_key;
                    let _ = app.reregister_hotkeys();
                    if let Some(s) = self.settings.as_mut() {
                        s.state.hotkey_status =
                            t("点击“修改”后按下新的组合键（如 Ctrl + Alt + Q）").to_string();
                        s.state.notice = Some((
                            t("快捷键注册失败").to_string(),
                            t("可能与其他软件冲突，已恢复原快捷键。请更换组合键。").to_string(),
                        ));
                    }
                } else {
                    app.saver.queue_save(&app.state.config);
                    app.refresh_main_after_settings(&main_ctx);
                    main_repaint = true;
                }
            }
            SettingsHostAction::CommitCategoryHotkey {
                category_id,
                prev_mods,
                prev_key,
            } => {
                let _ = app.reregister_hotkeys();
                let wants_hk = app
                    .state
                    .config
                    .categories
                    .iter()
                    .find(|c| c.id == category_id)
                    .is_some_and(|c| c.hotkey_modifiers != 0 && c.hotkey_key != 0);
                if wants_hk
                    && app.hotkey.is_some()
                    && !app.is_category_hotkey_registered(&category_id)
                {
                    if let Some(cat) = app
                        .state
                        .config
                        .categories
                        .iter_mut()
                        .find(|c| c.id == category_id)
                    {
                        cat.hotkey_modifiers = prev_mods;
                        cat.hotkey_key = prev_key;
                    }
                    let _ = app.reregister_hotkeys();
                    if let Some(s) = self.settings.as_mut() {
                        s.state.notice = Some((
                            t("快捷键注册失败").to_string(),
                            t("可能与其他软件冲突，已恢复原快捷键。请更换组合键。").to_string(),
                        ));
                    }
                } else {
                    app.saver.queue_save(&app.state.config);
                    app.refresh_main_after_settings(&main_ctx);
                    main_repaint = true;
                }
            }
            SettingsHostAction::ApplyPosition => {
                app.apply_position_from_config();
                app.saver.queue_save(&app.state.config);
                main_repaint = true;
            }
            SettingsHostAction::ApplyTheme => {
                app.refresh_main_after_settings(&main_ctx);
                app.saver.queue_save(&app.state.config);
                if let Some(s) = self.settings.as_mut() {
                    s.popup
                        .sync_backdrop(&app.state.config, app.env.system_dark);
                    s.popup.schedule_at(Instant::now());
                }
                if let Some(tc) = self.theme_center.as_mut() {
                    tc.popup.schedule_at(Instant::now());
                }
                main_repaint = true;
            }
            SettingsHostAction::OpenThemeCenter => {
                open_tc = true;
            }
            SettingsHostAction::LanguageChanged => {
                app.apply_language_from_config(&main_ctx);
                if let Some(s) = self.settings.as_mut() {
                    s.state.refresh_text_for_language();
                    s.popup.schedule_at(Instant::now());
                }
                if let Some(tc) = self.theme_center.as_mut() {
                    tc.popup.schedule_at(Instant::now());
                }
                main_repaint = true;
            }
            SettingsHostAction::RefreshMainWindow => {
                app.refresh_main_after_settings(&main_ctx);
                app.saver.queue_save(&app.state.config);
                main_repaint = true;
            }
            SettingsHostAction::SaveConfig => {
                app.saver.queue_save(&app.state.config);
                app.refresh_main_after_settings(&main_ctx);
                main_repaint = true;
            }
            SettingsHostAction::ConfigureStartup {
                prev_auto,
                prev_admin,
                enabled,
                administrator,
            } => {
                if let Some(s) = self.settings.as_mut() {
                    s.startup_job = Some(StartupJob::spawn(
                        proxy,
                        prev_auto,
                        prev_admin,
                        enabled,
                        administrator,
                    ));
                }
            }
            SettingsHostAction::ReopenOnboarding => {
                reopen_ob = true;
            }
            SettingsHostAction::FactoryReset => app
                .backups
                .enqueue(lp_services::backup::Action::Restore(None)),
            SettingsHostAction::Backup(action) => app.backups.enqueue(action),
            SettingsHostAction::DoneAndClose => {
                close_now = true;
            }
        }

        if close_now {
            self.close_settings(app);
            return Ok((false, true));
        }

        if let Some(s) = self.settings.as_mut() {
            s.popup.schedule_delay(frame_out.repaint_delay);
        }
        if reopen_ob && let Some(el) = event_loop {
            self.open_onboarding(el, renderer, app, proxy, true)?;
        }
        if open_tc {
            if let Some(el) = event_loop {
                self.open_theme_center(el, renderer, app, proxy, None, None)?;
            } else {
                app.pending_open_theme_center = Some(ThemeCenterOpenRequest {
                    initial_category_id: None,
                    import_preset_path: None,
                });
            }
        }

        Ok((false, main_repaint))
    }

    pub(crate) fn render_onboarding(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        capture_path: Option<&Path>,
    ) -> anyhow::Result<(bool, bool)> {
        let Some(ob) = self.onboarding.as_mut() else {
            return Ok((false, false));
        };
        ob.popup.sync_backdrop(&ob.state.draft, app.env.system_dark);

        let mut action = OnboardingHostAction::None;
        let system_dark = app.env.system_dark;
        let win_held = ob.popup.win_modifier_held;

        let frame_out = ob.popup.host.run_frame(
            renderer,
            event_loop,
            CLEAR_TRANSPARENT,
            capture_path,
            |ui| {
                action = ob.state.ui(ui, system_dark, win_held);
            },
        )?;

        if frame_out.device_lost {
            return Ok((true, false));
        }

        let main_ctx = app.icon_loader_ctx().clone();
        match action {
            OnboardingHostAction::None => {
                if let Some(ob) = self.onboarding.as_mut() {
                    ob.popup.schedule_delay(frame_out.repaint_delay);
                }
                Ok((false, false))
            }
            OnboardingHostAction::StartDragMove => {
                if let Some(ob) = &self.onboarding {
                    ob.popup
                        .host
                        .egui_ctx()
                        .send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                Ok((false, false))
            }
            OnboardingHostAction::SuspendHotkeys => {
                app.suspend_hotkeys();
                if let Some(ob) = self.onboarding.as_mut() {
                    ob.popup.schedule_delay(frame_out.repaint_delay);
                }
                Ok((false, false))
            }
            OnboardingHostAction::ResumeHotkeys => {
                let _ = app.reregister_hotkeys();
                if let Some(ob) = self.onboarding.as_mut() {
                    ob.popup.schedule_delay(frame_out.repaint_delay);
                }
                Ok((false, false))
            }
            OnboardingHostAction::UseDefaultsOrCancel => {
                self.close_onboarding_defaults(app);
                Ok((false, true))
            }
            OnboardingHostAction::CompletedApplyDraft => {
                let draft = ob.state.draft.clone();
                if let Err(err) = app.apply_onboarding_config(&main_ctx, draft) {
                    if let Some(ob) = self.onboarding.as_mut() {
                        ob.state.finish_error = Some(err);
                        ob.popup.schedule_at(Instant::now());
                    }
                    return Ok((false, false));
                }
                let _ = self.onboarding.take();
                if let Some(s) = self.settings.as_mut() {
                    s.state.refresh_text_for_language();
                    s.popup
                        .sync_backdrop(&app.state.config, app.env.system_dark);
                    s.popup.schedule_at(Instant::now());
                }
                Ok((false, true))
            }
        }
    }

    pub(crate) fn render_tray_menu(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        proxy: &EventLoopProxy<UserEvent>,
        capture_path: Option<&Path>,
    ) -> anyhow::Result<(bool, bool)> {
        let Some(m) = self.tray_menu.as_mut() else {
            return Ok((false, false));
        };
        m.popup
            .sync_backdrop(&app.state.config, app.env.system_dark);

        let mut action = TrayMenuAction::None;
        let system_dark = app.env.system_dark;

        let frame_out = m.popup.host.run_frame(
            renderer,
            event_loop,
            CLEAR_TRANSPARENT,
            capture_path,
            |ui| {
                action = m.state.ui(ui, &app.state.config, system_dark);
            },
        )?;

        if frame_out.device_lost {
            return Ok((true, false));
        }

        let main_ctx = app.icon_loader_ctx().clone();
        match action {
            TrayMenuAction::None => {
                if let Some(m) = self.tray_menu.as_mut() {
                    m.popup.schedule_delay(frame_out.repaint_delay);
                }
                Ok((false, false))
            }
            TrayMenuAction::Dismiss => {
                self.tray_menu = None;
                Ok((false, false))
            }
            TrayMenuAction::ShowMain => {
                self.tray_menu = None;
                app.show_main(&main_ctx);
                Ok((false, true))
            }
            TrayMenuAction::OpenSettings => {
                self.tray_menu = None;
                if let Some(el) = event_loop {
                    self.open_settings(el, renderer, app, proxy)?;
                } else {
                    app.pending_open_settings = true;
                }
                Ok((false, false))
            }
            TrayMenuAction::ExitApp => {
                self.tray_menu = None;
                app.request_exit();
                Ok((false, false))
            }
        }
    }
}
