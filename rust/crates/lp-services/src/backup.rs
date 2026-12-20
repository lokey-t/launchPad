//! Backup records and transactional plugin replacement. The application serializes operations.
use anyhow::{Context, Result, ensure};
use lp_core::{
    backup_format::{COUNT, Files, LIMIT, Snapshot, bounded_read, safe_relative},
    config::LauncherConfig,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::SystemTime,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

fn id() -> String {
    Uuid::new_v4().simple().to_string()
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    List,
    Automatic,
    Create(String),
    Import(PathBuf),
    Export(Point, PathBuf),
    Update(Point),
    Delete(Point),
    Restore(Option<Point>),
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct Point {
    pub id: String,
    pub name: String,
    pub saved: bool,
    pub created_utc: String,
    pub version: String,
}
impl Point {
    fn new(name: &str, saved: bool, version: String) -> Result<Self> {
        Ok(Self {
            id: id(),
            name: name.to_string(),
            created_utc: OffsetDateTime::now_utc().format(&Rfc3339)?,
            saved,
            version,
        })
    }
}

fn non_link(path: &Path) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.file_attributes() & 0x400 == 0,
        "不支持链接或联结点 {}",
        path.display()
    );
    Ok(meta)
}

type Inventory = BTreeMap<String, (u64, SystemTime)>;
fn inventory(root: &Path) -> Result<Inventory> {
    let mut list = Inventory::new();
    if !root.try_exists()? {
        return Ok(list);
    }
    non_link(root)?;
    let mut pending = vec![];
    for area in ["Packages", "Data", "WebProfiles"] {
        let path = root.join(area);
        if path.try_exists()? {
            pending.push(path)
        }
    }
    while let Some(dir) = pending.pop() {
        non_link(&dir)?;
        for item in fs::read_dir(dir)? {
            let path = item?.path();
            let relative = path
                .strip_prefix(root)?
                .to_str()
                .context("插件路径编码无效")?
                .replace('\\', "/");
            ensure!(safe_relative(&relative), "插件路径无效");
            let meta = non_link(&path)?;
            if relative.starts_with("WebProfiles/") {
                let name = relative
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if matches!(
                    name.as_str(),
                    "cache"
                        | "code cache"
                        | "gpucache"
                        | "dawncache"
                        | "shadercache"
                        | "grshadercache"
                        | "crashpad"
                        | "browsermetrics"
                        | "lock"
                        | "lockfile"
                        | "singletonlock"
                        | "singletoncookie"
                        | "singletonsocket"
                ) {
                    continue;
                }
                if !meta.is_dir()
                    && ![
                        "/Local Storage/",
                        "/IndexedDB/",
                        "/File System/",
                        "/WebStorage/",
                        "/LaunchPadStorage/",
                    ]
                    .iter()
                    .any(|part| relative.contains(part))
                {
                    continue;
                }
            }
            if meta.is_dir() {
                pending.push(path)
            } else {
                list.insert(relative, (meta.len(), meta.modified()?));
                ensure!(list.len() <= COUNT - 2, "插件文件过多");
            }
        }
    }
    Ok(list)
}
fn capture(root: &Path) -> Result<Files> {
    let before = inventory(root)?;
    let mut files = Files::new();
    let mut remaining = LIMIT;
    for (key, (size, _)) in &before {
        ensure!(*size <= remaining, "插件备份过大");
        let data = bounded_read(fs::File::open(root.join(key))?, *size)?;
        ensure!(data.len() as u64 == *size, "插件数据正在修改");
        files.insert(key.clone(), data);
        remaining -= size;
    }
    for (key, data) in &files {
        ensure!(
            bounded_read(fs::File::open(root.join(key))?, data.len() as u64)? == *data,
            "插件数据正在修改"
        );
    }
    ensure!(before == inventory(root)?, "插件数据正在修改");
    Ok(files)
}

