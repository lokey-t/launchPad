use egui::Vec2;
use egui_kittest::{Harness, kittest::Queryable};
use launchpad::ui::settings::{
    SETTINGS_HEIGHT_DIP, SETTINGS_WIDTH_DIP, SettingsPage, SettingsWindowState,
};
use lp_core::config::{AppCategory, AppEntry, AppItem, LauncherConfig};
use lp_plugins::PluginHost;
use std::{fs, io::Write};

#[test]
fn picker_cancel_save_disable_restore_and_uninstall() {
    let dir = std::env::temp_dir().join(format!(
        "launchpad-picker-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let host = PluginHost::new(&dir);
    let mut category = AppCategory::new("常用");
    category.entries.push(AppEntry::App(AppItem::new("笔记")));
    let entries = category.entries.clone();
    let mut state = SettingsWindowState::default();
    state.plugin_host = Some(host.clone());
    state.active_page = SettingsPage::Manage;
    state.selected_manage_cat_id = Some(category.id.clone());
    let config = LauncherConfig {
        animation_mode: "Off".to_string(),
        categories: vec![category],
        ..Default::default()
    };
    let config_path = dir.join("config.json");
    let mut harness = Harness::builder()
        .with_size(Vec2::new(SETTINGS_WIDTH_DIP, SETTINGS_HEIGHT_DIP))
        .with_context_setup(|ctx| {
            lp_platform::fonts::install_system_fonts(ctx);
        })
        .build_ui_state(
            move |ui, data: &mut (SettingsWindowState, LauncherConfig)| {
                data.0.ui(ui, &mut data.1, &config_path, false, false);
            },
            (state, config),
        );
    harness.run();
    assert!(harness.query_by_label("页面内容").is_none());

    let path = dir.join("desk.qdtplugin");
    let mut w = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/categorydesk");
    for name in ["plugin.json", "index.html", "icon.svg"] {
        w.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(&fs::read(root.join(name)).unwrap()).unwrap();
    }
    drop(w.finish().unwrap());
    let id = "launchpad.category-desk";
    host.install(&path).unwrap();
    harness.run();
    macro_rules! click {
        ($label:expr) => {{
            harness.get_by_label($label).click();
            harness.run();
        }};
    }
    click!("页面内容");
    click!("工作台");
    click!("保存");
    assert!(harness.state().1.categories[0].plugin_page.is_none());
    host.set_enabled(id, true).unwrap();
    click!("页面内容");
    click!("工作台");
    click!("取消");
    assert!(harness.state().1.categories[0].plugin_page.is_none());
    click!("页面内容");
    click!("工作台");
    click!("保存");
    assert_eq!(
        harness.state().1.categories[0].plugin_page.as_deref(),
        Some("plugin:launchpad.category-desk:desk")
    );
    click!("页面内容");
    host.set_enabled(id, false).unwrap();
    harness.run();
    click!("默认文件列表");
    click!("保存");
    assert!(harness.state().1.categories[0].plugin_page.is_none());
    assert_eq!(harness.state().1.categories[0].entries, entries);
    host.uninstall(id).unwrap();
    harness.run();
    assert!(harness.query_by_label("页面内容").is_none());
    fs::remove_dir_all(dir).unwrap();
}
