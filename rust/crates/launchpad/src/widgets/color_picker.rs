use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Mesh, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Vec2,
};
use lp_core::i18n::t;
use lp_core::theme::{format_rgb_hex, hsv_to_rgb, parse_color, rgb_to_hsv, try_parse_rgb_hex};

use crate::ui::settings::widgets::action_button;
use crate::ui::style::{ResolvedStyle, with_opacity};

#[derive(Debug, Clone)]
pub struct HsvColorPickerState {
    pub title: String,
    pub target_tag: String,
    pub initial_rgb: [u8; 3],
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub hex_input: String,
    pub request_hex_focus: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorPickerOutcome {
    Confirmed { target_tag: String, hex: String },
    Cancelled,
}

impl HsvColorPickerState {
    pub fn new(title: impl Into<String>, target_tag: impl Into<String>, initial_hex: &str) -> Self {
        let rgba = parse_color(initial_hex, "#FFFFFF");
        let rgb = [rgba[0], rgba[1], rgba[2]];
        let (h, s, v) = rgb_to_hsv(rgb);
        Self {
            title: title.into(),
            target_tag: target_tag.into(),
            initial_rgb: rgb,
            h,
            s,
            v,
            hex_input: format_rgb_hex(rgb),
            request_hex_focus: false,
        }
    }

    pub fn current_rgb(&self) -> [u8; 3] {
        hsv_to_rgb(self.h, self.s, self.v)
    }

    pub fn current_hex(&self) -> String {
        format_rgb_hex(self.current_rgb())
    }

    fn sync_hex_from_hsv(&mut self) {
        self.hex_input = self.current_hex();
    }
}

/// Renders a self-drawn modal HSV color picker (2D Saturation/Value mesh + Hue rainbow bar + `#RRGGBB` input).
/// Returns `Some(ColorPickerOutcome)` when confirmed or dismissed.
pub fn render_color_picker_modal(
    ui: &mut egui::Ui,
    bounds: Rect,
    picker: &mut Option<HsvColorPickerState>,
    style: &ResolvedStyle,
    opacity: f32,
) -> Option<ColorPickerOutcome> {
    let mut state = picker.take()?;
    let mut outcome = None;

    let backdrop_resp = ui.interact(
        bounds,
        ui.make_persistent_id("lp_hsv_picker_backdrop"),
        Sense::click(),
    );
    ui.painter().rect_filled(
        bounds,
        CornerRadius::same(if style.is_frosted { 8 } else { 16 }),
        with_opacity(Color32::from_rgba_unmultiplied(0, 0, 0, 100), opacity),
    );

    let card_size = Vec2::new(316.0, 344.0);
    let card_rect = Rect::from_center_size(bounds.center(), card_size);
    let _card_guard = ui.interact(
        card_rect,
        ui.make_persistent_id("lp_hsv_picker_card"),
        Sense::click(),
    );

    ui.painter().rect_filled(
        card_rect,
        CornerRadius::same(16),
        with_opacity(style.popup_surface, opacity),
    );
    ui.painter().rect_stroke(
        card_rect,
        CornerRadius::same(16),
        Stroke::new(1.0, with_opacity(style.popup_border, opacity)),
        StrokeKind::Inside,
    );

    let inner = card_rect.shrink(18.0);
    let mut col_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );

    col_ui.label(
        egui::RichText::new(format!("{} · {}", t("选择颜色"), state.title))
            .font(FontId::proportional(15.0))
            .strong()
            .color(with_opacity(style.popup_text, opacity)),
    );
    col_ui.add_space(10.0);

