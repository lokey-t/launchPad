use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::config::{AppCategory, AppEntry, AppItem, LauncherConfig};
use crate::i18n;

pub const MAX_LNK_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_URL_SHORTCUT_BYTES: u64 = 128 * 1024;

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02X}");
    }
    out
}

pub fn has_ascii_ext(path: &str, ext: &str) -> bool {
    path.len() >= ext.len()
        && path
            .get(path.len() - ext.len()..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case(ext))
}

pub fn parse_internet_shortcut_url(content: &str) -> Option<String> {
    let text = content.strip_prefix('\u{FEFF}').unwrap_or(content);
    let mut in_section = false;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') {
            in_section = line.eq_ignore_ascii_case("[InternetShortcut]");
            continue;
        }
        if !in_section || line.starts_with(';') {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("URL") {
            continue;
        }
        let value = val.trim();
        if value.is_empty() || value.chars().any(char::is_control) {
            return None;
        }
        return canonicalize_absolute_uri(value);
    }
    None
}

pub fn read_url_file(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_URL_SHORTCUT_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    parse_internet_shortcut_url(&text)
}

pub fn canonicalize_absolute_uri(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || s.chars().any(char::is_control) {
        return None;
    }
    let colon = s.find(':')?;
    // Drive letters (e.g. `C:\...`) have colon at index 1; valid URI schemes have >= 2 chars
    // unless single-char (not standard in LaunchPad). Reject Windows drive paths explicitly.
    if colon <= 1 {
        return None;
    }
    let scheme_raw = &s[..colon];
    let mut scheme_bytes = scheme_raw.bytes();
    if !scheme_bytes.next().is_some_and(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    if !scheme_bytes.all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.') {
        return None;
    }
    let scheme = scheme_raw.to_ascii_lowercase();
    let rest = &s[colon + 1..];
    if rest.is_empty() {
        return None;
    }

    if let Some(after_slashes) = rest.strip_prefix("//") {
        let authority_end = after_slashes
            .find(['/', '?', '#'])
            .unwrap_or(after_slashes.len());
        let authority = &after_slashes[..authority_end];
        let tail = &after_slashes[authority_end..];
        let host_norm = normalize_authority(&scheme, authority);
        let path_tail = if tail.is_empty() && (scheme == "http" || scheme == "https") {
            "/"
        } else {
            tail
        };
        Some(format!("{scheme}://{host_norm}{path_tail}"))
    } else {
        Some(format!("{scheme}:{rest}"))
    }
}

fn normalize_authority(scheme: &str, authority: &str) -> String {
    let (userinfo, host_port) = match authority.rsplit_once('@') {
        Some((u, hp)) => (Some(u), hp),
        None => (None, authority),
    };
    let hp_lower = if host_port.starts_with('[') {
        host_port.to_ascii_lowercase()
    } else if let Some((host, port)) = host_port.rsplit_once(':') {
        let host_l = host.to_ascii_lowercase();
        if (scheme == "http" && port == "80") || (scheme == "https" && port == "443") {
            host_l
        } else {
            format!("{host_l}:{port}")
        }
    } else {
        host_port.to_ascii_lowercase()
    };
    match userinfo {
        Some(u) => format!("{u}@{hp_lower}"),
        None => hp_lower,
    }
}

pub fn is_non_file_absolute_uri(raw: &str) -> Option<String> {
    let canonical = canonicalize_absolute_uri(raw)?;
    if canonical.starts_with("file:") {
        None
    } else {
        Some(canonical)
    }
}

