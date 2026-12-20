use std::sync::OnceLock;

use crate::config::{AppCategory, LauncherConfig, ThemeProfile};

static PRESETS: OnceLock<[ThemeProfile; 6]> = OnceLock::new();

pub fn presets() -> &'static [ThemeProfile] {
    PRESETS.get_or_init(|| {
        [
            ThemeProfile {
                name: "云白".to_string(),
                ..ThemeProfile::default()
            },
            ThemeProfile {
                name: "午夜".to_string(),
                base_theme: "Dark".to_string(),
                surface: "#20242C".to_string(),
                text: "#F2F4F8".to_string(),
                accent: "#93B4FA".to_string(),
                ..ThemeProfile::default()
            },
            ThemeProfile {
                name: "海盐".to_string(),
                surface: "#EAF5F8".to_string(),
                text: "#183F51".to_string(),
                accent: "#157F9B".to_string(),
                ..ThemeProfile::default()
            },
            ThemeProfile {
                name: "苔绿".to_string(),
                surface: "#EDF2EA".to_string(),
                text: "#293E32".to_string(),
                accent: "#477653".to_string(),
                ..ThemeProfile::default()
            },
            ThemeProfile {
                name: "暮紫".to_string(),
                base_theme: "Dark".to_string(),
                surface: "#302B40".to_string(),
                text: "#F3EBFF".to_string(),
                accent: "#C3A1EB".to_string(),
                ..ThemeProfile::default()
            },
            ThemeProfile {
                name: "蔷薇".to_string(),
                surface: "#FCF0F2".to_string(),
                text: "#59363F".to_string(),
                accent: "#AF5B76".to_string(),
                ..ThemeProfile::default()
            },
        ]
    })
}

pub fn global(config: &LauncherConfig, system_dark: bool) -> ThemeProfile {
    if let Some(theme) = &config.global_theme {
        return theme.clone();
    }
    let dark = config.theme == "Dark" || (config.theme == "System" && system_dark);
    presets()[if dark { 1 } else { 0 }].clone()
}

pub fn resolve(
    config: &LauncherConfig,
    category: Option<&AppCategory>,
    system_dark: bool,
) -> ThemeProfile {
    let mut result = global(config, system_dark);
    let Some(local) = category.and_then(|c| c.theme_override.as_ref()) else {
        return result;
    };

    for (k, v) in &local.extra {
        result.extra.insert(k.clone(), v.clone());
    }

    if let Some(source_ver) = &local.source_version
        && is_newer_version(source_ver, env!("CARGO_PKG_VERSION"))
    {
        result.source_version = Some(source_ver.clone());
    }

    if local.override_colors {
        result.name = local.name.clone();
        result.base_theme = local.base_theme.clone();
        result.surface = local.surface.clone();
        result.text = local.text.clone();
        result.accent = local.accent.clone();
    }

    if local.override_material.unwrap_or(local.override_colors) {
        result.material = local.material.clone();
        result.glass_opacity = local.glass_opacity;
        result.glass_blur_strength = local.glass_blur_strength;
        result.glass_color_depth = local.glass_color_depth;
    }

    if local.override_icons {
        result.icon_background = local.icon_background.clone();
        result.icon_opacity = local.icon_opacity;
        result.icon_border_mode = local.icon_border_mode.clone();
        result.icon_border_color = local.icon_border_color.clone();
        result.icon_border_width = local.icon_border_width;
        result.icon_shadow_direction = local.icon_shadow_direction;
        result.icon_shadow_depth = local.icon_shadow_depth;
        result.icon_shadow_strength = local.icon_shadow_strength;
        result.icon_effects = local.icon_effects.clone();
        result.icon_fallback_mode = local.icon_fallback_mode.clone();
    }

    if local.override_background {
        result.background_path = local.background_path.clone();
        result.background_dim = local.background_dim;
    }

    result
}

fn parse_version_tuple(version: &str) -> Option<(u32, u32, i64, i64)> {
    let parts: Vec<&str> = version.trim().split('.').collect();
    if !(2..=4).contains(&parts.len()) {
        return None;
    }
    let major = parts[0].parse::<u32>().ok()?;
    let minor = parts[1].parse::<u32>().ok()?;
    let build = if parts.len() >= 3 {
        i64::from(parts[2].parse::<u32>().ok()?)
    } else {
        -1
    };
    let rev = if parts.len() == 4 {
        i64::from(parts[3].parse::<u32>().ok()?)
    } else {
        -1
    };
    Some((major, minor, build, rev))
}

pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    match (parse_version_tuple(candidate), parse_version_tuple(current)) {
        (Some(cand), Some(curr)) => cand > curr,
        _ => false,
    }
}

