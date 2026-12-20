use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lp_plugins::{CancelToken, ManifestKind, PluginErrorKind, PluginHost, PluginRequest};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn fixture_exe() -> Vec<u8> {
    let name = format!("plugin-fixture{}", std::env::consts::EXE_SUFFIX);
    let current = std::env::current_exe().unwrap();
    let path = current
        .ancestors()
        .skip(1)
        .map(|dir| dir.join(&name))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| panic!("fixture binary {name} not found near {}", current.display()));
    fs::read(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}
const ICON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3H21V21H3Z"/></svg>"#;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "lp_plugins_test_{label}_{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn manifest(id: &str, version: &str, lifetime: &str, extra_permissions: &str) -> String {
    let permissions = if extra_permissions.is_empty() {
        "\"clipboard.write\"".to_string()
    } else {
        format!("\"clipboard.write\",{extra_permissions}")
    };
    format!(
        r#"{{
  "id": "{id}", "name": "Fixture Plugin", "version": "{version}", "apiVersion": 2,
  "author": "LaunchPad tests", "description": "Host integration fixture",
  "runtime": "native", "executable": "fixture.exe", "lifetime": "{lifetime}",
  "icon": "icon.svg", "searchPrefix": "fx", "supportsHotkey": true,
  "hasWindow": true,
  "permissions": [{permissions}],
  "commands": [
    {{"id": "copy", "title": "Copy", "context": false}},
    {{"id": "open", "title": "Open", "context": false}},
    {{"id": "ctx", "title": "Context", "context": true}},
    {{"id": "settings", "title": "Settings", "context": false}},
    {{"id": "info", "title": "Info", "context": false}},
    {{"id": "crash", "title": "Crash", "context": false}},
    {{"id": "big", "title": "Big", "context": false}},
    {{"id": "hang", "title": "Hang", "context": false}},
    {{"id": "wait", "title": "Wait", "context": false}}
  ],
  "settings": [{{"key": "digits", "title": "Digits", "default": "4"}}]
}}"#
    )
}

