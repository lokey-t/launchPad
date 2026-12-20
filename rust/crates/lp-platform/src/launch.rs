use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;

use anyhow::{Result, anyhow};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM};
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, ILCreateFromPathW,
    ILFree, IShellLinkW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHFILEOPSTRUCTW,
    SHFileOperationW, SHOP_FILEPATH, SHObjectProperties, SHOpenFolderAndSelectItems,
    SLGP_UNCPRIORITY, ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXDRAG, SM_CYDRAG, SW_SHOWNORMAL,
};
use windows::core::{Interface, PCWSTR};

use crate::util::{ensure_com_sta, from_wide_null, to_wide_null};
use crate::window::WindowHandle;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LnkInfo {
    pub target: String,
    pub args: Option<String>,
    pub workdir: Option<String>,
}

/// Launches an application, file, shortcut, or URL using Win32 `ShellExecuteExW`.
pub fn launch(path: &str, args: Option<&str>, workdir: Option<&str>) -> Result<()> {
    if path.trim().is_empty() {
        return Err(anyhow!("empty launch path"));
    }
    ensure_com_sta();

    let file_w = to_wide_null(path);
    let args_w = args.filter(|s| !s.is_empty()).map(to_wide_null);
    let dir_w = workdir.filter(|s| !s.is_empty()).map(to_wide_null);

    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: args_w
            .as_ref()
            .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
        lpDirectory: dir_w
            .as_ref()
            .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    // SAFETY: `info.cbSize` is set and all wide string buffers outlive `ShellExecuteExW`.
    unsafe {
        ShellExecuteExW(&raw mut info).map_err(|e| anyhow!("ShellExecuteExW failed: {e}"))?;
    }
    Ok(())
}

/// Opens Windows Explorer and selects the given file or folder via `SHOpenFolderAndSelectItems`.
pub fn open_location(path: &Path) -> Result<()> {
    ensure_com_sta();
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let wide = to_wide_null(full.as_os_str());
    // SAFETY: `ILCreateFromPathW` returns an allocated PIDL that we release with `ILFree`.
    unsafe {
        let pidl = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
        if pidl.is_null() {
            return Err(anyhow!(
                "path not found in shell namespace: {}",
                path.display()
            ));
        }
        let res = SHOpenFolderAndSelectItems(pidl, None, 0);
        ILFree(Some(pidl));
        res.map_err(|e| anyhow!("SHOpenFolderAndSelectItems failed: {e}"))
    }
}

/// Opens the native Windows file/folder Properties dialog via `SHObjectProperties`.
pub fn show_properties(owner: Option<WindowHandle>, path: &Path) -> Result<()> {
    ensure_com_sta();
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let wide = to_wide_null(full.as_os_str());
    let hwnd = owner.map(|w| HWND(w.raw_hwnd() as *mut c_void));
    // SAFETY: Valid wide path string and optional owner HWND.
    let ok =
        unsafe { SHObjectProperties(hwnd, SHOP_FILEPATH, PCWSTR(wide.as_ptr()), PCWSTR::null()) };
    if ok.as_bool() {
        Ok(())
    } else {
        Err(anyhow!("SHObjectProperties failed for {}", path.display()))
    }
}

/// Resolves target, arguments, and working directory of a `.lnk` shortcut file.
pub fn resolve_lnk(path: &Path) -> Option<LnkInfo> {
    if !path.exists() {
        return None;
    }
    ensure_com_sta();
    let wide = to_wide_null(path.as_os_str());

    // SAFETY: COM STA is initialized; `IShellLinkW` and `IPersistFile` are queried and used on this thread.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        persist.Load(PCWSTR(wide.as_ptr()), STGM(0)).ok()?;

        let mut target_buf = [0u16; 1024];
        link.GetPath(
            &mut target_buf,
            std::ptr::null_mut(),
            SLGP_UNCPRIORITY.0 as u32,
        )
        .ok()?;
        let target = from_wide_null(&target_buf);
        if target.trim().is_empty() {
            return None;
        }

        let mut args_buf = [0u16; 2048];
        let args = link
            .GetArguments(&mut args_buf)
            .ok()
            .map(|()| from_wide_null(&args_buf))
            .filter(|s| !s.is_empty());

        let mut dir_buf = [0u16; 1024];
        let workdir = link
            .GetWorkingDirectory(&mut dir_buf)
            .ok()
            .map(|()| from_wide_null(&dir_buf))
            .filter(|s| !s.is_empty());

        Some(LnkInfo {
            target,
            args,
            workdir,
        })
    }
}

/// Opens Windows PowerShell in the target directory (or parent directory of a file).
pub fn open_in_terminal(path: &Path) -> Result<()> {
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = if full.is_dir() {
        full
    } else {
        full.parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| anyhow!("path has no parent directory: {}", path.display()))?
    };
    let sys_dir = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    let ps = sys_dir.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let dir_str = strip_unc_prefix(&dir);
    launch(&ps.to_string_lossy(), None, Some(&dir_str))
}

/// Sends a file or directory to the Windows Recycle Bin (`SHFileOperationW` with `FOF_ALLOWUNDO`).
pub fn move_to_recycle_bin(path: &Path) -> Result<()> {
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let normalized = strip_unc_prefix(&full);
    if is_drive_root(&normalized) {
        return Err(anyhow!("不能删除磁盘根目录。"));
    }
    if !Path::new(&normalized).exists() {
        return Err(anyhow!("文件已不存在。"));
    }

    let mut wide: Vec<u16> = std::ffi::OsStr::new(&normalized).encode_wide_vec();
    // SHFILEOPSTRUCTW::pFrom requires double-null termination.
    wide.push(0);
    wide.push(0);

    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND::default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_NOERRORUI.0 | FOF_SILENT.0) as u16,
        fAnyOperationsAborted: windows::core::BOOL::from(false),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR::null(),
    };

    // SAFETY: `pFrom` is double-null-terminated and outlives `SHFileOperationW`.
    let code = unsafe { SHFileOperationW(&raw mut op) };
    if code != 0 || op.fAnyOperationsAborted.as_bool() {
        return Err(anyhow!("移入回收站失败 (code={code})"));
    }
    Ok(())
}

pub fn double_click_time_ms() -> u32 {
    // SAFETY: Pure OS metric query.
    unsafe { GetDoubleClickTime() }.max(100)
}

pub fn drag_threshold_px() -> (f32, f32) {
    // SAFETY: Pure OS metric query.
    unsafe {
        (
            GetSystemMetrics(SM_CXDRAG).max(4) as f32,
            GetSystemMetrics(SM_CYDRAG).max(4) as f32,
        )
    }
}

pub fn strip_unc_prefix(path: &Path) -> String {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s.into_owned()
    }
}

fn is_drive_root(path: &str) -> bool {
    let trimmed = path.trim_end_matches(['\\', '/']);
    let bytes = trimmed.as_bytes();
    bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

trait EncodeWideExt {
    fn encode_wide_vec(&self) -> Vec<u16>;
}

impl EncodeWideExt for std::ffi::OsStr {
    fn encode_wide_vec(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().collect()
    }
}
