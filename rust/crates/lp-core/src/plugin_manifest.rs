use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::effects::{IconEffectDefinition, validate_effect};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ManifestError(pub String);

fn err<T>(msg: &str) -> Result<T, ManifestError> {
    Err(ManifestError(msg.to_string()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PluginVersion {
    pub major: u32,
    pub minor: u32,
    pub build: i64,
    pub rev: i64,
}

/// Parses a .NET `System.Version` style version (2–4 numeric components).
pub fn parse_version(text: &str) -> Option<PluginVersion> {
    let trimmed = text.trim();
    let parts: Vec<&str> = trimmed.split('.').collect();
    if !(2..=4).contains(&parts.len()) {
        return None;
    }
    let mut nums = [0u32; 4];
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        nums[i] = part.parse::<u32>().ok()?;
    }
    Some(PluginVersion {
        major: nums[0],
        minor: nums[1],
        build: if parts.len() >= 3 {
            i64::from(nums[2])
        } else {
            -1
        },
        rev: if parts.len() == 4 {
            i64::from(nums[3])
        } else {
            -1
        },
    })
}

pub fn is_valid_plugin_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if !(3..=80).contains(&bytes.len()) || id.contains("..") {
        return false;
    }
    let Some(first) = bytes.first() else {
        return false;
    };
    if !first.is_ascii_lowercase() {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'.' || *b == b'-')
}

fn is_valid_short_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if !(2..=40).contains(&bytes.len()) {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

fn is_valid_command_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 60
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
}

fn is_reserved_device_name(segment: &str) -> bool {
    let upper = segment.to_ascii_uppercase();
    let base = upper.split('.').next().unwrap_or("");
    if matches!(base, "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    if base.len() == 4
        && (base.starts_with("COM") || base.starts_with("LPT"))
        && base.as_bytes()[3].is_ascii_digit()
    {
        return true;
    }
    false
}

/// Validates a package-relative path using the same restricted character set as the host.
pub fn is_valid_relative_path(relative: &str) -> bool {
    if relative.is_empty() || relative.chars().count() > 220 || relative.contains('\\') {
        return false;
    }
    for segment in relative.split('/') {
        let bytes = segment.as_bytes();
        let Some(first) = bytes.first() else {
            return false;
        };
        if !(first.is_ascii_alphanumeric() || *first == b'_') {
            return false;
        }
        if !bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'.' | b'-'))
        {
            return false;
        }
        if segment.ends_with('.') || is_reserved_device_name(segment) {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCommand {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub context: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSetting {
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub default: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginPage {
    pub id: String,
    pub name: String,
    pub entry: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginIconStyle {
    pub id: String,
    pub name: String,
    pub renderer: String,
    #[serde(default)]
    pub effect: Option<IconEffectDefinition>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub api_version: u32,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "default_runtime")]
    pub runtime: String,
    #[serde(default)]
    pub executable: Option<String>,
    #[serde(default)]
    pub lifetime: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub has_window: bool,
    #[serde(default)]
    pub supports_hotkey: bool,
    #[serde(default)]
    pub pages: Vec<PluginPage>,
    #[serde(default)]
    pub icon_styles: Vec<PluginIconStyle>,
    #[serde(default)]
    pub search_prefix: Option<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub commands: Vec<PluginCommand>,
    #[serde(default)]
    pub settings: Vec<PluginSetting>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn default_runtime() -> String {
    "native".to_string()
}

impl PluginManifest {
    pub fn lifetime(&self) -> &str {
        self.lifetime.as_deref().unwrap_or("call")
    }

    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
}

/// Validates a v2 manifest with the same rules as the C# `PluginService.ReadManifest`.
pub fn validate_manifest(m: &PluginManifest) -> Result<(), ManifestError> {
    if !is_valid_plugin_id(&m.id) {
        return err("Invalid plugin ID");
    }
    if m.api_version != 2 {
        return err("Unsupported plugin API version");
    }
    let name_ok = !m.name.trim().is_empty() && m.name.chars().count() <= 100;
    if !name_ok || parse_version(&m.version).is_none() {
        return err("Invalid manifest");
    }
    if m.commands.len() > 30
        || m.settings.len() > 20
        || m.permissions.len() > 10
        || m.description
            .as_ref()
            .is_some_and(|d| d.chars().count() > 2000)
        || m.author.as_ref().is_some_and(|a| a.chars().count() > 100)
    {
        return err("Invalid manifest");
    }
    if !matches!(m.runtime.as_str(), "native" | "webPage" | "appearance") {
        return err("Unsupported plugin runtime");
    }
    if let Some(lifetime) = &m.lifetime
        && (m.runtime != "native" || !matches!(lifetime.as_str(), "call" | "session"))
    {
        return err("Invalid plugin lifetime");
    }
    // Icon styles
    if m.icon_styles.len() > 8 {
        return err("Invalid icon style contribution");
    }
    let mut style_ids = std::collections::HashSet::new();
    for style in &m.icon_styles {
        if !is_valid_short_id(&style.id)
            || style.name.trim().is_empty()
            || style.name.chars().count() > 60
            || !matches!(style.renderer.as_str(), "neumorphic" | "declarative")
            || !style_ids.insert(style.id.as_str())
        {
            return err("Invalid icon style contribution");
        }
        if style.renderer == "declarative" {
            let Some(effect) = &style.effect else {
                return err("Unsupported icon effect definition");
            };
            validate_effect(effect).map_err(|e| ManifestError(e.to_string()))?;
        } else if style.effect.is_some() {
            return err("Unexpected icon effect definition");
        }
    }
    if m.runtime == "appearance"
        && (m.executable.is_some()
            || m.icon_styles.is_empty()
            || m.has_window
            || m.supports_hotkey
            || m.search_prefix.is_some()
            || !m.commands.is_empty()
            || !m.permissions.is_empty()
            || !m.settings.is_empty())
    {
        return err("Appearance plugins can only declare icon styles");
    }
    if m.runtime != "appearance"
        && m.runtime != "webPage"
        && !m
            .executable
            .as_deref()
            .is_some_and(|e| e.to_ascii_lowercase().ends_with(".exe"))
    {
        return err("Invalid plugin entry extension");
    }
    // Pages
    if m.pages.len() > 8 {
        return err("Invalid plugin pages");
    }
    let mut page_ids = std::collections::HashSet::new();
    for page in &m.pages {
        if !is_valid_short_id(&page.id)
            || page.name.trim().is_empty()
            || page.name.chars().count() > 60
            || !page_ids.insert(page.id.as_str())
            || !is_valid_relative_path(&page.entry)
            || !page.entry.to_ascii_lowercase().ends_with(".html")
        {
            return err("Invalid plugin pages");
        }
    }
    if m.runtime == "webPage" {
        if m.executable.is_some()
            || m.pages.is_empty()
            || !m.icon_styles.is_empty()
            || !m.commands.is_empty()
            || !m.settings.is_empty()
            || m.permissions.iter().any(|p| p != "category.files.read")
            || m.has_window
            || m.supports_hotkey
            || m.search_prefix.is_some()
        {
            return err("WebPage packages can only declare local pages");
        }
    } else if !m.pages.is_empty() {
        return err("Pages require WebPage runtime");
    }
    if let Some(icon) = &m.icon {
        if !is_valid_relative_path(icon) {
            return err("Invalid plugin path");
        }
        let lower = icon.to_ascii_lowercase();
        if !(lower.ends_with(".svg") || lower.ends_with(".png")) {
            return err("Plugin icon must be SVG (legacy PNG is accepted)");
        }
    }
    if let Some(exe) = &m.executable
        && !is_valid_relative_path(exe)
    {
        return err("Invalid plugin path");
    }
    if let Some(prefix) = &m.search_prefix
        && !(1..=30).contains(&prefix.chars().count())
    {
        return err("Invalid search prefix");
    }
    if m.permissions.iter().any(|p| {
        !matches!(
            p.as_str(),
            "clipboard.write" | "files.open" | "context.read" | "category.files.read"
        )
    }) {
        return err("Unknown permission");
    }
    let mut cmd_ids = std::collections::HashSet::new();
    for c in &m.commands {
        if !is_valid_command_id(&c.id)
            || c.title.trim().is_empty()
            || c.title.chars().count() > 100
            || !cmd_ids.insert(c.id.as_str())
        {
            return err("Invalid commands");
        }
    }
    let mut setting_keys = std::collections::HashSet::new();
    for s in &m.settings {
        if !is_valid_command_id(&s.key)
            || s.title.trim().is_empty()
            || s.title.chars().count() > 100
            || s.default.as_ref().is_some_and(|d| d.chars().count() > 4096)
            || !setting_keys.insert(s.key.as_str())
        {
            return err("Invalid settings");
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyV1Info {
    pub id: String,
    pub name: String,
    pub version: String,
    pub runtime: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ManifestKind {
    V2(Box<PluginManifest>),
    LegacyV1(LegacyV1Info),
}

fn get_ci<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    map.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)
}

fn get_str_ci(map: &Map<String, Value>, key: &str) -> Option<String> {
    get_ci(map, key).and_then(Value::as_str).map(str::to_string)
}

fn legacy_info(map: &Map<String, Value>) -> Result<LegacyV1Info, ManifestError> {
    let id = get_str_ci(map, "Id").unwrap_or_default();
    if !is_valid_plugin_id(&id) {
        return err("Invalid plugin ID");
    }
    let name = get_str_ci(map, "Name")
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| id.clone());
    let version = get_str_ci(map, "Version").unwrap_or_else(|| "0.0.0".to_string());
    let runtime_raw = get_str_ci(map, "Runtime").unwrap_or_else(|| "Native".to_string());
    let runtime = match runtime_raw.to_ascii_lowercase().as_str() {
        "native" => "native".to_string(),
        "shareddotnet" => "sharedDotNet".to_string(),
        "appearance" => "appearance".to_string(),
        "webpage" => "webPage".to_string(),
        _ => runtime_raw,
    };
    Ok(LegacyV1Info {
        id,
        name,
        version,
        runtime,
    })
}

/// Reads and validates a manifest, detecting v2 manifests and inert legacy v1 manifests.
pub fn inspect_manifest_text(text: &str) -> Result<ManifestKind, ManifestError> {
    if text.chars().count() > 65536 {
        return err("Manifest too large");
    }
    let trimmed = text.trim_start_matches('\u{feff}');
    let value: Value = serde_json::from_str(trimmed)
        .map_err(|_| ManifestError("Invalid plugin manifest JSON".into()))?;
    let Some(map) = value.as_object() else {
        return err("Missing manifest");
    };
    let api = get_ci(map, "apiVersion").and_then(Value::as_i64);
    let has_pascal_key = map
        .keys()
        .any(|k| k.chars().next().is_some_and(char::is_uppercase));
    match api {
        Some(1) => Ok(ManifestKind::LegacyV1(legacy_info(map)?)),
        Some(2) => {
            let manifest: PluginManifest = serde_json::from_value(value)
                .map_err(|e| ManifestError(format!("Invalid manifest: {e}")))?;
            validate_manifest(&manifest)?;
            Ok(ManifestKind::V2(Box::new(manifest)))
        }
        _ if has_pascal_key => Ok(ManifestKind::LegacyV1(legacy_info(map)?)),
        Some(_) => err("Unsupported plugin API version"),
        None => err("Unsupported plugin API version"),
    }
}
