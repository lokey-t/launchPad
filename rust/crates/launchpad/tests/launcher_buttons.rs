#![cfg(windows)]

use launchpad::app::{AppBootstrap, AppRunner, UserEvent};
use lp_core::config::LauncherConfig;
use lp_platform::args::StartupArgs;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};
use winit::event_loop::EventLoop;
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::platform::windows::EventLoopBuilderExtWindows;

fn own_window(class: PCWSTR, title: PCWSTR) -> Option<HWND> {
    let mut after = None;
    loop {
        // SAFETY: Callers supply a static UTF-16 string or null. Never send to another process.
        unsafe {
            let hwnd = FindWindowExW(None, after, class, title).ok()?;
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
            if pid == std::process::id() {
                return Some(hwnd);
            }
            after = Some(hwnd);
        }
    }
}

fn post(hwnd: HWND, msg: u32, wp: usize, lp: isize) {
    // SAFETY: Only posts value messages to our own test windows.
    unsafe { PostMessageW(Some(hwnd), msg, WPARAM(wp), LPARAM(lp)).expect("post") }
}

#[test]
#[ignore = "requires Explorer, an interactive desktop and isolated LAUNCHPAD_* directories"]
fn system_buttons_toggle_the_same_window() -> anyhow::Result<()> {
    assert!(lp_platform::startup::registration_disabled());
    for key in [
        "LAUNCHPAD_DATA_DIR",
        "LAUNCHPAD_LOCAL_DIR",
        "LAUNCHPAD_PLUGIN_PACKAGES_DIR",
    ] {
        assert!(
            std::env::var_os(key).is_some_and(|s| !s.is_empty()),
            "{key}"
        );
    }
    let mut events = EventLoop::<UserEvent>::with_user_event()
        .with_any_thread(true)
        .build()?;
    let config_path = lp_platform::paths::data_dir().join("button-test.json");
    let boot = AppBootstrap {
        config: LauncherConfig {
            show_floating_button: true,
            floating_button_position: Some([120, 160]),
            position: "Last".into(),
            last_left: Some(111.),
            last_top: Some(115.),
            // On a shared desktop another app can legitimately dismiss the launcher
            // during a check. Exercise focus loss separately on an idle desktop.
            hide_on_focus_lost: std::env::var_os("LAUNCHPAD_TEST_HIDE_ON_BLUR").is_some(),
            hotkey_modifiers: 7,
            hotkey_key: 119,
            ..Default::default()
        },
        config_path: config_path.clone(),
        save_blocked: false,
        args: StartupArgs {
            autostart: true,
            ..Default::default()
        },
        pipe_name: format!("LaunchPad.ButtonTest.{}", std::process::id()),
        startup_instant: Instant::now(),
        assets_ico: include_bytes!("../../../../Assets/app.ico"),
    };
    let mut runner = AppRunner::new(boot, events.create_proxy());
    let mut pump = |ms| {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            events.pump_app_events(Some(Duration::from_millis(16)), &mut runner);
            assert_eq!(runner.take_fatal_error(), None);
        }
    };
    pump(700);
    let main = own_window(PCWSTR::null(), w!("LaunchPad")).expect("main");
    let button = own_window(PCWSTR::null(), w!("LaunchPad Button")).expect("floating button");
    let tray = own_window(w!("tray_icon_app"), PCWSTR::null()).expect("tray");
    // SAFETY: Query styles on the three live test windows.
    unsafe {
        assert_ne!(
            GetWindowLongW(main, GWL_EXSTYLE) as u32 & WS_EX_APPWINDOW.0,
            0
        );
        assert_ne!(GetWindowLongW(main, GWL_STYLE) as u32 & WS_MINIMIZEBOX.0, 0);
        assert_ne!(
            GetWindowLongW(button, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0,
            0
        );
    }
    let check = |label: &str, minimized: bool| {
        // SAFETY: Both handles belong to the test runner.
        unsafe {
            assert!(IsWindowVisible(main).as_bool());
            assert!(IsWindowVisible(button).as_bool());
            assert_eq!(IsIconic(main).as_bool(), minimized, "{label}");
        }
        println!("{label} passed");
    };
    check("start minimized", true);
    for (cmd, name, minimized) in [
        (SC_RESTORE, "restore", false),
        (SC_MINIMIZE, "minimize", true),
    ] {
        post(main, WM_SYSCOMMAND, cmd as usize, 0);
        pump(450);
        check(name, minimized);
        if !minimized && let Some(dir) = std::env::var_os("LAUNCHPAD_SELF_TEST_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir)?;
            lp_platform::window::WindowHandle::from_raw_hwnd(button.0 as isize)
                .capture_screen_region_png(&dir.join("floating-button.png"))?;
        }
    }
    let click = || {
        post(button, WM_LBUTTONDOWN, 1, 0x000c000c);
        post(button, WM_LBUTTONUP, 0, 0x000c000c);
    };
    for minimized in [false, true] {
        click();
        pump(450);
        check("floating", minimized);
    }
    for minimized in [false, true] {
        // tray-icon 0.28 callback message from Shell_NotifyIcon.
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            post(tray, 6002, 0, msg as isize);
        }
        pump(450);
        check("tray", minimized);
    }
    click();
    pump(60);
    click();
    pump(40);
    click();
    pump(450);
    check("rapid reversal", false);
    post(main, WM_CLOSE, 0, 0);
    pump(500);
    check("close to background", true);
    post(button, WM_CLOSE, 0, 0);
    pump(600);
    assert!(own_window(PCWSTR::null(), w!("LaunchPad Button")).is_none());
    let saved = lp_core::config::from_json(&std::fs::read_to_string(config_path)?)?;
    assert!(!saved.show_floating_button);
    assert_eq!(saved.floating_button_position, Some([120, 160]));
    assert!(saved.last_left.is_some_and(|x| (x - 111.).abs() < 2.));
    Ok(())
}
