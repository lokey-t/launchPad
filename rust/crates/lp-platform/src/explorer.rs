use std::path::{Path, PathBuf};

use anyhow::Result;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

use crate::file_icons::{AssocIconKind, ensure_icon};
use crate::registry::hkcu_set_sz;
use crate::startup::registration_disabled;

pub const ADD_ARGUMENT: &str = "--add-to-launchpad";
const EXPLORER_TYPES: [&str; 3] = ["*", "Directory", "Drive"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryStringEntry {
    pub subkey: String,
    pub value_name: String,
    pub value: String,
}

/// Checks whether the process executable path looks like `LaunchPad.exe` (case-insensitive).
pub fn is_launchpad_executable(exe: &Path) -> bool {
    exe.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("LaunchPad.exe"))
}

/// Pure HKCU specification for `ExplorerIntegration.Register()`.
pub fn build_explorer_context_entries(exe: &Path, menu_label: &str) -> Vec<RegistryStringEntry> {
    if !is_launchpad_executable(exe) {
        return Vec::new();
    }
    let exe_str = exe.display().to_string();
    let mut out = Vec::with_capacity(EXPLORER_TYPES.len() * 4);
    for ty in EXPLORER_TYPES {
        let key = format!(r"Software\Classes\{ty}\shell\LaunchPad.Add");
        out.push(RegistryStringEntry {
            subkey: key.clone(),
            value_name: String::new(),
            value: menu_label.to_string(),
        });
        out.push(RegistryStringEntry {
            subkey: key.clone(),
            value_name: "Icon".to_string(),
            value: format!("\"{exe_str}\",0"),
        });
        out.push(RegistryStringEntry {
            subkey: key.clone(),
            value_name: "MultiSelectModel".to_string(),
            value: "Single".to_string(),
        });
        out.push(RegistryStringEntry {
            subkey: format!(r"{key}\command"),
            value_name: String::new(),
            value: format!("\"{exe_str}\" {ADD_ARGUMENT} \"%1\""),
        });
    }
    out
}

/// Pure HKCU specification for `BackupFileAssociation.Register()`.
pub fn build_file_association_entries(
    exe: &Path,
    icon_paths: &[(AssocIconKind, PathBuf); 3],
) -> Vec<RegistryStringEntry> {
    if !is_launchpad_executable(exe) {
        return Vec::new();
    }
    let specs = [
        (".qdtbackup", AssocIconKind::Backup, "LaunchPad 备份"),
        (".qdtplugin", AssocIconKind::Plugin, "LaunchPad 插件"),
        (".qdtstylebackup", AssocIconKind::Theme, "LaunchPad 主题"),
    ];
    let exe_str = exe.display().to_string();
    let mut out = Vec::with_capacity(specs.len() * 4);
    for (suffix, kind, label) in specs {
        let prog_id = format!("LaunchPad.{}", kind.name());
        let icon_path = icon_paths
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, p)| p.display().to_string())
            .unwrap_or_default();

        out.push(RegistryStringEntry {
            subkey: format!(r"Software\Classes\{suffix}"),
            value_name: String::new(),
            value: prog_id.clone(),
        });
        out.push(RegistryStringEntry {
            subkey: format!(r"Software\Classes\{prog_id}"),
            value_name: String::new(),
            value: label.to_string(),
        });
        out.push(RegistryStringEntry {
            subkey: format!(r"Software\Classes\{prog_id}\DefaultIcon"),
            value_name: String::new(),
            value: format!("\"{icon_path}\",0"),
        });
        out.push(RegistryStringEntry {
            subkey: format!(r"Software\Classes\{prog_id}\shell\open\command"),
            value_name: String::new(),
            value: format!("\"{exe_str}\" \"%1\""),
        });
    }
    out
}

/// Registers Explorer context menu (`Add to LaunchPad`) and `.qdtbackup`/`.qdtplugin`/`.qdtstylebackup`
/// file associations under `HKCU\Software\Classes`.
/// Skips all writes and `SHChangeNotify` immediately when `LAUNCHPAD_NO_REGISTER=1`.
pub fn register_shell_integrations(menu_label: &str) -> Result<()> {
    if registration_disabled() {
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    for entry in build_explorer_context_entries(&exe, menu_label) {
        hkcu_set_sz(&entry.subkey, &entry.value_name, &entry.value)?;
    }

    let icon_paths = [
        (AssocIconKind::Backup, ensure_icon(AssocIconKind::Backup)?),
        (AssocIconKind::Plugin, ensure_icon(AssocIconKind::Plugin)?),
        (AssocIconKind::Theme, ensure_icon(AssocIconKind::Theme)?),
    ];
    for entry in build_file_association_entries(&exe, &icon_paths) {
        hkcu_set_sz(&entry.subkey, &entry.value_name, &entry.value)?;
    }
    // SAFETY: Standard Shell notification after modifying file associations.
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}
