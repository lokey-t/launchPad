use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use crossbeam_channel::{Sender, bounded};
use lp_core::plugin_manifest::{ManifestKind, PluginManifest};
use parking_lot::{Condvar, Mutex};

use crate::wire::{cancel_payload, parse_response, request_payload};
use crate::{CallProc, PluginError, PluginErrorKind, PluginHost, PluginRequest, PluginResponse};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const SESSION_IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const SESSION_EXIT_GRACE: Duration = Duration::from_secs(2);
const MAX_RESPONSE_BYTES: usize = 262_144;

/// Cooperative cancellation token shared between UI threads and the host.
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

// ---------- Process gate (global active process budget) ----------

pub(crate) enum GateResult {
    Acquired,
    Timeout,
    Cancelled,
}

pub(crate) struct ProcessGate {
    limit: usize,
    active: Mutex<usize>,
    cv: Condvar,
}

impl ProcessGate {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            limit,
            active: Mutex::new(0),
            cv: Condvar::new(),
        }
    }

    fn acquire(&self, deadline: Option<Instant>, cancel: Option<&CancelToken>) -> GateResult {
        let mut active = self.active.lock();
        loop {
            if *active < self.limit {
                *active += 1;
                return GateResult::Acquired;
            }
            if cancel.is_some_and(CancelToken::is_cancelled) {
                return GateResult::Cancelled;
            }
            match deadline {
                Some(dl) => {
                    let now = Instant::now();
                    if now >= dl {
                        return GateResult::Timeout;
                    }
                    self.cv
                        .wait_until(&mut active, dl.min(now + Duration::from_millis(20)));
                }
                None => {
                    self.cv.wait_for(&mut active, Duration::from_millis(20));
                }
            }
        }
    }

    pub(crate) fn release(&self) {
        let mut active = self.active.lock();
        *active = active.saturating_sub(1);
        self.cv.notify_one();
    }
}

// ---------- Job objects ----------

#[cfg(windows)]
struct JobGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for JobGuard {}
#[cfg(windows)]
unsafe impl Sync for JobGuard {}

#[cfg(windows)]
impl JobGuard {
    fn new() -> Option<Self> {
        use windows::Win32::System::JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        let handle = unsafe { CreateJobObjectW(None, None) }.ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok.is_err() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(handle);
            }
            return None;
        }
        Some(Self(handle))
    }

    fn assign(&self, child: &Child) {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::System::JobObjects::AssignProcessToJobObject;
        let process = windows::Win32::Foundation::HANDLE(child.as_raw_handle());
        unsafe {
            let _ = AssignProcessToJobObject(self.0, process);
        }
    }
}

#[cfg(windows)]
impl Drop for JobGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

// ---------- Child process slot ----------

struct SpawnedChild {
    child: Child,
    _job: Option<JobGuard>,
}

pub(crate) struct ChildSlot {
    inner: Mutex<Option<SpawnedChild>>,
}

impl ChildSlot {
    fn new(child: Child, job: Option<JobGuard>) -> Self {
        Self {
            inner: Mutex::new(Some(SpawnedChild { child, _job: job })),
        }
    }

    pub(crate) fn kill(&self) {
        if let Some(spawned) = self.inner.lock().as_mut() {
            let _ = spawned.child.kill();
        }
    }

    fn kill_and_wait(&self) {
        let mut guard = self.inner.lock();
        if let Some(spawned) = guard.as_mut() {
            let _ = spawned.child.kill();
            let _ = spawned.child.wait();
        }
        *guard = None;
    }
}

