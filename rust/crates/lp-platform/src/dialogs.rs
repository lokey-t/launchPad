use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use anyhow::{Result, anyhow};
use lp_core::i18n::t;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NODEREFERENCELINKS,
    FOS_OVERWRITEPROMPT, FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog,
    IShellItem, SIGDN_FILESYSPATH,
};
use windows::core::{HRESULT, PCWSTR, PWSTR};

use crate::util::{ensure_com_sta, to_wide_null};
use crate::window::WindowHandle;

const HRESULT_ERROR_CANCELLED: HRESULT = HRESULT(0x8007_04C7_u32 as i32);

/// Opens the native multi-select file picker matching C# `AddApp_Click` filters.
pub fn pick_app_files(owner: Option<WindowHandle>) -> Result<Vec<PathBuf>> {
    let filter_apps_name = to_wide_null("应用程序和快捷方式");
    let filter_apps_spec = to_wide_null("*.exe;*.lnk;*.bat;*.cmd;*.url");
    let filter_all_name = to_wide_null("所有文件");
    let filter_all_spec = to_wide_null("*.*");

    let specs = [
        COMDLG_FILTERSPEC {
            pszName: PCWSTR(filter_apps_name.as_ptr()),
            pszSpec: PCWSTR(filter_apps_spec.as_ptr()),
        },
        COMDLG_FILTERSPEC {
            pszName: PCWSTR(filter_all_name.as_ptr()),
            pszSpec: PCWSTR(filter_all_spec.as_ptr()),
        },
    ];
    open_file_dialog(owner, "选择要添加的应用", &specs, true)
}

/// Opens the native single-select image picker matching C# `ChooseEntryIcon` filters.
pub fn pick_icon_file(owner: Option<WindowHandle>) -> Result<Option<PathBuf>> {
    let filter_img_name = to_wide_null("图片与图标");
    let filter_img_spec = to_wide_null("*.png;*.ico;*.jpg;*.jpeg;*.bmp");
    let filter_all_name = to_wide_null("所有文件");
    let filter_all_spec = to_wide_null("*.*");

    let specs = [
        COMDLG_FILTERSPEC {
            pszName: PCWSTR(filter_img_name.as_ptr()),
            pszSpec: PCWSTR(filter_img_spec.as_ptr()),
        },
        COMDLG_FILTERSPEC {
            pszName: PCWSTR(filter_all_name.as_ptr()),
            pszSpec: PCWSTR(filter_all_spec.as_ptr()),
        },
    ];
    let mut list = open_file_dialog(owner, "选择自定义图标", &specs, false)?;
    Ok(list.pop())
}

/// Opens the native single-select background media picker matching C# `ThemeCenterWindow.PickBackground`.
pub fn pick_background_file(owner: Option<WindowHandle>) -> Result<Option<PathBuf>> {
    let filter_bg_name = to_wide_null(t("背景素材"));
    let filter_bg_spec =
        to_wide_null("*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.mp4;*.wmv;*.avi;*.mov;*.m4v");
    let specs = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(filter_bg_name.as_ptr()),
        pszSpec: PCWSTR(filter_bg_spec.as_ptr()),
    }];
    let mut list = open_file_dialog(owner, t("选择背景素材"), &specs, false)?;
    Ok(list.pop())
}

/// Opens the native `.qdtstylebackup` theme import picker matching C# `ThemeCenterWindow.ImportPreset`.
pub fn pick_import_theme_file(owner: Option<WindowHandle>) -> Result<Option<PathBuf>> {
    let label = format!("{} (*.qdtstylebackup)", t("LaunchPad 主题"));
    let filter_name = to_wide_null(&label);
    let filter_spec = to_wide_null("*.qdtstylebackup");
    let specs = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(filter_name.as_ptr()),
        pszSpec: PCWSTR(filter_spec.as_ptr()),
    }];
    let mut list = open_file_dialog(owner, t("导入主题"), &specs, false)?;
    Ok(list.pop())
}

