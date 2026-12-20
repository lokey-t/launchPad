use std::path::{Path, PathBuf};

use egui::{Align2, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use lp_core::config::{AppCategory, AppEntry, AppItem, LauncherConfig};
use lp_core::entries::owner;
use lp_core::entries::sort::EntrySortMode;
use lp_core::i18n::t;

use crate::ui::style::{ResolvedStyle, with_opacity};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    OpenEntry(String),
    OpenLocation(PathBuf),
    CopyPath(String),
    OpenInTerminal(PathBuf),
    ShowProperties(PathBuf),
    DeleteFilePrompt {
        entry_id: String,
        name: String,
        path: PathBuf,
    },
    MoveToCategory {
        entry_id: String,
        category_id: String,
    },
    SortEntries(EntrySortMode),
    RenameEntryPrompt {
        entry_id: String,
    },
    EditIconAppearance {
        entry_id: String,
    },
    ChooseCustomIcon {
        entry_id: String,
    },
    ResetCustomIcon {
        entry_id: String,
    },
    RemoveOrDissolveEntry {
        entry_id: String,
        is_folder: bool,
        name: String,
    },
    AddApp,
    NewCategory,
    RenameCategoryPrompt {
        category_id: String,
    },
    DeleteCategoryPrompt {
        category_id: String,
    },
    OpenSettings,
    ExecutePlugin {
        plugin_id: String,
        command: String,
        value: Option<String>,
        context_path: Option<String>,
    },
    PluginDisable(String),
    PluginUninstallPrompt {
        plugin_id: String,
        name: String,
    },
}

#[derive(Debug, Clone)]
pub enum MenuRow {
    Separator,
    Item {
        label: String,
        icon: String,
        enabled: bool,
        action: Option<MenuAction>,
        children: Vec<MenuRow>,
    },
}

#[derive(Debug, Clone)]
pub struct OpenContextMenu {
    pub anchor: Pos2,
    pub rows: Vec<MenuRow>,
    pub highlighted: Option<usize>,
    pub open_sub_idx: Option<usize>,
    pub sub_highlighted: Option<usize>,
    pub child_sub_idx: Option<usize>,
}

#[derive(Debug, Default)]
pub struct ContextMenuState {
    pub menu: Option<OpenContextMenu>,
}

impl ContextMenuState {
    pub fn is_open(&self) -> bool {
        self.menu.is_some()
    }

    pub fn open_at(&mut self, anchor: Pos2, rows: Vec<MenuRow>) {
        self.menu = Some(OpenContextMenu {
            anchor,
            rows,
            highlighted: None,
            open_sub_idx: None,
            sub_highlighted: None,
            child_sub_idx: None,
        });
    }

    pub fn close(&mut self) {
        self.menu = None;
    }
}

