use std::path::Path;

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use lp_core::config::LauncherConfig;
use lp_core::i18n::t;
use lp_core::theme::{parse_color, presets};

use super::{
    OpenDropdown, ThemeCenterHostAction, ThemeCenterModal, ThemeCenterWindowState, ThemeScope,
};
use crate::ui::icon_appearance::IconAppearanceDialogState;
use crate::ui::settings::widgets::action_button;
use crate::ui::style::ResolvedStyle;
use crate::widgets::color_picker::{HsvColorPickerState, color_swatch_button};
use crate::widgets::combo_trigger_button;

impl ThemeCenterWindowState {
    pub(super) fn render_left_column(
        &mut self,
        ui: &mut egui::Ui,
        config: &LauncherConfig,
        system_dark: bool,
        data_dir: &Path,
        style: &ResolvedStyle,
        action: &mut ThemeCenterHostAction,
    ) {
        ui.style_mut().spacing.scroll = egui::style::ScrollStyle::thin();
        ui.style_mut().spacing.scroll.dormant_handle_opacity = 0.60;
        let scroll = egui::ScrollArea::vertical()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .id_salt("lp_theme_center_left_scroll")
            .auto_shrink([false, false])
            .show(ui, |col| {
                let full_w = (col.available_width() - 8.0).max(200.0);

                // 1. 应用范围
                section_heading(col, t("应用范围"), style);
                let (scope_label, scope_badge) = match &self.scope {
                    ThemeScope::Global => (t("全局默认").to_string(), None),
                    ThemeScope::Category(cid) => {
                        if let Some(cat) = config.categories.iter().find(|c| &c.id == cid) {
                            let mark = cat.has_theme_overrides().then(|| t("（已自定义）"));
                            (cat.name.clone(), mark)
                        } else {
                            (t("全局默认").to_string(), None)
                        }
                    }
                };
                let (scope_rect, scope_resp) = combo_trigger_button(
                    col,
                    "tc_scope_combo",
                    &scope_label,
                    scope_badge,
                    full_w,
                    true,
                    style,
                );
                if scope_resp.clicked() {
                    self.dropdown = if matches!(self.dropdown, OpenDropdown::Scope(_)) {
                        OpenDropdown::None
                    } else {
                        OpenDropdown::Scope(scope_rect)
                    };
                }

                if self.is_category_scope() {
                    col.add_space(6.0);
                    let _ = checkbox_row(
                        col,
                        "tc_override_colors_chk",
                        t("为此分类单独设置配色"),
                        &mut self.draft.override_colors,
                        true,
                        style,
                    );
                }

                col.add_space(12.0);

                // 2. 我的主题（预设）
                section_heading(col, t("我的主题"), style);
                let preset_label = self
                    .selected_preset()
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| {
                        if self.saved_presets.is_empty() {
                            t("暂无已保存的主题预设").to_string()
                        } else {
                            t("选择保存的主题…").to_string()
                        }
                    });
                let (preset_rect, preset_resp) = combo_trigger_button(
                    col,
                    "tc_saved_presets_combo",
                    &preset_label,
                    None,
                    full_w,
                    !self.saved_presets.is_empty(),
                    style,
                );
                if preset_resp.clicked() && !self.saved_presets.is_empty() {
                    self.dropdown = if matches!(self.dropdown, OpenDropdown::SavedPresets(_)) {
                        OpenDropdown::None
                    } else {
                        OpenDropdown::SavedPresets(preset_rect)
                    };
                }

                col.add_space(6.0);
                col.horizontal_wrapped(|row| {
                    row.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    if action_button(
                        row,
                        "tc_save_preset_btn",
                        t("保存当前主题…"),
                        Vec2::new(118.0, 33.0),
                        true,
                        false,
                        style,
                    )
                    .clicked()
                    {
                        self.modal = Some(ThemeCenterModal::SavePresetPrompt {
                            input: self.draft.name.clone(),
                            request_focus: true,
                        });
                    }
                    if action_button(
                        row,
                        "tc_import_preset_btn",
                        t("导入主题…"),
                        Vec2::new(98.0, 33.0),
                        true,
                        false,
                        style,
                    )
                    .clicked()
                    {
                        *action = ThemeCenterHostAction::PickImportPresetFile;
                    }
                });

                col.add_space(4.0);
                let has_selected_preset = self.selected_preset().is_some();
                let mut apply_clicked = false;
                col.horizontal_wrapped(|row| {
                    row.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    if action_button(
                        row,
                        "tc_apply_preset_btn",
                        t("应用主题"),
                        Vec2::new(84.0, 33.0),
                        has_selected_preset,
                        false,
                        style,
                    )
                    .clicked()
                    {
                        apply_clicked = true;
                        self.dropdown = OpenDropdown::None;
                    }
                    if action_button(
                        row,
                        "tc_export_preset_btn",
                        t("导出…"),
                        Vec2::new(72.0, 33.0),
                        has_selected_preset,
                        false,
                        style,
                    )
                    .clicked()
                        && let Some(p) = self.selected_preset().cloned()
                    {
                        *action = ThemeCenterHostAction::PickExportPresetFile { preset: p };
                    }
                    if action_button(
                        row,
                        "tc_delete_preset_btn",
                        t("删除"),
                        Vec2::new(66.0, 33.0),
                        has_selected_preset,
                        false,
                        style,
                    )
                    .clicked()
                        && let Some(p) = self.selected_preset().cloned()
                    {
                        self.modal = Some(ThemeCenterModal::ConfirmDeletePreset(p));
                    }
                });
                if apply_clicked && self.apply_selected_preset(data_dir) {
                    *action = ThemeCenterHostAction::CommitSave { close_after: false };
                }

                col.add_space(4.0);
                col.label(
                    egui::RichText::new(t("预设只包含主题与素材，不更改其他配置和数据。"))
                        .font(FontId::proportional(11.0))
                        .color(style.text_hint),
                );

                col.add_space(12.0);

                // 3. 预设配色（6 项：云白、午夜、海盐、苔绿、暮紫、蔷薇）
                section_heading(col, t("预设配色"), style);
                let preset_list = presets();
                let gap = 8.0;
                let tile_w = ((full_w - gap * 2.0) / 3.0).floor().max(84.0);
                let tile_h = 46.0;
                for row_chunk in preset_list.chunks(3) {
                    col.horizontal(|row| {
                        row.spacing_mut().item_spacing = Vec2::new(gap, gap);
                        for preset in row_chunk {
                            let is_active =
                                self.draft.surface.eq_ignore_ascii_case(&preset.surface)
                                    && self.draft.text.eq_ignore_ascii_case(&preset.text)
                                    && self.draft.accent.eq_ignore_ascii_case(&preset.accent)
                                    && self.draft.base_theme == preset.base_theme;
                            if color_preset_tile(
                                row,
                                &preset.name,
                                t(&preset.name),
                                &preset.surface,
                                &preset.text,
                                &preset.accent,
                                Vec2::new(tile_w, tile_h),
                                is_active,
                            )
                            .clicked()
                            {
                                self.select_color_preset(preset);
                            }
                        }
                    });
                    col.add_space(6.0);
                }

                col.add_space(8.0);

                // 4. 窗口材质
                section_heading(col, t("窗口材质"), style);
                if self.is_category_scope() {
                    let mut mat_ov = self
                        .draft
                        .override_material
                        .unwrap_or(self.draft.override_colors);
                    if checkbox_row(
                        col,
                        "tc_override_material_chk",
                        t("为此分类单独设置材质"),
                        &mut mat_ov,
                        true,
                        style,
                    ) {
                        if mat_ov {
                            self.ensure_material_override(config, system_dark);
                        } else {
                            self.draft.override_material = Some(false);
                        }
                    }
                    col.add_space(4.0);
                }

                let cur_mat = if self.draft.material == "Frosted" {
                    "Frosted"
                } else {
                    "Solid"
                };
                col.horizontal(|row| {
                    row.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    for (val, label) in [("Solid", t("普通")), ("Frosted", t("磨砂玻璃"))] {
                        let selected = cur_mat == val;
                        if material_pill_button(row, val, label, selected, style).clicked() {
                            self.select_material(val, config, system_dark);
                        }
                    }
                });
                col.add_space(6.0);
                let mat_hint = if cur_mat == "Frosted" {
                    t("模糊窗口后方的桌面与其他窗口，叠加细腻磨砂。启用后停用自定义背景。")
                } else {
                    t("使用主题配色，可添加图片、动图或视频背景。")
                };
                col.label(
                    egui::RichText::new(mat_hint)
                        .font(FontId::proportional(11.0))
                        .color(style.text_secondary),
                );

                col.add_space(12.0);

                // 5. 图标外观
                section_heading(col, t("图标外观"), style);
                if action_button(
                    col,
                    "tc_open_icon_appearance_btn",
                    t("设置图标底色与边框…"),
                    Vec2::new(full_w, 36.0),
                    true,
                    false,
                    style,
                )
                .clicked()
                {
                    let profile = self.effective_profile(config, system_dark);
                    self.icon_appearance_dialog = Some(IconAppearanceDialogState::new_for_theme(
                        profile,
                        &config.icon_size,
                    ));
                }

                col.add_space(12.0);

                // 6. 编辑配色
                section_heading(col, t("编辑配色"), style);
                let base_label = if self.draft.base_theme == "Dark" {
                    t("深色控件")
                } else {
                    t("浅色控件")
                };
                let (base_rect, base_resp) = combo_trigger_button(
                    col,
                    "tc_base_controls_combo",
                    base_label,
                    None,
                    full_w,
                    true,
                    style,
                );
                if base_resp.clicked() {
                    self.dropdown = if matches!(self.dropdown, OpenDropdown::BaseControls(_)) {
                        OpenDropdown::None
                    } else {
                        OpenDropdown::BaseControls(base_rect)
                    };
                }

                col.add_space(6.0);
                let surf_hex = self.draft.surface.clone();
                if color_swatch_button(
                    col,
                    "tc_swatch_surface",
                    t("面板底色"),
                    &surf_hex,
                    full_w,
                    style,
                )
                .clicked()
                {
                    self.color_picker = Some(HsvColorPickerState::new(
                        t("面板底色"),
                        "Surface",
                        &surf_hex,
                    ));
                }
                col.add_space(6.0);
                let text_hex = self.draft.text.clone();
                if color_swatch_button(
                    col,
                    "tc_swatch_text",
                    t("文字颜色"),
                    &text_hex,
                    full_w,
                    style,
                )
                .clicked()
                {
                    self.color_picker =
                        Some(HsvColorPickerState::new(t("文字颜色"), "Text", &text_hex));
                }
                col.add_space(6.0);
                let accent_hex = self.draft.accent.clone();
                if color_swatch_button(
                    col,
                    "tc_swatch_accent",
                    t("强调色"),
                    &accent_hex,
                    full_w,
                    style,
                )
                .clicked()
                {
                    self.color_picker =
                        Some(HsvColorPickerState::new(t("强调色"), "Accent", &accent_hex));
                }

                col.add_space(8.0);
                col.label(
                    egui::RichText::new(t(
                        "分类可独立设置配色或背景；材质也可独立设置；取消勾选即跟随全局。",
                    ))
                    .font(FontId::proportional(11.0))
                    .color(style.text_hint),
                );
                col.add_space(6.0);
            });
        super::view_left::paint_scroll_hint(ui, &scroll, style);
    }
}