pub fn glass_strength(profile: &ThemeProfile) -> f64 {
    let value = if profile.glass_blur_strength >= 0.0 {
        profile.glass_blur_strength
    } else {
        profile.glass_opacity
    };
    if value.is_finite() && value >= 0.0 {
        value.clamp(0.0, 1.0)
    } else {
        0.7
    }
}

pub fn glass_depth(profile: &ThemeProfile) -> f64 {
    if profile.glass_color_depth.is_finite() {
        profile.glass_color_depth.clamp(0.0, 1.0)
    } else {
        0.7
    }
}

pub fn glass_surface_color(profile: &ThemeProfile) -> [u8; 4] {
    let mut color = parse_color(&profile.surface, "#FFFFFF");
    color[3] = if profile.material == "Frosted" {
        (255.0 * glass_depth(profile)).round().clamp(1.0, 255.0) as u8
    } else {
        255
    };
    color
}

pub fn parse_color(value: &str, fallback: &str) -> [u8; 4] {
    try_parse_hex_color(value)
        .or_else(|| try_parse_hex_color(fallback))
        .unwrap_or([255, 255, 255, 255])
}

/// Parses `#RGB` or `#RRGGBB` (with optional `#` prefix) into `[r, g, b]`.
pub fn try_parse_rgb_hex(value: &str) -> Option<[u8; 3]> {
    let trimmed = value.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    match hex.len() {
        3 => {
            let r = hex_nibble(hex.as_bytes()[0])?;
            let g = hex_nibble(hex.as_bytes()[1])?;
            let b = hex_nibble(hex.as_bytes()[2])?;
            Some([r * 17, g * 17, b * 17])
        }
        6 => {
            let r = hex_byte(&hex[0..2])?;
            let g = hex_byte(&hex[2..4])?;
            let b = hex_byte(&hex[4..6])?;
            Some([r, g, b])
        }
        _ => None,
    }
}

pub fn format_rgb_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// Converts sRGB `[0..=255; 3]` to HSV `(h_deg: 0..360, s: 0..=1, v: 0..=1)`.
pub fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = f32::from(rgb[0]) / 255.0;
    let g = f32::from(rgb[1]) / 255.0;
    let b = f32::from(rgb[2]) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta <= 1e-6 {
        0.0
    } else if (max - r).abs() <= 1e-6 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= 1e-6 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

