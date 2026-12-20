use std::io::Write;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use lp_core::config::{AppCategory, AppEntry, AppItem, LauncherConfig};
use lp_plugins::{
    PluginHost,
    pages::browser::{PageStatus, Viewport, WebPages},
};
use lp_render::PageLayers;
use serde_json::Value;
use webview2_com::ExecuteScriptCompletedHandler;
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
use windows_webview::core::HSTRING;

fn pump(mut predicate: impl FnMut() -> Result<bool>) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(22);
    while !predicate()? {
        ensure!(Instant::now() < deadline, "timed out waiting for page");
        // SAFETY: test owns the current STA and only dispatches local messages.
        unsafe {
            let mut msg = MSG::default();
            for _ in 0..100 {
                if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn eval(pages: &WebPages, script: &str) -> Result<Value> {
    let (tx, rx) = mpsc::channel();
    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
        let _ = tx.send(status.map(|_| json));
        Ok(())
    }));
    // SAFETY: trusted test probes on the controller's owning thread.
    unsafe {
        pages
            .active_core()
            .unwrap()
            .ExecuteScript(&HSTRING::from(script), &handler)?;
    }
    let mut result = None;
    pump(|| {
        result = rx.try_recv().ok();
        Ok(result.is_some())
    })?;
    Ok(serde_json::from_str(&result.unwrap()?)?)
}

pub(super) fn exercise(root: &Path, hwnd: HWND, layers: &PageLayers) -> Result<()> {
    let host = PluginHost::new(&root.join("isolated"));
    let package = root.join("desk.qdtplugin");
    let mut archive = zip::ZipWriter::new(std::fs::File::create(&package)?);
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/categorydesk");
    for name in ["plugin.json", "index.html", "icon.svg"] {
        archive.start_file(name, zip::write::SimpleFileOptions::default())?;
        archive.write_all(&std::fs::read(example.join(name))?)?;
    }
    drop(archive.finish()?);
    host.install(&package)?;
    host.set_enabled("launchpad.category-desk", true)?;
    let mut config = LauncherConfig::default();
    for id in ["one", "two", "three", "four"] {
        let mut cat = AppCategory::new(id);
        cat.id = id.to_owned();
        cat.plugin_page = Some("plugin:launchpad.category-desk:desk".into());
        let mut item = AppItem::new(format!("note-{id}"));
        item.id = format!("id-{id}");
        let path = root.join(format!("{id}.txt"));
        std::fs::write(&path, id)?;
        item.path = Some(path.display().to_string());
        cat.entries.push(AppEntry::App(item));
        config.categories.push(cat);
    }
    let mut pages = WebPages::new(host.clone(), || {});
    let vp = Viewport {
        hwnd,
        visual: layers.web_visual(),
        bounds: [16, 40, 624, 440],
        scale: 1.,
        system_dark: false,
        system_animations: true,
    };
    use lp_plugins::pages::origin;
    let origin_one = origin("launchpad.category-desk", "one");
    let key = lp_core::theme_preset::asset_entry_name(origin_one.as_bytes(), "origin");
    let pending = host
        .root()
        .join("WebProfiles/launchpad.category-desk/LaunchPadRestore")
        .join(format!("{}.json", &key[7..]));
    std::fs::create_dir_all(pending.parent().unwrap())?;
    std::fs::write(&pending, r#"{"entries":[["restored","from-backup"]]}"#)?;
    pages.warm(&config);
    let show = |pages: &mut WebPages, id: &str| {
        pump(|| {
            let status = pages.show(&config, id, vp);
            layers.commit()?;
            ensure!(
                matches!(status, PageStatus::Loading | PageStatus::Ready),
                "{id}: {status:?}"
            );
            Ok(status == PageStatus::Ready)
        })
    };
    show(&mut pages, "one")?;
    assert_eq!(
        eval(&pages, "localStorage.getItem('restored')")?,
        "from-backup"
    );
    assert!(!pending.exists());
    println!("M9: pending localStorage restored on navigation");
    pump(|| {
        show(&mut pages, "one")?;
        Ok(eval(&pages, "document.querySelector('#files')?.textContent")? == "note-one")
    })?;
    assert_eq!(
        eval(
            &pages,
            "[document.querySelector('#title').textContent,typeof RTCPeerConnection,document.querySelector('#summary').textContent.endsWith('API v2')]"
        )?,
        serde_json::json!(["one", "undefined", true])
    );
    eval(
        &pages,
        "window.clicks=0;document.addEventListener('click',()=>window.clicks++);true",
    )?;
    pages.mouse(WM_LBUTTONDOWN as i32, 1, 0, 50, 50, true)?;
    pages.mouse(WM_LBUTTONUP as i32, 0, 0, 50, 50, false)?;
    pump(|| Ok(eval(&pages, "window.clicks")? == 1))?;
    println!("CategoryDesk: context v2, files.list, WebRTC disabled, mouse click ok");
    eval(
        &pages,
        r#"(()=>{
        window.probe={};
        localStorage.setItem('note','abc');
        chrome.webview.addEventListener('message',({data})=>{
            if(data.type==='files.result')probe[data.requestId]=data.ok?data.result.base64:data.error;
        });
        for(const id of ['one','two'])chrome.webview.postMessage({type:'files.read',requestId:id,id:'id-'+id});
        return true;
    })()"#,
    )?;
    pump(|| {
        show(&mut pages, "one")?;
        Ok(eval(&pages, "!!(probe.one && probe.two)")? == true)
    })?;
    assert_eq!(
        eval(&pages, "[probe.one,probe.two]")?,
        serde_json::json!(["b25l", "access_denied"])
    );
    let (tx, rx) = mpsc::channel();
    pages.extract_live_local_storage("launchpad.category-desk", "one", move |v| {
        let _ = tx.send(v);
    })?;
    pump(|| {
        if let Ok(result) = rx.try_recv() {
            assert_eq!(result?["note"], "abc");
            return Ok(true);
        }
        Ok(false)
    })?;
    println!("files.read: local success, cross-category access_denied, DOMStorage snapshot ok");
    pages.hide();
    pump(|| {
        pages.poll_hidden(&config);
        Ok(pages.is_suspended("one"))
    })?;
    assert_eq!(pages.show(&config, "one", vp), PageStatus::Ready);
    layers.commit()?;
    assert_eq!(eval(&pages, "probe.one")?, "b25l");
    for id in ["two", "three", "four"] {
        show(&mut pages, id)?;
        assert_eq!(eval(&pages, "localStorage.getItem('note')")?, Value::Null);
    }
    assert!(!pages.is_suspended("one"));
    assert_eq!(pages.show(&config, "one", vp), PageStatus::Loading);
    show(&mut pages, "one")?;
    assert_eq!(
        eval(&pages, "[typeof probe,localStorage.getItem('note')]")?,
        serde_json::json!(["undefined", "abc"])
    );
    println!("suspend/resume, isolated origins and 3-page LRU eviction ok");
    host.set_enabled("launchpad.category-desk", false)?;
    assert_eq!(pages.show(&config, "one", vp), PageStatus::Unavailable);
    Ok(())
}
