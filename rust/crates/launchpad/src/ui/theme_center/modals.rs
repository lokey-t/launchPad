use std::path::Path;

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2,
};
use lp_core::config::LauncherConfig;
use lp_core::i18n::t;

use super::{
    OpenDropdown, ThemeCenterHostAction, ThemeCenterModal, ThemeCenterWindowState, ThemeScope,
};
use crate::ui::settings::widgets::action_button;
use crate::ui::style::ResolvedStyle;

impl ThemeCenterWindowState {
    pub(super) fn render_open_dropdown(
        &mut self,
        ui: &mut egui::Ui,
        bounds: Rect,
        config: &LauncherConfig,
        system_dark: bool,
        style: &ResolvedStyle,
    ) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.dropdown = OpenDropdown::None;
            return;
        }
        let open = self.dropdown;
        let trigger_rect = match open {
            OpenDropdown::None => return,
            OpenDropdown::Scope(r)
            | OpenDropdown::SavedPresets(r)
            | OpenDropdown::BaseControls(r) => r,
        };

        struct RowItem {
            label: String,
            badge: Option<String>,
            selected: bool,
        }
        let items: Vec<RowItem> = match open {
            OpenDropdown::None => Vec::new(),
            OpenDropdown::Scope(_) => {
                let mut v = vec![RowItem {
                    label: t("全局默认").to_string(),
                    badge: None,
                    selected: self.scope == ThemeScope::Global,
                }];
                for cat in &config.categories {
                    v.push(RowItem {
                        label: cat.name.clone(),
                        badge: cat
                            .has_theme_overrides()
                            .then(|| t("（已自定义）").to_string()),
                        selected: self.scope == ThemeScope::Category(cat.id.clone()),
                    });
                }
                v
            }
            OpenDropdown::SavedPresets(_) => self
                .saved_presets
                .iter()
                .map(|p| RowItem {
                    label: p.name.clone(),
                    badge: None,
                    selected: self.selected_preset_id.as_deref() == Some(p.id.as_str()),
                })
                .collect(),
            OpenDropdown::BaseControls(_) => vec![
                RowItem {
                    label: t("浅色控件").to_string(),
                    badge: None,
                    selected: self.draft.base_theme != "Dark",
                },
                RowItem {
                    label: t("深色控件").to_string(),
                    badge: None,
                    selected: self.draft.base_theme == "Dark",
                },
            ],
        };

        let row_h = 34.0;
        let content_h = (items.len() as f32) * (row_h + 2.0) + 10.0;
        let popup_h = content_h.min(260.0);
        let top_y = if trigger_rect.bottom() + 5.0 + popup_h <= bounds.bottom() - 10.0 {
            trigger_rect.bottom() + 5.0
        } else {
            (trigger_rect.top() - 5.0 - popup_h).max(bounds.top() + 10.0)
        };
        let popup_rect = Rect::from_min_size(
            Pos2::new(trigger_rect.left(), top_y),
            Vec2::new(trigger_rect.width(), popup_h),
        );

        let fg_layer = egui::LayerId::new(
            egui::Order::Foreground,
            ui.make_persistent_id("tc_dropdown_popup_layer"),
        );
        let mut popup_ui = ui.new_child(
            egui::UiBuilder::new()
                .layer_id(fg_layer)
                .max_rect(popup_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        popup_ui
            .painter()
            .rect_filled(popup_rect, CornerRadius::same(10), style.popup_surface);
        popup_ui.painter().rect_stroke(
            popup_rect,
            CornerRadius::same(10),
            Stroke::new(1.0, style.popup_border),
            StrokeKind::Inside,
        );

        let mut picked_idx: Option<usize> = None;
        let inner_popup = popup_rect.shrink(5.0);
        let mut list_ui = popup_ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner_popup)
                .layout(Layout::top_down(Align::Min)),
        );
        egui::ScrollArea::vertical()
            .id_salt("tc_dropdown_scroll")
            .max_height(inner_popup.height())
            .show(&mut list_ui, |s_ui| {
                s_ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
                let rw = s_ui.available_width();
                for (idx, item) in items.iter().enumerate() {
                    let (r, resp) = s_ui.allocate_exact_size(Vec2::new(rw, row_h), Sense::click());
                    let _ = s_ui.make_persistent_id(("tc_dd_row", idx));
                    let bg = if item.selected {
                        style.tab_active_bg
                    } else if resp.hovered() {
                        style.popup_hover
                    } else {
                        Color32::TRANSPARENT
                    };
                    let fg = if item.selected {
                        style.tab_active_text
                    } else {
                        style.popup_text
                    };
                    if bg != Color32::TRANSPARENT {
                        s_ui.painter().rect_filled(r, CornerRadius::same(7), bg);
                    }
                    if resp.hovered() {
                        s_ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let galley = s_ui.painter().layout_no_wrap(
                        item.label.clone(),
                        FontId::proportional(12.5),
                        fg,
                    );
                    let lw = galley.size().x;
                    s_ui.painter().galley(
                        Pos2::new(r.left() + 12.0, r.center().y - galley.size().y * 0.5),
                        galley,
                        Color32::TRANSPARENT,
                    );
                    if let Some(mark) = &item.badge {
                        s_ui.painter().text(
                            Pos2::new(r.left() + 18.0 + lw, r.center().y),
                            Align2::LEFT_CENTER,
                            mark,
                            FontId::proportional(11.5),
                            if item.selected {
                                style.tab_active_text
                            } else {
                                style.accent_deep
                            },
                        );
                    }
                    if item.selected {
                        s_ui.painter().text(
                            Pos2::new(r.right() - 12.0, r.center().y),
                            Align2::RIGHT_CENTER,
                            "✓",
                            FontId::proportional(12.5),
                            fg,
                        );
                    }
                    if resp.clicked() {
                        picked_idx = Some(idx);
                    }
                }
            });

        if let Some(idx) = picked_idx {
            self.dropdown = OpenDropdown::None;
            match open {
                OpenDropdown::None => {}
                OpenDropdown::Scope(_) => {
                    let next = if idx == 0 {
                        ThemeScope::Global
                    } else if let Some(cat) = config.categories.get(idx - 1) {
                        ThemeScope::Category(cat.id.clone())
                    } else {
                        ThemeScope::Global
                    };
                    self.load_scope(config, next, system_dark);
                }
                OpenDropdown::SavedPresets(_) => {
                    if let Some(p) = self.saved_presets.get(idx) {
                        self.selected_preset_id = Some(p.id.clone());
                    }
                }
                OpenDropdown::BaseControls(_) => {
                    self.draft.base_theme = if idx == 1 {
                        "Dark".to_string()
                    } else {
                        "Light".to_string()
                    };
                    self.draft.override_colors = true;
                }
            }
            return;
        }

        // Click outside trigger & popup closes dropdown
        let clicked_outside = ui.input(|i| i.pointer.primary_pressed())
            && ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !popup_rect.contains(p) && !trigger_rect.contains(p));
        if clicked_outside {
            self.dropdown = OpenDropdown::None;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_theme_modal(
        &mut self,
        ui: &mut egui::Ui,
        bounds: Rect,
        config: &LauncherConfig,
        system_dark: bool,
        data_dir: &Path,
        style: &ResolvedStyle,
        action: &mut ThemeCenterHostAction,
    ) {
        let Some(mut modal) = self.modal.take() else {
            return;
        };
        let backdrop_resp = ui.interact(
            bounds,
            ui.make_persistent_id("tc_modal_backdrop"),
            Sense::click(),
        );
        ui.painter().rect_filled(
            bounds,
            CornerRadius::same(if style.is_frosted { 8 } else { 18 }),
            Color32::from_rgba_unmultiplied(0, 0, 0, 100),
        );

        let card_rect = Rect::from_center_size(bounds.center(), Vec2::new(410.0, 200.0));
        let _guard = ui.interact(
            card_rect,
            ui.make_persistent_id("tc_modal_card"),
            Sense::click(),
        );
        ui.painter()
            .rect_filled(card_rect, CornerRadius::same(16), style.popup_surface);
        ui.painter().rect_stroke(
            card_rect,
            CornerRadius::same(16),
            Stroke::new(1.0, style.popup_border),
            StrokeKind::Inside,
        );

        let mut mstyle = *style;
        mstyle.text_primary = style.popup_text;
        mstyle.border = style.popup_border;
        mstyle.hover = style.popup_hover;

        let inner = card_rect.shrink(20.0);
        let mut col = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::top_down(Align::Min)),
        );

        let mut keep = true;
        let mut next_follow_up: Option<ThemeCenterModal> = None;

        match &mut modal {
            ThemeCenterModal::SavePresetPrompt {
                input,
                request_focus,
            } => {
                col.label(
                    egui::RichText::new(t("保存主题"))
                        .font(FontId::proportional(16.0))
                        .strong()
                        .color(mstyle.text_primary),
                );
                col.add_space(8.0);
                col.label(
                    egui::RichText::new(t("主题名称"))
                        .font(FontId::proportional(12.5))
                        .color(mstyle.text_secondary),
                );
                col.add_space(6.0);
                let (box_r, _) =
                    col.allocate_exact_size(Vec2::new(inner.width(), 34.0), Sense::hover());
                col.painter()
                    .rect_filled(box_r, CornerRadius::same(8), mstyle.sub_panel_bg);
                col.painter().rect_stroke(
                    box_r,
                    CornerRadius::same(8),
                    Stroke::new(1.0, mstyle.accent_deep),
                    StrokeKind::Inside,
                );
                let mut e_ui = col.new_child(
                    egui::UiBuilder::new()
                        .max_rect(box_r.shrink2(Vec2::new(10.0, 5.0)))
                        .layout(Layout::left_to_right(Align::Center)),
                );
                let te = e_ui.add(
                    egui::TextEdit::singleline(input)
                        .id(e_ui.make_persistent_id("tc_preset_name_edit"))
                        .frame(egui::Frame::NONE)
                        .font(FontId::proportional(13.0))
                        .text_color(mstyle.text_primary)
                        .char_limit(64)
                        .desired_width(box_r.width() - 20.0),
                );
                if *request_focus {
                    te.request_focus();
                    *request_focus = false;
                }
                let enter = col.input(|i| i.key_pressed(egui::Key::Enter));
                col.add_space(16.0);
                let can_save = !input.trim().is_empty();
                let mut confirmed_name: Option<String> = None;
                col.with_layout(Layout::right_to_left(Align::Center), |btns| {
                    if action_button(
                        btns,
                        "tc_modal_save_ok",
                        t("确定"),
                        Vec2::new(80.0, 32.0),
                        can_save,
                        true,
                        &mstyle,
                    )
                    .clicked()
                        || (enter && can_save)
                    {
                        confirmed_name = Some(input.trim().to_string());
                        keep = false;
                    }
                    btns.add_space(8.0);
                    if action_button(
                        btns,
                        "tc_modal_save_cancel",
                        t("取消"),
                        Vec2::new(74.0, 32.0),
                        true,
                        false,
                        &mstyle,
                    )
                    .clicked()
                    {
                        keep = false;
                    }
                });
                if let Some(name) = confirmed_name {
                    self.save_current_as_preset(config, system_dark, data_dir, &name);
                    next_follow_up = self.modal.take();
                }
            }
            ThemeCenterModal::ConfirmResetDefaultTheme => {
                render_confirm_body(
                    &mut col,
                    t("恢复默认主题"),
                    t(
                        "确定要恢复默认主题吗？\n全局配色、背景、材质、图标外观以及各分类的独立主题设置将全部回到默认。",
                    ),
                    &mstyle,
                    |ok| {
                        keep = false;
                        if ok {
                            *action = ThemeCenterHostAction::CommitResetDefaultTheme;
                        }
                    },
                );
            }
            ThemeCenterModal::ConfirmDeletePreset(preset) => {
                let p_clone = preset.clone();
                let body = t("删除预设“{0}”？当前已应用的主题和素材不受影响。")
                    .replace("{0}", &p_clone.name);
                let mut do_del = false;
                render_confirm_body(&mut col, t("删除主题"), &body, &mstyle, |ok| {
                    keep = false;
                    do_del = ok;
                });
                if do_del {
                    self.delete_preset_confirmed(data_dir, &p_clone);
                    next_follow_up = self.modal.take();
                }
            }
            ThemeCenterModal::ConfirmPluginThemeImport { path, plugin_id } => {
                let p_clone = path.clone();
                let body = t("该主题需要插件 {0}。请安装并启用兼容版本以获得完整效果；当前将使用备用样式，并保留插件配置。是否继续？")
                    .replace("{0}", plugin_id);
                let mut do_imp = false;
                render_confirm_body(&mut col, t("主题插件提示"), &body, &mstyle, |ok| {
                    keep = false;
                    do_imp = ok;
                });
                if do_imp {
                    self.finish_import_preset(data_dir, &p_clone);
                    next_follow_up = self.modal.take();
                }
            }
            ThemeCenterModal::ConfirmPluginThemeApply { theme, plugin_id } => {
                let t_clone = (**theme).clone();
                let body = t("该主题需要插件 {0}。请安装并启用兼容版本以获得完整效果；当前将使用备用样式，并保留插件配置。是否继续？")
                    .replace("{0}", plugin_id);
                let mut do_app = false;
                render_confirm_body(&mut col, t("主题插件提示"), &body, &mstyle, |ok| {
                    keep = false;
                    do_app = ok;
                });
                if do_app {
                    self.finish_apply_loaded_preset(t_clone);
                    next_follow_up = self.modal.take();
                    *action = ThemeCenterHostAction::CommitSave { close_after: false };
                }
            }
            ThemeCenterModal::Notice { title, message } => {
                col.label(
                    egui::RichText::new(title.as_str())
                        .font(FontId::proportional(16.0))
                        .strong()
                        .color(mstyle.text_primary),
                );
                col.add_space(10.0);
                col.label(
                    egui::RichText::new(message.as_str())
                        .font(FontId::proportional(12.5))
                        .color(mstyle.text_secondary),
                );
                col.with_layout(Layout::bottom_up(Align::Max), |btns| {
                    if action_button(
                        btns,
                        "tc_notice_ok",
                        t("确定"),
                        Vec2::new(82.0, 32.0),
                        true,
                        true,
                        &mstyle,
                    )
                    .clicked()
                    {
                        keep = false;
                    }
                });
            }
        }

        if keep {
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let click_out = backdrop_resp.clicked()
                && ui
                    .input(|i| i.pointer.interact_pos())
                    .is_some_and(|p| !card_rect.contains(p));
            if esc || click_out {
                keep = false;
            }
        }

        if let Some(follow) = next_follow_up {
            self.modal = Some(follow);
        } else if keep {
            self.modal = Some(modal);
        }
    }
}

fn render_confirm_body(
    ui: &mut egui::Ui,
    title: &str,
    body: &str,
    style: &ResolvedStyle,
    mut on_done: impl FnMut(bool),
) {
    ui.label(
        egui::RichText::new(title)
            .font(FontId::proportional(16.0))
            .strong()
            .color(style.text_primary),
    );
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(body)
            .font(FontId::proportional(12.5))
            .color(style.text_secondary),
    );
    ui.with_layout(Layout::bottom_up(Align::Max), |bottom| {
        bottom.horizontal(|btns| {
            if action_button(
                btns,
                "tc_confirm_ok",
                t("确定"),
                Vec2::new(80.0, 32.0),
                true,
                true,
                style,
            )
            .clicked()
            {
                on_done(true);
            }
            btns.add_space(8.0);
            if action_button(
                btns,
                "tc_confirm_cancel",
                t("取消"),
                Vec2::new(74.0, 32.0),
                true,
                false,
                style,
            )
            .clicked()
            {
                on_done(false);
            }
        });
    });
}
