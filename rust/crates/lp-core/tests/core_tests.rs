use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::Value;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use lp_core::config::{
    self, AppCategory, AppEntry, AppFolder, AppItem, LauncherConfig, LoadStatus, SaveQueue,
    SaveWriteOutcome,
};
use lp_core::entries::{self, Collapsed, sort, sort::EntrySortMode};
use lp_core::i18n;
use lp_core::import;
use lp_core::motion::{self, AnimationMode, Easing};
use lp_core::search;
use lp_core::theme;

static I18N_TEST_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lp-core-{label}-{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn floating_button_is_opt_in_and_remembers_monitor_coordinates() {
    let mut cfg = config::from_json(r#"{"Categories":[]}"#).expect("legacy config");
    assert!(!cfg.show_floating_button);
    assert_eq!(cfg.floating_button_position, None);
    cfg.show_floating_button = true;
    cfg.floating_button_position = Some([-440, 700]);
    let saved = config::to_json(&cfg);
    assert_eq!(config::from_json(&saved).expect("read saved button"), cfg);
}

#[test]
fn roundtrip_full_fixture() {
    let raw = include_str!("fixtures/full.json");
    let cfg1 = config::from_json(raw).expect("parse full fixture");
    assert_eq!(cfg1.categories.len(), 2);
    assert_eq!(cfg1.hotkey_modifiers, 3);
    assert_eq!(cfg1.hotkey_key, 81);
    assert_eq!(cfg1.last_left, Some(320.5));
    assert_eq!(cfg1.last_top, Some(180.25));
    assert_eq!(
        cfg1.categories[0].hotkey_display(),
        "Ctrl + Shift + W".to_string()
    );
    let folder = cfg1.categories[0].entries[1]
        .as_folder()
        .expect("second entry is folder");
    assert_eq!(folder.thumb_items().len(), 2);
    assert!(!folder.items[0].is_lnk());
    assert!(folder.items[1].is_lnk());

    let json1 = config::to_json(&cfg1);
    let cfg2 = config::from_json(&json1).expect("re-parse full fixture");
    let json2 = config::to_json(&cfg2);
    let v1: Value = serde_json::from_str(&json1).unwrap();
    let v2: Value = serde_json::from_str(&json2).unwrap();
    assert_eq!(v1, v2);
    assert_eq!(cfg1, cfg2);
}

#[test]
fn roundtrip_unknown_fields_and_unknown_kind() {
    let raw = include_str!("fixtures/unknown_fields.json");
    let cfg1 = config::from_json(raw).expect("parse unknown_fields fixture");

    assert_eq!(cfg1.extra.get("FutureRootFlag"), Some(&Value::Bool(true)));
    assert_eq!(
        cfg1.extra
            .get("FutureRootMeta")
            .and_then(|v| v.get("nestedKey")),
        Some(&Value::String("keepCase".to_string()))
    );

    let global_theme = cfg1.global_theme.as_ref().unwrap();
    assert_eq!(
        global_theme.extra.get("FutureShader"),
        Some(&Value::String("raymarch-v3".to_string()))
    );
    assert_eq!(
        global_theme.icon_effects["plugin:compat.effects:glass"]
            .extra
            .get("FutureParameter"),
        Some(&Value::from(42))
    );

    let cat = &cfg1.categories[0];
    assert_eq!(cat.entries.len(), 3);
    assert_eq!(cat.visible_entries().count(), 2);
    assert!(matches!(cat.entries[1], AppEntry::Unknown(_)));
    assert_eq!(cat.entries[1].id(), Some("widget-keep-01"));
    assert_eq!(
        cfg1.global_order,
        vec!["app-1", "widget-keep-01", "folder-1"]
    );

    let json1 = config::to_json(&cfg1);
    let cfg2 = config::from_json(&json1).expect("re-parse unknown_fields fixture");
    let json2 = config::to_json(&cfg2);
    let v1: Value = serde_json::from_str(&json1).unwrap();
    let v2: Value = serde_json::from_str(&json2).unwrap();
    assert_eq!(v1, v2);
    assert!(matches!(
        cfg2.categories[0].entries[1],
        AppEntry::Unknown(_)
    ));
    assert_eq!(
        cfg2.global_order,
        vec!["app-1", "widget-keep-01", "folder-1"]
    );
}

#[test]
fn unknown_kind_without_global_order_gets_preserved_on_serialize() {
    let raw = r#"{
        "Categories": [
            {
                "Id": "c1",
                "Name": "Cat",
                "Entries": [
                    { "kind": "app", "Id": "a1", "Name": "App" },
                    { "kind": "widget", "Id": "w1", "Title": "Clock" }
                ]
            }
        ],
        "GlobalOrder": ["a1"]
    }"#;
    let cfg = config::from_json(raw).unwrap();
    let out = config::to_json(&cfg);
    let reparsed = config::from_json(&out).unwrap();
    assert_eq!(reparsed.global_order, vec!["a1", "w1"]);
    assert!(matches!(
        reparsed.categories[0].entries[1],
        AppEntry::Unknown(_)
    ));
}

#[test]
fn roundtrip_legacy_minimal_case_insensitive_and_liquid_migration() {
    let raw = include_str!("fixtures/legacy_minimal.json");
    let cfg1 = config::from_json(raw).expect("parse legacy minimal fixture");
    assert_eq!(cfg1.language, "en-US");
    assert_eq!(
        cfg1.global_theme.as_ref().map(|t| t.material.as_str()),
        Some("Frosted")
    );
    assert_eq!(
        cfg1.categories[0]
            .theme_override
            .as_ref()
            .map(|t| t.material.as_str()),
        Some("Frosted")
    );
    assert!((cfg1.folder_hover_seconds - 0.3).abs() < 1e-9);
    assert!((cfg1.category_hover_seconds - 5.0).abs() < 1e-9);
    assert!(cfg1.extra.is_empty());
    assert!(cfg1.categories[0].extra.is_empty());

    let json1 = config::to_json(&cfg1);
    let cfg2 = config::from_json(&json1).expect("re-parse legacy minimal");
    let json2 = config::to_json(&cfg2);
    let v1: Value = serde_json::from_str(&json1).unwrap();
    let v2: Value = serde_json::from_str(&json2).unwrap();
    assert_eq!(v1, v2);
}

#[test]
fn config_validation_and_defaults() {
    assert!(config::from_json("{}").is_err());
    assert!(config::from_json(r#"{"Categories": null}"#).is_err());
    assert!(config::from_json(r#"{"Categories": [], "GlobalOrder": null}"#).is_err());
    assert!(config::from_json(r#"{"Categories": [{"Entries": null}]}"#).is_err());
    assert!(
        config::from_json(r#"{"Categories": [{"Entries": [{"kind": "app"}]}]}"#).is_err(),
        "entry without Name should fail"
    );
    assert!(
        config::from_json(r#"{"Categories": [{"Entries": [{"Name": "NoKind"}]}]}"#).is_err(),
        "entry without kind should fail"
    );
    assert!(
        config::from_json(
            r#"{"Categories": [{"Entries": [{"kind": "folder", "Name": "F", "Items": null}]}]}"#
        )
        .is_err()
    );
    assert!(
        config::from_json(
            r#"{"Categories": [{"Entries": [{"kind": "folder", "Name": "F", "Items": [null]}]}]}"#
        )
        .is_err()
    );

    let generated_ids = config::from_json(
        r#"{"Categories": [{"Name": "Default", "Entries": [{"kind": "app", "Name": "X"}]}]}"#,
    )
    .unwrap();
    let cat_id = &generated_ids.categories[0].id;
    let app_id = generated_ids.categories[0].entries[0].id().unwrap();
    assert_eq!(cat_id.len(), 32);
    assert!(
        cat_id
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_uppercase())
    );
    assert_eq!(app_id.len(), 32);

    let mut cfg = LauncherConfig::default();
    cfg.set_folder_hover_seconds(f64::NAN);
    assert_eq!(cfg.folder_hover_seconds, 2.0);
    cfg.set_category_hover_seconds(f64::INFINITY);
    assert_eq!(cfg.category_hover_seconds, 2.0);
    cfg.set_folder_hover_seconds(0.05);
    assert_eq!(cfg.folder_hover_seconds, 0.3);
    cfg.set_category_hover_seconds(9.9);
    assert_eq!(cfg.category_hover_seconds, 5.0);

    let created_name = cfg.get_or_create_category("开发").name.clone();
    assert_eq!(created_name, "开发");
    assert_eq!(cfg.categories.len(), 1);
    assert_eq!(cfg.get_or_create_category("开发").name, "开发");
    assert_eq!(cfg.categories.len(), 1);

    assert_eq!(config::format_hotkey(2, 32), "Ctrl + Space");
    assert_eq!(config::format_hotkey(2 | 1, 0x4F), "Ctrl + Alt + O");
    assert_eq!(config::format_hotkey(4 | 8, 0x70), "Shift + Win + F1");
    assert_eq!(config::format_hotkey(0, 0), "0");
}

#[test]
fn hotkey_defaults_to_alt_space_and_preserves_saved_keys() {
    let dir = temp_dir("default_hotkey");
    let _guard = TempDirGuard(dir.clone());
    let path = dir.join("config.json");
    for (raw, expected) in [
        (r#"{"Categories":[]}"#, (1, 32)),
        (
            r#"{"Categories":[],"HotkeyModifiers":2,"HotkeyKey":32}"#,
            (2, 32),
        ),
        (
            r#"{"Categories":[],"HotkeyModifiers":3,"HotkeyKey":81}"#,
            (3, 81),
        ),
    ] {
        fs::write(&path, raw).unwrap();
        let cfg = config::from_json(raw).unwrap();
        assert_eq!((cfg.hotkey_modifiers, cfg.hotkey_key), expected);
        assert_eq!(config::read_hotkey(&path), expected);
    }
    let cfg = config::LauncherConfig::default();
    assert_eq!(
        config::format_hotkey(cfg.hotkey_modifiers, cfg.hotkey_key),
        "Alt + Space"
    );
}

#[test]
fn config_load_corrupt_not_found_and_save_atomic() {
    let dir = temp_dir("io");
    let _guard = TempDirGuard(dir.clone());
    let path = dir.join("config.json");

    let not_found = config::load(&path);
    assert_eq!(not_found.status, LoadStatus::NotFound);
    assert!(not_found.config.onboarding_pending);
    assert!(!not_found.save_blocked);

    assert_eq!(config::read_hotkey(&path), (1, 32));

    let corrupt_payload = "{ not valid json !!!";
    fs::write(&path, corrupt_payload).unwrap();
    let corrupt = config::load(&path);
    assert!(!corrupt.config.onboarding_pending);
    assert!(!corrupt.save_blocked);
    match corrupt.status {
        LoadStatus::Corrupt {
            backup_path: Some(bak),
            ..
        } => {
            assert!(bak.exists());
            assert_eq!(fs::read_to_string(&bak).unwrap(), corrupt_payload);
        }
        other => panic!("expected corrupt with backup, got {other:?}"),
    }

    // Passing a directory causes read failure and copy failure, marking save_blocked.
    let blocked = config::load(&dir);
    assert!(blocked.save_blocked);
    assert!(matches!(
        blocked.status,
        LoadStatus::Corrupt {
            backup_path: None,
            ..
        }
    ));

    let save_path = dir.join("fresh-config.json");
    let mut cfg = LauncherConfig {
        hotkey_modifiers: 1,
        hotkey_key: 65,
        ..Default::default()
    };
    cfg.get_or_create_category("Main");
    let json1 = config::to_json(&cfg);
    config::save_atomic(&save_path, &json1).unwrap();
    assert_eq!(config::read_hotkey(&save_path), (1, 65));

    let bak_path = PathBuf::from(format!("{}.bak", save_path.display()));
    assert!(!bak_path.exists());
    // Unchanged save skips writing and does not create .bak
    config::save_atomic(&save_path, &json1).unwrap();
    assert!(!bak_path.exists());

    cfg.hotkey_key = 66;
    let json2 = config::to_json(&cfg);
    config::save_atomic(&save_path, &json2).unwrap();
    assert!(bak_path.exists());
    assert_eq!(fs::read_to_string(&bak_path).unwrap(), json1);
    assert_eq!(fs::read_to_string(&save_path).unwrap(), json2);
}

#[test]
fn save_queue_supersedes_stale_snapshots() {
    let dir = temp_dir("save-queue");
    let _guard = TempDirGuard(dir.clone());
    let path = dir.join("config.json");

    let queue = SaveQueue::default();
    let mut cfg = LauncherConfig::default();
    cfg.get_or_create_category("Initial");
    let stale_snap = queue.snapshot(&cfg).expect("snapshot should succeed");

    cfg.categories[0].name = "Latest".to_string();
    assert_eq!(
        queue.save_now(&path, &cfg).unwrap(),
        SaveWriteOutcome::Written
    );
    assert_eq!(
        queue.commit_snapshot(&path, &stale_snap).unwrap(),
        SaveWriteOutcome::SkippedStale
    );

    let on_disk = config::load(&path);
    assert_eq!(on_disk.status, LoadStatus::Loaded);
    assert_eq!(on_disk.config.categories[0].name, "Latest");

    let fresh_snap = queue.snapshot(&cfg).unwrap();
    assert_eq!(
        queue.commit_snapshot(&path, &fresh_snap).unwrap(),
        SaveWriteOutcome::Written
    );

    let blocked_queue = SaveQueue::new(true);
    assert!(blocked_queue.snapshot(&cfg).is_none());
    assert_eq!(
        blocked_queue.save_now(&path, &cfg).unwrap(),
        SaveWriteOutcome::Blocked
    );
}

#[test]
fn sorting_matches_csharp_test_suite() {
    let now = OffsetDateTime::now_utc();
    let mut cfg = LauncherConfig::default();

    let mut old = AppItem::new("Zulu");
    old.added_at = Some(now - Duration::days(1));
    let mut newer = AppItem::new("alpha");
    newer.added_at = Some(now);
    newer.last_opened_at = Some(now);
    let unknown = AppItem::new("Beta");
    let mut untouched = AppFolder::new("Folder");
    untouched.items.push(AppItem::new("Child"));

    let old_id = old.id.clone();
    let newer_id = newer.id.clone();
    let unknown_id = unknown.id.clone();
    let untouched_id = untouched.id.clone();

    let cat_a_id = {
        let a = cfg.get_or_create_category("A");
        a.entries.push(AppEntry::App(old));
        a.entries.push(AppEntry::App(newer));
        a.entries.push(AppEntry::App(unknown));
        a.id.clone()
    };
    {
        let b = cfg.get_or_create_category("B");
        b.entries.push(AppEntry::Folder(untouched));
    }
    cfg.global_order = vec![
        old_id.clone(),
        untouched_id.clone(),
        newer_id.clone(),
        unknown_id.clone(),
    ];

    sort::apply(&mut cfg, Some(&cat_a_id), EntrySortMode::Added);
    let a_ids: Vec<&str> = cfg.categories[0]
        .entries
        .iter()
        .filter_map(|e| e.id())
        .collect();
    assert_eq!(a_ids, vec![&newer_id, &old_id, &unknown_id]);
    assert_eq!(cfg.global_order[1], untouched_id);
    assert_eq!(cfg.categories[1].entries.len(), 1);
    assert_eq!(
        cfg.categories[1].entries[0].id(),
        Some(untouched_id.as_str())
    );

    sort::apply(&mut cfg, None, EntrySortMode::Name);
    assert_eq!(
        cfg.global_order,
        vec![
            newer_id.clone(),
            unknown_id.clone(),
            untouched_id.clone(),
            old_id.clone()
        ]
    );
    assert_eq!(
        cfg.categories[1].entries[0].as_folder().unwrap().items[0].name,
        "Child"
    );

    sort::apply(&mut cfg, Some(&cat_a_id), EntrySortMode::Opened);
    let a_opened_ids: Vec<&str> = cfg.categories[0]
        .entries
        .iter()
        .filter_map(|e| e.id())
        .collect();
    assert_eq!(a_opened_ids, vec![&newer_id, &unknown_id, &old_id]);

    let loaded = config::from_json(&config::to_json(&cfg)).unwrap();
    assert_eq!(loaded.categories[0].entries[0].last_opened_at(), Some(now));
    assert_eq!(loaded.categories[0].entries[1].added_at(), None);

    // Chinese pinyin sorting + stability
    let chinese = vec![
        AppEntry::App(AppItem::new("微信")),
        AppEntry::App(AppItem::new("阿里")),
        AppEntry::App(AppItem::new("百度")),
        AppEntry::App(AppItem::new("Beta")),
        AppEntry::App(AppItem::new("beta")),
    ];
    let sorted_cn = sort::order(&chinese, EntrySortMode::Name);
    let names: Vec<&str> = sorted_cn.iter().filter_map(|e| e.name()).collect();
    assert_eq!(names, vec!["阿里", "百度", "Beta", "beta", "微信"]);
}

#[test]
fn entries_move_folder_collapse_and_normalize() {
    let mut cfg = LauncherConfig::default();

    let mut a1 = AppItem::new("One");
    a1.path = Some("C:\\Apps\\One.exe".to_string());
    let mut a2 = AppItem::new("Two");
    a2.path = Some("C:\\Apps\\Two.exe".to_string());
    let mut dup = AppItem::new("OneDup");
    dup.path = Some("c:\\apps\\one.exe".to_string());
    let a3 = AppItem::new("Three");
    let mut folder = AppFolder::new("Group");
    folder.items.push(a1.clone());
    folder.items.push(a2.clone());

    let cat_a_id;
    let cat_b_id;
    {
        let a = cfg.get_or_create_category("A");
        cat_a_id = a.id.clone();
        a.entries.push(AppEntry::Folder(folder.clone()));
        a.entries.push(AppEntry::App(dup.clone()));
        a.entries.push(AppEntry::App(a3.clone()));
    }
    {
        let b = cfg.get_or_create_category("B");
        cat_b_id = b.id.clone();
    }

    entries::normalize_order(&mut cfg);
    assert_eq!(
        cfg.global_order,
        vec![folder.id.clone(), dup.id.clone(), a3.id.clone()]
    );

    // owner works for top-level, folder, and nested items
    assert_eq!(entries::owner(&cfg, &folder.id).unwrap().id, cat_a_id);
    assert_eq!(entries::owner(&cfg, &a1.id).unwrap().id, cat_a_id);
    assert!(entries::owner(&cfg, "non-existent").is_none());

    // Duplicate path (case-insensitive) cannot enter folder
    assert!(entries::into_folder(&mut cfg, &dup.id, &folder.id, 0).is_none());
    // Folders cannot enter folders
    assert!(entries::into_folder(&mut cfg, &folder.id, &folder.id, 0).is_none());

    // Insert a3 at index 1 inside folder
    let collapsed = entries::into_folder(&mut cfg, &a3.id, &folder.id, 1).unwrap();
    assert!(collapsed.is_empty());
    let folder_items: Vec<&str> = cfg.categories[0].entries[0]
        .as_folder()
        .unwrap()
        .items
        .iter()
        .map(|i| i.id.as_str())
        .collect();
    assert_eq!(
        folder_items,
        vec![a1.id.as_str(), a3.id.as_str(), a2.id.as_str()]
    );

    // Reorder within folder with previous < index adjustment: move a1 (idx 0) to index 3 -> lands at 2
    entries::into_folder(&mut cfg, &a1.id, &folder.id, 3).unwrap();
    let folder_items: Vec<&str> = cfg.categories[0].entries[0]
        .as_folder()
        .unwrap()
        .items
        .iter()
        .map(|i| i.id.as_str())
        .collect();
    assert_eq!(
        folder_items,
        vec![a3.id.as_str(), a2.id.as_str(), a1.id.as_str()]
    );

    // Move dup across category with global_index (old_global < destination adjusts index)
    entries::into_category(&mut cfg, &dup.id, &cat_b_id, 0, Some(2)).unwrap();
    assert_eq!(cfg.categories[1].entries[0].id(), Some(dup.id.as_str()));
    assert_eq!(cfg.global_order, vec![folder.id.clone(), dup.id.clone()]);

    // Move a3 and a2 out of folder: second removal leaves 1 item (a1) and collapses folder in-place!
    let c1 = entries::into_category(&mut cfg, &a3.id, &cat_a_id, 1, None).unwrap();
    assert!(c1.is_empty());
    let c2 = entries::into_category(&mut cfg, &a2.id, &cat_b_id, 1, Some(0)).unwrap();
    assert_eq!(
        c2,
        vec![Collapsed {
            folder_id: folder.id.clone(),
            remaining_item_id: a1.id.clone(),
        }]
    );
    assert_eq!(cfg.categories[0].entries[0].id(), Some(a1.id.as_str()));
    assert!(cfg.global_order.contains(&a1.id));
    assert!(!cfg.global_order.contains(&folder.id));

    // Empty folder removal + keep_folder_id protection
    let kept_folder = AppFolder::new("Kept");
    let mut single_kept = AppFolder::new("SingleKept");
    single_kept.items.push(AppItem::new("Solo"));
    let empty_folder = AppFolder::new("Empty");
    let kept_id = single_kept.id.clone();
    let empty_id = empty_folder.id.clone();
    cfg.categories[0]
        .entries
        .push(AppEntry::Folder(kept_folder));
    cfg.categories[0]
        .entries
        .push(AppEntry::Folder(single_kept));
    cfg.categories[0]
        .entries
        .push(AppEntry::Folder(empty_folder));
    entries::normalize_order(&mut cfg);

    let collapsed = entries::collapse_small_folders(&mut cfg, Some(&kept_id));
    assert!(collapsed.is_empty());
    assert!(cfg.find_entry(&kept_id).is_some());
    assert!(cfg.find_entry(&empty_id).is_none());
}

#[test]
fn search_matcher_levels_and_pinyin() {
    assert_eq!(search::score("Chrome", "", "Chrome"), Some(0));
    assert_eq!(search::score("Chrome", "", "Chr"), Some(1));
    assert_eq!(search::score("Google Chrome", "", "Chrome"), Some(2));
    assert_eq!(search::score("Visual Studio Code", "", "vsc"), Some(3));
    assert_eq!(search::score("项目管理工具", "", "项目工具"), Some(3));
    assert_eq!(search::score("Chrome", "", "Chome"), Some(3));
    assert_eq!(search::score("Chrome", "", "Chrone"), Some(4));
    assert_eq!(search::score("Chrome", "", "Chromee"), Some(4));
    assert_eq!(
        search::score("Editor", "C:\\Windows\\Notepad.exe", "notepad"),
        Some(5)
    );
    assert_eq!(search::score("Chrome", "", "Excel"), None);
    assert_eq!(search::score("Chrome", "", ""), None);
    assert_eq!(search::score("Chrome", "", "   "), None);

    // NFKC normalization
    assert_eq!(search::score("VSCode", "", "ＶＳCode"), Some(0));

    // Pinyin matching (same tier 3 as subsequence)
    assert_eq!(search::score("微信", "", "微信"), Some(0));
    assert_eq!(search::score("微信电脑版", "", "微信"), Some(1));
    assert_eq!(search::score("我的微信", "", "微信"), Some(2));
    assert_eq!(search::score("微信", "", "wx"), Some(3));
    assert_eq!(search::score("微信", "", "weixin"), Some(3));
    assert_eq!(search::score("网易云音乐", "", "wyyy"), Some(3));
    assert_eq!(search::score("记事本", "", "jishi"), Some(3));
    assert_eq!(search::score("记事本", "", "jsb"), Some(3));

    // Multi-token + prepared query reuse
    let prepared = search::prepare("微 x");
    assert_eq!(search::score_prepared("微信", "", &prepared), Some(3));
    assert_eq!(
        search::score("Notepad", "C:\\Windows\\notepad.exe", "notepad windows"),
        Some(5)
    );
    assert_eq!(
        search::score("Alpha", "C:\\Tools\\Alpha.exe", "alpha missing"),
        None
    );
}

#[test]
fn motion_durations_and_easing() {
    assert_eq!(motion::duration_ms("Off", true, 200.0), 0.0);
    assert_eq!(motion::duration_ms("Balanced", false, 200.0), 0.0);
    assert_eq!(motion::duration_ms("Fast", true, 200.0), 140.0);
    assert_eq!(motion::duration_ms("Balanced", true, 200.0), 200.0);
    assert_eq!(motion::duration_ms("Smooth", true, 200.0), 300.0);
    assert_eq!(
        motion::duration_ms("Optimized", true, 200.0),
        motion::duration_ms(AnimationMode::Smooth, true, 200.0)
    );

    assert_eq!(motion::easing("Off"), Easing::Linear);
    assert_eq!(motion::easing("Fast"), Easing::Linear);
    assert_eq!(motion::easing("Balanced"), Easing::CubicOut);
    assert_eq!(motion::easing("Smooth"), Easing::QuinticOut);
    assert_eq!(motion::easing("Optimized"), Easing::QuinticOut);

    assert_eq!(Easing::Linear.ease(0.5), 0.5);
    assert!((Easing::CubicOut.ease(0.5) - 0.875).abs() < 1e-6);
    assert!((Easing::QuinticOut.ease(0.5) - 0.96875).abs() < 1e-6);
    assert_eq!(Easing::CubicOut.ease(-1.0), 0.0);
    assert_eq!(Easing::QuinticOut.ease(2.0), 1.0);
    assert_eq!(Easing::CubicOut.ease(f32::NAN), 0.0);
}

#[test]
fn i18n_language_switching() {
    let _guard = I18N_TEST_LOCK.lock().unwrap();

    i18n::set_language("zh-CN");
    assert_eq!(i18n::language(), "zh-CN");
    assert_eq!(i18n::t("偏好设置"), "偏好设置");

    i18n::set_language("en-US");
    assert_eq!(i18n::language(), "en-US");
    assert_eq!(i18n::t("偏好设置"), "Settings");
    assert_eq!(i18n::t("搜索应用"), "Search apps");
    assert_eq!(i18n::t("不存在的词条"), "不存在的词条");

    i18n::set_language("anything-else");
    assert_eq!(i18n::language(), "zh-CN");
    assert_eq!(i18n::t("偏好设置"), "偏好设置");
}

#[test]
fn theme_presets_resolve_and_parse_color() {
    let presets = theme::presets();
    assert_eq!(presets.len(), 6);
    assert_eq!(
        presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        vec!["云白", "午夜", "海盐", "苔绿", "暮紫", "蔷薇"]
    );

    let mut cfg = LauncherConfig {
        theme: "System".to_string(),
        ..Default::default()
    };
    assert_eq!(theme::global(&cfg, false).name, "云白");
    assert_eq!(theme::global(&cfg, true).name, "午夜");

    let mut global = presets[0].clone();
    global.material = "Frosted".to_string();
    global.icon_effects.insert(
        "plugin:compat.effects:glass".to_string(),
        config::IconEffectOptions {
            strength: 0.7,
            ..Default::default()
        },
    );
    cfg.global_theme = Some(global.clone());

    let mut cat = AppCategory::new("Work");
    let mut local = global.clone();
    local.override_colors = true;
    local.override_material = Some(false);
    local.material = "Solid".to_string();
    local.surface = "#112233".to_string();
    local.override_icons = true;
    local
        .icon_effects
        .get_mut("plugin:compat.effects:glass")
        .unwrap()
        .strength = 0.2;
    local.override_background = false;
    local.background_path = Some("ignored.png".to_string());
    local.source_version = Some("99.0".to_string());
    cat.theme_override = Some(local);

    let resolved = theme::resolve(&cfg, Some(&cat), false);
    assert_eq!(resolved.surface, "#112233");
    assert_eq!(
        resolved.material, "Frosted",
        "OverrideMaterial=false keeps global material"
    );
    assert_eq!(
        resolved.background_path, None,
        "OverrideBackground=false keeps global background"
    );
    assert_eq!(
        resolved.icon_effects["plugin:compat.effects:glass"].strength,
        0.2
    );
    assert_eq!(resolved.source_version.as_deref(), Some("99.0"));
    assert_eq!(
        theme::resolve(&cfg, None, false).icon_effects["plugin:compat.effects:glass"].strength,
        0.7
    );

    // Legacy OverrideMaterial == None inherits OverrideColors == true
    cat.theme_override.as_mut().unwrap().override_material = None;
    let resolved_legacy = theme::resolve(&cfg, Some(&cat), false);
    assert_eq!(resolved_legacy.material, "Solid");

    // OverrideBackground = true overrides background_path and background_dim
    {
        let ov = cat.theme_override.as_mut().unwrap();
        ov.override_background = true;
        ov.background_path = Some("D:\\bg\\custom.jpg".to_string());
        ov.background_dim = 0.6;
        ov.source_version = Some("1.0.0".to_string());
    }
    let resolved_bg = theme::resolve(&cfg, Some(&cat), false);
    assert_eq!(
        resolved_bg.background_path.as_deref(),
        Some("D:\\bg\\custom.jpg")
    );
    assert!((resolved_bg.background_dim - 0.6).abs() < 1e-9);
    assert_eq!(resolved_bg.source_version, None);

    assert_eq!(
        theme::parse_color("#2E6D99", "#000000"),
        [0x2E, 0x6D, 0x99, 0xFF]
    );
    assert_eq!(
        theme::parse_color("#50000000", "#FFFFFF"),
        [0x00, 0x00, 0x00, 0x50]
    );
    assert_eq!(
        theme::parse_color("#8F00", "#FFFFFF"),
        [0xFF, 0x00, 0x00, 0x88]
    );
    assert_eq!(
        theme::parse_color("bad", "#123456"),
        [0x12, 0x34, 0x56, 0xFF]
    );
    assert_eq!(theme::parse_color("bad", "also-bad"), [255, 255, 255, 255]);
    assert_eq!(theme::glass_surface_color(&global)[3], 179);
}

#[test]
fn import_same_target_duplicate_message_and_category_selection() {
    let dir = temp_dir("import");
    let _guard = TempDirGuard(dir.clone());

    // URL parsing & canonicalization
    let url_a = dir.join("site_a.url");
    let url_b = dir.join("site_b.url");
    fs::write(
        &url_a,
        "\u{FEFF}[InternetShortcut]\r\nURL=HTTPS://Example.COM/Docs\r\n",
    )
    .unwrap();
    fs::write(&url_b, "[InternetShortcut]\nURL=https://example.com/Docs\n").unwrap();
    assert!(import::same_target(
        Some(&url_a.to_string_lossy()),
        Some(&url_b.to_string_lossy())
    ));
    assert!(import::same_target(
        Some(&url_a.to_string_lossy()),
        Some("https://example.com/Docs")
    ));
    assert!(!import::same_target(
        Some(&url_a.to_string_lossy()),
        Some("https://example.com/docs")
    ));

    // Windows path case-insensitivity
    assert!(import::same_target(
        Some(r"C:\Windows\System32\notepad.exe"),
        Some(r"c:\windows\system32\NOTEPAD.EXE")
    ));
    assert!(!import::same_target(None, Some(r"C:\a.exe")));

    // .lnk byte comparison (<= 4 MiB)
    let lnk1 = dir.join("a.lnk");
    let lnk2 = dir.join("b.lnk");
    let lnk3 = dir.join("c.lnk");
    fs::write(&lnk1, b"LNK_PAYLOAD_123").unwrap();
    fs::write(&lnk2, b"LNK_PAYLOAD_123").unwrap();
    fs::write(&lnk3, b"LNK_PAYLOAD_999").unwrap();
    assert!(import::same_target(
        Some(&lnk1.to_string_lossy()),
        Some(&lnk2.to_string_lossy())
    ));
    assert!(!import::same_target(
        Some(&lnk1.to_string_lossy()),
        Some(&lnk3.to_string_lossy())
    ));

    let oversz_a = dir.join("big_a.lnk");
    let oversz_b = dir.join("big_b.lnk");
    let oversized = vec![0x55u8; (import::MAX_LNK_BYTES as usize) + 1];
    fs::write(&oversz_a, &oversized).unwrap();
    fs::write(&oversz_b, &oversized).unwrap();
    assert!(!import::same_target(
        Some(&oversz_a.to_string_lossy()),
        Some(&oversz_b.to_string_lossy())
    ));

    // Import category selection & duplicate toast text
    let mut cfg = LauncherConfig::default();
    let idx_un = import::resolve_import_category_index(&mut cfg, None);
    assert_eq!(cfg.categories[idx_un].name, "未分类");
    assert!(!entries::should_show_category_tab(
        &cfg,
        &cfg.categories[idx_un]
    ));

    let mut item_un = AppItem::new("Notepad");
    item_un.path = Some(r"C:\Windows\System32\notepad.exe".to_string());
    assert!(entries::insert_entry_at(
        &mut cfg,
        idx_un,
        AppEntry::App(item_un),
        None,
        None
    ));

    let mut work = AppCategory::new("工作");
    let work_id = work.id.clone();
    let mut item_work = AppItem::new("Calc");
    item_work.path = Some(r"C:\Windows\System32\calc.exe".to_string());
    work.entries.push(AppEntry::App(item_work));
    cfg.categories.push(work);

    assert!(entries::should_show_category_tab(&cfg, &cfg.categories[0]));
    assert_eq!(
        import::resolve_import_category_index(&mut cfg, Some(&work_id)),
        1
    );

    let _guard_i18n = I18N_TEST_LOCK.lock().unwrap();
    i18n::set_language("zh-CN");
    assert_eq!(
        import::duplicate_message(&cfg, r"c:\windows\system32\notepad.exe").as_deref(),
        Some("“Notepad”已存在")
    );
    assert_eq!(
        import::duplicate_message(&cfg, r"C:\Windows\System32\calc.exe").as_deref(),
        Some("“Calc”已存在\n所在分类：工作")
    );
    assert!(import::duplicate_message(&cfg, r"C:\Windows\System32\cmd.exe").is_none());
}

#[test]
fn search_apps_order_limit_and_entry_mutations() {
    let mut cfg = LauncherConfig::default();
    let mut c1 = AppCategory::new("常用");
    let c1_id = c1.id.clone();

    let mut folder = AppFolder::new("办公");
    let mut f1 = AppItem::new("记事本");
    f1.path = Some(r"C:\Windows\System32\notepad.exe".to_string());
    let mut f2 = AppItem::new("写字板");
    f2.path = Some(r"C:\Program Files\wordpad.exe".to_string());
    folder.items.push(f1.clone());
    folder.items.push(f2.clone());
    let folder_id = folder.id.clone();

    let mut a1 = AppItem::new("记事本增强版");
    a1.path = Some(r"C:\Tools\npp.exe".to_string());
    let mut a2 = AppItem::new("我的记事本");
    a2.path = Some(r"C:\Tools\mynote.exe".to_string());
    let mut a3 = AppItem::new("MyNote");
    a3.path = Some(r"C:\Apps\note\notepad.exe".to_string());

    c1.entries.push(AppEntry::App(a2.clone()));
    c1.entries.push(AppEntry::Folder(folder));
    c1.entries.push(AppEntry::App(a1.clone()));
    c1.entries.push(AppEntry::App(a3.clone()));
    cfg.categories.push(c1);
    entries::normalize_order(&mut cfg);

    // Search scores: exact "记事本" (0) < prefix "记事本增强版" (1) < contains "我的记事本" (2) < path "MyNote" (5)
    let res = search::search_apps(&cfg, "记事本", 30);
    let names: Vec<&str> = res.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, vec!["记事本", "记事本增强版", "我的记事本"]);

    // Tie-break preserves original traversal order, capped at limit
    let mut c2 = AppCategory::new("更多");
    for i in 0..35 {
        let mut item = AppItem::new(format!("AppItem{i:02}"));
        item.path = Some(format!(r"C:\Apps\app{i}.exe"));
        c2.entries.push(AppEntry::App(item));
    }
    cfg.categories.push(c2);
    let limited = search::search_apps(&cfg, "AppItem", 30);
    assert_eq!(limited.len(), 30);
    assert_eq!(limited[0].name, "AppItem00");
    assert_eq!(limited[29].name, "AppItem29");

    // Rename & dissolve folder & delete category
    assert!(entries::rename_entry(&mut cfg, &folder_id, "办公套件"));
    assert_eq!(cfg.categories[0].entries[1].name(), Some("办公套件"));
    assert!(entries::dissolve_folder(&mut cfg, &folder_id));
    assert_eq!(cfg.categories[0].entries[1].id(), Some(f1.id.as_str()));
    assert_eq!(cfg.categories[0].entries[2].id(), Some(f2.id.as_str()));
    assert!(entries::delete_category(&mut cfg, &c1_id));
    assert_eq!(cfg.categories.len(), 1);
    assert!(!cfg.global_order.contains(&a2.id));
}

#[test]
fn merge_into_new_folder_replaces_target_and_collapses_origin() {
    let mut cfg = LauncherConfig::default();

    let mut a1 = AppItem::new("Alpha");
    a1.path = Some(r"C:\Apps\alpha.exe".to_string());
    let mut a2 = AppItem::new("Beta");
    a2.path = Some(r"C:\Apps\beta.exe".to_string());
    let mut dup_target = AppItem::new("BetaDup");
    dup_target.path = Some(r"c:\apps\BETA.EXE".to_string());

    let mut f_left = AppItem::new("Gamma");
    f_left.path = Some(r"C:\Apps\gamma.exe".to_string());
    let mut f_right = AppItem::new("Delta");
    f_right.path = Some(r"C:\Apps\delta.exe".to_string());
    let mut origin_folder = AppFolder::new("Pair");
    origin_folder.items.push(f_left.clone());
    origin_folder.items.push(f_right.clone());

    let unknown_val = serde_json::json!({
        "kind": "future_widget",
        "Id": "widget-slot-1",
        "Title": "Clock"
    });

    let mut cat_a = AppCategory::new("Main");
    cat_a.entries.push(AppEntry::App(a1.clone()));
    cat_a.entries.push(AppEntry::Unknown(unknown_val));
    cat_a.entries.push(AppEntry::App(a2.clone()));
    cat_a.entries.push(AppEntry::App(dup_target.clone()));
    cat_a.entries.push(AppEntry::Folder(origin_folder.clone()));
    cfg.categories.push(cat_a);

    let mut cross = AppItem::new("Cross");
    cross.path = Some(r"C:\Apps\cross.exe".to_string());
    let mut cat_b = AppCategory::new("Other");
    cat_b.entries.push(AppEntry::App(cross.clone()));
    cfg.categories.push(cat_b);

    entries::normalize_order(&mut cfg);
    let initial_global = cfg.global_order.clone();
    assert_eq!(
        initial_global,
        vec![
            a1.id.clone(),
            "widget-slot-1".to_string(),
            a2.id.clone(),
            dup_target.id.clone(),
            origin_folder.id.clone(),
            cross.id.clone(),
        ]
    );

    // Reject self-merge, folder-merge, and duplicate-path merge atomically.
    assert!(entries::merge_into_new_folder(&mut cfg, &a1.id, &a1.id).is_none());
    assert!(entries::merge_into_new_folder(&mut cfg, &origin_folder.id, &a2.id).is_none());
    assert!(entries::merge_into_new_folder(&mut cfg, &a2.id, &origin_folder.id).is_none());
    assert!(entries::merge_into_new_folder(&mut cfg, &dup_target.id, &a2.id).is_none());
    assert_eq!(cfg.global_order, initial_global);

    // Merge a1 (before Unknown & target) onto a2 -> folder "<target> 等" with [a2, a1] replaces a2!
    let merged = entries::merge_into_new_folder(&mut cfg, &a1.id, &a2.id).unwrap();
    assert!(merged.collapsed.is_empty());
    assert_eq!(cfg.categories[0].entries.len(), 4);
    assert!(matches!(cfg.categories[0].entries[0], AppEntry::Unknown(_)));
    let new_folder = cfg.categories[0].entries[1].as_folder().unwrap();
    assert_eq!(new_folder.id, merged.folder_id);
    assert_eq!(new_folder.name, "Beta 等");
    assert_eq!(
        new_folder
            .items
            .iter()
            .map(|i| i.id.as_str())
            .collect::<Vec<_>>(),
        vec![a2.id.as_str(), a1.id.as_str()]
    );
    assert_eq!(
        cfg.global_order,
        vec![
            "widget-slot-1".to_string(),
            merged.folder_id.clone(),
            dup_target.id.clone(),
            origin_folder.id.clone(),
            cross.id.clone(),
        ]
    );

    // Dragging f_left out of 2-item origin_folder and merging onto cross in cat_b collapses origin_folder!
    let cross_merged = entries::merge_into_new_folder(&mut cfg, &f_left.id, &cross.id).unwrap();
    assert_eq!(
        cross_merged.collapsed,
        vec![Collapsed {
            folder_id: origin_folder.id.clone(),
            remaining_item_id: f_right.id.clone(),
        }]
    );
    let cross_folder = cfg.categories[1].entries[0].as_folder().unwrap();
    assert_eq!(cross_folder.name, "Cross 等");
    assert_eq!(
        cross_folder
            .items
            .iter()
            .map(|i| i.id.as_str())
            .collect::<Vec<_>>(),
        vec![cross.id.as_str(), f_left.id.as_str()]
    );
    assert_eq!(cfg.categories[0].entries[3].id(), Some(f_right.id.as_str()));
    assert!(cfg.global_order.contains(&f_right.id));
    assert!(!cfg.global_order.contains(&origin_folder.id));

    // insert_item_into_folder rejects duplicate path and inserts at requested index
    let mut dup_child = AppItem::new("DupGamma");
    dup_child.path = Some(r"c:\apps\gamma.exe".to_string());
    assert!(!entries::insert_item_into_folder(
        &mut cfg,
        &cross_merged.folder_id,
        dup_child,
        0
    ));
    let mut fresh = AppItem::new("Epsilon");
    fresh.path = Some(r"C:\Apps\epsilon.exe".to_string());
    let fresh_id = fresh.id.clone();
    assert!(entries::insert_item_into_folder(
        &mut cfg,
        &cross_merged.folder_id,
        fresh,
        1
    ));
    let updated = cfg.categories[1].entries[0].as_folder().unwrap();
    assert_eq!(
        updated
            .items
            .iter()
            .map(|i| i.id.as_str())
            .collect::<Vec<_>>(),
        vec![cross.id.as_str(), fresh_id.as_str(), f_left.id.as_str()]
    );
}
