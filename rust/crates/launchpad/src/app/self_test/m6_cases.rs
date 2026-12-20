use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::Sender;
use winit::event_loop::EventLoopProxy;

use super::{PopupCaptureKind, SelfTestCmd, SelfTestPreset, selftest_packages_dir};
use crate::app::{LaunchPadApp, UserEvent};
use crate::ui::settings::SettingsPage;

const LEGACY_MANIFEST: &str = r#"{
  "Id": "legacy.calculator",
  "Name": "旧版计算器（v1）",
  "Version": "0.9.0",
  "ApiVersion": 1,
  "Author": "LaunchPad examples",
  "Description": "C# 版旧插件示例，需要迁移到 API v2。",
  "Runtime": "Native",
  "Executable": "LegacyCalculator.exe",
  "SearchPrefix": "old",
  "Commands": [{"Id": "copy", "Title": "复制结果", "Context": false}],
  "Settings": [{"Key": "digits", "Title": "小数位数", "Default": "4"}]
}"#;

fn write_legacy_package(path: &Path) -> std::io::Result<()> {
    let file = File::create(path)?;
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    writer
        .start_file("plugin.json", options)
        .map_err(std::io::Error::other)?;
    writer.write_all(LEGACY_MANIFEST.as_bytes())?;
    writer.finish().map_err(std::io::Error::other)?;
    Ok(())
}

fn write_confirm_sample_package(path: &Path) -> std::io::Result<()> {
    let manifest = r#"{
  "id": "selftest.confirm",
  "name": "示例外观插件",
  "version": "1.2.0",
  "apiVersion": 2,
  "author": "LaunchPad",
  "description": "演示导入确认流程，提供“示例光晕”新拟态图标样式。",
  "runtime": "appearance",
  "icon": "icon.svg",
  "permissions": [],
  "iconStyles": [{"id": "sample-glow", "name": "示例光晕", "renderer": "neumorphic"}]
}"#;
    let icon = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3H21V21H3Z"/></svg>"#;
    let file = File::create(path)?;
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    writer
        .start_file("plugin.json", options)
        .map_err(std::io::Error::other)?;
    writer.write_all(manifest.as_bytes())?;
    writer
        .start_file("icon.svg", options)
        .map_err(std::io::Error::other)?;
    writer.write_all(icon.as_bytes())?;
    writer.finish().map_err(std::io::Error::other)?;
    Ok(())
}

impl LaunchPadApp {
    pub(super) fn prepare_m6_plugins(&mut self) {
        let host = Arc::clone(&self.plugin_host);
        if let Some(dir) = selftest_packages_dir() {
            for file in [
                "sample.calculator.qdtplugin",
                "sample.path-tools.qdtplugin",
                "launchpad.creative-icon-effects.qdtplugin",
                "launchpad.neumorphic-icons.qdtplugin",
            ] {
                let package = dir.join(file);
                if package.is_file() {
                    let _ = host.install(&package);
                }
            }
        }
        let plugins = host.list();
        for plugin in &plugins {
            if plugin.v2().is_some() {
                let _ = host.set_enabled(plugin.id(), true);
            }
        }
        let _ = host.set_setting("sample.calculator", "digits", "2");
        let legacy_path = self.env.data_dir.join("selftest_legacy_v1.qdtplugin");
        if write_legacy_package(&legacy_path).is_ok() {
            let _ = host.install(&legacy_path);
        }
        host.invalidate_cache();
        self.state.ensure_plugins(&self.env);
        if let Some(ui) = self.state.plugins.as_mut() {
            ui.sync_now();
        }
    }
}

