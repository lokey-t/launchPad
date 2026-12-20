use egui::{
    Align, Align2, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use lp_core::config::{LauncherConfig, format_hotkey};
use lp_core::i18n::t;

use crate::ui::settings::logic::{
    HoverSliderField, clear_category_hotkey, resolve_autostart_pair,
    set_allow_category_hotkey_close, set_hide_after_launch, set_hide_on_focus_lost,
    set_language_option, set_minimize_to_tray, set_single_click_launch, set_window_position,
};
use crate::ui::settings::widgets::{
    action_button, group_title, hover_slider_row, option_card_row, toggle_row,
};
use crate::ui::settings::{SettingsHostAction, SettingsWindowState};
use crate::ui::style::ResolvedStyle;

pub(super) fn render_general_page(
    ui: &mut egui::Ui,
    state: &mut SettingsWindowState,
    config: &mut LauncherConfig,
    style: &ResolvedStyle,
    action: &mut SettingsHostAction,
) {
    group_title(ui, t("键盘、遥控器与手柄"), style);
    egui::Frame::NONE
        .fill(style.sub_panel_bg)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |card| {
            card.label(
                egui::RichText::new(t("方向键移动 · 回车确认 · Esc 返回"))
                    .font(FontId::proportional(12.0))
                    .color(style.text_primary),
            );
            card.add_space(4.0);
            card.label(
                egui::RichText::new(t(
                    "Page Up/Down 切换分类，F3 搜索，F10 设置，菜单键或 Shift+F10 打开操作菜单。",
                ))
                .font(FontId::proportional(11.0))
                .color(style.text_secondary),
            );
            card.add_space(4.0);
            card.label(
                egui::RichText::new(t(
                    "手柄：十字键或左摇杆移动，A 确认，B 返回，LB/RB 切换分类，X 菜单，Y 搜索，Start 设置。支持 XInput 手柄及键盘模式遥控器，仅在软件前台响应。",
                ))
                .font(FontId::proportional(11.0))
                .color(style.text_secondary),
            );
        });

    ui.add_space(14.0);
    group_title(ui, t("语言"), style);
    if let Some(next_lang) = option_card_row(
        ui,
        "settings_lang",
        &[("zh-CN", "简体中文"), ("en-US", "English")],
        &config.language,
        style,
    ) && set_language_option(config, &next_lang)
    {
        *action = SettingsHostAction::LanguageChanged;
    }

    ui.add_space(14.0);
    group_title(ui, t("启动"), style);
    let startup_enabled = !state.startup_busy;
    let prev_auto = config.auto_start;
    let prev_admin = config.auto_start_as_administrator;
    let mut autostart = prev_auto;
    let mut admin = prev_admin;
    let toggled_auto = toggle_row(
        ui,
        "toggle_autostart",
        t("开机自启"),
        &mut autostart,
        startup_enabled,
        style,
    );
    ui.add_space(4.0);
    let toggled_admin = toggle_row(
        ui,
        "toggle_admin_autostart",
        t("以管理员权限自启"),
        &mut admin,
        startup_enabled,
        style,
    );
    if toggled_auto || toggled_admin {
        let (resolved_auto, resolved_admin) =
            resolve_autostart_pair(toggled_admin, autostart, admin);
        config.auto_start = resolved_auto;
        config.auto_start_as_administrator = resolved_admin;
        state.startup_busy = true;
        *action = SettingsHostAction::ConfigureStartup {
            prev_auto,
            prev_admin,
            enabled: resolved_auto,
            administrator: resolved_admin,
        };
    }

    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(t(
            "开启时需要 Windows 管理员授权；登录后零延迟启动，无需每次确认。仅支持当前 Windows 管理员账户。",
        ))
        .font(FontId::proportional(11.0))
        .color(style.text_secondary),
    );
    ui.add_space(8.0);
    let mut min_tray = config.minimize_to_tray;
    if toggle_row(
        ui,
        "toggle_minimize_tray",
        t("开机自启时最小化"),
        &mut min_tray,
        true,
        style,
    ) && set_minimize_to_tray(config, min_tray)
    {
        *action = SettingsHostAction::SaveConfig;
    }

    ui.add_space(14.0);
    group_title(ui, t("行为"), style);
    if toggle_row(
        ui,
        "toggle_floating_button",
        t("显示桌面悬浮按钮"),
        &mut config.show_floating_button,
        true,
        style,
    ) {
        *action = SettingsHostAction::SaveConfig;
    }
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(t(
            "单击任务栏、托盘或悬浮按钮可打开或收起启动台。拖动悬浮按钮可调整位置。",
        ))
        .font(FontId::proportional(11.0))
        .color(style.text_secondary),
    );
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(t(
            "添加 .lnk 时保存独立副本，删除原快捷方式不影响使用；添加 .url 时保存实际链接和图标。",
        ))
        .font(FontId::proportional(12.0))
        .color(style.text_secondary),
    );
    ui.add_space(8.0);
    let mut single_click = config.launch_mode == "Single";
    if toggle_row(
        ui,
        "toggle_single_click",
        t("单击启动应用（关闭则为双击启动）"),
        &mut single_click,
        true,
        style,
    ) && set_single_click_launch(config, single_click)
    {
        *action = SettingsHostAction::SaveConfig;
    }

    ui.add_space(8.0);
    ui.horizontal(|row| {
        row.label(
            egui::RichText::new(t("弹窗位置"))
                .font(FontId::proportional(13.0))
                .color(style.text_primary),
        );
        row.add_space(16.0);
        if let Some(pos) = option_card_row(
            row,
            "settings_pos",
            &[
                ("Center", t("屏幕居中")),
                ("Cursor", t("跟随鼠标")),
                ("Last", t("上次位置")),
            ],
            &config.position,
            style,
        ) && set_window_position(config, &pos)
        {
            *action = SettingsHostAction::ApplyPosition;
        }
    });

    ui.add_space(14.0);
    group_title(ui, t("关闭方式"), style);
    let mut hide_launch = config.hide_after_launch;
    if toggle_row(
        ui,
        "toggle_hide_after_launch",
        t("启动应用后自动关闭启动器"),
        &mut hide_launch,
        true,
        style,
    ) && set_hide_after_launch(config, hide_launch)
    {
        *action = SettingsHostAction::SaveConfig;
    }
    ui.add_space(4.0);
    let mut hide_focus = config.hide_on_focus_lost;
    if toggle_row(
        ui,
        "toggle_hide_on_focus_lost",
        t("焦点离开启动器时自动关闭"),
        &mut hide_focus,
        true,
        style,
    ) && set_hide_on_focus_lost(config, hide_focus)
    {
        *action = SettingsHostAction::SaveConfig;
    }

    ui.add_space(4.0);
    let hk_text = format_hotkey(config.hotkey_modifiers, config.hotkey_key);
    let hint = t("按 {0} 随时呼出或隐藏启动台。").replace("{0}", &hk_text);
    ui.label(
        egui::RichText::new(hint)
            .font(FontId::proportional(11.0))
            .color(style.text_hint),
    );

    ui.add_space(12.0);
    let div_y = ui.cursor().top();
    let div_rect = Rect::from_min_size(
        Pos2::new(ui.min_rect().left(), div_y),
        Vec2::new(ui.available_width(), 1.0),
    );
    ui.painter()
        .rect_filled(div_rect, CornerRadius::ZERO, style.divider);
    ui.add_space(12.0);

    group_title(ui, t("拖拽悬停"), style);
    ui.label(
        egui::RichText::new(t("文件夹自动展开"))
            .font(FontId::proportional(13.0))
            .color(style.text_primary),
    );
    ui.add_space(4.0);
    let (ch1, rel1) = hover_slider_row(
        ui,
        "folder_hover_slider",
        HoverSliderField::Folder,
        &mut config.folder_hover_seconds,
        &mut state.hover_drag,
        style,
    );
    if ch1 || rel1 {
        *action = SettingsHostAction::SaveConfig;
    }

    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(t("分类自动切换"))
            .font(FontId::proportional(13.0))
            .color(style.text_primary),
    );
    ui.add_space(4.0);
    let (ch2, rel2) = hover_slider_row(
        ui,
        "category_hover_slider",
        HoverSliderField::Category,
        &mut config.category_hover_seconds,
        &mut state.hover_drag,
        style,
    );
    if ch2 || rel2 {
        *action = SettingsHostAction::SaveConfig;
    }
}