/// Opens the native `.qdtstylebackup` theme export save dialog matching C# `ThemeCenterWindow.ExportPreset`.
pub fn pick_export_theme_file(
    owner: Option<WindowHandle>,
    default_filename: &str,
) -> Result<Option<PathBuf>> {
    ensure_com_sta();
    let label = format!("{} (*.qdtstylebackup)", t("LaunchPad 主题"));
    let filter_name = to_wide_null(&label);
    let filter_spec = to_wide_null("*.qdtstylebackup");
    let specs = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(filter_name.as_ptr()),
        pszSpec: PCWSTR(filter_spec.as_ptr()),
    }];
    let title_w = to_wide_null(t("导出主题"));
    let ext_w = to_wide_null("qdtstylebackup");
    let name_w = to_wide_null(default_filename);
    let owner_hwnd = owner.map(|h| HWND(h.raw_hwnd() as *mut c_void));

    // SAFETY: COM STA initialized on UI thread; all wide buffers and filter specs outlive `Show`.
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| anyhow!("CoCreateInstance(FileSaveDialog) failed: {e}"))?;

        let mut opts = dialog
            .GetOptions()
            .map_err(|e| anyhow!("IFileSaveDialog::GetOptions failed: {e}"))?;
        opts |= FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM;
        dialog
            .SetOptions(opts)
            .map_err(|e| anyhow!("IFileSaveDialog::SetOptions failed: {e}"))?;
        dialog
            .SetTitle(PCWSTR(title_w.as_ptr()))
            .map_err(|e| anyhow!("IFileSaveDialog::SetTitle failed: {e}"))?;
        dialog
            .SetFileTypes(&specs)
            .map_err(|e| anyhow!("IFileSaveDialog::SetFileTypes failed: {e}"))?;
        dialog
            .SetDefaultExtension(PCWSTR(ext_w.as_ptr()))
            .map_err(|e| anyhow!("IFileSaveDialog::SetDefaultExtension failed: {e}"))?;
        dialog
            .SetFileName(PCWSTR(name_w.as_ptr()))
            .map_err(|e| anyhow!("IFileSaveDialog::SetFileName failed: {e}"))?;

        if let Err(err) = dialog.Show(owner_hwnd) {
            if err.code() == HRESULT_ERROR_CANCELLED {
                return Ok(None);
            }
            return Err(anyhow!("IFileSaveDialog::Show failed: {err}"));
        }
        let item = dialog
            .GetResult()
            .map_err(|e| anyhow!("IFileSaveDialog::GetResult failed: {e}"))?;
        Ok(shell_item_path(&item))
    }
}

pub fn pick_import_backup_file(owner: Option<WindowHandle>) -> Result<Option<PathBuf>> {
    let label = format!("{} (*.qdtbackup)", t("LaunchPad 备份"));
    let filter_name = to_wide_null(&label);
    let filter_spec = to_wide_null("*.qdtbackup");
    let specs = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(filter_name.as_ptr()),
        pszSpec: PCWSTR(filter_spec.as_ptr()),
    }];
    let mut list = open_file_dialog(owner, t("导入备份"), &specs, false)?;
    Ok(list.pop())
}

/// Opens the native `.qdtbackup` theme export save dialog matching C# `BackupService.Export`.
pub fn pick_export_backup_file(
    owner: Option<WindowHandle>,
    default_filename: &str,
) -> Result<Option<PathBuf>> {
    ensure_com_sta();
    let label = format!("{} (*.qdtbackup)", t("LaunchPad 备份"));
    let filter_name = to_wide_null(&label);
    let filter_spec = to_wide_null("*.qdtbackup");
    let specs = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(filter_name.as_ptr()),
        pszSpec: PCWSTR(filter_spec.as_ptr()),
    }];
    let title_w = to_wide_null(t("导出备份"));
    let ext_w = to_wide_null("qdtbackup");
    let name_w = to_wide_null(default_filename);
    let owner_hwnd = owner.map(|h| HWND(h.raw_hwnd() as *mut c_void));

    // SAFETY: COM STA initialized on UI thread; all wide buffers and filter specs outlive `Show`.
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| anyhow!("CoCreateInstance(FileSaveDialog) failed: {e}"))?;

        let mut opts = dialog
            .GetOptions()
            .map_err(|e| anyhow!("IFileSaveDialog::GetOptions failed: {e}"))?;
        opts |= FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM;
        dialog
            .SetOptions(opts)
            .map_err(|e| anyhow!("IFileSaveDialog::SetOptions failed: {e}"))?;
        dialog
            .SetTitle(PCWSTR(title_w.as_ptr()))
            .map_err(|e| anyhow!("IFileSaveDialog::SetTitle failed: {e}"))?;
        dialog
            .SetFileTypes(&specs)
            .map_err(|e| anyhow!("IFileSaveDialog::SetFileTypes failed: {e}"))?;
        dialog
            .SetDefaultExtension(PCWSTR(ext_w.as_ptr()))
            .map_err(|e| anyhow!("IFileSaveDialog::SetDefaultExtension failed: {e}"))?;
        dialog
            .SetFileName(PCWSTR(name_w.as_ptr()))
            .map_err(|e| anyhow!("IFileSaveDialog::SetFileName failed: {e}"))?;

        if let Err(err) = dialog.Show(owner_hwnd) {
            if err.code() == HRESULT_ERROR_CANCELLED {
                return Ok(None);
            }
            return Err(anyhow!("IFileSaveDialog::Show failed: {err}"));
        }
        let item = dialog
            .GetResult()
            .map_err(|e| anyhow!("IFileSaveDialog::GetResult failed: {e}"))?;
        Ok(shell_item_path(&item))
    }
}

