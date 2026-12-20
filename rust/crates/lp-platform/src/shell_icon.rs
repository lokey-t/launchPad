use std::ffi::c_void;
use std::fs;
use std::mem::size_of;
use std::path::{Path, PathBuf};

use image::RgbaImage;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
    SelectObject,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{
    ExtractIconExW, IShellItemImageFactory, SHCreateItemFromParsingName, SHFILEINFOW, SHGFI_ICON,
    SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DI_MASK, DI_NORMAL, DestroyIcon, DrawIconEx, HICON};
use windows::core::PCWSTR;

use crate::launch::resolve_lnk;
use crate::util::{ensure_com_sta, from_wide_null, to_wide_null};

const MAX_URL_SHORTCUT_BYTES: u64 = 128 * 1024;

/// Keep the original Shell identity for indexed folders and shortcuts.
pub fn search_icon(path: &str, size_px: u32) -> Option<RgbaImage> {
    ensure_com_sta();
    extract_shell_or_file_info(path, size_px.clamp(16, 256))
}

/// Extracts an icon for `path` at `size_px` using Shell image factory (`IShellItemImageFactory`)
/// with `SHGetFileInfoW` fallback, `.lnk` resolution, `.url` IconFile parsing, and `None` for folders.
pub fn extract(path: &str, size_px: u32) -> Option<RgbaImage> {
    if path.is_empty() || path == "::folder::" {
        return None;
    }
    ensure_com_sta();

    let size_px = size_px.clamp(16, 256);

    if has_ascii_ext(path, ".url") {
        if let Some(img) = extract_url_icon(Path::new(path), size_px) {
            return Some(img);
        }
        return extract_shell_or_file_info(path, size_px);
    }

    let mut target = path.to_string();
    if has_ascii_ext(path, ".lnk") {
        let lnk_path = Path::new(path);
        if lnk_path.exists()
            && let Some(img) = extract_shell_or_file_info(path, size_px)
        {
            return Some(img);
        }
        if let Some(info) = resolve_lnk(lnk_path)
            && !info.target.eq_ignore_ascii_case(path)
        {
            target = info.target;
        }
    }

    if is_folder_or_namespace(&target) {
        return None;
    }

    extract_shell_or_file_info(&target, size_px)
}

/// Extracts only the explicit `IconFile` from a `.url` shortcut for `InternetShortcutIconService::PreserveIcon`.
pub fn extract_url_icon_for_preserve(shortcut: &Path, size_px: u32) -> Option<RgbaImage> {
    ensure_com_sta();
    extract_url_icon(shortcut, size_px.clamp(16, 256))
}

fn has_ascii_ext(path: &str, ext: &str) -> bool {
    path.len() >= ext.len()
        && path
            .get(path.len() - ext.len()..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case(ext))
}

fn is_folder_or_namespace(target: &str) -> bool {
    target == "::folder::"
        || Path::new(target).is_dir()
        || target
            .get(..3)
            .is_some_and(|p| p.eq_ignore_ascii_case("::{"))
        || target
            .get(..6)
            .is_some_and(|p| p.eq_ignore_ascii_case("shell:"))
}

fn extract_shell_or_file_info(target: &str, size_px: u32) -> Option<RgbaImage> {
    extract_via_image_factory(target, size_px)
        .or_else(|| extract_via_shgetfileinfo(target, size_px))
}

fn extract_via_image_factory(target: &str, size_px: u32) -> Option<RgbaImage> {
    let wide = to_wide_null(target);
    // SAFETY: COM STA is initialized; `SHCreateItemFromParsingName` produces an `IShellItemImageFactory`
    // and `GetImage` returns an `HBITMAP` we delete unconditionally.
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let sz = SIZE {
            cx: size_px as i32,
            cy: size_px as i32,
        };
        let hbm = factory.GetImage(sz, SIIGBF_ICONONLY).ok()?;
        let img = hbitmap_to_rgba(hbm);
        let _ = DeleteObject(hbm.into());
        img
    }
}

fn extract_via_shgetfileinfo(target: &str, size_px: u32) -> Option<RgbaImage> {
    let wide = to_wide_null(target);
    let mut flags = SHGFI_ICON | SHGFI_LARGEICON;
    if !Path::new(target).exists() {
        flags |= SHGFI_USEFILEATTRIBUTES;
    }
    let mut info = SHFILEINFOW::default();
    // SAFETY: `wide` is null-terminated and `info.hIcon` is destroyed when non-null.
    unsafe {
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&raw mut info),
            size_of::<SHFILEINFOW>() as u32,
            flags,
        );
        if res == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let img = hicon_to_rgba(info.hIcon, size_px);
        let _ = DestroyIcon(info.hIcon);
        img
    }
}

