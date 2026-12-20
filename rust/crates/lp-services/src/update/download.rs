use super::*;
use std::{
    collections::HashSet,
    io::{Cursor, Read},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

#[derive(Debug, Clone)]
struct Asset {
    name: String,
    url: String,
    digest: Option<String>,
}
#[derive(Debug, Clone)]
pub struct Release {
    pub source: String,
    pub notes: String,
    pub version: Version,
    latency: Duration,
    assets: Vec<Asset>,
}
const SOURCES: [(&str, &str); 2] = [
    (
        "GitHub",
        "https://api.github.com/repos/lokey-t/launchPad/releases?per_page=30",
    ),
    (
        "Gitee",
        "https://gitee.com/api/v5/repos/lokey-t/launchPad/releases?per_page=30",
    ),
];
fn valid_url(url: &str) -> bool {
    let s = url.to_ascii_lowercase();
    ["github.com", "gitee.com"].iter().any(|host| {
        s.starts_with(&format!(
            "https://{host}/lokey-t/launchpad/releases/download/"
        ))
    }) && !s.contains("..")
        && !s.contains(['\\', '%', '#', '?'])
}
fn get(url: &str, max: u64, cancel: &AtomicBool) -> Result<Vec<u8>> {
    ensure!(!cancel.load(Ordering::Relaxed), "已取消");
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent();
    let mut response = agent
        .get(url)
        .header("User-Agent", "LaunchPad-Updater/2.0")
        .call()?;
    let mut reader = response.body_mut().as_reader();
    let mut data = vec![];
    let mut buf = [0; 32768];
    loop {
        ensure!(!cancel.load(Ordering::Relaxed), "已取消");
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        ensure!((data.len() + n) as u64 <= max, "下载内容过大");
        data.extend_from_slice(&buf[..n]);
    }
    Ok(data)
}
fn parse_releases(data: &[u8], source: &str, latency: Duration) -> Result<Vec<Release>> {
    let list: Vec<serde_json::Value> = serde_json::from_slice(data)?;
    Ok(list
        .iter()
        .filter(|r| r["draft"] != true && r["prerelease"] != true)
        .filter_map(|r| {
            let version = version(r["tag_name"].as_str()?)?;
            let assets = r["assets"]
                .as_array()?
                .iter()
                .filter_map(|a| {
                    let url = a["browser_download_url"].as_str()?;
                    let name = a["name"].as_str()?;
                    if !valid_url(url) {
                        return None;
                    }
                    Some(Asset {
                        name: name.into(),
                        url: url.into(),
                        digest: a["digest"]
                            .as_str()
                            .and_then(|v| v.strip_prefix("sha256:"))
                            .map(String::from),
                    })
                })
                .collect();
            Some(Release {
                version,
                source: source.to_string(),
                notes: r["body"].as_str().unwrap_or_default().into(),
                latency,
                assets,
            })
        })
        .collect())
}
fn select(mut all: Vec<Release>, current: Version) -> Vec<Release> {
    if let Some(newest) = all.iter().map(|r| r.version).max().filter(|v| *v > current) {
        all.retain(|r| r.version == newest);
        all.sort_by_key(|r| r.latency);
        all
    } else {
        vec![]
    }
}
pub fn check(cancel: &AtomicBool) -> Result<Vec<Release>> {
    let results = std::thread::scope(|s| {
        let threads = SOURCES.map(|(name, url)| {
            s.spawn(move || {
                let now = Instant::now();
                let raw = get(url, 8 * 1024 * 1024, cancel)?;
                parse_releases(&raw, name, now.elapsed())
            })
        });
        threads
            .into_iter()
            .filter_map(|t| t.join().ok()?.ok())
            .collect::<Vec<_>>()
    });
    ensure!(!results.is_empty(), "无法连接更新源");
    Ok(select(
        results.into_iter().flatten().collect(),
        version(env!("CARGO_PKG_VERSION")).context("软件版本无效")?,
    ))
}
impl Release {
    fn asset(&self, name: &str) -> Result<&Asset> {
        self.assets
            .iter()
            .find(|a| a.name == name)
            .context("缺少更新附件")
    }
    fn fetch(&self, name: &str, limit: u64, cancel: &AtomicBool) -> Result<Vec<u8>> {
        get(&self.asset(name)?.url, limit, cancel)
    }
}
fn unpack(raw: Vec<u8>, dir: &Path, cancel: &AtomicBool) -> Result<Vec<File>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(raw))?;
    ensure!(zip.len() <= 2, "更新包包含额外文件");
    let mut names = HashSet::new();
    let mut files = vec![];
    let mut remain = MAX;
    for i in 0..zip.len() {
        ensure!(!cancel.load(Ordering::Relaxed), "已取消");
        let file = zip.by_index(i)?;
        let name = file.name()?.into_owned();
        ensure!(
            program(&name)
                && names.insert(name.clone())
                && !file.is_symlink()
                && file.size() <= remain,
            "更新文件无效"
        );
        let data = lp_core::backup_format::bounded_read(file, remain)?;
        remain -= data.len() as u64;
        fs::File::create_new(dir.join(&name))?.write_all(&data)?;
        files.push(File {
            path: name,
            size: data.len() as u64,
            sha256: sha(&data),
        });
    }
    Ok(files)
}
fn delta(release: &Release, dir: &Path, root: &Path, cancel: &AtomicBool) -> Result<Vec<File>> {
    let raw = release.fetch(MANIFEST, 1024 * 1024, cancel)?;
    let manifest: Manifest =
        serde_json::from_slice(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw))?;
    manifest.validate(file_version(&root.join(APP))?, release.version)?;
    let b = &manifest.bundle;
    for item in &manifest.files {
        if !b.paths.contains(&item.path) {
            let src = root.join(&item.path);
            ensure!(matches_file(&src, item)?, "本地文件与基线不符");
            fs::copy(src, dir.join(&item.path))?;
        }
    }
    let data = release.fetch(&b.asset, b.size, cancel)?;
    ensure!(
        data.len() as u64 == b.size && sha(&data).eq_ignore_ascii_case(&b.sha256),
        "增量包校验失败"
    );
    let actual = unpack(data, dir, cancel)?;
    ensure!(
        actual.len() == b.paths.len() && actual.iter().all(|f| b.paths.contains(&f.path)),
        "增量包路径不匹配"
    );
    Ok(manifest.files)
}
fn full(release: &Release, dir: &Path, cancel: &AtomicBool) -> Result<Vec<File>> {
    let v = display(release.version);
    let name = format!("LaunchPad-v{v}-win-x64.zip");
    let asset = release.asset(&name)?;
    let hash = if let Some(s) = asset.digest.as_ref().filter(|s| digest(s)) {
        s.to_owned()
    } else {
        let list = release
            .fetch(&format!("LaunchPad-v{v}-sha256.txt"), 1024 * 1024, cancel)
            .or_else(|_| release.fetch("SHA256SUMS.txt", 1024 * 1024, cancel))?;
        String::from_utf8(list)?
            .lines()
            .find_map(|line| {
                let mut fields = line.split_whitespace();
                let hash = fields.next()?;
                (fields.next()?.trim_start_matches('*') == name && digest(hash))
                    .then(|| hash.to_owned())
            })
            .context("缺少校验值")?
    };
    let raw = release.fetch(&name, MAX, cancel)?;
    ensure!(sha(&raw).eq_ignore_ascii_case(&hash), "完整包校验失败");
    unpack(raw, dir, cancel)
}

