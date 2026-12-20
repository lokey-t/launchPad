use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use thiserror::Error;
use time::OffsetDateTime;
use time::format_description::well_known::{Iso8601, Rfc3339};
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("配置结构无效: {0}")]
    InvalidFormat(String),
    #[error("JSON 解析失败: {0}")]
    Json(#[from] serde_json::Error),
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
}

pub fn new_id() -> String {
    Uuid::new_v4().simple().to_string()
}

pub fn clamp_hover_seconds(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.3, 5.0)
    } else {
        2.0
    }
}

mod serde_datetime_opt {
    use super::*;

    pub fn serialize<S: Serializer>(
        value: &Option<OffsetDateTime>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(dt) => dt
                .format(&Rfc3339)
                .map_err(serde::ser::Error::custom)?
                .serialize(serializer),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<OffsetDateTime>, D::Error> {
        let opt = Option::<String>::deserialize(deserializer)?;
        opt.map(|s| {
            OffsetDateTime::parse(&s, &Rfc3339)
                .or_else(|_| OffsetDateTime::parse(&s, &Iso8601::DEFAULT))
                .map_err(|e| D::Error::custom(format!("无效 ISO 8601 时间 '{s}': {e}")))
        })
        .transpose()
    }
}

fn de_null_as_default<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(
    deserializer: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn de_id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_else(new_id))
}

fn de_hover_seconds<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    Ok(clamp_hover_seconds(f64::deserialize(deserializer)?))
}

macro_rules! string_default {
    ($fn_default:ident, $fn_de:ident, $val:expr) => {
        fn $fn_default() -> String {
            $val.to_string()
        }
        fn $fn_de<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
            Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_else($fn_default))
        }
    };
}

fn default_one() -> f64 {
    1.0
}
fn default_true() -> bool {
    true
}
fn default_hotkey_modifiers() -> i32 {
    0x0001
}
fn default_hotkey_key() -> i32 {
    0x20
}
fn default_hover_seconds() -> f64 {
    2.0
}
fn default_bg_dim() -> f64 {
    0.35
}
fn default_neg_one() -> f64 {
    -1.0
}
fn default_glass_depth() -> f64 {
    0.7
}
fn default_shadow_dir() -> f64 {
    270.0
}
fn default_shadow_depth() -> f64 {
    3.0
}
fn default_shadow_strength() -> f64 {
    0.3
}

