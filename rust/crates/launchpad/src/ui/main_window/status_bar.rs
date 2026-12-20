use std::time::Instant;

use egui::{Align2, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use lp_core::i18n::t;
use lp_core::motion::{AnimationMode, duration_ms};

use super::{HostRequest, HostUiEnv, MainWindowState};
use crate::launcher::AppLauncher;
use crate::ui::menu::{MenuAction, MenuRow};
use crate::ui::style::{ResolvedStyle, with_opacity};

impl MainWindowState {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_footer(
        &mut self,
        ui: &mut egui::Ui,
        style: &ResolvedStyle,
        opacity: f32,
        env: &HostUiEnv,
        _launcher: &mut dyn AppLauncher,
        now: Instant,
        request: &mut HostRequest,
    ) {
        let footer_rect =
            Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 26.0));
        if !style.is_frosted {
            ui.painter().line_segment(
                [
                    Pos2::new(footer_rect.left(), footer_rect.top()),
                    Pos2::new(footer_rect.right(), footer_rect.top()),
                ],
                Stroke::new(1.0, with_opacity(style.divider, opacity)),
            );
        }

        let status_text = if let Some((flash, _)) = &self.status_flash {
            flash.clone()
        } else {
            let cat_count = self.config.categories.len();
            let entry_count: usize = self
                .config
                .categories
                .iter()
                .map(|c| c.visible_entries().count())
                .sum();
            if lp_core::i18n::language() == "en-US" {
                format!("{cat_count} categories · {entry_count} apps")
            } else {
                format!("{cat_count} 个分类 · {entry_count} 个应用")
            }
        };

        let dock_snapshot = if let Some(plugins) = self.plugins.as_mut() {
            plugins.sync_now();
            Some((
                !plugins.list.is_empty(),
                plugins
                    .list
                    .iter()
                    .filter(|p| p.state.enabled && p.v2().is_some())
                    .map(|p| (p.id().to_string(), p.name().to_string()))
                    .collect::<Vec<_>>(),
                plugins.host.running_count(),
            ))
        } else {
            None
        };
        let (any_plugins, enabled_plugins, running_count) =
            dock_snapshot.unwrap_or_else(|| (false, Vec::new(), 0));

        let mut right_cursor = footer_rect.right() - 2.0;

        if any_plugins {
            // Manager entry: vector icon + active process count.
            let manager_rect = Rect::from_min_size(
                Pos2::new(right_cursor - 46.0, footer_rect.top() + 1.0),
                Vec2::new(46.0, 24.0),
            );
            right_cursor = manager_rect.left() - 4.0;
            let manager_resp = ui.interact(
                manager_rect,
                ui.make_persistent_id("plugin_manager_entry"),
                Sense::click(),
            );
            manager_resp
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("管理插件")));
            let m_hover = manager_resp.hovered();
            if m_hover {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().rect_filled(
                    manager_rect,
                    CornerRadius::same(7),
                    with_opacity(style.hover, opacity),
                );
            }
            let icon_rect = Rect::from_center_size(
                Pos2::new(manager_rect.left() + 12.0, manager_rect.center().y),
                Vec2::splat(16.0),
            );
            let graphic = crate::plugins::default_icon_graphic();
            let px = (16.0 * ui.ctx().pixels_per_point().max(1.0))
                .round()
                .clamp(8.0, 128.0) as u32;
            let tex = if let Some(plugins) = self.plugins.as_ref() {
                plugins.svg_texture(ui.ctx(), "manager", &graphic, px)
            } else {
                ui.ctx().load_texture(
                    "lp_plugin_manager",
                    egui::ColorImage::example(),
                    egui::TextureOptions::LINEAR,
                )
            };
            ui.painter().image(
                tex.id(),
                icon_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                with_opacity(
                    style.text_secondary,
                    opacity * if m_hover { 1.0 } else { 0.7 },
                ),
            );
            ui.painter().text(
                Pos2::new(manager_rect.right() - 4.0, manager_rect.center().y),
                Align2::RIGHT_CENTER,
                running_count.to_string(),
                FontId::proportional(11.0),
                with_opacity(style.text_secondary, opacity),
            );
            if manager_resp.clicked() {
                *request = HostRequest::OpenPluginSettings;
            }

            // Enabled plugin buttons (22 px monochrome SVG icons).
            let pulse_duration = duration_ms(
                AnimationMode::from(self.config.animation_mode.as_str()),
                env.system_animations,
                320.0,
            );
            for (plugin_id, plugin_name) in enabled_plugins.iter().rev() {
                let btn_rect = Rect::from_min_size(
                    Pos2::new(right_cursor - 28.0, footer_rect.top() + 1.0),
                    Vec2::new(28.0, 24.0),
                );
                right_cursor = btn_rect.left() - 1.0;
                let resp = ui.interact(
                    btn_rect,
                    ui.make_persistent_id(("plugin_dock_btn", plugin_id.as_str())),
                    Sense::click(),
                );
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, plugin_name)
                });
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }

                // Press pulse fade (pointer down feedback).
                let pulse_started = self
                    .plugins
                    .as_ref()
                    .and_then(|p| p.dock_pulse.get(plugin_id).copied());
                if let Some(started) = pulse_started {
                    let elapsed_ms = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
                    if pulse_duration > 0.0 && elapsed_ms < pulse_duration {
                        let remain = 1.0 - (elapsed_ms / pulse_duration).clamp(0.0, 1.0);
                        let alpha = 0.13 * remain * opacity;
                        ui.painter().rect_filled(
                            btn_rect,
                            CornerRadius::same(7),
                            with_opacity(style.text_primary, alpha),
                        );
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(16));
                    }
                }

                let graphic = if let Some(plugins) = self.plugins.as_mut() {
                    plugins.icon_graphic(plugin_id)
                } else {
                    crate::plugins::default_icon_graphic()
                };
                let px = (22.0 * ui.ctx().pixels_per_point().max(1.0))
                    .round()
                    .clamp(8.0, 128.0) as u32;
                if let Some(plugins) = self.plugins.as_ref() {
                    let tex =
                        plugins.svg_texture(ui.ctx(), &format!("dock:{plugin_id}"), &graphic, px);
                    let icon_rect = Rect::from_center_size(btn_rect.center(), Vec2::splat(22.0));
                    let icon_opacity = if resp.hovered() { 0.95 } else { 0.6 } * opacity;
                    ui.painter().image(
                        tex.id(),
                        icon_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        with_opacity(style.text_primary, icon_opacity),
                    );
                }

                if resp.secondary_clicked() {
                    let pos = ui
                        .input(|i| i.pointer.interact_pos())
                        .unwrap_or_else(|| btn_rect.center());
                    let rows = vec![
                        MenuRow::Item {
                            label: t("禁用插件").to_string(),
                            icon: String::new(),
                            enabled: true,
                            action: Some(MenuAction::PluginDisable(plugin_id.clone())),
                            children: Vec::new(),
                        },
                        MenuRow::Item {
                            label: t("删除插件").to_string(),
                            icon: String::new(),
                            enabled: true,
                            action: Some(MenuAction::PluginUninstallPrompt {
                                plugin_id: plugin_id.clone(),
                                name: plugin_name.clone(),
                            }),
                            children: Vec::new(),
                        },
                    ];
                    self.context_menu.open_at(pos, rows);
                } else if resp.clicked() {
                    if let Some(plugins) = self.plugins.as_mut() {
                        plugins.pulse_dock_button(plugin_id, now);
                    }
                    self.open_plugin_from_dock(plugin_id, ui.ctx(), env);
                }
            }
        } else {
            let hint = if lp_core::i18n::language() == "en-US" {
                "Drop files or shortcuts to add"
            } else {
                "拖入文件或快捷方式即可添加应用"
            };
            ui.painter().text(
                Pos2::new(footer_rect.right() - 2.0, footer_rect.center().y + 2.0),
                Align2::RIGHT_CENTER,
                hint,
                FontId::proportional(11.0),
                with_opacity(style.text_hint, opacity),
            );
        }

        ui.painter().text(
            Pos2::new(footer_rect.left() + 2.0, footer_rect.center().y + 2.0),
            Align2::LEFT_CENTER,
            status_text,
            FontId::proportional(11.0),
            with_opacity(style.text_hint, opacity),
        );
        ui.allocate_space(Vec2::new(footer_rect.width(), 26.0));
    }
}
