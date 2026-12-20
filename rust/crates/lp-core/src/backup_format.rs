//! Portable, versioned backup envelope shared with the Windows client.
use crate::config::{self, LauncherConfig};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{Read, Seek, Write},
    path::Path,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const LIMIT: u64 = 512 * 1024 * 1024;
pub const COUNT: usize = 10_000;
pub type Files = BTreeMap<String, Vec<u8>>;
pub struct Snapshot {
    pub config: Value,
    pub assets: Files,
    pub plugins: Option<Files>,
    pub version: String,
}

pub fn safe_relative(path: &str) -> bool {
    path.split('/').all(|part| {
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        !part.is_empty()
            && !part.ends_with([' ', '.'])
            && !part
                .chars()
                .any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
            && !matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            && !["COM", "LPT"].iter().any(|prefix| {
                stem.strip_prefix(prefix)
                    .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
            })
    })
}
fn visit(node: &mut Value, f: &mut impl FnMut(&str) -> Result<String>) -> Result<()> {
    match node {
        Value::Array(arr) => {
            for v in arr {
                visit(v, f)?
            }
        }
        Value::Object(obj) => {
            for (field, v) in obj {
                if let Value::String(s) = v
                    && (field.eq_ignore_ascii_case("CustomIconPath")
                        || field.eq_ignore_ascii_case("BackgroundPath")
                        || field.eq_ignore_ascii_case("Path")
                            && s.to_ascii_lowercase().ends_with(".lnk")
                        || s.starts_with("qdtasset:"))
                {
                    *s = f(s)?;
                } else {
                    visit(v, f)?
                }
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn bounded_read(mut input: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.by_ref().take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "备份内容超过大小上限");
    Ok(bytes)
}
fn parse(raw: &[u8]) -> Result<Value> {
    Ok(serde_json::from_slice(
        raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw),
    )?)
}
fn plugin_path(path: &str) -> bool {
    safe_relative(path)
        && path
            .split_once('/')
            .is_some_and(|(dir, _)| matches!(dir, "Packages" | "Data" | "WebProfiles"))
}

impl Snapshot {
    pub fn capture(config: &LauncherConfig, plugins: Option<Files>) -> Result<Self> {
        let mut node: Value = serde_json::from_str(&config::to_json(config))?;
        let mut assets = Files::new();
        let mut total = plugins
            .iter()
            .flat_map(|p| p.values())
            .map(|v| v.len() as u64)
            .sum::<u64>();
        ensure!(total <= LIMIT, "插件快照过大");
        let mut captured = BTreeMap::<String, String>::new();
        visit(&mut node, &mut |s| {
            if let Some(v) = captured.get(s) {
                return Ok(v.clone());
            }
            ensure!(!s.starts_with("qdtasset:"), "存在尚未恢复的素材引用");
            let path = Path::new(s);
            if s.is_empty() || !path.try_exists()? || path.is_dir() {
                return Ok(s.to_owned());
            }
            let data = bounded_read(fs::File::open(path)?, LIMIT)?;
            let key = crate::theme_preset::asset_entry_name(&data, s);
            if !assets.contains_key(&key) {
                total += data.len() as u64;
                ensure!(total <= LIMIT, "备份超过 512 MiB");
                assets.insert(key.clone(), data);
            }
            captured.insert(s.to_owned(), format!("qdtasset:{key}"));
            Ok(format!("qdtasset:{key}"))
        })?;
        for (s, reference) in captured {
            let data = &assets[&reference[9..]];
            ensure!(
                bounded_read(fs::File::open(s)?, data.len() as u64)? == *data,
                "素材正在修改"
            );
        }
        Ok(Self {
            config: node,
            assets,
            plugins,
            version: env!("CARGO_PKG_VERSION").into(),
        })
    }
    pub fn fingerprint(&self) -> Result<String> {
        let mut hash = Sha256::new();
        hash.update(serde_json::to_vec(&self.config)?);
        for (key, data) in self.plugins.iter().flatten() {
            hash.update(key.as_bytes());
            hash.update([0]);
            hash.update(Sha256::digest(data));
        }
        Ok(format!("{:X}", hash.finalize()))
    }
    pub fn write(&self, writer: impl Write + Seek, created: &str) -> Result<()> {
        let mut zip = ZipWriter::new(writer);
        let mut header = json!({"Format":"LaunchPad.Backup","FormatVersion":if self.plugins.is_some(){2}else{1},"Version":self.version,"CreatedUtc":created});
        if self.plugins.is_some() {
            header["PluginSnapshotVersion"] = 1.into()
        }
        let mut total = 0;
        let mut names = HashSet::new();
        let mut add = |path: &str, data: &[u8]| -> Result<()> {
            total += data.len() as u64;
            ensure!(
                total <= LIMIT
                    && names.len() < COUNT
                    && safe_relative(path)
                    && names.insert(path.to_lowercase()),
                "备份内容不符合限制"
            );
            zip.start_file(path, SimpleFileOptions::default())?;
            zip.write_all(data)?;
            Ok(())
        };
        add("manifest.json", &serde_json::to_vec(&header)?)?;
        add("config.json", &serde_json::to_vec(&self.config)?)?;
        for (path, data) in &self.assets {
            add(path, data)?
        }
        for (path, data) in self.plugins.iter().flatten() {
            ensure!(plugin_path(path), "插件路径无效");
            add(&format!("plugins/{path}"), data)?;
        }
        zip.finish()?;
        Ok(())
    }
    pub fn read(reader: impl Read + Seek) -> Result<Self> {
        let mut zip = ZipArchive::new(reader)?;
        ensure!(zip.len() <= COUNT, "备份条目过多");
        let mut total = 0;
        let mut names = HashSet::new();
        let mut config = None;
        let mut assets = Files::new();
        let mut plugins = Files::new();
        let mut header = None;
        for i in 0..zip.len() {
            let file = zip.by_index(i)?;
            let path = file.name()?.into_owned();
            ensure!(
                safe_relative(&path) && names.insert(path.to_lowercase()) && !file.is_symlink(),
                "无效或重复的备份路径"
            );
            ensure!(file.size() <= LIMIT - total, "备份超过 512 MiB");
            let limit = if path == "manifest.json" {
                65536.min(LIMIT - total)
            } else {
                LIMIT - total
            };
            let bytes = bounded_read(file, limit)?;
            total += bytes.len() as u64;
            match path.as_str() {
                "manifest.json" => header = Some(parse(&bytes)?),
                "config.json" => config = Some(parse(&bytes)?),
                _ if path.starts_with("assets/") => {
                    ensure!(
                        !path[7..].contains('/') && !path[7..].contains(".."),
                        "无效的素材路径"
                    );
                    assets.insert(path, bytes);
                }
                _ if path.starts_with("plugins/") => {
                    ensure!(plugin_path(&path[8..]), "无效的插件路径");
                    plugins.insert(path[8..].into(), bytes);
                }
                _ => {}
            }
        }
        let mut config = config.context("缺少 config.json")?;
        config::from_json(&config.to_string())?;
        visit(&mut config, &mut |s| {
            if let Some(k) = s.strip_prefix("qdtasset:") {
                ensure!(assets.contains_key(k), "备份素材缺失")
            }
            Ok(s.into())
        })?;
        let h = header.unwrap_or_else(|| json!({"Format":"LaunchPad.Backup","FormatVersion":1}));
        ensure!(h["Format"] == "LaunchPad.Backup", "备份标识不正确");
        let plugins = match h["FormatVersion"].as_u64() {
            Some(1) if plugins.is_empty() && h["PluginSnapshotVersion"].is_null() => None,
            Some(2) if h["PluginSnapshotVersion"] == 1 => Some(plugins),
            _ => bail!("不支持的备份或插件快照版本"),
        };
        Ok(Self {
            config,
            assets,
            plugins,
            version: h["Version"].as_str().unwrap_or("unknown").to_string(),
        })
    }
    pub fn materialize(&mut self, root: &Path) -> Result<LauncherConfig> {
        fs::create_dir_all(root)?;
        for (path, data) in &self.assets {
            let name = path.strip_prefix("assets/").context("素材路径无效")?;
            ensure!(safe_relative(name) && !name.contains('/'), "素材路径无效");
            fs::File::create_new(root.join(name))?.write_all(data)?;
        }
        visit(&mut self.config, &mut |s| {
            Ok(match s.strip_prefix("qdtasset:assets/") {
                Some(name) => root.join(name).to_string_lossy().into_owned(),
                None => s.to_owned(),
            })
        })?;
        Ok(config::from_json(&self.config.to_string())?)
    }
}
