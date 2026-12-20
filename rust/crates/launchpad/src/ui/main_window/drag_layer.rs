use std::collections::HashMap;
use std::time::Instant;

use egui::{Rect, Vec2};
use lp_core::config::{AppEntry, AppFolder, ThemeProfile};
use lp_core::entries::{
    Collapsed, into_category, into_folder, merge_into_new_folder, normalize_order, owner,
};
use lp_core::import::resolve_import_category_index;

use super::category_bar::tab_labels_ref;
use super::grid_view::paint_entry_tile_visual;
use super::{DragContext, HostUiEnv, MainWindowState};
use crate::drag::{
    DragAction, DragArrivalMotion, DragEntryMeta, DragFolderSnapshot, DragGridSnapshot, DragOutput,
    DragSession, DragSnapshot, DragSource, DragTabRect, DropTarget, FolderCollapseMotion,
    PendingPress,
};
use crate::grid::IconMetrics;
use crate::icon_loader::IconLoader;
use crate::ui::folder::{FOLDER_CELL_H, FOLDER_CELL_W, FOLDER_TILE_H, FOLDER_TILE_W};
use crate::ui::style::ResolvedStyle;

impl MainWindowState {
    pub(super) fn collect_drag_context(&mut self) -> DragContext {
        self.ensure_entry_locs();
        self.drag_loc_map.clear();
        let mut grid_base = Vec::with_capacity(self.cached_locs.len());
        let mut meta_by_id = HashMap::with_capacity(self.cached_locs.len());
        for &(ci, ei) in &self.cached_locs {
            let entry = &self.config.categories[ci].entries[ei];
            if let Some(id) = entry.id() {
                let id_str = id.to_string();
                self.drag_loc_map.insert(id_str.clone(), (ci, ei));
                grid_base.push(id_str.clone());
                let (is_folder, folder_item_count) = match entry {
                    AppEntry::Folder(f) => (true, f.items.len()),
                    _ => (false, 0),
                };
                meta_by_id.insert(
                    id_str.clone(),
                    DragEntryMeta {
                        id: id_str,
                        name: entry.name().unwrap_or("").to_string(),
                        is_folder,
                        folder_item_count,
                    },
                );
            }
        }
        let open_folder = if let Some(fid) = &self.folder.folder_id
            && let Some(AppEntry::Folder(f)) = self.find_entry_by_id(fid)
        {
            let mut ids = Vec::with_capacity(f.items.len());
            for child in &f.items {
                ids.push(child.id.clone());
                meta_by_id
                    .entry(child.id.clone())
                    .or_insert_with(|| DragEntryMeta {
                        id: child.id.clone(),
                        name: child.name.clone(),
                        is_folder: false,
                        folder_item_count: 0,
                    });
            }
            Some((f.id.clone(), ids))
        } else {
            None
        };
        DragContext {
            grid_base,
            meta_by_id,
            open_folder,
        }
    }

    pub(super) fn build_drag_snapshot(&self) -> DragSnapshot {
        let metrics = IconMetrics::from_icon_size(&self.config.icon_size);
        let tabs = self
            .last_tab_rects
            .iter()
            .map(|(cid, rect, _, _)| DragTabRect {
                category_id: cid.clone(),
                name: tab_labels_ref(self, cid),
                rect: *rect,
            })
            .collect();
        let grid = self
            .last_grid_layout
            .map(|(layout, origin, viewport, _)| DragGridSnapshot {
                viewport,
                origin,
                layout,
            });
        let folder = if let Some(fid) = &self.folder.folder_id
            && let Some(layout) = &self.folder.last_layout
        {
            Some(DragFolderSnapshot {
                folder_id: fid.clone(),
                is_closing: self.folder.is_closing(),
                is_morphing: self.folder.is_morphing(),
                card_rect: layout.card_rect,
                scroll_rect: layout.scroll_rect,
                content_origin: layout.content_origin(self.folder.scroll.offset),
                columns: layout.columns,
                cell_size: Vec2::new(FOLDER_CELL_W, FOLDER_CELL_H),
                tile_size: Vec2::new(FOLDER_TILE_W, FOLDER_TILE_H),
            })
        } else {
            None
        };
        DragSnapshot {
            active_category_id: self.active_category_id.clone(),
            category_hover_seconds: self.config.category_hover_seconds,
            folder_hover_seconds: self.config.folder_hover_seconds,
            strip_rect: self.last_strip_rect,
            tabs,
            grid,
            folder,
            icon_box_size: metrics.icon_box,
        }
    }

