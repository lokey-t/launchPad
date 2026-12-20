use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, PathBuilder, Pixmap, Stroke as SkStroke, Transform,
};

use crate::effects::RasterImage;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SvgError(pub String);

fn err<T>(msg: &str) -> Result<T, SvgError> {
    Err(SvgError(msg.to_string()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

impl PathCmd {
    fn points(&self) -> Vec<(f32, f32)> {
        match *self {
            PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => vec![(x, y)],
            PathCmd::QuadTo(cx, cy, x, y) => vec![(cx, cy), (x, y)],
            PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => vec![(c1x, c1y), (c2x, c2y), (x, y)],
            PathCmd::Close => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SvgPart {
    pub path: Vec<PathCmd>,
    pub fill: bool,
    pub stroke: bool,
    pub stroke_width: f32,
    pub even_odd: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SvgGraphic {
    pub view_box: [f32; 4],
    pub parts: Vec<SvgPart>,
}

// ---------- Minimal XML reader (no DTD, no entities beyond predefined) ----------

#[derive(Debug)]
struct XmlNode {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<XmlNode>,
}

struct XmlParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> XmlParser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn starts_with(&self, s: &str) -> bool {
        self.bytes[self.pos..].starts_with(s.as_bytes())
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn skip_misc(&mut self) -> Result<(), SvgError> {
        loop {
            self.skip_ws();
            if self.starts_with("<?") {
                let Some(end) = self.find_from(self.pos + 2, "?>") else {
                    return err("Invalid plugin SVG");
                };
                self.pos = end + 2;
            } else if self.starts_with("<!--") {
                let Some(end) = self.find_from(self.pos + 4, "-->") else {
                    return err("Invalid plugin SVG");
                };
                self.pos = end + 3;
            } else if self.starts_with("<!") {
                return err("Unsupported SVG markup");
            } else {
                return Ok(());
            }
        }
    }

    fn find_from(&self, start: usize, needle: &str) -> Option<usize> {
        let hay = &self.bytes[start..];
        let n = needle.as_bytes();
        hay.windows(n.len()).position(|w| w == n).map(|p| p + start)
    }

    fn parse_name(&mut self) -> Result<String, SvgError> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return err("Invalid plugin SVG");
        }
        String::from_utf8(self.bytes[start..self.pos].to_vec())
            .map_err(|_| SvgError("Invalid plugin SVG".into()))
    }

    fn parse_attr_value(&mut self) -> Result<String, SvgError> {
        let quote = match self.peek() {
            Some(q @ (b'"' | b'\'')) => {
                self.pos += 1;
                q
            }
            _ => return err("Invalid SVG attribute"),
        };
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b == quote {
                let raw = &self.bytes[start..self.pos];
                self.pos += 1;
                let raw =
                    std::str::from_utf8(raw).map_err(|_| SvgError("Invalid plugin SVG".into()))?;
                return decode_entities(raw);
            }
            if b == b'<' {
                return err("Invalid SVG attribute");
            }
            self.pos += 1;
        }
        err("Invalid SVG attribute")
    }

    fn parse_element(&mut self, depth: usize) -> Result<XmlNode, SvgError> {
        if depth > 32 {
            return err("Plugin SVG is too complex");
        }
        if self.peek() != Some(b'<')
            || self.starts_with("</")
            || self.starts_with("<!")
            || self.starts_with("<?")
        {
            return err("Invalid plugin SVG");
        }
        self.pos += 1;
        let raw_name = self.parse_name()?;
        if raw_name.contains(':') {
            let Some((prefix, local)) = raw_name.split_once(':') else {
                return err("Invalid plugin SVG");
            };
            if prefix != "svg" {
                return err("Unsupported SVG namespace");
            }
            let _ = local;
        }
        let mut attrs = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None => return err("Invalid plugin SVG"),
                Some(b'>') => {
                    self.pos += 1;
                    break;
                }
                Some(b'/') => {
                    if self.bytes.get(self.pos + 1) == Some(&b'>') {
                        self.pos += 2;
                        return Ok(XmlNode {
                            name: raw_name,
                            attrs,
                            children: Vec::new(),
                        });
                    }
                    return err("Invalid plugin SVG");
                }
                Some(_) => {
                    let attr_name = self.parse_name()?;
                    if attrs.iter().any(|(k, _)| *k == attr_name) {
                        return err("Invalid SVG attribute");
                    }
                    self.skip_ws();
                    if self.peek() != Some(b'=') {
                        return err("Invalid SVG attribute");
                    }
                    self.pos += 1;
                    self.skip_ws();
                    let value = self.parse_attr_value()?;
                    attrs.push((attr_name, value));
                }
            }
        }
        let mut children = Vec::new();
        loop {
            self.skip_misc()?;
            if self.starts_with("</") {
                self.pos += 2;
                let close_name = self.parse_name()?;
                self.skip_ws();
                if self.peek() != Some(b'>') || close_name != raw_name {
                    return err("Invalid plugin SVG");
                }
                self.pos += 1;
                return Ok(XmlNode {
                    name: raw_name,
                    attrs,
                    children,
                });
            }
            if self.peek().is_none() {
                return err("Invalid plugin SVG");
            }
            if self.peek() == Some(b'<') {
                children.push(self.parse_element(depth + 1)?);
            } else {
                // Text content is only acceptable inside title/desc; collect and ignore otherwise.
                let start = self.pos;
                while let Some(b) = self.peek() {
                    if b == b'<' {
                        break;
                    }
                    self.pos += 1;
                }
                let text = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| SvgError("Invalid plugin SVG".into()))?;
                if !text.trim().is_empty() && !matches!(raw_name.as_str(), "title" | "desc" | "svg")
                {
                    return err("Unsupported SVG text content");
                }
            }
        }
    }
}

fn decode_entities(raw: &str) -> Result<String, SvgError> {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            let Some(end_rel) = raw[i..].find(';') else {
                return err("Invalid SVG attribute");
            };
            let entity = &raw[i + 1..i + end_rel];
            match entity {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                other if other.starts_with("#x") || other.starts_with("#X") => {
                    let code = u32::from_str_radix(&other[2..], 16)
                        .map_err(|_| SvgError("Invalid SVG attribute".into()))?;
                    let ch = char::from_u32(code)
                        .ok_or_else(|| SvgError("Invalid SVG attribute".into()))?;
                    out.push(ch);
                }
                other if other.starts_with('#') => {
                    let code: u32 = other[1..]
                        .parse()
                        .map_err(|_| SvgError("Invalid SVG attribute".into()))?;
                    let ch = char::from_u32(code)
                        .ok_or_else(|| SvgError("Invalid SVG attribute".into()))?;
                    out.push(ch);
                }
                _ => return err("Invalid SVG attribute"),
            }
            i += end_rel + 1;
        } else {
            let ch = raw[i..]
                .chars()
                .next()
                .ok_or_else(|| SvgError("Invalid SVG attribute".into()))?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    Ok(out)
}

fn parse_number(text: &str) -> Result<f32, SvgError> {
    let trimmed = text.trim();
    let v: f64 = trimmed
        .parse()
        .map_err(|_| SvgError("Invalid SVG number".into()))?;
    if !v.is_finite() || v.abs() > 4096.0 {
        return err("Invalid SVG number");
    }
    Ok(v as f32)
}

fn parse_numbers(text: &str) -> Result<Vec<f32>, SvgError> {
    let mut out = Vec::new();
    for part in text.split(|c: char| c.is_whitespace() || c == ',') {
        if part.is_empty() {
            continue;
        }
        out.push(parse_number(part)?);
    }
    Ok(out)
}

const ALLOWED_ATTRS: &[&str] = &[
    "viewBox",
    "width",
    "height",
    "x",
    "y",
    "rx",
    "ry",
    "cx",
    "cy",
    "r",
    "x1",
    "y1",
    "x2",
    "y2",
    "d",
    "points",
    "fill",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "fill-rule",
    "version",
];

fn check_attrs(node: &XmlNode) -> Result<(), SvgError> {
    for (name, value) in &node.attrs {
        if name == "xmlns" || name == "xmlns:svg" {
            let ns = value.as_str();
            if ns != "http://www.w3.org/2000/svg" && !(name == "xmlns" && ns.is_empty()) {
                return err("Unsupported SVG namespace");
            }
            continue;
        }
        if !ALLOWED_ATTRS.contains(&name.as_str()) {
            return err("Unsupported SVG attribute");
        }
        if value.to_ascii_lowercase().contains("url(") {
            return err("Unsupported SVG attribute");
        }
    }
    Ok(())
}

// ---------- SVG path data ----------

struct PathScanner<'a> {
    s: &'a [u8],
    pos: usize,
}

