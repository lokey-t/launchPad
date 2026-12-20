use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{Pos2, Rect, Vec2};

use super::geometry::{edge_scroll_x, edge_scroll_y};
use super::*;
use crate::grid::compute_grid_layout;

fn make_meta(items: &[(&str, &str, bool, usize)]) -> HashMap<String, DragEntryMeta> {
    items
        .iter()
        .map(|(id, name, is_folder, cnt)| {
            (
                (*id).to_string(),
                DragEntryMeta {
                    id: (*id).to_string(),
                    name: (*name).to_string(),
                    is_folder: *is_folder,
                    folder_item_count: *cnt,
                },
            )
        })
        .collect()
}

fn base_snapshot(item_count: usize, active_cat: Option<&str>) -> DragSnapshot {
    let grid_vp = Rect::from_min_size(Pos2::new(20.0, 60.0), Vec2::new(860.0, 520.0));
    let layout = compute_grid_layout(grid_vp.width(), item_count, 82.0, 112.0);
    let tabs = vec![
        DragTabRect {
            category_id: None,
            name: "全部".to_string(),
            rect: Rect::from_min_size(Pos2::new(20.0, 14.0), Vec2::new(60.0, 28.0)),
        },
        DragTabRect {
            category_id: Some("cat_a".to_string()),
            name: "常用".to_string(),
            rect: Rect::from_min_size(Pos2::new(86.0, 14.0), Vec2::new(72.0, 28.0)),
        },
        DragTabRect {
            category_id: Some("cat_b".to_string()),
            name: "开发".to_string(),
            rect: Rect::from_min_size(Pos2::new(164.0, 14.0), Vec2::new(72.0, 28.0)),
        },
    ];
    DragSnapshot {
        active_category_id: active_cat.map(str::to_string),
        category_hover_seconds: 1.5,
        folder_hover_seconds: 1.2,
        strip_rect: Some(Rect::from_min_size(
            Pos2::new(20.0, 10.0),
            Vec2::new(400.0, 34.0),
        )),
        tabs,
        grid: Some(DragGridSnapshot {
            viewport: grid_vp,
            origin: Pos2::new(40.0, 60.0),
            layout,
        }),
        folder: None,
        icon_box_size: 64.0,
    }
}

#[test]
fn category_tab_direct_drop_and_dwell_switch() {
    let t0 = Instant::now();
    let meta = make_meta(&[("a1", "App1", false, 0), ("a2", "App2", false, 0)]);
    let snap = base_snapshot(2, Some("cat_a"));
    let mut session = DragSession::new_grid_drag(
        "a1".into(),
        false,
        Pos2::new(80.0, 100.0),
        Rect::from_min_size(Pos2::new(40.0, 60.0), Vec2::new(82.0, 112.0)),
        vec!["a1".into(), "a2".into()],
        meta,
        t0,
    );

    // Hover specific category tab "cat_b" -> immediate valid CategoryEnd drop target, plus flash prompt.
    let tab_b_pos = Pos2::new(200.0, 28.0);
    let out1 = session.update(tab_b_pos, t0 + Duration::from_millis(50), &snap);
    assert_eq!(
        out1.drop_target,
        Some(DropTarget::CategoryEnd {
            category_id: "cat_b".into()
        })
    );
    assert!(out1.actions.iter().any(
        |a| matches!(a, DragAction::FlashStatus(s) if s.contains("1.5") && s.contains("开发"))
    ));
    // Placeholder removed from grid while hovering tab.
    assert_eq!(session.grid_preview_order(), &["a2".to_string()]);

    // Dwell >= 1.5s triggers SwitchCategory("cat_b") + status confirmation.
    let out2 = session.tick(t0 + Duration::from_millis(1600), &snap);
    assert!(
        out2.actions
            .contains(&DragAction::SwitchCategory(Some("cat_b".into())))
    );
    assert!(
        out2.actions
            .iter()
            .any(|a| matches!(a, DragAction::FlashStatus(s) if s.contains("已切换分类")))
    );

    // Hover "全部" tab -> NO direct drop target, starts dwell to switch to "全部".
    let tab_all_pos = Pos2::new(50.0, 28.0);
    let out3 = session.update(tab_all_pos, t0 + Duration::from_millis(1700), &snap);
    assert_eq!(out3.drop_target, None);
}

