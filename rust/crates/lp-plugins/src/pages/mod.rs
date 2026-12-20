//! UI-thread side of one category document. Only owned, bounded snapshots go to
//! disk workers. The current configuration is borrowed again at delivery time.
pub mod browser;
mod files;
mod resource;

use std::path::PathBuf;
use std::sync::{Arc, Weak, atomic::Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded};
use lp_core::{
    config::{AppCategory, LauncherConfig},
    motion, theme,
};
use serde_json::{Value, json};

use crate::{CancelToken, PluginHost};
pub use resource::{POLICY, Resource, origin};

const MAX_PAGE_BYTES: usize = 64 * 1024 * 1024;
const MAX_FILES: usize = 4;
const MAX_RESOURCES: usize = 8;

#[derive(Debug, PartialEq, Eq)]
pub enum ResourceError {
    Blocked,
    Limit,
}

#[derive(Debug)]
pub enum Event {
    /// The document requested a fresh context. Resolve it using the current viewport.
    Ready,
    Message(Value),
    /// The UI owns the WebView2 deferral, indexed by this opaque request number.
    Resource(u64, Result<Resource, ResourceError>),
}

enum Work {
    Resource(u64, PathBuf, &'static str),
    Files(String, files::Request),
}

enum Output {
    Resource(u64, Option<Resource>),
    Files(String, Result<files::Completed, &'static str>),
}

struct Pending<T> {
    cancel: CancelToken,
    payload: T,
}

fn worker(
    rx: Receiver<Pending<Work>>,
    tx: Sender<Pending<Output>>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    while let Ok(Pending { cancel, payload }) = rx.recv() {
        let payload = match payload {
            Work::Resource(id, path, mime) => Output::Resource(
                id,
                if cancel.is_cancelled() {
                    None
                } else {
                    resource::load(&path, mime)
                },
            ),
            Work::Files(id, request) => Output::Files(id, request.execute(&cancel)),
        };
        if tx.send(Pending { cancel, payload }).is_err() {
            break;
        }
        wake();
    }
}

pub struct PageSession {
    host: Arc<PluginHost>,
    lease: Weak<()>,
    category_id: String,
    binding: String,
    plugin_id: String,
    entry: String,
    origin: String,
    can_read: bool,
    last_ready: Option<Instant>,
    activity: CancelToken,
    queue: Sender<Pending<Work>>,
    results: Receiver<Pending<Output>>,
    pending_files: usize,
    pending_resources: usize,
    served: usize,
}

impl PageSession {
    /// Create only for an actual page load. Prewarming does not need a session.
    pub fn open(
        host: Arc<PluginHost>,
        category: &AppCategory,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Option<Self> {
        let binding = category.plugin_page.as_deref()?;
        let (id, page) = binding.strip_prefix("plugin:")?.split_once(':')?;
        let generation = host.generation();
        let plugin = host.find(id)?;
        let manifest = plugin.v2()?;
        if !plugin.state.enabled || manifest.runtime != "webPage" {
            return None;
        }
        let entry = manifest.pages.iter().find(|p| p.id == page)?.entry.clone();
        let can_read = manifest
            .permissions
            .iter()
            .any(|p| p == "category.files.read");
        let lease = {
            let mut inner = host.inner.lock();
            if inner.changing.contains(id)
                || host.generation() != generation
                || host.shutdown.load(Ordering::Acquire)
            {
                return None;
            }
            Arc::downgrade(inner.page_leases.entry(id.to_owned()).or_default())
        };
        let (queue, rx) = bounded(MAX_FILES + MAX_RESOURCES);
        let (tx, results) = bounded(MAX_FILES + MAX_RESOURCES);
        let wake = Arc::new(wake);
        for n in 0..2 {
            let (rx, tx, wake) = (rx.clone(), tx.clone(), wake.clone());
            std::thread::Builder::new()
                .name(format!("page-io-{n}"))
                .spawn(move || worker(rx, tx, wake))
                .ok()?;
        }
        Some(Self {
            host,
            lease,
            category_id: category.id.clone(),
            binding: binding.to_owned(),
            plugin_id: id.to_owned(),
            entry,
            origin: origin(id, &category.id),
            can_read,
            last_ready: None,
            activity: CancelToken::new(),
            queue,
            results,
            pending_files: 0,
            pending_resources: 0,
            served: 0,
        })
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }
    pub fn entry_url(&self) -> String {
        format!("{}/{}", self.origin, self.entry)
    }

    pub fn owns_url(&self, url: &str) -> bool {
        url.strip_prefix(&self.origin)
            .is_some_and(|s| s.starts_with('/'))
    }

    fn category<'a>(&self, config: &'a LauncherConfig) -> Option<&'a AppCategory> {
        if self.lease.strong_count() == 0 || self.host.shutdown.load(Ordering::Acquire) {
            return None;
        }
        config
            .categories
            .iter()
            .find(|c| c.id == self.category_id && c.plugin_page.as_ref() == Some(&self.binding))
    }

