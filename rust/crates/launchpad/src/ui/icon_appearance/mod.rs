pub mod shadow_dialog;

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2,
};
use lp_core::config::{AppItem, IconEffectOptions, ThemeProfile};
use lp_core::i18n::t;
use lp_core::theme::{select_icon_border_mode, visible_icon_border_mode};

use self::shadow_dialog::{
    ShadowEditorOutcome, ShadowEditorState, fmt_one_decimal_trim, format_shadow_parent_summary,
    render_shadow_editor_modal,
};
use crate::plugins::{PluginStyleInfo, style_for_mode};
use crate::ui::settings::widgets::{action_button, group_title};
use crate::ui::style::{ResolvedStyle, with_opacity};
use crate::widgets::color_picker::{
    ColorPickerOutcome, HsvColorPickerState, color_swatch_button, render_color_picker_modal,
};
use crate::widgets::icon_surface::{IconSurfaceParams, paint_icon_surface};
use crate::widgets::opacity_slider;
use crate::widgets::preview_icons::{PreviewAsset, paint_preview_icon};

#[derive(Debug, Clone)]
pub enum IconAppearanceTarget {
    ThemeLevel,
    EntryLevel {
        entry_id: String,
        entry_name: String,
        local_bg: Option<String>,
        local_opacity: Option<f64>,
    },
}

#[derive(Debug, Clone)]
pub struct IconAppearanceDialogState {
    pub draft: ThemeProfile,
    pub target: IconAppearanceTarget,
    pub icon_size_mode: String,
    pub shadow_editor: Option<ShadowEditorState>,
    pub color_picker: Option<HsvColorPickerState>,
}

#[derive(Debug, Clone)]
pub enum IconAppearanceOutcome {
    SavedTheme(Box<ThemeProfile>),
    SavedEntry {
        entry_id: String,
        icon_background: Option<String>,
        icon_opacity: Option<f64>,
    },
    Cancelled,
}

impl IconAppearanceDialogState {
    pub fn new_for_theme(profile: ThemeProfile, icon_size_mode: &str) -> Self {
        Self {
            draft: profile,
            target: IconAppearanceTarget::ThemeLevel,
            icon_size_mode: icon_size_mode.to_string(),
            shadow_editor: None,
            color_picker: None,
        }
    }

    pub fn new_for_item(
        resolved_theme: ThemeProfile,
        item: &AppItem,
        icon_size_mode: &str,
    ) -> Self {
        Self {
            draft: resolved_theme,
            target: IconAppearanceTarget::EntryLevel {
                entry_id: item.id.clone(),
                entry_name: item.name.clone(),
                local_bg: item.icon_background.clone(),
                local_opacity: item.icon_opacity,
            },
            icon_size_mode: icon_size_mode.to_string(),
            shadow_editor: None,
            color_picker: None,
        }
    }

    pub fn open_shadow_subdialog(&mut self) {
        self.shadow_editor = Some(ShadowEditorState::new(
            self.draft.icon_shadow_direction,
            self.draft.icon_shadow_depth,
            self.draft.icon_shadow_strength,
            &self.icon_size_mode,
        ));
    }
}

