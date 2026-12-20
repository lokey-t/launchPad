use std::collections::HashSet;

use egui::{Pos2, Rect, Vec2};

pub(crate) const GRID_EDGE_PX: f32 = 28.0;
pub(crate) const GRID_SCROLL_PX_PER_60HZ: f32 = 12.0;
pub(crate) const CAT_EDGE_PX: f32 = 22.0;
pub(crate) const CAT_SCROLL_PX_PER_60HZ: f32 = 8.0;
pub(crate) const BASE_FRAME_MS: f32 = 1000.0 / 60.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DragSource {
    InternalGrid {
        entry_id: String,
        is_folder: bool,
        origin_folder_id: Option<String>,
    },
    InternalFolder {
        item_id: String,
        folder_id: String,
    },
    External,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropTarget {
    GridSlot { index: usize },
    CategoryEnd { category_id: String },
    IntoFolder { folder_id: String, index: usize },
    MergeNewFolder { target_item_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DragEntryMeta {
    pub id: String,
    pub name: String,
    pub is_folder: bool,
    pub folder_item_count: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DragTabRect {
    pub category_id: Option<String>,
    pub name: String,
    pub rect: Rect,
}

#[derive(Debug, Clone)]
pub struct DragGridSnapshot {
    pub viewport: Rect,
    pub origin: Pos2,
    pub layout: crate::grid::GridLayout,
}

#[derive(Debug, Clone)]
pub struct DragFolderSnapshot {
    pub folder_id: String,
    pub is_closing: bool,
    pub is_morphing: bool,
    pub card_rect: Rect,
    pub scroll_rect: Rect,
    pub content_origin: Pos2,
    pub columns: usize,
    pub cell_size: Vec2,
    pub tile_size: Vec2,
}

#[derive(Debug, Clone)]
pub struct DragSnapshot {
    pub active_category_id: Option<String>,
    pub category_hover_seconds: f64,
    pub folder_hover_seconds: f64,
    pub strip_rect: Option<Rect>,
    pub tabs: Vec<DragTabRect>,
    pub grid: Option<DragGridSnapshot>,
    pub folder: Option<DragFolderSnapshot>,
    pub icon_box_size: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DragAction {
    FlashStatus(String),
    SwitchCategory(Option<String>),
    OpenFolder {
        folder_id: String,
        origin_tile_rect: Rect,
        origin_icon_box: Rect,
    },
    CloseFolder,
    CloseFolderNow,
    PromoteToMainGrid {
        item_id: String,
        origin_folder_id: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct DragOutput {
    pub active: bool,
    pub ghost_center: Option<Pos2>,
    pub drop_target: Option<DropTarget>,
    pub hovered_tab: Option<Option<String>>,
    pub dwell_tab: Option<Option<String>>,
    pub merge_target_id: Option<String>,
    pub grid_insert_hint_index: Option<usize>,
    pub folder_insert_hint_index: Option<usize>,
    pub grid_scroll_delta: f32,
    pub category_scroll_delta: f32,
    pub folder_scroll_delta: f32,
    pub needs_repaint: bool,
    pub actions: Vec<DragAction>,
}

#[derive(Debug, Clone)]
pub enum PendingPress {
    Grid {
        entry_id: String,
        is_folder: bool,
        start_pos: Pos2,
        tile_rect: Rect,
    },
    Folder {
        item_id: String,
        folder_id: String,
        start_pos: Pos2,
        tile_rect: Rect,
    },
}

impl PendingPress {
    pub fn start_pos(&self) -> Pos2 {
        match self {
            Self::Grid { start_pos, .. } | Self::Folder { start_pos, .. } => *start_pos,
        }
    }

    pub fn exceeds_threshold(&self, current: Pos2, threshold: (f32, f32)) -> bool {
        let start = self.start_pos();
        (current.x - start.x).abs() > threshold.0.max(1.0)
            || (current.y - start.y).abs() > threshold.1.max(1.0)
    }
}

pub fn is_merge_zone(pointer_x: f32, tile: Rect) -> bool {
    let w = tile.width().max(1.0);
    let rel_x = (pointer_x - tile.left()) / w;
    (0.33..=0.67).contains(&rel_x)
}

pub fn folder_tile_rect(
    idx: usize,
    columns: usize,
    cell_size: Vec2,
    tile_size: Vec2,
    origin: Pos2,
) -> Rect {
    let cols = columns.max(1);
    let row = idx / cols;
    let col = idx % cols;
    let min = Pos2::new(
        origin.x + (col as f32) * cell_size.x + (cell_size.x - tile_size.x) * 0.5,
        origin.y + (row as f32) * cell_size.y + (cell_size.y - tile_size.y) * 0.5,
    );
    Rect::from_min_size(min, tile_size)
}

pub fn folder_insertion_index_at(
    local_pos: Pos2,
    columns: usize,
    cell_size: Vec2,
    item_count: usize,
) -> usize {
    if item_count == 0 {
        return 0;
    }
    let cols = columns.max(1);
    let cw = cell_size.x.max(1.0);
    let ch = cell_size.y.max(1.0);
    let row = (local_pos.y / ch).floor().max(0.0) as usize;
    let col = ((local_pos.x + cw * 0.5) / cw)
        .floor()
        .clamp(0.0, cols as f32) as usize;
    row.saturating_mul(cols).saturating_add(col).min(item_count)
}

/// Converts a global insertion index in the `"全部"` view into a category-local visible insertion
/// index matching C# `MainWindow.DragSession.PlaceEntry`.
pub fn compute_all_view_category_index(
    global_order: &[String],
    category_entry_ids: &[String],
    global_insert_index: usize,
) -> usize {
    let take_n = global_insert_index.min(global_order.len());
    let visible_before: HashSet<&str> = global_order[..take_n].iter().map(String::as_str).collect();
    category_entry_ids
        .iter()
        .filter(|id| visible_before.contains(id.as_str()))
        .count()
}

pub fn format_hover_seconds(secs: f64) -> String {
    let rounded = (secs * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 1e-4 {
        format!("{:.0}", rounded)
    } else {
        format!("{rounded:.1}")
    }
}

pub(crate) fn edge_scroll_y(pointer_y: f32, viewport: Rect, factor: f32) -> f32 {
    if !viewport.is_positive() || factor <= 0.0 {
        return 0.0;
    }
    if pointer_y < viewport.top() + GRID_EDGE_PX {
        -GRID_SCROLL_PX_PER_60HZ * factor
    } else if pointer_y > viewport.bottom() - GRID_EDGE_PX {
        GRID_SCROLL_PX_PER_60HZ * factor
    } else {
        0.0
    }
}

pub(crate) fn edge_scroll_x(pointer_x: f32, strip: Rect, factor: f32) -> f32 {
    if !strip.is_positive() || factor <= 0.0 {
        return 0.0;
    }
    if pointer_x < strip.left() + CAT_EDGE_PX {
        -CAT_SCROLL_PX_PER_60HZ * factor
    } else if pointer_x > strip.right() - CAT_EDGE_PX {
        CAT_SCROLL_PX_PER_60HZ * factor
    } else {
        0.0
    }
}
