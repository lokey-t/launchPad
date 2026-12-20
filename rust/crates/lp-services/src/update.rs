//! Staged native updates. Only a verified application and its SDK loader can be replaced.
mod download;
use anyhow::{Context, Result, ensure};
pub use download::*;
use lp_core::update_manifest::*;
use lp_platform::single_instance::{PipeCommand, default_pipe_name, forward_command};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
};
use uuid::Uuid;
use windows::{
    Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        Storage::FileSystem::*,
        System::Threading::*,
    },
    core::{HSTRING, w},
};

pub fn file_version(path: &Path) -> Result<Version> {
    let wide = HSTRING::from(path.as_os_str());
    // SAFETY: version resource buffer lives through the root query and the unaligned copy.
    unsafe {
        let size = GetFileVersionInfoSizeW(&wide, None);
        ensure!(size > 0 && size <= 16 * 1024 * 1024, "文件版本无效");
        let mut bytes = vec![0u8; size as usize];
        GetFileVersionInfoW(&wide, None, size, bytes.as_mut_ptr().cast())?;
        let mut ptr = std::ptr::null_mut();
        let mut len = 0;
        ensure!(
            VerQueryValueW(bytes.as_ptr().cast(), w!("\\"), &mut ptr, &mut len).as_bool()
                && !ptr.is_null()
                && len as usize >= size_of::<VS_FIXEDFILEINFO>(),
            "缺少文件版本"
        );
        let info = ptr.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        ensure!(info.dwSignature == 0xfeef04bd, "版本签名错误");
        let hi = info.dwFileVersionMS;
        let lo = info.dwFileVersionLS;
        Ok([(hi >> 16) as u16, hi as u16, (lo >> 16) as u16, lo as u16])
    }
}
fn plain(path: &Path) -> Result<()> {
    for parent in path.ancestors() {
        match fs::symlink_metadata(parent) {
            Ok(m) => ensure!(m.file_attributes() & 0x400 == 0, "路径包含联结点或链接"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
fn matches_file(path: &Path, item: &File) -> Result<bool> {
    plain(path)?;
    if !path.is_file() || path.metadata()?.len() != item.size {
        return Ok(false);
    }
    Ok(item.matches(&lp_core::backup_format::bounded_read(
        fs::File::open(path)?,
        item.size,
    )?))
}
fn stage_root() -> PathBuf {
    std::env::temp_dir().join("LaunchPadUpdate")
}
fn check_stage(path: &Path) -> Result<()> {
    ensure!(
        path.parent() == Some(stage_root().as_path())
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|s| s.len() == 36 && Uuid::parse_str(s).is_ok()),
        "无效暂存路径"
    );
    plain(path)
}
#[derive(Serialize, Deserialize)]
struct Plan {
    parent: u32,
    version: Version,
    files: Vec<File>,
}
fn verify(stage: &Path, plan: &Plan) -> Result<()> {
    validate_files(&plan.files)?;
    for file in &plan.files {
        ensure!(
            matches_file(&stage.join("files").join(&file.path), file)?,
            "更新文件损坏"
        );
    }
    ensure!(
        file_version(&stage.join("files").join(APP))? == plan.version,
        "更新版本不匹配"
    );
    Ok(())
}
fn install(root: &Path, stage: &Path, files: &[File]) -> Result<()> {
    validate_files(files)?;
    let rollback = stage.join("rollback");
    fs::create_dir(&rollback)?;
    let mut changed = vec![];
    let apply = (|| -> Result<()> {
        for file in files {
            let src = stage.join("files").join(&file.path);
            let dst = root.join(&file.path);
            ensure!(matches_file(&src, file)?, "暂存文件不匹配");
            if matches_file(&dst, file)? {
                continue;
            }
            let saved = rollback.join(&file.path);
            let existed = dst.try_exists()?;
            if existed {
                fs::copy(&dst, &saved)?;
            }
            let tmp = root.join(format!("lp-{}.tmp", Uuid::new_v4()));
            let write = (|| -> Result<()> {
                fs::copy(&src, &tmp)?;
                ensure!(matches_file(&tmp, file)?, "写入校验失败");
                fs::rename(&tmp, &dst)?;
                Ok(())
            })();
            if let Err(e) = write {
                let _ = fs::remove_file(tmp);
                return Err(e);
            }
            changed.push((dst, saved, existed));
        }
        Ok(())
    })();
    if let Err(err) = apply {
        let mut failed = false;
        for (dst, old, existed) in changed.into_iter().rev() {
            failed |= if existed {
                fs::copy(old, dst).is_err()
            } else {
                fs::remove_file(dst).is_err()
            };
        }
        ensure!(!failed, "回滚失败，原文件保留于 {}", rollback.display());
        return Err(err);
    }
    Ok(())
}

pub fn handoff(stage: &Path) -> Result<()> {
    check_stage(stage)?;
    let exe = std::env::current_exe()?;
    let plan = fs::read(stage.join("plan.json"))?;
    verify(stage, &serde_json::from_slice(&plan)?)?;
    let helper = stage_root().join(format!(
        "{}.exe",
        stage.file_name().context("stage")?.to_string_lossy()
    ));
    fs::copy(&exe, &helper)?;
    Command::new(helper)
        .arg("--apply-update")
        .arg(stage)
        .env("LP_UPDATE_PLAN_SHA", sha(&plan))
        .spawn()?;
    Ok(())
}
pub fn apply_update(stage: &Path, data: &Path) -> Result<()> {
    check_stage(stage)?;
    let raw = fs::read(stage.join("plan.json"))?;
    ensure!(
        sha(&raw) == std::env::var("LP_UPDATE_PLAN_SHA")?,
        "更新交接失效"
    );
    let plan: Plan = serde_json::from_slice(&raw)?;
    verify(stage, &plan)?;
    let mut buf = [0u16; 32768];
    let mut len = buf.len() as u32;
    // SAFETY: query and wait on the same process handle to avoid PID reuse.
    let app = unsafe {
        let h = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_ACCESS_RIGHTS(0x00100000),
            false,
            plan.parent,
        )?;
        let result = (|| -> Result<PathBuf> {
            QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut len,
            )?;
            let app = PathBuf::from(String::from_utf16(&buf[..len as usize])?);
            plain(&app)?;
            ensure!(
                app.file_name().is_some_and(|n| n.eq_ignore_ascii_case(APP))
                    && file_version(&app)? < plan.version
                    && fs::read(&app)? == fs::read(std::env::current_exe()?)?,
                "无法验证当前安装"
            );
            forward_command(&default_pipe_name(), &PipeCommand::ExitForUpdate)?;
            ensure!(
                WaitForSingleObject(h, 120000) == WAIT_OBJECT_0,
                "等待应用退出超时"
            );
            Ok(app)
        })();
        let _ = CloseHandle(h);
        result?
    };
    let result = install(app.parent().context("缺少安装目录")?, stage, &plan.files);
    let status = serde_json::json!({"Success":result.is_ok(),"Stage":stage,"Error":result.as_ref().err().map(ToString::to_string)});
    let record = fs::write(data.join("update-result.json"), status.to_string());
    Command::new(&app).spawn()?;
    record?;
    result
}

pub fn finish_update(data: &Path) -> Result<()> {
    let record = data.join("update-result.json");
    if !record.is_file() {
        return Ok(());
    }
    let raw = fs::read(&record)?;
    let value: serde_json::Value =
        serde_json::from_slice(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw))?;
    if value["Success"] == true
        && let Some(dir) = value["Stage"].as_str()
    {
        let stage = Path::new(dir);
        check_stage(stage)?;
        if stage.join("plan.json").is_file() {
            fs::remove_dir_all(stage)?;
            let _ = fs::remove_file(stage.with_extension("exe"));
        }
    }
    fs::remove_file(record)?;
    ensure!(value["Success"] == true, "上次更新未完成，回滚副本已保留");
    Ok(())
}