pub fn build_entry_menu(
    config: &LauncherConfig,
    entry: &AppEntry,
    is_folder_open: bool,
    local_exists: &dyn Fn(&Path) -> bool,
    plugin_commands: &[(String, String, String, String)],
) -> Vec<MenuRow> {
    let entry_id = entry.id().unwrap_or("").to_string();
    let entry_name = entry.name().unwrap_or("").to_string();
    let mut rows = Vec::new();

    rows.push(MenuRow::Item {
        label: if matches!(entry, AppEntry::Folder(_)) {
            t("打开文件夹").to_string()
        } else {
            t("打开").to_string()
        },
        icon: "↗".to_string(),
        enabled: true,
        action: Some(MenuAction::OpenEntry(entry_id.clone())),
        children: Vec::new(),
    });

    match entry {
        AppEntry::App(item) => {
            rows.extend(build_file_rows(item, local_exists));
        }
        AppEntry::Folder(folder) => {
            let mut folder_children = Vec::new();
            for child in &folder.items {
                let mut child_rows = build_file_rows(child, local_exists);
                // Flatten nested "文件管理" children into one clean submenu per folder item.
                if let Some(MenuRow::Item { children, .. }) = child_rows.pop() {
                    child_rows.extend(children);
                }
                folder_children.push(MenuRow::Item {
                    label: child.name.clone(),
                    icon: String::new(),
                    enabled: true,
                    action: None,
                    children: child_rows,
                });
            }
            rows.push(MenuRow::Item {
                label: t("文件管理").to_string(),
                icon: String::new(),
                enabled: !folder.items.is_empty(),
                action: None,
                children: folder_children,
            });
        }
        AppEntry::Unknown(_) => {}
    }

    if !plugin_commands.is_empty() {
        let context_path = match entry {
            AppEntry::App(item) => item.path.clone(),
            _ => None,
        };
        rows.push(plugin_submenu(plugin_commands, context_path.as_deref()));
    }

    // 修改分类 submenu
    let current_owner_id = owner(config, &entry_id).map(|c| c.id.clone());
    let move_children = if config.categories.is_empty() {
        vec![MenuRow::Item {
            label: "暂无分类".to_string(),
            icon: String::new(),
            enabled: false,
            action: None,
            children: Vec::new(),
        }]
    } else {
        config
            .categories
            .iter()
            .map(|cat| {
                let is_same = current_owner_id.as_deref() == Some(cat.id.as_str())
                    && cat
                        .entries
                        .iter()
                        .any(|e| e.id() == Some(entry_id.as_str()));
                MenuRow::Item {
                    label: cat.name.clone(),
                    icon: if is_same {
                        "✓".to_string()
                    } else {
                        String::new()
                    },
                    enabled: !is_same,
                    action: Some(MenuAction::MoveToCategory {
                        entry_id: entry_id.clone(),
                        category_id: cat.id.clone(),
                    }),
                    children: Vec::new(),
                }
            })
            .collect()
    };
    rows.push(MenuRow::Item {
        label: t("修改分类").to_string(),
        icon: "⇄".to_string(),
        enabled: true,
        action: None,
        children: move_children,
    });

    if !is_folder_open {
        rows.push(build_sorting_row());
    }

    rows.push(MenuRow::Separator);
    rows.push(MenuRow::Item {
        label: t("修改名称…").to_string(),
        icon: "✎".to_string(),
        enabled: true,
        action: Some(MenuAction::RenameEntryPrompt {
            entry_id: entry_id.clone(),
        }),
        children: Vec::new(),
    });

    if let AppEntry::App(item) = entry {
        rows.push(MenuRow::Item {
            label: t("图标底色与透明度…").to_string(),
            icon: "◐".to_string(),
            enabled: true,
            action: Some(MenuAction::EditIconAppearance {
                entry_id: entry_id.clone(),
            }),
            children: Vec::new(),
        });
        rows.push(MenuRow::Item {
            label: t("修改图标…").to_string(),
            icon: "▧".to_string(),
            enabled: true,
            action: Some(MenuAction::ChooseCustomIcon {
                entry_id: entry_id.clone(),
            }),
            children: Vec::new(),
        });
        let has_custom = item
            .custom_icon_path
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        rows.push(MenuRow::Item {
            label: t("恢复默认图标").to_string(),
            icon: "↺".to_string(),
            enabled: has_custom,
            action: Some(MenuAction::ResetCustomIcon {
                entry_id: entry_id.clone(),
            }),
            children: Vec::new(),
        });
    }

    rows.push(MenuRow::Separator);
    let is_folder = matches!(entry, AppEntry::Folder(_));
    rows.push(MenuRow::Item {
        label: if is_folder {
            t("解散文件夹").to_string()
        } else {
            t("从启动台移除").to_string()
        },
        icon: "−".to_string(),
        enabled: true,
        action: Some(MenuAction::RemoveOrDissolveEntry {
            entry_id,
            is_folder,
            name: entry_name,
        }),
        children: Vec::new(),
    });

    rows
}

