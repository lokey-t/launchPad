use std::ffi::c_void;
use std::mem::size_of;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::{Condvar, Mutex};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{s, w};

const ERROR_SUCCESS: u32 = 0;
const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;
const STICK_DEADZONE: i32 = 10_000;
const INITIAL_REPEAT_MS: u64 = 250;
const SUBSEQUENT_REPEAT_MS: u64 = 75;
const POLL_INTERVAL_MS: u64 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadAction {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    CategoryPrev,
    CategoryNext,
    Menu,
    Search,
    Settings,
}

impl GamepadAction {
    pub fn is_direction(self) -> bool {
        matches!(self, Self::Up | Self::Down | Self::Left | Self::Right)
    }
}

/// Pure key-repeat & deadzone tracker matching C# `GamepadKeyTracker` (`Services/GamepadNavigationService.cs`).
#[derive(Debug, Clone, Default)]
pub struct GamepadKeyTracker {
    held: Option<GamepadAction>,
    next_repeat_ms: u64,
}

impl GamepadKeyTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn decode(buttons: u16, x: i16, y: i16) -> Option<GamepadAction> {
        if (buttons & 0x1000) != 0 {
            return Some(GamepadAction::Confirm);
        }
        if (buttons & 0x2000) != 0 || (buttons & 0x0020) != 0 {
            return Some(GamepadAction::Back);
        }
        if (buttons & 0x4000) != 0 {
            return Some(GamepadAction::Menu);
        }
        if (buttons & 0x8000) != 0 {
            return Some(GamepadAction::Search);
        }
        if (buttons & 0x0010) != 0 {
            return Some(GamepadAction::Settings);
        }
        if (buttons & 0x0100) != 0 {
            return Some(GamepadAction::CategoryPrev);
        }
        if (buttons & 0x0200) != 0 {
            return Some(GamepadAction::CategoryNext);
        }
        if (buttons & 0x0001) != 0 {
            return Some(GamepadAction::Up);
        }
        if (buttons & 0x0002) != 0 {
            return Some(GamepadAction::Down);
        }
        if (buttons & 0x0004) != 0 {
            return Some(GamepadAction::Left);
        }
        if (buttons & 0x0008) != 0 {
            return Some(GamepadAction::Right);
        }

