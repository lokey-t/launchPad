//! WebView2 objects never leave the window's STA. COM callbacks enqueue work;
//! the UI thread supplies the live configuration when draining the queue.
mod environment;
mod events;
mod pool;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lp_core::config::LauncherConfig;
use serde_json::Value;
use webview2_com::{
    CreateCoreWebView2CompositionControllerCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    TrySuspendCompletedHandler,
};
use windows::{
    Win32::{Foundation::HWND, Graphics::DirectComposition::IDCompositionVisual},
    core::Interface as _,
};
use windows_webview::{
    Win32::Foundation::{HWND as WebHwnd, RECT},
    core::{Error, HSTRING, IUnknown, Interface as _, Result},
};

use super::{Event, PageSession};
use environment::Environment;
use events::Deferred;
pub use pool::WebPages;

type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageStatus {
    Loading,
    Ready,
    Unavailable,
    MissingRuntime,
    Failed,
    Timeout,
}

#[derive(Clone, Copy)]
pub struct Viewport<'a> {
    pub hwnd: HWND,
    pub visual: &'a IDCompositionVisual,
    pub bounds: [i32; 4],
    pub scale: f32,
    pub system_dark: bool,
    pub system_animations: bool,
}

enum Signal {
    Controller(ICoreWebView2CompositionController),
    Secured,
    Resource(String, Deferred),
    Message(String, String),
    Loaded,
    Suspended(u64, bool),
    Failed,
}

struct Inbox {
    queue: RefCell<VecDeque<Signal>>,
    active: Cell<bool>,
    wake: Wake,
}

impl Inbox {
    fn push(&self, event: Signal) {
        let mut queue = self.queue.borrow_mut();
        if queue.len() >= 64 {
            if matches!(event, Signal::Message(..) | Signal::Resource(..)) {
                return;
            }
            if queue.len() > 64 {
                return;
            }
            queue.push_back(Signal::Failed);
        } else {
            queue.push_back(event);
        }
        if queue.len() == 1 {
            drop(queue);
            (self.wake)();
        }
    }
}

struct View {
    composition: ICoreWebView2CompositionController,
    controller: ICoreWebView2Controller4,
    core: ICoreWebView2_22,
    env: ICoreWebView2Environment3,
    bounds: Option<[i32; 4]>,
}

impl View {
    fn attach(&mut self, viewport: Viewport<'_>) -> Result<()> {
        let raw = viewport.visual.as_raw();
        // SAFETY: the visual remains owned by PageLayers. WebView2 retains its
        // own IUnknown reference until detached. No owned ABI casts are used.
        unsafe {
            let target = IUnknown::from_raw_borrowed(&raw).ok_or_else(Error::empty)?;
            self.composition.SetRootVisualTarget(target)?;
            self.bounds = None;
            self.resize(viewport)?;
        }
        Ok(())
    }

    fn resize(&mut self, viewport: Viewport<'_>) -> Result<()> {
        if self.bounds != Some(viewport.bounds) {
            let [left, top, right, bottom] = viewport.bounds;
            // SAFETY: controller and physical pixel bounds belong to this window.
            unsafe {
                // WebView2 uses the bounds for screen coordinates, but the
                // composition host must place the visual in the window itself.
                viewport
                    .visual
                    .SetOffsetX2(left as f32)
                    .map_err(|_| Error::empty())?;
                viewport
                    .visual
                    .SetOffsetY2(top as f32)
                    .map_err(|_| Error::empty())?;
                self.controller.SetBounds(RECT {
                    left,
                    top,
                    right,
                    bottom,
                })?;
            }
            self.bounds = Some(viewport.bounds);
        }
        Ok(())
    }

