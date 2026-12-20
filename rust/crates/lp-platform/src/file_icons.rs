use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

use anyhow::{Result, anyhow};
use image::codecs::png::PngEncoder;
use image::{ColorType, ImageEncoder};
use uuid::Uuid;

use crate::paths;

const ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssocIconKind {
    Backup,
    Plugin,
    Theme,
}

impl AssocIconKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Backup => "Backup",
            Self::Plugin => "Plugin",
            Self::Theme => "Theme",
        }
    }

    pub fn filename(self) -> String {
        format!("{}-v1.ico", self.name())
    }
}

pub fn icon_dir() -> PathBuf {
    paths::local_dir().join("FileIcons")
}

/// Ensures the multi-size `.ico` file for `kind` exists under `<local_dir>\FileIcons\<Kind>-v1.ico`.
pub fn ensure_icon(kind: AssocIconKind) -> Result<PathBuf> {
    let dir = icon_dir();
    fs::create_dir_all(&dir)?;
    let path = dir.join(kind.filename());
    if path.exists() {
        return Ok(path);
    }

    let bytes = build_icon_bytes(kind)?;
    let temp = dir.join(format!(
        "{}.{}.tmp",
        kind.filename(),
        Uuid::new_v4().simple()
    ));
    fs::write(&temp, &bytes)?;
    if let Err(err) = fs::rename(&temp, &path) {
        let _ = fs::remove_file(&temp);
        if path.exists() {
            return Ok(path);
        }
        return Err(err.into());
    }
    Ok(path)
}

/// Renders a PNG-encoded multi-resolution `.ico` matching C# `FileTypeIconService`.
pub fn build_icon_bytes(kind: AssocIconKind) -> Result<Vec<u8>> {
    let mut frames = Vec::with_capacity(ICON_SIZES.len());
    for size in ICON_SIZES {
        frames.push((size, render_png_frame(kind, size)?));
    }

    let count = u16::try_from(frames.len()).map_err(|_| anyhow!("too many ico frames"))?;
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // Type = ICO
    out.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6usize + frames.len() * 16;
    for (size, png) in &frames {
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        out.push(dim);
        out.push(dim);
        out.push(0); // ColorCount
        out.push(0); // Reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // Planes
        out.extend_from_slice(&32u16.to_le_bytes()); // BitCount
        let len = u32::try_from(png.len()).map_err(|_| anyhow!("ico frame too large"))?;
        let off = u32::try_from(offset).map_err(|_| anyhow!("ico offset overflow"))?;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&off.to_le_bytes());
        offset += png.len();
    }
    for (_, png) in frames {
        out.extend_from_slice(&png);
    }
    Ok(out)
}

fn render_png_frame(kind: AssocIconKind, size: u32) -> Result<Vec<u8>> {
    let mut canvas = RgbaCanvas::new(size);
    let badge = match kind {
        AssocIconKind::Plugin => [133, 83, 225, 255],
        AssocIconKind::Theme => [13, 151, 151, 255],
        AssocIconKind::Backup => [49, 119, 220, 255],
    };
    let paper = [242, 245, 250, 255];
    let edge = [163, 177, 198, 255];
    let line = [182, 195, 213, 255];
    let white = [255, 255, 255, 255];

    let doc_poly = [
        (10.0, 3.0),
        (37.0, 3.0),
        (50.0, 16.0),
        (50.0, 58.0),
        (10.0, 58.0),
    ];
    canvas.fill_polygon(&doc_poly, paper);
    canvas.stroke_closed_poly(&doc_poly, 1.5, edge);
    canvas.draw_segment(37.0, 4.0, 37.0, 16.0, 1.5, edge);
    canvas.draw_segment(37.0, 16.0, 49.0, 16.0, 1.5, edge);
    canvas.draw_segment(18.0, 26.0, 39.0, 26.0, 3.0, line);
    canvas.draw_segment(18.0, 34.0, 31.0, 34.0, 3.0, line);

    canvas.fill_ellipse(29.0, 29.0, 34.0, 34.0, badge);
    match kind {
        AssocIconKind::Plugin => {
            canvas.fill_rect(38.0, 40.0, 17.0, 15.0, white);
            canvas.fill_ellipse(43.0, 35.0, 7.0, 9.0, white);
            canvas.fill_ellipse(51.0, 44.0, 8.0, 7.0, white);
            canvas.fill_ellipse(34.0, 44.0, 8.0, 7.0, badge);
        }
        AssocIconKind::Theme => {
            canvas.fill_ellipse(36.0, 37.0, 21.0, 19.0, white);
            canvas.fill_ellipse(49.0, 48.0, 9.0, 9.0, badge);
            canvas.fill_ellipse(40.0, 41.0, 3.0, 3.0, badge);
            canvas.fill_ellipse(46.0, 39.0, 3.0, 3.0, badge);
            canvas.fill_ellipse(51.0, 43.0, 3.0, 3.0, badge);
            canvas.fill_ellipse(39.0, 47.0, 3.0, 3.0, badge);
        }
        AssocIconKind::Backup => {
            canvas.stroke_rect(37.0, 42.0, 20.0, 13.0, 2.5, white);
            canvas.stroke_rect(36.0, 37.0, 22.0, 5.0, 2.5, white);
            canvas.draw_segment(43.0, 47.0, 51.0, 47.0, 2.5, white);
        }
    }

    let mut encoded = Vec::new();
    let encoder = PngEncoder::new(Cursor::new(&mut encoded));
    encoder.write_image(&canvas.pixels, size, size, ColorType::Rgba8.into())?;
    Ok(encoded)
}

