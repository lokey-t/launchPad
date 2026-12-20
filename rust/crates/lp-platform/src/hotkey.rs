use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::Arc;
use std::thread::JoinHandle;

use anyhow::{Result, anyhow};
use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetMessageW, GetWindowLongPtrW, HWND_MESSAGE, MSG, PostMessageW, PostQuitMessage,
    RegisterClassW, SetWindowLongPtrW, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
    WM_HOTKEY, WM_NCCREATE, WNDCLASSW,
};
use windows::core::{PCWSTR, w};

pub const MAIN_HOTKEY_ID: i32 = 0x0D00;
pub const CATEGORY_HOTKEY_BASE_ID: i32 = 0x0D01;

const MOD_NOREPEAT: u32 = 0x4000;
const WM_APP_PROCESS_CMDS: u32 = WM_APP + 1;

enum HotkeyCmd {
    Register {
        id: i32,
        modifiers: i32,
        key: i32,
        reply: Sender<bool>,
    },
    Unregister {
        id: i32,
        reply: Sender<()>,
    },
    UnregisterAll {
        reply: Sender<()>,
    },
    Shutdown,
}

type WakeCallback = Arc<dyn Fn(i32) + Send + Sync>;

struct ThreadState {
    cmd_rx: Receiver<HotkeyCmd>,
    event_tx: Sender<i32>,
    wake_cb: Arc<Mutex<Option<WakeCallback>>>,
    registered_ids: HashSet<i32>,
}

/// Global hotkey service backed by a dedicated message-only (`HWND_MESSAGE`) window thread.
pub struct HotkeyService {
    hwnd: isize,
    cmd_tx: Sender<HotkeyCmd>,
    event_rx: Receiver<i32>,
    wake_cb: Arc<Mutex<Option<WakeCallback>>>,
    thread: Option<JoinHandle<()>>,
}

impl HotkeyService {
    pub fn start() -> Result<Self> {
        let (cmd_tx, cmd_rx) = unbounded::<HotkeyCmd>();
        let (event_tx, event_rx) = unbounded::<i32>();
        let (ready_tx, ready_rx) = crossbeam_channel::bounded::<Result<isize>>(1);
        let wake_cb: Arc<Mutex<Option<WakeCallback>>> = Arc::new(Mutex::new(None));
        let wake_clone = Arc::clone(&wake_cb);

        let thread = std::thread::Builder::new()
            .name("lp-hotkey".to_string())
            .spawn(move || {
                run_message_thread(cmd_rx, event_tx, wake_clone, ready_tx);
            })?;

        let hwnd = ready_rx
            .recv()
            .map_err(|_| anyhow!("hotkey thread exited before initialization"))??;

        Ok(Self {
            hwnd,
            cmd_tx,
            event_rx,
            wake_cb,
            thread: Some(thread),
        })
    }

    pub fn set_wake_callback(&self, cb: impl Fn(i32) + Send + Sync + 'static) {
        *self.wake_cb.lock() = Some(Arc::new(cb));
    }

    pub fn receiver(&self) -> &Receiver<i32> {
        &self.event_rx
    }

    pub fn register(&self, id: i32, modifiers: i32, key: i32) -> bool {
        if modifiers <= 0 || key <= 0 {
            return false;
        }
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        if self
            .cmd_tx
            .send(HotkeyCmd::Register {
                id,
                modifiers,
                key,
                reply: reply_tx,
            })
            .is_err()
        {
            return false;
        }
        self.post_cmd_wakeup();
        reply_rx.recv().unwrap_or(false)
    }

    pub fn unregister(&self, id: i32) {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        if self
            .cmd_tx
            .send(HotkeyCmd::Unregister {
                id,
                reply: reply_tx,
            })
            .is_ok()
        {
            self.post_cmd_wakeup();
            let _ = reply_rx.recv();
        }
    }

    pub fn unregister_all(&self) {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        if self
            .cmd_tx
            .send(HotkeyCmd::UnregisterAll { reply: reply_tx })
            .is_ok()
        {
            self.post_cmd_wakeup();
            let _ = reply_rx.recv();
        }
    }

    fn post_cmd_wakeup(&self) {
        let hwnd = HWND(self.hwnd as *mut c_void);
        // SAFETY: `self.hwnd` is valid until `Drop` joins the hotkey thread.
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_APP_PROCESS_CMDS, WPARAM(0), LPARAM(0));
        }
    }
}

