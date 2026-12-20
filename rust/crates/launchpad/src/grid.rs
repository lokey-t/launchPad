use std::collections::HashMap;
use std::ops::Range;
use std::time::Instant;

use egui::{Pos2, Rect, Vec2};
use lp_core::motion::{AnimationMode, duration_ms, easing};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconMetrics {
    pub icon_box: f32,
    pub tile_width: f32,
    pub tile_height: f32,
    pub thumb_cell: f32,
    pub thumb_inner: f32,
}

impl IconMetrics {
    pub fn from_icon_size(size: &str) -> Self {
        let (icon_box, tile_width, tile_height) = match size {
            "Small" => (52.0, 68.0, 96.0),
            "Large" => (80.0, 102.0, 132.0),
            _ => (64.0, 82.0, 112.0),
        };
        let thumb_cell = icon_box / 2.0;
        let thumb_inner = thumb_cell - 4.0;
        Self {
            icon_box,
            tile_width,
            tile_height,
            thumb_cell,
            thumb_inner,
        }
    }

    pub fn target_texture_px(self, pixels_per_point: f32) -> u32 {
        (self.icon_box * pixels_per_point.max(1.0))
            .round()
            .clamp(16.0, 256.0) as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridLayout {
    pub columns: usize,
    pub rows: usize,
    pub tile_width: f32,
    pub tile_height: f32,
    pub content_height: f32,
}

pub fn compute_grid_layout(
    available_width: f32,
    item_count: usize,
    tile_width: f32,
    tile_height: f32,
) -> GridLayout {
    let tw = tile_width.max(1.0);
    let th = tile_height.max(1.0);
    let columns = (available_width.max(tw) / tw).floor().max(1.0) as usize;
    let rows = item_count.div_ceil(columns);
    GridLayout {
        columns,
        rows,
        tile_width: tw,
        tile_height: th,
        content_height: (rows as f32) * th,
    }
}

/// Computes the range of item indices visible in the viewport (with ±1 row overscan).
pub fn visible_index_range(
    item_count: usize,
    columns: usize,
    tile_height: f32,
    scroll_offset: f32,
    viewport_height: f32,
) -> Range<usize> {
    if item_count == 0 || columns == 0 {
        return 0..0;
    }
    let th = tile_height.max(1.0);
    let offset = scroll_offset.max(0.0);
    let vh = viewport_height.max(th);

    let raw_first_row = (offset / th).floor() as isize;
    let first_row = (raw_first_row - 1).max(0) as usize;
    let last_row_excl = ((offset + vh) / th).ceil().max(0.0) as usize + 1;

    let first = (first_row.saturating_mul(columns)).min(item_count);
    let last = (last_row_excl.saturating_mul(columns)).min(item_count);
    first..last
}

pub fn tile_rect(
    index: usize,
    columns: usize,
    tile_width: f32,
    tile_height: f32,
    origin: Pos2,
) -> Rect {
    let cols = columns.max(1);
    let row = index / cols;
    let col = index % cols;
    let min = Pos2::new(
        origin.x + (col as f32) * tile_width,
        origin.y + (row as f32) * tile_height,
    );
    Rect::from_min_size(min, Vec2::new(tile_width, tile_height))
}

/// Hit-tests a grid-local coordinate (`local_pos` relative to grid content origin) to an item index.
pub fn tile_hit_test(local_pos: Pos2, layout: GridLayout, item_count: usize) -> Option<usize> {
    if item_count == 0 || local_pos.x < 0.0 || local_pos.y < 0.0 {
        return None;
    }
    let col = (local_pos.x / layout.tile_width).floor() as usize;
    if col >= layout.columns {
        return None;
    }
    let row = (local_pos.y / layout.tile_height).floor() as usize;
    let idx = row.saturating_mul(layout.columns).saturating_add(col);
    (idx < item_count).then_some(idx)
}

/// Computes the insertion slot index matching C# `VirtualizingWrapPanel.InsertionIndex`.
pub fn insertion_index_at(local_pos: Pos2, layout: GridLayout, item_count: usize) -> usize {
    if item_count == 0 {
        return 0;
    }
    let tw = layout.tile_width.max(1.0);
    let th = layout.tile_height.max(1.0);
    let row = (local_pos.y / th).floor().max(0.0) as usize;
    let col = ((local_pos.x + tw * 0.5) / tw)
        .floor()
        .clamp(0.0, layout.columns as f32) as usize;
    row.saturating_mul(layout.columns)
        .saturating_add(col)
        .min(item_count)
}

#[derive(Debug, Clone, Copy)]
struct ScrollAnim {
    from: f32,
    to: f32,
    started_at: Instant,
    duration_ms: f32,
    mode: AnimationMode,
}

/// Smooth wheel easing controller matching C# `SmoothScrollService` (150ms baseline).
#[derive(Debug, Clone, Default)]
pub struct SmoothScrollState {
    pub offset: f32,
    pub max_offset: f32,
    anim: Option<ScrollAnim>,
}

impl SmoothScrollState {
    pub fn clamp_bounds(&mut self, max_offset: f32) {
        self.max_offset = max_offset.max(0.0);
        self.offset = self.offset.clamp(0.0, self.max_offset);
        if let Some(anim) = &mut self.anim {
            anim.to = anim.to.clamp(0.0, self.max_offset);
            if (self.offset - anim.to).abs() < 0.1 {
                self.offset = anim.to;
                self.anim = None;
            }
        }
    }

    pub fn is_animating(&self) -> bool {
        self.anim.is_some()
    }

    pub fn stop(&mut self) {
        self.anim = None;
    }

    pub fn set_immediate(&mut self, offset: f32) {
        self.anim = None;
        self.offset = offset.clamp(0.0, self.max_offset);
    }

    pub fn scroll_by_immediate(&mut self, delta: f32) {
        self.set_immediate(self.offset + delta);
    }

    /// Starts or redirects smooth scroll toward the new wheel target.
    pub fn on_wheel(
        &mut self,
        wheel_delta_y: f32,
        viewport_h: f32,
        mode_str: &str,
        system_animations: bool,
        now: Instant,
    ) -> bool {
        if self.max_offset <= 0.0 || wheel_delta_y.abs() < 0.01 {
            return false;
        }
        let base_target = self.anim.map_or(self.offset, |a| a.to);
        // egui `smooth_scroll_delta.y` is positive when scrolling up (towards content top).
        let _ = viewport_h;
        let target = (base_target - wheel_delta_y).clamp(0.0, self.max_offset);
        if (target - self.offset).abs() < 0.25 && self.anim.is_none() {
            return false;
        }
        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, system_animations, 150.0);
        if dur <= 0.0 {
            self.offset = target;
            self.anim = None;
            return true;
        }
        self.anim = Some(ScrollAnim {
            from: self.offset,
            to: target,
            started_at: now,
            duration_ms: dur,
            mode,
        });
        true
    }

    /// Ensures the vertical span `[top, bottom]` (content-space Y) is visible inside `[0, viewport_h]`.
    pub fn ensure_visible(&mut self, top: f32, bottom: f32, viewport_h: f32) {
        self.anim = None;
        if bottom > self.offset + viewport_h {
            self.offset = (bottom - viewport_h).clamp(0.0, self.max_offset);
        } else if top < self.offset {
            self.offset = top.clamp(0.0, self.max_offset);
        }
    }

    pub fn step(&mut self, now: Instant) -> bool {
        let Some(anim) = self.anim else {
            return false;
        };
        let elapsed = now.saturating_duration_since(anim.started_at).as_secs_f32() * 1000.0;
        let raw = (elapsed / anim.duration_ms.max(0.001)).clamp(0.0, 1.0);
        let k = easing(anim.mode).ease(raw);
        self.offset = (anim.from + (anim.to - anim.from) * k).clamp(0.0, self.max_offset);
        if raw >= 1.0 {
            self.offset = anim.to.clamp(0.0, self.max_offset);
            self.anim = None;
            false
        } else {
            true
        }
    }
}

/// Overlay scrollbar hover/fade state matching `Scrollbars.xaml` + `ScrollThumbMotion.cs`.
#[derive(Debug, Clone)]
pub struct ThumbMotionState {
    pub hover_t: f32,
    pub dragging: bool,
    pub drag_grab_y: f32,
    pub bottom_shadow_t: f32,
    target_hover: bool,
    hover_anim: Option<(f32, f32, Instant, f32, AnimationMode)>,
    shadow_target: bool,
    shadow_anim: Option<(f32, f32, Instant, f32, AnimationMode)>,
}

impl Default for ThumbMotionState {
    fn default() -> Self {
        Self {
            hover_t: 0.0,
            dragging: false,
            drag_grab_y: 0.0,
            bottom_shadow_t: 0.0,
            target_hover: false,
            hover_anim: None,
            shadow_target: false,
            shadow_anim: None,
        }
    }
}

impl ThumbMotionState {
    pub fn is_animating(&self) -> bool {
        self.hover_anim.is_some() || self.shadow_anim.is_some()
    }

