use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, unbounded};
use egui::epaint::Vertex;
use egui::{
    Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Shape, TextureHandle, TextureOptions, Vec2,
};
use lp_core::config::ThemeProfile;
use lp_core::i18n::t;
use lp_core::motion::{AnimationMode, duration_ms, easing};
use lp_core::theme::{glass_surface_color, parse_color};
use lp_platform::media::{
    LoadedGif, MediaKind, VideoPlayer, classify_media_path, decode_static_background,
    load_gif_background,
};

use crate::ui::style::{lerp_color, with_opacity};
use crate::widgets::icon_surface::texture_cache_epoch;

enum LayerMedia {
    None,
    Static {
        image: Arc<egui::ColorImage>,
        tex: Option<(u64, TextureHandle)>,
    },
    Gif {
        gif: LoadedGif,
        active_idx: usize,
        stream_seq: u64,
        current_img: Arc<egui::ColorImage>,
        tex: Option<(u64, TextureHandle)>,
    },
    Video {
        player: VideoPlayer,
        frame_seq: u64,
        last_img: Option<Arc<egui::ColorImage>>,
        tex: Option<(u64, TextureHandle)>,
    },
}

impl LayerMedia {
    fn set_paused(&mut self, paused: bool) {
        match self {
            Self::None | Self::Static { .. } => {}
            Self::Gif { gif, .. } => gif.set_paused(paused),
            Self::Video {
                player, last_img, ..
            } => {
                player.set_paused(paused);
                if paused {
                    *last_img = None;
                }
            }
        }
    }

    fn has_media(&self) -> bool {
        !matches!(self, Self::None)
    }

    fn video_player(&self) -> Option<&VideoPlayer> {
        match self {
            Self::Video { player, .. } => Some(player),
            _ => None,
        }
    }

