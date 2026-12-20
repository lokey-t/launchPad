use std::collections::{BTreeMap, BinaryHeap, HashSet};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{env, fs, io};

#[derive(Debug, Clone, Default)]
pub struct Results {
    pub files: Vec<File>,
    pub total: usize,
    pub visited: usize,
    pub indexing: bool,
    pub count: usize,
    pub degraded: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct File {
    pub path: PathBuf,
    pub size: Option<u64>,
    pub modified: i64,
}

pub(crate) struct Entry {
    pub name: Box<str>,
    pub size: u64,
    pub modified: i64,
}
impl Entry {
    pub fn new(name: &str, m: &fs::Metadata) -> Self {
        Self {
            name: name.into(),
            size: if m.is_dir() { u64::MAX } else { m.len() },
            modified: m
                .modified()
                .ok()
                .and_then(|v| v.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |v| v.as_secs() as i64),
        }
    }
}

pub(crate) fn key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

pub(crate) struct Priorities {
    pub preferred: HashSet<String>,
    pub user: Vec<PathBuf>,
    users: HashSet<String>,
    system: HashSet<String>,
}
impl Default for Priorities {
    fn default() -> Self {
        let mut user = Vec::new();
        if let Some(home) = env::var_os("USERPROFILE") {
            for name in [
                "Desktop",
                "Documents",
                "Pictures",
                "Music",
                "Videos",
                "Downloads",
            ] {
                user.push(PathBuf::from(&home).join(name));
            }
        }
        Self {
            preferred: HashSet::new(),
            users: user.iter().map(|p| key(p)).collect(),
            user,
            system: [
                "WINDIR",
                "ProgramFiles",
                "ProgramFiles(x86)",
                "ProgramData",
                "APPDATA",
                "LOCALAPPDATA",
            ]
            .into_iter()
            .filter_map(env::var_os)
            .map(|p| key(Path::new(&p)))
            .collect(),
        }
    }
}
impl Priorities {
    pub fn rank(&self, path: &str) -> u8 {
        let mut user = false;
        let mut system = false;
        for part in Path::new(path).ancestors().filter_map(Path::to_str) {
            if self.preferred.contains(part) {
                return 0;
            }
            system |= self.system.contains(part)
                || matches!(
                    part.rsplit('\\').next(),
                    Some("appdata" | "$recycle.bin" | "system volume information")
                );
            user |= self.users.contains(part);
        }
        if system {
            3
        } else if user {
            1
        } else {
            2
        }
    }
}

#[derive(Default)]
pub(crate) struct Catalog {
    pub dirs: BTreeMap<Arc<Path>, Vec<Entry>>,
    pub version: u64,
    pub priorities: Priorities,
    pub indexing: bool,
    pub degraded: bool,
}

const MAGIC: &[u8; 8] = b"LPSIDX02";
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn read<const N: usize>(r: &mut impl Read) -> io::Result<[u8; N]> {
    let mut buf = [0; N];
    r.read_exact(&mut buf)?;
    Ok(buf)
}
fn read_text(r: &mut impl Read) -> io::Result<String> {
    let len = u32::from_le_bytes(read(r)?) as usize;
    if !(1..=131072).contains(&len) {
        return Err(invalid());
    }
    let mut data = vec![0; len];
    r.read_exact(&mut data)?;
    String::from_utf8(data).map_err(|_| invalid())
}
fn write_text(w: &mut impl Write, s: &str) -> io::Result<()> {
    w.write_all(&(s.len() as u32).to_le_bytes())?;
    w.write_all(s.as_bytes())
}
impl Catalog {
    pub fn save(&self, cache: &Path, stop: impl Fn() -> bool) -> io::Result<()> {
        fs::create_dir_all(cache)?;
        let tmp = cache.join("files.tmp");
        let mut w = BufWriter::new(fs::File::create(&tmp)?);
        w.write_all(MAGIC)?;
        w.write_all(&(self.dirs.len() as u32).to_le_bytes())?;
        for (dir, rows) in &self.dirs {
            write_text(&mut w, dir.to_str().ok_or_else(invalid)?)?;
            w.write_all(&(rows.len() as u32).to_le_bytes())?;
            for row in rows {
                if stop() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                write_text(&mut w, &row.name)?;
                w.write_all(&row.size.to_le_bytes())?;
                w.write_all(&row.modified.to_le_bytes())?;
            }
        }
        w.flush()?;
        w.get_ref().sync_all()?;
        drop(w);
        fs::rename(tmp, cache.join("files.bin"))
    }

