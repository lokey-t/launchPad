use std::time::Instant;

use egui::{Align, Align2, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use lp_core::{
    config::{AppCategory, LauncherConfig},
    i18n::t,
    motion::duration_ms,
};
use lp_plugins::PluginHost;

use super::{SettingsHostAction, SettingsWindowState, widgets::action_button};
use crate::ui::style::{ResolvedStyle, with_opacity};

pub(super) struct Picker {
    category: String,
    choice: Option<String>,
    opened: Instant,
}

impl Picker {
    pub(super) fn new(category: &AppCategory) -> Self {
        Self {
            category: category.id.clone(),
            choice: category.plugin_page.clone(),
            opened: Instant::now(),
        }
    }
}

struct OptionRow {
    key: Option<String>,
    name: String,
    description: String,
    enabled: bool,
}

fn choices(host: &PluginHost) -> Vec<OptionRow> {
    let mut rows = vec![OptionRow {
        key: None,
        name: t("默认文件列表").into(),
        description: t("显示分类中的应用、文件和文件夹。").into(),
        enabled: true,
    }];
    for installed in host.list() {
        let Some(m) = installed.v2() else {
            continue;
        };
        for page in &m.pages {
            let label = if !installed.state.enabled {
                t("已停用")
            } else if m.permissions.iter().any(|p| p == "category.files.read") {
                t("可读取本分类文件")
            } else {
                t("独立页面")
            };
            rows.push(OptionRow {
                key: Some(format!("plugin:{}:{}", m.id, page.id)),
                name: page.name.clone(),
                description: format!("{} · {label}", m.name),
                enabled: installed.state.enabled,
            });
        }
    }
    rows
}

pub(super) fn render(
    ui: &mut egui::Ui,
    window: Rect,
    state: &mut SettingsWindowState,
    config: &mut LauncherConfig,
    style: &ResolvedStyle,
    action: &mut SettingsHostAction,
) {
    let Some(mut picker) = state.page_picker.take() else {
        return;
    };
    let Some(category) = config
        .categories
        .iter_mut()
        .find(|c| c.id == picker.category)
    else {
        return;
    };
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return;
    }
    let Some(host) = state.plugin_host.as_ref() else {
        return;
    };
    let rows = choices(host);
    let valid = rows
        .iter()
        .any(|row| row.key == picker.choice && row.enabled);
    let height = (210. + rows.len() as f32 * 68.).min(window.height() - 48.);
    let duration = duration_ms(&config.animation_mode, true, 150.);
    let progress = if duration > 0. {
        (picker.opened.elapsed().as_secs_f32() * 1000. / duration).min(1.)
    } else {
        1.
    };
    if progress < 1. {
        ui.ctx().request_repaint();
    }
    let card = Rect::from_center_size(
        window.center() + Vec2::new(0., (1. - progress) * 10.),
        Vec2::new(520f32.min(window.width() - 38.), height),
    );
    ui.painter().rect_filled(
        window,
        18,
        with_opacity(egui::Color32::BLACK, 0.38 * progress),
    );
    ui.painter().rect_filled(card, 20, style.popup_surface);
    ui.painter().rect_stroke(
        card,
        20,
        Stroke::new(1., style.popup_border),
        StrokeKind::Inside,
    );
    let inner = card.shrink(24.);
    let mut save = false;
    let mut cancel = false;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.label(
                egui::RichText::new(t("页面内容"))
                    .size(21.)
                    .strong()
                    .color(style.popup_text),
            );
            ui.label(
                egui::RichText::new(&category.name)
                    .size(13.)
                    .color(style.text_secondary),
            );
            ui.add_space(10.);
            egui::ScrollArea::vertical()
                .id_salt("category_page_options")
                .max_height(height - 210.)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for row in &rows {
                        let selected = picker.choice == row.key;
                        let (r, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 61.),
                            if row.enabled {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
                        );
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::RadioButton,
                                row.enabled,
                                selected,
                                &row.name,
                            )
                        });
                        if row.enabled && resp.clicked() {
                            picker.choice = row.key.clone();
                        }
                        let alpha = if row.enabled { 1. } else { 0.5 };
                        let fill = if selected {
                            style.tab_active_bg
                        } else if resp.hovered() && row.enabled {
                            style.popup_hover
                        } else {
                            style.sub_panel_bg
                        };
                        ui.painter().rect_filled(r, 13, with_opacity(fill, alpha));
                        ui.painter().rect_stroke(
                            r,
                            13,
                            Stroke::new(1., if selected { style.accent } else { style.border }),
                            StrokeKind::Inside,
                        );
                        let p = ui.painter().with_clip_rect(
                            r.shrink2(Vec2::new(12., 0.)).intersect(ui.clip_rect()),
                        );
                        let color = if selected {
                            style.tab_active_text
                        } else {
                            style.popup_text
                        };
                        let center = Pos2::new(r.left() + 25., r.center().y);
                        p.circle_stroke(center, 8., Stroke::new(1.5, with_opacity(color, alpha)));
                        if selected {
                            p.circle_filled(center, 4., color);
                        }
                        for (y, size, label) in
                            [(10., 14., &row.name), (33., 12., &row.description)]
                        {
                            p.text(
                                r.min + Vec2::new(46., y),
                                Align2::LEFT_TOP,
                                label,
                                FontId::proportional(size),
                                with_opacity(color, if y > 20. { alpha * 0.74 } else { alpha }),
                            );
                        }
                    }
                });
            ui.add_space(9.);
            let hint = if valid {
                t("切换页面不会移动或删除文件，可随时恢复文件列表。")
            } else {
                t("当前页面不可用，可恢复默认文件列表。")
            };
            ui.label(
                egui::RichText::new(hint)
                    .size(12.)
                    .color(style.text_secondary),
            );
        },
    );
    let footer = Rect::from_min_max(inner.left_bottom() - Vec2::new(0., 34.), inner.max);
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(footer)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            save = action_button(
                ui,
                "save_page",
                t("保存"),
                Vec2::new(88., 34.),
                valid,
                true,
                style,
            )
            .clicked();
            cancel = action_button(
                ui,
                "cancel_page",
                t("取消"),
                Vec2::new(88., 34.),
                true,
                false,
                style,
            )
            .clicked();
        },
    );
    if save
        && choices(host)
            .iter()
            .any(|row| row.enabled && row.key == picker.choice)
    {
        if category.plugin_page != picker.choice {
            category.plugin_page = picker.choice;
            *action = SettingsHostAction::RefreshMainWindow;
        }
    } else if !cancel {
        state.page_picker = Some(picker);
    }
}
