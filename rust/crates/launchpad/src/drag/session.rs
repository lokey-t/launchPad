use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{Pos2, Rect, Vec2};

use super::geometry::{
    BASE_FRAME_MS, DragAction, DragEntryMeta, DragOutput, DragSnapshot, DragSource, DropTarget,
    edge_scroll_x, edge_scroll_y, folder_insertion_index_at, format_hover_seconds, is_merge_zone,
};
use crate::grid::{insertion_index_at, tile_hit_test, tile_rect};

const MERGE_DWELL_MS: f64 = 400.0;

pub struct DragSession {
    source: DragSource,
    origin_tile_rect: Rect,
    meta_by_id: HashMap<String, DragEntryMeta>,

    grid_base_order: Vec<String>,
    grid_original_index: Option<usize>,
    grid_preview_order: Option<Vec<String>>,
    grid_preview_drag_slot: Option<usize>,

    folder_id: Option<String>,
    folder_base_order: Vec<String>,
    folder_original_index: Option<usize>,
    folder_preview_order: Option<Vec<String>>,
    folder_preview_drag_slot: Option<usize>,

    last_pointer: Pos2,
    last_update_at: Option<Instant>,
    ghost_center: Option<Pos2>,

    dwell_tab: Option<Option<String>>,
    tab_dwell_start: Option<Instant>,
    dwell_entry: Option<String>,
    entry_dwell_start: Option<Instant>,
    was_in_merge_zone: bool,
    drag_entered_folder: bool,

    drop_target: Option<DropTarget>,
    hovered_tab: Option<Option<String>>,
    merge_target_id: Option<String>,
    grid_insert_hint_index: Option<usize>,
    folder_insert_hint_index: Option<usize>,
}

