use std::collections::HashMap;
use std::time::Instant;

use egui::Pos2;
use lp_core::motion::{AnimationMode, duration_ms, easing};

const TILE_MOVE_BASE_MS: f32 = 200.0;
const MERGE_MORPH_BASE_MS: f32 = 200.0;
const MERGE_FADE_OUT_MS: f32 = 180.0;
const ARRIVAL_BASE_MS: f32 = 220.0;
const COLLAPSE_BASE_MS: f32 = 200.0;

#[derive(Debug, Clone, Copy)]
struct TilePosAnim {
    displayed: Pos2,
    from: Pos2,
    target: Pos2,
    started_at: Instant,
    duration_ms: f32,
    mode: AnimationMode,
    animating: bool,
    last_seen_gen: u64,
}

/// Pure O(visible) visual position interpolator for grid and folder tile reordering.
#[derive(Debug, Default)]
pub struct TileMotionTracker {
    entries: HashMap<String, TilePosAnim>,
    frame_gen: u64,
    any_animating: bool,
}

impl TileMotionTracker {
    pub fn begin_frame(&mut self) {
        self.frame_gen = self.frame_gen.wrapping_add(1);
        self.any_animating = false;
    }

    pub fn resolve_pos(
        &mut self,
        id: &str,
        target_pos: Pos2,
        mode_str: &str,
        sys_anim: bool,
        now: Instant,
    ) -> Pos2 {
        let cur_gen = self.frame_gen;
        if let Some(st) = self.entries.get_mut(id) {
            // Step ongoing animation first so redirection starts from exact current visual position.
            if st.animating {
                let elapsed = now.saturating_duration_since(st.started_at).as_secs_f32() * 1000.0;
                let raw = (elapsed / st.duration_ms.max(0.001)).clamp(0.0, 1.0);
                let k = easing(st.mode).ease(raw);
                st.displayed = Pos2::new(
                    st.from.x + (st.target.x - st.from.x) * k,
                    st.from.y + (st.target.y - st.from.y) * k,
                );
                if raw >= 1.0 {
                    st.displayed = st.target;
                    st.animating = false;
                }
            }

            let was_seen_recently = st.last_seen_gen.wrapping_add(1) == cur_gen;
            if (target_pos.x - st.target.x).abs() > 0.5 || (target_pos.y - st.target.y).abs() > 0.5
            {
                let mode = AnimationMode::from(mode_str);
                let dur = duration_ms(mode, sys_anim, TILE_MOVE_BASE_MS);
                if dur <= 0.0 || !was_seen_recently {
                    st.displayed = target_pos;
                    st.from = target_pos;
                    st.target = target_pos;
                    st.animating = false;
                } else {
                    st.from = st.displayed;
                    st.target = target_pos;
                    st.started_at = now;
                    st.duration_ms = dur;
                    st.mode = mode;
                    st.animating = true;
                }
            }
            st.last_seen_gen = cur_gen;
            if st.animating {
                self.any_animating = true;
            }
            st.displayed
        } else {
            self.entries.insert(
                id.to_string(),
                TilePosAnim {
                    displayed: target_pos,
                    from: target_pos,
                    target: target_pos,
                    started_at: now,
                    duration_ms: 0.0,
                    mode: AnimationMode::Balanced,
                    animating: false,
                    last_seen_gen: cur_gen,
                },
            );
            target_pos
        }
    }

    /// Compensates screen position continuity when removing a last-row placeholder clamps scroll_offset.
    pub fn compensate_scroll_delta(&mut self, delta_scroll: f32) {
        if delta_scroll.abs() < 0.01 {
            return;
        }
        for st in self.entries.values_mut() {
            st.displayed.y += delta_scroll;
            st.from.y += delta_scroll;
        }
    }

    pub fn end_frame(&mut self) {
        let cur_gen = self.frame_gen;
        self.entries
            .retain(|_, st| st.last_seen_gen == cur_gen || st.animating);
    }

    pub fn is_animating(&self) -> bool {
        self.any_animating || self.entries.values().any(|st| st.animating)
    }

    pub fn tracked_count(&self) -> usize {
        self.entries.len()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.any_animating = false;
    }
}

#[derive(Debug, Clone)]
pub struct OutgoingMergePreview {
    pub target_id: String,
    pub folder_name: String,
    pub from_scale: f32,
    pub from_opacity: f32,
    pub started_at: Instant,
    pub duration_ms: f32,
    pub mode: AnimationMode,
    pub scale: f32,
    pub opacity: f32,
}

#[derive(Debug, Clone)]
pub struct AppRestoreAnim {
    pub started_at: Instant,
    pub duration_ms: f32,
    pub mode: AnimationMode,
    pub scale: f32,
    pub opacity: f32,
}

