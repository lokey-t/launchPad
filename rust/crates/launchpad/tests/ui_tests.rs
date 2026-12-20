use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use anyhow::Result;
use egui::{Key, Pos2, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use launchpad::icon_loader::IconLoader;
use launchpad::launcher::AppLauncher;
use launchpad::ui::main_window::{HostUiEnv, MainWindowState};
use launchpad::ui::settings::{
    SETTINGS_HEIGHT_DIP, SETTINGS_WIDTH_DIP, SettingsHostAction, SettingsPage, SettingsWindowState,
};
use lp_core::config::{AppCategory, AppEntry, AppFolder, AppItem, LauncherConfig};
use lp_core::i18n::set_language;

/// Process-wide language state (`lp_core::i18n`) is shared across threads; serialize UI tests
/// and reset language to `zh-CN` before and after each test.
static UI_TEST_MUTEX: Mutex<()> = Mutex::new(());

struct LangGuard(#[allow(dead_code)] MutexGuard<'static, ()>);

fn lock_ui_test() -> LangGuard {
    let guard = UI_TEST_MUTEX
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    set_language("zh-CN");
    LangGuard(guard)
}

impl Drop for LangGuard {
    fn drop(&mut self) {
        set_language("zh-CN");
    }
}

#[derive(Default)]
struct FakeLauncher {
    launched: Vec<String>,
    imported: Vec<PathBuf>,
    located: Vec<PathBuf>,
}

impl AppLauncher for FakeLauncher {
    fn launch_item(&mut self, item: &AppItem) -> Result<()> {
        self.launched.push(item.name.clone());
        Ok(())
    }

    fn open_location(&mut self, path: &Path) -> Result<()> {
        self.located.push(path.into());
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
        src: &Path,
        _data_dir: &Path,
        _resolve_shortcuts: bool,
    ) -> Result<AppItem> {
        self.imported.push(src.to_path_buf());
        let name = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("ImportedApp")
            .to_string();
        let mut item = AppItem::new(name);
        item.path = Some(src.to_string_lossy().into_owned());
        Ok(item)
    }

    fn import_icon(&mut self, _src: &Path, _data_dir: &Path) -> Result<String> {
        Ok(String::new())
    }

    fn path_exists_local(&self, _path: &Path) -> bool {
        true
    }
}

struct TempClean(PathBuf);
impl Drop for TempClean {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct TestBundle {
    state: MainWindowState,
    launcher: FakeLauncher,
    env: HostUiEnv,
    loader: IconLoader,
    _clean: TempClean,
}

fn make_sample_config() -> LauncherConfig {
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

    let mut folder = AppFolder::new("办公工具");
    folder.items.push(make_item("内部终端", r"Z:\mock\wt.exe"));
    folder
        .items
        .push(make_item("代码编辑器", r"Z:\mock\code.exe"));

    let mut cat = AppCategory::new("常用");
    cat.entries
        .push(AppEntry::App(make_item("记事本", r"Z:\mock\notepad.exe")));
    cat.entries
        .push(AppEntry::App(make_item("计算器", r"Z:\mock\calc.exe")));
    cat.entries.push(AppEntry::Folder(folder));
    cfg.categories.push(cat);

    let mut cat2 = AppCategory::new("设计");
    cat2.entries
        .push(AppEntry::App(make_item("画图", r"Z:\mock\mspaint.exe")));
    cfg.categories.push(cat2);

    lp_core::entries::normalize_order(&mut cfg);
    cfg
}

fn make_bundle(ctx: &egui::Context, temp_suffix: &str) -> TestBundle {
    let temp =
        std::env::temp_dir().join(format!("lp_kittest_{temp_suffix}_{}", std::process::id()));
    let cache = temp.join("cache");
    let cfg = make_sample_config();
    let mut state = MainWindowState::new(cfg, false);
    state.on_window_shown();
    TestBundle {
        state,
        launcher: FakeLauncher::default(),
        env: HostUiEnv {
            hwnd_raw: 0,
            data_dir: temp.clone(),
            system_dark: false,
            system_animations: false,
            double_click_ms: 500,
            drag_threshold: (4.0, 4.0),
            is_self_test: false,
            card_opacity: 1.0,
            card_scale: 1.0,
            plugins: None,
        },
        loader: IconLoader::with_cache_dir(ctx.clone(), cache),
        _clean: TempClean(temp),
    }
}

fn build_harness<'a>(ctx: &egui::Context, bundle: TestBundle) -> Harness<'a, TestBundle> {
    let _ = ctx;
    Harness::builder()
        .with_size(Vec2::new(900.0, 640.0))
        .with_context_setup(|egui_ctx| {
            lp_platform::fonts::install_system_fonts(egui_ctx);
        })
        .build_ui_state(
            |ui, b: &mut TestBundle| {
                let _ = b.state.ui(ui, &mut b.launcher, &b.env, &mut b.loader);
            },
            bundle,
        )
}

#[test]
fn kittest_show_accepts_typing_immediately_and_preserves_caret_navigation() {
    use launchpad::ui::nav::FocusTarget;
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let mut h = build_harness(&ctx, make_bundle(&ctx, "show_search"));
    h.run();
    assert!(h.get_by_role(egui::Role::TextInput).is_focused());
    assert!(!h.state().state.nav.show_focus_ring);
    h.event(egui::Event::Text("记本".into()));
    h.run();
    h.key_press(Key::ArrowLeft);
    h.run();
    h.event(egui::Event::Text("事".into()));
    h.run();
    assert_eq!(h.state().state.search.query, "记事本");
    assert_eq!(h.state().state.search.results.len(), 1);
    h.key_press(Key::ArrowDown);
    h.run();
    assert!(matches!(
        h.state().state.nav.focused,
        Some(FocusTarget::SearchResult(_))
    ));
    assert!(!h.get_by_role(egui::Role::TextInput).is_focused());
    h.state_mut().state.on_window_hidden();
    h.state_mut().state.on_window_shown();
    h.event(egui::Event::Text("画图".into()));
    h.run();
    assert_eq!(h.state().state.search.query, "画图");
    assert_eq!(h.state().state.search.results[0].name, "画图");
    assert!(!h.state().state.nav.show_focus_ring);
}

#[test]
fn kittest_empty_search_arrows_release_input_and_start_grid_navigation() {
    use launchpad::ui::nav::FocusTarget;
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let mut h = build_harness(&ctx, make_bundle(&ctx, "empty_arrows"));
    h.run();
    let entries = h.state().state.collected_entries();
    let target = |idx: usize| {
        Some(FocusTarget::GridEntry(
            entries[idx].id().unwrap().to_owned(),
        ))
    };
    for key in [
        Key::ArrowLeft,
        Key::ArrowUp,
        Key::ArrowDown,
        Key::ArrowRight,
    ] {
        assert!(h.get_by_role(egui::Role::TextInput).is_focused());
        h.key_press(key);
        h.run();
        assert!(
            !h.get_by_role(egui::Role::TextInput).is_focused(),
            "{key:?}"
        );
        assert_eq!(h.state().state.nav.focused, target(0));
        assert!(h.state().state.nav.show_focus_ring);
        h.event(egui::Event::Text("x".into()));
        h.run();
        assert!(h.state().state.search.query.is_empty());
        h.key_press(Key::ArrowRight);
        h.run();
        assert_eq!(h.state().state.nav.focused, target(1));
        h.key_press(Key::F3);
        h.run();
    }
    assert!(h.state().launcher.launched.is_empty());
}

#[test]
fn kittest_empty_search_can_leave_an_empty_grid_and_accept_gamepad_navigation() {
    use launchpad::ui::nav::FocusTarget;
    use lp_platform::gamepad::GamepadAction;
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let mut bundle = make_bundle(&ctx, "empty_search_gamepad");
    bundle.state.config.categories.clear();
    bundle.state.config.global_order.clear();
    let mut h = build_harness(&ctx, bundle);
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    assert!(!h.get_by_role(egui::Role::TextInput).is_focused());
    assert_eq!(
        h.state().state.nav.focused,
        Some(FocusTarget::CategoryTab(None))
    );
    {
        let b = h.state_mut();
        b.state.on_window_hidden();
        b.state.config = make_sample_config();
        b.state.on_window_shown();
        b.state
            .handle_gamepad_action(GamepadAction::Right, &mut b.launcher, &b.env);
    }
    h.run();
    assert!(!h.get_by_role(egui::Role::TextInput).is_focused());
    assert!(matches!(
        h.state().state.nav.focused,
        Some(FocusTarget::GridEntry(_))
    ));
    assert!(h.state().state.nav.show_focus_ring);
    h.key_press(Key::F3);
    h.run();
    h.key_press(Key::PageDown);
    h.run();
    assert!(!h.get_by_role(egui::Role::TextInput).is_focused());
    assert!(matches!(
        h.state().state.nav.focused,
        Some(FocusTarget::GridEntry(_))
    ));
}

#[test]
fn kittest_search_filters_and_enter_launches_via_fake_launcher() {
    let _guard = lock_ui_test();
    let tmp_ctx = egui::Context::default();
    let bundle = make_bundle(&tmp_ctx, "search_enter");
    let mut harness = build_harness(&tmp_ctx, bundle);
    harness.run();

    // Focus search box, type "记事本".
    let search_input = harness.get_by_role(egui::Role::TextInput);
    search_input.focus();
    search_input.type_text("记事本");
    harness.run();

    // Enter first selects, then launches with FakeLauncher.
    assert!(harness.state().state.search.is_open());
    assert_eq!(harness.state().state.search.results.len(), 1);
    assert_eq!(harness.state().state.search.results[0].name, "记事本");

    harness.key_press(Key::Enter);
    harness.run();
    assert!(harness.state().launcher.launched.is_empty());
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(
        harness.state().launcher.launched,
        vec!["记事本".to_string()]
    );
}

#[test]
fn kittest_file_search_selects_then_locates_without_launching() {
    use launchpad::ui::nav::FocusTarget;
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let mut b = make_bundle(&ctx, "file_search");
    let disk = b.env.data_dir.join("demo");
    std::fs::create_dir_all(&disk).unwrap();
    let path = disk.join("内部终端.txt");
    std::fs::write(&path, b"hello").unwrap();
    b.state.search.files.source = Some(lp_search::Source {
        cache: b.env.data_dir.join("search"),
        roots: Some(vec![disk]),
    });
    let mut h = build_harness(&ctx, b);
    h.run();
    let field = h.get_by_role(egui::Role::TextInput);
    field.focus();
    field.type_text("内部终端");
    h.run();
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        h.step();
        if h.state().state.search.files.results.total == 1 {
            break;
        }
    }
    assert_eq!(h.state().state.search.files.results.total, 1);
    h.key_press(Key::Enter);
    h.run();
    assert!(matches!(
        h.state().state.nav.focused,
        Some(FocusTarget::SearchResult(_))
    ));
    for key in [Key::ArrowDown, Key::ArrowUp, Key::ArrowRight] {
        h.key_press(key);
        h.run();
        assert_eq!(
            matches!(
                h.state().state.nav.focused,
                Some(FocusTarget::SearchFile(_))
            ),
            key != Key::ArrowUp
        );
    }
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().launcher.located, vec![path]);
    assert!(h.state().launcher.launched.is_empty());
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().state.search.is_open());
    assert_eq!(h.state().state.search.files.results.total, 0);
}

