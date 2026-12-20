use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use lp_core::config::{AppCategory, AppEntry, AppFolder, AppItem, LauncherConfig};
use lp_plugins::{
    PluginHost,
    pages::{Event, PageSession, ResourceError, origin},
};
use serde_json::{Value, json};
use zip::{ZipWriter, write::SimpleFileOptions};

const ID: &str = "launchpad.category-desk";
const LIST: &str = r#"{"type":"files.list","requestId":"list"}"#;
const READ: &str = r#"{"type":"files.read","requestId":"read","id":"doc"}"#;

struct Fixture {
    page: PageSession,
    config: LauncherConfig,
    host: Arc<PluginHost>,
    wake: mpsc::Receiver<()>,
    dir: PathBuf,
}

fn item(id: &str, path: &Path) -> AppItem {
    let mut item = AppItem::new(id);
    item.id = id.to_owned();
    item.path = Some(path.display().to_string());
    item
}

impl Fixture {
    fn new(read: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("lp-m7-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let package = dir.join("desk.qdtplugin");
        let mut archive = ZipWriter::new(fs::File::create(&package).unwrap());
        let example =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/categorydesk");
        for name in ["plugin.json", "index.html", "icon.svg"] {
            archive
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            let mut bytes = fs::read(example.join(name)).unwrap();
            if name == "plugin.json" && !read {
                let mut manifest: Value = serde_json::from_slice(&bytes).unwrap();
                manifest["permissions"] = json!([]);
                bytes = serde_json::to_vec(&manifest).unwrap();
            }
            archive.write_all(&bytes).unwrap();
        }
        drop(archive.finish().unwrap());
        let host = PluginHost::new(&dir);
        host.install(&package).unwrap();
        let mut category = AppCategory::new("工作");
        category.id = "work".into();
        category.plugin_page = Some(format!("plugin:{ID}:desk"));
        assert!(PageSession::open(host.clone(), &category, || {}).is_none());
        host.set_enabled(ID, true).unwrap();
        let file = dir.join("example.txt");
        fs::write(&file, b"abcdefg").unwrap();
        let mut group = AppFolder::new("group");
        group.id = "folder".into();
        group.items.push(item("doc", &file));
        category.entries = vec![
            AppEntry::Folder(group),
            AppEntry::Unknown(json!({"Id":"future"})),
            AppEntry::App(item("dir", &dir)),
            AppEntry::App(item("gone", &dir.join("missing"))),
        ];
        let mut other = AppCategory::new("other");
        other.entries.push(AppEntry::App(item("other", &file)));
        let (tx, wake) = mpsc::channel();
        let page = PageSession::open(host.clone(), &category, move || {
            let _ = tx.send(());
        })
        .unwrap();
        let config = LauncherConfig {
            categories: vec![category, other],
            ..Default::default()
        };
        Self {
            page,
            config,
            host,
            wake,
            dir,
        }
    }

    fn send(&mut self, body: &str) -> Option<Event> {
        self.page
            .message(&self.config, &self.page.entry_url(), body, Instant::now())
    }

    fn wait(&self) {
        self.wake.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    fn next(&mut self) -> Event {
        self.wait();
        self.page.poll(&self.config).unwrap()
    }

    fn ask(&mut self, body: &str) -> Value {
        message(self.send(body).unwrap_or_else(|| self.next()))
    }
}

fn message(event: Event) -> Value {
    let Event::Message(data) = event else {
        panic!("expected message")
    };
    assert_eq!(data["type"], "files.result");
    data
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.host.stop();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn csharp_storage_origin_context_and_ready_throttle() {
    let mut f = Fixture::new(true);
    let url = f.page.entry_url();
    assert_eq!(
        f.page.origin(),
        "https://p70328f4418ce6c5d5c28e1422aa2269a.launchpad.invalid"
    );
    assert_ne!(origin(ID, "elsewhere"), f.page.origin());
    assert_ne!(origin("other", "work"), f.page.origin());
    let context = f
        .page
        .context(&f.config, [800., 600.], false, false)
        .unwrap();
    assert_eq!(context["category"], json!({"id":"work","name":"工作"}));
    assert_eq!(context["apiVersion"], 2);
    assert_eq!(context["motion"], false);
    assert_eq!(context["capabilities"]["categoryFilesRead"], true);
    assert!(!context.to_string().contains("example.txt"));
    let ready = r#"{"type":"ready"}"#;
    let t = Instant::now();
    assert!(
        f.page
            .message(&f.config, "https://other.invalid/", ready, t)
            .is_none()
    );
    assert!(
        f.page
            .message(&f.config, &url, &format!("{ready}{}", " ".repeat(2049)), t)
            .is_none()
    );
    for (ms, allowed) in [(0, true), (199, false), (200, true)] {
        let event = f
            .page
            .message(&f.config, &url, ready, t + Duration::from_millis(ms));
        assert_eq!(matches!(event, Some(Event::Ready)), allowed);
    }
}

#[test]
fn category_desk_resources_validate_origin_path_type_and_quota() {
    let mut f = Fixture::new(true);
    let url = f.page.entry_url();
    let root = f.page.origin().to_string();
    for suffix in [
        ".example/index.html",
        "@example/index.html",
        "/../index.html",
        "/%2e%2e/index.html",
        "/a%5c..%5cb.js",
        "//x.js",
        "/con.html",
        "/bar.exe",
        "/x%0.js",
        "/a%252fb.js",
        "/a.js:extra.js",
    ] {
        assert_eq!(
            f.page
                .request_resource(&f.config, 0, "GET", &format!("{root}{suffix}")),
            Err(ResourceError::Blocked),
            "{suffix}"
        );
    }
    assert_eq!(
        f.page.request_resource(&f.config, 0, "POST", &url),
        Err(ResourceError::Blocked)
    );
    let encoded = format!("{root}/%69ndex.html?v=1#test");
    for i in 0..8 {
        f.page
            .request_resource(&f.config, i, "GET", &encoded)
            .unwrap();
    }
    assert_eq!(
        f.page.request_resource(&f.config, 8, "GET", &url),
        Err(ResourceError::Limit)
    );
    for _ in 0..8 {
        let Event::Resource(_, Ok(response)) = f.next() else {
            panic!("expected document")
        };
        assert!(
            response
                .headers()
                .contains("Content-Security-Policy: default-src 'none'")
        );
        assert!(response.headers().contains("nosniff"));
        assert_eq!(response.mime, "text/html; charset=utf-8");
        assert_eq!(
            response.bytes,
            include_bytes!("../../../examples/plugins/categorydesk/index.html")
        );
    }
    let big = f.host.root().join("Packages").join(ID).join("big.png");
    fs::File::create(big)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    f.page
        .request_resource(&f.config, 9, "GET", &format!("{root}/big.png"))
        .unwrap();
    assert!(matches!(
        f.next(),
        Event::Resource(9, Err(ResourceError::Blocked))
    ));
}

#[test]
fn resource_limit_includes_successful_reads_across_hide_and_resume() {
    let mut f = Fixture::new(true);
    let file = f.host.root().join("Packages").join(ID).join("large.png");
    fs::File::create(file)
        .unwrap()
        .set_len(8 * 1024 * 1024)
        .unwrap();
    let url = format!("{}/large.png", f.page.origin());
    for n in 0..8 {
        f.page.request_resource(&f.config, n, "GET", &url).unwrap();
        let Event::Resource(_, Ok(response)) = f.next() else {
            panic!("expected valid resource")
        };
        assert_eq!(response.bytes.len(), 8 * 1024 * 1024);
    }
    f.page.visibility(false);
    f.page.visibility(true);
    assert_eq!(
        f.page
            .request_resource(&f.config, 9, "GET", &f.page.entry_url()),
        Err(ResourceError::Limit)
    );
}

#[test]
fn reparse_points_cannot_redirect_package_or_entry_reads() {
    let mut f = Fixture::new(true);
    let link = f.host.root().join("Packages").join(ID).join("linked");
    let external = f.dir.join("external");
    fs::create_dir(&external).unwrap();
    fs::write(external.join("private.json"), "private").unwrap();
    if let Err(error) = std::os::windows::fs::symlink_dir(&external, &link) {
        if error.raw_os_error() == Some(1314) {
            eprintln!("Skipping symlink test: missing SeCreateSymbolicLinkPrivilege");
            return;
        }
        panic!("{error}");
    }
    let url = format!("{}/linked/private.json", f.page.origin());
    f.page.request_resource(&f.config, 1, "GET", &url).unwrap();
    assert!(matches!(
        f.next(),
        Event::Resource(1, Err(ResourceError::Blocked))
    ));
    f.config.categories[0]
        .entries
        .push(AppEntry::App(item("link", &link.join("private.json"))));
    assert_eq!(
        f.ask(r#"{"type":"files.read","requestId":"r","id":"link"}"#)["error"],
        "file_unavailable"
    );
}

#[test]
fn listing_flattens_only_virtual_folders_and_hides_disk_paths() {
    let mut f = Fixture::new(true);
    let first = f.ask(r#"{"type":"files.list","requestId":"a","limit":2}"#);
    assert_eq!(first["result"]["nextOffset"], 2);
    assert_eq!(first["result"]["items"][0]["kind"], "folder");
    assert_eq!(
        first["result"]["items"][1],
        json!({"id":"doc","name":"doc","kind":"file","folderId":"folder","size":7,"extension":".txt","readable":true})
    );
    assert!(!first.to_string().contains("example.txt"));
    let last = f.ask(r#"{"type":"files.list","requestId":"b","offset":2}"#);
    assert_eq!(last["result"]["items"].as_array().unwrap().len(), 2);
    assert_eq!(last["result"]["items"][0]["kind"], "directory");
    assert_eq!(last["result"]["items"][1]["kind"], "missing");
    assert!(last["result"]["nextOffset"].is_null());
}

#[test]
fn chunk_boundaries_errors_and_category_isolation() {
    let mut f = Fixture::new(true);
    for (offset, count, encoded, eof) in [
        (0, 3, "YWJj", false),
        (3, 2, "ZGU=", false),
        (6, 65536, "Zw==", true),
        (7, 1, "", true),
    ] {
        let response = f.ask(
            &json!({"type":"files.read","id":"doc","requestId":"r","offset":offset,"count":count})
                .to_string(),
        );
        assert_eq!(
            response["result"],
            json!({"id":"doc","offset":offset,"size":7,"base64":encoded,"eof":eof})
        );
    }
    for (id, code) in [
        ("other", "access_denied"),
        ("folder", "access_denied"),
        ("dir", "file_unavailable"),
        ("gone", "file_unavailable"),
        ("example.txt", "access_denied"),
    ] {
        assert_eq!(
            f.ask(&json!({"type":"files.read","id":id,"requestId":"r"}).to_string())["error"],
            code
        );
    }
    for request in [
        json!({"type":"files.list","limit":0}),
        json!({"type":"files.list","limit":101}),
        json!({"type":"files.list","offset":-1}),
        json!({"type":"files.read","id":"doc","offset":8}),
        json!({"type":"files.read","id":"doc","count":65537}),
        json!({"type":"files.read","id":"doc","count":null}),
    ] {
        let mut request = request;
        request["requestId"] = json!("r");
        assert_eq!(f.ask(&request.to_string())["error"], "invalid_request");
    }
}

#[test]
fn no_permission_and_changed_membership_never_return_content() {
    let mut denied = Fixture::new(false);
    assert_eq!(denied.ask(LIST)["error"], "access_denied");
    assert_eq!(denied.ask(READ)["error"], "access_denied");
    let mut f = Fixture::new(true);
    assert!(f.send(READ).is_none());
    assert!(f.send(LIST).is_none());
    f.wait();
    f.wait();
    f.config.categories[0].entries[0]
        .as_folder_mut()
        .unwrap()
        .items[0]
        .path = None;
    for _ in 0..2 {
        let reply = message(f.page.poll(&f.config).unwrap());
        if reply["requestId"] == "read" {
            assert_eq!(reply["error"], "access_denied");
            assert!(reply["result"].is_null());
        } else {
            assert!(
                reply["result"]["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|v| v["id"] != "doc")
            );
        }
    }
}

#[test]
fn revoked_sessions_cannot_reply_even_after_same_version_reinstall() {
    for action in ["unbind", "disable", "reinstall", "uninstall", "shutdown"] {
        let mut f = Fixture::new(true);
        assert!(f.send(READ).is_none());
        f.wait();
        match action {
            "unbind" => f.config.categories[0].plugin_page = None,
            "disable" => {
                f.host.set_enabled(ID, false).unwrap();
                f.host.set_enabled(ID, true).unwrap();
            }
            "reinstall" => {
                f.host.install(&f.dir.join("desk.qdtplugin")).unwrap();
            }
            "uninstall" => f.host.uninstall(ID).unwrap(),
            _ => f.host.stop(),
        }
        assert!(!f.page.is_bound(&f.config), "{action}");
        assert_eq!(
            message(f.page.poll(&f.config).unwrap())["error"],
            "access_denied"
        );
        assert_eq!(f.ask(READ)["error"], "access_denied");
    }
}

#[test]
fn hiding_even_briefly_discards_outstanding_requests() {
    let mut f = Fixture::new(true);
    for _ in 0..4 {
        assert!(f.send(READ).is_none());
    }
    assert_eq!(f.ask(READ)["error"], "busy");
    assert_eq!(
        f.page.visibility(false),
        json!({"type":"visibility","active":false})
    );
    assert!(f.send(READ).is_none());
    assert!(f.page.context(&f.config, [20., 20.], false, true).is_none());
    f.page.visibility(true);
    for _ in 0..4 {
        f.wait();
    }
    assert!(f.page.poll(&f.config).is_none());
    assert_eq!(f.ask(READ)["result"]["base64"], "YWJjZGVmZw==");
}