#[test]
fn folder_hover_opens_and_dragging_folder_cannot_enter_folder() {
    let t0 = Instant::now();
    let meta = make_meta(&[
        ("a1", "App1", false, 0),
        ("f1", "Tools", true, 3),
        ("f2", "Other", true, 2),
    ]);
    let snap = base_snapshot(3, Some("cat_a"));

    // Dragging an App onto folder f1's center (slot 1: x in [122..204], center 163).
    let mut app_drag = DragSession::new_grid_drag(
        "a1".into(),
        false,
        Pos2::new(80.0, 100.0),
        Rect::from_min_size(Pos2::new(40.0, 60.0), Vec2::new(82.0, 112.0)),
        vec!["a1".into(), "f1".into(), "f2".into()],
        meta.clone(),
        t0,
    );
    let f1_center = Pos2::new(40.0 + 82.0 + 41.0, 100.0);
    let out1 = app_drag.update(f1_center, t0 + Duration::from_millis(50), &snap);
    assert_eq!(
        out1.drop_target,
        Some(DropTarget::IntoFolder {
            folder_id: "f1".into(),
            index: 3
        })
    );
    assert!(
        !out1
            .actions
            .iter()
            .any(|a| matches!(a, DragAction::OpenFolder { .. }))
    );

    // After 1.2s dwell -> OpenFolder emitted!
    let out2 = app_drag.tick(t0 + Duration::from_millis(1300), &snap);
    assert!(
        out2.actions
            .iter()
            .any(|a| matches!(a, DragAction::OpenFolder { folder_id, .. } if folder_id == "f1"))
    );
    assert!(
        out2.actions
            .iter()
            .any(|a| matches!(a, DragAction::FlashStatus(s) if s.contains("文件夹已展开")))
    );

    // Dragging a Folder onto another Folder -> NOT allowed into folder!
    let mut folder_drag = DragSession::new_grid_drag(
        "f2".into(),
        true,
        Pos2::new(240.0, 100.0),
        Rect::from_min_size(Pos2::new(204.0, 60.0), Vec2::new(82.0, 112.0)),
        vec!["a1".into(), "f1".into(), "f2".into()],
        meta,
        t0,
    );
    let out_folder = folder_drag.update(f1_center, t0 + Duration::from_millis(1500), &snap);
    assert!(!matches!(
        out_folder.drop_target,
        Some(DropTarget::IntoFolder { .. })
    ));
    assert!(
        !out_folder
            .actions
            .iter()
            .any(|a| matches!(a, DragAction::OpenFolder { .. }))
    );

    // Dragging a Folder into an ALREADY open folder -> drop_target is None!
    let mut open_snap = snap;
    open_snap.folder = Some(DragFolderSnapshot {
        folder_id: "f1".into(),
        is_closing: false,
        is_morphing: false,
        card_rect: Rect::from_min_size(Pos2::new(300.0, 150.0), Vec2::new(240.0, 260.0)),
        scroll_rect: Rect::from_min_size(Pos2::new(318.0, 200.0), Vec2::new(204.0, 190.0)),
        content_origin: Pos2::new(334.0, 200.0),
        columns: 2,
        cell_size: Vec2::new(86.0, 104.0),
        tile_size: Vec2::new(78.0, 96.0),
    });
    let out_inside = folder_drag.update(
        Pos2::new(360.0, 230.0),
        t0 + Duration::from_millis(1600),
        &open_snap,
    );
    assert_eq!(out_inside.drop_target, None);
}

