mod modals;
mod view_left;
mod view_right;

use std::fs;
use std::path::{Path, PathBuf};

use egui::Rect;
use lp_core::config::{AppCategory, LauncherConfig, ThemeProfile, new_id};
use lp_core::i18n::t;
use lp_core::theme::plugin_dependency;
use lp_services::{
    THEME_PRESET_EXTENSION, ThemePreset, ThemePresetService, is_newer_preset_version,
};

use crate::ui::background::BackgroundController;
use crate::ui::icon_appearance::IconAppearanceDialogState;
use crate::widgets::color_picker::HsvColorPickerState;

pub const THEME_CENTER_WIDTH_DIP: f32 = 860.0;
pub const THEME_CENTER_HEIGHT_DIP: f32 = 730.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeScope {
    Global,
    Category(String),
}

#[derive(Debug, Clone)]
pub enum ThemeCenterHostAction {
    None,
    StartDragMove,
    PickBackgroundFile,
    PickImportPresetFile,
    PickExportPresetFile { preset: ThemePreset },
    CommitSave { close_after: bool },
    CommitResetDefaultTheme,
    CloseCancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OpenDropdown {
    None,
    Scope(Rect),
    SavedPresets(Rect),
    BaseControls(Rect),
}

#[derive(Debug, Clone)]
pub enum ThemeCenterModal {
    SavePresetPrompt {
        input: String,
        request_focus: bool,
    },
    ConfirmResetDefaultTheme,
    ConfirmDeletePreset(ThemePreset),
    ConfirmPluginThemeImport {
        path: PathBuf,
        plugin_id: String,
    },
    ConfirmPluginThemeApply {
        theme: Box<ThemeProfile>,
        plugin_id: String,
    },
    Notice {
        title: String,
        message: String,
    },
}

pub struct ThemeCenterWindowState {
    pub scope: ThemeScope,
    pub draft: ThemeProfile,
    pub saved_presets: Vec<ThemePreset>,
    pub selected_preset_id: Option<String>,
    pub preview_bg: BackgroundController,
    pub preview_failed: bool,
    pub glass_supported: bool,
    pub status_text: String,
    pub dropdown: OpenDropdown,
    pub icon_appearance_dialog: Option<IconAppearanceDialogState>,
    pub color_picker: Option<HsvColorPickerState>,
    pub modal: Option<ThemeCenterModal>,
    pub plugin_styles: Vec<crate::plugins::PluginStyleInfo>,
}

impl ThemeCenterWindowState {
    pub fn new(
        config: &LauncherConfig,
        initial_category_id: Option<&str>,
        system_dark: bool,
        data_dir: &Path,
    ) -> Self {
        let valid_cat = initial_category_id
            .filter(|cid| config.categories.iter().any(|c| c.id == *cid))
            .map(|cid| ThemeScope::Category(cid.to_string()))
            .unwrap_or(ThemeScope::Global);

        let initial_draft = lp_core::theme::global(config, system_dark);
        let mut state = Self {
            scope: ThemeScope::Global,
            preview_bg: BackgroundController::new(&initial_draft),
            draft: initial_draft,
            saved_presets: Vec::new(),
            selected_preset_id: None,
            preview_failed: false,
            glass_supported: true,
            status_text: String::new(),
            dropdown: OpenDropdown::None,
            icon_appearance_dialog: None,
            color_picker: None,
            modal: None,
            plugin_styles: Vec::new(),
        };
        state.refresh_presets(data_dir, None);
        state.load_scope(config, valid_cat, system_dark);
        state
    }

    pub fn is_category_scope(&self) -> bool {
        matches!(self.scope, ThemeScope::Category(_))
    }

    pub fn refresh_presets(&mut self, data_dir: &Path, select_id: Option<&str>) {
        let svc = ThemePresetService::new(data_dir);
        self.saved_presets = svc.list();
        if let Some(target_id) = select_id {
            self.selected_preset_id = self
                .saved_presets
                .iter()
                .find(|p| p.id == target_id)
                .map(|p| p.id.clone());
        } else if let Some(cur) = &self.selected_preset_id
            && !self.saved_presets.iter().any(|p| &p.id == cur)
        {
            self.selected_preset_id = None;
        }
    }

