use std::time::Instant;

use egui::{Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use lp_core::config::{AppEntry, AppFolder, ThemeProfile};

use super::{HostUiEnv, MainWindowState};
use crate::drag::PendingPress;
use crate::drag::{DragSession, DropTarget};
use crate::grid::{IconMetrics, tile_hit_test, tile_rect, visible_index_range};
use crate::icon_loader::{IconKey, IconLoader};
use crate::launcher::AppLauncher;
use crate::ui::folder::paint_overlay_scrollbar;
use crate::ui::menu::{build_blank_menu, build_entry_menu};
use crate::ui::nav::{FocusTarget, NavCandidate, paint_focus_ring};
use crate::ui::style::{ResolvedStyle, mix_rgb, with_opacity};
use crate::ui::{paint_app_placeholder, paint_texture_fit, paint_two_line_label};
use crate::widgets::icon_surface::{IconSurfaceParams, paint_icon_surface};

enum GridTileSource {
    Config(usize, usize),
    DragSnapshot,
}

impl MainWindowState {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_main_grid(
        &mut self,
        ui: &mut egui::Ui,
        grid_rect: Rect,
        slide_x: f32,
        profile: &ThemeProfile,
        style: &ResolvedStyle,
        opacity: f32,
        icon_loader: &mut IconLoader,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
        interactive: bool,
        nav_out: &mut Vec<NavCandidate>,
    ) {
        let now = Instant::now();
        let metrics = IconMetrics::from_icon_size(&self.config.icon_size);
        let drag_active = self.is_dragging();
        let internal_drag = self.drag_session.as_ref().is_some_and(|s| !s.is_external());
        let dragged_id = self
            .drag_session
            .as_ref()
            .and_then(DragSession::dragged_id)
            .map(str::to_string);

        let entry_count = if internal_drag {
            self.drag_session
                .as_ref()
                .map_or(0, |s| s.grid_preview_order().len())
        } else {
            self.ensure_entry_locs().len()
        };

        let avail_w = grid_rect.width().max(metrics.tile_width);
        let layout = crate::grid::compute_grid_layout(
            avail_w,
            entry_count,
            metrics.tile_width,
            metrics.tile_height,
        );
        let prev_scroll = self.grid_scroll.offset;
        let prev_max_scroll = self.grid_scroll.max_offset;
        let max_scroll = (layout.content_height - grid_rect.height()).max(0.0);
        self.grid_scroll.clamp_bounds(max_scroll);
        let clamp_delta = self.grid_scroll.offset - prev_scroll;
        if max_scroll < prev_max_scroll && clamp_delta.abs() > 0.01 {
            self.grid_motion.compensate_scroll_delta(clamp_delta);
        }

        if interactive && ui.rect_contains_pointer(grid_rect) {
            let delta = ui.input(|i| i.smooth_scroll_delta.y);
            if delta.abs() > 0.01
                && self.grid_scroll.on_wheel(
                    delta,
                    grid_rect.height(),
                    &self.config.animation_mode,
                    env.system_animations,
                    now,
                )
            {
                ui.ctx().request_repaint();
            }
        }

        // Scroll keyboard/gamepad-focused main grid entry into viewport.
        if interactive
            && !drag_active
            && self.nav.scroll_to_focused
            && let Some(FocusTarget::GridEntry(fid)) = &self.nav.focused
        {
            if let Some(idx) = self.cached_locs.iter().position(|&(ci, ei)| {
                self.config.categories[ci].entries[ei].id() == Some(fid.as_str())
            }) {
                let top = (idx / layout.columns.max(1)) as f32 * layout.tile_height;
                self.grid_scroll
                    .ensure_visible(top, top + layout.tile_height, grid_rect.height());
            }
            self.nav.scroll_to_focused = false;
        }

        // Grid centering margin & slide animation
        let used_w = (layout.columns as f32) * layout.tile_width;
        let pad_x = ((avail_w - used_w) * 0.5).max(0.0);
        let origin = Pos2::new(
            grid_rect.left() + pad_x + slide_x,
            grid_rect.top() - self.grid_scroll.offset,
        );
        self.last_grid_layout = Some((layout, origin, grid_rect, entry_count));

        let tex_px = metrics.target_texture_px(ui.ctx().pixels_per_point());
        let double_click = self.config.launch_mode == "Double";
        let clip = ui.painter().with_clip_rect(grid_rect);

        let range = visible_index_range(
            entry_count,
            layout.columns,
            layout.tile_height,
            self.grid_scroll.offset,
            grid_rect.height(),
        );

        let press_pos_now = if interactive
            && !drag_active
            && !self.suppress_click_this_frame
            && ui.input(|i| i.pointer.primary_pressed())
        {
            ui.input(|i| i.pointer.interact_pos()).filter(|p| {
                grid_rect.contains(*p) && !(max_scroll > 0.0 && p.x >= grid_rect.right() - 10.0)
            })
        } else {
            None
        };

        let drop_folder_highlight = self
            .drag_session
            .as_ref()
            .and_then(DragSession::drop_target)
            .and_then(|dt| match dt {
                DropTarget::IntoFolder { folder_id, .. } if self.folder.folder_id.is_none() => {
                    Some(folder_id.clone())
                }
                _ => None,
            });

        let mut hovered_entry_id: Option<String> = None;
        let mut clicked_entry: Option<(AppEntry, Rect, Rect)> = None;
        let mut right_clicked: Option<(AppEntry, Pos2)> = None;
        let tile_interactive = interactive && !drag_active && !self.suppress_click_this_frame;

        self.grid_motion.begin_frame();
        for idx in range {
            let tile_info: Option<(GridTileSource, String, bool, String)> = if internal_drag {
                let id_opt = self
                    .drag_session
                    .as_ref()
                    .and_then(|s| s.grid_preview_order().get(idx))
                    .map(String::as_str);
                if let Some(id) = id_opt {
                    if let Some(&(ci, ei)) = self.drag_loc_map.get(id)
                        && let Some(e) = self
                            .config
                            .categories
                            .get(ci)
                            .and_then(|c| c.entries.get(ei))
                        && e.id() == Some(id)
                    {
                        Some((
                            GridTileSource::Config(ci, ei),
                            id.to_string(),
                            matches!(e, AppEntry::Folder(_)),
                            e.name().unwrap_or("").to_string(),
                        ))
                    } else if let Some(snap) = &self.drag_entry_snapshot
                        && snap.id() == Some(id)
                    {
                        Some((
                            GridTileSource::DragSnapshot,
                            id.to_string(),
                            matches!(snap, AppEntry::Folder(_)),
                            snap.name().unwrap_or("").to_string(),
                        ))
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                let (ci, ei) = self.cached_locs[idx];
                let e = &self.config.categories[ci].entries[ei];
                Some((
                    GridTileSource::Config(ci, ei),
                    e.id().unwrap_or("").to_string(),
                    matches!(e, AppEntry::Folder(_)),
                    e.name().unwrap_or("").to_string(),
                ))
            };
            let Some((tile_source, entry_id, tile_is_folder, tile_label)) = tile_info else {
                continue;
            };
            let hidden_by_open_folder =
                self.folder.folder_id.as_deref() == Some(entry_id.as_str()) && !entry_id.is_empty();
            if hidden_by_open_folder {
                continue;
            }
            let hidden_by_arrival = self
                .arrival_anim
                .as_ref()
                .is_some_and(|(m, _, _)| !m.entering_folder && m.target_entry_id == entry_id);

            let cols = layout.columns.max(1);
            let target_content = Pos2::new(
                (idx % cols) as f32 * layout.tile_width,
                (idx / cols) as f32 * layout.tile_height,
            );
            let disp_content = self.grid_motion.resolve_pos(
                &entry_id,
                target_content,
                &self.config.animation_mode,
                env.system_animations,
                now,
            );
            let rect = Rect::from_min_size(
                origin + disp_content.to_vec2(),
                Vec2::new(layout.tile_width, layout.tile_height),
            );
            let interact_rect = rect.intersect(grid_rect);

            if let Some(pp) = press_pos_now
                && interact_rect.contains(pp)
                && !entry_id.is_empty()
            {
                self.pending_press = Some(PendingPress::Grid {
                    entry_id: entry_id.clone(),
                    is_folder: tile_is_folder,
                    start_pos: pp,
                    tile_rect: rect,
                });
            }

            let resp = if tile_interactive && interact_rect.is_positive() {
                let id = ui.make_persistent_id(("entry_tile", &entry_id));
                let r = ui.interact(interact_rect, id, Sense::click());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tile_label));
                if !entry_id.is_empty() {
                    nav_out.push(NavCandidate {
                        target: FocusTarget::GridEntry(entry_id.clone()),
                        rect: interact_rect,
                    });
                }
                Some(r)
            } else {
                None
            };

            let hovered = tile_interactive && resp.as_ref().is_some_and(egui::Response::hovered);
            if hovered {
                hovered_entry_id = Some(entry_id.clone());
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            self.grid_hover.set_hovered(
                &entry_id,
                hovered,
                &self.config.animation_mode,
                env.system_animations,
                now,
            );
            let hover_scale = if drag_active {
                1.0
            } else {
                self.grid_hover.scale_for(&entry_id)
            };

            if drop_folder_highlight.as_deref() == Some(entry_id.as_str()) {
                clip.rect_filled(
                    rect.shrink(2.0),
                    CornerRadius::same(12),
                    Color32::from_rgba_unmultiplied(
                        style.accent_deep.r(),
                        style.accent_deep.g(),
                        style.accent_deep.b(),
                        32,
                    ),
                );
                clip.rect_stroke(
                    rect.shrink(2.0),
                    CornerRadius::same(12),
                    Stroke::new(2.0, with_opacity(style.drag_highlight, opacity)),
                    StrokeKind::Inside,
                );
            }

            let is_merge_target =
                self.merge_morph.active_target_id.as_deref() == Some(entry_id.as_str());
            if is_merge_target {
                clip.rect_stroke(
                    rect.shrink(2.0),
                    CornerRadius::same(12),
                    Stroke::new(2.0, with_opacity(style.accent, opacity)),
                    StrokeKind::Inside,
                );
            }

            let mut tile_opacity = opacity;
            let mut tile_scale = hover_scale;
            if dragged_id.as_deref() == Some(entry_id.as_str()) {
                tile_opacity *= 0.35;
            }
            if let Some((ms, mo)) = self.merge_morph.app_visual_override(&entry_id) {
                tile_scale *= ms;
                tile_opacity *= mo;
            }
            if let Some((col_m, _, _)) = self
                .collapse_anims
                .iter()
                .find(|(m, _, _)| m.remaining_item_id == entry_id)
            {
                tile_scale *= col_m.incoming_scale;
                tile_opacity *= col_m.incoming_opacity;
            }

            let icon_box_base = Rect::from_center_size(
                Pos2::new(rect.center().x, rect.top() + 8.0 + metrics.icon_box * 0.5),
                Vec2::splat(metrics.icon_box),
            );

            let entry_ref: Option<&AppEntry> = match tile_source {
                GridTileSource::Config(ci, ei) => self
                    .config
                    .categories
                    .get(ci)
                    .and_then(|c| c.entries.get(ei)),
                GridTileSource::DragSnapshot => self.drag_entry_snapshot.as_ref(),
            };
            let Some(entry) = entry_ref else {
                continue;
            };

            if !hidden_by_arrival && tile_opacity > 0.01 {
                paint_entry_tile_visual(
                    ui.ctx(),
                    &clip,
                    entry,
                    rect,
                    tile_scale,
                    tile_opacity,
                    metrics,
                    tex_px,
                    profile,
                    style,
                    icon_loader,
                );
            }

            // Merge preview ("<Target> 等" folder growing 0.65 -> 1.0 in place).
            if is_merge_target
                && self.merge_morph.preview_opacity > 0.01
                && let AppEntry::App(target_app) = entry
            {
                let mut preview_folder =
                    AppFolder::new(self.merge_morph.active_folder_name.clone());
                preview_folder.items.push(target_app.clone());
                let preview_entry = AppEntry::Folder(preview_folder);
                let scaled_rect = Rect::from_center_size(
                    rect.center(),
                    rect.size() * self.merge_morph.preview_scale,
                );
                paint_entry_tile_visual(
                    ui.ctx(),
                    &clip,
                    &preview_entry,
                    scaled_rect,
                    1.0,
                    opacity * self.merge_morph.preview_opacity,
                    metrics,
                    tex_px,
                    profile,
                    style,
                    icon_loader,
                );
            }

            // Outgoing merge preview reversing 1.0 -> 0.65.
            for out in &self.merge_morph.outgoing {
                if out.target_id == entry_id
                    && out.opacity > 0.01
                    && let AppEntry::App(target_app) = entry
                {
                    let mut preview_folder = AppFolder::new(out.folder_name.clone());
                    preview_folder.items.push(target_app.clone());
                    let preview_entry = AppEntry::Folder(preview_folder);
                    let scaled_rect =
                        Rect::from_center_size(rect.center(), rect.size() * out.scale);
                    paint_entry_tile_visual(
                        ui.ctx(),
                        &clip,
                        &preview_entry,
                        scaled_rect,
                        1.0,
                        opacity * out.opacity,
                        metrics,
                        tex_px,
                        profile,
                        style,
                        icon_loader,
                    );
                }
            }

            // Outgoing collapsing folder snapshot scaling 1.0 -> 0.65.
            for (col_m, snap_folder, _) in &self.collapse_anims {
                if col_m.remaining_item_id == entry_id && col_m.outgoing_opacity > 0.01 {
                    let preview_entry = AppEntry::Folder(snap_folder.clone());
                    let scaled_rect =
                        Rect::from_center_size(rect.center(), rect.size() * col_m.outgoing_scale);
                    paint_entry_tile_visual(
                        ui.ctx(),
                        &clip,
                        &preview_entry,
                        scaled_rect,
                        1.0,
                        opacity * col_m.outgoing_opacity,
                        metrics,
                        tex_px,
                        profile,
                        style,
                        icon_loader,
                    );
                }
            }

            if let Some(r) = &resp {
                let triggered = match entry {
                    AppEntry::App(_) => {
                        if double_click {
                            r.double_clicked()
                        } else {
                            r.clicked()
                        }
                    }
                    AppEntry::Folder(_) => r.clicked(),
                    AppEntry::Unknown(_) => false,
                };
                if triggered {
                    clicked_entry = Some((entry.clone(), rect, icon_box_base));
                }
            }

            if tile_interactive
                && self.nav.show_focus_ring
                && self.nav.focused == Some(FocusTarget::GridEntry(entry_id.clone()))
            {
                paint_focus_ring(&clip, rect.shrink(1.0), 12.0, style, opacity);
            }

            if let Some(r) = resp
                && r.secondary_clicked()
            {
                let pos = ui
                    .input(|i| i.pointer.interact_pos())
                    .unwrap_or(rect.center());
                right_clicked = Some((entry.clone(), pos));
            }
        }
        self.grid_motion.end_frame();

        self.grid_hover.clear_except(
            if drag_active {
                None
            } else {
                hovered_entry_id.as_deref()
            },
            &self.config.animation_mode,
            env.system_animations,
            now,
        );

        // Blank area right-click
        if tile_interactive && right_clicked.is_none() {
            let blank_clicked = ui.input(|i| i.pointer.secondary_pressed())
                && ui
                    .input(|i| i.pointer.interact_pos())
                    .is_some_and(|p| grid_rect.contains(p))
                && tile_hit_test(Pos2::new(0.0, 0.0), layout, 0).is_none();
            if blank_clicked && let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let local = Pos2::new(pos.x - origin.x, pos.y - origin.y);
                if tile_hit_test(local, layout, entry_count).is_none() {
                    let plugin_commands = self.plugin_menu_commands(false);
                    self.context_menu
                        .open_at(pos, build_blank_menu(&plugin_commands));
                }
            }
        }

        if tile_interactive && max_scroll > 0.0 {
            paint_overlay_scrollbar(
                ui,
                grid_rect,
                layout.content_height,
                &mut self.grid_scroll,
                &mut self.grid_thumb,
                style,
                opacity,
                &self.config.animation_mode,
                env.system_animations,
                "main_grid_scrollbar",
            );
        }

        if let Some((entry, tile_r, icon_r)) = clicked_entry {
            match entry {
                AppEntry::App(item) => {
                    self.perform_launch_item(&item, launcher, env);
                }
                AppEntry::Folder(folder) => {
                    self.open_folder_by_id(&folder.id, tile_r, icon_r, env, now);
                }
                AppEntry::Unknown(_) => {}
            }
        }
        if let Some((entry, pos)) = right_clicked {
            let plugin_commands = self.plugin_menu_commands(true);
            let rows = build_entry_menu(
                &self.config,
                &entry,
                false,
                &|p| launcher.path_exists_local(p),
                &plugin_commands,
            );
            self.context_menu.open_at(pos, rows);
        }
    }

    pub(super) fn grid_entry_center_by_id(&mut self, entry_id: &str) -> Option<Pos2> {
        let (layout, origin, _, _) = self.last_grid_layout?;
        let _ = self.ensure_entry_locs();
        let idx = self
            .cached_locs
            .iter()
            .position(|&(ci, ei)| self.config.categories[ci].entries[ei].id() == Some(entry_id))?;
        Some(
            tile_rect(
                idx,
                layout.columns,
                layout.tile_width,
                layout.tile_height,
                origin,
            )
            .center(),
        )
    }

    pub(super) fn folder_item_center(&self, folder_id: &str, item_id: &str) -> Option<Pos2> {
        let layout = self.folder.last_layout.as_ref()?;
        let AppEntry::Folder(f) = self.find_entry_by_id(folder_id)? else {
            return None;
        };
        let idx = f.items.iter().position(|i| i.id == item_id)?;
        Some(layout.tile_rect(idx, self.folder.scroll.offset).center())
    }

    pub fn grid_tile_rect(&mut self, index: usize) -> Option<Rect> {
        let (layout, origin, _, count) = self.last_grid_layout?;
        if index >= count {
            return None;
        }
        Some(tile_rect(
            index,
            layout.columns,
            layout.tile_width,
            layout.tile_height,
            origin,
        ))
    }

    pub fn grid_tile_center(&mut self, index: usize) -> Option<Pos2> {
        self.grid_tile_rect(index).map(|r| r.center())
    }

    pub fn folder_tile_center(&self, index: usize) -> Option<Pos2> {
        let layout = self.folder.last_layout.as_ref()?;
        Some(layout.tile_rect(index, self.folder.scroll.offset).center())
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_entry_tile_visual(
    ctx: &egui::Context,
    painter: &egui::Painter,
    entry: &AppEntry,
    rect: Rect,
    icon_scale: f32,
    opacity: f32,
    metrics: IconMetrics,
    tex_px: u32,
    profile: &ThemeProfile,
    style: &ResolvedStyle,
    icon_loader: &mut IconLoader,
) {
    if opacity <= 0.005 || rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let tile_scale = (rect.width() / metrics.tile_width.max(1.0)).max(0.05);
    let icon_box_base = Rect::from_center_size(
        Pos2::new(
            rect.center().x,
            rect.top() + (8.0 + metrics.icon_box * 0.5) * tile_scale,
        ),
        Vec2::splat(metrics.icon_box * tile_scale),
    );
    let icon_box_scaled =
        Rect::from_center_size(icon_box_base.center(), icon_box_base.size() * icon_scale);

    match entry {
        AppEntry::App(item) => {
            let mut surf = IconSurfaceParams::for_item(
                profile,
                item.icon_background.as_deref(),
                item.icon_opacity,
                12.0 * tile_scale * icon_scale,
                opacity,
            );
            surf.stroke_scale = tile_scale;
            paint_icon_surface(ctx, painter, icon_box_scaled, &surf);

            let icon_inner = icon_box_scaled.shrink(5.0 * tile_scale);
            let tex_opt = icon_loader
                .get_or_request(IconKey {
                    path: item.path.clone().unwrap_or_default(),
                    custom_icon_path: item.custom_icon_path.clone(),
                    size_px: tex_px,
                })
                .cloned();
            if let Some(tex) = tex_opt {
                paint_texture_fit(painter, &tex, icon_inner, opacity);
            } else {
                paint_app_placeholder(painter, icon_box_scaled, &item.name, style, opacity);
            }
        }
        AppEntry::Folder(folder) => {
            let folder_radius =
                CornerRadius::same((13.0 * tile_scale * icon_scale).round().max(3.0) as u8);
            let surface_fill = mix_rgb(style.search_bg, style.accent_light, 0.45);
            let border_col = mix_rgb(style.border, style.accent, 0.25);
            painter.rect_filled(
                icon_box_scaled,
                folder_radius,
                with_opacity(surface_fill, opacity),
            );
            painter.rect_stroke(
                icon_box_scaled,
                folder_radius,
                Stroke::new(1.0, with_opacity(border_col, opacity)),
                StrokeKind::Inside,
            );

            let pad = 3.0 * tile_scale * icon_scale;
            let grid_box = icon_box_scaled.shrink(pad);
            let scaled_thumb_cell = grid_box.width() * 0.5;
            let scaled_thumb_inner =
                scaled_thumb_cell * (metrics.thumb_inner / metrics.thumb_cell.max(1.0));
            let thumbs = folder.thumb_items();
            let slot_bg = mix_rgb(surface_fill, style.panel_bg, 0.38);
            let slot_radius =
                CornerRadius::same((5.0 * tile_scale * icon_scale).round().max(2.0) as u8);
            for slot_idx in 0..4usize {
                let col = (slot_idx % 2) as f32;
                let row = (slot_idx / 2) as f32;
                let cell_min = Pos2::new(
                    grid_box.left() + col * scaled_thumb_cell,
                    grid_box.top() + row * scaled_thumb_cell,
                );
                let cell_rect = Rect::from_min_size(cell_min, Vec2::splat(scaled_thumb_cell));
                let surf_rect =
                    Rect::from_center_size(cell_rect.center(), Vec2::splat(scaled_thumb_inner));
                let inner = Rect::from_center_size(
                    cell_rect.center(),
                    Vec2::splat((scaled_thumb_inner - 2.0 * tile_scale).max(4.0)),
                );
                if let Some(child) = thumbs.get(slot_idx) {
                    let mut thumb_surf = IconSurfaceParams::for_item(
                        profile,
                        child.icon_background.as_deref(),
                        child.icon_opacity,
                        6.0 * tile_scale * icon_scale,
                        opacity,
                    );
                    thumb_surf.stroke_scale = (0.42 * tile_scale).clamp(0.25, 1.0);
                    paint_icon_surface(ctx, painter, surf_rect, &thumb_surf);

                    let tex_opt = icon_loader
                        .get_or_request(IconKey {
                            path: child.path.clone().unwrap_or_default(),
                            custom_icon_path: child.custom_icon_path.clone(),
                            size_px: tex_px,
                        })
                        .cloned();
                    if let Some(tex) = tex_opt {
                        paint_texture_fit(painter, &tex, inner, opacity);
                    } else {
                        paint_app_placeholder(painter, inner, &child.name, style, opacity);
                    }
                } else if folder.items.len() < 4 {
                    painter.rect_filled(
                        inner.shrink(1.0 * tile_scale),
                        slot_radius,
                        with_opacity(slot_bg, opacity * 0.55),
                    );
                }
            }
            if folder.items.len() > 4 && tile_scale >= 0.45 {
                let badge_text = folder.items.len().to_string();
                let galley = painter.layout_no_wrap(
                    badge_text,
                    FontId::proportional((9.5 * tile_scale).max(6.0)),
                    with_opacity(Color32::WHITE, opacity),
                );
                let b_size = Vec2::new(
                    (galley.size().x + 6.0 * tile_scale).max(12.0 * tile_scale),
                    14.0 * tile_scale,
                );
                let b_rect = Rect::from_min_size(
                    Pos2::new(
                        icon_box_scaled.right() - b_size.x - 4.0 * tile_scale,
                        icon_box_scaled.bottom() - b_size.y - 4.0 * tile_scale,
                    ),
                    b_size,
                );
                painter.rect_filled(
                    b_rect,
                    CornerRadius::same((6.0 * tile_scale).round() as u8),
                    with_opacity(style.accent_deep, opacity),
                );
                painter.galley(
                    Pos2::new(
                        b_rect.center().x - galley.size().x * 0.5,
                        b_rect.center().y - galley.size().y * 0.5,
                    ),
                    galley,
                    Color32::TRANSPARENT,
                );
            }
        }
        AppEntry::Unknown(_) => {}
    }

    if tile_scale >= 0.45 {
        let name = entry.name().unwrap_or("");
        let label_rect = Rect::from_min_size(
            Pos2::new(
                rect.left() + 3.0 * tile_scale,
                icon_box_base.bottom() + 5.0 * tile_scale,
            ),
            Vec2::new(
                (rect.width() - 6.0 * tile_scale).max(12.0),
                (rect.bottom() - icon_box_base.bottom() - 6.0 * tile_scale).max(12.0),
            ),
        );
        paint_two_line_label(
            painter,
            label_rect,
            name,
            with_opacity(style.text_secondary, opacity),
        );
    }
}
