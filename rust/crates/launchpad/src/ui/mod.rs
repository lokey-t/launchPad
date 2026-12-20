pub mod background;
pub mod dialogs;
pub mod folder;
pub mod hotkey_dialog;
pub mod icon_appearance;
pub mod main_window;
pub mod menu;
pub mod nav;
pub mod onboarding;
pub mod plugin_panel;
pub mod search;
pub mod settings;
pub mod style;
pub mod theme_center;
pub mod tray_menu;

use std::time::{Duration, Instant};

use egui::{Align, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use lp_core::motion::{AnimationMode, duration_ms, easing};

use crate::ui::style::{ResolvedStyle, with_opacity};

#[derive(Debug, Default)]
pub struct ToastState {
    message: Option<String>,
    expires_at: Option<Instant>,
    fade_started_at: Option<Instant>,
    fade_duration_ms: f32,
    fade_mode: AnimationMode,
    opacity: f32,
}

impl ToastState {
    pub fn show(&mut self, msg: impl Into<String>, mode_str: &str, sys_anim: bool, now: Instant) {
        self.message = Some(msg.into());
        self.expires_at = Some(now + Duration::from_secs(4));
        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, sys_anim, 160.0);
        if dur <= 0.0 {
            self.opacity = 1.0;
            self.fade_started_at = None;
        } else {
            self.opacity = 0.0;
            self.fade_started_at = Some(now);
            self.fade_duration_ms = dur;
            self.fade_mode = mode;
        }
    }

    pub fn expiry_instant(&self) -> Option<Instant> {
        self.expires_at
    }

    pub fn is_fading(&self) -> bool {
        self.fade_started_at.is_some()
    }

    pub fn check_expiry(&mut self, now: Instant) -> bool {
        if let Some(exp) = self.expires_at
            && now >= exp
        {
            self.message = None;
            self.expires_at = None;
            self.fade_started_at = None;
            self.opacity = 0.0;
            return true;
        }
        false
    }

    pub fn step(&mut self, now: Instant) -> bool {
        let Some(started) = self.fade_started_at else {
            return false;
        };
        let raw = (now.saturating_duration_since(started).as_secs_f32() * 1000.0
            / self.fade_duration_ms.max(0.001))
        .clamp(0.0, 1.0);
        self.opacity = easing(self.fade_mode).ease(raw);
        if raw >= 1.0 {
            self.opacity = 1.0;
            self.fade_started_at = None;
            false
        } else {
            true
        }
    }

    pub fn active_message(&self) -> Option<(&str, f32)> {
        self.message.as_deref().map(|m| (m, self.opacity))
    }
}

/// Horizontal category pan/scroll state matching C# `MainWindow.CategoryPan.cs`.
#[derive(Debug, Default)]
pub struct CategoryPanState {
    pub scroll_x: f32,
    pub max_scroll_x: f32,
    pressed: bool,
    panning: bool,
    press_start_x: f32,
    press_start_scroll: f32,
    pub pending_click_tab: Option<Option<String>>,
}

impl CategoryPanState {
    pub fn clamp(&mut self, max_scroll_x: f32) {
        self.max_scroll_x = max_scroll_x.max(0.0);
        self.scroll_x = self.scroll_x.clamp(0.0, self.max_scroll_x);
    }

    pub fn reveal_tab_rect(&mut self, tab_left_content: f32, tab_width: f32, viewport_w: f32) {
        let left_in_vp = tab_left_content - self.scroll_x;
        let right_in_vp = left_in_vp + tab_width;
        if left_in_vp < 0.0 {
            self.scroll_x = (self.scroll_x + left_in_vp).clamp(0.0, self.max_scroll_x);
        } else if right_in_vp > viewport_w {
            self.scroll_x =
                (self.scroll_x + right_in_vp - viewport_w).clamp(0.0, self.max_scroll_x);
        }
    }

    pub fn on_wheel(&mut self, delta_y: f32) -> bool {
        if self.max_scroll_x <= 0.0 || delta_y.abs() < 0.01 {
            return false;
        }
        let next = (self.scroll_x - delta_y * 0.65).clamp(0.0, self.max_scroll_x);
        let moved = (next - self.scroll_x).abs() > 0.1;
        self.scroll_x = next;
        moved
    }

