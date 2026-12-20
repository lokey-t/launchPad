use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use crossbeam_channel::{Receiver, Sender, unbounded};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_IO_PENDING, ERROR_PIPE_BUSY, FALSE, GENERIC_WRITE,
    GetLastError, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_APPCONTAINER_INFORMATION,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TOKEN_USER, TokenAppContainerSid, TokenIntegrityLevel,
    TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_READ_ATTRIBUTES,
    FILE_SHARE_NONE, FlushFileBuffers, OPEN_EXISTING, PIPE_ACCESS_INBOUND, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
    PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT, WaitNamedPipeW,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, OpenProcessToken, ReleaseMutex, SetEvent,
    WaitForMultipleObjects,
};
use windows::Win32::System::WindowsProgramming::GetUserNameW;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::{PCWSTR, PWSTR};

use crate::args::{is_associated_extension, is_fully_qualified_windows_path};
use crate::util::{from_wide_null, to_wide_null};

pub const DEFAULT_MUTEX_NAME: &str = "LaunchPad_SingleInstance";
pub const SHOW_MAIN_COMMAND: &str = "LaunchPad.ShowMain";
pub const EXIT_FOR_UPDATE_COMMAND: &str = "LaunchPad.ExitForUpdate";
pub const ADD_COMMAND_PREFIX: &str = "LaunchPad.Add:";
pub const MAX_ADD_LINE_LEN: usize = 200_000;
pub const MAX_PATH_LINE_LEN: usize = 32_767;
const PIPE_IO_TIMEOUT_MS: u32 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipeCommand {
    ShowMain,
    ExitForUpdate,
    Add(PathBuf),
    OpenAssociated(PathBuf),
}

impl PipeCommand {
    /// Encodes a command using the exact single-line UTF-8 protocol shared with C# / installer.
    pub fn encode(&self) -> Result<String> {
        match self {
            Self::ShowMain => Ok(SHOW_MAIN_COMMAND.to_string()),
            Self::ExitForUpdate => Ok(EXIT_FOR_UPDATE_COMMAND.to_string()),
            Self::Add(path) => {
                let s = path.to_string_lossy();
                if !is_fully_qualified_windows_path(&s) {
                    return Err(anyhow!("Add path must be fully qualified: {s}"));
                }
                let encoded = format!("{ADD_COMMAND_PREFIX}{}", serde_json::to_string(s.as_ref())?);
                if encoded.len() > MAX_ADD_LINE_LEN {
                    return Err(anyhow!("Add command exceeds max length"));
                }
                Ok(encoded)
            }
            Self::OpenAssociated(path) => {
                let s = path.to_string_lossy();
                if s.len() > MAX_PATH_LINE_LEN
                    || !is_fully_qualified_windows_path(&s)
                    || !is_associated_extension(path)
                {
                    return Err(anyhow!("Invalid associated file path: {s}"));
                }
                Ok(s.into_owned())
            }
        }
    }

    /// Decodes a single UTF-8 protocol line, rejecting invalid paths or oversized payloads.
    pub fn decode(raw_line: &str) -> Option<Self> {
        let line = raw_line
            .strip_prefix('\u{FEFF}')
            .unwrap_or(raw_line)
            .trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            return None;
        }
        if line == SHOW_MAIN_COMMAND {
            return Some(Self::ShowMain);
        }
        if line == EXIT_FOR_UPDATE_COMMAND {
            return Some(Self::ExitForUpdate);
        }
        if let Some(json_part) = line.strip_prefix(ADD_COMMAND_PREFIX) {
            if line.len() > MAX_ADD_LINE_LEN {
                return None;
            }
            let imported = serde_json::from_str::<String>(json_part).ok()?;
            if is_fully_qualified_windows_path(&imported) {
                return Some(Self::Add(PathBuf::from(imported)));
            }
            return None;
        }
        if line.len() <= MAX_PATH_LINE_LEN && is_fully_qualified_windows_path(line) {
            let p = PathBuf::from(line);
            if is_associated_extension(&p) {
                return Some(Self::OpenAssociated(p));
            }
        }
        None
    }
}

