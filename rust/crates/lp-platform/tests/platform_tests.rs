use std::path::{Path, PathBuf};
use std::time::Duration;

use lp_platform::args::{StartupArgs, is_fully_qualified_windows_path, parse_args};
use lp_platform::launch::resolve_lnk;
use lp_platform::shell_icon;
use lp_platform::single_instance::{
    ADD_COMMAND_PREFIX, InstanceLock, MAX_ADD_LINE_LEN, MAX_PATH_LINE_LEN, PipeCommand, PipeServer,
    acquire_single_instance, forward_command,
};
use lp_platform::window::{
    DipRect, PixelRect, PositionInput, PositionMode, compute_window_position,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};

#[test]
fn pipe_protocol_round_trip_and_validation() {
    assert_eq!(
        PipeCommand::decode(&PipeCommand::ShowMain.encode().expect("encode")),
        Some(PipeCommand::ShowMain)
    );
    assert_eq!(
        PipeCommand::decode(&PipeCommand::ExitForUpdate.encode().expect("encode")),
        Some(PipeCommand::ExitForUpdate)
    );

    let add_path = PathBuf::from(r#"C:\Program Files\My "Quoted" App\测试应用.exe"#);
    let encoded_add = PipeCommand::Add(add_path.clone())
        .encode()
        .expect("encode add");
    assert!(encoded_add.starts_with(ADD_COMMAND_PREFIX));
    assert_eq!(
        PipeCommand::decode(&format!("{encoded_add}\r\n")),
        Some(PipeCommand::Add(add_path))
    );

    for ext in ["qdtbackup", "QDTPLUGIN", "QdtStyleBackup"] {
        let p = PathBuf::from(format!(r"D:\Backups\demo.{ext}"));
        let enc = PipeCommand::OpenAssociated(p.clone())
            .encode()
            .expect("encode assoc");
        assert_eq!(
            PipeCommand::decode(&enc),
            Some(PipeCommand::OpenAssociated(p))
        );
    }

    // Reject illegal paths, bad JSON, relative paths, and oversized lines.
    assert_eq!(PipeCommand::decode(""), None);
    assert_eq!(PipeCommand::decode("LaunchPad.Add:not-json"), None);
    assert_eq!(
        PipeCommand::decode(r#"LaunchPad.Add:"relative\\app.exe""#),
        None
    );
    assert_eq!(
        PipeCommand::decode(r#"LaunchPad.Add:"C:relative.exe""#),
        None
    );
    assert_eq!(
        PipeCommand::decode(r#"LaunchPad.Add:"\\relative_root.exe""#),
        None
    );
    assert_eq!(PipeCommand::decode(r#"LaunchPad.Add:""#), None);
    assert_eq!(PipeCommand::decode(r"relative\backup.qdtbackup"), None);
    assert_eq!(PipeCommand::decode(r"D:\Apps\plain.exe"), None);

    let long_add = format!(
        "{ADD_COMMAND_PREFIX}\"C:\\\\{}\"",
        "a".repeat(MAX_ADD_LINE_LEN + 10)
    );
    assert_eq!(PipeCommand::decode(&long_add), None);

    let long_assoc = format!(r"C:\{}.qdtbackup", "x".repeat(MAX_PATH_LINE_LEN + 5));
    assert_eq!(PipeCommand::decode(&long_assoc), None);
}

#[test]
fn args_parsing_cases() {
    assert_eq!(
        parse_args(&["--autostart"]),
        StartupArgs {
            autostart: true,
            ..Default::default()
        }
    );

    assert_eq!(
        parse_args(&["--add-to-launchpad", r"C:\Windows\notepad.exe"]),
        StartupArgs {
            add_to_launchpad: Some(PathBuf::from(r"C:\Windows\notepad.exe")),
            ..Default::default()
        }
    );

    // Reject relative path for --add-to-launchpad
    assert_eq!(
        parse_args(&["--add-to-launchpad", r"relative\notepad.exe"]),
        StartupArgs::default()
    );

    assert_eq!(
        parse_args(&[r"D:\Themes\ocean.QDTSTYLEBACKUP", "--self-test"]),
        StartupArgs {
            associated_file: Some(PathBuf::from(r"D:\Themes\ocean.QDTSTYLEBACKUP")),
            self_test: true,
            ..Default::default()
        }
    );

    assert!(is_fully_qualified_windows_path(r"C:\Windows\System32"));
    assert!(is_fully_qualified_windows_path(r"\\server\share\file.exe"));
    assert!(!is_fully_qualified_windows_path(r"\root_rel"));
    assert!(!is_fully_qualified_windows_path(r"C:drive_rel.exe"));
    assert!(!is_fully_qualified_windows_path("notepad.exe"));
}

#[test]
fn window_positioning_pure_cases() {
    let primary_dip = DipRect {
        left: 0.0,
        top: 0.0,
        right: 1920.0,
        bottom: 1040.0,
    };
    let vs_dip = DipRect {
        left: -1920.0,
        top: 0.0,
        right: 1920.0,
        bottom: 1080.0,
    };

    // Center at 150% DPI on secondary monitor starting at x=2880 px (1920 DIP)
    let center = compute_window_position(&PositionInput {
        mode: PositionMode::Center,
        window_size_dip: (900.0, 640.0),
        target_work_area_px: PixelRect {
            left: 2880,
            top: 0,
            right: 5760,
            bottom: 1560,
        },
        target_scale: 1.5,
        cursor_px: None,
        last_dip: None,
        virtual_screen_dip: vs_dip,
        primary_work_area_dip: primary_dip,
    });
    assert!((center.left_dip - 2430.0).abs() < 0.01);
    assert!((center.top_dip - 200.0).abs() < 0.01);
    assert_eq!(center.left_px, 3645);
    assert_eq!(center.top_px, 300);

    // Cursor clamped near bottom-right corner at 125% DPI
    let cursor = compute_window_position(&PositionInput {
        mode: PositionMode::Cursor,
        window_size_dip: (900.0, 640.0),
        target_work_area_px: PixelRect {
            left: 0,
            top: 0,
            right: 2400,
            bottom: 1300,
        },
        target_scale: 1.25,
        cursor_px: Some((2390, 1290)),
        last_dip: None,
        virtual_screen_dip: vs_dip,
        primary_work_area_dip: primary_dip,
    });
    // Work area in DIP is 1920 x 1040 -> max_left = 1020, max_top = 400
    assert!((cursor.left_dip - 1020.0).abs() < 0.01);
    assert!((cursor.top_dip - 400.0).abs() < 0.01);

    // Last inside virtual screen
    let last_ok = compute_window_position(&PositionInput {
        mode: PositionMode::Last,
        window_size_dip: (900.0, 640.0),
        target_work_area_px: PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        },
        target_scale: 1.0,
        cursor_px: None,
        last_dip: Some((-1200.0, 100.0)),
        virtual_screen_dip: vs_dip,
        primary_work_area_dip: primary_dip,
    });
    assert!((last_ok.left_dip - (-1200.0)).abs() < 0.01);
    assert!((last_ok.top_dip - 100.0).abs() < 0.01);

    // Last offscreen -> fallback to primary center
    let last_oob = compute_window_position(&PositionInput {
        mode: PositionMode::Last,
        window_size_dip: (900.0, 640.0),
        target_work_area_px: PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        },
        target_scale: 1.0,
        cursor_px: None,
        last_dip: Some((5000.0, 5000.0)),
        virtual_screen_dip: vs_dip,
        primary_work_area_dip: primary_dip,
    });
    assert!((last_oob.left_dip - 510.0).abs() < 0.01);
    assert!((last_oob.top_dip - 200.0).abs() < 0.01);
}

#[test]
fn single_instance_mutex_and_pipe_forwarding() {
    let pid = std::process::id();
    let suffix = format!(
        "{pid}_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let mutex_name = format!("LaunchPad_Test_SingleInstance_{suffix}");
    let pipe_name = format!("LaunchPad.Test.Backup.{suffix}");

    let primary = match acquire_single_instance(&mutex_name).expect("acquire primary") {
        InstanceLock::Primary(guard) => guard,
        InstanceLock::Secondary => panic!("expected primary mutex lock"),
    };

    assert!(matches!(
        acquire_single_instance(&mutex_name).expect("acquire secondary"),
        InstanceLock::Secondary
    ));

    let server = PipeServer::start(&pipe_name, |_| {}).expect("start pipe server");

    forward_command(&pipe_name, &PipeCommand::ShowMain).expect("forward ShowMain");
    assert_eq!(
        server
            .receiver()
            .recv_timeout(Duration::from_secs(3))
            .expect("recv ShowMain"),
        PipeCommand::ShowMain
    );

    let add_cmd = PipeCommand::Add(PathBuf::from(r"C:\Windows\System32\notepad.exe"));
    forward_command(&pipe_name, &add_cmd).expect("forward Add");
    assert_eq!(
        server
            .receiver()
            .recv_timeout(Duration::from_secs(3))
            .expect("recv Add"),
        add_cmd
    );

    let assoc_cmd = PipeCommand::OpenAssociated(PathBuf::from(r"D:\Data\test.qdtbackup"));
    forward_command(&pipe_name, &assoc_cmd).expect("forward OpenAssociated");
    assert_eq!(
        server
            .receiver()
            .recv_timeout(Duration::from_secs(3))
            .expect("recv OpenAssociated"),
        assoc_cmd
    );

    drop(server);
    drop(primary);

    assert!(matches!(
        acquire_single_instance(&mutex_name).expect("re-acquire after drop"),
        InstanceLock::Primary(_)
    ));
}

fn create_test_lnk(lnk_path: &Path, target: &Path, args: &str) {
    let to_wide = |s: &std::ffi::OsStr| -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        s.encode_wide().chain(std::iter::once(0)).collect()
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).expect("ShellLink");
        let target_w = to_wide(target.as_os_str());
        link.SetPath(PCWSTR(target_w.as_ptr())).expect("SetPath");
        let args_w = to_wide(std::ffi::OsStr::new(args));
        link.SetArguments(PCWSTR(args_w.as_ptr()))
            .expect("SetArguments");
        let persist: IPersistFile = link.cast().expect("IPersistFile");
        let lnk_w = to_wide(lnk_path.as_os_str());
        persist
            .Save(PCWSTR(lnk_w.as_ptr()), true)
            .expect("Save lnk");
    }
}

#[test]
fn shell_icon_extracts_notepad_and_lnk_and_skips_folders() {
    let notepad = Path::new(r"C:\Windows\System32\notepad.exe");
    let img = shell_icon::extract(r"C:\Windows\System32\notepad.exe", 48)
        .expect("notepad.exe icon should extract");
    assert!(img.width() > 0 && img.height() > 0);
    assert!(img.pixels().any(|p| p.0[3] > 0));

    let temp_dir = std::env::temp_dir().join(format!("lp_test_icon_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);
    let lnk_path = temp_dir.join("notepad_test.lnk");
    create_test_lnk(&lnk_path, notepad, "--test-arg");

    let lnk_info = resolve_lnk(&lnk_path).expect("resolve_lnk should parse test .lnk");
    assert!(
        lnk_info
            .target
            .to_ascii_lowercase()
            .ends_with("notepad.exe")
    );
    assert_eq!(lnk_info.args.as_deref(), Some("--test-arg"));

    let lnk_img = shell_icon::extract(&lnk_path.to_string_lossy(), 48)
        .expect("temp .lnk icon should extract");
    assert!(lnk_img.width() > 0 && lnk_img.height() > 0);
    assert!(lnk_img.pixels().any(|p| p.0[3] > 0));

    let _ = std::fs::remove_dir_all(&temp_dir);

    assert!(shell_icon::extract("::folder::", 48).is_none());
    assert!(shell_icon::extract(r"C:\Windows", 48).is_none());
    assert!(shell_icon::extract("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", 48).is_none());
    assert!(shell_icon::extract("shell:AppsFolder", 48).is_none());
}

#[test]
fn hotkey_service_lifecycle_smoke() {
    let hk = lp_platform::hotkey::HotkeyService::start().expect("HotkeyService::start");
    // Disabled key (0, 0) must return false without error.
    assert!(!hk.register(lp_platform::hotkey::MAIN_HOTKEY_ID, 0, 0));
    // Attempt Ctrl+Alt+Shift+Pause (0x13); OS or desktop hook may reject in sandbox,
    // so only assert the service handles registration and cleanup cleanly without hanging.
    let _registered = hk.register(lp_platform::hotkey::MAIN_HOTKEY_ID, 0x07, 0x13);
    hk.unregister(lp_platform::hotkey::MAIN_HOTKEY_ID);
    hk.unregister_all();
    assert!(hk.receiver().try_recv().is_err());
    drop(hk);
}

#[test]
fn gamepad_key_tracker_deadzone_shoulders_and_repeat() {
    use lp_platform::gamepad::{GamepadAction, GamepadKeyTracker};

    let mut tracker = GamepadKeyTracker::new();
    // Seed suppresses initial held button / stick direction.
    assert_eq!(tracker.read(0x1000, 0, 0, 100, true), None);
    assert_eq!(tracker.read(0x1000, 0, 0, 400, false), None);
    // Release, then re-press Confirm: fires once and never repeats.
    assert_eq!(tracker.read(0, 0, 0, 420, false), None);
    assert_eq!(
        tracker.read(0x1000, 0, 0, 440, false),
        Some(GamepadAction::Confirm)
    );
    assert_eq!(tracker.read(0x1000, 0, 0, 800, false), None);
    assert_eq!(tracker.read(0, 0, 0, 820, false), None);

    // Deadzone below 10_000 produces None; 11_000 produces Right.
    assert_eq!(tracker.read(0, 9_999, -9_999, 900, false), None);
    assert_eq!(
        tracker.read(0, 11_000, 0, 920, false),
        Some(GamepadAction::Right)
    );
    // No repeat before 250ms, then initial repeat at >= +250ms, subsequent at +75ms.
    assert_eq!(tracker.read(0, 11_000, 0, 1_169, false), None);
    assert_eq!(
        tracker.read(0, 11_000, 0, 1_170, false),
        Some(GamepadAction::Right)
    );
    assert_eq!(tracker.read(0, 11_000, 0, 1_244, false), None);
    assert_eq!(
        tracker.read(0, 11_000, 0, 1_245, false),
        Some(GamepadAction::Right)
    );

    // i16::MIN stick extrema must not overflow negation/abs.
    assert_eq!(
        GamepadKeyTracker::decode(0, i16::MIN, 0),
        Some(GamepadAction::Left)
    );
    assert_eq!(
        GamepadKeyTracker::decode(0, 0, i16::MIN),
        Some(GamepadAction::Down)
    );

    // Shoulder / Start / Back / X / Y mappings.
    assert_eq!(
        GamepadKeyTracker::decode(0x0100, 0, 0),
        Some(GamepadAction::CategoryPrev)
    );
    assert_eq!(
        GamepadKeyTracker::decode(0x0200, 0, 0),
        Some(GamepadAction::CategoryNext)
    );
    assert_eq!(
        GamepadKeyTracker::decode(0x4000, 0, 0),
        Some(GamepadAction::Menu)
    );
    assert_eq!(
        GamepadKeyTracker::decode(0x8000, 0, 0),
        Some(GamepadAction::Search)
    );
    assert_eq!(
        GamepadKeyTracker::decode(0x0010, 0, 0),
        Some(GamepadAction::Settings)
    );
    assert_eq!(
        GamepadKeyTracker::decode(0x2000, 0, 0),
        Some(GamepadAction::Back)
    );
    assert_eq!(
        GamepadKeyTracker::decode(0x0020, 0, 0),
        Some(GamepadAction::Back)
    );
}

#[test]
fn import_fs_handles_url_lnk_directory_and_custom_icon() {
    use lp_platform::import_fs::{import_custom_icon, import_path_to_app_item};
    use lp_platform::launch::double_click_time_ms;

    assert!(double_click_time_ms() >= 100);

    let root = std::env::temp_dir().join(format!("lp_test_import_{}", std::process::id()));
    let data_dir = root.join("data");
    let src_dir = root.join("src");
    let sample_folder = src_dir.join("MyFolder");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&sample_folder).expect("create temp dirs");

    // Directory import preserves folder name and normalized path.
    let dir_item =
        import_path_to_app_item(&sample_folder, &data_dir, false).expect("import directory");
    assert_eq!(dir_item.name, "MyFolder");
    assert!(
        dir_item
            .path
            .as_deref()
            .is_some_and(|p| p.ends_with("MyFolder"))
    );

    // .url import extracts URL and extracts & preserves icon PNG under data/Icons/url-<hash>.png.
    let url_file = src_dir.join("NotepadLink.url");
    std::fs::write(
        &url_file,
        "[InternetShortcut]\r\nURL=https://example.com/docs\r\nIconFile=C:\\Windows\\System32\\notepad.exe\r\nIconIndex=0\r\n",
    )
    .expect("write .url");
    let url_item = import_path_to_app_item(&url_file, &data_dir, false).expect("import .url");
    assert_eq!(url_item.name, "NotepadLink");
    assert_eq!(url_item.path.as_deref(), Some("https://example.com/docs"));
    let preserved = url_item
        .custom_icon_path
        .as_ref()
        .expect("preserved url icon");
    assert!(Path::new(preserved).exists());
    assert!(preserved.replace('/', "\\").contains("\\Icons\\url-"));

    // .lnk import copies shortcut into <data_dir>\Shortcuts\<SHA256>.lnk.
    let lnk_file = src_dir.join("Notepad.lnk");
    create_test_lnk(
        &lnk_file,
        Path::new(r"C:\Windows\System32\notepad.exe"),
        "--foo",
    );
    let lnk_item = import_path_to_app_item(&lnk_file, &data_dir, false).expect("import .lnk");
    assert_eq!(lnk_item.name, "Notepad");
    let copied_lnk = lnk_item.path.as_ref().expect("lnk path");
    assert!(Path::new(copied_lnk).exists());
    assert!(copied_lnk.replace('/', "\\").contains("\\Shortcuts\\"));
    assert!(copied_lnk.ends_with(".lnk"));

    // Custom icon import validates image and copies into <data_dir>\Icons\<uuid>.png.
    let png_src = src_dir.join("tiny.png");
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]));
    img.save(&png_src).expect("save tiny.png");
    let imported_icon = import_custom_icon(&png_src, &data_dir).expect("import_custom_icon");
    assert!(Path::new(&imported_icon).exists());
    assert!(imported_icon.ends_with(".png"));

    // Invalid image rejects cleanly without writing garbage.
    let bad_src = src_dir.join("not_an_image.png");
    std::fs::write(&bad_src, b"not a valid png").expect("write bad file");
    assert!(import_custom_icon(&bad_src, &data_dir).is_err());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn startup_xml_command_and_matcher_behave_like_csharp() {
    use lp_platform::args::{ConfigureStartupArgs, ConfigureStartupMode, parse_configure_startup};
    use lp_platform::startup::{
        build_configure_arguments, build_run_command, build_task_xml, run_configuration_helper,
        task_name_for_sid, task_xml_matches,
    };

    assert_eq!(parse_configure_startup(&["--autostart"]), None);
    assert_eq!(
        parse_configure_startup(&["--configure-startup"]),
        Some(Err(1))
    );
    assert_eq!(
        parse_configure_startup(&["--configure-startup", "bogus", "S-1-5-21-1"]),
        Some(Err(1))
    );
    assert_eq!(
        parse_configure_startup(&["--configure-startup", "administrator", "S-1-5-21-1"]),
        Some(Ok(ConfigureStartupArgs {
            mode: ConfigureStartupMode::Administrator,
            user_sid: "S-1-5-21-1".to_string(),
        }))
    );

    // Mirrors C# Tests/StartupRegistration/Program.cs assertions (including spaces & '&' in path)
    let exe = Path::new(r"C:\Apps & Tools\LaunchPad\LaunchPad.exe");
    let sid = "S-1-5-21-100-200-300-1001";
    assert_eq!(
        task_name_for_sid(sid),
        "LaunchPad-Startup-S-1-5-21-100-200-300-1001"
    );
    assert_eq!(
        build_run_command(exe),
        r#""C:\Apps & Tools\LaunchPad\LaunchPad.exe" --autostart"#
    );
    assert_eq!(
        build_configure_arguments(true, true, sid),
        format!("--configure-startup administrator {sid}")
    );
    assert_eq!(
        build_configure_arguments(true, false, sid),
        format!("--configure-startup standard {sid}")
    );
    assert_eq!(
        build_configure_arguments(false, true, sid),
        format!("--configure-startup disabled {sid}")
    );

    let expected_admin = build_task_xml(exe, sid, true);
    assert!(expected_admin.contains("<RunLevel>HighestAvailable</RunLevel>"));
    assert!(expected_admin.contains("<LogonType>InteractiveToken</LogonType>"));
    assert!(expected_admin.contains("<Delay>PT0S</Delay>"));
    assert!(
        expected_admin.contains("<RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>")
    );
    assert!(
        expected_admin.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>")
    );
    assert!(expected_admin.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"));
    assert!(expected_admin.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
    assert!(
        expected_admin.contains("<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>")
    );
    assert!(expected_admin.contains("<Arguments>--autostart</Arguments>"));
    assert!(
        expected_admin.contains(r"<Command>C:\Apps &amp; Tools\LaunchPad\LaunchPad.exe</Command>")
    );
    assert!(
        expected_admin
            .contains(r"<WorkingDirectory>C:\Apps &amp; Tools\LaunchPad</WorkingDirectory>")
    );
    assert!(task_xml_matches(&expected_admin, &expected_admin));

    let normalized_scheduler_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n{}",
        expected_admin.replace(
            "<Settings>",
            "<Settings>\n    <Hidden>false</Hidden>\n    <AllowStartOnDemand>true</AllowStartOnDemand>"
        )
    );
    assert!(task_xml_matches(&normalized_scheduler_xml, &expected_admin));

    let expected_std = build_task_xml(exe, sid, false);
    assert!(expected_std.contains("<RunLevel>LeastPrivilege</RunLevel>"));
    assert!(!task_xml_matches(&expected_std, &expected_admin));
    assert!(!task_xml_matches(&expected_admin, &expected_std));

    let relocated = build_task_xml(Path::new(r"C:\Other\LaunchPad.exe"), sid, true);
    assert!(!task_xml_matches(&relocated, &expected_admin));

    // Helper rejects unknown mode (1) and different account SID (2) before any system changes.
    assert_eq!(
        run_configuration_helper(&["--configure-startup", "arbitrary", sid]),
        Some(1)
    );
    assert_eq!(
        run_configuration_helper(&["--configure-startup", "administrator", "S-1-0-0"]),
        Some(2)
    );
}

#[test]
fn explorer_and_file_association_specs_and_ico_header() {
    use lp_platform::explorer::{
        build_explorer_context_entries, build_file_association_entries, is_launchpad_executable,
    };
    use lp_platform::file_icons::{AssocIconKind, build_icon_bytes};
    use lp_platform::window::compute_popup_position_pure;

    let exe = Path::new(r"C:\Apps\LaunchPad\launchpad.exe");
    assert!(is_launchpad_executable(exe));
    assert!(!is_launchpad_executable(Path::new(r"C:\Apps\dotnet.exe")));
    assert!(build_explorer_context_entries(Path::new(r"C:\Apps\dotnet.exe"), "Add").is_empty());

    let ctx_entries = build_explorer_context_entries(exe, "添加到 LaunchPad");
    assert_eq!(ctx_entries.len(), 12);
    assert!(ctx_entries.iter().any(|e| {
        e.subkey == r"Software\Classes\*\shell\LaunchPad.Add\command"
            && e.value == r#""C:\Apps\LaunchPad\launchpad.exe" --add-to-launchpad "%1""#
    }));
    assert!(ctx_entries.iter().any(|e| {
        e.subkey == r"Software\Classes\Drive\shell\LaunchPad.Add"
            && e.value_name == "MultiSelectModel"
            && e.value == "Single"
    }));

    let icons = [
        (
            AssocIconKind::Backup,
            PathBuf::from(r"C:\Icons\Backup-v1.ico"),
        ),
        (
            AssocIconKind::Plugin,
            PathBuf::from(r"C:\Icons\Plugin-v1.ico"),
        ),
        (
            AssocIconKind::Theme,
            PathBuf::from(r"C:\Icons\Theme-v1.ico"),
        ),
    ];
    let assoc_entries = build_file_association_entries(exe, &icons);
    assert!(build_file_association_entries(Path::new(r"C:\Apps\dotnet.exe"), &icons).is_empty());
    assert_eq!(assoc_entries.len(), 12);
    assert!(
        assoc_entries.iter().any(|e| {
            e.subkey == r"Software\Classes\.qdtbackup" && e.value == "LaunchPad.Backup"
        })
    );
    assert!(assoc_entries.iter().any(|e| {
        e.subkey == r"Software\Classes\LaunchPad.Plugin\DefaultIcon"
            && e.value == r#""C:\Icons\Plugin-v1.ico",0"#
    }));

    let ico = build_icon_bytes(AssocIconKind::Theme).expect("build theme ico");
    assert_eq!(&ico[0..6], &[0, 0, 1, 0, 7, 0]);
    let first_offset = u32::from_le_bytes([ico[18], ico[19], ico[20], ico[21]]) as usize;
    assert_eq!(&ico[first_offset..first_offset + 8], b"\x89PNG\r\n\x1a\n");

    let popup = compute_popup_position_pure(
        (1850, 1020),
        (170.0, 140.0),
        PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        },
        1.0,
    );
    assert!((popup.left_dip - 1680.0).abs() < 0.01);
    assert!((popup.top_dip - 874.0).abs() < 0.01);
}