fn build_file_rows(item: &AppItem, local_exists: &dyn Fn(&Path) -> bool) -> Vec<MenuRow> {
    let raw_path = item.path.as_deref().unwrap_or("").trim();
    let has_any_path = !raw_path.is_empty();
    let pb = PathBuf::from(raw_path);
    let is_local = has_any_path && is_qualified_path(raw_path) && local_exists(&pb);

    vec![
        MenuRow::Item {
            label: t("打开文件所在位置").to_string(),
            icon: String::new(),
            enabled: is_local,
            action: Some(MenuAction::OpenLocation(pb.clone())),
            children: Vec::new(),
        },
        MenuRow::Item {
            label: t("复制路径").to_string(),
            icon: String::new(),
            enabled: has_any_path,
            action: Some(MenuAction::CopyPath(raw_path.to_string())),
            children: Vec::new(),
        },
        MenuRow::Item {
            label: t("文件管理").to_string(),
            icon: String::new(),
            enabled: is_local,
            action: None,
            children: vec![
                MenuRow::Item {
                    label: t("在终端中打开").to_string(),
                    icon: String::new(),
                    enabled: is_local,
                    action: Some(MenuAction::OpenInTerminal(pb.clone())),
                    children: Vec::new(),
                },
                MenuRow::Item {
                    label: t("属性").to_string(),
                    icon: String::new(),
                    enabled: is_local,
                    action: Some(MenuAction::ShowProperties(pb.clone())),
                    children: Vec::new(),
                },
                MenuRow::Item {
                    label: t("删除文件…").to_string(),
                    icon: String::new(),
                    enabled: is_local,
                    action: Some(MenuAction::DeleteFilePrompt {
                        entry_id: item.id.clone(),
                        name: item.name.clone(),
                        path: pb,
                    }),
                    children: Vec::new(),
                },
            ],
        },
    ]
}

fn plugin_submenu(
    plugin_commands: &[(String, String, String, String)],
    context_path: Option<&str>,
) -> MenuRow {
    let children = plugin_commands
        .iter()
        .map(
            |(plugin_id, plugin_name, command_id, title)| MenuRow::Item {
                label: format!("{plugin_name} · {title}"),
                icon: String::new(),
                enabled: true,
                action: Some(MenuAction::ExecutePlugin {
                    plugin_id: plugin_id.clone(),
                    command: command_id.clone(),
                    value: None,
                    context_path: context_path.map(str::to_string),
                }),
                children: Vec::new(),
            },
        )
        .collect();
    MenuRow::Item {
        label: t("插件操作").to_string(),
        icon: "◇".to_string(),
        enabled: true,
        action: None,
        children,
    }
}

pub fn build_blank_menu(plugin_commands: &[(String, String, String, String)]) -> Vec<MenuRow> {
    let quick_children = if plugin_commands.is_empty() {
        vec![MenuRow::Item {
            label: t("暂无可用插件操作").to_string(),
            icon: String::new(),
            enabled: false,
            action: None,
            children: Vec::new(),
        }]
    } else {
        plugin_commands
            .iter()
            .map(
                |(plugin_id, plugin_name, command_id, title)| MenuRow::Item {
                    label: format!("{plugin_name} · {title}"),
                    icon: String::new(),
                    enabled: true,
                    action: Some(MenuAction::ExecutePlugin {
                        plugin_id: plugin_id.clone(),
                        command: command_id.clone(),
                        value: None,
                        context_path: None,
                    }),
                    children: Vec::new(),
                },
            )
            .collect()
    };
    vec![
        MenuRow::Item {
            label: t("添加应用…").to_string(),
            icon: String::new(),
            enabled: true,
            action: Some(MenuAction::AddApp),
            children: Vec::new(),
        },
        MenuRow::Item {
            label: t("新建分类").to_string(),
            icon: String::new(),
            enabled: true,
            action: Some(MenuAction::NewCategory),
            children: Vec::new(),
        },
        build_sorting_row(),
        MenuRow::Separator,
        MenuRow::Item {
            label: t("插件快捷操作").to_string(),
            icon: String::new(),
            enabled: true,
            action: None,
            children: quick_children,
        },
        MenuRow::Item {
            label: t("设置").to_string(),
            icon: String::new(),
            enabled: true,
            action: Some(MenuAction::OpenSettings),
            children: Vec::new(),
        },
    ]
}

pub fn build_category_menu(cat: &AppCategory) -> Vec<MenuRow> {
    vec![
        MenuRow::Item {
            label: "重命名分类…".to_string(),
            icon: "✎".to_string(),
            enabled: true,
            action: Some(MenuAction::RenameCategoryPrompt {
                category_id: cat.id.clone(),
            }),
            children: Vec::new(),
        },
        MenuRow::Item {
            label: "删除分类…".to_string(),
            icon: "−".to_string(),
            enabled: true,
            action: Some(MenuAction::DeleteCategoryPrompt {
                category_id: cat.id.clone(),
            }),
            children: Vec::new(),
        },
    ]
}

