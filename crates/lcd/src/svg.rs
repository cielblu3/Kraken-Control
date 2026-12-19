//! The few SVG shapes the icons use (rect, circle, path) as one outline to stroke.

use tiny_skia::{Path, PathBuilder, Rect};

/// The outline of an icon's markup, on its 24 x 24 grid.
pub fn icon_path(markup: &str) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for tag in markup.split('<').filter(|t| !t.trim().is_empty()) {
        let name = tag.split_whitespace().next().unwrap_or("");
        let attr = |k: &str| -> Option<String> {
            let needle = format!(" {k}=\"");
            let i = tag.find(&needle)? + needle.len();
            Some(tag[i..].split('"').next()?.to_string())
        };
        let n = |k: &str| attr(k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        match name {
            "rect" => {
                let (x, y, w, h, rx) = (n("x"), n("y"), n("width"), n("height"), n("rx"));
                round_rect(&mut pb, x, y, w, h, rx);
            }
            "circle" => pb.push_circle(n("cx"), n("cy"), n("r")),
            "path" => if let Some(d) = attr("d") { path_data(&mut pb, &d) },
            _ => {}
        }
    }
    pb.finish()
}

/// A rectangle with rounded corners of radius `r`.
pub fn round_rect(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r <= 0.0 { if let Some(rc) = Rect::from_xywh(x, y, w, h) { pb.push_rect(rc); } return; }
    round_rect_xy(pb, x, y, w, h, r, r);
}

/// A rectangle with elliptic corners, as CSS border-radius draws them.
pub fn round_rect_xy(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32) {
    let (rx, ry) = (rx.min(w / 2.0).max(0.0), ry.min(h / 2.0).max(0.0));
    const K: f32 = 0.552_284_8;
    let (kx, ky) = (rx * K, ry * K);
    pb.move_to(x + rx, y);
    pb.line_to(x + w - rx, y);
    pb.cubic_to(x + w - rx + kx, y, x + w, y + ry - ky, x + w, y + ry);
    pb.line_to(x + w, y + h - ry);
    pb.cubic_to(x + w, y + h - ry + ky, x + w - rx + kx, y + h, x + w - rx, y + h);
    pb.line_to(x + rx, y + h);
    pb.cubic_to(x + rx - kx, y + h, x, y + h - ry + ky, x, y + h - ry);
    pb.line_to(x, y + ry);
    pb.cubic_to(x, y + ry - ky, x + rx - kx, y, x + rx, y);
    pb.close();
}

fn numbers(s: &str) -> Vec<f32> {
    // Numbers may run together: "1-2" is 1 and -2, ".5.5" is 0.5 and 0.5. Arc flags may be single digits stuck together.
    let mut out = vec![];
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() || c == b'-' || c == b'+' || c == b'.' {
            let start = i;
            i += 1;
            let mut dot = c == b'.';
            let mut exp = false;
            while i < b.len() {
                let d = b[i];
                if d.is_ascii_digit() { i += 1; }
                else if d == b'.' && !dot && !exp { dot = true; i += 1; }
                else if (d == b'e' || d == b'E') && !exp { exp = true; i += 1; if i < b.len() && (b[i] == b'-' || b[i] == b'+') { i += 1; } }
                else { break; }
            }
            if let Ok(v) = s[start..i].parse() { out.push(v); }
        } else { i += 1; }
    }
    out
}

