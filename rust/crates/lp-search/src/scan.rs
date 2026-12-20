use super::*;
use catalog::Entry;
use notify::{EventKind, RecursiveMode, Watcher, event::ModifyKind};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap, HashSet},
    fs,
    os::windows::fs::MetadataExt,
    path::Path,
};
use windows::{
    Win32::{Storage::FileSystem::*, System::Threading::*},
    core::HSTRING,
};

fn roots(source: &Source) -> Vec<PathBuf> {
    if let Some(roots) = &source.roots {
        return roots.clone();
    }
    // SAFETY: valid UTF-16 roots, no borrowed output buffers.
    unsafe {
        let mask = GetLogicalDrives();
        (0..26)
            .filter(|i| mask & (1 << i) != 0)
            .filter_map(|i| {
                let root = format!("{}:\\", char::from(b'A' + i));
                let wide = HSTRING::from(&root);
                (matches!(GetDriveTypeW(&wide), 2 | 3)
                    && GetDiskFreeSpaceExW(&wide, None, None, None).is_ok())
                .then(|| root.into())
            })
            .collect()
    }
}
fn regular(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
}
fn allowed(p: &Path, roots: &[PathBuf], cache: &Path) -> bool {
    !p.starts_with(cache)
        && roots.iter().any(|r| p.starts_with(r))
        && !p.components().any(|a| a == std::path::Component::ParentDir)
}
fn safe_chain(path: &Path) -> bool {
    path.ancestors()
        .all(|p| fs::symlink_metadata(p).is_ok_and(|m| regular(&m)))
}
fn update(db: &mut Catalog, path: &Path, meta: Option<&fs::Metadata>) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    if let Some(rows) = db.dirs.get_mut(dir) {
        rows.retain(|r| !r.name.eq_ignore_ascii_case(name))
    }
    if let Some(m) = meta {
        db.dirs
            .entry(dir.into())
            .or_default()
            .push(Entry::new(name, m));
    }
    if meta.is_none_or(|m| !m.is_dir()) && db.dirs.contains_key(path) {
        db.dirs.retain(|p, _| !p.starts_with(path));
    }
    db.version += 1;
}

type Pending = BinaryHeap<Reverse<(u8, PathBuf)>>;
fn walk(shared: &Shared, source: &Source, mut queue: Pending, full: bool) {
    let mut seen = HashSet::new();
    let mut notify = Instant::now();
    let mut count = 0usize;
    while let Some(Reverse((_, path))) = queue.pop() {
        if shared.stopped() || shared.refresh.load(SeqCst) {
            return;
        }
        if path.starts_with(&source.cache) || !seen.insert(key(&path)) {
            continue;
        }
        if !fs::symlink_metadata(&path).is_ok_and(|m| regular(&m)) {
            continue;
        }
        let Ok(iter) = fs::read_dir(&path) else {
            shared.db.write().degraded = true;
            continue;
        };
        let mut rows = Vec::new();
        for item in iter.flatten() {
            if shared.stopped() || shared.refresh.load(SeqCst) {
                return;
            }
            count += 1;
            if count.is_multiple_of(512) && !shared.active.load(SeqCst) {
                thread::sleep(Duration::from_millis(10))
            }
            let Ok(meta) = item.metadata() else { continue };
            if !regular(&meta) || item.path() == source.cache {
                continue;
            }
            let Ok(name) = item.file_name().into_string() else {
                continue;
            };
            if meta.is_dir() {
                let dir = item.path();
                let rank = shared.db.read().priorities.rank(&key(&dir));
                queue.push(Reverse((rank, dir)));
            }
            rows.push(Entry::new(&name, &meta));
        }
        let mut db = shared.db.write();
        db.dirs.insert(path.into(), rows);
        db.version += 1;
        if notify.elapsed() > Duration::from_millis(600) {
            shared.changed();
            notify = Instant::now()
        }
    }
    if full {
        let mut db = shared.db.write();
        db.dirs.retain(|p, _| seen.contains(&key(p)));
        db.version += 1;
        db.indexing = false;
    }
    shared.changed();
}