fn spawn_plugin_process(
    package_dir: &Path,
    executable: &str,
) -> Result<(Child, Option<JobGuard>), PluginError> {
    use std::os::windows::process::CommandExt;
    let exe = crate::package::safe_join(package_dir, executable)?;
    if !exe.is_file() {
        return Err(PluginError::failed("Missing or changed plugin entry"));
    }
    let mut command = Command::new(&exe);
    command
        .current_dir(package_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let child = command
        .spawn()
        .map_err(|_| PluginError::failed("Plugin failed to start"))?;
    let job = JobGuard::new();
    if let Some(job) = &job {
        job.assign(&child);
    }
    Ok((child, job))
}

fn read_wire_line<R: BufRead>(reader: &mut R, max: usize) -> Result<Option<String>, String> {
    let mut out: Vec<u8> = Vec::new();
    loop {
        let buf = match reader.fill_buf() {
            Ok(b) => b,
            Err(_) => {
                if out.is_empty() {
                    return Ok(None);
                }
                return Err("Plugin process exited without a response".to_string());
            }
        };
        if buf.is_empty() {
            if out.is_empty() {
                return Ok(None);
            }
            return Err("Plugin exited without a response".to_string());
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            out.extend_from_slice(&buf[..pos]);
            reader.consume(pos + 1);
            if out.len() > max {
                return Err("Plugin response too large".to_string());
            }
            if out.last() == Some(&b'\r') {
                out.pop();
            }
            return String::from_utf8(out)
                .map(Some)
                .map_err(|_| "Invalid plugin response".to_string());
        }
        let len = buf.len();
        out.extend_from_slice(buf);
        reader.consume(len);
        if out.len() > max {
            return Err("Plugin response too large".to_string());
        }
    }
}

fn drain_stderr<R: Read>(mut reader: R) {
    let mut buf = [0u8; 4096];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

enum WaitOutcome {
    Line(String),
    Error(PluginError),
}

fn wait_for_result(
    rx: &crossbeam_channel::Receiver<Result<String, PluginError>>,
    deadline: Option<Instant>,
    cancel: Option<&CancelToken>,
    extra_cancel: Option<&AtomicBool>,
) -> WaitOutcome {
    loop {
        if cancel.is_some_and(CancelToken::is_cancelled)
            || extra_cancel.is_some_and(|f| f.load(Ordering::Acquire))
        {
            return WaitOutcome::Error(PluginError::cancelled());
        }
        let now = Instant::now();
        if let Some(dl) = deadline
            && now >= dl
        {
            return WaitOutcome::Error(PluginError::timeout());
        }
        let wait = match deadline {
            Some(dl) => (dl - now).min(Duration::from_millis(10)),
            None => Duration::from_millis(10),
        };
        match rx.recv_timeout(wait) {
            Ok(Ok(line)) => return WaitOutcome::Line(line),
            Ok(Err(err)) => {
                if cancel.is_some_and(CancelToken::is_cancelled)
                    || extra_cancel.is_some_and(|f| f.load(Ordering::Acquire))
                {
                    return WaitOutcome::Error(PluginError::cancelled());
                }
                return WaitOutcome::Error(err);
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                return WaitOutcome::Error(PluginError::failed("Plugin exited without a response"));
            }
        }
    }
}

// ---------- Call lifetime ----------

#[allow(clippy::too_many_arguments)]
fn invoke_call(
    host: &Arc<PluginHost>,
    manifest: &PluginManifest,
    request: &PluginRequest,
    payload: &str,
    deadline: Option<Instant>,
    cancel: Option<&CancelToken>,
) -> Result<String, PluginError> {
    let id = &manifest.id;
    let window = request.method == "window";
    let call_lock = host.call_lock(id);
    // Wait for the per-plugin serial lock.
    let _guard = loop {
        if let Some(guard) = call_lock.try_lock() {
            break guard;
        }
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(PluginError::cancelled());
        }
        if host.shutdown.load(Ordering::Acquire) {
            return Err(PluginError::shutdown());
        }
        if let Some(dl) = deadline
            && Instant::now() >= dl
        {
            return Err(PluginError::timeout());
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    if host.shutdown.load(Ordering::Acquire) {
        return Err(PluginError::shutdown());
    }
    if host.inner.lock().changing.contains(id) {
        return Err(PluginError::failed("Plugin is being updated"));
    }
    let mut holds_slot = false;
    if !window {
        match host.gate.acquire(deadline, cancel) {
            GateResult::Acquired => holds_slot = true,
            GateResult::Timeout => return Err(PluginError::timeout()),
            GateResult::Cancelled => return Err(PluginError::cancelled()),
        }
    }
    let result = (|| -> Result<String, PluginError> {
        let package_dir = host.package_dir(id);
        let executable = manifest
            .executable
            .as_deref()
            .ok_or_else(|| PluginError::failed("Invalid plugin entry extension"))?;
        let (mut child, job) = spawn_plugin_process(&package_dir, executable)?;
        host.running.fetch_add(1, Ordering::AcqRel);
        host.bump_generation();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let slot = ChildSlot::new(child, job);
        let proc = Arc::new(CallProc {
            cancelled: AtomicBool::new(false),
            proc: slot,
        });
        host.call_procs
            .lock()
            .entry(id.clone())
            .or_default()
            .push(Arc::clone(&proc));

        let stderr_handle = stderr.map(|err| {
            std::thread::Builder::new()
                .name("lp-plugin-stderr".to_string())
                .spawn(move || drain_stderr(err))
                .ok()
        });
        let (tx, rx) = bounded::<Result<String, PluginError>>(1);
        let reader_handle = stdout.map(|out| {
            std::thread::Builder::new()
                .name("lp-plugin-out".to_string())
                .spawn(move || {
                    let mut reader = BufReader::new(out);
                    let res = match read_wire_line(&mut reader, MAX_RESPONSE_BYTES) {
                        Ok(Some(line)) => Ok(line),
                        Ok(None) => Err(PluginError::failed("Plugin exited without a response")),
                        Err(msg) => Err(PluginError::failed(msg)),
                    };
                    let _ = tx.send(res);
                })
                .ok()
        });

        let write_res = (|| -> Result<(), PluginError> {
            let Some(mut stdin) = stdin else {
                return Err(PluginError::failed("Plugin failed to start"));
            };
            if cancel.is_some_and(CancelToken::is_cancelled) {
                return Err(PluginError::cancelled());
            }
            stdin
                .write_all(payload.as_bytes())
                .and_then(|_| stdin.write_all(b"\n"))
                .and_then(|_| stdin.flush())
                .map_err(|_| PluginError::failed("Plugin exited without a response"))?;
            drop(stdin);
            Ok(())
        })();

        let outcome = match write_res {
            Ok(()) => wait_for_result(&rx, deadline, cancel, Some(&proc.cancelled)),
            Err(e) => WaitOutcome::Error(e),
        };
        proc.proc.kill_and_wait();
        if let Some(handle) = reader_handle
            && let Some(h) = handle
        {
            let _ = h.join();
        }
        if let Some(handle) = stderr_handle
            && let Some(h) = handle
        {
            let _ = h.join();
        }
        {
            let mut map = host.call_procs.lock();
            if let Some(list) = map.get_mut(id) {
                list.retain(|p| !Arc::ptr_eq(p, &proc));
                if list.is_empty() {
                    map.remove(id);
                }
            }
        }
        host.running.fetch_sub(1, Ordering::AcqRel);
        host.bump_generation();
        match outcome {
            WaitOutcome::Line(line) => Ok(line),
            WaitOutcome::Error(e) => Err(e),
        }
    })();
    if holds_slot {
        host.gate.release();
    }
    result
}

// ---------- Session lifetime ----------

pub(crate) struct PendingEntry {
    tx: Sender<Result<String, PluginError>>,
    method: String,
    cancelled: Arc<AtomicBool>,
}

struct SessionState {
    idle_since: Option<Instant>,
    closing: bool,
}

pub(crate) struct SessionWorker {
    pub(crate) id: String,
    host: Weak<PluginHost>,
    alive: AtomicBool,
    holds_slot: bool,
    stdin: Mutex<Option<ChildStdin>>,
    pending: Mutex<HashMap<String, PendingEntry>>,
    slot: ChildSlot,
    state: Mutex<SessionState>,
    cv: Condvar,
}

impl SessionWorker {
    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    fn is_same(&self, other: &Arc<SessionWorker>) -> bool {
        std::ptr::eq(self, Arc::as_ptr(other))
    }

    fn notify_idle_change(&self) {
        let empty = self.pending.lock().is_empty();
        if empty {
            let mut st = self.state.lock();
            if st.idle_since.is_none() {
                st.idle_since = Some(Instant::now());
            }
        }
        self.cv.notify_all();
    }

    fn write_line(&self, line: &str) -> Result<(), PluginError> {
        let mut guard = self.stdin.lock();
        let Some(stdin) = guard.as_mut() else {
            return Err(PluginError::failed("Plugin exited without a response"));
        };
        stdin
            .write_all(line.as_bytes())
            .and_then(|_| stdin.write_all(b"\n"))
            .and_then(|_| stdin.flush())
            .map_err(|_| PluginError::failed("Plugin exited without a response"))
    }

    fn close_stdin(&self) {
        self.stdin.lock().take();
    }

    fn on_line(self: &Arc<Self>, line: String) {
        let id = serde_json::from_str::<serde_json::Value>(&line)
            .ok()
            .and_then(|v| v.get("id").and_then(|i| i.as_str()).map(str::to_string));
        let Some(id) = id else {
            return;
        };
        let entry = self.pending.lock().remove(&id);
        if let Some(entry) = entry {
            let _ = entry.tx.send(Ok(line));
        }
        self.notify_idle_change();
    }

    fn on_reader_end(self: &Arc<Self>, reason: Option<String>) {
        let msg = reason.unwrap_or_else(|| "Plugin exited without a response".to_string());
        self.finalize(&msg);
    }

    fn finalize(&self, reason: &str) {
        if !self.alive.swap(false, Ordering::AcqRel) {
            return;
        }
        {
            let mut st = self.state.lock();
            st.closing = true;
        }
        self.cv.notify_all();
        self.close_stdin();
        let drained: Vec<PendingEntry> = {
            let mut pending = self.pending.lock();
            pending.drain().map(|(_, v)| v).collect()
        };
        for entry in drained {
            let _ = entry.tx.send(Err(PluginError::failed(reason)));
        }
        self.slot.kill_and_wait();
        if let Some(host) = self.host.upgrade() {
            {
                let mut workers = host.workers.lock();
                if workers.get(&self.id).is_some_and(|w| self.is_same(w)) {
                    workers.remove(&self.id);
                }
            }
            if self.holds_slot {
                host.gate.release();
            }
            host.running.fetch_sub(1, Ordering::AcqRel);
            host.bump_generation();
        }
    }

    pub(crate) fn cancel_all_pending(&self) {
        let mut ids = Vec::new();
        {
            let mut pending = self.pending.lock();
            for (id, entry) in pending.drain() {
                entry.cancelled.store(true, Ordering::Release);
                let _ = entry.tx.send(Err(PluginError::cancelled()));
                ids.push(id);
            }
        }
        for id in ids {
            let _ = self.write_line(&cancel_payload(&id));
        }
        self.notify_idle_change();
    }

    fn cancel_pending_searches(&self) {
        let mut cancelled_ids = Vec::new();
        {
            let mut pending = self.pending.lock();
            let victims: Vec<String> = pending
                .iter()
                .filter(|(_, e)| e.method == "search" && !e.cancelled.load(Ordering::Acquire))
                .map(|(id, _)| id.clone())
                .collect();
            for id in victims {
                if let Some(entry) = pending.remove(&id) {
                    entry.cancelled.store(true, Ordering::Release);
                    let _ = entry.tx.send(Err(PluginError::cancelled()));
                    cancelled_ids.push(id);
                }
            }
        }
        for id in cancelled_ids {
            let _ = self.write_line(&cancel_payload(&id));
        }
        self.notify_idle_change();
    }

    pub(crate) fn stop(&self, grace: Duration) {
        {
            let mut st = self.state.lock();
            st.closing = true;
        }
        self.cv.notify_all();
        self.close_stdin();
        let start = Instant::now();
        while self.is_alive() && start.elapsed() < grace {
            std::thread::sleep(Duration::from_millis(10));
        }
        if self.is_alive() {
            self.finalize("Plugin stopped");
        }
    }

    fn janitor_loop(self: Arc<Self>) {
        let mut st = self.state.lock();
        loop {
            if !self.is_alive() || st.closing {
                return;
            }
            let pending_empty = self.pending.lock().is_empty();
            if pending_empty {
                if let Some(idle_since) = st.idle_since {
                    let deadline = idle_since + SESSION_IDLE_TIMEOUT;
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    self.cv.wait_until(&mut st, deadline);
                } else {
                    self.cv.wait_for(&mut st, Duration::from_millis(500));
                }
            } else {
                self.cv.wait_for(&mut st, Duration::from_millis(500));
            }
        }
        drop(st);
        if !self.is_alive() || self.state.lock().closing {
            return;
        }
        // Idle timeout: close stdin, allow 2 seconds for a clean exit, then terminate.
        self.close_stdin();
        let start = Instant::now();
        while self.is_alive() && start.elapsed() < SESSION_EXIT_GRACE {
            std::thread::sleep(Duration::from_millis(10));
        }
        if self.is_alive() {
            self.finalize("Plugin idle timeout");
        }
    }
}

fn get_or_spawn_session(
    host: &Arc<PluginHost>,
    manifest: &PluginManifest,
) -> Result<Arc<SessionWorker>, PluginError> {
    let id = manifest.id.clone();
    {
        let map = host.workers.lock();
        if let Some(existing) = map.get(&id)
            && existing.is_alive()
        {
            return Ok(Arc::clone(existing));
        }
    }
    match host
        .gate
        .acquire(Some(Instant::now() + REQUEST_TIMEOUT), None)
    {
        GateResult::Acquired => {}
        GateResult::Timeout => return Err(PluginError::timeout()),
        GateResult::Cancelled => return Err(PluginError::cancelled()),
    }
    let package_dir = host.package_dir(&id);
    let executable = match manifest.executable.as_deref() {
        Some(e) => e,
        None => {
            host.gate.release();
            return Err(PluginError::failed("Invalid plugin entry extension"));
        }
    };
    let (mut child, job) = match spawn_plugin_process(&package_dir, executable) {
        Ok(v) => v,
        Err(e) => {
            host.gate.release();
            return Err(e);
        }
    };
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    host.running.fetch_add(1, Ordering::AcqRel);
    host.bump_generation();
    let worker = Arc::new(SessionWorker {
        id: id.clone(),
        host: Arc::downgrade(host),
        alive: AtomicBool::new(true),
        holds_slot: true,
        stdin: Mutex::new(stdin),
        pending: Mutex::new(HashMap::new()),
        slot: ChildSlot::new(child, job),
        state: Mutex::new(SessionState {
            idle_since: None,
            closing: false,
        }),
        cv: Condvar::new(),
    });
    {
        let mut map = host.workers.lock();
        if let Some(existing) = map.get(&id)
            && existing.is_alive()
        {
            let existing = Arc::clone(existing);
            drop(map);
            // Another thread won the race: tear down the extra process.
            worker.finalize("Plugin session already running");
            return Ok(existing);
        }
        map.insert(id, Arc::clone(&worker));
    }

    if let Some(err) = stderr {
        let _ = std::thread::Builder::new()
            .name("lp-plugin-stderr".to_string())
            .spawn(move || drain_stderr(err));
    }
    if let Some(out) = stdout {
        let w = Arc::clone(&worker);
        let _ = std::thread::Builder::new()
            .name("lp-plugin-out".to_string())
            .spawn(move || {
                let mut reader = BufReader::new(out);
                loop {
                    match read_wire_line(&mut reader, MAX_RESPONSE_BYTES) {
                        Ok(Some(line)) => w.on_line(line),
                        Ok(None) => {
                            w.on_reader_end(None);
                            break;
                        }
                        Err(msg) => {
                            w.on_reader_end(Some(msg));
                            break;
                        }
                    }
                }
            });
    }
    let w = Arc::clone(&worker);
    let _ = std::thread::Builder::new()
        .name("lp-plugin-janitor".to_string())
        .spawn(move || w.janitor_loop());
    Ok(worker)
}

fn invoke_session(
    host: &Arc<PluginHost>,
    manifest: &PluginManifest,
    request: &PluginRequest,
    req_id: &str,
    payload: &str,
    deadline: Option<Instant>,
    cancel: Option<&CancelToken>,
) -> Result<String, PluginError> {
    let worker = get_or_spawn_session(host, manifest)?;
    if !worker.is_alive() {
        return Err(PluginError::failed("Plugin exited without a response"));
    }
    if request.method == "search" {
        worker.cancel_pending_searches();
    }
    let (tx, rx) = bounded::<Result<String, PluginError>>(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    worker.pending.lock().insert(
        req_id.to_string(),
        PendingEntry {
            tx,
            method: request.method.clone(),
            cancelled: Arc::clone(&cancelled),
        },
    );
    {
        let mut st = worker.state.lock();
        st.idle_since = None;
    }
    worker.cv.notify_all();

    let write_result = worker.write_line(payload);
    if let Err(e) = write_result {
        worker.pending.lock().remove(req_id);
        worker.notify_idle_change();
        return Err(e);
    }

    let outcome = wait_for_result(&rx, deadline, cancel, Some(&cancelled));
    match outcome {
        WaitOutcome::Line(line) => Ok(line),
        WaitOutcome::Error(e) => {
            let removed = worker.pending.lock().remove(req_id).is_some();
            if removed && e.kind == PluginErrorKind::Cancelled {
                let _ = worker.write_line(&cancel_payload(req_id));
            }
            worker.notify_idle_change();
            Err(e)
        }
    }
}

// ---------- Host invocation ----------

fn ensure_data_directory(host: &PluginHost, id: &str) -> Result<std::path::PathBuf, PluginError> {
    let relative = format!("Data/{id}/files");
    let path = crate::package::safe_join(&host.root, &relative)?;
    std::fs::create_dir_all(&path)
        .map_err(|e| PluginError::failed(format!("Unable to create plugin data directory: {e}")))?;
    Ok(path)
}

pub(crate) fn invoke(
    host: &Arc<PluginHost>,
    id: &str,
    mut request: PluginRequest,
    cancel: Option<&CancelToken>,
) -> Result<PluginResponse, PluginError> {
    if host.shutdown.load(Ordering::Acquire) {
        return Err(PluginError::shutdown());
    }
    if host.inner.lock().changing.contains(id) {
        return Err(PluginError::failed("Plugin is being updated"));
    }
    let manifest = match host.read_manifest_from_disk(id)? {
        ManifestKind::V2(m) => m,
        ManifestKind::LegacyV1(_) => {
            return Err(PluginError::failed(
                "此插件基于 API v1，需要迁移后才能启用。",
            ));
        }
    };
    if manifest.runtime != "native" {
        return Err(PluginError::failed(
            "Appearance plugins have no executable entry",
        ));
    }
    let state = host.load_state(id)?;
    if !state.enabled {
        return Err(PluginError::disabled());
    }
    if !matches!(request.method.as_str(), "search" | "execute" | "window") {
        return Err(PluginError::failed("Unknown plugin method"));
    }
    if request.method == "window" && !manifest.has_window {
        return Err(PluginError::failed("Plugin has no window entry"));
    }
    if request.method == "execute" {
        let known = request
            .command
            .as_deref()
            .is_some_and(|cmd| manifest.commands.iter().any(|c| c.id == cmd));
        if !known {
            return Err(PluginError::failed("Unknown plugin command"));
        }
    }
    if !manifest.has_permission("context.read") {
        request.context_path = None;
    }
    let settings: BTreeMap<String, String> = manifest
        .settings
        .iter()
        .map(|s| {
            (
                s.key.clone(),
                state
                    .settings
                    .get(&s.key)
                    .cloned()
                    .unwrap_or_else(|| s.default.clone().unwrap_or_default()),
            )
        })
        .collect();
    let data_dir = ensure_data_directory(host, id)?;
    let req_id = format!("r-{}", uuid::Uuid::new_v4().simple());
    let payload = request_payload(
        &req_id,
        &request,
        &data_dir.to_string_lossy(),
        lp_core::i18n::language(),
        &settings,
    )?;
    let deadline = if request.method == "window" {
        None
    } else {
        Some(Instant::now() + REQUEST_TIMEOUT)
    };
    let result = if manifest.lifetime() == "session" {
        invoke_session(
            host, &manifest, &request, &req_id, &payload, deadline, cancel,
        )
    } else {
        invoke_call(host, &manifest, &request, &payload, deadline, cancel)
    };
    let response = match result.and_then(|line| parse_response(&manifest, &request, &req_id, &line))
    {
        Ok(response) => response,
        Err(err) => {
            match err.kind {
                PluginErrorKind::Timeout => host.record_failure(id, "Plugin timed out"),
                PluginErrorKind::Failed => host.record_failure(id, &err.message),
                _ => {}
            }
            return Err(err);
        }
    };
    if let Ok(latest) = host.load_state(id)
        && !latest.enabled
    {
        return Err(PluginError::disabled());
    }
    host.record_success(id);
    Ok(response)
}