    pub fn edge_auto_scroll(&mut self, pointer_x_in_strip: f32, strip_width: f32) -> bool {
        if self.max_scroll_x <= 0.0 {
            return false;
        }
        let delta = if pointer_x_in_strip < 22.0 {
            -8.0
        } else if pointer_x_in_strip > strip_width - 22.0 {
            8.0
        } else {
            0.0
        };
        if delta == 0.0 {
            return false;
        }
        let next = (self.scroll_x + delta).clamp(0.0, self.max_scroll_x);
        let moved = (next - self.scroll_x).abs() > 0.1;
        self.scroll_x = next;
        moved
    }

    pub fn handle_strip_pointer(
        &mut self,
        ui: &egui::Ui,
        strip_rect: Rect,
        hovered_tab: Option<Option<String>>,
    ) -> Option<Option<String>> {
        if self.max_scroll_x <= 0. || !ui.input(|i| i.focused) {
            self.cancel_press();
            return None;
        }
        let (pressed, down, released, pos) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
            )
        });
        if pressed
            && let Some(p) = pos
            && strip_rect.contains(p)
        {
            self.pressed = true;
            self.panning = false;
            self.pending_click_tab = hovered_tab;
            self.press_start_x = p.x;
            self.press_start_scroll = self.scroll_x;
        }
        if !self.pressed {
            return None;
        }
        if let Some(pos) = pos {
            let delta = pos.x - self.press_start_x;
            self.panning |= delta.abs() > 6.;
            if self.panning {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                self.scroll_x = (self.press_start_scroll - delta).clamp(0., self.max_scroll_x);
            }
        }
        if released || !down {
            let tab = if released && !self.panning {
                self.pending_click_tab.take()
            } else {
                None
            };
            self.cancel_press();
            return tab;
        }
        None
    }
    pub fn cancel_press(&mut self) {
        self.pressed = false;
        self.panning = false;
        self.pending_click_tab = None;
    }

    pub fn is_panning(&self) -> bool {
        self.panning
    }
}

pub fn render_toast(
    ui: &egui::Ui,
    card_rect: Rect,
    msg: &str,
    style: &ResolvedStyle,
    opacity: f32,
) {
    let galley = ui.painter().layout(
        msg.to_string(),
        FontId::proportional(13.0),
        with_opacity(style.text_primary, opacity),
        510.0 - 40.0,
    );
    let pad = Vec2::new(20.0, 12.0);
    let size = galley.size() + pad * 2.0;
    let rect = Rect::from_center_size(
        Pos2::new(
            card_rect.center().x,
            card_rect.bottom() - 62.0 - size.y * 0.5,
        ),
        size,
    );
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(13),
        with_opacity(style.panel_bg, opacity),
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(13),
        Stroke::new(1.0, with_opacity(style.accent_deep, opacity)),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.min + pad, galley, Color32::TRANSPARENT);
}

pub fn paint_texture_fit(painter: &Painter, tex: &egui::TextureHandle, bounds: Rect, opacity: f32) {
    let tex_sz = tex.resolution_vec2();
    if tex_sz.x <= 0.0 || tex_sz.y <= 0.0 || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return;
    }
    let scale = (bounds.width() / tex_sz.x).min(bounds.height() / tex_sz.y);
    let draw_rect = Rect::from_center_size(bounds.center(), tex_sz * scale);
    let tint = with_opacity(Color32::WHITE, opacity);
    painter.image(
        tex.id(),
        draw_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        tint,
    );
}

pub fn paint_app_placeholder(
    painter: &Painter,
    bounds: Rect,
    name: &str,
    style: &ResolvedStyle,
    opacity: f32,
) {
    painter.rect_filled(
        bounds.shrink(3.0),
        CornerRadius::same(10),
        with_opacity(style.sub_panel_bg, opacity),
    );
    let initial = name
        .chars()
        .next()
        .map_or_else(|| "?".to_string(), |c| c.to_uppercase().to_string());
    painter.text(
        bounds.center(),
        egui::Align2::CENTER_CENTER,
        initial,
        FontId::proportional((bounds.height() * 0.36).clamp(10.0, 22.0)),
        with_opacity(style.text_hint, opacity),
    );
}

pub fn paint_two_line_label(painter: &Painter, bounds: Rect, text: &str, color: Color32) {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_string(),
        egui::TextFormat {
            font_id: FontId::proportional(11.0),
            color,
            ..Default::default()
        },
    );
    job.halign = Align::Center;
    job.wrap = egui::text::TextWrapping {
        max_width: bounds.width().max(16.0),
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    painter.galley(
        Pos2::new(bounds.center().x, bounds.top()),
        galley,
        Color32::TRANSPARENT,
    );
}