    pub fn selected_preset(&self) -> Option<&ThemePreset> {
        let id = self.selected_preset_id.as_deref()?;
        self.saved_presets.iter().find(|p| p.id == id)
    }

    pub fn load_scope(
        &mut self,
        config: &LauncherConfig,
        next_scope: ThemeScope,
        system_dark: bool,
    ) {
        self.scope = next_scope;
        match &self.scope {
            ThemeScope::Global => {
                self.draft = lp_core::theme::global(config, system_dark);
            }
            ThemeScope::Category(cid) => {
                if let Some(cat) = config.categories.iter().find(|c| &c.id == cid)
                    && let Some(ov) = &cat.theme_override
                {
                    let mut copy = ov.clone();
                    if copy.override_material.is_none() {
                        copy.override_material = Some(copy.override_colors);
                    }
                    self.draft = copy;
                } else {
                    let mut base = lp_core::theme::global(config, system_dark);
                    base.override_colors = false;
                    base.override_background = false;
                    base.override_material = Some(false);
                    base.override_icons = false;
                    self.draft = base;
                }
            }
        }
        self.preview_failed = false;
        self.preview_bg.clear_failed_memory();
        self.status_text.clear();
        self.dropdown = OpenDropdown::None;
    }

    /// Computes the live resolved `ThemeProfile` for the current scope and unsaved `draft`,
    /// matching C# `ThemeCenterWindow.RefreshPreview` lines 312–313.
    pub fn effective_profile(&self, config: &LauncherConfig, system_dark: bool) -> ThemeProfile {
        match &self.scope {
            ThemeScope::Global => self.draft.clone(),
            ThemeScope::Category(_) => {
                let mut temp_cat = AppCategory::new("");
                temp_cat.theme_override = Some(self.draft.clone());
                lp_core::theme::resolve(config, Some(&temp_cat), system_dark)
            }
        }
    }

    pub fn ensure_material_override(&mut self, config: &LauncherConfig, system_dark: bool) {
        if self.is_category_scope()
            && !self
                .draft
                .override_material
                .unwrap_or(self.draft.override_colors)
        {
            let inherited = lp_core::theme::global(config, system_dark);
            self.draft.material = inherited.material;
            self.draft.glass_blur_strength = inherited.glass_blur_strength;
            self.draft.glass_opacity = inherited.glass_opacity;
            self.draft.glass_color_depth = inherited.glass_color_depth;
        }
        self.draft.override_material = Some(true);
    }

    pub fn select_material(&mut self, material: &str, config: &LauncherConfig, system_dark: bool) {
        self.ensure_material_override(config, system_dark);
        self.draft.material = material.to_string();
        self.status_text.clear();
    }

    pub fn select_color_preset(&mut self, preset: &ThemeProfile) {
        self.draft.name = preset.name.clone();
        self.draft.base_theme = preset.base_theme.clone();
        self.draft.surface = preset.surface.clone();
        self.draft.text = preset.text.clone();
        self.draft.accent = preset.accent.clone();
        self.draft.override_colors = true;
        self.status_text.clear();
    }

    pub fn restore_follow_global(&mut self, config: &LauncherConfig, system_dark: bool) {
        if !self.is_category_scope() {
            return;
        }
        let mut base = lp_core::theme::global(config, system_dark);
        base.override_colors = false;
        base.override_background = false;
        base.override_material = Some(false);
        base.override_icons = false;
        self.draft = base;
        self.preview_failed = false;
        self.preview_bg.clear_failed_memory();
        self.status_text.clear();
    }

    pub fn set_background_path(&mut self, path: Option<PathBuf>) {
        self.draft.background_path = path.map(|p| p.to_string_lossy().to_string());
        self.draft.override_background = true;
        self.preview_failed = false;
        self.preview_bg.clear_failed_memory();
        self.status_text.clear();
    }

