use std::collections::VecDeque;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;
use std::time::Duration;

use egui::{Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions};
use lp_core::config::ThemeProfile;
use lp_core::effects::{
    EffectPalette, EffectParams, IconEffectDefinition, build_draw_ops, parse_effect, rasterize_ops,
    translate_draw_ops,
};
use lp_core::motion::{AnimationMode, duration_ms, easing};
use serde_json::json;

use crate::plugins::{PluginStyleInfo, StyleRenderer};
use crate::widgets::icon_surface::texture_cache_epoch;

const MAX_EFFECT_CACHE_ENTRIES: usize = 64;
const ICON_EFFECT_PADDING_DIP: f32 = 32.0;

#[derive(Clone)]
struct CachedEffectTexture {
    key: u64,
    tex: TextureHandle,
}

#[derive(Clone, Default)]
struct PerContextEffectCache {
    epoch: u64,
    entries: VecDeque<CachedEffectTexture>,
}

fn neumorphic_effect() -> &'static IconEffectDefinition {
    static EFFECT: OnceLock<IconEffectDefinition> = OnceLock::new();
    EFFECT.get_or_init(|| {
        parse_effect(&json!({
            "version": 1,
            "layers": [
                {"kind": "Shadow", "color": "#000000", "opacity": 0.30, "blur": 7, "x": 2, "y": 3},
                {"kind": "Shadow", "color": "#FFFFFF", "opacity": 0.55, "blur": 7, "x": -2, "y": -3}
            ],
            "hover": {"scale": 1.0, "duration": 180},
            "press": {"scale": 1.0, "duration": 100},
            "pulseOpacity": 1.0,
            "pulseDuration": 1600
        }))
        .unwrap_or_default()
    })
}

fn effect_texture_key(
    style: &PluginStyleInfo,
    profile: &ThemeProfile,
    params: EffectParams,
    tex_size_px: (u16, u16),
    ppp: f32,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    style.mode.hash(&mut hasher);
    match style.renderer {
        StyleRenderer::Neumorphic => 1u8.hash(&mut hasher),
        StyleRenderer::Declarative => 2u8.hash(&mut hasher),
    }
    tex_size_px.hash(&mut hasher);
    ((ppp * 100.0).round() as u32).hash(&mut hasher);
    let palette = EffectPalette::from_profile(profile);
    for token in [
        palette.surface,
        palette.accent,
        palette.text,
        palette.background,
    ] {
        for channel in token {
            let q = (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
            q.hash(&mut hasher);
        }
    }
    ((params.strength * 1000.0).round() as i32).hash(&mut hasher);
    ((params.border_scale * 1000.0).round() as i32).hash(&mut hasher);
    if let Some(effect) = &style.effect
        && let Ok(text) = serde_json::to_string(effect)
    {
        text.hash(&mut hasher);
    }
    hasher.finish()
}

fn load_or_render_effect_texture(
    ctx: &egui::Context,
    style: &PluginStyleInfo,
    profile: &ThemeProfile,
    size_dip: (f32, f32),
    ppp: f32,
) -> Option<(TextureHandle, f32)> {
    let params = EffectParams::from_options(profile.icon_effects.get(&style.mode));
    let pad = ICON_EFFECT_PADDING_DIP
        .min(((512.0 - size_dip.0.max(size_dip.1)).max(0.0)) * 0.5)
        .max(0.0);
    let canvas_w = size_dip.0 + pad * 2.0;
    let canvas_h = size_dip.1 + pad * 2.0;
    let tex_w_px = (canvas_w * ppp).round().clamp(1.0, 2048.0) as u16;
    let tex_h_px = (canvas_h * ppp).round().clamp(1.0, 2048.0) as u16;
    let key = effect_texture_key(style, profile, params, (tex_w_px, tex_h_px), ppp);
    let epoch = texture_cache_epoch().load(std::sync::atomic::Ordering::Acquire);
    if let Some(tex) = ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<PerContextEffectCache>(egui::Id::unique(
            "lp_plugin_effect_textures",
        ));
        if cache.epoch != epoch {
            cache.epoch = epoch;
            cache.entries.clear();
        }
        if let Some(idx) = cache.entries.iter().position(|e| e.key == key) {
            let found = cache.entries.remove(idx)?;
            let tex = found.tex.clone();
            cache.entries.push_back(found);
            Some(tex)
        } else {
            None
        }
    }) {
        return Some((tex, pad));
    }
    let effect_owned;
    let effect = match style.renderer {
        StyleRenderer::Neumorphic => neumorphic_effect(),
        StyleRenderer::Declarative => {
            let effect = style.effect.as_ref()?;
            effect_owned = effect.clone();
            &effect_owned
        }
    };
    let palette = EffectPalette::from_profile(profile);
    let mut ops = build_draw_ops(effect, &palette, size_dip, params).ok()?;
    translate_draw_ops(&mut ops, pad, pad);
    let image = rasterize_ops(&ops, canvas_w, canvas_h, ppp).ok()?;
    let color_image = ColorImage::from_rgba_premultiplied(
        [image.width as usize, image.height as usize],
        &image.pixels,
    );
    let tex = ctx.load_texture("lp_plugin_effect", color_image, TextureOptions::LINEAR);
    ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<PerContextEffectCache>(egui::Id::unique(
            "lp_plugin_effect_textures",
        ));
        cache.epoch = epoch;
        if cache.entries.len() >= MAX_EFFECT_CACHE_ENTRIES {
            cache.entries.pop_front();
        }
        cache.entries.push_back(CachedEffectTexture {
            key,
            tex: tex.clone(),
        });
    });
    Some((tex, pad))
}

