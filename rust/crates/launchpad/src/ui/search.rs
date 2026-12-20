use std::time::{Duration, Instant};

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use lp_core::config::{AppItem, LauncherConfig, ThemeProfile};
use lp_core::i18n::t;
use lp_core::motion::{AnimationMode, duration_ms, easing};
use lp_core::search::search_apps;

use crate::grid::{IconHoverState, SmoothScrollState, ThumbMotionState};
use crate::icon_loader::{IconKey, IconLoader};
use crate::ui::folder::paint_overlay_scrollbar;
use crate::ui::nav::{FocusTarget, NavCandidate, paint_focus_ring};
use crate::ui::paint_app_placeholder;
use crate::ui::paint_texture_fit;
use crate::ui::style::{ResolvedStyle, with_opacity};
use crate::widgets::icon_surface::{IconSurfaceParams, paint_icon_surface};

pub const MAX_APP_SEARCH_RESULTS: usize = 30;
const SEARCH_TILE_W: f32 = 94.0;
const SEARCH_TILE_H: f32 = 100.0;
const SEARCH_TILE_GAP: f32 = 8.0;
const SEARCH_ICON_BOX: f32 = 52.0;

mod files;
#[derive(Default)]
pub struct SearchOverlayState {
    pub query: String,
    pub files: files::FilePane,
    pub results: Vec<AppItem>,
    pub fade_opacity: f32,
    fade_anim: Option<(Instant, f32, AnimationMode)>,
    last_activation: Option<(String, Instant)>,
    pub scroll: SmoothScrollState,
    pub thumb: ThumbMotionState,
    pub hover: IconHoverState,
    pub request_box_focus: bool,
}

