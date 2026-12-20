use serde::Serialize;
use serde_json::Value;
use tiny_skia::{
    FillRule, LineCap, LineJoin, LinearGradient, Paint as SkPaint, Path as SkPath, PathBuilder,
    Pixmap, Point, Rect as SkRect, SpreadMode, Stroke as SkStroke, Transform,
};

use crate::config::ThemeProfile;
use crate::theme::try_parse_rgb_hex;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct EffectError(pub String);

fn err<T>(msg: &str) -> Result<T, EffectError> {
    Err(EffectError(msg.to_string()))
}

/// Resolved theme colors used by declarative icon effects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectPalette {
    pub surface: [f32; 4],
    pub accent: [f32; 4],
    pub text: [f32; 4],
    pub background: [f32; 4],
}

fn hex_rgba(value: &str, fallback: [u8; 4]) -> [f32; 4] {
    let trimmed = value.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    let parse_byte = |s: &str| u8::from_str_radix(s, 16).ok();
    let rgba = match hex.len() {
        3 => try_parse_rgb_hex(hex).map(|rgb| [rgb[0], rgb[1], rgb[2], 255]),
        6 => try_parse_rgb_hex(hex).map(|rgb| [rgb[0], rgb[1], rgb[2], 255]),
        8 => {
            // WPF / C# `#AARRGGBB` ordering.
            parse_byte(&hex[0..2])
                .zip(parse_byte(&hex[2..4]))
                .zip(parse_byte(&hex[4..6]))
                .zip(parse_byte(&hex[6..8]))
                .map(|(((a, r), g), b)| [r, g, b, a])
        }
        _ => None,
    };
    let c = rgba.unwrap_or(fallback);
    [
        f32::from(c[0]) / 255.0,
        f32::from(c[1]) / 255.0,
        f32::from(c[2]) / 255.0,
        f32::from(c[3]) / 255.0,
    ]
}

