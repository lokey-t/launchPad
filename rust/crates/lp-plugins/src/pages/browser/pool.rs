use super::*;
use crate::PluginHost;
use lp_core::config::AppCategory;
use std::collections::BTreeMap;
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;

const CAPACITY: usize = 3;
const EXPIRY: Duration = Duration::from_secs(600);

pub struct WebPages {
    host: Arc<PluginHost>,
    wake: Wake,
    environments: VecDeque<(String, Environment)>,
    active: Option<Page>,
    parked: VecDeque<Page>,
    generation: u64,
}

impl WebPages {
    pub fn new(host: Arc<PluginHost>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let generation = host.generation();
        Self {
            host,
            wake: Arc::new(wake),
            environments: VecDeque::new(),
            active: None,
            parked: VecDeque::new(),
            generation,
        }
    }

    fn environment(&mut self, id: &str) -> Result<Environment> {
        if let Some(index) = self.environments.iter().position(|(key, _)| key == id)
            && let Some((_, env)) = self.environments.remove(index)
            && !matches!(env.result(), Some(Err(_)))
        {
            self.environments.push_back((id.to_owned(), env.clone()));
            return Ok(env);
        }
        let profile = self.host.root().join("WebProfiles").join(id);
        let env = Environment::start(&profile, self.wake.clone())?;
        if self.environments.len() >= CAPACITY {
            self.environments.pop_front();
        }
        self.environments.push_back((id.to_owned(), env.clone()));
        Ok(env)
    }

    pub fn warm(&mut self, config: &LauncherConfig) {
        if !config.categories.iter().any(|c| c.plugin_page.is_some()) {
            return;
        }
        let mut count = 0;
        for p in self.host.list() {
            if !p.state.enabled {
                continue;
            }
            let Some(manifest) = p.v2() else { continue };
            if manifest.pages.iter().any(|page| {
                let key = format!("plugin:{}:{}", p.id(), page.id);
                config
                    .categories
                    .iter()
                    .any(|c| c.plugin_page.as_ref() == Some(&key))
            }) {
                let _ = self.environment(p.id());
                count += 1;
                if count == CAPACITY {
                    break;
                }
            }
        }
    }

    pub fn poll_hidden(&mut self, config: &LauncherConfig) {
        if self.generation != self.host.generation() {
            self.generation = self.host.generation();
            self.environments.clear();
        }
        self.parked.retain_mut(|page| {
            page.hidden.is_some_and(|t| t.elapsed() < EXPIRY)
                && page.session.is_bound(config)
                && page.drain(config, None).is_ok()
        });
    }

    pub fn next_expiry(&self) -> Option<Instant> {
        self.parked.front()?.hidden.map(|t| t + EXPIRY)
    }

    pub fn hide(&mut self) {
        if let Some(mut page) = self.active.take()
            && page.park().is_ok()
        {
            self.parked.push_back(page);
        }
    }

    pub fn cancel(&mut self) {
        self.active = None;
    }

    fn start(
        &mut self,
        category: &AppCategory,
        viewport: Viewport<'_>,
    ) -> std::result::Result<Page, PageStatus> {
        if let Some(index) = self
            .parked
            .iter()
            .position(|p| p.session.category_id == category.id)
            && let Some(mut page) = self.parked.remove(index)
            && page.resume(viewport).is_ok()
        {
            return Ok(page);
        }
        let wake = self.wake.clone();
        let session = PageSession::open(self.host.clone(), category, move || wake())
            .ok_or(PageStatus::Unavailable)?;
        let env = self
            .environment(&session.plugin_id)
            .map_err(|_| PageStatus::MissingRuntime)?;
        while self.parked.len() >= CAPACITY {
            self.parked.pop_front();
        }
        Ok(Page::new(session, env, self.wake.clone()))
    }

