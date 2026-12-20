use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MessageBoxW,
    SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{BOOL, PCWSTR};

use crate::util::to_wide_null;

#[derive(Debug, Clone, Copy, Default)]
pub struct MemoryStats {
    pub private_usage: usize,
    pub working_set: usize,
    pub private_working_set: usize,
}

/// Returns whether Windows `AppsUseLightTheme` is set to dark mode (`0`).
pub fn system_dark_mode() -> bool {
    let subkey = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value_name = to_wide_null("AppsUseLightTheme");
    let mut data: u32 = 1;
    let mut data_size = size_of::<u32>() as u32;
    // SAFETY: Valid null-terminated registry path/value and out-buffer matching `data_size`.
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value_name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut data).cast()),
            Some(&raw mut data_size),
        )
    };
    err.0 == 0 && data == 0
}

/// Returns whether Windows client-area animations are enabled (`SPI_GETCLIENTAREAANIMATION`).
pub fn animations_enabled() -> bool {
    let mut enabled = BOOL::from(true);
    // SAFETY: `pvParam` points to a valid `BOOL` for `SPI_GETCLIENTAREAANIMATION`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_ok() { enabled.as_bool() } else { true }
}

/// Returns process memory counters (`PrivateUsage`, `WorkingSetSize`, `PrivateWorkingSetSize`).
pub fn memory_stats() -> MemoryStats {
    let mut pmc = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    let ptr: *mut PROCESS_MEMORY_COUNTERS = (&raw mut pmc).cast();
    // SAFETY: `ptr` points to a zeroed `PROCESS_MEMORY_COUNTERS_EX2` whose `cb` field is set to its size.
    let res = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), ptr, pmc.cb) };
    if res.is_ok() {
        MemoryStats {
            private_usage: pmc.PrivateUsage,
            working_set: pmc.WorkingSetSize,
            private_working_set: pmc.PrivateWorkingSetSize,
        }
    } else {
        MemoryStats::default()
    }
}

/// Returns `PROCESS_MEMORY_COUNTERS_EX::PrivateUsage` (private commit bytes).
pub fn memory_private_bytes() -> usize {
    memory_stats().private_usage
}

/// Returns total process CPU time (kernel + user) in microseconds.
pub fn process_cpu_time_us() -> u64 {
    let mut creation = Default::default();
    let mut exit = Default::default();
    let mut kernel = Default::default();
    let mut user = Default::default();
    // SAFETY: All four FILETIME out-pointers are valid stack structs.
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &raw mut creation,
            &raw mut exit,
            &raw mut kernel,
            &raw mut user,
        )
    };
    if ok.is_err() {
        return 0;
    }
    let kt = (u64::from(kernel.dwHighDateTime) << 32) | u64::from(kernel.dwLowDateTime);
    let ut = (u64::from(user.dwHighDateTime) << 32) | u64::from(user.dwLowDateTime);
    (kt + ut) / 10
}

pub fn show_error_box(title: &str, message: &str) {
    let t = to_wide_null(title);
    let m = to_wide_null(message);
    // SAFETY: Valid null-terminated wide strings for MessageBoxW.
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(m.as_ptr()),
            PCWSTR(t.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub fn show_warning_box(title: &str, message: &str) {
    let t = to_wide_null(title);
    let m = to_wide_null(message);
    // SAFETY: Valid null-terminated wide strings for MessageBoxW.
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(m.as_ptr()),
            PCWSTR(t.as_ptr()),
            MB_OK | MB_ICONWARNING,
        );
    }
}

pub fn show_info_box(title: &str, message: &str) {
    let t = to_wide_null(title);
    let m = to_wide_null(message);
    // SAFETY: Valid null-terminated wide strings for MessageBoxW.
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(m.as_ptr()),
            PCWSTR(t.as_ptr()),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}