#[test]
fn kittest_context_menu_switches_between_different_length_submenus() {
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let mut h = build_harness(&ctx, make_bundle(&ctx, "menu_switch"));
    h.run();
    h.get_by_label("记事本").click_secondary();
    h.run();
    for (parent, child) in [
        ("文件管理", "删除文件…"),
        ("修改分类", "设计"),
        ("排序", "打开时间"),
    ] {
        let pos = h.get_by_label(parent).rect().center();
        h.hover_at(pos);
        h.step();
        assert!(
            h.query_by_role_and_label(egui::Role::MenuItem, child)
                .is_some()
        );
        if parent == "修改分类" {
            assert!(h.query_by_label("删除文件…").is_none());
        }
    }
    h.run();
    h.get_by_label("打开时间").click();
    h.run();
    assert!(!h.state().state.context_menu.is_open());
    assert!(h.state().launcher.launched.is_empty());
}

#[test]
fn kittest_context_menu_closes_folder_branch_on_parent_switch() {
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let mut h = build_harness(&ctx, make_bundle(&ctx, "folder_branch"));
    h.run();
    h.get_by_label("办公工具").click_secondary();
    h.run();
    for label in ["文件管理", "内部终端", "代码编辑器"] {
        let pos = h.get_by_label(label).rect().center();
        h.hover_at(pos);
        h.run();
    }
    assert!(h.query_by_label("删除文件…").is_some());
    let pos = h.get_by_label("修改分类").rect().center();
    h.hover_at(pos);
    h.step();
    assert!(h.query_by_label("删除文件…").is_none());
    assert!(h.query_by_label("内部终端").is_none());
    assert!(
        h.query_by_role_and_label(egui::Role::MenuItem, "设计")
            .is_some()
    );
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().state.context_menu.is_open());
}

