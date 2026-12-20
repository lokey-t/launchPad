use egui::{Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions};
use lp_platform::launch::drag_threshold_px;
use lp_platform::window::{WindowHandle, cursor_position_px, floating_button_position};
use lp_render::{Renderer, WindowHost, default_window_attributes};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

use super::LaunchPadApp;

const SIZE: f64 = 48.0;

struct Press {
    cursor: (i32, i32),
    origin: [i32; 2],
    dragging: bool,
}

impl Press {
    fn update(&mut self, cursor: (i32, i32), threshold: (f32, f32)) -> Option<[i32; 2]> {
        let dx = cursor.0 - self.cursor.0;
        let dy = cursor.1 - self.cursor.1;
        self.dragging |= dx.abs() as f32 >= threshold.0 || dy.abs() as f32 >= threshold.1;
        self.dragging
            .then_some([self.origin[0] + dx, self.origin[1] + dy])
    }
}

pub(super) struct FloatingButton {
    host: WindowHost,
    handle: WindowHandle,
    icon: TextureHandle,
    press: Option<Press>,
    position: Option<[i32; 2]>,
    hovered: bool,
    expanded: bool,
}

impl FloatingButton {
    pub fn new(
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &LaunchPadApp,
    ) -> anyhow::Result<Self> {
        let attrs = default_window_attributes("LaunchPad Button", SIZE, SIZE).with_active(false);
        let host = WindowHost::new(event_loop, renderer, attrs, |_, _, _| {})?;
        let handle = WindowHandle::from_raw_hwnd(host.raw_hwnd());
        let image = image::load_from_memory_with_format(
            include_bytes!("../../../../../Assets/app.ico"),
            image::ImageFormat::Ico,
        )?
        .to_rgba8();
        let icon = host.egui_ctx().load_texture(
            "launchpad-button",
            ColorImage::from_rgba_unmultiplied(
                [image.width() as usize, image.height() as usize],
                &image,
            ),
            TextureOptions::LINEAR,
        );
        let position = app.config().floating_button_position;
        let [x, y] = floating_button_position(position, SIZE);
        let mut button = Self {
            host,
            handle,
            icon,
            press: None,
            position,
            hovered: false,
            expanded: app.visible_logical && !app.anim.is_closing(),
        };
        button.draw(event_loop, renderer)?;
        handle.show_floating_button(x, y);
        Ok(button)
    }

    pub fn id(&self) -> WindowId {
        self.host.window_id()
    }

    pub fn sync(&mut self, app: &LaunchPadApp) {
        let position = app.config().floating_button_position;
        if self.position != position && self.press.is_none() {
            self.position = position;
            let [x, y] = floating_button_position(position, SIZE);
            self.handle.move_to_px(x, y);
        }
        let expanded = app.visible_logical && !app.anim.is_closing();
        if expanded != self.expanded {
            self.expanded = expanded;
            self.host.window().request_redraw();
        }
    }

    fn draw(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
    ) -> anyhow::Result<bool> {
        let frame = self
            .host
            .run_frame(renderer, Some(event_loop), [0.; 4], None, |ui| {
                let rect = ui.max_rect();
                let tint = if self.press.is_some() {
                    180
                } else if self.hovered {
                    255
                } else {
                    230
                };
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().image(
                    self.icon.id(),
                    rect.shrink(if self.press.is_some() { 4. } else { 1. }),
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                    Color32::from_white_alpha(tint),
                );
                if self.expanded {
                    let dot = rect.right_bottom() - egui::vec2(7., 7.);
                    ui.painter().circle_filled(dot, 5., Color32::WHITE);
                    ui.painter()
                        .circle_filled(dot, 3.5, Color32::from_rgb(0, 120, 212));
                }
            })?;
        Ok(frame.device_lost)
    }

    pub fn event(
        &mut self,
        event_loop: &ActiveEventLoop,
        renderer: &mut Renderer,
        app: &mut LaunchPadApp,
        event: &WindowEvent,
    ) -> anyhow::Result<bool> {
        let window = self.host.window();
        match event {
            WindowEvent::RedrawRequested => return self.draw(event_loop, renderer),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                let outcome = self.host.on_window_event(renderer, event)?;
                self.host.window().request_redraw();
                return Ok(outcome.device_lost);
            }
            WindowEvent::CursorEntered { .. } | WindowEvent::CursorLeft { .. } => {
                self.hovered = matches!(event, WindowEvent::CursorEntered { .. });
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Pressed,
                ..
            } => {
                if let (Some(cursor), Ok(origin)) = (cursor_position_px(), window.outer_position())
                {
                    self.press = Some(Press {
                        cursor,
                        origin: [origin.x, origin.y],
                        dragging: false,
                    });
                }
            }
            WindowEvent::CursorMoved { .. } => {
                if let (Some(press), Some(cursor)) = (&mut self.press, cursor_position_px())
                    && let Some(next) = press.update(cursor, drag_threshold_px())
                {
                    let [x, y] = floating_button_position(Some(next), SIZE);
                    self.handle.move_to_px(x, y);
                }
                return Ok(false);
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Released,
                ..
            } => {
                // Only motion received during the press counts as a drag. The system
                // cursor may have moved again by the time the release is dispatched.
                if let Some(press) = self.press.take() {
                    if press.dragging {
                        if let Ok(pos) = window.outer_position() {
                            app.state.config.floating_button_position = Some([pos.x, pos.y]);
                            app.saver.queue_save(app.config());
                        }
                    } else {
                        app.toggle_main(&app.main_ctx.clone());
                    }
                }
            }
            WindowEvent::CloseRequested => {
                app.state.config.show_floating_button = false;
                app.saver.queue_save(app.config());
            }
            _ => return Ok(false),
        }
        window.request_redraw();
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_clicks_but_dragging_back_does_not() {
        let mut press = Press {
            cursor: (50, 30),
            origin: [40, 10],
            dragging: false,
        };
        let threshold = (4., 4.);
        assert_eq!(press.update((53, 28), threshold), None);
        assert_eq!(press.update((-20, 30), threshold), Some([-30, 10]));
        assert_eq!(press.update((50, 30), threshold), Some([40, 10]));
    }
}
