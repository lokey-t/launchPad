use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::config::{ConfigError, ThemeProfile, deserialize_theme_profile_value, new_id};
use crate::i18n::t;
use crate::theme::is_newer_version;

pub const THEME_PRESET_EXTENSION: &str = ".qdtstylebackup";
pub const CURRENT_THEME_VERSION: &str = env!("CARGO_PKG_VERSION");

const ARCHIVE_LIMIT_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 1024;
const MAX_MANIFEST_BYTES: u64 = 65_536;
const MAX_THEME_JSON_BYTES: u64 = 4 * 1024 * 1024;
const THEME_FORMAT_ID: &str = "LaunchPad.Theme";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePreset {
    pub id: String,
    pub name: String,
    pub version: String,
}

#[derive(Debug, Error)]
pub enum ThemePresetError {
    #[error("{0}")]
    MissingSourceAsset(String),
    #[error("无效的主题预设包: {0}")]
    InvalidArchive(String),
    #[error("JSON 错误: {0}")]
    Json(#[from] serde_json::Error),
    #[error("配置解析错误: {0}")]
    Config(#[from] ConfigError),
    #[error("ZIP 错误: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct ThemeManifest<'a> {
    format: &'a str,
    format_version: u32,
    version: &'a str,
}

pub fn presets_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("ThemePresets")
}

pub fn theme_assets_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("ThemeAssets")
}

pub fn is_newer_preset_version(version: Option<&str>) -> bool {
    version.is_some_and(|v| is_newer_version(v, CURRENT_THEME_VERSION))
}

pub fn is_valid_preset_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn preset_file_path(data_dir: &Path, id: &str) -> Result<PathBuf, ThemePresetError> {
    if !is_valid_preset_id(id) {
        return Err(ThemePresetError::InvalidArchive(
            "Invalid preset ID.".to_string(),
        ));
    }
    Ok(presets_dir(data_dir).join(format!("{id}{THEME_PRESET_EXTENSION}")))
}

pub fn list_presets(data_dir: &Path) -> Vec<ThemePreset> {
    let root = presets_dir(data_dir);
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if file_name.len() <= THEME_PRESET_EXTENSION.len()
            || !file_name[file_name.len() - THEME_PRESET_EXTENSION.len()..]
                .eq_ignore_ascii_case(THEME_PRESET_EXTENSION)
        {
            continue;
        }
        let stem = &file_name[..file_name.len() - THEME_PRESET_EXTENSION.len()];
        if let Ok((name, version)) = read_preset_summary(&path) {
            result.push(ThemePreset {
                id: stem.to_string(),
                name,
                version,
            });
        }
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    result
}

pub fn save_preset(
    data_dir: &Path,
    profile: &ThemeProfile,
    name: &str,
) -> Result<ThemePreset, ThemePresetError> {
    let root = presets_dir(data_dir);
    fs::create_dir_all(&root)?;
    let id = new_id();
    let mut copy = profile.clone();
    copy.name = name.trim().to_string();
    let target = preset_file_path(data_dir, &id)?;
    write_archive(&copy, data_dir, &target)?;
    let version = match copy.source_version.as_deref() {
        Some(sv) if is_newer_version(sv, CURRENT_THEME_VERSION) => sv.to_string(),
        _ => CURRENT_THEME_VERSION.to_string(),
    };
    Ok(ThemePreset {
        id,
        name: copy.name,
        version,
    })
}

pub fn import_preset(
    data_dir: &Path,
    archive_path: &Path,
) -> Result<ThemePreset, ThemePresetError> {
    let theme = read_archive(archive_path, data_dir, false)?;
    let root = presets_dir(data_dir);
    fs::create_dir_all(&root)?;
    let id = new_id();
    let target = preset_file_path(data_dir, &id)?;
    atomic_copy(archive_path, &target)?;
    Ok(ThemePreset {
        id,
        name: theme.name,
        version: theme.source_version.unwrap_or_else(|| "0.0".to_string()),
    })
}

