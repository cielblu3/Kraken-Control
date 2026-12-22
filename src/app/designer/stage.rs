//! The view in the middle: the screen with the layout, and moving, resizing and turning what is on it.

use super::*;

const VIEW_ID: u32 = 100;
const FLOAT: u32 = 110;

/// A box on the screen, in its pixels.
#[derive(Clone, Copy, Debug, Default)]
pub struct B { pub l: f32, pub r: f32, pub t: f32, pub b: f32 }

impl B {
    fn w(&self) -> f32 { self.r - self.l }
    fn h(&self) -> f32 { self.b - self.t }
    fn x(&self) -> f32 { (self.l + self.r) / 2.0 }
    fn y(&self) -> f32 { (self.t + self.b) / 2.0 }
    fn moved(&self, dx: f32, dy: f32) -> B { B { l: self.l + dx, r: self.r + dx, t: self.t + dy, b: self.b + dy } }
    // Along an axis (x: true) and across it.
    fn lo(&self, x: bool) -> f32 { if x { self.l } else { self.t } }
    fn hi(&self, x: bool) -> f32 { if x { self.r } else { self.b } }
    fn size(&self, x: bool) -> f32 { self.hi(x) - self.lo(x) }
    fn clo(&self, x: bool) -> f32 { self.lo(!x) }
    fn chi(&self, x: bool) -> f32 { self.hi(!x) }
    fn cmid(&self, x: bool) -> f32 { (self.clo(x) + self.chi(x)) / 2.0 }
}

/// A line that shows why something snapped: across the screen at `at`, or a piece from `from` to `to`.
#[derive(Clone, Debug)]
pub struct Guide { x: bool, at: f32, piece: Option<(f32, f32)>, name: Option<&'static str> }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How { Move, Size(i32, i32), Turn, Band, Pan }

pub struct Drag {
    how: How,
    start: (f32, f32),
    mouse0: (f32, f32),
    was: Vec<Element>,
    list: Vec<usize>,
    whole: B,
    others: Vec<B>,
    size0: (f32, f32),
    c: (f32, f32),
    turn: f32,
    a0: f32,
    moved: bool,
    pressed: Option<usize>,
    pan0: (f32, f32),
    add: Vec<usize>,
}

impl Drag {
    /// The elements being moved, once the mouse has moved.
    pub(super) fn moving_list(&self) -> Option<&[usize]> { (self.how == How::Move && self.moved).then_some(&self.list[..]) }
    /// Resizing or turning: the layout is drawn at a lower resolution until the mouse is let go.
    pub(super) fn draft(&self) -> bool { self.moved && matches!(self.how, How::Size(..) | How::Turn) }
    /// Resizing: each step needs the new size at once.
    pub(super) fn sizing(&self) -> bool { matches!(self.how, How::Size(..)) }
}

const HANDLES: [(i32, i32); 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];

impl Ed {
    /// Puts the screen in the view: all of it, or as zoomed and moved.
    pub(super) fn layout_view(&mut self) {
        let v = self.view;
        let whole = ((v.w - 88.0) / self.sw).min((v.h - 44.0 - 60.0 - 20.0) / self.sh).min(2.0);
        let whole = if whole > 0.0 { whole } else { 1.0 };
        let k = self.zoom.unwrap_or(whole);
        if self.zoom.is_none() { self.pan = (0.0, 0.0); }
        if (k - self.k).abs() > 1e-4 { self.stage_dirty = true; }
        self.k = k;
        self.at = (v.x + (v.w - self.sw * k) / 2.0 + self.pan.0, v.y + (v.h - 60.0 + 16.0 - self.sh * k) / 2.0 + self.pan.1);
    }

    /// Zooms, keeping what is at a place of the window (or the middle of the view) where it is.
    pub(super) fn zoom_to(&mut self, k: f32, at: Option<(f32, f32)>) {
        let v = self.view;
        let (cx, cy) = at.unwrap_or((v.x + v.w / 2.0, v.y + v.h / 2.0));
        let (x, y) = ((cx - self.at.0) / self.k, (cy - self.at.1) / self.k);
        self.zoom = Some(k.clamp(0.1, 8.0));
        self.layout_view();
        self.pan.0 += cx - (self.at.0 + x * self.k);
        self.pan.1 += cy - (self.at.1 + y * self.k);
        self.layout_view();
        self.redraw();
    }

    fn screen_rect(&self) -> Rc { rc(self.at.0, self.at.1, self.sw * self.k, self.sh * self.k) }
    fn to_stage(&self, p: (f32, f32)) -> (f32, f32) { ((p.0 - self.at.0) / self.k, (p.1 - self.at.1) / self.k) }
    fn to_window(&self, p: (f32, f32)) -> (f32, f32) { (self.at.0 + p.0 * self.k, self.at.1 + p.1 * self.k) }

    /// An element's size as stretched, before turning; None when it is not drawn.
    pub(super) fn size_of(&self, i: usize) -> Option<(f32, f32)> { self.boxes.get(i).copied().flatten() }

    /// The box around an element as it is turned.
    pub(super) fn bbox(&self, i: usize) -> Option<B> {
        let (w0, h0) = self.size_of(i)?;
        let e = &self.l.elements[i];
        let a = e.f("rot").to_radians();
        let (w, h) = ((w0 * a.cos()).abs() + (h0 * a.sin()).abs(), (w0 * a.sin()).abs() + (h0 * a.cos()).abs());
        let (x, y) = (e.f("x") * self.sw, e.f("y") * self.sh);
        Some(B { l: x - w / 2.0, r: x + w / 2.0, t: y - h / 2.0, b: y + h / 2.0 })
    }