fn zip_bytes(entries: &[(&str, &[u8], Option<u32>)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data, mode) in entries {
        let mut options = SimpleFileOptions::default();
        if let Some(mode) = mode {
            options = options.unix_permissions(*mode);
        }
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn zip_with_symlink() -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    writer.start_file("plugin.json", options).unwrap();
    writer
        .write_all(manifest("test.fixture", "1.0.0", "call", "").as_bytes())
        .unwrap();
    writer.start_file("icon.svg", options).unwrap();
    writer.write_all(ICON_SVG.as_bytes()).unwrap();
    writer.add_symlink("link.txt", "target", options).unwrap();
    writer.finish().unwrap().into_inner()
}

fn make_package(dir: &Path, filename: &str, manifest_text: &str, with_exe: bool) -> PathBuf {
    let exe_bytes = with_exe.then(fixture_exe);
    let mut entries: Vec<(&str, &[u8], Option<u32>)> = vec![
        ("plugin.json", manifest_text.as_bytes(), None),
        ("icon.svg", ICON_SVG.as_bytes(), None),
    ];
    if let Some(bytes) = exe_bytes.as_deref() {
        entries.push(("fixture.exe", bytes, None));
    }
    let bytes = zip_bytes(&entries);
    let path = dir.join(filename);
    fs::write(&path, bytes).unwrap();
    path
}

fn setup_host(label: &str) -> (TempDir, Arc<PluginHost>) {
    let temp = TempDir::new(label);
    let host = PluginHost::new(&temp.0);
    (temp, host)
}

#[test]
fn install_enable_settings_hotkey_invoke_and_uninstall_keeps_data() {
    let (temp, host) = setup_host("lifecycle");
    let pkg = make_package(
        &temp.0,
        "fixture.qdtplugin",
        &manifest("test.fixture", "1.0.0", "session", ""),
        true,
    );
    let inspected = host.inspect_package(&pkg).unwrap();
    assert_eq!(inspected.id, "test.fixture");
    assert!(!inspected.is_legacy());
    host.install(&pkg).unwrap();

    let listed = host.list();
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].state.enabled);
    host.set_enabled("test.fixture", true).unwrap();
    assert!(host.find("test.fixture").unwrap().state.enabled);

    host.set_setting("test.fixture", "digits", "2").unwrap();
    assert_eq!(
        host.find("test.fixture")
            .unwrap()
            .state
            .settings
            .get("digits")
            .map(String::as_str),
        Some("2")
    );
    assert!(host.set_setting("test.fixture", "unknown", "x").is_err());

    host.set_hotkey("test.fixture", 3, 65).unwrap();
    let st = host.find("test.fixture").unwrap().state;
    assert_eq!((st.hotkey_modifiers, st.hotkey_key), (3, 65));
    assert!(host.set_hotkey("test.fixture", 0, 65).is_err());
    assert!(host.set_hotkey("test.fixture", 3, 0).is_err());
    assert!(host.set_hotkey("test.fixture", 99, 65).is_err());

    // Search request carries settings + language.
    let resp = host
        .invoke("test.fixture", PluginRequest::search("Hello"), None)
        .unwrap();
    assert_eq!(resp.results.len(), 1);
    assert_eq!(resp.results[0].title, "echo:Hello");
    assert_eq!(resp.results[0].description.as_deref(), Some("digits=2"));
    assert_eq!(resp.results[0].value.as_deref(), Some("hello"));
    assert_eq!(resp.results[0].command, "copy");

    let resp = host
        .invoke(
            "test.fixture",
            PluginRequest::execute("copy", Some("36".into()), None),
            None,
        )
        .unwrap();
    assert_eq!(resp.action.as_deref(), Some("clipboard"));
    assert_eq!(resp.value.as_deref(), Some("36"));

    let resp = host
        .invoke(
            "test.fixture",
            PluginRequest::execute("info", None, None),
            None,
        )
        .unwrap();
    let msg = resp.message.unwrap();
    assert!(msg.contains("lang="), "{msg}");
    assert!(msg.contains("theme="), "{msg}");
    assert!(
        msg.contains("test.fixture") && msg.contains("files"),
        "{msg}"
    );

    // Session process stays alive between calls, then closes on disable.
    assert_eq!(host.running_count(), 1);
    host.set_enabled("test.fixture", false).unwrap();
    let err = host
        .invoke("test.fixture", PluginRequest::search("x"), None)
        .unwrap_err();
    assert_eq!(err.kind, PluginErrorKind::Disabled);
    assert_eq!(host.running_count(), 0);

    host.uninstall("test.fixture").unwrap();
    assert!(host.list().is_empty());
    let data_state = host
        .root()
        .join("Data")
        .join("test.fixture")
        .join("state.json");
    assert!(
        data_state.is_file(),
        "uninstall must keep plugin data and settings"
    );
    let saved = fs::read_to_string(&data_state).unwrap();
    assert!(saved.contains("\"Settings\""), "{saved}");
}

