use std::fs;
use std::path::Path;

use lp_core::config::{AppCategory, LauncherConfig, ThemeProfile, clamp_hover_seconds};
use lp_core::entries::delete_category;
use lp_core::i18n::t;

pub const MOD_ALT: i32 = 1;
pub const MOD_CONTROL: i32 = 2;
pub const MOD_SHIFT: i32 = 4;
pub const MOD_WIN: i32 = 8;

pub const HOVER_MIN: f64 = 0.3;
pub const HOVER_MAX: f64 = 5.0;
pub const HOVER_STOPS: [f64; 3] = [0.5, 1.0, 2.0];
pub const HOVER_SNAP_TOLERANCE: f64 = 0.045;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoverSliderField {
    Folder,
    Category,
}

/// Magnetic drag accumulator matching `SettingsWindow.HoverMagnets.cs`.
#[derive(Debug, Default, Clone, Copy)]
pub struct HoverDragState {
    pub active: Option<HoverSliderField>,
    pub raw_value: f64,
}

impl HoverDragState {
    pub fn begin(&mut self, field: HoverSliderField, current_value: f64) {
        self.active = Some(field);
        self.raw_value = current_value.clamp(HOVER_MIN, HOVER_MAX);
    }

    pub fn drag_delta(
        &mut self,
        field: HoverSliderField,
        dx: f32,
        track_width: f32,
    ) -> Option<f64> {
        if self.active != Some(field) || track_width <= 0.0 {
            return None;
        }
        let span = HOVER_MAX - HOVER_MIN;
        self.raw_value = (self.raw_value + f64::from(dx) / f64::from(track_width) * span)
            .clamp(HOVER_MIN, HOVER_MAX);
        Some(snap_hover_value(self.raw_value))
    }

    pub fn end(&mut self) {
        self.active = None;
    }
}

/// Snaps a hover delay value within `0.045` of magnetic stops `[0.5, 1.0, 2.0]`, clamped to `[0.3, 5.0]`.
pub fn snap_hover_value(value: f64) -> f64 {
    let clamped = clamp_hover_seconds(value);
    for stop in HOVER_STOPS {
        if (clamped - stop).abs() <= HOVER_SNAP_TOLERANCE {
            return stop;
        }
    }
    clamped
}

pub fn describe_animation(mode: &str) -> &'static str {
    match mode {
        "Off" => t("即时切换，无过渡动画。"),
        "Fast" => t("基准时长的70%，线性过渡。"),
        "Smooth" | "Optimized" => t("基准时长的150%，柔和缓动。"),
        _ => t("基准时长，柔和缓动。"),
    }
}

// ---------- Pure configuration mutation helpers (Settings controls) ----------

pub fn set_language_option(config: &mut LauncherConfig, lang: &str) -> bool {
    let normalized = if lang == "en-US" { "en-US" } else { "zh-CN" };
    if config.language == normalized {
        return false;
    }
    config.language = normalized.to_string();
    true
}

/// Computes normalized `(auto_start, auto_start_as_administrator)` matching `SettingsWindow.AutoStart_Changed`:
/// enabling administrator auto-enables startup; disabling startup auto-disables administrator.
pub fn resolve_autostart_pair(
    toggled_admin: bool,
    mut auto_start: bool,
    mut administrator: bool,
) -> (bool, bool) {
    if toggled_admin && administrator {
        auto_start = true;
    }
    if !auto_start {
        administrator = false;
    }
    (auto_start, administrator)
}

pub fn set_minimize_to_tray(config: &mut LauncherConfig, value: bool) -> bool {
    if config.minimize_to_tray == value {
        return false;
    }
    config.minimize_to_tray = value;
    true
}

pub fn set_single_click_launch(config: &mut LauncherConfig, single_click: bool) -> bool {
    let mode = if single_click { "Single" } else { "Double" };
    if config.launch_mode == mode {
        return false;
    }
    config.launch_mode = mode.to_string();
    true
}

pub fn set_window_position(config: &mut LauncherConfig, pos: &str) -> bool {
    let normalized = match pos {
        "Cursor" => "Cursor",
        "Last" => "Last",
        _ => "Center",
    };
    if config.position == normalized {
        return false;
    }
    config.position = normalized.to_string();
    true
}

