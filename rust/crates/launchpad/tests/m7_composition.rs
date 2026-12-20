//! Hidden-window WebView2 tests. All profiles and category files are temporary.
mod category_desk;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use lp_render::{PageLayers, Renderer, SurfaceTarget, WindowTextures};
use webview2_com::{
    CreateCoreWebView2CompositionControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, Microsoft::Web::WebView2::Win32::*,
};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::WindowsAndMessaging::*,
    },
    core::{Interface as _, w},
};
use windows_webview::{
    Win32::Foundation::{HWND as WebHwnd, RECT},
    core::{HSTRING, IUnknown, Interface as _, PCWSTR},
};

fn receive<T>(rx: Receiver<windows_webview::core::Result<Option<T>>>) -> Result<T> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(result) = rx.try_recv() {
            return result?.context("null WebView2 interface");
        }
        anyhow::ensure!(Instant::now() < deadline, "WebView2 callback timeout");
        let mut msg = MSG::default();
        // SAFETY: the test owns this STA and pumps only its own messages.
        unsafe {
            if PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

struct TestWindow(HWND);
impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: window and COM apartment were created on the current thread.
        unsafe {
            let _ = DestroyWindow(self.0);
            CoUninitialize();
        }
    }
}

#[test]
#[ignore = "requires WebView2 Runtime and an interactive Windows desktop"]
fn composition_controller_between_two_swap_chains() -> Result<()> {
    let root = std::env::temp_dir().join(format!(
        "lp-m7-composition-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let profile = root.join("Plugins/WebProfiles/launchpad.category-desk");
    std::fs::create_dir_all(&profile)?;
    let result = run(&profile, &root);
    // The browser process closes profile handles asynchronously.
    for _ in 0..50 {
        if std::fs::remove_dir_all(&root).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    result
}

fn run(profile: &std::path::Path, root: &std::path::Path) -> Result<()> {
    // SAFETY: hidden static window, COM, and all interfaces stay on this STA.
    let window = unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        TestWindow(
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP,
                w!("STATIC"),
                w!("M7"),
                WS_POPUP,
                0,
                0,
                640,
                480,
                None,
                None,
                None,
                None,
            )
            .context("CreateWindowExW")?,
        )
    };
    let mut renderer = Renderer::new()?;
    let mut surface = SurfaceTarget::new(&renderer, window.0, 640, 480)?;
    let mut layers = PageLayers::attach(&renderer, &surface)?;
    let (tx, rx) = mpsc::channel();
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
            let _ = tx.send(status.map(|_| env));
            Ok(())
        }));
    let path = HSTRING::from(profile.as_os_str());
    // SAFETY: use an isolated profile and the default installed runtime.
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &path, None, &handler)?;
    }
    let env: ICoreWebView2Environment3 = receive(rx)
        .context("create isolated WebView2 environment")?
        .cast()?;
    let (tx, rx) = mpsc::channel();
    let handler = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(
        move |status, controller| {
            let _ = tx.send(status.map(|_| controller));
            Ok(())
        },
    ));
    // SAFETY: HWND has the same ABI in the two windows crate versions.
    unsafe {
        env.CreateCoreWebView2CompositionController(WebHwnd(window.0.0), &handler)?;
    }
    let composition = receive(rx).context("create composition controller")?;
    let controller: ICoreWebView2Controller = composition.cast()?;
    let raw = layers.web_visual().as_raw();
    // SAFETY: COM visual implements IUnknown. Borrow across crate versions only for
    // this call; layers owns the original reference until after controller.Close.
    unsafe {
        let target = IUnknown::from_raw_borrowed(&raw).context("missing visual")?;
        composition.SetRootVisualTarget(target)?;
        controller.SetBounds(RECT {
            left: 16,
            top: 40,
            right: 624,
            bottom: 440,
        })?;
        controller.SetIsVisible(true)?;
    }
    layers.commit()?;
    let textures = WindowTextures::default();
    renderer.render(&mut surface, &textures, &[], 1., [0.15, 0.2, 0.25, 1.])?;
    renderer.render(layers.overlay(), &textures, &[], 1., [0.; 4])?;
    assert_eq!(
        surface.present(&mut renderer)?,
        lp_render::PresentOutcome::Ok
    );
    assert_eq!(
        layers.overlay().present(&mut renderer)?,
        lp_render::PresentOutcome::Ok
    );
    // SAFETY: disconnect the subtree before releasing its owner.
    unsafe {
        controller.SetIsVisible(false)?;
        composition.SetRootVisualTarget(None)?;
        controller.Close()?;
    }
    drop(layers);
    let layers = PageLayers::attach(&renderer, &surface)?;
    category_desk::exercise(root, window.0, &layers)?;
    Ok(())
}
