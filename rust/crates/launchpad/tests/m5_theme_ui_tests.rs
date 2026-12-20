use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use launchpad::ui::theme_center::{
    THEME_CENTER_HEIGHT_DIP, THEME_CENTER_WIDTH_DIP, ThemeCenterHostAction, ThemeCenterWindowState,
    ThemeScope,
};
use lp_core::config::{AppCategory, LauncherConfig, new_id};
use lp_core::i18n::set_language;

static UI_LOCK: Mutex<()> = Mutex::new(());

fn lock_ui() -> MutexGuard<'static, ()> {
    let g = UI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_language("zh-CN");
    g
}

struct TempUiDir(PathBuf);

impl TempUiDir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("launchpad_m5_kittest_{}", new_id()));
        fs::create_dir_all(&p).expect("create temp ui dir");
        Self(p)
    }
}

impl Drop for TempUiDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct ThemeCenterBundle {
    tc: ThemeCenterWindowState,
    config: LauncherConfig,
    data_dir: PathBuf,
    last_action: ThemeCenterHostAction,
}

fn build_theme_center_harness<'a>(bundle: ThemeCenterBundle) -> Harness<'a, ThemeCenterBundle> {
    Harness::builder()
        .with_size(Vec2::new(THEME_CENTER_WIDTH_DIP, THEME_CENTER_HEIGHT_DIP))
        .with_context_setup(|ctx| {
            lp_platform::fonts::install_system_fonts(ctx);
        })
        .build_ui_state(
            |ui, b: &mut ThemeCenterBundle| {
                let act = b.tc.ui(ui, &b.config, false, &b.data_dir);
                match &act {
                    ThemeCenterHostAction::CommitSave { .. } => {
                        let _ =
                            b.tc.commit_save_to_config(&mut b.config, &b.data_dir, |_| Ok(()));
                        b.last_action = act;
                    }
                    ThemeCenterHostAction::CommitResetDefaultTheme => {
                        b.tc.execute_reset_default_theme(&mut b.config, false);
                        b.last_action = act;
                    }
                    ThemeCenterHostAction::None => {}
                    _ => {
                        b.last_action = act;
                    }
                }
            },
            bundle,
        )
}