fn path_data(pb: &mut PathBuilder, d: &str) {
    let (mut cx, mut cy, mut sx, mut sy) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut last_ctrl: Option<(f32, f32)> = None;
    let mut last_quad: Option<(f32, f32)> = None;
    let mut cmds: Vec<(char, Vec<f32>)> = vec![];
    let mut cur: Option<(char, String)> = None;
    for ch in d.chars() {
        if ch.is_ascii_alphabetic() && ch != 'e' && ch != 'E' {
            if let Some((c, s)) = cur.take() { cmds.push((c, numbers(&s))); }
            cur = Some((ch, String::new()));
        } else if let Some((_, s)) = &mut cur { s.push(ch); }
    }
    if let Some((c, s)) = cur.take() { cmds.push((c, numbers(&s))); }
    for (cmd, args) in cmds {
        let rel = cmd.is_ascii_lowercase();
        match cmd.to_ascii_uppercase() {
            'Z' => { pb.close(); cx = sx; cy = sy; last_ctrl = None; last_quad = None; }
            'M' => {
                for (i, p) in args.chunks_exact(2).enumerate() {
                    let (x, y) = if rel { (cx + p[0], cy + p[1]) } else { (p[0], p[1]) };
                    if i == 0 { pb.move_to(x, y); sx = x; sy = y; } else { pb.line_to(x, y); }
                    cx = x; cy = y;
                }
                last_ctrl = None; last_quad = None;
            }
            'L' => { for p in args.chunks_exact(2) { let (x, y) = if rel { (cx + p[0], cy + p[1]) } else { (p[0], p[1]) }; pb.line_to(x, y); cx = x; cy = y; } last_ctrl = None; last_quad = None; }
            'H' => { for &v in &args { cx = if rel { cx + v } else { v }; pb.line_to(cx, cy); } last_ctrl = None; last_quad = None; }
            'V' => { for &v in &args { cy = if rel { cy + v } else { v }; pb.line_to(cx, cy); } last_ctrl = None; last_quad = None; }
            'C' => {
                for p in args.chunks_exact(6) {
                    let o = |i: usize| if rel { (cx + p[i], cy + p[i + 1]) } else { (p[i], p[i + 1]) };
                    let ((x1, y1), (x2, y2), (x, y)) = (o(0), o(2), o(4));
                    pb.cubic_to(x1, y1, x2, y2, x, y);
                    last_ctrl = Some((x2, y2)); cx = x; cy = y;
                }
                last_quad = None;
            }
            'S' => {
                for p in args.chunks_exact(4) {
                    let o = |i: usize| if rel { (cx + p[i], cy + p[i + 1]) } else { (p[i], p[i + 1]) };
                    let ((x2, y2), (x, y)) = (o(0), o(2));
                    let (x1, y1) = last_ctrl.map_or((cx, cy), |(lx, ly)| (2.0 * cx - lx, 2.0 * cy - ly));
                    pb.cubic_to(x1, y1, x2, y2, x, y);
                    last_ctrl = Some((x2, y2)); cx = x; cy = y;
                }
                last_quad = None;
            }
            'Q' => {
                for p in args.chunks_exact(4) {
                    let o = |i: usize| if rel { (cx + p[i], cy + p[i + 1]) } else { (p[i], p[i + 1]) };
                    let ((x1, y1), (x, y)) = (o(0), o(2));
                    pb.quad_to(x1, y1, x, y);
                    last_quad = Some((x1, y1)); cx = x; cy = y;
                }
                last_ctrl = None;
            }
            'T' => {
                for p in args.chunks_exact(2) {
                    let (x, y) = if rel { (cx + p[0], cy + p[1]) } else { (p[0], p[1]) };
                    let (x1, y1) = last_quad.map_or((cx, cy), |(lx, ly)| (2.0 * cx - lx, 2.0 * cy - ly));
                    pb.quad_to(x1, y1, x, y);
                    last_quad = Some((x1, y1)); cx = x; cy = y;
                }
                last_ctrl = None;
            }
            'A' => {
                for p in args.chunks_exact(7) {
                    let (x, y) = if rel { (cx + p[5], cy + p[6]) } else { (p[5], p[6]) };
                    arc(pb, cx, cy, p[0], p[1], p[2], p[3] != 0.0, p[4] != 0.0, x, y);
                    cx = x; cy = y;
                }
                last_ctrl = None; last_quad = None;
            }
            _ => {}
        }
    }
}

/// An SVG arc from (x1, y1) to (x2, y2), as cubic curves.
#[allow(clippy::too_many_arguments)]
pub fn arc(pb: &mut PathBuilder, x1: f32, y1: f32, rx: f32, ry: f32, rot: f32, large: bool, sweep: bool, x2: f32, y2: f32) {
    let (mut rx, mut ry) = (rx.abs() as f64, ry.abs() as f64);
    if rx == 0.0 || ry == 0.0 || (x1 == x2 && y1 == y2) { pb.line_to(x2, y2); return; }
    let phi = (rot as f64).to_radians();
    let (s, c) = phi.sin_cos();
    let (dx, dy) = ((x1 - x2) as f64 / 2.0, (y1 - y2) as f64 / 2.0);
    let (x1p, y1p) = (c * dx + s * dy, -s * dx + c * dy);
    let l = x1p * x1p / (rx * rx) + y1p * y1p / (ry * ry);
    if l > 1.0 { rx *= l.sqrt(); ry *= l.sqrt(); }
    let num = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut k = if den == 0.0 { 0.0 } else { (num / den).sqrt() };
    if large == sweep { k = -k; }
    let (cxp, cyp) = (k * rx * y1p / ry, -k * ry * x1p / rx);
    let (cx, cy) = (c * cxp - s * cyp + (x1 + x2) as f64 / 2.0, s * cxp + c * cyp + (y1 + y2) as f64 / 2.0);
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let t1 = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dt = angle((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
    if !sweep && dt > 0.0 { dt -= std::f64::consts::TAU; } else if sweep && dt < 0.0 { dt += std::f64::consts::TAU; }
    let n = (dt.abs() / (std::f64::consts::FRAC_PI_2) ).ceil().max(1.0) as usize;
    let step = dt / n as f64;
    let kk = 4.0 / 3.0 * (step / 4.0).tan();
    let pt = |t: f64| { let (st, ct) = t.sin_cos(); (cx + rx * ct * c - ry * st * s, cy + rx * ct * s + ry * st * c) };
    let der = |t: f64| { let (st, ct) = t.sin_cos(); (-rx * st * c - ry * ct * s, -rx * st * s + ry * ct * c) };
    let mut t = t1;
    for _ in 0..n {
        let (p0, d0) = (pt(t), der(t));
        let t2 = t + step;
        let (p3, d3) = (pt(t2), der(t2));
        pb.cubic_to((p0.0 + kk * d0.0) as f32, (p0.1 + kk * d0.1) as f32, (p3.0 - kk * d3.0) as f32, (p3.1 - kk * d3.1) as f32, p3.0 as f32, p3.1 as f32);
        t = t2;
    }
}
