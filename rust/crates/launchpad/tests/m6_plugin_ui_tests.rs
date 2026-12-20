use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Result;
use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use launchpad::icon_loader::IconLoader;
use launchpad::launcher::AppLauncher;
use launchpad::ui::main_window::{HostUiEnv, MainWindowState};
use launchpad::ui::settings::{
    SETTINGS_HEIGHT_DIP, SETTINGS_WIDTH_DIP, SettingsPage, SettingsWindowState,
};
use lp_core::config::{AppCategory, AppEntry, AppItem, LauncherConfig};
use lp_core::i18n::set_language;
use lp_plugins::PluginHost;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

static UI_LOCK: Mutex<()> = Mutex::new(());

fn lock_ui() -> MutexGuard<'static, ()> {
    let guard = UI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_language("zh-CN");
    guard
}

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "launchpad_m6_kittest_{tag}_{}_{}",
            std::process::id(),
            serial
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const ICON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7H21M16 2L21 7 16 12"/></svg>"#;

fn write_package(dir: &Path, name: &str, manifest: &str, exe: bool) -> PathBuf {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    writer.start_file("plugin.json", options).unwrap();
    writer.write_all(manifest.as_bytes()).unwrap();
    writer.start_file("icon.svg", options).unwrap();
    writer.write_all(ICON_SVG.as_bytes()).unwrap();
    if exe {
        writer.start_file("dummy.exe", options).unwrap();
        writer.write_all(b"MZ-not-a-real-executable").unwrap();
    }
    let bytes = writer.finish().unwrap().into_inner();
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

fn appearance_manifest() -> &'static str {
    r#"{
  "id": "test.glow",
  "name": "Glow Appearance",
  "version": "1.0.0",
  "apiVersion": 2,
  "author": "Tests",
  "description": "Declarative glow style for tests",
  "runtime": "appearance",
  "icon": "icon.svg",
  "permissions": [],
  "commands": [],
  "settings": [],
  "iconStyles": [
    {
      "id": "my-glow",
      "name": "My Glow",
      "renderer": "declarative",
      "effect": {
        "version": 1,
        "layers": [
          {"kind": "Shadow", "color": "$accent", "blur": 7, "opacity": 0.5},
          {"kind": "Fill", "color": "$surface", "opacity": 0.9},
          {"kind": "Stroke", "color": "$accent", "width": 1.5}
        ],
        "hover": {"scale": 1.05, "y": -2, "duration": 120},
        "press": {"scale": 0.95, "duration": 80},
        "pulseOpacity": 0.8,
        "pulseDuration": 1200
      }
    }
  ]
}"#
}

fn native_manifest() -> &'static str {
    r#"{
  "id": "test.native",
  "name": "Native Fixture",
  "version": "1.0.0",
  "apiVersion": 2,
  "author": "Tests",
  "description": "Host panel fixture with commands and settings",
  "runtime": "native",
  "executable": "dummy.exe",
  "lifetime": "call",
  "icon": "icon.svg",
  "searchPrefix": "fx",
  "supportsHotkey": true,
  "permissions": [],
  "commands": [
    {"id": "hello", "title": "Say Hello", "context": false},
    {"id": "ctx", "title": "Context Command", "context": true}
  ],
  "settings": [{"key": "label", "title": "Greeting", "default": "Hi"}]
}"#
}

fn legacy_manifest() -> &'static str {
    r#"{
  "Id": "test.legacy",
  "Name": "Legacy V1",
  "Version": "0.5.0",
  "ApiVersion": 1,
  "Runtime": "Native",
  "Executable": "Old.exe"
}"#
}

fn setup_host_with_packages(temp: &Path) -> (Arc<PluginHost>, PathBuf, PathBuf, PathBuf) {
    let host = PluginHost::new(temp);
    let appearance = write_package(temp, "appearance.qdtplugin", appearance_manifest(), false);
    let native = write_package(temp, "native.qdtplugin", native_manifest(), true);
    let legacy = write_package(temp, "legacy.qdtplugin", legacy_manifest(), false);
    host.install(&appearance).unwrap();
    host.set_enabled("test.glow", true).unwrap();
    host.install(&native).unwrap();
    host.set_enabled("test.native", true).unwrap();
    host.install(&legacy).unwrap();
    host.invalidate_cache();
    (host, appearance, native, legacy)
}