#[test]
fn app_merge_400ms_and_zone_toggle() {
    let t0 = Instant::now();
    let meta = make_meta(&[
        ("a1", "App1", false, 0),
        ("a2", "App2", false, 0),
        ("a3", "App3", false, 0),
    ]);
    let snap = base_snapshot(3, Some("cat_a"));
    let mut session = DragSession::new_grid_drag(
        "a1".into(),
        false,
        Pos2::new(80.0, 100.0),
        Rect::from_min_size(Pos2::new(40.0, 60.0), Vec2::new(82.0, 112.0)),
        vec!["a1".into(), "a2".into(), "a3".into()],
        meta,
        t0,
    );

    // Hover outer edge of a2 first -> triggers reorder preview, not merge.
    let a2_left_edge = Pos2::new(40.0 + 82.0 + 8.0, 100.0);
    let out_edge = session.update(a2_left_edge, t0 + Duration::from_millis(50), &snap);
    assert_eq!(out_edge.merge_target_id, None);

    // Move into center merge zone of a2 (slot 1: left=122, center=163).
    let a2_center = Pos2::new(40.0 + 82.0 + 41.0, 100.0);
    let out_early = session.update(a2_center, t0 + Duration::from_millis(100), &snap);
    assert_eq!(out_early.merge_target_id, None);

    // At 350ms after entering center (450ms total, only 350ms in center) -> still not merged!
    let out_350 = session.tick(t0 + Duration::from_millis(450), &snap);
    assert_eq!(out_350.merge_target_id, None);

    // At 420ms in center (520ms total) -> enters MergeNewFolder!
    let out_merge = session.tick(t0 + Duration::from_millis(520), &snap);
    assert_eq!(out_merge.merge_target_id.as_deref(), Some("a2"));
    assert_eq!(
        out_merge.drop_target,
        Some(DropTarget::MergeNewFolder {
            target_item_id: "a2".into()
        })
    );

    // Move out to outer right edge of a2 -> cancels merge immediately and restores reorder preview!
    let a2_right_edge = Pos2::new(40.0 + 82.0 + 76.0, 100.0);
    let out_left = session.update(a2_right_edge, t0 + Duration::from_millis(580), &snap);
    assert_eq!(out_left.merge_target_id, None);
    assert!(matches!(
        out_left.drop_target,
        Some(DropTarget::GridSlot { .. })
    ));
}

#[test]
fn entering_then_leaving_folder_card_triggers_close() {
    let t0 = Instant::now();
    let meta = make_meta(&[("a1", "App1", false, 0), ("f1", "Folder", true, 2)]);
    let mut snap = base_snapshot(2, Some("cat_a"));
    snap.folder = Some(DragFolderSnapshot {
        folder_id: "f1".into(),
        is_closing: false,
        is_morphing: false,
        card_rect: Rect::from_min_size(Pos2::new(300.0, 150.0), Vec2::new(240.0, 260.0)),
        scroll_rect: Rect::from_min_size(Pos2::new(318.0, 200.0), Vec2::new(204.0, 190.0)),
        content_origin: Pos2::new(334.0, 200.0),
        columns: 2,
        cell_size: Vec2::new(86.0, 104.0),
        tile_size: Vec2::new(78.0, 96.0),
    });
    let mut session = DragSession::new_grid_drag(
        "a1".into(),
        false,
        Pos2::new(80.0, 100.0),
        Rect::from_min_size(Pos2::new(40.0, 60.0), Vec2::new(82.0, 112.0)),
        vec!["a1".into(), "f1".into()],
        meta,
        t0,
    );
    session.on_folder_opened("f1".into(), vec!["x1".into(), "x2".into()]);

    // Outside folder card BEFORE entering -> does NOT trigger CloseFolder!
    let out_before = session.update(
        Pos2::new(160.0, 100.0),
        t0 + Duration::from_millis(50),
        &snap,
    );
    assert!(!out_before.actions.contains(&DragAction::CloseFolder));

    // Move INSIDE folder card -> valid IntoFolder with live preview insertion.
    let out_in = session.update(
        Pos2::new(350.0, 230.0),
        t0 + Duration::from_millis(100),
        &snap,
    );
    assert!(matches!(
        out_in.drop_target,
        Some(DropTarget::IntoFolder { .. })
    ));
    assert_eq!(session.folder_preview_order().len(), 3);

    // Move OUTSIDE folder card AFTER entering -> triggers CloseFolder & resets preview!
    let out_exit = session.update(
        Pos2::new(200.0, 230.0),
        t0 + Duration::from_millis(150),
        &snap,
    );
    assert!(out_exit.actions.contains(&DragAction::CloseFolder));
    assert_eq!(
        session.folder_preview_order(),
        &["x1".to_string(), "x2".to_string()]
    );
}

