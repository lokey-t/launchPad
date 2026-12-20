use super::*;
use catalog::{Entry, Priorities};
use std::{fs, path::Path};
use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};

fn until(mut test: impl FnMut() -> bool) {
    let now = Instant::now();
    while !test() {
        assert!(now.elapsed() < Duration::from_secs(12), "search timed out");
        thread::sleep(Duration::from_millis(25))
    }
}
fn temp() -> PathBuf {
    std::env::temp_dir().join(format!("lp-search-{}", uuid::Uuid::new_v4()))
}

#[test]
fn disk_cache_changes_and_restart() {
    let root = temp();
    let disk = root.join("disk");
    let cache = root.join("cache");
    fs::create_dir_all(disk.join("nested")).unwrap();
    for name in [
        "报告.txt",
        "report.txt",
        "prefix-report.txt",
        "nested/notes.md",
    ] {
        fs::write(disk.join(name), b"abc").unwrap();
    }
    let source = Source {
        roots: Some(vec![disk.clone()]),
        cache: cache.clone(),
    };
    let service = Search::start(source.clone(), || {}).unwrap();
    service.set_query("report.txt", vec![]);
    let bin = cache.join("files.bin");
    until(|| bin.exists() && !service.shared.db.read().indexing);
    let search = |q: &str| {
        Query::default()
            .run(&service.shared.db.read(), q, 1, || false)
            .unwrap()
    };
    let result = search("REPORT.txt");
    assert_eq!(result.total, 2);
    assert_eq!(result.files.len(), 1);
    assert!(result.files[0].path.ends_with("report.txt"));
    service.set_query("report.txt", vec![disk.join("prefix-report.txt")]);
    until(|| {
        service
            .poll()
            .is_some_and(|r| r.files[0].path.ends_with("prefix-report.txt"))
    });
    service.set_query("nested notes", vec![]);
    assert!(search("nested notes").files[0].path.ends_with("notes.md"));
    assert_eq!(search("报告").files[0].size, Some(3));
    assert!(
        Query::default()
            .run(&service.shared.db.read(), "report", 1, || true)
            .is_none()
    );
    let new = disk.join("new.txt");
    fs::write(&new, "new").unwrap();
    until(|| search("new.txt").total == 1);
    fs::rename(disk.join("nested"), disk.join("renamed")).unwrap();
    until(|| search("renamed notes").total == 1 && search("nested notes").total == 0);
    fs::remove_file(new).unwrap();
    until(|| search("new.txt").total == 0);
    let saved = bin.metadata().unwrap().modified().unwrap();
    service.refresh();
    until(|| bin.metadata().unwrap().modified().unwrap() > saved);
    let stop = Instant::now();
    drop(service);
    assert!(stop.elapsed() < Duration::from_secs(5));
    let restored = Search::start(source, || {}).unwrap();
    restored.set_query("report", vec![]);
    restored.set_query("报告", vec![]);
    until(|| {
        restored
            .poll()
            .is_some_and(|r| r.total == 1 && r.files[0].path.ends_with("报告.txt"))
    });
    restored.set_query("report.txt", vec![]);
    until(|| restored.poll().is_some_and(|r| r.total == 2));
    drop(restored);
    fs::write(bin, b"LPSIDX02\x01").unwrap();
    assert!(Catalog::load(&cache, &[disk], || false).is_err());
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn ranking_and_apps() {
    let p = Priorities::default();
    let os = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("System32/test.dll");
    assert!(p.rank(&key(&os)) > p.rank(r"d:\userprojects\test.txt"));
    for (name, query, ok) in [
        ("Visual Studio Code", "vsc", true),
        ("项目管理工具", "项目工具", true),
        ("Chrome", "Chome", true),
        ("Chrome", "Excel", false),
    ] {
        assert_eq!(lp_core::search::score(name, "", query).is_some(), ok);
    }
}
fn private_bytes() -> usize {
    // SAFETY: PROCESS_MEMORY_COUNTERS_EX extends the requested base structure.
    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&raw mut counters).cast(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
        .unwrap();
        counters.PrivateUsage
    }
}
#[test]
fn cached_100k() {
    let dir = temp();
    let disk = dir.join("disk");
    let cache = dir.join("index");
    let mut db = Catalog::default();
    let rows = (0..100000)
        .map(|i| Entry {
            name: format!("indexed-report-{i:06}.txt").into(),
            modified: 100,
            size: 100,
        })
        .collect();
    db.dirs.insert(Arc::<Path>::from(disk.as_path()), rows);
    db.save(&cache, || false).unwrap();
    drop(db);
    let before = private_bytes();
    let db = Catalog::load(&cache, &[disk], || false).unwrap();
    let mut q = Query::default();
    let start = Instant::now();
    let r = q.run(&db, "indexed-report", 100, || false).unwrap();
    let broad = start.elapsed();
    assert_eq!((r.total, r.files.len()), (100000, 100));
    assert_eq!(
        q.run(&db, "indexed-report-000", 100, || false)
            .unwrap()
            .total,
        1000
    );
    let start = Instant::now();
    let r = q.run(&db, "indexed-report-0000", 100, || false).unwrap();
    let narrow = start.elapsed();
    assert_eq!((r.total, r.visited), (100, 1000));
    let r = q.run(&db, "indexed-report-000", 100, || false).unwrap();
    assert_eq!((r.total, r.visited), (1000, 100000));
    println!(
        "broad={broad:?} refined={narrow:?} private_delta={} private_total={} cache={}",
        private_bytes().saturating_sub(before),
        private_bytes(),
        cache.join("files.bin").metadata().unwrap().len()
    );
    fs::remove_dir_all(dir).unwrap();
}