pub(super) fn render_hotkey_page(
    ui: &mut egui::Ui,
    state: &mut SettingsWindowState,
    config: &mut LauncherConfig,
    style: &ResolvedStyle,
    action: &mut SettingsHostAction,
) {
    group_title(ui, t("呼出快捷键"), style);
    let hk_display = format_hotkey(config.hotkey_modifiers, config.hotkey_key);
    ui.horizontal(|row| {
        row.label(
            egui::RichText::new(t("全局快捷键"))
                .font(FontId::proportional(13.0))
                .color(style.text_primary),
        );
        row.add_space(12.0);
        let (box_rect, _) = row.allocate_exact_size(Vec2::new(200.0, 34.0), Sense::hover());
        row.painter()
            .rect_filled(box_rect, CornerRadius::same(10), style.search_bg);
        row.painter().rect_stroke(
            box_rect,
            CornerRadius::same(10),
            Stroke::new(1.0, style.border),
            StrokeKind::Inside,
        );
        row.painter().text(
            box_rect.center(),
            Align2::CENTER_CENTER,
            &hk_display,
            FontId::proportional(13.0),
            style.text_primary,
        );
        row.add_space(10.0);
        if action_button(
            row,
            "modify_global_hotkey_btn",
            t("修改"),
            Vec2::new(68.0, 34.0),
            true,
            false,
            style,
        )
        .clicked()
        {
            state.open_global_hotkey_capture(config);
            *action = SettingsHostAction::SuspendHotkeys;
        }
    });

    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(&state.hotkey_status)
            .font(FontId::proportional(11.0))
            .color(style.text_hint),
    );

    ui.add_space(18.0);
    group_title(ui, t("分类快捷键"), style);

    let list_w = ui.available_width();
    egui::Frame::NONE
        .fill(style.sub_panel_bg)
        .stroke(Stroke::new(1.0, style.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |frame| {
            frame.set_min_width(list_w - 14.0);
            let avail_w = frame.available_width();
            egui::ScrollArea::vertical()
                .id_salt("hotkey_cat_scroll")
                .max_height(144.0)
                .show(frame, |list| {
                    list.set_min_width(avail_w);
                    for cat in &config.categories {
                        let selected =
                            state.selected_hotkey_cat_id.as_deref() == Some(cat.id.as_str());
                        let (row_rect, resp) = list.allocate_exact_size(
                            Vec2::new(list.available_width(), 32.0),
                            Sense::click(),
                        );
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::ListItem,
                                true,
                                selected,
                                &cat.name,
                            )
                        });
                        if selected {
                            list.painter().rect_filled(
                                row_rect,
                                CornerRadius::same(7),
                                style.accent_light,
                            );
                        } else if resp.hovered() {
                            list.painter().rect_filled(
                                row_rect,
                                CornerRadius::same(7),
                                style.hover,
                            );
                        }
                        if resp.hovered() {
                            list.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let hk_label = if cat.hotkey_modifiers != 0 && cat.hotkey_key != 0 {
                            format_hotkey(cat.hotkey_modifiers, cat.hotkey_key)
                        } else {
                            t("未设置快捷键").to_string()
                        };
                        list.painter().text(
                            Pos2::new(row_rect.left() + 10.0, row_rect.center().y),
                            Align2::LEFT_CENTER,
                            &cat.name,
                            FontId::proportional(13.0),
                            if selected {
                                style.accent_deep
                            } else {
                                style.text_primary
                            },
                        );
                        list.painter().text(
                            Pos2::new(row_rect.right() - 10.0, row_rect.center().y),
                            Align2::RIGHT_CENTER,
                            hk_label,
                            FontId::proportional(12.0),
                            style.text_secondary,
                        );
                        if resp.clicked() {
                            state.selected_hotkey_cat_id = Some(cat.id.clone());
                        }
                    }
                });
        });

    let selected_cat = state
        .selected_hotkey_cat_id
        .as_deref()
        .and_then(|id| config.categories.iter().find(|c| c.id == id))
        .cloned();
    let has_cat = selected_cat.is_some();
    let has_hk = selected_cat
        .as_ref()
        .is_some_and(|c| c.hotkey_modifiers != 0 && c.hotkey_key != 0);

    ui.add_space(10.0);
    ui.horizontal(|btns| {
        let mod_label = if has_hk {
            t("修改快捷键")
        } else {
            t("添加快捷键")
        };
        if action_button(
            btns,
            "cat_hotkey_modify_btn",
            mod_label,
            Vec2::new(108.0, 34.0),
            has_cat,
            false,
            style,
        )
        .clicked()
            && let Some(cat) = selected_cat.as_ref()
        {
            state.open_category_hotkey_capture(cat);
            *action = SettingsHostAction::SuspendHotkeys;
        }
        btns.add_space(8.0);
        if action_button(
            btns,
            "cat_hotkey_clear_btn",
            t("删除快捷键"),
            Vec2::new(108.0, 34.0),
            has_hk,
            false,
            style,
        )
        .clicked()
            && let Some(cat_id) = state.selected_hotkey_cat_id.clone()
            && clear_category_hotkey(config, &cat_id)
        {
            *action = SettingsHostAction::ReRegisterHotkeys;
        }
    });

    ui.add_space(12.0);
    egui::Frame::NONE
        .fill(style.sub_panel_bg)
        .stroke(Stroke::new(1.0, style.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |card| {
            let mut allow_close = config.allow_category_hotkey_to_close;
            if toggle_row(
                card,
                "toggle_allow_cat_hotkey_close",
                t("允许分类快捷键关闭窗口"),
                &mut allow_close,
                true,
                style,
            ) && set_allow_category_hotkey_close(config, allow_close)
            {
                *action = SettingsHostAction::SaveConfig;
            }
            card.add_space(3.0);
            card.label(
                egui::RichText::new(t(
                    "开启后，若启动台已打开且当前就是该分类，按下快捷键可关闭窗口。",
                ))
                .font(FontId::proportional(11.0))
                .color(style.text_hint),
            );
        });

    ui.add_space(18.0);
    group_title(ui, t("插件快捷键"), style);
    render_plugin_hotkeys(ui, state, style, action);
}

