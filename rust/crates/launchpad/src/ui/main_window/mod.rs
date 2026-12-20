mod actions;
mod category_bar;
mod category_page;
mod drag_layer;
mod external_drop;
mod grid_view;
mod header;
mod overlays;
mod plugin_host;
mod status_bar;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align, Color32, CornerRadius, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use lp_core::config::{AppCategory, AppEntry, AppFolder, AppItem, LauncherConfig};
use lp_core::entries::should_show_category_tab;
use lp_core::motion::{AnimationMode, duration_ms, easing};

use crate::drag::{
    DragArrivalMotion, DragEntryMeta, DragSession, FolderCollapseMotion, MergeMorphState,
    PendingPress, TileMotionTracker,
};
use crate::grid::{GridLayout, IconHoverState, IconMetrics, SmoothScrollState, ThumbMotionState};
use crate::icon_loader::IconLoader;
use crate::launcher::AppLauncher;
use crate::plugins::{PluginUi, publish_render_context};
use crate::ui::background::BackgroundController;
use crate::ui::dialogs::ModalDialog;
use crate::ui::folder::{FolderOverlayState, PostFolderAction};
use crate::ui::icon_appearance::IconAppearanceDialogState;
use crate::ui::menu::ContextMenuState;
use crate::ui::nav::{FocusTarget, NavCandidate, NavigationState};
use crate::ui::search::SearchOverlayState;
use crate::ui::style::{ResolvedStyle, StyleTransition, with_opacity};
use crate::ui::{CategoryPanState, ToastState};
use lp_plugins::PluginHost;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostRequest {
    None,
    HideWindow,
    ExitApp,
    StartDragMove,
    SaveConfig,
    OpenSettings,
    OpenPluginSettings,
    OpenThemeCenter,
}

#[derive(Debug, Clone)]
pub struct HostUiEnv {
    pub hwnd_raw: isize,
    pub data_dir: PathBuf,
    pub system_dark: bool,
    pub system_animations: bool,
    pub double_click_ms: u32,
    pub drag_threshold: (f32, f32),
    pub is_self_test: bool,
    pub card_opacity: f32,
    pub card_scale: f32,
    pub plugins: Option<Arc<PluginHost>>,
}