pub(super) fn paint_scroll_hint(
    ui: &egui::Ui,
    scroll: &egui::scroll_area::ScrollAreaOutput<()>,
    style: &ResolvedStyle,
) {
    let rect = scroll.inner_rect;
    let remaining = scroll.content_size.y - rect.height() - scroll.state.clamped_offset().y;
    if remaining <= 0.5 {
        return;
    }
    // The automatic scrollbar fades in over several frames. Keep the overflow visible immediately.
    let painter = ui.painter().with_clip_rect(rect);
    let strength = (remaining / 16.0).min(1.0);
    for i in 0..16 {
        let bottom = rect.bottom() - i as f32;
        let band = Rect::from_min_max(
            Pos2::new(rect.left(), bottom - 1.),
            Pos2::new(rect.right() - 6., bottom),
        );
        painter.rect_filled(
            band,
            0.,
            style
                .panel_bg
                .gamma_multiply(strength * (1. - i as f32 / 16.)),
        );
    }
    let y = rect.bottom() - 6.;
    let x = rect.center().x;
    painter.add(egui::Shape::line(
        vec![
            Pos2::new(x - 5., y - 2.),
            Pos2::new(x, y + 1.),
            Pos2::new(x + 5., y - 2.),
        ],
        Stroke::new(1.6, style.text_secondary.gamma_multiply(strength)),
    ));
}

