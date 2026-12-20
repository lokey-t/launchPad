use std::time::{Duration, Instant};

use lp_plugins::pages::browser::{PageStatus, Viewport, WebPages};
use lp_render::{Renderer, WindowHost};
use winit::{
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::EventLoopProxy,
};

use super::{LaunchPadApp, UserEvent};

pub(super) struct CategoryPages {
    pub(super) pages: WebPages,
    warm_at: Option<Instant>,
    warmed: bool,
    cursor: Option<(i32, i32)>,
    inside: bool,
    buttons: i32,
    modifiers: i32,
}

impl CategoryPages {
    pub fn new(app: &LaunchPadApp, proxy: EventLoopProxy<UserEvent>) -> Self {
        let pages = WebPages::new(app.plugin_host.clone(), move || {
            let _ = proxy.send_event(UserEvent::BackgroundWake);
        });
        Self {
            pages,
            warm_at: None,
            warmed: false,
            cursor: None,
            inside: false,
            buttons: 0,
            modifiers: 0,
        }
    }

    pub fn idle(
        &mut self,
        app: &LaunchPadApp,
        host: &mut WindowHost,
        now: Instant,
    ) -> Option<Instant> {
        if !app.visible_logical || app.anim.is_closing() {
            self.hide(host);
            self.warm_at = None;
        } else if !self.warmed {
            let due = *self.warm_at.get_or_insert(now + Duration::from_millis(800));
            if now >= due {
                self.warmed = true;
                self.warm_at = None;
                self.pages.warm(app.config());
            }
        }
        self.pages.poll_hidden(app.config());
        self.warm_at
            .into_iter()
            .chain(self.pages.next_expiry())
            .min()
    }

    fn hide(&mut self, host: &mut WindowHost) {
        self.pages.hide();
        host.release_page_layers();
        self.inside = false;
        self.buttons = 0;
    }

    pub fn prepare(&self, app: &mut LaunchPadApp) {
        let cache = &mut app.state.cached_pages;
        cache.clear();
        cache.extend(
            self.pages
                .cached_categories(&app.state.config)
                .map(str::to_owned),
        );
    }

    pub fn update(&mut self, app: &mut LaunchPadApp, host: &mut WindowHost, renderer: &Renderer) {
        let display = &app.state.page;
        let active = app.visible_logical && !app.anim.is_closing();
        let area = display.rect.filter(|_| active);
        if let Some(drop) = &app.drop_target {
            drop.exclude_rect(area.map(|r| [r.left(), r.top(), r.right(), r.bottom()]));
        }
        let (Some(rect), Some(id)) = (area, app.state.active_category_id.as_deref()) else {
            if display.cancelled {
                self.pages.cancel();
            }
            self.hide(host);
            return;
        };
        let scale = host.egui_ctx().pixels_per_point();
        let hwnd = host.surface().hwnd();
        let status = if let Ok(layers) = host.page_layers(renderer) {
            let vp = Viewport {
                hwnd,
                visual: layers.web_visual(),
                scale,
                bounds: [rect.left(), rect.top(), rect.right(), rect.bottom()]
                    .map(|x| (x * scale).round() as i32),
                system_dark: app.env.system_dark,
                system_animations: app.env.system_animations,
            };
            let status = self.pages.show(app.config(), id, vp);
            if layers.commit().is_ok() {
                status
            } else {
                PageStatus::Failed
            }
        } else {
            PageStatus::Failed
        };
        if status == PageStatus::Loading {
            if display.status != Some(status) {
                host.egui_ctx()
                    .request_repaint_after(Duration::from_secs(20));
            }
        } else if status != PageStatus::Ready {
            self.pages.cancel();
            self.hide(host);
        }
        if display.status != Some(status) {
            app.state.page.status = Some(status);
            host.egui_ctx().request_repaint();
        }
    }

    pub fn input(
        &mut self,
        app: &mut LaunchPadApp,
        host: &WindowHost,
        event: &WindowEvent,
    ) -> bool {
        use windows::Win32::UI::Controls::WM_MOUSELEAVE;
        use windows::Win32::UI::WindowsAndMessaging::*;
        if let WindowEvent::ModifiersChanged(m) = event {
            self.modifiers =
                (m.state().shift_key() as i32) * 4 + (m.state().control_key() as i32) * 8;
        }
        if let WindowEvent::CursorMoved { position, .. } = event {
            self.cursor = Some((position.x as i32, position.y as i32));
        }
        if matches!(event, WindowEvent::CursorLeft { .. }) {
            self.cursor = None;
        }
        let scale = host.egui_ctx().pixels_per_point();
        let rect = app.state.page.rect;
        let hit = app.state.page_input_enabled()
            && self.cursor.zip(rect).is_some_and(|((x, y), r)| {
                r.contains(egui::pos2(x as f32 / scale, y as f32 / scale))
            });
        if !hit && self.buttons == 0 {
            if std::mem::take(&mut self.inside) {
                let _ = self.pages.mouse(WM_MOUSELEAVE as i32, 0, 0, 0, 0, false);
            }
            if app.state.page.focused
                && matches!(
                    event,
                    WindowEvent::MouseInput {
                        state: ElementState::Pressed,
                        ..
                    }
                )
            {
                app.state.page.focused = false;
                app.handle.focus_keyboard();
            }
            return false;
        }
        let (Some(rect), Some((x, y))) = (rect, self.cursor) else {
            return false;
        };
        let x = x - (rect.left() * scale).round() as i32;
        let y = y - (rect.top() * scale).round() as i32;
        self.inside = true;
        let mut focus = false;
        let (kind, data) = match event {
            WindowEvent::CursorMoved { .. } => (WM_MOUSEMOVE, 0),
            WindowEvent::MouseInput { state, button, .. } => {
                let (flag, down, up) = match button {
                    MouseButton::Left => (1, WM_LBUTTONDOWN, WM_LBUTTONUP),
                    MouseButton::Right => (2, WM_RBUTTONDOWN, WM_RBUTTONUP),
                    MouseButton::Middle => (16, WM_MBUTTONDOWN, WM_MBUTTONUP),
                    _ => return false,
                };
                if *state == ElementState::Pressed {
                    self.buttons |= flag;
                    app.state.page.focused = true;
                    focus = true;
                    (down, 0)
                } else {
                    if self.buttons & flag == 0 {
                        return false;
                    }
                    self.buttons &= !flag;
                    (up, 0)
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (*x * 120., *y * 120.),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32, p.y as f32),
                };
                if dy.abs() >= dx.abs() {
                    (WM_MOUSEWHEEL, dy as i32 as u32)
                } else {
                    (WM_MOUSEHWHEEL, dx as i32 as u32)
                }
            }
            _ => return false,
        };
        let _ = self.pages.mouse(
            kind as i32,
            self.buttons | self.modifiers,
            data,
            x,
            y,
            focus,
        );
        kind != WM_MOUSEMOVE
    }
}