fn extract_url_icon(shortcut: &Path, size_px: u32) -> Option<RgbaImage> {
    let meta = fs::metadata(shortcut).ok()?;
    if !meta.is_file() || meta.len() > MAX_URL_SHORTCUT_BYTES {
        return None;
    }
    let raw = fs::read(shortcut).ok()?;
    let content = String::from_utf8_lossy(&raw);
    let dir = shortcut.parent()?;
    let (icon_path, icon_index) = parse_url_icon_location(&content, dir, expand_env_vars)?;
    if !icon_path.exists() {
        return None;
    }
    if icon_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ico"))
    {
        let bytes = fs::read(&icon_path).ok()?;
        if let Ok(dyn_img) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Ico) {
            return Some(dyn_img.into_rgba8());
        }
    }

    let wide = to_wide_null(icon_path.as_os_str());
    let mut large = [HICON::default(); 1];
    let mut small = [HICON::default(); 1];
    // SAFETY: Extracts at most 1 large/small HICON and destroys both handles afterwards.
    unsafe {
        ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            icon_index,
            Some(large.as_mut_ptr()),
            Some(small.as_mut_ptr()),
            1,
        );
        let chosen = if !large[0].is_invalid() {
            large[0]
        } else {
            small[0]
        };
        let img = if !chosen.is_invalid() {
            hicon_to_rgba(chosen, size_px)
        } else {
            None
        };
        if !large[0].is_invalid() {
            let _ = DestroyIcon(large[0]);
        }
        if !small[0].is_invalid() && small[0] != large[0] {
            let _ = DestroyIcon(small[0]);
        }
        img
    }
}

pub(crate) fn parse_url_icon_location(
    content: &str,
    shortcut_dir: &Path,
    expand_env: impl Fn(&str) -> String,
) -> Option<(PathBuf, i32)> {
    let text = content.strip_prefix('\u{FEFF}').unwrap_or(content);
    let mut in_section = false;
    let mut icon_raw: Option<String> = None;
    let mut icon_index: i32 = 0;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') {
            in_section = line.eq_ignore_ascii_case("[InternetShortcut]");
            continue;
        }
        if !in_section || line.starts_with(';') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.eq_ignore_ascii_case("IconFile") {
            icon_raw = Some(val.trim_matches('"').to_string());
        } else if key.eq_ignore_ascii_case("IconIndex")
            && let Ok(idx) = val.parse::<i32>()
        {
            icon_index = idx;
        }
    }

    let mut icon = icon_raw?;
    if icon.trim().is_empty() {
        return None;
    }
    icon = expand_env(&icon);

    // Never allow UNC or non-file URIs to trigger network access.
    if icon.starts_with('\\') {
        return None;
    }
    if let Some(rest) = strip_ascii_prefix(&icon, "file:///") {
        icon = decode_file_uri_path(rest);
    } else if let Some(rest) = strip_ascii_prefix(&icon, "file://") {
        icon = decode_file_uri_path(rest);
    } else if has_uri_scheme(&icon) {
        return None;
    }

    if icon.starts_with('\\') || icon.trim().is_empty() {
        return None;
    }

    let p = Path::new(&icon);
    let resolved = if p.is_absolute() {
        p.to_path_buf()
    } else {
        shortcut_dir.join(p)
    };
    Some((resolved, icon_index))
}

fn strip_ascii_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn has_uri_scheme(s: &str) -> bool {
    let Some(colon) = s.find(':') else {
        return false;
    };
    // Drive letters like `C:\...` have colon at index 1.
    if colon <= 1 {
        return false;
    }
    s[..colon]
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.')
}

fn decode_file_uri_path(raw: &str) -> String {
    let replaced = raw.replace('/', "\\");
    let bytes = replaced.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn expand_env_vars(input: &str) -> String {
    let wide = to_wide_null(input);
    // SAFETY: Queries required buffer size and expands `%VAR%` strings cleanly.
    unsafe {
        let needed = ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), None);
        if needed == 0 {
            return input.to_string();
        }
        let mut buf = vec![0u16; needed as usize];
        let written = ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), Some(&mut buf));
        if written == 0 {
            input.to_string()
        } else {
            from_wide_null(&buf)
        }
    }
}

unsafe fn hbitmap_to_rgba(hbm: HBITMAP) -> Option<RgbaImage> {
    // SAFETY: Caller owns `hbm` and passes a valid `HBITMAP`.
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(
            hbm.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut bm).cast()),
        ) == 0
        {
            return None;
        }
        let w = bm.bmWidth.max(0) as u32;
        let h = bm.bmHeight.max(0) as u32;
        if w == 0 || h == 0 {
            return None;
        }

        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
        let lines = GetDIBits(
            mem_dc,
            hbm,
            0,
            h,
            Some(bgra.as_mut_ptr().cast()),
            &raw mut bmi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
        if lines == 0 {
            return None;
        }

        bgra_to_straight_rgba(&mut bgra);
        RgbaImage::from_raw(w, h, bgra)
    }
}