string_default!(default_language, de_language, "zh-CN");
string_default!(default_theme, de_theme, "Light");
string_default!(default_animation_mode, de_animation_mode, "Balanced");
string_default!(default_icon_size, de_icon_size, "Medium");
string_default!(default_position, de_position, "Center");
string_default!(default_launch_mode, de_launch_mode, "Single");
string_default!(default_profile_name, de_profile_name, "自定义");
string_default!(default_solid, de_solid, "Solid");
string_default!(default_accent, de_accent, "#2E6D99");
string_default!(default_white, de_white, "#FFFFFF");
string_default!(default_text, de_text, "#1F2328");
string_default!(default_none_str, de_none_str, "None");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct IconEffectOptions {
    #[serde(default = "default_one")]
    pub strength: f64,
    #[serde(default = "default_one")]
    pub border_scale: f64,
    #[serde(default = "default_one")]
    pub speed: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for IconEffectOptions {
    fn default() -> Self {
        Self {
            strength: 1.0,
            border_scale: 1.0,
            speed: 1.0,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ThemeProfile {
    #[serde(default)]
    pub source_version: Option<String>,
    #[serde(default = "default_profile_name", deserialize_with = "de_profile_name")]
    pub name: String,
    #[serde(default = "default_theme", deserialize_with = "de_theme")]
    pub base_theme: String,
    #[serde(default = "default_solid", deserialize_with = "de_solid")]
    pub material: String,
    #[serde(default)]
    pub override_material: Option<bool>,
    #[serde(default = "default_accent", deserialize_with = "de_accent")]
    pub accent: String,
    #[serde(default = "default_white", deserialize_with = "de_white")]
    pub surface: String,
    #[serde(default = "default_text", deserialize_with = "de_text")]
    pub text: String,
    #[serde(default = "default_true")]
    pub override_colors: bool,
    #[serde(default = "default_true")]
    pub override_background: bool,
    #[serde(default)]
    pub background_path: Option<String>,
    #[serde(default = "default_bg_dim")]
    pub background_dim: f64,
    #[serde(default = "default_neg_one")]
    pub glass_blur_strength: f64,
    #[serde(default = "default_glass_depth")]
    pub glass_color_depth: f64,
    #[serde(default = "default_neg_one")]
    pub glass_opacity: f64,
    #[serde(default)]
    pub override_icons: bool,
    #[serde(default = "default_white", deserialize_with = "de_white")]
    pub icon_background: String,
    #[serde(default)]
    pub icon_opacity: f64,
    #[serde(default = "default_none_str", deserialize_with = "de_none_str")]
    pub icon_border_mode: String,
    #[serde(default = "default_none_str", deserialize_with = "de_none_str")]
    pub icon_fallback_mode: String,
    #[serde(default = "default_white", deserialize_with = "de_white")]
    pub icon_border_color: String,
    #[serde(default = "default_one")]
    pub icon_border_width: f64,
    #[serde(default = "default_shadow_dir")]
    pub icon_shadow_direction: f64,
    #[serde(default = "default_shadow_depth")]
    pub icon_shadow_depth: f64,
    #[serde(default = "default_shadow_strength")]
    pub icon_shadow_strength: f64,
    #[serde(default, deserialize_with = "de_null_as_default")]
    pub icon_effects: BTreeMap<String, IconEffectOptions>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for ThemeProfile {
    fn default() -> Self {
        Self {
            source_version: None,
            name: default_profile_name(),
            base_theme: default_theme(),
            material: default_solid(),
            override_material: None,
            accent: default_accent(),
            surface: default_white(),
            text: default_text(),
            override_colors: true,
            override_background: true,
            background_path: None,
            background_dim: default_bg_dim(),
            glass_blur_strength: default_neg_one(),
            glass_color_depth: default_glass_depth(),
            glass_opacity: default_neg_one(),
            override_icons: false,
            icon_background: default_white(),
            icon_opacity: 0.0,
            icon_border_mode: default_none_str(),
            icon_fallback_mode: default_none_str(),
            icon_border_color: default_white(),
            icon_border_width: default_one(),
            icon_shadow_direction: default_shadow_dir(),
            icon_shadow_depth: default_shadow_depth(),
            icon_shadow_strength: default_shadow_strength(),
            icon_effects: BTreeMap::new(),
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppItem {
    #[serde(default = "new_id", deserialize_with = "de_id")]
    pub id: String,
    #[serde(default, with = "serde_datetime_opt")]
    pub added_at: Option<OffsetDateTime>,
    #[serde(default, with = "serde_datetime_opt")]
    pub last_opened_at: Option<OffsetDateTime>,
    #[serde(default, deserialize_with = "de_null_as_default")]
    pub name: String,
    #[serde(default)]
    pub icon_background: Option<String>,
    #[serde(default)]
    pub icon_opacity: Option<f64>,
    #[serde(default)]
    pub custom_icon_path: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub args: Option<String>,
    #[serde(default)]
    pub working_directory: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AppItem {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            added_at: None,
            last_opened_at: None,
            name: name.into(),
            icon_background: None,
            icon_opacity: None,
            custom_icon_path: None,
            path: None,
            args: None,
            working_directory: None,
            extra: Map::new(),
        }
    }

    pub fn is_lnk(&self) -> bool {
        self.path.as_deref().is_some_and(|p| {
            p.len() >= 4
                && p.get(p.len() - 4..)
                    .is_some_and(|ext| ext.eq_ignore_ascii_case(".lnk"))
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppFolder {
    #[serde(default = "new_id", deserialize_with = "de_id")]
    pub id: String,
    #[serde(default, with = "serde_datetime_opt")]
    pub added_at: Option<OffsetDateTime>,
    #[serde(default, with = "serde_datetime_opt")]
    pub last_opened_at: Option<OffsetDateTime>,
    #[serde(default, deserialize_with = "de_null_as_default")]
    pub name: String,
    #[serde(default)]
    pub items: Vec<AppItem>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AppFolder {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            added_at: None,
            last_opened_at: None,
            name: name.into(),
            items: Vec::new(),
            extra: Map::new(),
        }
    }

    pub fn thumb_items(&self) -> &[AppItem] {
        let end = self.items.len().min(4);
        &self.items[..end]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AppEntry {
    App(AppItem),
    Folder(AppFolder),
    Unknown(Value),
}

impl AppEntry {
    pub fn is_visible(&self) -> bool {
        !matches!(self, Self::Unknown(_))
    }

    pub fn id(&self) -> Option<&str> {
        match self {
            Self::App(item) => Some(&item.id),
            Self::Folder(folder) => Some(&folder.id),
            Self::Unknown(value) => value.as_object().and_then(|obj| {
                obj.iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("Id"))
                    .and_then(|(_, v)| v.as_str())
            }),
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Self::App(item) => Some(&item.name),
            Self::Folder(folder) => Some(&folder.name),
            Self::Unknown(_) => None,
        }
    }

    pub fn added_at(&self) -> Option<OffsetDateTime> {
        match self {
            Self::App(item) => item.added_at,
            Self::Folder(folder) => folder.added_at,
            Self::Unknown(_) => None,
        }
    }

    pub fn last_opened_at(&self) -> Option<OffsetDateTime> {
        match self {
            Self::App(item) => item.last_opened_at,
            Self::Folder(folder) => folder.last_opened_at,
            Self::Unknown(_) => None,
        }
    }

    pub fn as_app(&self) -> Option<&AppItem> {
        match self {
            Self::App(item) => Some(item),
            _ => None,
        }
    }

    pub fn as_app_mut(&mut self) -> Option<&mut AppItem> {
        match self {
            Self::App(item) => Some(item),
            _ => None,
        }
    }

    pub fn as_folder(&self) -> Option<&AppFolder> {
        match self {
            Self::Folder(folder) => Some(folder),
            _ => None,
        }
    }

    pub fn as_folder_mut(&mut self) -> Option<&mut AppFolder> {
        match self {
            Self::Folder(folder) => Some(folder),
            _ => None,
        }
    }
}

#[derive(Serialize)]
struct TaggedEntry<'a, T: Serialize> {
    kind: &'static str,
    #[serde(flatten)]
    inner: &'a T,
}

impl Serialize for AppEntry {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::App(item) => TaggedEntry {
                kind: "app",
                inner: item,
            }
            .serialize(serializer),
            Self::Folder(folder) => TaggedEntry {
                kind: "folder",
                inner: folder,
            }
            .serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for AppEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        deserialize_entry_value(value).map_err(D::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppCategory {
    #[serde(default)]
    pub plugin_page: Option<String>,
    #[serde(default)]
    pub theme_override: Option<ThemeProfile>,
    #[serde(default = "new_id", deserialize_with = "de_id")]
    pub id: String,
    #[serde(default, deserialize_with = "de_null_as_default")]
    pub name: String,
    #[serde(default)]
    pub entries: Vec<AppEntry>,
    #[serde(default)]
    pub hotkey_modifiers: i32,
    #[serde(default)]
    pub hotkey_key: i32,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AppCategory {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            plugin_page: None,
            theme_override: None,
            id: new_id(),
            name: name.into(),
            entries: Vec::new(),
            hotkey_modifiers: 0,
            hotkey_key: 0,
            extra: Map::new(),
        }
    }

    pub fn has_theme_overrides(&self) -> bool {
        self.theme_override.as_ref().is_some_and(|t| {
            t.override_colors
                || t.override_background
                || t.override_material.unwrap_or(t.override_colors)
                || t.override_icons
                || t.background_path.as_deref().is_some_and(|p| !p.is_empty())
        })
    }

    pub fn hotkey_display(&self) -> String {
        if self.hotkey_modifiers == 0 || self.hotkey_key == 0 {
            String::new()
        } else {
            format_hotkey(self.hotkey_modifiers, self.hotkey_key)
        }
    }

    pub fn visible_entries(&self) -> impl Iterator<Item = &AppEntry> {
        self.entries.iter().filter(|e| e.is_visible())
    }

    pub fn visible_entries_mut(&mut self) -> impl Iterator<Item = &mut AppEntry> {
        self.entries.iter_mut().filter(|e| e.is_visible())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct LauncherConfig {
    #[serde(default = "default_language", deserialize_with = "de_language")]
    pub language: String,
    #[serde(default)]
    pub ignored_update_version: Option<String>,
    #[serde(default)]
    pub onboarding_pending: bool,
    #[serde(default = "default_true")]
    pub resolve_shortcuts: bool,
    #[serde(default)]
    pub auto_backup: bool,
    #[serde(default)]
    pub global_theme: Option<ThemeProfile>,
    #[serde(default = "default_true")]
    pub show_theme_button: bool,
    #[serde(default = "default_hotkey_modifiers")]
    pub hotkey_modifiers: i32,
    #[serde(default = "default_hotkey_key")]
    pub hotkey_key: i32,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub auto_start_as_administrator: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_floating_button: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floating_button_position: Option<[i32; 2]>,
    #[serde(default = "default_theme", deserialize_with = "de_theme")]
    pub theme: String,
    #[serde(
        default = "default_animation_mode",
        deserialize_with = "de_animation_mode"
    )]
    pub animation_mode: String,
    #[serde(
        default = "default_hover_seconds",
        deserialize_with = "de_hover_seconds"
    )]
    pub folder_hover_seconds: f64,
    #[serde(
        default = "default_hover_seconds",
        deserialize_with = "de_hover_seconds"
    )]
    pub category_hover_seconds: f64,
    #[serde(default = "default_icon_size", deserialize_with = "de_icon_size")]
    pub icon_size: String,
    #[serde(default = "default_position", deserialize_with = "de_position")]
    pub position: String,
    #[serde(default)]
    pub last_left: Option<f64>,
    #[serde(default)]
    pub last_top: Option<f64>,
    #[serde(default = "default_launch_mode", deserialize_with = "de_launch_mode")]
    pub launch_mode: String,
    #[serde(default)]
    pub hide_on_focus_lost: bool,
    #[serde(default)]
    pub hide_after_launch: bool,
    #[serde(default)]
    pub allow_category_hotkey_to_close: bool,
    #[serde(default)]
    pub categories: Vec<AppCategory>,
    #[serde(default)]
    pub global_order: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            language: default_language(),
            ignored_update_version: None,
            onboarding_pending: false,
            resolve_shortcuts: true,
            auto_backup: false,
            global_theme: None,
            show_theme_button: true,
            hotkey_modifiers: default_hotkey_modifiers(),
            hotkey_key: default_hotkey_key(),
            auto_start: false,
            auto_start_as_administrator: false,
            minimize_to_tray: true,
            show_floating_button: false,
            floating_button_position: None,
            theme: default_theme(),
            animation_mode: default_animation_mode(),
            folder_hover_seconds: default_hover_seconds(),
            category_hover_seconds: default_hover_seconds(),
            icon_size: default_icon_size(),
            position: default_position(),
            last_left: None,
            last_top: None,
            launch_mode: default_launch_mode(),
            hide_on_focus_lost: false,
            hide_after_launch: false,
            allow_category_hotkey_to_close: false,
            categories: Vec::new(),
            global_order: Vec::new(),
            extra: Map::new(),
        }
    }
}

impl LauncherConfig {
    pub fn get_or_create_category(&mut self, name: &str) -> &mut AppCategory {
        let idx = if let Some(pos) = self.categories.iter().position(|c| c.name == name) {
            pos
        } else {
            self.categories.push(AppCategory::new(name));
            self.categories.len() - 1
        };
        &mut self.categories[idx]
    }

    pub fn visible_entries(&self) -> impl Iterator<Item = &AppEntry> {
        self.categories.iter().flat_map(|c| c.visible_entries())
    }

    pub fn find_entry(&self, id: &str) -> Option<&AppEntry> {
        for cat in &self.categories {
            for entry in &cat.entries {
                if !entry.is_visible() {
                    continue;
                }
                if entry.id() == Some(id) {
                    return Some(entry);
                }
            }
        }
        None
    }

    pub fn set_folder_hover_seconds(&mut self, value: f64) {
        self.folder_hover_seconds = clamp_hover_seconds(value);
    }

    pub fn set_category_hover_seconds(&mut self, value: f64) {
        self.category_hover_seconds = clamp_hover_seconds(value);
    }
}

const LAUNCHER_KEYS: &[&str] = &[
    "Language",
    "IgnoredUpdateVersion",
    "OnboardingPending",
    "ResolveShortcuts",
    "AutoBackup",
    "GlobalTheme",
    "ShowThemeButton",
    "HotkeyModifiers",
    "HotkeyKey",
    "AutoStart",
    "AutoStartAsAdministrator",
    "MinimizeToTray",
    "ShowFloatingButton",
    "FloatingButtonPosition",
    "Theme",
    "AnimationMode",
    "FolderHoverSeconds",
    "CategoryHoverSeconds",
    "IconSize",
    "Position",
    "LastLeft",
    "LastTop",
    "LaunchMode",
    "HideOnFocusLost",
    "HideAfterLaunch",
    "AllowCategoryHotkeyToClose",
    "Categories",
    "GlobalOrder",
];

const CATEGORY_KEYS: &[&str] = &[
    "PluginPage",
    "ThemeOverride",
    "Id",
    "Name",
    "Entries",
    "HotkeyModifiers",
    "HotkeyKey",
];

const APP_ITEM_KEYS_WITH_KIND: &[&str] = &[
    "kind",
    "Id",
    "AddedAt",
    "LastOpenedAt",
    "Name",
    "IconBackground",
    "IconOpacity",
    "CustomIconPath",
    "Path",
    "Args",
    "WorkingDirectory",
];

const APP_ITEM_KEYS: &[&str] = &[
    "Id",
    "AddedAt",
    "LastOpenedAt",
    "Name",
    "IconBackground",
    "IconOpacity",
    "CustomIconPath",
    "Path",
    "Args",
    "WorkingDirectory",
];

const APP_FOLDER_KEYS: &[&str] = &["kind", "Id", "AddedAt", "LastOpenedAt", "Name", "Items"];

const THEME_PROFILE_KEYS: &[&str] = &[
    "SourceVersion",
    "Name",
    "BaseTheme",
    "Material",
    "OverrideMaterial",
    "Accent",
    "Surface",
    "Text",
    "OverrideColors",
    "OverrideBackground",
    "BackgroundPath",
    "BackgroundDim",
    "GlassBlurStrength",
    "GlassColorDepth",
    "GlassOpacity",
    "OverrideIcons",
    "IconBackground",
    "IconOpacity",
    "IconBorderMode",
    "IconFallbackMode",
    "IconBorderColor",
    "IconBorderWidth",
    "IconShadowDirection",
    "IconShadowDepth",
    "IconShadowStrength",
    "IconEffects",
];

const ICON_EFFECT_KEYS: &[&str] = &["Strength", "BorderScale", "Speed"];

fn canonicalize_object_keys(map: Map<String, Value>, known: &[&str]) -> Map<String, Value> {
    let mut out = Map::with_capacity(map.len());
    for (key, value) in map {
        let canonical = known.iter().copied().find(|k| k.eq_ignore_ascii_case(&key));
        out.insert(canonical.map_or(key, str::to_string), value);
    }
    out
}

fn canonicalize_theme_value(value: Value) -> Value {
    let Value::Object(map) = value else {
        return value;
    };
    let mut map = canonicalize_object_keys(map, THEME_PROFILE_KEYS);
    if let Some(Value::Object(effects)) = map.get_mut("IconEffects") {
        let old = std::mem::take(effects);
        for (effect_id, opts) in old {
            let normalized = match opts {
                Value::Object(m) => Value::Object(canonicalize_object_keys(m, ICON_EFFECT_KEYS)),
                other => other,
            };
            effects.insert(effect_id, normalized);
        }
    }
    Value::Object(map)
}

/// Deserializes a `ThemeProfile` from a `serde_json::Value` case-insensitively,
/// preserving all unknown fields in `extra` and migrating legacy `"Liquid"` material to `"Frosted"`.
pub fn deserialize_theme_profile_value(value: Value) -> Result<ThemeProfile, ConfigError> {
    if !value.is_object() {
        return Err(ConfigError::InvalidFormat(
            "主题配置必须是 JSON 对象。".into(),
        ));
    }
    let normalized = canonicalize_theme_value(value);
    let mut profile: ThemeProfile = serde_json::from_value(normalized)?;
    if profile.material == "Liquid" {
        profile.material = "Frosted".to_string();
    }
    Ok(profile)
}

fn deserialize_entry_value(value: Value) -> Result<AppEntry, ConfigError> {
    let Value::Object(raw) = value else {
        return Err(ConfigError::InvalidFormat("条目必须是 JSON 对象。".into()));
    };
    let kind_value = raw
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("kind"))
        .and_then(|(_, v)| v.as_str());
    let Some(kind) = kind_value else {
        return Err(ConfigError::InvalidFormat(
            "条目缺少有效的 kind 字段。".into(),
        ));
    };
    match kind {
        "app" => {
            let mut normalized = canonicalize_object_keys(raw, APP_ITEM_KEYS_WITH_KIND);
            if !matches!(normalized.get("Name"), Some(Value::String(_))) {
                return Err(ConfigError::InvalidFormat("应用条目缺少 Name。".into()));
            }
            normalized.remove("kind");
            let item: AppItem = serde_json::from_value(Value::Object(normalized))?;
            Ok(AppEntry::App(item))
        }
        "folder" => {
            let mut normalized = canonicalize_object_keys(raw, APP_FOLDER_KEYS);
            if !matches!(normalized.get("Name"), Some(Value::String(_))) {
                return Err(ConfigError::InvalidFormat("文件夹条目缺少 Name。".into()));
            }
            if let Some(items_val) = normalized.get_mut("Items") {
                let Value::Array(items_arr) = items_val else {
                    return Err(ConfigError::InvalidFormat(
                        "文件夹 Items 必须为数组。".into(),
                    ));
                };
                for item in items_arr.iter_mut() {
                    let Value::Object(item_map) = item else {
                        return Err(ConfigError::InvalidFormat("文件夹子项必须为对象。".into()));
                    };
                    let owned = std::mem::take(item_map);
                    *item_map = canonicalize_object_keys(owned, APP_ITEM_KEYS);
                }
            }
            normalized.remove("kind");
            let folder: AppFolder = serde_json::from_value(Value::Object(normalized))?;
            Ok(AppEntry::Folder(folder))
        }
        _ => Ok(AppEntry::Unknown(Value::Object(raw))),
    }
}

fn migrate_liquid_material(config: &mut LauncherConfig) {
    if let Some(theme) = &mut config.global_theme
        && theme.material == "Liquid"
    {
        theme.material = "Frosted".to_string();
    }
    for cat in &mut config.categories {
        if let Some(theme) = &mut cat.theme_override
            && theme.material == "Liquid"
        {
            theme.material = "Frosted".to_string();
        }
    }
}

pub fn from_json(json: &str) -> Result<LauncherConfig, ConfigError> {
    let trimmed = json.strip_prefix('\u{FEFF}').unwrap_or(json);
    let root: Value = serde_json::from_str(trimmed)?;
    let Value::Object(root_map) = root else {
        return Err(ConfigError::InvalidFormat("配置结构无效。".into()));
    };
    let mut root_map = canonicalize_object_keys(root_map, LAUNCHER_KEYS);

    if let Some(global_order) = root_map.get("GlobalOrder") {
        let Value::Array(arr) = global_order else {
            return Err(ConfigError::InvalidFormat(
                "GlobalOrder 必须为数组。".into(),
            ));
        };
        if arr.iter().any(|v| !v.is_string()) {
            return Err(ConfigError::InvalidFormat(
                "GlobalOrder 项必须为字符串。".into(),
            ));
        }
    }

    let Some(Value::Array(raw_categories)) = root_map.get_mut("Categories") else {
        return Err(ConfigError::InvalidFormat("配置缺少分类列表。".into()));
    };

    for cat_val in raw_categories.iter_mut() {
        let Value::Object(cat_map) = cat_val else {
            return Err(ConfigError::InvalidFormat("分类项必须为对象。".into()));
        };
        let owned = std::mem::take(cat_map);
        let mut normalized_cat = canonicalize_object_keys(owned, CATEGORY_KEYS);
        if let Some(theme_override) = normalized_cat.remove("ThemeOverride") {
            normalized_cat.insert(
                "ThemeOverride".to_string(),
                canonicalize_theme_value(theme_override),
            );
        }
        if let Some(entries_val) = normalized_cat.get_mut("Entries") {
            let Value::Array(entries) = entries_val else {
                return Err(ConfigError::InvalidFormat(
                    "分类 Entries 必须为数组。".into(),
                ));
            };
            // Validate every entry eagerly so unknown-kind errors or missing Name fail consistently.
            for entry in entries.iter() {
                deserialize_entry_value(entry.clone())?;
            }
        }
        *cat_map = normalized_cat;
    }

    if let Some(global_theme) = root_map.remove("GlobalTheme") {
        root_map.insert(
            "GlobalTheme".to_string(),
            canonicalize_theme_value(global_theme),
        );
    }

    let mut config: LauncherConfig = serde_json::from_value(Value::Object(root_map))?;
    migrate_liquid_material(&mut config);
    Ok(config)
}

pub fn to_json(config: &LauncherConfig) -> String {
    let mut extra_unknown_ids = Vec::new();
    let seen: HashSet<&str> = config.global_order.iter().map(String::as_str).collect();
    for cat in &config.categories {
        for entry in &cat.entries {
            if matches!(entry, AppEntry::Unknown(_))
                && let Some(id) = entry.id()
                && !seen.contains(id)
                && !extra_unknown_ids.iter().any(|x| x == id)
            {
                extra_unknown_ids.push(id.to_string());
            }
        }
    }

    if extra_unknown_ids.is_empty() {
        serde_json::to_string_pretty(config).unwrap_or_else(|_| "{}".to_string())
    } else {
        let mut cloned = config.clone();
        cloned.global_order.extend(extra_unknown_ids);
        serde_json::to_string_pretty(&cloned).unwrap_or_else(|_| "{}".to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadStatus {
    Loaded,
    NotFound,
    Corrupt {
        backup_path: Option<PathBuf>,
        error: String,
    },
}

#[derive(Debug, Clone)]
pub struct LoadOutcome {
    pub config: LauncherConfig,
    pub status: LoadStatus,
    pub save_blocked: bool,
}

pub fn load(path: &Path) -> LoadOutcome {
    let content = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return LoadOutcome {
                config: LauncherConfig {
                    onboarding_pending: true,
                    ..LauncherConfig::default()
                },
                status: LoadStatus::NotFound,
                save_blocked: false,
            };
        }
        Err(err) => return handle_corrupt_load(path, err.to_string()),
    };

    match from_json(&content) {
        Ok(config) => LoadOutcome {
            config,
            status: LoadStatus::Loaded,
            save_blocked: false,
        },
        Err(err) => handle_corrupt_load(path, err.to_string()),
    }
}

fn handle_corrupt_load(path: &Path, error: String) -> LoadOutcome {
    let backup = PathBuf::from(format!("{}.corrupt-{}.bak", path.display(), new_id()));
    match fs::copy(path, &backup) {
        Ok(_) => LoadOutcome {
            config: LauncherConfig::default(),
            status: LoadStatus::Corrupt {
                backup_path: Some(backup),
                error,
            },
            save_blocked: false,
        },
        Err(_) => LoadOutcome {
            config: LauncherConfig::default(),
            status: LoadStatus::Corrupt {
                backup_path: None,
                error,
            },
            save_blocked: true,
        },
    }
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

pub fn save_atomic(path: &Path, json: &str) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    if path.exists()
        && let Ok(existing) = fs::read_to_string(path)
        && existing == json
    {
        return Ok(());
    }

    let tmp_path = PathBuf::from(format!("{}.{}.tmp", path.display(), new_id()));
    let _guard = TempFileGuard(tmp_path.clone());
    fs::write(&tmp_path, json.as_bytes())?;

    if path.exists() {
        let bak_path = PathBuf::from(format!("{}.bak", path.display()));
        fs::copy(path, &bak_path)?;
    }

    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct SaveSnapshot {
    pub version: u64,
    pub json: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveWriteOutcome {
    Written,
    SkippedStale,
    Blocked,
}

#[derive(Debug)]
pub struct SaveQueue {
    version: AtomicU64,
    blocked: AtomicBool,
    gate: Mutex<()>,
}

impl Default for SaveQueue {
    fn default() -> Self {
        Self::new(false)
    }
}

impl SaveQueue {
    pub fn new(blocked: bool) -> Self {
        Self {
            version: AtomicU64::new(0),
            blocked: AtomicBool::new(blocked),
            gate: Mutex::new(()),
        }
    }

    pub fn is_blocked(&self) -> bool {
        self.blocked.load(Ordering::Acquire)
    }

    pub fn set_blocked(&self, blocked: bool) {
        self.blocked.store(blocked, Ordering::Release);
    }

    pub fn current_version(&self) -> u64 {
        self.version.load(Ordering::SeqCst)
    }

    pub fn snapshot(&self, config: &LauncherConfig) -> Option<SaveSnapshot> {
        if self.is_blocked() {
            return None;
        }
        let json = to_json(config);
        let version = self.version.fetch_add(1, Ordering::SeqCst) + 1;
        Some(SaveSnapshot { version, json })
    }

    pub fn commit_snapshot(
        &self,
        path: &Path,
        snapshot: &SaveSnapshot,
    ) -> Result<SaveWriteOutcome, ConfigError> {
        if self.is_blocked() {
            return Ok(SaveWriteOutcome::Blocked);
        }
        let _lock = self
            .gate
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.is_blocked() {
            return Ok(SaveWriteOutcome::Blocked);
        }
        if snapshot.version != self.version.load(Ordering::SeqCst) {
            return Ok(SaveWriteOutcome::SkippedStale);
        }
        save_atomic(path, &snapshot.json)?;
        Ok(SaveWriteOutcome::Written)
    }

    pub fn save_now(
        &self,
        path: &Path,
        config: &LauncherConfig,
    ) -> Result<SaveWriteOutcome, ConfigError> {
        if self.is_blocked() {
            return Ok(SaveWriteOutcome::Blocked);
        }
        let _lock = self
            .gate
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.is_blocked() {
            return Ok(SaveWriteOutcome::Blocked);
        }
        self.version.fetch_add(1, Ordering::SeqCst);
        let json = to_json(config);
        save_atomic(path, &json)?;
        Ok(SaveWriteOutcome::Written)
    }
}

pub fn read_hotkey(path: &Path) -> (i32, i32) {
    let default = (default_hotkey_modifiers(), default_hotkey_key());
    let Ok(text) = fs::read_to_string(path) else {
        return default;
    };
    let trimmed = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) else {
        return default;
    };
    let normalized = canonicalize_object_keys(map, &["HotkeyModifiers", "HotkeyKey"]);
    let modifiers = match normalized.get("HotkeyModifiers") {
        None => default.0,
        Some(v) => match v.as_i64().and_then(|n| i32::try_from(n).ok()) {
            Some(n) => n,
            None => return default,
        },
    };
    let key = match normalized.get("HotkeyKey") {
        None => default.1,
        Some(v) => match v.as_i64().and_then(|n| i32::try_from(n).ok()) {
            Some(n) => n,
            None => return default,
        },
    };
    (modifiers, key)
}

pub fn format_hotkey(modifiers: i32, key: i32) -> String {
    let mut parts = Vec::with_capacity(5);
    let mods = modifiers as u32;
    if (mods & 2) != 0 {
        parts.push("Ctrl".to_string());
    }
    if (mods & 1) != 0 {
        parts.push("Alt".to_string());
    }
    if (mods & 4) != 0 {
        parts.push("Shift".to_string());
    }
    if (mods & 8) != 0 {
        parts.push("Win".to_string());
    }
    parts.push(format_virtual_key(key));
    parts.join(" + ")
}

fn format_virtual_key(key: i32) -> String {
    match key {
        0x08 => "Back".to_string(),
        0x09 => "Tab".to_string(),
        0x0C => "Clear".to_string(),
        0x0D => "Return".to_string(),
        0x13 => "Pause".to_string(),
        0x14 => "Capital".to_string(),
        0x1B => "Escape".to_string(),
        0x20 => "Space".to_string(),
        0x21 => "PageUp".to_string(),
        0x22 => "Next".to_string(),
        0x23 => "End".to_string(),
        0x24 => "Home".to_string(),
        0x25 => "Left".to_string(),
        0x26 => "Up".to_string(),
        0x27 => "Right".to_string(),
        0x28 => "Down".to_string(),
        0x2C => "Snapshot".to_string(),
        0x2D => "Insert".to_string(),
        0x2E => "Delete".to_string(),
        0x30..=0x39 => format!("D{}", key - 0x30),
        0x41..=0x5A => {
            let ch = (key as u8) as char;
            ch.to_string()
        }
        0x5B => "LWin".to_string(),
        0x5C => "RWin".to_string(),
        0x5D => "Apps".to_string(),
        0x60..=0x69 => format!("NumPad{}", key - 0x60),
        0x6A => "Multiply".to_string(),
        0x6B => "Add".to_string(),
        0x6C => "Separator".to_string(),
        0x6D => "Subtract".to_string(),
        0x6E => "Decimal".to_string(),
        0x6F => "Divide".to_string(),
        0x70..=0x87 => format!("F{}", key - 0x70 + 1),
        0x90 => "NumLock".to_string(),
        0x91 => "Scroll".to_string(),
        0xBA => "Oem1".to_string(),
        0xBB => "OemPlus".to_string(),
        0xBC => "OemComma".to_string(),
        0xBD => "OemMinus".to_string(),
        0xBE => "OemPeriod".to_string(),
        0xBF => "OemQuestion".to_string(),
        0xC0 => "OemTilde".to_string(),
        0xDB => "OemOpenBrackets".to_string(),
        0xDC => "OemPipe".to_string(),
        0xDD => "OemCloseBrackets".to_string(),
        0xDE => "OemQuotes".to_string(),
        0xDF => "Oem8".to_string(),
        0xE2 => "OemBackslash".to_string(),
        _ => key.to_string(),
    }
}