pub(super) fn run_m6_selftest_sequence(
    out_dir: &Path,
    tx: &Sender<SelfTestCmd>,
    proxy_bg: &EventLoopProxy<UserEvent>,
) {
    let send_preset = |preset: SelfTestPreset| {
        let (atx, arx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::ApplyPreset { preset, ack: atx });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        let _ = arx.recv_timeout(Duration::from_secs(8));
    };
    let capture = |filename: &str, label: &str| {
        let (atx, arx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::CaptureNamed {
            filename: filename.to_string(),
            label: label.to_string(),
            ack: atx,
        });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        let _ = arx.recv_timeout(Duration::from_secs(6));
    };
    let capture_popup = |kind: PopupCaptureKind, filename: &str, label: &str| {
        let (atx, arx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::CapturePopup {
            kind,
            filename: filename.to_string(),
            label: label.to_string(),
            ack: atx,
        });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        let _ = arx.recv_timeout(Duration::from_secs(8));
    };
    let note = |line: String| {
        let (ntx, nrx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::RecordNote { line, ack: ntx });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        let _ = nrx.recv_timeout(Duration::from_secs(3));
    };
    let send_ev = |event: egui::Event| {
        let (atx, arx) = crossbeam_channel::bounded(1);
        let _ = tx.send(SelfTestCmd::InjectEvent {
            event,
            ack: Some(atx),
        });
        let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
        arx.recv_timeout(Duration::from_secs(2)).unwrap_or(0.0)
    };

    note(format!(
        "m6_selftest_packages_dir={}",
        selftest_packages_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<none>".to_string())
    ));
    send_preset(SelfTestPreset::PrepareM6Plugins);
    std::thread::sleep(Duration::from_millis(400));

    // 1) Main window with plugin dock (icons + manager badge / running count)
    send_preset(SelfTestPreset::M6DockShowcase);
    std::thread::sleep(Duration::from_millis(450));
    capture("m6_plugin_dock.png", "screenshot_m6_plugin_dock");

    // 2) Host-rendered plugin panel
    send_preset(SelfTestPreset::M6PanelShowcase);
    std::thread::sleep(Duration::from_millis(350));
    capture("m6_plugin_panel.png", "screenshot_m6_plugin_panel");

    // 3) Declarative icon effect hover frame
    send_preset(SelfTestPreset::M6DeclarativeShowcase);
    std::thread::sleep(Duration::from_millis(350));
    let (ltx, lrx) = crossbeam_channel::bounded(1);
    let _ = tx.send(SelfTestCmd::QueryDragLayout { ack: ltx });
    let _ = proxy_bg.send_event(UserEvent::SelfTestWake);
    let hovered = if let Ok(layout) = lrx.recv_timeout(Duration::from_secs(3))
        && let Some(tile) = layout.tile_rects.first()
    {
        let center = tile.center();
        send_ev(egui::Event::PointerMoved(center));
        std::thread::sleep(Duration::from_millis(420));
        true
    } else {
        false
    };
    note(format!("m6_declarative_hover_injected={hovered}"));
    capture(
        "m6_declarative_icon_hover.png",
        "screenshot_m6_declarative_icon_hover",
    );

    // 4) Settings -> Plugins page including the legacy v1 "needs migration" card
    capture_popup(
        PopupCaptureKind::Settings {
            theme: "Light",
            lang: "zh-CN",
            page: SettingsPage::Plugins,
        },
        "m6_settings_plugins_v1.png",
        "screenshot_m6_settings_plugins_v1",
    );
    capture_popup(
        PopupCaptureKind::Settings {
            theme: "Dark",
            lang: "zh-CN",
            page: SettingsPage::Plugins,
        },
        "m6_settings_plugins_v1_dark.png",
        "screenshot_m6_settings_plugins_v1_dark",
    );

    // 5) Import confirmation dialog with trust notice & permissions
    let confirm_package = out_dir.join("selftest_m6_import_confirm.qdtplugin");
    let _ = write_confirm_sample_package(&confirm_package);
    capture_popup(
        PopupCaptureKind::PluginImportConfirm {
            theme: "Light",
            package: confirm_package,
        },
        "m6_plugin_import_confirm.png",
        "screenshot_m6_plugin_import_confirm",
    );

    super::m7_cases::run(tx, proxy_bg);
    send_preset(SelfTestPreset::M6Cleanup);
    std::thread::sleep(Duration::from_millis(120));
}
