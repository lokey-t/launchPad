use std::time::{Duration, Instant};

use egui::{
    Align, Align2, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use lp_core::i18n::t;
use lp_plugins::{InstalledPlugin, PluginHost};

use crate::plugins::{
    MIGRATION_GUIDE, default_icon_graphic, load_plugin_graphic, svg_texture_cached,
};
use crate::ui::dialogs::ModalDialog;
use crate::ui::settings::widgets::{action_button, group_title};
use crate::ui::settings::{SettingsConfirmKind, SettingsWindowState};
use crate::ui::style::{ResolvedStyle, with_opacity};

#[derive(Debug, Clone)]
pub struct PluginImportConfirm {
    pub path: std::path::PathBuf,
    pub inspected: lp_plugins::InspectedPackage,
    pub replaces: bool,
}

fn permission_label(permission: &str) -> String {
    t(match permission {
        "clipboard.write" => "写入剪贴板",
        "files.open" => "打开本地文件或文件夹",
        "context.read" => "读取选中条目的路径",
        "category.files.read" => "只读访问绑定分类中的文件",
        _ => permission,
    })
    .to_string()
}

fn trust_notice(runtime: &str) -> String {
    t(match runtime {
        "webPage" => "此插件提供本地分类页面，文件访问范围由下方权限决定，不开放网络。",
        "appearance" => "此外观插件仅声明图标样式，不运行后台程序。",
        _ => "插件是独立程序，可使用当前用户权限访问电脑；这不是安全沙箱。仅启用你信任的插件。",
    })
    .to_string()
}

fn permissions_summary(runtime: &str, permissions: &[String]) -> String {
    let mut message = trust_notice(runtime);
    if !permissions.is_empty() {
        message.push_str("\n\n");
        message.push_str(t("宿主接口权限"));
        message.push_str(": ");
        let labels: Vec<String> = permissions.iter().map(|p| permission_label(p)).collect();
        message.push_str(&labels.join(", "));
    }
    message
}

pub(super) fn render_plugins_page(
    ui: &mut egui::Ui,
    state: &mut SettingsWindowState,
    style: &ResolvedStyle,
) {
    if let Some((key, _)) = &state.plugin_saved_flash
        && key == "__tick__"
    {
        state.plugin_saved_flash = None;
    }
    let Some(host) = state.plugin_host.clone() else {
        group_title(ui, t("插件"), style);
        ui.label(
            egui::RichText::new(t("插件功能将在 M6 提供。"))
                .font(FontId::proportional(12.0))
                .color(style.text_secondary),
        );
        return;
    };

    if let Some(rx) = &state.plugin_install_rx {
        match rx.try_recv() {
            Ok(result) => {
                state.plugin_install_rx = None;
                state.plugin_busy = false;
                state.plugin_generation = host.generation();
                match result {
                    Ok((inspected, replaced)) => {
                        if !replaced
                            && !inspected.is_legacy()
                            && let Err(err) = host.set_enabled(&inspected.id, true)
                        {
                            state.notice = Some((t("插件操作失败").to_string(), err.to_string()));
                        } else {
                            state.notice = Some((
                                t("插件").to_string(),
                                if replaced {
                                    t("插件已更新。").to_string()
                                } else {
                                    t("已导入并启用插件。").to_string()
                                },
                            ));
                        }
                        state.plugin_generation = host.generation();
                    }
                    Err(err) => {
                        state.notice = Some((t("插件操作失败").to_string(), err.to_string()));
                    }
                }
            }
            Err(crossbeam_channel::TryRecvError::Empty) => {}
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                state.plugin_install_rx = None;
                state.plugin_busy = false;
            }
        }
    }

    group_title(ui, t("插件"), style);
    ui.label(
        egui::RichText::new(t(
            "插件按需运行。安装后需手动启用，请仅使用可信来源的插件。",
        ))
        .font(FontId::proportional(12.0))
        .color(style.text_secondary),
    );
    ui.add_space(8.0);
    let install_label = if state.plugin_busy {
        t("正在导入…")
    } else {
        t("安装插件…")
    };
    if action_button(
        ui,
        "install_plugin_btn",
        install_label,
        Vec2::new(128.0, 34.0),
        !state.plugin_busy,
        false,
        style,
    )
    .clicked()
        && let Some(host) = state.plugin_host.clone()
    {
        let _ = &host;
        match lp_platform::dialogs::pick_plugin_file(None) {
            Ok(Some(path)) => state.request_plugin_import(path),
            Ok(None) => {}
            Err(err) => {
                state.notice = Some((t("插件操作失败").to_string(), err.to_string()));
            }
        }
    }
    ui.add_space(12.0);

    let plugins = host.list();
    if plugins.is_empty() {
        egui::Frame::NONE
            .fill(style.sub_panel_bg)
            .stroke(Stroke::new(1.0, style.border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |card| {
                card.label(
                    egui::RichText::new(t("尚未安装插件。导入 .qdtplugin 文件开始使用。"))
                        .font(FontId::proportional(12.0))
                        .color(style.text_secondary),
                );
            });
        return;
    }

    for plugin in &plugins {
        render_plugin_card(ui, state, &host, plugin, style);
        ui.add_space(10.0);
    }
}

fn render_plugin_card(
    ui: &mut egui::Ui,
    state: &mut SettingsWindowState,
    host: &std::sync::Arc<PluginHost>,
    plugin: &InstalledPlugin,
    style: &ResolvedStyle,
) {
    let id = plugin.id().to_string();
    let name = plugin.name().to_string();
    let version = plugin.version().to_string();
    let state_enabled = plugin.state.enabled;
    let legacy = plugin.is_legacy();
    let manifest = plugin.v2().cloned();
    let state_errors = plugin.state.errors.clone();
    let last_error = plugin.state.last_error.clone();
    let description = manifest
        .as_ref()
        .and_then(|m| m.description.clone())
        .unwrap_or_default();
    let author = manifest
        .as_ref()
        .and_then(|m| m.author.clone())
        .unwrap_or_default();
    let search_prefix = manifest.as_ref().and_then(|m| m.search_prefix.clone());

    egui::Frame::NONE
        .fill(style.sub_panel_bg)
        .stroke(Stroke::new(1.0, style.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |card| {
            let card_ctx = card.ctx().clone();
            card.horizontal(|row| {
                let graphic =
                    load_plugin_graphic(host.as_ref(), plugin).unwrap_or_else(default_icon_graphic);
                let px = (22.0 * card_ctx.pixels_per_point().max(1.0))
                    .round()
                    .clamp(8.0, 128.0) as u32;
                let tex = svg_texture_cached(
                    &card_ctx,
                    &format!("settings:{}:{}", id, state.plugin_generation),
                    &graphic,
                    px,
                );
                row.add(egui::Image::new((tex.id(), Vec2::splat(22.0))).tint(style.text_primary));
                row.add_space(8.0);
                row.label(
                    egui::RichText::new(format!("{name} · {version}"))
                        .font(FontId::proportional(15.0))
                        .strong()
                        .color(style.text_primary),
                );
                if legacy {
                    row.label(
                        egui::RichText::new(t("需要迁移（API v1）"))
                            .font(FontId::proportional(12.0))
                            .strong()
                            .color(style.accent),
                    );
                }
            });
            card.add_space(5.0);
            if !description.is_empty() || !author.is_empty() {
                card.label(
                    egui::RichText::new(if author.is_empty() {
                        description.clone()
                    } else {
                        format!("{description}\n{author}")
                    })
                    .font(FontId::proportional(12.0))
                    .color(style.text_secondary),
                );
            }
            card.add_space(3.0);
            let mut status = if legacy {
                t("需要迁移（API v1）").to_string()
            } else if state_enabled {
                t("已启用").to_string()
            } else {
                t("已停用").to_string()
            };
            if let Some(prefix) = &search_prefix {
                status.push_str(&format!(" · {}: {prefix}", t("搜索前缀")));
            }
            if legacy {
                status.push_str(&format!(
                    " · API v1 · {}",
                    plugin
                        .legacy_info()
                        .map(|l| l.runtime.clone())
                        .unwrap_or_default()
                ));
            }
            card.label(
                egui::RichText::new(status)
                    .font(FontId::proportional(11.5))
                    .color(style.text_hint),
            );
            if let Some(err) = &last_error {
                card.label(
                    egui::RichText::new(format!("{}: {err}", t("最近错误")))
                        .font(FontId::proportional(11.5))
                        .color(style.accent),
                );
            }
            card.add_space(8.0);
            card.horizontal_wrapped(|actions| {
                if legacy {
                    let _ = action_button(
                        actions,
                        &format!("plugin_enable_disabled_{id}"),
                        t("启用"),
                        Vec2::new(74.0, 32.0),
                        false,
                        false,
                        style,
                    );
                    if action_button(
                        actions,
                        &format!("plugin_migration_help_{id}"),
                        t("查看迁移说明"),
                        Vec2::new(120.0, 32.0),
                        true,
                        false,
                        style,
                    )
                    .clicked()
                        && lp_platform::launch::launch(MIGRATION_GUIDE, None, None).is_err()
                    {
                        state.notice =
                            Some((t("查看迁移说明").to_string(), MIGRATION_GUIDE.to_string()));
                    }
                } else {
                    let label = if state_enabled {
                        t("停用")
                    } else {
                        t("启用")
                    };
                    if action_button(
                        actions,
                        &format!("plugin_toggle_{id}"),
                        label,
                        Vec2::new(74.0, 32.0),
                        true,
                        false,
                        style,
                    )
                    .clicked()
                    {
                        if state_enabled {
                            match host.set_enabled(&id, false) {
                                Ok(()) => {
                                    state.plugin_generation = host.generation();
                                    state.plugin_saved_flash =
                                        Some((format!("off:{id}"), Instant::now()));
                                    state.plugin_setting_bufs.clear();
                                }
                                Err(err) => {
                                    state.notice =
                                        Some((t("插件操作失败").to_string(), err.to_string()));
                                }
                            }
                        } else {
                            let message = manifest
                                .as_ref()
                                .map(|m| {
                                    format!(
                                        "{}\n\n{}",
                                        m.name,
                                        permissions_summary(&m.runtime, &m.permissions)
                                    )
                                })
                                .unwrap_or_else(|| name.clone());
                            state.modal = Some(ModalDialog::enable_plugin(
                                id.clone(),
                                t("启用插件"),
                                message,
                            ));
                            state.pending_confirm =
                                Some(SettingsConfirmKind::EnablePlugin(id.clone()));
                        }
                    }
                    if !state_errors.is_empty()
                        && action_button(
                            actions,
                            &format!("plugin_errors_{id}"),
                            t("错误日志"),
                            Vec2::new(88.0, 32.0),
                            true,
                            false,
                            style,
                        )
                        .clicked()
                    {
                        state.notice = Some((t("错误日志").to_string(), state_errors.join("\n")));
                    }
                    if action_button(
                        actions,
                        &format!("plugin_uninstall_{id}"),
                        t("卸载"),
                        Vec2::new(74.0, 32.0),
                        true,
                        false,
                        style,
                    )
                    .clicked()
                    {
                        state.modal = Some(ModalDialog::uninstall_plugin(id.clone(), &name));
                        state.pending_confirm =
                            Some(SettingsConfirmKind::UninstallPlugin(id.clone()));
                    }
                }
            });

            if let Some(manifest) = &manifest {
                let plugin_state_settings = &plugin.state.settings;
                for setting in &manifest.settings {
                    card.add_space(6.0);
                    card.label(
                        egui::RichText::new(&setting.title)
                            .font(FontId::proportional(12.0))
                            .color(style.text_primary),
                    );
                    let buf_key = (id.clone(), setting.key.clone());
                    let mut value = state
                        .plugin_setting_bufs
                        .get(&buf_key)
                        .cloned()
                        .unwrap_or_else(|| {
                            plugin_state_settings
                                .get(&setting.key)
                                .cloned()
                                .unwrap_or_else(|| setting.default.clone().unwrap_or_default())
                        });
                    card.horizontal(|row| {
                        let resp = row.add(
                            egui::TextEdit::singleline(&mut value)
                                .id(egui::Id::unique((
                                    "plugin_cfg_input",
                                    id.as_str(),
                                    setting.key.as_str(),
                                )))
                                .desired_width((row.available_width() - 72.0).max(80.0))
                                .text_color(style.text_primary),
                        );
                        resp.ctx.accesskit_node_builder(resp.id, |node| {
                            node.set_label(setting.title.clone())
                        });
                        if resp.changed() {
                            state
                                .plugin_setting_bufs
                                .insert(buf_key.clone(), value.clone());
                        }
                        row.add_space(6.0);
                        if action_button(
                            row,
                            &format!("plugin_cfg_save_{id}_{}", setting.key),
                            t("保存"),
                            Vec2::new(64.0, 30.0),
                            true,
                            false,
                            style,
                        )
                        .clicked()
                        {
                            match host.set_setting(&id, &setting.key, value.trim()) {
                                Ok(()) => {
                                    state.plugin_generation = host.generation();
                                    state
                                        .plugin_setting_bufs
                                        .insert(buf_key.clone(), value.trim().to_string());
                                    state.plugin_saved_flash =
                                        Some((format!("{id}:{}", setting.key), Instant::now()));
                                }
                                Err(err) => {
                                    state.notice =
                                        Some((t("插件操作失败").to_string(), err.to_string()));
                                }
                            }
                        }
                        if let Some((flash_key, at)) = &state.plugin_saved_flash
                            && flash_key == &format!("{id}:{}", setting.key)
                            && at.elapsed() < Duration::from_secs(2)
                        {
                            row.label(
                                egui::RichText::new(t("已保存"))
                                    .font(FontId::proportional(11.0))
                                    .color(style.text_hint),
                            );
                            row.ctx().request_repaint_after(Duration::from_millis(500));
                        }
                    });
                }
            }
        });
}

pub(super) fn render_plugin_import_confirm(
    ui: &mut egui::Ui,
    card_rect: Rect,
    state: &mut SettingsWindowState,
    style: &ResolvedStyle,
) {
    let Some(confirm) = state.plugin_confirm.clone() else {
        return;
    };
    let Some(host) = state.plugin_host.clone() else {
        return;
    };
    ui.painter().rect_filled(
        card_rect.shrink(1.0),
        CornerRadius::same(if style.is_frosted { 8 } else { 18 }),
        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 110),
    );
    let width = 440.0_f32.min(card_rect.width() - 40.0);
    let height = 320.0_f32.min(card_rect.height() - 40.0);
    let panel = Rect::from_center_size(card_rect.center(), Vec2::new(width, height));
    ui.painter()
        .rect_filled(panel, CornerRadius::same(16), style.panel_bg);
    ui.painter().rect_stroke(
        panel,
        CornerRadius::same(16),
        Stroke::new(1.0, style.border),
        StrokeKind::Inside,
    );

    let inspected = &confirm.inspected;
    let runtime = inspected.runtime.as_str();
    let notice = permissions_summary(runtime, &inspected.permissions);
    let mut cancel = false;
    let mut accept = false;
    let inner = panel.shrink2(Vec2::new(20.0, 18.0));
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
        |body| {
            body.label(
                egui::RichText::new(if confirm.replaces {
                    t("更新插件")
                } else {
                    t("导入并启用插件")
                })
                .font(FontId::proportional(17.0))
                .strong()
                .color(style.text_primary),
            );
            body.add_space(6.0);
            body.label(
                egui::RichText::new(format!("{} · {}", inspected.name, inspected.version))
                    .font(FontId::proportional(13.0))
                    .color(style.text_primary),
            );
            if let Some(desc) = &inspected.description
                && !desc.is_empty()
            {
                body.add_space(3.0);
                body.label(
                    egui::RichText::new(desc)
                        .font(FontId::proportional(12.0))
                        .color(style.text_secondary),
                );
            }
            body.add_space(6.0);
            if let Some(author) = &inspected.author {
                body.label(
                    egui::RichText::new(format!("{}: {author}", t("开发者")))
                        .font(FontId::proportional(11.5))
                        .color(style.text_hint),
                );
            }
            body.label(
                egui::RichText::new(format!("{}: {}", t("来源"), confirm.path.display()))
                    .font(FontId::proportional(11.0))
                    .color(style.text_hint),
            );
            body.add_space(6.0);
            body.label(
                egui::RichText::new(notice)
                    .font(FontId::proportional(11.5))
                    .color(style.text_secondary),
            );
            body.add_space(8.0);
            body.label(
                egui::RichText::new(if confirm.replaces {
                    t("确认后将覆盖安装，保留原有设置、数据和启用状态。")
                } else {
                    t("确认后将直接导入并启用插件。")
                })
                .font(FontId::proportional(11.0))
                .color(style.text_hint),
            );
            body.add_space(10.0);
            body.with_layout(Layout::right_to_left(Align::Center), |buttons| {
                if action_button(
                    buttons,
                    "plugin_confirm_ok",
                    if confirm.replaces {
                        t("更新")
                    } else {
                        t("导入并启用")
                    },
                    Vec2::new(102.0, 34.0),
                    true,
                    true,
                    style,
                )
                .clicked()
                {
                    accept = true;
                }
                buttons.add_space(8.0);
                if action_button(
                    buttons,
                    "plugin_confirm_cancel",
                    t("取消"),
                    Vec2::new(78.0, 34.0),
                    true,
                    false,
                    style,
                )
                .clicked()
                {
                    cancel = true;
                }
            });
        },
    );

    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        cancel = true;
    }
    if ui.input(|i| i.pointer.primary_clicked())
        && ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| !panel.contains(p))
    {
        cancel = true;
    }

    if cancel {
        state.plugin_confirm = None;
    }
    if accept {
        let path = confirm.path.clone();
        let replaces = confirm.replaces;
        let ctx = ui.ctx().clone();
        let (tx, rx) = crossbeam_channel::unbounded();
        let _ = std::thread::Builder::new()
            .name("lp-plugin-install".to_string())
            .spawn(move || {
                let result = host.install(&path).map(|inspected| (inspected, replaces));
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        state.plugin_install_rx = Some(rx);
        state.plugin_busy = true;
        state.plugin_confirm = None;
    }
}

// Keep helper imports referenced even if layout tweaks remove direct painter use.
#[allow(dead_code)]
fn _line_marker(painter: &egui::Painter, pos: Pos2, style: &ResolvedStyle) {
    painter.line_segment(
        [pos, pos + Vec2::new(20.0, 0.0)],
        Stroke::new(1.0, with_opacity(style.divider, 1.0)),
    );
    let _ = Align2::LEFT_CENTER;
    let _ = Sense::hover();
}
