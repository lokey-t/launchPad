use std::time::Instant;

use egui::Pos2;
use lp_core::config::{AppCategory, AppEntry, AppItem};
use lp_core::entries::{
    delete_category, dissolve_folder, into_category, mark_opened, remove_entry, rename_entry, sort,
    update_item_custom_icon,
};
use lp_core::i18n::t;
use lp_platform::gamepad::GamepadAction;

use super::{HostRequest, HostUiEnv, MainWindowState};
use crate::launcher::AppLauncher;
use crate::ui::dialogs::{ConfirmKind, DialogOutcome, ModalDialog, PromptKind};
use crate::ui::icon_appearance::IconAppearanceDialogState;
use crate::ui::menu::{MenuAction, build_entry_menu};
use crate::ui::nav::{FocusTarget, NavDirection, move_in_grid};

impl MainWindowState {
    pub fn handle_gamepad_action(
        &mut self,
        action: GamepadAction,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
    ) {
        let now = Instant::now();
        if self.is_dragging() {
            if action == GamepadAction::Back {
                self.cancel_drag(env, now);
            }
            return;
        }
        self.nav.show_focus_ring = true;

        if self.dialog.is_some() || self.icon_appearance_dialog.is_some() {
            if action == GamepadAction::Back {
                self.dialog = None;
                self.icon_appearance_dialog = None;
            }
            return;
        }
        if self.context_menu.is_open() {
            if action == GamepadAction::Back {
                self.context_menu.close();
            }
            return;
        }

        match action {
            GamepadAction::Up => self.handle_direction(NavDirection::Up),
            GamepadAction::Down => self.handle_direction(NavDirection::Down),
            GamepadAction::Left => self.handle_direction(NavDirection::Left),
            GamepadAction::Right => self.handle_direction(NavDirection::Right),
            GamepadAction::Confirm => {
                self.activate_focused(launcher, env, now);
            }
            GamepadAction::Back => {
                self.handle_back(env, now);
            }
            GamepadAction::CategoryPrev => {
                self.step_category(-1, env, now);
            }
            GamepadAction::CategoryNext => {
                self.step_category(1, env, now);
            }
            GamepadAction::Menu => {
                self.open_focused_context_menu(launcher);
            }
            GamepadAction::Search => {
                self.search.request_box_focus = true;
                self.nav.set_focus(FocusTarget::SearchBox, true, false);
            }
            GamepadAction::Settings => {
                self.open_settings_requested = true;
            }
        }
    }

    fn step_category(&mut self, delta: isize, env: &HostUiEnv, now: Instant) {
        if self.folder.is_open_or_animating() {
            return;
        }
        let tabs = self.tab_ids_ordered();
        if tabs.is_empty() {
            return;
        }
        let idx = tabs
            .iter()
            .position(|id| *id == self.active_category_id)
            .unwrap_or(0) as isize;
        let next = (idx + delta).rem_euclid(tabs.len() as isize) as usize;
        self.select_category(
            tabs[next].clone(),
            env.system_dark,
            env.system_animations,
            now,
        );
        self.focus_first_grid_entry();
    }

    fn handle_back(&mut self, env: &HostUiEnv, now: Instant) {
        if self.context_menu.is_open() {
            self.context_menu.close();
        } else if self.dialog.is_some() {
            self.dialog = None;
        } else if self.folder.renaming {
            self.folder.renaming = false;
        } else if self.search.is_open() {
            self.search.reset();
            self.search.request_box_focus = true;
            self.nav.set_focus(FocusTarget::SearchBox, true, false);
        } else if self.folder.is_open_or_animating() && !self.folder.is_closing() {
            if let Some(fid) = self.folder.folder_id.clone() {
                self.nav.set_focus(FocusTarget::GridEntry(fid), true, true);
            }
            self.folder
                .start_close(&self.config.animation_mode, env.system_animations, now);
        } else {
            self.window_hide_requested = true;
        }
    }

    pub(super) fn locate_file(
        &mut self,
        path: std::path::PathBuf,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
        now: Instant,
    ) {
        if self
            .search
            .try_activate(&path.to_string_lossy(), env.double_click_ms, now)
            && let Err(err) = launcher.open_location(&path)
        {
            self.dialog = Some(ModalDialog::notify(t("文件操作失败"), err.to_string()));
        }
    }