impl<'a> PathScanner<'a> {
    fn skip_sep(&mut self) {
        while let Some(b) = self.s.get(self.pos) {
            if b.is_ascii_whitespace() || *b == b',' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn at_end(&mut self) -> bool {
        self.skip_sep();
        self.pos >= self.s.len()
    }

    fn next_is_command(&mut self) -> Option<u8> {
        self.skip_sep();
        self.s
            .get(self.pos)
            .copied()
            .filter(|b| b.is_ascii_alphabetic() && !matches!(b, b'e' | b'E'))
    }

    fn read_number(&mut self) -> Result<f32, SvgError> {
        self.skip_sep();
        let start = self.pos;
        if matches!(self.s.get(self.pos), Some(b'+' | b'-')) {
            self.pos += 1;
        }
        let mut digits = false;
        while matches!(self.s.get(self.pos), Some(b'0'..=b'9')) {
            self.pos += 1;
            digits = true;
        }
        if self.s.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            while matches!(self.s.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
                digits = true;
            }
        }
        if !digits {
            return err("Invalid SVG geometry");
        }
        if matches!(self.s.get(self.pos), Some(b'e' | b'E')) {
            let save = self.pos;
            self.pos += 1;
            if matches!(self.s.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while matches!(self.s.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp_start {
                self.pos = save;
            }
        }
        let text = std::str::from_utf8(&self.s[start..self.pos])
            .map_err(|_| SvgError("Invalid SVG geometry".into()))?;
        let v: f64 = text
            .parse()
            .map_err(|_| SvgError("Invalid SVG geometry".into()))?;
        if !v.is_finite() || v.abs() > 1_000_000.0 {
            return err("Invalid SVG geometry");
        }
        Ok(v as f32)
    }

    fn read_flag(&mut self) -> Result<bool, SvgError> {
        self.skip_sep();
        match self.s.get(self.pos) {
            Some(b'0') => {
                self.pos += 1;
                Ok(false)
            }
            Some(b'1') => {
                self.pos += 1;
                Ok(true)
            }
            _ => err("Invalid SVG geometry"),
        }
    }
}

struct ArcParams {
    rx: f32,
    ry: f32,
    phi_deg: f32,
    large_arc: bool,
    sweep: bool,
}

fn arc_to_cubics(x1: f32, y1: f32, arc: ArcParams, x2: f32, y2: f32) -> Vec<PathCmd> {
    let ArcParams {
        rx,
        ry,
        phi_deg,
        large_arc,
        sweep,
    } = arc;
    if (x1 - x2).abs() < 1e-9 && (y1 - y2).abs() < 1e-9 {
        return Vec::new();
    }
    let rx_abs = rx.abs();
    let ry_abs = ry.abs();
    if rx_abs < 1e-9 || ry_abs < 1e-9 {
        return vec![PathCmd::LineTo(x2, y2)];
    }
    let phi = f64::from(phi_deg).to_radians();
    let (sin_phi, cos_phi) = (phi.sin(), phi.cos());
    let dx2 = (f64::from(x1) - f64::from(x2)) / 2.0;
    let dy2 = (f64::from(y1) - f64::from(y2)) / 2.0;
    let x1p = cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;
    let mut rx = f64::from(rx_abs);
    let mut ry = f64::from(ry_abs);
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let num = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let coef = if den <= 1e-12 {
        0.0
    } else {
        sign * (num / den).sqrt()
    };
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * -(ry * x1p / rx);
    let cx = cos_phi * cxp - sin_phi * cyp + (f64::from(x1) + f64::from(x2)) / 2.0;
    let cy = sin_phi * cxp + cos_phi * cyp + (f64::from(y1) + f64::from(y2)) / 2.0;
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| -> f64 {
        let dot = ux * vx + uy * vy;
        let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        if len <= 1e-12 {
            return 0.0;
        }
        let mut a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            a = -a;
        }
        a
    };
    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = angle(1.0, 0.0, ux, uy);
    let mut delta = angle(ux, uy, vx, vy);
    if !sweep && delta > 0.0 {
        delta -= std::f64::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += std::f64::consts::TAU;
    }
    let segs = (delta.abs() / (std::f64::consts::FRAC_PI_2))
        .ceil()
        .max(1.0) as usize;
    let step = delta / segs as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let mut out = Vec::with_capacity(segs);
    let map = |px: f64, py: f64| -> (f32, f32) {
        let x = cos_phi * rx * px - sin_phi * ry * py + cx;
        let y = sin_phi * rx * px + cos_phi * ry * py + cy;
        (x as f32, y as f32)
    };
    for i in 0..segs {
        let a1 = theta1 + step * i as f64;
        let a2 = a1 + step;
        let (cos1, sin1) = (a1.cos(), a1.sin());
        let (cos2, sin2) = (a2.cos(), a2.sin());
        let p0 = map(cos1 - k * sin1, sin1 + k * cos1);
        let p1 = map(cos2 + k * sin2, sin2 - k * cos2);
        let p2 = map(cos2, sin2);
        let _ = p0;
        out.push(PathCmd::CubicTo(p0.0, p0.1, p1.0, p1.1, p2.0, p2.1));
    }
    out
}

fn parse_path_data(data: &str) -> Result<Vec<PathCmd>, SvgError> {
    let mut out = Vec::new();
    let mut sc = PathScanner {
        s: data.as_bytes(),
        pos: 0,
    };
    let mut cur = (0.0f32, 0.0f32);
    let mut start = (0.0f32, 0.0f32);
    let mut last_ctrl: Option<(f32, f32)> = None;
    let mut last_cmd: Option<u8> = None;
    let mut cmd: Option<u8> = None;
    while !sc.at_end() {
        if let Some(c) = sc.next_is_command() {
            if !matches!(
                c,
                b'M' | b'm'
                    | b'L'
                    | b'l'
                    | b'H'
                    | b'h'
                    | b'V'
                    | b'v'
                    | b'C'
                    | b'c'
                    | b'S'
                    | b's'
                    | b'Q'
                    | b'q'
                    | b'T'
                    | b't'
                    | b'A'
                    | b'a'
                    | b'Z'
                    | b'z'
            ) {
                return err("Invalid SVG geometry");
            }
            cmd = Some(c);
            sc.pos += 1;
        }
        let Some(c) = cmd else {
            return err("Invalid SVG geometry");
        };
        match c {
            b'Z' | b'z' => {
                out.push(PathCmd::Close);
                cur = start;
                last_ctrl = None;
                last_cmd = Some(c);
                cmd = None;
            }
            b'M' | b'm' => {
                let x = sc.read_number()?;
                let y = sc.read_number()?;
                let (nx, ny) = if c == b'm' {
                    (cur.0 + x, cur.1 + y)
                } else {
                    (x, y)
                };
                out.push(PathCmd::MoveTo(nx, ny));
                cur = (nx, ny);
                start = cur;
                last_ctrl = None;
                last_cmd = Some(c);
                cmd = Some(if c == b'm' { b'l' } else { b'L' });
            }
            b'L' | b'l' => {
                let x = sc.read_number()?;
                let y = sc.read_number()?;
                let (nx, ny) = if c == b'l' {
                    (cur.0 + x, cur.1 + y)
                } else {
                    (x, y)
                };
                out.push(PathCmd::LineTo(nx, ny));
                cur = (nx, ny);
                last_ctrl = None;
                last_cmd = Some(c);
            }
            b'H' | b'h' => {
                let x = sc.read_number()?;
                let nx = if c == b'h' { cur.0 + x } else { x };
                out.push(PathCmd::LineTo(nx, cur.1));
                cur.0 = nx;
                last_ctrl = None;
                last_cmd = Some(c);
            }
            b'V' | b'v' => {
                let y = sc.read_number()?;
                let ny = if c == b'v' { cur.1 + y } else { y };
                out.push(PathCmd::LineTo(cur.0, ny));
                cur.1 = ny;
                last_ctrl = None;
                last_cmd = Some(c);
            }
            b'C' | b'c' => {
                let x1 = sc.read_number()?;
                let y1 = sc.read_number()?;
                let x2 = sc.read_number()?;
                let y2 = sc.read_number()?;
                let x = sc.read_number()?;
                let y = sc.read_number()?;
                let (dx, dy) = if c == b'c' { cur } else { (0.0, 0.0) };
                let (c1x, c1y) = (dx + x1, dy + y1);
                let (c2x, c2y) = (dx + x2, dy + y2);
                let (nx, ny) = (dx + x, dy + y);
                out.push(PathCmd::CubicTo(c1x, c1y, c2x, c2y, nx, ny));
                last_ctrl = Some((c2x, c2y));
                cur = (nx, ny);
                last_cmd = Some(c);
            }
            b'S' | b's' => {
                let x2 = sc.read_number()?;
                let y2 = sc.read_number()?;
                let x = sc.read_number()?;
                let y = sc.read_number()?;
                let (dx, dy) = if c == b's' { cur } else { (0.0, 0.0) };
                let (c1x, c1y) = match (last_cmd, last_ctrl) {
                    (Some(b'C' | b'c' | b'S' | b's'), Some((px, py))) => {
                        (2.0 * cur.0 - px, 2.0 * cur.1 - py)
                    }
                    _ => cur,
                };
                let (c2x, c2y) = (dx + x2, dy + y2);
                let (nx, ny) = (dx + x, dy + y);
                out.push(PathCmd::CubicTo(c1x, c1y, c2x, c2y, nx, ny));
                last_ctrl = Some((c2x, c2y));
                cur = (nx, ny);
                last_cmd = Some(c);
            }
            b'Q' | b'q' => {
                let cx = sc.read_number()?;
                let cy = sc.read_number()?;
                let x = sc.read_number()?;
                let y = sc.read_number()?;
                let (dx, dy) = if c == b'q' { cur } else { (0.0, 0.0) };
                let (qcx, qcy) = (dx + cx, dy + cy);
                let (nx, ny) = (dx + x, dy + y);
                out.push(PathCmd::QuadTo(qcx, qcy, nx, ny));
                last_ctrl = Some((qcx, qcy));
                cur = (nx, ny);
                last_cmd = Some(c);
            }
            b'T' | b't' => {
                let x = sc.read_number()?;
                let y = sc.read_number()?;
                let (dx, dy) = if c == b't' { cur } else { (0.0, 0.0) };
                let (qcx, qcy) = match (last_cmd, last_ctrl) {
                    (Some(b'Q' | b'q' | b'T' | b't'), Some((px, py))) => {
                        (2.0 * cur.0 - px, 2.0 * cur.1 - py)
                    }
                    _ => cur,
                };
                let (nx, ny) = (dx + x, dy + y);
                out.push(PathCmd::QuadTo(qcx, qcy, nx, ny));
                last_ctrl = Some((qcx, qcy));
                cur = (nx, ny);
                last_cmd = Some(c);
            }
            b'A' | b'a' => {
                let rx = sc.read_number()?;
                let ry = sc.read_number()?;
                let rot = sc.read_number()?;
                let large = sc.read_flag()?;
                let sweep = sc.read_flag()?;
                let x = sc.read_number()?;
                let y = sc.read_number()?;
                let (nx, ny) = if c == b'a' {
                    (cur.0 + x, cur.1 + y)
                } else {
                    (x, y)
                };
                out.extend(arc_to_cubics(
                    cur.0,
                    cur.1,
                    ArcParams {
                        rx,
                        ry,
                        phi_deg: rot,
                        large_arc: large,
                        sweep,
                    },
                    nx,
                    ny,
                ));
                cur = (nx, ny);
                last_ctrl = None;
                last_cmd = Some(c);
            }
            _ => return err("Invalid SVG geometry"),
        }
    }
    Ok(out)
}

fn path_bounds(cmds: &[PathCmd]) -> Option<(f32, f32, f32, f32)> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut any = false;
    for cmd in cmds {
        for (x, y) in cmd.points() {
            any = true;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    any.then_some((min_x, min_y, max_x, max_y))
}

fn check_bounds(cmds: &[PathCmd]) -> Result<(), SvgError> {
    if let Some((min_x, min_y, max_x, max_y)) = path_bounds(cmds)
        && (!min_x.is_finite()
            || !min_y.is_finite()
            || !max_x.is_finite()
            || !max_y.is_finite()
            || max_x - min_x > 8192.0
            || max_y - min_y > 8192.0)
    {
        return err("SVG geometry is too large");
    }
    Ok(())
}

fn rect_path(x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32) -> Vec<PathCmd> {
    if w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let rx = rx.clamp(0.0, w / 2.0);
    let ry = ry.clamp(0.0, h / 2.0);
    if rx <= 0.0 || ry <= 0.0 {
        return vec![
            PathCmd::MoveTo(x, y),
            PathCmd::LineTo(x + w, y),
            PathCmd::LineTo(x + w, y + h),
            PathCmd::LineTo(x, y + h),
            PathCmd::Close,
        ];
    }
    let kx = rx * 0.552_284_8;
    let ky = ry * 0.552_284_8;
    vec![
        PathCmd::MoveTo(x + rx, y),
        PathCmd::LineTo(x + w - rx, y),
        PathCmd::CubicTo(x + w - rx + kx, y, x + w, y + ry - ky, x + w, y + ry),
        PathCmd::LineTo(x + w, y + h - ry),
        PathCmd::CubicTo(
            x + w,
            y + h - ry + ky,
            x + w - rx + kx,
            y + h,
            x + w - rx,
            y + h,
        ),
        PathCmd::LineTo(x + rx, y + h),
        PathCmd::CubicTo(x + rx - kx, y + h, x, y + h - ry + ky, x, y + h - ry),
        PathCmd::LineTo(x, y + ry),
        PathCmd::CubicTo(x, y + ry - ky, x + rx - kx, y, x + rx, y),
        PathCmd::Close,
    ]
}

fn ellipse_path(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<PathCmd> {
    if rx <= 0.0 || ry <= 0.0 {
        return Vec::new();
    }
    let kx = rx * 0.552_284_8;
    let ky = ry * 0.552_284_8;
    vec![
        PathCmd::MoveTo(cx + rx, cy),
        PathCmd::CubicTo(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry),
        PathCmd::CubicTo(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy),
        PathCmd::CubicTo(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry),
        PathCmd::CubicTo(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy),
        PathCmd::Close,
    ]
}

/// Parses a passive monochrome SVG icon using the restricted plugin subset.
pub fn parse_svg(svg: &str) -> Result<SvgGraphic, SvgError> {
    if svg.len() > 65536 {
        return err("Plugin SVG exceeds 64 KB");
    }
    let text = svg.trim_start_matches('\u{feff}');
    let mut parser = XmlParser::new(text);
    parser.skip_misc()?;
    let root = parser.parse_element(0)?;
    parser.skip_misc()?;
    if parser.pos < parser.bytes.len() {
        return err("Invalid plugin SVG");
    }
    fn local_name(name: &str) -> &str {
        name.rsplit(':').next().unwrap_or(name)
    }
    if local_name(&root.name) != "svg" {
        return err("Invalid plugin SVG");
    }
    check_attrs(&root)?;
    let vb_text = root
        .attrs
        .iter()
        .find(|(k, _)| k == "viewBox")
        .map(|(_, v)| v.as_str());
    let Some(vb) = vb_text else {
        return err("Plugin SVG requires a valid viewBox");
    };
    let box_nums = parse_numbers(vb)?;
    if box_nums.len() != 4
        || box_nums[2] <= 0.0
        || box_nums[3] <= 0.0
        || box_nums[2] > 512.0
        || box_nums[3] > 512.0
    {
        return err("Plugin SVG requires a valid viewBox");
    }
    let mut parts = Vec::new();
    let mut elements = 0usize;

    fn visit(
        node: &XmlNode,
        inherited_fill: &str,
        inherited_stroke: &str,
        inherited_width: f32,
        depth: usize,
        elements: &mut usize,
        parts: &mut Vec<SvgPart>,
    ) -> Result<(), SvgError> {
        *elements += 1;
        if *elements > 128 || depth > 16 {
            return err("Plugin SVG is too complex");
        }
        check_attrs(node)?;
        let name = node.name.rsplit(':').next().unwrap_or(&node.name);
        let attr = |key: &str| {
            node.attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        let fill = attr("fill").unwrap_or(inherited_fill);
        let stroke = attr("stroke").unwrap_or(inherited_stroke);
        let width = match attr("stroke-width") {
            Some(v) => parse_number(v)?,
            None => inherited_width,
        };
        if !(0.0..=16.0).contains(&width) {
            return err("Invalid SVG stroke width");
        }
        let num = |key: &str, fallback: f32| -> Result<f32, SvgError> {
            match attr(key) {
                Some(v) => parse_number(v),
                None => Ok(fallback),
            }
        };
        match name {
            "svg" | "g" => {
                for child in &node.children {
                    visit(child, fill, stroke, width, depth + 1, elements, parts)?;
                }
                return Ok(());
            }
            "title" | "desc" => return Ok(()),
            "path" => {
                let data = attr("d").unwrap_or("");
                if data.len() > 16384 {
                    return err("SVG path is too complex");
                }
                let cmds = parse_path_data(data)?;
                check_bounds(&cmds)?;
                let even_odd = attr("fill-rule") == Some("evenodd");
                parts.push(SvgPart {
                    path: cmds,
                    fill: fill != "none",
                    stroke: stroke != "none",
                    stroke_width: width,
                    even_odd,
                });
            }
            "rect" => {
                let x = num("x", 0.0)?;
                let y = num("y", 0.0)?;
                let w = num("width", 0.0)?;
                let h = num("height", 0.0)?;
                if w < 0.0 || h < 0.0 {
                    return err("Invalid SVG geometry");
                }
                let rx = num("rx", 0.0)?;
                let ry = match attr("ry") {
                    Some(_) => num("ry", 0.0)?,
                    None => rx,
                };
                if rx < 0.0 || ry < 0.0 {
                    return err("Invalid SVG geometry");
                }
                let cmds = rect_path(x, y, w, h, rx, ry);
                check_bounds(&cmds)?;
                parts.push(SvgPart {
                    path: cmds,
                    fill: fill != "none",
                    stroke: stroke != "none",
                    stroke_width: width,
                    even_odd: false,
                });
            }
            "circle" => {
                let cx = num("cx", 0.0)?;
                let cy = num("cy", 0.0)?;
                let r = num("r", 0.0)?;
                if r < 0.0 {
                    return err("Invalid SVG geometry");
                }
                let cmds = ellipse_path(cx, cy, r, r);
                check_bounds(&cmds)?;
                parts.push(SvgPart {
                    path: cmds,
                    fill: fill != "none",
                    stroke: stroke != "none",
                    stroke_width: width,
                    even_odd: false,
                });
            }
            "ellipse" => {
                let cx = num("cx", 0.0)?;
                let cy = num("cy", 0.0)?;
                let rx = num("rx", 0.0)?;
                let ry = num("ry", 0.0)?;
                if rx < 0.0 || ry < 0.0 {
                    return err("Invalid SVG geometry");
                }
                let cmds = ellipse_path(cx, cy, rx, ry);
                check_bounds(&cmds)?;
                parts.push(SvgPart {
                    path: cmds,
                    fill: fill != "none",
                    stroke: stroke != "none",
                    stroke_width: width,
                    even_odd: false,
                });
            }
            "line" => {
                let x1 = num("x1", 0.0)?;
                let y1 = num("y1", 0.0)?;
                let x2 = num("x2", 0.0)?;
                let y2 = num("y2", 0.0)?;
                let cmds = vec![PathCmd::MoveTo(x1, y1), PathCmd::LineTo(x2, y2)];
                check_bounds(&cmds)?;
                parts.push(SvgPart {
                    path: cmds,
                    fill: false,
                    stroke: stroke != "none",
                    stroke_width: width,
                    even_odd: false,
                });
            }
            "polyline" | "polygon" => {
                let pts = parse_numbers(attr("points").unwrap_or(""))?;
                if pts.len() < 4 || pts.len() % 2 != 0 {
                    return err("Invalid SVG points");
                }
                let mut cmds = Vec::with_capacity(pts.len() / 2 + 1);
                cmds.push(PathCmd::MoveTo(pts[0], pts[1]));
                let (pairs, _) = pts[2..].as_chunks::<2>();
                for chunk in pairs {
                    cmds.push(PathCmd::LineTo(chunk[0], chunk[1]));
                }
                if name == "polygon" {
                    cmds.push(PathCmd::Close);
                }
                check_bounds(&cmds)?;
                parts.push(SvgPart {
                    path: cmds,
                    fill: fill != "none",
                    stroke: stroke != "none",
                    stroke_width: width,
                    even_odd: false,
                });
            }
            _ => return err("Unsupported SVG element"),
        }
        if !node.children.is_empty() {
            return err("Invalid nested SVG element");
        }
        Ok(())
    }

    visit(
        &root,
        "currentColor",
        "none",
        1.75,
        0,
        &mut elements,
        &mut parts,
    )?;
    Ok(SvgGraphic {
        view_box: [box_nums[0], box_nums[1], box_nums[2], box_nums[3]],
        parts,
    })
}

fn build_sk_path(cmds: &[PathCmd]) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for cmd in cmds {
        match *cmd {
            PathCmd::MoveTo(x, y) => pb.move_to(x, y),
            PathCmd::LineTo(x, y) => pb.line_to(x, y),
            PathCmd::QuadTo(cx, cy, x, y) => pb.quad_to(cx, cy, x, y),
            PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => pb.cubic_to(c1x, c1y, c2x, c2y, x, y),
            PathCmd::Close => pb.close(),
        }
    }
    pb.finish()
}

/// Rasterizes an SVG graphic into a monochrome premultiplied RGBA icon of the requested pixel size.
pub fn rasterize_svg(
    graphic: &SvgGraphic,
    width_px: u32,
    height_px: u32,
    color: [u8; 4],
) -> RasterImage {
    let w = width_px.clamp(1, 1024);
    let h = height_px.clamp(1, 1024);
    let vb = graphic.view_box;
    let scale = (f32::from(w as u16) / vb[2]).min(f32::from(h as u16) / vb[3]);
    let tx = (f32::from(w as u16) - vb[2] * scale) / 2.0 - vb[0] * scale;
    let ty = (f32::from(h as u16) - vb[3] * scale) / 2.0 - vb[1] * scale;
    let ts = Transform::from_row(scale, 0.0, 0.0, scale, tx, ty);
    let Some(mut pixmap) = Pixmap::new(w, h) else {
        return RasterImage {
            width: w,
            height: h,
            pixels: Vec::new(),
        };
    };
    let fill_color = Color::from_rgba8(color[0], color[1], color[2], color[3]);
    let mut fill_paint = tiny_skia::Paint {
        anti_alias: true,
        ..Default::default()
    };
    fill_paint.set_color(fill_color);
    let mut stroke_paint = fill_paint.clone();
    stroke_paint.set_color(fill_color);
    for part in &graphic.parts {
        let Some(path) = build_sk_path(&part.path) else {
            continue;
        };
        let rule = if part.even_odd {
            FillRule::EvenOdd
        } else {
            FillRule::Winding
        };
        if part.fill {
            pixmap.fill_path(&path, &fill_paint, rule, ts, None);
        }
        if part.stroke && part.stroke_width > 0.0 {
            let stroke = SkStroke {
                width: part.stroke_width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..SkStroke::default()
            };
            pixmap.stroke_path(&path, &stroke_paint, &stroke, ts, None);
        }
    }
    RasterImage {
        width: w,
        height: h,
        pixels: pixmap.take(),
    }
}