impl DragSession {
    pub fn new_grid_drag(
        entry_id: String,
        is_folder: bool,
        start_pos: Pos2,
        origin_tile_rect: Rect,
        grid_base_order: Vec<String>,
        meta_by_id: HashMap<String, DragEntryMeta>,
        now: Instant,
    ) -> Self {
        let orig = grid_base_order.iter().position(|id| id == &entry_id);
        let preview = Some(grid_base_order.clone());
        Self {
            source: DragSource::InternalGrid {
                entry_id,
                is_folder,
                origin_folder_id: None,
            },
            origin_tile_rect,
            meta_by_id,
            grid_base_order,
            grid_original_index: orig,
            grid_preview_order: preview,
            grid_preview_drag_slot: orig,
            folder_id: None,
            folder_base_order: Vec::new(),
            folder_original_index: None,
            folder_preview_order: None,
            folder_preview_drag_slot: None,
            last_pointer: start_pos,
            last_update_at: Some(now),
            ghost_center: Some(start_pos),
            dwell_tab: None,
            tab_dwell_start: None,
            dwell_entry: None,
            entry_dwell_start: None,
            was_in_merge_zone: false,
            drag_entered_folder: false,
            drop_target: None,
            hovered_tab: None,
            merge_target_id: None,
            grid_insert_hint_index: None,
            folder_insert_hint_index: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_folder_drag(
        item_id: String,
        folder_id: String,
        start_pos: Pos2,
        origin_tile_rect: Rect,
        folder_base_order: Vec<String>,
        grid_base_order: Vec<String>,
        meta_by_id: HashMap<String, DragEntryMeta>,
        now: Instant,
    ) -> Self {
        let folder_orig = folder_base_order.iter().position(|id| id == &item_id);
        let preview = Some(folder_base_order.clone());
        Self {
            source: DragSource::InternalFolder {
                item_id,
                folder_id: folder_id.clone(),
            },
            origin_tile_rect,
            meta_by_id,
            grid_base_order,
            grid_original_index: None,
            grid_preview_order: None,
            grid_preview_drag_slot: None,
            folder_id: Some(folder_id),
            folder_base_order,
            folder_original_index: folder_orig,
            folder_preview_order: preview,
            folder_preview_drag_slot: folder_orig,
            last_pointer: start_pos,
            last_update_at: Some(now),
            ghost_center: Some(start_pos),
            dwell_tab: None,
            tab_dwell_start: None,
            dwell_entry: None,
            entry_dwell_start: None,
            was_in_merge_zone: false,
            drag_entered_folder: true,
            drop_target: None,
            hovered_tab: None,
            merge_target_id: None,
            grid_insert_hint_index: None,
            folder_insert_hint_index: None,
        }
    }

    pub fn new_external_drag(
        start_pos: Pos2,
        grid_base_order: Vec<String>,
        open_folder: Option<(String, Vec<String>)>,
        meta_by_id: HashMap<String, DragEntryMeta>,
        now: Instant,
    ) -> Self {
        let (folder_id, folder_base_order) = match open_folder {
            Some((fid, items)) => (Some(fid), items),
            None => (None, Vec::new()),
        };
        Self {
            source: DragSource::External,
            origin_tile_rect: Rect::ZERO,
            meta_by_id,
            grid_base_order,
            grid_original_index: None,
            grid_preview_order: None,
            grid_preview_drag_slot: None,
            folder_id,
            folder_base_order,
            folder_original_index: None,
            folder_preview_order: None,
            folder_preview_drag_slot: None,
            last_pointer: start_pos,
            last_update_at: Some(now),
            ghost_center: None,
            dwell_tab: None,
            tab_dwell_start: None,
            dwell_entry: None,
            entry_dwell_start: None,
            was_in_merge_zone: false,
            drag_entered_folder: false,
            drop_target: None,
            hovered_tab: None,
            merge_target_id: None,
            grid_insert_hint_index: None,
            folder_insert_hint_index: None,
        }
    }

    pub fn source(&self) -> &DragSource {
        &self.source
    }

    pub fn is_external(&self) -> bool {
        matches!(self.source, DragSource::External)
    }

    pub fn dragged_id(&self) -> Option<&str> {
        match &self.source {
            DragSource::InternalGrid { entry_id, .. } => Some(entry_id.as_str()),
            DragSource::InternalFolder { item_id, .. } => Some(item_id.as_str()),
            DragSource::External => None,
        }
    }

    pub fn is_dragged_folder(&self) -> bool {
        matches!(
            self.source,
            DragSource::InternalGrid {
                is_folder: true,
                ..
            }
        )
    }

    pub fn is_dragged_app(&self) -> bool {
        matches!(
            self.source,
            DragSource::InternalGrid {
                is_folder: false,
                ..
            } | DragSource::InternalFolder { .. }
        )
    }

    pub fn origin_tile_rect(&self) -> Rect {
        self.origin_tile_rect
    }

    pub fn last_pointer(&self) -> Pos2 {
        self.last_pointer
    }

    pub fn ghost_center(&self) -> Option<Pos2> {
        self.ghost_center
    }

    pub fn drop_target(&self) -> Option<&DropTarget> {
        self.drop_target.as_ref()
    }

    pub fn hovered_tab(&self) -> Option<&Option<String>> {
        self.hovered_tab.as_ref()
    }

    pub fn merge_target_id(&self) -> Option<&str> {
        self.merge_target_id.as_deref()
    }

    pub fn grid_insert_hint_index(&self) -> Option<usize> {
        self.grid_insert_hint_index
    }

    pub fn folder_insert_hint_index(&self) -> Option<usize> {
        self.folder_insert_hint_index
    }

    pub fn grid_preview_order(&self) -> &[String] {
        self.grid_preview_order
            .as_deref()
            .unwrap_or(&self.grid_base_order)
    }

    pub fn folder_preview_order(&self) -> &[String] {
        self.folder_preview_order
            .as_deref()
            .unwrap_or(&self.folder_base_order)
    }

    pub fn entry_meta(&self, id: &str) -> Option<&DragEntryMeta> {
        self.meta_by_id.get(id)
    }

    pub fn next_dwell_deadline(
        &self,
        category_hover_secs: f64,
        folder_hover_secs: f64,
    ) -> Option<Instant> {
        if self.dwell_tab.is_some()
            && let Some(start) = self.tab_dwell_start
        {
            return Some(start + Duration::from_secs_f64(category_hover_secs.max(0.1)));
        }
        if self.was_in_merge_zone
            && let Some(target_id) = &self.dwell_entry
            && let Some(start) = self.entry_dwell_start
            && let Some(meta) = self.meta_by_id.get(target_id)
        {
            if meta.is_folder && !self.is_dragged_folder() {
                return Some(start + Duration::from_secs_f64(folder_hover_secs.max(0.1)));
            }
            if !meta.is_folder && self.is_dragged_app() && self.merge_target_id.is_none() {
                return Some(start + Duration::from_millis(MERGE_DWELL_MS as u64));
            }
        }
        None
    }

    pub fn on_category_switched(
        &mut self,
        new_base_order: Vec<String>,
        meta_by_id: HashMap<String, DragEntryMeta>,
    ) {
        self.grid_original_index = self
            .dragged_id()
            .and_then(|did| new_base_order.iter().position(|id| id == did));
        self.grid_base_order = new_base_order;
        self.grid_preview_order = None;
        self.grid_preview_drag_slot = None;
        self.meta_by_id.extend(meta_by_id);
        self.folder_id = None;
        self.folder_base_order.clear();
        self.folder_original_index = None;
        self.folder_preview_order = None;
        self.folder_preview_drag_slot = None;
        self.drag_entered_folder = false;
    }

    pub fn on_folder_opened(&mut self, folder_id: String, items_order: Vec<String>) {
        self.folder_original_index = self
            .dragged_id()
            .and_then(|did| items_order.iter().position(|id| id == did));
        self.folder_id = Some(folder_id);
        self.folder_base_order = items_order;
        self.folder_preview_order = None;
        self.folder_preview_drag_slot = None;
        self.drag_entered_folder = false;
    }

    pub fn tick(&mut self, now: Instant, snapshot: &DragSnapshot) -> DragOutput {
        self.update(self.last_pointer, now, snapshot)
    }

    pub fn update(&mut self, pointer: Pos2, now: Instant, snapshot: &DragSnapshot) -> DragOutput {
        let dt_ms = self.last_update_at.map_or(BASE_FRAME_MS, |prev| {
            now.saturating_duration_since(prev).as_secs_f32() * 1000.0
        });
        let scroll_factor = (dt_ms / BASE_FRAME_MS).clamp(0.0, 3.0);
        self.last_update_at = Some(now);
        self.last_pointer = pointer;

        self.drop_target = None;
        self.hovered_tab = None;
        self.merge_target_id = None;
        self.grid_insert_hint_index = None;
        self.folder_insert_hint_index = None;
        let was_in_merge = self.was_in_merge_zone;
        self.was_in_merge_zone = false;
        if !self.is_external() {
            self.ghost_center = Some(pointer);
        }

        let mut actions = Vec::new();
        let mut grid_scroll = 0.0_f32;
        let mut cat_scroll = 0.0_f32;
        let mut folder_scroll = 0.0_f32;

        // 1. Folder-internal drag: either reorder inside folder card or promote out to main grid.
        let mut just_promoted = false;
        if let DragSource::InternalFolder { item_id, folder_id } = self.source.clone() {
            if let Some(folder) = &snapshot.folder
                && !folder.is_closing
                && folder.card_rect.contains(pointer)
            {
                let count = self.folder_preview_order().len();
                let local = Pos2::new(
                    pointer.x - folder.content_origin.x,
                    pointer.y - folder.content_origin.y,
                );
                let ins_idx =
                    folder_insertion_index_at(local, folder.columns, folder.cell_size, count);
                let drop_idx = self.preview_folder_placement(&item_id, ins_idx);
                self.drop_target = Some(DropTarget::IntoFolder {
                    folder_id,
                    index: drop_idx,
                });
                folder_scroll = edge_scroll_y(pointer.y, folder.scroll_rect, scroll_factor);
                return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
            }

            // Pointer exited FolderCard -> promote to main grid drag!
            self.reset_folder_preview();
            self.drag_entered_folder = false;
            self.source = DragSource::InternalGrid {
                entry_id: item_id.clone(),
                is_folder: false,
                origin_folder_id: Some(folder_id.clone()),
            };
            self.grid_original_index = None;
            self.grid_preview_order = Some(self.grid_base_order.clone());
            self.grid_preview_drag_slot = None;
            actions.push(DragAction::PromoteToMainGrid {
                item_id,
                origin_folder_id: folder_id,
            });
            if snapshot.folder.is_some() {
                actions.push(DragAction::CloseFolder);
            }
            just_promoted = true;
        }

        // 2. Category strip edge auto-scroll & category tab hover/drop.
        if let Some(strip_rect) = snapshot.strip_rect
            && strip_rect.contains(pointer)
        {
            cat_scroll = edge_scroll_x(pointer.x, strip_rect, scroll_factor);
            // Keep the proxy below the strip. Hit testing continues to use the actual pointer.
            let half_height = self.origin_tile_rect().height() * 0.5;
            if let Some(center) = &mut self.ghost_center {
                center.y = strip_rect.bottom() + half_height + 4.;
            }
            if let Some(tab) = snapshot.tabs.iter().find(|t| t.rect.contains(pointer)) {
                self.reset_folder_preview();
                self.remove_grid_placeholder();
                self.hovered_tab = Some(tab.category_id.clone());

                if tab.category_id != snapshot.active_category_id {
                    self.dwell_entry = None;
                    self.entry_dwell_start = None;
                    if let Some(cat_id) = &tab.category_id {
                        self.drop_target = Some(DropTarget::CategoryEnd {
                            category_id: cat_id.clone(),
                        });
                    }
                    if self.dwell_tab.as_ref() != Some(&tab.category_id) {
                        self.dwell_tab = Some(tab.category_id.clone());
                        self.tab_dwell_start = Some(now);
                        actions.push(DragAction::FlashStatus(format!(
                            "停留 {} 秒切换到“{}”",
                            format_hover_seconds(snapshot.category_hover_seconds),
                            tab.name
                        )));
                    } else if let Some(started) = self.tab_dwell_start
                        && now.saturating_duration_since(started).as_secs_f64()
                            >= snapshot.category_hover_seconds
                    {
                        if snapshot.folder.is_some() {
                            actions.push(DragAction::CloseFolderNow);
                        }
                        actions.push(DragAction::SwitchCategory(tab.category_id.clone()));
                        self.dwell_tab = None;
                        self.tab_dwell_start = None;
                        actions.push(DragAction::FlashStatus(
                            "已切换分类，移动到目标位置后松开".to_string(),
                        ));
                    }
                    return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
                }

                // Hovering active tab
                self.dwell_tab = None;
                self.tab_dwell_start = None;
                if let Some(cat_id) = &tab.category_id {
                    self.drop_target = Some(DropTarget::CategoryEnd {
                        category_id: cat_id.clone(),
                    });
                }
                return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
            }
        }
        self.dwell_tab = None;
        self.tab_dwell_start = None;

        // 3. Open folder overlay (when open and not closing).
        if let Some(folder) = &snapshot.folder
            && !folder.is_closing
            && !just_promoted
        {
            self.dwell_entry = None;
            self.entry_dwell_start = None;
            if self.folder_id.as_deref() != Some(folder.folder_id.as_str()) {
                self.folder_id = Some(folder.folder_id.clone());
            }
            if folder.card_rect.contains(pointer) {
                self.drag_entered_folder = true;
                if self.is_dragged_folder() {
                    return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
                }
                if folder.is_morphing {
                    let count = self.folder_base_order.len();
                    self.drop_target = Some(DropTarget::IntoFolder {
                        folder_id: folder.folder_id.clone(),
                        index: count,
                    });
                } else if self.is_external() {
                    let count = self.folder_base_order.len();
                    let local = Pos2::new(
                        pointer.x - folder.content_origin.x,
                        pointer.y - folder.content_origin.y,
                    );
                    let ins_idx =
                        folder_insertion_index_at(local, folder.columns, folder.cell_size, count);
                    self.reset_folder_preview();
                    self.folder_insert_hint_index = Some(ins_idx);
                    self.drop_target = Some(DropTarget::IntoFolder {
                        folder_id: folder.folder_id.clone(),
                        index: ins_idx,
                    });
                } else if let Some(dragged_id) = self.dragged_id().map(str::to_string) {
                    let cur_len = self.folder_preview_order().len();
                    let local = Pos2::new(
                        pointer.x - folder.content_origin.x,
                        pointer.y - folder.content_origin.y,
                    );
                    let ins_idx =
                        folder_insertion_index_at(local, folder.columns, folder.cell_size, cur_len);
                    let drop_idx = self.preview_folder_placement(&dragged_id, ins_idx);
                    self.drop_target = Some(DropTarget::IntoFolder {
                        folder_id: folder.folder_id.clone(),
                        index: drop_idx,
                    });
                }
                folder_scroll = edge_scroll_y(pointer.y, folder.scroll_rect, scroll_factor);
                return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
            } else if self.drag_entered_folder {
                self.reset_folder_preview();
                actions.push(DragAction::CloseFolder);
                self.drag_entered_folder = false;
            }
            return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
        }

        // 4. Main grid area.
        let Some(grid) = &snapshot.grid else {
            self.dwell_entry = None;
            self.entry_dwell_start = None;
            self.remove_grid_placeholder();
            return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
        };
        if !grid.viewport.contains(pointer) {
            self.dwell_entry = None;
            self.entry_dwell_start = None;
            self.remove_grid_placeholder();
            return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
        }

        grid_scroll = edge_scroll_y(pointer.y, grid.viewport, scroll_factor);

        let local = Pos2::new(pointer.x - grid.origin.x, pointer.y - grid.origin.y);
        let current_len = self.grid_preview_order().len();
        let hit_idx = tile_hit_test(local, grid.layout, current_len);
        let hit_id = hit_idx.and_then(|i| self.grid_preview_order().get(i).cloned());

        // Hovering own placeholder slot -> keep current placement stably.
        if let (Some(did), Some(hid), Some(slot)) = (self.dragged_id(), hit_id.as_deref(), hit_idx)
            && did == hid
            && self.grid_preview_order.is_some()
        {
            let drop_idx =
                slot + usize::from(self.grid_original_index.is_some_and(|orig| orig <= slot));
            self.drop_target = Some(DropTarget::GridSlot { index: drop_idx });
            self.dwell_entry = None;
            self.entry_dwell_start = None;
            return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
        }

        let target_id = hit_id.filter(|id| Some(id.as_str()) != self.dragged_id());
        if self.dwell_entry != target_id {
            self.dwell_entry = target_id.clone();
            self.entry_dwell_start = target_id.as_ref().map(|_| now);
        }

        let ins_idx = insertion_index_at(local, grid.layout, current_len);
        let center_tile = hit_idx.zip(target_id.as_ref()).and_then(|(idx, tid)| {
            let tr = tile_rect(
                idx,
                grid.layout.columns,
                grid.layout.tile_width,
                grid.layout.tile_height,
                grid.origin,
            );
            is_merge_zone(pointer.x, tr).then_some((tid.as_str(), tr))
        });

        if let Some((tid, tr)) = center_tile
            && let Some(meta) = self.meta_by_id.get(tid).cloned()
        {
            self.was_in_merge_zone = true;
            if !was_in_merge {
                self.entry_dwell_start = Some(now);
            }
            if meta.is_folder && !self.is_dragged_folder() {
                self.drop_target = Some(DropTarget::IntoFolder {
                    folder_id: meta.id.clone(),
                    index: meta.folder_item_count,
                });
                if let Some(started) = self.entry_dwell_start
                    && now.saturating_duration_since(started).as_secs_f64()
                        >= snapshot.folder_hover_seconds
                    && snapshot.folder.is_none()
                {
                    let icon_box = Rect::from_center_size(
                        Pos2::new(tr.center().x, tr.top() + 8.0 + snapshot.icon_box_size * 0.5),
                        Vec2::splat(snapshot.icon_box_size),
                    );
                    self.drag_entered_folder = false;
                    actions.push(DragAction::OpenFolder {
                        folder_id: meta.id,
                        origin_tile_rect: tr,
                        origin_icon_box: icon_box,
                    });
                    actions.push(DragAction::FlashStatus(
                        "文件夹已展开，移动到插入位置后松开".to_string(),
                    ));
                }
                return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
            }

            if !meta.is_folder && self.is_dragged_app() {
                let dwell_ms = self.entry_dwell_start.map_or(0.0, |started| {
                    now.saturating_duration_since(started).as_secs_f64() * 1000.0
                });
                if dwell_ms >= MERGE_DWELL_MS {
                    self.drop_target = Some(DropTarget::MergeNewFolder {
                        target_item_id: meta.id.clone(),
                    });
                    self.merge_target_id = Some(meta.id);
                    return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
                }
                // Inside center merge zone before 400ms: freeze grid displacement so target stays steady.
                self.drop_target = Some(DropTarget::GridSlot { index: ins_idx });
                return self.build_output(grid_scroll, cat_scroll, folder_scroll, actions);
            }
        }

        // Not in an active merge zone: reset dwell start so dwell timer only counts inside center zone.
        if center_tile.is_none() {
            self.entry_dwell_start = target_id.as_ref().map(|_| now);
        }

        if self.is_external() {
            self.grid_insert_hint_index = Some(ins_idx);
            self.drop_target = Some(DropTarget::GridSlot { index: ins_idx });
        } else {
            let drop_idx = self.preview_grid_placement(ins_idx);
            self.drop_target = Some(DropTarget::GridSlot { index: drop_idx });
        }

        self.build_output(grid_scroll, cat_scroll, folder_scroll, actions)
    }

    fn build_output(
        &self,
        grid_scroll_delta: f32,
        category_scroll_delta: f32,
        folder_scroll_delta: f32,
        actions: Vec<DragAction>,
    ) -> DragOutput {
        let needs_repaint = !actions.is_empty()
            || grid_scroll_delta.abs() > 0.001
            || category_scroll_delta.abs() > 0.001
            || folder_scroll_delta.abs() > 0.001;
        DragOutput {
            active: true,
            ghost_center: self.ghost_center,
            drop_target: self.drop_target.clone(),
            hovered_tab: self.hovered_tab.clone(),
            dwell_tab: self.dwell_tab.clone(),
            merge_target_id: self.merge_target_id.clone(),
            grid_insert_hint_index: self.grid_insert_hint_index,
            folder_insert_hint_index: self.folder_insert_hint_index,
            grid_scroll_delta,
            category_scroll_delta,
            folder_scroll_delta,
            needs_repaint,
            actions,
        }
    }

    fn remove_grid_placeholder(&mut self) {
        let Some(did) = self.dragged_id().map(str::to_string) else {
            return;
        };
        if let Some(slot) = self.grid_preview_drag_slot.take()
            && let Some(preview) = &mut self.grid_preview_order
            && preview.get(slot).map(String::as_str) == Some(did.as_str())
        {
            preview.remove(slot);
            return;
        }
        if let Some(preview) = &mut self.grid_preview_order
            && let Some(pos) = preview.iter().position(|id| id == &did)
        {
            preview.remove(pos);
        }
        self.grid_preview_drag_slot = None;
    }

    fn preview_grid_placement(&mut self, insertion: usize) -> usize {
        let Some(did) = self.dragged_id().map(str::to_string) else {
            return insertion;
        };
        if self.grid_preview_order.is_none() {
            self.grid_preview_order = Some(self.grid_base_order.clone());
            self.grid_preview_drag_slot = self.grid_original_index;
        }
        let preview = self.grid_preview_order.as_mut().expect("initialized");
        let old = match self.grid_preview_drag_slot {
            Some(s) if preview.get(s).map(String::as_str) == Some(did.as_str()) => s,
            _ => {
                if let Some(pos) = preview.iter().position(|id| id == &did) {
                    pos
                } else {
                    let ins = insertion.min(preview.len());
                    preview.insert(ins, did.clone());
                    ins
                }
            }
        };
        let len = preview.len().max(1);
        let next = insertion
            .saturating_sub(usize::from(old < insertion))
            .min(len - 1);
        if old != next {
            let moved = preview.remove(old);
            preview.insert(next, moved);
        }
        self.grid_preview_drag_slot = Some(next);
        next + usize::from(self.grid_original_index.is_some_and(|orig| orig <= next))
    }

    fn reset_folder_preview(&mut self) {
        self.folder_preview_order = None;
        self.folder_preview_drag_slot = None;
    }

    fn preview_folder_placement(&mut self, dragged_id: &str, insertion: usize) -> usize {
        if self.folder_preview_order.is_none() {
            let mut list = self.folder_base_order.clone();
            if let Some(pos) = list.iter().position(|id| id == dragged_id) {
                self.folder_preview_drag_slot = Some(pos);
            } else {
                list.push(dragged_id.to_string());
                self.folder_preview_drag_slot = Some(list.len() - 1);
            }
            self.folder_preview_order = Some(list);
        }
        let preview = self.folder_preview_order.as_mut().expect("initialized");
        let old = match self.folder_preview_drag_slot {
            Some(s) if preview.get(s).map(String::as_str) == Some(dragged_id) => s,
            _ => {
                if let Some(pos) = preview.iter().position(|id| id == dragged_id) {
                    pos
                } else {
                    let ins = insertion.min(preview.len());
                    preview.insert(ins, dragged_id.to_string());
                    ins
                }
            }
        };
        let len = preview.len().max(1);
        let next = insertion
            .saturating_sub(usize::from(old < insertion))
            .min(len - 1);
        if old != next {
            let moved = preview.remove(old);
            preview.insert(next, moved);
        }
        self.folder_preview_drag_slot = Some(next);
        next + usize::from(self.folder_original_index.is_some_and(|orig| orig <= next))
    }
}
