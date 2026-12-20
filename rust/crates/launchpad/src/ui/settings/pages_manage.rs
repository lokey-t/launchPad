use std::path::Path;
use std::time::Instant;

use egui::{Align2, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use lp_core::config::{AppCategory, LauncherConfig};
use lp_core::i18n::t;
use lp_core::motion::{AnimationMode, duration_ms, easing};

use crate::ui::dialogs::ModalDialog;
use crate::ui::settings::logic::move_category;
use crate::ui::settings::widgets::{action_button, group_title};
use crate::ui::settings::{SettingsConfirmKind, SettingsHostAction, SettingsWindowState};
use crate::ui::style::ResolvedStyle;

#[derive(Debug, Clone)]
pub struct CategoryDragState {
    pub dragged_id: String,
    pub start_y: f32,
    pub dragging: bool,
    pub preview: Vec<AppCategory>,
    pub row_offsets: std::collections::HashMap<String, (f32, Instant)>,
}

impl CategoryDragState {
    fn new(id: String, start_y: f32, cats: &[AppCategory]) -> Self {
        Self {
            dragged_id: id,
            start_y,
            dragging: false,
            preview: cats.to_vec(),
            row_offsets: std::collections::HashMap::new(),
        }
    }
}

pub(super) fn render_manage_page(
    ui: &mut egui::Ui,
    state: &mut SettingsWindowState,
    config: &mut LauncherConfig,
    style: &ResolvedStyle,
    action: &mut SettingsHostAction,
) {
    group_title(ui, t("分类管理"), style);
    ui.label(
        egui::RichText::new(t(
            "按住分类行上下拖动排序，顺序会同步到主页。删除分类不会删除磁盘文件。",
        ))
        .font(FontId::proportional(11.0))
        .color(style.text_hint),
    );
    ui.add_space(8.0);

    let now = Instant::now();
    let esc_cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if esc_cancel && state.category_drag.take().is_some() {
        // Esc cancels active category drag without committing.
    }

    let list_w = ui.available_width();
    let list_h = 220.0;
    let mut list_rect = Rect::NOTHING;

    egui::Frame::NONE
        .fill(style.sub_panel_bg)
        .stroke(Stroke::new(1.0, style.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |frame| {
            frame.set_min_width(list_w - 14.0);
            frame.set_min_height(list_h);
            list_rect = egui::Rect::from_min_size(
                frame.cursor().min,
                Vec2::new(frame.available_width(), list_h),
            )
            .intersect(frame.clip_rect());
            let avail_w = frame.available_width();

            let row_h = 34.0;
            let row_gap = 2.0;
            let step_h = row_h + row_gap;
            egui::ScrollArea::vertical()
                .id_salt("manage_cat_scroll")
                .max_height(list_h)
                .show(frame, |list| {
                    list.spacing_mut().item_spacing.y = row_gap;
                    list.set_min_width(avail_w);
                    let dur_ms = duration_ms(
                        AnimationMode::from(config.animation_mode.as_str()),
                        true,
                        170.,
                    );
                    let ease_fn = easing(AnimationMode::from(config.animation_mode.as_str()));
                    let top_y = list.cursor().top();
                    let ptr_pos = list.ctx().input(|i| i.pointer.latest_pos());
                    let ptr_down = list.ctx().input(|i| i.pointer.primary_down());
                    let ptr_released = list.ctx().input(|i| i.pointer.primary_released());

                    if let Some(drag) = &mut state.category_drag
                        && let Some(pos) = ptr_pos
                    {
                        if !drag.dragging && ptr_down && (pos.y - drag.start_y).abs() >= 6.0 {
                            drag.dragging = true;
                        }
                        if drag.dragging && (ptr_down || ptr_released) {
                            list.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                            if list_rect.is_positive() {
                                if pos.y < list_rect.top() + 28.0 {
                                    list.scroll_with_delta(Vec2::new(0.0, 12.0));
                                    list.ctx().request_repaint();
                                } else if pos.y > list_rect.bottom() - 28.0 {
                                    list.scroll_with_delta(Vec2::new(0.0, -12.0));
                                    list.ctx().request_repaint();
                                }
                            }
                            let rel_y = (pos.y - top_y).max(0.0);
                            let target = ((rel_y / step_h).floor() as usize)
                                .min(drag.preview.len().saturating_sub(1));
                            if let Some(old_idx) =
                                drag.preview.iter().position(|c| c.id == drag.dragged_id)
                                && move_category(&mut drag.preview, old_idx, target)
                                && dur_ms > 0.0
                            {
                                for (idx, c) in drag.preview.iter().enumerate() {
                                    let old_slot = if idx == target {
                                        old_idx
                                    } else if old_idx < target && idx >= old_idx && idx < target {
                                        idx + 1
                                    } else if old_idx > target && idx > target && idx <= old_idx {
                                        idx - 1
                                    } else {
                                        idx
                                    };
                                    if old_slot != idx {
                                        // Continue from the currently displayed position if the pointer crosses several rows quickly.
                                        let residual =
                                            drag.row_offsets.get(&c.id).map_or(0., |&(dy, t)| {
                                                let progress = (now
                                                    .saturating_duration_since(t)
                                                    .as_secs_f32()
                                                    * 1000.
                                                    / dur_ms)
                                                    .min(1.);
                                                dy * (1. - ease_fn.ease(progress))
                                            });
                                        let delta =
                                            (old_slot as f32 - idx as f32) * step_h + residual;
                                        drag.row_offsets.insert(c.id.clone(), (delta, now));
                                    }
                                }
                            }
                        }
                    }

                    // Sample the preview after updating its order so the displacement is applied to the new slot.
                    let cats_snapshot = state
                        .category_drag
                        .as_ref()
                        .filter(|d| d.dragging)
                        .map(|d| &d.preview)
                        .unwrap_or(&config.categories)
                        .iter()
                        .map(|c| (c.id.clone(), c.name.clone(), c.visible_entries().count()))
                        .collect::<Vec<_>>();
                    for (id, name, count) in &cats_snapshot {
                        let (base_rect, resp) = list.allocate_exact_size(
                            Vec2::new(list.available_width(), row_h),
                            Sense::click_and_drag(),
                        );
                        let selected = state.selected_manage_cat_id.as_deref() == Some(id.as_str());
                        let is_dragged = state
                            .category_drag
                            .as_ref()
                            .is_some_and(|d| d.dragging && &d.dragged_id == id);

                        let mut y_offset = 0.0f32;
                        if let Some(drag) = &mut state.category_drag
                            && let Some(&(start_off, started)) = drag.row_offsets.get(id)
                        {
                            if dur_ms <= 0.0 {
                                drag.row_offsets.remove(id);
                            } else {
                                let raw = (now.saturating_duration_since(started).as_secs_f32()
                                    * 1000.0
                                    / dur_ms)
                                    .clamp(0.0, 1.0);
                                y_offset = start_off * (1.0 - ease_fn.ease(raw));
                                if raw < 1.0 {
                                    list.ctx().request_repaint();
                                } else {
                                    drag.row_offsets.remove(id);
                                }
                            }
                        }

                        let row_rect = base_rect.translate(Vec2::new(0.0, y_offset));
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, name)
                        });

                        let bg = if is_dragged || selected {
                            style.accent_light
                        } else if resp.hovered() {
                            style.hover
                        } else {
                            style.panel_bg.linear_multiply(0.0)
                        };
                        if bg.a() > 0 {
                            list.painter()
                                .rect_filled(row_rect, CornerRadius::same(7), bg);
                        }
                        if is_dragged {
                            list.painter().rect_stroke(
                                row_rect,
                                CornerRadius::same(7),
                                Stroke::new(1.0, style.accent_deep),
                                StrokeKind::Inside,
                            );
                        }

                        if resp.hovered() && state.category_drag.is_none() {
                            list.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }

                        if resp.is_pointer_button_down_on()
                            && state.category_drag.is_none()
                            && let Some(pos) = ptr_pos
                        {
                            state.selected_manage_cat_id = Some(id.clone());
                            state.category_drag = Some(CategoryDragState::new(
                                id.clone(),
                                pos.y,
                                &config.categories,
                            ));
                        }
                        if resp.clicked() {
                            state.selected_manage_cat_id = Some(id.clone());
                        }

                        list.painter().text(
                            Pos2::new(row_rect.left() + 10.0, row_rect.center().y),
                            Align2::LEFT_CENTER,
                            "⠿",
                            FontId::proportional(13.0),
                            style.text_hint,
                        );
                        let name_galley = list.painter().layout_no_wrap(
                            name.clone(),
                            FontId::proportional(13.0),
                            if selected || is_dragged {
                                style.accent_deep
                            } else {
                                style.text_primary
                            },
                        );
                        let name_x = row_rect.left() + 30.0;
                        let name_end_x = name_x + name_galley.size().x;
                        list.painter().galley(
                            Pos2::new(name_x, row_rect.center().y - name_galley.size().y * 0.5),
                            name_galley,
                            style.text_primary,
                        );
                        let vis_count = count.to_string();
                        let count_label = t("（{0} 个条目）").replace("{0}", &vis_count);
                        list.painter().text(
                            Pos2::new(name_end_x + 4.0, row_rect.center().y),
                            Align2::LEFT_CENTER,
                            count_label,
                            FontId::proportional(12.0),
                            style.text_hint,
                        );
                    }

                    if (ptr_released || !ptr_down)
                        && let Some(drag) = state.category_drag.take()
                        && drag.dragging
                    {
                        let inside = ptr_released && ptr_pos.is_some_and(|p| list_rect.contains(p));
                        if inside {
                            config.categories = drag.preview;
                            *action = SettingsHostAction::RefreshMainWindow;
                        }
                    }
                });
        });

    let selected_cat = state
        .selected_manage_cat_id
        .as_deref()
        .and_then(|id| config.categories.iter().find(|c| c.id == id))
        .cloned();
    let has_selected = selected_cat.is_some();

    ui.add_space(12.0);
    ui.horizontal_wrapped(|btns| {
        if state.plugin_host.as_ref().is_some_and(|host| {
            host.list()
                .iter()
                .any(|p| p.v2().is_some_and(|m| !m.pages.is_empty()))
        }) {
            if action_button(
                btns,
                "manage_page",
                t("页面内容"),
                Vec2::new(88., 34.),
                has_selected,
                false,
                style,
            )
            .clicked()
                && let Some(cat) = selected_cat.as_ref()
            {
                state.open_page_picker(cat);
            }
            btns.add_space(8.);
        }
        if action_button(
            btns,
            "manage_rename_btn",
            t("重命名"),
            Vec2::new(76.0, 34.0),
            has_selected,
            false,
            style,
        )
        .clicked()
            && let Some(cat) = selected_cat.as_ref()
        {
            state.pending_confirm = Some(SettingsConfirmKind::RenameCategory(cat.id.clone()));
            state.modal = Some(ModalDialog::rename_category(cat.id.clone(), &cat.name));
        }

        btns.add_space(8.0);
        if action_button(
            btns,
            "manage_delete_btn",
            t("删除分类"),
            Vec2::new(88.0, 34.0),
            has_selected,
            false,
            style,
        )
        .clicked()
            && let Some(cat) = selected_cat.as_ref()
        {
            state.pending_confirm = Some(SettingsConfirmKind::DeleteCategory(cat.id.clone()));
            state.modal = Some(ModalDialog::delete_category(
                cat.id.clone(),
                &cat.name,
                cat.visible_entries().count(),
            ));
        }

        btns.add_space(8.0);
        if action_button(
            btns,
            "manage_clear_all_btn",
            t("清空全部条目"),
            Vec2::new(106.0, 34.0),
            !config.categories.is_empty(),
            false,
            style,
        )
        .clicked()
        {
            let total: usize = config
                .categories
                .iter()
                .map(|c| c.visible_entries().count())
                .sum();
            let msg =
                t("清空全部 {0} 个条目？（磁盘文件不受影响）").replace("{0}", &total.to_string());
            state.pending_confirm = Some(SettingsConfirmKind::ClearAll);
            state.modal = Some(ModalDialog::Confirm {
                kind: crate::ui::dialogs::ConfirmKind::DeleteCategory {
                    category_id: "__clear_all__".to_string(),
                },
                title: t("清空全部条目").to_string(),
                message: msg,
            });
        }
    });
}