fn render_plugin_hotkeys(
    ui: &mut egui::Ui,
    state: &mut SettingsWindowState,
    style: &ResolvedStyle,
    action: &mut SettingsHostAction,
) {
    let Some(host) = state.plugin_host.clone() else {
        ui.label(
            egui::RichText::new(t("暂无支持快捷键的插件。"))
                .font(FontId::proportional(12.0))
                .color(style.text_secondary),
        );
        return;
    };
    let plugins: Vec<_> = host
        .list()
        .into_iter()
        .filter(|p| p.v2().is_some_and(|m| m.supports_hotkey))
        .collect();
    if plugins.is_empty() {
        ui.label(
            egui::RichText::new(t("暂无支持快捷键的插件。"))
                .font(FontId::proportional(12.0))
                .color(style.text_secondary),
        );
        return;
    }
    for plugin in plugins {
        let id = plugin.id().to_string();
        let name = plugin.name().to_string();
        let mods = plugin.state.hotkey_modifiers;
        let key = plugin.state.hotkey_key;
        let enabled = plugin.state.enabled;
        egui::Frame::NONE
            .fill(style.sub_panel_bg)
            .stroke(Stroke::new(1.0, style.border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |card| {
                card.horizontal(|row| {
                    row.vertical(|col| {
                        col.label(
                            egui::RichText::new(&name)
                                .font(FontId::proportional(13.0))
                                .color(style.text_primary),
                        );
                        let hk = if mods != 0 && key != 0 {
                            format_hotkey(mods, key)
                        } else {
                            t("未设置快捷键").to_string()
                        };
                        col.label(
                            egui::RichText::new(hk)
                                .font(FontId::proportional(11.5))
                                .color(style.text_secondary),
                        );
                    });
                    row.with_layout(Layout::right_to_left(Align::Center), |actions| {
                        if action_button(
                            actions,
                            &format!("plugin_hk_clear_{id}"),
                            t("删除快捷键"),
                            Vec2::new(96.0, 30.0),
                            key != 0,
                            false,
                            style,
                        )
                        .clicked()
                        {
                            match host.set_hotkey(&id, 0, 0) {
                                Ok(()) => {
                                    state.plugin_generation = host.generation();
                                    *action = SettingsHostAction::ReRegisterHotkeys;
                                }
                                Err(err) => {
                                    state.notice =
                                        Some((t("插件操作失败").to_string(), err.to_string()));
                                }
                            }
                        }
                        actions.add_space(6.0);
                        let label = if key == 0 {
                            t("添加快捷键")
                        } else {
                            t("修改快捷键")
                        };
                        if action_button(
                            actions,
                            &format!("plugin_hk_modify_{id}"),
                            label,
                            Vec2::new(102.0, 30.0),
                            true,
                            false,
                            style,
                        )
                        .clicked()
                        {
                            state.open_plugin_hotkey_capture(&id, &name, mods, key);
                            *action = SettingsHostAction::SuspendHotkeys;
                        }
                    });
                });
                if !enabled {
                    card.label(
                        egui::RichText::new(t("启用插件后快捷键生效。"))
                            .font(FontId::proportional(11.0))
                            .color(style.text_hint),
                    );
                }
            });
        ui.add_space(8.0);
    }
}
