use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lp_core::plugin_manifest::{
    ManifestKind, PluginManifest, inspect_manifest_text, is_valid_plugin_id, is_valid_relative_path,
};
use zip::ZipArchive;

use crate::{PluginError, PluginHost};

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

#[derive(Debug, Clone)]
pub struct InspectedPackage {
    pub kind: ManifestKind,
    pub id: String,
    pub name: String,
    pub version: String,
    pub runtime: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub permissions: Vec<String>,
}

impl InspectedPackage {
    pub fn is_legacy(&self) -> bool {
        matches!(self.kind, ManifestKind::LegacyV1(_))
    }

    pub fn v2_manifest(&self) -> Option<&PluginManifest> {
        match &self.kind {
            ManifestKind::V2(m) => Some(m.as_ref()),
            ManifestKind::LegacyV1(_) => None,
        }
    }
}

pub(crate) fn is_reparse_point(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(path)
        .map(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
        .unwrap_or(false)
}

/// Verifies that no entry below `directory` is a symbolic link, junction or other reparse point.
pub(crate) fn check_tree_no_reparse(directory: &Path) -> Result<(), PluginError> {
    if !directory.exists() {
        return Ok(());
    }
    if is_reparse_point(directory) {
        return Err(PluginError::failed("Linked plugin path"));
    }
    let entries = std::fs::read_dir(directory).map_err(|e| PluginError::failed(e.to_string()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if is_reparse_point(&path) {
            return Err(PluginError::failed("Linked plugin path"));
        }
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.is_dir() {
            check_tree_no_reparse(&path)?;
        }
    }
    Ok(())
}

pub(crate) fn safe_join(root: &Path, relative: &str) -> Result<PathBuf, PluginError> {
    if !is_valid_relative_path(relative) {
        return Err(PluginError::failed("Invalid plugin path"));
    }
    let mut current = root.to_path_buf();
    if is_reparse_point(&current) {
        return Err(PluginError::failed("Linked plugin path"));
    }
    for segment in relative.split('/') {
        current.push(segment);
        if current.exists() && is_reparse_point(&current) {
            return Err(PluginError::failed("Linked plugin path"));
        }
    }
    Ok(current)
}

pub(crate) fn cleanup_dir(directory: &Path) {
    if !directory.exists() {
        return;
    }
    if check_tree_no_reparse(directory).is_ok() {
        let _ = std::fs::remove_dir_all(directory);
    }
}

fn read_zip_text(
    zip: &mut ZipArchive<File>,
    name: &str,
    max: u64,
    missing: &str,
    too_large: &str,
) -> Result<String, PluginError> {
    let mut entry = zip
        .by_name(name)
        .map_err(|_| PluginError::failed(missing))?;
    if entry.size() > max {
        return Err(PluginError::failed(too_large));
    }
    let mut text = String::new();
    entry
        .read_to_string(&mut text)
        .map_err(|_| PluginError::failed("Invalid plugin archive"))?;
    Ok(text)
}

pub fn inspect_package(package: &Path) -> Result<InspectedPackage, PluginError> {
    let meta = std::fs::metadata(package).map_err(|e| PluginError::failed(e.to_string()))?;
    if meta.len() > 200 * 1024 * 1024 {
        return Err(PluginError::failed("Plugin too large"));
    }
    let file = File::open(package).map_err(|e| PluginError::failed(e.to_string()))?;
    let mut zip =
        ZipArchive::new(file).map_err(|_| PluginError::failed("Invalid plugin archive"))?;
    let text = read_zip_text(
        &mut zip,
        "plugin.json",
        65536,
        "plugin.json must be at package root",
        "Manifest too large",
    )?;
    let kind = inspect_manifest_text(&text).map_err(|e| PluginError::failed(e.to_string()))?;
    let (id, name, version, runtime, author, description, permissions) = match &kind {
        ManifestKind::V2(m) => (
            m.id.clone(),
            m.name.clone(),
            m.version.clone(),
            m.runtime.clone(),
            m.author.clone(),
            m.description.clone(),
            m.permissions.clone(),
        ),
        ManifestKind::LegacyV1(l) => (
            l.id.clone(),
            l.name.clone(),
            l.version.clone(),
            l.runtime.clone(),
            None,
            None,
            Vec::new(),
        ),
    };
    if let ManifestKind::V2(m) = &kind {
        if let Some(icon) = &m.icon
            && icon.to_ascii_lowercase().ends_with(".svg")
        {
            let svg = read_zip_text(
                &mut zip,
                icon,
                65536,
                "Missing plugin SVG icon",
                "Plugin SVG exceeds 64 KB",
            )?;
            lp_core::svg::parse_svg(&svg).map_err(|e| PluginError::failed(e.to_string()))?;
        }
        for page in &m.pages {
            let entry = zip
                .by_name(&page.entry)
                .map_err(|_| PluginError::failed("Missing or oversized plugin page"))?;
            if entry.size() > 2 * 1024 * 1024 {
                return Err(PluginError::failed("Missing or oversized plugin page"));
            }
        }
    }
    Ok(InspectedPackage {
        kind,
        id,
        name,
        version,
        runtime,
        author,
        description,
        permissions,
    })
}

fn extract_package(
    zip: &mut ZipArchive<File>,
    package_len: u64,
    staging: &Path,
) -> Result<(), PluginError> {
    if zip.len() > 4096 || package_len > 200 * 1024 * 1024 {
        return Err(PluginError::failed("Plugin too large"));
    }
    let mut total: u64 = 0;
    let mut names: HashSet<String> = HashSet::new();
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|_| PluginError::failed("Invalid plugin archive"))?;
        let name = entry
            .name()
            .map_err(|_| PluginError::failed("Invalid plugin archive"))?
            .into_owned();
        if name.is_empty() || name.ends_with('/') {
            continue;
        }
        let mode = entry.unix_mode().unwrap_or(0);
        if entry.is_symlink() || (mode & 0xF000) == 0xA000 {
            return Err(PluginError::failed("Invalid plugin archive"));
        }
        let declared = entry.size();
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(PluginError::failed("Invalid plugin archive"));
        }
        total = total.saturating_add(declared);
        if total > 512 * 1024 * 1024 {
            return Err(PluginError::failed("Invalid plugin archive"));
        }
        if !is_valid_relative_path(&name) {
            return Err(PluginError::failed("Invalid plugin path"));
        }
        let mut file_path = staging.to_path_buf();
        for segment in name.split('/') {
            file_path.push(segment);
        }
        if let Some(parent) = file_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| PluginError::failed(format!("Unable to extract plugin: {e}")))?;
        }
        let mut output = File::create(&file_path)
            .map_err(|e| PluginError::failed(format!("Unable to extract plugin: {e}")))?;
        let mut buffer = [0u8; 64 * 1024];
        let mut written: u64 = 0;
        loop {
            let count = entry
                .read(&mut buffer)
                .map_err(|_| PluginError::failed("Invalid plugin archive"))?;
            if count == 0 {
                break;
            }
            written += count as u64;
            if written > declared {
                return Err(PluginError::failed("Invalid archive size"));
            }
            output
                .write_all(&buffer[..count])
                .map_err(|e| PluginError::failed(format!("Unable to extract plugin: {e}")))?;
        }
        if written != declared {
            return Err(PluginError::failed("Incomplete plugin archive"));
        }
    }
    Ok(())
}