pub fn same_target_with<FUrl, FLnk>(
    left: Option<&str>,
    right: Option<&str>,
    mut resolve_url: FUrl,
    mut lnk_bytes_equal: FLnk,
) -> bool
where
    FUrl: FnMut(&Path) -> Option<String>,
    FLnk: FnMut(&Path, &Path) -> bool,
{
    let (Some(l), Some(r)) = (left, right) else {
        return false;
    };
    if l.trim().is_empty() || r.trim().is_empty() {
        return false;
    }

    let resolved_l = if has_ascii_ext(l, ".url") {
        resolve_url(Path::new(l)).unwrap_or_else(|| l.to_string())
    } else {
        l.to_string()
    };
    let resolved_r = if has_ascii_ext(r, ".url") {
        resolve_url(Path::new(r)).unwrap_or_else(|| r.to_string())
    } else {
        r.to_string()
    };

    if let (Some(uri_l), Some(uri_r)) = (
        is_non_file_absolute_uri(&resolved_l),
        is_non_file_absolute_uri(&resolved_r),
    ) {
        return uri_l == uri_r;
    }

    if equals_ignore_case(&resolved_l, &resolved_r) {
        return true;
    }

    if has_ascii_ext(&resolved_l, ".lnk") && has_ascii_ext(&resolved_r, ".lnk") {
        return lnk_bytes_equal(Path::new(&resolved_l), Path::new(&resolved_r));
    }

    false
}

pub fn same_target(left: Option<&str>, right: Option<&str>) -> bool {
    same_target_with(left, right, read_url_file, lnk_files_equal)
}

fn lnk_files_equal(a: &Path, b: &Path) -> bool {
    let Ok(meta_a) = fs::metadata(a) else {
        return false;
    };
    let Ok(meta_b) = fs::metadata(b) else {
        return false;
    };
    if !meta_a.is_file()
        || !meta_b.is_file()
        || meta_a.len() != meta_b.len()
        || meta_a.len() > MAX_LNK_BYTES
    {
        return false;
    }
    let (Ok(bytes_a), Ok(bytes_b)) = (fs::read(a), fs::read(b)) else {
        return false;
    };
    bytes_a == bytes_b
}

fn equals_ignore_case(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(b)
    } else {
        a.to_lowercase() == b.to_lowercase()
    }
}

pub fn find_duplicate<'a>(
    config: &'a LauncherConfig,
    target_path: &str,
) -> Option<(&'a AppCategory, &'a AppItem)> {
    for category in &config.categories {
        for entry in category.visible_entries() {
            match entry {
                AppEntry::App(item) => {
                    if same_target(item.path.as_deref(), Some(target_path)) {
                        return Some((category, item));
                    }
                }
                AppEntry::Folder(folder) => {
                    if let Some(found) = folder
                        .items
                        .iter()
                        .find(|item| same_target(item.path.as_deref(), Some(target_path)))
                    {
                        return Some((category, found));
                    }
                }
                AppEntry::Unknown(_) => {}
            }
        }
    }
    None
}

pub fn format_duplicate_message(existing_name: &str, category_name: &str) -> String {
    let cat_trimmed = category_name.trim();
    if i18n::language() == "en-US" {
        if cat_trimmed.is_empty() || cat_trimmed == "未分类" {
            format!("“{existing_name}” already exists")
        } else {
            format!("“{existing_name}” already exists\nCategory: {cat_trimmed}")
        }
    } else if cat_trimmed.is_empty() || cat_trimmed == "未分类" {
        format!("“{existing_name}”已存在")
    } else {
        format!("“{existing_name}”已存在\n所在分类：{cat_trimmed}")
    }
}

pub fn duplicate_message(config: &LauncherConfig, target_path: &str) -> Option<String> {
    let (category, item) = find_duplicate(config, target_path)?;
    Some(format_duplicate_message(&item.name, &category.name))
}

/// Resolves the destination category index for an imported file (`MainWindow.GetImportCategory`).
/// When viewing "全部" (`active_category_id == None`), creates or finds `"未分类"`.
pub fn resolve_import_category_index(
    config: &mut LauncherConfig,
    active_category_id: Option<&str>,
) -> usize {
    if let Some(id) = active_category_id
        && let Some(pos) = config.categories.iter().position(|c| c.id == id)
    {
        return pos;
    }
    if let Some(pos) = config.categories.iter().position(|c| c.name == "未分类") {
        pos
    } else {
        config.categories.push(AppCategory::new("未分类"));
        config.categories.len() - 1
    }
}