/// Converts HSV `(h_deg: 0..360, s: 0..=1, v: 0..=1)` to sRGB `[0..=255; 3]`.
pub fn hsv_to_rgb(h_deg: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h_deg.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

// ---------- ThemePluginCompatibility equivalents ----------

/// Returns the plugin ID if `theme.icon_border_mode` has the form `"plugin:<id>:<style>"`.
pub fn plugin_dependency(theme: &ThemeProfile) -> Option<&str> {
    let mut parts = theme.icon_border_mode.split(':');
    let p0 = parts.next()?;
    let p1 = parts.next()?;
    let p2 = parts.next()?;
    if parts.next().is_none() && p0 == "plugin" && !p1.is_empty() && !p2.is_empty() {
        Some(p1)
    } else {
        None
    }
}

/// Switches `icon_border_mode`, recording the previous built-in border mode into `icon_fallback_mode`
/// when entering a plugin border mode (matching `ThemePluginCompatibility.SelectMode`).
pub fn select_icon_border_mode(theme: &mut ThemeProfile, mode: &str) {
    if mode.starts_with("plugin:")
        && matches!(theme.icon_border_mode.as_str(), "None" | "Line" | "Shadow")
    {
        theme.icon_fallback_mode = theme.icon_border_mode.clone();
    }
    theme.icon_border_mode = mode.to_string();
}

/// Resolves the effective visible border mode, falling back to `icon_fallback_mode` (`Line`/`Shadow`/`None`)
/// when a referenced plugin style is not currently loaded (matching `ThemePluginCompatibility.VisibleMode`).
pub fn visible_icon_border_mode(
    theme: &ThemeProfile,
    plugin_style_available: impl Fn(&str) -> bool,
) -> &str {
    if plugin_dependency(theme).is_some() && !plugin_style_available(&theme.icon_border_mode) {
        if matches!(theme.icon_fallback_mode.as_str(), "Line" | "Shadow") {
            &theme.icon_fallback_mode
        } else {
            "None"
        }
    } else {
        &theme.icon_border_mode
    }
}

/// Replaces only palette fields (`BaseTheme`, `Name`, `Surface`, `Text`, `Accent`) while preserving
/// material, background, icon appearance, plugin effect parameters, and unknown `extra` fields.
pub fn change_palette(source: &ThemeProfile, palette: &ThemeProfile) -> ThemeProfile {
    let mut result = source.clone();
    result.base_theme = palette.base_theme.clone();
    result.name = palette.name.clone();
    result.surface = palette.surface.clone();
    result.text = palette.text.clone();
    result.accent = palette.accent.clone();
    result
}

// ---------- Shadow Sun Editor Pure Geometry ----------

pub const SHADOW_CANVAS_MAX_DIST: f64 = 86.0;
pub const SHADOW_MAX_DEPTH: f64 = 10.0;

/// Computes the sun center offset `(dx, dy)` relative to canvas center (`+X` right, `+Y` down)
/// for a given WPF `DropShadowEffect` direction (`0..360°`) and depth (`0..10`), matching `PlaceSun`.
pub fn sun_offset_from_shadow(dir_deg: f64, depth: f64, max_dist: f64) -> (f64, f64) {
    let dir = if dir_deg.is_finite() { dir_deg } else { 270.0 };
    let d = if depth.is_finite() {
        depth.clamp(0.0, SHADOW_MAX_DEPTH)
    } else {
        3.0
    };
    let angle = std::f64::consts::PI * (dir + 180.0) / 180.0;
    let dist = (d / SHADOW_MAX_DEPTH) * max_dist.max(0.0);
    (dist * angle.cos(), -dist * angle.sin())
}

/// Clamps a sun drag offset `(dx, dy)` inside the circular orbit of radius `max_dist`.
pub fn clamp_sun_offset(dx: f64, dy: f64, max_dist: f64) -> (f64, f64) {
    let max_r = max_dist.max(0.0);
    let dist = (dx * dx + dy * dy).sqrt();
    if dist > max_r && dist > 1e-9 {
        (dx / dist * max_r, dy / dist * max_r)
    } else {
        (dx, dy)
    }
}

/// Converts a sun center offset `(dx, dy)` relative to canvas center (`+X` right, `+Y` down)
/// into `(direction_deg, depth)` in `([0, 360), [0, 10])`, matching `IconAppearanceEditor.ApplyShadow`.
pub fn shadow_from_sun_offset(dx: f64, dy: f64, max_dist: f64) -> (f64, f64) {
    let raw_dist = (dx * dx + dy * dy).sqrt();
    if raw_dist <= 1e-6 || max_dist <= 1e-6 {
        return (270.0, 0.0);
    }
    let dist = raw_dist.min(max_dist);
    let angle = (-dy).atan2(dx);
    let dir_deg = (angle * 180.0 / std::f64::consts::PI + 180.0).rem_euclid(360.0);
    let depth = (dist / max_dist) * SHADOW_MAX_DEPTH;
    (dir_deg, depth)
}

/// Computes the screen-space drop shadow offset `(offset_x, offset_y)` (`+X` right, `+Y` down)
/// cast by `direction_deg` and `depth` (opposite the sun position).
pub fn shadow_drop_offset(dir_deg: f64, depth: f64) -> (f32, f32) {
    let dir = if dir_deg.is_finite() { dir_deg } else { 270.0 };
    let d = if depth.is_finite() {
        depth.clamp(0.0, 12.0)
    } else {
        3.0
    };
    let rad = dir.to_radians();
    ((d * rad.cos()) as f32, (-d * rad.sin()) as f32)
}

fn try_parse_hex_color(value: &str) -> Option<[u8; 4]> {
    let hex = value.trim().strip_prefix('#')?;
    match hex.len() {
        3 => {
            let r = hex_nibble(hex.as_bytes()[0])?;
            let g = hex_nibble(hex.as_bytes()[1])?;
            let b = hex_nibble(hex.as_bytes()[2])?;
            Some([r * 17, g * 17, b * 17, 255])
        }
        4 => {
            let a = hex_nibble(hex.as_bytes()[0])?;
            let r = hex_nibble(hex.as_bytes()[1])?;
            let g = hex_nibble(hex.as_bytes()[2])?;
            let b = hex_nibble(hex.as_bytes()[3])?;
            Some([r * 17, g * 17, b * 17, a * 17])
        }
        6 => {
            let r = hex_byte(&hex[0..2])?;
            let g = hex_byte(&hex[2..4])?;
            let b = hex_byte(&hex[4..6])?;
            Some([r, g, b, 255])
        }
        8 => {
            let a = hex_byte(&hex[0..2])?;
            let r = hex_byte(&hex[2..4])?;
            let g = hex_byte(&hex[4..6])?;
            let b = hex_byte(&hex[6..8])?;
            Some([r, g, b, a])
        }
        _ => None,
    }
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn hex_byte(s: &str) -> Option<u8> {
    u8::from_str_radix(s, 16).ok()
}