    pub(super) fn around(&self, list: &[usize]) -> Option<B> {
        let bs: Vec<B> = list.iter().filter_map(|i| self.bbox(*i)).collect();
        if bs.is_empty() { return None; }
        Some(B { l: bs.iter().map(|b| b.l).fold(f32::MAX, f32::min), r: bs.iter().map(|b| b.r).fold(f32::MIN, f32::max), t: bs.iter().map(|b| b.t).fold(f32::MAX, f32::min), b: bs.iter().map(|b| b.b).fold(f32::MIN, f32::max) })
    }

    /// The frame of what is selected, as at the bottom of the settings: left, top, width, height.
    pub(super) fn frame(&self) -> Option<(f32, f32, f32, f32)> {
        let list: Vec<usize> = self.sel.iter().copied().filter(|i| self.size_of(*i).is_some()).collect();
        if list.is_empty() { return None; }
        if list.len() > 1 { let b = self.around(&list)?; return Some((b.l, b.t, b.w(), b.h())); }
        let e = &self.l.elements[list[0]];
        let (w, h) = self.size_of(list[0])?;
        Some((e.f("x") * self.sw - w / 2.0, e.f("y") * self.sh - h / 2.0, w, h))
    }

    /// The element under a place of the window, the one in front first. Locked ones cannot be picked.
    fn under(&self, p: (f32, f32)) -> Option<usize> {
        if !self.screen_rect().grow(2.0).has(p.0, p.1) && !self.view.has(p.0, p.1) { return None; }
        let (x, y) = self.to_stage(p);
        // Outside a round screen nothing can be picked, as it is not seen.
        for i in (0..self.l.elements.len()).rev() {
            let e = &self.l.elements[i];
            if e.b("locked") { continue; }
            let Some((w, h)) = self.size_of(i) else { continue };
            let (cx, cy) = (e.f("x") * self.sw, e.f("y") * self.sh);
            let a = -e.f("rot").to_radians();
            let (dx, dy) = (x - cx, y - cy);
            let (lx, ly) = (dx * a.cos() - dy * a.sin(), dx * a.sin() + dy * a.cos());
            if lx.abs() <= w / 2.0 && ly.abs() <= h / 2.0 { return Some(i); }
        }
        None
    }

    /// The selection frame as drawn: its middle in the window, size and turn, and whether it has one element.
    fn sel_frame(&self) -> Option<((f32, f32), (f32, f32), f32, bool)> {
        let list: Vec<usize> = self.sel.iter().copied().filter(|i| self.size_of(*i).is_some()).collect();
        if list.is_empty() { return None; }
        let one = list.len() == 1;
        let e = &self.l.elements[list[0]];
        let (cx, cy, w, h) = if one {
            let (w, h) = self.size_of(list[0])?;
            (e.f("x") * self.sw, e.f("y") * self.sh, w, h)
        } else { let b = self.around(&list)?; (b.x(), b.y(), b.w(), b.h()) };
        Some((self.to_window((cx, cy)), (w * self.k + 6.0, h * self.k + 6.0), if one { e.f("rot") } else { 0.0 }, one))
    }

    /// Handles of the frame that can be used now, with their places in the window; and the turning one.
    fn handles(&self) -> (Vec<((i32, i32), (f32, f32))>, Option<(f32, f32)>) {
        let Some((c, (w, h), rot, one)) = self.sel_frame() else { return (vec![], None) };
        let locked = self.chosen().iter().all(|e| e.b("locked"));
        if locked { return (vec![], None); }
        let a = rot.to_radians();
        let place = |lx: f32, ly: f32| (c.0 + lx * a.cos() - ly * a.sin(), c.1 + lx * a.sin() + ly * a.cos());
        let mut v = vec![];
        for &(hx, hy) in &HANDLES {
            if (!one && !(hx != 0 && hy != 0)) || (hx == 0 && w < 34.0) || (hy == 0 && h < 34.0) { continue; }
            v.push(((hx, hy), place(hx as f32 * w / 2.0, hy as f32 * h / 2.0)));
        }
        (v, one.then(|| place(0.0, -h / 2.0 - 24.0)))
    }

    fn handle_cursor(&self, hx: i32, hy: i32) -> Cursor {
        let rot = self.sel_frame().map_or(0.0, |f| f.2);
        let angle = if hx != 0 && hy != 0 { if hx == hy { 45.0 } else { 135.0 } } else if hx != 0 { 0.0 } else { 90.0 } + rot;
        [Cursor::SizeWe, Cursor::SizeNwse, Cursor::SizeNs, Cursor::SizeNesw][(((angle / 45.0).round() as i32 % 4) + 4) as usize % 4]
    }

    /// What is under the mouse in the view: a handle, the turning handle, or nothing.
    fn handle_at(&self, p: (f32, f32)) -> Option<How> {
        let (hs, turn) = self.handles();
        if let Some(t) = turn { if (p.0 - t.0).hypot(p.1 - t.1) <= 10.0 { return Some(How::Turn); } }
        hs.iter().find(|(_, q)| (p.0 - q.0).abs() <= 10.5 && (p.1 - q.1).abs() <= 10.5).map(|(h, _)| How::Size(h.0, h.1))
    }

    /// The float with the zoom, snapping and the screen designed for.
    fn float_rect(&self) -> Rc {
        let custom = self.preset == "custom";
        let w: f32 = 5.0 + 30.0 + 52.0 + 30.0 + 42.0 + 9.0 + 54.0 + 50.0 + 9.0 + 190.0 + if custom { 232.0 } else { 0.0 } + 5.0;
        let w = w.min(self.view.w - 16.0);
        rc((self.view.x + (self.view.w - w) / 2.0).round(), self.view.bottom() - 16.0 - 42.0, w, 42.0)
    }

