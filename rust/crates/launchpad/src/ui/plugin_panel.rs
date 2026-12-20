use std::time::Instant;

use egui::{Align, CornerRadius, FontId, Layout, Rect, Sense, Stroke, StrokeKind, Vec2, pos2};
use lp_core::i18n::t;

use crate::ui::main_window::MainWindowState;
use crate::ui::style::{ResolvedStyle, with_opacity};

#[allow(clippy::too_many_arguments)]
pub fn render_plugin_panel(
    ui: &mut egui::Ui,
    card_rect: Rect,
    state: &mut MainWindowState,
    style: &ResolvedStyle,
    opacity: f32,
) {
    let Some(panel_snapshot) = state.plugins.as_ref().and_then(|p| p.panel.clone()) else {
        return;
    };
    let plugin_id = panel_snapshot.plugin_id.clone();
    let now = Instant::now();
    let Some(plugins) = state.plugins.as_mut() else {
        return;
    };
    plugins.sync_now();
    let Some(plugin) = plugins
        .list
        .iter()
        .find(|p| p.id() == plugin_id && p.state.enabled)
        .cloned()
    else {
        plugins.panel = None;
        return;
    };
    let Some(manifest) = plugin.v2().cloned() else {
        plugins.panel = None;
        return;
    };

    let width = 430.0_f32.min(card_rect.width() - 80.0).max(260.0);
    let max_h = (card_rect.height() - 80.0).max(180.0);
    let height = max_h.min(560.0);
    let panel_rect = Rect::from_center_size(card_rect.center(), Vec2::new(width, height));
    let radius = CornerRadius::same(16);

    let backdrop = ui.interact(
        card_rect,
        ui.make_persistent_id("plugin_panel_backdrop"),
        Sense::click(),
    );
    ui.painter().rect_filled(
        card_rect.shrink(1.0),
        CornerRadius::same(if style.is_frosted { 8 } else { 16 }),
        with_opacity(egui::Color32::from_rgba_unmultiplied(0, 0, 0, 90), opacity),
    );
    ui.painter()
        .rect_filled(panel_rect, radius, with_opacity(style.panel_bg, opacity));
    ui.painter().rect_stroke(
        panel_rect,
        radius,
        Stroke::new(1.0, with_opacity(style.border, opacity)),
        StrokeKind::Inside,
    );

    let inner = panel_rect.shrink2(Vec2::new(20.0, 18.0));
    let footer_rect = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 34.0), inner.max);
    let body_rect = Rect::from_min_max(inner.min, pos2(inner.right(), footer_rect.top() - 6.0));
    let mut close_panel = false;
    let mut pending_toasts: Vec<String> = Vec::new();
    let mut execute_requests: Vec<(String, Option<String>)> = Vec::new();
    let mut search_apply: Option<(String, bool)> = None;

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(body_rect)
            .layout(Layout::top_down(Align::Min)),
        |body| {
            // Header
            body.horizontal(|row| {
                row.label(
                    egui::RichText::new(&manifest.name)
                        .font(FontId::proportional(19.0))
                        .strong()
                        .color(style.text_primary),
                );
                row.with_layout(Layout::right_to_left(Align::Center), |r| {
                    if r.add(
                        egui::Button::new(egui::RichText::new("✕").color(style.text_secondary))
                            .frame(false),
                    )
                    .clicked()
                    {
                        close_panel = true;
                    }
                });
            });
            body.label(
                egui::RichText::new(format!(
                    "{} · {}{}",
                    plugin.version(),
                    manifest.author.clone().unwrap_or_default(),
                    if manifest.supports_hotkey {
                        " · ⌨"
                    } else {
                        ""
                    }
                ))
                .font(FontId::proportional(11.0))
                .color(style.text_hint),
            );
            body.add_space(8.0);
            let desc = manifest.description.clone().unwrap_or_default();
            if !desc.is_empty() {
                body.label(
                    egui::RichText::new(desc)
                        .font(FontId::proportional(12.5))
                        .color(style.text_secondary),
                );
                body.add_space(8.0);
            }

            egui::ScrollArea::vertical()
                .id_salt("plugin_panel_scroll")
                .auto_shrink([false, false])
                .max_height((body_rect.height() - 90.0).max(80.0))
                .show(body, |scroll| {
                    // Search input row
                    if let Some(prefix) = manifest.search_prefix.as_deref() {
                        scroll.label(
                            egui::RichText::new(format!("{} · {}", t("搜索"), prefix))
                                .font(FontId::proportional(12.0))
                                .color(style.text_secondary),
                        );
                        let mut query = panel_snapshot.search_query.clone();
                        let resp = scroll.add(
                            egui::TextEdit::singleline(&mut query)
                                .id(egui::Id::unique("plugin_panel_search_input"))
                                .desired_width(f32::INFINITY)
                                .text_color(style.text_primary),
                        );
                        resp.ctx
                            .accesskit_node_builder(resp.id, |node| node.set_label(t("搜索")));
                        if resp.changed()
                            && let Some(plugins) = state.plugins.as_mut()
                            && let Some(panel) = plugins.panel.as_mut()
                        {
                            panel.search_query = query.clone();
                        }
                        scroll.add_space(4.0);
                        if scroll
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(format!("{} · {}", t("搜索"), prefix))
                                        .color(style.text_primary),
                                )
                                .fill(style.sub_panel_bg),
                            )
                            .clicked()
                        {
                            let mut text = query.trim().to_string();
                            if !text.starts_with(prefix) {
                                text = format!("{} {}", prefix, text);
                            }
                            search_apply = Some((text, true));
                        }
                        scroll.add_space(10.0);
                    }

                    // Commands
                    let commands: Vec<_> =
                        manifest.commands.iter().filter(|c| !c.context).collect();
                    if !commands.is_empty() {
                        scroll.label(
                            egui::RichText::new(t("快捷操作"))
                                .font(FontId::proportional(12.0))
                                .color(style.text_secondary),
                        );
                        for command in commands {
                            let btn = scroll.add(
                                egui::Button::new(
                                    egui::RichText::new(&command.title)
                                        .font(FontId::proportional(12.5))
                                        .color(style.text_primary),
                                )
                                .fill(style.sub_panel_bg)
                                .min_size(Vec2::new(scroll.available_width(), 32.0)),
                            );
                            if btn.clicked() {
                                execute_requests.push((command.id.clone(), None));
                            }
                            scroll.add_space(4.0);
                        }
                        scroll.add_space(8.0);
                    }

                    // Settings: each item has an independent Save button
                    if !manifest.settings.is_empty() {
                        scroll.label(
                            egui::RichText::new(t("插件设置"))
                                .font(FontId::proportional(12.0))
                                .color(style.text_secondary),
                        );
                        scroll.add_space(2.0);
                        for setting in &manifest.settings {
                            scroll.label(
                                egui::RichText::new(&setting.title)
                                    .font(FontId::proportional(12.0))
                                    .color(style.text_primary),
                            );
                            let mut value = panel_snapshot
                                .settings_buf
                                .get(&setting.key)
                                .cloned()
                                .unwrap_or_else(|| {
                                    plugin
                                        .state
                                        .settings
                                        .get(&setting.key)
                                        .cloned()
                                        .unwrap_or_else(|| {
                                            setting.default.clone().unwrap_or_default()
                                        })
                                });
                            scroll.horizontal(|row| {
                                let resp = row.add(
                                    egui::TextEdit::singleline(&mut value)
                                        .id(egui::Id::unique((
                                            "plugin_panel_setting",
                                            &plugin_id,
                                            &setting.key,
                                        )))
                                        .desired_width(row.available_width() - 64.0)
                                        .text_color(style.text_primary),
                                );
                                resp.ctx.accesskit_node_builder(resp.id, |node| {
                                    node.set_label(setting.title.clone());
                                });
                                if resp.changed()
                                    && let Some(plugins) = state.plugins.as_mut()
                                    && let Some(panel) = plugins.panel.as_mut()
                                {
                                    panel
                                        .settings_buf
                                        .insert(setting.key.clone(), value.clone());
                                }
                                row.add_space(6.0);
                                let save = row.add(
                                    egui::Button::new(
                                        egui::RichText::new(t("保存")).color(style.text_primary),
                                    )
                                    .fill(style.sub_panel_bg),
                                );
                                if save.clicked() {
                                    let host = state.plugins.as_ref().map(|p| p.host.clone());
                                    if let Some(host) = host {
                                        match host.set_setting(
                                            &plugin_id,
                                            &setting.key,
                                            value.trim(),
                                        ) {
                                            Ok(()) => pending_toasts.push(t("已保存").to_string()),
                                            Err(err) => pending_toasts.push(format!(
                                                "{}: {}",
                                                t("插件操作失败"),
                                                err
                                            )),
                                        }
                                    }
                                }
                            });
                            scroll.add_space(8.0);
                        }
                    }
                });
        },
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(footer_rect)
            .layout(Layout::right_to_left(Align::Center)),
        |foot| {
            if foot
                .add(
                    egui::Button::new(egui::RichText::new(t("关闭")).color(style.text_primary))
                        .fill(style.sub_panel_bg),
                )
                .clicked()
            {
                close_panel = true;
            }
        },
    );

    if backdrop.clicked()
        && ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| !panel_rect.contains(p))
    {
        close_panel = true;
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        close_panel = true;
    }

    if let Some((query, focus)) = search_apply {
        close_panel = true;
        state.search.query = query;
        state.search.request_box_focus = focus;
        state
            .search
            .refresh_results(&state.config, &state.config.animation_mode, true, now);
        state.nav.focused = Some(crate::ui::nav::FocusTarget::SearchBox);
    }
    let ctx = ui.ctx().clone();
    for (command, value) in execute_requests {
        state.execute_plugin_command(&ctx, &plugin_id, &command, value, None);
    }
    for msg in pending_toasts {
        state.show_toast(msg, true);
    }
    if close_panel && let Some(plugins) = state.plugins.as_mut() {
        plugins.panel = None;
    }
}
