use std::fs::{self, File, Metadata};
use std::io::Read;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};

use lp_core::plugin_manifest::is_valid_relative_path;
use sha2::{Digest, Sha256};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_NAME_NORMALIZED,
    FILE_SHARE_READ, GetFinalPathNameByHandleW,
};

pub const POLICY: &str = "default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; media-src 'none'; connect-src 'none'; frame-src 'none'; worker-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";
const MAX_RESOURCE: u64 = 8 * 1024 * 1024;

pub fn origin(plugin: &str, category: &str) -> String {
    let hash = Sha256::digest(format!("{plugin}:{category}"));
    format!("https://p{}.launchpad.invalid", &format!("{hash:x}")[..32])
}

#[derive(Debug)]
pub struct Resource {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

impl Resource {
    pub fn headers(&self) -> String {
        format!(
            "Content-Type: {}\r\nContent-Security-Policy: {POLICY}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store",
            self.mime
        )
    }
}

pub(super) fn relative(origin: &str, address: &str) -> Option<(String, &'static str)> {
    let raw = address
        .strip_prefix(origin)?
        .strip_prefix('/')?
        .split(['?', '#'])
        .next()?;
    // A package path is ASCII. Decode exactly once, before validating segments.
    if raw.len() > 3 * 220 || !raw.is_ascii() {
        return None;
    }
    let mut path = String::with_capacity(raw.len());
    let mut bytes = raw.bytes();
    while let Some(c) = bytes.next() {
        let c = if c == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            c
        };
        path.push(char::from(c));
    }
    if !is_valid_relative_path(&path) {
        return None;
    }
    let mime = match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        _ => return None,
    };
    Some((path, mime))
}

pub(super) fn metadata(path: &Path) -> Option<Metadata> {
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    if !matches!(
        prefix.kind(),
        Prefix::Disk(_) | Prefix::UNC(..) | Prefix::VerbatimDisk(_) | Prefix::VerbatimUNC(..)
    ) || parts.next() != Some(Component::RootDir)
        || parts.any(|p| !matches!(p, Component::Normal(s) if !s.to_string_lossy().contains(':')))
    {
        return None;
    }
    // Inspect ancestors from root to leaf so even metadata lookup won't traverse a junction.
    let mut result = None;
    for parent in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let info = fs::symlink_metadata(parent).ok()?;
        if info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return None;
        }
        result = Some(info);
    }
    result
}

pub(super) fn open_file(path: &Path) -> Option<File> {
    if !metadata(path)?.is_file() {
        return None;
    }
    let file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return None;
    }

    // Verify the actual handle before reading, in case a parent changed during open.
    let mut buffer = vec![0u16; 32768];
    // SAFETY: the borrowed handle remains open, and the slice defines the output capacity.
    let n = unsafe {
        GetFinalPathNameByHandleW(
            HANDLE(file.as_raw_handle()),
            &mut buffer,
            FILE_NAME_NORMALIZED,
        )
    } as usize;
    if n == 0 || n >= buffer.len() {
        return None;
    }
    let actual = String::from_utf16(&buffer[..n]).ok()?;
    let expected = path.to_str()?.replace('/', "\\");
    let expected = if expected.starts_with(r"\\?\") {
        expected
    } else if let Some(unc) = expected.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{unc}")
    } else {
        format!(r"\\?\{expected}")
    };
    actual.eq_ignore_ascii_case(&expected).then_some(file)
}

pub(super) fn load(path: &Path, mime: &'static str) -> Option<Resource> {
    let file = open_file(path)?;
    if file.metadata().ok()?.len() > MAX_RESOURCE {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_RESOURCE + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_RESOURCE).then_some(Resource { bytes, mime })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlisted_types_are_case_insensitive_after_decoding() {
        let root = origin("demo", "test");
        for (ext, mime) in [
            ("HTML", "text/html; charset=utf-8"),
            ("css", "text/css; charset=utf-8"),
            ("js", "text/javascript; charset=utf-8"),
            ("json", "application/json"),
            ("png", "image/png"),
            ("jpg", "image/jpeg"),
            ("jpeg", "image/jpeg"),
            ("WEBP", "image/webp"),
            ("svg", "image/svg+xml"),
            ("woff2", "font/woff2"),
        ] {
            let url = format!("{root}/assets/a%2E{ext}?v=1#x");
            assert_eq!(
                relative(&root, &url),
                Some((format!("assets/a.{ext}"), mime))
            );
        }
        for path in [
            "a.mjs",
            "a.html.txt",
            "a.svgz",
            "a%00.js",
            "a%3F.js",
            "%2e%2e%2fx.js",
            "a/.hidden.js",
        ] {
            assert!(relative(&root, &format!("{root}/{path}")).is_none());
        }
    }

    #[test]
    fn reject_relative_paths_parent_components_devices_and_streams() {
        for input in [
            r"relative.txt",
            r"C:relative.txt",
            r"C:\a\..\b",
            r"\\.\NUL",
            r"C:\a.txt:hidden",
        ] {
            assert!(metadata(Path::new(input)).is_none());
        }
    }
}
