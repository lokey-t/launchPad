//! Lazy local search. Only the scanner accesses disk, queries read a versioned catalog.
mod catalog;
mod scan;

use catalog::{Catalog, Query, key};
pub use catalog::{File, Results};
use crossbeam_channel::{Receiver, Sender, bounded};
use parking_lot::{Mutex, RwLock};
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct Source {
    pub cache: PathBuf,
    /// None enumerates local drives. Tests always provide explicit roots.
    pub roots: Option<Vec<PathBuf>>,
}

struct Shared {
    db: RwLock<Catalog>,
    stop: AtomicBool,
    active: AtomicBool,
    generation: AtomicU64,
    query: Mutex<(String, Vec<PathBuf>, Instant)>,
    refresh: AtomicBool,
    update: Sender<()>,
    scan: Sender<()>,
}
impl Shared {
    fn changed(&self) {
        if self.active.load(SeqCst) {
            let _ = self.update.try_send(());
        }
    }
    fn stopped(&self) -> bool {
        self.stop.load(SeqCst)
    }
}

pub struct Search {
    shared: Arc<Shared>,
    replies: Receiver<(u64, Results)>,
    workers: Vec<thread::JoinHandle<()>>,
}
impl Search {
    pub fn start(source: Source, wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        let (update, rx) = bounded(1);
        let (scan, wake_scan) = bounded(1);
        let (tx, replies) = crossbeam_channel::unbounded();
        let shared = Arc::new(Shared {
            db: RwLock::new(Catalog {
                indexing: true,
                ..Default::default()
            }),
            stop: false.into(),
            active: false.into(),
            generation: 0.into(),
            query: Mutex::new((String::new(), vec![], Instant::now())),
            refresh: false.into(),
            update,
            scan,
        });
        let mut service = Self {
            shared: shared.clone(),
            replies,
            workers: vec![],
        };
        let worker = shared.clone();
        service.workers.push(
            thread::Builder::new()
                .name("lp-search-query".into())
                .spawn(move || {
                    let mut query = Query::default();
                    while rx.recv().is_ok() && !worker.stopped() {
                        loop {
                            let request_id = worker.generation.load(SeqCst);
                            let (text, paths, when) = worker.query.lock().clone();
                            if worker.stopped() || text.is_empty() {
                                break;
                            }
                            if rx.recv_deadline(when).is_ok() {
                                continue;
                            }
                            let cancelled =
                                || worker.stopped() || request_id != worker.generation.load(SeqCst);
                            let pref = paths
                                .iter()
                                .filter(|p| p.is_absolute() && p.parent().is_some())
                                .map(|p| key(p))
                                .collect();
                            if worker.db.read().priorities.preferred != pref {
                                let mut db = worker.db.write();
                                db.priorities.preferred = pref;
                                db.version += 1;
                            }
                            let result = query.run(&worker.db.read(), &text, 100, cancelled);
                            if let Some(result) = result
                                && !cancelled()
                                && tx.send((request_id, result)).is_ok()
                            {
                                wake()
                            }
                            break;
                        }
                    }
                })?,
        );
        service.workers.push(
            thread::Builder::new()
                .name("lp-search-index".into())
                .spawn(move || scan::run(shared, source, wake_scan))?,
        );
        Ok(service)
    }
    pub fn set_query(&self, text: &str, preferred: Vec<PathBuf>) {
        let text = text.trim();
        let mut pending = self.shared.query.lock();
        self.shared.generation.fetch_add(1, SeqCst);
        self.shared.active.store(!text.is_empty(), SeqCst);
        *pending = (
            text.to_owned(),
            preferred,
            Instant::now() + Duration::from_millis(180),
        );
        drop(pending);
        let _ = self.shared.update.try_send(());
        let _ = self.shared.scan.try_send(());
    }
    pub fn refresh(&self) {
        self.shared.refresh.store(true, SeqCst);
        let _ = self.shared.scan.try_send(());
    }
    pub fn poll(&self) -> Option<Results> {
        let latest = self.shared.generation.load(SeqCst);
        self.replies
            .try_iter()
            .filter(|r| r.0 == latest)
            .map(|r| r.1)
            .last()
    }
}
impl Drop for Search {
    fn drop(&mut self) {
        self.shared.stop.store(true, SeqCst);
        let _ = self.shared.update.try_send(());
        let _ = self.shared.scan.try_send(());
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests;