pub fn set_hide_after_launch(config: &mut LauncherConfig, value: bool) -> bool {
    if config.hide_after_launch == value {
        return false;
    }
    config.hide_after_launch = value;
    true
}

pub fn set_hide_on_focus_lost(config: &mut LauncherConfig, value: bool) -> bool {
    if config.hide_on_focus_lost == value {
        return false;
    }
    config.hide_on_focus_lost = value;
    true
}

pub fn set_hover_delay(
    config: &mut LauncherConfig,
    field: HoverSliderField,
    raw_seconds: f64,
) -> f64 {
    let snapped = snap_hover_value(raw_seconds);
    match field {
        HoverSliderField::Folder => config.folder_hover_seconds = snapped,
        HoverSliderField::Category => config.category_hover_seconds = snapped,
    }
    snapped
}

pub fn set_allow_category_hotkey_close(config: &mut LauncherConfig, value: bool) -> bool {
    if config.allow_category_hotkey_to_close == value {
        return false;
    }
    config.allow_category_hotkey_to_close = value;
    true
}

pub fn clear_category_hotkey(config: &mut LauncherConfig, category_id: &str) -> bool {
    let Some(cat) = config.categories.iter_mut().find(|c| c.id == category_id) else {
        return false;
    };
    if cat.hotkey_modifiers == 0 && cat.hotkey_key == 0 {
        return false;
    }
    cat.hotkey_modifiers = 0;
    cat.hotkey_key = 0;
    true
}

pub fn set_show_theme_button(config: &mut LauncherConfig, value: bool) -> bool {
    if config.show_theme_button == value {
        return false;
    }
    config.show_theme_button = value;
    true
}

pub fn change_palette(source: &ThemeProfile, palette: &ThemeProfile) -> ThemeProfile {
    let mut out = source.clone();
    out.base_theme = palette.base_theme.clone();
    out.name = palette.name.clone();
    out.surface = palette.surface.clone();
    out.text = palette.text.clone();
    out.accent = palette.accent.clone();
    out
}

/// Applies `Light` / `Dark` / `System` theme mode matching C# `SettingsWindow.Theme_Changed`
/// (`ThemePluginCompatibility.ChangePalette` preserves custom material/background/icon properties).
pub fn apply_theme_mode(config: &mut LauncherConfig, theme: &str, system_dark: bool) -> bool {
    let normalized = match theme {
        "Dark" => "Dark",
        "System" => "System",
        _ => "Light",
    };
    config.theme = normalized.to_string();
    let existing = config.global_theme.take();
    let palette = lp_core::theme::global(config, system_dark);
    if let Some(prev) = existing {
        config.global_theme = Some(change_palette(&prev, &palette));
    }
    true
}

pub fn set_icon_size(config: &mut LauncherConfig, size: &str) -> bool {
    let normalized = match size {
        "Small" => "Small",
        "Large" => "Large",
        _ => "Medium",
    };
    if config.icon_size == normalized {
        return false;
    }
    config.icon_size = normalized.to_string();
    true
}

pub fn set_animation_mode(config: &mut LauncherConfig, mode: &str) -> bool {
    let normalized = match mode {
        "Off" => "Off",
        "Fast" => "Fast",
        "Smooth" | "Optimized" => "Smooth",
        _ => "Balanced",
    };
    if config.animation_mode == normalized {
        return false;
    }
    config.animation_mode = normalized.to_string();
    true
}

// ---------- Hotkey key mapping & conflict checks ----------

pub fn egui_modifiers_to_win32(mods: egui::Modifiers, win_down: bool) -> i32 {
    let mut out = 0;
    if mods.ctrl {
        out |= MOD_CONTROL;
    }
    if mods.alt {
        out |= MOD_ALT;
    }
    if mods.shift {
        out |= MOD_SHIFT;
    }
    if win_down || mods.mac_cmd {
        out |= MOD_WIN;
    }
    out
}

