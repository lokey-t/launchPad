use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2,
};
use lp_core::config::ThemeProfile;
use lp_core::i18n::t;
use lp_core::theme::{
    SHADOW_CANVAS_MAX_DIST, clamp_sun_offset, shadow_from_sun_offset, sun_offset_from_shadow,
};

use crate::ui::settings::widgets::action_button;
use crate::ui::style::{ResolvedStyle, with_opacity};
use crate::widgets::icon_surface::{IconSurfaceParams, paint_icon_surface};
use crate::widgets::opacity_slider;
use crate::widgets::preview_icons::{PreviewAsset, paint_preview_icon};

pub const SHADOW_CANVAS_W: f32 = 272.0;
pub const SHADOW_CANVAS_H: f32 = 196.0;
const CANVAS_ICON_SIZE: f32 = 58.0;
const SUN_SIZE: f32 = 30.0;

#[derive(Debug, Clone)]
pub struct ShadowEditorState {
    pub direction_deg: f64,
    pub depth: f64,
    pub strength: f64,
    pub main_icon_box: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShadowEditorOutcome {
    Confirmed {
        direction_deg: f64,
        depth: f64,
        strength: f64,
    },
    Cancelled,
}

impl ShadowEditorState {
    pub fn new(direction_deg: f64, depth: f64, strength: f64, icon_size_mode: &str) -> Self {
        let main_icon_box = match icon_size_mode {
            "Small" => 52.0,
            "Large" => 80.0,
            _ => 64.0,
        };
        Self {
            direction_deg: if direction_deg.is_finite() {
                direction_deg.rem_euclid(360.0)
            } else {
                270.0
            },
            depth: if depth.is_finite() {
                depth.clamp(0.0, 10.0)
            } else {
                3.0
            },
            strength: if strength.is_finite() {
                strength.clamp(0.0, 1.0)
            } else {
                0.3
            },
            main_icon_box,
        }
    }
}

pub fn fmt_one_decimal_trim(v: f64) -> String {
    let rounded = (v * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 0.05 {
        format!("{:.0}", rounded.round())
    } else {
        format!("{rounded:.1}")
    }
}

pub fn format_shadow_editor_summary(dir_deg: f64, depth: f64, strength: f64) -> String {
    let deg_int = (dir_deg.round() as i32).rem_euclid(360);
    let dist_str = fmt_one_decimal_trim(depth);
    let pct_str = format!("{:.0}%", (strength.clamp(0.0, 1.0) * 100.0).round());
    t("方向 {0}° · 距离 {1:0.#} · 强度 {2:P0}")
        .replace("{0}", &deg_int.to_string())
        .replace("{1:0.#}", &dist_str)
        .replace("{2:P0}", &pct_str)
}

pub fn format_shadow_parent_summary(dir_deg: f64, depth: f64, strength: f64) -> String {
    let deg_int = (dir_deg.round() as i32).rem_euclid(360);
    let dist_str = fmt_one_decimal_trim(depth);
    let pct_str = format!("{:.0}%", (strength.clamp(0.0, 1.0) * 100.0).round());
    t("阴影 · 方向 {0}° · 距离 {1:0.#} · 强度 {2:P0}")
        .replace("{0}", &deg_int.to_string())
        .replace("{1:0.#}", &dist_str)
        .replace("{2:P0}", &pct_str)
}

pub fn render_shadow_editor_modal(
    ui: &mut egui::Ui,
    bounds: Rect,
    editor: &mut Option<ShadowEditorState>,
    base_draft: &ThemeProfile,
    style: &ResolvedStyle,
    opacity: f32,
) -> Option<ShadowEditorOutcome> {
    let mut state = editor.take()?;
    let mut outcome = None;

    let backdrop_resp = ui.interact(
        bounds,
        ui.make_persistent_id("lp_shadow_editor_backdrop"),
        Sense::click(),
    );
    ui.painter().rect_filled(
        bounds,
        CornerRadius::same(if style.is_frosted { 8 } else { 16 }),
        with_opacity(Color32::from_rgba_unmultiplied(0, 0, 0, 105), opacity),
    );

    let card_size = Vec2::new(476.0, 412.0);
    let card_rect = Rect::from_center_size(bounds.center(), card_size);
    let _card_guard = ui.interact(
        card_rect,
        ui.make_persistent_id("lp_shadow_editor_card"),
        Sense::click(),
    );

    ui.painter().rect_filled(
        card_rect,
        CornerRadius::same(18),
        with_opacity(style.popup_surface, opacity),
    );
    ui.painter().rect_stroke(
        card_rect,
        CornerRadius::same(18),
        Stroke::new(1.0, with_opacity(style.popup_border, opacity)),
        StrokeKind::Inside,
    );

    let mut dlg_style = *style;
    dlg_style.panel_bg = style.popup_surface;
    dlg_style.text_primary = style.popup_text;
    dlg_style.border = style.popup_border;
    dlg_style.hover = style.popup_hover;

    let inner = card_rect.shrink(22.0);
    let mut col = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );

    col.label(
        egui::RichText::new(t("拖动太阳调整阴影的方向与距离"))
            .font(FontId::proportional(16.0))
            .strong()
            .color(dlg_style.text_primary),
    );
    col.add_space(10.0);

    // Body: Left Sun Canvas (272×196) + Right Real-Size Live Preview
    let body_h = SHADOW_CANVAS_H;
    let body_rect = Rect::from_min_size(col.cursor().min, Vec2::new(inner.width(), body_h));
    col.allocate_space(Vec2::new(inner.width(), body_h));

    let canvas_rect =
        Rect::from_min_size(body_rect.min, Vec2::new(SHADOW_CANVAS_W, SHADOW_CANVAS_H));
    let canvas_resp = col.interact(
        canvas_rect,
        col.make_persistent_id("lp_shadow_sun_canvas"),
        Sense::click_and_drag(),
    );
    canvas_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Slider, true, t("拖动太阳调整阴影的方向与距离"))
    });

    let center = canvas_rect.center();
    if (canvas_resp.clicked() || canvas_resp.dragged())
        && let Some(pos) = canvas_resp.interact_pointer_pos()
    {
        let raw_dx = f64::from(pos.x - center.x);
        let raw_dy = f64::from(pos.y - center.y);
        let (cdx, cdy) = clamp_sun_offset(raw_dx, raw_dy, SHADOW_CANVAS_MAX_DIST);
        let (ndir, ndepth) = shadow_from_sun_offset(cdx, cdy, SHADOW_CANVAS_MAX_DIST);
        state.direction_deg = ndir;
        state.depth = ndepth;
    }

    let clip = col.painter().with_clip_rect(canvas_rect);
    clip.rect_filled(
        canvas_rect,
        CornerRadius::same(14),
        with_opacity(dlg_style.sub_panel_bg, 0.55),
    );

    // Dashed orbit circle (radius = 86)
    paint_dashed_circle(
        &clip,
        center,
        SHADOW_CANVAS_MAX_DIST as f32,
        Color32::from_rgba_unmultiplied(128, 128, 128, 78),
    );

    // Preview profile with current live shadow settings
    let mut preview_profile = base_draft.clone();
    preview_profile.icon_border_mode = "Shadow".to_string();
    preview_profile.icon_shadow_direction = state.direction_deg;
    preview_profile.icon_shadow_depth = state.depth;
    preview_profile.icon_shadow_strength = state.strength;

    // Centered sample icon casting live shadow
    let center_icon_rect = Rect::from_center_size(center, Vec2::splat(CANVAS_ICON_SIZE));
    let mut canvas_icon_profile = preview_profile.clone();
    if canvas_icon_profile.icon_opacity < 0.05 {
        canvas_icon_profile.icon_background = base_draft.surface.clone();
        canvas_icon_profile.icon_opacity = 0.85;
    }
    paint_icon_surface(
        col.ctx(),
        &clip,
        center_icon_rect,
        &IconSurfaceParams::for_theme(&canvas_icon_profile, 12.0, opacity),
    );
    paint_preview_icon(
        col.ctx(),
        &clip,
        PreviewAsset::Document,
        center_icon_rect.shrink(4.0),
        opacity,
    );

    // Sun visual at `(sun_dx, sun_dy)`
    let (sun_dx, sun_dy) =
        sun_offset_from_shadow(state.direction_deg, state.depth, SHADOW_CANVAS_MAX_DIST);
    let sun_center = Pos2::new(center.x + sun_dx as f32, center.y + sun_dy as f32);
    paint_sun_orb(&clip, sun_center, SUN_SIZE * 0.5, opacity);

    if canvas_resp.hovered() || canvas_resp.dragged() {
        col.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    // Right preview panel: real main-grid icon size preview
    let right_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.right() + 18.0, body_rect.top()),
        body_rect.max,
    );
    col.painter().text(
        Pos2::new(right_rect.center().x, right_rect.top() + 26.0),
        Align2::CENTER_CENTER,
        t("图标阴影效果"),
        FontId::proportional(12.5),
        dlg_style.text_secondary,
    );

    let real_box = Rect::from_center_size(
        Pos2::new(right_rect.center().x, right_rect.center().y - 2.0),
        Vec2::splat(state.main_icon_box),
    );
    paint_icon_surface(
        col.ctx(),
        col.painter(),
        real_box,
        &IconSurfaceParams::for_theme(&preview_profile, state.main_icon_box * 0.19, opacity),
    );
    paint_preview_icon(
        col.ctx(),
        col.painter(),
        PreviewAsset::Document,
        real_box.shrink(4.0),
        opacity,
    );

    let hint_galley = col.painter().layout(
        t("拖动太阳或滑块实时预览").to_string(),
        FontId::proportional(11.0),
        dlg_style.text_hint,
        right_rect.width().max(80.0),
    );
    col.painter().galley(
        Pos2::new(
            right_rect.center().x - hint_galley.size().x * 0.5,
            right_rect.bottom() - 28.0,
        ),
        hint_galley,
        Color32::TRANSPARENT,
    );

    col.add_space(12.0);
    let summary = format_shadow_editor_summary(state.direction_deg, state.depth, state.strength);
    col.label(
        egui::RichText::new(summary)
            .font(FontId::proportional(13.0))
            .color(dlg_style.text_primary),
    );

    col.add_space(10.0);
    col.horizontal(|hdr| {
        hdr.label(
            egui::RichText::new(t("阴影强度"))
                .font(FontId::proportional(12.5))
                .color(dlg_style.text_primary),
        );
        hdr.with_layout(Layout::right_to_left(Align::Center), |r| {
            r.label(
                egui::RichText::new(format!("{:.0}%", (state.strength * 100.0).round()))
                    .font(FontId::proportional(12.5))
                    .strong()
                    .color(dlg_style.accent_deep),
            );
        });
    });
    let _ = opacity_slider(
        &mut col,
        "shadow_strength_slider",
        &mut state.strength,
        0.0,
        1.0,
        0.01,
        true,
        &dlg_style,
    );

    col.add_space(14.0);
    col.horizontal(|footer| {
        if action_button(
            footer,
            "shadow_reset_btn",
            t("恢复默认阴影"),
            Vec2::new(112.0, 34.0),
            true,
            false,
            &dlg_style,
        )
        .clicked()
        {
            state.direction_deg = 270.0;
            state.depth = 3.0;
            state.strength = 0.3;
        }

        footer.with_layout(Layout::right_to_left(Align::Center), |btns| {
            if action_button(
                btns,
                "shadow_confirm_btn",
                t("确定"),
                Vec2::new(82.0, 34.0),
                true,
                true,
                &dlg_style,
            )
            .clicked()
            {
                outcome = Some(ShadowEditorOutcome::Confirmed {
                    direction_deg: state.direction_deg,
                    depth: state.depth,
                    strength: state.strength,
                });
            }
            btns.add_space(8.0);
            if action_button(
                btns,
                "shadow_cancel_btn",
                t("取消"),
                Vec2::new(76.0, 34.0),
                true,
                false,
                &dlg_style,
            )
            .clicked()
            {
                outcome = Some(ShadowEditorOutcome::Cancelled);
            }
        });
    });

    if outcome.is_none() {
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let click_out = backdrop_resp.clicked()
            && ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !card_rect.contains(p));
        if esc || click_out {
            outcome = Some(ShadowEditorOutcome::Cancelled);
        }
    }

    if outcome.is_none() {
        *editor = Some(state);
    }
    outcome
}