pub(super) fn render_backup_page(
    ui: &mut egui::Ui,
    state: &mut SettingsWindowState,
    config: &mut LauncherConfig,
    style: &ResolvedStyle,
    action: &mut SettingsHostAction,
) {
    use lp_services::backup::Action;
    if state.backup_busy {
        ui.label(t("正在处理…"));
        return;
    }
    if state.backup_points.is_none() {
        *action = SettingsHostAction::Backup(Action::List);
        state.backup_points = Some(vec![]);
    }
    group_title(ui, t("恢复出厂设置"), style);
    ui.label(
        egui::RichText::new(t(
            "清空分类与条目，重置所有设置并移除插件及其数据；所有备份点和磁盘原文件都会保留。",
        ))
        .font(FontId::proportional(12.0))
        .color(style.text_secondary),
    );
    ui.add_space(10.0);
    if action_button(
        ui,
        "factory_reset_btn",
        t("恢复出厂设置…"),
        Vec2::new(136.0, 34.0),
        true,
        false,
        style,
    )
    .clicked()
    {
        state.pending_confirm = Some(SettingsConfirmKind::FactoryReset);
        state.modal = Some(ModalDialog::Confirm {
            kind: crate::ui::dialogs::ConfirmKind::DeleteCategory {
                category_id: "__factory_reset__".to_string(),
            },
            title: t("恢复出厂设置").to_string(),
            message: t("将重置所有配置并移除插件及其数据，保留所有备份点和磁盘原文件。是否继续？")
                .to_string(),
        });
    }

    ui.add_space(18.0);
    group_title(ui, t("自动备份"), style);
    ui.label(
        egui::RichText::new(t(
            "设置、条目、主题或插件及其数据变化后备份。包含已安装的插件。自动记录最多保留 30 条；点击保存后长期保留。",
        ))
        .font(FontId::proportional(12.0))
        .color(style.text_secondary),
    );
    ui.add_space(10.0);
    if super::widgets::toggle_row(
        ui,
        "backup_auto",
        t("自动备份"),
        &mut config.auto_backup,
        true,
        style,
    ) {
        *action = SettingsHostAction::SaveConfig;
    }
    ui.add_space(8.);
    ui.horizontal(|row| {
        row.add(
            egui::TextEdit::singleline(&mut state.backup_name)
                .hint_text(t("备份名称"))
                .desired_width(180.),
        );
        if row.button(t("立即备份")).clicked() {
            let name = state.backup_name.trim();
            *action = SettingsHostAction::Backup(Action::Create(if name.is_empty() {
                t("手动备份").into()
            } else {
                name.to_owned()
            }));
        }
        if row.button(t("导入备份")).clicked() {
            match lp_platform::dialogs::pick_import_backup_file(None) {
                Ok(Some(path)) => *action = SettingsHostAction::Backup(Action::Import(path)),
                Err(e) => state.notice = Some((t("导入备份").into(), e.to_string())),
                _ => {}
            }
        }
    });
    ui.add_space(10.);
    if let Some(confirm) = state.backup_confirm.clone() {
        let label = match &confirm {
            Action::Delete(p) => format!("{} · {}", t("删除"), p.name),
            Action::Restore(Some(p)) => format!(
                "{} · {}",
                t("仅恢复可信来源的备份，当前配置和插件将被替换。"),
                p.name
            ),
            _ => String::new(),
        };
        ui.label(label);
        ui.horizontal(|row| {
            if row.button(t("取消")).clicked() {
                state.backup_confirm = None;
            }
            if row.button(t("确认")).clicked() {
                *action = SettingsHostAction::Backup(confirm);
                state.backup_confirm = None;
            }
        });
        return;
    }
    if let Some(points) = &mut state.backup_points {
        let saved = points.iter().filter(|p| p.saved).count();
        ui.label(format!(
            "{} {saved}    ·    {} {} / 30",
            t("已保存"),
            t("自动备份"),
            points.len() - saved
        ));
        for point in points {
            ui.separator();
            ui.horizontal_wrapped(|row| {
                row.add(
                    egui::TextEdit::singleline(&mut point.name)
                        .id_salt(&point.id)
                        .desired_width(156.),
                );
                row.label(
                    point
                        .created_utc
                        .get(..19)
                        .unwrap_or(&point.created_utc)
                        .replace('T', " ")
                        + " UTC",
                );
                row.label(if point.saved {
                    t("已保存")
                } else {
                    t("自动备份")
                });
            });
            ui.horizontal_wrapped(|row| {
                if row.button(t("重命名")).clicked() && !point.name.trim().is_empty() {
                    *action = SettingsHostAction::Backup(Action::Update(point.clone()));
                }
                if row
                    .add_enabled(!point.saved, egui::Button::new(t("保存")))
                    .clicked()
                {
                    let mut p = point.clone();
                    p.saved = true;
                    *action = SettingsHostAction::Backup(Action::Update(p));
                }
                if row.button(t("导出")).clicked() {
                    match lp_platform::dialogs::pick_export_backup_file(None, "LaunchPad.qdtbackup")
                    {
                        Ok(Some(path)) => {
                            *action =
                                SettingsHostAction::Backup(Action::Export(point.clone(), path))
                        }
                        Err(e) => state.notice = Some((t("导出").into(), e.to_string())),
                        _ => {}
                    }
                }
                if row.button(t("恢复")).clicked() {
                    state.backup_confirm = Some(Action::Restore(Some(point.clone())));
                }
                if row.button(t("删除")).clicked() {
                    state.backup_confirm = Some(Action::Delete(point.clone()));
                }
            });
        }
    }
}

