use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use lp_core::i18n::t;

use crate::ui::settings::logic::{
    HOVER_MAX, HOVER_MIN, HOVER_STOPS, HoverDragState, HoverSliderField, snap_hover_value,
};
use crate::ui::style::{ResolvedStyle, with_opacity};

const TOGGLE_ON_GREEN: Color32 = Color32::from_rgb(0x34, 0xC7, 0x59);
const TOGGLE_OFF_LIGHT: Color32 = Color32::from_rgb(0xE5, 0xE7, 0xEB);
const TOGGLE_OFF_DARK: Color32 = Color32::from_rgb(0x3A, 0x3B, 0x41);
const SLIDER_FILL_LIGHT: Color32 = Color32::from_rgb(0x2E, 0x86, 0xD1);
const SLIDER_FILL_DARK: Color32 = Color32::from_rgb(0x4E, 0x93, 0xC9);
const KNOB_BORDER: Color32 = Color32::from_rgb(0xC9, 0xCD, 0xD4);

pub fn group_title(ui: &mut egui::Ui, label: &str, style: &ResolvedStyle) {
    ui.add_space(2.0);
    ui.label(
        egui::RichText::new(label)
            .font(FontId::proportional(12.5))
            .strong()
            .color(style.text_primary),
    );
    ui.add_space(4.0);
}

pub fn toggle_row(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    value: &mut bool,
    enabled: bool,
    style: &ResolvedStyle,
) -> bool {
    let mut changed = false;
    let avail_w = ui.available_width();
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 30.0), Sense::hover());

    let text_rect = Rect::from_min_max(
        row_rect.min,
        Pos2::new(
            (row_rect.right() - 56.0).max(row_rect.left() + 40.0),
            row_rect.bottom(),
        ),
    );
    ui.painter().text(
        Pos2::new(text_rect.left(), text_rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        if enabled {
            style.text_primary
        } else {
            style.text_hint
        },
    );

    let switch_rect = Rect::from_min_size(
        Pos2::new(row_rect.right() - 44.0, row_rect.center().y - 12.0),
        Vec2::new(44.0, 24.0),
    );
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(switch_rect, ui.make_persistent_id(id), sense);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *value, label));

    let alpha = if enabled { 1.0 } else { 0.45 };
    let off_col = if style.is_dark {
        TOGGLE_OFF_DARK
    } else {
        TOGGLE_OFF_LIGHT
    };
    let track_color = if *value {
        with_opacity(TOGGLE_ON_GREEN, alpha)
    } else {
        with_opacity(off_col, alpha)
    };
    ui.painter()
        .rect_filled(switch_rect, CornerRadius::same(12), track_color);

    let thumb_x = if *value {
        switch_rect.right() - 12.0
    } else {
        switch_rect.left() + 12.0
    };
    ui.painter().circle_filled(
        Pos2::new(thumb_x, switch_rect.center().y),
        9.0,
        with_opacity(Color32::WHITE, alpha),
    );

    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() && enabled {
        *value = !*value;
        changed = true;
    }
    changed
}

pub fn option_card_row(
    ui: &mut egui::Ui,
    id_prefix: &str,
    options: &[(&str, &str)],
    current: &str,
    style: &ResolvedStyle,
) -> Option<String> {
    let mut selected_next = None;
    ui.horizontal_wrapped(|row| {
        row.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
        for (value, label) in options {
            let active = *value == current;
            let text_w = row
                .painter()
                .layout_no_wrap(
                    (*label).to_string(),
                    FontId::proportional(12.5),
                    style.text_primary,
                )
                .size()
                .x;
            let btn_w = (text_w + 28.0).max(92.0);
            let (rect, resp) = row.allocate_exact_size(Vec2::new(btn_w, 38.0), Sense::click());
            let _ = row.make_persistent_id(format!("{id_prefix}_{value}"));
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, *label)
            });

            let bg = if active {
                style.accent_light
            } else if resp.hovered() {
                style.hover
            } else {
                style.sub_panel_bg
            };
            let (stroke_w, stroke_col) = if active {
                (2.0, style.accent_deep)
            } else {
                (1.0, style.border)
            };
            let fg = if active {
                style.text_primary
            } else {
                style.text_secondary
            };
            row.painter().rect_filled(rect, CornerRadius::same(10), bg);
            row.painter().rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(stroke_w, stroke_col),
                StrokeKind::Inside,
            );
            if resp.hovered() {
                row.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            row.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12.5),
                fg,
            );
            if resp.clicked() && !active {
                selected_next = Some((*value).to_string());
            }
        }
    });
    selected_next
}

