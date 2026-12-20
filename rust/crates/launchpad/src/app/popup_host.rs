use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use egui::ViewportId;
use lp_platform::startup::{StartupError, configure_blocking};
use lp_platform::window::{WindowHandle, WindowMaterial};
use lp_render::{HostEventOutcome, Renderer, WindowHost, default_window_attributes};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};

use super::UserEvent;

pub(crate) const CLEAR_TRANSPARENT: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

pub(crate) struct StartupJob {
    pub(crate) rx: Receiver<Result<(), StartupError>>,
    pub(crate) prev_auto_start: bool,
    pub(crate) prev_admin: bool,
}

impl StartupJob {
    pub(crate) fn spawn(
        proxy: &EventLoopProxy<UserEvent>,
        prev_auto_start: bool,
        prev_admin: bool,
        enabled: bool,
        administrator: bool,
    ) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let proxy_bg = proxy.clone();
        std::thread::Builder::new()
            .name("lp-startup-cfg".to_string())
            .spawn(move || {
                let res = configure_blocking(enabled, administrator);
                let _ = tx.send(res);
                let _ = proxy_bg.send_event(UserEvent::BackgroundWake);
            })
            .ok();
        Self {
            rx,
            prev_auto_start,
            prev_admin,
        }
    }
}

pub(crate) struct PopupHost {
    pub(crate) host: WindowHost,
    pub(crate) handle: WindowHandle,
    pub(crate) redraw_pending: bool,
    pub(crate) next_repaint_at: Option<Instant>,
    pub(crate) win_modifier_held: bool,
    material: WindowMaterial,
    pub(crate) was_focused: bool,
    pub(crate) created_at: Instant,
}

impl PopupHost {
    pub(crate) fn new(
        event_loop: &ActiveEventLoop,
        renderer: &Renderer,
        proxy: &EventLoopProxy<UserEvent>,
        title: &str,
        width_dip: f32,
        height_dip: f32,
    ) -> anyhow::Result<Self> {
        let attrs = default_window_attributes(title, f64::from(width_dip), f64::from(height_dip));
        let proxy_cb = proxy.clone();
        let host = WindowHost::new(event_loop, renderer, attrs, move |win_id, delay, pass| {
            let _ = proxy_cb.send_event(UserEvent::RequestRepaint {
                window_id: win_id,
                delay,
                pass_nr: pass,
            });
        })?;
        lp_platform::fonts::install_system_fonts(host.egui_ctx());
        let handle = WindowHandle::from_raw_hwnd(host.raw_hwnd());
        handle.ensure_borderless_toolwindow();
        Ok(Self {
            host,
            handle,
            redraw_pending: false,
            next_repaint_at: None,
            win_modifier_held: false,
            material: WindowMaterial::default(),
            was_focused: false,
            created_at: Instant::now(),
        })
    }

    pub(crate) fn sync_backdrop(
        &mut self,
        config: &lp_core::config::LauncherConfig,
        system_dark: bool,
    ) -> bool {
        let resolved = lp_core::theme::resolve(config, None, system_dark);
        self.sync_backdrop_profile(&resolved)
    }

    pub(crate) fn sync_backdrop_profile(
        &mut self,
        profile: &lp_core::config::ThemeProfile,
    ) -> bool {
        let strength = if profile.material == "Frosted" {
            lp_core::theme::glass_strength(profile) as f32
        } else {
            0.
        };
        self.material
            .sync(self.handle, profile.base_theme == "Dark", strength, 1.)
    }

    pub(crate) fn schedule_delay(&mut self, delay: Duration) {
        if delay == Duration::MAX {
            return;
        }
        self.schedule_at(Instant::now() + delay);
    }

    pub(crate) fn schedule_at(&mut self, target: Instant) {
        self.next_repaint_at = Some(match self.next_repaint_at {
            Some(prev) => prev.min(target),
            None => target,
        });
    }

    pub(crate) fn request_redraw_if_needed(&mut self) {
        if !self.redraw_pending {
            self.redraw_pending = true;
            self.host.window().request_redraw();
        }
    }

    pub(crate) fn on_repaint_request(&mut self, delay: Duration, pass_nr: u64) {
        let cur = self
            .host
            .egui_ctx()
            .cumulative_pass_nr_for(ViewportId::ROOT);
        if pass_nr + 1 >= cur {
            self.schedule_delay(delay);
        }
    }

    pub(crate) fn request_due_redraw(&mut self, now: Instant) {
        if self.next_repaint_at.is_some_and(|t| t <= now) {
            self.next_repaint_at = None;
            self.request_redraw_if_needed();
        }
    }

    pub(crate) fn recreate_surface(&mut self, renderer: &Renderer) -> anyhow::Result<()> {
        self.host.recreate_surface(renderer)?;
        self.host.reset_egui_textures();
        self.schedule_at(Instant::now());
        Ok(())
    }

    pub(crate) fn forward_window_event(
        &mut self,
        renderer: &mut Renderer,
        event: &WindowEvent,
    ) -> anyhow::Result<HostEventOutcome> {
        if let WindowEvent::ModifiersChanged(mods) = event {
            self.win_modifier_held = mods.state().super_key();
        }
        let outcome = self.host.on_window_event(renderer, event)?;
        if outcome.repaint || outcome.theme_changed {
            self.schedule_at(Instant::now());
        }
        Ok(outcome)
    }
}