#[test]
fn kittest_context_menu_inside_folder_targets_the_clicked_item() {
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let mut h = build_harness(&ctx, make_bundle(&ctx, "folder_item_menu"));
    h.run();
    h.get_by_label("办公工具").click();
    h.run();
    h.get_by_label("代码编辑器").click_secondary();
    h.run();
    assert!(h.state().state.context_menu.is_open());
    assert!(h.query_by_label("排序").is_none());
    h.get_by_label("打开文件所在位置").click();
    h.run();
    assert!(!h.state().state.context_menu.is_open());
    assert_eq!(
        h.state().launcher.located,
        vec![PathBuf::from(r"Z:\mock\code.exe")]
    );
    assert!(h.state().launcher.launched.is_empty());
}

#[test]
fn kittest_context_menu_appears_and_rename_dialog_commits_name() {
    let _guard = lock_ui_test();
    let tmp_ctx = egui::Context::default();
    let bundle = make_bundle(&tmp_ctx, "menu_rename");
    let mut harness = build_harness(&tmp_ctx, bundle);
    harness.run();

    // Right-click "记事本" tile -> custom context menu opens.
    harness.get_by_label("记事本").click_secondary();
    harness.run();
    assert!(harness.state().state.context_menu.is_open());

    // Click "修改名称…" in custom menu -> PromptDialog opens.
    harness.get_by_label("修改名称…").click();
    harness.run();
    assert!(harness.state().state.dialog.is_some());

    // Edit name in dialog and press Enter to confirm.
    if let Some(launchpad::ui::dialogs::ModalDialog::Prompt { value, .. }) =
        &mut harness.state_mut().state.dialog
    {
        *value = "新记事本名称".to_string();
    }
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();

    assert!(harness.state().state.dialog.is_none());
    assert!(harness.query_by_label("新记事本名称").is_some());
    assert!(harness.query_by_label("记事本").is_none());
}