/// Drives the merge-into-new-folder morph preview (`MainWindow.FolderMorph.cs`):
/// target app fades out while `"<Target> 等"` scales `0.65 -> 1.0` over `200ms`,
/// and reverses smoothly on leave.
#[derive(Debug, Default)]
pub struct MergeMorphState {
    pub active_target_id: Option<String>,
    pub active_folder_name: String,
    active_started_at: Option<Instant>,
    active_dur_ms: f32,
    active_fade_ms: f32,
    active_mode: AnimationMode,
    pub preview_scale: f32,
    pub preview_opacity: f32,
    pub target_app_opacity: f32,
    pub outgoing: Vec<OutgoingMergePreview>,
    restoring_apps: HashMap<String, AppRestoreAnim>,
}

impl MergeMorphState {
    pub fn set_target(
        &mut self,
        target: Option<(&str, &str)>,
        mode_str: &str,
        sys_anim: bool,
        now: Instant,
    ) {
        let next_id = target.map(|(id, _)| id);
        if self.active_target_id.as_deref() == next_id {
            return;
        }

        let mode = AnimationMode::from(mode_str);
        let morph_dur = duration_ms(mode, sys_anim, MERGE_MORPH_BASE_MS);
        let fade_dur = duration_ms(mode, sys_anim, MERGE_FADE_OUT_MS);

        if let Some(prev_id) = self.active_target_id.take() {
            if morph_dur > 0.0 {
                self.outgoing.push(OutgoingMergePreview {
                    target_id: prev_id.clone(),
                    folder_name: std::mem::take(&mut self.active_folder_name),
                    from_scale: self.preview_scale,
                    from_opacity: self.preview_opacity,
                    started_at: now,
                    duration_ms: morph_dur,
                    mode,
                    scale: self.preview_scale,
                    opacity: self.preview_opacity,
                });
                self.restoring_apps.insert(
                    prev_id,
                    AppRestoreAnim {
                        started_at: now,
                        duration_ms: morph_dur,
                        mode,
                        scale: 0.8,
                        opacity: 0.0,
                    },
                );
            } else {
                self.active_folder_name.clear();
            }
        }

        if let Some((id, name)) = target {
            self.restoring_apps.remove(id);
            self.active_target_id = Some(id.to_string());
            self.active_folder_name = format!("{name} 等");
            self.active_mode = mode;
            self.active_dur_ms = morph_dur;
            self.active_fade_ms = fade_dur;
            self.active_started_at = Some(now);
            if morph_dur <= 0.0 {
                self.preview_scale = 1.0;
                self.preview_opacity = 1.0;
                self.target_app_opacity = 0.0;
            } else {
                self.preview_scale = 0.65;
                self.preview_opacity = 0.0;
                self.target_app_opacity = 1.0;
            }
        } else {
            self.active_started_at = None;
            self.preview_scale = 0.65;
            self.preview_opacity = 0.0;
            self.target_app_opacity = 1.0;
        }
    }

    pub fn clear_immediate(&mut self) {
        self.active_target_id = None;
        self.active_folder_name.clear();
        self.active_started_at = None;
        self.outgoing.clear();
        self.restoring_apps.clear();
        self.target_app_opacity = 1.0;
        self.preview_opacity = 0.0;
        self.preview_scale = 0.65;
    }

    pub fn step(&mut self, now: Instant) -> bool {
        let mut animating = false;
        if let (Some(_), Some(started)) = (&self.active_target_id, self.active_started_at) {
            if self.active_dur_ms > 0.0 {
                let elapsed = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
                let raw = (elapsed / self.active_dur_ms).clamp(0.0, 1.0);
                let k = easing(self.active_mode).ease(raw);
                self.preview_scale = 0.65 + (1.0 - 0.65) * k;
                self.preview_opacity = k;

                let raw_fade = (elapsed / self.active_fade_ms.max(0.001)).clamp(0.0, 1.0);
                let kf = easing(self.active_mode).ease(raw_fade);
                self.target_app_opacity = 1.0 - kf;
                if raw < 1.0 || raw_fade < 1.0 {
                    animating = true;
                }
            } else {
                self.preview_scale = 1.0;
                self.preview_opacity = 1.0;
                self.target_app_opacity = 0.0;
            }
        }

        self.outgoing.retain_mut(|out| {
            let elapsed = now.saturating_duration_since(out.started_at).as_secs_f32() * 1000.0;
            let raw = (elapsed / out.duration_ms.max(0.001)).clamp(0.0, 1.0);
            let k = easing(out.mode).ease(raw);
            out.scale = out.from_scale + (0.65 - out.from_scale) * k;
            out.opacity = out.from_opacity * (1.0 - k);
            if raw < 1.0 {
                animating = true;
                true
            } else {
                false
            }
        });

        self.restoring_apps.retain(|_, rest| {
            let elapsed = now.saturating_duration_since(rest.started_at).as_secs_f32() * 1000.0;
            let raw = (elapsed / rest.duration_ms.max(0.001)).clamp(0.0, 1.0);
            let k = easing(rest.mode).ease(raw);
            rest.scale = 0.8 + 0.2 * k;
            rest.opacity = k;
            if raw < 1.0 {
                animating = true;
                true
            } else {
                false
            }
        });

        animating
    }