fn build_sorting_row() -> MenuRow {
    MenuRow::Item {
        label: t("排序").to_string(),
        icon: "↕".to_string(),
        enabled: true,
        action: None,
        children: vec![
            MenuRow::Item {
                label: t("添加时间").to_string(),
                icon: String::new(),
                enabled: true,
                action: Some(MenuAction::SortEntries(EntrySortMode::Added)),
                children: Vec::new(),
            },
            MenuRow::Item {
                label: t("首字母").to_string(),
                icon: String::new(),
                enabled: true,
                action: Some(MenuAction::SortEntries(EntrySortMode::Name)),
                children: Vec::new(),
            },
            MenuRow::Item {
                label: t("打开时间").to_string(),
                icon: String::new(),
                enabled: true,
                action: Some(MenuAction::SortEntries(EntrySortMode::Opened)),
                children: Vec::new(),
            },
        ],
    }
}

fn is_qualified_path(p: &str) -> bool {
    let bytes = p.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/'))
        || p.starts_with(r"\\")
}

/// Renders custom popup menu + cascading submenu in `Themes/Menus.xaml` style.
pub fn render_context_menu(
    ui: &mut egui::Ui,
    bounds: Rect,
    state: &mut ContextMenuState,
    style: &ResolvedStyle,
    opacity: f32,
) -> Option<MenuAction> {
    let mut open = state.menu.take()?;

    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return None;
    }

    // Keyboard navigation on main popup menu.
    let enabled_indices: Vec<usize> = open
        .rows
        .iter()
        .enumerate()
        .filter_map(|(idx, r)| match r {
            MenuRow::Item { enabled: true, .. } => Some(idx),
            _ => None,
        })
        .collect();
    if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) && !enabled_indices.is_empty() {
        let next = match open.highlighted {
            None => enabled_indices[0],
            Some(cur) => enabled_indices
                .iter()
                .copied()
                .find(|&idx| idx > cur)
                .unwrap_or(enabled_indices[0]),
        };
        open.highlighted = Some(next);
    } else if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) && !enabled_indices.is_empty() {
        let prev = match open.highlighted {
            None => *enabled_indices.last().unwrap(),
            Some(cur) => enabled_indices
                .iter()
                .copied()
                .rev()
                .find(|&idx| idx < cur)
                .unwrap_or(*enabled_indices.last().unwrap()),
        };
        open.highlighted = Some(prev);
    }

    let press = ui.input(|i| {
        if i.pointer.primary_pressed() || i.pointer.secondary_pressed() {
            i.pointer.interact_pos()
        } else {
            None
        }
    });
    let main = MenuPanel::new(open.anchor, &open.rows, 210.0, bounds);
    let mut outside = press.is_some_and(|p| !main.rect.contains(p));
    let (hover, sub_req, action) = paint_menu_panel(
        ui,
        &main,
        open.highlighted,
        open.open_sub_idx,
        13,
        style,
        opacity,
        "menu_main",
    );
    if action.is_some() {
        return action;
    }
    if hover.is_some() {
        open.highlighted = hover;
    }
    // Resolve each branch after its parent's hover changed, even on a single pointer move.
    let mut next_sub = if hover.is_some() || sub_req.is_some() {
        sub_req
    } else {
        open.open_sub_idx
    };
    if ui.input(|i| i.key_pressed(egui::Key::Enter))
        && let Some(hi) = open.highlighted
        && let Some(MenuRow::Item {
            enabled: true,
            action,
            children,
            ..
        }) = open.rows.get(hi)
    {
        if !children.is_empty() {
            next_sub = Some(hi);
        } else if let Some(action) = action {
            return Some(action.clone());
        }
    }
    if open.open_sub_idx != next_sub {
        open.open_sub_idx = next_sub;
        open.sub_highlighted = None;
        open.child_sub_idx = None;
    }
    if let Some(sub) = main.submenu(open.open_sub_idx, bounds) {
        outside &= press.is_some_and(|p| !sub.rect.contains(p));
        let (hover, child_req, action) = paint_menu_panel(
            ui,
            &sub,
            open.sub_highlighted,
            open.child_sub_idx,
            12,
            style,
            opacity,
            "menu_sub1",
        );
        if action.is_some() {
            return action;
        }
        if hover.is_some() {
            open.sub_highlighted = hover;
        }
        if hover.is_some() || child_req.is_some() {
            open.child_sub_idx = child_req;
        }
        if let Some(child) = sub.submenu(open.child_sub_idx, bounds) {
            outside &= press.is_some_and(|p| !child.rect.contains(p));
            let (_, _, action) =
                paint_menu_panel(ui, &child, None, None, 12, style, opacity, "menu_sub2");
            if action.is_some() {
                return action;
            }
        }
    }
    if outside {
        ui.ctx().request_repaint();
        return None;
    }

    state.menu = Some(open);
    None
}

