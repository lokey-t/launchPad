#[cfg(windows)]
pub mod args;
#[cfg(windows)]
pub mod dialogs;
#[cfg(windows)]
pub mod drop_target;
#[cfg(windows)]
pub mod explorer;
#[cfg(windows)]
pub mod file_icons;
#[cfg(windows)]
pub mod fonts;
#[cfg(windows)]
pub mod gamepad;
#[cfg(windows)]
pub mod hotkey;
#[cfg(windows)]
pub mod import_fs;
#[cfg(windows)]
pub mod launch;
#[cfg(windows)]
pub mod media;
#[cfg(windows)]
pub mod paths;
#[cfg(windows)]
mod registry;
#[cfg(windows)]
pub mod shell_icon;
#[cfg(windows)]
pub mod single_instance;
#[cfg(windows)]
pub mod startup;
#[cfg(windows)]
pub mod system;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
mod util;
#[cfg(windows)]
pub mod window;