    /// Validates background state, copies external background media into `<data_dir>/Backgrounds/<guid>.<ext>`,
    /// and commits `draft` into `config` with rollback on save error (matching C# `SaveAsync`).
    pub fn commit_save_to_config(
        &mut self,
        config: &mut LauncherConfig,
        data_dir: &Path,
        save_checked: impl FnOnce(&LauncherConfig) -> Result<(), String>,
    ) -> bool {
        if self.preview_failed {
            self.status_text = t("请更换有效背景或清除背景后再保存。").to_string();
            return false;
        }

        let mut saved = self.draft.clone();
        let should_copy_bg = (!self.is_category_scope() || saved.override_background)
            && saved
                .background_path
                .as_deref()
                .is_some_and(|p| !p.trim().is_empty());

        if should_copy_bg && let Some(raw_bg) = saved.background_path.clone() {
            let bg_dir = data_dir.join("Backgrounds");
            let src_path = Path::new(&raw_bg);
            if !is_inside_directory(src_path, &bg_dir) {
                if fs::create_dir_all(&bg_dir).is_err() {
                    self.status_text = t("保存失败，请检查文件是否可用及磁盘空间。").to_string();
                    return false;
                }
                let ext = src_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| format!(".{e}"))
                    .unwrap_or_default();
                let target = bg_dir.join(format!("{}{ext}", new_id()));
                if fs::copy(src_path, &target).is_err() {
                    self.status_text = t("保存失败，请检查文件是否可用及磁盘空间。").to_string();
                    return false;
                }
                saved.background_path = Some(target.to_string_lossy().to_string());
            }
        }

        match &self.scope {
            ThemeScope::Global => {
                let previous = config.global_theme.clone();
                config.global_theme = Some(saved.clone());
                if save_checked(config).is_err() {
                    config.global_theme = previous;
                    self.status_text = t("保存失败，请检查文件是否可用及磁盘空间。").to_string();
                    return false;
                }
            }
            ThemeScope::Category(cid) => {
                let Some(cat_idx) = config.categories.iter().position(|c| &c.id == cid) else {
                    return false;
                };
                let previous = config.categories[cat_idx].theme_override.clone();
                let any_override = saved.override_icons
                    || saved.override_colors
                    || saved.override_background
                    || saved.override_material.unwrap_or(saved.override_colors);
                config.categories[cat_idx].theme_override = if any_override {
                    Some(saved.clone())
                } else {
                    None
                };
                if save_checked(config).is_err() {
                    config.categories[cat_idx].theme_override = previous;
                    self.status_text = t("保存失败，请检查文件是否可用及磁盘空间。").to_string();
                    return false;
                }
            }
        }

        self.draft = saved;
        self.status_text = t("已应用并保存").to_string();
        true
    }

    pub fn execute_reset_default_theme(&mut self, config: &mut LauncherConfig, system_dark: bool) {
        config.global_theme = Some(ThemeProfile::default());
        for cat in &mut config.categories {
            cat.theme_override = None;
        }
        self.load_scope(config, ThemeScope::Global, system_dark);
        self.status_text = t("已恢复默认主题并保存。").to_string();
    }