        let xi = i32::from(x);
        let yi = i32::from(y);
        if xi.abs().max(yi.abs()) < STICK_DEADZONE {
            return None;
        }
        if xi.abs() > yi.abs() {
            Some(if xi > 0 {
                GamepadAction::Right
            } else {
                GamepadAction::Left
            })
        } else {
            Some(if yi > 0 {
                GamepadAction::Up
            } else {
                GamepadAction::Down
            })
        }
    }

    pub fn read(
        &mut self,
        buttons: u16,
        x: i16,
        y: i16,
        now_ms: u64,
        seed: bool,
    ) -> Option<GamepadAction> {
        let action = Self::decode(buttons, x, y);
        if seed {
            self.held = action;
            self.next_repeat_ms = u64::MAX;
            return None;
        }
        if action != self.held {
            self.held = action;
            self.next_repeat_ms = now_ms.saturating_add(INITIAL_REPEAT_MS);
            return action;
        }
        if let Some(act) = action
            && act.is_direction()
            && now_ms >= self.next_repeat_ms
        {
            self.next_repeat_ms = now_ms.saturating_add(SUBSEQUENT_REPEAT_MS);
            return Some(act);
        }
        None
    }
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct XInputGamepad {
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    thumb_lx: i16,
    thumb_ly: i16,
    thumb_rx: i16,
    thumb_ry: i16,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct XInputState {
    packet_number: u32,
    gamepad: XInputGamepad,
}

type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

struct XInputApi {
    module: HMODULE,
    get_state: XInputGetStateFn,
}

impl XInputApi {
    fn load() -> Option<Self> {
        // SAFETY: Dynamically loads `xinput1_4.dll` with fallback `xinput9_1_0.dll` and resolves `XInputGetState`.
        unsafe {
            let module = LoadLibraryW(w!("xinput1_4.dll"))
                .or_else(|_| LoadLibraryW(w!("xinput9_1_0.dll")))
                .ok()?;
            let Some(proc_addr) = GetProcAddress(module, s!("XInputGetState")) else {
                let _ = FreeLibrary(module);
                return None;
            };
            let get_state: XInputGetStateFn = std::mem::transmute(proc_addr);
            Some(Self { module, get_state })
        }
    }

    fn read_slot(&self, slot: u32) -> Option<XInputGamepad> {
        let mut state = XInputState::default();
        // SAFETY: `state` has valid C layout matching Windows `XINPUT_STATE`.
        let status = unsafe { (self.get_state)(slot, &raw mut state) };
        if status == ERROR_SUCCESS {
            Some(state.gamepad)
        } else {
            let _ = ERROR_DEVICE_NOT_CONNECTED;
            None
        }
    }
}

impl Drop for XInputApi {
    fn drop(&mut self) {
        if !self.module.is_invalid() {
            // SAFETY: Valid HMODULE loaded by `LoadLibraryW`.
            unsafe {
                let _ = FreeLibrary(self.module);
            }
        }
    }
}

struct SharedState {
    active: bool,
    stop: bool,
    need_seed: bool,
}

/// XInput poller that runs at 16ms ONLY while the window is visible and focused, and parks completely when inactive.
pub struct GamepadService {
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    active_flag: Arc<AtomicBool>,
    rx: Receiver<GamepadAction>,
    thread: Option<JoinHandle<()>>,
}

impl GamepadService {
    pub fn start(wake_cb: impl Fn(GamepadAction) + Send + Sync + 'static) -> Self {
        let (tx, rx) = unbounded();
        let shared = Arc::new((
            Mutex::new(SharedState {
                active: false,
                stop: false,
                need_seed: true,
            }),
            Condvar::new(),
        ));
        let active_flag = Arc::new(AtomicBool::new(false));
        let shared_bg = Arc::clone(&shared);
        let wake = Arc::new(wake_cb);

        let thread = std::thread::Builder::new()
            .name("lp-gamepad".to_string())
            .spawn(move || run_gamepad_loop(shared_bg, tx, wake))
            .ok();

        Self {
            shared,
            active_flag,
            rx,
            thread,
        }
    }

    pub fn set_active(&self, active: bool) {
        let prev = self.active_flag.swap(active, Ordering::AcqRel);
        if prev == active {
            return;
        }
        let (lock, cvar) = &*self.shared;
        let mut state = lock.lock();
        state.active = active;
        if active {
            state.need_seed = true;
        }
        cvar.notify_all();
    }

    pub fn receiver(&self) -> &Receiver<GamepadAction> {
        &self.rx
    }
}

impl Drop for GamepadService {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        {
            let mut state = lock.lock();
            state.stop = true;
            state.active = false;
        }
        cvar.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run_gamepad_loop(
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    tx: Sender<GamepadAction>,
    wake: Arc<dyn Fn(GamepadAction) + Send + Sync>,
) {
    let api = XInputApi::load();
    let started = Instant::now();
    let mut trackers = [
        GamepadKeyTracker::new(),
        GamepadKeyTracker::new(),
        GamepadKeyTracker::new(),
        GamepadKeyTracker::new(),
    ];
    let mut connected = [false; 4];

    let (lock, cvar) = &*shared;
    loop {
        let seed_now = {
            let mut state = lock.lock();
            while !state.stop && !state.active {
                cvar.wait(&mut state);
            }
            if state.stop {
                break;
            }
            let s = state.need_seed;
            state.need_seed = false;
            s
        };

        if let Some(xinput) = &api {
            let now_ms = started.elapsed().as_millis() as u64;
            let mut dispatched: Option<GamepadAction> = None;
            for slot in 0..4usize {
                match xinput.read_slot(slot as u32) {
                    Some(pad) => {
                        let seed_slot = seed_now || !connected[slot];
                        connected[slot] = true;
                        let act = trackers[slot].read(
                            pad.buttons,
                            pad.thumb_lx,
                            pad.thumb_ly,
                            now_ms,
                            seed_slot,
                        );
                        if dispatched.is_none() {
                            dispatched = act;
                        }
                    }
                    None => {
                        connected[slot] = false;
                        trackers[slot].read(0, 0, 0, now_ms, true);
                    }
                }
            }
            if let Some(act) = dispatched {
                let _ = tx.send(act);
                wake(act);
            }
        } else {
            let _ = cvar.wait_for(&mut lock.lock(), Duration::from_millis(250));
            continue;
        }

        let mut state = lock.lock();
        if state.stop {
            break;
        }
        if state.active {
            let _ = cvar.wait_for(&mut state, Duration::from_millis(POLL_INTERVAL_MS));
        }
    }
}

// Keep unused-warning clean if `c_void` isn't needed directly.
const _: usize = size_of::<*mut c_void>();