    pub(super) fn cursor(&self) -> Cursor {
        if self.space || matches!(self.drag.as_ref().map(|d| d.how), Some(How::Pan)) { return Cursor::SizeAll; }
        if let Some(d) = &self.drag {
            return match d.how { How::Size(hx, hy) => self.handle_cursor(hx, hy), How::Turn => Cursor::Hand, How::Move => Cursor::SizeAll, _ => Cursor::Arrow };
        }
        if self.edit.as_ref().is_some_and(|e| e.rect.has(self.ui.mouse.0, self.ui.mouse.1)) { return Cursor::Text; }
        let m = self.ui.mouse;
        if self.ui.hot == VIEW_ID && !self.float_rect().has(m.0, m.1) {
            match self.handle_at(m) {
                Some(How::Size(hx, hy)) => return self.handle_cursor(hx, hy),
                Some(How::Turn) => return Cursor::Hand,
                _ => {}
            }
            if self.under(m).is_some() { return Cursor::SizeAll; }
        }
        self.ui.cursor
    }

    // ---- the pass ----
    pub(super) fn stage_pass(&mut self) {
        let v = self.view;
        self.ui.set_view(v);
        if self.ui.ev == Ev::Draw && self.ui.draws(v) { self.draw_view(); }
        self.float();
        self.ui.set_view(v);
        self.view_input();
    }

    fn draw_view(&mut self) {
        let v = self.view;
        let r = self.screen_rect();
        let (round, k) = (self.round, self.k);
        let radius = |g: f32| if round { r.w.min(r.h) / 2.0 + g } else { 6.0 * k + g };
        let c = &mut self.ui.c;
        // The dots and the bezel are the same until the view or the screen changes: drawn once, then copied.
        let (pv, pr) = (c.to_px(v), c.to_px(r));
        let key = [pv.l, pv.t, pv.r, pv.b, pr.l, pr.t, pr.r, pr.b, round as i32, (radius(0.0) * 16.0) as i32];
        match &self.view_back {
            Some((k0, px)) if *k0 == key => c.put(pv, px),
            _ => {
                c.fill(v, VIEW_BACK);
                // Fine dots every 20 pixels, as on a cutting mat.
                let (mut y, s) = (v.y + 10.0, 20.0);
                while y < v.bottom() { let mut x = v.x + 10.0; while x < v.right() { c.fill(rc(x - 1.0, y - 1.0, 2.0, 2.0), 0x1A1E24); x += s; } y += s; }
                // The bezel: only the ring shows, as the picture covers the middle.
                c.outline(r.grow(13.0), radius(13.0), 1.5, 0x31373F, 1.0);
                c.outline(r.grow(12.0), radius(12.0), 12.5, 0x1F242B, 1.0);
                if c.clip_has(pv) { self.view_back = Some((key, c.grab(pv))); }
            }
        }
        if !self.stage.is_empty() {
            let p = c.to_px(r);
            let rad = radius(0.0) * c.scale;
            c.put_scaled(p, &self.stage, self.stage_wh.0, self.stage_wh.1, rad);
        }
        if self.grid {
            let g = self.sw.min(self.sh) / 20.0;
            let (ox, oy) = ((self.sw / 2.0) % g, (self.sh / 2.0) % g);
            let mut x = ox;
            while x < self.sw { let wx = self.at.0 + x * self.k; c.round(rc(wx, r.y, 1.0, r.h), 0.0, 0xFFFFFF, 0.16); x += g; }
            let mut y = oy;
            while y < self.sh { let wy = self.at.1 + y * self.k; c.round(rc(r.x, wy, r.w, 1.0), 0.0, 0xFFFFFF, 0.16); y += g; }
        }
        // Elements whose condition is not met are faded and outlined; pictures not chosen yet are a dashed box.
        let m = self.sw.min(self.sh);
        for i in 0..self.l.elements.len() {
            let e = self.l.elements[i].clone();
            if e.b("hidden") { continue; }
            let off = e.s("when") != "always" && {
                let v = self.r.read(e.s("whenSensor"));
                !v.is_some_and(|v| if e.s("when") == "above" { v >= e.n("whenAt") } else { v < e.n("whenAt") })
            };
            if off { if let Some(s) = self.size_of(i) { let p = self.to_window((e.f("x") * self.sw, e.f("y") * self.sh)); self.dashed(p, (s.0 * self.k, s.1 * self.k), e.f("rot"), MUTED2, 1.0); } }
            if e.kind == "image" && e.s("src").is_empty() {
                let px = e.f("size") * m;
                let (w, h) = (px * e.f("sx") * self.k, px * 0.6 * e.f("sy") * self.k);
                let p = self.to_window((e.f("x") * self.sw, e.f("y") * self.sh));
                self.dashed(p, (w, h), e.f("rot"), MUTED2, 2.0 * self.k.max(0.5));
                let font = if h > 40.0 { Font::Normal } else { Font::Small };
                self.ui.c.text(rc(p.0 - w / 2.0, p.1 - h / 2.0, w, h), "Picture", font, MUTED2, Align::Center, false);
            }
        }
        // What is selected: several have dashed outlines; the frame has handles.
        if self.sel.len() > 1 {
            for &i in &self.sel.clone() {
                let e = self.l.elements[i].clone();
                if let Some(s) = self.size_of(i) { let p = self.to_window((e.f("x") * self.sw, e.f("y") * self.sh)); self.dashed(p, (s.0 * self.k + 4.0, s.1 * self.k + 4.0), e.f("rot"), ACCENT, 1.0); }
            }
        }
        if let Some((cpt, (w, h), rot, _)) = self.sel_frame() {
            let corners = rotated(cpt, (w, h), rot);
            for n in 0..4 { self.ui.c.line(corners[n], corners[(n + 1) % 4], 1.5, ACCENT); }
            let (hs, turn) = self.handles();
            if let Some(t) = turn {
                let top = rotated(cpt, (0.0, h), rot)[0];
                let mid = ((top.0 + rotated(cpt, (0.0, h), rot)[1].0) / 2.0, (top.1 + rotated(cpt, (0.0, h), rot)[1].1) / 2.0);
                self.ui.c.line(mid, t, 1.0, ACCENT);
                self.ui.c.disc(t.0, t.1, 6.0, PRIMARY);
                self.ui.c.disc(t.0, t.1, 4.5, 0xF2F6F8);
            }
            for (_, p) in hs { let b = rc(p.0 - 5.0, p.1 - 5.0, 10.0, 10.0); self.ui.c.round(b, 2.5, PRIMARY, 1.0); self.ui.c.round(b.grow(-1.5), 1.5, 0xF2F6F8, 1.0); }
        }
        for g in self.guides.clone() {
            let (a, b) = match (g.x, g.piece) {
                (true, Some((f, t))) => (self.to_window((f, g.at)), self.to_window((t, g.at))),
                (false, Some((f, t))) => (self.to_window((g.at, f)), self.to_window((g.at, t))),
                (true, None) => { let p = self.to_window((g.at, 0.0)); ((p.0, p.1 - 10.0), (p.0, p.1 + self.sh * self.k + 10.0)) }
                (false, None) => { let p = self.to_window((0.0, g.at)); ((p.0 - 10.0, p.1), (p.0 + self.sw * self.k + 10.0, p.1)) }
            };
            let r = rc(a.0.min(b.0), a.1.min(b.1), (b.0 - a.0).abs().max(1.0), (b.1 - a.1).abs().max(1.0));
            self.ui.c.fill(r, GUIDE);
            if let Some(n) = g.name {
                let tw = self.ui.c.measure(n, Font::Small, None).0 + 8.0;
                let t = rc(r.x + 5.0, r.y + 5.0, tw, 14.0);
                self.ui.c.round(t, 3.0, GUIDE, 1.0);
                self.ui.c.text(t, n, Font::Small, 0x1A0A12, Align::Center, false);
            }
        }
        if let Some(b) = self.band {
            self.ui.c.round(b, 0.0, ACCENT, 0.12);
            self.ui.c.outline(b, 0.0, 1.0, ACCENT, 1.0);
        }
    }