pub fn load_preset(
    data_dir: &Path,
    preset: &ThemePreset,
) -> Result<ThemeProfile, ThemePresetError> {
    let path = preset_file_path(data_dir, &preset.id)?;
    read_archive(&path, data_dir, true)
}

pub fn inspect_archive(
    data_dir: &Path,
    archive_path: &Path,
) -> Result<ThemeProfile, ThemePresetError> {
    read_archive(archive_path, data_dir, false)
}

pub fn export_preset(
    data_dir: &Path,
    preset: &ThemePreset,
    destination: &Path,
) -> Result<(), ThemePresetError> {
    let src = preset_file_path(data_dir, &preset.id)?;
    if let Some(parent) = destination.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    atomic_copy(&src, destination)
}

pub fn delete_preset(data_dir: &Path, preset: &ThemePreset) -> Result<(), ThemePresetError> {
    let path = preset_file_path(data_dir, &preset.id)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(ThemePresetError::Io(err)),
    }
}

pub fn write_archive(
    theme: &ThemeProfile,
    data_dir: &Path,
    target: &Path,
) -> Result<(), ThemePresetError> {
    let mut payload = serde_json::to_value(theme)?;
    let mut assets: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut total_bytes: u64 = 0;

    visit_theme_json(&mut payload, data_dir, &mut |path_str| {
        if path_str.trim().is_empty() {
            return Ok(path_str.to_string());
        }
        let p = Path::new(path_str);
        if !p.is_file() {
            return Err(ThemePresetError::MissingSourceAsset(
                t("主题素材不存在，请重新选择后保存。").to_string(),
            ));
        }
        let len = fs::metadata(p)?.len();
        if len > ARCHIVE_LIMIT_BYTES.saturating_sub(total_bytes) {
            return Err(ThemePresetError::InvalidArchive(
                "Theme assets exceed 512 MB.".to_string(),
            ));
        }
        let bytes = fs::read(p)?;
        let actual_len = bytes.len() as u64;
        let key = asset_entry_name(&bytes, path_str);
        if !assets.contains_key(&key) {
            if actual_len > ARCHIVE_LIMIT_BYTES.saturating_sub(total_bytes) {
                return Err(ThemePresetError::InvalidArchive(
                    "Theme assets exceed 512 MB.".to_string(),
                ));
            }
            total_bytes += actual_len;
            assets.insert(key.clone(), bytes);
        }
        Ok(format!("qdtasset:{key}"))
    })?;

    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let temp = temp_sibling(target);
    let write_res = (|| -> Result<(), ThemePresetError> {
        let file = File::create(&temp)?;
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let version = match theme.source_version.as_deref() {
            Some(sv) if is_newer_version(sv, CURRENT_THEME_VERSION) => sv,
            _ => CURRENT_THEME_VERSION,
        };
        let manifest_json = serde_json::to_string(&ThemeManifest {
            format: THEME_FORMAT_ID,
            format_version: 1,
            version,
        })?;
        zip.start_file("manifest.json", opts)?;
        zip.write_all(manifest_json.as_bytes())?;

        let theme_json = serde_json::to_string(&payload)?;
        zip.start_file("theme.json", opts)?;
        zip.write_all(theme_json.as_bytes())?;

        for (key, bytes) in &assets {
            zip.start_file(key, opts)?;
            zip.write_all(bytes)?;
        }
        let mut out_file = zip.finish()?;
        out_file.flush()?;
        drop(out_file);
        fs::rename(&temp, target)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&temp);
    }
    write_res
}

