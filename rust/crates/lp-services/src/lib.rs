//! Application services: theme preset archive management (and backup/update services in M9).

use std::path::{Path, PathBuf};
pub mod backup;
pub mod update;

use lp_core::config::ThemeProfile;
use lp_core::theme_preset;
pub use lp_core::theme_preset::{
    CURRENT_THEME_VERSION, THEME_PRESET_EXTENSION, ThemePreset, ThemePresetError,
    is_newer_preset_version,
};

/// Directory-scoped theme preset service storing `.qdtstylebackup` archives in `<data_dir>/ThemePresets`
/// and extracted assets in `<data_dir>/ThemeAssets`.
#[derive(Debug, Clone)]
pub struct ThemePresetService {
    data_dir: PathBuf,
}

impl ThemePresetService {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn list(&self) -> Vec<ThemePreset> {
        theme_preset::list_presets(&self.data_dir)
    }

    pub fn save(
        &self,
        profile: &ThemeProfile,
        name: &str,
    ) -> Result<ThemePreset, ThemePresetError> {
        theme_preset::save_preset(&self.data_dir, profile, name)
    }

    pub fn import(&self, archive_path: &Path) -> Result<ThemePreset, ThemePresetError> {
        theme_preset::import_preset(&self.data_dir, archive_path)
    }

    pub fn load(&self, preset: &ThemePreset) -> Result<ThemeProfile, ThemePresetError> {
        theme_preset::load_preset(&self.data_dir, preset)
    }

    pub fn inspect(&self, archive_path: &Path) -> Result<ThemeProfile, ThemePresetError> {
        theme_preset::inspect_archive(&self.data_dir, archive_path)
    }

    pub fn export(&self, preset: &ThemePreset, destination: &Path) -> Result<(), ThemePresetError> {
        theme_preset::export_preset(&self.data_dir, preset, destination)
    }

    pub fn delete(&self, preset: &ThemePreset) -> Result<(), ThemePresetError> {
        theme_preset::delete_preset(&self.data_dir, preset)
    }
}