    /// A dashed rectangle about a middle, turned.
    fn dashed(&mut self, c: (f32, f32), size: (f32, f32), rot: f32, color: u32, width: f32) {
        let p = rotated(c, size, rot);
        for n in 0..4 {
            let (a, b) = (p[n], p[(n + 1) % 4]);
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            let mut t = 0.0;
            while t < len {
                let e = (t + 4.0).min(len);
                self.ui.c.line((a.0 + (b.0 - a.0) * t / len, a.1 + (b.1 - a.1) * t / len), (a.0 + (b.0 - a.0) * e / len, a.1 + (b.1 - a.1) * e / len), width, color);
                t += 7.0;
            }
        }
    }

    fn float(&mut self) {
        let f = self.float_rect();
        self.ui.set_view(f.grow(2.0).and(&self.view));
        if self.ui.draws(f) {
            self.ui.c.round(f.grow(1.0), 13.0, BORDER, 1.0);
            self.ui.c.round(f, 12.0, CARD, 1.0);
        }
        let mut x = f.x + 5.0;
        let y = f.y + 5.0;
        let bh = 32.0;
        if self.tool_button(FLOAT, rc(x, y, 30.0, bh), "−", false) { let z = self.k / 1.25; self.zoom_to(z, None); }
        x += 30.0;
        let pct = format!("{}%", (self.k * 100.0).round());
        self.ui.label(rc(x, y, 52.0, bh), &pct, Font::Normal, SOFT2, Align::Center);
        x += 52.0;
        if self.tool_button(FLOAT + 1, rc(x, y, 30.0, bh), "+", false) { let z = self.k * 1.25; self.zoom_to(z, None); }
        x += 30.0;
        if self.tool_button(FLOAT + 2, rc(x, y, 42.0, bh), "Fit", self.zoom.is_none()) { self.zoom = None; self.redraw(); }
        x += 42.0;
        self.ui.label(rc(x + 4.0, y + 6.0, 1.0, 20.0), "", Font::Normal, 0, Align::Left);
        if self.ui.draws(f) { self.ui.c.fill(rc(x + 4.0, y + 6.0, 1.0, 20.0), BORDER); }
        x += 9.0;
        if self.tool_button(FLOAT + 3, rc(x, y, 54.0, bh), "Snap", self.snap) { self.snap = !self.snap; }
        x += 54.0;
        if self.tool_button(FLOAT + 4, rc(x, y, 50.0, bh), "Grid", self.grid) { self.grid = !self.grid; self.redraw(); }
        x += 50.0;
        if self.ui.draws(f) { self.ui.c.fill(rc(x + 4.0, y + 6.0, 1.0, 20.0), BORDER); }
        x += 9.0;
        let mut opts: Vec<(String, String)> = vec![];
        if let Some(c) = self.connected { opts.push(("connected".into(), format!("Connected: {} × {}{}", c.0, c.1, if c.2 { " round" } else { "" }))); }
        opts.extend(PRESETS.iter().map(|p| (p.0.to_string(), p.1.to_string())));
        opts.push(("custom".into(), "Custom Size".into()));
        let cur = self.preset.clone();
        let r = rc(x, y, 186.0, bh);
        self.drop_list(FLOAT + 5, r, opts, &cur, kit::ListFor::Preset, false);
        x += 190.0;
        if self.preset == "custom" && x + 230.0 <= f.right() {
            let (sw, sh) = (self.sw, self.sh);
            self.number_box(FLOAT + 10, rc(x, y + 2.0, 62.0, bh - 4.0), sw as f64, kit::Target::Custom(true));
            self.number_box(FLOAT + 11, rc(x + 66.0, y + 2.0, 62.0, bh - 4.0), sh as f64, kit::Target::Custom(false));
            let shape = if self.round { "round" } else { "rect" };
            self.drop_list(FLOAT + 12, rc(x + 132.0, y, 96.0, bh), vec![("round".into(), "Round".into()), ("rect".into(), "Rectangle".into())], shape, kit::ListFor::Shape, false);
        }
    }

