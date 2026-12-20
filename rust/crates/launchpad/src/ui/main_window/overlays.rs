use std::time::Instant;

use egui::Rect;
use lp_core::config::{AppEntry, ThemeProfile};

use super::{HostUiEnv, MainWindowState};
use crate::drag::{DragSession, PendingPress};
use crate::grid::IconMetrics;
use crate::icon_loader::IconLoader;
use crate::launcher::AppLauncher;
use crate::ui::dialogs::render_modal_dialog;
use crate::ui::folder::{FolderRenderDrag, FolderUiAction, render_folder_overlay};
use crate::ui::icon_appearance::{IconAppearanceOutcome, render_icon_appearance_modal};
use crate::ui::menu::{build_entry_menu, render_context_menu};
use crate::ui::nav::{FocusTarget, NavCandidate};
use crate::ui::render_toast;
use crate::ui::search::{SearchUiAction, render_search_overlay};
use crate::ui::style::ResolvedStyle;

impl MainWindowState {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_overlays(
        &mut self,
        ui: &mut egui::Ui,
        card_rect: Rect,
        grid_rect: Rect,
        profile: &ThemeProfile,
        style: &ResolvedStyle,
        opacity: f32,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
        icon_loader: &mut IconLoader,
        nav_candidates: &mut Vec<NavCandidate>,
        now: Instant,
    ) {
        // Folder overlay (if open or morphing)
        let mut folder_nav = Vec::new();
        if let Some(fid) = self.folder.folder_id.clone()
            && let Some(AppEntry::Folder(folder_data)) = self.find_entry_by_id(&fid).cloned()
        {
            let mut folder_actions = Vec::new();
            let metrics = IconMetrics::from_icon_size(&self.config.icon_size);
            let drag_active = self.is_dragging();
            let hidden_drag_id = self
                .drag_session
                .as_ref()
                .and_then(DragSession::dragged_id)
                .map(str::to_string);
            let incoming_item = self.drag_entry_snapshot.as_ref().and_then(|e| e.as_app());
            let folder_preview = self
                .drag_session
                .as_ref()
                .filter(|s| !s.is_external())
                .map(DragSession::folder_preview_order);
            let ext_folder_ins = self
                .drag_session
                .as_ref()
                .filter(|s| s.is_external())
                .and_then(DragSession::folder_insert_hint_index);
            let mut folder_drag = FolderRenderDrag {
                drag_active,
                hidden_drag_id: hidden_drag_id.as_deref(),
                incoming_item,
                preview_order: folder_preview,
                external_insert_idx: ext_folder_ins,
                motion: &mut self.folder_motion,
                suppress_click: self.suppress_click_this_frame,
            };
            render_folder_overlay(
                ui,
                card_rect,
                &folder_data,
                &mut self.folder,
                profile,
                style,
                opacity,
                self.config.launch_mode == "Double",
                metrics,
                &self.config.animation_mode,
                env.system_animations,
                self.nav.focused.as_ref(),
                self.nav.show_focus_ring,
                &mut folder_drag,
                &mut folder_nav,
                icon_loader,
                &mut folder_actions,
            );
            for act in folder_actions {
                match act {
                    FolderUiAction::CloseRequested => {
                        self.nav.set_focus(
                            FocusTarget::GridEntry(folder_data.id.clone()),
                            false,
                            false,
                        );
                        self.folder.start_close(
                            &self.config.animation_mode,
                            env.system_animations,
                            now,
                        );
                    }
                    FolderUiAction::RenameCommitted {
                        folder_id,
                        new_name,
                    } => {
                        if lp_core::entries::rename_entry(&mut self.config, &folder_id, &new_name) {
                            self.config_dirty = true;
                        }
                    }
                    FolderUiAction::LaunchItem(item) => {
                        self.perform_launch_item(&item, launcher, env);
                    }
                    FolderUiAction::OpenItemMenu { entry, pos } => {
                        let plugin_commands = self.plugin_menu_commands(true);
                        let rows = build_entry_menu(
                            &self.config,
                            &entry,
                            true,
                            &|p| launcher.path_exists_local(p),
                            &plugin_commands,
                        );
                        self.context_menu.open_at(pos, rows);
                    }
                    FolderUiAction::PressedItem {
                        item_id,
                        pos,
                        tile_rect,
                    } => {
                        self.pending_press = Some(PendingPress::Folder {
                            item_id,
                            folder_id: folder_data.id.clone(),
                            start_pos: pos,
                            tile_rect,
                        });
                    }
                }
            }
            if !folder_nav.is_empty() {
                nav_candidates.retain(|c| !matches!(c.target, FocusTarget::GridEntry(_)));
                nav_candidates.extend(folder_nav);
            }
        } else if self.folder.folder_id.is_some() {
            self.folder.close_now();
        }

        // Search overlay
        if self.search.is_open() {
            self.search.files.poll(ui.ctx(), &self.search.query);
            if let Some(FocusTarget::SearchFile(p)) = &self.nav.focused
                && !self.search.files.results.files.iter().any(|f| f.path == *p)
            {
                self.search.request_box_focus = true;
                self.nav.set_focus(FocusTarget::SearchBox, true, false);
            }
            let mut search_actions = Vec::new();
            let mut search_nav = Vec::new();
            let plugin_results = self
                .plugins
                .as_ref()
                .map(|p| p.search.results.clone())
                .unwrap_or_default();
            render_search_overlay(
                ui,
                grid_rect,
                &mut self.search,
                profile,
                style,
                opacity,
                &self.config.animation_mode,
                env.system_animations,
                self.nav.focused.as_ref(),
                self.nav.show_focus_ring,
                &mut search_nav,
                icon_loader,
                &plugin_results,
                &mut search_actions,
            );
            nav_candidates.retain(|c| !matches!(c.target, FocusTarget::GridEntry(_)));
            nav_candidates.extend(search_nav);

            for act in search_actions {
                match act {
                    SearchUiAction::Locate(path) => self.locate_file(path, launcher, env, now),
                    SearchUiAction::LaunchItem(item) => {
                        if self.search.try_activate(&item.id, env.double_click_ms, now) {
                            self.perform_launch_item(&item, launcher, env);
                        }
                    }
                    SearchUiAction::ExecutePlugin {
                        plugin_id,
                        command,
                        value,
                    } => {
                        self.execute_plugin_command(ui.ctx(), &plugin_id, &command, value, None);
                    }
                    SearchUiAction::CloseSearch => {
                        self.search.reset();
                        self.reset_plugin_search();
                    }
                }
            }
        }

        if self.plugins.as_ref().is_some_and(|p| p.panel.is_some()) {
            crate::ui::plugin_panel::render_plugin_panel(ui, card_rect, self, style, opacity);
        }

        self.nav.last_rects = std::mem::take(nav_candidates);

        // Drag arrival animation & active floating ghost (highest z-order Foreground layer).
        self.render_drag_foreground_layers(ui, profile, style, opacity, icon_loader);

        // Custom Context Menu
        if let Some(action) =
            render_context_menu(ui, card_rect, &mut self.context_menu, style, opacity)
        {
            self.execute_menu_action(ui, action, launcher, env);
        }

        // Entry-level Icon Appearance Dialog ("图标底色与透明度…")
        let appearance_styles = self.plugin_style_snapshot();
        if let Some(outcome) = render_icon_appearance_modal(
            ui,
            card_rect,
            &mut self.icon_appearance_dialog,
            &appearance_styles,
            style,
            opacity,
        ) && let IconAppearanceOutcome::SavedEntry {
            entry_id,
            icon_background,
            icon_opacity,
        } = outcome
            && lp_core::entries::update_item_icon_appearance(
                &mut self.config,
                &entry_id,
                icon_background,
                icon_opacity,
            )
        {
            self.config_dirty = true;
            self.invalidate_entry_cache();
        }

        // Modal Dialog (Prompt / Confirm / Notify)
        if let Some(outcome) = render_modal_dialog(ui, card_rect, &mut self.dialog, style, opacity)
        {
            self.execute_dialog_outcome(outcome, launcher, env);
        }

        // Toast
        if let Some((msg, toast_alpha)) = self.toast.active_message() {
            render_toast(ui, card_rect, msg, style, opacity * toast_alpha);
        }
    }
}