fn sample_config(appearance_mode: Option<&str>) -> LauncherConfig {
    let mut cfg = LauncherConfig {
        animation_mode: "Off".to_string(),
        hide_after_launch: false,
        ..LauncherConfig::default()
    };
    let make_item = |name: &str, path: &str| {
        let mut item = AppItem::new(name);
        item.path = Some(path.to_string());
        item
    };
    let mut cat = AppCategory::new("常用");
    cat.entries.push(AppEntry::App(make_item(
        "记事本",
        r"C:\Windows\System32\notepad.exe",
    )));
    cat.entries.push(AppEntry::App(make_item(
        "计算器",
        r"C:\Windows\System32\calc.exe",
    )));
    cfg.categories.push(cat);
    lp_core::entries::normalize_order(&mut cfg);
    if let Some(mode) = appearance_mode {
        let mut profile = lp_core::theme::presets()[0].clone();
        profile.icon_border_mode = mode.to_string();
        profile.icon_background = "#FFFFFF".to_string();
        profile.icon_opacity = 0.7;
        profile
            .icon_effects
            .entry(mode.to_string())
            .or_default()
            .strength = 0.85;
        cfg.global_theme = Some(profile);
    }
    cfg
}

#[derive(Default)]
struct FakeLauncher;
impl AppLauncher for FakeLauncher {
    fn launch_item(&mut self, _item: &AppItem) -> Result<()> {
        Ok(())
    }
    fn open_location(&mut self, _path: &Path) -> Result<()> {
        Ok(())
    }
    fn open_in_terminal(&mut self, _path: &Path) -> Result<()> {
        Ok(())
    }
    fn show_properties(&mut self, _path: &Path, _hwnd_raw: isize) -> Result<()> {
        Ok(())
    }
    fn move_to_recycle_bin(&mut self, _path: &Path) -> Result<()> {
        Ok(())
    }
    fn pick_app_files(&mut self, _hwnd_raw: isize) -> Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }
    fn pick_icon_file(&mut self, _hwnd_raw: isize) -> Result<Option<PathBuf>> {
        Ok(None)
    }
    fn import_app(
        &mut self,
        _src: &Path,
        _data_dir: &Path,
        _resolve_shortcuts: bool,
    ) -> Result<AppItem> {
        Ok(AppItem::new("imported"))
    }
    fn import_icon(&mut self, _src: &Path, _data_dir: &Path) -> Result<String> {
        Ok(String::new())
    }
    fn path_exists_local(&self, _path: &Path) -> bool {
        false
    }
}

struct MainBundle {
    state: MainWindowState,
    host: Arc<PluginHost>,
    launcher: FakeLauncher,
    env: HostUiEnv,
    loader: IconLoader,
    _temp: TempDir,
}

