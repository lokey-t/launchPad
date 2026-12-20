use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{Color32, TextureHandle, TextureOptions};
use lp_core::config::ThemeProfile;
use lp_core::effects::IconEffectDefinition;
use lp_core::i18n::t;
use lp_core::plugin_manifest::{ManifestKind, PluginCommand, PluginManifest};
use lp_core::svg::{SvgGraphic, parse_svg, rasterize_svg};
use lp_plugins::{
    CancelToken, InstalledPlugin, PluginErrorKind, PluginHost, PluginRequest, PluginResultItem,
};

const DEFAULT_ICON_PATH: &str = "M3 3H9V5A3 3 0 0 0 15 5V3H21V9H19A3 3 0 0 0 19 15H21V21H15V19A3 3 0 0 0 9 19V21H3V15H5A3 3 0 0 0 5 9H3Z";

pub fn default_icon_graphic() -> SvgGraphic {
    static DEFAULT_ICON: OnceLock<SvgGraphic> = OnceLock::new();
    DEFAULT_ICON
        .get_or_init(|| {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="{DEFAULT_ICON_PATH}"/></svg>"#
            );
            parse_svg(&svg).unwrap_or_else(|_| SvgGraphic {
                view_box: [0.0, 0.0, 24.0, 24.0],
                parts: Vec::new(),
            })
        })
        .clone()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleRenderer {
    Neumorphic,
    Declarative,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginStyleInfo {
    pub mode: String,
    pub plugin_id: String,
    pub plugin_name: String,
    pub style_id: String,
    pub name: String,
    pub renderer: StyleRenderer,
    pub effect: Option<IconEffectDefinition>,
}

pub fn collect_styles(list: &[InstalledPlugin]) -> Vec<PluginStyleInfo> {
    let mut styles = Vec::new();
    for plugin in list {
        let ManifestKind::V2(manifest) = &plugin.manifest else {
            continue;
        };
        if !plugin.state.enabled {
            continue;
        }
        for style in &manifest.icon_styles {
            let renderer = match style.renderer.as_str() {
                "neumorphic" => StyleRenderer::Neumorphic,
                _ => StyleRenderer::Declarative,
            };
            styles.push(PluginStyleInfo {
                mode: format!("plugin:{}:{}", manifest.id, style.id),
                plugin_id: manifest.id.clone(),
                plugin_name: manifest.name.clone(),
                style_id: style.id.clone(),
                name: style.name.clone(),
                renderer,
                effect: style.effect.clone(),
            });
        }
    }
    styles
}

pub fn style_for_mode<'a>(
    styles: &'a [PluginStyleInfo],
    mode: &str,
) -> Option<&'a PluginStyleInfo> {
    styles.iter().find(|s| s.mode == mode)
}

#[derive(Debug, Clone, Default)]
pub struct PluginRenderContext {
    pub styles: Arc<Vec<PluginStyleInfo>>,
    pub anim_mode: String,
    pub sys_anim: bool,
}

/// Publishes the active plugin icon styles and motion mode to the egui context so the
/// shared icon surface renderer can draw plugin decorations without threading state everywhere.
pub fn publish_render_context(
    ctx: &egui::Context,
    styles: Arc<Vec<PluginStyleInfo>>,
    anim_mode: &str,
    sys_anim: bool,
) {
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::unique("lp_plugin_render_context"),
            PluginRenderContext {
                styles,
                anim_mode: anim_mode.to_string(),
                sys_anim,
            },
        );
    });
}

