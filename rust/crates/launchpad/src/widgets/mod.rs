pub mod color_picker;
pub mod icon_surface;
pub mod plugin_effect;
pub mod preview_icons;

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::ui::style::{ResolvedStyle, with_opacity};

const TRACK_OFF_LIGHT: Color32 = Color32::from_rgb(0xE5, 0xE7, 0xEB);
const TRACK_OFF_DARK: Color32 = Color32::from_rgb(0x3A, 0x3B, 0x41);
const KNOB_BORDER: Color32 = Color32::from_rgb(0xC9, 0xCD, 0xD4);

/// Renders a horizontal slider matching `Themes/ThemeCenter.xaml`'s `OpacitySlider` template
/// (6px rounded track, `accent_deep` active fill, 16px -> 18px hover/drag white circular thumb).
#[allow(clippy::too_many_arguments)]
pub fn opacity_slider(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    step: f64,
    enabled: bool,
    style: &ResolvedStyle,
) -> bool {
    let mut changed = false;
    let avail_w = ui.available_width().max(80.0);
    let (full_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 30.0), Sense::hover());

    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(full_rect, ui.make_persistent_id(id), sense);
    resp.widget_info(|| egui::WidgetInfo::slider(enabled, *value, id));

    let span = (max - min).max(1e-6);
    let bar_left = full_rect.left() + 9.0;
    let bar_right = (full_rect.right() - 9.0).max(bar_left + 1.0);
    let bar_w = bar_right - bar_left;

    if enabled
        && (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let ratio = f64::from(((pos.x - bar_left) / bar_w).clamp(0.0, 1.0));
        let mut target = min + ratio * span;
        if step > 0.0 {
            target = ((target - min) / step).round() * step + min;
        }
        target = target.clamp(min, max);
        if (target - *value).abs() > 1e-5 {
            *value = target;
            changed = true;
        }
    }

    let alpha = if enabled { 1.0 } else { 0.45 };
    let frac = ((*value - min) / span).clamp(0.0, 1.0) as f32;
    let cy = full_rect.center().y;
    let track_bar = Rect::from_min_max(
        Pos2::new(bar_left, cy - 3.0),
        Pos2::new(bar_right, cy + 3.0),
    );
    let thumb_x = bar_left + bar_w * frac;
    let fill_bar = Rect::from_min_max(Pos2::new(bar_left, cy - 3.0), Pos2::new(thumb_x, cy + 3.0));

    let off_col = if style.is_dark {
        TRACK_OFF_DARK
    } else {
        TRACK_OFF_LIGHT
    };
    ui.painter().rect_filled(
        track_bar,
        CornerRadius::same(3),
        with_opacity(off_col, alpha),
    );
    ui.painter().rect_filled(
        fill_bar,
        CornerRadius::same(3),
        with_opacity(style.accent_deep, alpha),
    );

    let thumb_r = if enabled && (resp.hovered() || resp.dragged()) {
        9.0
    } else {
        8.0
    };
    ui.painter().circle_filled(
        Pos2::new(thumb_x, cy),
        thumb_r,
        with_opacity(Color32::WHITE, alpha),
    );
    let stroke = if enabled && resp.dragged() {
        Stroke::new(2.2, style.accent_deep)
    } else {
        Stroke::new(1.2, with_opacity(KNOB_BORDER, alpha))
    };
    ui.painter()
        .circle_stroke(Pos2::new(thumb_x, cy), thumb_r, stroke);

    if enabled && (resp.hovered() || resp.dragged()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    changed
}

/// Renders a custom rounded ComboBox trigger matching `Themes/ThemeCenter.xaml` (`SubPanelBg`, `8px` radius, `⌄` chevron).
pub fn combo_trigger_button(
    ui: &mut egui::Ui,
    id: &str,
    text: &str,
    badge: Option<&str>,
    width: f32,
    enabled: bool,
    style: &ResolvedStyle,
) -> (Rect, egui::Response) {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 34.0), sense);
    let _ = ui.make_persistent_id(id);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, enabled, text));

    let alpha = if enabled { 1.0 } else { 0.45 };
    let bg = if enabled && resp.hovered() {
        style.hover
    } else {
        with_opacity(style.sub_panel_bg, alpha)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, with_opacity(style.border, alpha)),
        StrokeKind::Inside,
    );
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        FontId::proportional(12.5),
        with_opacity(style.text_primary, alpha),
    );
    let text_pos = Pos2::new(rect.left() + 12.0, rect.center().y - galley.size().y * 0.5);
    let text_w = galley.size().x;
    ui.painter().galley(text_pos, galley, Color32::TRANSPARENT);

    if let Some(mark) = badge
        && !mark.is_empty()
    {
        ui.painter().text(
            Pos2::new(rect.left() + 18.0 + text_w, rect.center().y),
            Align2::LEFT_CENTER,
            mark,
            FontId::proportional(11.5),
            with_opacity(style.accent_deep, alpha),
        );
    }

    ui.painter().text(
        Pos2::new(rect.right() - 12.0, rect.center().y - 1.0),
        Align2::RIGHT_CENTER,
        "⌄",
        FontId::proportional(13.0),
        with_opacity(style.text_secondary, alpha),
    );

    (rect, resp)
}
