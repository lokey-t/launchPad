use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
pub const MAX: u64 = 1024 * 1024 * 1024;
pub const APP: &str = "LaunchPad.exe";
pub const DLL: &str = "WebView2Loader.dll";
pub const MANIFEST: &str = "LaunchPad-update-bundle-win-x64-native.json";
pub type Version = [u16; 4];
pub fn version(tag: &str) -> Option<Version> {
    let s = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let mut v = [0; 4];
    if !(2..=4).contains(&s.split('.').count()) {
        return None;
    }
    for (i, part) in s.split('.').enumerate() {
        if !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        v[i] = part.parse().ok()?;
    }
    Some(v)
}
pub fn display([a, b, c, d]: Version) -> String {
    if d != 0 {
        format!("{a}.{b}.{c}.{d}")
    } else if c != 0 {
        format!("{a}.{b}.{c}")
    } else {
        format!("{a}.{b}")
    }
}
pub fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn program(path: &str) -> bool {
    matches!(path, APP | DLL)
}
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct File {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}
impl File {
    pub fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() as u64 == self.size && sha(bytes).eq_ignore_ascii_case(&self.sha256)
    }
}
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct Bundle {
    pub asset: String,
    pub size: u64,
    pub sha256: String,
    pub paths: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct Manifest {
    pub format: u8,
    pub version: String,
    pub base_version: String,
    pub runtime: String,
    pub flavor: String,
    pub files: Vec<File>,
    pub bundle: Bundle,
}
pub fn validate_files(files: &[File]) -> Result<()> {
    let mut names = HashSet::new();
    let mut remain = MAX;
    for f in files {
        ensure!(
            program(&f.path)
                && names.insert(f.path.as_str())
                && digest(&f.sha256)
                && f.size > 0
                && f.size <= remain,
            "更新文件清单无效"
        );
        remain -= f.size;
    }
    ensure!(names.contains(APP), "缺少 LaunchPad.exe");
    Ok(())
}
impl Manifest {
    pub fn validate(&self, local: Version, target: Version) -> Result<()> {
        ensure!(
            self.format == 2
                && self.runtime == "win-x64"
                && self.flavor == "native"
                && version(&self.version) == Some(target),
            "不兼容的更新清单"
        );
        let base = version(&self.base_version).context("基线版本无效")?;
        ensure!(base == local && base < target, "版本不匹配");
        validate_files(&self.files)?;
        let b = &self.bundle;
        ensure!(
            b.asset
                == format!(
                    "LaunchPad-delta-{}-to-{}-win-x64-native.zip",
                    display(base),
                    display(target)
                )
                && digest(&b.sha256)
                && b.size > 0
                && b.size <= MAX,
            "增量包无效"
        );
        let mut paths = HashSet::new();
        ensure!(
            !b.paths.is_empty()
                && b.paths
                    .iter()
                    .all(|p| paths.insert(p) && self.files.iter().any(|f| f.path == *p)),
            "增量文件列表无效"
        );
        Ok(())
    }
}