struct MenuPanel<'a> {
    rect: Rect,
    rows: &'a [MenuRow],
    row_rects: Vec<Rect>,
}

impl<'a> MenuPanel<'a> {
    fn new(anchor: Pos2, rows: &'a [MenuRow], width: f32, bounds: Rect) -> Self {
        let mut y = 6.0;
        let mut row_rects = Vec::with_capacity(rows.len());
        for row in rows {
            let height = match row {
                MenuRow::Separator => 11.0,
                MenuRow::Item { .. } => 34.0,
            };
            row_rects.push(Rect::from_min_size(
                Pos2::new(6.0, y),
                Vec2::new(width - 12.0, height),
            ));
            y += height;
        }
        let height = (y + 6.0).min((bounds.height() - 16.0).max(80.0));
        let x = anchor.x.clamp(
            bounds.left() + 8.0,
            (bounds.right() - width - 8.0).max(bounds.left() + 8.0),
        );
        let top = anchor.y.clamp(
            bounds.top() + 8.0,
            (bounds.bottom() - height - 8.0).max(bounds.top() + 8.0),
        );
        let rect = Rect::from_min_size(Pos2::new(x, top), Vec2::new(width, height));
        for row in &mut row_rects {
            *row = row.translate(rect.min.to_vec2());
        }
        Self {
            rect,
            rows,
            row_rects,
        }
    }