impl EffectPalette {
    pub fn from_profile(profile: &ThemeProfile) -> Self {
        let bg_opacity = if profile.icon_opacity.is_finite() {
            profile.icon_opacity.clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let mut background = hex_rgba(&profile.icon_background, [255, 255, 255, 255]);
        background[3] *= bg_opacity;
        Self {
            surface: hex_rgba(&profile.surface, [255, 255, 255, 255]),
            accent: hex_rgba(&profile.accent, [255, 255, 255, 255]),
            text: hex_rgba(&profile.text, [255, 255, 255, 255]),
            background,
        }
    }

    fn resolve_token(&self, token: &str) -> [f32; 4] {
        match token {
            "$surface" => self.surface,
            "$accent" => self.accent,
            "$text" => self.text,
            "$background" => self.background,
            other => hex_rgba(other, [255, 255, 255, 255]),
        }
    }
}

fn is_valid_effect_color(c: &str) -> bool {
    if matches!(c, "$surface" | "$accent" | "$text" | "$background") {
        return true;
    }
    let Some(hex) = c.strip_prefix('#') else {
        return false;
    };
    (hex.len() == 6 || hex.len() == 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IconEffectStop {
    pub color: String,
    pub offset: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IconEffectLayer {
    pub kind: String,
    pub shape: String,
    pub color: String,
    pub gradient: Vec<IconEffectStop>,
    pub angle: f64,
    pub opacity: f64,
    pub width: f64,
    pub blur: f64,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub spacing: f64,
}

impl Default for IconEffectLayer {
    fn default() -> Self {
        Self {
            kind: "Fill".to_string(),
            shape: "RoundedRectangle".to_string(),
            color: "$accent".to_string(),
            gradient: Vec::new(),
            angle: 45.0,
            opacity: 1.0,
            width: 1.0,
            blur: 6.0,
            x: 0.0,
            y: 0.0,
            radius: 0.2,
            spacing: 6.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IconEffectMotion {
    pub duration: f64,
    pub scale: f64,
    pub rotation: f64,
    pub x: f64,
    pub y: f64,
    pub opacity: f64,
}

impl Default for IconEffectMotion {
    fn default() -> Self {
        Self {
            duration: 180.0,
            scale: 1.0,
            rotation: 0.0,
            x: 0.0,
            y: 0.0,
            opacity: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IconEffectDefinition {
    pub version: i32,
    pub layers: Vec<IconEffectLayer>,
    pub hover: IconEffectMotion,
    pub press: IconEffectMotion,
    pub pulse_opacity: f64,
    pub pulse_duration: f64,
}

impl Default for IconEffectDefinition {
    fn default() -> Self {
        Self {
            version: 1,
            layers: Vec::new(),
            hover: IconEffectMotion::default(),
            press: IconEffectMotion::default(),
            pulse_opacity: 1.0,
            pulse_duration: 1600.0,
        }
    }
}

fn lookup<'a>(map: &'a serde_json::Map<String, Value>, camel: &str) -> Option<&'a Value> {
    // v2 uses camelCase; v1 uses PascalCase. Accept both (first letter case-insensitive).
    for (k, v) in map {
        if k.eq_ignore_ascii_case(camel) {
            return Some(v);
        }
    }
    None
}

fn num_or(map: &serde_json::Map<String, Value>, camel: &str, fallback: f64) -> f64 {
    match lookup(map, camel) {
        None | Some(Value::Null) => fallback,
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(_) => f64::NAN,
    }
}

fn str_or(map: &serde_json::Map<String, Value>, camel: &str, fallback: &str) -> String {
    match lookup(map, camel) {
        None | Some(Value::Null) => fallback.to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => String::new(),
    }
}

fn parse_motion_value(value: &Value) -> Result<IconEffectMotion, EffectError> {
    let Some(map) = value.as_object() else {
        return err("Missing icon motion");
    };
    Ok(IconEffectMotion {
        duration: num_or(map, "duration", 180.0),
        scale: num_or(map, "scale", 1.0),
        rotation: num_or(map, "rotation", 0.0),
        x: num_or(map, "x", 0.0),
        y: num_or(map, "y", 0.0),
        opacity: num_or(map, "opacity", 1.0),
    })
}

fn parse_stop_value(value: &Value) -> Result<IconEffectStop, EffectError> {
    let Some(map) = value.as_object() else {
        return err("Missing gradient stop");
    };
    Ok(IconEffectStop {
        color: str_or(map, "color", "$accent"),
        offset: num_or(map, "offset", 0.0),
    })
}

fn parse_layer_value(value: &Value) -> Result<IconEffectLayer, EffectError> {
    let Some(map) = value.as_object() else {
        return err("Unsupported icon effect layer");
    };
    let mut gradient = Vec::new();
    match lookup(map, "gradient") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            for item in items {
                gradient.push(parse_stop_value(item)?);
            }
        }
        Some(_) => return err("Invalid icon gradient"),
    }
    Ok(IconEffectLayer {
        kind: str_or(map, "kind", "Fill"),
        shape: str_or(map, "shape", "RoundedRectangle"),
        color: str_or(map, "color", "$accent"),
        gradient,
        angle: num_or(map, "angle", 45.0),
        opacity: num_or(map, "opacity", 1.0),
        width: num_or(map, "width", 1.0),
        blur: num_or(map, "blur", 6.0),
        x: num_or(map, "x", 0.0),
        y: num_or(map, "y", 0.0),
        radius: num_or(map, "radius", 0.2),
        spacing: num_or(map, "spacing", 6.0),
    })
}

/// Parses a declarative effect from either v2 camelCase or v1 PascalCase JSON.
pub fn parse_effect(value: &Value) -> Result<IconEffectDefinition, EffectError> {
    let Some(map) = value.as_object() else {
        return err("Unsupported icon effect definition");
    };
    let version = match lookup(map, "version") {
        None | Some(Value::Null) => 1,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(-1) as i32,
        Some(_) => -1,
    };
    let layers = match lookup(map, "layers") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(parse_layer_value(item)?);
            }
            out
        }
        Some(_) => return err("Unsupported icon effect definition"),
    };
    let hover = match lookup(map, "hover") {
        None => IconEffectMotion::default(),
        Some(v) => parse_motion_value(v)?,
    };
    let press = match lookup(map, "press") {
        None => IconEffectMotion::default(),
        Some(v) => parse_motion_value(v)?,
    };
    Ok(IconEffectDefinition {
        version,
        layers,
        hover,
        press,
        pulse_opacity: num_or(map, "pulseOpacity", 1.0),
        pulse_duration: num_or(map, "pulseDuration", 1600.0),
    })
}

pub fn validate_effect(effect: &IconEffectDefinition) -> Result<(), EffectError> {
    let range = |v: f64, min: f64, max: f64| -> Result<(), EffectError> {
        if !v.is_finite() || v < min || v > max {
            err("Icon effect value out of range")
        } else {
            Ok(())
        }
    };
    let color = |c: &str| -> Result<(), EffectError> {
        if is_valid_effect_color(c) {
            Ok(())
        } else {
            err("Invalid icon effect color")
        }
    };
    let motion = |m: &IconEffectMotion| -> Result<(), EffectError> {
        range(m.duration, 50.0, 2000.0)?;
        range(m.scale, 0.8, 1.2)?;
        range(m.rotation, -30.0, 30.0)?;
        range(m.x, -12.0, 12.0)?;
        range(m.y, -12.0, 12.0)?;
        range(m.opacity, 0.0, 1.0)
    };
    if effect.version != 1 || effect.layers.is_empty() || effect.layers.len() > 12 {
        return err("Unsupported icon effect definition");
    }
    for layer in &effect.layers {
        if !matches!(
            layer.kind.as_str(),
            "Fill" | "Stroke" | "Shadow" | "Noise" | "Stripes"
        ) || !matches!(layer.shape.as_str(), "RoundedRectangle" | "Ellipse")
        {
            return err("Unsupported icon effect layer");
        }
        color(&layer.color)?;
        range(layer.angle, -360.0, 360.0)?;
        range(layer.opacity, 0.0, 1.0)?;
        range(layer.width, 0.0, 8.0)?;
        range(layer.blur, 0.0, 16.0)?;
        range(layer.x, -16.0, 16.0)?;
        range(layer.y, -16.0, 16.0)?;
        range(layer.radius, 0.0, 0.5)?;
        range(layer.spacing, 3.0, 24.0)?;
        if layer.gradient.len() > 8 || layer.gradient.len() == 1 {
            return err("Invalid icon gradient");
        }
        let mut previous = -1.0;
        for stop in &layer.gradient {
            color(&stop.color)?;
            range(stop.offset, 0.0, 1.0)?;
            if stop.offset < previous {
                return err("Unordered gradient stops");
            }
            previous = stop.offset;
        }
    }
    motion(&effect.hover)?;
    motion(&effect.press)?;
    range(effect.pulse_opacity, 0.3, 1.0)?;
    range(effect.pulse_duration, 500.0, 10000.0)
}

impl<'de> serde::Deserialize<'de> for IconEffectDefinition {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        parse_effect(&value).map_err(serde::de::Error::custom)
    }
}

// ---------- Passive draw instructions ----------

pub type Rgba = [f32; 4];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectShape {
    RoundedRectangle,
    Ellipse,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShapeSpec {
    pub shape: EffectShape,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PaintSpec {
    Solid(Rgba),
    Gradient {
        start: (f32, f32),
        end: (f32, f32),
        stops: Vec<(Rgba, f32)>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct NoiseDot {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EffectOp {
    Fill {
        shape: ShapeSpec,
        paint: PaintSpec,
        opacity: f32,
    },
    Stroke {
        shape: ShapeSpec,
        paint: PaintSpec,
        width: f32,
        opacity: f32,
    },
    ShadowSample {
        shape: ShapeSpec,
        paint: PaintSpec,
        opacity: f32,
    },
    Noise {
        clip: ShapeSpec,
        dots: Vec<NoiseDot>,
        paint: PaintSpec,
        opacity: f32,
    },
    Stripe {
        clip: ShapeSpec,
        pivot: (f32, f32),
        angle_deg: f32,
        lines: Vec<((f32, f32), (f32, f32))>,
        width: f32,
        paint: PaintSpec,
        opacity: f32,
    },
}

/// Legacy .NET `Random(seed)` implementation used for the 180 fixed noise particles.
pub struct DotNetRandom {
    seed_array: [i32; 56],
    inext: usize,
    inextp: usize,
}

impl DotNetRandom {
    const MBIG: i32 = i32::MAX;
    const MSEED: i32 = 161_803_398;

    pub fn new(seed: i32) -> Self {
        let mut seed_array = [0i32; 56];
        let subtraction = if seed == i32::MIN {
            i32::MAX
        } else {
            seed.abs()
        };
        let mut mj = Self::MSEED.wrapping_sub(subtraction);
        seed_array[55] = mj;
        let mut mk = 1i32;
        for i in 1..55usize {
            let ii = (21 * i) % 55;
            seed_array[ii] = mk;
            mk = mj.wrapping_sub(mk);
            if mk < 0 {
                mk = mk.wrapping_add(Self::MBIG);
            }
            mj = seed_array[ii];
        }
        for k in 1..5usize {
            for i in 1..56usize {
                seed_array[i] = seed_array[i].wrapping_sub(seed_array[1 + (i + 30) % 55]);
                if seed_array[i] < 0 {
                    seed_array[i] = seed_array[i].wrapping_add(Self::MBIG);
                }
            }
            let _ = k;
        }
        Self {
            seed_array,
            inext: 0,
            inextp: 21,
        }
    }

    pub fn next_double(&mut self) -> f64 {
        self.inext += 1;
        if self.inext >= 56 {
            self.inext = 1;
        }
        self.inextp += 1;
        if self.inextp >= 56 {
            self.inextp = 1;
        }
        let mut ret = self.seed_array[self.inext].wrapping_sub(self.seed_array[self.inextp]);
        if ret == Self::MBIG {
            ret -= 1;
        }
        if ret < 0 {
            ret = ret.wrapping_add(Self::MBIG);
        }
        self.seed_array[self.inext] = ret;
        f64::from(ret) * (1.0 / f64::from(Self::MBIG))
    }
}

fn clamp_finite(value: f64, min: f64, max: f64, fallback: f64) -> f64 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

fn make_paint(layer: &IconEffectLayer, palette: &EffectPalette, shape: &ShapeSpec) -> PaintSpec {
    if layer.gradient.is_empty() {
        PaintSpec::Solid(palette.resolve_token(&layer.color))
    } else {
        let angle = layer.angle.to_radians();
        let (dx, dy) = (angle.cos() * 0.5, angle.sin() * 0.5);
        let start = (
            shape.x + shape.w * (0.5 - dx as f32),
            shape.y + shape.h * (0.5 - dy as f32),
        );
        let end = (
            shape.x + shape.w * (0.5 + dx as f32),
            shape.y + shape.h * (0.5 + dy as f32),
        );
        let stops = layer
            .gradient
            .iter()
            .map(|s| (palette.resolve_token(&s.color), s.offset as f32))
            .collect();
        PaintSpec::Gradient { start, end, stops }
    }
}

fn base_shape(layer: &IconEffectLayer, size: (f32, f32)) -> ShapeSpec {
    let shape = if layer.shape == "Ellipse" {
        EffectShape::Ellipse
    } else {
        EffectShape::RoundedRectangle
    };
    let radius = size.0.min(size.1) * layer.radius as f32;
    ShapeSpec {
        shape,
        x: layer.x as f32,
        y: layer.y as f32,
        w: size.0,
        h: size.1,
        radius: radius.max(0.0),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct EffectParams {
    pub strength: f32,
    pub border_scale: f32,
}

impl EffectParams {
    pub fn from_options(opts: Option<&crate::config::IconEffectOptions>) -> Self {
        let (strength, border_scale) = match opts {
            Some(o) => (
                clamp_finite(o.strength, 0.0, 1.0, 1.0),
                clamp_finite(o.border_scale, 0.25, 2.0, 1.0),
            ),
            None => (1.0, 1.0),
        };
        Self {
            strength: strength as f32,
            border_scale: border_scale as f32,
        }
    }
}

/// Converts a validated declarative effect into a flat, renderer-agnostic list of draw operations.
pub fn build_draw_ops(
    effect: &IconEffectDefinition,
    palette: &EffectPalette,
    size_dip: (f32, f32),
    params: EffectParams,
) -> Result<Vec<EffectOp>, EffectError> {
    validate_effect(effect)?;
    if !size_dip.0.is_finite()
        || !size_dip.1.is_finite()
        || size_dip.0 <= 0.0
        || size_dip.1 <= 0.0
        || size_dip.0 > 512.0
        || size_dip.1 > 512.0
    {
        return err("Icon drawing size exceeds limit");
    }
    let strength = params.strength.clamp(0.0, 1.0);
    let border_scale = params.border_scale.clamp(0.25, 2.0);
    let mut ops = Vec::new();
    for layer in &effect.layers {
        let base = base_shape(layer, size_dip);
        let layer_opacity = layer.opacity as f32 * strength;
        match layer.kind.as_str() {
            "Shadow" => {
                for i in (1..=12).rev() {
                    let spread = layer.blur as f32 * i as f32 / 12.0;
                    let expanded = ShapeSpec {
                        shape: base.shape,
                        x: base.x - spread,
                        y: base.y - spread,
                        w: base.w + spread * 2.0,
                        h: base.h + spread * 2.0,
                        radius: (base.radius + spread)
                            .clamp(0.0, base.w.min(base.h) * 0.5 + spread),
                    };
                    let paint = make_paint(layer, palette, &expanded);
                    ops.push(EffectOp::ShadowSample {
                        shape: expanded,
                        paint,
                        opacity: 0.07 * layer_opacity,
                    });
                }
            }
            "Stroke" => {
                let width = layer.width as f32 * border_scale;
                let expanded = ShapeSpec {
                    shape: base.shape,
                    x: base.x - width / 2.0,
                    y: base.y - width / 2.0,
                    w: base.w + width,
                    h: base.h + width,
                    radius: (base.radius + width / 2.0)
                        .clamp(0.0, (base.w + width).min(base.h + width) * 0.5),
                };
                let paint = make_paint(layer, palette, &expanded);
                ops.push(EffectOp::Stroke {
                    shape: expanded,
                    paint,
                    width,
                    opacity: layer_opacity,
                });
            }
            "Noise" => {
                let mut rng = DotNetRandom::new(17);
                let mut dots = Vec::with_capacity(180);
                for _ in 0..180 {
                    let x = base.x + rng.next_double() as f32 * base.w;
                    let y = base.y + rng.next_double() as f32 * base.h;
                    dots.push(NoiseDot { x, y, radius: 0.45 });
                }
                let paint = make_paint(layer, palette, &base);
                ops.push(EffectOp::Noise {
                    clip: base,
                    dots,
                    paint,
                    opacity: layer_opacity,
                });
            }
            "Stripes" => {
                let pivot = (base.x + base.w / 2.0, base.y + base.h / 2.0);
                let extent = base.w.max(base.h) * 2.0;
                let spacing = layer.spacing as f32;
                let mut lines = Vec::new();
                let mut y = -extent;
                while y < extent * 2.0 {
                    lines.push(((-extent, y), (extent * 2.0, y)));
                    y += spacing.max(0.001);
                }
                let width = (layer.width as f32 * border_scale).max(0.25);
                let paint = make_paint(layer, palette, &base);
                ops.push(EffectOp::Stripe {
                    clip: base,
                    pivot,
                    angle_deg: layer.angle as f32,
                    lines,
                    width,
                    paint,
                    opacity: layer_opacity,
                });
            }
            _ => {
                let paint = make_paint(layer, palette, &base);
                ops.push(EffectOp::Fill {
                    shape: base,
                    paint,
                    opacity: layer_opacity,
                });
            }
        }
    }
    Ok(ops)
}

// ---------- Rasterization (tiny-skia) ----------

#[derive(Debug, Clone)]
pub struct RasterImage {
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA8 (same layout as `egui::ColorImage::from_rgba_premultiplied`).
    pub pixels: Vec<u8>,
}

const KAPPA: f32 = 0.552_284_8;

fn rounded_rect_path(spec: &ShapeSpec, scale: f32) -> Option<SkPath> {
    let x = spec.x * scale;
    let y = spec.y * scale;
    let w = spec.w * scale;
    let h = spec.h * scale;
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = spec
        .radius
        .max(0.0)
        .mul_add(scale, 0.0)
        .min(w * 0.5)
        .min(h * 0.5);
    if r <= 0.01 {
        return Some(PathBuilder::from_rect(SkRect::from_xywh(x, y, w, h)?));
    }
    let c = r * KAPPA;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + c, y, x + w, y + r - c, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + c, x + w - r + c, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - c, y + h, x, y + h - r + c, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - c, x + r - c, y, x + r, y);
    pb.close();
    pb.finish()
}

fn oval_path(spec: &ShapeSpec, scale: f32) -> Option<SkPath> {
    let x = spec.x * scale;
    let y = spec.y * scale;
    let w = spec.w * scale;
    let h = spec.h * scale;
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return None;
    }
    PathBuilder::from_oval(SkRect::from_xywh(x, y, w, h)?)
}

pub(crate) fn shape_path(
    spec: &ShapeSpec,
    scale: f32,
    transform: Option<Transform>,
) -> Option<SkPath> {
    let path = match spec.shape {
        EffectShape::Ellipse => oval_path(spec, scale),
        EffectShape::RoundedRectangle => rounded_rect_path(spec, scale),
    }?;
    match transform {
        Some(ts) => path.transform(ts),
        None => Some(path),
    }
}

fn to_color(rgba: Rgba, opacity: f32) -> tiny_skia::Color {
    let a = (rgba[3].clamp(0.0, 1.0) * opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    tiny_skia::Color::from_rgba(
        rgba[0].clamp(0.0, 1.0),
        rgba[1].clamp(0.0, 1.0),
        rgba[2].clamp(0.0, 1.0),
        a,
    )
    .unwrap_or(tiny_skia::Color::TRANSPARENT)
}

fn sk_paint<'a>(paint: &'a PaintSpec, opacity: f32) -> Option<SkPaint<'a>> {
    let mut p = SkPaint {
        anti_alias: true,
        ..SkPaint::default()
    };
    match paint {
        PaintSpec::Solid(rgba) => {
            p.set_color(to_color(*rgba, opacity));
        }
        PaintSpec::Gradient { start, end, stops } => {
            if stops.is_empty() {
                return None;
            }
            let pts: Vec<tiny_skia::GradientStop> = stops
                .iter()
                .map(|(c, off)| {
                    tiny_skia::GradientStop::new(off.clamp(0.0, 1.0), to_color(*c, opacity))
                })
                .collect();
            let shader = LinearGradient::new(
                Point::from_xy(start.0, start.1),
                Point::from_xy(end.0, end.1),
                pts,
                SpreadMode::Pad,
                Transform::identity(),
            )?;
            p.shader = shader;
        }
    }
    Some(p)
}

fn draw_op(pixmap: &mut Pixmap, op: &EffectOp, scale: f32) {
    match op {
        EffectOp::Fill {
            shape,
            paint,
            opacity,
        } => {
            if let (Some(path), Some(p)) =
                (shape_path(shape, scale, None), sk_paint(paint, *opacity))
            {
                pixmap.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
            }
        }
        EffectOp::ShadowSample {
            shape,
            paint,
            opacity,
        } => {
            if let (Some(path), Some(p)) =
                (shape_path(shape, scale, None), sk_paint(paint, *opacity))
            {
                pixmap.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
            }
        }
        EffectOp::Stroke {
            shape,
            paint,
            width,
            opacity,
        } => {
            if *width <= 0.0 {
                return;
            }
            if let (Some(path), Some(p)) =
                (shape_path(shape, scale, None), sk_paint(paint, *opacity))
            {
                let stroke = SkStroke {
                    width: width * scale,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..SkStroke::default()
                };
                pixmap.stroke_path(&path, &p, &stroke, Transform::identity(), None);
            }
        }
        EffectOp::Noise {
            clip,
            dots,
            paint,
            opacity,
        } => {
            let Some(mut layer) = Pixmap::new(pixmap.width(), pixmap.height()) else {
                return;
            };
            for dot in dots {
                let spec = ShapeSpec {
                    shape: EffectShape::Ellipse,
                    x: dot.x - dot.radius,
                    y: dot.y - dot.radius,
                    w: dot.radius * 2.0,
                    h: dot.radius * 2.0,
                    radius: dot.radius,
                };
                if let (Some(path), Some(p)) =
                    (shape_path(&spec, scale, None), sk_paint(paint, *opacity))
                {
                    layer.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
                }
            }
            composite_clipped(pixmap, layer, clip, scale, None);
        }
        EffectOp::Stripe {
            clip,
            pivot,
            angle_deg,
            lines,
            width,
            paint,
            opacity,
        } => {
            let Some(mut layer) = Pixmap::new(pixmap.width(), pixmap.height()) else {
                return;
            };
            let ts = Transform::from_rotate_at(*angle_deg, pivot.0 * scale, pivot.1 * scale);
            let Some(p) = sk_paint(paint, *opacity) else {
                return;
            };
            let stroke = SkStroke {
                width: width * scale,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..SkStroke::default()
            };
            for ((x1, y1), (x2, y2)) in lines {
                let mut pb = PathBuilder::new();
                pb.move_to(x1 * scale, y1 * scale);
                pb.line_to(x2 * scale, y2 * scale);
                if let Some(path) = pb.finish() {
                    layer.stroke_path(&path, &p, &stroke, ts, None);
                }
            }
            composite_clipped(pixmap, layer, clip, scale, None);
        }
    }
}

fn composite_clipped(
    target: &mut Pixmap,
    layer: Pixmap,
    clip: &ShapeSpec,
    scale: f32,
    transform: Option<Transform>,
) {
    let Some(clip_path) = shape_path(clip, scale, transform) else {
        return;
    };
    let Some(mut mask) = tiny_skia::Mask::new(target.width(), target.height()) else {
        return;
    };
    mask.fill_path(&clip_path, FillRule::Winding, true, Transform::identity());
    let mut layer = layer;
    layer.apply_mask(&mask);
    target.draw_pixmap(
        0,
        0,
        layer.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

/// Rasterizes draw operations to a premultiplied RGBA image.
pub fn rasterize_ops(
    ops: &[EffectOp],
    width_dip: f32,
    height_dip: f32,
    px_per_dip: f32,
) -> Result<RasterImage, EffectError> {
    if !(width_dip.is_finite()
        && height_dip.is_finite()
        && px_per_dip.is_finite()
        && width_dip > 0.0
        && height_dip > 0.0
        && px_per_dip > 0.0
        && width_dip <= 512.0
        && height_dip <= 512.0)
    {
        return err("Icon drawing size exceeds limit");
    }
    let w = (width_dip * px_per_dip).round().clamp(1.0, 2048.0) as u32;
    let h = (height_dip * px_per_dip).round().clamp(1.0, 2048.0) as u32;
    let mut pixmap =
        Pixmap::new(w, h).ok_or_else(|| EffectError("Icon drawing size exceeds limit".into()))?;
    for op in ops {
        draw_op(&mut pixmap, op, px_per_dip);
    }
    Ok(RasterImage {
        width: w,
        height: h,
        pixels: pixmap.take(),
    })
}

/// Convenience: validate, build ops, rasterize.
pub fn render_effect(
    effect: &IconEffectDefinition,
    palette: &EffectPalette,
    size_dip: (f32, f32),
    px_per_dip: f32,
    params: EffectParams,
) -> Result<RasterImage, EffectError> {
    let ops = build_draw_ops(effect, palette, size_dip, params)?;
    rasterize_ops(&ops, size_dip.0, size_dip.1, px_per_dip)
}

/// Translates all geometry in a draw-op list by `(dx, dy)` dips (used for texture padding).
pub fn translate_draw_ops(ops: &mut [EffectOp], dx: f32, dy: f32) {
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    let shift_shape = |shape: &mut ShapeSpec| {
        shape.x += dx;
        shape.y += dy;
    };
    let shift_paint = |paint: &mut PaintSpec| {
        if let PaintSpec::Gradient { start, end, .. } = paint {
            start.0 += dx;
            start.1 += dy;
            end.0 += dx;
            end.1 += dy;
        }
    };
    for op in ops {
        match op {
            EffectOp::Fill { shape, paint, .. }
            | EffectOp::Stroke { shape, paint, .. }
            | EffectOp::ShadowSample { shape, paint, .. } => {
                shift_shape(shape);
                shift_paint(paint);
            }
            EffectOp::Noise {
                clip, dots, paint, ..
            } => {
                shift_shape(clip);
                shift_paint(paint);
                for dot in dots {
                    dot.x += dx;
                    dot.y += dy;
                }
            }
            EffectOp::Stripe {
                clip,
                pivot,
                lines,
                paint,
                ..
            } => {
                shift_shape(clip);
                shift_paint(paint);
                pivot.0 += dx;
                pivot.1 += dy;
                for ((x1, y1), (x2, y2)) in lines {
                    *x1 += dx;
                    *x2 += dx;
                    *y1 += dy;
                    *y2 += dy;
                }
            }
        }
    }
}