    fn focus_first_grid_entry(&mut self) {
        self.search.request_box_focus = false;
        self.search.files.release_box = true;
        let first = self
            .ensure_entry_locs()
            .first()
            .copied()
            .and_then(|(cat, entry)| self.config.categories[cat].entries[entry].id())
            .map(|id| FocusTarget::GridEntry(id.to_owned()))
            .unwrap_or_else(|| FocusTarget::CategoryTab(self.active_category_id.clone()));
        self.nav.set_focus(first, true, true);
    }

    fn handle_direction(&mut self, dir: NavDirection) {
        if self.nav.focused == Some(FocusTarget::SearchBox) && self.search.query.is_empty() {
            self.focus_first_grid_entry();
            return;
        }
        if self.search.is_open() {
            let apps = &self.search.results;
            let files = &self.search.files.results.files;
            let cols = self.search.files.columns.max(1);
            let count = apps.len() + files.len();
            let selected = match &self.nav.focused {
                Some(FocusTarget::SearchResult(id)) => apps.iter().position(|a| &a.id == id),
                Some(FocusTarget::SearchFile(path)) => files
                    .iter()
                    .position(|f| &f.path == path)
                    .map(|i| i + apps.len()),
                _ => None,
            };
            let next = match (selected, dir) {
                (None, NavDirection::Down) => Some(0),
                (None, _) => {
                    if self.nav.move_geometric(dir) {
                        self.search.files.release_box = true;
                    }
                    return;
                }
                (Some(i), NavDirection::Up) if i < apps.len() => i.checked_sub(cols),
                (Some(i), NavDirection::Left | NavDirection::Up) => i.checked_sub(1),
                (Some(i), NavDirection::Down) if i < apps.len() => Some((i + cols).min(apps.len())),
                (Some(i), _) => Some(i + 1),
            };
            if let Some(i) = next {
                if i < count {
                    let target = if i < apps.len() {
                        FocusTarget::SearchResult(apps[i].id.clone())
                    } else {
                        FocusTarget::SearchFile(files[i - apps.len()].path.clone())
                    };
                    self.search.files.release_box = true;
                    self.nav.set_focus(target, true, true);
                }
            } else {
                self.search.request_box_focus = true;
                self.nav.set_focus(FocusTarget::SearchBox, true, false);
            }
            return;
        }

        if self.folder.is_open_or_animating() && !self.folder.is_morphing() {
            self.nav.move_geometric(dir);
            return;
        }

        if let Some(FocusTarget::GridEntry(cur_id)) = &self.nav.focused {
            let entries = self.collected_entries();
            if let Some(idx) = entries.iter().position(|e| e.id() == Some(cur_id.as_str()))
                && let Some((layout, _, _, _)) = self.last_grid_layout
                && let Some(next_idx) = move_in_grid(idx, entries.len(), layout.columns, dir)
                && let Some(next_id) = entries[next_idx].id()
            {
                self.nav
                    .set_focus(FocusTarget::GridEntry(next_id.to_string()), true, true);
                return;
            }
        }
        self.nav.move_geometric(dir);
    }

    fn activate_focused(&mut self, launcher: &mut dyn AppLauncher, env: &HostUiEnv, now: Instant) {
        let Some(focused) = self.nav.focused.clone() else {
            return;
        };
        match focused {
            FocusTarget::SearchBox => {
                if self.search.is_open() {
                    self.handle_direction(NavDirection::Down);
                } else {
                    self.focus_first_grid_entry();
                }
            }
            FocusTarget::SearchFile(path) => self.locate_file(path, launcher, env, now),
            FocusTarget::SearchResult(id) => {
                if let Some(item) = self.search.results.iter().find(|r| r.id == id).cloned()
                    && self.search.try_activate(&item.id, env.double_click_ms, now)
                {
                    self.perform_launch_item(&item, launcher, env);
                }
            }
            FocusTarget::ThemeButton => {
                self.open_theme_center_requested = true;
            }
            FocusTarget::SettingsButton => {
                self.open_settings_requested = true;
            }
            FocusTarget::NewCategoryButton => {
                self.dialog = Some(ModalDialog::new_category());
            }
            FocusTarget::CategoryTab(cat_id) => {
                self.select_category(cat_id, env.system_dark, env.system_animations, now);
            }
            FocusTarget::FolderTitle => {
                if let Some(fid) = self.folder.folder_id.clone()
                    && let Some(AppEntry::Folder(f)) = self.find_entry_by_id(&fid)
                {
                    let name = f.name.clone();
                    self.folder.renaming = true;
                    self.folder.rename_buf = name;
                    self.folder.request_rename_focus = true;
                }
            }
            FocusTarget::FolderItem(id) | FocusTarget::GridEntry(id) => {
                self.open_or_launch_entry_id(&id, launcher, env, now);
            }
        }
    }