#[test]
fn kittest_theme_center_presets_frosted_retention_and_category_scope() {
    let _guard = lock_ui();
    let tmp = TempUiDir::new();

    let bg_src = tmp.0.join("external_wall.png");
    image::RgbaImage::from_pixel(64, 64, image::Rgba([40, 90, 150, 255]))
        .save(&bg_src)
        .expect("write wall png");

    let mut config = LauncherConfig::default();
    let cat_work = AppCategory::new("工作");
    let cat_work_id = cat_work.id.clone();
    config.categories.push(cat_work);

    let mut tc = ThemeCenterWindowState::new(&config, None, false, &tmp.0);
    tc.set_background_path(Some(bg_src));

    let mut harness = build_theme_center_harness(ThemeCenterBundle {
        tc,
        config,
        data_dir: tmp.0.clone(),
        last_action: ThemeCenterHostAction::None,
    });
    harness.run();

    // 1. Click "午夜" preset -> updates draft surface/base_theme
    harness.get_by_label("午夜").click();
    harness.run();
    assert_eq!(harness.state().tc.draft.name, "午夜");
    assert_eq!(harness.state().tc.draft.base_theme, "Dark");

    // 2. Switch material to "磨砂玻璃" -> background controls disabled, retains original path & shows "原背景已保留"
    harness.get_by_label("磨砂玻璃").click();
    harness.run();
    assert_eq!(harness.state().tc.draft.material, "Frosted");
    assert!(harness.state().tc.draft.background_path.is_some());
    assert!(harness.query_by_label("恢复磨砂默认配置（70%）").is_some());

    // Changing the tint while the pointer is still down must affect the next preview frame.
    let depth = harness.get_by_label("tc_glass_depth_slider").rect();
    let strength = harness.get_by_label("tc_glass_blur_slider").rect();
    let sample_alpha = |h: &Harness<'_, ThemeCenterBundle>| {
        h.output()
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Rect(r) = &s.shape
                    && r.rect.width() > 800.
                    && r.rect.height() > 650.
                    && r.fill.a() > 0
                {
                    Some(r.fill.a())
                } else {
                    None
                }
            })
            .expect("theme center card")
    };
    harness.hover_at(depth.center());
    harness.step();
    harness.drag_at(depth.center());
    harness.step();
    let low = egui::pos2(depth.left() + 24., depth.center().y);
    harness.hover_at(low);
    harness.step();
    harness.step();
    let faint = sample_alpha(&harness);
    let high = egui::pos2(depth.right() - 24., depth.center().y);
    harness.hover_at(high);
    harness.step();
    harness.step();
    let deep = sample_alpha(&harness);
    assert!(
        faint < 60 && deep > 195,
        "tint during drag: {faint} -> {deep}"
    );
    harness.drop_at(high);
    harness.run();
    let fixed_depth = harness.state().tc.draft.glass_color_depth;
    harness.hover_at(strength.center());
    harness.step();
    harness.drag_at(strength.center());
    harness.step();
    let clear = egui::pos2(strength.left() + 24., strength.center().y);
    harness.hover_at(clear);
    harness.step();
    harness.step();
    assert!(harness.state().tc.draft.glass_blur_strength < 0.2);
    assert_eq!(harness.state().tc.draft.glass_color_depth, fixed_depth);
    harness.drop_at(clear);
    harness.run();

    // Switch back to "普通" and click "应用并保存" -> copies external PNG into `<data_dir>/Backgrounds/<guid>.png`
    harness.get_by_label("普通").click();
    harness.run();
    harness.get_by_label("应用并保存").click();
    harness.run();

    let saved_global = harness
        .state()
        .config
        .global_theme
        .as_ref()
        .expect("saved global_theme");
    assert_eq!(saved_global.name, "午夜");
    let copied_bg = PathBuf::from(saved_global.background_path.as_deref().unwrap());
    assert!(copied_bg.starts_with(tmp.0.join("Backgrounds")));
    assert!(copied_bg.is_file());

    // 3. Switch scope to Category("工作"), customize preset "蔷薇", save, then test "恢复跟随全局"
    let cfg_snap = harness.state().config.clone();
    harness
        .state_mut()
        .tc
        .load_scope(&cfg_snap, ThemeScope::Category(cat_work_id), false);
    harness.run();
    assert!(harness.query_by_label("为此分类单独设置配色").is_some());

    harness.get_by_label("蔷薇").click();
    harness.run();
    assert!(harness.state().tc.draft.override_colors);
    harness.get_by_label("应用并保存").click();
    harness.run();
    assert!(harness.state().config.categories[0].has_theme_overrides());

    harness.get_by_label("恢复跟随全局").click();
    harness.run();
    assert!(!harness.state().tc.draft.override_colors);
    harness.get_by_label("应用并保存").click();
    harness.run();
    assert!(!harness.state().config.categories[0].has_theme_overrides());
}

#[test]
fn kittest_theme_center_icon_appearance_and_shadow_sun_dialogs() {
    let _guard = lock_ui();
    let tmp = TempUiDir::new();
    let config = LauncherConfig::default();
    let tc = ThemeCenterWindowState::new(&config, None, false, &tmp.0);

    let mut harness = build_theme_center_harness(ThemeCenterBundle {
        tc,
        config,
        data_dir: tmp.0.clone(),
        last_action: ThemeCenterHostAction::None,
    });
    harness.run();

    // Scroll left column down so "设置图标底色与边框…" is inside the viewport clip rect
    harness.get_by_label("设置图标底色与边框…").scroll_to_me();
    harness.run();

    // Open Icon Appearance modal
    harness.get_by_label("设置图标底色与边框…").click();
    harness.run();
    assert!(harness.state().tc.icon_appearance_dialog.is_some());

    // Select "阴影边框" -> reveals "修改阴影…" button -> opens Shadow Sun editor modal
    harness.get_by_label("阴影边框").scroll_to_me();
    harness.run();
    harness.get_by_label("阴影边框").click();
    harness.run();
    harness.get_by_label("修改阴影…").scroll_to_me();
    harness.run();
    harness.get_by_label("修改阴影…").click();
    harness.run();
    assert!(
        harness
            .state()
            .tc
            .icon_appearance_dialog
            .as_ref()
            .unwrap()
            .shadow_editor
            .is_some()
    );

    // Confirm Shadow editor and Save Icon Appearance modal -> commits back to ThemeCenter draft
    harness.get_by_label("确定").click();
    harness.run();
    harness.get_by_label("保存").click();
    harness.run();

    assert!(harness.state().tc.icon_appearance_dialog.is_none());
    assert_eq!(harness.state().tc.draft.icon_border_mode, "Shadow");
    assert!(harness.state().tc.draft.override_icons);
}