fn open_file_dialog(
    owner: Option<WindowHandle>,
    title: &str,
    filters: &[COMDLG_FILTERSPEC],
    multiselect: bool,
) -> Result<Vec<PathBuf>> {
    ensure_com_sta();
    let title_w = to_wide_null(title);
    let owner_hwnd = owner.map(|h| HWND(h.raw_hwnd() as *mut c_void));

    // SAFETY: COM STA initialized on UI thread; all wide buffers and filter specs outlive `Show`.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| anyhow!("CoCreateInstance(FileOpenDialog) failed: {e}"))?;

        let mut opts = dialog
            .GetOptions()
            .map_err(|e| anyhow!("IFileOpenDialog::GetOptions failed: {e}"))?;
        opts |= FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_NODEREFERENCELINKS;
        if multiselect {
            opts |= FOS_ALLOWMULTISELECT;
        }
        dialog
            .SetOptions(opts)
            .map_err(|e| anyhow!("IFileOpenDialog::SetOptions failed: {e}"))?;
        dialog
            .SetTitle(PCWSTR(title_w.as_ptr()))
            .map_err(|e| anyhow!("IFileOpenDialog::SetTitle failed: {e}"))?;
        dialog
            .SetFileTypes(filters)
            .map_err(|e| anyhow!("IFileOpenDialog::SetFileTypes failed: {e}"))?;

        if let Err(err) = dialog.Show(owner_hwnd) {
            if err.code() == HRESULT_ERROR_CANCELLED {
                return Ok(Vec::new());
            }
            return Err(anyhow!("IFileOpenDialog::Show failed: {err}"));
        }

        if multiselect {
            let results = dialog
                .GetResults()
                .map_err(|e| anyhow!("IFileOpenDialog::GetResults failed: {e}"))?;
            let count = results
                .GetCount()
                .map_err(|e| anyhow!("IShellItemArray::GetCount failed: {e}"))?;
            let mut out = Vec::with_capacity(count as usize);
            for idx in 0..count {
                if let Ok(item) = results.GetItemAt(idx)
                    && let Some(path) = shell_item_path(&item)
                {
                    out.push(path);
                }
            }
            Ok(out)
        } else {
            let item = dialog
                .GetResult()
                .map_err(|e| anyhow!("IFileOpenDialog::GetResult failed: {e}"))?;
            Ok(shell_item_path(&item).into_iter().collect())
        }
    }
}

unsafe fn shell_item_path(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: Caller passes valid `IShellItem`; returned `PWSTR` is freed via `CoTaskMemFree`.
    unsafe {
        let raw: PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        if raw.0.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *raw.0.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(raw.0, len);
        let path = PathBuf::from(OsString::from_wide(slice));
        CoTaskMemFree(Some(raw.0.cast()));
        Some(path)
    }
}

/// Opens the native single-select `.qdtplugin` installer picker.
pub fn pick_plugin_file(owner: Option<WindowHandle>) -> Result<Option<PathBuf>> {
    let filter_name = to_wide_null(t("LaunchPad 插件"));
    let filter_spec = to_wide_null("*.qdtplugin");
    let specs = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(filter_name.as_ptr()),
        pszSpec: PCWSTR(filter_spec.as_ptr()),
    }];
    let mut list = open_file_dialog(owner, t("安装插件"), &specs, false)?;
    Ok(list.pop())
}