    fn send(&self, value: &Value) -> Result<()> {
        // SAFETY: PostWebMessageAsJson copies the JSON during this STA call.
        unsafe {
            self.core
                .PostWebMessageAsJson(&HSTRING::from(value.to_string()))
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: disconnect before closing the controller on its owning STA.
        unsafe {
            let _ = self.controller.SetIsVisible(false);
            let _ = self.composition.SetRootVisualTarget(None);
            let _ = self.controller.Close();
        }
    }
}

fn storage_path(session: &PageSession, pending: bool) -> std::path::PathBuf {
    use sha2::{Digest, Sha256};
    session
        .host
        .root()
        .join("WebProfiles")
        .join(&session.plugin_id)
        .join(if pending {
            "LaunchPadRestore"
        } else {
            "LaunchPadStorage"
        })
        .join(format!(
            "{:X}.json",
            Sha256::digest(session.origin().as_bytes())
        ))
}
fn restore_script(path: &std::path::Path, origin: &str) -> Result<String> {
    use std::io::Read;
    if !path.try_exists().map_err(|_| Error::empty())? {
        return Ok(String::new());
    }
    let mut data = vec![];
    std::fs::File::open(path)
        .and_then(|f| f.take(16 * 1024 * 1024 + 1).read_to_end(&mut data))
        .map_err(|_| Error::empty())?;
    if data.len() > 16 * 1024 * 1024 {
        return Err(Error::empty());
    }
    let value: Value = serde_json::from_slice(&data).map_err(|_| Error::empty())?;
    let pairs: Vec<(String, String)> =
        serde_json::from_value(value["entries"].clone()).map_err(|_| Error::empty())?;
    let entries = serde_json::json!(pairs);
    let location = serde_json::json!(origin);
    Ok(format!(
        "if(location.origin==={location}){{localStorage.clear();for(const [k,v] of {entries})localStorage.setItem(k,v);}}"
    ))
}

struct Page {
    session: PageSession,
    env: Environment,
    started: Instant,
    requested: bool,
    view: Option<View>,
    inbox: Rc<Inbox>,
    pending: HashMap<u64, Deferred>,
    next_id: u64,
    loaded: bool,
    restoring: bool,
    hidden: Option<Instant>,
    epoch: u64,
    suspended: bool,
    last_context: Option<Value>,
}

impl Page {
    fn new(session: PageSession, env: Environment, wake: Wake) -> Self {
        Self {
            session,
            env,
            started: Instant::now(),
            requested: false,
            view: None,
            inbox: Rc::new(Inbox {
                queue: RefCell::default(),
                active: Cell::new(true),
                wake,
            }),
            pending: HashMap::new(),
            next_id: 0,
            loaded: false,
            restoring: false,
            hidden: None,
            epoch: 0,
            suspended: false,
            last_context: None,
        }
    }

    fn request(&mut self, hwnd: HWND) -> Result<()> {
        let Some(env) = self.env.result() else {
            return Ok(());
        };
        let q = Rc::downgrade(&self.inbox);
        let handler = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(
            move |status, controller| {
                if let Some(inbox) = q.upgrade() {
                    inbox.push(match controller {
                        Some(c) if status.is_ok() => Signal::Controller(c),
                        _ => Signal::Failed,
                    });
                } else if let Some(controller) = controller
                    && let Ok(c) = controller.cast::<ICoreWebView2Controller>()
                {
                    // SAFETY: the page was cancelled while this STA callback was pending.
                    unsafe {
                        let _ = c.Close();
                    }
                }
                Ok(())
            },
        ));
        // SAFETY: HWND is an opaque handle with the same ABI in both bindings.
        unsafe {
            env?.CreateCoreWebView2CompositionController(WebHwnd(hwnd.0), &handler)?;
        }
        self.requested = true;
        Ok(())
    }