#[test]
fn edge_auto_scroll_amounts_and_framerate_normalization() {
    let t0 = Instant::now();
    let meta = make_meta(&[("a1", "App1", false, 0)]);
    let snap = base_snapshot(1, Some("cat_a"));
    let mut session = DragSession::new_grid_drag(
        "a1".into(),
        false,
        Pos2::new(80.0, 100.0),
        Rect::from_min_size(Pos2::new(40.0, 60.0), Vec2::new(82.0, 112.0)),
        vec!["a1".into()],
        meta,
        t0,
    );

    // Top 28px of grid viewport (top=60 -> y=70 is inside top 28px) at 60Hz (16.6667ms)
    let out_top = session.update(
        Pos2::new(100.0, 70.0),
        t0 + Duration::from_micros(16667),
        &snap,
    );
    assert!((out_top.grid_scroll_delta + 12.0).abs() < 0.2);

    // Bottom 28px of grid viewport (bottom=580 -> y=570) at 120Hz (8.333ms) -> ~6px
    let out_bottom = session.update(
        Pos2::new(100.0, 570.0),
        t0 + Duration::from_micros(16667 + 8333),
        &snap,
    );
    assert!((out_bottom.grid_scroll_delta - 6.0).abs() < 0.2);

    // Category strip left/right 22px edge
    let out_cat = session.update(
        Pos2::new(28.0, 28.0),
        t0 + Duration::from_micros(16667 + 8333 + 16667),
        &snap,
    );
    assert!((out_cat.category_scroll_delta + 8.0).abs() < 0.2);
}

#[test]
fn all_view_global_to_category_index_conversion() {
    let global = vec![
        "c1_a".into(),
        "c2_x".into(),
        "c1_b".into(),
        "c2_y".into(),
        "c1_c".into(),
    ];
    let c1 = vec!["c1_a".into(), "c1_b".into(), "c1_c".into()];
    assert_eq!(compute_all_view_category_index(&global, &c1, 0), 0);
    assert_eq!(compute_all_view_category_index(&global, &c1, 2), 1);
    assert_eq!(compute_all_view_category_index(&global, &c1, 3), 2);
    assert_eq!(compute_all_view_category_index(&global, &c1, 5), 3);
}

#[test]
fn folder_internal_reorder_and_promote_out_of_card() {
    let t0 = Instant::now();
    let meta = make_meta(&[
        ("x1", "X1", false, 0),
        ("x2", "X2", false, 0),
        ("x3", "X3", false, 0),
        ("f1", "Folder", true, 3),
        ("g1", "GridApp", false, 0),
    ]);
    let mut snap = base_snapshot(2, Some("cat_a"));
    snap.folder = Some(DragFolderSnapshot {
        folder_id: "f1".into(),
        is_closing: false,
        is_morphing: false,
        card_rect: Rect::from_min_size(Pos2::new(300.0, 150.0), Vec2::new(240.0, 260.0)),
        scroll_rect: Rect::from_min_size(Pos2::new(318.0, 200.0), Vec2::new(204.0, 190.0)),
        content_origin: Pos2::new(334.0, 200.0),
        columns: 2,
        cell_size: Vec2::new(86.0, 104.0),
        tile_size: Vec2::new(78.0, 96.0),
    });

    let mut session = DragSession::new_folder_drag(
        "x1".into(),
        "f1".into(),
        Pos2::new(360.0, 230.0),
        Rect::from_min_size(Pos2::new(338.0, 204.0), Vec2::new(78.0, 96.0)),
        vec!["x1".into(), "x2".into(), "x3".into()],
        vec!["f1".into(), "g1".into()],
        meta,
        t0,
    );

    // Move x1 onto row 1 col 0 (index 1 after removing x1) -> ["x2", "x1", "x3"].
    let out_mid = session.update(
        Pos2::new(360.0, 330.0),
        t0 + Duration::from_millis(40),
        &snap,
    );
    assert_eq!(
        session.folder_preview_order(),
        &["x2".to_string(), "x1".to_string(), "x3".to_string()]
    );
    assert_eq!(
        out_mid.drop_target,
        Some(DropTarget::IntoFolder {
            folder_id: "f1".into(),
            index: 2
        })
    );

    // Move x1 onto row 1 col 1 (past x3) inside FolderCard -> reorders folder preview!
    let out_reorder = session.update(
        Pos2::new(430.0, 330.0),
        t0 + Duration::from_millis(45),
        &snap,
    );
    assert_eq!(
        session.folder_preview_order(),
        &["x2".to_string(), "x3".to_string(), "x1".to_string()]
    );
    assert_eq!(
        out_reorder.drop_target,
        Some(DropTarget::IntoFolder {
            folder_id: "f1".into(),
            index: 3
        })
    );

    // Drag out of FolderCard -> promotes to InternalGrid & emits CloseFolder!
    snap.folder.as_mut().unwrap().is_closing = true;
    let out_promote = session.update(
        Pos2::new(150.0, 100.0),
        t0 + Duration::from_millis(80),
        &snap,
    );
    assert!(matches!(
        session.source(),
        DragSource::InternalGrid {
            entry_id,
            origin_folder_id: Some(fid),
            ..
        } if entry_id == "x1" && fid == "f1"
    ));
    assert!(out_promote.actions.contains(&DragAction::CloseFolder));
    assert!(
        out_promote
            .actions
            .iter()
            .any(|a| matches!(a, DragAction::PromoteToMainGrid { .. }))
    );
    assert!(matches!(
        out_promote.drop_target,
        Some(DropTarget::GridSlot { .. })
    ));
}