#[test]
fn kittest_plugin_dock_panel_appearance_and_context_commands() {
    let _guard = lock_ui();
    let temp = TempDir::new("dock_panel");
    let (host, _appearance_pkg, _native_pkg, _legacy_pkg) = setup_host_with_packages(&temp.0);
    let cfg = sample_config(Some("plugin:test.glow:my-glow"));
    let ctx = egui::Context::default();
    let env = HostUiEnv {
        hwnd_raw: 0,
        data_dir: temp.0.clone(),
        system_dark: false,
        system_animations: false,
        double_click_ms: 500,
        drag_threshold: (4.0, 4.0),
        is_self_test: false,
        card_opacity: 1.0,
        card_scale: 1.0,
        plugins: Some(Arc::clone(&host)),
    };
    let mut bundle = MainBundle {
        state: MainWindowState::new(cfg, false),
        host,
        launcher: FakeLauncher,
        env,
        loader: IconLoader::with_cache_dir(ctx.clone(), temp.0.join("cache")),
        _temp: temp,
    };
    // Attach and verify plugin-derived styles/commands before rendering.
    bundle.state.ensure_plugins(&bundle.env);
    {
        let plugins = bundle.state.plugins.as_mut().unwrap();
        plugins.sync_now();
        assert_eq!(plugins.styles.len(), 1);
        assert_eq!(plugins.styles[0].mode, "plugin:test.glow:my-glow");
        assert_eq!(plugins.styles[0].plugin_name, "Glow Appearance");
        let ctx_cmds = plugins.menu_commands(true);
        assert_eq!(ctx_cmds.len(), 1);
        assert_eq!(ctx_cmds[0].2, "ctx");
        let all_cmds = plugins.menu_commands(false);
        assert_eq!(all_cmds.len(), 1);
        assert_eq!(all_cmds[0].2, "hello");
    }
    assert_eq!(
        bundle
            .state
            .plugin_menu_commands(true)
            .first()
            .map(|c| c.2.as_str()),
        Some("ctx")
    );
    let rows = launchpad::ui::menu::build_blank_menu(&bundle.state.plugin_menu_commands(false));
    let has_quick_child = rows.iter().any(|row| {
        matches!(
            row,
            launchpad::ui::menu::MenuRow::Item { label, children, .. }
                if label == "插件快捷操作" && children.len() == 1
        )
    });
    assert!(
        has_quick_child,
        "blank menu should list non-context plugin commands"
    );

    let mut harness = Harness::builder()
        .with_size(Vec2::new(900.0, 640.0))
        .with_context_setup(|egui_ctx| {
            lp_platform::fonts::install_system_fonts(egui_ctx);
        })
        .build_ui_state(
            |ui, b: &mut MainBundle| {
                let _ = b.state.ui(ui, &mut b.launcher, &b.env, &mut b.loader);
            },
            bundle,
        );
    // Hover state / pointer over first tile exercises declarative effect drawing + animation cache.
    harness.run();
    let hover_pos = harness
        .state_mut()
        .state
        .grid_tile_center(0)
        .unwrap_or(egui::Pos2::new(60.0, 90.0));
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(hover_pos));
    harness.run();

    // Plugin dock exposes manager entry and enabled native plugin button.
    assert!(harness.query_by_label("管理插件").is_some());
    assert!(harness.query_by_label("Native Fixture").is_some());
    // Legacy plugin is installed but cannot be enabled, so it is not in the dock.
    assert!(harness.query_by_label("Legacy V1").is_none());
    assert!(!harness.state().host.list().is_empty());

    // Clicking the dock button opens the host-rendered panel.
    harness.get_by_label("Native Fixture").click();
    harness.run();
    let panel = harness
        .state()
        .state
        .plugins
        .as_ref()
        .unwrap()
        .panel
        .clone();
    assert!(panel.is_some(), "plugin panel should open");
    assert_eq!(panel.unwrap().plugin_id, "test.native");
    assert!(
        harness
            .query_by_label("Host panel fixture with commands and settings")
            .is_some()
    );
    assert!(harness.query_by_label("Say Hello").is_some());
    assert!(harness.query_all_by_label("Greeting").count() >= 1);
    // Close via the panel's close button.
    harness.get_by_label("关闭").click();
    harness.run();
    assert!(
        harness
            .state()
            .state
            .plugins
            .as_ref()
            .unwrap()
            .panel
            .is_none()
    );

    // Icon appearance dialog lists enabled plugin style and edits effect parameters.
    let profile = lp_core::theme::resolve(&harness.state().state.config, None, false);
    harness.state_mut().state.icon_appearance_dialog = Some(
        launchpad::ui::icon_appearance::IconAppearanceDialogState::new_for_theme(
            profile,
            &harness.state().state.config.icon_size,
        ),
    );
    harness.run();
    let style_label = "My Glow · 声明式 (Glow Appearance)";
    assert!(
        harness.query_by_label(style_label).is_some(),
        "plugin style should be listed"
    );
    // Clicking the plugin style selects its saved mode.
    harness.get_by_label(style_label).click();
    harness.run();
    let draft = &harness
        .state()
        .state
        .icon_appearance_dialog
        .as_ref()
        .unwrap()
        .draft;
    assert_eq!(draft.icon_border_mode, "plugin:test.glow:my-glow");
    // Plugin style parameters live below the border list inside the scroll area.
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(egui::Pos2::new(450.0, 320.0)));
    for _ in 0..8 {
        harness.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, -120.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::default(),
        });
        harness.run();
    }
    assert!(harness.query_by_label_contains("效果强度").is_some());
    assert!(harness.query_by_label("恢复效果默认值").is_some());
    // Cancel dialog.
    harness.get_by_label("取消").click();
    harness.run();
    assert!(harness.state().state.icon_appearance_dialog.is_none());

    // Disabled/missing plugin style falls back to icon_fallback_mode while keeping selection.
    harness
        .state_mut()
        .state
        .config
        .global_theme
        .as_mut()
        .unwrap()
        .icon_fallback_mode = "Line".to_string();
    harness
        .state_mut()
        .host
        .set_enabled("test.glow", false)
        .unwrap();
    harness.run();
    let after = lp_core::theme::resolve(&harness.state().state.config, None, false);
    let plugins = harness.state().state.plugins.as_ref().unwrap();
    let visible = lp_core::theme::visible_icon_border_mode(&after, |m| {
        plugins.styles.iter().any(|s| s.mode == m)
    });
    assert_eq!(visible, "Line");
    assert_eq!(after.icon_border_mode, "plugin:test.glow:my-glow");
}