    pub fn set_hovered(&mut self, hovered: bool, mode_str: &str, sys_anim: bool, now: Instant) {
        if hovered == self.target_hover {
            return;
        }
        self.target_hover = hovered;
        let to = if hovered { 1.0 } else { 0.0 };
        let base_ms = if hovered { 120.0 } else { 200.0 };
        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, sys_anim, base_ms);
        if dur <= 0.0 {
            self.hover_t = to;
            self.hover_anim = None;
        } else {
            self.hover_anim = Some((self.hover_t, to, now, dur, mode));
        }
    }

    pub fn set_scrollable(
        &mut self,
        scrollable: bool,
        mode_str: &str,
        sys_anim: bool,
        now: Instant,
    ) {
        if scrollable == self.shadow_target {
            return;
        }
        self.shadow_target = scrollable;
        let to = if scrollable { 1.0 } else { 0.0 };
        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, sys_anim, 180.0);
        if dur <= 0.0 {
            self.bottom_shadow_t = to;
            self.shadow_anim = None;
        } else {
            self.shadow_anim = Some((self.bottom_shadow_t, to, now, dur, mode));
        }
    }

    pub fn step(&mut self, now: Instant) -> bool {
        if let Some((from, to, start, dur, mode)) = self.hover_anim {
            let raw = (now.saturating_duration_since(start).as_secs_f32() * 1000.0
                / dur.max(0.001))
            .clamp(0.0, 1.0);
            self.hover_t = from + (to - from) * easing(mode).ease(raw);
            if raw >= 1.0 {
                self.hover_t = to;
                self.hover_anim = None;
            }
        }
        if let Some((from, to, start, dur, mode)) = self.shadow_anim {
            let raw = (now.saturating_duration_since(start).as_secs_f32() * 1000.0
                / dur.max(0.001))
            .clamp(0.0, 1.0);
            self.bottom_shadow_t = from + (to - from) * easing(mode).ease(raw);
            if raw >= 1.0 {
                self.bottom_shadow_t = to;
                self.shadow_anim = None;
            }
        }
        self.is_animating()
    }
}