    pub fn save_current_as_preset(
        &mut self,
        config: &LauncherConfig,
        system_dark: bool,
        data_dir: &Path,
        name: &str,
    ) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let profile = self.effective_profile(config, system_dark);
        let svc = ThemePresetService::new(data_dir);
        match svc.save(&profile, trimmed) {
            Ok(point) => {
                self.refresh_presets(data_dir, Some(&point.id));
                self.status_text = t("主题已保存，可随时切换回来。").to_string();
            }
            Err(err) => {
                self.modal = Some(ThemeCenterModal::Notice {
                    title: t("主题预设").to_string(),
                    message: format!("{}{err}", t("主题操作失败：")),
                });
            }
        }
    }

    pub fn import_preset_from_path(&mut self, data_dir: &Path, path: &Path) {
        let svc = ThemePresetService::new(data_dir);
        match svc.inspect(path) {
            Ok(preview) => {
                if let Some(plugin_id) = plugin_dependency(&preview) {
                    self.modal = Some(ThemeCenterModal::ConfirmPluginThemeImport {
                        path: path.to_path_buf(),
                        plugin_id: plugin_id.to_string(),
                    });
                    return;
                }
                self.finish_import_preset(data_dir, path);
            }
            Err(err) => {
                self.modal = Some(ThemeCenterModal::Notice {
                    title: t("主题预设").to_string(),
                    message: format!("{}{err}", t("主题操作失败：")),
                });
            }
        }
    }

    pub fn finish_import_preset(&mut self, data_dir: &Path, path: &Path) {
        let svc = ThemePresetService::new(data_dir);
        match svc.import(path) {
            Ok(point) => {
                self.refresh_presets(data_dir, Some(&point.id));
                if is_newer_preset_version(Some(&point.version)) {
                    self.modal = Some(ThemeCenterModal::Notice {
                        title: t("主题版本提示").to_string(),
                        message: t("该主题使用更新版本制作。当前版本会应用支持的设置，并保留新功能配置；更新软件后才能获得完整效果。").to_string(),
                    });
                }
                self.status_text =
                    t("主题已导入。点击“应用主题”覆盖当前所选范围的主题。").to_string();
            }
            Err(err) => {
                self.modal = Some(ThemeCenterModal::Notice {
                    title: t("主题预设").to_string(),
                    message: format!("{}{err}", t("主题操作失败：")),
                });
            }
        }
    }

    /// Loads the selected preset; returns `true` if immediately applied to `draft` (so host should save),
    /// or `false` if waiting on plugin confirmation dialog or errored.
    pub fn apply_selected_preset(&mut self, data_dir: &Path) -> bool {
        let Some(preset) = self.selected_preset().cloned() else {
            return false;
        };
        let svc = ThemePresetService::new(data_dir);
        match svc.load(&preset) {
            Ok(theme) => {
                if let Some(plugin_id) = plugin_dependency(&theme).map(str::to_string) {
                    self.modal = Some(ThemeCenterModal::ConfirmPluginThemeApply {
                        theme: Box::new(theme),
                        plugin_id,
                    });
                    return false;
                }
                self.finish_apply_loaded_preset(theme);
                true
            }
            Err(err) => {
                self.modal = Some(ThemeCenterModal::Notice {
                    title: t("主题预设").to_string(),
                    message: format!("{}{err}", t("主题操作失败：")),
                });
                false
            }
        }
    }

    pub fn finish_apply_loaded_preset(&mut self, mut theme: ThemeProfile) {
        if is_newer_preset_version(theme.source_version.as_deref()) {
            self.modal = Some(ThemeCenterModal::Notice {
                title: t("主题版本提示").to_string(),
                message: t("该主题使用更新版本制作。当前版本会应用支持的设置，并保留新功能配置；更新软件后才能获得完整效果。").to_string(),
            });
        }
        theme.override_colors = true;
        theme.override_background = true;
        theme.override_icons = true;
        theme.override_material = Some(true);
        self.draft = theme;
        self.preview_failed = false;
        self.preview_bg.clear_failed_memory();
    }

    pub fn export_preset_to_path(&mut self, data_dir: &Path, preset: &ThemePreset, dest: &Path) {
        let mut target = dest.to_path_buf();
        let has_ext = target
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| {
                n.len() > THEME_PRESET_EXTENSION.len()
                    && n[n.len() - THEME_PRESET_EXTENSION.len()..]
                        .eq_ignore_ascii_case(THEME_PRESET_EXTENSION)
            });
        if !has_ext {
            let mut os = target.into_os_string();
            os.push(THEME_PRESET_EXTENSION);
            target = PathBuf::from(os);
        }
        let svc = ThemePresetService::new(data_dir);
        match svc.export(preset, &target) {
            Ok(()) => {
                self.status_text = t("主题与静态素材已导出。").to_string();
            }
            Err(err) => {
                self.modal = Some(ThemeCenterModal::Notice {
                    title: t("主题预设").to_string(),
                    message: format!("{}{err}", t("主题操作失败：")),
                });
            }
        }
    }

    pub fn delete_preset_confirmed(&mut self, data_dir: &Path, preset: &ThemePreset) {
        let svc = ThemePresetService::new(data_dir);
        match svc.delete(preset) {
            Ok(()) => {
                self.refresh_presets(data_dir, None);
            }
            Err(err) => {
                self.modal = Some(ThemeCenterModal::Notice {
                    title: t("主题预设").to_string(),
                    message: format!("{}{err}", t("主题操作失败：")),
                });
            }
        }
    }
}

fn is_inside_directory(file_path: &Path, dir_path: &Path) -> bool {
    let norm = |p: &Path| -> String {
        fs::canonicalize(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .replace('\\', "/")
    };
    let mut dir_str = norm(dir_path);
    if !dir_str.ends_with('/') {
        dir_str.push('/');
    }
    let file_str = norm(file_path);
    file_str.len() > dir_str.len() && file_str[..dir_str.len()].eq_ignore_ascii_case(&dir_str)
}