pub(super) fn section_heading(ui: &mut egui::Ui, title: &str, style: &ResolvedStyle) {
    ui.label(
        egui::RichText::new(title)
            .font(FontId::proportional(15.0))
            .strong()
            .color(style.text_primary),
    );
    ui.add_space(6.0);
}

pub(super) fn checkbox_row(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    checked: &mut bool,
    enabled: bool,
    style: &ResolvedStyle,
) -> bool {
    let mut changed = false;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let avail_w = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, 26.0), sense);
    let _ = ui.make_persistent_id(id);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *checked, label));

    let alpha: f32 = if enabled { 1.0 } else { 0.45 };
    let box_rect = Rect::from_min_size(
        Pos2::new(rect.left(), rect.center().y - 8.5),
        Vec2::splat(17.0),
    );
    if *checked {
        let fill = egui::Color32::from_rgba_unmultiplied(
            style.accent_deep.r(),
            style.accent_deep.g(),
            style.accent_deep.b(),
            (255.0 * alpha).round() as u8,
        );
        ui.painter()
            .rect_filled(box_rect, CornerRadius::same(4), fill);
        ui.painter().text(
            box_rect.center(),
            Align2::CENTER_CENTER,
            "✓",
            FontId::proportional(11.5),
            style.tab_active_text,
        );
    } else {
        ui.painter().rect_filled(
            box_rect,
            CornerRadius::same(4),
            egui::Color32::from_rgba_unmultiplied(
                style.sub_panel_bg.r(),
                style.sub_panel_bg.g(),
                style.sub_panel_bg.b(),
                (f32::from(style.sub_panel_bg.a()) * alpha).round() as u8,
            ),
        );
        ui.painter().rect_stroke(
            box_rect,
            CornerRadius::same(4),
            Stroke::new(1.0, style.border),
            StrokeKind::Inside,
        );
    }

    let text_col = if enabled {
        style.text_primary
    } else {
        style.text_hint
    };
    ui.painter().text(
        Pos2::new(box_rect.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        text_col,
    );

    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if enabled && resp.clicked() {
        *checked = !*checked;
        changed = true;
    }
    changed
}

