use std::time::Instant;

use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use lp_core::config::{AppEntry, AppFolder, AppItem, ThemeProfile};
use lp_core::motion::{AnimationMode, duration_ms, easing};

use crate::drag::TileMotionTracker;
use crate::grid::{IconHoverState, IconMetrics, SmoothScrollState, ThumbMotionState};
use crate::icon_loader::{IconKey, IconLoader};
use crate::ui::nav::{FocusTarget, NavCandidate, paint_focus_ring};
use crate::ui::style::{ResolvedStyle, with_opacity};
use crate::widgets::icon_surface::{IconSurfaceParams, paint_icon_surface};

pub const FOLDER_OPEN_MS: f32 = 380.0;
pub const FOLDER_CLOSE_MS: f32 = 290.0;
pub const FOLDER_CELL_W: f32 = 86.0;
pub const FOLDER_CELL_H: f32 = 104.0;
pub const FOLDER_TILE_W: f32 = 78.0;
pub const FOLDER_TILE_H: f32 = 96.0;
const CELL_W: f32 = FOLDER_CELL_W;
const CELL_H: f32 = FOLDER_CELL_H;
const TILE_W: f32 = FOLDER_TILE_W;
const TILE_H: f32 = FOLDER_TILE_H;
const ICON_INNER: f32 = 50.0;

#[derive(Debug, Clone, PartialEq)]
pub struct FolderExpandedLayout {
    pub columns: usize,
    pub rows: usize,
    pub card_rect: Rect,
    pub title_rect: Rect,
    pub scroll_rect: Rect,
    pub content_height: f32,
}

impl FolderExpandedLayout {
    pub fn compute(window_rect: Rect, item_count: usize) -> Self {
        let count = item_count.max(1);
        let columns = (count as f32).sqrt().ceil().clamp(2.0, 6.0) as usize;
        let rows = count.div_ceil(columns);
        let card_w = ((columns as f32) * CELL_W + 38.0)
            .max(220.0)
            .min((window_rect.width() - 32.0).max(200.0));
        let card_h = (70.0 + (rows as f32) * CELL_H)
            .min(428.0)
            .min((window_rect.height() - 32.0).max(160.0));
        let card_rect = Rect::from_center_size(window_rect.center(), Vec2::new(card_w, card_h));
        let inner = Rect::from_min_max(
            Pos2::new(card_rect.left() + 18.0, card_rect.top() + 16.0),
            Pos2::new(card_rect.right() - 18.0, card_rect.bottom() - 18.0),
        );
        let title_rect = Rect::from_min_size(
            Pos2::new(inner.left(), inner.top() + 2.0),
            Vec2::new(inner.width(), 28.0),
        );
        let scroll_rect =
            Rect::from_min_max(Pos2::new(inner.left(), inner.top() + 34.0), inner.max);
        Self {
            columns,
            rows,
            card_rect,
            title_rect,
            scroll_rect,
            content_height: (rows as f32) * CELL_H,
        }
    }

    pub fn tile_pos_in_content(&self, index: usize) -> Pos2 {
        let col = index % self.columns.max(1);
        let row = index / self.columns.max(1);
        let grid_w = (self.columns as f32) * CELL_W;
        let offset_x = ((self.scroll_rect.width() - grid_w) * 0.5).max(0.0);
        Pos2::new(
            offset_x + (col as f32) * CELL_W + (CELL_W - TILE_W) * 0.5,
            (row as f32) * CELL_H + (CELL_H - TILE_H) * 0.5,
        )
    }

    pub fn content_origin(&self, scroll_offset: f32) -> Pos2 {
        let grid_w = (self.columns as f32) * CELL_W;
        let start_x =
            self.scroll_rect.left() + ((self.scroll_rect.width() - grid_w) * 0.5).max(0.0);
        Pos2::new(start_x, self.scroll_rect.top() - scroll_offset)
    }

    pub fn tile_rect(&self, index: usize, scroll_offset: f32) -> Rect {
        let col = index % self.columns.max(1);
        let row = index / self.columns.max(1);
        let origin = self.content_origin(scroll_offset);
        let cell_min = Pos2::new(
            origin.x + (col as f32) * CELL_W + (CELL_W - TILE_W) * 0.5,
            origin.y + (row as f32) * CELL_H + (CELL_H - TILE_H) * 0.5,
        );
        Rect::from_min_size(cell_min, Vec2::new(TILE_W, TILE_H))
    }