    pub fn load(cache: &Path, roots: &[PathBuf], stop: impl Fn() -> bool) -> io::Result<Self> {
        let mut r = BufReader::new(fs::File::open(cache.join("files.bin"))?);
        if &read::<8>(&mut r)? != MAGIC {
            return Err(invalid());
        }
        let mut db = Self::default();
        for _ in 0..u32::from_le_bytes(read(&mut r)?) {
            let dir = PathBuf::from(read_text(&mut r)?);
            if !dir.is_absolute()
                || dir
                    .components()
                    .any(|a| a == std::path::Component::ParentDir)
                || !roots.iter().any(|p| dir.starts_with(p))
                || dir.starts_with(cache)
            {
                return Err(invalid());
            }
            let mut rows = Vec::new();
            for _ in 0..u32::from_le_bytes(read(&mut r)?) {
                if stop() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                let name = read_text(&mut r)?;
                if name.contains(['\\', '/', ':', '\0']) || matches!(name.as_str(), "." | "..") {
                    return Err(invalid());
                }
                let size = u64::from_le_bytes(read(&mut r)?);
                let modified = i64::from_le_bytes(read(&mut r)?);
                rows.push(Entry {
                    name: name.into_boxed_str(),
                    size,
                    modified,
                });
            }
            if db.dirs.insert(dir.into(), rows).is_some() {
                return Err(invalid());
            }
        }
        if r.read(&mut [0])? != 0 {
            return Err(invalid());
        }
        Ok(db)
    }
}

type Candidates = Vec<(Arc<Path>, usize)>;
#[derive(Default)]
pub(crate) struct Query {
    previous: String,
    version: u64,
    candidates: Option<Candidates>,
}

impl Query {
    pub fn run(
        &mut self,
        db: &Catalog,
        query: &str,
        limit: usize,
        cancel: impl Fn() -> bool,
    ) -> Option<Results> {
        let query = query.trim().to_lowercase();
        let limit = limit.clamp(1, 100);
        let tokens: Vec<_> = query.split_whitespace().collect();
        let mut out = Results {
            count: db.dirs.values().map(Vec::len).sum(),
            indexing: db.indexing,
            degraded: db.degraded,
            ..Default::default()
        };
        if cancel() {
            return None;
        }
        if tokens.is_empty() {
            return Some(out);
        }
        let mut candidates = Some(Vec::new());
        let mut best = BinaryHeap::new();
        let mut path = String::new();
        let mut last_dir: Option<Arc<Path>> = None;
        let mut source = 2;
        let mut prefix = 0;
        let mut check = |dir: &Arc<Path>, idx: usize, row: &Entry| {
            if out.visited & 127 == 0 && cancel() {
                return false;
            }
            out.visited += 1;
            if last_dir.as_ref().is_none_or(|prev| !Arc::ptr_eq(prev, dir)) {
                path = key(dir);
                source = db.priorities.rank(&path);
                if !path.ends_with('\\') {
                    path.push('\\')
                }
                prefix = path.len();
                last_dir = Some(dir.clone());
            }
            path.truncate(prefix);
            path.push_str(&row.name.to_lowercase());
            let lower = &path;
            if !tokens.iter().all(|t| lower.contains(t)) {
                return true;
            }
            out.total += 1;
            if out.total > 50_000 {
                candidates = None
            } else if let Some(list) = &mut candidates {
                list.push((dir.clone(), idx))
            }
            let name = lower.rsplit('\\').next().unwrap_or_default();
            let rank = if name == query {
                0
            } else if name.starts_with(&query) {
                1
            } else if tokens.iter().all(|t| name.contains(t)) {
                2
            } else {
                3
            };
            let priority = if db.priorities.preferred.contains(lower) {
                0
            } else if row.size == u64::MAX {
                db.priorities.rank(lower)
            } else {
                source
            };
            let score = priority * 10 + rank;
            if best.len() == limit {
                if best
                    .peek()
                    .is_some_and(|(s, n, p, _): &(u8, String, String, File)| {
                        (score, name, lower.as_str()) >= (*s, n.as_str(), p.as_str())
                    })
                {
                    return true;
                }
                best.pop();
            }
            best.push((
                score,
                name.to_owned(),
                lower.clone(),
                File {
                    path: dir.join(&*row.name),
                    size: (row.size != u64::MAX).then_some(row.size),
                    modified: row.modified,
                },
            ));
            true
        };
        if self.version == db.version
            && query.contains(&self.previous)
            && let Some(rows) = &self.candidates
        {
            for (dir, idx) in rows {
                if !check(dir, *idx, &db.dirs[dir][*idx]) {
                    return None;
                }
            }
        } else {
            for (dir, rows) in &db.dirs {
                for (idx, row) in rows.iter().enumerate() {
                    if !check(dir, idx, row) {
                        return None;
                    }
                }
            }
        }
        if cancel() {
            return None;
        }
        self.previous = query;
        self.version = db.version;
        self.candidates = candidates;
        out.files = best.into_sorted_vec().into_iter().map(|x| x.3).collect();
        Some(out)
    }
}