    /// A button of the float and the bar: no fill until pointed at; `on` marks one switched on.
    pub(super) fn tool_button(&mut self, id: u32, r: Rc, t: &str, on: bool) -> bool {
        let hit = self.ui.press(id, r);
        if self.ui.draws(r) {
            let lit = self.ui.hover(id, r);
            if on { self.ui.c.round(r, 8.0, PICKED_EDGE, 1.0); self.ui.c.round(r.grow(-1.0), 7.0, PICKED, 1.0); }
            else if lit > 0.0 { self.ui.c.round(r, 8.0, RAISED, lit); }
            self.ui.c.text(r, t, Font::Normal, if on { ON_SOFT } else { mix(TEXT2, 0xFFFFFF, lit) }, Align::Center, false);
            self.ui.ring(id, r, 8.0);
        }
        hit
    }

    // ---- the mouse in the view ----
    fn view_input(&mut self) {
        let ev = self.ui.ev;
        if ev == Ev::Draw { return; }
        let m = self.ui.mouse;
        if let Some(d) = &self.drag {
            if d.how == How::Pan || self.ui.active == VIEW_ID {
                match ev {
                    Ev::Move => self.drag_step(),
                    Ev::Up => self.end_drag(),
                    _ => {}
                }
                return;
            }
        }
        let over_float = self.float_rect().has(m.0, m.1);
        let over = !over_float && self.ui.grab(VIEW_ID, self.view, Cursor::Arrow);
        match ev {
            Ev::Wheel(d) if self.ui.over(self.view) => {
                let ctrl = unsafe { GetKeyState(17) } < 0;
                if ctrl { let z = self.k * (d * 120.0 * 0.0015).exp(); self.zoom_to(z, Some(m)); }
                else if self.zoom.is_some() {
                    let shift = unsafe { GetKeyState(16) } < 0;
                    if shift { self.pan.0 += d * 60.0; } else { self.pan.1 += d * 60.0; }
                    self.redraw();
                }
            }
            Ev::Down if over => {
                if self.space { self.start_pan(); return; }
                let shift = unsafe { GetKeyState(16) } < 0 || unsafe { GetKeyState(17) } < 0;
                if let Some(h) = self.handle_at(m) { self.start_drag(h, None); return; }
                match self.under(m) {
                    None => self.start_drag(How::Band, None),
                    Some(i) if shift => { let g = self.group_of(i); self.toggle(g); }
                    Some(i) => {
                        if !self.sel.contains(&i) { let g = self.group_of(i); self.select(g); }
                        self.start_drag(How::Move, Some(i));
                    }
                }
            }
            Ev::Double if over => { if let Some(i) = self.under(m) { self.select(vec![i]); } }
            Ev::Right if over => {
                match self.under(m) {
                    Some(i) => if !self.sel.contains(&i) { let g = self.group_of(i); self.select(g); },
                    None => {
                        let inside = self.sel_frame().is_some_and(|(c, (w, h), rot, _)| { let a = -rot.to_radians(); let (dx, dy) = (m.0 - c.0, m.1 - c.1); (dx * a.cos() - dy * a.sin()).abs() <= w / 2.0 && (dx * a.sin() + dy * a.cos()).abs() <= h / 2.0 });
                        if !inside { self.select(vec![]); }
                    }
                }
                self.menu();
            }
            _ => {}
        }
    }

    pub(super) fn start_pan(&mut self) {
        if self.zoom.is_none() { self.zoom = Some(self.k); }
        let pan0 = self.pan;
        self.drag = Some(Drag { how: How::Pan, start: (0.0, 0.0), mouse0: self.ui.mouse, was: vec![], list: vec![], whole: B::default(), others: vec![], size0: (0.0, 0.0), c: (0.0, 0.0), turn: 0.0, a0: 0.0, moved: false, pressed: None, pan0, add: vec![] });
        self.ui.active = VIEW_ID;
    }

    fn start_drag(&mut self, how: How, pressed: Option<usize>) {
        self.close_popup();
        let start = self.to_stage(self.ui.mouse);
        let shift = unsafe { GetKeyState(16) } < 0 || unsafe { GetKeyState(17) } < 0;
        if how == How::Band {
            let add = if shift { self.sel.clone() } else { vec![] };
            self.drag = Some(Drag { how, start, mouse0: self.ui.mouse, was: vec![], list: vec![], whole: B::default(), others: vec![], size0: (0.0, 0.0), c: (0.0, 0.0), turn: 0.0, a0: 0.0, moved: false, pressed: None, pan0: self.pan, add });
            return;
        }
        let list: Vec<usize> = self.sel.iter().copied().filter(|i| self.size_of(*i).is_some() && !self.l.elements[*i].b("locked")).collect();
        if list.is_empty() { return; }
        let was = list.iter().map(|i| self.l.elements[*i].clone()).collect();
        let Some(whole) = self.around(&list) else { return };
        let others = (0..self.l.elements.len()).filter(|j| !self.sel.contains(j)).filter_map(|j| self.bbox(j)).collect();
        let i = list[0];
        let e = &self.l.elements[i];
        let size0 = self.size_of(i).unwrap_or((1.0, 1.0));
        let c = (e.f("x") * self.sw, e.f("y") * self.sh);
        let turn = e.f("rot").to_radians();
        let a0 = (start.1 - c.1).atan2(start.0 - c.0);
        self.drag = Some(Drag { how, start, mouse0: self.ui.mouse, was, list, whole, others, size0, c, turn, a0, moved: false, pressed, pan0: self.pan, add: vec![] });
    }

