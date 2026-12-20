use std::path::PathBuf;
use std::time::Instant;

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};
use lp_core::config::AppEntry;
use lp_core::entries::{insert_entry_at, insert_item_into_folder, normalize_order};
use lp_core::i18n::t;
use lp_core::import::{find_duplicate, format_duplicate_message, resolve_import_category_index};

use super::{HostUiEnv, MainWindowState};
use crate::drag::{DragSession, DropTarget, compute_all_view_category_index};
use crate::grid::tile_rect;
use crate::launcher::AppLauncher;
use crate::ui::style::ResolvedStyle;

const MAX_EXTERNAL_DROP_CHECK: usize = 64;

impl MainWindowState {
    pub fn update_external_drag_over(&mut self, pos_dip: Pos2, env: &HostUiEnv, now: Instant) {
        if self.is_modal_or_search_blocking_drop() {
            return;
        }
        if self.drag_session.as_ref().is_some_and(|s| !s.is_external()) {
            return;
        }
        if self.drag_session.is_none() {
            let ctx = self.collect_drag_context();
            self.drag_session = Some(DragSession::new_external_drag(
                pos_dip,
                ctx.grid_base,
                ctx.open_folder,
                ctx.meta_by_id,
                now,
            ));
        }
        let snapshot = self.build_drag_snapshot();
        if let Some(mut session) = self.drag_session.take() {
            let out = session.update(pos_dip, now, &snapshot);
            self.apply_drag_output(&mut session, out, env, now);
            self.drag_session = Some(session);
        }
    }

    pub fn cancel_external_drag(&mut self) {
        if self
            .drag_session
            .as_ref()
            .is_some_and(DragSession::is_external)
        {
            self.drag_session = None;
            self.drag_loc_map.clear();
            self.merge_morph.clear_immediate();
            self.folder_motion.clear();
        }
    }

    pub fn handle_external_drop(
        &mut self,
        pos_dip: Pos2,
        paths: Vec<PathBuf>,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
    ) {
        let now = Instant::now();
        let had_layout = self.last_grid_layout.is_some();
        self.update_external_drag_over(pos_dip, env, now);
        let Some(session) = self.drag_session.take() else {
            return;
        };
        let drop_target = session.drop_target().cloned();
        let hovered_tab = session.hovered_tab().cloned().flatten();
        self.drag_loc_map.clear();
        self.merge_morph.clear_immediate();
        self.folder_motion.clear();

        let reopen_folder_id = if !self.folder.is_closing() {
            self.folder.folder_id.clone()
        } else {
            None
        };
        if reopen_folder_id.is_some() {
            self.folder.settle_for_drop();
        } else if self.folder.is_open_or_animating() {
            self.folder.close_now();
        }

        if self.is_modal_or_search_blocking_drop() {
            return;
        }
        let list: Vec<PathBuf> = paths.into_iter().take(MAX_EXTERNAL_DROP_CHECK).collect();
        let (added, skipped, last_dup) = match drop_target {
            Some(DropTarget::IntoFolder { folder_id, index }) => {
                self.import_paths_into_folder(&list, &folder_id, index, launcher, env)
            }
            Some(DropTarget::CategoryEnd { category_id }) => {
                self.import_paths_with_slot(&list, Some(category_id), None, launcher, env)
            }
            Some(DropTarget::GridSlot { index }) => {
                self.import_paths_with_slot(&list, hovered_tab, Some(index), launcher, env)
            }
            _ if !had_layout => {
                self.import_paths_with_slot(&list, hovered_tab, None, launcher, env)
            }
            _ => (0, list.len(), None),
        };

        if added > 0 {
            self.config_dirty = true;
            if added == 1 && skipped == 0 {
                self.flash_status("已添加到 LaunchPad");
            } else {
                self.flash_status(format!(
                    "已添加 {added} 个，跳过 {skipped} 个重复或无效文件"
                ));
            }
        } else if let Some(dup_msg) = last_dup {
            self.show_toast(dup_msg, env.system_animations);
        } else if skipped > 0 {
            self.flash_status(format!("已添加 0 个，跳过 {skipped} 个重复或无效文件"));
        }
    }

    pub fn import_explorer_or_dialog_paths(
        &mut self,
        paths: &[PathBuf],
        toast_on_single_add: bool,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
    ) {
        let (added, skipped, last_dup) =
            self.import_paths_with_slot(paths, None, None, launcher, env);
        if added > 0 {
            self.config_dirty = true;
            if skipped > 0 {
                self.flash_status(format!("已添加 {added} 个 · {skipped} 个已在启动器中跳过"));
            } else if toast_on_single_add {
                self.show_toast(t("已添加到 LaunchPad"), env.system_animations);
            }
        } else if let Some(dup) = last_dup {
            self.show_toast(dup, env.system_animations);
        } else if skipped > 0 {
            self.flash_status(format!("{skipped} 个已在启动器中（不重复添加）"));
        }
    }

