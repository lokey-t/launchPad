use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use lp_core::config::{LauncherConfig, SaveQueue, SaveSnapshot};

const DEBOUNCE_WINDOW: Duration = Duration::from_millis(250);

enum SaverMsg {
    Snapshot(SaveSnapshot),
    Shutdown,
}

/// Coalesces UI-thread config snapshots over 250ms and writes atomically on a background thread.
pub struct ConfigSaver {
    path: PathBuf,
    queue: Arc<SaveQueue>,
    tx: Sender<SaverMsg>,
    thread: Option<JoinHandle<()>>,
}

impl ConfigSaver {
    pub fn new(path: PathBuf, save_blocked: bool) -> Self {
        let queue = Arc::new(SaveQueue::new(save_blocked));
        let (tx, rx) = unbounded::<SaverMsg>();
        let path_bg = path.clone();
        let queue_bg = Arc::clone(&queue);

        let thread = std::thread::Builder::new()
            .name("lp-config-saver".to_string())
            .spawn(move || run_saver_loop(&path_bg, &queue_bg, rx))
            .ok();

        Self {
            path,
            queue,
            tx,
            thread,
        }
    }

    pub fn queue_save(&self, config: &LauncherConfig) {
        if let Some(snapshot) = self.queue.snapshot(config) {
            let _ = self.tx.send(SaverMsg::Snapshot(snapshot));
        }
    }

    pub fn save_now_sync(&self, config: &LauncherConfig) {
        let _ = self.queue.save_now(&self.path, config);
    }

    pub fn version(&self) -> u64 {
        self.queue.current_version()
    }

    pub fn save_now_checked(&self, config: &LauncherConfig) -> Result<(), String> {
        self.queue
            .save_now(&self.path, config)
            .map_err(|e| format!("{e}"))
            .and_then(|status| match status {
                lp_core::config::SaveWriteOutcome::Written => Ok(()),
                _ => Err("配置当前无法写入".to_string()),
            })
    }
}

impl Drop for ConfigSaver {
    fn drop(&mut self) {
        let _ = self.tx.send(SaverMsg::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run_saver_loop(path: &Path, queue: &SaveQueue, rx: Receiver<SaverMsg>) {
    while let Ok(first) = rx.recv() {
        let mut latest = match first {
            SaverMsg::Snapshot(snap) => snap,
            SaverMsg::Shutdown => break,
        };

        let mut shutdown = false;
        loop {
            match rx.recv_timeout(DEBOUNCE_WINDOW) {
                Ok(SaverMsg::Snapshot(snap)) => {
                    latest = snap;
                }
                Ok(SaverMsg::Shutdown) => {
                    shutdown = true;
                    break;
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    shutdown = true;
                    break;
                }
            }
        }

        let _ = queue.commit_snapshot(path, &latest);
        if shutdown {
            break;
        }
    }
}