    pub fn icon_rect(&self, index: usize, scroll_offset: f32) -> Rect {
        let tile = self.tile_rect(index, scroll_offset);
        Rect::from_center_size(
            Pos2::new(tile.center().x, tile.top() + 8.0 + ICON_INNER * 0.5),
            Vec2::splat(ICON_INNER),
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MorphItemFrame {
    pub icon_rect: Rect,
    pub icon_radius: f32,
    pub label_center: Pos2,
    pub label_scale: f32,
    pub label_opacity: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FolderMorphFrame {
    pub progress: f32,
    pub card_rect: Rect,
    pub corner_radius: f32,
    pub surface_opacity: f32,
    pub backdrop_opacity: f32,
    pub thumb_detail_opacity: f32,
    pub title_center: Pos2,
    pub title_font_size: f32,
    pub title_opacity: f32,
    pub items: Vec<MorphItemFrame>,
}

/// Pure keyframe interpolator matching C# `MainWindow.FolderAnim.cs` (PrepareMovingIcons / AnimateMovingIcons).
#[allow(clippy::too_many_arguments)]
pub fn compute_folder_morph_frame(
    eased_p: f32,
    origin_tile_rect: Rect,
    origin_icon_box: Rect,
    expanded: &FolderExpandedLayout,
    item_count: usize,
    thumb_cell: f32,
    thumb_inner: f32,
    scroll_offset: f32,
) -> FolderMorphFrame {
    let k = eased_p.clamp(0.0, 1.0);
    let card_rect = lerp_rect(origin_tile_rect, expanded.card_rect, k);
    let corner_radius = lerp(12.0, 22.0, k);
    let thumb_detail_opacity = (1.0 - k / 0.35).clamp(0.0, 1.0);
    let origin_caption = Pos2::new(origin_tile_rect.center().x, origin_icon_box.bottom() + 12.0);
    let title_center = lerp_pos(origin_caption, expanded.title_rect.center(), k);
    let cell_pad = (thumb_cell - thumb_inner) * 0.5;

    let mut items = Vec::with_capacity(item_count);
    for i in 0..item_count {
        let col = (i % 2) as f32;
        let row_origin = if i < 4 {
            origin_icon_box.top() + ((i / 2) as f32) * thumb_cell + cell_pad
        } else {
            // Matching MainWindow.FolderAnim.cs line 73: items beyond 2x2 start below the tile boundary.
            origin_tile_rect.bottom() + 32.0 + (((i / 2) - 2) as f32) * thumb_cell
        };
        let small_icon = Rect::from_min_size(
            Pos2::new(
                origin_icon_box.left() + col * thumb_cell + cell_pad,
                row_origin,
            ),
            Vec2::splat(thumb_inner),
        );
        let large_icon = expanded.icon_rect(i, scroll_offset);
        let large_tile = expanded.tile_rect(i, scroll_offset);
        let large_label_center = Pos2::new(large_tile.center().x, large_icon.bottom() + 11.0);

        items.push(MorphItemFrame {
            icon_rect: lerp_rect(small_icon, large_icon, k),
            icon_radius: lerp(8.0, 10.0, k),
            label_center: large_label_center,
            label_scale: k,
            label_opacity: k,
        });
    }

    FolderMorphFrame {
        progress: k,
        card_rect,
        corner_radius,
        surface_opacity: k,
        backdrop_opacity: k,
        thumb_detail_opacity,
        title_center,
        title_font_size: lerp(11.0, 17.0, k),
        title_opacity: k,
        items,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderAnimPhase {
    Opening,
    Open,
    Closing,
}

#[derive(Debug, Clone, Copy)]
struct MorphAnim {
    from_p: f32,
    to_p: f32,
    started_at: Instant,
    duration_ms: f32,
    mode: AnimationMode,
    opening: bool,
}

#[derive(Debug, Clone)]
pub enum PostFolderAction {
    SelectTab(Option<String>),
}

#[derive(Debug, Default)]
pub struct FolderOverlayState {
    pub folder_id: Option<String>,
    pub origin_tile_rect: Option<Rect>,
    pub origin_icon_box: Option<Rect>,
    pub phase: Option<FolderAnimPhase>,
    pub raw_progress: f32,
    pub eased_progress: f32,
    anim: Option<MorphAnim>,
    pub scroll: SmoothScrollState,
    pub thumb: ThumbMotionState,
    hover: IconHoverState,
    pub renaming: bool,
    pub rename_buf: String,
    pub request_rename_focus: bool,
    pub post_close_action: Option<PostFolderAction>,
    pub last_layout: Option<FolderExpandedLayout>,
}

impl FolderOverlayState {
    pub fn is_open_or_animating(&self) -> bool {
        self.folder_id.is_some()
    }

    pub fn is_animating(&self) -> bool {
        self.anim.is_some()
            || self.hover.is_animating()
            || self.scroll.is_animating()
            || self.thumb.is_animating()
    }

    pub fn is_morphing(&self) -> bool {
        self.anim.is_some()
    }

    pub fn is_closing(&self) -> bool {
        self.phase == Some(FolderAnimPhase::Closing)
    }

    pub fn open(
        &mut self,
        folder_id: String,
        origin_tile: Rect,
        origin_icon_box: Rect,
        mode_str: &str,
        sys_anim: bool,
        now: Instant,
    ) {
        let reversing_same =
            self.folder_id.as_deref() == Some(folder_id.as_str()) && self.is_closing();
        let start_from = if reversing_same {
            self.eased_progress.clamp(0.0, 1.0)
        } else {
            0.0
        };

        self.folder_id = Some(folder_id);
        self.origin_tile_rect = Some(origin_tile);
        self.origin_icon_box = Some(origin_icon_box);
        if !reversing_same {
            self.scroll = SmoothScrollState::default();
        }
        self.renaming = false;
        self.rename_buf.clear();
        self.post_close_action = None;

        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, sys_anim, FOLDER_OPEN_MS);
        if dur <= 0.0 {
            self.raw_progress = 1.0;
            self.eased_progress = 1.0;
            self.phase = Some(FolderAnimPhase::Open);
            self.anim = None;
        } else {
            let scaled_dur = (dur * (1.0 - start_from)).max(40.0);
            self.raw_progress = start_from;
            self.eased_progress = start_from;
            self.phase = Some(FolderAnimPhase::Opening);
            self.anim = Some(MorphAnim {
                from_p: start_from,
                to_p: 1.0,
                started_at: now,
                duration_ms: scaled_dur,
                mode,
                opening: true,
            });
        }
    }

    pub fn start_close(&mut self, mode_str: &str, sys_anim: bool, now: Instant) -> bool {
        if self.folder_id.is_none() {
            return true;
        }
        if self.is_closing() {
            return false;
        }
        self.renaming = false;
        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, sys_anim, FOLDER_CLOSE_MS);
        if dur <= 0.0 {
            self.close_now();
            return true;
        }
        let start_from = self.eased_progress.clamp(0.0, 1.0);
        let scaled_dur = (dur * start_from).max(40.0);
        self.phase = Some(FolderAnimPhase::Closing);
        self.anim = Some(MorphAnim {
            from_p: start_from,
            to_p: 0.0,
            started_at: now,
            duration_ms: scaled_dur,
            mode,
            opening: false,
        });
        false
    }

    /// Snaps an opening or open folder cleanly to its settled open state (`SettleFolderForDrop`).
    pub fn settle_for_drop(&mut self) {
        if self.folder_id.is_some() {
            self.phase = Some(FolderAnimPhase::Open);
            self.raw_progress = 1.0;
            self.eased_progress = 1.0;
            self.anim = None;
        }
    }

    pub fn close_now(&mut self) {
        self.folder_id = None;
        self.hover = IconHoverState::default();
        self.origin_tile_rect = None;
        self.origin_icon_box = None;
        self.phase = None;
        self.raw_progress = 0.0;
        self.eased_progress = 0.0;
        self.anim = None;
        self.renaming = false;
        self.rename_buf.clear();
        self.last_layout = None;
    }

    /// Returns `Some(true)` if finished opening, `Some(false)` if finished closing.
    pub fn step(&mut self, now: Instant) -> Option<bool> {
        self.scroll.step(now);
        self.thumb.step(now);
        self.hover.step(now);
        let anim = self.anim?;
        let elapsed_ms = now.saturating_duration_since(anim.started_at).as_secs_f32() * 1000.0;
        let raw = (elapsed_ms / anim.duration_ms.max(0.001)).clamp(0.0, 1.0);
        let k = easing(anim.mode).ease(raw);
        self.raw_progress = raw;
        self.eased_progress = anim.from_p + (anim.to_p - anim.from_p) * k;

        if raw >= 1.0 {
            self.eased_progress = anim.to_p;
            self.anim = None;
            if anim.opening {
                self.phase = Some(FolderAnimPhase::Open);
                Some(true)
            } else {
                self.close_now();
                Some(false)
            }
        } else {
            None
        }
    }
}

pub enum FolderUiAction {
    CloseRequested,
    RenameCommitted {
        folder_id: String,
        new_name: String,
    },
    LaunchItem(AppItem),
    OpenItemMenu {
        entry: AppEntry,
        pos: Pos2,
    },
    PressedItem {
        item_id: String,
        pos: Pos2,
        tile_rect: Rect,
    },
}

pub struct FolderRenderDrag<'a> {
    pub drag_active: bool,
    pub hidden_drag_id: Option<&'a str>,
    pub incoming_item: Option<&'a AppItem>,
    pub preview_order: Option<&'a [String]>,
    pub external_insert_idx: Option<usize>,
    pub motion: &'a mut TileMotionTracker,
    pub suppress_click: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn render_folder_overlay(
    ui: &mut egui::Ui,
    window_rect: Rect,
    folder: &AppFolder,
    state: &mut FolderOverlayState,
    profile: &ThemeProfile,
    style: &ResolvedStyle,
    opacity: f32,
    double_click_launch: bool,
    metrics: IconMetrics,
    anim_mode: &str,
    sys_anim: bool,
    focused: Option<&FocusTarget>,
    show_focus_ring: bool,
    drag: &mut FolderRenderDrag<'_>,
    nav_out: &mut Vec<NavCandidate>,
    icon_loader: &mut IconLoader,
    actions: &mut Vec<FolderUiAction>,
) {
    let now = Instant::now();
    let display_items: Vec<&AppItem> = if let Some(order) = drag.preview_order {
        order
            .iter()
            .filter_map(|id| {
                folder
                    .items
                    .iter()
                    .find(|i| &i.id == id)
                    .or_else(|| drag.incoming_item.filter(|inc| &inc.id == id))
            })
            .collect()
    } else {
        folder.items.iter().collect()
    };

    let expanded = FolderExpandedLayout::compute(window_rect, display_items.len());
    state.last_layout = Some(expanded.clone());
    let origin_tile = state.origin_tile_rect.unwrap_or_else(|| {
        Rect::from_center_size(
            window_rect.center(),
            Vec2::new(metrics.tile_width, metrics.tile_height),
        )
    });
    let origin_icon = state.origin_icon_box.unwrap_or_else(|| {
        Rect::from_center_size(
            Pos2::new(
                origin_tile.center().x,
                origin_tile.top() + 8.0 + metrics.icon_box * 0.5,
            ),
            Vec2::splat(metrics.icon_box),
        )
    });

    let max_scroll = (expanded.content_height - expanded.scroll_rect.height()).max(0.0);
    state.scroll.clamp_bounds(max_scroll);

    let frame = compute_folder_morph_frame(
        state.eased_progress,
        origin_tile,
        origin_icon,
        &expanded,
        folder.items.len(),
        metrics.thumb_cell,
        metrics.thumb_inner,
        state.scroll.offset,
    );

    // Backdrop intercepts clicks outside card (disabled during active drag).
    let backdrop_resp = if drag.drag_active {
        None
    } else {
        let r = ui.interact(
            window_rect,
            ui.make_persistent_id("folder_overlay_backdrop"),
            egui::Sense::click(),
        );
        r.widget_info(|| egui::WidgetInfo::new(egui::Role::Pane));
        Some(r)
    };
    ui.painter().rect_filled(
        window_rect.shrink(1.0),
        CornerRadius::same(if style.is_frosted { 8 } else { 16 }),
        with_opacity(style.folder_backdrop, opacity * frame.backdrop_opacity),
    );
    if let Some(r) = backdrop_resp
        && r.clicked()
        && !state.is_closing()
        && !drag.suppress_click
    {
        actions.push(FolderUiAction::CloseRequested);
    }

    // Morph card surface & border.
    let card_radius = frame.corner_radius.round().clamp(0.0, 255.0) as u8;
    ui.painter().rect_filled(
        frame.card_rect,
        CornerRadius::same(card_radius),
        with_opacity(style.folder_surface, opacity * frame.surface_opacity),
    );
    if frame.surface_opacity > 0.02 {
        ui.painter().rect_stroke(
            frame.card_rect,
            CornerRadius::same(card_radius),
            Stroke::new(
                1.0,
                with_opacity(style.border, opacity * frame.surface_opacity),
            ),
            StrokeKind::Inside,
        );
    }

    let interactive = !state.is_morphing() && state.phase == Some(FolderAnimPhase::Open);
    let tex_px = metrics.target_texture_px(ui.ctx().pixels_per_point());

    if interactive {
        // Handle wheel scroll inside expanded card.
        if ui.rect_contains_pointer(expanded.card_rect) {
            let scroll_delta = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll_delta.abs() > 0.01
                && state.scroll.on_wheel(
                    scroll_delta,
                    expanded.scroll_rect.height(),
                    anim_mode,
                    sys_anim,
                    now,
                )
            {
                ui.ctx().request_repaint();
            }
        }

        // Scroll keyboard/gamepad-focused child item into view.
        if !drag.drag_active {
            for (idx, item) in display_items.iter().enumerate() {
                if focused == Some(&FocusTarget::FolderItem(item.id.clone())) {
                    let top = (idx / expanded.columns.max(1)) as f32 * CELL_H;
                    state
                        .scroll
                        .ensure_visible(top, top + CELL_H, expanded.scroll_rect.height());
                }
            }
        }

        // Title / inline rename box.
        nav_out.push(NavCandidate {
            target: FocusTarget::FolderTitle,
            rect: expanded.title_rect,
        });
        if state.renaming && !drag.drag_active {
            let edit_rect =
                Rect::from_center_size(expanded.title_rect.center(), Vec2::new(200.0, 26.0));
            ui.painter().rect_filled(
                edit_rect,
                CornerRadius::same(8),
                with_opacity(style.search_bg, opacity),
            );
            ui.painter().rect_stroke(
                edit_rect,
                CornerRadius::same(8),
                Stroke::new(1.0, with_opacity(style.accent_deep, opacity)),
                StrokeKind::Inside,
            );
            let mut child_ui = ui
                .new_child(egui::UiBuilder::new().max_rect(edit_rect.shrink2(Vec2::new(8.0, 2.0))));
            child_ui.style_mut().visuals.weak_text_color =
                Some(with_opacity(style.text_hint, opacity));
            let te_resp = child_ui.add(
                egui::TextEdit::singleline(&mut state.rename_buf)
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(14.0))
                    .text_color(style.text_primary)
                    .hint_text("文件夹名称")
                    .align(egui::Align2::CENTER_CENTER)
                    .char_limit(48),
            );
            if state.request_rename_focus {
                te_resp.request_focus();
                state.request_rename_focus = false;
            }
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if enter || te_resp.lost_focus() {
                state.renaming = false;
                let trimmed = state.rename_buf.trim().to_string();
                if !trimmed.is_empty() && trimmed != folder.name {
                    actions.push(FolderUiAction::RenameCommitted {
                        folder_id: folder.id.clone(),
                        new_name: trimmed,
                    });
                }
            } else if esc {
                state.renaming = false;
            }
        } else {
            let title_resp = if drag.drag_active {
                None
            } else {
                let r = ui.interact(
                    expanded.title_rect,
                    ui.make_persistent_id(("folder_title_btn", &folder.id)),
                    egui::Sense::click(),
                );
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &folder.name));
                Some(r)
            };
            if title_resp.as_ref().is_some_and(egui::Response::hovered) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            ui.painter().text(
                expanded.title_rect.center(),
                Align2::CENTER_CENTER,
                &folder.name,
                FontId::proportional(17.0),
                with_opacity(style.text_primary, opacity),
            );
            if show_focus_ring && focused == Some(&FocusTarget::FolderTitle) {
                paint_focus_ring(ui.painter(), expanded.title_rect, 8.0, style, opacity);
            }
            if let Some(r) = title_resp
                && r.clicked()
                && !drag.suppress_click
            {
                state.renaming = true;
                state.rename_buf = folder.name.clone();
                state.request_rename_focus = true;
            }
        }

        // Clipped item grid inside expanded folder.
        let clip_painter = ui.painter().with_clip_rect(expanded.scroll_rect);
        drag.motion.begin_frame();
        let grid_w = (expanded.columns as f32) * CELL_W;
        let offset_x = ((expanded.scroll_rect.width() - grid_w) * 0.5).max(0.0);
        let content_base = Pos2::new(
            expanded.scroll_rect.left(),
            expanded.scroll_rect.top() - state.scroll.offset,
        );

        let mut hovered_id = None;
        let press_pos_now = if !drag.drag_active && ui.input(|i| i.pointer.primary_pressed()) {
            ui.input(|i| i.pointer.interact_pos()).filter(|p| {
                expanded.scroll_rect.contains(*p)
                    && !(max_scroll > 0.0 && p.x >= expanded.scroll_rect.right() - 10.0)
            })
        } else {
            None
        };

        for (idx, item) in display_items.iter().enumerate() {
            let col = idx % expanded.columns.max(1);
            let row = idx / expanded.columns.max(1);
            let target_content = Pos2::new(
                offset_x + (col as f32) * CELL_W + (CELL_W - TILE_W) * 0.5,
                (row as f32) * CELL_H + (CELL_H - TILE_H) * 0.5,
            );
            let disp_content =
                drag.motion
                    .resolve_pos(&item.id, target_content, anim_mode, sys_anim, now);
            let tile_rect = Rect::from_min_size(
                content_base + disp_content.to_vec2(),
                Vec2::new(TILE_W, TILE_H),
            );
            let icon_rect = Rect::from_center_size(
                Pos2::new(
                    tile_rect.center().x,
                    tile_rect.top() + 8.0 + ICON_INNER * 0.5,
                ),
                Vec2::splat(ICON_INNER),
            );
            if tile_rect.bottom() < expanded.scroll_rect.top() - CELL_H
                || tile_rect.top() > expanded.scroll_rect.bottom() + CELL_H
            {
                continue;
            }

            if let Some(pp) = press_pos_now
                && tile_rect.intersect(expanded.scroll_rect).contains(pp)
            {
                actions.push(FolderUiAction::PressedItem {
                    item_id: item.id.clone(),
                    pos: pp,
                    tile_rect,
                });
            }

            let is_drag_placeholder =
                drag.drag_active && drag.hidden_drag_id == Some(item.id.as_str());
            let item_opacity = if is_drag_placeholder {
                opacity * 0.35
            } else {
                opacity
            };

            let interact_rect = tile_rect.intersect(expanded.scroll_rect);
            let tile_id = ui.make_persistent_id(("folder_child", &item.id));
            let resp = if !drag.drag_active && interact_rect.is_positive() {
                let r = ui.interact(interact_rect, tile_id, egui::Sense::click());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.name));
                nav_out.push(NavCandidate {
                    target: FocusTarget::FolderItem(item.id.clone()),
                    rect: interact_rect,
                });
                Some(r)
            } else {
                None
            };
            let hovered = !drag.drag_active && resp.as_ref().is_some_and(egui::Response::hovered);
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                hovered_id = Some(item.id.as_str());
            }
            state
                .hover
                .set_hovered(&item.id, hovered, anim_mode, sys_anim, now);
            let scale = if drag.drag_active {
                1.
            } else {
                state.hover.scale_for(&item.id)
            };
            paint_folder_child_icon(
                ui.ctx(),
                &clip_painter,
                icon_loader,
                item,
                Rect::from_center_size(icon_rect.center(), icon_rect.size() * scale),
                10.0 * scale,
                profile,
                style,
                item_opacity,
                tex_px,
            );