pub(super) fn render_about_page(
    ui: &mut egui::Ui,
    config_path: &Path,
    style: &ResolvedStyle,
    action: &mut SettingsHostAction,
) {
    group_title(ui, t("关于"), style);
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new("LaunchPad")
            .font(FontId::proportional(20.0))
            .strong()
            .color(style.text_primary),
    );
    ui.label(
        egui::RichText::new(format!("LaunchPad · v{}", env!("CARGO_PKG_VERSION")))
            .font(FontId::proportional(12.0))
            .color(style.text_secondary),
    );
    ui.add_space(10.0);

    let bullets = t(
        "· 全局快捷键呼出（默认 Alt + Space）\n· 拖入文件 / 快捷方式即可添加\n· 拖动图标排序，拖到另一个图标上可合并为文件夹\n· 开机自启、浅色 / 深色主题",
    );
    ui.label(
        egui::RichText::new(bullets)
            .font(FontId::proportional(12.0))
            .color(style.text_secondary),
    );

    ui.add_space(16.0);
    egui::Frame::NONE
        .fill(style.sub_panel_bg)
        .stroke(Stroke::new(1.0, style.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |card| {
            card.horizontal(|top| {
                top.label(
                    egui::RichText::new(t("软件更新"))
                        .font(FontId::proportional(13.0))
                        .color(style.text_primary),
                );
                top.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                    if action_button(
                        r,
                        "check_updates_btn",
                        t("检查更新"),
                        Vec2::new(106., 34.),
                        true,
                        false,
                        style,
                    )
                    .clicked()
                    {
                        *action = SettingsHostAction::CheckUpdates;
                    }
                });
            });
            card.add_space(6.0);
            card.label(
                egui::RichText::new(t("自动检测 GitHub / Gitee 的正式版本，更新保留应用数据。"))
                    .font(FontId::proportional(12.0))
                    .color(style.text_secondary),
            );
        });

    ui.add_space(16.0);
    if action_button(
        ui,
        "reopen_onboarding_btn",
        t("重新进入用户引导"),
        Vec2::new(146.0, 36.0),
        true,
        false,
        style,
    )
    .clicked()
    {
        *action = SettingsHostAction::ReopenOnboarding;
    }
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(t("从当前设置开始重新引导，完成后应用修改。"))
            .font(FontId::proportional(12.0))
            .color(style.text_secondary),
    );
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(format!(
            "{}\n{}",
            t("配置文件：").trim_end(),
            config_path.display()
        ))
        .font(FontId::proportional(11.0))
        .color(style.text_hint),
    );
}
