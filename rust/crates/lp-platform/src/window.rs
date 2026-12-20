use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use raw_window_handle::RawWindowHandle;
mod glass;
pub use glass::WindowMaterial;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmIsCompositionEnabled, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromWindow, ROP_CODE,
    ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::GetCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    FLASHW_STOP, FLASHWINFO, FlashWindowEx, GWL_EXSTYLE, GWL_STYLE, GetCursorPos, GetSystemMetrics,
    GetWindowLongW, GetWindowPlacement, GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, IsIconic,
    IsWindowVisible, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWMINNOACTIVE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetForegroundWindow,
    SetWindowLongW, SetWindowPos, ShowWindow, WINDOWPLACEMENT, WS_BORDER, WS_CAPTION,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME,
};
use windows::core::{BOOL, s, w};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowBackdrop {
    Solid,
    Frosted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionMode {
    Center,
    Cursor,
    Last,
}

impl PositionMode {
    pub fn from_config(s: &str) -> Self {
        match s {
            "Cursor" => Self::Cursor,
            "Last" => Self::Last,
            _ => Self::Center,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DipRect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl DipRect {
    pub fn width(self) -> f64 {
        (self.right - self.left).max(0.0)
    }

    pub fn height(self) -> f64 {
        (self.bottom - self.top).max(0.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PositionInput {
    pub mode: PositionMode,
    pub window_size_dip: (f64, f64),
    pub target_work_area_px: PixelRect,
    pub target_scale: f64,
    pub cursor_px: Option<(i32, i32)>,
    pub last_dip: Option<(f64, f64)>,
    pub virtual_screen_dip: DipRect,
    pub primary_work_area_dip: DipRect,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComputedPosition {
    pub left_dip: f64,
    pub top_dip: f64,
    pub left_px: i32,
    pub top_px: i32,
}

/// Pure window positioning logic matching C# `App.ApplyPosition` (Center / Cursor / Last).
pub fn compute_window_position(input: &PositionInput) -> ComputedPosition {
    let scale = if input.target_scale.is_finite() && input.target_scale > 0.0 {
        input.target_scale
    } else {
        1.0
    };
    let (win_w, win_h) = (
        input.window_size_dip.0.max(1.0),
        input.window_size_dip.1.max(1.0),
    );

    let area_left = f64::from(input.target_work_area_px.left) / scale;
    let area_top = f64::from(input.target_work_area_px.top) / scale;
    let area_right = f64::from(input.target_work_area_px.right) / scale;
    let area_bottom = f64::from(input.target_work_area_px.bottom) / scale;

    let center_on = |rect: DipRect| -> (f64, f64) {
        (
            rect.left + (rect.width() - win_w) / 2.0,
            rect.top + (rect.height() - win_h) / 2.0,
        )
    };

    let (left_dip, top_dip) = match input.mode {
        PositionMode::Cursor => {
            if let Some((cx_px, cy_px)) = input.cursor_px {
                let cx = f64::from(cx_px) / scale;
                let cy = f64::from(cy_px) / scale;
                let max_l = (area_right - win_w).max(area_left);
                let max_t = (area_bottom - win_h).max(area_top);
                (
                    (cx - win_w / 2.0).clamp(area_left, max_l),
                    (cy - win_h / 2.0).clamp(area_top, max_t),
                )
            } else {
                center_on(input.primary_work_area_dip)
            }
        }
        PositionMode::Last => {
            if let Some((nl, nt)) = input.last_dip
                && nl.is_finite()
                && nt.is_finite()
            {
                let vs = input.virtual_screen_dip;
                let inside =
                    nl + win_w > vs.left && nl < vs.right && nt + win_h > vs.top && nt < vs.bottom;
                if inside {
                    (nl, nt)
                } else {
                    center_on(input.primary_work_area_dip)
                }
            } else {
                center_on(input.primary_work_area_dip)
            }
        }
        PositionMode::Center => center_on(DipRect {
            left: area_left,
            top: area_top,
            right: area_right,
            bottom: area_bottom,
        }),
    };

    ComputedPosition {
        left_dip,
        top_dip,
        left_px: (left_dip * scale).round() as i32,
        top_px: (top_dip * scale).round() as i32,
    }
}

/// Computes position for a context/tray popup near `anchor_px` clamped inside `work_area_px`.
/// Prefers placing the popup above-left or above-right matching Win32 tray menu ergonomics.
pub fn compute_popup_position_pure(
    anchor_px: (i32, i32),
    popup_size_dip: (f64, f64),
    work_area_px: PixelRect,
    scale: f64,
) -> ComputedPosition {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let area_left = f64::from(work_area_px.left) / scale;
    let area_top = f64::from(work_area_px.top) / scale;
    let area_right = f64::from(work_area_px.right) / scale;
    let area_bottom = f64::from(work_area_px.bottom) / scale;
    let ax = f64::from(anchor_px.0) / scale;
    let ay = f64::from(anchor_px.1) / scale;
    let (pw, ph) = popup_size_dip;
    let margin = 6.0;

    // Place above cursor when anchor is in the lower half of the monitor (standard taskbar side),
    // otherwise below cursor; then clamp strictly inside work area.
    let mut top_dip = if ay - ph - margin >= area_top && ay > (area_top + area_bottom) * 0.5 {
        ay - ph - margin
    } else {
        ay + margin
    };
    let mut left_dip = if ax + pw <= area_right { ax } else { ax - pw };

    let max_left = (area_right - pw).max(area_left);
    let max_top = (area_bottom - ph).max(area_top);
    left_dip = left_dip.clamp(area_left, max_left);
    top_dip = top_dip.clamp(area_top, max_top);

    ComputedPosition {
        left_dip,
        top_dip,
        left_px: (left_dip * scale).round() as i32,
        top_px: (top_dip * scale).round() as i32,
    }
}

pub fn cursor_position_px() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    // SAFETY: Stack POINT passed to GetCursorPos.
    unsafe { GetCursorPos(&raw mut pt).ok().map(|()| (pt.x, pt.y)) }
}

/// Position in physical pixels. A missing monitor falls back to the nearest work area.
pub fn floating_button_position(saved: Option<[i32; 2]>, size_dip: f64) -> [i32; 2] {
    let [x, y] = saved.unwrap_or_default();
    // SAFETY: The monitor is selected by Windows for this point and queried immediately.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let Some(area) = monitor_work_area(monitor) else {
            return [0, 0];
        };
        let scale = monitor_scale(monitor);
        let size = (size_dip * scale).round() as i32;
        let margin = (12.0 * scale).round() as i32;
        let right = (area.right - size).max(area.left);
        let bottom = (area.bottom - size).max(area.top);
        let [x, y] = saved.unwrap_or([area.left + margin, bottom - margin]);
        [x.clamp(area.left, right), y.clamp(area.top, bottom)]
    }
}

pub fn compute_popup_position(
    anchor_px: (i32, i32),
    popup_size_dip: (f64, f64),
) -> ComputedPosition {
    // SAFETY: Valid POINT passed to Win32 monitor APIs.
    unsafe {
        let pt = POINT {
            x: anchor_px.0,
            y: anchor_px.1,
        };
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let scale = monitor_scale(monitor);
        let work_px = monitor_work_area(monitor).unwrap_or(PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        });
        compute_popup_position_pure(anchor_px, popup_size_dip, work_px, scale)
    }
}

/// Thread-safe (`Send + Sync`) wrapper around a Win32 `HWND`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowHandle {
    hwnd: isize,
}

impl WindowHandle {
    pub fn from_window_handle(raw: RawWindowHandle) -> Option<Self> {
        match raw {
            RawWindowHandle::Win32(h) => Some(Self { hwnd: h.hwnd.get() }),
            _ => None,
        }
    }

    pub fn from_raw_hwnd(hwnd: isize) -> Self {
        Self { hwnd }
    }

    pub fn raw_hwnd(self) -> isize {
        self.hwnd
    }

    pub fn is_foreground(self) -> bool {
        // SAFETY: GetForegroundWindow returns a borrowed HWND.
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 as isize
                == self.raw_hwnd()
        }
    }

    pub fn focus_keyboard(self) {
        // SAFETY: called by the UI thread when focus leaves a composition controller.
        unsafe {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(HWND(
                self.raw_hwnd() as *mut _,
            )));
        }
    }

    fn hwnd(self) -> HWND {
        HWND(self.hwnd as *mut c_void)
    }

    pub fn ensure_borderless_toolwindow(self) -> bool {
        self.set_borderless(false)
    }

    pub fn enable_taskbar_button(self) {
        self.set_borderless(true);
    }

    fn set_borderless(self, taskbar: bool) -> bool {
        // SAFETY: Valid HWND owned by this process; GWL_STYLE/GWL_EXSTYLE updates are atomic on Win32.
        unsafe {
            let disable_transitions: i32 = 1;
            let _ = DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_TRANSITIONS_FORCEDISABLED,
                (&raw const disable_transitions).cast(),
                size_of::<i32>() as u32,
            );

            let style = GetWindowLongW(self.hwnd(), GWL_STYLE) as u32;
            let ex = GetWindowLongW(self.hwnd(), GWL_EXSTYLE) as u32;
            let bad = WS_CAPTION.0
                | WS_SYSMENU.0
                | WS_MINIMIZEBOX.0
                | WS_MAXIMIZEBOX.0
                | WS_THICKFRAME.0
                | WS_BORDER.0;
            let mut cleaned = (style & !bad) | WS_POPUP.0;
            let new_ex = if taskbar {
                // Explorer needs a minimizable main window for a second click to collapse it.
                cleaned |= WS_SYSMENU.0 | WS_MINIMIZEBOX.0;
                (ex & !WS_EX_TOOLWINDOW.0) | WS_EX_APPWINDOW.0
            } else {
                (ex & !WS_EX_APPWINDOW.0) | WS_EX_TOOLWINDOW.0
            };
            if style == cleaned && ex == new_ex {
                return false;
            }
            SetWindowLongW(self.hwnd(), GWL_STYLE, cleaned as i32);
            SetWindowLongW(self.hwnd(), GWL_EXSTYLE, new_ex as i32);
            let _ = SetWindowPos(
                self.hwnd(),
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            true
        }
    }

    pub fn show(self) {
        // SAFETY: Valid HWND; ShowWindow + topmost bounce brings the launcher to foreground reliably.
        // If Windows denies SetForegroundWindow (foreground lock), stop window flashing so it does
        // not oscillate WM_SETFOCUS/WM_KILLFOCUS at the caret blink interval (~530ms).
        unsafe {
            let _ = ShowWindow(
                self.hwnd(),
                if self.is_minimized() {
                    SW_RESTORE
                } else {
                    SW_SHOW
                },
            );
            if !SetForegroundWindow(self.hwnd()).as_bool() {
                let fwi = FLASHWINFO {
                    cbSize: size_of::<FLASHWINFO>() as u32,
                    hwnd: self.hwnd(),
                    dwFlags: FLASHW_STOP,
                    uCount: 0,
                    dwTimeout: 0,
                };
                let _ = FlashWindowEx(&raw const fwi);
            }
            let _ = SetWindowPos(
                self.hwnd(),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let _ = SetWindowPos(
                self.hwnd(),
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn hide(self) {
        // SAFETY: Valid HWND.
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_HIDE);
        }
    }

    pub fn is_visible(self) -> bool {
        // SAFETY: Valid HWND.
        unsafe { IsWindowVisible(self.hwnd()).as_bool() && !self.is_minimized() }
    }

    pub fn is_minimized(self) -> bool {
        // SAFETY: IsIconic only queries this window.
        unsafe { IsIconic(self.hwnd()).as_bool() }
    }

    pub fn minimize(self) {
        // SAFETY: The UI thread owns this HWND. A hidden startup must not take focus.
        unsafe {
            let command = if IsWindowVisible(self.hwnd()).as_bool() {
                SW_MINIMIZE
            } else {
                SW_SHOWMINNOACTIVE
            };
            let _ = ShowWindow(self.hwnd(), command);
        }
    }

    pub fn show_floating_button(self, x: i32, y: i32) {
        self.ensure_borderless_toolwindow();
        // SAFETY: Only update our own window. Clicking it must not blur the launcher.
        unsafe {
            let ex = GetWindowLongW(self.hwnd(), GWL_EXSTYLE);
            SetWindowLongW(self.hwnd(), GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as i32);
            let _ = SetWindowPos(
                self.hwnd(),
                Some(HWND_TOPMOST),
                x,
                y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn has_mouse_capture(self) -> bool {
        // SAFETY: Valid HWND; compares current Win32 mouse capture owner with this window.
        unsafe { GetCapture() == self.hwnd() }
    }

    pub fn activate(self) {
        // SAFETY: Valid HWND.
        unsafe {
            if !SetForegroundWindow(self.hwnd()).as_bool() {
                let fwi = FLASHWINFO {
                    cbSize: size_of::<FLASHWINFO>() as u32,
                    hwnd: self.hwnd(),
                    dwFlags: FLASHW_STOP,
                    uCount: 0,
                    dwTimeout: 0,
                };
                let _ = FlashWindowEx(&raw const fwi);
            }
        }
    }

    pub fn move_to_px(self, x_px: i32, y_px: i32) {
        // SAFETY: Valid HWND; moves window without resizing or activating.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd(),
                None,
                x_px,
                y_px,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub fn show_topmost(self) {
        // SAFETY: Valid HWND; brings popup above taskbar and focuses it for focus-loss dismissal.
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_SHOW);
            let _ = SetWindowPos(
                self.hwnd(),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            if !SetForegroundWindow(self.hwnd()).as_bool() {
                let fwi = FLASHWINFO {
                    cbSize: size_of::<FLASHWINFO>() as u32,
                    hwnd: self.hwnd(),
                    dwFlags: FLASHW_STOP,
                    uCount: 0,
                    dwTimeout: 0,
                };
                let _ = FlashWindowEx(&raw const fwi);
            }
        }
    }

    pub fn position_dip(self) -> Option<(f64, f64)> {
        // SAFETY: Valid HWND and stack RECT.
        unsafe {
            let mut rect = RECT::default();
            let monitor = MonitorFromWindow(self.hwnd(), MONITOR_DEFAULTTONEAREST);
            if self.is_minimized() {
                // After a taskbar minimize the live rect is at (-32000, -32000).
                // The normal placement of an app window uses work-area coordinates.
                let mut placement = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                GetWindowPlacement(self.hwnd(), &raw mut placement).ok()?;
                rect = placement.rcNormalPosition;
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(monitor, &raw mut info).as_bool() {
                    rect.left += info.rcWork.left - info.rcMonitor.left;
                    rect.top += info.rcWork.top - info.rcMonitor.top;
                }
            } else {
                GetWindowRect(self.hwnd(), &raw mut rect).ok()?;
            }
            let scale = monitor_scale(monitor);
            Some((f64::from(rect.left) / scale, f64::from(rect.top) / scale))
        }
    }

    pub fn apply_position(
        self,
        mode: PositionMode,
        last_left: Option<f64>,
        last_top: Option<f64>,
        window_size_dip: (f64, f64),
    ) {
        // SAFETY: Win32 monitor/cursor/metrics queries operate on stack structs with fixed cbSize.
        unsafe {
            let mut pt = POINT::default();
            let has_cursor = GetCursorPos(&raw mut pt).is_ok();

            let primary_monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let primary_scale = monitor_scale(primary_monitor);
            let primary_work_px = monitor_work_area(primary_monitor).unwrap_or(PixelRect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            });
            let primary_work_dip = DipRect {
                left: f64::from(primary_work_px.left) / primary_scale,
                top: f64::from(primary_work_px.top) / primary_scale,
                right: f64::from(primary_work_px.right) / primary_scale,
                bottom: f64::from(primary_work_px.bottom) / primary_scale,
            };

            let (target_work_area_px, target_scale) = match mode {
                PositionMode::Cursor if has_cursor => {
                    let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
                    (
                        monitor_work_area(mon).unwrap_or(primary_work_px),
                        monitor_scale(mon),
                    )
                }
                PositionMode::Last if last_left.is_some() && last_top.is_some() => {
                    let l = last_left.unwrap_or(0.0);
                    let t = last_top.unwrap_or(0.0);
                    let probe = POINT {
                        x: (l * primary_scale).round() as i32,
                        y: (t * primary_scale).round() as i32,
                    };
                    let mon = MonitorFromPoint(probe, MONITOR_DEFAULTTONEAREST);
                    (
                        monitor_work_area(mon).unwrap_or(primary_work_px),
                        monitor_scale(mon),
                    )
                }
                _ => (primary_work_px, primary_scale),
            };

            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            let virtual_screen_dip = if vw > 0 && vh > 0 {
                DipRect {
                    left: f64::from(vx) / primary_scale,
                    top: f64::from(vy) / primary_scale,
                    right: f64::from(vx + vw) / primary_scale,
                    bottom: f64::from(vy + vh) / primary_scale,
                }
            } else {
                primary_work_dip
            };

            let pos = compute_window_position(&PositionInput {
                mode,
                window_size_dip,
                target_work_area_px,
                target_scale,
                cursor_px: has_cursor.then_some((pt.x, pt.y)),
                last_dip: last_left.zip(last_top),
                virtual_screen_dip,
                primary_work_area_dip: primary_work_dip,
            });

            let _ = SetWindowPos(
                self.hwnd(),
                None,
                pos.left_px,
                pos.top_px,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Applies Solid or Frosted DWM material, dark mode title attribute, and rounded corners.
    /// Returns `true` if the requested material is supported and active (`Solid` always returns `true`).
    pub fn set_backdrop(self, backdrop: WindowBackdrop, dark: bool) -> bool {
        // SAFETY: Valid HWND and correctly sized DWM attribute values.
        unsafe {
            let dark_val: i32 = i32::from(dark);
            let _ = DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark_val).cast(),
                size_of::<i32>() as u32,
            );

            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corner).cast(),
                size_of::<i32>() as u32,
            );

            if backdrop == WindowBackdrop::Frosted
                && !DwmIsCompositionEnabled()
                    .map(|b| b.as_bool())
                    .unwrap_or(false)
            {
                return false;
            }

            let (margins, backdrop_type) = match backdrop {
                WindowBackdrop::Frosted => (
                    MARGINS {
                        cxLeftWidth: -1,
                        cxRightWidth: -1,
                        cyTopHeight: -1,
                        cyBottomHeight: -1,
                    },
                    DWMSBT_TRANSIENTWINDOW,
                ),
                WindowBackdrop::Solid => (
                    MARGINS {
                        cxLeftWidth: 0,
                        cxRightWidth: 0,
                        cyTopHeight: 0,
                        cyBottomHeight: 0,
                    },
                    DWMSBT_NONE,
                ),
            };

            let _ = DwmExtendFrameIntoClientArea(self.hwnd(), &margins);
            let res = DwmSetWindowAttribute(
                self.hwnd(),
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const backdrop_type).cast(),
                size_of::<i32>() as u32,
            );
            if res.is_ok() {
                true
            } else {
                let acrylic_ok =
                    set_win10_acrylic(self.hwnd(), backdrop == WindowBackdrop::Frosted);
                backdrop == WindowBackdrop::Solid || acrylic_ok
            }
        }
    }

    /// Trims the process working set (`SetProcessWorkingSetSize(-1, -1)`).
    pub fn trim_working_set() {
        // SAFETY: `usize::MAX` maps to `(SIZE_T)-1` on Win32, trimming idle pages from RAM.
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    /// Captures the desktop screen region covered by this window via `BitBlt` (for DWM/DComp diagnostics).
    pub fn capture_screen_region_png(self, path: &Path) -> Result<()> {
        // SAFETY: Valid HWND, properly paired GetDC/ReleaseDC, CreateCompatibleDC/DeleteDC, SelectObject/DeleteObject.
        unsafe {
            let mut rect = RECT::default();
            GetWindowRect(self.hwnd(), &raw mut rect)
                .map_err(|e| anyhow!("GetWindowRect failed: {e}"))?;
            let w = (rect.right - rect.left).max(1) as u32;
            let h = (rect.bottom - rect.top).max(1) as u32;

            let screen_dc = GetDC(None);
            let mem_dc = CreateCompatibleDC(Some(screen_dc));
            if mem_dc.is_invalid() {
                ReleaseDC(None, screen_dc);
                return Err(anyhow!("CreateCompatibleDC failed"));
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &raw mut bits, None, 0)
                .map_err(|e| {
                    let _ = DeleteDC(mem_dc);
                    ReleaseDC(None, screen_dc);
                    anyhow!("CreateDIBSection failed: {e}")
                })?;

            let old = SelectObject(mem_dc, bmp.into());
            let blt_res = BitBlt(
                mem_dc,
                0,
                0,
                w as i32,
                h as i32,
                Some(screen_dc),
                rect.left,
                rect.top,
                ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0),
            );

            let len = (w as usize) * (h as usize) * 4;
            let mut rgba = vec![0u8; len];
            if !bits.is_null() {
                let src = std::slice::from_raw_parts(bits.cast::<u8>(), len);
                let (dst_pixels, _) = rgba.as_chunks_mut::<4>();
                let (src_pixels, _) = src.as_chunks::<4>();
                for (dst_px, src_px) in dst_pixels.iter_mut().zip(src_pixels.iter()) {
                    // Screen BitBlt leaves alpha undefined/zero on RGB desktop DCs; force opaque 255.
                    *dst_px = [src_px[2], src_px[1], src_px[0], 255];
                }
            }

            SelectObject(mem_dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);

            blt_res.map_err(|e| anyhow!("BitBlt failed: {e}"))?;
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            let img = image::RgbaImage::from_raw(w, h, rgba)
                .ok_or_else(|| anyhow!("invalid RGBA dimensions"))?;
            img.save(path).context("save BitBlt screen PNG")?;
            Ok(())
        }
    }
}

unsafe fn monitor_work_area(monitor: windows::Win32::Graphics::Gdi::HMONITOR) -> Option<PixelRect> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Caller passes a valid HMONITOR and `info.cbSize` is initialized.
    let ok = unsafe { GetMonitorInfoW(monitor, &raw mut info).as_bool() };
    ok.then_some(PixelRect {
        left: info.rcWork.left,
        top: info.rcWork.top,
        right: info.rcWork.right,
        bottom: info.rcWork.bottom,
    })
}

unsafe fn monitor_scale(monitor: windows::Win32::Graphics::Gdi::HMONITOR) -> f64 {
    let mut dpi_x: u32 = 96;
    let mut dpi_y: u32 = 96;
    // SAFETY: Caller passes a valid HMONITOR and out pointers.
    if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi_x, &raw mut dpi_y) }
        .is_ok()
        && dpi_x > 0
    {
        f64::from(dpi_x) / 96.0
    } else {
        1.0
    }
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

unsafe fn set_win10_acrylic(hwnd: HWND, enable: bool) -> bool {
    // SAFETY: `user32.dll` is always loaded in GUI processes; signature matches undocumented Win10 API.
    unsafe {
        let Ok(module) = GetModuleHandleW(w!("user32.dll")) else {
            return false;
        };
        let Some(proc_addr) = GetProcAddress(module, s!("SetWindowCompositionAttribute")) else {
            return false;
        };
        let func: SetWindowCompositionAttributeFn = std::mem::transmute(proc_addr);
        let mut policy = AccentPolicy {
            accent_state: if enable { 4 } else { 0 }, // ACCENT_ENABLE_ACRYLICBLURBEHIND / ACCENT_DISABLED
            accent_flags: if enable { 2 } else { 0 },
            gradient_color: if enable { 0x0100_0000 } else { 0 },
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: 19, // WCA_ACCENT_POLICY
            pv_data: (&raw mut policy).cast(),
            cb_data: size_of::<AccentPolicy>(),
        };
        func(hwnd, &raw mut data).as_bool()
    }
}