    pub fn show(
        &mut self,
        config: &LauncherConfig,
        id: &str,
        viewport: Viewport<'_>,
    ) -> PageStatus {
        self.poll_hidden(config);
        if self
            .active
            .as_ref()
            .is_some_and(|page| !page.session.is_bound(config))
        {
            self.cancel();
        }
        if self
            .active
            .as_ref()
            .is_some_and(|page| page.session.category_id != id)
        {
            self.hide();
        }
        if self.active.is_none() {
            let Some(category) = config.categories.iter().find(|c| c.id == id) else {
                return PageStatus::Unavailable;
            };
            match self.start(category, viewport) {
                Ok(page) => self.active = Some(page),
                Err(error) => return error,
            }
        }
        let status = self
            .active
            .as_mut()
            .map_or(PageStatus::Unavailable, |p| p.update(config, viewport));
        if !matches!(status, PageStatus::Ready | PageStatus::Loading) {
            self.cancel();
        }
        status
    }

    pub fn active_core(&self) -> Option<&ICoreWebView2_22> {
        Some(
            &self
                .active
                .as_ref()
                .filter(|p| p.loaded)?
                .view
                .as_ref()?
                .core,
        )
    }

    pub fn is_suspended(&self, id: &str) -> bool {
        self.parked
            .iter()
            .any(|p| p.session.category_id == id && p.suspended)
    }

    pub fn cached_categories<'a>(
        &'a self,
        config: &'a LauncherConfig,
    ) -> impl Iterator<Item = &'a str> {
        self.parked
            .iter()
            .chain(&self.active)
            .filter(|p| p.loaded && p.session.is_bound(config))
            .map(|p| p.session.category_id.as_str())
    }

    pub fn mouse(
        &self,
        kind: i32,
        keys: i32,
        data: u32,
        x: i32,
        y: i32,
        focus: bool,
    ) -> Result<()> {
        let Some(view) = self
            .active
            .as_ref()
            .filter(|p| p.loaded)
            .and_then(|p| p.view.as_ref())
        else {
            return Ok(());
        };
        // SAFETY: mouse coordinates are relative to this controller's bounds.
        unsafe {
            if focus {
                view.controller
                    .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?;
            }
            view.composition.SendMouseInput(
                COREWEBVIEW2_MOUSE_EVENT_KIND(kind),
                COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(keys),
                data,
                windows_webview::Win32::Foundation::POINT { x, y },
            )
        }
    }

    pub fn storage_targets(&self) -> Vec<(String, String, std::path::PathBuf)> {
        self.active
            .iter()
            .chain(self.parked.iter())
            .filter(|p| p.loaded)
            .map(|p| {
                (
                    p.session.plugin_id.clone(),
                    p.session.category_id.clone(),
                    storage_path(&p.session, false),
                )
            })
            .collect()
    }

    /// Capture live localStorage without exposing the DevTools interface to a document.
    pub fn extract_live_local_storage(
        &self,
        plugin: &str,
        category: &str,
        callback: impl FnOnce(Result<BTreeMap<String, String>>) + 'static,
    ) -> Result<()> {
        let page = self
            .active
            .iter()
            .chain(self.parked.iter())
            .find(|p| {
                p.loaded && p.session.plugin_id == plugin && p.session.category_id == category
            })
            .ok_or_else(Error::empty)?;
        let view = page.view.as_ref().ok_or_else(Error::empty)?;
        let params = serde_json::json!({"storageId":{"securityOrigin":page.session.origin(),"isLocalStorage":true}});
        let handler =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, json| {
                callback(status.and_then(|_| storage_map(&json)));
                Ok(())
            }));
        // SAFETY: the only protocol operation is a host-initiated read for this page's origin.
        unsafe {
            view.core.CallDevToolsProtocolMethod(
                windows_webview::core::w!("DOMStorage.getDOMStorageItems"),
                &HSTRING::from(params.to_string()),
                &handler,
            )
        }
    }
}

fn storage_map(json: &str) -> Result<BTreeMap<String, String>> {
    if json.len() > 16 * 1024 * 1024 {
        return Err(Error::empty());
    }
    let mut value: Value = serde_json::from_str(json).map_err(|_| Error::empty())?;
    let pairs: Vec<(String, String)> =
        serde_json::from_value(value["entries"].take()).map_err(|_| Error::empty())?;
    Ok(pairs.into_iter().collect())
}