#[test]
fn kittest_folder_opens_and_displays_child_items() {
    let _guard = lock_ui_test();
    let tmp_ctx = egui::Context::default();
    let bundle = make_bundle(&tmp_ctx, "folder_open");
    let mut harness = build_harness(&tmp_ctx, bundle);
    harness.run();

    // Child items are hidden before opening folder.
    assert!(harness.query_by_label("内部终端").is_none());

    // Click folder tile "办公工具".
    harness.get_by_label("办公工具").click();
    harness.run();

    assert!(harness.state().state.folder.is_open_or_animating());
    assert!(harness.query_by_label("内部终端").is_some());
    assert!(harness.query_by_label("代码编辑器").is_some());

    assert!(!harness.state().state.nav.show_focus_ring);
    // Launch child inside opened folder via click.
    harness.get_by_label("代码编辑器").click();
    harness.run();
    assert_eq!(
        harness.state().launcher.launched,
        vec!["代码编辑器".to_string()]
    );
}

#[test]
fn folder_anchor_is_visible_only_for_navigation_input() {
    use launchpad::ui::nav::FocusTarget;
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let bundle = make_bundle(&ctx, "folder_nav");
    let mut h = build_harness(&ctx, bundle);
    h.run();
    let folder = h.state().state.config.categories[0].entries[2]
        .as_folder()
        .unwrap()
        .clone();
    h.state_mut()
        .state
        .nav
        .set_focus(FocusTarget::GridEntry(folder.id.clone()), true, false);
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().state.nav.show_focus_ring);
    assert_eq!(
        h.state().state.nav.focused,
        Some(FocusTarget::FolderItem(folder.items[0].id.clone()))
    );
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(
        h.state().state.nav.focused,
        Some(FocusTarget::GridEntry(folder.id.clone()))
    );
    h.get_by_label("办公工具").click();
    h.run();
    assert!(!h.state().state.nav.show_focus_ring);
    h.key_press(Key::ArrowRight);
    h.run();
    assert!(h.state().state.nav.show_focus_ring);
    assert_eq!(
        h.state().state.nav.focused,
        Some(FocusTarget::FolderItem(folder.items[1].id.clone()))
    );
}

#[test]
fn animated_mouse_open_does_not_reenable_focus_ring() {
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let mut bundle = make_bundle(&ctx, "folder_animated");
    bundle.env.system_animations = true;
    bundle.state.config.animation_mode = "Balanced".into();
    let mut h = build_harness(&ctx, bundle);
    h.run();
    let tile = h.state_mut().state.grid_tile_rect(2).unwrap();
    let id = h.state().state.config.categories[0].entries[2]
        .id()
        .unwrap()
        .to_owned();
    let b = h.state_mut();
    b.state.open_folder_by_id(
        &id,
        tile,
        tile,
        &b.env,
        std::time::Instant::now() - std::time::Duration::from_secs(1),
    );
    h.step();
    assert!(!h.state().state.folder.is_morphing());
    assert!(h.state().state.folder.is_open_or_animating());
    assert!(!h.state().state.nav.show_focus_ring);
}