pub fn is_modifier_key(key: egui::Key) -> bool {
    matches!(
        key,
        egui::Key::ShiftLeft
            | egui::Key::ShiftRight
            | egui::Key::ControlLeft
            | egui::Key::ControlRight
            | egui::Key::AltLeft
            | egui::Key::AltRight
            | egui::Key::SuperLeft
            | egui::Key::SuperRight
    )
}

pub fn egui_key_to_vk(key: egui::Key) -> Option<i32> {
    use egui::Key;
    let vk = match key {
        Key::Backspace => 0x08,
        Key::Tab => 0x09,
        Key::Enter => 0x0D,
        Key::Escape => 0x1B,
        Key::Space => 0x20,
        Key::PageUp => 0x21,
        Key::PageDown => 0x22,
        Key::End => 0x23,
        Key::Home => 0x24,
        Key::ArrowLeft => 0x25,
        Key::ArrowUp => 0x26,
        Key::ArrowRight => 0x27,
        Key::ArrowDown => 0x28,
        Key::Insert => 0x2D,
        Key::Delete => 0x2E,
        Key::Num0 => 0x30,
        Key::Num1 => 0x31,
        Key::Num2 => 0x32,
        Key::Num3 => 0x33,
        Key::Num4 => 0x34,
        Key::Num5 => 0x35,
        Key::Num6 => 0x36,
        Key::Num7 => 0x37,
        Key::Num8 => 0x38,
        Key::Num9 => 0x39,
        Key::A => 0x41,
        Key::B => 0x42,
        Key::C => 0x43,
        Key::D => 0x44,
        Key::E => 0x45,
        Key::F => 0x46,
        Key::G => 0x47,
        Key::H => 0x48,
        Key::I => 0x49,
        Key::J => 0x4A,
        Key::K => 0x4B,
        Key::L => 0x4C,
        Key::M => 0x4D,
        Key::N => 0x4E,
        Key::O => 0x4F,
        Key::P => 0x50,
        Key::Q => 0x51,
        Key::R => 0x52,
        Key::S => 0x53,
        Key::T => 0x54,
        Key::U => 0x55,
        Key::V => 0x56,
        Key::W => 0x57,
        Key::X => 0x58,
        Key::Y => 0x59,
        Key::Z => 0x5A,
        Key::F1 => 0x70,
        Key::F2 => 0x71,
        Key::F3 => 0x72,
        Key::F4 => 0x73,
        Key::F5 => 0x74,
        Key::F6 => 0x75,
        Key::F7 => 0x76,
        Key::F8 => 0x77,
        Key::F9 => 0x78,
        Key::F10 => 0x79,
        Key::F11 => 0x7A,
        Key::F12 => 0x7B,
        Key::F13 => 0x7C,
        Key::F14 => 0x7D,
        Key::F15 => 0x7E,
        Key::F16 => 0x7F,
        Key::F17 => 0x80,
        Key::F18 => 0x81,
        Key::F19 => 0x82,
        Key::F20 => 0x83,
        Key::F21 => 0x84,
        Key::F22 => 0x85,
        Key::F23 => 0x86,
        Key::F24 => 0x87,
        Key::Semicolon | Key::Colon => 0xBA,
        Key::Equals | Key::Plus => 0xBB,
        Key::Comma => 0xBC,
        Key::Minus => 0xBD,
        Key::Period => 0xBE,
        Key::Slash | Key::Questionmark => 0xBF,
        Key::Backtick => 0xC0,
        Key::OpenBracket | Key::OpenCurlyBracket => 0xDB,
        Key::Backslash | Key::Pipe => 0xDC,
        Key::CloseBracket | Key::CloseCurlyBracket => 0xDD,
        Key::Quote => 0xDE,
        _ => return None,
    };
    Some(vk)
}

fn format_category_conflict(category_name: &str) -> String {
    t("该组合键已被分类“{0}”占用，请换一个。").replace("{0}", category_name)
}