struct RgbaCanvas {
    size: u32,
    scale: f32,
    pixels: Vec<u8>,
}

impl RgbaCanvas {
    fn new(size: u32) -> Self {
        Self {
            size,
            scale: size as f32 / 64.0,
            pixels: vec![0u8; (size * size * 4) as usize],
        }
    }

    fn blend(&mut self, x: u32, y: u32, color: [u8; 4], cov: f32) {
        let alpha = (cov.clamp(0.0, 1.0)) * (f32::from(color[3]) / 255.0);
        if alpha <= 0.001 {
            return;
        }
        let idx = ((y * self.size + x) * 4) as usize;
        let dst_a = f32::from(self.pixels[idx + 3]) / 255.0;
        let out_a = alpha + dst_a * (1.0 - alpha);
        if out_a <= 1e-6 {
            return;
        }
        for c in 0..3 {
            let src_c = f32::from(color[c]);
            let dst_c = f32::from(self.pixels[idx + c]);
            let out_c = (src_c * alpha + dst_c * dst_a * (1.0 - alpha)) / out_a;
            self.pixels[idx + c] = out_c.round().clamp(0.0, 255.0) as u8;
        }
        self.pixels[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
        let sx = x * self.scale;
        let sy = y * self.scale;
        let ex = (x + w) * self.scale;
        let ey = (y + h) * self.scale;
        let min_x = (sx.floor() as i32).max(0) as u32;
        let min_y = (sy.floor() as i32).max(0) as u32;
        let max_x = (ex.ceil() as u32).min(self.size);
        let max_y = (ey.ceil() as u32).min(self.size);
        for py in min_y..max_y {
            let cy = py as f32 + 0.5;
            if cy < sy || cy > ey {
                continue;
            }
            for px in min_x..max_x {
                let cx = px as f32 + 0.5;
                if cx >= sx && cx <= ex {
                    self.blend(px, py, color, 1.0);
                }
            }
        }
    }

    fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, stroke: f32, color: [u8; 4]) {
        self.draw_segment(x, y, x + w, y, stroke, color);
        self.draw_segment(x + w, y, x + w, y + h, stroke, color);
        self.draw_segment(x + w, y + h, x, y + h, stroke, color);
        self.draw_segment(x, y + h, x, y, stroke, color);
    }

    fn fill_ellipse(&mut self, x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
        let rx = (w * 0.5) * self.scale;
        let ry = (h * 0.5) * self.scale;
        let cx = (x + w * 0.5) * self.scale;
        let cy = (y + h * 0.5) * self.scale;
        if rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let min_x = ((cx - rx - 1.0).floor() as i32).max(0) as u32;
        let min_y = ((cy - ry - 1.0).floor() as i32).max(0) as u32;
        let max_x = ((cx + rx + 1.0).ceil() as u32).min(self.size);
        let max_y = ((cy + ry + 1.0).ceil() as u32).min(self.size);
        let aa = 1.0 / rx.min(ry).max(1.0);
        for py in min_y..max_y {
            let dy = (py as f32 + 0.5 - cy) / ry;
            for px in min_x..max_x {
                let dx = (px as f32 + 0.5 - cx) / rx;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist <= 1.0 - aa {
                    self.blend(px, py, color, 1.0);
                } else if dist < 1.0 + aa {
                    let cov = ((1.0 + aa - dist) / (2.0 * aa)).clamp(0.0, 1.0);
                    self.blend(px, py, color, cov);
                }
            }
        }
    }

    fn fill_polygon(&mut self, pts: &[(f32, f32)], color: [u8; 4]) {
        let scaled: Vec<(f32, f32)> = pts
            .iter()
            .map(|&(px, py)| (px * self.scale, py * self.scale))
            .collect();
        for py in 0..self.size {
            let y = py as f32 + 0.5;
            for px in 0..self.size {
                let x = px as f32 + 0.5;
                if point_in_poly(x, y, &scaled) {
                    self.blend(px, py, color, 1.0);
                }
            }
        }
    }

    fn stroke_closed_poly(&mut self, pts: &[(f32, f32)], stroke: f32, color: [u8; 4]) {
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            self.draw_segment(a.0, a.1, b.0, b.1, stroke, color);
        }
    }

    fn draw_segment(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, stroke: f32, color: [u8; 4]) {
        let ax = x1 * self.scale;
        let ay = y1 * self.scale;
        let bx = x2 * self.scale;
        let by = y2 * self.scale;
        let half = (stroke * self.scale * 0.5).max(0.45);
        let pad = half + 1.0;
        let min_x = (ax.min(bx) - pad).floor().max(0.0) as u32;
        let min_y = (ay.min(by) - pad).floor().max(0.0) as u32;
        let max_x = ((ax.max(bx) + pad).ceil() as u32).min(self.size);
        let max_y = ((ay.max(by) + pad).ceil() as u32).min(self.size);
        let dx = bx - ax;
        let dy = by - ay;
        let len_sq = dx * dx + dy * dy;
        for py in min_y..max_y {
            let y = py as f32 + 0.5;
            for px in min_x..max_x {
                let x = px as f32 + 0.5;
                let t = if len_sq > 1e-6 {
                    (((x - ax) * dx + (y - ay) * dy) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cx = ax + dx * t;
                let cy = ay + dy * t;
                let dist = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                let cov = (half + 0.6 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(px, py, color, cov);
                }
            }
        }
    }
}

fn point_in_poly(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = poly.len().saturating_sub(1);
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let crosses = (yi > y) != (yj > y);
        if crosses && x < (xj - xi) * (y - yi) / (yj - yi + f32::EPSILON) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}
