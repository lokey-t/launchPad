#![cfg(windows)]
use lp_platform::window::{WindowHandle, WindowMaterial};
use lp_render::{Renderer, SurfaceTarget};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{GetDC, GetPixel, ReleaseDC},
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    UI::WindowsAndMessaging::*,
};
use windows::core::w;
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn settle() {
    let end = Instant::now() + Duration::from_millis(250);
    while Instant::now() < end {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

#[test]
#[ignore = "requires an interactive Windows desktop with DWM composition"]
fn live_glass_changes_edge_contrast() -> anyhow::Result<()> {
    // A synthetic black/white split behind a transparent DComp target. Sample only the split.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = check_glass();
        CoUninitialize();
        result
    }
}

fn check_glass() -> anyhow::Result<()> {
    // SAFETY: all handles live on this STA and window guards destroy them in reverse order.
    unsafe {
        let flags = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let base = Window(CreateWindowExW(
            flags,
            w!("STATIC"),
            w!("Glass fixture"),
            WS_POPUP | WINDOW_STYLE(6),
            100,
            100,
            400,
            260,
            None,
            None,
            None,
            None,
        )?);
        let _left = Window(CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            None,
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(4),
            0,
            0,
            200,
            260,
            Some(base.0),
            None,
            None,
            None,
        )?);
        let _ = ShowWindow(base.0, SW_SHOWNOACTIVATE);
        let top = Window(CreateWindowExW(
            flags | WS_EX_NOREDIRECTIONBITMAP,
            w!("STATIC"),
            w!("Glass test"),
            WS_POPUP,
            100,
            100,
            400,
            260,
            None,
            None,
            None,
            None,
        )?);
        let renderer = Renderer::new()?;
        let _surface = SurfaceTarget::new(&renderer, top.0, 400, 260)?;
        let handle = WindowHandle::from_raw_hwnd(top.0.0 as isize);
        let mut material = WindowMaterial::default();
        let _ = ShowWindow(top.0, SW_SHOWNOACTIVATE);
        let mut contrasts = Vec::new();
        for s in [0., 0.35, 0.95, 0.] {
            assert!(material.sync(handle, false, s, 1.));
            settle();
            let dc = GetDC(None);
            let a = GetPixel(dc, 292, 230).0 & 255;
            let b = GetPixel(dc, 308, 230).0 & 255;
            ReleaseDC(None, dc);
            println!(
                "strength={s} gaussian={} split={a}/{b}",
                material.has_gaussian()
            );
            if s > 0. {
                assert!(material.has_gaussian());
            }
            contrasts.push(b.abs_diff(a));
        }
        assert!(
            contrasts[0] > 64
                && contrasts[1] < contrasts[0]
                && contrasts[2] * 2 < contrasts[1]
                && contrasts[3].abs_diff(contrasts[0]) <= 3,
            "{contrasts:?}"
        );
        Ok(())
    }
}