#[test]
fn legacy_v1_is_inert_v2_replaces_and_preserves_state() {
    let (temp, host) = setup_host("legacy");
    let v1_manifest = r#"{
  "Id": "sample.calculator", "Name": "Calculator / 计算器", "Version": "1.0.0", "ApiVersion": 1,
  "Executable": "Calculator.exe", "SearchPrefix": "=", "Permissions": ["clipboard.write"],
  "Commands": [{"Id": "copy", "Title": "Help", "Context": false}],
  "Settings": [{"Key": "digits", "Title": "Digits", "Default": "4"}]
}"#;
    let v1_pkg = make_package(&temp.0, "v1.qdtplugin", v1_manifest, false);
    let inspected = host.inspect_package(&v1_pkg).unwrap();
    assert!(inspected.is_legacy());
    host.install(&v1_pkg).unwrap();
    let listed = host.list();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].is_legacy());
    let info = listed[0].legacy_info().unwrap();
    assert_eq!(
        (info.id.as_str(), info.runtime.as_str()),
        ("sample.calculator", "native")
    );
    assert!(!listed[0].state.enabled);
    let err = host.set_enabled("sample.calculator", true).unwrap_err();
    assert!(err.to_string().contains("v1"), "{err}");

    // C#-style state file with preserved unknown fields and enabled state.
    let state_dir = host.root().join("Data").join("sample.calculator");
    fs::create_dir_all(&state_dir).unwrap();
    fs::write(
        state_dir.join("state.json"),
        r#"{"Enabled":true,"Failures":0,"LastError":null,"Errors":["old error"],"Settings":{"digits":"2"},"HotkeyModifiers":3,"HotkeyKey":65,"Sentinel":{"keep":true}}"#,
    )
    .unwrap();
    host.invalidate_cache();

    let v2_manifest = manifest("sample.calculator", "2.0.0", "session", "");
    let v2_pkg = make_package(&temp.0, "v2.qdtplugin", &v2_manifest, true);
    host.install(&v2_pkg).unwrap();
    let listed = host.list();
    assert_eq!(listed.len(), 1);
    assert!(matches!(listed[0].manifest, ManifestKind::V2(_)));
    assert!(listed[0].state.enabled);
    assert_eq!(
        listed[0].state.settings.get("digits").map(String::as_str),
        Some("2")
    );
    assert_eq!(
        (listed[0].state.hotkey_modifiers, listed[0].state.hotkey_key),
        (3, 65)
    );
    assert!(listed[0].state.extra.contains_key("Sentinel"));

    let resp = host
        .invoke("sample.calculator", PluginRequest::search("abc"), None)
        .unwrap();
    assert_eq!(resp.results[0].description.as_deref(), Some("digits=2"));
    let saved = fs::read_to_string(state_dir.join("state.json")).unwrap();
    assert!(
        saved.contains("Sentinel"),
        "unknown state fields must be preserved: {saved}"
    );
}

#[test]
fn same_version_and_upgrade_preserve_state_downgrade_rejected() {
    let (temp, host) = setup_host("versions");
    let pkg1 = make_package(
        &temp.0,
        "v1.qdtplugin",
        &manifest("test.fixture", "1.0.0", "session", ""),
        true,
    );
    host.install(&pkg1).unwrap();
    host.set_enabled("test.fixture", true).unwrap();
    host.set_setting("test.fixture", "digits", "6").unwrap();
    let pkg_same = make_package(
        &temp.0,
        "v1b.qdtplugin",
        &manifest("test.fixture", "1.0.0", "session", ""),
        true,
    );
    host.install(&pkg_same).unwrap();
    let after_same = host.find("test.fixture").unwrap();
    assert!(after_same.state.enabled);
    assert_eq!(
        after_same.state.settings.get("digits").map(String::as_str),
        Some("6")
    );

    let pkg2 = make_package(
        &temp.0,
        "v11.qdtplugin",
        &manifest("test.fixture", "1.1.0", "session", ""),
        true,
    );
    host.install(&pkg2).unwrap();
    let after_up = host.find("test.fixture").unwrap();
    assert_eq!(after_up.version(), "1.1.0");
    assert!(after_up.state.enabled);
    assert_eq!(
        after_up.state.settings.get("digits").map(String::as_str),
        Some("6")
    );

    let pkg_old = make_package(
        &temp.0,
        "v102.qdtplugin",
        &manifest("test.fixture", "1.0.2", "session", ""),
        true,
    );
    let err = host.install(&pkg_old).unwrap_err();
    assert!(err.to_string().contains("不能用旧版本覆盖"), "{err}");
    assert_eq!(host.find("test.fixture").unwrap().version(), "1.1.0");
}