fn rebuild(shared: &Shared, source: &Source, roots: &[PathBuf]) {
    let paths = shared.query.lock().1.clone();
    let mut pending = Pending::new();
    {
        let mut db = shared.db.write();
        db.indexing = true;
        db.version += 1;
        db.priorities.preferred = paths
            .iter()
            .filter(|p| p.is_absolute() && p.parent().is_some())
            .map(|p| key(p))
            .collect();
        for root in roots {
            pending.push(Reverse((2, root.clone())));
        }
        for p in &db.priorities.user {
            if allowed(p, roots, &source.cache) && safe_chain(p) {
                pending.push(Reverse((1, p.clone())))
            }
        }
    }
    shared.changed();
    for p in paths {
        if shared.stopped() {
            return;
        }
        if allowed(&p, roots, &source.cache)
            && safe_chain(&p)
            && let Ok(meta) = fs::symlink_metadata(&p)
        {
            if meta.is_dir() {
                pending.push(Reverse((0, p.clone())))
            }
            update(&mut shared.db.write(), &p, Some(&meta));
        }
    }
    walk(shared, source, pending, true);
}

fn watch(
    shared: &Arc<Shared>,
    source: &Source,
    roots: &[PathBuf],
    tx: Sender<(PathBuf, bool)>,
) -> Option<notify::RecommendedWatcher> {
    let s = shared.clone();
    let cache = source.cache.clone();
    shared.db.write().degraded = false;
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        match event {
            Ok(event) if !event.need_rescan() => {
                let recurse = matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))
                );
                for path in event.paths {
                    if !path.starts_with(&cache) && tx.try_send((path, recurse)).is_err() {
                        s.refresh.store(true, SeqCst)
                    }
                }
            }
            _ => s.refresh.store(true, SeqCst),
        }
        let _ = s.scan.try_send(());
    })
    .ok()?;
    for p in roots {
        if watcher.watch(p, RecursiveMode::Recursive).is_err() {
            shared.db.write().degraded = true
        }
    }
    Some(watcher)
}

pub(super) fn run(shared: Arc<Shared>, source: Source, rx: Receiver<()>) {
    // SAFETY: apply background scheduling only to this worker.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
    if rx.recv().is_err() || shared.stopped() {
        return;
    }
    let mut disks = roots(&source);
    if let Ok(mut cached) = Catalog::load(&source.cache, &disks, || shared.stopped()) {
        cached.indexing = true;
        let mut db = shared.db.write();
        cached.version = db.version + 1;
        *db = cached;
        shared.changed();
    }
    let (tx, changes) = bounded(10_000);
    let mut watcher = watch(&shared, &source, &disks, tx.clone());
    let mut check = Instant::now();
    let mut saved = Instant::now();
    let mut dirty = false;
    shared.refresh.store(true, SeqCst);
    while !shared.stopped() {
        if check.elapsed() >= Duration::from_secs(30) {
            check = Instant::now();
            let next = roots(&source);
            if next != disks {
                disks = next;
                watcher = watch(&shared, &source, &disks, tx.clone());
                shared.refresh.store(true, SeqCst);
            }
        }
        let full = shared.refresh.swap(false, SeqCst);
        if full {
            shared.db.write().degraded |= watcher.is_none();
            rebuild(&shared, &source, &disks);
            dirty = true;
        }
        if shared.stopped() {
            break;
        }
        let mut batch = HashMap::new();
        for (p, recurse) in changes.try_iter().take(10_000) {
            if allowed(&p, &disks, &source.cache) {
                *batch.entry(p).or_insert(false) |= recurse;
            }
        }
        if !batch.is_empty() {
            let mut paths: Vec<_> = batch.into_iter().collect();
            paths.sort_by_cached_key(|(p, _)| shared.db.read().priorities.rank(&key(p)));
            let mut dirs = Pending::new();
            for (p, recurse) in paths {
                if shared.stopped() {
                    return;
                }
                let meta = fs::symlink_metadata(&p)
                    .ok()
                    .filter(|m| regular(m) && safe_chain(&p));
                if recurse && meta.as_ref().is_some_and(fs::Metadata::is_dir) {
                    dirs.push(Reverse((
                        shared.db.read().priorities.rank(&key(&p)),
                        p.clone(),
                    )));
                }
                update(&mut shared.db.write(), &p, meta.as_ref());
            }
            walk(&shared, &source, dirs, false);
            dirty = true;
        }
        if dirty
            && (full || saved.elapsed() >= Duration::from_secs(60))
            && !shared.refresh.load(SeqCst)
        {
            let result = shared.db.read().save(&source.cache, || shared.stopped());
            if result.is_err() {
                shared.db.write().degraded = true;
                shared.changed()
            }
            dirty = false;
            saved = Instant::now();
        }
        if !shared.refresh.load(SeqCst) && !shared.stopped() {
            let _ = rx.recv_timeout(Duration::from_secs(30).saturating_sub(check.elapsed()));
            if !changes.is_empty() {
                thread::sleep(Duration::from_millis(60))
            }
        }
    }
}