#[test]
fn dragging_onto_tab_exposes_destination_and_commits_only_on_release() {
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let mut h = build_harness(&ctx, make_bundle(&ctx, "category_drop"));
    h.run();
    h.get_by_label("常用").click();
    h.run();
    let tab = h.get_by_label("设计").rect();
    let start = h.state_mut().state.grid_tile_center(0).unwrap();
    h.hover_at(start);
    h.step();
    h.drag_at(start);
    h.step();
    h.hover_at(tab.center());
    h.step();
    let state = &h.state().state;
    let drag = state.drag_session.as_ref().unwrap();
    assert_eq!(
        drag.hovered_tab(),
        Some(&Some(state.config.categories[1].id.clone()))
    );
    assert!(drag.ghost_center().unwrap().y > tab.bottom());
    assert_eq!(state.config.categories[0].entries.len(), 3);
    h.drop_at(tab.center());
    h.run();
    assert_eq!(h.state().state.config.categories[0].entries.len(), 2);
    assert_eq!(
        h.state().state.config.categories[1]
            .entries
            .last()
            .unwrap()
            .name(),
        Some("记事本")
    );
}

#[test]
fn scrolling_category_strip_follows_pointer_without_activating_tab() {
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let mut b = make_bundle(&ctx, "strip_pan");
    for i in 1..16 {
        let mut cat = AppCategory::new(format!("Category {i}"));
        cat.entries
            .push(AppEntry::App(AppItem::new(format!("app{i}"))));
        b.state.config.categories.push(cat);
    }
    let mut h = build_harness(&ctx, b);
    h.run();
    let p = h.get_by_label("设计").rect().center();
    let moved = Pos2::new(p.x - 75., p.y);
    h.hover_at(p);
    h.step();
    h.drag_at(p);
    h.step();
    h.hover_at(moved);
    h.step();
    assert!((h.state().state.category_pan.scroll_x - 75.).abs() < 1.);
    h.drop_at(moved);
    h.run();
    assert!(h.state().state.active_category_id.is_none());
    h.get_by_label("设计").click();
    h.run();
    assert_eq!(h.state().state.active_category().unwrap().name, "设计");
}

#[test]
fn kittest_category_delete_confirm_removes_category_and_external_drop_adds_app() {
    let _guard = lock_ui_test();
    let tmp_ctx = egui::Context::default();
    let mut bundle = make_bundle(&tmp_ctx, "cat_drop");
    // Simulate external file drop on "全部" view -> imports into "未分类".
    let fake_exe = PathBuf::from(r"Z:\mock\newapp.exe");
    let env_clone = bundle.env.clone();
    bundle.state.handle_external_drop(
        Pos2::new(200.0, 200.0),
        vec![fake_exe.clone()],
        &mut bundle.launcher,
        &env_clone,
    );
    assert_eq!(bundle.launcher.imported, vec![fake_exe]);
    assert!(
        bundle
            .state
            .config
            .categories
            .iter()
            .any(|c| c.name == "未分类" && c.entries.len() == 1)
    );

    let mut harness = build_harness(&tmp_ctx, bundle);
    harness.run();

    // Right-click category tab "设计" -> "删除分类…" -> confirm dialog -> deletes category.
    harness.get_by_label("设计").click_secondary();
    harness.run();
    harness.get_by_label("删除分类…").click();
    harness.run();
    assert!(harness.state().state.dialog.is_some());

    harness.get_by_label("确定").click();
    harness.run();
    assert!(
        !harness
            .state()
            .state
            .config
            .categories
            .iter()
            .any(|c| c.name == "设计")
    );
}

#[test]
fn kittest_dissolve_folder_confirm_and_search_esc_reset() {
    let _guard = lock_ui_test();
    let tmp_ctx = egui::Context::default();
    let bundle = make_bundle(&tmp_ctx, "dissolve_esc");
    let mut harness = build_harness(&tmp_ctx, bundle);
    harness.run();

    // Right-click folder "办公工具" -> "解散文件夹" -> Confirm -> children move to category.
    harness.get_by_label("办公工具").click_secondary();
    harness.run();
    harness.get_by_label("解散文件夹").click();
    harness.run();
    assert!(harness.state().state.dialog.is_some());

    harness.get_by_label("确定").click();
    harness.run();
    assert!(harness.query_by_label("办公工具").is_none());
    assert!(harness.query_by_label("内部终端").is_some());
    assert!(harness.query_by_label("代码编辑器").is_some());

    // Search via pinyin "zdq" or name, then press Esc -> clears search overlay cleanly.
    let search_input = harness.get_by_role(egui::Role::TextInput);
    search_input.focus();
    search_input.type_text("nb"); // "内(nei)部(bu)" or "jsb"
    harness.run();
    assert!(harness.state().state.search.is_open());

    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().state.search.is_open());
}