pub fn read_archive(
    archive_path: &Path,
    data_dir: &Path,
    install_assets: bool,
) -> Result<ThemeProfile, ThemePresetError> {
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(ThemePresetError::InvalidArchive(
            "Invalid or oversized theme archive.".to_string(),
        ));
    }

    let mut declared_total: u64 = 0;
    let mut seen_names = HashSet::<String>::with_capacity(archive.len());
    for idx in 0..archive.len() {
        let entry = archive.by_index_raw(idx)?;
        declared_total = declared_total.saturating_add(entry.size());
        if declared_total > ARCHIVE_LIMIT_BYTES {
            return Err(ThemePresetError::InvalidArchive(
                "Invalid or oversized theme archive.".to_string(),
            ));
        }
        if !seen_names.insert(entry.name()?.to_lowercase()) {
            return Err(ThemePresetError::InvalidArchive(
                "Duplicate entry in theme archive.".to_string(),
            ));
        }
    }

    let manifest_bytes =
        read_named_entry_bounded(&mut archive, "manifest.json", MAX_MANIFEST_BYTES).ok_or_else(
            || ThemePresetError::InvalidArchive("Missing theme manifest.".to_string()),
        )??;
    let theme_bytes = read_named_entry_bounded(&mut archive, "theme.json", MAX_THEME_JSON_BYTES)
        .ok_or_else(|| {
        ThemePresetError::InvalidArchive("Missing theme configuration.".to_string())
    })??;

    let manifest_str = decode_utf8_strip_bom(&manifest_bytes)?;
    let manifest_val: Value = serde_json::from_str(manifest_str)?;
    let format_str = get_str_ci(&manifest_val, "Format");
    if format_str != Some(THEME_FORMAT_ID) {
        return Err(ThemePresetError::InvalidArchive(
            "Not a LaunchPad theme archive.".to_string(),
        ));
    }
    let manifest_version = get_str_ci(&manifest_val, "Version")
        .unwrap_or("0.0")
        .to_string();

    let theme_str = decode_utf8_strip_bom(&theme_bytes)?;
    let mut payload: Value = serde_json::from_str(theme_str)?;
    if !payload.is_object() {
        return Err(ThemePresetError::InvalidArchive(
            "Invalid theme configuration.".to_string(),
        ));
    }

    let mut files = HashMap::<String, Vec<u8>>::new();
    let mut actual_total: u64 = 0;
    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx)?;
        let full_name = entry.name()?.into_owned();
        if full_name == "manifest.json" || full_name == "theme.json" {
            continue;
        }
        if !is_valid_archive_asset_name(&full_name) {
            return Err(ThemePresetError::InvalidArchive(
                "Invalid theme asset path.".to_string(),
            ));
        }
        let declared_len = entry.size();
        if declared_len > ARCHIVE_LIMIT_BYTES.saturating_sub(actual_total) {
            return Err(ThemePresetError::InvalidArchive(
                "Oversized theme asset.".to_string(),
            ));
        }
        let mut buf = Vec::with_capacity(declared_len.min(8 * 1024 * 1024) as usize);
        let mut block = [0u8; 81_920];
        loop {
            let count = entry.read(&mut block)?;
            if count == 0 {
                break;
            }
            let next_len = (buf.len() + count) as u64;
            if next_len > declared_len
                || actual_total.saturating_add(next_len) > ARCHIVE_LIMIT_BYTES
            {
                return Err(ThemePresetError::InvalidArchive(
                    "Oversized theme asset.".to_string(),
                ));
            }
            buf.extend_from_slice(&block[..count]);
        }
        if buf.len() as u64 != declared_len {
            return Err(ThemePresetError::InvalidArchive(
                "Invalid theme asset length.".to_string(),
            ));
        }
        actual_total += declared_len;
        files.insert(full_name, buf);
    }

    let mut references = Vec::<String>::new();
    let mut ref_set = HashSet::<String>::new();
    visit_theme_json(&mut payload, data_dir, &mut |value| {
        if value.is_empty() {
            return Ok(String::new());
        }
        let Some(asset_key) = value.strip_prefix("qdtasset:") else {
            return Err(ThemePresetError::InvalidArchive(
                "Missing or external theme asset.".to_string(),
            ));
        };
        if !files.contains_key(asset_key) {
            return Err(ThemePresetError::InvalidArchive(
                "Missing or external theme asset.".to_string(),
            ));
        }
        if ref_set.insert(asset_key.to_string()) {
            references.push(asset_key.to_string());
        }
        Ok(value.to_string())
    })?;

    // Validate full deserialization before installing any files on disk.
    let mut theme = deserialize_theme_profile_value(payload.clone())?;

    if install_assets {
        let asset_root = theme_assets_dir(data_dir);
        fs::create_dir_all(&asset_root)?;
        let mut installed = HashMap::<String, String>::with_capacity(references.len());
        for key in &references {
            let bytes = &files[key];
            let verified_entry = asset_entry_name(bytes, key);
            let file_name = &verified_entry["assets/".len()..];
            let destination = asset_root.join(file_name);
            atomic_write(&destination, bytes)?;
            installed.insert(key.clone(), destination.to_string_lossy().to_string());
        }
        visit_theme_json(&mut payload, data_dir, &mut |value| {
            if value.is_empty() {
                return Ok(String::new());
            }
            let key = &value["qdtasset:".len()..];
            installed.get(key).cloned().ok_or_else(|| {
                ThemePresetError::InvalidArchive("Missing installed asset.".to_string())
            })
        })?;
        theme = deserialize_theme_profile_value(payload)?;
    }

    theme.source_version = Some(manifest_version);
    Ok(theme)
}