    fn open_focused_context_menu(&mut self, launcher: &dyn AppLauncher) {
        let Some(target) = self.nav.focused.clone() else {
            return;
        };
        let entry_id = match target {
            FocusTarget::GridEntry(id) | FocusTarget::FolderItem(id) => id,
            _ => return,
        };
        let Some(entry) = self.find_entry_by_id(&entry_id).cloned() else {
            return;
        };
        let anchor = self
            .nav
            .rect_of(&FocusTarget::GridEntry(entry_id.clone()))
            .or_else(|| self.nav.rect_of(&FocusTarget::FolderItem(entry_id)))
            .map_or(Pos2::new(180.0, 180.0), |r| r.center());
        let plugin_commands = self.plugin_menu_commands(true);
        let rows = build_entry_menu(
            &self.config,
            &entry,
            self.folder.is_open_or_animating(),
            &|p| launcher.path_exists_local(p),
            &plugin_commands,
        );
        self.context_menu.open_at(anchor, rows);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn process_keyboard_shortcuts(
        &mut self,
        ui: &mut egui::Ui,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
        now: Instant,
        request: &mut HostRequest,
    ) {
        if self.dialog.is_some() || self.icon_appearance_dialog.is_some() || self.folder.renaming {
            return;
        }
        if self.context_menu.is_open() {
            return;
        }
        if self.is_dragging() {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.cancel_drag(env, now);
                self.suppress_click_this_frame = true;
            }
            return;
        }

        let (f3, f10, shift, ctrl, esc, page_up, page_down, up, down, left, right, enter_down) = ui
            .input(|i| {
                (
                    i.key_pressed(egui::Key::F3),
                    i.key_pressed(egui::Key::F10),
                    i.modifiers.shift,
                    i.modifiers.ctrl || i.modifiers.command,
                    i.key_pressed(egui::Key::Escape),
                    i.key_pressed(egui::Key::PageUp),
                    i.key_pressed(egui::Key::PageDown),
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::ArrowDown),
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                    i.key_down(egui::Key::Enter),
                )
            });

        let enter_edge = enter_down && !self.nav.enter_held;
        self.nav.enter_held = enter_down;

        if f3 || (ctrl && ui.input(|i| i.key_pressed(egui::Key::F))) {
            self.search.request_box_focus = true;
            self.nav.set_focus(FocusTarget::SearchBox, true, false);
            return;
        }
        if f10 && shift {
            self.open_focused_context_menu(launcher);
            return;
        }
        if f10 && !ctrl && !shift {
            self.open_settings_requested = true;
            return;
        }
        if esc {
            self.handle_back(env, now);
            if self.window_hide_requested {
                self.window_hide_requested = false;
                *request = HostRequest::HideWindow;
            }
            return;
        }
        if page_up {
            self.step_category(-1, env, now);
            return;
        }
        if page_down {
            self.step_category(1, env, now);
            return;
        }

        if self.nav.focused == Some(FocusTarget::SearchBox) {
            if enter_edge || down || (self.search.query.is_empty() && (up || left || right)) {
                self.activate_focused(launcher, env, now);
            }
            return;
        }

