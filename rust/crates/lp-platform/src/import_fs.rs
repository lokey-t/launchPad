use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use lp_core::config::AppItem;
use lp_core::import::{MAX_LNK_BYTES, has_ascii_ext, read_url_file, sha256_hex};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::launch::strip_unc_prefix;
use crate::shell_icon;

/// Creates an `AppItem` from a filesystem path (`.exe`, `.lnk`, `.url`, directory, etc.),
/// copying `.lnk` into `<data_dir>/Shortcuts/<SHA256>.lnk` and preserving `.url` icons into
/// `<data_dir>/Icons/url-<SHA256>.png` (matching C# `ShortcutImportService.Create`).
pub fn import_path_to_app_item(
    path: &Path,
    data_dir: &Path,
    _resolve_shortcuts: bool,
) -> Result<AppItem> {
    if !path.exists() {
        return Err(anyhow!("文件不存在或无法访问：{}", path.display()));
    }

    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let full = strip_unc_prefix(&abs);
    let full_path = Path::new(&full);

    let mut item = AppItem {
        added_at: Some(OffsetDateTime::now_utc()),
        ..AppItem::new(default_entry_name(full_path, &full))
    };

    if full_path.is_dir() {
        let dir_trimmed = full.trim_end_matches(['\\', '/']);
        let dir_name = Path::new(dir_trimmed)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&full);
        item.name = dir_name.to_string();
        item.path = Some(full);
        return Ok(item);
    }

    if has_ascii_ext(&full, ".url") {
        let url = read_url_file(full_path).ok_or_else(|| anyhow!("快捷方式中没有有效的 URL。"))?;
        item.path = Some(url);
        item.custom_icon_path = preserve_url_icon(full_path, data_dir);
        return Ok(item);
    }

    if has_ascii_ext(&full, ".lnk") {
        let meta = fs::metadata(full_path)?;
        if meta.len() > MAX_LNK_BYTES {
            return Err(anyhow!("快捷方式文件过大。"));
        }
        let bytes = fs::read(full_path)?;
        let hash = sha256_hex(&bytes);
        let shortcuts_dir = data_dir.join("Shortcuts");
        fs::create_dir_all(&shortcuts_dir)?;
        let dest = shortcuts_dir.join(format!("{hash}.lnk"));
        if !dest.exists() {
            fs::write(&dest, &bytes)?;
        }
        item.path = Some(strip_unc_prefix(&dest));
        return Ok(item);
    }

    item.path = Some(full);
    Ok(item)
}

fn default_entry_name(path: &Path, fallback: &str) -> String {
    path.file_stem()
        .or_else(|| path.file_name())
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn preserve_url_icon(shortcut: &Path, data_dir: &Path) -> Option<String> {
    let img = shell_icon::extract_url_icon_for_preserve(shortcut, 128)?;
    let mut png_bytes = Vec::new();
    let dyn_img = image::DynamicImage::ImageRgba8(img);
    dyn_img
        .write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .ok()?;
    let hash = sha256_hex(&png_bytes);
    let icons_dir = data_dir.join("Icons");
    fs::create_dir_all(&icons_dir).ok()?;
    let dest = icons_dir.join(format!("url-{hash}.png"));
    if !dest.exists() {
        fs::write(&dest, &png_bytes).ok()?;
    }
    Some(strip_unc_prefix(&dest))
}

/// Validates and copies a user-selected custom icon into `<data_dir>/Icons/<uuid>.<ext>`.
pub fn import_custom_icon(src_path: &Path, data_dir: &Path) -> Result<String> {
    let _ = image::open(src_path)
        .map_err(|e| anyhow!("无法使用这张图片，请选择有效的 PNG、ICO、JPG 或 BMP 文件。({e})"))?;
    let icons_dir = data_dir.join("Icons");
    fs::create_dir_all(&icons_dir)?;
    let ext = src_path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|s| !s.is_empty())
        .map(|s| format!(".{s}"))
        .unwrap_or_else(|| ".png".to_string());
    let dest: PathBuf = icons_dir.join(format!("{}{}", Uuid::new_v4().simple(), ext));
    fs::copy(src_path, &dest)?;
    Ok(strip_unc_prefix(&dest))
}