fn verify_extracted(staging: &Path, expected: &ManifestKind) -> Result<(), PluginError> {
    let text = std::fs::read_to_string(staging.join("plugin.json"))
        .map_err(|_| PluginError::failed("Missing or changed plugin entry"))?;
    let actual = inspect_manifest_text(&text).map_err(|e| PluginError::failed(e.to_string()))?;
    if &actual != expected {
        return Err(PluginError::failed("Missing or changed plugin entry"));
    }
    if let ManifestKind::V2(m) = &actual {
        if let Some(exe) = &m.executable {
            let exe_path = safe_join(staging, exe)?;
            if !exe_path.is_file() {
                return Err(PluginError::failed("Missing or changed plugin entry"));
            }
        }
        for page in &m.pages {
            let page_path = safe_join(staging, &page.entry)?;
            if !page_path.is_file() {
                return Err(PluginError::failed("Missing plugin page"));
            }
        }
        if let Some(icon) = &m.icon
            && icon.to_ascii_lowercase().ends_with(".svg")
        {
            let icon_path = safe_join(staging, icon)?;
            let svg = std::fs::read_to_string(&icon_path)
                .map_err(|_| PluginError::failed("Missing plugin SVG icon"))?;
            if svg.len() > 65536 {
                return Err(PluginError::failed("Plugin SVG exceeds 64 KB"));
            }
            lp_core::svg::parse_svg(&svg).map_err(|e| PluginError::failed(e.to_string()))?;
        }
    }
    Ok(())
}