fn read_preset_summary(path: &Path) -> Result<(String, String), ThemePresetError> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)?;
    let manifest_bytes =
        read_named_entry_bounded(&mut archive, "manifest.json", MAX_MANIFEST_BYTES).ok_or_else(
            || ThemePresetError::InvalidArchive("Missing manifest.json".to_string()),
        )??;
    let theme_bytes =
        read_named_entry_bounded(&mut archive, "theme.json", MAX_THEME_JSON_BYTES)
            .ok_or_else(|| ThemePresetError::InvalidArchive("Missing theme.json".to_string()))??;

    let manifest: Value = serde_json::from_str(decode_utf8_strip_bom(&manifest_bytes)?)?;
    if get_str_ci(&manifest, "Format") != Some(THEME_FORMAT_ID) {
        return Err(ThemePresetError::InvalidArchive(
            "Invalid format".to_string(),
        ));
    }
    let data: Value = serde_json::from_str(decode_utf8_strip_bom(&theme_bytes)?)?;
    let name = get_str_ci(&data, "Name")
        .unwrap_or_else(|| t("自定义"))
        .to_string();
    let version = get_str_ci(&manifest, "Version")
        .unwrap_or("0.0")
        .to_string();
    Ok((name, version))
}

fn read_named_entry_bounded(
    archive: &mut ZipArchive<File>,
    name: &str,
    max_bytes: u64,
) -> Option<Result<Vec<u8>, ThemePresetError>> {
    let mut entry = match archive.by_name(name) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => return None,
        Err(err) => return Some(Err(ThemePresetError::Zip(err))),
    };
    if entry.size() > max_bytes {
        return Some(Err(ThemePresetError::InvalidArchive(format!(
            "Oversized {name}."
        ))));
    }
    let mut buf = Vec::with_capacity(entry.size() as usize);
    if let Err(err) = (&mut entry).take(max_bytes + 1).read_to_end(&mut buf) {
        return Some(Err(ThemePresetError::Io(err)));
    }
    if buf.len() as u64 > max_bytes || buf.len() as u64 != entry.size() {
        return Some(Err(ThemePresetError::InvalidArchive(format!(
            "Oversized or mismatched {name}."
        ))));
    }
    Some(Ok(buf))
}

fn decode_utf8_strip_bom(bytes: &[u8]) -> Result<&str, ThemePresetError> {
    let s = std::str::from_utf8(bytes)
        .map_err(|e| ThemePresetError::InvalidArchive(format!("Invalid UTF-8 JSON: {e}")))?;
    Ok(s.strip_prefix('\u{FEFF}').unwrap_or(s))
}

