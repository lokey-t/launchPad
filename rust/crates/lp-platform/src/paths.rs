use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};

fn known_folder_path(folder_id: &windows::core::GUID) -> Option<PathBuf> {
    // SAFETY: `folder_id` points to a valid static GUID; returned PWSTR is freed with CoTaskMemFree.
    unsafe {
        let raw = SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None).ok()?;
        let mut len = 0usize;
        while *raw.0.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(raw.0, len);
        let path = PathBuf::from(OsString::from_wide(slice));
        CoTaskMemFree(Some(raw.0.cast()));
        Some(path)
    }
}

fn env_override(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Returns the LaunchPad data directory (`LAUNCHPAD_DATA_DIR` or `%APPDATA%\LaunchPad`).
pub fn data_dir() -> PathBuf {
    if let Some(dir) = env_override("LAUNCHPAD_DATA_DIR") {
        return dir;
    }
    if let Some(roaming) =
        env_override("APPDATA").or_else(|| known_folder_path(&FOLDERID_RoamingAppData))
    {
        return roaming.join("LaunchPad");
    }
    PathBuf::from("LaunchPadData")
}

/// Returns the LaunchPad local cache directory (`LAUNCHPAD_LOCAL_DIR` or `%LOCALAPPDATA%\LaunchPad`).
pub fn local_dir() -> PathBuf {
    if let Some(dir) = env_override("LAUNCHPAD_LOCAL_DIR") {
        return dir;
    }
    if let Some(local) =
        env_override("LOCALAPPDATA").or_else(|| known_folder_path(&FOLDERID_LocalAppData))
    {
        return local.join("LaunchPad");
    }
    data_dir()
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn crash_log_path() -> PathBuf {
    data_dir().join("crash.log")
}

pub fn icons_dir() -> PathBuf {
    data_dir().join("Icons")
}

pub fn backgrounds_dir() -> PathBuf {
    data_dir().join("Backgrounds")
}

pub fn theme_presets_dir() -> PathBuf {
    data_dir().join("ThemePresets")
}

pub fn theme_assets_dir() -> PathBuf {
    data_dir().join("ThemeAssets")
}

pub fn icon_cache_dir() -> PathBuf {
    local_dir().join("IconCache")
}