fn swap_into_place(
    host: &Arc<PluginHost>,
    staging: &Path,
    destination: &Path,
    id: &str,
) -> Result<(), PluginError> {
    let replaced = destination.exists();
    let rollback = host
        .root
        .join(format!("rollback-{}", uuid::Uuid::new_v4().simple()));
    if replaced {
        check_tree_no_reparse(destination)?;
        std::fs::rename(destination, &rollback)
            .map_err(|e| PluginError::failed(format!("Unable to replace plugin: {e}")))?;
    }
    let outcome = (|| -> Result<(), PluginError> {
        let packages = host.plugins_dir();
        std::fs::create_dir_all(&packages)
            .map_err(|e| PluginError::failed(format!("Unable to install plugin: {e}")))?;
        std::fs::rename(staging, destination)
            .map_err(|e| PluginError::failed(format!("Unable to install plugin: {e}")))?;
        let mut state = host.load_state(id)?;
        if !replaced {
            state.enabled = false;
        }
        state.failures = 0;
        state.last_error = None;
        host.save_state(id, &state)?;
        Ok(())
    })();
    match outcome {
        Ok(()) => {
            if replaced {
                cleanup_dir(&rollback);
            }
            Ok(())
        }
        Err(err) => {
            if destination.exists()
                && let Err(rename_err) = std::fs::rename(destination, staging)
            {
                let _ = rename_err;
            }
            if replaced
                && rollback.exists()
                && let Err(rename_err) = std::fs::rename(&rollback, destination)
            {
                let _ = rename_err;
            }
            Err(err)
        }
    }
}

pub fn install_package(
    host: &Arc<PluginHost>,
    package: &Path,
) -> Result<InspectedPackage, PluginError> {
    let inspected = inspect_package(package)?;
    if !is_valid_plugin_id(&inspected.id) {
        return Err(PluginError::failed("Invalid plugin ID"));
    }
    let root = host.root.clone();
    std::fs::create_dir_all(&root)
        .map_err(|e| PluginError::failed(format!("Unable to create plugin directory: {e}")))?;
    let staging = root.join(format!("staging-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&staging).map_err(|e| {
        PluginError::failed(format!("Unable to create plugin staging directory: {e}"))
    })?;
    let result = (|| -> Result<InspectedPackage, PluginError> {
        let meta = std::fs::metadata(package).map_err(|e| PluginError::failed(e.to_string()))?;
        let file = File::open(package).map_err(|e| PluginError::failed(e.to_string()))?;
        let mut zip =
            ZipArchive::new(file).map_err(|_| PluginError::failed("Invalid plugin archive"))?;
        extract_package(&mut zip, meta.len(), &staging)?;
        drop(zip);
        verify_extracted(&staging, &inspected.kind)?;

        let id = inspected.id.clone();
        let destination = host.package_dir(&id);
        let lock = host.plugin_lock(&id);
        let _guard = lock.lock();
        host.acquiring_changing(&id)?;
        let outcome = (|| -> Result<(), PluginError> {
            if destination.exists()
                && let Ok(existing) = host.read_manifest_from_disk(&id)
            {
                let existing_version = match &existing {
                    ManifestKind::V2(m) => m.version.as_str(),
                    ManifestKind::LegacyV1(l) => l.version.as_str(),
                };
                if PluginHost::compare_versions(&inspected.version, existing_version)
                    == std::cmp::Ordering::Less
                {
                    return Err(PluginError::failed("不能用旧版本覆盖已安装的新版插件。"));
                }
            }
            host.cancel_plugin_requests(&id, "Plugin is being updated");
            host.stop_worker(&id, Duration::from_secs(12));
            if !host.wait_plugin_processes_stopped(&id, Duration::from_secs(12)) {
                return Err(PluginError::failed("插件尚未停止，请关闭插件窗口后重试。"));
            }
            swap_into_place(host, &staging, &destination, &id)
        })();
        host.release_changing(&id);
        outcome?;
        Ok(inspected.clone())
    })();
    cleanup_dir(&staging);
    result
}
