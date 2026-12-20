use egui::{CornerRadius, FontId, Pos2, Rect, Vec2};
use lp_core::config::LauncherConfig;
use lp_core::i18n::t;

use crate::ui::settings::logic::{
    apply_theme_mode, describe_animation, set_animation_mode, set_icon_size, set_show_theme_button,
};
use crate::ui::settings::widgets::{action_button, group_title, option_card_row, toggle_row};
use crate::ui::settings::{SettingsHostAction, SettingsWindowState};
use crate::ui::style::ResolvedStyle;

pub(super) fn render_appearance_page(
    ui: &mut egui::Ui,
    _state: &mut SettingsWindowState,
    config: &mut LauncherConfig,
    system_dark: bool,
    style: &ResolvedStyle,
    action: &mut SettingsHostAction,
) {
    if action_button(
        ui,
        "open_theme_center_btn",
        t("打开主题中心 · 配色与背景"),
        Vec2::new(220.0, 36.0),
        true,
        false,
        style,
    )
    .clicked()
    {
        *action = SettingsHostAction::OpenThemeCenter;
    }

    ui.add_space(12.0);
    let mut show_theme_btn = config.show_theme_button;
    if toggle_row(
        ui,
        "toggle_show_theme_button",
        t("主页显示主题按钮"),
        &mut show_theme_btn,
        true,
        style,
    ) && set_show_theme_button(config, show_theme_btn)
    {
        *action = SettingsHostAction::RefreshMainWindow;
    }

    ui.add_space(16.0);
    group_title(ui, t("外观"), style);
    ui.horizontal(|row| {
        row.label(
            egui::RichText::new(t("主题模式"))
                .font(FontId::proportional(13.0))
                .color(style.text_primary),
        );
        row.add_space(18.0);
        if let Some(theme) = option_card_row(
            row,
            "settings_theme",
            &[
                ("Light", t("浅色")),
                ("Dark", t("深色")),
                ("System", t("跟随系统")),
            ],
            &config.theme,
            style,
        ) && apply_theme_mode(config, &theme, system_dark)
        {
            *action = SettingsHostAction::ApplyTheme;
        }
    });

    ui.add_space(12.0);
    ui.horizontal(|row| {
        row.label(
            egui::RichText::new(t("图标大小"))
                .font(FontId::proportional(13.0))
                .color(style.text_primary),
        );
        row.add_space(18.0);
        if let Some(size) = option_card_row(
            row,
            "settings_icon_size",
            &[("Small", t("小")), ("Medium", t("中")), ("Large", t("大"))],
            &config.icon_size,
            style,
        ) && set_icon_size(config, &size)
        {
            *action = SettingsHostAction::RefreshMainWindow;
        }
    });

    ui.add_space(14.0);
    let div_y = ui.cursor().top();
    let div_rect = Rect::from_min_size(
        Pos2::new(ui.min_rect().left(), div_y),
        Vec2::new(ui.available_width(), 1.0),
    );
    ui.painter()
        .rect_filled(div_rect, CornerRadius::ZERO, style.divider);
    ui.add_space(14.0);

    group_title(ui, t("动画过渡"), style);
    ui.label(
        egui::RichText::new(t("应用于窗口、分类、文件夹与拖动让位。"))
            .font(FontId::proportional(12.0))
            .color(style.text_secondary),
    );
    ui.add_space(10.0);
    let anim_current = if config.animation_mode == "Optimized" {
        "Smooth"
    } else {
        config.animation_mode.as_str()
    };
    if let Some(mode) = option_card_row(
        ui,
        "settings_animation",
        &[
            ("Off", t("关闭")),
            ("Fast", t("快速")),
            ("Balanced", t("均衡")),
            ("Smooth", t("顺滑")),
        ],
        anim_current,
        style,
    ) && set_animation_mode(config, &mode)
    {
        *action = SettingsHostAction::SaveConfig;
    }

    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(describe_animation(&config.animation_mode))
            .font(FontId::proportional(12.0))
            .color(style.text_secondary),
    );
}