/// Called only from the installed application. Require both old runtime markers.
pub fn migrate(root: &Path, data: &Path) -> Result<bool> {
    let old = root.join("runtime");
    if !old.join("LaunchPad.dll").is_file()
        || !(old.join("coreclr.dll").is_file()
            || old.join("LaunchPad.runtimeconfig.json").is_file())
    {
        return Ok(false);
    }
    plain(&old)?;
    let target = std::env::temp_dir().join(format!("LaunchPadLegacy-{}", Uuid::new_v4()));
    for name in [
        "LaunchPad.dll",
        "LaunchPad.deps.json",
        "LaunchPad.runtimeconfig.json",
        "LaunchPad.pdb",
    ] {
        let path = root.join(name);
        if path.is_file() {
            plain(&path)?;
            fs::remove_file(path)?;
        }
    }
    if fs::rename(&old, &target).is_err() {
        let local = root.join(format!("LaunchPadLegacy-{}", Uuid::new_v4()));
        fs::rename(old, &local)?;
        fs::remove_dir_all(local)?;
    } else {
        fs::remove_dir_all(target)?
    }
    fs::create_dir_all(data)?;
    fs::File::create(data.join("update-result.json"))?
        .write_all(br#"{"Success":true,"Migration":"CSharpToNative"}"#)?;
    Ok(true)
}

#[cfg(test)]
mod tests;