/// Paints the decorative layer of an enabled plugin icon style underneath the icon artwork.
#[allow(clippy::too_many_arguments)]
pub fn paint_plugin_icon_effect(
    ctx: &egui::Context,
    painter: &egui::Painter,
    rect: Rect,
    style: &PluginStyleInfo,
    profile: &ThemeProfile,
    anim_mode: &str,
    sys_anim: bool,
    opacity: f32,
) {
    if opacity <= 0.004 || rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let ppp = ctx.pixels_per_point().clamp(1.0, 3.0);
    let Some((tex, pad)) =
        load_or_render_effect_texture(ctx, style, profile, (rect.width(), rect.height()), ppp)
    else {
        return;
    };

    let mode = AnimationMode::from(anim_mode);
    let speed = profile
        .icon_effects
        .get(&style.mode)
        .map(|o| o.speed)
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.25, 2.0) as f32)
        .unwrap_or(1.0);
    let motion_on = duration_ms(mode, sys_anim, 1.0) > 0.0;

    let mut scale = 1.0f32;
    let mut rotation = 0.0f32;
    let mut tx = 0.0f32;
    let mut ty = 0.0f32;
    let mut anim_opacity = 1.0f32;

    if motion_on
        && style.renderer == StyleRenderer::Declarative
        && let Some(effect) = &style.effect
    {
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let hovered = pointer.is_some_and(|p| rect.contains(p));
        let pressed = hovered && ctx.input(|i| i.pointer.primary_down());
        let rect_key = (
            (rect.left() * 2.0).round() as i32,
            (rect.top() * 2.0).round() as i32,
        );
        let hover_id = egui::Id::unique(("lp_fx_hover", style.mode.as_str(), rect_key));
        let press_id = egui::Id::unique(("lp_fx_press", style.mode.as_str(), rect_key));
        let hover_time = ((effect.hover.duration as f32) / 1000.0 / speed).max(0.001);
        let press_time = ((effect.press.duration as f32) / 1000.0 / speed).max(0.001);
        let h_raw = ctx.animate_bool_with_time(hover_id, hovered, hover_time);
        let p_raw = ctx.animate_bool_with_time(press_id, pressed, press_time);
        let ease = easing(mode);
        let h = ease.ease(h_raw);
        let p = ease.ease(p_raw);
        if h > 0.0 {
            let m = &effect.hover;
            scale *= 1.0 + (m.scale as f32 - 1.0) * h;
            rotation += m.rotation as f32 * h;
            tx += m.x as f32 * h;
            ty += m.y as f32 * h;
            anim_opacity *= 1.0 + (m.opacity as f32 - 1.0) * h;
        }
        if p > 0.0 {
            let m = &effect.press;
            scale *= 1.0 + (m.scale as f32 - 1.0) * p;
            rotation += m.rotation as f32 * p;
            tx += m.x as f32 * p;
            ty += m.y as f32 * p;
            anim_opacity *= 1.0 + (m.opacity as f32 - 1.0) * p;
        }
        if effect.pulse_opacity < 0.999 {
            let period = ((effect.pulse_duration as f32) / 1000.0 / speed).max(0.1);
            let time = ctx.input(|i| i.time) as f32;
            let phase = (time / period * std::f32::consts::TAU).cos();
            let pulse = effect.pulse_opacity as f32
                + (1.0 - effect.pulse_opacity as f32) * (0.5 + 0.5 * phase);
            anim_opacity *= pulse;
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    let center = rect.center();
    let half_w = (rect.width() * 0.5 + pad) * scale;
    let half_h = (rect.height() * 0.5 + pad) * scale;
    let (sin_r, cos_r) = rotation.to_radians().sin_cos();
    let corners = [
        (-half_w, -half_h, 0.0, 0.0),
        (half_w, -half_h, 1.0, 0.0),
        (half_w, half_h, 1.0, 1.0),
        (-half_w, half_h, 0.0, 1.0),
    ];
    let tint = crate::ui::style::with_opacity(Color32::WHITE, opacity * anim_opacity);
    let mut mesh = egui::Mesh::with_texture(tex.id());
    for (lx, ly, u, v) in corners {
        let rx = lx * cos_r - ly * sin_r + center.x + tx;
        let ry = lx * sin_r + ly * cos_r + center.y + ty;
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(rx, ry),
            uv: Pos2::new(u, v),
            color: tint,
        });
    }
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    painter.add(egui::Shape::mesh(mesh));
}