pub fn render_icon_appearance_modal(
    ui: &mut egui::Ui,
    bounds: Rect,
    dialog: &mut Option<IconAppearanceDialogState>,
    plugin_styles: &[PluginStyleInfo],
    style: &ResolvedStyle,
    opacity: f32,
) -> Option<IconAppearanceOutcome> {
    let mut state = dialog.take()?;
    let mut outcome = None;
    let child_modal_open = state.shadow_editor.is_some() || state.color_picker.is_some();

    let backdrop_resp = ui.interact(
        bounds,
        ui.make_persistent_id("lp_icon_appearance_backdrop"),
        Sense::click(),
    );
    ui.painter().rect_filled(
        bounds,
        CornerRadius::same(if style.is_frosted { 8 } else { 16 }),
        with_opacity(Color32::from_rgba_unmultiplied(0, 0, 0, 96), opacity),
    );

    let is_entry_mode = matches!(state.target, IconAppearanceTarget::EntryLevel { .. });
    let card_h = if is_entry_mode {
        430.0
    } else {
        (bounds.height() - 36.0).clamp(420.0, 590.0)
    };
    let card_rect = Rect::from_center_size(bounds.center(), Vec2::new(444.0, card_h));
    let _card_guard = ui.interact(
        card_rect,
        ui.make_persistent_id("lp_icon_appearance_card"),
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
    let footer_h = 40.0;
    let body_rect = Rect::from_min_max(
        inner.min,
        Pos2::new(
            inner.right(),
            (inner.bottom() - footer_h - 10.0).max(inner.top() + 80.0),
        ),
    );
    let footer_rect = Rect::from_min_max(
        Pos2::new(inner.left(), inner.bottom() - footer_h),
        inner.max,
    );

    // Body (scrollable for theme-level border & plugin effect parameters)
    let mut body_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(body_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    if child_modal_open {
        body_ui.disable();
    }

    let heading = match &state.target {
        IconAppearanceTarget::ThemeLevel => t("图标外观").to_string(),
        IconAppearanceTarget::EntryLevel { entry_name, .. } => {
            format!("{} · {entry_name}", t("图标外观"))
        }
    };
    body_ui.label(
        egui::RichText::new(heading)
            .font(FontId::proportional(19.0))
            .strong()
            .color(dlg_style.text_primary),
    );
    body_ui.add_space(10.0);

    // Effective preview profile
    let mut effective_preview = state.draft.clone();
    if let IconAppearanceTarget::EntryLevel {
        ref local_bg,
        local_opacity,
        ..
    } = state.target
    {
        if let Some(bg) = local_bg {
            effective_preview.icon_background = bg.clone();
        }
        if let Some(op) = local_opacity {
            effective_preview.icon_opacity = op;
        }
    }

    // Interactive 3-icon preview strip (hover & press preview)
    let preview_strip_h = 74.0;
    let (strip_rect, _) = body_ui.allocate_exact_size(
        Vec2::new(body_rect.width(), preview_strip_h),
        Sense::hover(),
    );
    body_ui.painter().rect_filled(
        strip_rect,
        CornerRadius::same(12),
        with_opacity(dlg_style.sub_panel_bg, 0.55),
    );
    let assets = [
        PreviewAsset::Document,
        PreviewAsset::Photo,
        PreviewAsset::Music,
    ];
    let spacing = 22.0;
    let box_sz = 54.0;
    let total_w = box_sz * 3.0 + spacing * 2.0;
    let start_x = strip_rect.center().x - total_w * 0.5;
    for (idx, asset) in assets.into_iter().enumerate() {
        let base_rect = Rect::from_min_size(
            Pos2::new(
                start_x + (idx as f32) * (box_sz + spacing),
                strip_rect.center().y - box_sz * 0.5,
            ),
            Vec2::splat(box_sz),
        );
        let resp = body_ui.interact(
            base_rect,
            body_ui.make_persistent_id(("icon_app_preview_tile", idx)),
            Sense::click(),
        );
        let pressed = resp.is_pointer_button_down_on();
        let hovered = resp.hovered();
        if hovered {
            body_ui
                .ctx()
                .set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let scale = if pressed {
            0.94
        } else if hovered {
            1.06
        } else {
            1.0
        };
        let draw_rect = Rect::from_center_size(base_rect.center(), base_rect.size() * scale);
        paint_icon_surface(
            body_ui.ctx(),
            body_ui.painter(),
            draw_rect,
            &IconSurfaceParams::for_theme(&effective_preview, 12.0 * scale, opacity),
        );
        paint_preview_icon(
            body_ui.ctx(),
            body_ui.painter(),
            asset,
            draw_rect.shrink(4.0 * scale),
            opacity,
        );
    }

    body_ui.add_space(10.0);

    egui::ScrollArea::vertical()
        .id_salt("lp_icon_appearance_scroll")
        .max_height((body_rect.height() - 122.0).max(120.0))
        .show(&mut body_ui, |scroll_ui| {
            let content_w = (scroll_ui.available_width() - 4.0).max(200.0);

            // Background color & opacity controls
            let cur_bg_hex = match &state.target {
                IconAppearanceTarget::ThemeLevel => state.draft.icon_background.clone(),
                IconAppearanceTarget::EntryLevel { local_bg, .. } => local_bg
                    .clone()
                    .unwrap_or_else(|| state.draft.icon_background.clone()),
            };
            if color_swatch_button(
                scroll_ui,
                "icon_bg_color_btn",
                t("选择图标底色…"),
                &cur_bg_hex,
                content_w,
                &dlg_style,
            )
            .clicked()
            {
                state.color_picker = Some(HsvColorPickerState::new(
                    t("图标外观"),
                    "IconBackground",
                    &cur_bg_hex,
                ));
            }

            scroll_ui.add_space(10.0);
            let mut cur_opacity = match &state.target {
                IconAppearanceTarget::ThemeLevel => state.draft.icon_opacity,
                IconAppearanceTarget::EntryLevel { local_opacity, .. } => {
                    local_opacity.unwrap_or(state.draft.icon_opacity)
                }
            };
            if !cur_opacity.is_finite() {
                cur_opacity = 0.0;
            }
            cur_opacity = cur_opacity.clamp(0.0, 1.0);
            let pct_text = format!("{:.0}%", (cur_opacity * 100.0).round());
            let op_label = t("底色不透明度 {0:P0}").replace("{0:P0}", &pct_text);
            scroll_ui.label(
                egui::RichText::new(op_label)
                    .font(FontId::proportional(12.5))
                    .color(dlg_style.text_primary),
            );
            if opacity_slider(
                scroll_ui,
                "icon_bg_opacity_slider",
                &mut cur_opacity,
                0.0,
                1.0,
                0.01,
                true,
                &dlg_style,
            ) {
                match &mut state.target {
                    IconAppearanceTarget::ThemeLevel => state.draft.icon_opacity = cur_opacity,
                    IconAppearanceTarget::EntryLevel { local_opacity, .. } => {
                        *local_opacity = Some(cur_opacity);
                    }
                }
            }

            scroll_ui.add_space(10.0);

            match &mut state.target {
                IconAppearanceTarget::EntryLevel {
                    local_bg,
                    local_opacity,
                    ..
                } => {
                    scroll_ui.label(
                        egui::RichText::new(t(
                            "单独调整的项目不再跟随主题，未调整的项目继续跟随。",
                        ))
                        .font(FontId::proportional(12.0))
                        .color(dlg_style.text_secondary),
                    );
                    scroll_ui.add_space(10.0);
                    if action_button(
                        scroll_ui,
                        "entry_reset_icon_bg",
                        t("底色恢复跟随主题"),
                        Vec2::new(content_w, 34.0),
                        local_bg.is_some(),
                        false,
                        &dlg_style,
                    )
                    .clicked()
                    {
                        *local_bg = None;
                    }
                    scroll_ui.add_space(6.0);
                    if action_button(
                        scroll_ui,
                        "entry_reset_icon_opacity",
                        t("透明度恢复跟随主题"),
                        Vec2::new(content_w, 34.0),
                        local_opacity.is_some(),
                        false,
                        &dlg_style,
                    )
                    .clicked()
                    {
                        *local_opacity = None;
                    }
                }
                IconAppearanceTarget::ThemeLevel => {
                    group_title(scroll_ui, t("边框样式 · 点击切换"), &dlg_style);
                    let visible_mode = visible_icon_border_mode(&state.draft, |m| {
                        style_for_mode(plugin_styles, m).is_some()
                    })
                    .to_string();
                    for (mode_val, mode_title) in [
                        ("None", t("无边框")),
                        ("Shadow", t("阴影边框")),
                        ("Line", t("直线边框")),
                    ] {
                        let selected = visible_mode == mode_val
                            && !state.draft.icon_border_mode.starts_with("plugin:");
                        let fallback_active = visible_mode == mode_val
                            && state.draft.icon_border_mode.starts_with("plugin:");
                        if border_mode_row_button(
                            scroll_ui,
                            mode_val,
                            mode_title,
                            selected || fallback_active,
                            true,
                            content_w,
                            &dlg_style,
                        )
                        .clicked()
                        {
                            select_icon_border_mode(&mut state.draft, mode_val);
                        }
                        scroll_ui.add_space(4.0);
                    }

                    // Enabled plugin-contributed styles (`plugin:<id>:<styleId>`).
                    for plugin_style in plugin_styles {
                        let selected = state.draft.icon_border_mode == plugin_style.mode;
                        let renderer_label = match plugin_style.renderer {
                            crate::plugins::StyleRenderer::Neumorphic => t("新拟态"),
                            crate::plugins::StyleRenderer::Declarative => t("声明式"),
                        };
                        let label = format!(
                            "{} · {} ({})",
                            plugin_style.name, renderer_label, plugin_style.plugin_name
                        );
                        if border_mode_row_button(
                            scroll_ui,
                            &plugin_style.mode,
                            &label,
                            selected,
                            true,
                            content_w,
                            &dlg_style,
                        )
                        .clicked()
                        {
                            select_icon_border_mode(&mut state.draft, &plugin_style.mode);
                        }
                        scroll_ui.add_space(4.0);
                    }
                    if state.draft.icon_border_mode.starts_with("plugin:")
                        && style_for_mode(plugin_styles, &state.draft.icon_border_mode).is_none()
                    {
                        let fallback_label = match visible_mode.as_str() {
                            "Shadow" => t("阴影边框"),
                            "Line" => t("直线边框"),
                            _ => t("无边框"),
                        };
                        let label = format!(
                            "{} · {}: {fallback_label}",
                            state.draft.icon_border_mode,
                            t("插件未启用或已卸载，已回退为")
                        );
                        let _ = border_mode_row_button(
                            scroll_ui,
                            "plugin_style_missing",
                            &label,
                            true,
                            false,
                            content_w,
                            &dlg_style,
                        );
                        scroll_ui.add_space(4.0);
                    }
                    if plugin_styles.is_empty()
                        && !state.draft.icon_border_mode.starts_with("plugin:")
                    {
                        scroll_ui.label(
                            egui::RichText::new(t("启用外观插件后，其图标样式会显示在这里。"))
                                .font(FontId::proportional(11.0))
                                .color(dlg_style.text_hint),
                        );
                        scroll_ui.add_space(4.0);
                    }

                    // Plugin style parameters: strength, decoration stroke scale, animation speed.
                    if state.draft.icon_border_mode.starts_with("plugin:") {
                        let mode_key = state.draft.icon_border_mode.clone();
                        let opts = state
                            .draft
                            .icon_effects
                            .entry(mode_key.clone())
                            .or_insert_with(IconEffectOptions::default);
                        render_effect_param_slider(
                            scroll_ui,
                            "eff_strength",
                            t("效果强度"),
                            &mut opts.strength,
                            0.0,
                            1.0,
                            &dlg_style,
                        );
                        render_effect_param_slider(
                            scroll_ui,
                            "eff_border_scale",
                            t("装饰线宽"),
                            &mut opts.border_scale,
                            0.25,
                            2.0,
                            &dlg_style,
                        );
                        render_effect_param_slider(
                            scroll_ui,
                            "eff_speed",
                            t("动画速度"),
                            &mut opts.speed,
                            0.25,
                            2.0,
                            &dlg_style,
                        );
                        if action_button(
                            scroll_ui,
                            "reset_effect_defaults_btn",
                            t("恢复效果默认值"),
                            Vec2::new(content_w, 34.0),
                            true,
                            false,
                            &dlg_style,
                        )
                        .clicked()
                        {
                            state.draft.icon_effects.remove(&mode_key);
                        }
                        scroll_ui.add_space(6.0);
                    }

                    let eff_mode = visible_icon_border_mode(&state.draft, |m| {
                        style_for_mode(plugin_styles, m).is_some()
                    });
                    if eff_mode == "Shadow" {
                        scroll_ui.add_space(4.0);
                        if action_button(
                            scroll_ui,
                            "open_shadow_editor_btn",
                            t("修改阴影…"),
                            Vec2::new(content_w, 35.0),
                            true,
                            false,
                            &dlg_style,
                        )
                        .clicked()
                        {
                            state.open_shadow_subdialog();
                        }
                        scroll_ui.add_space(6.0);
                        let summary = format_shadow_parent_summary(
                            state.draft.icon_shadow_direction,
                            state.draft.icon_shadow_depth,
                            state.draft.icon_shadow_strength,
                        );
                        scroll_ui.label(
                            egui::RichText::new(summary)
                                .font(FontId::proportional(12.0))
                                .color(dlg_style.text_secondary),
                        );
                    } else if eff_mode == "Line" {
                        scroll_ui.add_space(4.0);
                        let line_hex = state.draft.icon_border_color.clone();
                        if color_swatch_button(
                            scroll_ui,
                            "icon_line_color_btn",
                            t("选择线条颜色…"),
                            &line_hex,
                            content_w,
                            &dlg_style,
                        )
                        .clicked()
                        {
                            state.color_picker = Some(HsvColorPickerState::new(
                                t("边框样式"),
                                "IconBorderColor",
                                &line_hex,
                            ));
                        }
                        scroll_ui.add_space(8.0);
                        let mut line_w = if state.draft.icon_border_width.is_finite() {
                            state.draft.icon_border_width.clamp(0.0, 8.0)
                        } else {
                            1.0
                        };
                        let w_str = fmt_one_decimal_trim(line_w);
                        let w_label = t("线条宽度 · {0:0.#} px").replace("{0:0.#}", &w_str);
                        scroll_ui.label(
                            egui::RichText::new(w_label)
                                .font(FontId::proportional(12.5))
                                .color(dlg_style.text_primary),
                        );
                        if opacity_slider(
                            scroll_ui,
                            "icon_line_width_slider",
                            &mut line_w,
                            0.0,
                            8.0,
                            0.5,
                            true,
                            &dlg_style,
                        ) {
                            state.draft.icon_border_width = line_w;
                        }
                    }

                    scroll_ui.add_space(8.0);
                    scroll_ui.label(
                        egui::RichText::new(t("将鼠标移到预览图标上或按下，查看交互效果。"))
                            .font(FontId::proportional(11.5))
                            .color(dlg_style.text_hint),
                    );
                    scroll_ui.add_space(8.0);
                    if action_button(
                        scroll_ui,
                        "reset_icon_appearance_btn",
                        t("恢复默认外观"),
                        Vec2::new(content_w, 34.0),
                        true,
                        false,
                        &dlg_style,
                    )
                    .clicked()
                    {
                        state.draft.icon_fallback_mode = "None".to_string();
                        state.draft.icon_effects.clear();
                        state.draft.icon_background = "#FFFFFF".to_string();
                        state.draft.icon_opacity = 0.0;
                        state.draft.icon_border_mode = "None".to_string();
                        state.draft.icon_border_color = "#FFFFFF".to_string();
                        state.draft.icon_border_width = 1.0;
                        state.draft.icon_shadow_direction = 270.0;
                        state.draft.icon_shadow_depth = 3.0;
                        state.draft.icon_shadow_strength = 0.3;
                    }
                }
            }
        });

    // Footer: Cancel / Save
    let mut foot_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(footer_rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    if child_modal_open {
        foot_ui.disable();
    }
    if action_button(
        &mut foot_ui,
        "icon_app_save_btn",
        t("保存"),
        Vec2::new(84.0, 34.0),
        true,
        true,
        &dlg_style,
    )
    .clicked()
    {
        outcome = Some(match &state.target {
            IconAppearanceTarget::ThemeLevel => {
                IconAppearanceOutcome::SavedTheme(Box::new(state.draft.clone()))
            }
            IconAppearanceTarget::EntryLevel {
                entry_id,
                local_bg,
                local_opacity,
                ..
            } => IconAppearanceOutcome::SavedEntry {
                entry_id: entry_id.clone(),
                icon_background: local_bg.clone(),
                icon_opacity: *local_opacity,
            },
        });
    }
    foot_ui.add_space(8.0);
    if action_button(
        &mut foot_ui,
        "icon_app_cancel_btn",
        t("取消"),
        Vec2::new(78.0, 34.0),
        true,
        false,
        &dlg_style,
    )
    .clicked()
    {
        outcome = Some(IconAppearanceOutcome::Cancelled);
    }

    // Child Modal 1: Shadow Direction Sun Editor
    if state.shadow_editor.is_some() {
        let base_copy = state.draft.clone();
        if let Some(ShadowEditorOutcome::Confirmed {
            direction_deg,
            depth,
            strength,
        }) = render_shadow_editor_modal(
            ui,
            bounds,
            &mut state.shadow_editor,
            &base_copy,
            style,
            opacity,
        ) {
            state.draft.icon_shadow_direction = direction_deg;
            state.draft.icon_shadow_depth = depth;
            state.draft.icon_shadow_strength = strength;
        }
    }
    // Child Modal 2: Self-drawn HSV + Hex Color Picker
    else if state.color_picker.is_some() {
        if let Some(ColorPickerOutcome::Confirmed { target_tag, hex }) =
            render_color_picker_modal(ui, bounds, &mut state.color_picker, style, opacity)
        {
            if target_tag == "IconBorderColor" {
                state.draft.icon_border_color = hex;
            } else {
                match &mut state.target {
                    IconAppearanceTarget::ThemeLevel => state.draft.icon_background = hex,
                    IconAppearanceTarget::EntryLevel { local_bg, .. } => {
                        *local_bg = Some(hex);
                    }
                }
            }
        }
    } else if outcome.is_none() {
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let click_out = backdrop_resp.clicked()
            && ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !card_rect.contains(p));
        if esc || click_out {
            outcome = Some(IconAppearanceOutcome::Cancelled);
        }
    }

    if outcome.is_none() {
        *dialog = Some(state);
    }
    outcome
}

fn border_mode_row_button(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    selected: bool,
    enabled: bool,
    width: f32,
    style: &ResolvedStyle,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 36.0), sense);
    let _ = ui.make_persistent_id(("icon_border_mode", id));
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, selected, label)
    });

    let alpha = if enabled { 1.0 } else { 0.45 };
    let bg = if selected {
        with_opacity(style.tab_active_bg, alpha)
    } else if enabled && resp.hovered() {
        style.hover
    } else {
        with_opacity(style.sub_panel_bg, alpha)
    };
    let fg = if selected {
        with_opacity(style.tab_active_text, alpha)
    } else {
        with_opacity(style.text_primary, alpha)
    };
    let (stroke_w, stroke_col) = if selected {
        (2.0, with_opacity(style.tab_active_text, alpha * 0.85))
    } else {
        (1.0, with_opacity(style.border, alpha))
    };

    ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(stroke_w, stroke_col),
        StrokeKind::Inside,
    );
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    // 18×18 swatch icon matching C# ModeButton
    let swatch = Rect::from_min_size(
        Pos2::new(rect.left() + 12.0, rect.center().y - 9.0),
        Vec2::splat(18.0),
    );
    if id == "Shadow" {
        ui.painter().rect_filled(
            swatch.translate(Vec2::new(0.0, 2.0)).expand(1.0),
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(0, 0, 0, if selected { 85 } else { 65 }),
        );
    }
    ui.painter().rect_filled(
        swatch,
        CornerRadius::same(4),
        Color32::from_rgba_unmultiplied(
            if selected { 255 } else { 0 },
            if selected { 255 } else { 0 },
            if selected { 255 } else { 0 },
            if selected { 55 } else { 32 },
        ),
    );
    if id == "Line" {
        ui.painter().rect_stroke(
            swatch,
            CornerRadius::same(4),
            Stroke::new(
                1.5,
                if selected {
                    style.tab_active_text
                } else {
                    with_opacity(style.text_primary, 0.55)
                },
            ),
            StrokeKind::Inside,
        );
    }

    ui.painter().text(
        Pos2::new(swatch.right() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        fg,
    );
    resp
}

fn render_effect_param_slider(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    style: &ResolvedStyle,
) {
    if !value.is_finite() {
        *value = 1.0;
    }
    *value = value.clamp(min, max);
    let caption = format!("{title} · {:.0}%", (*value * 100.0).round());
    ui.label(
        egui::RichText::new(caption)
            .font(FontId::proportional(12.0))
            .color(style.text_primary),
    );
    let _ = opacity_slider(ui, id, value, min, max, 0.05, true, style);
    ui.add_space(4.0);
}