#[test]
fn external_mode_allows_category_switch_and_folder_open_without_app_merge() {
    let t0 = Instant::now();
    let meta = make_meta(&[("a1", "App1", false, 0), ("f1", "Folder", true, 2)]);
    let snap = base_snapshot(2, Some("cat_a"));
    let mut session = DragSession::new_external_drag(
        Pos2::new(80.0, 100.0),
        vec!["a1".into(), "f1".into()],
        None,
        meta,
        t0,
    );

    // Hover over app a1's center for 500ms -> NEVER creates MergeNewFolder!
    let a1_center = Pos2::new(40.0 + 41.0, 100.0);
    let _ = session.update(a1_center, t0 + Duration::from_millis(50), &snap);
    let out_app = session.tick(t0 + Duration::from_millis(600), &snap);
    assert_eq!(out_app.merge_target_id, None);
    assert!(!matches!(
        out_app.drop_target,
        Some(DropTarget::MergeNewFolder { .. })
    ));
    assert!(matches!(
        out_app.drop_target,
        Some(DropTarget::GridSlot { .. })
    ));

    // Hover over folder f1's center -> sets IntoFolder & opens folder after FolderHoverSeconds!
    let f1_center = Pos2::new(40.0 + 82.0 + 41.0, 100.0);
    let _ = session.update(f1_center, t0 + Duration::from_millis(650), &snap);
    let out_folder = session.tick(t0 + Duration::from_millis(1950), &snap);
    assert!(
        out_folder
            .actions
            .iter()
            .any(|a| matches!(a, DragAction::OpenFolder { folder_id, .. } if folder_id == "f1"))
    );

    // Hover category tab cat_b -> switches category after CategoryHoverSeconds!
    let _ = session.update(
        Pos2::new(200.0, 28.0),
        t0 + Duration::from_millis(2000),
        &snap,
    );
    let out_cat = session.tick(t0 + Duration::from_millis(3600), &snap);
    assert!(
        out_cat
            .actions
            .contains(&DragAction::SwitchCategory(Some("cat_b".into())))
    );
}

#[test]
fn motion_trackers_interpolate_and_clamp_cleanly() {
    let t0 = Instant::now();
    let mut tracker = TileMotionTracker::default();
    tracker.begin_frame();
    let p0 = tracker.resolve_pos("a", Pos2::new(0.0, 0.0), "Balanced", true, t0);
    assert_eq!(p0, Pos2::new(0.0, 0.0));
    tracker.end_frame();

    tracker.begin_frame();
    let p1 = tracker.resolve_pos(
        "a",
        Pos2::new(100.0, 0.0),
        "Balanced",
        true,
        t0 + Duration::from_millis(16),
    );
    assert_eq!(p1, Pos2::new(0.0, 0.0));
    assert!(tracker.is_animating());
    tracker.end_frame();

    tracker.begin_frame();
    let p_mid = tracker.resolve_pos(
        "a",
        Pos2::new(100.0, 0.0),
        "Balanced",
        true,
        t0 + Duration::from_millis(116),
    );
    assert!(p_mid.x > 50.0 && p_mid.x < 100.0);
    tracker.end_frame();

    tracker.begin_frame();
    let p_end = tracker.resolve_pos(
        "a",
        Pos2::new(100.0, 0.0),
        "Balanced",
        true,
        t0 + Duration::from_millis(250),
    );
    assert_eq!(p_end, Pos2::new(100.0, 0.0));
    assert!(!tracker.is_animating());
    tracker.end_frame();

    let mut morph = MergeMorphState::default();
    morph.set_target(Some(("t1", "Target")), "Balanced", true, t0);
    assert!(morph.step(t0 + Duration::from_millis(100)));
    assert!(morph.preview_scale > 0.65 && morph.preview_scale < 1.0);
    assert!(morph.target_app_opacity < 1.0 && morph.target_app_opacity > 0.0);
    assert!(!morph.step(t0 + Duration::from_millis(250)));
    assert!((morph.preview_scale - 1.0).abs() < 1e-4);

    let mut collapse =
        FolderCollapseMotion::start("rem".into(), "Balanced", true, t0).expect("motion");
    assert!(collapse.step(t0 + Duration::from_millis(100)));
    assert!(collapse.incoming_scale > 0.55 && collapse.incoming_scale < 1.0);
    assert!(collapse.outgoing_scale < 1.0 && collapse.outgoing_scale > 0.65);
    assert!(!collapse.step(t0 + Duration::from_millis(250)));
    assert!((collapse.incoming_scale - 1.0).abs() < 1e-4);
}