pub fn active_render_context(ctx: &egui::Context) -> PluginRenderContext {
    ctx.data(|d| d.get_temp::<PluginRenderContext>(egui::Id::unique("lp_plugin_render_context")))
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSearchItem {
    pub plugin_id: String,
    pub plugin_name: String,
    pub result: PluginResultItem,
}

#[derive(Debug, Default)]
pub struct PluginSearchState {
    pub query: String,
    pub pending_since: Option<Instant>,
    pending_matches: Vec<(String, String, String)>,
    pub seq: u64,
    cancel: Option<CancelToken>,
    pub loading: bool,
    pub results: Vec<PluginSearchItem>,
}

impl PluginSearchState {
    pub fn reset(&mut self) {
        if let Some(token) = self.cancel.take() {
            token.cancel();
        }
        self.query.clear();
        self.pending_since = None;
        self.pending_matches.clear();
        self.results.clear();
        self.loading = false;
        self.seq += 1;
    }

    pub fn is_visible(&self) -> bool {
        !self.results.is_empty() || self.loading || self.pending_since.is_some()
    }
}

#[derive(Debug, Clone)]
pub struct PluginPanelUi {
    pub plugin_id: String,
    pub search_query: String,
    pub settings_buf: HashMap<String, String>,
}

pub enum PluginEvent {
    SearchDone {
        seq: u64,
        items: Vec<PluginSearchItem>,
    },
    Toast(String),
    WindowDone {
        plugin_id: String,
        result: Result<Option<String>, String>,
    },
}

pub struct PluginUi {
    pub host: Arc<PluginHost>,
    seen_generation: u64,
    pub list: Vec<InstalledPlugin>,
    pub styles: Vec<PluginStyleInfo>,
    styles_arc: Arc<Vec<PluginStyleInfo>>,
    pub search: PluginSearchState,
    pub panel: Option<PluginPanelUi>,
    pub windows_open: HashSet<String>,
    pub dock_pulse: HashMap<String, Instant>,
    tx: Sender<PluginEvent>,
    rx: Receiver<PluginEvent>,
    pub pending_toasts: Vec<String>,
    icon_graphics: HashMap<String, Option<SvgGraphic>>,
}

impl PluginUi {
    pub fn new(host: Arc<PluginHost>) -> Self {
        let (tx, rx) = unbounded();
        let mut ui = Self {
            host,
            seen_generation: 0,
            list: Vec::new(),
            styles: Vec::new(),
            styles_arc: Arc::new(Vec::new()),
            search: PluginSearchState::default(),
            panel: None,
            windows_open: HashSet::new(),
            dock_pulse: HashMap::new(),
            tx,
            rx,
            pending_toasts: Vec::new(),
            icon_graphics: HashMap::new(),
        };
        ui.sync();
        ui
    }

    pub fn sync_now(&mut self) {
        self.sync();
    }

    pub fn styles_arc(&self) -> Arc<Vec<PluginStyleInfo>> {
        Arc::clone(&self.styles_arc)
    }

    fn sync(&mut self) {
        let generation = self.host.generation();
        if generation == self.seen_generation {
            return;
        }
        self.seen_generation = generation;
        self.list = self.host.list();
        self.icon_graphics.clear();
        let styles = collect_styles(&self.list);
        self.styles = styles;
        self.styles_arc = Arc::new(self.styles.clone());
        if let Some(panel) = &self.panel
            && !self
                .list
                .iter()
                .any(|p| p.id() == panel.plugin_id && p.state.enabled && !p.is_legacy())
        {
            self.panel = None;
        }
    }

    pub fn enabled_v2(&self) -> impl Iterator<Item = &InstalledPlugin> {
        self.list
            .iter()
            .filter(|p| p.state.enabled && !p.is_legacy())
    }

    pub fn menu_commands(&self, context: bool) -> Vec<(String, String, String, String)> {
        let mut out = Vec::new();
        for plugin in self.enabled_v2() {
            let Some(manifest) = plugin.v2() else {
                continue;
            };
            for command in manifest.commands.iter().filter(|c| c.context == context) {
                out.push((
                    manifest.id.clone(),
                    manifest.name.clone(),
                    command.id.clone(),
                    command.title.clone(),
                ));
            }
        }
        out
    }

    pub fn icon_graphic(&mut self, plugin_id: &str) -> SvgGraphic {
        if let Some(cached) = self.icon_graphics.get(plugin_id) {
            return cached.clone().unwrap_or_else(default_icon_graphic);
        }
        let loaded = self
            .list
            .iter()
            .find(|p| p.id() == plugin_id)
            .and_then(|p| load_plugin_graphic(&self.host, p));
        self.icon_graphics
            .insert(plugin_id.to_string(), loaded.clone());
        loaded.unwrap_or_else(default_icon_graphic)
    }

    pub fn plugin_has_window(&self, plugin_id: &str) -> bool {
        self.list
            .iter()
            .find(|p| p.id() == plugin_id)
            .and_then(|p| p.v2())
            .is_some_and(|m| m.has_window)
    }

    /// Schedules/cancels the 250 ms debounced plugin search for the main search box query.
    pub fn sync_search_query(&mut self, raw_query: &str, now: Instant) {
        let trimmed = raw_query.trim();
        if trimmed == self.search.query {
            return;
        }
        self.sync();
        if let Some(token) = self.search.cancel.take() {
            token.cancel();
        }
        self.search.query = trimmed.to_string();
        self.search.seq += 1;
        self.search.pending_since = None;
        self.search.pending_matches.clear();
        self.search.results.clear();
        self.search.loading = false;
        if trimmed.is_empty() {
            return;
        }
        let mut matches = Vec::new();
        for plugin in &self.list {
            let Some(manifest) = plugin.v2() else {
                continue;
            };
            if !plugin.state.enabled {
                continue;
            }
            let Some(prefix) = manifest.search_prefix.as_deref() else {
                continue;
            };
            if prefix.is_empty()
                || !trimmed
                    .to_ascii_lowercase()
                    .starts_with(&prefix.to_ascii_lowercase())
            {
                continue;
            }
            let remainder = trimmed.get(prefix.len()..).unwrap_or("").trim().to_string();
            matches.push((manifest.id.clone(), manifest.name.clone(), remainder));
        }
        if !matches.is_empty() {
            self.search.pending_since = Some(now);
            self.search.pending_matches = matches;
        }
    }

    fn start_pending_search(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(since) = self.search.pending_since else {
            return;
        };
        if self.search.loading || now.saturating_duration_since(since) < Duration::from_millis(250)
        {
            return;
        }
        let matches = std::mem::take(&mut self.search.pending_matches);
        self.search.pending_since = None;
        if matches.is_empty() {
            return;
        }
        self.search.loading = true;
        let seq = self.search.seq;
        let token = CancelToken::new();
        self.search.cancel = Some(token.clone());
        let host = Arc::clone(&self.host);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new()
            .name("lp-plugin-search".to_string())
            .spawn(move || {
                let mut items = Vec::new();
                for (plugin_id, plugin_name, query) in matches {
                    if token.is_cancelled() {
                        break;
                    }
                    match host.invoke(&plugin_id, PluginRequest::search(query), Some(&token)) {
                        Ok(response) => {
                            for result in response.results {
                                items.push(PluginSearchItem {
                                    plugin_id: plugin_id.clone(),
                                    plugin_name: plugin_name.clone(),
                                    result,
                                });
                            }
                        }
                        Err(err)
                            if matches!(
                                err.kind,
                                PluginErrorKind::Cancelled | PluginErrorKind::Shutdown
                            ) =>
                        {
                            break;
                        }
                        Err(_) => {}
                    }
                }
                items.truncate(20);
                let _ = tx.send(PluginEvent::SearchDone { seq, items });
                ctx.request_repaint();
            });
    }

    pub fn step(&mut self, now: Instant, ctx: &egui::Context) {
        self.sync();
        self.start_pending_search(ctx, now);
        let mut repaint = false;
        for event in self.rx.try_iter() {
            repaint = true;
            match event {
                PluginEvent::SearchDone { seq, items } => {
                    if seq == self.search.seq {
                        self.search.results = items;
                        self.search.loading = false;
                        self.search.cancel = None;
                    }
                }
                PluginEvent::Toast(msg) => self.pending_toasts.push(msg),
                PluginEvent::WindowDone { plugin_id, result } => {
                    self.windows_open.remove(&plugin_id);
                    if let Err(err) = result {
                        self.pending_toasts
                            .push(format!("{}: {}", t("插件操作失败"), err));
                    }
                }
            }
        }
        if repaint {
            ctx.request_repaint();
        }
        if self.search.pending_since.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if let Some(since) = self.search.pending_since {
            let elapsed = now.saturating_duration_since(since);
            if elapsed < Duration::from_millis(250) {
                ctx.request_repaint_after(Duration::from_millis(250) - elapsed);
            }
        }
        self.dock_pulse
            .retain(|_, started| started.elapsed() < Duration::from_secs(1));
    }

    pub fn take_toast(&mut self) -> Option<String> {
        if self.pending_toasts.is_empty() {
            None
        } else {
            Some(self.pending_toasts.remove(0))
        }
    }

    pub fn pulse_dock_button(&mut self, plugin_id: &str, now: Instant) {
        self.dock_pulse.insert(plugin_id.to_string(), now);
    }

    pub fn spawn_execute(
        &mut self,
        ctx: &egui::Context,
        plugin_id: String,
        command: String,
        value: Option<String>,
        context_path: Option<String>,
    ) {
        let host = Arc::clone(&self.host);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let request = PluginRequest::execute(command, value, context_path);
        let _ = std::thread::Builder::new()
            .name("lp-plugin-exec".to_string())
            .spawn(move || {
                let message = match host.invoke(&plugin_id, request, None) {
                    Ok(response) => {
                        let mut error: Option<String> = None;
                        if let Some(action) = response.action.as_deref() {
                            match action {
                                "clipboard" => {
                                    if let Some(value) = &response.value {
                                        ctx.copy_text(value.clone());
                                    }
                                }
                                "open" => {
                                    let target = response.value.clone().unwrap_or_default();
                                    let path = std::path::Path::new(&target);
                                    if target.trim().is_empty()
                                        || !path.is_absolute()
                                        || (!path.is_file() && !path.is_dir())
                                    {
                                        error = Some("Invalid target path".to_string());
                                    } else if let Err(err) =
                                        lp_platform::launch::launch(&target, None, None)
                                    {
                                        error = Some(err.to_string());
                                    }
                                }
                                _ => {}
                            }
                        }
                        if let Some(err) = error {
                            format!("{}: {}", t("插件操作失败"), err)
                        } else {
                            response
                                .message
                                .unwrap_or_else(|| t("插件操作完成").to_string())
                        }
                    }
                    Err(err) => format!("{}: {}", t("插件操作失败"), err),
                };
                let _ = tx.send(PluginEvent::Toast(message));
                ctx.request_repaint();
            });
    }

    pub fn spawn_window(&mut self, ctx: &egui::Context, plugin_id: String, theme: &str) {
        if !self.windows_open.insert(plugin_id.clone()) {
            self.pending_toasts.push(t("插件窗口已打开").to_string());
            ctx.request_repaint();
            return;
        }
        let host = Arc::clone(&self.host);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let request = PluginRequest::window(theme);
        let id_for_thread = plugin_id.clone();
        let _ = std::thread::Builder::new()
            .name("lp-plugin-window".to_string())
            .spawn(move || {
                let result = host
                    .invoke(&id_for_thread, request, None)
                    .map(|r| r.message)
                    .map_err(|e| e.to_string());
                let _ = tx.send(PluginEvent::WindowDone { plugin_id, result });
                ctx.request_repaint();
            });
    }

    pub fn svg_texture(
        &self,
        ctx: &egui::Context,
        cache_key: &str,
        graphic: &SvgGraphic,
        px: u32,
    ) -> TextureHandle {
        svg_texture_cached(ctx, cache_key, graphic, px)
    }
}

/// Loads the plugin's monochrome SVG icon from its package directory (falls back to default).
pub fn load_plugin_graphic(host: &PluginHost, plugin: &InstalledPlugin) -> Option<SvgGraphic> {
    let manifest = plugin.v2()?;
    let icon = manifest.icon.as_deref()?;
    if !icon.to_ascii_lowercase().ends_with(".svg")
        || !lp_core::plugin_manifest::is_valid_relative_path(icon)
    {
        return None;
    }
    let mut path = host.root().join("Packages").join(plugin.id());
    for segment in icon.split('/') {
        path.push(segment);
    }
    let text = std::fs::read_to_string(path).ok()?;
    if text.len() > 65536 {
        return None;
    }
    parse_svg(&text).ok()
}

/// Rasterizes a monochrome SVG graphic to a cached white texture for tinted drawing.
pub fn svg_texture_cached(
    ctx: &egui::Context,
    cache_key: &str,
    graphic: &SvgGraphic,
    px: u32,
) -> TextureHandle {
    let epoch = crate::widgets::icon_surface::texture_cache_epoch()
        .load(std::sync::atomic::Ordering::Acquire);
    let key = format!("{epoch}|{cache_key}|{px}");
    if let Some(found) = ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<HashMap<String, TextureHandle>>(egui::Id::unique(
            "lp_plugin_svg_textures",
        ));
        cache.get(&key).cloned()
    }) {
        return found;
    }
    let image = rasterize_svg(graphic, px, px, [255, 255, 255, 255]);
    let color_image = egui::ColorImage::from_rgba_premultiplied(
        [image.width as usize, image.height as usize],
        &image.pixels,
    );
    let tex = ctx.load_texture(
        format!("lp_plugin_svg_{cache_key}"),
        color_image,
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<HashMap<String, TextureHandle>>(egui::Id::unique(
            "lp_plugin_svg_textures",
        ));
        if cache.len() > 128 {
            cache.clear();
        }
        cache.insert(key, tex.clone());
    });
    tex
}