    fn submenu(&self, index: Option<usize>, bounds: Rect) -> Option<Self> {
        let index = index?;
        let MenuRow::Item {
            children,
            enabled: true,
            ..
        } = self.rows.get(index)?
        else {
            return None;
        };
        if children.is_empty() {
            return None;
        }
        let parent = self.row_rects.get(index)?;
        let x = if self.rect.right() + 194.0 <= bounds.right() {
            self.rect.right() - 2.0
        } else {
            self.rect.left() - 190.0 + 2.0
        };
        Some(Self::new(
            Pos2::new(x, parent.top() - 6.0),
            children,
            190.0,
            bounds,
        ))
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_menu_panel(
    ui: &mut egui::Ui,
    panel: &MenuPanel<'_>,
    highlighted: Option<usize>,
    open_sub: Option<usize>,
    radius: u8,
    style: &ResolvedStyle,
    opacity: f32,
    salt: &str,
) -> (Option<usize>, Option<usize>, Option<MenuAction>) {
    let panel_rect = panel.rect;
    ui.painter().rect_filled(
        panel_rect,
        CornerRadius::same(radius),
        with_opacity(style.popup_surface, opacity),
    );
    ui.painter().rect_stroke(
        panel_rect,
        CornerRadius::same(radius),
        Stroke::new(1.0, with_opacity(style.popup_border, opacity)),
        StrokeKind::Inside,
    );

    let mut next_hover = None;
    let mut sub_req = None;
    let mut triggered = None;

    let clip = ui.painter().with_clip_rect(panel_rect.shrink(4.0));
    for (idx, (row, &rect)) in panel.rows.iter().zip(&panel.row_rects).enumerate() {
        if rect.bottom() > panel_rect.bottom() - 4.0 {
            continue;
        }
        match row {
            MenuRow::Separator => {
                let y = rect.center().y;
                clip.line_segment(
                    [
                        Pos2::new(rect.left() + 8.0, y),
                        Pos2::new(rect.right() - 8.0, y),
                    ],
                    Stroke::new(1.0, with_opacity(style.divider, opacity)),
                );
            }
            MenuRow::Item {
                label,
                icon,
                enabled,
                action,
                children,
            } => {
                let resp = ui.interact(
                    rect,
                    ui.make_persistent_id((salt, idx, label)),
                    Sense::click(),
                );
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::MenuItem, *enabled, label)
                });
                let row_hovered = resp.hovered();
                if row_hovered {
                    next_hover = Some(idx);
                    if !children.is_empty() && *enabled {
                        sub_req = Some(idx);
                    }
                    if *enabled {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
                let active_bg =
                    (highlighted == Some(idx) || open_sub == Some(idx) || row_hovered) && *enabled;
                if active_bg {
                    clip.rect_filled(
                        rect,
                        CornerRadius::same(8),
                        with_opacity(style.popup_hover, opacity),
                    );
                }

                let row_alpha = if *enabled { opacity } else { opacity * 0.4 };
                let text_col = with_opacity(style.popup_text, row_alpha);
                if !icon.is_empty() {
                    clip.text(
                        Pos2::new(rect.left() + 18.0, rect.center().y),
                        Align2::CENTER_CENTER,
                        icon,
                        FontId::proportional(13.0),
                        text_col,
                    );
                }
                clip.text(
                    Pos2::new(rect.left() + 34.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(12.0),
                    text_col,
                );
                if !children.is_empty() {
                    clip.text(
                        Pos2::new(rect.right() - 12.0, rect.center().y - 1.0),
                        Align2::RIGHT_CENTER,
                        "›",
                        FontId::proportional(17.0),
                        text_col,
                    );
                }
                if resp.clicked() && *enabled {
                    if !children.is_empty() {
                        sub_req = Some(idx);
                    } else if let Some(act) = action {
                        triggered = Some(act.clone());
                    }
                }
            }
        }
    }
    (next_hover, sub_req, triggered)
}

#[cfg(test)]
mod tests {
    use lp_core::config::AppFolder;

    use super::*;

    #[test]
    fn entry_menu_reflects_item_and_folder_capabilities() {
        let mut cfg = LauncherConfig::default();
        let cat = cfg.get_or_create_category("工具");
        let item_with_custom = AppItem {
            custom_icon_path: Some("C:\\custom.png".into()),
            path: Some("C:\\Windows\\System32\\notepad.exe".into()),
            ..AppItem::new("记事本")
        };
        cat.entries.push(AppEntry::App(item_with_custom.clone()));

        let menu = build_entry_menu(
            &cfg,
            &AppEntry::App(item_with_custom),
            false,
            &|p| p.to_string_lossy().contains("notepad"),
            &[],
        );
        assert!(
            menu.iter().any(
                |r| matches!(r, MenuRow::Item { label, enabled: true, .. } if label == "打开")
            )
        );
        assert!(menu.iter().any(
            |r| matches!(r, MenuRow::Item { label, enabled: true, .. } if label == "恢复默认图标")
        ));
        assert!(menu.iter().any(|r| matches!(
            r,
            MenuRow::Item {
                label,
                enabled: true,
                action: Some(MenuAction::EditIconAppearance { .. }),
                ..
            } if label == "图标底色与透明度…"
        )));
        assert!(
            menu.iter()
                .any(|r| matches!(r, MenuRow::Item { label, .. } if label == "排序"))
        );

        let folder = AppEntry::Folder(AppFolder::new("办公"));
        let folder_menu = build_entry_menu(&cfg, &folder, true, &|_| false, &[]);
        assert!(
            folder_menu
                .iter()
                .any(|r| matches!(r, MenuRow::Item { label, .. } if label == "打开文件夹"))
        );
        assert!(
            folder_menu
                .iter()
                .any(|r| matches!(r, MenuRow::Item { label, .. } if label == "解散文件夹"))
        );
        // Inside opened folder, "排序" is omitted just like C# MainWindow.ItemActions.cs:58.
        assert!(
            !folder_menu
                .iter()
                .any(|r| matches!(r, MenuRow::Item { label, .. } if label == "排序"))
        );
    }
}