impl Drop for HotkeyService {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(HotkeyCmd::Shutdown);
        self.post_cmd_wakeup();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run_message_thread(
    cmd_rx: Receiver<HotkeyCmd>,
    event_tx: Sender<i32>,
    wake_cb: Arc<Mutex<Option<WakeCallback>>>,
    ready_tx: Sender<Result<isize>>,
) {
    // SAFETY: Creates and pumps a thread-local message-only window, owning `ThreadState` until loop exit.
    unsafe {
        let hinstance = GetModuleHandleW(None).ok().map(Into::into);
        let class_name = w!("LaunchPadHotkeyMessageWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(hotkey_wndproc),
            hInstance: hinstance.unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let state = Box::new(ThreadState {
            cmd_rx,
            event_tx,
            wake_cb,
            registered_ids: HashSet::new(),
        });
        let state_ptr = Box::into_raw(state);

        let hwnd_res = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            hinstance,
            Some(state_ptr.cast()),
        );

        let hwnd = match hwnd_res {
            Ok(h) => h,
            Err(err) => {
                drop(Box::from_raw(state_ptr));
                let _ = ready_tx.send(Err(anyhow!("CreateWindowExW failed: {err}")));
                return;
            }
        };

        let _ = ready_tx.send(Ok(hwnd.0 as isize));

        let mut msg = MSG::default();
        while GetMessageW(&raw mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Clean up any remaining hotkeys before freeing `ThreadState`.
        let state_ref = &mut *state_ptr;
        for id in state_ref.registered_ids.drain() {
            let _ = UnregisterHotKey(Some(hwnd), id);
        }
        let _ = DestroyWindow(hwnd);
        drop(Box::from_raw(state_ptr));
    }
}

unsafe fn drain_commands(hwnd: HWND, state: &mut ThreadState) {
    while let Ok(cmd) = state.cmd_rx.try_recv() {
        match cmd {
            HotkeyCmd::Register {
                id,
                modifiers,
                key,
                reply,
            } => {
                if state.registered_ids.remove(&id) {
                    // SAFETY: Valid HWND on owning thread.
                    unsafe {
                        let _ = UnregisterHotKey(Some(hwnd), id);
                    }
                }
                let mods = HOT_KEY_MODIFIERS((modifiers as u32) | MOD_NOREPEAT);
                // SAFETY: Valid HWND on owning thread.
                let ok = unsafe { RegisterHotKey(Some(hwnd), id, mods, key as u32) }.is_ok();
                if ok {
                    state.registered_ids.insert(id);
                }
                let _ = reply.send(ok);
            }
            HotkeyCmd::Unregister { id, reply } => {
                if state.registered_ids.remove(&id) {
                    // SAFETY: Valid HWND on owning thread.
                    unsafe {
                        let _ = UnregisterHotKey(Some(hwnd), id);
                    }
                }
                let _ = reply.send(());
            }
            HotkeyCmd::UnregisterAll { reply } => {
                for id in state.registered_ids.drain() {
                    // SAFETY: Valid HWND on owning thread.
                    unsafe {
                        let _ = UnregisterHotKey(Some(hwnd), id);
                    }
                }
                let _ = reply.send(());
            }
            HotkeyCmd::Shutdown => {
                for id in state.registered_ids.drain() {
                    // SAFETY: Valid HWND on owning thread.
                    unsafe {
                        let _ = UnregisterHotKey(Some(hwnd), id);
                    }
                }
                // SAFETY: Called on message-loop thread to exit `GetMessageW`.
                unsafe {
                    PostQuitMessage(0);
                }
                break;
            }
        }
    }
}

unsafe extern "system" fn hotkey_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        // SAFETY: `lparam` points to `CREATESTRUCTW` during `WM_NCCREATE`.
        unsafe {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    // SAFETY: `GWLP_USERDATA` holds the `ThreadState` pointer for the lifetime of the message loop.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ThreadState };
    if !ptr.is_null() {
        let state = unsafe { &mut *ptr };
        if msg == WM_APP_PROCESS_CMDS {
            unsafe {
                drain_commands(hwnd, state);
            }
            return LRESULT(0);
        }
        if msg == WM_HOTKEY {
            let id = wparam.0 as i32;
            let _ = state.event_tx.send(id);
            if let Some(cb) = state.wake_cb.lock().clone() {
                cb(id);
            }
            return LRESULT(0);
        }
    }

    // SAFETY: Standard fallback window proc.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
