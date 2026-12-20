use std::time::{Duration, Instant};

use egui::ViewportId;
use lp_platform::gamepad::GamepadAction;
use lp_platform::window::WindowHandle;
use lp_render::{Renderer, WindowHost, default_window_attributes};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use winit::window::{Icon, WindowId};

use super::category_pages::CategoryPages;
use super::floating_button::FloatingButton;
use super::popups::PopupsManager;
use super::{AppBootstrap, LaunchPadApp, UserEvent, WINDOW_HEIGHT_DIP, WINDOW_WIDTH_DIP};

const CLEAR_TRANSPARENT: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

pub struct AppRunner {
    pub(super) pages: Option<CategoryPages>,
    boot: Option<AppBootstrap>,
    pub(crate) proxy: EventLoopProxy<UserEvent>,
    pub(crate) renderer: Option<Renderer>,
    pub(crate) host: Option<WindowHost>,
    pub(crate) app: Option<LaunchPadApp>,
    pub(crate) popups: PopupsManager,
    floating: Option<FloatingButton>,
    next_repaint_at: Option<Instant>,
    redraw_pending: bool,
    fatal_error: Option<String>,
}

impl AppRunner {
    pub fn new(boot: AppBootstrap, proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            pages: None,
            boot: Some(boot),
            proxy,
            renderer: None,
            host: None,
            app: None,
            popups: PopupsManager::default(),
            floating: None,
            next_repaint_at: None,
            redraw_pending: false,
            fatal_error: None,
        }
    }

    pub fn take_fatal_error(&mut self) -> Option<String> {
        self.fatal_error.take()
    }

    fn init_on_resume(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        let boot = self
            .boot
            .take()
            .ok_or_else(|| anyhow::anyhow!("AppBootstrap already consumed"))?;

        let renderer = Renderer::new()?;
        let attrs = default_window_attributes(
            "LaunchPad",
            f64::from(WINDOW_WIDTH_DIP),
            f64::from(WINDOW_HEIGHT_DIP),
        )
        .with_skip_taskbar(false)
        .with_taskbar_icon(Icon::from_resource(1, None).ok())
        .with_window_icon(Icon::from_resource(1, Some(winit::dpi::PhysicalSize::new(16, 16))).ok())
        .with_min_inner_size(LogicalSize::new(640.0, 420.0));

        let proxy_repaint = self.proxy.clone();
        let mut host =
            WindowHost::new(event_loop, &renderer, attrs, move |win_id, delay, pass| {
                let _ = proxy_repaint.send_event(UserEvent::RequestRepaint {
                    window_id: win_id,
                    delay,
                    pass_nr: pass,
                });
            })?;
        host.set_filter_tab(true);
        lp_platform::fonts::install_system_fonts(host.egui_ctx());

        let handle = WindowHandle::from_raw_hwnd(host.raw_hwnd());
        handle.enable_taskbar_button();

        let app = LaunchPadApp::new(
            host.egui_ctx().clone(),
            handle,
            boot,
            self.proxy.clone(),
            renderer.is_warp(),
        );
        let start_hidden = !app.visible_logical;

        self.renderer = Some(renderer);
        self.host = Some(host);
        self.pages = Some(CategoryPages::new(&app, self.proxy.clone()));
        self.app = Some(app);

        self.flush_pending_popup_opens(event_loop)?;

        if start_hidden {
            if self.popups.onboarding.is_none() {
                handle.minimize();
            }
            WindowHandle::trim_working_set();
            self.next_repaint_at = None;
        } else {
            self.render_frame(Some(event_loop))?;
            if let Some(app) = &self.app {
                app.handle.show();
            }
        }
        Ok(())
    }

    fn floating_button_error(&mut self, err: anyhow::Error) {
        self.floating = None;
        if let Some(app) = self.app.as_mut() {
            app.state.config.show_floating_button = false;
            app.saver.queue_save(app.config());
        }
        let title = lp_core::i18n::t("无法显示悬浮按钮");
        if let Some(settings) = self.popups.settings.as_mut() {
            settings.state.notice = Some((title.to_string(), err.to_string()));
            settings.popup.request_redraw_if_needed();
        } else {
            lp_platform::system::show_warning_box(title, &err.to_string());
        }
    }

    fn sync_floating_button(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(app), Some(renderer)) = (self.app.as_ref(), self.renderer.as_mut()) else {
            return;
        };
        if !app.config().show_floating_button || app.is_quitting {
            self.floating = None;
        } else if let Some(button) = self.floating.as_mut() {
            button.sync(app);
        } else {
            match FloatingButton::new(event_loop, renderer, app) {
                Ok(button) => self.floating = Some(button),
                Err(err) => self.floating_button_error(err),
            }
        }
    }

    fn flush_pending_popup_opens(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        let (Some(renderer), Some(app)) = (self.renderer.as_mut(), self.app.as_mut()) else {
            return Ok(());
        };
        if std::mem::take(&mut app.pending_open_onboarding) {
            self.popups
                .open_onboarding(event_loop, renderer, app, &self.proxy, false)?;
        }
        if std::mem::take(&mut app.pending_open_settings) {
            self.popups
                .open_settings(event_loop, renderer, app, &self.proxy)?;
        }
        if let Some(path) = app.pending_import_plugin_file.take()
            && let Some(settings) = self.popups.settings.as_mut()
        {
            settings.state.request_plugin_import(path);
            settings.popup.schedule_at(Instant::now());
        }
        if let Some(req) = app.pending_open_theme_center.take() {
            self.popups.open_theme_center(
                event_loop,
                renderer,
                app,
                &self.proxy,
                req.initial_category_id.as_deref(),
                req.import_preset_path.as_deref(),
            )?;
        }
        if let Some((x_px, y_px)) = app.pending_open_tray_menu.take() {
            self.popups
                .open_tray_menu(event_loop, renderer, app, &self.proxy, x_px, y_px)?;
        }
        app.secondary_window_open = self.popups.any_open();
        Ok(())
    }

    fn render_frame(&mut self, event_loop: Option<&ActiveEventLoop>) -> anyhow::Result<()> {
        let (Some(renderer), Some(host), Some(app)) = (
            self.renderer.as_mut(),
            self.host.as_mut(),
            self.app.as_mut(),
        ) else {
            return Ok(());
        };

        let ctx = host.egui_ctx().clone();
        app.secondary_window_open = self.popups.any_open();
        app.poll_background_events(&ctx);
        app.icon_loader.poll(&ctx);
        if let Some(pages) = &self.pages {
            pages.prepare(app);
        }

        let pending_cap = app
            .self_test
            .as_mut()
            .and_then(|st| st.pending_surface_capture.take());
        let cap_path = pending_cap.as_ref().map(|(p, _)| p.as_path());

        let frame_out =
            host.run_frame(renderer, event_loop, CLEAR_TRANSPARENT, cap_path, |ui| {
                app.ui(ui);
            })?;
        let frame_ms = frame_out.work_cpu_us as f64 / 1000.0;
        if !frame_out.device_lost
            && let Some(pages) = self.pages.as_mut()
        {
            pages.update(app, host, renderer);
        }
        if let Some(st) = app.self_test.as_mut() {
            st.last_frame_cpu_ms = frame_ms;
            if let Some(tx) = st.measure_next_frame_cpu.take() {
                let _ = tx.send(frame_ms);
            }
        }

        if let Some((_, Some(ack))) = pending_cap {
            let _ = ack.send(());
        }

        let mut schedule_anim = false;
        if app.take_pending_hide_after_capture() {
            app.hide_animated(&ctx);
            schedule_anim = app.anim.is_active();
        }

        app.maybe_start_self_test(&self.proxy);
        let should_render = app.should_render();

        if frame_out.device_lost {
            self.recover_device_lost()?;
            return Ok(());
        }

        if frame_out.close_requested && !frame_out.cancel_close && !app.is_quitting {
            if app.config().minimize_to_tray {
                app.hide_animated(&ctx);
            } else {
                app.request_exit();
            }
        }

        if should_render {
            if schedule_anim {
                self.schedule_repaint_at(Instant::now());
            } else {
                self.schedule_delay(frame_out.repaint_delay);
            }
        } else {
            self.next_repaint_at = None;
        }

        if let Some(el) = event_loop {
            self.flush_pending_popup_opens(el)?;
        }
        Ok(())
    }

    fn recover_device_lost(&mut self) -> anyhow::Result<()> {
        let (Some(renderer), Some(host), Some(app)) = (
            self.renderer.as_mut(),
            self.host.as_mut(),
            self.app.as_mut(),
        ) else {
            return Ok(());
        };
        self.pages = Some(CategoryPages::new(app, self.proxy.clone()));
        self.floating = None;
        host.release_page_layers();
        renderer.recreate()?;
        host.recreate_surface(renderer)?;
        host.reset_egui_textures();
        app.icon_loader.clear_gpu_textures();
        crate::widgets::icon_surface::invalidate_all_widget_texture_caches();
        self.popups.recreate_surfaces(renderer)?;
        self.schedule_repaint_at(Instant::now());
        Ok(())
    }

    fn schedule_delay(&mut self, delay: Duration) {
        if delay == Duration::MAX {
            return;
        }
        let target = Instant::now() + delay;
        self.schedule_repaint_at(target);
    }

    fn schedule_repaint_at(&mut self, target: Instant) {
        self.next_repaint_at = Some(match self.next_repaint_at {
            Some(prev) => prev.min(target),
            None => target,
        });
    }

    fn request_redraw_if_needed(&mut self) {
        if self.redraw_pending {
            return;
        }
        if let Some(host) = &self.host {
            self.redraw_pending = true;
            host.window().request_redraw();
        }
    }
}

