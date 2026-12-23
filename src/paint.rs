//! Drawing into a picture in memory: smooth shapes by distance, text by Windows.
//! Coordinates are in units of 1/96 inch and are scaled to the display here.

use crate::util::wide;
use crate::win::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rc { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

pub const fn rc(x: f32, y: f32, w: f32, h: f32) -> Rc { Rc { x, y, w, h } }

impl Rc {
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
    pub fn has(&self, x: f32, y: f32) -> bool { x >= self.x && y >= self.y && x < self.right() && y < self.bottom() }
    pub fn grow(&self, d: f32) -> Rc { rc(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d) }
    pub fn meets(&self, o: &Rc) -> bool { self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom() }
    pub fn and(&self, o: &Rc) -> Rc {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        rc(x, y, (self.right().min(o.right()) - x).max(0.0), (self.bottom().min(o.bottom()) - y).max(0.0))
    }
    /// The smallest rectangle holding both; an empty one counts as nothing.
    pub fn or(&self, o: &Rc) -> Rc {
        if self.w <= 0.0 || self.h <= 0.0 { return *o; }
        if o.w <= 0.0 || o.h <= 0.0 { return *self; }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        rc(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    pub fn holds(&self, o: &Rc) -> bool { o.x >= self.x - 0.5 && o.y >= self.y - 0.5 && o.right() <= self.right() + 0.5 && o.bottom() <= self.bottom() + 0.5 }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Font { Small, Normal, Bold, Medium, Heading, Title, Huge, Fine, Page, Big, Mid, Thin }
const COUNT: usize = 12;
const FONTS: [(f32, i32); COUNT] = [(11.0, 400), (13.0, 400), (13.0, 600), (14.0, 400), (16.0, 600), (20.0, 600), (60.0, 300), (12.0, 400), (26.0, 600), (30.0, 600), (22.0, 600), (24.0, 300)];

#[derive(Clone, Copy, PartialEq)]
pub enum Align { Left, Center, Right }

pub struct Canvas {
    pub dc: H,
    bitmap: H,
    old: H,
    px: *mut u32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    /// Windows' backdrop shows through the window, see `through`.
    pub glass: bool,
    fonts: [H; COUNT],
    clip: RECT,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
            for f in self.fonts { DeleteObject(f); }
        }
    }
}

fn header(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO { size: 40, width: w, height: -h, planes: 1, bits: 32, compression: 0, image_size: 0, xppm: 0, yppm: 0, used: 0, important: 0, masks: [0; 3] }
}

/// Marks a pixel of a picture, which nothing shows through.
const SOLID: u32 = 0xFF00_0000;

/// A pixel as Windows mixes it with its backdrop: the opacity on top, and the color already multiplied by it.
/// The window's background lets most of the backdrop through; what is brighter lies on it as light, more solid the brighter it is.
pub fn through(p: u32) -> u32 {
    const BACK: [u32; 3] = [crate::ui::BACK >> 16, crate::ui::BACK >> 8 & 255, crate::ui::BACK & 255];
    /// How much of the background's own color stays, of 256.
    const TINT: u32 = 90;
    if p & SOLID != 0 { return p | SOLID; }
    let c = [p >> 16 & 255, p >> 8 & 255, p & 255];
    let (most, base) = (c[0].max(c[1]).max(c[2]), BACK[2]);
    let (a, light) = if most >= base { (TINT + (256 - TINT) * (most - base) / (255 - base), true) } else { (TINT + (256 - TINT) * (base - most) / base / 2, false) };
    let a = a.min(255);
    let mix = |i: usize| ((BACK[i] * TINT * (256 - a) / (256 - TINT) >> 8) + if light { c[i].saturating_sub(BACK[i]) } else { 0 }).min(a);
    a << 24 | mix(0) << 16 | mix(1) << 8 | mix(2)
}

impl Canvas {
    pub fn new(scale: f32) -> Canvas {
        unsafe {
            let dc = CreateCompatibleDC(0);
            SetBkMode(dc, 1);
            const CLEARTYPE: u32 = 5;
            let make = |name: &str, size: f32, weight| CreateFontW(-(size * scale).round() as i32, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, CLEARTYPE, 0, wide(name).as_ptr());
            let fonts = FONTS.map(|(size, weight)| {
                // The font of Windows 11, which has a cut for text and one for large sizes; Windows 10 has only the older one.
                let cut = match weight { 600 => " Semibold", 300 => " Light", _ => "" };
                let new = format!("Segoe UI Variable {}{cut}", if size >= 20.0 { "Display" } else { "Text" });
                let f = make(&new, size, weight);
                let old = SelectObject(dc, f);
                let mut got = [0u16; 64];
                GetTextFaceW(dc, 64, got.as_mut_ptr());
                SelectObject(dc, old);
                if crate::util::narrow(&got).eq_ignore_ascii_case(&new) { return f; }
                DeleteObject(f);
                make(&format!("Segoe UI{cut}"), size, weight)
            });
            let mut c = Canvas { dc, bitmap: 0, old: 0, px: std::ptr::null_mut(), w: 0, h: 0, scale, glass: false, fonts, clip: RECT::default() };
            c.resize(1, 1);
            c
        }
    }

    /// Size in display pixels.
    pub fn resize(&mut self, w: i32, h: i32) {
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) == (self.w, self.h) { return; }
        unsafe {
            let mut px = std::ptr::null_mut();
            let b = CreateDIBSection(self.dc, &header(w, h), 0, &mut px, 0, 0);
            if b == 0 { return; }
            let old = SelectObject(self.dc, b);
            if self.bitmap == 0 { self.old = old; } else { DeleteObject(self.bitmap); }
            (self.bitmap, self.px, self.w, self.h) = (b, px, w, h);
        }
        self.set_clip(None);
    }

    /// Replaces all pixels with these (0x00RRGGBB, as many as the canvas has).
    pub fn put_all(&mut self, px: &[u32]) {
        let n = (self.w * self.h) as usize;
        unsafe { GdiFlush(); std::slice::from_raw_parts_mut(self.px, n).copy_from_slice(&px[..n]); }
    }

    /// A copy of the pixels, as 0x00RRGGBB.
    pub fn pixels(&self) -> Vec<u32> {
        unsafe { GdiFlush(); std::slice::from_raw_parts(self.px, (self.w * self.h) as usize).iter().map(|p| p & 0xFFFFFF).collect() }
    }

    pub fn to_px(&self, r: Rc) -> RECT {
        let s = self.scale;
        RECT { l: (r.x * s).floor() as i32, t: (r.y * s).floor() as i32, r: (r.right() * s).ceil() as i32, b: (r.bottom() * s).ceil() as i32 }
    }

    /// Limits drawing to a rectangle.
    pub fn set_clip(&mut self, r: Option<Rc>) {
        let c = r.map_or(RECT { l: 0, t: 0, r: self.w, b: self.h }, |r| self.to_px(r));
        self.clip = RECT { l: c.l.clamp(0, self.w), t: c.t.clamp(0, self.h), r: c.r.clamp(0, self.w), b: c.b.clamp(0, self.h) };
        unsafe {
            SelectClipRgn(self.dc, 0);
            IntersectClipRect(self.dc, self.clip.l, self.clip.t, self.clip.r, self.clip.b);
        }
    }

    fn blend(&mut self, x: i32, y: i32, color: u32, a: f32) {
        if a <= 0.0 { return; }
        let p = unsafe { &mut *self.px.add((y * self.w + x) as usize) };
        if a >= 1.0 { *p = color; return; }
        let k = (a * 256.0) as u32;
        let mix = |m: u32| (((*p & m) as u64 * (256 - k) as u64 + (color & m) as u64 * k as u64) >> 8) as u32 & m;
        *p = mix(0xFF00FF) | mix(0x00FF00) | *p & SOLID;
    }

    /// Colors every pixel near a box by a function of its distance from the shape's edge (negative inside).
    fn shape(&mut self, r: Rc, color: u32, alpha: f32, distance: impl Fn(f32, f32) -> f32) {
        unsafe { GdiFlush() };
        let b = self.to_px(r.grow(1.0));
        let c = self.clip;
        for y in b.t.max(c.t)..b.b.min(c.b) {
            for x in b.l.max(c.l)..b.r.min(c.r) {
                let d = distance(x as f32 + 0.5, y as f32 + 0.5);
                self.blend(x, y, color, (0.5 - d).clamp(0.0, 1.0) * alpha);
            }
        }
    }

    pub fn fill(&mut self, r: Rc, color: u32) {
        unsafe { GdiFlush() };
        let s = self.scale;
        let c = self.clip;
        let (l, rr) = (((r.x * s).round() as i32).max(c.l), ((r.right() * s).round() as i32).min(c.r));
        if rr <= l { return; }
        for y in ((r.y * s).round() as i32).max(c.t)..((r.bottom() * s).round() as i32).min(c.b) {
            unsafe { std::slice::from_raw_parts_mut(self.px.add((y * self.w + l) as usize), (rr - l) as usize) }.fill(color);
        }
    }

    /// Moves the pixels in a rectangle up by `dy` rows, or down when it is negative. The rows it leaves are as they were.
    pub fn shift_rows(&mut self, r: RECT, dy: i32) {
        unsafe { GdiFlush() };
        let (l, rr) = (r.l.max(0), r.r.min(self.w));
        let (t, b) = (r.t.max(0), r.b.min(self.h));
        let n = (rr - l).max(0) as usize;
        if n == 0 || dy == 0 || dy.abs() >= b - t { return; }
        let rows: Box<dyn Iterator<Item = i32>> = if dy > 0 { Box::new(t..b - dy) } else { Box::new((t - dy..b).rev()) };
        for y in rows { unsafe { std::ptr::copy(self.px.add(((y + dy) * self.w + l) as usize), self.px.add((y * self.w + l) as usize), n) }; }
    }

    /// The pixels of a rectangle, row by row.
    pub fn copy_out(&self, r: RECT) -> Vec<u32> {
        unsafe { GdiFlush() };
        let mut v = Vec::with_capacity(((r.r - r.l) * (r.b - r.t)).max(0) as usize);
        for y in r.t..r.b { v.extend_from_slice(unsafe { std::slice::from_raw_parts(self.px.add((y * self.w + r.l) as usize), (r.r - r.l) as usize) }); }
        v
    }

    /// Puts pixels saved from `at` back, `dy` rows lower, over `back` at `alpha`; only within `only`.
    pub fn fade_in(&mut self, at: RECT, saved: &[u32], dy: i32, back: u32, alpha: f32, only: RECT) {
        unsafe { GdiFlush() };
        let (l, r) = (at.l.max(only.l).max(0), at.r.min(only.r).min(self.w));
        let (t, b) = (at.t.max(only.t).max(0), at.b.min(only.b).min(self.h));
        if r <= l { return; }
        let k = (alpha.clamp(0.0, 1.0) * 256.0) as u64;
        let (br, bg) = ((back & 0xFF00FF) as u64 * (256 - k), (back & 0x00FF00) as u64 * (256 - k));
        let sw = (at.r - at.l) as usize;
        for y in t..b {
            let row = unsafe { std::slice::from_raw_parts_mut(self.px.add((y * self.w + l) as usize), (r - l) as usize) };
            let sy = y - dy;
            if sy < at.t { row.fill(back); continue; }
            let src = &saved[(sy - at.t) as usize * sw + (l - at.l) as usize..][..(r - l) as usize];
            for (p, s) in row.iter_mut().zip(src) {
                *p = (((((*s & 0xFF00FF) as u64 * k + br) >> 8) & 0xFF00FF) | ((((*s & 0x00FF00) as u64 * k + bg) >> 8) & 0x00FF00)) as u32 | *s & SOLID;
            }
        }
    }

    /// A filled rectangle with round corners.
    pub fn round(&mut self, r: Rc, radius: f32, color: u32, alpha: f32) {
        let s = self.scale;
        let (cx, cy, hw, hh) = ((r.x + r.w / 2.0) * s, (r.y + r.h / 2.0) * s, r.w / 2.0 * s, r.h / 2.0 * s);
        let k = (radius * s).min(hw).min(hh);
        if alpha >= 1.0 && k + 2.0 < hh && r.h > 60.0 {
            // Large panels: plain rows between the round ends.
            let e = (k / s).ceil() + 1.0;
            self.fill(rc(r.x, r.y + e, r.w, r.h - 2.0 * e), color);
            let d = move |x: f32, y: f32| box_distance(x - cx, y - cy, hw, hh, k);
            self.shape_within(rc(r.x, r.y, r.w, e), color, d);
            self.shape_within(rc(r.x, r.bottom() - e, r.w, e), color, d);
            return;
        }
        self.round_rows(r, (cx, cy, hw, hh, k), color, alpha, None);
    }

    /// A round rectangle, row by row: the part surely inside is filled (or, for an outline of this width, skipped)
    /// without working out each pixel's distance, which only the edges need.
    fn round_rows(&mut self, r: Rc, (cx, cy, hw, hh, k): (f32, f32, f32, f32, f32), color: u32, alpha: f32, ring: Option<f32>) {
        unsafe { GdiFlush() };
        let b = self.to_px(r.grow(1.0));
        let c = self.clip;
        let (l, rr) = (b.l.max(c.l), b.r.min(c.r));
        let half = ring.unwrap_or(0.0) / 2.0;
        for y in b.t.max(c.t)..b.b.min(c.b) {
            let fy = y as f32 + 0.5 - cy;
            let span = inside_half(fy, hw, hh, k, if ring.is_some() { 2.0 * half + 1.0 } else { 1.0 });
            // The columns surely inside: filled at once, or for an outline jumped over.
            let (a, b) = if span > 0.0 { (((cx - span).ceil() as i32).max(l), ((cx + span).floor() as i32).min(rr)) } else { (rr, rr) };
            let mut x = l;
            while x < rr {
                if x == a && b > a {
                    if ring.is_none() {
                        if alpha >= 1.0 { unsafe { std::slice::from_raw_parts_mut(self.px.add((y * self.w + a) as usize), (b - a) as usize) }.fill(color); }
                        else { for i in a..b { self.blend(i, y, color, alpha); } }
                    }
                    x = b;
                    continue;
                }
                let fx = x as f32 + 0.5 - cx;
                x += 1;
                let d = box_distance(fx, fy, hw, hh, k);
                let d = if ring.is_some() { (d + half).abs() - half } else { d };
                self.blend(x - 1, y, color, (0.5 - d).clamp(0.0, 1.0) * alpha);
            }
        }
    }

    fn shape_within(&mut self, r: Rc, color: u32, d: impl Fn(f32, f32) -> f32) {
        let keep = self.clip;
        let s = self.scale;
        let (t, b) = ((r.y * s).round() as i32, (r.bottom() * s).round() as i32);
        self.clip.t = keep.t.max(t);
        self.clip.b = keep.b.min(b);
        self.shape(r, color, 1.0, d);
        self.clip = keep;
    }

    /// The outline of a rectangle with round corners, drawn inside it.
    pub fn outline(&mut self, r: Rc, radius: f32, width: f32, color: u32, alpha: f32) {
        let s = self.scale;
        let (cx, cy, hw, hh, half) = ((r.x + r.w / 2.0) * s, (r.y + r.h / 2.0) * s, r.w / 2.0 * s, r.h / 2.0 * s, width * s / 2.0);
        let k = (radius * s).min(hw).min(hh);
        self.round_rows(r, (cx, cy, hw, hh, k), color, alpha, Some(half * 2.0));
    }

    pub fn disc(&mut self, x: f32, y: f32, radius: f32, color: u32) { self.round(rc(x - radius, y - radius, 2.0 * radius, 2.0 * radius), radius, color, 1.0); }

    /// Darkens everything outside a circle.
    pub fn shade_outside(&mut self, r: Rc, x: f32, y: f32, radius: f32, color: u32, alpha: f32) {
        let s = self.scale;
        self.shape(r, color, alpha, |px, py| radius * s - (px - x * s).hypot(py - y * s));
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, color: u32) {
        let s = self.scale;
        let (ax, ay, bx, by) = (a.0 * s, a.1 * s, b.0 * s, b.1 * s);
        let (dx, dy) = (bx - ax, by - ay);
        let len = (dx * dx + dy * dy).max(1e-6);
        let r = rc(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs()).grow(width);
        self.shape(r, color, 1.0, |x, y| {
            let t = (((x - ax) * dx + (y - ay) * dy) / len).clamp(0.0, 1.0);
            (x - ax - t * dx).hypot(y - ay - t * dy) - width * s / 2.0
        });
    }

    /// Tints the area between a line, given by its points from left to right, and a lower edge.
    pub fn under(&mut self, points: &[(f32, f32)], bottom: f32, color: u32, alpha: f32) {
        unsafe { GdiFlush() };
        let s = self.scale;
        for p in points.windows(2) {
            let (a, b) = (p[0], p[1]);
            for x in ((a.0 * s).round() as i32).max(self.clip.l)..((b.0 * s).round() as i32).min(self.clip.r) {
                let t = ((x as f32 / s - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
                let y = a.1 + (b.1 - a.1) * t;
                for y in ((y * s).round() as i32).max(self.clip.t)..((bottom * s).round() as i32).min(self.clip.b) { self.blend(x, y, color, alpha); }
            }
        }
    }

    fn font(&self, f: Font) { unsafe { SelectObject(self.dc, self.fonts[f as usize]) }; }

    /// Size of a text, wrapped to `width` when given.
    pub fn measure(&self, t: &str, f: Font, width: Option<f32>) -> (f32, f32) {
        if t.is_empty() { return (0.0, 0.0); } // Windows would read past the end of nothing
        const MEASURE: u32 = 0x400 | 0x800; // without prefixes
        const WRAP: u32 = 0x10;
        self.font(f);
        let w: Vec<u16> = t.encode_utf16().collect();
        let mut r = RECT { l: 0, t: 0, r: width.map_or(0, |w| (w * self.scale) as i32), b: 0 };
        unsafe { DrawTextW(self.dc, w.as_ptr(), w.len() as i32, &mut r, MEASURE | if width.is_some() { WRAP } else { 0x20 }) };
        (r.r as f32 / self.scale, r.b as f32 / self.scale)
    }

    /// Text in a rectangle: one line in the middle of its height, or wrapped from the top.
    pub fn text(&mut self, r: Rc, t: &str, f: Font, color: u32, align: Align, wrap: bool) {
        let p = self.to_px(r);
        let c = self.clip;
        if t.is_empty() || p.l >= c.r || p.r <= c.l || p.t >= c.b || p.b <= c.t { return; }
        const ONE_LINE: u32 = 0x20 | 4 | 0x100 | 0x8000; // centered in the height, not cut off there, with an ellipsis when too long
        const WRAP: u32 = 0x10;
        const NO_PREFIX: u32 = 0x800;
        self.font(f);
        let w: Vec<u16> = t.encode_utf16().collect();
        let mut q = p;
        if !wrap { q.t -= 8; q.b += 8; } // room for letters taller than the rectangle
        unsafe {
            SetTextColor(self.dc, color >> 16 & 255 | color & 0xFF00 | (color & 255) << 16);
            DrawTextW(self.dc, w.as_ptr(), w.len() as i32, &mut q, NO_PREFIX | align as u32 | if wrap { WRAP } else { ONE_LINE });
        }
    }

    pub fn icon(&mut self, icon: H, r: Rc) {
        let p = self.to_px(r);
        unsafe { DrawIconEx(self.dc, p.l, p.t, icon, p.r - p.l, p.b - p.t, 0, 0, 3) };
    }

    /// Puts pixels (0x00RRGGBB, `size` display pixels square) at a place.
    pub fn picture(&mut self, x: f32, y: f32, size: i32, px: &[u32]) {
        unsafe { SetDIBitsToDevice(self.dc, (x * self.scale).round() as i32, (y * self.scale).round() as i32, size as u32, size as u32, 0, 0, 0, size as u32, px.as_ptr() as *const _, &header(size, size), 0) };
    }

    /// Puts pixels (0x00RRGGBB, w x h display pixels) at a place.
    pub fn picture_wh(&mut self, x: f32, y: f32, w: i32, h: i32, px: &[u32]) {
        unsafe { SetDIBitsToDevice(self.dc, (x * self.scale).round() as i32, (y * self.scale).round() as i32, w as u32, h as u32, 0, 0, 0, h as u32, px.as_ptr() as *const _, &header(w, h), 0) };
    }

    /// Puts a picture from `small_colors`, w x h display pixels, at a place, with round corners.
    pub fn rect_picture(&mut self, x: f32, y: f32, w: usize, h: usize, px: &[u16]) {
        unsafe { GdiFlush() };
        let (x0, y0) = ((x * self.scale).round() as i32, (y * self.scale).round() as i32);
        let color = |v: u16| { let v = v as u32; (v & 0xF800) << 8 | (v & 0xE000) << 3 | (v & 0x7E0) << 5 | (v & 0x600) >> 1 | (v & 0x1F) << 3 | (v & 0x1C) >> 2 };
        let r = 8.0 * self.scale;
        let (wi, hi) = (w as i32, h as i32);
        for row in (self.clip.t - y0).max(0)..(self.clip.b - y0).min(hi) {
            let fy = row as f32 + 0.5;
            let ry = (r - fy).max(fy - (h as f32 - r));
            let inset = if ry > 0.0 { (r - (r * r - ry * ry).max(0.0).sqrt()).ceil() as i32 } else { 0 };
            let (l, rr) = ((self.clip.l - x0).max(inset), (self.clip.r - x0).min(wi - inset));
            if l >= rr { continue; }
            let from = &px[row as usize * w..][..w];
            let to = unsafe { std::slice::from_raw_parts_mut(self.px.add(((y0 + row) * self.w + x0 + l) as usize), (rr - l) as usize) };
            for (t, &f) in to.iter_mut().zip(&from[l as usize..rr as usize]) { *t = color(f) | SOLID; }
        }
    }

    /// Puts a picture from `small_colors` at a place, cut to a circle on a plain background.
    pub fn round_picture(&mut self, x: f32, y: f32, size: usize, px: &[u16], back: u32) {
        unsafe { GdiFlush() };
        let (x0, y0) = ((x * self.scale).round() as i32, (y * self.scale).round() as i32);
        let c = size as f32 / 2.0;
        let color = |v: u16| { let v = v as u32; (v & 0xF800) << 8 | (v & 0xE000) << 3 | (v & 0x7E0) << 5 | (v & 0x600) >> 1 | (v & 0x1F) << 3 | (v & 0x1C) >> 2 };
        let n = size as i32;
        let (first, last) = ((self.clip.l - x0).max(0), (self.clip.r - x0).min(n));
        for row in (self.clip.t - y0).max(0)..(self.clip.b - y0).min(n) {
            let dy = row as f32 + 0.5 - c;
            let half = |r: f32| (r * r - dy * dy).max(0.0).sqrt();
            // The smooth edge, then the plain inside, then the edge again.
            let (outer, inner) = (half(c), half(c - 2.0) - 1.0);
            let col = |x: f32| (x as i32).clamp(first, last.max(first));
            let (l, r) = (col(c - outer - 1.0), col(c + outer + 1.0));
            let (il, ir) = if inner > 0.0 { (col(c - inner).max(l), col(c + inner).min(r)) } else { (r, r) };
            let from = &px[row as usize * size..][..size];
            if il < ir {
                let to = unsafe { std::slice::from_raw_parts_mut(self.px.add(((y0 + row) * self.w + x0 + il) as usize), (ir - il) as usize) };
                for (t, &v) in to.iter_mut().zip(&from[il as usize..ir as usize]) { *t = color(v) | SOLID; }
            }
            for x in (l..il).chain(ir.max(il)..r) {
                self.blend(x0 + x, y0 + row, back, 1.0);
                self.blend(x0 + x, y0 + row, color(from[x as usize]), c - (x as f32 + 0.5 - c).hypot(dy));
            }
        }
    }

    /// Tints pixels by a coverage mask (0 to 255 for each pixel, w x h) whose corner is at a pixel.
    pub fn mask(&mut self, x: i32, y: i32, w: i32, h: i32, cov: &[u8], color: u32, alpha: f32) {
        unsafe { GdiFlush() };
        let c = self.clip;
        for row in (c.t - y).max(0)..(c.b - y).min(h) {
            for col in (c.l - x).max(0)..(c.r - x).min(w) {
                let a = cov[(row * w + col) as usize];
                if a != 0 { self.blend(x + col, y + row, color, a as f32 / 255.0 * alpha); }
            }
        }
    }

    /// Puts a picture (0x00RRGGBB, sw x sh) into a rectangle of pixels, scaled to fit it, with round corners of `radius` pixels.
    pub fn put_scaled(&mut self, to: RECT, px: &[u32], sw: usize, sh: usize, radius: f32) {
        unsafe { GdiFlush() };
        let c = self.clip;
        let (dw, dh) = ((to.r - to.l).max(1), (to.b - to.t).max(1));
        let (hw, hh) = (dw as f32 / 2.0, dh as f32 / 2.0);
        let k = radius.min(hw).min(hh);
        let xs: Vec<usize> = (0..dw).map(|x| ((x as usize * sw) / dw as usize).min(sw - 1)).collect();
        for y in to.t.max(c.t)..to.b.min(c.b) {
            let sy = (((y - to.t) as usize * sh) / dh as usize).min(sh - 1);
            let row = &px[sy * sw..][..sw];
            let fy = (y - to.t) as f32 + 0.5 - hh;
            // The part of the row surely inside the corners is copied straight; only the edges are worked out.
            let span = inside_half(fy, hw, hh, k, 1.0);
            let (a, b) = (((hw - span).ceil() as i32 + to.l).max(c.l), ((hw + span).floor() as i32 + to.l).min(c.r));
            if span > 0.0 && b > a {
                let out = unsafe { std::slice::from_raw_parts_mut(self.px.add((y * self.w + a) as usize), (b - a) as usize) };
                if sw == dw as usize { for (o, v) in out.iter_mut().zip(&row[(a - to.l) as usize..]) { *o = v | SOLID; } }
                else { for (o, x) in out.iter_mut().zip(a..b) { *o = row[xs[(x - to.l) as usize]] | SOLID; } }
            }
            for x in to.l.max(c.l)..to.r.min(c.r) {
                if span > 0.0 && x >= a && x < b { continue; }
                let v = row[xs[(x - to.l) as usize]];
                let fx = (x - to.l) as f32 + 0.5 - hw;
                let d = box_distance(fx, fy, hw, hh, k);
                if d <= -0.5 { unsafe { *self.px.add((y * self.w + x) as usize) = v | SOLID; } } else { self.blend(x, y, v, (0.5 - d).clamp(0.0, 1.0)); }
            }
        }
    }

    /// Text in a font made elsewhere, in one line in the middle of the rectangle.
    pub fn text_in(&mut self, r: Rc, t: &str, font: H, color: u32, align: Align) {
        let p = self.to_px(r);
        let c = self.clip;
        if t.is_empty() || font == 0 || p.l >= c.r || p.r <= c.l || p.t >= c.b || p.b <= c.t { return; }
        let w: Vec<u16> = t.encode_utf16().collect();
        let mut q = p;
        q.t -= 8; q.b += 8;
        unsafe {
            SelectObject(self.dc, font);
            SetTextColor(self.dc, color >> 16 & 255 | color & 0xFF00 | (color & 255) << 16);
            DrawTextW(self.dc, w.as_ptr(), w.len() as i32, &mut q, 0x800 | align as u32 | 0x20 | 4 | 0x100 | 0x8000);
        }
    }

    /// Whether drawing now reaches all of this rectangle.
    pub fn clip_has(&self, r: RECT) -> bool { self.clip.l <= r.l && self.clip.t <= r.t && self.clip.r >= r.r && self.clip.b >= r.b }

    /// The pixels of a rectangle inside the canvas, to put back later with `put`.
    pub fn grab(&self, r: RECT) -> Vec<u32> {
        unsafe { GdiFlush() };
        let (l, t, rr, b) = (r.l.max(0), r.t.max(0), r.r.min(self.w), r.b.min(self.h));
        let mut out = Vec::with_capacity(((rr - l).max(0) * (b - t).max(0)) as usize);
        for y in t..b { out.extend_from_slice(unsafe { std::slice::from_raw_parts(self.px.add((y * self.w + l) as usize), (rr - l).max(0) as usize) }); }
        out
    }

    /// Puts back pixels from `grab` of the same rectangle, within the clip.
    pub fn put(&mut self, r: RECT, px: &[u32]) {
        unsafe { GdiFlush() };
        let (l, t, rr, b) = (r.l.max(0), r.t.max(0), r.r.min(self.w), r.b.min(self.h));
        let w = (rr - l).max(0) as usize;
        if w == 0 || px.len() < w * (b - t).max(0) as usize { return; }
        let c = self.clip;
        let (cl, cr) = (l.max(c.l), rr.min(c.r));
        if cr <= cl { return; }
        for y in t.max(c.t)..b.min(c.b) {
            let row = &px[(y - t) as usize * w..][..w];
            unsafe { std::slice::from_raw_parts_mut(self.px.add((y * self.w + cl) as usize), (cr - cl) as usize) }.copy_from_slice(&row[(cl - l) as usize..(cr - l) as usize]);
        }
    }

    /// Copies the finished part to a window.
    pub fn show(&self, dc: H, r: RECT) {
        const COPY: u32 = 0xCC0020;
        let r = RECT { l: r.l.max(0), t: r.t.max(0), r: r.r.min(self.w), b: r.b.min(self.h) };
        let (w, h) = (r.r - r.l, r.b - r.t);
        if w <= 0 || h <= 0 { return; }
        unsafe {
            if !self.glass { BitBlt(dc, r.l, r.t, w, h, self.dc, r.l, r.t, COPY); return; }
            GdiFlush();
            let mut px: *mut u32 = std::ptr::null_mut();
            let from = CreateCompatibleDC(dc);
            let b = CreateDIBSection(from, &header(w, h), 0, &mut px, 0, 0);
            if b != 0 {
                for y in 0..h {
                    let row = std::slice::from_raw_parts(self.px.add(((r.t + y) * self.w + r.l) as usize), w as usize);
                    let to = std::slice::from_raw_parts_mut(px.add((y * w) as usize), w as usize);
                    // Most of a row is one color after another.
                    let mut last = (row[0], through(row[0]));
                    for (t, &p) in to.iter_mut().zip(row) { if p != last.0 { last = (p, through(p)); } *t = last.1; }
                }
                let old = SelectObject(from, b);
                BitBlt(dc, r.l, r.t, w, h, from, 0, 0, COPY);
                SelectObject(from, old);
                DeleteObject(b);
            }
            DeleteDC(from);
        }
    }

    /// Color of one pixel, for checks.
    pub fn pixel(&self, x: i32, y: i32) -> u32 { unsafe { GdiFlush(); *self.px.add((y * self.w + x) as usize) & 0xFFFFFF } }
}

/// Half the width of the part of a row (`dy` from the middle) that lies at least `inset` inside a round rectangle; below 0 when none does.
fn inside_half(dy: f32, hw: f32, hh: f32, k: f32, inset: f32) -> f32 {
    let dy = dy.abs();
    if dy > hh - inset { return -1.0; }
    let straight = hh - k;
    if dy <= straight { return hw - inset; }
    let r = k - inset;
    if r <= 0.0 { return hw - inset; }
    let ddy = dy - straight;
    if ddy >= r { return -1.0; }
    hw - k + (r * r - ddy * ddy).sqrt()
}

fn box_distance(x: f32, y: f32, hw: f32, hh: f32, k: f32) -> f32 {
    let (qx, qy) = (x.abs() - hw + k, y.abs() - hh + k);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - k
}

/// Stores colors in 16 bits, with a fine pattern in place of visible steps.
pub fn small_colors(px: &[u32], size: usize) -> Vec<u16> {
    px.iter().enumerate().map(|(i, p)| {
        let d = crate::media::bayer(i % size, i / size); // -32 to 31
        let near = |s: u32, d: i32, max: i32| (((p >> s & 255) as i32 * max * 64 + 255 * 32 + d * 255) / (255 * 64)).clamp(0, max) as u16;
        near(16, d, 31) << 11 | near(8, d, 63) << 5 | near(0, d, 31)
    }).collect()
}