#[test]
fn zip_validation_rejects_traversal_duplicates_symlinks_and_missing_entries() {
    let (temp, host) = setup_host("zip");
    let m = manifest("test.fixture", "1.0.0", "call", "");

    // Path traversal entry.
    let bad = zip_bytes(&[
        ("plugin.json", m.as_bytes(), None),
        ("icon.svg", ICON_SVG.as_bytes(), None),
        ("../evil.txt", b"x", None),
    ]);
    let p = temp.0.join("traversal.qdtplugin");
    fs::write(&p, bad).unwrap();
    assert!(host.inspect_package(&p).is_ok());
    let err = host.install(&p).unwrap_err();
    assert!(err.to_string().contains("Invalid plugin path"), "{err}");
    assert!(!host.root().join("evil.txt").exists());

    // Case-insensitive duplicate entries.
    let dup = zip_bytes(&[
        ("plugin.json", m.as_bytes(), None),
        ("icon.svg", ICON_SVG.as_bytes(), None),
        ("data.txt", b"a", None),
        ("DATA.txt", b"b", None),
    ]);
    let p = temp.0.join("dup.qdtplugin");
    fs::write(&p, dup).unwrap();
    let err = host.install(&p).unwrap_err();
    assert!(err.to_string().contains("Invalid plugin archive"), "{err}");

    // Symlink entry.
    let sym = zip_with_symlink();
    let p = temp.0.join("symlink.qdtplugin");
    fs::write(&p, sym).unwrap();
    let err = host.install(&p).unwrap_err();
    assert!(err.to_string().contains("Invalid plugin archive"), "{err}");

    // Missing executable.
    let missing = make_package(&temp.0, "missing.qdtplugin", &m, false);
    let err = host.install(&missing).unwrap_err();
    assert!(
        err.to_string().contains("Missing or changed plugin entry"),
        "{err}"
    );

    // v1 manifest is detected as legacy, not rejected as invalid.
    let p = make_package(&temp.0, "plain.qdtplugin", &m, true);
    assert!(host.inspect_package(&p).is_ok());
}

#[test]
fn call_lifetime_permissions_failures_timeout_and_auto_disable() {
    let (temp, host) = setup_host("call");
    let pkg = make_package(
        &temp.0,
        "call.qdtplugin",
        &manifest("test.fixture", "1.0.0", "call", "\"context.read\""),
        true,
    );
    host.install(&pkg).unwrap();
    host.set_enabled("test.fixture", true).unwrap();

    let resp = host
        .invoke("test.fixture", PluginRequest::search("xyz"), None)
        .unwrap();
    assert_eq!(resp.results[0].title, "echo:xyz");
    assert_eq!(
        host.running_count(),
        0,
        "call workers exit after each response"
    );

    // contextPath forwarded only with context.read permission.
    let resp = host
        .invoke(
            "test.fixture",
            PluginRequest::execute("ctx", None, Some(r"C:\Windows\notepad.exe".into())),
            None,
        )
        .unwrap();
    assert_eq!(resp.message.as_deref(), Some(r"ctx:C:\Windows\notepad.exe"));

    // Declared command but missing files.open permission -> action rejected and counted as failure.
    let err = host
        .invoke(
            "test.fixture",
            PluginRequest::execute("open", Some(r"C:\Windows".into()), None),
            None,
        )
        .unwrap_err();
    assert!(err.to_string().contains("not permitted"), "{err}");
    let st = host.find("test.fixture").unwrap().state;
    assert_eq!(st.failures, 1);
    assert!(st.enabled);

    // Oversized response counts as failure too and resets on success.
    let err = host
        .invoke(
            "test.fixture",
            PluginRequest::execute("big", None, None),
            None,
        )
        .unwrap_err();
    assert!(err.to_string().contains("too large"), "{err}");
    let resp = host
        .invoke(
            "test.fixture",
            PluginRequest::execute("copy", Some("ok".into()), None),
            None,
        )
        .unwrap();
    assert_eq!(resp.action.as_deref(), Some("clipboard"));
    assert_eq!(host.find("test.fixture").unwrap().state.failures, 0);

    // Three consecutive failures auto-disable.
    let errors_before = host.find("test.fixture").unwrap().state.errors.len();
    for _ in 0..3 {
        let _ = host.invoke(
            "test.fixture",
            PluginRequest::execute("crash", None, None),
            None,
        );
    }
    let st = host.find("test.fixture").unwrap().state;
    assert!(!st.enabled);
    assert_eq!(st.failures, 3);
    assert_eq!(st.errors.len(), errors_before + 3);
    assert!(st.last_error.is_some());
    let err = host
        .invoke("test.fixture", PluginRequest::search("x"), None)
        .unwrap_err();
    assert_eq!(err.kind, PluginErrorKind::Disabled);

    // Re-enable resets failures; timeout is reported as Plugin timed out.
    host.set_enabled("test.fixture", true).unwrap();
    assert_eq!(host.find("test.fixture").unwrap().state.failures, 0);
    let start = Instant::now();
    let err = host
        .invoke(
            "test.fixture",
            PluginRequest::execute("hang", None, None),
            None,
        )
        .unwrap_err();
    assert_eq!(err.kind, PluginErrorKind::Timeout);
    assert!(start.elapsed() >= Duration::from_secs(8));
    let st = host.find("test.fixture").unwrap().state;
    assert_eq!(st.failures, 1);
    assert_eq!(st.last_error.as_deref(), Some("Plugin timed out"));
}