impl ApplicationHandler<UserEvent> for AppRunner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.host.is_some() {
            return;
        }
        if let Err(err) = self.init_on_resume(event_loop) {
            self.fatal_error = Some(format!("D3D11 窗口初始化失败：{err}"));
            event_loop.exit();
        }
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, _cause: StartCause) {
        let now = Instant::now();
        let due = self.next_repaint_at.is_some_and(|t| now >= t);
        if due && self.app.as_ref().is_some_and(LaunchPadApp::should_render) {
            self.next_repaint_at = None;
            self.request_redraw_if_needed();
        }
        self.popups.request_due_redraws(now);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        {
            let Some(app) = self.app.as_mut() else {
                return;
            };
            self.popups.handle_user_event(&event, app);
        }

        let (Some(host), Some(app)) = (self.host.as_mut(), self.app.as_mut()) else {
            return;
        };
        let ctx = host.egui_ctx().clone();
        match event {
            UserEvent::BackgroundWake => {
                app.poll_background_events(&ctx);
                if let Err(err) = self.flush_pending_popup_opens(event_loop) {
                    self.fatal_error = Some(format!("弹窗初始化失败：{err}"));
                    event_loop.exit();
                    return;
                }
                if let Some(app) = &self.app {
                    if app.is_quitting {
                        event_loop.exit();
                        return;
                    }
                    if app.should_render() {
                        self.schedule_repaint_at(Instant::now());
                    }
                }
            }
            UserEvent::SelfTestWake => {
                let surface_sz = host.surface_size();
                app.process_self_test_cmds(&ctx, host.window(), surface_sz);
                let pending_popup_caps = app
                    .self_test
                    .as_mut()
                    .map(|st| std::mem::take(&mut st.pending_popup_captures))
                    .unwrap_or_default();
                for ev in app.take_synthetic_events() {
                    host.push_synthetic_event(ev);
                }
                if app.is_quitting {
                    event_loop.exit();
                    return;
                }
                if !pending_popup_caps.is_empty()
                    && let Err(err) =
                        self.process_selftest_popup_captures(event_loop, pending_popup_caps)
                {
                    self.fatal_error = Some(format!("弹窗自检截图失败：{err}"));
                    event_loop.exit();
                    return;
                }
                let status = self
                    .app
                    .as_ref()
                    .map(|a| (a.should_render(), a.has_pending_self_test_capture()));
                if let Some((should_render, has_cap)) = status {
                    if should_render && has_cap {
                        if let Err(err) = self.render_frame(Some(event_loop)) {
                            self.fatal_error = Some(format!("渲染失败：{err}"));
                            event_loop.exit();
                            return;
                        }
                        if let (Some(app), Some(host)) = (self.app.as_mut(), self.host.as_ref()) {
                            app.finish_pending_screen_capture(host.surface_size());
                        }
                    } else if should_render {
                        self.schedule_repaint_at(Instant::now());
                    }
                }
            }
            UserEvent::RequestRepaint {
                window_id,
                delay,
                pass_nr,
            } => {
                if window_id == host.window_id() && app.should_render() {
                    let current = ctx.cumulative_pass_nr_for(ViewportId::ROOT);
                    if pass_nr + 1 >= current {
                        self.schedule_delay(delay);
                    }
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if let Some(button) = self.floating.as_mut()
            && button.id() == window_id
            && let (Some(renderer), Some(app)) = (self.renderer.as_mut(), self.app.as_mut())
        {
            match button.event(event_loop, renderer, app, &event) {
                Ok(true) => {
                    if let Err(err) = self.recover_device_lost() {
                        self.fatal_error = Some(format!("设备重建失败：{err}"));
                        event_loop.exit();
                    }
                }
                Ok(false) => {}
                Err(err) => self.floating_button_error(err),
            }
            return;
        }
        if self.popups.owns_window(window_id) {
            let (Some(renderer), Some(app)) = (self.renderer.as_mut(), self.app.as_mut()) else {
                return;
            };
            match self.popups.handle_window_event(
                event_loop,
                renderer,
                app,
                &self.proxy,
                window_id,
                &event,
            ) {
                Ok((device_lost, theme_changed, main_need)) => {
                    if let Some(app) = self.app.as_mut() {
                        app.secondary_window_open = self.popups.any_open();
                    }
                    if device_lost {
                        if let Err(err) = self.recover_device_lost() {
                            self.fatal_error = Some(format!("设备重建失败：{err}"));
                            event_loop.exit();
                        }
                        return;
                    }
                    if theme_changed
                        && let (Some(host), Some(app)) = (self.host.as_ref(), self.app.as_mut())
                    {
                        app.handle_system_theme_change(host.egui_ctx());
                        self.popups.repaint_all_theme();
                    }
                    if main_need && self.app.as_ref().is_some_and(LaunchPadApp::should_render) {
                        self.schedule_repaint_at(Instant::now());
                    }
                    if let Err(err) = self.flush_pending_popup_opens(event_loop) {
                        self.fatal_error = Some(format!("弹窗切换失败：{err}"));
                        event_loop.exit();
                        return;
                    }
                    if self.app.as_ref().is_some_and(|a| a.is_quitting) {
                        event_loop.exit();
                    }
                }
                Err(err) => {
                    self.fatal_error = Some(format!("子窗口事件处理失败：{err}"));
                    event_loop.exit();
                }
            }
            return;
        }

        let Some(host) = self.host.as_mut() else {
            return;
        };
        if host.window_id() != window_id {
            return;
        }

        if matches!(event, WindowEvent::Resized(_) | WindowEvent::Focused(true))
            && let Some(app) = self.app.as_mut()
        {
            app.sync_taskbar_state(host.egui_ctx());
            if !app.visible_logical {
                self.redraw_pending = false;
            }
        }

        if matches!(event, WindowEvent::RedrawRequested) {
            self.redraw_pending = false;
            if self.app.as_ref().is_some_and(LaunchPadApp::should_render) {
                if let Err(err) = self.render_frame(Some(event_loop)) {
                    self.fatal_error = Some(format!("渲染失败：{err}"));
                    event_loop.exit();
                    return;
                }
                if self.app.as_ref().is_some_and(|a| a.is_quitting) {
                    event_loop.exit();
                }
            }
            return;
        }

        // Handle Apps / BrowserBack keys cleanly since egui::Key omits ContextMenu/BrowserBack.
        if let WindowEvent::KeyboardInput { event: key_ev, .. } = &event
            && key_ev.state == ElementState::Pressed
            && !key_ev.repeat
            && let Some(app) = self.app.as_mut()
        {
            match key_ev.physical_key {
                PhysicalKey::Code(KeyCode::ContextMenu) => {
                    app.queued_actions.push(GamepadAction::Menu);
                    self.schedule_repaint_at(Instant::now());
                    return;
                }
                PhysicalKey::Code(KeyCode::BrowserBack) => {
                    app.queued_actions.push(GamepadAction::Back);
                    self.schedule_repaint_at(Instant::now());
                    return;
                }
                _ => {}
            }
        }

        if self.app.as_ref().is_some_and(|a| a.env.is_self_test)
            && matches!(
                event,
                WindowEvent::CursorMoved { .. }
                    | WindowEvent::CursorEntered { .. }
                    | WindowEvent::CursorLeft { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
            )
        {
            return;
        }

        if let (Some(pages), Some(app)) = (self.pages.as_mut(), self.app.as_mut())
            && pages.input(app, host, &event)
        {
            return;
        }
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        match host.on_window_event(renderer, &event) {
            Ok(outcome) => {
                if outcome.device_lost {
                    if let Err(err) = self.recover_device_lost() {
                        self.fatal_error = Some(format!("设备重建失败：{err}"));
                        event_loop.exit();
                    }
                    return;
                }
                if outcome.theme_changed
                    && let Some(app) = self.app.as_mut()
                {
                    app.handle_system_theme_change(host.egui_ctx());
                    self.popups.repaint_all_theme();
                }
                if let Some(app) = self.app.as_mut() {
                    if matches!(event, WindowEvent::Focused(false))
                        && !app.env.is_self_test
                        && app.state.is_internal_dragging()
                    {
                        app.state.cancel_drag(&app.env, Instant::now());
                    }
                    if outcome.close_requested && !app.is_quitting {
                        if app.config().minimize_to_tray {
                            app.hide_animated(host.egui_ctx());
                        } else {
                            app.request_exit();
                            event_loop.exit();
                            return;
                        }
                    }
                    if outcome.repaint && app.should_render() {
                        self.schedule_repaint_at(Instant::now());
                    }
                }
            }
            Err(err) => {
                self.fatal_error = Some(format!("窗口事件处理失败：{err}"));
                event_loop.exit();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.sync_floating_button(event_loop);
        if let Err(err) = self.flush_pending_popup_opens(event_loop) {
            self.fatal_error = Some(format!("弹窗打开失败：{err}"));
            event_loop.exit();
            return;
        }

        let now = Instant::now();
        let (is_quitting, expired, should_render, timer_deadline, dwell_deadline) = {
            let Some(app) = self.app.as_mut() else {
                event_loop.set_control_flow(ControlFlow::Wait);
                return;
            };
            let quitting = app.is_quitting;
            let expired = app.state.check_expiries(now);
            let should_render = app.should_render();
            let timer_deadline = app.state.next_timer_deadline();
            let dwell_deadline = app.state.drag_next_wakeup(now);
            (
                quitting,
                expired,
                should_render,
                timer_deadline,
                dwell_deadline,
            )
        };

        if is_quitting {
            event_loop.exit();
            return;
        }

        if should_render {
            if expired {
                self.schedule_repaint_at(now);
            }
            if let Some(deadline) = timer_deadline {
                self.schedule_repaint_at(deadline);
            }
            if let Some(dwell_target) = dwell_deadline {
                self.schedule_repaint_at(dwell_target);
            }
        } else {
            self.next_repaint_at = None;
        }

        let update_deadline = self.poll_updates(now, event_loop);
        let backup_deadline = self.poll_backups(now);
        let page_deadline = if let (Some(pages), Some(app), Some(host)) =
            (self.pages.as_mut(), self.app.as_ref(), self.host.as_mut())
        {
            pages.idle(app, host, now)
        } else {
            None
        };
        let popup_deadline = self
            .popups
            .next_deadline()
            .into_iter()
            .chain(page_deadline)
            .chain(backup_deadline)
            .chain(update_deadline)
            .min();
        let earliest = match (
            if should_render {
                self.next_repaint_at
            } else {
                None
            },
            popup_deadline,
        ) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        if let Some(deadline) = earliest {
            if deadline <= now {
                if self.next_repaint_at.is_some_and(|t| t <= now) && should_render {
                    self.next_repaint_at = None;
                    self.request_redraw_if_needed();
                }
                self.popups.request_due_redraws(now);
                event_loop.set_control_flow(ControlFlow::Wait);
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.pages = None;
        if let Some(app) = self.app.as_mut() {
            app.on_exit();
        }
    }
}