#[allow(clippy::too_many_arguments)]
fn color_preset_tile(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    surface_hex: &str,
    text_hex: &str,
    accent_hex: &str,
    size: Vec2,
    selected: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let _ = ui.make_persistent_id(("tc_color_preset", id));
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));

    let s = parse_color(surface_hex, "#FFFFFF");
    let tx = parse_color(text_hex, "#1F2328");
    let ac = parse_color(accent_hex, "#2E6D99");
    let bg = Color32::from_rgb(s[0], s[1], s[2]);
    let fg = Color32::from_rgb(tx[0], tx[1], tx[2]);
    let accent = Color32::from_rgb(ac[0], ac[1], ac[2]);

    ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    let (sw, scol) = if selected {
        (2.2, accent)
    } else if resp.hovered() {
        (1.4, accent)
    } else {
        (
            1.0,
            Color32::from_rgba_unmultiplied(tx[0], tx[1], tx[2], 44),
        )
    };
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(sw, scol),
        StrokeKind::Inside,
    );
    if resp.hovered() {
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

fn material_pill_button(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    selected: bool,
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
    let w = (text_w + 28.0).max(94.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 38.0), Sense::click());
    let _ = ui.make_persistent_id(("tc_material_btn", id));
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label));

    let bg = if selected {
        style.tab_active_bg
    } else if resp.hovered() {
        style.hover
    } else {
        style.sub_panel_bg
    };
    let fg = if selected {
        style.tab_active_text
    } else {
        style.text_primary
    };
    let (sw, scol) = if selected {
        (2.0, style.tab_active_bg)
    } else {
        (1.0, style.border)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(sw, scol),
        StrokeKind::Inside,
    );
    if resp.hovered() {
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