pub struct Store {
    data: PathBuf,
    last: Option<String>,
}
impl Store {
    pub fn new(data: PathBuf) -> Self {
        Self { data, last: None }
    }
    fn root(&self) -> PathBuf {
        self.data.join("Backups")
    }
    fn path(&self, point: &Point, ext: &str) -> Result<PathBuf> {
        ensure!(
            point.id.len() == 32 && point.id.bytes().all(|c| c.is_ascii_hexdigit()),
            "备份编号无效"
        );
        Ok(self.root().join(format!("{}.{ext}", point.id)))
    }
    pub fn list(&self) -> Result<Vec<Point>> {
        let mut points = vec![];
        if !self.root().try_exists()? {
            return Ok(points);
        }
        for entry in fs::read_dir(self.root())?.flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|ext| ext == "json")
                && let Ok(raw) = fs::read(&p)
                && let Ok(point) = serde_json::from_slice::<Point>(
                    raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw),
                )
                && self.path(&point, "json").is_ok_and(|f| f == p)
                && self.path(&point, "qdtbackup")?.is_file()
            {
                points.push(point);
            }
        }
        points.sort_by(|a, b| b.created_utc.cmp(&a.created_utc));
        Ok(points)
    }
    pub fn update(&self, p: &Point) -> Result<()> {
        let tmp = self.path(p, "json.tmp")?;
        fs::write(&tmp, serde_json::to_vec_pretty(p)?)?;
        fs::rename(tmp, self.path(p, "json")?)?;
        Ok(())
    }
    pub fn delete(&self, p: &Point) -> Result<()> {
        fs::remove_file(self.path(p, "qdtbackup")?)?;
        fs::remove_file(self.path(p, "json")?)?;
        Ok(())
    }
    pub fn export(&self, p: &Point, dest: &Path) -> Result<()> {
        let src = self.path(p, "qdtbackup")?;
        ensure!(src != dest, "无法覆盖源备份");
        let tmp = dest.with_extension(format!("{}.tmp", id()));
        fs::copy(src, &tmp)?;
        fs::rename(tmp, dest)?;
        Ok(())
    }
    fn finish(&self, p: Point, temp: &Path) -> Result<Point> {
        let target = self.path(&p, "qdtbackup")?;
        fs::rename(temp, &target)?;
        if let Err(e) = self.update(&p) {
            let _ = fs::remove_file(target);
            return Err(e);
        }
        Ok(p)
    }
    pub fn import(&self, src: &Path) -> Result<Point> {
        fs::create_dir_all(self.root())?;
        let temp = self.root().join(format!("{}.tmp", id()));
        let result = (|| {
            fs::copy(src, &temp)?;
            let data = Snapshot::read(fs::File::open(&temp)?)?;
            self.finish(
                Point::new(
                    src.file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("导入备份"),
                    true,
                    data.version,
                )?,
                &temp,
            )
        })();
        let _ = fs::remove_file(temp);
        result
    }
    fn write(&self, snapshot: Snapshot, name: &str, saved: bool) -> Result<Point> {
        fs::create_dir_all(self.root())?;
        let p = Point::new(name, saved, snapshot.version.clone())?;
        let tmp = self.path(&p, "tmp")?;
        let result = (|| {
            let mut out = fs::File::create_new(&tmp)?;
            snapshot.write(&mut out, &p.created_utc)?;
            out.sync_all()?;
            drop(out);
            self.finish(p, &tmp)
        })();
        let _ = fs::remove_file(tmp);
        result
    }
    fn snapshot(&self, cfg: &LauncherConfig) -> Result<Snapshot> {
        Snapshot::capture(cfg, Some(capture(&self.data.join("Plugins"))?))
    }
    pub fn create(&self, cfg: &LauncherConfig, name: &str) -> Result<Point> {
        self.write(self.snapshot(cfg)?, name, true)
    }
    pub fn automatic(&mut self, cfg: &LauncherConfig) -> Result<bool> {
        if !cfg.auto_backup {
            self.last = None;
            return Ok(false);
        }
        let snapshot = self.snapshot(cfg)?;
        let fingerprint = snapshot.fingerprint()?;
        if self.last.as_ref() == Some(&fingerprint) {
            return Ok(false);
        }
        self.write(snapshot, "自动备份", false)?;
        self.last = Some(fingerprint);
        for p in self.list()?.into_iter().filter(|p| !p.saved).skip(30) {
            self.delete(&p)?
        }
        Ok(true)
    }
    pub fn restore(
        &mut self,
        p: Option<&Point>,
        current: &LauncherConfig,
        commit: impl FnOnce(&LauncherConfig) -> Result<()>,
    ) -> Result<LauncherConfig> {
        let snapshot = p
            .map(|p| Snapshot::read(fs::File::open(self.path(p, "qdtbackup")?)?))
            .transpose()?;
        self.create(current, "恢复前保护备份")?;
        let asset_root = self.data.join("RestoredAssets").join(id());
        let (cfg, plugins) = if let Some(mut s) = snapshot {
            (s.materialize(&asset_root)?, s.plugins)
        } else {
            (
                LauncherConfig {
                    onboarding_pending: false,
                    ..Default::default()
                },
                Some(Files::new()),
            )
        };
        let result = if let Some(files) = plugins {
            self.replace(files, || commit(&cfg))
        } else {
            commit(&cfg)
        };
        if let Err(err) = result {
            if asset_root.is_dir() {
                let _ = fs::remove_dir_all(asset_root);
            }
            return Err(err);
        }
        self.last = None;
        Ok(cfg)
    }
    fn replace(&self, files: Files, commit: impl FnOnce() -> Result<()>) -> Result<()> {
        let root = self.data.join("Plugins");
        let stage = self.data.join(format!("PluginRestore-{}", id()));
        let rollback = self.data.join(format!("PluginRollback-{}", id()));
        fs::create_dir(&stage)?;
        let result = (|| {
            let write = |key: &str, data: &[u8]| -> Result<()> {
                ensure!(safe_relative(key), "非法路径");
                let target = stage.join(key);
                fs::create_dir_all(target.parent().context("缺少父目录")?)?;
                fs::File::create_new(target)?.write_all(data)?;
                Ok(())
            };
            for (key, data) in files {
                write(&key, &data)?;
                if key.starts_with("WebProfiles/") && key.contains("/LaunchPadStorage/") {
                    write(
                        &key.replace("/LaunchPadStorage/", "/LaunchPadRestore/"),
                        &data,
                    )?;
                }
            }
            let moved = root.try_exists()?;
            if moved {
                inventory(&root)?;
                fs::rename(&root, &rollback)?
            }
            if let Err(e) = fs::rename(&stage, &root) {
                if moved {
                    fs::rename(&rollback, &root)?
                }
                return Err(e.into());
            }
            if let Err(e) = commit() {
                fs::rename(&root, &stage)?;
                if moved {
                    fs::rename(&rollback, &root)?
                }
                return Err(e);
            }
            if moved {
                let _ = fs::remove_dir_all(rollback);
            }
            Ok(())
        })();
        if stage.is_dir() {
            let _ = fs::remove_dir_all(stage);
        }
        result
    }
}