#[test]
fn permission_denied_action_without_permission_and_context_path_stripped() {
    let (temp, host) = setup_host("perms");
    let pkg = make_package(
        &temp.0,
        "call.qdtplugin",
        &manifest("test.fixture", "1.0.0", "call", ""),
        true,
    );
    host.install(&pkg).unwrap();
    host.set_enabled("test.fixture", true).unwrap();
    let err = host
        .invoke(
            "test.fixture",
            PluginRequest::execute("open", Some(r"C:\Windows".into()), None),
            None,
        )
        .unwrap_err();
    assert_eq!(err.kind, PluginErrorKind::Failed);
    let resp = host
        .invoke(
            "test.fixture",
            PluginRequest::execute("ctx", None, Some(r"C:\secret.txt".into())),
            None,
        )
        .unwrap();
    assert_eq!(resp.message.as_deref(), Some("ctx:<none>"));
}

#[test]
fn session_multiple_requests_cancel_previous_search_and_stop_cleans_process() {
    let (temp, host) = setup_host("session");
    let pkg = make_package(
        &temp.0,
        "session.qdtplugin",
        &manifest("test.fixture", "1.0.0", "session", ""),
        true,
    );
    host.install(&pkg).unwrap();
    host.set_enabled("test.fixture", true).unwrap();

    let host_slow = Arc::clone(&host);
    let slow = std::thread::spawn(move || {
        host_slow.invoke("test.fixture", PluginRequest::search("slow"), None)
    });
    std::thread::sleep(Duration::from_millis(200));
    let start = Instant::now();
    let fast = host
        .invoke("test.fixture", PluginRequest::search("fast"), None)
        .unwrap();
    assert!(
        start.elapsed() < Duration::from_millis(1200),
        "new search must not wait for the old one"
    );
    assert_eq!(fast.results[0].title, "echo:fast");
    let slow_result = slow.join().unwrap();
    let err = slow_result.unwrap_err();
    assert_eq!(err.kind, PluginErrorKind::Cancelled);

    // Same session process serves subsequent requests.
    let resp = host
        .invoke("test.fixture", PluginRequest::search("after"), None)
        .unwrap();
    assert_eq!(resp.results[0].title, "echo:after");
    assert_eq!(host.running_count(), 1);

    // Many results (>20) is rejected as invalid response and counted.
    let err = host
        .invoke("test.fixture", PluginRequest::search("many"), None)
        .unwrap_err();
    assert!(err.to_string().contains("Invalid plugin response"), "{err}");

    // Window requests are supported without a timeout.
    let resp = host
        .invoke("test.fixture", PluginRequest::window("Light"), None)
        .unwrap();
    assert_eq!(resp.message.as_deref(), Some("window-closed"));

    // Cancellation token aborts a slow session search.
    let token = CancelToken::new();
    let token_clone = token.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        token_clone.cancel();
    });
    let err = host
        .invoke("test.fixture", PluginRequest::search("slow"), Some(&token))
        .unwrap_err();
    assert_eq!(err.kind, PluginErrorKind::Cancelled);

    // Stopping the host terminates session processes and clears the running count.
    host.stop();
    let start = Instant::now();
    while host.running_count() > 0 && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(host.running_count(), 0);
    let err = host
        .invoke("test.fixture", PluginRequest::search("x"), None)
        .unwrap_err();
    assert_eq!(err.kind, PluginErrorKind::Shutdown);
}

