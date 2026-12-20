use std::cell::Cell;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

pub fn to_wide_null(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn from_wide_null(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

struct ComThreadState {
    needs_uninit: Cell<bool>,
}

impl Drop for ComThreadState {
    fn drop(&mut self) {
        if self.needs_uninit.get() {
            // SAFETY: Balanced with the successful CoInitializeEx on this exact thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

thread_local! {
    static COM_STA: ComThreadState = const { ComThreadState { needs_uninit: Cell::new(false) } };
}

/// Ensures COM STA is initialized on the calling thread for Shell APIs.
pub fn ensure_com_sta() -> bool {
    COM_STA.with(|state| {
        if state.needs_uninit.get() {
            return true;
        }
        // SAFETY: Passing None for reserved parameter and valid COINIT_APARTMENTTHREADED flag.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr == S_OK || hr == S_FALSE {
            state.needs_uninit.set(true);
            true
        } else {
            hr == RPC_E_CHANGED_MODE
        }
    })
}
