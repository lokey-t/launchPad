use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions,
};
use lp_core::config::ThemeProfile;
use lp_core::theme::{parse_color, shadow_drop_offset, visible_icon_border_mode};

use crate::plugins::{active_render_context, style_for_mode};
use crate::widgets::plugin_effect::paint_plugin_icon_effect;

use crate::ui::style::with_opacity;

const MAX_SHADOW_CACHE_ENTRIES: usize = 36;

static TEXTURE_CACHE_EPOCH: AtomicU64 = AtomicU64::new(1);

pub fn texture_cache_epoch() -> &'static AtomicU64 {
    &TEXTURE_CACHE_EPOCH
}

/// Bumps the global texture epoch after D3D11 device recovery so per-`egui::Context`
/// cached shadow and preview textures are cleanly re-uploaded.
pub fn invalidate_all_widget_texture_caches() {
    TEXTURE_CACHE_EPOCH.fetch_add(1, Ordering::AcqRel);
}

#[derive(Debug, Clone, Copy)]
pub struct IconSurfaceParams<'a> {
    pub profile: &'a ThemeProfile,
    pub item_bg: Option<&'a str>,
    pub item_opacity: Option<f64>,
    pub corner_radius: f32,
    pub opacity: f32,
    /// Scale factor (`1.0` for normal tiles, `< 1.0` for miniature 2×2 folder thumbnails).
    pub stroke_scale: f32,
}

impl<'a> IconSurfaceParams<'a> {
    pub fn for_theme(profile: &'a ThemeProfile, corner_radius: f32, opacity: f32) -> Self {
        Self {
            profile,
            item_bg: None,
            item_opacity: None,
            corner_radius,
            opacity,
            stroke_scale: 1.0,
        }
    }

