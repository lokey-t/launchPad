use std::ffi::OsString;
use std::mem::{ManuallyDrop, size_of};
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use anyhow::{Result, anyhow};
use windows::Win32::Foundation::{
    CloseHandle, E_ACCESSDENIED, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{
    CheckTokenMembership, CreateWellKnownSid, GetTokenInformation, PSID, TOKEN_QUERY, TOKEN_USER,
    TokenUser, WinBuiltinAdministratorsSid,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::TaskScheduler::{
    IRegisteredTask, ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE,
    TASK_LOGON_INTERACTIVE_TOKEN, TaskScheduler,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcessToken, WaitForSingleObject,
};
use windows::Win32::System::Variant::{
    VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BSTR, VariantClear,
};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{BSTR, PCWSTR, PWSTR};

use crate::args::{ConfigureStartupMode, parse_configure_startup};
use crate::registry::{hkcu_delete_value, hkcu_has_value, hkcu_set_sz};
use crate::util::{ensure_com_sta, to_wide_null};

pub const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE_NAME: &str = "LaunchPad";
const ERROR_FILE_NOT_FOUND_HRESULT: i32 = 0x8007_0002u32 as i32;
const ERROR_CANCELLED_WIN32: u32 = 1223;
const COMPARE_SECTIONS: [&str; 4] = ["Triggers", "Principals", "Settings", "Actions"];

static APPLIED_SIGNATURE: Mutex<Option<String>> = Mutex::new(None);
static STARTUP_GATE: Mutex<()> = Mutex::new(());
static ASYNC_TX: OnceLock<std::sync::mpsc::Sender<(bool, bool)>> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupError {
    AccessDenied,
    Cancelled,
    Message(String),
}

impl std::fmt::Display for StartupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AccessDenied => f.write_str("Access denied registering elevated startup task."),
            Self::Cancelled => f.write_str("UAC elevation cancelled by user."),
            Self::Message(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for StartupError {}

/// Returns true when `LAUNCHPAD_NO_REGISTER` disables real Registry and Task Scheduler writes.
pub fn registration_disabled() -> bool {
    std::env::var_os("LAUNCHPAD_NO_REGISTER")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

pub fn task_name_for_sid(sid: &str) -> String {
    format!("LaunchPad-Startup-{sid}")
}

pub fn build_run_command(executable: &Path) -> String {
    format!("\"{}\" --autostart", executable.display())
}

pub fn build_configure_arguments(enabled: bool, administrator: bool, user_sid: &str) -> String {
    let mode = if !enabled {
        "disabled"
    } else if administrator {
        "administrator"
    } else {
        "standard"
    };
    format!("--configure-startup {mode} {user_sid}")
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Builds Task Scheduler 1.2 XML matching C# `StartupService.TaskXml`.
pub fn build_task_xml(executable: &Path, user_id: &str, administrator: bool) -> String {
    let exe = xml_escape(&executable.display().to_string());
    let uid = xml_escape(user_id);
    let workdir = executable
        .parent()
        .map(|p| xml_escape(&p.display().to_string()))
        .unwrap_or_default();
    let run_level = if administrator {
        "HighestAvailable"
    } else {
        "LeastPrivilege"
    };

    format!(
        r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>LaunchPad: start when the current user signs in.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{uid}</UserId>
      <Delay>PT0S</Delay>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="User">
      <UserId>{uid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>{run_level}</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <Enabled>true</Enabled>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>6</Priority>
  </Settings>
  <Actions Context="User">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>--autostart</Arguments>
      <WorkingDirectory>{workdir}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>"#
    )
}

/// Compares actual Task Scheduler XML (which Windows normalizes/expands with defaults)
/// against expected functional leaf elements inside `Triggers`, `Principals`, `Settings`, `Actions`.
pub fn task_xml_matches(actual: &str, expected: &str) -> bool {
    let Some(actual_sections) = parse_section_leaves(actual) else {
        return false;
    };
    let Some(expected_sections) = parse_section_leaves(expected) else {
        return false;
    };
    for section in COMPARE_SECTIONS {
        let Some(exp_leaves) = expected_sections
            .iter()
            .find(|(s, _)| s == section)
            .map(|(_, l)| l)
        else {
            return false;
        };
        let Some(act_leaves) = actual_sections
            .iter()
            .find(|(s, _)| s == section)
            .map(|(_, l)| l)
        else {
            return false;
        };
        for (name, val) in exp_leaves {
            if !act_leaves.iter().any(|(an, av)| an == name && av == val) {
                return false;
            }
        }
    }
    true
}

fn xml_unescape(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

type SectionLeaves = (String, Vec<(String, String)>);

fn parse_section_leaves(xml: &str) -> Option<Vec<SectionLeaves>> {
    let mut sections: Vec<SectionLeaves> = Vec::new();
    let mut stack: Vec<(String, bool)> = Vec::new();
    let mut active_section: Option<usize> = None;
    let mut pos = 0usize;
    let bytes = xml.as_bytes();

    while pos < bytes.len() {
        let Some(lt_rel) = xml[pos..].find('<') else {
            break;
        };
        let lt = pos + lt_rel;
        if let Some(sec_idx) = active_section
            && lt > pos
            && let Some((tag, _)) = stack.last()
        {
            let txt = xml_unescape(xml[pos..lt].trim());
            if !txt.is_empty()
                && let Some((_, has_child)) = stack.last()
                && !*has_child
            {
                sections[sec_idx].1.push((tag.clone(), txt));
            }
        }

        if xml[lt..].starts_with("<?") {
            let end = xml[lt..].find("?>")?;
            pos = lt + end + 2;
            continue;
        }
        if xml[lt..].starts_with("<!--") {
            let end = xml[lt..].find("-->")?;
            pos = lt + end + 3;
            continue;
        }
        let gt_rel = xml[lt..].find('>')?;
        let gt = lt + gt_rel;
        let inner = xml[lt + 1..gt].trim();
        if let Some(stripped) = inner.strip_prefix('/') {
            let name = stripped.trim();
            let local = name.rsplit(':').next().unwrap_or(name);
            while let Some((top, _)) = stack.pop() {
                if COMPARE_SECTIONS.contains(&top.as_str()) {
                    active_section = None;
                }
                if top == local {
                    break;
                }
            }
        } else {
            let self_closing = inner.ends_with('/');
            let header = inner.trim_end_matches('/').trim();
            let raw_name = header.split_whitespace().next().unwrap_or("");
            let local = raw_name.rsplit(':').next().unwrap_or(raw_name).to_string();
            if let Some((_, has_child)) = stack.last_mut() {
                *has_child = true;
            }
            if !self_closing {
                if COMPARE_SECTIONS.contains(&local.as_str()) && active_section.is_none() {
                    active_section = Some(sections.len());
                    sections.push((local.clone(), Vec::new()));
                }
                stack.push((local, false));
            }
        }
        pos = gt + 1;
    }
    Some(sections)
}

pub fn current_user_sid() -> Result<String> {
    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Valid token handle opened by OpenProcessToken.
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    let mut token = HANDLE::default();
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle; `token` receives the opened handle.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token)
            .map_err(|e| anyhow!("OpenProcessToken failed: {e}"))?;
    }
    let guard = HandleGuard(token);

    let mut needed = 0u32;
    // SAFETY: Querying required byte length first with `None` buffer.
    let _ = unsafe { GetTokenInformation(guard.0, TokenUser, None, 0, &raw mut needed) };
    if needed == 0 {
        return Err(anyhow!("GetTokenInformation returned 0 buffer size"));
    }
    let mut buf = vec![0u8; needed as usize];
    // SAFETY: `buf` has exact size `needed` aligned cleanly via cast to `TOKEN_USER`.
    unsafe {
        GetTokenInformation(
            guard.0,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &raw mut needed,
        )
        .map_err(|e| anyhow!("GetTokenInformation failed: {e}"))?;
    }
    #[expect(clippy::cast_ptr_alignment)]
    let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };
    let mut sid_w = PWSTR::null();
    // SAFETY: `user.User.Sid` points inside `buf`; `ConvertSidToStringSidW` allocates via LocalAlloc.
    unsafe {
        ConvertSidToStringSidW(user.User.Sid, &raw mut sid_w)
            .map_err(|e| anyhow!("ConvertSidToStringSidW failed: {e}"))?;
    }
    let mut len = 0usize;
    // SAFETY: `sid_w` is null-terminated UTF-16 returned by `ConvertSidToStringSidW`.
    unsafe {
        while *sid_w.0.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(sid_w.0, len);
        let sid_str = OsString::from_wide(slice).to_string_lossy().into_owned();
        let _ = LocalFree(Some(HLOCAL(sid_w.0.cast())));
        Ok(sid_str)
    }
}

pub fn is_current_process_administrator() -> bool {
    let mut sid_buf = [0u8; 68];
    let mut cb = sid_buf.len() as u32;
    let psid = PSID(sid_buf.as_mut_ptr().cast());
    // SAFETY: Stack buffer >= SECURITY_MAX_SID_SIZE (68 bytes).
    let ok =
        unsafe { CreateWellKnownSid(WinBuiltinAdministratorsSid, None, Some(psid), &raw mut cb) };
    if ok.is_err() {
        return false;
    }
    let mut is_member = windows::core::BOOL::from(false);
    // SAFETY: Checks effective current process token membership against Builtin Administrators SID.
    if unsafe { CheckTokenMembership(None, psid, &raw mut is_member) }.is_err() {
        return false;
    }
    is_member.as_bool()
}

struct VariantGuard(VARIANT);

impl VariantGuard {
    fn from_str(value: &str) -> Self {
        let mut variant = VARIANT::default();
        let inner = VARIANT_0 {
            Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                vt: VT_BSTR,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: VARIANT_0_0_0 {
                    bstrVal: ManuallyDrop::new(BSTR::from(value)),
                },
            }),
        };
        variant.Anonymous = inner;
        Self(variant)
    }

    fn empty() -> Self {
        Self(VARIANT::default())
    }
}

impl Drop for VariantGuard {
    fn drop(&mut self) {
        // SAFETY: Releases owned BSTR / inner variant fields initialized by VariantGuard constructors.
        unsafe {
            let _ = VariantClear(&raw mut self.0);
        }
    }
}

fn connect_root_folder() -> Result<ITaskFolder, StartupError> {
    ensure_com_sta();
    // SAFETY: COM STA initialized on current thread; TaskScheduler CLSID creates local scheduler service.
    let service: ITaskService = unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_ALL) }
        .map_err(|e| StartupError::Message(format!("CoCreateInstance(TaskScheduler): {e}")))?;
    let empty = VariantGuard::empty();
    // SAFETY: Connecting to local machine with default user credentials via four VT_EMPTY variants.
    unsafe { service.Connect(&empty.0, &empty.0, &empty.0, &empty.0) }
        .map_err(|e| StartupError::Message(format!("ITaskService::Connect: {e}")))?;
    // SAFETY: Root task folder `"\"`.
    unsafe { service.GetFolder(&BSTR::from(r"\")) }
        .map_err(|e| StartupError::Message(format!("ITaskService::GetFolder: {e}")))
}

/// Checks whether LaunchPad startup is currently enabled via Task Scheduler or HKCU `Run`.
/// Always returns `false` when `LAUNCHPAD_NO_REGISTER=1`.
pub fn is_enabled() -> bool {
    if registration_disabled() {
        return false;
    }
    if let Ok(sid) = current_user_sid()
        && let Ok(folder) = connect_root_folder()
    {
        let task_name = task_name_for_sid(&sid);
        // SAFETY: Calling ITaskFolder::GetTask + IRegisteredTask::Enabled on connected COM interface.
        if let Ok(task) = unsafe { folder.GetTask(&BSTR::from(task_name.as_str())) }
            && unsafe { task.Enabled() }.is_ok_and(|b| b.as_bool())
        {
            return true;
        }
    }
    hkcu_has_value(RUN_KEY_PATH, RUN_VALUE_NAME)
}

fn signature(enabled: bool, administrator: bool, exe: &Path) -> String {
    format!("{enabled}|{}|{}", enabled && administrator, exe.display())
}

fn map_com_error(err: windows::core::Error, context: &str) -> StartupError {
    if err.code().0 == E_ACCESSDENIED.0 {
        StartupError::AccessDenied
    } else {
        StartupError::Message(format!("{context}: {err}"))
    }
}

fn apply_enabled_internal(enabled: bool, administrator: bool) -> Result<(), StartupError> {
    if registration_disabled() {
        return Ok(());
    }
    let exe = std::env::current_exe()
        .map_err(|e| StartupError::Message(format!("current_exe failed: {e}")))?;
    let sig = signature(enabled, administrator, &exe);
    if APPLIED_SIGNATURE
        .lock()
        .ok()
        .is_some_and(|g| g.as_deref() == Some(sig.as_str()))
    {
        return Ok(());
    }

    let user_sid =
        current_user_sid().map_err(|e| StartupError::Message(format!("current_user_sid: {e}")))?;
    let task_name = task_name_for_sid(&user_sid);

    let mut task_ready = false;
    let mut existing_task = false;
    let task_result: Result<(), StartupError> = (|| {
        let folder = connect_root_folder()?;
        if enabled {
            let xml = build_task_xml(&exe, &user_sid, administrator);
            let existing: Option<IRegisteredTask> =
                // SAFETY: Valid BSTR task name on connected ITaskFolder.
                match unsafe { folder.GetTask(&BSTR::from(task_name.as_str())) } {
                    Ok(t) => Some(t),
                    Err(e) if e.code().0 == ERROR_FILE_NOT_FOUND_HRESULT => None,
                    Err(e) => return Err(map_com_error(e, "GetTask")),
                };
            existing_task = existing.is_some();

            let needs_register = match &existing {
                None => true,
                Some(task) => {
                    let is_on = unsafe { task.Enabled() }.is_ok_and(|b| b.as_bool());
                    let cur_xml = unsafe { task.Xml() }
                        .map(|b| String::from_utf16_lossy(&b))
                        .unwrap_or_default();
                    !is_on || !task_xml_matches(&cur_xml, &xml)
                }
            };
            if needs_register {
                if administrator && !is_current_process_administrator() {
                    return Err(StartupError::AccessDenied);
                }
                drop(existing);
                let user_var = VariantGuard::from_str(&user_sid);
                let empty = VariantGuard::empty();
                // SAFETY: All COM BSTR and VARIANT parameters are valid for the call lifetime.
                unsafe {
                    folder.RegisterTask(
                        &BSTR::from(task_name.as_str()),
                        &BSTR::from(xml.as_str()),
                        TASK_CREATE_OR_UPDATE.0,
                        &user_var.0,
                        &empty.0,
                        TASK_LOGON_INTERACTIVE_TOKEN,
                        &empty.0,
                    )
                }
                .map_err(|e| map_com_error(e, "RegisterTask"))?;
            }
        } else {
            // SAFETY: Valid BSTR task name on connected ITaskFolder.
            match unsafe { folder.DeleteTask(&BSTR::from(task_name.as_str()), 0) } {
                Ok(()) => {}
                Err(e) if e.code().0 == ERROR_FILE_NOT_FOUND_HRESULT => {}
                Err(e) => return Err(map_com_error(e, "DeleteTask")),
            }
        }
        Ok(())
    })();

    match task_result {
        Ok(()) => task_ready = true,
        Err(err) => {
            if administrator
                || !enabled
                || existing_task
                || matches!(err, StartupError::AccessDenied)
            {
                return Err(err);
            }
        }
    }

    if enabled && !task_ready {
        hkcu_set_sz(RUN_KEY_PATH, RUN_VALUE_NAME, &build_run_command(&exe))
            .map_err(|e| StartupError::Message(e.to_string()))?;
    } else {
        hkcu_delete_value(RUN_KEY_PATH, RUN_VALUE_NAME)
            .map_err(|e| StartupError::Message(e.to_string()))?;
    }

    if task_ready && let Ok(mut guard) = APPLIED_SIGNATURE.lock() {
        *guard = Some(sig);
    }
    Ok(())
}

/// Synchronizes startup task / HKCU `Run` asynchronously on a single serialized worker thread.
/// Does nothing when `LAUNCHPAD_NO_REGISTER=1`.
pub fn set_enabled_async(enabled: bool, administrator: bool) {
    if registration_disabled() {
        return;
    }
    let tx = ASYNC_TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<(bool, bool)>();
        let _ = std::thread::Builder::new()
            .name("lp-startup-sync".to_string())
            .spawn(move || {
                for (en, adm) in rx {
                    let _guard = STARTUP_GATE.lock();
                    let _ = apply_enabled_internal(en, adm);
                }
            });
        tx
    });
    let _ = tx.send((enabled, administrator));
}

/// Explicitly applies startup setting from Settings UI, triggering UAC elevation if required.
/// Immediately succeeds as a no-op when `LAUNCHPAD_NO_REGISTER=1`.
pub fn configure_blocking(enabled: bool, administrator: bool) -> Result<(), StartupError> {
    if registration_disabled() {
        return Ok(());
    }
    let _guard = STARTUP_GATE.lock();
    match apply_enabled_internal(enabled, administrator) {
        Ok(()) => Ok(()),
        Err(StartupError::AccessDenied) => {
            let exe = std::env::current_exe()
                .map_err(|e| StartupError::Message(format!("current_exe: {e}")))?;
            let sid = current_user_sid().map_err(|e| StartupError::Message(format!("sid: {e}")))?;
            let args = build_configure_arguments(enabled, administrator, &sid);
            run_elevated_helper(&exe, &args)?;
            let sig = signature(enabled, administrator, &exe);
            if let Ok(mut applied) = APPLIED_SIGNATURE.lock() {
                *applied = Some(sig);
            }
            Ok(())
        }
        Err(other) => Err(other),
    }
}

fn run_elevated_helper(exe: &Path, arguments: &str) -> Result<(), StartupError> {
    let verb_w = to_wide_null("runas");
    let file_w = to_wide_null(exe);
    let args_w = to_wide_null(arguments);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb_w.as_ptr()),
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: PCWSTR(args_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info.cbSize` is set and all wide string buffers outlive `ShellExecuteExW`.
    if let Err(err) = unsafe { ShellExecuteExW(&raw mut info) } {
        let code = (err.code().0 as u32) & 0xFFFF;
        if code == ERROR_CANCELLED_WIN32 {
            return Err(StartupError::Cancelled);
        }
        return Err(StartupError::Message(format!("ShellExecuteExW: {err}")));
    }
    if info.hProcess.is_invalid() {
        return Err(StartupError::Message(
            "Unable to start elevated startup helper.".to_string(),
        ));
    }
    // SAFETY: Valid process handle returned by `ShellExecuteExW` with `SEE_MASK_NOCLOSEPROCESS`.
    unsafe {
        let wait = WaitForSingleObject(info.hProcess, INFINITE);
        let mut exit_code = 1u32;
        let got_exit = GetExitCodeProcess(info.hProcess, &raw mut exit_code).is_ok();
        let _ = CloseHandle(info.hProcess);
        if wait != WAIT_OBJECT_0 || !got_exit || exit_code != 0 {
            return Err(StartupError::Message(format!(
                "Startup helper failed: {exit_code}"
            )));
        }
    }
    Ok(())
}

/// Entrypoint for `--configure-startup <administrator|standard|disabled> <sid>` before single-instance locking.
pub fn run_configuration_helper<S: AsRef<str>>(args: &[S]) -> Option<i32> {
    let parsed = parse_configure_startup(args)?;
    let Ok(cmd) = parsed else {
        return Some(1);
    };
    let Ok(sid) = current_user_sid() else {
        return Some(3);
    };
    if cmd.user_sid != sid || !is_current_process_administrator() {
        return Some(2);
    }
    if registration_disabled() {
        return Some(0);
    }
    let (enabled, admin) = match cmd.mode {
        ConfigureStartupMode::Administrator => (true, true),
        ConfigureStartupMode::Standard => (true, false),
        ConfigureStartupMode::Disabled => (false, false),
    };
    match apply_enabled_internal(enabled, admin) {
        Ok(()) => Some(0),
        Err(_) => Some(3),
    }
}