#[test]
fn kittest_header_has_no_add_app_button_and_grid_drag_reorder_with_esc_cancel() {
    let _guard = lock_ui_test();
    let tmp_ctx = egui::Context::default();
    let bundle = make_bundle(&tmp_ctx, "drag_reorder_esc");
    let mut harness = build_harness(&tmp_ctx, bundle);
    harness.run();

    // M3 §6: header must NOT contain the removed "添加应用 (+)" button.
    assert!(harness.query_by_label_contains("添加应用").is_none());

    let p0 = harness
        .state_mut()
        .state
        .grid_tile_center(0)
        .expect("tile 0");
    let r1 = harness.state_mut().state.grid_tile_rect(1).expect("tile 1");
    let p1_past = Pos2::new(r1.right() - 6.0, r1.center().y);

    // 1) Press tile 0 ("记事本"), move past tile 1 right edge -> reorder preview active, config unchanged.
    harness.hover_at(p0);
    harness.step();
    harness.drag_at(p0);
    harness.step();
    harness.hover_at(Pos2::new(p0.x + 12.0, p0.y));
    harness.step();
    harness.hover_at(p1_past);
    harness.step();

    {
        let st = &harness.state().state;
        assert!(st.is_dragging());
        let names: Vec<Option<&str>> = st.config.categories[0]
            .entries
            .iter()
            .map(AppEntry::name)
            .collect();
        assert_eq!(
            names,
            vec![Some("记事本"), Some("计算器"), Some("办公工具")]
        );
    }

    // 2) Press Esc mid-drag -> cancels cleanly without mutating config.
    harness.key_press(Key::Escape);
    harness.step();
    harness.drop_at(p1_past);
    harness.run();
    {
        let st = &harness.state().state;
        assert!(!st.is_dragging());
        let names: Vec<Option<&str>> = st.config.categories[0]
            .entries
            .iter()
            .map(AppEntry::name)
            .collect();
        assert_eq!(
            names,
            vec![Some("记事本"), Some("计算器"), Some("办公工具")]
        );
    }

    // 3) Re-drag tile 0 past tile 1 right edge and release -> commits swapped order.
    let p0 = harness
        .state_mut()
        .state
        .grid_tile_center(0)
        .expect("tile 0");
    let r1 = harness.state_mut().state.grid_tile_rect(1).expect("tile 1");
    let p1_past = Pos2::new(r1.right() - 6.0, r1.center().y);
    harness.hover_at(p0);
    harness.step();
    harness.drag_at(p0);
    harness.step();
    harness.hover_at(Pos2::new(p0.x + 12.0, p0.y));
    harness.step();
    harness.hover_at(p1_past);
    harness.step();
    harness.drop_at(p1_past);
    harness.run();

    let st = &harness.state().state;
    assert!(!st.is_dragging());
    let names: Vec<Option<&str>> = st.config.categories[0]
        .entries
        .iter()
        .map(AppEntry::name)
        .collect();
    assert_eq!(
        names,
        vec![Some("计算器"), Some("记事本"), Some("办公工具")]
    );
}

#[test]
fn kittest_grid_drag_into_folder_commits_entry() {
    let _guard = lock_ui_test();
    let tmp_ctx = egui::Context::default();
    let bundle = make_bundle(&tmp_ctx, "drag_into_folder");
    let mut harness = build_harness(&tmp_ctx, bundle);
    harness.run();

    // Switch to category "常用" tab so we also cover category-specific drag & drop.
    harness.get_by_label("常用").click();
    harness.run();

    let p0 = harness
        .state_mut()
        .state
        .grid_tile_center(0)
        .expect("tile 0");
    let folder_center = harness
        .state_mut()
        .state
        .grid_tile_center(2)
        .expect("folder tile 2");

    harness.hover_at(p0);
    harness.step();
    harness.drag_at(p0);
    harness.step();
    harness.hover_at(Pos2::new(p0.x + 12.0, p0.y));
    harness.step();
    // Move directly onto center (0.33..=0.67 merge/drop zone) of folder "办公工具".
    harness.hover_at(folder_center);
    harness.step();
    harness.drop_at(folder_center);
    harness.run();

    let st = &harness.state().state;
    assert!(!st.is_dragging());
    let cat0 = &st.config.categories[0];
    assert_eq!(cat0.entries.len(), 2);
    assert_eq!(cat0.entries[0].name(), Some("计算器"));
    let folder = cat0.entries[1]
        .as_folder()
        .expect("second entry must be folder");
    assert_eq!(folder.name, "办公工具");
    let child_names: Vec<&str> = folder.items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(child_names, vec!["内部终端", "代码编辑器", "记事本"]);
}