impl SearchOverlayState {
    pub fn is_open(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub fn is_animating(&self) -> bool {
        self.files.animating()
            || self.fade_anim.is_some()
            || self.scroll.is_animating()
            || self.thumb.is_animating()
            || self.hover.is_animating()
    }

    pub fn reset(&mut self) {
        self.query.clear();
        self.files.cancel();
        self.results.clear();
        self.fade_opacity = 0.0;
        self.fade_anim = None;
        self.scroll = SmoothScrollState::default();
        self.request_box_focus = false;
    }

    pub fn refresh_results(
        &mut self,
        config: &LauncherConfig,
        anim_mode: &str,
        sys_anim: bool,
        now: Instant,
    ) {
        let trimmed = self.query.trim();
        if trimmed.is_empty() {
            self.files.cancel();
            self.results.clear();
            self.fade_opacity = 0.0;
            self.fade_anim = None;
            return;
        }
        self.files.queue(config);
        let was_closed =
            self.results.is_empty() && self.fade_opacity <= 0.01 && self.fade_anim.is_none();
        self.results = search_apps(config, trimmed, MAX_APP_SEARCH_RESULTS);
        if was_closed {
            let mode = AnimationMode::from(anim_mode);
            let dur = duration_ms(mode, sys_anim, 160.0);
            if dur <= 0.0 {
                self.fade_opacity = 1.0;
                self.fade_anim = None;
            } else {
                self.fade_opacity = 0.0;
                self.fade_anim = Some((now, dur, mode));
            }
        } else if self.fade_anim.is_none() {
            self.fade_opacity = 1.0;
        }
    }

    pub fn step(&mut self, now: Instant) -> bool {
        self.files.step(now);
        self.scroll.step(now);
        self.thumb.step(now);
        self.hover.step(now);
        if let Some((started, dur, mode)) = self.fade_anim {
            let raw = (now.saturating_duration_since(started).as_secs_f32() * 1000.0
                / dur.max(0.001))
            .clamp(0.0, 1.0);
            self.fade_opacity = easing(mode).ease(raw);
            if raw >= 1.0 {
                self.fade_opacity = 1.0;
                self.fade_anim = None;
            }
        }
        self.is_animating()
    }

    /// Deduplicates rapid duplicate activations of the same search item within OS double-click interval.
    pub fn try_activate(&mut self, key: &str, dedup_ms: u32, now: Instant) -> bool {
        if let Some((prev_key, prev_time)) = &self.last_activation
            && prev_key.eq_ignore_ascii_case(key)
            && now.saturating_duration_since(*prev_time)
                <= Duration::from_millis(u64::from(dedup_ms))
        {
            return false;
        }
        self.last_activation = Some((key.to_string(), now));
        true
    }
}

pub enum SearchUiAction {
    LaunchItem(Box<AppItem>),
    ExecutePlugin {
        plugin_id: String,
        command: String,
        value: Option<String>,
    },
    Locate(std::path::PathBuf),
    CloseSearch,
}

#[allow(clippy::too_many_arguments)]
pub fn render_search_overlay(
    ui: &mut egui::Ui,
    grid_area_rect: Rect,
    state: &mut SearchOverlayState,
    profile: &ThemeProfile,
    style: &ResolvedStyle,
    opacity: f32,
    anim_mode: &str,
    sys_anim: bool,
    focused: Option<&FocusTarget>,
    show_focus_ring: bool,
    nav_out: &mut Vec<NavCandidate>,
    icon_loader: &mut IconLoader,
    plugin_results: &[crate::plugins::PluginSearchItem],
    actions: &mut Vec<SearchUiAction>,
) {
    let now = Instant::now();
    let eff_opacity = opacity * state.fade_opacity.clamp(0.0, 1.0);
    let panel_rect = grid_area_rect.shrink2(Vec2::new(0.0, 2.0));

    // Interactive results are below; header clicks do not touch underlying grid (interactive = false).

    ui.painter().rect_filled(
        panel_rect,
        CornerRadius::same(16),
        with_opacity(style.panel_bg, eff_opacity),
    );
    ui.painter().rect_stroke(
        panel_rect,
        CornerRadius::same(16),
        Stroke::new(1.0, with_opacity(style.border, eff_opacity)),
        StrokeKind::Inside,
    );

    let inner = panel_rect.shrink(14.0);
    // Header
    ui.painter().text(
        Pos2::new(inner.left(), inner.top() + 10.0),
        Align2::LEFT_CENTER,
        t("搜索结果"),
        FontId::proportional(15.0),
        with_opacity(style.text_primary, eff_opacity),
    );
    let count_text = format!(
        "{} {}   ·   {} {}",
        t("已添加应用"),
        state.results.len(),
        t("电脑文件"),
        state.files.results.total
    );
    ui.painter().text(
        Pos2::new(inner.left(), inner.top() + 28.0),
        Align2::LEFT_CENTER,
        count_text,
        FontId::proportional(10.5),
        with_opacity(style.text_hint, eff_opacity),
    );

    let close_rect = Rect::from_min_size(
        Pos2::new(inner.right() - 28.0, inner.top()),
        Vec2::new(28.0, 26.0),
    );
    let close_resp = ui.interact(
        close_rect,
        ui.make_persistent_id("search_close_btn"),
        Sense::click(),
    );
    close_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("关闭")));
    ui.painter().rect_filled(
        close_rect,
        CornerRadius::same(8),
        with_opacity(
            if close_resp.hovered() {
                style.hover
            } else {
                style.sub_panel_bg
            },
            eff_opacity,
        ),
    );
    ui.painter().rect_stroke(
        close_rect,
        CornerRadius::same(8),
        Stroke::new(1.0, with_opacity(style.border, eff_opacity)),
        StrokeKind::Inside,
    );
    ui.painter().text(
        close_rect.center(),
        Align2::CENTER_CENTER,
        "×",
        FontId::proportional(14.0),
        with_opacity(style.text_primary, eff_opacity),
    );
    if close_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if close_resp.clicked() {
        actions.push(SearchUiAction::CloseSearch);
    }

    let body_top = inner.top() + 44.0;
    let footer_hint_h = 20.0;
    let full_body_rect = Rect::from_min_max(
        Pos2::new(inner.left(), body_top),
        Pos2::new(
            inner.right(),
            (inner.bottom() - footer_hint_h).max(body_top + 40.0),
        ),
    );
    let plugin_rows = plugin_results
        .len()
        .min(4)
        .min(((full_body_rect.height() - 175.) / 40.) as usize);
    let plugin_area_h = if plugin_rows > 0 {
        24.0 + plugin_rows as f32 * 40.0 + 4.0
    } else {
        0.0
    };
    let body_rect = if plugin_area_h > 0.0 {
        Rect::from_min_max(
            full_body_rect.min,
            Pos2::new(
                full_body_rect.right(),
                (full_body_rect.bottom() - plugin_area_h).max(full_body_rect.top() + 40.0),
            ),
        )
    } else {
        full_body_rect
    };

    let mut body_rect = body_rect;
    if state.files.source.is_some() {
        let app_h = if state.results.is_empty() {
            0.
        } else {
            (body_rect.height() * 0.48)
                .clamp(86., 138.)
                .min((body_rect.height() - 92.).max(0.))
        };
        let file_area = Rect::from_min_max(
            egui::pos2(body_rect.left(), body_rect.top() + app_h),
            body_rect.max,
        );
        body_rect.max.y = body_rect.top() + app_h;
        state.files.render(
            ui,
            file_area,
            style,
            eff_opacity,
            anim_mode,
            sys_anim,
            focused,
            show_focus_ring,
            actions,
        );
    }
    if !state.results.is_empty() && body_rect.height() > 26. {
        ui.painter().text(
            Pos2::new(body_rect.left() + 2.0, body_rect.top() + 10.0),
            Align2::LEFT_CENTER,
            t("已添加应用"),
            FontId::proportional(12.0),
            with_opacity(style.text_secondary, eff_opacity),
        );
        let grid_rect = Rect::from_min_max(
            Pos2::new(body_rect.left(), body_rect.top() + 26.0),
            body_rect.max,
        );
        let stride_x = SEARCH_TILE_W + SEARCH_TILE_GAP;
        let stride_y = SEARCH_TILE_H + SEARCH_TILE_GAP;
        let cols = ((grid_rect.width() + SEARCH_TILE_GAP) / stride_x)
            .floor()
            .max(1.0) as usize;
        state.files.columns = cols;
        let rows = state.results.len().div_ceil(cols);
        let content_h = (rows as f32) * stride_y;
        let max_scroll = (content_h - grid_rect.height()).max(0.0);
        state.scroll.clamp_bounds(max_scroll);

        if ui.rect_contains_pointer(grid_rect) {
            let delta = ui.input(|i| i.smooth_scroll_delta.y);
            if delta.abs() > 0.01
                && state
                    .scroll
                    .on_wheel(delta, grid_rect.height(), anim_mode, sys_anim, now)
            {
                ui.ctx().request_repaint();
            }
        }

        // Keep keyboard/gamepad focused item in view.
        for (idx, item) in state.results.iter().enumerate() {
            if focused == Some(&FocusTarget::SearchResult(item.id.clone())) {
                let top = (idx / cols) as f32 * stride_y;
                state
                    .scroll
                    .ensure_visible(top, top + SEARCH_TILE_H, grid_rect.height());
            }
        }

        let clip = ui.painter().with_clip_rect(grid_rect);
        let tex_px = (SEARCH_ICON_BOX * ui.ctx().pixels_per_point().max(1.0))
            .round()
            .clamp(16.0, 256.0) as u32;
        let mut hovered_id: Option<String> = None;

        for idx in 0..state.results.len() {
            let item = &state.results[idx];
            let col = idx % cols;
            let row = idx / cols;
            let tile = Rect::from_min_size(
                Pos2::new(
                    grid_rect.left() + (col as f32) * stride_x,
                    grid_rect.top() - state.scroll.offset + (row as f32) * stride_y,
                ),
                Vec2::new(SEARCH_TILE_W, SEARCH_TILE_H),
            );
            if tile.bottom() < grid_rect.top() - stride_y
                || tile.top() > grid_rect.bottom() + stride_y
            {
                continue;
            }
            let interact_rect = tile.intersect(grid_rect);
            let resp = if interact_rect.is_positive() {
                let r = ui.interact(
                    interact_rect,
                    ui.make_persistent_id(("search_res", &item.id, idx)),
                    Sense::click(),
                );
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.name));
                nav_out.push(NavCandidate {
                    target: FocusTarget::SearchResult(item.id.clone()),
                    rect: interact_rect,
                });
                Some(r)
            } else {
                None
            };
            let is_hov = resp.as_ref().is_some_and(egui::Response::hovered);
            if is_hov {
                hovered_id = Some(item.id.clone());
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let is_kbd =
                show_focus_ring && focused == Some(&FocusTarget::SearchResult(item.id.clone()));

            clip.rect_filled(
                tile,
                CornerRadius::same(12),
                with_opacity(
                    if is_hov {
                        style.hover
                    } else {
                        style.sub_panel_bg
                    },
                    eff_opacity,
                ),
            );
            clip.rect_stroke(
                tile,
                CornerRadius::same(12),
                Stroke::new(
                    if is_kbd { 1.5 } else { 1.0 },
                    with_opacity(
                        if is_kbd { style.accent } else { style.border },
                        eff_opacity,
                    ),
                ),
                StrokeKind::Inside,
            );

            state
                .hover
                .set_hovered(&item.id, is_hov, anim_mode, sys_anim, now);
            let icon_scale = state.hover.scale_for(&item.id);
            let icon_box = Rect::from_center_size(
                Pos2::new(tile.center().x, tile.top() + 8.0 + SEARCH_ICON_BOX * 0.5),
                Vec2::splat(SEARCH_ICON_BOX * icon_scale),
            );
            let surf = IconSurfaceParams::for_item(
                profile,
                item.icon_background.as_deref(),
                item.icon_opacity,
                12.0 * icon_scale,
                eff_opacity,
            );
            paint_icon_surface(ui.ctx(), &clip, icon_box, &surf);
            let tex_opt = icon_loader
                .get_or_request(IconKey {
                    path: item.path.clone().unwrap_or_default(),
                    custom_icon_path: item.custom_icon_path.clone(),
                    size_px: tex_px,
                })
                .cloned();
            if let Some(tex) = tex_opt {
                paint_texture_fit(&clip, &tex, icon_box.shrink(4.0), eff_opacity);
            } else {
                paint_app_placeholder(&clip, icon_box, &item.name, style, eff_opacity);
            }

            let label_rect = Rect::from_min_size(
                Pos2::new(tile.left() + 8.0, tile.top() + SEARCH_ICON_BOX + 14.0),
                Vec2::new(78.0, 22.0),
            );
            let mut job = egui::text::LayoutJob::single_section(
                item.name.clone(),
                egui::TextFormat {
                    font_id: FontId::proportional(11.0),
                    color: with_opacity(style.text_primary, eff_opacity),
                    ..Default::default()
                },
            );
            job.halign = egui::Align::Center;
            job.wrap = egui::text::TextWrapping {
                max_width: label_rect.width(),
                max_rows: 1,
                break_anywhere: false,
                overflow_character: Some('…'),
            };
            let galley = clip.layout_job(job);
            clip.galley(
                Pos2::new(label_rect.center().x, label_rect.top()),
                galley,
                Color32::TRANSPARENT,
            );
            if is_kbd {
                paint_focus_ring(&clip, tile, 12.0, style, eff_opacity);
            }

            if let Some(r) = resp
                && r.clicked()
            {
                actions.push(SearchUiAction::LaunchItem(Box::new(item.clone())));
            }
        }
        state
            .hover
            .clear_except(hovered_id.as_deref(), anim_mode, sys_anim, now);

        if max_scroll > 0.0 {
            paint_overlay_scrollbar(
                ui,
                grid_rect,
                content_h,
                &mut state.scroll,
                &mut state.thumb,
                style,
                eff_opacity,
                anim_mode,
                sys_anim,
                "search_scrollbar",
            );
        }
    }

    if plugin_rows > 0 {
        let plugins_top = full_body_rect.bottom() - plugin_area_h + 4.0;
        ui.painter().text(
            Pos2::new(full_body_rect.left() + 2.0, plugins_top + 8.0),
            Align2::LEFT_CENTER,
            t("插件结果"),
            FontId::proportional(11.5),
            with_opacity(style.text_secondary, eff_opacity),
        );
        for (idx, item) in plugin_results.iter().take(4).enumerate() {
            let row_rect = Rect::from_min_size(
                Pos2::new(
                    full_body_rect.left(),
                    plugins_top + 20.0 + idx as f32 * 40.0,
                ),
                Vec2::new(full_body_rect.width(), 36.0),
            );
            let resp = ui.interact(
                row_rect,
                ui.make_persistent_id((
                    "plugin_search_result",
                    idx,
                    &item.plugin_id,
                    &item.result.command,
                )),
                Sense::click(),
            );
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, &item.result.title)
            });
            let hovered = resp.hovered();
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            ui.painter().rect_filled(
                row_rect,
                CornerRadius::same(9),
                with_opacity(
                    if hovered {
                        style.hover
                    } else {
                        style.sub_panel_bg
                    },
                    eff_opacity,
                ),
            );
            ui.painter().rect_stroke(
                row_rect,
                CornerRadius::same(9),
                Stroke::new(1.0, with_opacity(style.border, eff_opacity)),
                StrokeKind::Inside,
            );
            let clip = ui
                .painter()
                .with_clip_rect(row_rect.shrink2(Vec2::new(10.0, 2.0)));
            clip.text(
                Pos2::new(row_rect.left() + 12.0, row_rect.top() + 11.0),
                Align2::LEFT_CENTER,
                &item.result.title,
                FontId::proportional(12.5),
                with_opacity(style.text_primary, eff_opacity),
            );
            let detail = match &item.result.description {
                Some(desc) if !desc.is_empty() => format!("{} · {}", item.plugin_name, desc),
                _ => item.plugin_name.clone(),
            };
            clip.text(
                Pos2::new(row_rect.left() + 12.0, row_rect.top() + 27.0),
                Align2::LEFT_CENTER,
                detail,
                FontId::proportional(10.5),
                with_opacity(style.text_hint, eff_opacity),
            );
            if resp.clicked() {
                actions.push(SearchUiAction::ExecutePlugin {
                    plugin_id: item.plugin_id.clone(),
                    command: item.result.command.clone(),
                    value: item.result.value.clone(),
                });
            }
        }
    }

    ui.painter().text(
        Pos2::new(inner.left() + 2.0, inner.bottom() - 8.0),
        Align2::LEFT_CENTER,
        t("回车选择结果，方向键移动，再次回车启动应用或定位文件"),
        FontId::proportional(10.5),
        with_opacity(style.text_hint, eff_opacity),
    );
}