pub fn action_button(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    min_size: Vec2,
    enabled: bool,
    accent: bool,
    style: &ResolvedStyle,
) -> egui::Response {
    let text_w = ui
        .painter()
        .layout_no_wrap(
            label.to_string(),
            FontId::proportional(12.5),
            style.text_primary,
        )
        .size()
        .x;
    let width = (text_w + 24.0).max(min_size.x);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, min_size.y), sense);
    let _ = ui.make_persistent_id(id);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));

    let alpha = if !enabled {
        0.42
    } else if resp.hovered() {
        0.84
    } else {
        1.0
    };
    let bg = if accent {
        with_opacity(style.accent_deep, alpha)
    } else if resp.hovered() && enabled {
        style.hover
    } else {
        with_opacity(style.sub_panel_bg, alpha)
    };
    let fg = if accent {
        with_opacity(style.tab_active_text, alpha)
    } else {
        with_opacity(style.text_primary, alpha)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), bg);
    if !accent {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0, with_opacity(style.border, alpha)),
            StrokeKind::Inside,
        );
    }
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        fg,
    );
    resp
}

pub fn hover_slider_row(
    ui: &mut egui::Ui,
    id: &str,
    field: HoverSliderField,
    value: &mut f64,
    drag_state: &mut HoverDragState,
    style: &ResolvedStyle,
) -> (bool, bool) {
    let mut changed = false;
    let mut released = false;
    let avail_w = ui.available_width();
    let (full_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 28.0), Sense::hover());

    let value_label = format!("{:.2} {}", *value, t("秒"));
    let val_w = 68.0;
    let track_area = Rect::from_min_max(
        full_rect.min,
        Pos2::new(
            (full_rect.right() - val_w).max(full_rect.left() + 80.0),
            full_rect.bottom(),
        ),
    );
    let track_resp = ui.interact(
        track_area,
        ui.make_persistent_id(id),
        Sense::click_and_drag(),
    );
    track_resp.widget_info(|| egui::WidgetInfo::slider(true, *value, id));

    let thumb_r = if track_resp.hovered() || track_resp.dragged() {
        9.0
    } else {
        8.0
    };
    let bar_left = track_area.left() + 8.0;
    let bar_right = (track_area.right() - 8.0).max(bar_left + 1.0);
    let bar_w = bar_right - bar_left;

    if track_resp.drag_started() {
        drag_state.begin(field, *value);
    }
    if track_resp.dragged() {
        let delta_x = track_resp.drag_delta().x;
        if let Some(snapped) = drag_state.drag_delta(field, delta_x, bar_w)
            && (snapped - *value).abs() > 1e-4
        {
            *value = snapped;
            changed = true;
        }
    } else if track_resp.clicked()
        && let Some(pos) = track_resp.interact_pointer_pos()
    {
        let ratio = ((pos.x - bar_left) / bar_w).clamp(0.0, 1.0);
        let target = HOVER_MIN + f64::from(ratio) * (HOVER_MAX - HOVER_MIN);
        let snapped = snap_hover_value(target);
        if (snapped - *value).abs() > 1e-4 {
            *value = snapped;
            changed = true;
        }
        released = true;
    }
    if track_resp.drag_stopped() {
        drag_state.end();
        released = true;
    }

    let frac = ((*value - HOVER_MIN) / (HOVER_MAX - HOVER_MIN)).clamp(0.0, 1.0) as f32;
    let cy = track_area.center().y;
    let track_bar = Rect::from_min_max(
        Pos2::new(bar_left, cy - 3.0),
        Pos2::new(bar_right, cy + 3.0),
    );
    let thumb_x = bar_left + bar_w * frac;
    let active_bar =
        Rect::from_min_max(Pos2::new(bar_left, cy - 3.0), Pos2::new(thumb_x, cy + 3.0));

    let off_col = if style.is_dark {
        TOGGLE_OFF_DARK
    } else {
        TOGGLE_OFF_LIGHT
    };
    let fill_col = if style.is_dark {
        SLIDER_FILL_DARK
    } else {
        SLIDER_FILL_LIGHT
    };

    ui.painter()
        .rect_filled(track_bar, CornerRadius::same(3), off_col);
    for stop in HOVER_STOPS {
        let sf = ((stop - HOVER_MIN) / (HOVER_MAX - HOVER_MIN)) as f32;
        let sx = bar_left + bar_w * sf;
        ui.painter().circle_filled(
            Pos2::new(sx, cy + 8.0),
            1.5,
            with_opacity(style.text_hint, 0.55),
        );
    }
    ui.painter()
        .rect_filled(active_bar, CornerRadius::same(3), fill_col);
    ui.painter()
        .circle_filled(Pos2::new(thumb_x, cy), thumb_r, Color32::WHITE);
    let knob_stroke = if track_resp.dragged() {
        Stroke::new(2.0, fill_col)
    } else {
        Stroke::new(1.2, KNOB_BORDER)
    };
    ui.painter()
        .circle_stroke(Pos2::new(thumb_x, cy), thumb_r, knob_stroke);

    if track_resp.hovered() || track_resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    ui.painter().text(
        Pos2::new(full_rect.right(), cy),
        Align2::RIGHT_CENTER,
        value_label,
        FontId::proportional(12.5),
        style.text_secondary,
    );

    (changed, released)
}
