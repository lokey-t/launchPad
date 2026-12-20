use std::ffi::c_void;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::ThreadId;
use std::time::Duration;

use anyhow::{Result, anyhow};
use egui::{ViewportCommand, ViewportId, ViewportInfo};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{Window, WindowAttributes, WindowId};

use crate::renderer::{Renderer, WindowTextures};
use crate::surface::{PageLayers, PresentOutcome, SurfaceTarget};

struct PageBoundary;

/// Geometry after this marker belongs above the WebView, including modal backdrops.
pub fn begin_page_overlay(painter: &egui::Painter, rect: egui::Rect) {
    painter.add(egui::Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(PageBoundary),
    }));
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HostEventOutcome {
    pub repaint: bool,
    pub consumed: bool,
    pub close_requested: bool,
    pub device_lost: bool,
    pub theme_changed: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct FrameOutput {
    pub repaint_delay: Duration,
    pub close_requested: bool,
    pub cancel_close: bool,
    pub device_lost: bool,
    pub work_cpu_us: u64,
}

/// Builds default borderless transparent DirectComposition window attributes (`WS_EX_NOREDIRECTIONBITMAP`).
pub fn default_window_attributes(title: &str, width_dip: f64, height_dip: f64) -> WindowAttributes {
    Window::default_attributes()
        .with_title(title)
        .with_inner_size(LogicalSize::new(width_dip, height_dip))
        .with_decorations(false)
        .with_transparent(true)
        .with_visible(false)
        .with_skip_taskbar(true)
        .with_drag_and_drop(false)
        .with_no_redirection_bitmap(true)
}

/// Per-window host bundling `winit::Window`, `egui::Context`, `egui_winit::State`, and `SurfaceTarget`.
pub struct WindowHost {
    page_layers: Option<PageLayers>,
    window: Window,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    viewport_info: ViewportInfo,
    actions_requested: Vec<egui_winit::ActionRequested>,
    surface: SurfaceTarget,
    textures: WindowTextures,
    filter_tab: bool,
    in_pass: Arc<AtomicBool>,
    ui_thread_id: ThreadId,
    synthetic_events: Vec<egui::Event>,
}

impl WindowHost {
    pub fn new(
        event_loop: &ActiveEventLoop,
        renderer: &Renderer,
        attributes: WindowAttributes,
        repaint_wakeup: impl Fn(WindowId, Duration, u64) + Send + Sync + 'static,
    ) -> Result<Self> {
        let window = event_loop.create_window(attributes)?;
        let hwnd = extract_hwnd(&window)?;
        let inner_px = window.inner_size();
        let surface = SurfaceTarget::new(renderer, hwnd, inner_px.width, inner_px.height)?;

        let egui_ctx = egui::Context::default();
        let ui_thread_id = std::thread::current().id();
        let in_pass = Arc::new(AtomicBool::new(false));
        let in_pass_cb = Arc::clone(&in_pass);
        let window_id = window.id();
        egui_ctx.set_request_repaint_callback(move |info| {
            // Inside `run_ui` on the UI thread, `run_frame` returns `repaint_delay` directly.
            if std::thread::current().id() == ui_thread_id && in_pass_cb.load(Ordering::Acquire) {
                return;
            }
            repaint_wakeup(window_id, info.delay, info.current_cumulative_pass_nr);
        });

        let mut egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            event_loop.system_theme(),
            Some(renderer.max_texture_side()),
        );
        egui_state.set_max_texture_side(renderer.max_texture_side());

        let mut viewport_info = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut viewport_info, &egui_ctx, &window, true);

        Ok(Self {
            page_layers: None,
            window,
            egui_ctx,
            egui_state,
            viewport_info,
            actions_requested: Vec::new(),
            surface,
            textures: WindowTextures::default(),
            filter_tab: false,
            in_pass,
            ui_thread_id,
            synthetic_events: Vec::new(),
        })
    }

    pub fn push_synthetic_event(&mut self, event: egui::Event) {
        self.synthetic_events.push(event);
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    pub fn window_id(&self) -> WindowId {
        self.window.id()
    }

    pub fn raw_hwnd(&self) -> isize {
        self.surface.hwnd().0 as isize
    }

    pub fn egui_ctx(&self) -> &egui::Context {
        &self.egui_ctx
    }

    pub fn surface(&self) -> &SurfaceTarget {
        &self.surface
    }

    pub fn page_layers(&mut self, renderer: &Renderer) -> Result<&PageLayers> {
        if self.page_layers.is_none() {
            self.page_layers = Some(PageLayers::attach(renderer, &self.surface)?);
        }
        self.page_layers
            .as_ref()
            .ok_or_else(|| anyhow!("missing composition layers"))
    }

    pub fn release_page_layers(&mut self) {
        self.page_layers = None;
    }

    pub fn surface_size(&self) -> (u32, u32) {
        self.surface.size()
    }

    pub fn set_filter_tab(&mut self, filter: bool) {
        self.filter_tab = filter;
    }

    /// Rebuilds the window's DirectComposition surface after `Renderer::recreate()`.
    pub fn recreate_surface(&mut self, renderer: &Renderer) -> Result<()> {
        self.release_page_layers();
        let size = self.window.inner_size();
        self.surface =
            SurfaceTarget::recreate(renderer, self.surface.hwnd(), size.width, size.height)?;
        Ok(())
    }

    /// Clears GPU textures and marks font atlas and image caches stale so egui re-uploads on the next frame.
    pub fn reset_egui_textures(&mut self) {
        self.textures.clear();
        self.egui_ctx.set_font_providers(Vec::new());
        self.egui_ctx.forget_all_images();
        self.egui_ctx.request_repaint();
    }

    /// Translates a winit `WindowEvent` into egui input and resizes the swap chain if needed.
    pub fn on_window_event(
        &mut self,
        renderer: &mut Renderer,
        event: &WindowEvent,
    ) -> Result<HostEventOutcome> {
        let mut outcome = HostEventOutcome::default();
        match event {
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    self.surface.resize(renderer, size.width, size.height)?;
                    if renderer.device_lost() {
                        outcome.device_lost = true;
                    }
                }
                egui_winit::update_viewport_info(
                    &mut self.viewport_info,
                    &self.egui_ctx,
                    &self.window,
                    false,
                );
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = self.window.inner_size();
                if size.width > 0 && size.height > 0 {
                    self.surface.resize(renderer, size.width, size.height)?;
                    if renderer.device_lost() {
                        outcome.device_lost = true;
                    }
                }
                egui_winit::update_viewport_info(
                    &mut self.viewport_info,
                    &self.egui_ctx,
                    &self.window,
                    false,
                );
            }
            WindowEvent::Moved(_) | WindowEvent::Focused(_) => {
                egui_winit::update_viewport_info(
                    &mut self.viewport_info,
                    &self.egui_ctx,
                    &self.window,
                    false,
                );
            }
            WindowEvent::CloseRequested => {
                outcome.close_requested = true;
            }
            WindowEvent::ThemeChanged(_) => {
                outcome.theme_changed = true;
            }
            _ => {}
        }

        let resp = self.egui_state.on_window_event(&self.window, event);
        outcome.repaint = resp.repaint;
        outcome.consumed = resp.consumed;
        Ok(outcome)
    }

    /// Runs one egui frame, updates D3D11 textures, renders, optionally captures PNG before Present,
    /// and presents the composition swap chain.
    pub fn run_frame(
        &mut self,
        renderer: &mut Renderer,
        event_loop: Option<&ActiveEventLoop>,
        clear: [f32; 4],
        capture_before_present: Option<&Path>,
        mut ui_fn: impl FnMut(&mut egui::Ui),
    ) -> Result<FrameOutput> {
        debug_assert_eq!(std::thread::current().id(), self.ui_thread_id);
        let work_start = std::time::Instant::now();

        let inner_px = self.window.inner_size();
        if inner_px.width > 0 && inner_px.height > 0 {
            self.surface
                .resize(renderer, inner_px.width, inner_px.height)?;
            if renderer.device_lost() {
                return Ok(FrameOutput {
                    repaint_delay: Duration::ZERO,
                    close_requested: false,
                    cancel_close: false,
                    device_lost: true,
                    work_cpu_us: 0,
                });
            }
        }

        self.egui_state
            .egui_input_mut()
            .viewports
            .insert(ViewportId::ROOT, self.viewport_info.clone());
        let mut raw_input = self.egui_state.take_egui_input(&self.window);
        if !self.synthetic_events.is_empty() {
            raw_input.events.append(&mut self.synthetic_events);
        }
        if self.filter_tab {
            raw_input.events.retain(|ev| {
                !matches!(
                    ev,
                    egui::Event::Key {
                        key: egui::Key::Tab,
                        ..
                    }
                )
            });
        }

        self.in_pass.store(true, Ordering::Release);
        renderer.begin_native(&self.egui_ctx);
        let full_output = self.egui_ctx.run_ui(raw_input, |ui| ui_fn(ui));
        self.in_pass.store(false, Ordering::Release);

        if let Some(el) = event_loop {
            self.egui_state.handle_platform_output_with_event_loop(
                &self.window,
                el,
                full_output.platform_output,
            );
        } else {
            self.egui_state
                .handle_platform_output(&self.window, full_output.platform_output);
        }

        let mut repaint_delay = Duration::MAX;
        let mut close_requested = false;
        let mut cancel_close = false;
        if let Some(vp_out) = full_output.viewport_output.get(&ViewportId::ROOT) {
            repaint_delay = vp_out.repaint_delay;
            let mut filtered_cmds = Vec::with_capacity(vp_out.commands.len());
            for cmd in &vp_out.commands {
                match cmd {
                    ViewportCommand::Close => close_requested = true,
                    ViewportCommand::CancelClose => cancel_close = true,
                    // Visibility is managed directly via Win32 `WindowHandle::show/hide`.
                    ViewportCommand::Visible(_) => {}
                    _ => filtered_cmds.push(cmd.clone()),
                }
            }
            egui_winit::process_viewport_commands(
                &self.egui_ctx,
                &mut self.viewport_info,
                filtered_cmds,
                &self.window,
                &mut self.actions_requested,
            );
        }

        let pixels_per_point = full_output.pixels_per_point;
        let clipped_primitives = self
            .egui_ctx
            .tessellate(full_output.shapes, pixels_per_point);
        let mut textures_delta = full_output.textures_delta;

        let upload_res = renderer
            .sync_native(&self.egui_ctx, &mut self.textures)
            .and_then(|_| renderer.update_textures(&mut self.textures, &textures_delta));
        if upload_res.is_ok() {
            let split = self.page_layers.as_ref().and_then(|_|clipped_primitives.iter().position(|p|
                matches!(&p.primitive,egui::epaint::Primitive::Callback(cb) if cb.callback.is::<PageBoundary>())
            ));
            let (base, overlay) =
                clipped_primitives.split_at(split.unwrap_or(clipped_primitives.len()));
            let render_res = renderer.render(
                &mut self.surface,
                &self.textures,
                base,
                pixels_per_point,
                clear,
            );
            if render_res.is_ok()
                && let Some(layers) = self.page_layers.as_mut()
            {
                let (width, height) = self.surface.size();
                layers.overlay().resize(renderer, width, height)?;
                renderer.render(
                    layers.overlay(),
                    &self.textures,
                    overlay,
                    pixels_per_point,
                    [0.; 4],
                )?;
                if !renderer.device_lost() {
                    layers.overlay().present(renderer)?;
                }
            }
            self.textures.free(&textures_delta.free);
            textures_delta.clear();
            render_res?;
        } else {
            textures_delta.clear();
            upload_res?;
        }

        let work_cpu_us = work_start.elapsed().as_micros() as u64;

        if let Some(path) = capture_before_present
            && !renderer.device_lost()
        {
            self.surface.capture_png(renderer, path)?;
        }

        let present_res = self.surface.present(renderer)?;
        let device_lost = present_res == PresentOutcome::DeviceLost || renderer.device_lost();

        Ok(FrameOutput {
            repaint_delay,
            close_requested,
            cancel_close,
            device_lost,
            work_cpu_us,
        })
    }
}

fn extract_hwnd(window: &Window) -> Result<HWND> {
    let raw = window
        .window_handle()
        .map_err(|e| anyhow!("window_handle failed: {e}"))?
        .as_raw();
    match raw {
        RawWindowHandle::Win32(h) => Ok(HWND(h.hwnd.get() as *mut c_void)),
        _ => Err(anyhow!("expected Win32 RawWindowHandle")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpremultiply_and_attributes_sanity() {
        let attrs = default_window_attributes("Test", 900.0, 640.0);
        assert_eq!(attrs.title, "Test");
        assert!(!attrs.visible);
        assert!(attrs.transparent);
        assert!(!attrs.decorations);
    }
}