    fn drag_step(&mut self) {
        let Some(mut d) = self.drag.take() else { return };
        let m = self.ui.mouse;
        if !d.moved && (m.0 - d.mouse0.0).hypot(m.1 - d.mouse0.1) < 3.0 { self.drag = Some(d); return; }
        d.moved = true;
        let alt = unsafe { GetKeyState(18) } < 0;
        let shift = unsafe { GetKeyState(16) } < 0;
        let p = self.to_stage(m);
        let (sw, sh) = (self.sw, self.sh);
        let mut lines = vec![];
        match d.how {
            How::Pan => { self.pan = (d.pan0.0 + m.0 - d.mouse0.0, d.pan0.1 + m.1 - d.mouse0.1); }
            How::Band => {
                let (l, r, t, b) = (d.start.0.min(p.0), d.start.0.max(p.0), d.start.1.min(p.1), d.start.1.max(p.1));
                let a = self.to_window((l, t));
                self.band = Some(rc(a.0, a.1, (r - l) * self.k, (b - t) * self.k));
            }
            How::Move => {
                let (mut dx, mut dy) = (p.0 - d.start.0, p.1 - d.start.1);
                if shift { if dx.abs() > dy.abs() { dy = 0.0; } else { dx = 0.0; } }
                let g = sw.min(sh) / 20.0;
                let on_grid = |v: f32, full: f32| full / 2.0 + ((v - full / 2.0) / g).round() * g;
                let free = alt;
                let moved = d.whole.moved(dx, dy);
                let sx = if self.snap && !free { self.snap_axis(true, moved, &d.others) } else { None };
                let sy = if self.snap && !free { self.snap_axis(false, moved, &d.others) } else { None };
                match &sx { Some((s, l)) => { dx += s; lines.extend(l.clone()); } None => if self.grid && !free { dx = on_grid(d.whole.x() + dx, sw) - d.whole.x(); } }
                match &sy { Some((s, l)) => { dy += s; lines.extend(l.clone()); } None => if self.grid && !free { dy = on_grid(d.whole.y() + dy, sh) - d.whole.y(); } }
                for (n, &i) in d.list.iter().enumerate() {
                    let e = &mut self.l.elements[i];
                    e.set("x", V::N((d.was[n].n("x") + (dx / sw) as f64).clamp(-0.5, 1.5)));
                    e.set("y", V::N((d.was[n].n("y") + (dy / sh) as f64).clamp(-0.5, 1.5)));
                }
            }
            How::Turn => {
                let mut r = d.was[0].f("rot") + ((p.1 - d.c.1).atan2(p.0 - d.c.0) - d.a0).to_degrees();
                r = ((r + 540.0) % 360.0) - 180.0;
                if !alt && ((r % 45.0).abs() < 4.0 || (r % 45.0).abs() > 41.0) { r = (r / 45.0).round() * 45.0; }
                let r = r.round();
                self.l.elements[d.list[0]].set("rot", V::N(r as f64));
                self.tip = Some(format!("{r}°"));
            }
            How::Size(hx, hy) => self.size_step(&d, hx, hy, p, alt, shift, &mut lines),
        }
        self.guides = lines;
        // Resizing needs the new size at once; otherwise the layout is drawn once per screen update.
        let sizing = matches!(d.how, How::Size(..));
        if d.how != How::Pan && d.how != How::Band { self.stage_dirty = true; }
        if sizing { self.drag = Some(d); self.render(); d = self.drag.take().unwrap(); }
        // Resizing one: the side across from the one held stays where it is.
        if let How::Size(hx, hy) = d.how {
            if d.list.len() == 1 {
                let i = d.list[0];
                if let Some((w, h)) = self.size_of(i) {
                    let (ox, oy) = (hx as f32 * (w - d.size0.0) / 2.0, hy as f32 * (h - d.size0.1) / 2.0);
                    let (cos, sin) = (d.turn.cos(), d.turn.sin());
                    let e = &mut self.l.elements[i];
                    e.set("x", V::N(((d.c.0 + ox * cos - oy * sin) / sw).clamp(-0.5, 1.5) as f64));
                    e.set("y", V::N(((d.c.1 + ox * sin + oy * cos) / sh).clamp(-0.5, 1.5) as f64));
                    self.tip = Some(format!("{} × {}", w.round(), h.round()));
                    self.stage_dirty = true;
                }
            }
        }
        if d.how == How::Band {
            let (l, r, t, b) = (d.start.0.min(p.0), d.start.0.max(p.0), d.start.1.min(p.1), d.start.1.max(p.1));
            let mut hit = d.add.clone();
            for i in 0..self.l.elements.len() {
                if self.l.elements[i].b("locked") { continue; }
                if let Some(q) = self.bbox(i) { if q.l < r && q.r > l && q.t < b && q.b > t { hit.extend(self.group_of(i)); } }
            }
            hit.sort_unstable();
            hit.dedup();
            self.sel = hit;
        }
        self.drag = Some(d);
        self.redraw();
    }