/// Distributed builds do not contain a local copy of the source tree.
pub const MIGRATION_GUIDE: &str = "https://github.com/lokey-t/launchPad/blob/v2.0/docs/skills/launchpad-plugin-migration/SKILL.md";

/// Returns the plugin manifest of an enabled v2 installed plugin.
pub fn manifest_of(plugin: &InstalledPlugin) -> Option<&PluginManifest> {
    plugin.v2()
}

/// Returns the requested non-context command list for the blank-area context menu.
pub fn blank_menu_commands(
    plugin_commands: &[(String, String, String, String)],
) -> Vec<PluginCommand> {
    plugin_commands
        .iter()
        .map(|(_, _, id, title)| PluginCommand {
            id: id.clone(),
            title: title.clone(),
            context: false,
        })
        .collect()
}

/// Colors for plugin dock icons etc.
pub fn with_opacity_color(color: Color32, opacity: f32) -> Color32 {
    color.gamma_multiply(opacity.clamp(0.0, 1.0))
}

/// Theme-derived palette used only by tests/helpers.
pub fn resolved_theme_colors(profile: &ThemeProfile) -> (Color32, Color32) {
    let text = lp_core::theme::parse_color(&profile.text, "#FFFFFF");
    let surface = lp_core::theme::parse_color(&profile.surface, "#FFFFFF");
    (
        Color32::from_rgba_unmultiplied(text[0], text[1], text[2], 255),
        Color32::from_rgba_unmultiplied(surface[0], surface[1], surface[2], 255),
    )
}