    pub(super) fn advance_pointer_drag(&mut self, ui: &egui::Ui, env: &HostUiEnv, now: Instant) {
        let (primary_down, primary_released, hover_pos, interact_pos) = ui.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.hover_pos(),
                i.pointer.interact_pos(),
            )
        });

        if let Some(session) = &self.drag_session {
            if !session.is_external() {
                if primary_released || !primary_down {
                    if let Some(pos) = hover_pos.or(interact_pos) {
                        let snap = self.build_drag_snapshot();
                        if let Some(mut s) = self.drag_session.take() {
                            let out = s.update(pos, now, &snap);
                            self.apply_drag_output(&mut s, out, env, now);
                            self.drag_session = Some(s);
                        }
                    }
                    self.commit_internal_drag(env, now);
                    self.suppress_click_this_frame = true;
                    return;
                }
                if let Some(pos) = hover_pos.or(interact_pos) {
                    let snap = self.build_drag_snapshot();
                    if let Some(mut s) = self.drag_session.take() {
                        let out = s.update(pos, now, &snap);
                        self.apply_drag_output(&mut s, out, env, now);
                        self.drag_session = Some(s);
                    }
                } else {
                    let snap = self.build_drag_snapshot();
                    if let Some(mut s) = self.drag_session.take() {
                        let out = s.tick(now, &snap);
                        self.apply_drag_output(&mut s, out, env, now);
                        self.drag_session = Some(s);
                    }
                }
            } else {
                let snap = self.build_drag_snapshot();
                if let Some(mut s) = self.drag_session.take() {
                    let out = s.tick(now, &snap);
                    self.apply_drag_output(&mut s, out, env, now);
                    self.drag_session = Some(s);
                }
            }
            return;
        }

        let Some(press) = self.pending_press.clone() else {
            return;
        };
        if primary_released || !primary_down {
            self.pending_press = None;
            return;
        }
        let Some(pos) = hover_pos.or(interact_pos) else {
            return;
        };
        if !press.exceeds_threshold(pos, env.drag_threshold) {
            return;
        }
        self.pending_press = None;
        if self.search.is_open() {
            self.flash_status("清空搜索后可拖动排序");
            return;
        }

        match press {
            PendingPress::Grid {
                entry_id,
                is_folder,
                tile_rect,
                ..
            } => {
                let Some(entry) = self.find_entry_by_id(&entry_id).cloned() else {
                    return;
                };
                self.drag_entry_snapshot = Some(entry);
                let ctx = self.collect_drag_context();
                let mut session = DragSession::new_grid_drag(
                    entry_id,
                    is_folder,
                    pos,
                    tile_rect,
                    ctx.grid_base,
                    ctx.meta_by_id,
                    now,
                );
                let snap = self.build_drag_snapshot();
                let out = session.update(pos, now, &snap);
                self.apply_drag_output(&mut session, out, env, now);
                self.drag_session = Some(session);
            }
            PendingPress::Folder {
                item_id,
                folder_id,
                tile_rect,
                ..
            } => {
                let Some(item) = self.find_item_anywhere(&item_id) else {
                    return;
                };
                self.drag_entry_snapshot = Some(AppEntry::App(item));
                let ctx = self.collect_drag_context();
                let folder_base = ctx
                    .open_folder
                    .filter(|(fid, _)| fid == &folder_id)
                    .map(|(_, items)| items)
                    .unwrap_or_default();
                let mut session = DragSession::new_folder_drag(
                    item_id,
                    folder_id,
                    pos,
                    tile_rect,
                    folder_base,
                    ctx.grid_base,
                    ctx.meta_by_id,
                    now,
                );
                let snap = self.build_drag_snapshot();
                let out = session.update(pos, now, &snap);
                self.apply_drag_output(&mut session, out, env, now);
                self.drag_session = Some(session);
            }
        }
    }

    pub(super) fn apply_drag_output(
        &mut self,
        session: &mut DragSession,
        out: DragOutput,
        env: &HostUiEnv,
        now: Instant,
    ) {
        if out.grid_scroll_delta.abs() > 0.001 {
            self.grid_scroll.scroll_by_immediate(out.grid_scroll_delta);
        }
        if out.category_scroll_delta.abs() > 0.001 {
            self.category_pan.scroll_x = (self.category_pan.scroll_x + out.category_scroll_delta)
                .clamp(0.0, self.category_pan.max_scroll_x);
        }
        if out.folder_scroll_delta.abs() > 0.001 {
            self.folder
                .scroll
                .scroll_by_immediate(out.folder_scroll_delta);
        }

        if let Some(tid) = &out.merge_target_id
            && let Some(meta) = session.entry_meta(tid)
        {
            let name = meta.name.clone();
            self.merge_morph.set_target(
                Some((tid, &name)),
                &self.config.animation_mode,
                env.system_animations,
                now,
            );
        } else {
            self.merge_morph.set_target(
                None,
                &self.config.animation_mode,
                env.system_animations,
                now,
            );
        }

        for act in out.actions {
            match act {
                DragAction::FlashStatus(msg) => {
                    self.flash_status(msg);
                }
                DragAction::CloseFolderNow => {
                    self.folder.close_now();
                    self.folder_motion.clear();
                }
                DragAction::CloseFolder => {
                    self.folder.start_close(
                        &self.config.animation_mode,
                        env.system_animations,
                        now,
                    );
                    self.folder_motion.clear();
                }
                DragAction::SwitchCategory(next_cat_id) => {
                    if self.folder.is_open_or_animating() {
                        self.folder.close_now();
                    }
                    self.select_category(next_cat_id, env.system_dark, env.system_animations, now);
                    self.grid_motion.clear();
                    self.folder_motion.clear();
                    self.merge_morph.clear_immediate();
                    let ctx = self.collect_drag_context();
                    session.on_category_switched(ctx.grid_base, ctx.meta_by_id);
                }
                DragAction::OpenFolder {
                    folder_id,
                    origin_tile_rect,
                    origin_icon_box,
                } => {
                    self.open_folder_by_id(&folder_id, origin_tile_rect, origin_icon_box, env, now);
                    let item_ids = match self.find_entry_by_id(&folder_id) {
                        Some(AppEntry::Folder(f)) => f.items.iter().map(|i| i.id.clone()).collect(),
                        _ => Vec::new(),
                    };
                    self.folder_motion.clear();
                    session.on_folder_opened(folder_id, item_ids);
                }
                DragAction::PromoteToMainGrid { .. } => {
                    self.folder_motion.clear();
                }
            }
        }
    }

    fn commit_internal_drag(&mut self, env: &HostUiEnv, now: Instant) {
        let Some(session) = self.drag_session.take() else {
            return;
        };
        let dragged_entry = self.drag_entry_snapshot.take();
        self.merge_morph.clear_immediate();
        self.drag_loc_map.clear();

        let ghost_from = session.ghost_center().unwrap_or(session.last_pointer());
        let drop_target = session.drop_target().cloned();
        let origin_rect = session.origin_tile_rect();
        let was_folder_internal = matches!(session.source(), DragSource::InternalFolder { .. });
        let (dragged_id, origin_folder_id) = match session.source() {
            DragSource::InternalGrid {
                entry_id,
                origin_folder_id,
                ..
            } => (entry_id.clone(), origin_folder_id.clone()),
            DragSource::InternalFolder { item_id, folder_id } => {
                (item_id.clone(), Some(folder_id.clone()))
            }
            DragSource::External => return,
        };

        let reopen_folder_id = if !self.folder.is_closing() {
            self.folder.folder_id.clone()
        } else {
            None
        };
        if reopen_folder_id.is_some() {
            self.folder.settle_for_drop();
        }

        let origin_folder_snap = origin_folder_id
            .as_deref()
            .and_then(|fid| self.find_entry_by_id(fid))
            .and_then(|e| e.as_folder().cloned());

        let mut changed = false;
        let mut dest_folder_id: Option<String> = None;
        let mut collapsed_list: Vec<Collapsed> = Vec::new();
        let mut moved_to_other_category = false;
        let category_end_id = match &drop_target {
            Some(DropTarget::CategoryEnd { category_id }) => Some(category_id.clone()),
            _ => None,
        };

        match drop_target {
            Some(DropTarget::IntoFolder { folder_id, index }) => {
                if let Some(collapsed) =
                    into_folder(&mut self.config, &dragged_id, &folder_id, index)
                {
                    changed = true;
                    dest_folder_id = Some(folder_id);
                    collapsed_list = collapsed;
                } else {
                    let name = dragged_entry.as_ref().and_then(|e| e.name()).unwrap_or("");
                    self.flash_status(format!("“{name}” 已在文件夹中，未重复添加"));
                }
            }
            Some(DropTarget::MergeNewFolder { target_item_id }) => {
                if let Some(outcome) =
                    merge_into_new_folder(&mut self.config, &dragged_id, &target_item_id)
                {
                    changed = true;
                    dest_folder_id = Some(outcome.folder_id);
                    collapsed_list = outcome.collapsed;
                }
            }
            Some(DropTarget::CategoryEnd { ref category_id }) => {
                let dest_len = self
                    .config
                    .categories
                    .iter()
                    .find(|c| c.id == *category_id)
                    .map_or(0, |c| c.visible_entries().count());
                if let Some(collapsed) =
                    into_category(&mut self.config, &dragged_id, category_id, dest_len, None)
                {
                    changed = true;
                    collapsed_list = collapsed;
                    moved_to_other_category =
                        self.active_category_id.as_deref() != Some(category_id.as_str());
                }
            }
            Some(DropTarget::GridSlot { index }) => {
                let target_cat_id = if let Some(cid) = &self.active_category_id {
                    cid.clone()
                } else if let Some(c) = owner(&self.config, &dragged_id) {
                    c.id.clone()
                } else {
                    let c_idx = resolve_import_category_index(&mut self.config, None);
                    self.config.categories[c_idx].id.clone()
                };
                if self.active_category_id.is_none() {
                    normalize_order(&mut self.config);
                    let cat_entry_ids: Vec<String> = self
                        .config
                        .categories
                        .iter()
                        .find(|c| c.id == target_cat_id)
                        .map(|cat| {
                            cat.visible_entries()
                                .filter_map(|e| e.id().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    let cat_idx = super::super::super::drag::compute_all_view_category_index(
                        &self.config.global_order,
                        &cat_entry_ids,
                        index,
                    );
                    if let Some(collapsed) = into_category(
                        &mut self.config,
                        &dragged_id,
                        &target_cat_id,
                        cat_idx,
                        Some(index),
                    ) {
                        changed = true;
                        collapsed_list = collapsed;
                    }
                } else if let Some(collapsed) =
                    into_category(&mut self.config, &dragged_id, &target_cat_id, index, None)
                {
                    changed = true;
                    collapsed_list = collapsed;
                }
            }
            None => {}
        }

        if changed {
            self.config_dirty = true;
            self.invalidate_entry_cache();
            self.grid_motion.clear();
            self.folder_motion.clear();

            for col in &collapsed_list {
                if self.folder.folder_id.as_deref() == Some(col.folder_id.as_str()) {
                    self.folder.close_now();
                }
                if let Some(snap) = origin_folder_snap
                    .as_ref()
                    .filter(|f| f.id == col.folder_id)
                {
                    self.start_folder_collapse_anim(
                        snap,
                        &col.remaining_item_id,
                        env.system_animations,
                        now,
                    );
                }
            }
            if let Some(open_fid) = &reopen_folder_id {
                let exists = self
                    .find_entry_by_id(open_fid)
                    .is_some_and(|e| matches!(e, AppEntry::Folder(f) if f.items.len() > 1));
                if !exists {
                    self.folder.close_now();
                }
            }
        }

        // Launch DragArrivalMotion to final landing location (or back to origin if unchanged).
        if let Some(entry) = dragged_entry {
            let (target_id, to_center, entering_folder, is_folder_tile) =
                if changed && let Some(dfid) = &dest_folder_id {
                    if self.folder.is_open_or_animating()
                        && !self.folder.is_closing()
                        && self.folder.folder_id.as_deref() == Some(dfid.as_str())
                        && let Some(pos) = self.folder_item_center(dfid, &dragged_id)
                    {
                        (dragged_id.clone(), pos, false, true)
                    } else if let Some(pos) = self.grid_entry_center_by_id(dfid) {
                        (dfid.clone(), pos, true, false)
                    } else {
                        (dragged_id.clone(), origin_rect.center(), false, false)
                    }
                } else if changed && moved_to_other_category {
                    if let Some(tab_pos) = self
                        .last_tab_rects
                        .iter()
                        .find(|(cid, _, _, _)| {
                            category_end_id
                                .as_deref()
                                .is_some_and(|id| cid.as_deref() == Some(id))
                        })
                        .map(|(_, r, _, _)| r.center())
                    {
                        (dragged_id.clone(), tab_pos, true, false)
                    } else {
                        return;
                    }
                } else if !changed
                    && was_folder_internal
                    && let Some(orig_fid) = &origin_folder_id
                    && self.folder.is_open_or_animating()
                    && !self.folder.is_closing()
                    && let Some(pos) = self.folder_item_center(orig_fid, &dragged_id)
                {
                    (dragged_id.clone(), pos, false, true)
                } else if let Some(pos) = self.grid_entry_center_by_id(&dragged_id) {
                    (dragged_id.clone(), pos, false, false)
                } else if let Some(orig_fid) = &origin_folder_id
                    && let Some(pos) = self.grid_entry_center_by_id(orig_fid)
                {
                    (orig_fid.clone(), pos, true, false)
                } else {
                    (
                        dragged_id.clone(),
                        origin_rect.center(),
                        false,
                        was_folder_internal,
                    )
                };

            self.arrival_anim = DragArrivalMotion::start(
                target_id,
                ghost_from,
                to_center,
                entering_folder,
                &self.config.animation_mode,
                env.system_animations,
                now,
            )
            .map(|m| (m, entry, is_folder_tile));
        }
    }

    pub fn cancel_drag(&mut self, env: &HostUiEnv, now: Instant) {
        self.pending_press = None;
        let Some(session) = self.drag_session.take() else {
            return;
        };
        let dragged_entry = self.drag_entry_snapshot.take();
        self.merge_morph.clear_immediate();
        self.drag_loc_map.clear();

        if session.is_external() {
            return;
        }
        let ghost_from = session.ghost_center().unwrap_or(session.last_pointer());
        let (dragged_id, origin_folder_id, was_folder) = match session.source() {
            DragSource::InternalGrid {
                entry_id,
                origin_folder_id,
                ..
            } => (entry_id.clone(), origin_folder_id.clone(), false),
            DragSource::InternalFolder { item_id, folder_id } => {
                (item_id.clone(), Some(folder_id.clone()), true)
            }
            DragSource::External => return,
        };

        if let Some(entry) = dragged_entry {
            let (target_id, to_center, entering_folder, is_folder_tile) = if was_folder
                && let Some(fid) = &origin_folder_id
                && self.folder.is_open_or_animating()
                && !self.folder.is_closing()
                && let Some(pos) = self.folder_item_center(fid, &dragged_id)
            {
                (dragged_id, pos, false, true)
            } else if let Some(pos) = self.grid_entry_center_by_id(&dragged_id) {
                (dragged_id, pos, false, false)
            } else if let Some(fid) = &origin_folder_id
                && let Some(pos) = self.grid_entry_center_by_id(fid)
            {
                (fid.clone(), pos, true, false)
            } else {
                (
                    dragged_id,
                    session.origin_tile_rect().center(),
                    false,
                    was_folder,
                )
            };
            self.arrival_anim = DragArrivalMotion::start(
                target_id,
                ghost_from,
                to_center,
                entering_folder,
                &self.config.animation_mode,
                env.system_animations,
                now,
            )
            .map(|m| (m, entry, is_folder_tile));
        }
    }

    pub fn cancel_drag_now(&mut self) {
        self.pending_press = None;
        self.drag_session = None;
        self.drag_entry_snapshot = None;
        self.drag_loc_map.clear();
        self.grid_motion.clear();
        self.folder_motion.clear();
        self.merge_morph.clear_immediate();
        self.arrival_anim = None;
        self.collapse_anims.clear();
    }

    pub(super) fn find_parent_folder_snapshot(&self, item_id: &str) -> Option<AppFolder> {
        for cat in &self.config.categories {
            for entry in &cat.entries {
                if let AppEntry::Folder(folder) = entry
                    && folder.items.iter().any(|i| i.id == item_id)
                {
                    return Some(folder.clone());
                }
            }
        }
        None
    }

    pub(super) fn start_folder_collapse_anim(
        &mut self,
        snapshot_folder: &AppFolder,
        remaining_item_id: &str,
        sys_anim: bool,
        now: Instant,
    ) {
        let Some(rem_item) = snapshot_folder
            .items
            .iter()
            .find(|i| i.id == remaining_item_id)
            .cloned()
        else {
            return;
        };
        if let Some(motion) = FolderCollapseMotion::start(
            remaining_item_id.to_string(),
            &self.config.animation_mode,
            sys_anim,
            now,
        ) {
            self.collapse_anims
                .push((motion, snapshot_folder.clone(), rem_item));
        }
    }

    pub(super) fn render_drag_foreground_layers(
        &mut self,
        ui: &egui::Ui,
        profile: &ThemeProfile,
        style: &ResolvedStyle,
        opacity: f32,
        icon_loader: &mut IconLoader,
    ) {
        let metrics = IconMetrics::from_icon_size(&self.config.icon_size);
        let tex_px = metrics.target_texture_px(ui.ctx().pixels_per_point());
        let fg_painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            ui.make_persistent_id("lp_drag_foreground_layer"),
        ));

        if let Some((motion, entry, is_folder_tile)) = &self.arrival_anim {
            let base_size = if *is_folder_tile {
                Vec2::new(FOLDER_TILE_W, FOLDER_TILE_H)
            } else {
                Vec2::new(metrics.tile_width, metrics.tile_height)
            };
            let rect =
                Rect::from_center_size(motion.current_center, base_size * motion.current_scale);
            let tile_metrics = if *is_folder_tile {
                IconMetrics {
                    icon_box: 50.0,
                    tile_width: FOLDER_TILE_W,
                    tile_height: FOLDER_TILE_H,
                    thumb_cell: 25.0,
                    thumb_inner: 21.0,
                }
            } else {
                metrics
            };
            paint_entry_tile_visual(
                ui.ctx(),
                &fg_painter,
                entry,
                rect,
                1.0,
                opacity * motion.current_opacity,
                tile_metrics,
                tex_px,
                profile,
                style,
                icon_loader,
            );
        }

        if let Some(session) = &self.drag_session
            && !session.is_external()
            && let Some(center) = session.ghost_center()
            && let Some(entry) = &self.drag_entry_snapshot
        {
            let is_folder_tile = matches!(session.source(), DragSource::InternalFolder { .. });
            let (base_size, tile_metrics) = if is_folder_tile {
                (
                    Vec2::new(FOLDER_TILE_W, FOLDER_TILE_H),
                    IconMetrics {
                        icon_box: 50.0,
                        tile_width: FOLDER_TILE_W,
                        tile_height: FOLDER_TILE_H,
                        thumb_cell: 25.0,
                        thumb_inner: 21.0,
                    },
                )
            } else {
                (Vec2::new(metrics.tile_width, metrics.tile_height), metrics)
            };
            let ghost_alpha = if self.merge_morph.active_target_id.is_some() {
                0.72
            } else {
                0.94
            };
            let rect = Rect::from_center_size(center, base_size);
            paint_entry_tile_visual(
                ui.ctx(),
                &fg_painter,
                entry,
                rect,
                1.0,
                opacity * ghost_alpha,
                tile_metrics,
                tex_px,
                profile,
                style,
                icon_loader,
            );
        }
    }
}