/// Checks if a global hotkey conflicts with any existing category hotkey or attempts to clear.
pub fn validate_global_hotkey(config: &LauncherConfig, mods: i32, key: i32) -> Result<(), String> {
    if mods == 0 && key == 0 {
        return Err(t("全局呼出快捷键不可清除，请设置一个组合键。").to_string());
    }
    if let Some(conflict) = config
        .categories
        .iter()
        .find(|c| c.hotkey_modifiers == mods && c.hotkey_key == key)
    {
        return Err(format_category_conflict(&conflict.name));
    }
    Ok(())
}

/// Checks if a category hotkey conflicts with the main launcher hotkey or another category.
/// `(0, 0)` is always permitted (clears the category hotkey).
pub fn validate_category_hotkey(
    config: &LauncherConfig,
    category_id: &str,
    mods: i32,
    key: i32,
) -> Result<(), String> {
    if mods == 0 && key == 0 {
        return Ok(());
    }
    if mods == config.hotkey_modifiers && key == config.hotkey_key {
        return Err(t("该组合键已被主呼出快捷键占用，请换一个。").to_string());
    }
    if let Some(conflict) = config
        .categories
        .iter()
        .find(|c| c.id != category_id && c.hotkey_modifiers == mods && c.hotkey_key == key)
    {
        return Err(format_category_conflict(&conflict.name));
    }
    Ok(())
}

pub fn move_category(categories: &mut Vec<AppCategory>, from_idx: usize, to_idx: usize) -> bool {
    if from_idx >= categories.len() || to_idx >= categories.len() || from_idx == to_idx {
        return false;
    }
    let item = categories.remove(from_idx);
    categories.insert(to_idx, item);
    true
}

pub fn rename_category(
    config: &mut LauncherConfig,
    category_id: &str,
    raw_name: &str,
) -> Result<(), String> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return Err(t("分类名称不能为空。").to_string());
    }
    if config
        .categories
        .iter()
        .any(|c| c.id != category_id && c.name == trimmed)
    {
        return Err(t("已存在同名分类，请换一个名称。").to_string());
    }
    let Some(cat) = config.categories.iter_mut().find(|c| c.id == category_id) else {
        return Err("Category not found".to_string());
    };
    cat.name = trimmed.to_string();
    Ok(())
}

pub fn delete_category_preserve_files(config: &mut LauncherConfig, category_id: &str) -> bool {
    delete_category(config, category_id)
}

pub fn clear_all_entries_preserve_files(config: &mut LauncherConfig) {
    for cat in &mut config.categories {
        cat.entries.clear();
    }
    config.global_order.clear();
}

pub fn build_factory_reset_config() -> LauncherConfig {
    LauncherConfig {
        onboarding_pending: false,
        ..LauncherConfig::default()
    }
}