impl Default for HostUiEnv {
    fn default() -> Self {
        Self {
            hwnd_raw: 0,
            data_dir: lp_platform::paths::data_dir(),
            system_dark: false,
            system_animations: true,
            double_click_ms: 500,
            drag_threshold: (4.0, 4.0),
            is_self_test: false,
            card_opacity: 1.0,
            card_scale: 1.0,
            plugins: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct SlideAnim {
    start_x: f32,
    started_at: Instant,
    duration_ms: f32,
    mode: AnimationMode,
}

/// Self-contained UI state machine shared by the live D3D11 window (`AppRunner`) and headless `egui_kittest`.
pub struct MainWindowState {
    pub(crate) page: category_page::PageDisplay,
    pub(crate) cached_pages: Vec<String>,
    pub config: LauncherConfig,
    pub active_category_id: Option<String>,
    pub style_transition: StyleTransition,
    pub background: BackgroundController,
    pub category_pan: CategoryPanState,
    pub grid_scroll: SmoothScrollState,
    pub grid_thumb: ThumbMotionState,
    pub grid_hover: IconHoverState,
    pub nav: NavigationState,
    pub folder: FolderOverlayState,
    pub context_menu: ContextMenuState,
    pub dialog: Option<ModalDialog>,
    pub icon_appearance_dialog: Option<IconAppearanceDialogState>,
    pub search: SearchOverlayState,
    pub toast: ToastState,
    pub pending_press: Option<PendingPress>,
    pub drag_session: Option<DragSession>,
    pub(super) drag_entry_snapshot: Option<AppEntry>,
    pub(super) drag_loc_map: HashMap<String, (usize, usize)>,
    pub grid_motion: TileMotionTracker,
    pub folder_motion: TileMotionTracker,
    pub merge_morph: MergeMorphState,
    pub(super) arrival_anim: Option<(DragArrivalMotion, AppEntry, bool)>,
    pub(super) collapse_anims: Vec<(FolderCollapseMotion, AppFolder, AppItem)>,
    pub(super) suppress_click_this_frame: bool,
    pub(super) status_flash: Option<(String, Instant)>,
    slide_anim: Option<SlideAnim>,
    pub(super) last_grid_layout: Option<(GridLayout, Pos2, Rect, usize)>,
    pub(super) last_tab_rects: Vec<(Option<String>, Rect, f32, f32)>,
    pub(super) last_strip_rect: Option<Rect>,
    cached_locs_key: Option<(Option<String>, usize, usize)>,
    pub(super) cached_locs: Vec<(usize, usize)>,
    pub(super) config_dirty: bool,
    pub(super) window_hide_requested: bool,
    pub(super) open_settings_requested: bool,
    pub(super) open_theme_center_requested: bool,
    pub plugins: Option<PluginUi>,
}

pub(super) struct DragContext {
    pub(super) grid_base: Vec<String>,
    pub(super) meta_by_id: HashMap<String, DragEntryMeta>,
    pub(super) open_folder: Option<(String, Vec<String>)>,
}

impl MainWindowState {
    pub fn new(config: LauncherConfig, system_dark: bool) -> Self {
        let initial_profile = lp_core::theme::resolve(&config, None, system_dark);
        let initial_style = ResolvedStyle::from_profile(&initial_profile);
        let background = BackgroundController::new(&initial_profile);
        Self {
            config,
            page: Default::default(),
            cached_pages: Vec::new(),
            active_category_id: None,
            style_transition: StyleTransition::new(initial_style),
            background,
            category_pan: CategoryPanState::default(),
            grid_scroll: SmoothScrollState::default(),
            grid_thumb: ThumbMotionState::default(),
            grid_hover: IconHoverState::default(),
            nav: NavigationState::default(),
            folder: FolderOverlayState::default(),
            context_menu: ContextMenuState::default(),
            dialog: None,
            icon_appearance_dialog: None,
            search: SearchOverlayState::default(),
            toast: ToastState::default(),
            pending_press: None,
            drag_session: None,
            drag_entry_snapshot: None,
            drag_loc_map: HashMap::new(),
            grid_motion: TileMotionTracker::default(),
            folder_motion: TileMotionTracker::default(),
            merge_morph: MergeMorphState::default(),
            arrival_anim: None,
            collapse_anims: Vec::new(),
            suppress_click_this_frame: false,
            status_flash: None,
            slide_anim: None,
            last_grid_layout: None,
            last_tab_rects: Vec::new(),
            last_strip_rect: None,
            cached_locs_key: None,
            cached_locs: Vec::new(),
            config_dirty: false,
            window_hide_requested: false,
            open_settings_requested: false,
            open_theme_center_requested: false,
            plugins: None,
        }
    }

    pub fn invalidate_entry_cache(&mut self) {
        self.cached_locs_key = None;
    }

    pub(super) fn ensure_entry_locs(&mut self) -> &[(usize, usize)] {
        let total_raw: usize = self.config.categories.iter().map(|c| c.entries.len()).sum();
        let key = (
            self.active_category_id.clone(),
            self.config.global_order.len(),
            total_raw,
        );
        if self.cached_locs_key.as_ref() == Some(&key) {
            return &self.cached_locs;
        }
        self.cached_locs.clear();
        if let Some(cat_id) = self.active_category_id.as_deref()
            && let Some((ci, cat)) = self
                .config
                .categories
                .iter()
                .enumerate()
                .find(|(_, c)| c.id == cat_id)
        {
            for (ei, entry) in cat.entries.iter().enumerate() {
                if entry.is_visible() {
                    self.cached_locs.push((ci, ei));
                }
            }
            self.cached_locs_key = Some(key);
            return &self.cached_locs;
        }

        let mut by_id = HashMap::<&str, (usize, usize)>::with_capacity(total_raw);
        for (ci, cat) in self.config.categories.iter().enumerate() {
            for (ei, entry) in cat.entries.iter().enumerate() {
                if entry.is_visible()
                    && let Some(id) = entry.id()
                {
                    by_id.insert(id, (ci, ei));
                }
            }
        }
        let mut seen = HashSet::<&str>::with_capacity(by_id.len());
        self.cached_locs.reserve(by_id.len());
        for id in &self.config.global_order {
            if let Some(&loc) = by_id.get(id.as_str())
                && seen.insert(id.as_str())
            {
                self.cached_locs.push(loc);
            }
        }
        for (ci, cat) in self.config.categories.iter().enumerate() {
            for (ei, entry) in cat.entries.iter().enumerate() {
                if entry.is_visible()
                    && let Some(id) = entry.id()
                    && seen.insert(id)
                {
                    self.cached_locs.push((ci, ei));
                }
            }
        }
        self.cached_locs_key = Some(key);
        &self.cached_locs
    }

    pub fn active_category(&self) -> Option<&AppCategory> {
        let id = self.active_category_id.as_deref()?;
        self.config.categories.iter().find(|c| c.id == id)
    }

    pub fn active_category_mut(&mut self) -> Option<&mut AppCategory> {
        let id = self.active_category_id.as_deref()?;
        self.config.categories.iter_mut().find(|c| c.id == id)
    }

    pub fn visible_tabs(&self) -> Vec<&AppCategory> {
        self.config
            .categories
            .iter()
            .filter(|c| should_show_category_tab(&self.config, c))
            .collect()
    }

    pub fn tab_ids_ordered(&self) -> Vec<Option<String>> {
        let mut out = vec![None];
        for c in self.visible_tabs() {
            out.push(Some(c.id.clone()));
        }
        out
    }

    pub fn collected_entries(&self) -> Vec<AppEntry> {
        if let Some(cat) = self.active_category() {
            return cat.visible_entries().cloned().collect();
        }
        let mut by_id = HashMap::<&str, &AppEntry>::new();
        for cat in &self.config.categories {
            for entry in cat.visible_entries() {
                if let Some(id) = entry.id() {
                    by_id.insert(id, entry);
                }
            }
        }
        let mut out = Vec::with_capacity(by_id.len());
        let mut seen = HashSet::<&str>::new();
        for id in &self.config.global_order {
            if let Some(&entry) = by_id.get(id.as_str())
                && seen.insert(id.as_str())
            {
                out.push(entry.clone());
            }
        }
        for cat in &self.config.categories {
            for entry in cat.visible_entries() {
                if let Some(id) = entry.id()
                    && seen.insert(id)
                {
                    out.push(entry.clone());
                }
            }
        }
        out
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, sys_anim: bool) {
        self.toast
            .show(msg, &self.config.animation_mode, sys_anim, Instant::now());
    }

    pub fn flash_status(&mut self, msg: impl Into<String>) {
        self.status_flash = Some((msg.into(), Instant::now() + Duration::from_secs(3)));
    }

    pub fn take_config_dirty(&mut self) -> bool {
        if std::mem::take(&mut self.config_dirty) {
            self.invalidate_entry_cache();
            true
        } else {
            false
        }
    }

    pub fn is_modal_or_search_blocking_drop(&self) -> bool {
        self.dialog.is_some() || self.icon_appearance_dialog.is_some() || self.search.is_open()
    }

    pub fn accepts_external_drop(&self) -> bool {
        !self.is_modal_or_search_blocking_drop()
    }

    pub fn is_dragging(&self) -> bool {
        self.drag_session.is_some()
    }

    pub fn is_internal_dragging(&self) -> bool {
        self.drag_session.as_ref().is_some_and(|s| !s.is_external())
    }

    pub fn drag_next_wakeup(&self, now: Instant) -> Option<Instant> {
        let session = self.drag_session.as_ref()?;
        let pointer = session.last_pointer();
        let auto_pan = self.last_strip_rect.is_some_and(|r| {
            r.contains(pointer)
                && ((pointer.x < r.left() + 22. && self.category_pan.scroll_x > 0.)
                    || (pointer.x > r.right() - 22.
                        && self.category_pan.scroll_x < self.category_pan.max_scroll_x))
        });
        let periodic = now + Duration::from_millis(if auto_pan { 16 } else { 100 });
        match session.next_dwell_deadline(
            self.config.category_hover_seconds,
            self.config.folder_hover_seconds,
        ) {
            Some(dwell) => Some(periodic.min(dwell)),
            None => Some(periodic),
        }
    }

    pub fn on_window_shown(&mut self) {
        if self.dialog.is_some()
            || self.icon_appearance_dialog.is_some()
            || self.context_menu.is_open()
            || self.folder.is_open_or_animating()
        {
            return;
        }
        self.search.request_box_focus = true;
        self.search.files.release_box = false;
        self.nav.set_focus(FocusTarget::SearchBox, false, false);
    }

    pub fn on_window_hidden(&mut self) {
        self.page = Default::default();
        self.background.set_paused(true);
        self.search.reset();
        self.context_menu.close();
        self.dialog = None;
        self.icon_appearance_dialog = None;
        self.folder.close_now();
        self.cancel_drag_now();
        self.category_pan.cancel_press();
        self.nav.show_focus_ring = false;
        self.reset_plugin_search();
    }

    pub fn has_active_animations(&self) -> bool {
        self.style_transition.is_active()
            || self.background.is_animating()
            || self.grid_scroll.is_animating()
            || self.grid_thumb.is_animating()
            || self.grid_hover.is_animating()
            || self.folder.is_animating()
            || self.search.is_animating()
            || self.toast.is_fading()
            || self.slide_anim.is_some()
            || self.grid_motion.is_animating()
            || self.folder_motion.is_animating()
            || self.merge_morph.is_animating()
            || self.arrival_anim.is_some()
            || !self.collapse_anims.is_empty()
    }

    pub fn next_timer_deadline(&self) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        for cand in [
            self.toast.expiry_instant(),
            self.status_flash.as_ref().map(|(_, e)| *e),
        ]
        .into_iter()
        .flatten()
        {
            next = Some(match next {
                Some(prev) => prev.min(cand),
                None => cand,
            });
        }
        next
    }

    pub fn check_expiries(&mut self, now: Instant) -> bool {
        let mut changed = self.toast.check_expiry(now);
        if let Some((_, exp)) = &self.status_flash
            && now >= *exp
        {
            self.status_flash = None;
            changed = true;
        }
        changed
    }

    pub fn select_category(
        &mut self,
        next_cat_id: Option<String>,
        system_dark: bool,
        sys_anim: bool,
        now: Instant,
    ) {
        if self.folder.is_open_or_animating() && !self.folder.is_closing() {
            self.folder.post_close_action = Some(PostFolderAction::SelectTab(next_cat_id));
            self.folder
                .start_close(&self.config.animation_mode, sys_anim, now);
            return;
        }
        let tabs = self.tab_ids_ordered();
        let old_idx = tabs
            .iter()
            .position(|id| *id == self.active_category_id)
            .unwrap_or(0);
        let new_idx = tabs.iter().position(|id| *id == next_cat_id).unwrap_or(0);
        let changing = self.active_category_id != next_cat_id;
        let dir = (new_idx as isize - old_idx as isize).signum() as f32;

        self.active_category_id = next_cat_id.clone();
        self.grid_scroll.set_immediate(0.0);
        self.context_menu.close();
        self.search.reset();
        self.reset_plugin_search();

        if let (Some((content_x, w)), Some(strip)) = (
            self.last_tab_rects
                .iter()
                .find(|(id, _, _, _)| *id == next_cat_id)
                .map(|(_, _, cx, w)| (*cx, *w)),
            self.last_strip_rect,
        ) {
            self.category_pan
                .reveal_tab_rect(content_x, w, strip.width());
        }

        let active_cat = self.active_category().cloned();
        let resolved = lp_core::theme::resolve(&self.config, active_cat.as_ref(), system_dark);
        let target_style = ResolvedStyle::from_profile(&resolved);
        self.style_transition
            .set_target(target_style, &self.config.animation_mode, sys_anim, now);

        if changing {
            let mode = AnimationMode::from(self.config.animation_mode.as_str());
            let dur = duration_ms(mode, sys_anim, 230.0);
            self.slide_anim = if dur > 0.0 && dir != 0.0 {
                Some(SlideAnim {
                    start_x: dir * 28.0,
                    started_at: now,
                    duration_ms: dur,
                    mode,
                })
            } else {
                None
            };
        }
    }

    pub(super) fn find_entry_by_id(&self, entry_id: &str) -> Option<&AppEntry> {
        for cat in &self.config.categories {
            for entry in &cat.entries {
                if entry.id() == Some(entry_id) {
                    return Some(entry);
                }
            }
        }
        None
    }

    pub(super) fn find_item_anywhere(&self, entry_id: &str) -> Option<AppItem> {
        for cat in &self.config.categories {
            for entry in &cat.entries {
                match entry {
                    AppEntry::App(item) if item.id == entry_id => return Some(item.clone()),
                    AppEntry::Folder(folder) => {
                        if let Some(child) = folder.items.iter().find(|i| i.id == entry_id) {
                            return Some(child.clone());
                        }
                    }
                    _ => {}
                }
            }
        }
        None
    }

    pub(super) fn open_or_launch_entry_id(
        &mut self,
        entry_id: &str,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
        now: Instant,
    ) {
        let Some(entry) = self.find_entry_by_id(entry_id).cloned() else {
            if let Some(item) = self.find_item_anywhere(entry_id) {
                self.perform_launch_item(&item, launcher, env);
            }
            return;
        };
        match entry {
            AppEntry::App(item) => self.perform_launch_item(&item, launcher, env),
            AppEntry::Folder(folder) => {
                let metrics = IconMetrics::from_icon_size(&self.config.icon_size);
                let origin = self
                    .nav
                    .rect_of(&FocusTarget::GridEntry(folder.id.clone()))
                    .unwrap_or_else(|| {
                        Rect::from_center_size(
                            Pos2::new(450.0, 320.0),
                            Vec2::new(metrics.tile_width, metrics.tile_height),
                        )
                    });
                let icon_box = Rect::from_center_size(
                    Pos2::new(
                        origin.center().x,
                        origin.top() + 8.0 + metrics.icon_box * 0.5,
                    ),
                    Vec2::splat(metrics.icon_box),
                );
                self.open_folder_by_id(&folder.id, origin, icon_box, env, now);
            }
            AppEntry::Unknown(_) => {}
        }
    }

    pub fn open_folder_by_id(
        &mut self,
        folder_id: &str,
        tile_r: Rect,
        icon_r: Rect,
        env: &HostUiEnv,
        now: Instant,
    ) {
        // Keep the navigation anchor even when opened with a mouse. Only navigation input shows it.
        if let Some(AppEntry::Folder(f)) = self.find_entry_by_id(folder_id) {
            let target = f
                .items
                .first()
                .map(|item| FocusTarget::FolderItem(item.id.clone()))
                .unwrap_or(FocusTarget::FolderTitle);
            self.nav.set_focus(
                target,
                self.nav.show_focus_ring && !self.is_dragging(),
                false,
            );
        }
        self.folder.open(
            folder_id.to_string(),
            tile_r,
            icon_r,
            &self.config.animation_mode,
            env.system_animations,
            now,
        );
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
        icon_loader: &mut IconLoader,
    ) -> HostRequest {
        let now = Instant::now();
        let mut request = HostRequest::None;
        let _ = self.check_expiries(now);
        self.suppress_click_this_frame = false;
        {
            let ctx = ui.ctx().clone();
            self.ensure_plugins(env);
            let query = self.search.query.clone();
            self.sync_plugin_search(&query, now);
            if let Some(plugins) = self.plugins.as_mut() {
                plugins.step(now, &ctx);
                publish_render_context(
                    &ctx,
                    plugins.styles_arc(),
                    &self.config.animation_mode,
                    env.system_animations,
                );
            } else {
                publish_render_context(
                    &ctx,
                    Arc::new(Vec::new()),
                    &self.config.animation_mode,
                    env.system_animations,
                );
            }
            while let Some(msg) = self.plugins.as_mut().and_then(|p| p.take_toast()) {
                self.show_toast(msg, env.system_animations);
            }
        }

        // Sync target style in case system theme or config changed externally.
        let active_cat = self.active_category().cloned();
        let resolved_profile =
            lp_core::theme::resolve(&self.config, active_cat.as_ref(), env.system_dark);
        let target_style = ResolvedStyle::from_profile(&resolved_profile);
        self.style_transition.set_target(
            target_style,
            &self.config.animation_mode,
            env.system_animations,
            now,
        );
        let style = self.style_transition.step(now);

        self.grid_scroll.step(now);
        self.grid_thumb.step(now);
        self.grid_hover.step(now);
        self.search.step(now);
        self.toast.step(now);
        self.merge_morph.step(now);
        if let Some((mut motion, entry, is_folder_tile)) = self.arrival_anim.take()
            && motion.step(now)
        {
            self.arrival_anim = Some((motion, entry, is_folder_tile));
        }
        self.collapse_anims
            .retain_mut(|(motion, _, _)| motion.step(now));

        if self.folder.step(now) == Some(false)
            && let Some(PostFolderAction::SelectTab(next_id)) = self.folder.post_close_action.take()
        {
            self.select_category(next_id, env.system_dark, env.system_animations, now);
        }

        let slide_x = if let Some(sl) = self.slide_anim {
            let raw = (now.saturating_duration_since(sl.started_at).as_secs_f32() * 1000.0
                / sl.duration_ms.max(0.001))
            .clamp(0.0, 1.0);
            let val = sl.start_x * (1.0 - easing(sl.mode).ease(raw));
            if raw >= 1.0 {
                self.slide_anim = None;
                0.0
            } else {
                val
            }
        } else {
            0.0
        };

        let opacity = env.card_opacity.clamp(0.0, 1.0);
        let scale = env.card_scale.clamp(0.9, 1.05);
        let full_rect = ui.max_rect();
        let card_rect = Rect::from_center_size(full_rect.center(), full_rect.size() * scale);
        let corner_radius = if style.is_frosted { 8 } else { 16 };

        self.background.set_paused(false);
        let ppp = ui.ctx().pixels_per_point().max(1.0);
        let target_px = (
            (full_rect.width() * ppp).round().max(64.0) as u32,
            (full_rect.height() * ppp).round().max(64.0) as u32,
        );
        self.background.sync_profile(
            ui.ctx(),
            &resolved_profile,
            target_px,
            &self.config.animation_mode,
            env.system_animations,
            280.0,
            now,
        );
        if let Some(bg_err) = self.background.take_load_error() {
            self.show_toast(bg_err, env.system_animations);
        }

        self.background.paint(
            ui.ctx(),
            ui.painter(),
            card_rect,
            f32::from(corner_radius),
            opacity,
            now,
        );
        ui.painter().rect_stroke(
            card_rect,
            CornerRadius::same(corner_radius),
            Stroke::new(1.0, with_opacity(style.border, opacity)),
            StrokeKind::Inside,
        );

        // Pointer press clears keyboard focus ring (matches NavigationBehavior.Apply).
        if ui.input(|i| i.pointer.primary_pressed() || i.pointer.secondary_pressed()) {
            self.nav.clear_on_pointer();
        }

        // Pre-handle global keys (including Esc cancelling active drag).
        self.process_keyboard_shortcuts(ui, launcher, env, now, &mut request);

        // Advance active drag session or promote PendingPress past system drag threshold.
        self.advance_pointer_drag(ui, env, now);

        let content_rect = card_rect.shrink2(Vec2::new(18.0, 12.0));
        let mut child_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(content_rect)
                .layout(Layout::top_down(Align::Min)),
        );

        let mut nav_candidates: Vec<NavCandidate> = Vec::new();
        let modal_open = self.dialog.is_some() || self.icon_appearance_dialog.is_some();

        // Top Header (disabled when modal open or dragging)
        self.render_header(
            &mut child_ui,
            &style,
            opacity,
            &mut nav_candidates,
            modal_open || self.is_dragging(),
            env,
            &mut request,
        );
        child_ui.add_space(6.0);

        let footer_h = 28.0;
        let grid_h = (child_ui.available_height() - footer_h - 6.0).max(60.0);
        let mut grid_rect = Rect::from_min_size(
            child_ui.cursor().min,
            Vec2::new(child_ui.available_width(), grid_h),
        );
        child_ui.allocate_rect(grid_rect, Sense::hover());

        // Main virtualized grid
        let mut grid_nav = Vec::new();
        let web_page = if self
            .active_category()
            .is_some_and(|cat| cat.plugin_page.is_some())
        {
            let mut page_ui = child_ui.new_child(egui::UiBuilder::new().max_rect(grid_rect));
            self.category_page(&mut page_ui, &mut grid_rect, env, &style)
        } else {
            self.page = Default::default();
            false
        };
        if !web_page {
            self.render_main_grid(
                &mut child_ui,
                grid_rect,
                slide_x,
                &resolved_profile,
                &style,
                opacity,
                icon_loader,
                launcher,
                env,
                !modal_open && !self.search.is_open() && !self.folder.is_open_or_animating(),
                &mut grid_nav,
            );
        }
        if !self.search.is_open() && !self.folder.is_open_or_animating() {
            nav_candidates.extend(grid_nav);
        }

        // Bottom scrollable shadow above footer (matches BottomShadowBar in MainWindow.xaml:442).
        let is_scrollable =
            !web_page && self.grid_scroll.max_offset > 0.5 && !self.search.is_open();
        self.grid_thumb.set_scrollable(
            is_scrollable,
            &self.config.animation_mode,
            env.system_animations,
            now,
        );
        if self.grid_thumb.bottom_shadow_t > 0.01 {
            let alpha = (58.0 * self.grid_thumb.bottom_shadow_t * opacity).round() as u8;
            let s_rect = Rect::from_min_size(
                Pos2::new(grid_rect.left(), grid_rect.bottom() - 3.0),
                Vec2::new(grid_rect.width(), 3.0),
            );
            child_ui.painter().rect_filled(
                s_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, alpha),
            );
        }

        child_ui.add_space(6.0);
        self.render_footer(
            &mut child_ui,
            &style,
            opacity,
            env,
            launcher,
            now,
            &mut request,
        );

        if web_page {
            lp_render::begin_page_overlay(ui.painter(), card_rect);
        }
        // External drop top banner & grid insertion marker.
        self.render_external_drop_overlay(ui, card_rect, &style);

        // Folder, Search, Drag Ghost, Context Menu, Modal Dialog, and Toast overlays
        self.render_overlays(
            ui,
            card_rect,
            grid_rect,
            &resolved_profile,
            &style,
            opacity,
            launcher,
            env,
            icon_loader,
            &mut nav_candidates,
            now,
        );

        if self.open_theme_center_requested {
            self.open_theme_center_requested = false;
            request = HostRequest::OpenThemeCenter;
        }
        if self.open_settings_requested {
            self.open_settings_requested = false;
            request = HostRequest::OpenSettings;
        }
        if self.window_hide_requested {
            self.window_hide_requested = false;
            request = HostRequest::HideWindow;
        }
        if self.has_active_animations() {
            ui.ctx().request_repaint();
        } else if let Some(deadline) = self.drag_next_wakeup(now) {
            let delay = deadline.saturating_duration_since(now);
            ui.ctx().request_repaint_after(delay);
        }
        if self.config_dirty && request == HostRequest::None {
            request = HostRequest::SaveConfig;
        }
        request
    }
}
