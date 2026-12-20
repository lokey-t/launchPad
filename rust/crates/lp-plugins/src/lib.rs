//! Plugin v2 host: package inspection/installation, state, and worker process protocol.

mod package;
pub mod pages;
mod process;
mod wire;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub use lp_core::plugin_manifest::{LegacyV1Info, ManifestKind, PluginManifest};
use lp_core::plugin_manifest::{inspect_manifest_text, parse_version};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};

pub use package::InspectedPackage;
pub use process::CancelToken;
pub use wire::{PluginRequest, PluginResponse, PluginResultItem};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginErrorKind {
    Failed,
    Timeout,
    Cancelled,
    Shutdown,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct PluginError {
    pub message: String,
    pub kind: PluginErrorKind,
}

impl PluginError {
    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: PluginErrorKind::Failed,
        }
    }

    pub fn timeout() -> Self {
        Self {
            message: "Plugin timed out".to_string(),
            kind: PluginErrorKind::Timeout,
        }
    }

    pub fn cancelled() -> Self {
        Self {
            message: "Plugin operation cancelled".to_string(),
            kind: PluginErrorKind::Cancelled,
        }
    }

    pub fn shutdown() -> Self {
        Self {
            message: "Plugin host is shutting down".to_string(),
            kind: PluginErrorKind::Shutdown,
        }
    }

    pub fn disabled() -> Self {
        Self {
            message: "Plugin disabled".to_string(),
            kind: PluginErrorKind::Disabled,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginState {
    pub hotkey_modifiers: i32,
    pub hotkey_key: i32,
    pub enabled: bool,
    pub failures: i32,
    pub last_error: Option<String>,
    pub errors: Vec<String>,
    pub settings: BTreeMap<String, String>,
    pub extra: Map<String, Value>,
}

impl Default for PluginState {
    fn default() -> Self {
        Self {
            hotkey_modifiers: 0,
            hotkey_key: 0,
            enabled: false,
            failures: 0,
            last_error: None,
            errors: Vec::new(),
            settings: BTreeMap::new(),
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct InstalledPlugin {
    pub manifest: ManifestKind,
    pub state: PluginState,
}

impl InstalledPlugin {
    pub fn id(&self) -> &str {
        match &self.manifest {
            ManifestKind::V2(m) => &m.id,
            ManifestKind::LegacyV1(l) => &l.id,
        }
    }

    pub fn name(&self) -> &str {
        match &self.manifest {
            ManifestKind::V2(m) => &m.name,
            ManifestKind::LegacyV1(l) => &l.name,
        }
    }

    pub fn version(&self) -> &str {
        match &self.manifest {
            ManifestKind::V2(m) => &m.version,
            ManifestKind::LegacyV1(l) => &l.version,
        }
    }

    pub fn is_legacy(&self) -> bool {
        matches!(self.manifest, ManifestKind::LegacyV1(_))
    }

    pub fn legacy_info(&self) -> Option<&LegacyV1Info> {
        match &self.manifest {
            ManifestKind::LegacyV1(l) => Some(l),
            ManifestKind::V2(_) => None,
        }
    }

    pub fn v2(&self) -> Option<&PluginManifest> {
        match &self.manifest {
            ManifestKind::V2(m) => Some(m.as_ref()),
            ManifestKind::LegacyV1(_) => None,
        }
    }
}

pub(crate) struct HostInner {
    pub(crate) list_cache: Option<(Instant, Vec<InstalledPlugin>)>,
    pub(crate) changing: HashSet<String>,
    // Dropping a plugin's lease revokes every page, including suspended ones.
    page_leases: HashMap<String, Arc<()>>,
}

pub(crate) struct CallProc {
    pub(crate) cancelled: AtomicBool,
    pub(crate) proc: process::ChildSlot,
}

impl std::fmt::Debug for PluginHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginHost")
            .field("root", &self.root)
            .field("running", &self.running_count())
            .finish()
    }
}

pub struct PluginHost {
    pub(crate) root: PathBuf,
    pub(crate) inner: Mutex<HostInner>,
    pub(crate) workers: Mutex<HashMap<String, Arc<process::SessionWorker>>>,
    pub(crate) call_procs: Mutex<HashMap<String, Vec<Arc<CallProc>>>>,
    pub(crate) gate: Arc<process::ProcessGate>,
    pub(crate) running: AtomicUsize,
    generation: AtomicU64,
    pub(crate) shutdown: AtomicBool,
    pub(crate) plugin_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    pub(crate) call_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl PluginHost {
    /// Creates a host rooted at `<data_dir>/Plugins`.
    pub fn new(data_dir: &Path) -> Arc<Self> {
        Arc::new(Self {
            root: data_dir.join("Plugins"),
            inner: Mutex::new(HostInner {
                list_cache: None,
                changing: HashSet::new(),
                page_leases: HashMap::new(),
            }),
            workers: Mutex::new(HashMap::new()),
            call_procs: Mutex::new(HashMap::new()),
            gate: Arc::new(process::ProcessGate::new(4)),
            running: AtomicUsize::new(0),
            generation: AtomicU64::new(1),
            shutdown: AtomicBool::new(false),
            plugin_locks: Mutex::new(HashMap::new()),
            call_locks: Mutex::new(HashMap::new()),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn bump_generation(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.inner.lock().list_cache = None;
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn invalidate_cache(&self) {
        let mut inner = self.inner.lock();
        inner.page_leases.clear();
        inner.list_cache = None;
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    pub fn running_count(&self) -> usize {
        self.running.load(Ordering::Acquire)
    }

    pub fn resume_after_restore(&self) {
        self.invalidate_cache();
        self.shutdown.store(false, Ordering::Release);
    }

    pub fn stop(&self) {
        self.shutdown.store(true, Ordering::Release);
        self.stop_plugin_processes(None, Duration::from_secs(2));
    }

    pub(crate) fn acquiring_changing(&self, id: &str) -> Result<(), PluginError> {
        let mut inner = self.inner.lock();
        inner.list_cache = None;
        if !inner.changing.insert(id.to_string()) {
            return Err(PluginError::failed("插件正在更新，请稍后重试。"));
        }
        inner.page_leases.remove(id);
        Ok(())
    }

    pub(crate) fn release_changing(&self, id: &str) {
        let mut inner = self.inner.lock();
        inner.changing.remove(id);
        inner.list_cache = None;
        drop(inner);
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    pub(crate) fn plugins_dir(&self) -> PathBuf {
        self.root.join("Packages")
    }

    pub(crate) fn data_dir_plugins(&self) -> PathBuf {
        self.root.join("Data")
    }

    pub(crate) fn package_dir(&self, id: &str) -> PathBuf {
        self.plugins_dir().join(id)
    }

    pub(crate) fn state_path(&self, id: &str) -> PathBuf {
        self.data_dir_plugins().join(id).join("state.json")
    }

    pub(crate) fn read_manifest_from_disk(&self, id: &str) -> Result<ManifestKind, PluginError> {
        if !lp_core::plugin_manifest::is_valid_plugin_id(id) {
            return Err(PluginError::failed("Invalid plugin ID"));
        }
        let path = self.package_dir(id).join("plugin.json");
        let text =
            std::fs::read_to_string(&path).map_err(|_| PluginError::failed("Missing manifest"))?;
        match inspect_manifest_text(&text) {
            Ok(kind) => {
                let manifest_id = match &kind {
                    ManifestKind::V2(m) => m.id.as_str(),
                    ManifestKind::LegacyV1(l) => l.id.as_str(),
                };
                if manifest_id != id {
                    return Err(PluginError::failed("Plugin manifest ID mismatch"));
                }
                Ok(kind)
            }
            Err(e) => Err(PluginError::failed(e.to_string())),
        }
    }

    pub(crate) fn load_state(&self, id: &str) -> Result<PluginState, PluginError> {
        let path = self.state_path(id);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(PluginState::default()),
            Err(e) => {
                return Err(PluginError::failed(format!(
                    "Unable to read plugin state: {e}"
                )));
            }
        };
        let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| PluginError::failed(format!("Invalid plugin state: {e}")))?;
        let Some(map) = value.as_object() else {
            return Err(PluginError::failed("Invalid plugin state"));
        };
        let mut state = PluginState::default();
        for (key, val) in map {
            match key.to_ascii_lowercase().as_str() {
                "hotkeymodifiers" => {
                    state.hotkey_modifiers = val.as_i64().unwrap_or(0) as i32;
                }
                "hotkeykey" => {
                    state.hotkey_key = val.as_i64().unwrap_or(0) as i32;
                }
                "enabled" => state.enabled = val.as_bool().unwrap_or(false),
                "failures" => state.failures = val.as_i64().unwrap_or(0) as i32,
                "lasterror" => {
                    state.last_error = val.as_str().map(str::to_string);
                }
                "errors" => {
                    state.errors = val
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                }
                "settings" => {
                    if let Some(obj) = val.as_object() {
                        for (k, v) in obj {
                            if let Some(s) = v.as_str() {
                                state.settings.insert(k.clone(), s.to_string());
                            }
                        }
                    }
                }
                _ => {
                    state.extra.insert(key.clone(), val.clone());
                }
            }
        }
        Ok(state)
    }

    pub(crate) fn save_state(&self, id: &str, state: &PluginState) -> Result<(), PluginError> {
        self.inner.lock().list_cache = None;
        let path = self.state_path(id);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                PluginError::failed(format!("Unable to create plugin data directory: {e}"))
            })?;
        }
        let mut map = Map::new();
        for (k, v) in &state.extra {
            let lower = k.to_ascii_lowercase();
            if !matches!(
                lower.as_str(),
                "hotkeymodifiers"
                    | "hotkeykey"
                    | "enabled"
                    | "failures"
                    | "lasterror"
                    | "errors"
                    | "settings"
            ) {
                map.insert(k.clone(), v.clone());
            }
        }
        map.insert("HotkeyModifiers".to_string(), json!(state.hotkey_modifiers));
        map.insert("HotkeyKey".to_string(), json!(state.hotkey_key));
        map.insert("Enabled".to_string(), json!(state.enabled));
        map.insert("Failures".to_string(), json!(state.failures));
        match &state.last_error {
            Some(err) => {
                map.insert("LastError".to_string(), json!(err));
            }
            None => {
                map.insert("LastError".to_string(), Value::Null);
            }
        }
        map.insert(
            "Errors".to_string(),
            Value::Array(state.errors.iter().cloned().map(Value::String).collect()),
        );
        let settings: Map<String, Value> = state
            .settings
            .iter()
            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
            .collect();
        map.insert("Settings".to_string(), Value::Object(settings));
        let text = serde_json::to_string(&Value::Object(map))
            .map_err(|e| PluginError::failed(format!("Unable to serialize plugin state: {e}")))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text.as_bytes())
            .map_err(|e| PluginError::failed(format!("Unable to write plugin state: {e}")))?;
        std::fs::rename(&tmp, &path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            PluginError::failed(format!("Unable to save plugin state: {e}"))
        })?;
        self.generation.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }

    /// Lists installed plugin packages (both v2 and inert legacy v1), cached for 2 seconds.
    pub fn list(&self) -> Vec<InstalledPlugin> {
        let mut inner = self.inner.lock();
        if let Some((expires, cached)) = &inner.list_cache
            && Instant::now() < *expires
        {
            return cached.clone();
        }
        let mut list = Vec::new();
        if let Ok(entries) = std::fs::read_dir(self.plugins_dir()) {
            for entry in entries.flatten() {
                let dir = entry.path();
                if !dir.is_dir() {
                    continue;
                }
                let Some(id) = dir.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
                    continue;
                };
                if !lp_core::plugin_manifest::is_valid_plugin_id(&id) {
                    continue;
                }
                let Ok(manifest) = self.read_manifest_from_disk(&id) else {
                    continue;
                };
                let Ok(state) = self.load_state(&id) else {
                    continue;
                };
                list.push(InstalledPlugin { manifest, state });
            }
        }
        list.sort_by(|a, b| {
            a.name()
                .to_lowercase()
                .cmp(&b.name().to_lowercase())
                .then_with(|| a.id().cmp(b.id()))
        });
        let expires = Instant::now() + Duration::from_secs(2);
        inner.list_cache = Some((expires, list.clone()));
        list
    }

    pub fn find(&self, id: &str) -> Option<InstalledPlugin> {
        self.list().into_iter().find(|p| p.id() == id)
    }

    /// Enables or disables a v2 plugin. Legacy v1 packages cannot be enabled.
    pub fn set_enabled(self: &Arc<Self>, id: &str, enabled: bool) -> Result<(), PluginError> {
        let manifest = self.read_manifest_from_disk(id)?;
        if matches!(manifest, ManifestKind::LegacyV1(_)) {
            return Err(PluginError::failed(
                "此插件基于 API v1，需要迁移后才能启用。",
            ));
        }
        let mut state = self.load_state(id)?;
        state.enabled = enabled;
        state.failures = 0;
        state.last_error = None;
        self.save_state(id, &state)?;
        if !enabled {
            {
                let mut inner = self.inner.lock();
                inner.page_leases.remove(id);
                inner.list_cache = None;
            }
            self.cancel_plugin_requests(id, "Plugin disabled");
            self.stop_worker(id, Duration::from_secs(2));
        }
        self.bump_generation();
        Ok(())
    }

    pub fn set_setting(&self, id: &str, key: &str, value: &str) -> Result<(), PluginError> {
        let manifest = match self.read_manifest_from_disk(id)? {
            ManifestKind::V2(m) => m,
            ManifestKind::LegacyV1(_) => {
                return Err(PluginError::failed("Plugin requires migration"));
            }
        };
        if !manifest.settings.iter().any(|s| s.key == key) || value.chars().count() > 4096 {
            return Err(PluginError::failed("Invalid setting"));
        }
        let mut state = self.load_state(id)?;
        state.settings.insert(key.to_string(), value.to_string());
        self.save_state(id, &state)?;
        self.bump_generation();
        Ok(())
    }

    pub fn set_hotkey(&self, id: &str, modifiers: i32, key: i32) -> Result<(), PluginError> {
        if ((modifiers == 0) != (key == 0))
            || !(0..=15).contains(&modifiers)
            || !(0..=254).contains(&key)
        {
            return Err(PluginError::failed("Invalid plugin hotkey"));
        }
        let manifest = match self.read_manifest_from_disk(id)? {
            ManifestKind::V2(m) => m,
            ManifestKind::LegacyV1(_) => {
                return Err(PluginError::failed("Plugin requires migration"));
            }
        };
        if !manifest.supports_hotkey {
            return Err(PluginError::failed("Plugin does not support hotkeys"));
        }
        let mut state = self.load_state(id)?;
        state.hotkey_modifiers = modifiers;
        state.hotkey_key = key;
        self.save_state(id, &state)?;
        self.bump_generation();
        Ok(())
    }

    pub fn inspect_package(&self, package: &Path) -> Result<InspectedPackage, PluginError> {
        package::inspect_package(package)
    }

    /// Installs or upgrades a `.qdtplugin` package.
    pub fn install(self: &Arc<Self>, package: &Path) -> Result<InspectedPackage, PluginError> {
        package::install_package(self, package)
    }

    pub fn uninstall(self: &Arc<Self>, id: &str) -> Result<(), PluginError> {
        if !lp_core::plugin_manifest::is_valid_plugin_id(id) {
            return Err(PluginError::failed("Invalid plugin ID"));
        }
        let lock = self.plugin_lock(id);
        let _guard = lock.lock();
        let _ = self.read_manifest_from_disk(id)?;
        self.acquiring_changing(id)?;
        let result = (|| -> Result<(), PluginError> {
            self.cancel_plugin_requests(id, "Plugin removed");
            self.stop_worker(id, Duration::from_secs(2));
            if !self.wait_plugin_processes_stopped(id, Duration::from_secs(12)) {
                return Err(PluginError::failed("插件尚未停止，请关闭插件窗口后重试。"));
            }
            package::check_tree_no_reparse(&self.package_dir(id))?;
            let mut state = self.load_state(id)?;
            state.enabled = false;
            self.save_state(id, &state)?;
            let path = self.package_dir(id);
            let retired = self
                .root
                .join(format!("removed-{}", uuid::Uuid::new_v4().simple()));
            if path.exists() {
                std::fs::rename(&path, &retired)
                    .map_err(|e| PluginError::failed(format!("Unable to remove plugin: {e}")))?;
                package::cleanup_dir(&retired);
            }
            Ok(())
        })();
        self.release_changing(id);
        result
    }

    pub(crate) fn plugin_lock(&self, id: &str) -> Arc<Mutex<()>> {
        let mut map = self.plugin_locks.lock();
        map.entry(id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    pub(crate) fn call_lock(&self, id: &str) -> Arc<Mutex<()>> {
        let mut map = self.call_locks.lock();
        map.entry(id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    pub fn invoke(
        self: &Arc<Self>,
        id: &str,
        request: PluginRequest,
        cancel: Option<&CancelToken>,
    ) -> Result<PluginResponse, PluginError> {
        process::invoke(self, id, request, cancel)
    }

    pub(crate) fn record_failure(self: &Arc<Self>, id: &str, message: &str) {
        if self.shutdown.load(Ordering::Acquire) {
            return;
        }
        {
            let inner = self.inner.lock();
            if inner.changing.contains(id) {
                return;
            }
        }
        let Ok(mut state) = self.load_state(id) else {
            return;
        };
        if !state.enabled {
            return;
        }
        state.failures += 1;
        state.last_error = Some(message.to_string());
        let now = time::OffsetDateTime::now_utc();
        let stamp = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}Z",
            now.year(),
            u8::from(now.month()),
            now.day(),
            now.hour(),
            now.minute(),
            now.second()
        );
        state.errors.push(format!("{stamp} {message}"));
        if state.errors.len() > 20 {
            let excess = state.errors.len() - 20;
            state.errors.drain(0..excess);
        }
        let disable = state.failures >= 3;
        if disable {
            state.enabled = false;
        }
        let _ = self.save_state(id, &state);
        self.bump_generation();
        if disable {
            self.cancel_plugin_requests(id, "Plugin disabled after repeated failures");
            self.stop_worker(id, Duration::from_secs(2));
        }
    }

    pub(crate) fn record_success(&self, id: &str) {
        let Ok(mut state) = self.load_state(id) else {
            return;
        };
        if state.failures != 0 || state.last_error.is_some() {
            if self.inner.lock().changing.contains(id) || !state.enabled {
                return;
            }
            state.failures = 0;
            state.last_error = None;
            let _ = self.save_state(id, &state);
        }
    }

    pub(crate) fn cancel_plugin_requests(&self, id: &str, _reason: &str) {
        if let Some(worker) = self.workers.lock().get(id).cloned() {
            worker.cancel_all_pending();
        }
        let procs: Vec<Arc<CallProc>> = self.call_procs.lock().get(id).cloned().unwrap_or_default();
        for proc in procs {
            proc.cancelled.store(true, Ordering::Release);
            proc.proc.kill();
        }
    }

    pub(crate) fn wait_plugin_processes_stopped(&self, id: &str, timeout: Duration) -> bool {
        let start = Instant::now();
        loop {
            let has_worker = self.workers.lock().contains_key(id);
            let has_calls = self
                .call_procs
                .lock()
                .get(id)
                .is_some_and(|v| !v.is_empty());
            if !has_worker && !has_calls {
                return true;
            }
            if start.elapsed() >= timeout {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub(crate) fn stop_worker(&self, id: &str, grace: Duration) {
        let worker = self.workers.lock().get(id).cloned();
        if let Some(worker) = worker {
            worker.stop(grace);
        }
    }

    pub(crate) fn stop_plugin_processes(&self, only: Option<&str>, grace: Duration) {
        let to_stop: Vec<String> = match only {
            Some(id) => vec![id.to_string()],
            None => {
                let mut ids: HashSet<String> = self.workers.lock().keys().cloned().collect();
                ids.extend(self.call_procs.lock().keys().cloned());
                ids.into_iter().collect()
            }
        };
        for id in &to_stop {
            self.cancel_plugin_requests(id, "Plugin stopping");
        }
        for id in &to_stop {
            self.stop_worker(id, grace);
        }
        if only.is_none() {
            let start = Instant::now();
            while start.elapsed() < grace + Duration::from_millis(500) {
                let workers = !self.workers.lock().is_empty();
                let calls = self.call_procs.lock().values().any(|v| !v.is_empty());
                if !workers && !calls {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    pub(crate) fn compare_versions(
        new_version: &str,
        existing_version: &str,
    ) -> std::cmp::Ordering {
        match (parse_version(new_version), parse_version(existing_version)) {
            (Some(a), Some(b)) => a.cmp(&b),
            _ => std::cmp::Ordering::Equal,
        }
    }
}