fn paint_dashed_circle(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    const DASHES: usize = 44;
    let step = std::f32::consts::TAU / DASHES as f32;
    for i in 0..DASHES {
        let a0 = (i as f32) * step;
        let a1 = a0 + step * 0.52;
        let p0 = Pos2::new(center.x + radius * a0.cos(), center.y + radius * a0.sin());
        let p1 = Pos2::new(center.x + radius * a1.cos(), center.y + radius * a1.sin());
        painter.line_segment([p0, p1], Stroke::new(1.0, color));
    }
}

fn paint_sun_orb(painter: &egui::Painter, center: Pos2, radius: f32, opacity: f32) {
    painter.circle_filled(
        center + Vec2::new(0.0, 1.5),
        radius + 1.5,
        with_opacity(Color32::from_rgba_unmultiplied(255, 166, 30, 60), opacity),
    );
    painter.circle_filled(
        center,
        radius,
        with_opacity(Color32::from_rgb(255, 178, 48), opacity),
    );
    painter.circle_filled(
        center - Vec2::splat(radius * 0.22),
        radius * 0.62,
        with_opacity(Color32::from_rgb(255, 224, 125), opacity),
    );
    painter.circle_filled(
        center - Vec2::splat(radius * 0.34),
        radius * 0.28,
        with_opacity(Color32::from_rgb(255, 246, 196), opacity),
    );
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(
            2.0,
            with_opacity(Color32::from_rgba_unmultiplied(255, 255, 255, 150), opacity),
        ),
    );
}