#[test]
fn arrival_into_folder_and_edge_scroll_and_drag_reset_behave_as_specified() {
    let t0 = Instant::now();
    let meta = make_meta(&[("a", "AppA", false, 0), ("b", "AppB", false, 0)]);
    let origin_rect = Rect::from_min_size(Pos2::new(40.0, 60.0), Vec2::new(82.0, 112.0));
    let mut session = DragSession::new_grid_drag(
        "a".into(),
        false,
        Pos2::new(80.0, 100.0),
        origin_rect,
        vec!["a".into(), "b".into()],
        meta,
        t0,
    );
    let snap = base_snapshot(2, Some("cat_a"));
    // Trigger reorder preview before cancelling (moving cursor past tile b center).
    let out_move = session.update(
        Pos2::new(40.0 + 82.0 + 80.0, 100.0),
        t0 + Duration::from_millis(30),
        &snap,
    );
    assert_eq!(
        out_move.drop_target,
        Some(DropTarget::GridSlot { index: 2 })
    );
    assert_eq!(
        session.grid_preview_order(),
        &["b".to_string(), "a".to_string()]
    );
    // Dragging back onto original slot restores preview order cleanly (`into_category` adjusts prev < 1 -> 0).
    let out_back = session.update(
        Pos2::new(50.0, 100.0),
        t0 + Duration::from_millis(60),
        &snap,
    );
    assert_eq!(
        out_back.drop_target,
        Some(DropTarget::GridSlot { index: 1 })
    );
    assert_eq!(
        session.grid_preview_order(),
        &["a".to_string(), "b".to_string()]
    );

    // Shrink-into-folder arrival scales 1.0 -> 0.24 and fades after 0.25*duration.
    let mut arrival = DragArrivalMotion::start(
        "a".into(),
        Pos2::new(100.0, 100.0),
        Pos2::new(220.0, 140.0),
        true,
        "Balanced",
        true,
        t0,
    )
    .expect("arrival");
    assert!(arrival.step(t0 + Duration::from_millis(50)));
    assert!((arrival.current_opacity - 1.0).abs() < 1e-4);
    assert!(arrival.current_scale < 1.0 && arrival.current_scale > 0.24);
    assert!(arrival.step(t0 + Duration::from_millis(160)));
    assert!(arrival.current_opacity < 1.0 && arrival.current_opacity > 0.0);
    assert!(!arrival.step(t0 + Duration::from_millis(260)));
    assert!((arrival.current_opacity - 0.0).abs() < 1e-4);
    assert!((arrival.current_scale - 0.24).abs() < 1e-4);

    // Edge scroll triggers within 28px grid / 28px category bounds.
    let g = Rect::from_min_max(Pos2::new(0.0, 50.0), Pos2::new(400.0, 350.0));
    assert!(edge_scroll_y(60.0, g, 1.0) < 0.0);
    assert!(edge_scroll_y(340.0, g, 1.0) > 0.0);
    assert_eq!(edge_scroll_y(200.0, g, 1.0), 0.0);
    let s = Rect::from_min_max(Pos2::new(20.0, 0.0), Pos2::new(220.0, 32.0));
    assert!(edge_scroll_x(30.0, s, 1.0) < 0.0);
    assert!(edge_scroll_x(210.0, s, 1.0) > 0.0);
    assert_eq!(edge_scroll_x(100.0, s, 1.0), 0.0);
}