struct SettingsTestBundle {
    settings: SettingsWindowState,
    config: LauncherConfig,
    config_path: PathBuf,
    last_action: SettingsHostAction,
}

fn build_settings_harness<'a>(bundle: SettingsTestBundle) -> Harness<'a, SettingsTestBundle> {
    Harness::builder()
        .with_size(Vec2::new(SETTINGS_WIDTH_DIP, SETTINGS_HEIGHT_DIP))
        .with_context_setup(|egui_ctx| {
            lp_platform::fonts::install_system_fonts(egui_ctx);
        })
        .build_ui_state(
            |ui, b: &mut SettingsTestBundle| {
                let act = b
                    .settings
                    .ui(ui, &mut b.config, &b.config_path, false, false);
                if act != SettingsHostAction::None {
                    if act == SettingsHostAction::LanguageChanged {
                        set_language(&b.config.language);
                        b.settings.refresh_text_for_language();
                    }
                    b.last_action = act;
                }
            },
            bundle,
        )
}

#[test]
fn kittest_settings_language_switch_updates_settings_and_main_window_text() {
    let _guard = lock_ui_test();
    let cfg = make_sample_config();
    let s_bundle = SettingsTestBundle {
        settings: SettingsWindowState::default(),
        config: cfg,
        config_path: PathBuf::from(r"Z:\mock\config.json"),
        last_action: SettingsHostAction::None,
    };
    let mut s_harness = build_settings_harness(s_bundle);
    s_harness.run();

    // Verify Chinese texts initially
    assert!(s_harness.query_by_label("开机自启").is_some());
    assert!(s_harness.query_by_label("完成").is_some());
    assert!(s_harness.query_by_label("Done").is_none());

    // Switch language to English via UI click
    s_harness.get_by_label("English").click();
    s_harness.run();

    assert_eq!(s_harness.state().config.language, "en-US");
    assert_eq!(
        s_harness.state().last_action,
        SettingsHostAction::LanguageChanged
    );
    assert!(s_harness.query_by_label("Launch at sign-in").is_some());
    assert!(s_harness.query_by_label("Done").is_some());
    assert!(s_harness.query_by_label("开机自启").is_none());

    // Verify main window also immediately renders English UI strings ("All", "Settings")
    let updated_cfg = s_harness.state().config.clone();
    let tmp_ctx = egui::Context::default();
    let mut m_bundle = make_bundle(&tmp_ctx, "lang_switch_main");
    m_bundle.state.config = updated_cfg;
    let mut m_harness = build_harness(&tmp_ctx, m_bundle);
    m_harness.run();

    assert!(m_harness.query_by_label("All").is_some());
    assert!(m_harness.query_by_label("Settings").is_some());
    assert!(m_harness.query_by_label("全部").is_none());
}

#[test]
fn kittest_settings_icon_size_changes_main_grid_tile_dimensions() {
    let _guard = lock_ui_test();
    let tmp_ctx = egui::Context::default();
    let m_bundle = make_bundle(&tmp_ctx, "icon_size_change");
    let mut m_harness = build_harness(&tmp_ctx, m_bundle);
    m_harness.run();

    let medium_rect = m_harness
        .state_mut()
        .state
        .grid_tile_rect(0)
        .expect("medium tile 0");
    assert!((medium_rect.width() - 82.0).abs() < 0.5);
    assert!((medium_rect.height() - 112.0).abs() < 0.5);

    // Open Settings on Appearance page, click "大" (Large)
    let mut settings = SettingsWindowState::default();
    settings.active_page = SettingsPage::Appearance;
    let mut s_harness = build_settings_harness(SettingsTestBundle {
        settings,
        config: m_harness.state().state.config.clone(),
        config_path: PathBuf::from(r"Z:\mock\config.json"),
        last_action: SettingsHostAction::None,
    });
    s_harness.run();

    s_harness.get_by_label("大").click();
    s_harness.run();
    assert_eq!(s_harness.state().config.icon_size, "Large");
    assert_eq!(
        s_harness.state().last_action,
        SettingsHostAction::RefreshMainWindow
    );

    m_harness.state_mut().state.config.icon_size = s_harness.state().config.icon_size.clone();
    m_harness.run();
    let large_rect = m_harness
        .state_mut()
        .state
        .grid_tile_rect(0)
        .expect("large tile 0");
    assert!(large_rect.width() > medium_rect.width());
    assert!(large_rect.height() > medium_rect.height());

    // Click "小" (Small) and verify main grid shrinks smaller than Medium
    s_harness.get_by_label("小").click();
    s_harness.run();
    assert_eq!(s_harness.state().config.icon_size, "Small");

    m_harness.state_mut().state.config.icon_size = s_harness.state().config.icon_size.clone();
    m_harness.run();
    let small_rect = m_harness
        .state_mut()
        .state
        .grid_tile_rect(0)
        .expect("small tile 0");
    assert!(small_rect.width() < medium_rect.width());
    assert!(small_rect.height() < medium_rect.height());
}