    fn import_paths_into_folder(
        &mut self,
        paths: &[PathBuf],
        folder_id: &str,
        start_idx: usize,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
    ) -> (usize, usize, Option<String>) {
        let mut added = 0usize;
        let mut skipped = 0usize;
        let mut last_dup: Option<String> = None;
        let mut next_idx = start_idx;
        for path in paths {
            let Ok(imported) =
                launcher.import_app(path, &env.data_dir, self.config.resolve_shortcuts)
            else {
                skipped += 1;
                continue;
            };
            let target = imported.path.as_deref().unwrap_or("");
            if let Some((dup_cat, dup_item)) = find_duplicate(&self.config, target) {
                last_dup = Some(format_duplicate_message(&dup_item.name, &dup_cat.name));
                skipped += 1;
                continue;
            }
            if insert_item_into_folder(&mut self.config, folder_id, imported, next_idx) {
                added += 1;
                next_idx += 1;
            } else {
                skipped += 1;
            }
        }
        (added, skipped, last_dup)
    }

    fn import_paths_with_slot(
        &mut self,
        paths: &[PathBuf],
        target_tab_override: Option<String>,
        slot_opt: Option<usize>,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
    ) -> (usize, usize, Option<String>) {
        let mut added = 0usize;
        let mut skipped = 0usize;
        let mut last_dup: Option<String> = None;

        // Resolve target category index per C# GetImportCategory.
        let cat_idx_in_cfg = if let Some(override_id) = &target_tab_override
            && let Some(pos) = self
                .config
                .categories
                .iter()
                .position(|c| &c.id == override_id)
        {
            pos
        } else {
            resolve_import_category_index(&mut self.config, self.active_category_id.as_deref())
        };
        let cat_id = self.config.categories[cat_idx_in_cfg].id.clone();

        let mut next_slot = slot_opt;
        for path in paths {
            let Ok(imported) =
                launcher.import_app(path, &env.data_dir, self.config.resolve_shortcuts)
            else {
                skipped += 1;
                continue;
            };
            let target = imported.path.as_deref().unwrap_or("");
            if let Some((dup_cat, dup_item)) = find_duplicate(&self.config, target) {
                let msg = format_duplicate_message(&dup_item.name, &dup_cat.name);
                last_dup = Some(msg);
                skipped += 1;
                continue;
            }

            let is_all_view = self.active_category_id.is_none() && target_tab_override.is_none();
            let (vis_idx, global_idx) = if let Some(slot) = next_slot {
                if is_all_view {
                    normalize_order(&mut self.config);
                    let cat_entry_ids: Vec<String> = self
                        .config
                        .categories
                        .iter()
                        .find(|c| c.id == cat_id)
                        .map(|cat| {
                            cat.visible_entries()
                                .filter_map(|e| e.id().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    let ci = compute_all_view_category_index(
                        &self.config.global_order,
                        &cat_entry_ids,
                        slot,
                    );
                    (Some(ci), Some(slot))
                } else {
                    (Some(slot), None)
                }
            } else {
                (None, None)
            };

            let target_pos = self
                .config
                .categories
                .iter()
                .position(|c| c.id == cat_id)
                .unwrap_or(cat_idx_in_cfg);
            if insert_entry_at(
                &mut self.config,
                target_pos,
                AppEntry::App(imported),
                vis_idx,
                global_idx,
            ) {
                added += 1;
                if let Some(s) = &mut next_slot {
                    *s += 1;
                }
            } else {
                skipped += 1;
            }
        }
        (added, skipped, last_dup)
    }

    pub(super) fn render_external_drop_overlay(
        &self,
        ui: &egui::Ui,
        card_rect: Rect,
        style: &ResolvedStyle,
    ) {
        if !self
            .drag_session
            .as_ref()
            .is_some_and(DragSession::is_external)
        {
            return;
        }
        if let Some(ins_idx) = self
            .drag_session
            .as_ref()
            .and_then(DragSession::grid_insert_hint_index)
            && let Some((layout, origin, viewport, count)) = self.last_grid_layout
        {
            let hint_idx = ins_idx.min(count);
            let mut r = tile_rect(
                hint_idx,
                layout.columns,
                layout.tile_width,
                layout.tile_height,
                origin,
            );
            if r.top() < viewport.top() || r.bottom() > viewport.bottom() {
                r = r.intersect(viewport);
            }
            if r.is_positive() {
                ui.painter().rect_filled(
                    r.shrink(2.0),
                    CornerRadius::same(12),
                    Color32::from_rgba_unmultiplied(
                        style.accent_deep.r(),
                        style.accent_deep.g(),
                        style.accent_deep.b(),
                        32,
                    ),
                );
                ui.painter().rect_stroke(
                    r.shrink(2.0),
                    CornerRadius::same(12),
                    Stroke::new(2.0, style.drag_highlight),
                    StrokeKind::Inside,
                );
            }
        }
        // Keep the category targets and their labels readable while dragging over the strip.
        if self.drag_session.as_ref().is_some_and(|s| {
            self.last_strip_rect
                .is_some_and(|r| r.contains(s.last_pointer()))
        }) {
            return;
        }
        let banner_rect = Rect::from_min_size(
            Pos2::new(card_rect.left() + 20.0, card_rect.top() + 16.0),
            Vec2::new((card_rect.width() - 40.0).max(160.0), 40.0),
        );
        ui.painter()
            .rect_filled(banner_rect, CornerRadius::same(12), style.accent_light);
        ui.painter().rect_stroke(
            banner_rect,
            CornerRadius::same(12),
            Stroke::new(1.5, style.accent),
            StrokeKind::Inside,
        );
        ui.painter().text(
            banner_rect.center(),
            Align2::CENTER_CENTER,
            t("松开以添加到当前分类"),
            FontId::proportional(12.5),
            style.accent_deep,
        );
    }
}