    fn install(
        &mut self,
        composition: ICoreWebView2CompositionController,
        viewport: Viewport<'_>,
    ) -> Result<()> {
        let controller = composition.cast::<ICoreWebView2Controller4>()?;
        // SAFETY: configure the new controller on its STA before any navigation.
        unsafe {
            let core = controller.CoreWebView2()?.cast::<ICoreWebView2_22>()?;
            let env = self.env.result().ok_or_else(Error::empty)??;
            let mut view = View {
                composition,
                controller,
                env,
                core,
                bounds: None,
            };
            view.controller.SetIsVisible(false)?;
            view.controller.SetAllowExternalDrop(false)?;
            view.controller
                .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR::default())?;
            view.attach(viewport)?;
            let restore =
                restore_script(&storage_path(&self.session, true), self.session.origin())?;
            self.restoring = !restore.is_empty();
            events::register(
                &view.core,
                &view.env,
                self.session.origin(),
                &restore,
                &self.inbox,
            )?;
            self.view = Some(view);
        }
        Ok(())
    }

    fn handle(&mut self, event: Event) -> Result<()> {
        let view = self.view.as_ref().ok_or_else(Error::empty)?;
        match event {
            Event::Ready => self.last_context = None,
            Event::Message(reply) => view.send(&reply)?,
            Event::Resource(id, result) => {
                if let Some(req) = self.pending.remove(&id) {
                    req.answer(&view.env, result)?;
                }
            }
        }
        Ok(())
    }

    fn drain(&mut self, config: &LauncherConfig, viewport: Option<Viewport<'_>>) -> Result<()> {
        loop {
            let signal = self.inbox.queue.borrow_mut().pop_front();
            let Some(signal) = signal else { break };
            if let Signal::Controller(c) = signal {
                self.install(c, viewport.ok_or_else(Error::empty)?)?;
                continue;
            }
            let view = self.view.as_mut().ok_or_else(Error::empty)?;
            match signal {
                Signal::Controller(_) => unreachable!(),
                Signal::Failed => return Err(Error::empty()),
                Signal::Secured => {
                    // SAFETY: all guards and the document-created script are installed.
                    unsafe {
                        view.core
                            .Navigate(&HSTRING::from(self.session.entry_url()))?;
                    }
                }
                Signal::Loaded => {
                    if std::mem::take(&mut self.restoring) {
                        std::fs::remove_file(storage_path(&self.session, true))
                            .map_err(|_| Error::empty())?;
                    }
                    self.loaded = true;
                    self.last_context = None;
                    // SAFETY: the successful document is now ready for composition.
                    unsafe {
                        view.controller.SetIsVisible(self.hidden.is_none())?;
                    }
                }
                Signal::Message(source, body) => {
                    if let Some(event) =
                        self.session.message(config, &source, &body, Instant::now())
                    {
                        self.handle(event)?;
                    }
                }
                Signal::Resource(url, request) => {
                    self.next_id = self.next_id.wrapping_add(1);
                    match self
                        .session
                        .request_resource(config, self.next_id, "GET", &url)
                    {
                        Ok(()) => {
                            self.pending.insert(self.next_id, request);
                        }
                        Err(err) => request.answer(&view.env, Err(err))?,
                    }
                }
                Signal::Suspended(epoch, success) => {
                    if self.hidden.is_none() {
                        // SAFETY: a rapid tab switch can race the suspend completion.
                        unsafe {
                            view.core.Resume()?;
                        }
                    } else if epoch == self.epoch {
                        if !success {
                            return Err(Error::empty());
                        }
                        self.suspended = true;
                    }
                }
            }
        }
        while let Some(event) = self.session.poll(config) {
            self.handle(event)?;
        }
        if let (Some(view), Some(vp)) = (&mut self.view, viewport) {
            view.resize(vp)?;
            if self.loaded {
                let [l, t, r, b] = vp.bounds;
                let dims = [(r - l) as f32 / vp.scale, (b - t) as f32 / vp.scale];
                let context = self
                    .session
                    .context(config, dims, vp.system_dark, vp.system_animations)
                    .ok_or_else(Error::empty)?;
                if self.last_context.as_ref() != Some(&context) {
                    view.send(&context)?;
                    self.last_context = Some(context);
                }
            }
        }
        Ok(())
    }

    fn update(&mut self, config: &LauncherConfig, viewport: Viewport<'_>) -> PageStatus {
        if !self.loaded && self.started.elapsed() >= Duration::from_secs(20) {
            return PageStatus::Timeout;
        }
        if !self.requested && self.request(viewport.hwnd).is_err() {
            return PageStatus::MissingRuntime;
        }
        if self.drain(config, Some(viewport)).is_err() {
            return PageStatus::Failed;
        }
        if self.loaded {
            PageStatus::Ready
        } else {
            PageStatus::Loading
        }
    }

    fn park(&mut self) -> Result<()> {
        if !self.loaded {
            return Err(Error::empty());
        }
        let view = self.view.as_ref().ok_or_else(Error::empty)?;
        self.hidden = Some(Instant::now());
        self.inbox.active.set(false);
        self.epoch = self.epoch.wrapping_add(1);
        let epoch = self.epoch;
        let _ = view.send(&self.session.visibility(false));
        self.pending.clear();
        self.inbox
            .queue
            .borrow_mut()
            .retain(|e| !matches!(e, Signal::Message(..) | Signal::Resource(..)));
        let q = Rc::downgrade(&self.inbox);
        let handler = TrySuspendCompletedHandler::create(Box::new(move |result, ok| {
            if let Some(q) = q.upgrade() {
                q.push(Signal::Suspended(epoch, result.is_ok() && ok));
            }
            Ok(())
        }));
        // SAFETY: WebView2 requires a non-visible controller before TrySuspend.
        unsafe {
            view.controller.SetIsVisible(false)?;
            view.composition.SetRootVisualTarget(None)?;
            view.core.TrySuspend(&handler)
        }
    }

    fn resume(&mut self, vp: Viewport<'_>) -> Result<()> {
        let view = self.view.as_mut().ok_or_else(Error::empty)?;
        self.hidden = None;
        self.suspended = false;
        self.inbox.active.set(true);
        view.attach(vp)?;
        // SAFETY: resume on the controller's STA after attaching its new visual.
        unsafe {
            view.core.Resume()?;
            view.controller.SetIsVisible(true)?;
        }
        self.last_context = None;
        view.send(&self.session.visibility(true))
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.inbox.active.set(false);
        if self.hidden.is_none()
            && let Some(view) = &self.view
        {
            let _ = view.send(&self.session.visibility(false));
        }
        self.pending.clear();
        self.inbox.queue.take();
    }
}