#[test]
fn kittest_settings_category_drag_reorders_categories_and_syncs_home() {
    let _guard = lock_ui_test();
    let mut cfg = make_sample_config();
    let mut cat3 = AppCategory::new("开发");
    let mut app3 = AppItem::new("终端");
    app3.path = Some(r"Z:\mock\cmd.exe".to_string());
    cat3.entries.push(AppEntry::App(app3));
    cfg.categories.push(cat3);
    assert_eq!(
        cfg.categories
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        vec!["常用", "设计", "开发"]
    );

    let mut settings = SettingsWindowState::default();
    settings.active_page = SettingsPage::Manage;
    let mut s_harness = build_settings_harness(SettingsTestBundle {
        settings,
        config: cfg,
        config_path: PathBuf::from(r"Z:\mock\config.json"),
        last_action: SettingsHostAction::None,
    });
    s_harness.run();

    let row0_center = s_harness.get_by_label("常用").rect().center();
    let row2_rect = s_harness.get_by_label("开发").rect();
    let drop_pos = Pos2::new(row2_rect.center().x, row2_rect.bottom() - 3.0);

    s_harness.hover_at(row0_center);
    s_harness.step();
    s_harness.drag_at(row0_center);
    s_harness.step();
    s_harness.hover_at(Pos2::new(row0_center.x, row0_center.y + 14.0));
    s_harness.step();
    s_harness.hover_at(drop_pos);
    s_harness.step();
    s_harness.drop_at(drop_pos);
    s_harness.run();

    assert_eq!(
        s_harness.state().last_action,
        SettingsHostAction::RefreshMainWindow
    );
    let new_order: Vec<&str> = s_harness
        .state()
        .config
        .categories
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(new_order, vec!["设计", "开发", "常用"]);

    // Verify synced order on MainWindowState visible tabs
    let main_state = MainWindowState::new(s_harness.state().config.clone(), false);
    let home_tabs: Vec<&str> = main_state
        .visible_tabs()
        .into_iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(home_tabs, vec!["设计", "开发", "常用"]);
}

#[test]
fn wallpaper_hover_scales_icon_without_painting_a_tile() {
    let _guard = lock_ui_test();
    let ctx = egui::Context::default();
    let mut b = make_bundle(&ctx, "wall_hover");
    std::fs::create_dir_all(&b.env.data_dir).unwrap();
    let png = b.env.data_dir.join("wall.png");
    image::RgbaImage::from_pixel(80, 60, image::Rgba([85, 123, 160, 255]))
        .save(&png)
        .unwrap();
    let mut profile = lp_core::theme::presets()[1].clone();
    profile.material = "Solid".into();
    profile.background_path = Some(png.to_string_lossy().into_owned());
    profile.icon_opacity = 0.25;
    b.state.config.global_theme = Some(profile);
    let mut h = build_harness(&ctx, b);
    h.run();
    for _ in 0..100 {
        if h.state().state.background.has_loaded_media() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.step();
    }
    assert!(h.state().state.background.has_loaded_media());
    let tile = h.state_mut().state.grid_tile_rect(0).unwrap();
    h.hover_at(tile.center());
    h.run();
    let id = h.state().state.config.categories[0].entries[0]
        .id()
        .unwrap();
    assert!((h.state().state.grid_hover.scale_for(id) - 1.055).abs() < 0.001);
    let covers_tile = |h: &Harness<'_, TestBundle>, center: Pos2| {
        h.output().shapes.iter().any(|s|
        matches!(&s.shape,egui::Shape::Rect(r) if r.rect.center().distance(center)<1. && r.rect.height()>65. && r.fill.a()>0))
    };
    assert!(!covers_tile(&h, tile.center()));
    h.get_by_label("办公工具").click();
    h.run();
    let child = h.state().state.folder_tile_center(0).unwrap();
    h.hover_at(child);
    h.run();
    assert!(!covers_tile(&h, child));
    assert!(!h.state().state.nav.show_focus_ring);
}
