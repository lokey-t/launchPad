use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, anyhow};
use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use windows::Win32::Foundation::{HWND, POINT, POINTL};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
    OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::{Ref, implement};

use crate::window::WindowHandle;

#[derive(Debug, Clone)]
pub enum DropTargetEvent {
    Enter {
        pos_dip: (f32, f32),
    },
    Over {
        pos_dip: (f32, f32),
    },
    Leave,
    Drop {
        pos_dip: (f32, f32),
        paths: Vec<PathBuf>,
    },
}

#[implement(IDropTarget)]
struct LaunchPadDropTarget {
    excluded: Arc<Mutex<Option<[f32; 4]>>>,
    hwnd_raw: isize,
    tx: Sender<DropTargetEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    has_files: AtomicBool,
    accept_drop: Arc<AtomicBool>,
}

impl LaunchPadDropTarget {
    fn client_pos_dip(&self, pt: &POINTL) -> (f32, f32) {
        let hwnd = HWND(self.hwnd_raw as *mut c_void);
        let mut p = POINT { x: pt.x, y: pt.y };
        // SAFETY: Valid HWND and stack POINT.
        unsafe {
            let _ = ScreenToClient(hwnd, &raw mut p);
            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
            (p.x as f32 / scale, p.y as f32 / scale)
        }
    }

    fn allowed_at(&self, (x, y): (f32, f32)) -> bool {
        self.accept_drop.load(Ordering::Acquire)
            && !self
                .excluded
                .lock()
                .is_some_and(|[l, t, r, b]| x >= l && x < r && y >= t && y < b)
    }

    fn current_effect(&self, pos: (f32, f32)) -> DROPEFFECT {
        if self.has_files.load(Ordering::Acquire) && self.allowed_at(pos) {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        }
    }
}

impl IDropTarget_Impl for LaunchPadDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let has_files = pdataobj.as_ref().is_some_and(data_object_has_hdrop);
        self.has_files.store(has_files, Ordering::Release);
        let pos_dip = self.client_pos_dip(pt);
        if !pdweffect.is_null() {
            // SAFETY: OLE guarantees `pdweffect` is a valid out pointer.
            unsafe {
                *pdweffect = self.current_effect(pos_dip);
            }
        }
        if has_files && self.allowed_at(pos_dip) {
            let _ = self.tx.send(DropTargetEvent::Enter { pos_dip });
            (self.wake)();
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let pos_dip = self.client_pos_dip(pt);
        if !pdweffect.is_null() {
            // SAFETY: OLE guarantees `pdweffect` is a valid out pointer.
            unsafe {
                *pdweffect = self.current_effect(pos_dip);
            }
        }
        if self.has_files.load(Ordering::Acquire) {
            let _ = self.tx.send(if self.allowed_at(pos_dip) {
                DropTargetEvent::Over { pos_dip }
            } else {
                DropTargetEvent::Leave
            });
            (self.wake)();
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        if self.has_files.swap(false, Ordering::AcqRel) {
            let _ = self.tx.send(DropTargetEvent::Leave);
            (self.wake)();
        }
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let paths = pdataobj
            .as_ref()
            .map(extract_hdrop_paths)
            .unwrap_or_default();
        let pos_dip = self.client_pos_dip(pt);
        let has_files = !paths.is_empty() && self.allowed_at(pos_dip);
        self.has_files.store(false, Ordering::Release);
        if !pdweffect.is_null() {
            // SAFETY: OLE guarantees `pdweffect` is a valid out pointer.
            unsafe {
                *pdweffect = if has_files && self.accept_drop.load(Ordering::Acquire) {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                };
            }
        }
        if has_files {
            let _ = self.tx.send(DropTargetEvent::Drop { pos_dip, paths });
            (self.wake)();
        } else {
            let _ = self.tx.send(DropTargetEvent::Leave);
            (self.wake)();
        }
        Ok(())
    }
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn data_object_has_hdrop(obj: &IDataObject) -> bool {
    let fmt = hdrop_format();
    // SAFETY: Valid COM `IDataObject` and stack `FORMATETC`.
    unsafe { obj.QueryGetData(&fmt).is_ok() }
}

fn extract_hdrop_paths(obj: &IDataObject) -> Vec<PathBuf> {
    let fmt = hdrop_format();
    // SAFETY: Queries `CF_HDROP` via `GetData` and releases `STGMEDIUM` unconditionally.
    unsafe {
        let Ok(mut medium): windows::core::Result<STGMEDIUM> = obj.GetData(&fmt) else {
            return Vec::new();
        };
        let mut paths = Vec::new();
        if medium.tymed == TYMED_HGLOBAL.0 as u32 && !medium.u.hGlobal.is_invalid() {
            let hdrop = HDROP(medium.u.hGlobal.0);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            for idx in 0..count {
                let needed = DragQueryFileW(hdrop, idx, None);
                if needed == 0 {
                    continue;
                }
                let mut buf = vec![0u16; (needed as usize) + 1];
                let written = DragQueryFileW(hdrop, idx, Some(&mut buf));
                if written > 0 {
                    paths.push(PathBuf::from(OsString::from_wide(&buf[..written as usize])));
                }
            }
        }
        ReleaseStgMedium(&raw mut medium);
        paths
    }
}

/// Registers an OLE `IDropTarget` on a winit window (`with_drag_and_drop(false)` required).
pub struct DropTargetHost {
    excluded: Arc<Mutex<Option<[f32; 4]>>>,
    hwnd: HWND,
    rx: Receiver<DropTargetEvent>,
    accept_drop: Arc<AtomicBool>,
    _target: IDropTarget,
}

impl DropTargetHost {
    pub fn register(
        handle: WindowHandle,
        wake_cb: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        let hwnd_raw = handle.raw_hwnd();
        let hwnd = HWND(hwnd_raw as *mut c_void);
        // SAFETY: Called on UI thread owning `hwnd`; initializes OLE before `RegisterDragDrop`.
        unsafe {
            OleInitialize(None).map_err(|e| anyhow!("OleInitialize failed: {e}"))?;
        }
        let (tx, rx) = unbounded();
        let accept_drop = Arc::new(AtomicBool::new(true));
        let excluded = Arc::new(Mutex::new(None));
        let target: IDropTarget = LaunchPadDropTarget {
            excluded: excluded.clone(),
            hwnd_raw,
            tx,
            wake: Arc::new(wake_cb),
            has_files: AtomicBool::new(false),
            accept_drop: Arc::clone(&accept_drop),
        }
        .into();
        // SAFETY: OLE is initialized on this thread and `target` implements `IDropTarget`.
        unsafe {
            RegisterDragDrop(hwnd, &target).map_err(|e| anyhow!("RegisterDragDrop failed: {e}"))?;
        }
        Ok(Self {
            excluded,
            hwnd,
            rx,
            accept_drop,
            _target: target,
        })
    }

    pub fn receiver(&self) -> &Receiver<DropTargetEvent> {
        &self.rx
    }

    pub fn set_accept_drop(&self, accept: bool) {
        self.accept_drop.store(accept, Ordering::Release);
    }

    pub fn exclude_rect(&self, rect: Option<[f32; 4]>) {
        *self.excluded.lock() = rect;
    }
}

impl Drop for DropTargetHost {
    fn drop(&mut self) {
        // SAFETY: Revokes the `IDropTarget` registered by `Self::register`.
        unsafe {
            let _ = RevokeDragDrop(self.hwnd);
        }
    }
}