        if enter_edge {
            self.nav.show_focus_ring = true;
            self.activate_focused(launcher, env, now);
            return;
        }
        if up {
            self.nav.show_focus_ring = true;
            self.handle_direction(NavDirection::Up);
        } else if down {
            self.nav.show_focus_ring = true;
            self.handle_direction(NavDirection::Down);
        } else if left {
            self.nav.show_focus_ring = true;
            self.handle_direction(NavDirection::Left);
        } else if right {
            self.nav.show_focus_ring = true;
            self.handle_direction(NavDirection::Right);
        }
    }

    pub(super) fn perform_launch_item(
        &mut self,
        item: &AppItem,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
    ) {
        match launcher.launch_item(item) {
            Ok(()) => {
                mark_opened(&mut self.config, &item.id);
                self.config_dirty = true;
                if self.config.hide_after_launch {
                    self.window_hide_requested = true;
                }
            }
            Err(err) => {
                self.show_toast(
                    format!("无法启动“{}”：{err}", item.name),
                    env.system_animations,
                );
            }
        }
    }

    fn trigger_add_app_dialog(&mut self, launcher: &mut dyn AppLauncher, env: &HostUiEnv) {
        match launcher.pick_app_files(env.hwnd_raw) {
            Ok(paths) if !paths.is_empty() => {
                self.import_explorer_or_dialog_paths(&paths, false, launcher, env);
            }
            Ok(_) => {}
            Err(err) => {
                self.show_toast(format!("无法打开文件选择框：{err}"), env.system_animations);
            }
        }
    }

    pub(super) fn execute_menu_action(
        &mut self,
        ui: &egui::Ui,
        action: MenuAction,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
    ) {
        let now = Instant::now();
        match action {
            MenuAction::OpenEntry(id) => {
                self.open_or_launch_entry_id(&id, launcher, env, now);
            }
            MenuAction::OpenLocation(path) => {
                if let Err(err) = launcher.open_location(&path) {
                    self.dialog = Some(ModalDialog::notify(t("文件操作失败"), err.to_string()));
                }
            }
            MenuAction::CopyPath(path_str) => {
                ui.ctx().copy_text(path_str);
                self.show_toast("已复制路径", env.system_animations);
            }
            MenuAction::OpenInTerminal(path) => {
                if let Err(err) = launcher.open_in_terminal(&path) {
                    self.dialog = Some(ModalDialog::notify(t("文件操作失败"), err.to_string()));
                }
            }
            MenuAction::ShowProperties(path) => {
                if let Err(err) = launcher.show_properties(&path, env.hwnd_raw) {
                    self.dialog = Some(ModalDialog::notify(t("文件操作失败"), err.to_string()));
                }
            }
            MenuAction::DeleteFilePrompt { entry_id, path, .. } => {
                self.dialog = Some(ModalDialog::delete_file(entry_id, &path));
            }
            MenuAction::MoveToCategory {
                entry_id,
                category_id,
            } => {
                if self.folder.is_open_or_animating() {
                    self.folder.close_now();
                }
                let entry_name = self
                    .find_entry_by_id(&entry_id)
                    .and_then(|e| e.name())
                    .or_else(|| self.find_item_anywhere(&entry_id).map(|_| ""))
                    .unwrap_or("")
                    .to_string();
                let item_name = self
                    .find_item_anywhere(&entry_id)
                    .map(|i| i.name)
                    .unwrap_or(entry_name);
                let target_cat_name = self
                    .config
                    .categories
                    .iter()
                    .find(|c| c.id == category_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                let dest_len = self
                    .config
                    .categories
                    .iter()
                    .find(|c| c.id == category_id)
                    .map_or(0, |c| c.entries.len());
                if into_category(&mut self.config, &entry_id, &category_id, dest_len, None)
                    .is_some()
                {
                    self.config_dirty = true;
                    self.invalidate_entry_cache();
                    self.show_toast(
                        format!("“{item_name}”已移至“{target_cat_name}”"),
                        env.system_animations,
                    );
                }
            }
            MenuAction::SortEntries(mode) => {
                let cat_id = self.active_category_id.clone();
                sort::apply(&mut self.config, cat_id.as_deref(), mode);
                self.config_dirty = true;
                self.invalidate_entry_cache();
            }
            MenuAction::RenameEntryPrompt { entry_id } => {
                let current_name = self
                    .find_entry_by_id(&entry_id)
                    .and_then(|e| e.name())
                    .map(str::to_string)
                    .or_else(|| self.find_item_anywhere(&entry_id).map(|i| i.name))
                    .unwrap_or_default();
                self.dialog = Some(ModalDialog::rename_entry(entry_id, &current_name));
            }
            MenuAction::EditIconAppearance { entry_id } => {
                if let Some(item) = self.find_item_anywhere(&entry_id) {
                    let active_cat = self.active_category().cloned();
                    let resolved =
                        lp_core::theme::resolve(&self.config, active_cat.as_ref(), env.system_dark);
                    self.icon_appearance_dialog = Some(IconAppearanceDialogState::new_for_item(
                        resolved,
                        &item,
                        &self.config.icon_size,
                    ));
                }
            }
            MenuAction::ChooseCustomIcon { entry_id } => {
                match launcher.pick_icon_file(env.hwnd_raw) {
                    Ok(Some(icon_src)) => match launcher.import_icon(&icon_src, &env.data_dir) {
                        Ok(dest_path) => {
                            if update_item_custom_icon(&mut self.config, &entry_id, Some(dest_path))
                            {
                                self.config_dirty = true;
                                self.show_toast("图标已更新", env.system_animations);
                            }
                        }
                        Err(_) => {
                            self.show_toast(
                                "无法使用这张图片，请选择有效的 PNG、ICO、JPG 或 BMP 文件。",
                                env.system_animations,
                            );
                        }
                    },
                    Ok(None) => {}
                    Err(err) => {
                        self.show_toast(format!("选择图标失败：{err}"), env.system_animations);
                    }
                }
            }
            MenuAction::ResetCustomIcon { entry_id } => {
                if update_item_custom_icon(&mut self.config, &entry_id, None) {
                    self.config_dirty = true;
                }
            }
            MenuAction::RemoveOrDissolveEntry {
                entry_id,
                is_folder,
                name,
            } => {
                if is_folder {
                    let count = match self.find_entry_by_id(&entry_id) {
                        Some(AppEntry::Folder(f)) => f.items.len(),
                        _ => 0,
                    };
                    self.dialog = Some(ModalDialog::dissolve_folder(entry_id, &name, count));
                } else {
                    self.remove_entry_by_id_with_folder_sync(&entry_id);
                }
            }
            MenuAction::AddApp => self.trigger_add_app_dialog(launcher, env),
            MenuAction::NewCategory => {
                self.dialog = Some(ModalDialog::new_category());
            }
            MenuAction::RenameCategoryPrompt { category_id } => {
                if let Some(cat) = self.config.categories.iter().find(|c| c.id == category_id) {
                    self.dialog = Some(ModalDialog::rename_category(cat.id.clone(), &cat.name));
                }
            }
            MenuAction::DeleteCategoryPrompt { category_id } => {
                if let Some(cat) = self.config.categories.iter().find(|c| c.id == category_id) {
                    self.dialog = Some(ModalDialog::delete_category(
                        cat.id.clone(),
                        &cat.name,
                        cat.entries.len(),
                    ));
                }
            }
            MenuAction::OpenSettings => {
                self.open_settings_requested = true;
            }
            MenuAction::ExecutePlugin {
                plugin_id,
                command,
                value,
                context_path,
            } => {
                self.execute_plugin_command(ui.ctx(), &plugin_id, &command, value, context_path);
            }
            MenuAction::PluginDisable(plugin_id) => {
                let host = self.plugins.as_ref().map(|p| p.host.clone());
                if let Some(host) = host {
                    match host.set_enabled(&plugin_id, false) {
                        Ok(()) => {
                            self.show_toast(t("已禁用插件"), env.system_animations);
                            if let Some(plugins) = self.plugins.as_mut() {
                                if plugins
                                    .panel
                                    .as_ref()
                                    .is_some_and(|p| p.plugin_id == plugin_id)
                                {
                                    plugins.panel = None;
                                }
                                plugins.sync_now();
                            }
                        }
                        Err(err) => self.show_toast(
                            format!("{}: {}", t("插件操作失败"), err),
                            env.system_animations,
                        ),
                    }
                }
            }
            MenuAction::PluginUninstallPrompt { plugin_id, name } => {
                self.dialog = Some(ModalDialog::uninstall_plugin(plugin_id, &name));
            }
        }
    }

    pub(super) fn execute_dialog_outcome(
        &mut self,
        outcome: DialogOutcome,
        launcher: &mut dyn AppLauncher,
        env: &HostUiEnv,
    ) {
        let now = Instant::now();
        match outcome {
            DialogOutcome::Dismissed => {}
            DialogOutcome::PromptConfirmed { kind, value } => match kind {
                PromptKind::NewCategory => {
                    if self.config.categories.iter().any(|c| c.name == value) {
                        self.dialog = Some(ModalDialog::notify(
                            "分类名称重复",
                            "已存在同名分类，请换一个名称。",
                        ));
                        return;
                    }
                    let cat = AppCategory::new(value);
                    let id = cat.id.clone();
                    self.config.categories.push(cat);
                    self.config_dirty = true;
                    self.select_category(Some(id), env.system_dark, env.system_animations, now);
                }
                PromptKind::RenameCategory { category_id } => {
                    if self
                        .config
                        .categories
                        .iter()
                        .any(|c| c.id != category_id && c.name == value)
                    {
                        self.dialog = Some(ModalDialog::notify(
                            "分类名称重复",
                            "已存在同名分类，请换一个名称。",
                        ));
                        return;
                    }
                    if let Some(cat) = self
                        .config
                        .categories
                        .iter_mut()
                        .find(|c| c.id == category_id)
                    {
                        cat.name = value;
                        self.config_dirty = true;
                    }
                }
                PromptKind::RenameEntry { entry_id } => {
                    if rename_entry(&mut self.config, &entry_id, &value) {
                        self.config_dirty = true;
                    }
                }
            },
            DialogOutcome::Confirmed(kind) => match kind {
                ConfirmKind::DeleteCategory { category_id } => {
                    if delete_category(&mut self.config, &category_id) {
                        if self.active_category_id.as_deref() == Some(category_id.as_str()) {
                            self.select_category(None, env.system_dark, env.system_animations, now);
                        }
                        self.config_dirty = true;
                    }
                }
                ConfirmKind::DissolveFolder { folder_id } => {
                    if self.folder.folder_id.as_deref() == Some(folder_id.as_str()) {
                        self.folder.close_now();
                    }
                    if dissolve_folder(&mut self.config, &folder_id) {
                        self.config_dirty = true;
                    }
                }
                ConfirmKind::UninstallPlugin { plugin_id } => {
                    let host = self.plugins.as_ref().map(|p| p.host.clone());
                    if let Some(host) = host {
                        match host.uninstall(&plugin_id) {
                            Ok(()) => {
                                self.show_toast(t("插件已删除"), env.system_animations);
                                if let Some(plugins) = self.plugins.as_mut() {
                                    plugins.sync_now();
                                }
                            }
                            Err(err) => {
                                self.dialog =
                                    Some(ModalDialog::notify(t("插件操作失败"), err.to_string()));
                            }
                        }
                    }
                }
                ConfirmKind::EnablePlugin { plugin_id } => {
                    let host = self.plugins.as_ref().map(|p| p.host.clone());
                    if let Some(host) = host {
                        match host.set_enabled(&plugin_id, true) {
                            Ok(()) => {
                                if let Some(plugins) = self.plugins.as_mut() {
                                    plugins.sync_now();
                                }
                            }
                            Err(err) => {
                                self.dialog =
                                    Some(ModalDialog::notify(t("插件操作失败"), err.to_string()));
                            }
                        }
                    }
                }
                ConfirmKind::DeleteFile { entry_id, path } => {
                    match launcher.move_to_recycle_bin(&path) {
                        Ok(()) => {
                            if !launcher.path_exists_local(&path) {
                                self.remove_entry_by_id_with_folder_sync(&entry_id);
                            }
                        }
                        Err(err) => {
                            self.dialog =
                                Some(ModalDialog::notify(t("文件操作失败"), err.to_string()));
                        }
                    }
                }
            },
        }
    }

    fn remove_entry_by_id_with_folder_sync(&mut self, entry_id: &str) {
        let now = Instant::now();
        let parent_folder_snap = self.find_parent_folder_snapshot(entry_id);
        if let Some(collapsed) = remove_entry(&mut self.config, entry_id) {
            if let Some(fid) = self.folder.folder_id.clone() {
                let count = match self.find_entry_by_id(&fid) {
                    Some(AppEntry::Folder(f)) => f.items.len(),
                    _ => 0,
                };
                if count <= 1 {
                    self.folder.close_now();
                }
            }
            for col in collapsed {
                if let Some(snap) = parent_folder_snap
                    .as_ref()
                    .filter(|f| f.id == col.folder_id)
                {
                    self.start_folder_collapse_anim(snap, &col.remaining_item_id, true, now);
                }
            }
            self.config_dirty = true;
        }
    }
}