/// Removes plugin and LaunchPad cached/shortcut data while preserving `Backups` and original disk files.
pub fn cleanup_factory_reset_dirs(data_dir: &Path, local_dir: &Path) {
    for sub in ["Plugins", "Icons", "Shortcuts"] {
        let p = data_dir.join(sub);
        if p.exists() {
            let _ = fs::remove_dir_all(p);
        }
    }
    for sub in ["Plugins", "IconCache"] {
        let p = local_dir.join(sub);
        if p.exists() {
            let _ = fs::remove_dir_all(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lp_core::config::{AppCategory, AppEntry, AppItem};

    #[test]
    fn hover_magnet_snaps_near_stops_and_escapes_smoothly() {
        assert_eq!(snap_hover_value(0.2), 0.3);
        assert_eq!(snap_hover_value(0.47), 0.5);
        assert_eq!(snap_hover_value(0.54), 0.5);
        assert_eq!(snap_hover_value(0.56), 0.56);
        assert_eq!(snap_hover_value(0.96), 1.0);
        assert_eq!(snap_hover_value(2.04), 2.0);
        assert_eq!(snap_hover_value(6.2), 5.0);

        let mut drag = HoverDragState::default();
        drag.begin(HoverSliderField::Folder, 1.0);
        let first = drag
            .drag_delta(HoverSliderField::Folder, 1.0, 200.0)
            .unwrap();
        assert_eq!(first, 1.0);
        let escaped = drag
            .drag_delta(HoverSliderField::Folder, 4.0, 200.0)
            .unwrap();
        assert!(escaped > 1.045);
        drag.end();
        assert!(
            drag.drag_delta(HoverSliderField::Folder, 5.0, 200.0)
                .is_none()
        );
    }

    #[test]
    fn hotkey_conflict_clearing_and_modifier_detection_rules() {
        assert!(is_modifier_key(egui::Key::ControlLeft));
        assert!(is_modifier_key(egui::Key::ShiftRight));
        assert!(is_modifier_key(egui::Key::AltLeft));
        assert!(is_modifier_key(egui::Key::SuperRight));
        assert!(!is_modifier_key(egui::Key::Space));
        assert_eq!(egui_key_to_vk(egui::Key::Space), Some(0x20));
        assert_eq!(egui_key_to_vk(egui::Key::Q), Some(0x51));

        let mut cfg = LauncherConfig {
            hotkey_modifiers: MOD_CONTROL,
            hotkey_key: 0x20,
            ..LauncherConfig::default()
        };
        let mut c1 = AppCategory::new("Work");
        c1.hotkey_modifiers = MOD_CONTROL | MOD_ALT;
        c1.hotkey_key = 0x57; // W
        let c1_id = c1.id.clone();
        let c2 = AppCategory::new("Dev");
        let c2_id = c2.id.clone();
        cfg.categories.push(c1);
        cfg.categories.push(c2);

        assert!(validate_global_hotkey(&cfg, 0, 0).is_err());
        assert!(validate_global_hotkey(&cfg, MOD_CONTROL | MOD_ALT, 0x57).is_err());
        assert!(validate_global_hotkey(&cfg, MOD_CONTROL | MOD_ALT, 0x51).is_ok());

        assert!(validate_category_hotkey(&cfg, &c2_id, 0, 0).is_ok());
        assert!(validate_category_hotkey(&cfg, &c2_id, MOD_CONTROL, 0x20).is_err());
        assert!(validate_category_hotkey(&cfg, &c2_id, MOD_CONTROL | MOD_ALT, 0x57).is_err());
        assert!(validate_category_hotkey(&cfg, &c1_id, MOD_CONTROL | MOD_ALT, 0x57).is_ok());

        assert!(clear_category_hotkey(&mut cfg, &c1_id));
        assert_eq!(cfg.categories[0].hotkey_modifiers, 0);
        assert_eq!(cfg.categories[0].hotkey_key, 0);
        assert!(!clear_category_hotkey(&mut cfg, &c1_id));
    }

    #[test]
    fn settings_control_pure_mutations_and_palette_preservation() {
        let mut cfg = LauncherConfig::default();

        assert!(set_language_option(&mut cfg, "en-US"));
        assert_eq!(cfg.language, "en-US");
        assert!(!set_language_option(&mut cfg, "en-US"));

        // Enabling admin auto-enables startup; disabling startup auto-disables admin.
        assert_eq!(resolve_autostart_pair(true, false, true), (true, true));
        assert_eq!(resolve_autostart_pair(false, false, true), (false, false));
        assert_eq!(resolve_autostart_pair(false, true, false), (true, false));

        let next_tray = !cfg.minimize_to_tray;
        assert!(set_minimize_to_tray(&mut cfg, next_tray));
        assert_eq!(cfg.minimize_to_tray, next_tray);

        assert!(set_single_click_launch(&mut cfg, false));
        assert_eq!(cfg.launch_mode, "Double");
        assert!(set_single_click_launch(&mut cfg, true));
        assert_eq!(cfg.launch_mode, "Single");

        assert!(set_window_position(&mut cfg, "Cursor"));
        assert_eq!(cfg.position, "Cursor");
        assert!(set_window_position(&mut cfg, "Last"));
        assert_eq!(cfg.position, "Last");

        let next_hide_launch = !cfg.hide_after_launch;
        assert!(set_hide_after_launch(&mut cfg, next_hide_launch));
        assert_eq!(cfg.hide_after_launch, next_hide_launch);
        let next_hide_focus = !cfg.hide_on_focus_lost;
        assert!(set_hide_on_focus_lost(&mut cfg, next_hide_focus));
        assert_eq!(cfg.hide_on_focus_lost, next_hide_focus);

        assert_eq!(
            set_hover_delay(&mut cfg, HoverSliderField::Folder, 0.98),
            1.0
        );
        assert_eq!(cfg.folder_hover_seconds, 1.0);
        assert_eq!(
            set_hover_delay(&mut cfg, HoverSliderField::Category, 2.03),
            2.0
        );
        assert_eq!(cfg.category_hover_seconds, 2.0);

        let next_allow_close = !cfg.allow_category_hotkey_to_close;
        assert!(set_allow_category_hotkey_close(&mut cfg, next_allow_close));
        assert_eq!(cfg.allow_category_hotkey_to_close, next_allow_close);
        let next_show_theme = !cfg.show_theme_button;
        assert!(set_show_theme_button(&mut cfg, next_show_theme));
        assert_eq!(cfg.show_theme_button, next_show_theme);

        assert!(set_icon_size(&mut cfg, "Large"));
        assert_eq!(cfg.icon_size, "Large");
        assert!(set_animation_mode(&mut cfg, "Optimized"));
        assert_eq!(cfg.animation_mode, "Smooth");

        // Custom GlobalTheme preserves material/background when switching Light -> Dark
        cfg.global_theme = Some(ThemeProfile {
            material: "Frosted".to_string(),
            background_path: Some("wall.png".to_string()),
            glass_color_depth: 0.42,
            ..ThemeProfile::default()
        });
        apply_theme_mode(&mut cfg, "Dark", false);
        assert_eq!(cfg.theme, "Dark");
        let gt = cfg.global_theme.as_ref().expect("preserved global_theme");
        assert_eq!(gt.base_theme, "Dark");
        assert_eq!(gt.material, "Frosted");
        assert_eq!(gt.background_path.as_deref(), Some("wall.png"));
        assert!((gt.glass_color_depth - 0.42).abs() < 1e-6);
    }

    #[test]
    fn category_mutations_and_factory_reset_preserve_backups_and_disk_files() {
        let root = std::env::temp_dir().join(format!("lp_m4_reset_{}", std::process::id()));
        let data = root.join("data");
        let local = root.join("local");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(data.join("Backups")).unwrap();
        fs::create_dir_all(data.join("Plugins")).unwrap();
        fs::create_dir_all(data.join("Icons")).unwrap();
        fs::create_dir_all(local.join("IconCache")).unwrap();
        let keep_backup = data.join("Backups").join("keep.qdtbackup");
        fs::write(&keep_backup, b"backup").unwrap();
        let external_file = root.join("real_app.txt");
        fs::write(&external_file, b"keep disk file").unwrap();

        let mut cfg = LauncherConfig::default();
        let mut c1 = AppCategory::new("常用");
        let c1_id = c1.id.clone();
        let mut item = AppItem::new("App1");
        item.id = "a1".into();
        item.path = Some(external_file.display().to_string());
        c1.entries.push(AppEntry::App(item));
        let c2 = AppCategory::new("开发");
        let c2_id = c2.id.clone();
        cfg.categories.push(c1);
        cfg.categories.push(c2);
        cfg.global_order = vec!["a1".into()];

        assert!(rename_category(&mut cfg, &c2_id, "   ").is_err());
        assert!(rename_category(&mut cfg, &c2_id, "常用").is_err());
        assert!(rename_category(&mut cfg, &c2_id, " 开发工具 ").is_ok());
        assert_eq!(cfg.categories[1].name, "开发工具");

        assert!(move_category(&mut cfg.categories, 1, 0));
        assert_eq!(cfg.categories[0].id, c2_id);

        assert!(delete_category_preserve_files(&mut cfg, &c1_id));
        assert_eq!(cfg.categories.len(), 1);
        assert!(cfg.global_order.is_empty());
        assert!(external_file.exists());

        cleanup_factory_reset_dirs(&data, &local);
        assert!(keep_backup.exists());
        assert!(!data.join("Plugins").exists());
        assert!(!local.join("IconCache").exists());
        assert!(!build_factory_reset_config().onboarding_pending);

        let _ = fs::remove_dir_all(&root);
    }
}
