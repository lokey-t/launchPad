use std::path::{Path, PathBuf};

use anyhow::Result;
use lp_core::config::AppItem;
use lp_platform::window::WindowHandle;

/// Abstraction over external shell launches, file operations, and OS pickers
/// so tests (`egui_kittest`) can inject a mock without spawning real processes or dialogs.
pub trait AppLauncher {
    fn launch_item(&mut self, item: &AppItem) -> Result<()>;
    fn open_location(&mut self, path: &Path) -> Result<()>;
    fn open_in_terminal(&mut self, path: &Path) -> Result<()>;
    fn show_properties(&mut self, path: &Path, hwnd_raw: isize) -> Result<()>;
    fn move_to_recycle_bin(&mut self, path: &Path) -> Result<()>;
    fn pick_app_files(&mut self, hwnd_raw: isize) -> Result<Vec<PathBuf>>;
    fn pick_icon_file(&mut self, hwnd_raw: isize) -> Result<Option<PathBuf>>;
    fn import_app(
        &mut self,
        src: &Path,
        data_dir: &Path,
        resolve_shortcuts: bool,
    ) -> Result<AppItem>;
    fn import_icon(&mut self, src: &Path, data_dir: &Path) -> Result<String>;
    fn path_exists_local(&self, path: &Path) -> bool {
        path.exists()
    }
}

/// Real Windows implementation delegating to `lp_platform`.
#[derive(Debug, Default)]
pub struct ShellLauncher;

impl AppLauncher for ShellLauncher {
    fn launch_item(&mut self, item: &AppItem) -> Result<()> {
        let Some(path) = item.path.as_deref().filter(|s| !s.trim().is_empty()) else {
            return Err(anyhow::anyhow!("路径为空"));
        };
        lp_platform::launch::launch(
            path,
            item.args.as_deref(),
            item.working_directory.as_deref(),
        )
    }

    fn open_location(&mut self, path: &Path) -> Result<()> {
        lp_platform::launch::open_location(path)
    }

    fn open_in_terminal(&mut self, path: &Path) -> Result<()> {
        lp_platform::launch::open_in_terminal(path)
    }

    fn show_properties(&mut self, path: &Path, hwnd_raw: isize) -> Result<()> {
        let owner = (hwnd_raw != 0).then(|| WindowHandle::from_raw_hwnd(hwnd_raw));
        lp_platform::launch::show_properties(owner, path)
    }

    fn move_to_recycle_bin(&mut self, path: &Path) -> Result<()> {
        lp_platform::launch::move_to_recycle_bin(path)
    }

    fn pick_app_files(&mut self, hwnd_raw: isize) -> Result<Vec<PathBuf>> {
        let owner = (hwnd_raw != 0).then(|| WindowHandle::from_raw_hwnd(hwnd_raw));
        lp_platform::dialogs::pick_app_files(owner)
    }

    fn pick_icon_file(&mut self, hwnd_raw: isize) -> Result<Option<PathBuf>> {
        let owner = (hwnd_raw != 0).then(|| WindowHandle::from_raw_hwnd(hwnd_raw));
        lp_platform::dialogs::pick_icon_file(owner)
    }

    fn import_app(
        &mut self,
        src: &Path,
        data_dir: &Path,
        resolve_shortcuts: bool,
    ) -> Result<AppItem> {
        lp_platform::import_fs::import_path_to_app_item(src, data_dir, resolve_shortcuts)
    }

    fn import_icon(&mut self, src: &Path, data_dir: &Path) -> Result<String> {
        lp_platform::import_fs::import_custom_icon(src, data_dir)
    }
}