pub fn default_pipe_name() -> String {
    format!("LaunchPad.Backup.{}", current_username())
}

fn full_pipe_path(pipe_name: &str) -> String {
    if pipe_name.starts_with(r"\\.\pipe\") {
        pipe_name.to_string()
    } else {
        format!(r"\\.\pipe\{pipe_name}")
    }
}

fn current_username() -> String {
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` has capacity `len` u16 elements.
    if unsafe { GetUserNameW(Some(PWSTR(buf.as_mut_ptr())), &raw mut len) }.is_ok() && len > 0 {
        return from_wide_null(&buf);
    }
    std::env::var("USERNAME").unwrap_or_else(|_| "User".to_string())
}

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

// SAFETY: Win32 mutex HANDLE is owned solely by this guard until Drop.
unsafe impl Send for SingleInstanceGuard {}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        // SAFETY: Valid mutex handle acquired by `acquire_single_instance`.
        unsafe {
            let _ = ReleaseMutex(self.handle);
            let _ = CloseHandle(self.handle);
        }
    }
}

pub enum InstanceLock {
    Primary(SingleInstanceGuard),
    Secondary,
}

pub fn acquire_single_instance(mutex_name: &str) -> Result<InstanceLock> {
    let wide = to_wide_null(mutex_name);
    // SAFETY: `wide` is null-terminated; last error checked immediately to detect `ERROR_ALREADY_EXISTS`.
    unsafe {
        let handle = CreateMutexW(None, true, PCWSTR(wide.as_ptr()))
            .map_err(|e| anyhow!("CreateMutexW failed: {e}"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return Ok(InstanceLock::Secondary);
        }
        Ok(InstanceLock::Primary(SingleInstanceGuard { handle }))
    }
}

/// Connects to an existing instance's named pipe (5s timeout), grants foreground focus, and writes one UTF-8 line.
pub fn forward_command(pipe_name: &str, cmd: &PipeCommand) -> Result<()> {
    let encoded = cmd.encode()?;
    let payload = format!("{encoded}\r\n");
    let pipe_path = to_wide_null(full_pipe_path(pipe_name));
    let deadline = Instant::now() + Duration::from_millis(u64::from(PIPE_IO_TIMEOUT_MS));

    loop {
        // SAFETY: Valid null-terminated pipe path.
        let handle_res = unsafe {
            CreateFileW(
                PCWSTR(pipe_path.as_ptr()),
                GENERIC_WRITE.0 | FILE_READ_ATTRIBUTES.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };

        match handle_res {
            Ok(handle) => {
                // SAFETY: Valid open pipe handle; closed before returning.
                let write_res = unsafe {
                    let mut pid = 0u32;
                    if GetNamedPipeServerProcessId(handle, &raw mut pid).is_ok() && pid != 0 {
                        let _ = AllowSetForegroundWindow(pid);
                    }
                    let mut written = 0u32;
                    let ok = WriteFile(
                        handle,
                        Some(payload.as_bytes()),
                        Some(&raw mut written),
                        None,
                    );
                    let _ = FlushFileBuffers(handle);
                    let _ = CloseHandle(handle);
                    ok
                };
                return write_res.map_err(|e| anyhow!("WriteFile to pipe failed: {e}"));
            }
            Err(err) => {
                let now = Instant::now();
                if now >= deadline {
                    return Err(anyhow!("connect to named pipe timed out: {err}"));
                }
                let remaining_ms =
                    deadline.saturating_duration_since(now).as_millis().max(1) as u32;
                // SAFETY: Valid `GetLastError` check and null-terminated pipe path.
                let last_err = unsafe { GetLastError() };
                if last_err == ERROR_PIPE_BUSY {
                    unsafe {
                        let _ = WaitNamedPipeW(PCWSTR(pipe_path.as_ptr()), remaining_ms.min(250));
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
    }
}

type WakeCallback = Arc<dyn Fn(&PipeCommand) + Send + Sync>;

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Valid kernel handle owned by this wrapper.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

pub struct PipeServer {
    stop_flag: Arc<AtomicBool>,
    stop_event: HANDLE,
    rx: Receiver<PipeCommand>,
    thread: Option<JoinHandle<()>>,
}

// SAFETY: `stop_event` is an OS event HANDLE signaled via `SetEvent` during shutdown.
unsafe impl Send for PipeServer {}
unsafe impl Sync for PipeServer {}

impl PipeServer {
    pub fn start(
        pipe_name: &str,
        wake_cb: impl Fn(&PipeCommand) + Send + Sync + 'static,
    ) -> Result<Self> {
        let (tx, rx) = unbounded::<PipeCommand>();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_event =
            // SAFETY: Manual-reset unnamed event for clean overlapped cancellation.
            unsafe { CreateEventW(None, true, false, PCWSTR::null()) }
                .map_err(|e| anyhow!("CreateEventW failed: {e}"))?;

        let pipe_path = full_pipe_path(pipe_name);
        let stop_flag_bg = Arc::clone(&stop_flag);
        let stop_event_raw = stop_event.0 as isize;
        let wake = Arc::new(wake_cb);

        let (ready_tx, ready_rx) = crossbeam_channel::bounded::<()>(1);

        let thread = std::thread::Builder::new()
            .name("lp-pipe-server".to_string())
            .spawn(move || {
                let stop_ev = HANDLE(stop_event_raw as *mut c_void);
                run_pipe_server(&pipe_path, stop_flag_bg, stop_ev, tx, wake, Some(ready_tx));
            })?;

        let _ = ready_rx.recv();

        Ok(Self {
            stop_flag,
            stop_event,
            rx,
            thread: Some(thread),
        })
    }

    pub fn receiver(&self) -> &Receiver<PipeCommand> {
        &self.rx
    }
}

impl Drop for PipeServer {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        // SAFETY: Valid event handle until thread joins and we close it below.
        unsafe {
            let _ = SetEvent(self.stop_event);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // SAFETY: Server thread has joined; safe to close event handle.
        unsafe {
            let _ = CloseHandle(self.stop_event);
        }
    }
}

struct CurrentUserSd {
    ptr: PSECURITY_DESCRIPTOR,
}

impl Drop for CurrentUserSd {
    fn drop(&mut self) {
        if !self.ptr.0.is_null() {
            // SAFETY: Allocated by `ConvertStringSecurityDescriptorToSecurityDescriptorW`.
            unsafe {
                let _ = LocalFree(Some(HLOCAL(self.ptr.0)));
            }
        }
    }
}

fn current_user_security_descriptor() -> Result<CurrentUserSd> {
    // SAFETY: Queries current process token user SID and builds `D:(A;;GA;;;<SID>)` SDDL descriptor.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token)
            .map_err(|e| anyhow!("OpenProcessToken failed: {e}"))?;
        let _token_guard = OwnedHandle(token);

        let mut needed = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &raw mut needed);
        if needed == 0 {
            return Err(anyhow!("GetTokenInformation returned size 0"));
        }
        let mut buf = vec![0u8; needed as usize];
        GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &raw mut needed,
        )
        .map_err(|e| anyhow!("GetTokenInformation failed: {e}"))?;

        let user = &*(buf.as_ptr().cast::<TOKEN_USER>());
        let user_sid = sid_to_string(user.User.Sid)?;

        let app_container_ace = token_app_container_sid_string(token)
            .map(|ac| format!("(A;;GA;;;{ac})"))
            .unwrap_or_default();
        let integrity_sacl = token_integrity_sid_string(token)
            .map(|il| format!("S:(ML;;NW;;;{il})"))
            .unwrap_or_default();

        let sddl = to_wide_null(format!(
            "D:(A;;GA;;;{user_sid}){app_container_ace}{integrity_sacl}"
        ));
        let mut psd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &raw mut psd,
            None,
        )
        .map_err(|e| anyhow!("ConvertStringSecurityDescriptorToSecurityDescriptorW failed: {e}"))?;

        Ok(CurrentUserSd { ptr: psd })
    }
}

unsafe fn sid_to_string(sid: windows::Win32::Security::PSID) -> Result<String> {
    let mut sid_str = PWSTR::null();
    unsafe {
        ConvertSidToStringSidW(sid, &raw mut sid_str)
            .map_err(|e| anyhow!("ConvertSidToStringSidW failed: {e}"))?;
        let mut len = 0usize;
        while *sid_str.0.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(sid_str.0, len));
        let _ = LocalFree(Some(HLOCAL(sid_str.0.cast())));
        Ok(s)
    }
}

unsafe fn token_app_container_sid_string(token: HANDLE) -> Option<String> {
    let mut needed = 0u32;
    unsafe {
        let _ = GetTokenInformation(token, TokenAppContainerSid, None, 0, &raw mut needed);
        if needed == 0 {
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        GetTokenInformation(
            token,
            TokenAppContainerSid,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &raw mut needed,
        )
        .ok()?;
        let info = &*(buf.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>());
        if info.TokenAppContainer.0.is_null() {
            return None;
        }
        sid_to_string(info.TokenAppContainer).ok()
    }
}

unsafe fn token_integrity_sid_string(token: HANDLE) -> Option<String> {
    let mut needed = 0u32;
    unsafe {
        let _ = GetTokenInformation(token, TokenIntegrityLevel, None, 0, &raw mut needed);
        if needed == 0 {
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &raw mut needed,
        )
        .ok()?;
        let tml = &*(buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>());
        sid_to_string(tml.Label.Sid).ok()
    }
}

fn run_pipe_server(
    pipe_path: &str,
    stop_flag: Arc<AtomicBool>,
    stop_event: HANDLE,
    tx: Sender<PipeCommand>,
    wake: WakeCallback,
    mut ready_tx: Option<Sender<()>>,
) {
    let wide_name = to_wide_null(pipe_path);
    let sd = current_user_security_descriptor().ok();

    while !stop_flag.load(Ordering::Acquire) {
        let sa = sd.as_ref().map(|s| SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: s.ptr.0,
            bInheritHandle: FALSE,
        });
        let sa_ptr = sa.as_ref().map(|s| s as *const SECURITY_ATTRIBUTES);

        // SAFETY: Valid null-terminated pipe name and optional current-user SECURITY_ATTRIBUTES.
        let pipe = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide_name.as_ptr()),
                PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                0,
                65_536,
                PIPE_IO_TIMEOUT_MS,
                sa_ptr,
            )
        };
        if pipe.is_invalid() {
            if let Some(r) = ready_tx.take() {
                let _ = r.send(());
            }
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        if let Some(r) = ready_tx.take() {
            let _ = r.send(());
        }
        let pipe_guard = OwnedHandle(pipe);

        // SAFETY: Auto-reset overlapped event for ConnectNamedPipe/ReadFile.
        let Ok(io_event) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) }) else {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        };
        let _io_guard = OwnedHandle(io_event);

        if !wait_for_connection(pipe_guard.0, io_event, stop_event, &stop_flag) {
            break;
        }

        if let Some(line) = read_pipe_line_with_timeout(pipe_guard.0, io_event, stop_event)
            && let Some(cmd) = PipeCommand::decode(&line)
        {
            let _ = tx.send(cmd.clone());
            wake(&cmd);
        }

        // SAFETY: Valid connected pipe handle.
        unsafe {
            let _ = DisconnectNamedPipe(pipe_guard.0);
        }
    }
}

fn wait_for_connection(
    pipe: HANDLE,
    io_event: HANDLE,
    stop_event: HANDLE,
    stop_flag: &AtomicBool,
) -> bool {
    let mut ov = OVERLAPPED {
        hEvent: io_event,
        ..Default::default()
    };
    // SAFETY: `pipe` was created with `FILE_FLAG_OVERLAPPED` and `ov` remains alive until wait completes.
    let res = unsafe { ConnectNamedPipe(pipe, Some(&raw mut ov)) };
    if res.is_ok() {
        return !stop_flag.load(Ordering::Acquire);
    }
    // SAFETY: Immediate check of thread-local last error.
    let err = unsafe { GetLastError() };
    // ERROR_PIPE_CONNECTED (535) means a client connected between CreateNamedPipeW and ConnectNamedPipe.
    if err.0 == 535 {
        return !stop_flag.load(Ordering::Acquire);
    }
    if err != ERROR_IO_PENDING {
        return false;
    }

    let handles = [io_event, stop_event];
    // SAFETY: Both event handles are valid until function returns; overlapped cancelled if stopped.
    let wait = unsafe { WaitForMultipleObjects(&handles, false, u32::MAX) };
    if wait == WAIT_OBJECT_0 && !stop_flag.load(Ordering::Acquire) {
        let mut dummy = 0u32;
        unsafe { GetOverlappedResult(pipe, &ov, &raw mut dummy, false).is_ok() }
    } else {
        unsafe {
            let _ = windows::Win32::System::IO::CancelIo(pipe);
        }
        false
    }
}

fn read_pipe_line_with_timeout(
    pipe: HANDLE,
    io_event: HANDLE,
    stop_event: HANDLE,
) -> Option<String> {
    let deadline = Instant::now() + Duration::from_millis(u64::from(PIPE_IO_TIMEOUT_MS));
    let mut bytes = Vec::<u8>::new();
    let mut chunk = [0u8; 4096];
    let max_bytes = MAX_ADD_LINE_LEN + 16;

    loop {
        let now = Instant::now();
        if now >= deadline {
            return None;
        }
        let rem_ms = deadline.saturating_duration_since(now).as_millis().max(1) as u32;

        // SAFETY: Valid event handle.
        unsafe {
            let _ = windows::Win32::System::Threading::ResetEvent(io_event);
        }
        let mut ov = OVERLAPPED {
            hEvent: io_event,
            ..Default::default()
        };
        let mut read_len = 0u32;
        // SAFETY: `chunk` and `ov` stay pinned until overlapped I/O completes or is cancelled.
        let read_res = unsafe {
            ReadFile(
                pipe,
                Some(&mut chunk),
                Some(&raw mut read_len),
                Some(&raw mut ov),
            )
        };

        let got_bytes = if read_res.is_ok() {
            read_len as usize
        } else {
            // SAFETY: Immediate thread-local last error check.
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                break;
            }
            let handles = [io_event, stop_event];
            // SAFETY: Valid event handles; CancelIo called on timeout or stop.
            let wait = unsafe { WaitForMultipleObjects(&handles, false, rem_ms) };
            if wait != WAIT_OBJECT_0 {
                unsafe {
                    let _ = windows::Win32::System::IO::CancelIo(pipe);
                    let mut dummy = 0u32;
                    let _ = GetOverlappedResult(pipe, &ov, &raw mut dummy, true);
                }
                return None;
            }
            let mut transferred = 0u32;
            // SAFETY: IO signaled complete.
            if unsafe { GetOverlappedResult(pipe, &ov, &raw mut transferred, false) }.is_err() {
                break;
            }
            transferred as usize
        };

        if got_bytes == 0 {
            break;
        }
        let slice = &chunk[..got_bytes];
        if let Some(nl) = slice.iter().position(|&b| b == b'\n') {
            bytes.extend_from_slice(&slice[..nl]);
            if bytes.len() > max_bytes {
                return None;
            }
            break;
        }
        bytes.extend_from_slice(slice);
        if bytes.len() > max_bytes {
            return None;
        }
    }

    String::from_utf8(bytes).ok()
}