    fn gif_progress(&self) -> Option<u64> {
        match self {
            Self::Gif {
                gif, active_idx, ..
            } => match gif {
                LoadedGif::Cached { .. } => Some(*active_idx as u64),
                LoadedGif::Streaming(p) => Some(p.decoded_frames()),
            },
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct LayerAppearance {
    surface_fill: Color32,
    shade_rgb: Color32,
    dim: f32,
}

impl LayerAppearance {
    fn from_profile(profile: &ThemeProfile) -> Self {
        let win = glass_surface_color(profile);
        let surface_fill = Color32::from_rgba_unmultiplied(win[0], win[1], win[2], win[3]);
        let surf_rgb = parse_color(&profile.surface, "#FFFFFF");
        let shade_rgb = Color32::from_rgb(surf_rgb[0], surf_rgb[1], surf_rgb[2]);
        let dim = if profile.background_dim.is_finite() {
            profile.background_dim.clamp(0.0, 1.0) as f32
        } else {
            0.35
        };
        Self {
            surface_fill,
            shade_rgb,
            dim,
        }
    }

    fn lerp(self, to: Self, k: f32) -> Self {
        let k = k.clamp(0.0, 1.0);
        Self {
            surface_fill: lerp_color(self.surface_fill, to.surface_fill, k),
            shade_rgb: lerp_color(self.shade_rgb, to.shade_rgb, k),
            dim: self.dim + (to.dim - self.dim) * k,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct AppearanceAnim {
    from: LayerAppearance,
    to: LayerAppearance,
    started_at: Instant,
    duration_ms: f32,
    mode: AnimationMode,
}

struct BackgroundLayer {
    media_path: Option<String>,
    media: LayerMedia,
    current_app: LayerAppearance,
    target_app: LayerAppearance,
    app_anim: Option<AppearanceAnim>,
}

impl BackgroundLayer {
    fn new_solid(profile: &ThemeProfile) -> Self {
        let app = LayerAppearance::from_profile(profile);
        Self {
            media_path: None,
            media: LayerMedia::None,
            current_app: app,
            target_app: app,
            app_anim: None,
        }
    }

    fn update_appearance(
        &mut self,
        profile: &ThemeProfile,
        duration_ms_val: f32,
        mode: AnimationMode,
        now: Instant,
    ) {
        let next = LayerAppearance::from_profile(profile);
        if self.target_app == next && (self.app_anim.is_none() || duration_ms_val > 0.) {
            return;
        }
        if duration_ms_val <= 0.0 {
            self.current_app = next;
            self.target_app = next;
            self.app_anim = None;
        } else {
            self.target_app = next;
            self.app_anim = Some(AppearanceAnim {
                from: self.current_app,
                to: next,
                started_at: now,
                duration_ms: duration_ms_val,
                mode,
            });
        }
    }

    fn step_appearance(&mut self, now: Instant) -> bool {
        let Some(anim) = self.app_anim else {
            return false;
        };
        let raw = (now.saturating_duration_since(anim.started_at).as_secs_f32() * 1000.0
            / anim.duration_ms.max(0.001))
        .clamp(0.0, 1.0);
        let k = easing(anim.mode).ease(raw);
        self.current_app = anim.from.lerp(anim.to, k);
        if raw >= 1.0 {
            self.current_app = anim.to;
            self.app_anim = None;
            false
        } else {
            true
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct CrossFadeState {
    started_at: Instant,
    duration_ms: f32,
    mode: AnimationMode,
    progress: f32,
}

enum LoadedPayload {
    Static(egui::ColorImage),
    Gif(LoadedGif),
    Video(VideoPlayer),
}

struct LoadResultMsg {
    revision: u64,
    path: String,
    profile: ThemeProfile,
    duration_ms: f32,
    mode: AnimationMode,
    result: Result<LoadedPayload, String>,
}

/// Two-layer background media controller supporting static UniformToFill images, cached/streaming GIFs,
/// Media Foundation videos, `BackgroundDim` tinting, 280ms category cross-fades, and pause-on-hide.
pub struct BackgroundController {
    active: BackgroundLayer,
    outgoing: Option<BackgroundLayer>,
    cross_fade: Option<CrossFadeState>,
    revision: u64,
    pending_path: Option<String>,
    failed_path: Option<String>,
    rx: Receiver<LoadResultMsg>,
    tx: crossbeam_channel::Sender<LoadResultMsg>,
    paused: bool,
    last_error: Option<String>,
    loading: bool,
}

impl BackgroundController {
    pub fn new(initial_profile: &ThemeProfile) -> Self {
        let (tx, rx) = unbounded();
        Self {
            active: BackgroundLayer::new_solid(initial_profile),
            outgoing: None,
            cross_fade: None,
            revision: 0,
            pending_path: None,
            failed_path: None,
            rx,
            tx,
            paused: false,
            last_error: None,
            loading: false,
        }
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    pub fn is_animating(&self) -> bool {
        self.cross_fade.is_some()
            || self.active.app_anim.is_some()
            || self.outgoing.as_ref().is_some_and(|o| o.app_anim.is_some())
    }

    pub fn active_video_player(&self) -> Option<&VideoPlayer> {
        self.active.media.video_player()
    }

    pub fn active_gif_progress(&self) -> Option<u64> {
        self.active.media.gif_progress()
    }

    pub fn active_media_kind(&self) -> Option<MediaKind> {
        self.active
            .media_path
            .as_deref()
            .map(|p| classify_media_path(Path::new(p)))
    }

    pub fn has_loaded_media(&self) -> bool {
        self.active.media.has_media()
    }

    pub fn take_load_error(&mut self) -> Option<String> {
        self.last_error.take()
    }

    pub fn clear_failed_memory(&mut self) {
        self.failed_path = None;
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        self.active.media.set_paused(paused);
        if paused {
            // Drop any mid-flight outgoing layer immediately when hiding so resources free at once.
            self.outgoing = None;
            self.cross_fade = None;
        } else if let Some(out) = &mut self.outgoing {
            out.media.set_paused(false);
        }
    }

    /// Synchronizes target `ThemeProfile`. Same video/GIF path adjusting colors or dimming
    /// updates appearance in place without reloading or restarting playback.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_profile(
        &mut self,
        ctx: &egui::Context,
        profile: &ThemeProfile,
        target_px: (u32, u32),
        anim_mode_str: &str,
        sys_anim: bool,
        base_duration_ms: f32,
        now: Instant,
    ) {
        self.poll_completed_loads(now);
        if let Some(view) = self
            .active_video_player()
            .and_then(VideoPlayer::native_view)
            && unsafe { view.GetDevice() }.ok() != lp_render::video_device(ctx)
        {
            let paused = self.paused;
            *self = Self::new(profile);
            self.paused = paused;
        }

        let mode = AnimationMode::from(anim_mode_str);
        let dur = duration_ms(mode, sys_anim, base_duration_ms);
        let desired_path: Option<&str> = if profile.material == "Frosted" {
            None
        } else {
            profile
                .background_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };

        if desired_path != self.failed_path.as_deref() {
            self.failed_path = None;
        }

        // Fast path 1: already loading this exact media file -> keep loading.
        if let Some(dp) = desired_path
            && self.pending_path.as_deref() == Some(dp)
        {
            return;
        }

        // Fast path 2: active layer already holds this exact media path (or known failed fallback) -> update tint/dim only!
        let same_as_active = self.active.media_path.as_deref() == desired_path
            || (desired_path.is_some() && self.failed_path.as_deref() == desired_path);
        if same_as_active && self.pending_path.is_none() {
            self.active.update_appearance(profile, dur, mode, now);
            return;
        }

        // Switching to no background (or Frosted glass): cancel pending loads and cross-fade immediately.
        let Some(path_str) = desired_path else {
            self.revision = self.revision.wrapping_add(1);
            self.pending_path = None;
            self.loading = false;
            let next_layer = BackgroundLayer::new_solid(profile);
            self.promote_next_layer(next_layer, dur, mode, now);
            return;
        };

        // Spawn non-blocking background decode for the new static image / GIF / video.
        self.revision = self.revision.wrapping_add(1);
        let rev = self.revision;
        let path_owned = path_str.to_string();
        self.pending_path = Some(path_owned.clone());
        self.loading = true;

        let tx = self.tx.clone();
        let ctx_done = ctx.clone();
        let ctx_frame = ctx.clone();
        let device = lp_render::video_device(ctx);
        let profile_snap = profile.clone();
        let start_paused = self.paused;
        let tw = target_px.0.clamp(64, 2560);
        let th = target_px.1.clamp(64, 1600);

        let _ = std::thread::Builder::new()
            .name("lp-bg-load".to_string())
            .spawn(move || {
                let p = PathBuf::from(&path_owned);
                let wake_cb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                    ctx_frame.request_repaint();
                });
                let load_res = if !p.is_file() {
                    Err("missing file".to_string())
                } else {
                    match classify_media_path(&p) {
                        MediaKind::StaticImage => decode_static_background(&p, tw, th)
                            .map(LoadedPayload::Static)
                            .map_err(|e| e.to_string()),
                        MediaKind::AnimatedGif => {
                            load_gif_background(&p, tw, th, start_paused, wake_cb)
                                .map(LoadedPayload::Gif)
                                .map_err(|e| e.to_string())
                        }
                        MediaKind::Video => VideoPlayer::open_with_device(
                            p,
                            (tw, th),
                            start_paused,
                            wake_cb,
                            device,
                        )
                        .map(LoadedPayload::Video)
                        .map_err(|e| e.to_string()),
                    }
                };
                let _ = tx.send(LoadResultMsg {
                    revision: rev,
                    path: path_owned,
                    profile: profile_snap,
                    duration_ms: dur,
                    mode,
                    result: load_res,
                });
                ctx_done.request_repaint();
            });
    }

    fn poll_completed_loads(&mut self, now: Instant) {
        let msgs: Vec<LoadResultMsg> = self.rx.try_iter().collect();
        for msg in msgs {
            if msg.revision != self.revision {
                // Outdated load superseded by a newer category/theme selection; drop cleanly.
                continue;
            }
            self.pending_path = None;
            self.loading = false;

            match msg.result {
                Ok(payload) => {
                    self.failed_path = None;
                    let mut media = match payload {
                        LoadedPayload::Static(img) => LayerMedia::Static {
                            image: Arc::new(img),
                            tex: None,
                        },
                        LoadedPayload::Gif(gif) => {
                            let initial = match &gif {
                                LoadedGif::Cached { frames, .. } => Arc::clone(&frames[0]),
                                LoadedGif::Streaming(player) => {
                                    let mut seq = 0;
                                    player.latest_frame(&mut seq).unwrap_or_else(|| {
                                        Arc::new(egui::ColorImage::filled(
                                            [4, 4],
                                            Color32::TRANSPARENT,
                                        ))
                                    })
                                }
                            };
                            LayerMedia::Gif {
                                gif,
                                active_idx: 0,
                                stream_seq: 1,
                                current_img: initial,
                                tex: None,
                            }
                        }
                        LoadedPayload::Video(player) => LayerMedia::Video {
                            player,
                            frame_seq: 0,
                            last_img: None,
                            tex: None,
                        },
                    };
                    media.set_paused(self.paused);
                    let app = LayerAppearance::from_profile(&msg.profile);
                    let next_layer = BackgroundLayer {
                        media_path: Some(msg.path),
                        media,
                        current_app: app,
                        target_app: app,
                        app_anim: None,
                    };
                    self.promote_next_layer(next_layer, msg.duration_ms, msg.mode, now);
                }
                Err(_) => {
                    self.failed_path = Some(msg.path);
                    self.last_error = Some(
                        t("背景无法加载，已使用主题底色。请重新选择素材或更换视频编码。")
                            .to_string(),
                    );
                    let mut fallback = msg.profile.clone();
                    fallback.background_path = None;
                    let next_layer = BackgroundLayer::new_solid(&fallback);
                    self.promote_next_layer(next_layer, msg.duration_ms, msg.mode, now);
                }
            }
        }
    }

    fn promote_next_layer(
        &mut self,
        next: BackgroundLayer,
        dur_ms: f32,
        mode: AnimationMode,
        now: Instant,
    ) {
        let prev = std::mem::replace(&mut self.active, next);
        if dur_ms <= 0.0 || self.paused {
            self.outgoing = None;
            self.cross_fade = None;
        } else {
            self.outgoing = Some(prev);
            self.cross_fade = Some(CrossFadeState {
                started_at: now,
                duration_ms: dur_ms,
                mode,
                progress: 0.0,
            });
        }
    }

    /// Steps animations, updates dynamic GIF/video textures, schedules next GIF frame repaint if visible,
    /// and renders the rounded background card surface + media + `BackgroundDim` overlay.
    pub fn paint(
        &mut self,
        ctx: &egui::Context,
        painter: &Painter,
        rect: Rect,
        corner_radius: f32,
        card_opacity: f32,
        now: Instant,
    ) {
        self.poll_completed_loads(now);

        let mut need_anim_repaint = self.active.step_appearance(now);
        if let Some(out) = &mut self.outgoing {
            need_anim_repaint |= out.step_appearance(now);
        }

        let fade_t = if let Some(cf) = &mut self.cross_fade {
            let raw = (now.saturating_duration_since(cf.started_at).as_secs_f32() * 1000.0
                / cf.duration_ms.max(0.001))
            .clamp(0.0, 1.0);
            cf.progress = easing(cf.mode).ease(raw);
            if raw >= 1.0 {
                let done = 1.0;
                self.cross_fade = None;
                self.outgoing = None;
                done
            } else {
                need_anim_repaint = true;
                cf.progress
            }
        } else {
            1.0
        };

        if let Some(out) = &mut self.outgoing {
            paint_single_layer(
                ctx,
                painter,
                out,
                rect,
                corner_radius,
                card_opacity * (1.0 - fade_t * 0.15).clamp(0.0, 1.0),
                self.paused,
                now,
            );
        }

        paint_single_layer(
            ctx,
            painter,
            &mut self.active,
            rect,
            corner_radius,
            card_opacity * fade_t,
            self.paused,
            now,
        );

        if need_anim_repaint && !self.paused {
            ctx.request_repaint();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_single_layer(
    ctx: &egui::Context,
    painter: &Painter,
    layer: &mut BackgroundLayer,
    rect: Rect,
    corner_radius: f32,
    opacity: f32,
    paused: bool,
    now: Instant,
) {
    if opacity <= 0.003 || rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let radius_u8 = corner_radius.round().clamp(0.0, 255.0) as u8;
    let cur_epoch = texture_cache_epoch().load(Ordering::Acquire);

    // 1. Base window/card surface tint (`GlassSurfaceColor`)
    painter.rect_filled(
        rect,
        CornerRadius::same(radius_u8),
        with_opacity(layer.current_app.surface_fill, opacity),
    );

    // 2. Media texture (Static / GIF / Video) + BackgroundDim overlay
    let mut native = None;
    let active_tex: Option<TextureHandle> = match &mut layer.media {
        LayerMedia::None => None,
        LayerMedia::Static { image, tex } => {
            if tex.as_ref().is_none_or(|(ep, _)| *ep != cur_epoch) {
                let handle =
                    ctx.load_texture("lp_bg_static", Arc::clone(image), TextureOptions::LINEAR);
                *tex = Some((cur_epoch, handle));
            }
            tex.as_ref().map(|(_, h)| h.clone())
        }
        LayerMedia::Gif {
            gif,
            active_idx,
            stream_seq,
            current_img,
            tex,
        } => {
            let mut updated = false;
            match gif {
                LoadedGif::Cached { frames, scheduler } => {
                    if !paused {
                        let (next_idx, next_delay) = scheduler.tick(now);
                        if next_idx != *active_idx
                            && let Some(f) = frames.get(next_idx)
                        {
                            *active_idx = next_idx;
                            *current_img = Arc::clone(f);
                            updated = true;
                        }
                        if next_delay < Duration::MAX {
                            ctx.request_repaint_after(next_delay);
                        }
                    }
                }
                LoadedGif::Streaming(player) => {
                    if let Some(frame_img) = player.latest_frame(stream_seq) {
                        *current_img = frame_img;
                        updated = true;
                    }
                }
            }
            if tex.as_ref().is_none_or(|(ep, _)| *ep != cur_epoch) {
                let handle =
                    ctx.load_texture("lp_bg_gif", Arc::clone(current_img), TextureOptions::LINEAR);
                *tex = Some((cur_epoch, handle));
            } else if updated && let Some((_, handle)) = tex.as_mut() {
                handle.set(Arc::clone(current_img), TextureOptions::LINEAR);
            }
            tex.as_ref().map(|(_, h)| h.clone())
        }
        LayerMedia::Video {
            player,
            frame_seq,
            last_img,
            tex,
        } => {
            if let Some(view) = player.native_view() {
                let (w, h) = player.resolution();
                native = Some((
                    lp_render::register_native_texture(ctx, view),
                    Vec2::new(w as f32, h as f32),
                ));
            } else if let Some(new_frame) = player.take_latest_frame(frame_seq) {
                let arc_img = Arc::new(new_frame);
                *last_img = Some(Arc::clone(&arc_img));
                if let Some((ep, handle)) = tex.as_mut()
                    && *ep == cur_epoch
                {
                    handle.set(arc_img, TextureOptions::LINEAR);
                } else {
                    let handle = ctx.load_texture("lp_bg_video", arc_img, TextureOptions::LINEAR);
                    *tex = Some((cur_epoch, handle));
                }
            } else if tex.as_ref().is_none_or(|(ep, _)| *ep != cur_epoch)
                && let Some(prev_img) = last_img
            {
                let handle =
                    ctx.load_texture("lp_bg_video", Arc::clone(prev_img), TextureOptions::LINEAR);
                *tex = Some((cur_epoch, handle));
            }
            tex.as_ref().map(|(_, h)| h.clone())
        }
    };

    if let Some((id, tex_sz)) = native.or_else(|| active_tex.map(|t| (t.id(), t.resolution_vec2())))
    {
        if tex_sz.x > 0.0 && tex_sz.y > 0.0 {
            let uv_rect = compute_uniform_to_fill_uv(tex_sz, rect.size());
            paint_rounded_textured_rect(
                painter,
                rect,
                corner_radius,
                id,
                uv_rect,
                with_opacity(Color32::WHITE, opacity),
            );
        }

        // BackgroundDim shade overlay (`Surface` color at `BackgroundDim` opacity)
        let shade_alpha = (layer.current_app.dim * opacity).clamp(0.0, 1.0);
        if shade_alpha > 0.004 {
            painter.rect_filled(
                rect,
                CornerRadius::same(radius_u8),
                with_opacity(layer.current_app.shade_rgb, shade_alpha),
            );
        }
    }
}

/// Computes `UniformToFill` UV coordinates (`[0..1]`) so the texture covers `rect_size`
/// with centered cropping and zero aspect-ratio distortion even while resizing the window.
pub fn compute_uniform_to_fill_uv(tex_size: Vec2, rect_size: Vec2) -> Rect {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 || rect_size.x <= 0.0 || rect_size.y <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    }
    let tex_aspect = tex_size.x / tex_size.y;
    let rect_aspect = rect_size.x / rect_size.y;
    if (tex_aspect - rect_aspect).abs() < 1e-4 {
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
    } else if tex_aspect > rect_aspect {
        // Texture is wider than viewport: crop left/right in UV space
        let keep_u = (rect_aspect / tex_aspect).clamp(0.01, 1.0);
        let pad_u = (1.0 - keep_u) * 0.5;
        Rect::from_min_max(Pos2::new(pad_u, 0.0), Pos2::new(1.0 - pad_u, 1.0))
    } else {
        // Texture is taller than viewport: crop top/bottom in UV space
        let keep_v = (tex_aspect / rect_aspect).clamp(0.01, 1.0);
        let pad_v = (1.0 - keep_v) * 0.5;
        Rect::from_min_max(Pos2::new(0.0, pad_v), Pos2::new(1.0, 1.0 - pad_v))
    }
}

/// Draws a rounded rectangle textured with `tex_id` and a 1px anti-aliased feather edge
/// so images/videos never leak sharp square corners outside transparent DirectComposition cards.
pub fn paint_rounded_textured_rect(
    painter: &Painter,
    rect: Rect,
    corner_radius: f32,
    tex_id: egui::TextureId,
    uv_rect: Rect,
    tint: Color32,
) {
    let w = rect.width();
    let h = rect.height();
    if w <= 1.0 || h <= 1.0 || tint.a() == 0 {
        return;
    }
    let r = corner_radius.clamp(0.0, w.min(h) * 0.5);
    if r < 0.5 {
        painter.image(tex_id, rect, uv_rect, tint);
        return;
    }

    const ARC_STEPS: usize = 8;
    const PERIM: usize = ARC_STEPS * 4;

    let corners = [
        // Top-right (-PI/2 .. 0)
        (
            Pos2::new(rect.right() - r, rect.top() + r),
            -std::f32::consts::FRAC_PI_2,
        ),
        // Bottom-right (0 .. PI/2)
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        // Bottom-left (PI/2 .. PI)
        (
            Pos2::new(rect.left() + r, rect.bottom() - r),
            std::f32::consts::FRAC_PI_2,
        ),
        // Top-left (PI .. 3*PI/2)
        (
            Pos2::new(rect.left() + r, rect.top() + r),
            std::f32::consts::PI,
        ),
    ];

    let uv_at = |p: Pos2| -> Pos2 {
        let tx = ((p.x - rect.left()) / w).clamp(0.0, 1.0);
        let ty = ((p.y - rect.top()) / h).clamp(0.0, 1.0);
        Pos2::new(
            uv_rect.left() + tx * uv_rect.width(),
            uv_rect.top() + ty * uv_rect.height(),
        )
    };

    let mut mesh = Mesh::with_texture(tex_id);
    mesh.vertices.reserve(1 + PERIM * 2);
    mesh.indices.reserve(PERIM * 9);

    let center = rect.center();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: uv_at(center),
        color: tint,
    });

    for (cc, start_ang) in corners {
        for s in 0..ARC_STEPS {
            let t = (s as f32) / ((ARC_STEPS - 1) as f32);
            let ang = start_ang + t * std::f32::consts::FRAC_PI_2;
            let normal = Vec2::new(ang.cos(), ang.sin());
            let p_in = cc + normal * (r - 0.5).max(0.0);
            let p_out = cc + normal * (r + 0.5);
            mesh.vertices.push(Vertex {
                pos: p_in,
                uv: uv_at(p_in),
                color: tint,
            });
            mesh.vertices.push(Vertex {
                pos: p_out,
                uv: uv_at(p_out),
                color: Color32::TRANSPARENT,
            });
        }
    }

    let n = PERIM as u32;
    for i in 0..n {
        let next = (i + 1) % n;
        let in0 = 1 + i * 2;
        let out0 = in0 + 1;
        let in1 = 1 + next * 2;
        let out1 = in1 + 1;

        mesh.add_triangle(0, in0, in1);
        mesh.add_triangle(in0, out0, in1);
        mesh.add_triangle(in1, out0, out1);
    }

    painter.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frosted_tint_tracks_depth_and_settles_under_repeated_sync() {
        let mut profile = ThemeProfile {
            material: "Frosted".into(),
            surface: "#FFFFFF".into(),
            glass_color_depth: 1.,
            ..Default::default()
        };
        let mut layer = BackgroundLayer::new_solid(&profile);
        let start = Instant::now();
        profile.glass_color_depth = 0.;
        for elapsed in [0, 60, 120, 180, 240, 300] {
            let now = start + std::time::Duration::from_millis(elapsed);
            layer.update_appearance(&profile, 280., AnimationMode::Balanced, now);
            layer.step_appearance(now);
            let fill = layer.current_app.surface_fill;
            // White must remain premultiplied exactly once throughout the transition.
            assert_eq!(fill.a(), fill.r());
            if elapsed == 120 {
                assert!((2..255).contains(&fill.a()));
            }
        }
        assert!(layer.app_anim.is_none());
        assert_eq!(layer.current_app.surface_fill.a(), 1);
        profile.glass_color_depth = 0.7;
        layer.update_appearance(&profile, 0., AnimationMode::Off, start);
        assert_eq!(layer.current_app.surface_fill.a(), 179);
    }
}