    pub fn is_bound(&self, config: &LauncherConfig) -> bool {
        self.category(config).is_some()
    }

    /// Cancel both queued work and completed replies before parking a page.
    pub fn visibility(&mut self, active: bool) -> Value {
        if !active {
            self.activity.cancel();
        } else if self.activity.is_cancelled() {
            self.activity = CancelToken::new();
        }
        json!({"type":"visibility","active":active})
    }

    pub fn context(
        &self,
        config: &LauncherConfig,
        viewport: [f32; 2],
        system_dark: bool,
        system_animations: bool,
    ) -> Option<Value> {
        if self.activity.is_cancelled() {
            return None;
        }
        let category = self.category(config)?;
        let theme = theme::resolve(config, Some(category), system_dark);
        Some(json!({
            "type":"context","apiVersion":2,"category":{"id":category.id,"name":category.name},
            "language":config.language,"theme":{"surface":theme.surface,"text":theme.text,"accent":theme.accent,"mode":theme.base_theme},
            "motion":motion::duration_ms(&config.animation_mode,system_animations,1.0)>0.0,
            "viewport":{"width":viewport[0],"height":viewport[1]},"active":true,
            "capabilities":{"categoryFilesRead":self.can_read}
        }))
    }

    fn submit(&self, work: Work) -> bool {
        self.queue
            .try_send(Pending {
                cancel: self.activity.clone(),
                payload: work,
            })
            .is_ok()
    }

    pub fn request_resource(
        &mut self,
        config: &LauncherConfig,
        id: u64,
        method: &str,
        url: &str,
    ) -> Result<(), ResourceError> {
        if method != "GET" || self.activity.is_cancelled() || !self.is_bound(config) {
            return Err(ResourceError::Blocked);
        }
        let (relative, mime) =
            resource::relative(&self.origin, url).ok_or(ResourceError::Blocked)?;
        if self.pending_resources >= MAX_RESOURCES || self.served >= MAX_PAGE_BYTES {
            return Err(ResourceError::Limit);
        }
        let path = self.host.package_dir(&self.plugin_id).join(relative);
        if !self.submit(Work::Resource(id, path, mime)) {
            return Err(ResourceError::Limit);
        }
        self.pending_resources += 1;
        Ok(())
    }

    /// Returns an immediate reply or queues the request. Drain poll() on wakeup.
    pub fn message(
        &mut self,
        config: &LauncherConfig,
        source: &str,
        body: &str,
        now: Instant,
    ) -> Option<Event> {
        if self.activity.is_cancelled()
            || !self.owns_url(source)
            || body.encode_utf16().take(2049).count() > 2048
        {
            return None;
        }
        let message: Value = serde_json::from_str(body).ok()?;
        match message["type"].as_str()? {
            "ready" => {
                if !self.is_bound(config)
                    || self.last_ready.is_some_and(|last| {
                        now.saturating_duration_since(last) < Duration::from_millis(200)
                    })
                {
                    return None;
                }
                self.last_ready = Some(now);
                return Some(Event::Ready);
            }
            "files.list" | "files.read" => {}
            _ => return None,
        }
        let id = message["requestId"]
            .as_str()
            .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 80)?;
        let error = |code| Some(Event::Message(files::reply(id, Err(code))));
        let Some(category) = self.category(config).filter(|_| self.can_read) else {
            return error(files::DENIED);
        };
        if self.pending_files >= MAX_FILES {
            return error("busy");
        }
        match files::Request::parse(category, &message) {
            Err(code) => error(code),
            Ok(request) => {
                if !self.submit(Work::Files(id.to_owned(), request)) {
                    return error("busy");
                }
                self.pending_files += 1;
                None
            }
        }
    }

    pub fn poll(&mut self, config: &LauncherConfig) -> Option<Event> {
        while let Ok(Pending { cancel, payload }) = self.results.try_recv() {
            match payload {
                Output::Resource(id, result) => {
                    self.pending_resources -= 1;
                    // Always resolve deferrals, even after cancellation. Never fall through to the network.
                    let result = match result {
                        Some(r) if !cancel.is_cancelled() && self.is_bound(config) => {
                            if r.bytes.len() > MAX_PAGE_BYTES - self.served {
                                Err(ResourceError::Limit)
                            } else {
                                self.served += r.bytes.len();
                                Ok(r)
                            }
                        }
                        _ => Err(ResourceError::Blocked),
                    };
                    return Some(Event::Resource(id, result));
                }
                Output::Files(id, result) => {
                    self.pending_files -= 1;
                    if cancel.is_cancelled() {
                        continue;
                    }
                    let reply = self
                        .category(config)
                        .filter(|_| self.can_read)
                        .ok_or(files::DENIED)
                        .and_then(|category| result?.deliver(category));
                    return Some(Event::Message(files::reply(&id, reply)));
                }
            }
        }
        None
    }
}

impl Drop for PageSession {
    fn drop(&mut self) {
        self.activity.cancel();
    }
}