    pub fn app_visual_override(&self, id: &str) -> Option<(f32, f32)> {
        if self.active_target_id.as_deref() == Some(id) {
            return Some((1.0, self.target_app_opacity));
        }
        self.restoring_apps.get(id).map(|r| (r.scale, r.opacity))
    }

    pub fn is_animating(&self) -> bool {
        if !self.outgoing.is_empty() || !self.restoring_apps.is_empty() {
            return true;
        }
        self.active_target_id.is_some()
            && self.active_dur_ms > 0.0
            && (self.preview_opacity < 0.999 || self.target_app_opacity > 0.001)
    }
}

/// Pure frame state for the ghost flying to its final landing tile or shrinking into a folder.
#[derive(Debug, Clone)]
pub struct DragArrivalMotion {
    pub target_entry_id: String,
    pub from_center: Pos2,
    pub to_center: Pos2,
    pub entering_folder: bool,
    pub started_at: Instant,
    pub duration_ms: f32,
    pub mode: AnimationMode,
    pub current_center: Pos2,
    pub current_scale: f32,
    pub current_opacity: f32,
}

impl DragArrivalMotion {
    pub fn start(
        target_entry_id: String,
        from_center: Pos2,
        to_center: Pos2,
        entering_folder: bool,
        mode_str: &str,
        sys_anim: bool,
        now: Instant,
    ) -> Option<Self> {
        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, sys_anim, ARRIVAL_BASE_MS);
        if dur <= 0.0 {
            return None;
        }
        Some(Self {
            target_entry_id,
            from_center,
            to_center,
            entering_folder,
            started_at: now,
            duration_ms: dur,
            mode,
            current_center: from_center,
            current_scale: 1.0,
            current_opacity: 1.0,
        })
    }

    /// Returns `true` while still animating, `false` once landed.
    pub fn step(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.started_at).as_secs_f32() * 1000.0;
        let raw = (elapsed / self.duration_ms.max(0.001)).clamp(0.0, 1.0);
        let k = easing(self.mode).ease(raw);
        self.current_center = Pos2::new(
            self.from_center.x + (self.to_center.x - self.from_center.x) * k,
            self.from_center.y + (self.to_center.y - self.from_center.y) * k,
        );
        if self.entering_folder {
            self.current_scale = 1.0 + (0.24 - 1.0) * k;
            let op_raw = ((raw - 0.25) / 0.75).clamp(0.0, 1.0);
            let op_k = easing(self.mode).ease(op_raw);
            self.current_opacity = 1.0 - op_k;
        } else {
            self.current_scale = 1.0;
            self.current_opacity = 1.0;
        }
        raw < 1.0
    }
}

/// Pure morph progress for a 1-item folder collapsing into its remaining app icon.
#[derive(Debug, Clone)]
pub struct FolderCollapseMotion {
    pub remaining_item_id: String,
    pub started_at: Instant,
    pub duration_ms: f32,
    pub mode: AnimationMode,
    pub outgoing_scale: f32,
    pub outgoing_opacity: f32,
    pub incoming_scale: f32,
    pub incoming_opacity: f32,
}

impl FolderCollapseMotion {
    pub fn start(
        remaining_item_id: String,
        mode_str: &str,
        sys_anim: bool,
        now: Instant,
    ) -> Option<Self> {
        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, sys_anim, COLLAPSE_BASE_MS);
        if dur <= 0.0 {
            return None;
        }
        Some(Self {
            remaining_item_id,
            started_at: now,
            duration_ms: dur,
            mode,
            outgoing_scale: 1.0,
            outgoing_opacity: 1.0,
            incoming_scale: 0.55,
            incoming_opacity: 0.0,
        })
    }

    pub fn step(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.started_at).as_secs_f32() * 1000.0;
        let raw = (elapsed / self.duration_ms.max(0.001)).clamp(0.0, 1.0);
        let k = easing(self.mode).ease(raw);
        self.outgoing_scale = 1.0 + (0.65 - 1.0) * k;
        self.outgoing_opacity = 1.0 - k;
        self.incoming_scale = 0.55 + (1.0 - 0.55) * k;
        self.incoming_opacity = k;
        raw < 1.0
    }
}