    pub fn for_item(
        profile: &'a ThemeProfile,
        item_bg: Option<&'a str>,
        item_opacity: Option<f64>,
        corner_radius: f32,
        opacity: f32,
    ) -> Self {
        Self {
            profile,
            item_bg,
            item_opacity,
            corner_radius,
            opacity,
            stroke_scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ShadowCacheKey {
    box_w_px: u16,
    box_h_px: u16,
    radius_px: u16,
    dx_q: i16,
    dy_q: i16,
    strength_q: u16,
    blur_px_q: u16,
    hollow_interior: bool,
}

#[derive(Clone)]
struct CachedShadowEntry {
    key: ShadowCacheKey,
    pad_px: f32,
    tex: TextureHandle,
}

#[derive(Clone, Default)]
struct PerContextShadowCache {
    epoch: u64,
    entries: VecDeque<CachedShadowEntry>,
}

/// Renders the unified `IconSurface` (cached multi-layer drop shadow, icon background fill with
/// item-level override support, and non-inset outside line border) matching C# `Controls/IconSurface.cs`.
pub fn paint_icon_surface(
    ctx: &egui::Context,
    painter: &Painter,
    rect: Rect,
    params: &IconSurfaceParams<'_>,
) {
    let opacity = params.opacity.clamp(0.0, 1.0);
    if opacity <= 0.004 || rect.width() <= 1.5 || rect.height() <= 1.5 {
        return;
    }

    let profile = params.profile;
    let render_ctx = active_render_context(ctx);
    let mode =
        visible_icon_border_mode(profile, |m| style_for_mode(&render_ctx.styles, m).is_some());
    let radius = params
        .corner_radius
        .clamp(0.0, rect.width().min(rect.height()) * 0.5);
    let radius_u8 = radius.round().clamp(0.0, 255.0) as u8;
    let stroke_scale = params.stroke_scale.clamp(0.25, 2.0);

    let bg_hex = params.item_bg.unwrap_or(&profile.icon_background);
    let raw_bg_opacity = params.item_opacity.unwrap_or(profile.icon_opacity);
    let bg_opacity = if raw_bg_opacity.is_finite() {
        (raw_bg_opacity.clamp(0.0, 1.0)) as f32
    } else {
        0.0
    };

    // 1. Multi-layer soft rounded-rect shadow (cached per `(size, params)` as a GPU texture).
    if mode == "Shadow" {
        let strength = if profile.icon_shadow_strength.is_finite() {
            profile.icon_shadow_strength.clamp(0.0, 1.0) as f32
        } else {
            0.3
        };
        if strength > 0.005 {
            let (raw_dx, raw_dy) =
                shadow_drop_offset(profile.icon_shadow_direction, profile.icon_shadow_depth);
            let dx_dip = raw_dx * stroke_scale;
            let dy_dip = raw_dy * stroke_scale;
            let blur_dip = 5.2 * stroke_scale;
            paint_cached_shadow(
                ctx,
                painter,
                rect,
                radius,
                dx_dip,
                dy_dip,
                blur_dip,
                strength,
                bg_opacity < 0.06,
                opacity,
            );
        }
    }

    // 2. Icon background fill (item override or theme fallback).
    if bg_opacity > 0.004 {
        let rgba = parse_color(bg_hex, "#FFFFFF");
        let fill_alpha = (bg_opacity * opacity * 255.0).round().clamp(0.0, 255.0) as u8;
        if fill_alpha > 0 {
            let fill = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], fill_alpha);
            painter.rect_filled(rect, CornerRadius::same(radius_u8), fill);
        }
    }

    // 3. Plugin icon style decoration (under the icon artwork), or built-in line border.
    if let Some(plugin_style) = style_for_mode(&render_ctx.styles, mode) {
        paint_plugin_icon_effect(
            ctx,
            painter,
            rect,
            plugin_style,
            profile,
            &render_ctx.anim_mode,
            render_ctx.sys_anim,
            opacity,
        );
    } else if mode == "Line" {
        let raw_w = if profile.icon_border_width.is_finite() {
            profile.icon_border_width.clamp(0.0, 8.0) as f32
        } else {
            1.0
        };
        let line_w = raw_w * stroke_scale;
        if line_w > 0.05 {
            let rgba = parse_color(&profile.icon_border_color, "#FFFFFF");
            let border_col = with_opacity(Color32::from_rgb(rgba[0], rgba[1], rgba[2]), opacity);
            painter.rect_stroke(
                rect,
                CornerRadius::same(radius_u8),
                Stroke::new(line_w, border_col),
                StrokeKind::Outside,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_cached_shadow(
    ctx: &egui::Context,
    painter: &Painter,
    rect: Rect,
    radius_dip: f32,
    dx_dip: f32,
    dy_dip: f32,
    blur_dip: f32,
    strength: f32,
    hollow_interior: bool,
    opacity: f32,
) {
    let ppp = ctx.pixels_per_point().clamp(1.0, 3.0);
    // Cap rasterization resolution at 160px on the longer side for fast generation & compact VRAM.
    let max_px_dim = (rect.width().max(rect.height()) * ppp).max(1.0);
    let tex_scale = if max_px_dim > 160.0 {
        ppp * (160.0 / max_px_dim)
    } else {
        ppp
    };

    let box_w_px = (rect.width() * tex_scale).round().clamp(4.0, 256.0) as u16;
    let box_h_px = (rect.height() * tex_scale).round().clamp(4.0, 256.0) as u16;
    let radius_px = (radius_dip * tex_scale)
        .round()
        .clamp(0.0, f32::from(box_w_px.min(box_h_px)) * 0.5) as u16;
    let dx_px = dx_dip * tex_scale;
    let dy_px = dy_dip * tex_scale;
    let blur_px = (blur_dip * tex_scale).max(1.0);

    let key = ShadowCacheKey {
        box_w_px,
        box_h_px,
        radius_px,
        dx_q: (dx_px * 4.0).round().clamp(-2048.0, 2048.0) as i16,
        dy_q: (dy_px * 4.0).round().clamp(-2048.0, 2048.0) as i16,
        strength_q: (strength * 250.0).round().clamp(0.0, 250.0) as u16,
        blur_px_q: (blur_px * 4.0).round().clamp(4.0, 1024.0) as u16,
        hollow_interior,
    };

    let cur_epoch = TEXTURE_CACHE_EPOCH.load(Ordering::Acquire);
    let cache_id = egui::Id::NULL;

    let hit = ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<PerContextShadowCache>(cache_id);
        if cache.epoch != cur_epoch {
            cache.epoch = cur_epoch;
            cache.entries.clear();
        }
        if let Some(idx) = cache.entries.iter().position(|e| e.key == key) {
            let found = cache.entries.remove(idx).expect("checked index");
            cache.entries.push_back(found.clone());
            Some((found.tex, found.pad_px))
        } else {
            None
        }
    });

    let (tex, pad_px) = match hit {
        Some(pair) => pair,
        None => {
            let (image, pad_px) = rasterize_layered_shadow(key);
            let tex = ctx.load_texture("lp_icon_shadow", Arc::new(image), TextureOptions::LINEAR);
            ctx.data_mut(|d| {
                let cache = d.get_temp_mut_or_default::<PerContextShadowCache>(cache_id);
                cache.epoch = cur_epoch;
                if cache.entries.len() >= MAX_SHADOW_CACHE_ENTRIES {
                    cache.entries.pop_front();
                }
                cache.entries.push_back(CachedShadowEntry {
                    key,
                    pad_px,
                    tex: tex.clone(),
                });
            });
            (tex, pad_px)
        }
    };

    let pad_dip = pad_px / tex_scale;
    let draw_rect = rect.expand(pad_dip);
    painter.image(
        tex.id(),
        draw_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        with_opacity(Color32::WHITE, opacity),
    );
}

/// Approximates WPF `DropShadowEffect` by accumulating 12 concentric rounded-rectangle layers
/// around `(cx + dx, cy + dy)` into a reusable alpha texture.
fn rasterize_layered_shadow(key: ShadowCacheKey) -> (egui::ColorImage, f32) {
    let bw = f32::from(key.box_w_px);
    let bh = f32::from(key.box_h_px);
    let r = f32::from(key.radius_px);
    let dx = f32::from(key.dx_q) * 0.25;
    let dy = f32::from(key.dy_q) * 0.25;
    let strength = f32::from(key.strength_q) / 250.0;
    let blur = f32::from(key.blur_px_q) * 0.25;

    let max_shift = dx.abs().max(dy.abs());
    let pad = (blur * 2.4 + max_shift + 2.0).ceil();
    let tw = (bw + pad * 2.0).round().max(8.0) as usize;
    let th = (bh + pad * 2.0).round().max(8.0) as usize;

    let box_cx = pad + bw * 0.5;
    let box_cy = pad + bh * 0.5;
    let shad_cx = box_cx + dx;
    let shad_cy = box_cy + dy;
    let half_w = bw * 0.5;
    let half_h = bh * 0.5;

    // 12 concentric rounded-rect thresholds spanning [-1.35 * blur .. +2.10 * blur]
    const LAYERS: [(f32, f32); 12] = [
        (-1.35, 0.055),
        (-1.00, 0.080),
        (-0.70, 0.105),
        (-0.40, 0.125),
        (-0.15, 0.140),
        (0.10, 0.135),
        (0.38, 0.115),
        (0.68, 0.090),
        (1.00, 0.068),
        (1.34, 0.045),
        (1.70, 0.027),
        (2.10, 0.015),
    ];

    let mut rgba = vec![0u8; tw * th * 4];
    for py in 0..th {
        let y = py as f32 + 0.5;
        for px in 0..tw {
            let x = px as f32 + 0.5;
            let d = sdf_rounded_box(x - shad_cx, y - shad_cy, half_w, half_h, r);
            let mut cov = 0.0f32;
            if d <= blur * 2.3 {
                for &(k, weight) in &LAYERS {
                    let edge = k * blur;
                    // 1px smooth anti-aliased edge per rounded-rect layer
                    let layer_cov = (0.5 - (d - edge) * 0.5).clamp(0.0, 1.0);
                    cov += layer_cov * weight;
                }
            }
            if cov > 0.001 {
                if key.hollow_interior {
                    let d_self = sdf_rounded_box(
                        x - box_cx,
                        y - box_cy,
                        (half_w - 1.5).max(1.0),
                        (half_h - 1.5).max(1.0),
                        (r - 1.0).max(0.5),
                    );
                    if d_self < 0.0 {
                        let keep = (1.0 + d_self / 3.5).clamp(0.14, 1.0);
                        cov *= keep;
                    }
                }
                let a = (cov * strength * 255.0).round().clamp(0.0, 255.0) as u8;
                let idx = (py * tw + px) * 4;
                rgba[idx + 3] = a;
            }
        }
    }

    (
        egui::ColorImage::from_rgba_unmultiplied([tw, th], &rgba),
        pad,
    )
}

#[inline]
fn sdf_rounded_box(dx: f32, dy: f32, half_w: f32, half_h: f32, radius: f32) -> f32 {
    let r = radius.min(half_w).min(half_h).max(0.0);
    let qx = dx.abs() - (half_w - r);
    let qy = dy.abs() - (half_h - r);
    let out_d = qx.max(0.0).hypot(qy.max(0.0));
    let in_d = qx.max(qy).min(0.0);
    out_d + in_d - r
}
