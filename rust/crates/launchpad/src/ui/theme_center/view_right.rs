use std::path::Path;
use std::time::Instant;

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2,
};
use lp_core::config::{LauncherConfig, ThemeProfile};
use lp_core::i18n::t;
use lp_core::theme::{glass_depth, glass_strength};

use super::view_left::{checkbox_row, section_heading};
use std::sync::Arc;

use super::{OpenDropdown, ThemeCenterHostAction, ThemeCenterModal, ThemeCenterWindowState};
use crate::plugins::publish_render_context;
use crate::ui::icon_appearance::{IconAppearanceOutcome, render_icon_appearance_modal};
use crate::ui::settings::widgets::action_button;
use crate::ui::style::{ResolvedStyle, with_opacity};
use crate::widgets::color_picker::{ColorPickerOutcome, render_color_picker_modal};
use crate::widgets::icon_surface::{IconSurfaceParams, paint_icon_surface};
use crate::widgets::opacity_slider;
use crate::widgets::preview_icons::{PreviewAsset, paint_preview_icon};

impl ThemeCenterWindowState {
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        config: &LauncherConfig,
        system_dark: bool,
        data_dir: &Path,
    ) -> ThemeCenterHostAction {
        let now = Instant::now();
        let mut action = ThemeCenterHostAction::None;
        publish_render_context(
            ui.ctx(),
            Arc::new(self.plugin_styles.clone()),
            &config.animation_mode,
            true,
        );

        let effective = self.effective_profile(config, system_dark);
        let style = ResolvedStyle::from_profile(&effective);
        let glass = effective.material == "Frosted";
        let card_rect = ui.max_rect();
        let outer_radius = if glass { 8 } else { 18 };

        // Outer window card reflects live glass surface color / material in real time!
        ui.painter().rect_filled(
            card_rect,
            CornerRadius::same(outer_radius),
            style.window_surface,
        );
        ui.painter().rect_stroke(
            card_rect,
            CornerRadius::same(outer_radius),
            Stroke::new(1.0, style.border),
            StrokeKind::Inside,
        );

        let modal_open = self.modal.is_some()
            || self.icon_appearance_dialog.is_some()
            || self.color_picker.is_some();

        let inner = card_rect.shrink(26.0);
        let header_h = 56.0;
        let footer_h = 42.0;
        let header_rect = Rect::from_min_size(inner.min, Vec2::new(inner.width(), header_h));
        let footer_rect = Rect::from_min_max(
            Pos2::new(inner.left(), inner.bottom() - footer_h),
            inner.max,
        );
        let cols_rect = Rect::from_min_max(
            Pos2::new(inner.left(), header_rect.bottom() + 10.0),
            Pos2::new(inner.right(), footer_rect.top() - 14.0),
        );

        // Header (drag to move window & inspect frosted desktop behind it + close button)
        self.render_header(ui, header_rect, &style, modal_open, &mut action);

        // Two-column body (left 1.0 : 28px gap : right 1.1)
        let gap = 28.0;
        let avail_cols_w = (cols_rect.width() - gap).max(320.0);
        let left_w = (avail_cols_w * (1.0 / 2.1)).floor();
        let left_rect = Rect::from_min_size(cols_rect.min, Vec2::new(left_w, cols_rect.height()));
        let right_rect = Rect::from_min_max(
            Pos2::new(left_rect.right() + gap, cols_rect.top()),
            cols_rect.max,
        );

        let mut left_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        if modal_open {
            left_ui.disable();
        }
        self.render_left_column(
            &mut left_ui,
            config,
            system_dark,
            data_dir,
            &style,
            &mut action,
        );

        let mut right_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(right_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        if modal_open {
            right_ui.disable();
        }
        self.render_right_column(
            &mut right_ui,
            config,
            system_dark,
            &effective,
            &style,
            now,
            &mut action,
        );

        // Footer bar
        let mut foot_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(footer_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        if modal_open {
            foot_ui.disable();
        }
        self.render_footer(&mut foot_ui, config, system_dark, &style, &mut action);

        // Floating Dropdown Popup Overlay
        if !matches!(self.dropdown, OpenDropdown::None) && !modal_open {
            self.render_open_dropdown(ui, card_rect, config, system_dark, &style);
        }

        // Modal overlays (IconAppearanceEditor / HSV ColorPicker / Preset & Reset Modals)
        if self.icon_appearance_dialog.is_some() {
            if let Some(IconAppearanceOutcome::SavedTheme(updated)) = render_icon_appearance_modal(
                ui,
                card_rect,
                &mut self.icon_appearance_dialog,
                &self.plugin_styles,
                &style,
                1.0,
            ) {
                self.draft.override_icons = true;
                self.draft.icon_background = updated.icon_background;
                self.draft.icon_opacity = updated.icon_opacity;
                self.draft.icon_border_mode = updated.icon_border_mode;
                self.draft.icon_border_color = updated.icon_border_color;
                self.draft.icon_border_width = updated.icon_border_width;
                self.draft.icon_shadow_direction = updated.icon_shadow_direction;
                self.draft.icon_shadow_depth = updated.icon_shadow_depth;
                self.draft.icon_shadow_strength = updated.icon_shadow_strength;
                self.draft.icon_effects = updated.icon_effects;
                self.draft.icon_fallback_mode = updated.icon_fallback_mode;
            }
        } else if self.color_picker.is_some() {
            if let Some(ColorPickerOutcome::Confirmed { target_tag, hex }) =
                render_color_picker_modal(ui, card_rect, &mut self.color_picker, &style, 1.0)
            {
                match target_tag.as_str() {
                    "Surface" => self.draft.surface = hex,
                    "Text" => self.draft.text = hex,
                    "Accent" => self.draft.accent = hex,
                    _ => {}
                }
                self.draft.name = t("自定义").to_string();
                self.draft.override_colors = true;
            }
        } else if self.modal.is_some() {
            self.render_theme_modal(
                ui,
                card_rect,
                config,
                system_dark,
                data_dir,
                &style,
                &mut action,
            );
        }

        if self.preview_bg.is_animating() || self.preview_bg.is_loading() {
            ui.ctx().request_repaint();
        }
        action
    }

    fn render_header(
        &mut self,
        ui: &mut egui::Ui,
        header_rect: Rect,
        style: &ResolvedStyle,
        blocked: bool,
        action: &mut ThemeCenterHostAction,
    ) {
        let close_rect = Rect::from_min_size(
            Pos2::new(header_rect.right() - 32.0, header_rect.top()),
            Vec2::splat(32.0),
        );
        let drag_rect = Rect::from_min_max(
            header_rect.min,
            Pos2::new(close_rect.left() - 8.0, header_rect.bottom()),
        );
        if !blocked {
            let drag_resp = ui.interact(
                drag_rect,
                ui.make_persistent_id("tc_header_drag"),
                Sense::click_and_drag(),
            );
            if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                *action = ThemeCenterHostAction::StartDragMove;
            }
        }

        ui.painter().text(
            Pos2::new(header_rect.left(), header_rect.top() + 14.0),
            Align2::LEFT_CENTER,
            t("主题中心"),
            FontId::proportional(23.0),
            style.text_primary,
        );
        ui.painter().text(
            Pos2::new(header_rect.left(), header_rect.top() + 42.0),
            Align2::LEFT_CENTER,
            t("让每个分类拥有自己的氛围。修改后点击应用保存。"),
            FontId::proportional(12.0),
            style.text_secondary,
        );

        let close_resp = if blocked {
            None
        } else {
            let r = ui.interact(
                close_rect,
                ui.make_persistent_id("tc_close_btn"),
                Sense::click(),
            );
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("关闭")));
            Some(r)
        };
        if close_resp.as_ref().is_some_and(egui::Response::hovered) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(
                close_rect,
                CornerRadius::same(16),
                Color32::from_rgba_unmultiplied(0, 0, 0, 32),
            );
        }
        ui.painter().text(
            close_rect.center(),
            Align2::CENTER_CENTER,
            "✕",
            FontId::proportional(14.0),
            style.text_primary,
        );
        if close_resp.is_some_and(|r| r.clicked()) {
            *action = ThemeCenterHostAction::CloseCancel;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_right_column(
        &mut self,
        ui: &mut egui::Ui,
        config: &LauncherConfig,
        system_dark: bool,
        effective: &ThemeProfile,
        style: &ResolvedStyle,
        now: Instant,
        action: &mut ThemeCenterHostAction,
    ) {
        let glass = effective.material == "Frosted";

        ui.style_mut().spacing.scroll = egui::style::ScrollStyle::thin();
        ui.style_mut().spacing.scroll.dormant_handle_opacity = 0.60;
        let scroll = egui::ScrollArea::vertical()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .id_salt("lp_theme_center_right_scroll")
            .auto_shrink([false, false])
            .show(ui, |col| {
                let full_w = (col.available_width() - 8.0).max(220.0);

                // 1. 实时预览标题 + 迷你启动台预览卡片 (Height = 190)
                let preview_title = if glass {
                    t("实时窗口材质预览（可拖动窗口查看）")
                } else {
                    t("实时预览")
                };
                section_heading(col, preview_title, style);

                let (preview_rect, _) =
                    col.allocate_exact_size(Vec2::new(full_w, 172.0), Sense::hover());

                let ppp = col.ctx().pixels_per_point().max(1.0);
                let target_px = (
                    (preview_rect.width() * ppp).round().max(64.0) as u32,
                    (preview_rect.height() * ppp).round().max(64.0) as u32,
                );
                self.preview_bg.set_paused(glass);
                self.preview_bg.sync_profile(
                    col.ctx(),
                    effective,
                    target_px,
                    "Off",
                    false,
                    0.0,
                    now,
                );
                if let Some(bg_err) = self.preview_bg.take_load_error() {
                    self.preview_failed = true;
                    self.status_text = bg_err;
                }

                // Avoid double-applying glass tint inside `_previewCard` when window itself is Frosted
                if !glass {
                    self.preview_bg
                        .paint(col.ctx(), col.painter(), preview_rect, 14.0, 1.0, now);
                    col.painter().rect_stroke(
                        preview_rect,
                        CornerRadius::same(14),
                        Stroke::new(1.0, style.border),
                        StrokeKind::Inside,
                    );
                }

                paint_mini_launchpad_demo(col.ctx(), col.painter(), preview_rect, effective, style);

                col.add_space(8.0);

                // 2. Frosted glass controls (shown immediately below preview when Frosted is active)
                if glass {
                    if action_button(
                        col,
                        "tc_reset_glass_70_btn",
                        t("恢复磨砂默认配置（70%）"),
                        Vec2::new(full_w, 34.0),
                        true,
                        false,
                        style,
                    )
                    .clicked()
                    {
                        self.ensure_material_override(config, system_dark);
                        self.draft.glass_blur_strength = 0.7;
                        self.draft.glass_color_depth = 0.7;
                    }

                    col.add_space(6.0);
                    let mut strength = glass_strength(effective);
                    if render_slider_card(
                        col,
                        "tc_glass_blur_slider",
                        t("磨砂强度"),
                        &mut strength,
                        t("清晰透明"),
                        t("深度磨砂"),
                        None,
                        true,
                        full_w,
                        style,
                    ) {
                        self.ensure_material_override(config, system_dark);
                        self.draft.glass_blur_strength = strength;
                        col.ctx().request_repaint();
                    }

                    col.add_space(6.0);
                    let mut depth = glass_depth(effective);
                    if render_slider_card(
                        col,
                        "tc_glass_depth_slider",
                        t("玻璃颜色深度"),
                        &mut depth,
                        t("无染色"),
                        t("不透明底色"),
                        Some(t("使用当前配色的面板底色，不影响磨砂强度。")),
                        true,
                        full_w,
                        style,
                    ) {
                        self.ensure_material_override(config, system_dark);
                        self.draft.glass_color_depth = depth;
                        col.ctx().request_repaint();
                    }

                    col.add_space(8.0);
                }

                // 3. 背景素材（普通材质下可交互；磨砂启用时停用上传/覆盖/遮罩，并提示“原背景已保留”）
                let bg_enabled = !glass;
                if self.is_category_scope() {
                    let _ = checkbox_row(
                        col,
                        "tc_override_bg_chk",
                        t("为此分类单独设置背景"),
                        &mut self.draft.override_background,
                        bg_enabled,
                        style,
                    );
                    col.add_space(4.0);
                }

                section_heading(col, t("背景素材"), style);
                col.horizontal(|row| {
                    row.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    if action_button(
                        row,
                        "tc_upload_bg_btn",
                        t("上传背景…"),
                        Vec2::new(104.0, 34.0),
                        bg_enabled,
                        false,
                        style,
                    )
                    .clicked()
                    {
                        *action = ThemeCenterHostAction::PickBackgroundFile;
                    }
                    if action_button(
                        row,
                        "tc_clear_bg_btn",
                        t("清除背景"),
                        Vec2::new(92.0, 34.0),
                        bg_enabled,
                        false,
                        style,
                    )
                    .clicked()
                    {
                        self.set_background_path(None);
                    }
                });

                col.add_space(6.0);
                let has_draft_bg = self
                    .draft
                    .background_path
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());
                let file_caption = if glass {
                    if has_draft_bg {
                        format!("{}{}", t("背景已停用"), t(" · 原背景已保留"))
                    } else {
                        t("背景已停用").to_string()
                    }
                } else if let Some(p) = self
                    .draft
                    .background_path
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    Path::new(p)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(p)
                        .to_string()
                } else {
                    t("未设置背景 · 使用主题底色").to_string()
                };
                col.label(
                    egui::RichText::new(file_caption)
                        .font(FontId::proportional(11.5))
                        .color(style.text_secondary),
                );

                col.add_space(10.0);
                let mut dim = if self.draft.background_dim.is_finite() {
                    self.draft.background_dim.clamp(0.0, 1.0)
                } else {
                    0.35
                };
                if render_slider_card(
                    col,
                    "tc_bg_dim_slider",
                    t("背景遮罩"),
                    &mut dim,
                    t("清晰通透"),
                    t("柔和易读"),
                    None,
                    bg_enabled,
                    full_w,
                    style,
                ) {
                    self.draft.background_dim = dim;
                }

                // 4. 系统不支持磨砂 / 背景错误 / 保存状态提示
                let status_to_show =
                    if glass && !self.glass_supported && self.status_text.is_empty() {
                        t("当前系统无法启用窗口玻璃效果。")
                    } else {
                        self.status_text.as_str()
                    };
                if !status_to_show.is_empty() {
                    col.add_space(10.0);
                    let status_col = if self.preview_failed || (glass && !self.glass_supported) {
                        Color32::from_rgb(214, 72, 72)
                    } else {
                        style.accent_deep
                    };
                    col.label(
                        egui::RichText::new(status_to_show)
                            .font(FontId::proportional(12.0))
                            .color(status_col),
                    );
                }
                col.add_space(6.0);
            });
        super::view_left::paint_scroll_hint(ui, &scroll, style);
    }

    fn render_footer(
        &mut self,
        ui: &mut egui::Ui,
        config: &LauncherConfig,
        system_dark: bool,
        style: &ResolvedStyle,
        action: &mut ThemeCenterHostAction,
    ) {
        if action_button(
            ui,
            "tc_restore_follow_global_btn",
            t("恢复跟随全局"),
            Vec2::new(112.0, 36.0),
            self.is_category_scope(),
            false,
            style,
        )
        .clicked()
        {
            self.restore_follow_global(config, system_dark);
        }
        ui.add_space(8.0);
        if action_button(
            ui,
            "tc_reset_default_theme_btn",
            t("恢复默认主题"),
            Vec2::new(112.0, 36.0),
            true,
            false,
            style,
        )
        .clicked()
        {
            self.modal = Some(ThemeCenterModal::ConfirmResetDefaultTheme);
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |right| {
            if action_button(
                right,
                "tc_save_and_close_btn",
                t("保存并关闭"),
                Vec2::new(102.0, 36.0),
                true,
                true,
                style,
            )
            .clicked()
            {
                *action = ThemeCenterHostAction::CommitSave { close_after: true };
            }
            right.add_space(8.0);
            if action_button(
                right,
                "tc_apply_and_save_btn",
                t("应用并保存"),
                Vec2::new(102.0, 36.0),
                true,
                false,
                style,
            )
            .clicked()
            {
                *action = ThemeCenterHostAction::CommitSave { close_after: false };
            }
            right.add_space(8.0);
            if action_button(
                right,
                "tc_cancel_btn",
                t("取消"),
                Vec2::new(72.0, 36.0),
                true,
                false,
                style,
            )
            .clicked()
            {
                *action = ThemeCenterHostAction::CloseCancel;
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn render_slider_card(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    value: &mut f64,
    left_caption: &str,
    right_caption: &str,
    extra_note: Option<&str>,
    enabled: bool,
    width: f32,
    style: &ResolvedStyle,
) -> bool {
    let h = if extra_note.is_some() { 104.0 } else { 82.0 };
    let (card_rect, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    let alpha = if enabled { 1.0 } else { 0.48 };
    ui.painter().rect_filled(
        card_rect,
        CornerRadius::same(12),
        with_opacity(style.sub_panel_bg, alpha),
    );

    let inner = card_rect.shrink2(Vec2::new(14.0, 8.0));
    let mut c_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );

    c_ui.horizontal(|hdr| {
        hdr.label(
            egui::RichText::new(title)
                .font(FontId::proportional(12.0))
                .color(with_opacity(style.text_primary, alpha)),
        );
        hdr.with_layout(Layout::right_to_left(Align::Center), |r| {
            r.label(
                egui::RichText::new(format!("{:.0}%", (value.clamp(0.0, 1.0) * 100.0).round()))
                    .font(FontId::proportional(12.0))
                    .strong()
                    .color(with_opacity(style.accent_deep, alpha)),
            );
        });
    });

    let changed = opacity_slider(&mut c_ui, id, value, 0.0, 1.0, 0.01, enabled, style);

    c_ui.horizontal(|ends| {
        ends.label(
            egui::RichText::new(left_caption)
                .font(FontId::proportional(11.0))
                .color(with_opacity(style.text_secondary, alpha)),
        );
        ends.with_layout(Layout::right_to_left(Align::Center), |r| {
            r.label(
                egui::RichText::new(right_caption)
                    .font(FontId::proportional(11.0))
                    .color(with_opacity(style.text_secondary, alpha)),
            );
        });
    });

    if let Some(note) = extra_note {
        c_ui.add_space(2.0);
        c_ui.label(
            egui::RichText::new(note)
                .font(FontId::proportional(11.0))
                .color(with_opacity(style.text_hint, alpha)),
        );
    }

    changed
}

fn paint_mini_launchpad_demo(
    ctx: &egui::Context,
    painter: &egui::Painter,
    card_rect: Rect,
    effective: &ThemeProfile,
    style: &ResolvedStyle,
) {
    let inner = card_rect.shrink(20.0);
    painter.text(
        Pos2::new(inner.left() + 4.0, inner.top() + 14.0),
        Align2::LEFT_CENTER,
        t("启动台   ·   我的分类"),
        FontId::proportional(15.0),
        style.text_primary,
    );

    let names = [t("工作"), t("文件"), t("照片"), t("音乐")];
    let assets = [
        PreviewAsset::Document,
        PreviewAsset::Photo,
        PreviewAsset::Music,
    ];
    let cols = 4usize;
    let col_w = inner.width() / (cols as f32);
    let row_center_y = inner.top() + 82.0;

    for (idx, name) in names.iter().enumerate() {
        let cx = inner.left() + ((idx as f32) + 0.5) * col_w;
        let box_rect = Rect::from_center_size(Pos2::new(cx, row_center_y), Vec2::splat(48.0));

        paint_icon_surface(
            ctx,
            painter,
            box_rect,
            &IconSurfaceParams::for_theme(effective, 12.0, 1.0),
        );

        if idx == 0 {
            // Mini folder tile ("工作") containing 2×2 preview thumbnails
            let folder_rect = box_rect.shrink(1.0);
            painter.rect_filled(folder_rect, CornerRadius::same(11), style.sub_panel_bg);
            painter.rect_stroke(
                folder_rect,
                CornerRadius::same(11),
                Stroke::new(1.0, style.border),
                StrokeKind::Inside,
            );
            let grid_r = folder_rect.shrink(4.0);
            let cell = grid_r.width() * 0.5;
            for (f_idx, &asset) in assets.iter().enumerate().take(2) {
                let thumb_r = Rect::from_min_size(
                    Pos2::new(
                        grid_r.left() + (f_idx as f32) * cell + 0.5,
                        grid_r.top() + 0.5,
                    ),
                    Vec2::splat((cell - 1.0).max(8.0)),
                );
                paint_preview_icon(ctx, painter, asset, thumb_r, 1.0);
            }
        } else {
            paint_preview_icon(ctx, painter, assets[idx - 1], box_rect.shrink(2.0), 1.0);
        }

        painter.text(
            Pos2::new(cx, box_rect.bottom() + 14.0),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(12.0),
            style.text_secondary,
        );
    }
}