pub fn prepare(
    mirrors: &[Release],
    cancel: &AtomicBool,
    progress: impl Fn(&str),
) -> Result<PathBuf> {
    ensure!(!cancel.load(Ordering::Relaxed), "已取消");
    let root = std::env::current_exe()?
        .parent()
        .context("缺少安装目录")?
        .to_path_buf();
    let probe = root.join(format!("{}.tmp", Uuid::new_v4()));
    fs::File::create_new(&probe).context("安装目录不可写，请手动下载")?;
    fs::remove_file(probe)?;
    let mut last = anyhow::anyhow!("无可用版本");
    for incremental in [true, false] {
        for release in mirrors {
            ensure!(!cancel.load(Ordering::Relaxed), "已取消");
            if incremental && release.asset(MANIFEST).is_err() {
                continue;
            }
            progress(&format!(
                "{} · {}",
                release.source,
                if incremental {
                    "下载增量包"
                } else {
                    "下载完整包"
                }
            ));
            let stage = stage_root().join(Uuid::new_v4().to_string());
            check_stage(&stage)?;
            let dir = stage.join("files");
            fs::create_dir_all(&dir)?;
            let attempt = (|| -> Result<()> {
                let files = if incremental {
                    delta(release, &dir, &root, cancel)?
                } else {
                    full(release, &dir, cancel)?
                };
                ensure!(!cancel.load(Ordering::Relaxed), "已取消");
                progress("正在校验更新文件");
                let plan = Plan {
                    parent: std::process::id(),
                    version: release.version,
                    files,
                };
                verify(&stage, &plan)?;
                fs::write(stage.join("plan.json"), serde_json::to_vec(&plan)?)?;
                Ok(())
            })();
            match attempt {
                Ok(()) => return Ok(stage),
                Err(e) => {
                    last = e;
                    let _ = fs::remove_dir_all(stage);
                }
            }
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn official_sources_and_order() {
        let raw=br#"[{"tag_name":"v3.2","prerelease":true,"assets":[]},{"tag_name":"v3.1","draft":true,"assets":[]},{"tag_name":"v3.0","assets":[]},{"tag_name":"v2.1","assets":[]}]"#;
        let mut a = parse_releases(raw, "slow", Duration::from_secs(2)).unwrap();
        a.extend(parse_releases(raw, "fast", Duration::from_secs(1)).unwrap());
        let mirrors = select(a, [2, 0, 0, 0]);
        assert_eq!(mirrors.len(), 2);
        assert_eq!(mirrors[0].source, "fast");
        assert!(!valid_url(
            "https://github.com@other.example/lokey-t/launchPad/releases/download/a"
        ));
        assert!(prepare(&mirrors, &AtomicBool::new(true), |_| {}).is_err());
    }
}