#[test]
fn kittest_settings_plugin_page_v1_card_and_import_confirm() {
    let _guard = lock_ui();
    let temp = TempDir::new("settings_plugins");
    let (host, appearance_pkg, _native, _legacy) = setup_host_with_packages(&temp.0);

    struct SettingsBundle {
        state: SettingsWindowState,
        config: LauncherConfig,
        path: PathBuf,
    }
    let mut state = SettingsWindowState::default();
    state.active_page = SettingsPage::Plugins;
    state.plugin_host = Some(Arc::clone(&host));
    let mut harness = Harness::builder()
        .with_size(Vec2::new(SETTINGS_WIDTH_DIP, SETTINGS_HEIGHT_DIP))
        .with_context_setup(|ctx| {
            lp_platform::fonts::install_system_fonts(ctx);
        })
        .build_ui_state(
            |ui, b: &mut SettingsBundle| {
                let _ = b.state.ui(ui, &mut b.config, &b.path, false, false);
            },
            SettingsBundle {
                state,
                config: LauncherConfig::default(),
                path: temp.0.join("config.json"),
            },
        );
    harness.run();
    assert!(harness.query_by_label("开启插件").is_none());
    // Plugin cards: appearance enabled, native disabled, legacy v1 needs migration.
    assert!(harness.query_by_label("需要迁移（API v1）").is_some());
    assert!(harness.query_by_label("查看迁移说明").is_some());
    assert!(harness.query_by_label("Glow Appearance · 1.0.0").is_some());
    assert!(harness.query_by_label("Native Fixture · 1.0.0").is_some());
    assert!(harness.query_all_by_label("启用").count() >= 1);

    // Import confirmation dialog: inspect appearance package and render trust/permission info.
    harness
        .state_mut()
        .state
        .request_plugin_import(appearance_pkg);
    harness.run();
    assert!(harness.state().state.plugin_confirm.is_some());
    assert!(harness.query_by_label("更新插件").is_some());
    assert!(
        harness
            .query_by_label("此外观插件仅声明图标样式，不运行后台程序。")
            .is_some()
    );
    harness.get_by_label("取消").click();
    harness.run();
    assert!(harness.state().state.plugin_confirm.is_none());
}