#[derive(Debug, Clone, Copy)]
struct HoverEntry {
    hovered: bool,
    scale: f32,
    from: f32,
    to: f32,
    started_at: Instant,
    duration_ms: f32,
    mode: AnimationMode,
    animating: bool,
}

/// Icon hover scale animation matching C# `IconHoverMotion` (1.0 <-> 1.055; 125ms in / 155ms out).
#[derive(Debug, Clone, Default)]
pub struct IconHoverState {
    entries: HashMap<String, HoverEntry>,
}

impl IconHoverState {
    pub fn set_hovered(
        &mut self,
        key: &str,
        hovered: bool,
        mode_str: &str,
        sys_anim: bool,
        now: Instant,
    ) {
        let target = if hovered { 1.055 } else { 1.0 };
        if let Some(entry) = self.entries.get_mut(key) {
            if entry.hovered == hovered {
                return;
            }
            let mode = AnimationMode::from(mode_str);
            let dur = duration_ms(mode, sys_anim, if hovered { 125.0 } else { 155.0 });
            entry.hovered = hovered;
            entry.from = entry.scale;
            entry.to = target;
            entry.started_at = now;
            entry.duration_ms = dur;
            entry.mode = mode;
            if dur <= 0.0 {
                entry.scale = target;
                entry.animating = false;
            } else {
                entry.animating = true;
            }
            return;
        }
        if !hovered {
            return;
        }
        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, sys_anim, 125.0);
        self.entries.insert(
            key.to_string(),
            HoverEntry {
                hovered: true,
                scale: if dur <= 0.0 { target } else { 1.0 },
                from: 1.0,
                to: target,
                started_at: now,
                duration_ms: dur,
                mode,
                animating: dur > 0.0,
            },
        );
    }

    pub fn clear_except(
        &mut self,
        active_key: Option<&str>,
        mode_str: &str,
        sys_anim: bool,
        now: Instant,
    ) {
        let keys: Vec<String> = self
            .entries
            .iter()
            .filter(|(k, e)| e.hovered && active_key != Some(k.as_str()))
            .map(|(k, _)| k.clone())
            .collect();
        for key in keys {
            self.set_hovered(&key, false, mode_str, sys_anim, now);
        }
    }

    pub fn step(&mut self, now: Instant) -> bool {
        let mut any = false;
        self.entries.retain(|_, e| {
            if e.animating {
                let raw = (now.saturating_duration_since(e.started_at).as_secs_f32() * 1000.0
                    / e.duration_ms.max(0.001))
                .clamp(0.0, 1.0);
                e.scale = e.from + (e.to - e.from) * easing(e.mode).ease(raw);
                if raw >= 1.0 {
                    e.scale = e.to;
                    e.animating = false;
                } else {
                    any = true;
                }
            }
            e.hovered || e.animating
        });
        any
    }

    pub fn scale_for(&self, key: &str) -> f32 {
        self.entries.get(key).map_or(1.0, |e| e.scale)
    }

    pub fn is_animating(&self) -> bool {
        self.entries.values().any(|e| e.animating)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn icon_metrics_match_spec() {
        let small = IconMetrics::from_icon_size("Small");
        assert_eq!(
            (small.icon_box, small.tile_width, small.tile_height),
            (52.0, 68.0, 96.0)
        );
        assert_eq!((small.thumb_cell, small.thumb_inner), (26.0, 22.0));

        let med = IconMetrics::from_icon_size("Medium");
        assert_eq!(
            (med.icon_box, med.tile_width, med.tile_height),
            (64.0, 82.0, 112.0)
        );

        let large = IconMetrics::from_icon_size("Large");
        assert_eq!(
            (large.icon_box, large.tile_width, large.tile_height),
            (80.0, 102.0, 132.0)
        );
    }

    #[test]
    fn grid_columns_rows_and_visible_range() {
        // 860px available width with 82px tile -> 10 columns
        let layout = compute_grid_layout(860.0, 250, 82.0, 112.0);
        assert_eq!(layout.columns, 10);
        assert_eq!(layout.rows, 25);
        assert!((layout.content_height - 2800.0).abs() < 0.01);

        // Narrow width clamps to at least 1 column
        let narrow = compute_grid_layout(40.0, 5, 82.0, 112.0);
        assert_eq!(narrow.columns, 1);
        assert_eq!(narrow.rows, 5);

        // Top scroll: rows 0..5 visible +1 overscan -> rows 0..6 (0..60)
        assert_eq!(visible_index_range(250, 10, 112.0, 0.0, 500.0), 0..60);

        // Mid scroll at row 10 (y=1120): overscan starts at row 9 -> 90..160
        assert_eq!(visible_index_range(250, 10, 112.0, 1120.0, 500.0), 90..160);

        // Empty list
        assert_eq!(visible_index_range(0, 10, 112.0, 0.0, 500.0), 0..0);
    }

    #[test]
    fn grid_hit_test_and_insertion_index_match_spec() {
        // 4 columns, tile 82x112, 10 items
        let layout = compute_grid_layout(340.0, 10, 82.0, 112.0);
        assert_eq!(layout.columns, 4);

        assert_eq!(tile_hit_test(Pos2::new(10.0, 10.0), layout, 10), Some(0));
        assert_eq!(tile_hit_test(Pos2::new(90.0, 120.0), layout, 10), Some(5));
        assert_eq!(tile_hit_test(Pos2::new(300.0, 250.0), layout, 10), None);
        assert_eq!(tile_hit_test(Pos2::new(-5.0, 10.0), layout, 10), None);

        // Left half of tile 1 -> insert at 1; right half of tile 1 -> insert at 2.
        assert_eq!(insertion_index_at(Pos2::new(100.0, 20.0), layout, 10), 1);
        assert_eq!(insertion_index_at(Pos2::new(130.0, 20.0), layout, 10), 2);
        // Right past row end on row 2 clamps to item_count (10).
        assert_eq!(insertion_index_at(Pos2::new(500.0, 250.0), layout, 10), 10);
        assert_eq!(insertion_index_at(Pos2::new(10.0, 10.0), layout, 0), 0);
    }

    #[test]
    fn smooth_scroll_eases_and_stops_cleanly() {
        let mut sc = SmoothScrollState::default();
        sc.clamp_bounds(500.0);
        let t0 = Instant::now();
        assert!(sc.on_wheel(-120.0, 400.0, "Balanced", true, t0));
        assert!(sc.is_animating());
        assert!(sc.step(t0 + Duration::from_millis(75)));
        assert!(sc.offset > 0.0 && sc.offset < 120.0);
        assert!(!sc.step(t0 + Duration::from_millis(160)));
        assert!(!sc.is_animating());
        assert!((sc.offset - 120.0).abs() < 0.01);
    }
}