    #[allow(clippy::too_many_arguments)]
    fn size_step(&mut self, d: &Drag, hx: i32, hy: i32, p: (f32, f32), alt: bool, shift: bool, lines: &mut Vec<Guide>) {
        let many = d.list.len() > 1;
        let flat = many || d.turn == 0.0;
        let (w0, h0) = d.size0;
        let bx = if many { d.whole } else { B { l: d.c.0 - w0 / 2.0, r: d.c.0 + w0 / 2.0, t: d.c.1 - h0 / 2.0, b: d.c.1 + h0 / 2.0 } };
        let (mut px, mut py) = (p.0 - d.start.0, p.1 - d.start.1);
        let keep = (hx != 0 && hy != 0) || shift;
        let (hxf, hyf) = (hx as f32, hy as f32);
        if self.snap && !alt && flat {
            let near = |v: f32, full: f32, x: bool| -> Option<f32> {
                let mut best: Option<f32> = None;
                let mut cands = vec![0.0, full / 2.0, full];
                for o in &d.others { if x { cands.extend([o.l, o.r, o.x()]); } else { cands.extend([o.t, o.b, o.y()]); } }
                for t in cands { if (t - v).abs() < 6.0 / self.k && best.is_none_or(|b| (t - v).abs() < (b - v).abs()) { best = Some(t); } }
                best
            };
            let ex = if hx < 0 { bx.l } else { bx.r };
            let ey = if hy < 0 { bx.t } else { bx.b };
            let x = if hx != 0 { near(ex + px, self.sw, true) } else { None };
            let y = if hy != 0 && !(keep && x.is_some()) { near(ey + py, self.sh, false) } else { None };
            if let Some(x) = x { px = x - ex; if keep && hy != 0 { py = px * (bx.h() / bx.w()) * hxf * hyf; } lines.push(Guide { x: true, at: x, piece: None, name: None }); }
            if let Some(y) = y { py = y - ey; if keep && hx != 0 { px = py * (bx.w() / bx.h()) * hxf * hyf; } lines.push(Guide { x: false, at: y, piece: None, name: None }); }
        }
        let t = if many { 0.0 } else { d.turn };
        let (cos, sin) = (t.cos(), t.sin());
        let (lx, ly) = (px * cos + py * sin, -px * sin + py * cos);
        let (bw, bh) = (bx.w().max(0.001), bx.h().max(0.001));
        let mut kx = if hx != 0 { (bw + hxf * lx) / bw } else { 1.0 };
        let mut ky = if hy != 0 { (bh + hyf * ly) / bh } else { 1.0 };
        if hx != 0 && hy != 0 { let k = ((bw + hxf * lx) * bw + (bh + hyf * ly) * bh) / (bw * bw + bh * bh); kx = k; ky = k; }
        else if keep { if hx != 0 { ky = kx; } else { kx = ky; } }
        kx = kx.max(6.0 / bw);
        ky = ky.max(3.0 / bh);
        if many {
            // Every one by the same amount, and their distances too; the corner across stays.
            for w in &d.was { kx = kx.max(0.02 / w.f("size")); }
            for w in &d.was { kx = kx.min(2.0 / w.f("size")); }
            let ax = if hx < 0 { bx.r } else { bx.l };
            let ay = if hy < 0 { bx.b } else { bx.t };
            for (n, &i) in d.list.iter().enumerate() {
                let w = &d.was[n];
                let e = &mut self.l.elements[i];
                e.set_json("size", &Json::Num(w.n("size") * kx as f64));
                e.set("x", V::N(((ax + (w.f("x") * self.sw - ax) * kx) / self.sw).clamp(-0.5, 1.5) as f64));
                e.set("y", V::N(((ay + (w.f("y") * self.sh - ay) * kx) / self.sh).clamp(-0.5, 1.5) as f64));
            }
            self.tip = Some(format!("{}%", (kx * 100.0).round()));
        } else {
            let i = d.list[0];
            Ed::resize_to(&mut self.l.elements[i], &d.was[0], kx as f64, ky as f64);
        }
    }

    pub(super) fn end_drag(&mut self) {
        let Some(d) = self.drag.take() else { return };
        self.guides.clear();
        self.tip = None;
        self.band = None;
        match d.how {
            How::Band => { if !d.moved && d.add.is_empty() { self.select(vec![]); } else { let s = self.sel.clone(); self.select(s); } }
            How::Pan => {}
            _ => {
                if d.moved { self.changed(); }
                else if d.how == How::Move {
                    if let Some(i) = d.pressed { let g = self.group_of(i); if self.sel.len() > g.len() { self.select(g); } }
                }
            }
        }
        self.ui.active = 0;
        self.layers = None;
        self.stage_dirty = true;
        self.redraw();
    }

    /// How far to move a box along an axis so it lines up, and the lines that show why.
    fn snap_axis(&self, x: bool, b: B, others: &[B]) -> Option<(f32, Vec<Guide>)> {
        let full = if x { self.sw } else { self.sh };
        let reach = 6.0 / self.k;
        let mut best: Option<(f32, Vec<Guide>)> = None;
        let mut offer = |d: f32, lines: Vec<Guide>| { if d.abs() < reach && best.as_ref().is_none_or(|b| d.abs() < b.0.abs() - 0.01) { best = Some((d, lines)); } };
        let line = |at: f32| Guide { x, at, piece: None, name: None };
        let mid = (b.lo(x) + b.hi(x)) / 2.0;
        offer(full / 2.0 - mid, vec![Guide { x, at: full / 2.0, piece: None, name: Some("center") }]);
        for o in others { let m = (o.lo(x) + o.hi(x)) / 2.0; offer(m - mid, vec![line(m)]); }
        let mut edges = vec![0.0, full];
        for o in others { edges.push(o.lo(x)); edges.push(o.hi(x)); }
        for e in edges { offer(e - b.lo(x), vec![line(e)]); offer(e - b.hi(x), vec![line(e)]); }
        // Equal gaps, among the elements beside it.
        let mut row: Vec<B> = others.iter().copied().filter(|o| o.clo(x) < b.chi(x) && o.chi(x) > b.clo(x)).collect();
        row.sort_by(|p, q| p.lo(x).total_cmp(&q.lo(x)));
        let at = b.cmid(x);
        let gap = |from: f32, to: f32| Guide { x, at, piece: Some((from, to)), name: Some("equal") };
        for i in 0..row.len() {
            for j in 0..row.len() {
                let (p, q) = (row[i], row[j]);
                let g = q.lo(x) - p.hi(x);
                if i == j || g <= 1.0 { continue; }
                if g > b.size(x) { let s = (g - b.size(x)) / 2.0; offer(p.hi(x) + s - b.lo(x), vec![gap(p.hi(x), p.hi(x) + s), gap(q.lo(x) - s, q.lo(x))]); }
                if i.abs_diff(j) == 1 {
                    offer(q.hi(x) + g - b.lo(x), vec![gap(p.hi(x), q.lo(x)), gap(q.hi(x), q.hi(x) + g)]);
                    offer(p.lo(x) - g - b.hi(x), vec![gap(p.hi(x), q.lo(x)), gap(p.lo(x) - g, p.lo(x))]);
                }
            }
        }
        best
    }