unsafe fn hicon_to_rgba(hicon: HICON, size_px: u32) -> Option<RgbaImage> {
    let w = size_px.max(1);
    let h = size_px.max(1);
    // SAFETY: Creates 32-bit DIB sections, renders `hicon` onto black/mask buffers, and frees GDI resources.
    unsafe {
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(dib) = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &raw mut bits, None, 0)
        else {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return None;
        };
        let old = SelectObject(mem_dc, dib.into());
        let len = (w as usize) * (h as usize) * 4;

        std::ptr::write_bytes(bits.cast::<u8>(), 0, len);
        let drawn = DrawIconEx(mem_dc, 0, 0, hicon, w as i32, h as i32, 0, None, DI_NORMAL).is_ok();
        let mut rgba = vec![0u8; len];
        if drawn {
            std::ptr::copy_nonoverlapping(bits.cast::<u8>(), rgba.as_mut_ptr(), len);
        }

        let (pixels, _) = rgba.as_chunks::<4>();
        let has_alpha = pixels.iter().any(|px| px[3] != 0);
        if drawn && !has_alpha {
            // Legacy masked icon without alpha channel: recover transparency from DI_MASK on white.
            std::ptr::write_bytes(bits.cast::<u8>(), 0xFF, len);
            if DrawIconEx(mem_dc, 0, 0, hicon, w as i32, h as i32, 0, None, DI_MASK).is_ok() {
                let mask_slice = std::slice::from_raw_parts(bits.cast::<u8>(), len);
                let (dst_pixels, _) = rgba.as_chunks_mut::<4>();
                let (mask_pixels, _) = mask_slice.as_chunks::<4>();
                for (px, m) in dst_pixels.iter_mut().zip(mask_pixels.iter()) {
                    px[3] = 255u8.saturating_sub(m[0]);
                }
            }
        }

        SelectObject(mem_dc, old);
        let _ = DeleteObject(dib.into());
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);

        if !drawn {
            return None;
        }
        bgra_to_straight_rgba(&mut rgba);
        RgbaImage::from_raw(w, h, rgba)
    }
}

fn bgra_to_straight_rgba(buf: &mut [u8]) {
    let (pixels, _) = buf.as_chunks_mut::<4>();
    let any_alpha = pixels.iter().any(|p| p[3] != 0);
    if !any_alpha {
        let any_rgb = pixels.iter().any(|p| p[0] != 0 || p[1] != 0 || p[2] != 0);
        if !any_rgb {
            return;
        }
        for px in pixels {
            px.swap(0, 2);
            px[3] = 255;
        }
        return;
    }

    let is_premultiplied = pixels
        .iter()
        .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);

    for px in pixels {
        let [b, g, r, a] = *px;
        if a == 0 {
            *px = [0, 0, 0, 0];
        } else if is_premultiplied && a < 255 {
            let unmul = |c: u8| -> u8 {
                (((u32::from(c) * 255) + u32::from(a) / 2) / u32::from(a)).min(255) as u8
            };
            *px = [unmul(r), unmul(g), unmul(b), a];
        } else {
            *px = [r, g, b, a];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_icon_location_parsing_and_safety_filters() {
        let dir = Path::new(r"C:\Users\demo\Desktop");
        let parsed = parse_url_icon_location(
            "\u{FEFF}[InternetShortcut]\r\nURL=https://example.com\r\nIconFile=\"%SystemRoot%\\System32\\notepad.exe\"\r\nIconIndex=2\r\n",
            dir,
            |s| s.replace("%SystemRoot%", r"C:\Windows"),
        );
        assert_eq!(
            parsed,
            Some((PathBuf::from(r"C:\Windows\System32\notepad.exe"), 2))
        );

        let relative =
            parse_url_icon_location("[InternetShortcut]\nIconFile=icons\\app.ico\n", dir, |s| {
                s.to_string()
            });
        assert_eq!(
            relative,
            Some((PathBuf::from(r"C:\Users\demo\Desktop\icons\app.ico"), 0))
        );

        let file_uri = parse_url_icon_location(
            "[InternetShortcut]\nIconFile=file:///C:/Windows/System32/notepad%20app.ico\n",
            dir,
            |s| s.to_string(),
        );
        assert_eq!(
            file_uri,
            Some((PathBuf::from("C:/Windows/System32/notepad app.ico"), 0))
        );

        assert!(
            parse_url_icon_location(
                "[InternetShortcut]\nIconFile=https://example.com/favicon.ico\n",
                dir,
                |s| s.to_string(),
            )
            .is_none()
        );
        assert!(
            parse_url_icon_location(
                "[InternetShortcut]\nIconFile=\\\\fileserver\\share\\icon.ico\n",
                dir,
                |s| s.to_string(),
            )
            .is_none()
        );
    }

    #[test]
    fn url_shortcut_extracts_local_icon_file() {
        let temp_dir =
            std::env::temp_dir().join(format!("lp_test_url_icon_{}", std::process::id()));
        let _ = fs::create_dir_all(&temp_dir);
        let url_path = temp_dir.join("test_notepad.url");
        fs::write(
            &url_path,
            "[InternetShortcut]\r\nURL=https://example.com\r\nIconFile=C:\\Windows\\System32\\notepad.exe\r\nIconIndex=0\r\n",
        )
        .expect("write .url");

        let img = extract(&url_path.to_string_lossy(), 48).expect("extract .url icon");
        assert!(img.width() > 0 && img.height() > 0);
        assert!(img.pixels().any(|p| p.0[3] > 0));

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