#[test]
fn global_active_process_limit_is_four() {
    let (temp, host) = setup_host("gate");
    let mut packages = Vec::new();
    for i in 0..5 {
        let id = format!("test.gate{i}");
        let m = manifest(&id, "1.0.0", "call", "");
        let pkg = make_package(&temp.0, &format!("g{i}.qdtplugin"), &m, true);
        host.install(&pkg).unwrap();
        host.set_enabled(&id, true).unwrap();
        packages.push(pkg);
    }
    let start = Instant::now();
    let handles: Vec<_> = (0..5)
        .map(|i| {
            let host = Arc::clone(&host);
            std::thread::spawn(move || {
                let id = format!("test.gate{i}");
                host.invoke(&id, PluginRequest::execute("wait", None, None), None)
            })
        })
        .collect();
    let mut max_seen = 0usize;
    while handles.iter().any(|h| !h.is_finished()) {
        max_seen = max_seen.max(host.running_count());
        std::thread::sleep(Duration::from_millis(10));
    }
    for h in handles {
        assert!(h.join().unwrap().is_ok());
    }
    let elapsed = start.elapsed();
    assert!(max_seen <= 4, "at most 4 active processes, saw {max_seen}");
    assert!(
        elapsed >= Duration::from_millis(1050),
        "fifth process must wait for a slot, elapsed {elapsed:?}"
    );
}

#[test]
fn example_calculator_package_search_computes_12x3() {
    // Locates rust/target/plugins/sample.calculator.qdtplugin produced by tools/Build-Plugins.ps1.
    let pkg = std::env::var("LAUNCHPAD_PLUGIN_PACKAGES_DIR")
        .ok()
        .map(PathBuf::from)
        .and_then(|dir| {
            let p = dir.join("sample.calculator.qdtplugin");
            p.is_file().then_some(p)
        })
        .or_else(|| {
            std::env::current_exe()
                .unwrap()
                .ancestors()
                .skip(1)
                .find(|dir| dir.file_name().is_some_and(|n| n == "target"))
                .map(|target| target.join("plugins").join("sample.calculator.qdtplugin"))
                .filter(|p| p.is_file())
        });
    let Some(pkg) = pkg else {
        return;
    };
    let (temp, host) = setup_host("calculator_pkg");
    host.install(&pkg).unwrap();
    host.set_enabled("sample.calculator", true).unwrap();
    host.set_setting("sample.calculator", "digits", "0")
        .unwrap();
    let resp = host
        .invoke("sample.calculator", PluginRequest::search("12*3"), None)
        .unwrap();
    assert_eq!(resp.results.len(), 1);
    assert_eq!(resp.results[0].title, "36");
    assert_eq!(resp.results[0].value.as_deref(), Some("36"));
    let resp = host
        .invoke(
            "sample.calculator",
            PluginRequest::execute("copy", Some("36".to_string()), None),
            None,
        )
        .unwrap();
    assert_eq!(resp.action.as_deref(), Some("clipboard"));
    assert_eq!(resp.value.as_deref(), Some("36"));
    drop(temp);
}