            let label_rect = Rect::from_min_size(
                Pos2::new(tile_rect.left() + 3.0, icon_rect.bottom() + 4.0),
                Vec2::new(tile_rect.width() - 6.0, 26.0),
            );
            paint_clamped_label(
                &clip_painter,
                label_rect,
                &item.name,
                style.text_secondary,
                item_opacity,
                11.0,
            );

            if !drag.drag_active
                && show_focus_ring
                && focused == Some(&FocusTarget::FolderItem(item.id.clone()))
            {
                paint_focus_ring(&clip_painter, tile_rect.shrink(1.0), 10.0, style, opacity);
            }

            if !drag.suppress_click
                && let Some(r) = resp
            {
                let trigger = if double_click_launch {
                    r.double_clicked()
                } else {
                    r.clicked()
                };
                if trigger {
                    actions.push(FolderUiAction::LaunchItem((*item).clone()));
                }
                if r.secondary_clicked() {
                    let pos = ui
                        .input(|i| i.pointer.interact_pos())
                        .unwrap_or(r.rect.center());
                    actions.push(FolderUiAction::OpenItemMenu {
                        entry: AppEntry::App((*item).clone()),
                        pos,
                    });
                }
            }
        }
        drag.motion.end_frame();

        if let Some(ins) = drag.external_insert_idx {
            let slot = ins.min(display_items.len());
            let r = expanded.tile_rect(slot, state.scroll.offset);
            let bar_x = if ins >= display_items.len() && !display_items.is_empty() {
                expanded
                    .tile_rect(display_items.len() - 1, state.scroll.offset)
                    .right()
                    + 2.0
            } else {
                r.left() - 2.0
            };
            let bar_rect = Rect::from_min_size(
                Pos2::new(bar_x, r.top() + 8.0),
                Vec2::new(3.0, (r.height() - 16.0).max(20.0)),
            );
            clip_painter.rect_filled(
                bar_rect,
                CornerRadius::same(2),
                with_opacity(style.accent, opacity),
            );
        }

        state
            .hover
            .clear_except(hovered_id, anim_mode, sys_anim, now);
        // Overlay thin scrollbar inside FolderScroll when scrollable.
        if max_scroll > 0.0 && !drag.drag_active {
            paint_overlay_scrollbar(
                ui,
                expanded.scroll_rect,
                expanded.content_height,
                &mut state.scroll,
                &mut state.thumb,
                style,
                opacity,
                anim_mode,
                sys_anim,
                "folder_scrollbar",
            );
        }
    } else {
        // Morphing phase: clip all moving artwork to the expanding/collapsing card rect!
        let clip_painter = ui.painter().with_clip_rect(frame.card_rect);
        if frame.title_opacity > 0.01 {
            clip_painter.text(
                frame.title_center,
                Align2::CENTER_CENTER,
                &folder.name,
                FontId::proportional(frame.title_font_size.max(8.0)),
                with_opacity(style.text_primary, opacity * frame.title_opacity),
            );
        }
        for (i, item_frame) in frame.items.iter().enumerate() {
            let Some(item) = folder.items.get(i) else {
                continue;
            };
            if drag.hidden_drag_id == Some(item.id.as_str()) {
                continue;
            }
            paint_folder_child_icon(
                ui.ctx(),
                &clip_painter,
                icon_loader,
                item,
                item_frame.icon_rect,
                item_frame.icon_radius,
                profile,
                style,
                opacity,
                tex_px,
            );
            if item_frame.label_opacity > 0.02 {
                clip_painter.text(
                    item_frame.label_center,
                    Align2::CENTER_CENTER,
                    &item.name,
                    FontId::proportional((11.0 * item_frame.label_scale).max(6.0)),
                    with_opacity(style.text_secondary, opacity * item_frame.label_opacity),
                );
            }
        }
        // Origin bottom caption & count badge cross-fade on handoff.
        if frame.thumb_detail_opacity > 0.01 {
            let cap_pos = Pos2::new(origin_tile.center().x, origin_icon.bottom() + 12.0);
            ui.painter().text(
                cap_pos,
                Align2::CENTER_CENTER,
                &folder.name,
                FontId::proportional(11.0),
                with_opacity(style.text_secondary, opacity * frame.thumb_detail_opacity),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_folder_child_icon(
    ctx: &egui::Context,
    painter: &Painter,
    icon_loader: &mut IconLoader,
    item: &AppItem,
    icon_rect: Rect,
    radius: f32,
    profile: &ThemeProfile,
    style: &ResolvedStyle,
    opacity: f32,
    tex_px: u32,
) {
    let mut surf = IconSurfaceParams::for_item(
        profile,
        item.icon_background.as_deref(),
        item.icon_opacity,
        radius,
        opacity,
    );
    surf.stroke_scale = (icon_rect.width() / ICON_INNER).clamp(0.35, 1.2);
    paint_icon_surface(ctx, painter, icon_rect, &surf);

    let tex_opt = icon_loader
        .get_or_request(IconKey {
            path: item.path.clone().unwrap_or_default(),
            custom_icon_path: item.custom_icon_path.clone(),
            size_px: tex_px,
        })
        .cloned();
    if let Some(tex) = tex_opt {
        let tex_sz = tex.resolution_vec2();
        let inner = icon_rect.shrink(2.0);
        if tex_sz.x > 0.0 && tex_sz.y > 0.0 && inner.width() > 0.0 && inner.height() > 0.0 {
            let scale = (inner.width() / tex_sz.x).min(inner.height() / tex_sz.y);
            let draw_rect = Rect::from_center_size(inner.center(), tex_sz * scale);
            painter.image(
                tex.id(),
                draw_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                with_opacity(Color32::WHITE, opacity),
            );
        }
    } else {
        painter.rect_filled(
            icon_rect,
            CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8),
            with_opacity(style.sub_panel_bg, opacity),
        );
        let initial = item
            .name
            .chars()
            .next()
            .map_or_else(|| "?".to_string(), |c| c.to_uppercase().to_string());
        painter.text(
            icon_rect.center(),
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional((icon_rect.height() * 0.36).clamp(8.0, 20.0)),
            with_opacity(style.text_hint, opacity),
        );
    }
}

fn paint_clamped_label(
    painter: &Painter,
    bounds: Rect,
    text: &str,
    color: Color32,
    opacity: f32,
    font_size: f32,
) {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_string(),
        egui::TextFormat {
            font_id: FontId::proportional(font_size),
            color: with_opacity(color, opacity),
            ..Default::default()
        },
    );
    job.halign = egui::Align::Center;
    job.wrap = egui::text::TextWrapping {
        max_width: bounds.width().max(16.0),
        max_rows: 1,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    painter.galley(
        Pos2::new(bounds.center().x, bounds.top()),
        galley,
        Color32::TRANSPARENT,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn paint_overlay_scrollbar(
    ui: &mut egui::Ui,
    viewport_rect: Rect,
    content_height: f32,
    scroll: &mut SmoothScrollState,
    thumb: &mut ThumbMotionState,
    style: &ResolvedStyle,
    opacity: f32,
    anim_mode: &str,
    sys_anim: bool,
    id_salt: &str,
) {
    if content_height <= viewport_rect.height() + 1.0 || viewport_rect.height() <= 0.0 {
        return;
    }
    let now = Instant::now();
    let track_rect = Rect::from_min_max(
        Pos2::new(viewport_rect.right() - 10.0, viewport_rect.top() + 2.0),
        Pos2::new(viewport_rect.right(), viewport_rect.bottom() - 8.0),
    );
    let track_h = track_rect.height().max(24.0);
    let ratio = (viewport_rect.height() / content_height).clamp(0.05, 1.0);
    let thumb_h = (track_h * ratio).clamp(24.0, track_h);
    let travel = (track_h - thumb_h).max(1.0);
    let norm = (scroll.offset / scroll.max_offset.max(1.0)).clamp(0.0, 1.0);
    let thumb_top = track_rect.top() + norm * travel;
    let thumb_hit = Rect::from_min_size(
        Pos2::new(track_rect.left(), thumb_top),
        Vec2::new(10.0, thumb_h),
    );

    let resp = ui.interact(
        track_rect,
        ui.make_persistent_id(id_salt),
        egui::Sense::click_and_drag(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ScrollBar, true, id_salt));
    let hover = resp.hovered() || thumb.dragging;
    thumb.set_hovered(hover, anim_mode, sys_anim, now);

    if resp.drag_started() {
        let pointer_y = ui
            .input(|i| i.pointer.interact_pos())
            .map_or(thumb_top, |p| p.y);
        thumb.dragging = true;
        thumb.drag_grab_y = if thumb_hit.y_range().contains(pointer_y) {
            pointer_y - thumb_top
        } else {
            thumb_h * 0.5
        };
    }
    if resp.dragged() && thumb.dragging {
        if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
            let next_norm = ((p.y - thumb.drag_grab_y - track_rect.top()) / travel).clamp(0.0, 1.0);
            scroll.set_immediate(next_norm * scroll.max_offset);
        }
    } else if !resp.dragged() {
        thumb.dragging = false;
    }
    if resp.clicked()
        && let Some(p) = ui.input(|i| i.pointer.interact_pos())
    {
        let next_norm = ((p.y - thumb_h * 0.5 - track_rect.top()) / travel).clamp(0.0, 1.0);
        scroll.set_immediate(next_norm * scroll.max_offset);
    }

    let pill_w = lerp(4.0, 6.0, thumb.hover_t);
    let alpha = lerp(0.28, 0.62, thumb.hover_t);
    let base_color = if thumb.dragging {
        style.text_primary
    } else {
        style.text_secondary
    };
    let pill_rect = Rect::from_center_size(
        Pos2::new(track_rect.center().x, thumb_top + thumb_h * 0.5),
        Vec2::new(pill_w, (thumb_h - 4.0).max(16.0)),
    );
    ui.painter().rect_filled(
        pill_rect,
        CornerRadius::same(3),
        with_opacity(base_color, opacity * alpha),
    );
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_pos(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    Pos2::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::from_min_max(lerp_pos(a.min, b.min, t), lerp_pos(a.max, b.max, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_morph_keyframes_match_endpoints_and_overflow_items() {
        let win = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 640.0));
        let origin_tile = Rect::from_min_size(Pos2::new(100.0, 100.0), Vec2::new(82.0, 112.0));
        let origin_icon = Rect::from_min_size(Pos2::new(109.0, 108.0), Vec2::splat(64.0));
        let expanded = FolderExpandedLayout::compute(win, 6);
        assert_eq!(expanded.columns, 3);
        assert_eq!(expanded.rows, 2);

        let f0 = compute_folder_morph_frame(
            0.0,
            origin_tile,
            origin_icon,
            &expanded,
            6,
            32.0,
            28.0,
            0.0,
        );
        assert_eq!(f0.card_rect, origin_tile);
        assert!((f0.surface_opacity - 0.0).abs() < 1e-5);
        assert!((f0.thumb_detail_opacity - 1.0).abs() < 1e-5);
        // Item 0 sits in thumbnail slot (109+2, 108+2, 28x28).
        assert!((f0.items[0].icon_rect.left() - 111.0).abs() < 0.1);
        assert!((f0.items[0].icon_rect.width() - 28.0).abs() < 0.1);
        // Items >= 4 start below the tile clipping edge (origin_tile.bottom() + 32).
        assert!(f0.items[4].icon_rect.top() >= origin_tile.bottom() + 31.0);

        let f_mid = compute_folder_morph_frame(
            0.5,
            origin_tile,
            origin_icon,
            &expanded,
            6,
            32.0,
            28.0,
            0.0,
        );
        assert!(f_mid.card_rect.width() > origin_tile.width());
        assert!(f_mid.card_rect.width() < expanded.card_rect.width());
        assert!(f_mid.items[0].icon_rect.width() > 28.0 && f_mid.items[0].icon_rect.width() < 50.0);
        assert!((f_mid.thumb_detail_opacity - 0.0).abs() < 1e-5);

        let f1 = compute_folder_morph_frame(
            1.0,
            origin_tile,
            origin_icon,
            &expanded,
            6,
            32.0,
            28.0,
            0.0,
        );
        assert_eq!(f1.card_rect, expanded.card_rect);
        assert!((f1.corner_radius - 22.0).abs() < 1e-4);
        assert_eq!(f1.items[5].icon_rect, expanded.icon_rect(5, 0.0));
    }

    #[test]
    fn folder_overlay_close_can_interrupt_open() {
        let mut st = FolderOverlayState::default();
        let t0 = Instant::now();
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(80.0, 110.0));
        st.open("f1".into(), r, r, "Balanced", true, t0);
        assert_eq!(st.step(t0 + std::time::Duration::from_millis(190)), None);
        assert!(st.eased_progress > 0.2 && st.eased_progress < 1.0);
        assert!(!st.start_close("Balanced", true, t0 + std::time::Duration::from_millis(190)));
        assert!(st.is_closing());
        let done = st.step(t0 + std::time::Duration::from_millis(700));
        assert_eq!(done, Some(false));
        assert!(!st.is_open_or_animating());
    }

    #[test]
    fn folder_overlay_reverses_mid_close_and_settle_for_drop() {
        let mut st = FolderOverlayState::default();
        let t0 = Instant::now();
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(80.0, 110.0));
        st.open("f1".into(), r, r, "Balanced", true, t0);
        // Complete open, then start closing and reverse midway.
        let _ = st.step(t0 + std::time::Duration::from_millis(450));
        assert_eq!(st.phase, Some(FolderAnimPhase::Open));
        assert!(!st.start_close("Balanced", true, t0 + std::time::Duration::from_millis(500)));
        let _ = st.step(t0 + std::time::Duration::from_millis(620));
        assert!(st.is_closing());
        let p_before = st.eased_progress;
        assert!(p_before > 0.05 && p_before < 0.95);
        st.open(
            "f1".into(),
            r,
            r,
            "Balanced",
            true,
            t0 + std::time::Duration::from_millis(620),
        );
        assert_eq!(st.phase, Some(FolderAnimPhase::Opening));
        let done = st.step(t0 + std::time::Duration::from_millis(1200));
        assert_eq!(done, Some(true));
        assert_eq!(st.phase, Some(FolderAnimPhase::Open));
        assert!((st.eased_progress - 1.0).abs() < 1e-4);

        // SettleForDrop snaps an opening/open/closing overlay cleanly into stationary Open.
        assert!(!st.start_close(
            "Balanced",
            true,
            t0 + std::time::Duration::from_millis(1250)
        ));
        st.settle_for_drop();
        assert_eq!(st.phase, Some(FolderAnimPhase::Open));
        assert!((st.eased_progress - 1.0).abs() < 1e-4);
    }
}