    // 1. 2D Saturation (X: 0..1) × Value (Y: 1..0) gradient canvas
    let sv_size = Vec2::new(inner.width(), 152.0);
    let (sv_rect, sv_resp) = col_ui.allocate_exact_size(sv_size, Sense::click_and_drag());
    sv_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "HSV SV"));
    if (sv_resp.clicked() || sv_resp.dragged())
        && let Some(pos) = sv_resp.interact_pointer_pos()
    {
        state.s = ((pos.x - sv_rect.left()) / sv_rect.width().max(1.0)).clamp(0.0, 1.0);
        state.v = (1.0 - (pos.y - sv_rect.top()) / sv_rect.height().max(1.0)).clamp(0.0, 1.0);
        state.sync_hex_from_hsv();
    }
    paint_sv_gradient_mesh(col_ui.painter(), sv_rect, state.h, opacity);
    col_ui.painter().rect_stroke(
        sv_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, with_opacity(style.popup_border, opacity)),
        StrokeKind::Outside,
    );

    let cursor_pos = Pos2::new(
        sv_rect.left() + state.s * sv_rect.width(),
        sv_rect.top() + (1.0 - state.v) * sv_rect.height(),
    );
    col_ui.painter().circle_stroke(
        cursor_pos,
        6.5,
        Stroke::new(2.0, with_opacity(Color32::BLACK, opacity * 0.55)),
    );
    col_ui.painter().circle_stroke(
        cursor_pos,
        5.5,
        Stroke::new(2.0, with_opacity(Color32::WHITE, opacity)),
    );

    col_ui.add_space(12.0);

    // 2. Hue rainbow slider bar (0..360°)
    let hue_size = Vec2::new(inner.width(), 18.0);
    let (hue_rect, hue_resp) = col_ui.allocate_exact_size(hue_size, Sense::click_and_drag());
    hue_resp.widget_info(|| egui::WidgetInfo::slider(true, f64::from(state.h), "Hue"));
    if (hue_resp.clicked() || hue_resp.dragged())
        && let Some(pos) = hue_resp.interact_pointer_pos()
    {
        let t_h = ((pos.x - hue_rect.left()) / hue_rect.width().max(1.0)).clamp(0.0, 1.0);
        state.h = (t_h * 360.0).min(359.9);
        state.sync_hex_from_hsv();
    }
    paint_hue_rainbow_mesh(col_ui.painter(), hue_rect, opacity);
    col_ui.painter().rect_stroke(
        hue_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, with_opacity(style.popup_border, opacity)),
        StrokeKind::Outside,
    );

    let hx = hue_rect.left() + (state.h / 360.0).clamp(0.0, 1.0) * hue_rect.width();
    let knob_rect = Rect::from_center_size(
        Pos2::new(hx, hue_rect.center().y),
        Vec2::new(8.0, hue_rect.height() + 4.0),
    );
    col_ui.painter().rect_filled(
        knob_rect,
        CornerRadius::same(3),
        with_opacity(Color32::WHITE, opacity),
    );
    col_ui.painter().rect_stroke(
        knob_rect,
        CornerRadius::same(3),
        Stroke::new(1.2, with_opacity(Color32::from_gray(80), opacity)),
        StrokeKind::Inside,
    );

    col_ui.add_space(14.0);

    // 3. Swatch preview (Old | New) + Hex `#RRGGBB` input
    let cur_rgb = state.current_rgb();
    let mut hex_enter_pressed = false;
    col_ui.horizontal(|row| {
        let (swatch_rect, _) = row.allocate_exact_size(Vec2::new(64.0, 32.0), Sense::hover());
        let left_half = Rect::from_min_max(
            swatch_rect.min,
            Pos2::new(swatch_rect.center().x, swatch_rect.bottom()),
        );
        let right_half = Rect::from_min_max(
            Pos2::new(swatch_rect.center().x, swatch_rect.top()),
            swatch_rect.max,
        );
        row.painter().rect_filled(
            left_half,
            CornerRadius {
                nw: 8,
                sw: 8,
                ne: 0,
                se: 0,
            },
            with_opacity(
                Color32::from_rgb(
                    state.initial_rgb[0],
                    state.initial_rgb[1],
                    state.initial_rgb[2],
                ),
                opacity,
            ),
        );
        row.painter().rect_filled(
            right_half,
            CornerRadius {
                nw: 0,
                sw: 0,
                ne: 8,
                se: 8,
            },
            with_opacity(
                Color32::from_rgb(cur_rgb[0], cur_rgb[1], cur_rgb[2]),
                opacity,
            ),
        );
        row.painter().rect_stroke(
            swatch_rect,
            CornerRadius::same(8),
            Stroke::new(1.0, with_opacity(style.popup_border, opacity)),
            StrokeKind::Inside,
        );

        row.add_space(10.0);
        row.label(
            egui::RichText::new(t("十六进制"))
                .font(FontId::proportional(12.0))
                .color(with_opacity(style.popup_text, opacity * 0.78)),
        );
        row.add_space(6.0);

        let box_w = row.available_width().max(84.0);
        let (box_rect, _) = row.allocate_exact_size(Vec2::new(box_w, 32.0), Sense::hover());
        row.painter().rect_filled(
            box_rect,
            CornerRadius::same(8),
            with_opacity(style.sub_panel_bg, opacity),
        );
        let valid_hex = try_parse_rgb_hex(&state.hex_input).is_some();
        row.painter().rect_stroke(
            box_rect,
            CornerRadius::same(8),
            Stroke::new(
                1.0,
                with_opacity(
                    if valid_hex {
                        style.popup_border
                    } else {
                        Color32::from_rgb(220, 76, 76)
                    },
                    opacity,
                ),
            ),
            StrokeKind::Inside,
        );

        let mut edit_ui = row.new_child(
            egui::UiBuilder::new()
                .max_rect(box_rect.shrink2(Vec2::new(10.0, 5.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        let te = edit_ui.add(
            egui::TextEdit::singleline(&mut state.hex_input)
                .id(edit_ui.make_persistent_id("lp_hsv_hex_input"))
                .frame(egui::Frame::NONE)
                .font(FontId::monospace(13.0))
                .text_color(with_opacity(style.popup_text, opacity))
                .char_limit(7)
                .desired_width(box_rect.width() - 20.0),
        );
        if state.request_hex_focus {
            te.request_focus();
            state.request_hex_focus = false;
        }
        if te.changed()
            && let Some(parsed) = try_parse_rgb_hex(&state.hex_input)
        {
            let (nh, ns, nv) = rgb_to_hsv(parsed);
            if ns > 0.001 {
                state.h = nh;
            }
            state.s = ns;
            state.v = nv;
        }
        if te.lost_focus() && edit_ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            hex_enter_pressed = true;
        }
    });

    col_ui.add_space(16.0);

    // 4. Footer buttons: Cancel / Confirm
    let mut picker_style = *style;
    picker_style.text_primary = style.popup_text;
    picker_style.border = style.popup_border;
    picker_style.hover = style.popup_hover;

    col_ui.with_layout(Layout::right_to_left(Align::Center), |btns| {
        if action_button(
            btns,
            "hsv_picker_confirm",
            t("确定"),
            Vec2::new(76.0, 32.0),
            true,
            true,
            &picker_style,
        )
        .clicked()
            || hex_enter_pressed
        {
            let final_hex = try_parse_rgb_hex(&state.hex_input)
                .map(format_rgb_hex)
                .unwrap_or_else(|| state.current_hex());
            outcome = Some(ColorPickerOutcome::Confirmed {
                target_tag: state.target_tag.clone(),
                hex: final_hex,
            });
        }
        btns.add_space(8.0);
        if action_button(
            btns,
            "hsv_picker_cancel",
            t("取消"),
            Vec2::new(72.0, 32.0),
            true,
            false,
            &picker_style,
        )
        .clicked()
        {
            outcome = Some(ColorPickerOutcome::Cancelled);
        }
    });

    if outcome.is_none() {
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let click_out = backdrop_resp.clicked()
            && ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !card_rect.contains(p));
        if esc || click_out {
            outcome = Some(ColorPickerOutcome::Cancelled);
        }
    }

    if outcome.is_none() {
        *picker = Some(state);
    }
    outcome
}

/// Renders a clickable color swatch row (`[Title]   [#RRGGBB]   [Color Chip]`) used in Theme Center & Icon Appearance.
pub fn color_swatch_button(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    hex_value: &str,
    width: f32,
    style: &ResolvedStyle,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::click());
    let _ = ui.make_persistent_id(id);
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{label} {hex_value}"))
    });

    let bg = if resp.hovered() {
        style.hover
    } else {
        style.sub_panel_bg
    };
    ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, style.border),
        StrokeKind::Inside,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    ui.painter().text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        style.text_primary,
    );

    let chip_rect = Rect::from_min_size(
        Pos2::new(rect.right() - 32.0, rect.center().y - 10.0),
        Vec2::splat(20.0),
    );
    let rgba = parse_color(hex_value, "#FFFFFF");
    ui.painter().rect_filled(
        chip_rect,
        CornerRadius::same(6),
        Color32::from_rgb(rgba[0], rgba[1], rgba[2]),
    );
    ui.painter().rect_stroke(
        chip_rect,
        CornerRadius::same(6),
        Stroke::new(1.0, style.border),
        StrokeKind::Inside,
    );

    ui.painter().text(
        Pos2::new(chip_rect.left() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        hex_value.to_uppercase(),
        FontId::monospace(11.5),
        style.text_secondary,
    );

    resp
}

