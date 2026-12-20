use std::mem::size_of;

use anyhow::{Result, anyhow};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

use crate::util::to_wide_null;

struct HkeyGuard(HKEY);

impl Drop for HkeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Valid HKEY opened by RegOpenKeyExW / RegCreateKeyExW.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

/// Sets a `REG_SZ` string value under `HKCU\<subkey>`, creating intermediate subkeys if needed.
/// Pass an empty `value_name` for the key's `(Default)` value.
pub fn hkcu_set_sz(subkey: &str, value_name: &str, value: &str) -> Result<()> {
    let subkey_w = to_wide_null(subkey);
    let mut key = HKEY::default();
    // SAFETY: Valid null-terminated subkey path; `key` receives the opened handle wrapped by HkeyGuard.
    let err = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &raw mut key,
            None,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(anyhow!("RegCreateKeyExW({subkey}) failed: {:?}", err));
    }
    let guard = HkeyGuard(key);

    let name_w = if value_name.is_empty() {
        None
    } else {
        Some(to_wide_null(value_name))
    };
    let value_w = to_wide_null(value);
    let byte_len = value_w.len() * size_of::<u16>();
    // SAFETY: `value_w` lives until `RegSetValueExW` finishes and `byte_len` equals its byte length.
    let bytes = unsafe { std::slice::from_raw_parts(value_w.as_ptr().cast::<u8>(), byte_len) };
    let name_ptr = name_w
        .as_ref()
        .map_or(PCWSTR::null(), |buf| PCWSTR(buf.as_ptr()));
    // SAFETY: Valid open HKEY and null-terminated UTF-16 REG_SZ buffer.
    let set_err = unsafe { RegSetValueExW(guard.0, name_ptr, None, REG_SZ, Some(bytes)) };
    if set_err != ERROR_SUCCESS {
        return Err(anyhow!(
            "RegSetValueExW({subkey}, {value_name}) failed: {:?}",
            set_err
        ));
    }
    Ok(())
}

/// Deletes a named value under `HKCU\<subkey>` if present (`ERROR_FILE_NOT_FOUND` is ignored).
pub fn hkcu_delete_value(subkey: &str, value_name: &str) -> Result<()> {
    let subkey_w = to_wide_null(subkey);
    let mut key = HKEY::default();
    // SAFETY: Valid null-terminated subkey path.
    let err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &raw mut key,
        )
    };
    if err == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if err != ERROR_SUCCESS {
        return Err(anyhow!("RegOpenKeyExW({subkey}) failed: {:?}", err));
    }
    let guard = HkeyGuard(key);

    let name_w = to_wide_null(value_name);
    // SAFETY: Valid open HKEY and null-terminated value name.
    let del_err = unsafe { RegDeleteValueW(guard.0, PCWSTR(name_w.as_ptr())) };
    if del_err != ERROR_SUCCESS && del_err != ERROR_FILE_NOT_FOUND {
        return Err(anyhow!(
            "RegDeleteValueW({subkey}, {value_name}) failed: {:?}",
            del_err
        ));
    }
    Ok(())
}

/// Returns whether a named value exists under `HKCU\<subkey>`.
pub fn hkcu_has_value(subkey: &str, value_name: &str) -> bool {
    let subkey_w = to_wide_null(subkey);
    let mut key = HKEY::default();
    // SAFETY: Valid null-terminated subkey path.
    let err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &raw mut key,
        )
    };
    if err != ERROR_SUCCESS {
        return false;
    }
    let guard = HkeyGuard(key);

    let name_w = to_wide_null(value_name);
    let mut size = 0u32;
    // SAFETY: Querying existence and required buffer size only (`lpdata = None`).
    let q_err = unsafe {
        RegQueryValueExW(
            guard.0,
            PCWSTR(name_w.as_ptr()),
            None,
            None,
            None,
            Some(&raw mut size),
        )
    };
    q_err == ERROR_SUCCESS
}