    /// Lines up what is selected: with each other, or one with the screen.
    pub(super) fn align(&mut self, how: &str) {
        let list: Vec<usize> = self.sel.iter().copied().filter(|i| self.size_of(*i).is_some() && !self.l.elements[*i].b("locked")).collect();
        if list.is_empty() { return; }
        let mut bs: Vec<(usize, B)> = list.iter().filter_map(|i| self.bbox(*i).map(|b| (*i, b))).collect();
        let one = bs.len() == 1;
        let (sw, sh) = (self.sw, self.sh);
        let (l, r) = if one { (0.0, sw) } else { (bs.iter().map(|b| b.1.l).fold(f32::MAX, f32::min), bs.iter().map(|b| b.1.r).fold(f32::MIN, f32::max)) };
        let (t, b) = if one { (0.0, sh) } else { (bs.iter().map(|b| b.1.t).fold(f32::MAX, f32::min), bs.iter().map(|b| b.1.b).fold(f32::MIN, f32::max)) };
        let (ex, ey) = if one { (0.03 * sw, 0.03 * sh) } else { (0.0, 0.0) };
        for (i, bx) in &bs {
            let e = &mut self.l.elements[*i];
            let x = |v: f32| V::N((v / sw) as f64);
            let y = |v: f32| V::N((v / sh) as f64);
            match how {
                "left" => e.set("x", x(l + ex + bx.w() / 2.0)),
                "center" => e.set("x", x((l + r) / 2.0)),
                "right" => e.set("x", x(r - ex - bx.w() / 2.0)),
                "top" => e.set("y", y(t + ey + bx.h() / 2.0)),
                "middle" => e.set("y", y((t + b) / 2.0)),
                "bottom" => e.set("y", y(b - ey - bx.h() / 2.0)),
                _ => {}
            }
        }
        if (how == "across" || how == "down") && bs.len() > 2 {
            // The same gap between each two.
            let across = how == "across";
            bs.sort_by(|p, q| p.1.lo(across).total_cmp(&q.1.lo(across)));
            let from = bs[0].1.lo(across);
            let last = bs[bs.len() - 1].1;
            let total: f32 = bs.iter().map(|b| b.1.size(across)).sum();
            let gap = (last.hi(across) - from - total) / (bs.len() - 1) as f32;
            let mut at = from;
            for (i, bx) in &bs {
                let v = at + bx.size(across) / 2.0;
                if across { self.l.elements[*i].set("x", V::N((v / sw) as f64)); } else { self.l.elements[*i].set("y", V::N((v / sh) as f64)); }
                at += bx.size(across) + gap;
            }
        }
        self.changed();
    }

    /// Sets X, Y, W or H of what is selected, in the screen's pixels.
    pub(super) fn place4(&mut self, k: char, v: f64) {
        let Some((fl, ft, fw, fh)) = self.frame() else { return };
        if !v.is_finite() { return; }
        let (sw, sh) = (self.sw as f64, self.sh as f64);
        match k {
            'X' => for &i in &self.sel.clone() { let e = &mut self.l.elements[i]; let x = e.n("x"); e.set("x", V::N((x + (v - fl as f64) / sw).clamp(-0.5, 1.5))); },
            'Y' => for &i in &self.sel.clone() { let e = &mut self.l.elements[i]; let y = e.n("y"); e.set("y", V::N((y + (v - ft as f64) / sh).clamp(-0.5, 1.5))); },
            _ => {
                let i = self.sel[0];
                let was = self.l.elements[i].clone();
                let (kx, ky) = if k == 'W' { (v.max(4.0) / fw as f64, 1.0) } else { (1.0, v.max(2.0) / fh as f64) };
                Ed::resize_to(&mut self.l.elements[i], &was, kx, ky);
                self.render();
                // The left and the top edge stay.
                if let Some((w, h)) = self.size_of(i) {
                    let e = &mut self.l.elements[i];
                    e.set("x", V::N((fl as f64 + w as f64 / 2.0) / sw));
                    e.set("y", V::N((ft as f64 + h as f64 / 2.0) / sh));
                }
            }
        }
        self.changed();
    }

    /// Where the mouse is on the screen, from 0 to 1, for an element dropped there.
    pub(super) fn drop_point(&self) -> Option<(f64, f64)> {
        let m = self.ui.mouse;
        if !self.view.has(m.0, m.1) || self.float_rect().has(m.0, m.1) { return None; }
        let p = self.to_stage(m);
        Some(((p.0 / self.sw).clamp(0.0, 1.0) as f64, (p.1 / self.sh).clamp(0.0, 1.0) as f64))
    }
}

/// The corners of a rectangle about a middle, turned by degrees, clockwise from the top left.
pub fn rotated(c: (f32, f32), size: (f32, f32), rot: f32) -> [(f32, f32); 4] {
    let a = rot.to_radians();
    let (hw, hh) = (size.0 / 2.0, size.1 / 2.0);
    let p = |x: f32, y: f32| (c.0 + x * a.cos() - y * a.sin(), c.1 + x * a.sin() + y * a.cos());
    [p(-hw, -hh), p(hw, -hh), p(hw, hh), p(-hw, hh)]
}