fn get_str_ci<'a>(val: &'a Value, key: &str) -> Option<&'a str> {
    val.as_object()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .and_then(|(_, v)| v.as_str())
}

fn is_valid_archive_asset_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("assets/") else {
        return false;
    };
    !rest.is_empty()
        && !name.contains("..")
        && !name.contains('\\')
        && !rest.contains('/')
        && !name.contains(':')
}

fn is_stored_asset(data_dir: &Path, value: &str) -> bool {
    let prefix = normalize_sep(&theme_assets_dir(data_dir).to_string_lossy());
    let prefix_with_sep = if prefix.ends_with('/') {
        prefix
    } else {
        format!("{prefix}/")
    };
    let candidate = normalize_sep(value);
    candidate.len() > prefix_with_sep.len()
        && candidate[..prefix_with_sep.len()].eq_ignore_ascii_case(&prefix_with_sep)
}

fn normalize_sep(s: &str) -> String {
    s.replace('\\', "/")
}

fn visit_theme_json(
    node: &mut Value,
    data_dir: &Path,
    transform: &mut impl FnMut(&str) -> Result<String, ThemePresetError>,
) -> Result<(), ThemePresetError> {
    match node {
        Value::Object(map) => {
            for (key, val) in map.iter_mut() {
                if let Value::String(path_str) = val {
                    let ends_with_path =
                        key.len() >= 4 && key[key.len() - 4..].eq_ignore_ascii_case("Path");
                    let is_qdt = path_str.starts_with("qdtasset:");
                    let stored = is_stored_asset(data_dir, path_str);
                    if ends_with_path || is_qdt || stored {
                        let next = transform(path_str)?;
                        *path_str = next;
                    }
                } else {
                    visit_theme_json(val, data_dir, transform)?;
                }
            }
        }
        Value::Array(arr) => {
            for child in arr.iter_mut() {
                visit_theme_json(child, data_dir, transform)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn asset_entry_name(bytes: &[u8], path_str: &str) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02X}");
    }
    let ext = extract_lowercase_ext(path_str);
    let safe_ext = if ext.is_empty() {
        String::new()
    } else if ext.len() > 12
        || !ext.starts_with('.')
        || ext[1..].chars().any(|c| !c.is_ascii_alphanumeric())
    {
        ".bin".to_string()
    } else {
        ext
    };
    format!("assets/{hex}{safe_ext}")
}

fn extract_lowercase_ext(path_str: &str) -> String {
    let last_sep = path_str.rfind(['/', '\\', ':']);
    let file_part = match last_sep {
        Some(idx) => &path_str[idx + 1..],
        None => path_str,
    };
    let Some(dot_idx) = file_part.rfind('.') else {
        return String::new();
    };
    let ext = &file_part[dot_idx..];
    if ext.len() <= 1 {
        String::new()
    } else {
        ext.to_ascii_lowercase()
    }
}

fn temp_sibling(target: &Path) -> PathBuf {
    let mut os = target.as_os_str().to_os_string();
    os.push(format!(".{}.tmp", new_id()));
    PathBuf::from(os)
}

fn atomic_copy(source: &Path, target: &Path) -> Result<(), ThemePresetError> {
    let temp = temp_sibling(target);
    let res = (|| -> Result<(), ThemePresetError> {
        fs::copy(source, &temp)?;
        fs::rename(&temp, target)?;
        Ok(())
    })();
    if res.is_err() {
        let _ = fs::remove_file(&temp);
    }
    res
}

fn atomic_write(target: &Path, bytes: &[u8]) -> Result<(), ThemePresetError> {
    let temp = temp_sibling(target);
    let res = (|| -> Result<(), ThemePresetError> {
        fs::write(&temp, bytes)?;
        fs::rename(&temp, target)?;
        Ok(())
    })();
    if res.is_err() {
        let _ = fs::remove_file(&temp);
    }
    res
}