fn paint_sv_gradient_mesh(painter: &egui::Painter, rect: Rect, hue_deg: f32, opacity: f32) {
    const COLS: usize = 20;
    const ROWS: usize = 14;
    let mut mesh = Mesh::default();
    mesh.vertices.reserve((COLS + 1) * (ROWS + 1));
    mesh.indices.reserve(COLS * ROWS * 6);

    for r in 0..=ROWS {
        let ty = r as f32 / ROWS as f32;
        let v = 1.0 - ty;
        let y = rect.top() + ty * rect.height();
        for c in 0..=COLS {
            let tx = c as f32 / COLS as f32;
            let x = rect.left() + tx * rect.width();
            let rgb = hsv_to_rgb(hue_deg, tx, v);
            let col = with_opacity(Color32::from_rgb(rgb[0], rgb[1], rgb[2]), opacity);
            mesh.colored_vertex(Pos2::new(x, y), col);
        }
    }
    let stride = (COLS + 1) as u32;
    for r in 0..(ROWS as u32) {
        for c in 0..(COLS as u32) {
            let i0 = r * stride + c;
            let i1 = i0 + 1;
            let i2 = i0 + stride;
            let i3 = i2 + 1;
            mesh.add_triangle(i0, i2, i1);
            mesh.add_triangle(i1, i2, i3);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_hue_rainbow_mesh(painter: &egui::Painter, rect: Rect, opacity: f32) {
    const SEGMENTS: usize = 36;
    let mut mesh = Mesh::default();
    mesh.vertices.reserve((SEGMENTS + 1) * 2);
    mesh.indices.reserve(SEGMENTS * 6);

    for i in 0..=SEGMENTS {
        let t = i as f32 / SEGMENTS as f32;
        let h = (t * 360.0).min(359.99);
        let rgb = hsv_to_rgb(h, 1.0, 1.0);
        let col = with_opacity(Color32::from_rgb(rgb[0], rgb[1], rgb[2]), opacity);
        let x = rect.left() + t * rect.width();
        mesh.colored_vertex(Pos2::new(x, rect.top()), col);
        mesh.colored_vertex(Pos2::new(x, rect.bottom()), col);
    }
    for i in 0..(SEGMENTS as u32) {
        let base = i * 2;
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base + 2, base + 1, base + 3);
    }
    painter.add(Shape::mesh(mesh));
}
