//! A small set of controls. The window describes all its controls anew for every event and every
//! drawing; nothing else is kept. A pass either handles one event or draws, never both.

use crate::paint::{rc, Align, Canvas, Font, Rc};
use crate::win::*;
use std::collections::HashMap;
use std::time::Instant;

pub const BACK: u32 = 0x0D0F12;
pub const CARD: u32 = 0x16191E;
pub const BORDER: u32 = 0x262B33;
/// The sidebar, and the hollow that options sit in.
pub const SIDE: u32 = 0x101317;
pub const WELL: u32 = 0x0F1215;
/// A chosen option: its back, its text and its edge.
pub const PICKED: u32 = 0x1D3A41;
pub const ON_PICKED: u32 = 0x9FEAF6;
pub const PICKED_EDGE: u32 = 0x2F6F7B;
pub const EDGE: u32 = 0x2A2F36;
pub const RAISED: u32 = 0x232830;
pub const CHOSEN: u32 = 0x333A44;
pub const TEXT: u32 = 0xE6E8EB;
pub const SOFT: u32 = 0xB8BFC7;
pub const MUTED: u32 = 0xA3ABB4;
pub const ACCENT: u32 = 0x3EC6E0;
pub const PRIMARY: u32 = 0x3EC6E0;
/// Text on the primary color.
pub const ON_PRIMARY: u32 = 0x062026;
pub const WARN: u32 = 0xF6C892;
/// Axis labels and the like.
pub const DIM: u32 = 0x8A939D;
pub const LIVE: u32 = 0xF0A35E;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ev { Draw, Move, Down, Double, Up, Right, Wheel(f32), Key(u32), /** a typed character */ Char(u32) }

pub const VK_TAB: u32 = 9;
pub const VK_RETURN: u32 = 13;
pub const VK_ESCAPE: u32 = 27;
pub const VK_SPACE: u32 = 32;
pub const VK_PRIOR: u32 = 33;
pub const VK_NEXT: u32 = 34;
pub const VK_END: u32 = 35;
pub const VK_HOME: u32 = 36;
pub const VK_LEFT: u32 = 37;
pub const VK_UP: u32 = 38;
pub const VK_RIGHT: u32 = 39;
pub const VK_DOWN: u32 = 40;
pub const VK_DELETE: u32 = 46;

#[derive(Clone, Copy, PartialEq)]
pub enum Cursor { Arrow = 32512, Hand = 32649, SizeNwse = 32642, SizeNesw = 32643, SizeAll = 32646, SizeWe = 32644, SizeNs = 32645, Cross = 32515, Text = 32513 }

pub struct Ui {
    pub c: Canvas,
    pub ev: Ev,
    pub mouse: (f32, f32),
    pub hot: u32,
    next_hot: u32,
    /// The control the mouse button went down on.
    pub active: u32,
    pub focus: u32,
    /// Focus is drawn only once the keyboard is used.
    pub keys: bool,
    pub cursor: Cursor,
    /// Controls the Tab key visits, with their places.
    stops: Vec<(u32, Rc)>,
    /// The part of the window that controls now belong to.
    pub view: Rc,
    /// The part to draw.
    dirty: Rc,
    pub used: bool,
    /// Controls drawn now cannot be used: they are grayed out.
    pub disabled: bool,
    /// Changes glide instead of jumping. The window must then draw again while `moving` is set.
    pub smooth: bool,
    /// Something drawn in this pass has not reached where it is going yet: where, or everywhere.
    pub moving: bool,
    pub moving_area: Rc,
    pub moving_all: bool,
    /// After an event, the only part that needs drawing again, when that is less than everything.
    pub redraw_area: Option<Rc>,
    hot_rect: Rc,
    next_hot_rect: Rc,
    eased: HashMap<u64, (f32, Instant)>,
}

/// Keys for eased values that are not a control's hover.
pub const EASE_GLIDE: u64 = 1 << 40;
pub const EASE_OWN: u64 = 2 << 40;

/// Blends two colors: t = 0 gives a, 1 gives b.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    [16, 8, 0].iter().map(|s| { let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32); ((x + (y - x) * t).round() as u32) << s }).sum()
}

impl Ui {
    pub fn new(scale: f32) -> Ui {
        Ui {
            c: Canvas::new(scale), ev: Ev::Draw, mouse: (-1.0, -1.0), hot: 0, next_hot: 0, active: 0, focus: 0, keys: false, cursor: Cursor::Arrow,
            stops: vec![], view: Rc::default(), dirty: Rc::default(), used: false, disabled: false, smooth: false, moving: false, moving_area: Rc::default(), moving_all: false, redraw_area: None,
            hot_rect: Rc::default(), next_hot_rect: Rc::default(), eased: HashMap::new(),
        }
    }

    pub fn size(&self) -> (f32, f32) { (self.c.w as f32 / self.c.scale, self.c.h as f32 / self.c.scale) }

    pub fn begin(&mut self, ev: Ev, dirty: Rc) {
        self.ev = ev;
        self.next_hot = 0;
        self.cursor = Cursor::Arrow;
        self.stops.clear();
        self.used = false;
        self.disabled = false;
        if ev == Ev::Draw { self.moving = false; self.moving_all = false; self.moving_area = Rc::default(); }
        self.next_hot_rect = Rc::default();
        self.redraw_area = None;
        self.dirty = dirty;
        let (w, h) = self.size();
        self.set_view(rc(0.0, 0.0, w, h));
        if ev == Ev::Down || ev == Ev::Double { self.active = 0; self.focus = 0; self.keys = false; }
    }

    /// Finishes a pass. True when the window should be drawn again.
    pub fn end(&mut self) -> bool {
        match self.ev {
            Ev::Draw => return false,
            Ev::Up => self.active = 0,
            Ev::Key(VK_TAB) if !self.stops.is_empty() => {
                let back = unsafe { GetKeyState(16) } < 0;
                let n = self.stops.len();
                let at = self.stops.iter().position(|s| s.0 == self.focus);
                self.focus = self.stops[match at { None => if back { n - 1 } else { 0 }, Some(i) => (i + if back { n - 1 } else { 1 }) % n }].0;
                self.keys = true;
            }
            _ => {}
        }
        let moved = self.hot != self.next_hot;
        // Only the mouse went from one control to another: just those two are drawn again.
        if moved && self.ev == Ev::Move && self.active == 0 && !self.used { self.redraw_area = Some(self.hot_rect.or(&self.next_hot_rect).grow(4.0)); }
        self.hot = self.next_hot;
        self.hot_rect = self.next_hot_rect;
        moved || self.ev != Ev::Move || self.active != 0
    }

    /// Moves a value a step toward `target`, about 90% of the way in a tenth of a second, and gives it.
    /// Only drawing passes move it; without `smooth` it is at the target at once.
    pub fn ease(&mut self, key: u64, target: f32, eps: f32) -> f32 {
        let before = self.moving;
        self.moving = false;
        let v = self.step(key, target, eps);
        if self.moving { self.moving_all = true; }
        self.moving |= before;
        v
    }

    /// The same for something drawn inside `r`, so only that part has to be drawn again while it moves.
    pub fn ease_in(&mut self, key: u64, target: f32, eps: f32, r: Rc) -> f32 {
        let before = self.moving;
        self.moving = false;
        let v = self.step(key, target, eps);
        if self.moving { self.moving_area = self.moving_area.or(&r); }
        self.moving |= before;
        v
    }

    fn step(&mut self, key: u64, target: f32, eps: f32) -> f32 {
        if !self.smooth { return target; }
        let now = Instant::now();
        let drawing = self.ev == Ev::Draw;
        let e = self.eased.entry(key).or_insert((target, now));
        if !drawing { return e.0; }
        // After a pause the first step is as if one frame had passed.
        let dt = now.duration_since(e.1).as_secs_f32().min(1.0 / 20.0);
        e.1 = now;
        e.0 += (target - e.0) * (1.0 - (-dt * 22.0).exp());
        if (target - e.0).abs() <= eps { e.0 = target; } else { self.moving = true; }
        e.0
    }

    /// Puts an eased value somewhere, to glide from there.
    pub fn ease_from(&mut self, key: u64, v: f32) { self.eased.insert(key, (v, Instant::now())); }

    /// How far a control's hover has faded in, from 0 to 1.
    pub fn hover(&mut self, id: u32, r: Rc) -> f32 { let on = (self.hot == id) as u8 as f32; self.ease_in(id as u64, on, 0.02, r) }

    /// Place of the control with the focus.
    pub fn focus_place(&self) -> Option<Rc> { self.stops.iter().find(|s| s.0 == self.focus).map(|s| s.1) }

    pub fn set_view(&mut self, r: Rc) {
        self.view = r;
        if self.ev == Ev::Draw { let c = r.and(&self.dirty); self.c.set_clip(Some(c)); }
    }

    /// True when drawing this rectangle makes a difference.
    pub fn draws(&self, r: Rc) -> bool { self.ev == Ev::Draw && r.grow(6.0).meets(&self.view.and(&self.dirty)) }

    pub fn over(&self, r: Rc) -> bool { r.has(self.mouse.0, self.mouse.1) && self.view.has(self.mouse.0, self.mouse.1) }

    pub fn key(&self) -> Option<u32> { if let Ev::Key(k) = self.ev { Some(k) } else { None } }

    /// Mouse and focus handling all controls share. True when the mouse is on it.
    pub fn touch(&mut self, id: u32, r: Rc, cursor: Cursor) -> bool {
        if !self.disabled { self.stops.push((id, r)); }
        self.grab(id, r, cursor)
    }

    /// The same for something only the mouse can use.
    pub fn grab(&mut self, id: u32, r: Rc, cursor: Cursor) -> bool {
        let over = !self.disabled && self.over(r) && (self.active == 0 || self.active == id);
        if over { self.next_hot = id; self.next_hot_rect = r; self.cursor = cursor; }
        if over && matches!(self.ev, Ev::Down | Ev::Double) { self.active = id; self.focus = id; }
        over
    }

    /// A control that can be pressed by mouse or keyboard.
    pub fn press(&mut self, id: u32, r: Rc) -> bool {
        let over = self.touch(id, r, Cursor::Hand);
        let hit = !self.disabled && ((self.ev == Ev::Up && self.active == id && over) || (self.focus == id && matches!(self.ev, Ev::Key(VK_SPACE | VK_RETURN))));
        self.used |= hit;
        hit
    }

    pub fn ring(&mut self, id: u32, r: Rc, radius: f32) {
        if self.keys && self.focus == id { self.c.outline(r.grow(3.0), radius + 2.0, 1.5, TEXT, 1.0); }
    }

    // ---- controls ---------------------------------------------------------

    /// The background of a card: a rounded panel with a fine edge.
    pub fn card(&mut self, r: Rc) {
        if self.draws(r) { self.c.round(r, 14.0, BORDER, 1.0); self.c.round(r.grow(-1.0), 13.0, CARD, 1.0); }
    }

    pub fn label(&mut self, r: Rc, t: &str, f: Font, color: u32, align: Align) { if self.draws(r) { self.c.text(r, t, f, color, align, false); } }

    /// Wrapped text. Returns its height.
    pub fn note(&mut self, x: f32, y: f32, w: f32, t: &str, color: u32, align: Align) -> f32 {
        let h = self.c.measure(t, Font::Normal, Some(w)).1;
        let r = rc(x, y, w, h + 1.0);
        if self.draws(r) { self.c.text(r, t, Font::Normal, color, align, true); }
        h
    }

    pub fn button(&mut self, id: u32, r: Rc, t: &str, back: Option<u32>) -> bool {
        let hit = self.press(id, r);
        if self.draws(r) {
            let on = self.hover(id, r);
            let primary = back == Some(PRIMARY);
            if let Some(b) = back {
                self.c.round(r, 9.0, mix(b, lighter(b), on), 1.0);
                if !primary { self.c.outline(r, 9.0, 1.0, mix(CHOSEN, MUTED, on), 0.6); }
            }
            let color = if back.is_none() { mix(ACCENT, TEXT, on) } else if primary { ON_PRIMARY } else { TEXT };
            self.c.text(r, t, if primary { Font::Bold } else { Font::Normal }, color, Align::Center, false);
            self.ring(id, r, 9.0);
        }
        hit
    }

    pub fn checkbox(&mut self, id: u32, x: f32, y: f32, t: &str, on: &mut bool) -> (bool, f32) {
        let w = 24.0 + self.c.measure(t, Font::Normal, None).0;
        let r = rc(x, y, w, 22.0);
        let hit = self.press(id, r);
        if hit { *on = !*on; }
        if self.draws(r) {
            let b = rc(x, y + 3.0, 16.0, 16.0);
            let lit = self.hover(id, r);
            let k = self.ease_in(EASE_OWN | id as u64, *on as u8 as f32, 0.02, r);
            self.tick(b, k, lit);
            self.c.text(rc(x + 24.0, y, w, 22.0), t, Font::Normal, mix(SOFT, TEXT, lit), Align::Left, false);
            self.ring(id, r, 4.0);
        }
        (hit, w)
    }

    /// A row of options. Gives the one just picked. The options take the numbers after `id`.
    pub fn segments(&mut self, id: u32, x: f32, y: f32, options: &[&str], chosen: Option<usize>) -> (Option<usize>, f32) {
        let widths: Vec<f32> = options.iter().map(|t| self.c.measure(t, Font::Normal, None).0 + 24.0).collect();
        let w = widths.iter().sum::<f32>() + 6.0;
        (self.options(id, rc(x, y, w, 34.0), options, &widths, chosen), w)
    }

    /// The same filling a width, with options equally wide.
    pub fn segments_in(&mut self, id: u32, r: Rc, options: &[&str], chosen: Option<usize>) -> Option<usize> {
        let one = (r.w - 6.0) / options.len().max(1) as f32;
        self.options(id, r, options, &vec![one; options.len()], chosen)
    }

    fn options(&mut self, id: u32, all: Rc, options: &[&str], widths: &[f32], chosen: Option<usize>) -> Option<usize> {
        const PAD: f32 = 3.0;
        const ROUND: f32 = 7.0;
        let h = all.h - 2.0 * PAD;
        if self.draws(all) {
            self.c.round(all, ROUND + 2.0, WELL, 1.0);
            // The chosen option's back slides to a new choice.
            if let Some(c) = chosen.filter(|c| *c < widths.len()) {
                let (tx, tw) = (PAD + widths[..c].iter().sum::<f32>(), widths[c]);
                let px = self.ease_in(EASE_GLIDE | (id as u64) << 1, tx, 0.3, all) + all.x;
                let pw = self.ease_in(EASE_GLIDE | (id as u64) << 1 | 1, tw, 0.3, all);
                self.c.round(rc(px, all.y + PAD, pw, h), ROUND, PICKED, 1.0);
            }
        }
        let mut picked = None;
        let mut at = all.x + PAD;
        for (i, (t, w)) in options.iter().zip(widths).enumerate() {
            let one = id + i as u32;
            let r = rc(at, all.y + PAD, *w, h);
            if self.press(one, r) && chosen != Some(i) { picked = Some(i); }
            if self.draws(r) {
                let on = chosen == Some(i);
                let lit = self.hover(one, r);
                if !on && lit > 0.0 { self.c.round(r, ROUND, RAISED, lit); }
                self.c.text(r, t, Font::Normal, if on { ON_PICKED } else { mix(SOFT, TEXT, lit) }, Align::Center, false);
                self.ring(one, r, ROUND);
            }
            at += w;
        }
        picked
    }

    /// An option that stands by itself, with its own edge. `mark` is a color shown in front of the text.
    pub fn chip(&mut self, id: u32, r: Rc, t: &str, on: bool, radius: f32, mark: Option<u32>) -> bool {
        let hit = self.press(id, r);
        if self.draws(r) {
            let lit = self.hover(id, r);
            let k = self.ease_in(EASE_OWN | id as u64, on as u8 as f32, 0.02, r);
            self.c.round(r, radius, mix(EDGE, PICKED_EDGE, k.max(lit * 0.5)), 1.0);
            self.c.round(r.grow(-1.0), radius - 1.0, mix(mix(CARD, RAISED, lit), PICKED, k), 1.0);
            let color = mix(mix(SOFT, TEXT, lit), ON_PICKED, k);
            match mark {
                Some(m) => {
                    self.c.round(rc(r.x + 12.0, r.y + r.h / 2.0 - 1.5, 14.0, 3.0), 1.5, m, 1.0);
                    self.c.text(rc(r.x + 34.0, r.y, r.w - 38.0, r.h), t, Font::Normal, color, Align::Left, false);
                }
                None => self.c.text(rc(r.x + 4.0, r.y, r.w - 8.0, r.h), t, Font::Normal, color, Align::Center, false),
            }
            self.ring(id, r, radius);
        }
        hit
    }

    /// A button without a fill.
    pub fn quiet_button(&mut self, id: u32, r: Rc, t: &str) -> bool {
        let hit = self.press(id, r);
        if self.draws(r) {
            let lit = self.hover(id, r);
            if lit > 0.0 { self.c.round(r, 10.0, RAISED, lit * 0.7); }
            self.c.outline(r, 10.0, 1.0, mix(EDGE, MUTED, lit * 0.6), 1.0);
            self.c.text(r, t, Font::Normal, mix(0xC9CFD5, TEXT, lit), Align::Center, false);
            self.ring(id, r, 10.0);
        }
        hit
    }

    /// A button that opens a menu under itself.
    pub fn drop_down(&mut self, id: u32, r: Rc, t: &str) -> bool {
        let hit = self.button(id, r, "", Some(RAISED));
        self.label(rc(r.x + 12.0, r.y, r.w - 36.0, r.h), t, Font::Normal, TEXT, Align::Left);
        self.label(rc(r.right() - 26.0, r.y, 18.0, r.h), "▾", Font::Normal, SOFT, Align::Center);
        hit
    }

    /// A setting: its name, a line about it, and a box to check on the right. All of it can be pressed.
    pub fn setting(&mut self, id: u32, r: Rc, t: &str, about: &str, on: &mut bool) -> bool {
        let hit = self.press(id, r);
        if hit { *on = !*on; }
        if self.draws(r) {
            let lit = self.hover(id, r);
            self.c.text(rc(r.x, r.y + 11.0, r.w - 34.0, 20.0), t, Font::Medium, TEXT, Align::Left, false);
            self.c.text(rc(r.x, r.y + 31.0, r.w - 34.0, 18.0), about, Font::Fine, MUTED, Align::Left, false);
            let k = self.ease_in(EASE_OWN | id as u64, *on as u8 as f32, 0.02, r);
            self.tick(rc(r.right() - 20.0, r.y + r.h / 2.0 - 9.0, 18.0, 18.0), k, lit);
            self.ring(id, rc(r.right() - 20.0, r.y + r.h / 2.0 - 9.0, 18.0, 18.0), 5.0);
        }
        hit
    }

    /// The same in one line.
    pub fn switch(&mut self, id: u32, r: Rc, t: &str, on: &mut bool) -> bool {
        let hit = self.press(id, r);
        if hit { *on = !*on; }
        if self.draws(r) {
            let lit = self.hover(id, r);
            self.c.text(rc(r.x, r.y, r.w - 34.0, r.h), t, Font::Medium, TEXT, Align::Left, false);
            let b = rc(r.right() - 20.0, r.y + r.h / 2.0 - 9.0, 18.0, 18.0);
            let k = self.ease_in(EASE_OWN | id as u64, *on as u8 as f32, 0.02, r);
            self.tick(b, k, lit);
            self.ring(id, b, 5.0);
        }
        hit
    }

    /// The box of a checkbox, checked from 0 to 1.
    fn tick(&mut self, b: Rc, k: f32, lit: f32) {
        if k < 1.0 { self.c.outline(b, 5.0, 1.4, mix(0x5A636E, TEXT, lit), 1.0 - k); }
        if k <= 0.0 { return; }
        self.c.round(b, 5.0, ACCENT, k);
        let ink = mix(ACCENT, ON_PRIMARY, k);
        let at = |x: f32, y: f32| (b.x + x * b.w / 16.0, b.y + y * b.h / 16.0);
        self.c.line(at(4.2, 8.2), at(7.0, 11.0), 1.8, ink);
        self.c.line(at(7.0, 11.0), at(12.0, 5.2), 1.8, ink);
    }

    /// A line drawing, in a color.
    pub fn icon(&mut self, i: Icon, r: Rc, color: u32) {
        if !self.draws(r) { return; }
        let k = r.w / 24.0;
        for l in i.lines() { for p in l.windows(2) { self.c.line((r.x + p[0].0 * k, r.y + p[0].1 * k), (r.x + p[1].0 * k, r.y + p[1].1 * k), 1.8 * k.max(0.75), color); } }
    }

    pub fn slider(&mut self, id: u32, r: Rc, lo: i32, hi: i32, big: i32, value: &mut i32) -> bool {
        const THUMB: f32 = 8.0;
        self.touch(id, r, Cursor::Hand);
        let before = *value;
        let span = r.w - 2.0 * THUMB;
        if self.active == id && matches!(self.ev, Ev::Down | Ev::Double | Ev::Move) {
            let t = ((self.mouse.0 - r.x - THUMB) / span).clamp(0.0, 1.0);
            *value = lo + (t * (hi - lo) as f32).round() as i32;
        }
        if self.focus == id && !self.disabled {
            let step = match self.key() {
                Some(VK_LEFT | VK_DOWN) => -1, Some(VK_RIGHT | VK_UP) => 1, Some(VK_PRIOR) => big, Some(VK_NEXT) => -big,
                Some(VK_HOME) => lo - hi, Some(VK_END) => hi - lo, _ => 0,
            };
            if step != 0 { *value = (*value + step).clamp(lo, hi); self.keys = true; self.used = true; }
        }
        if self.draws(r) {
            let x = r.x + THUMB + span * (*value - lo) as f32 / (hi - lo) as f32;
            let y = r.y + r.h / 2.0;
            self.c.round(rc(r.x, y - 3.0, r.w, 6.0), 3.0, RAISED, 1.0);
            self.c.round(rc(r.x, y - 3.0, x - r.x, 6.0), 3.0, ACCENT, 1.0);
            let grow = self.ease_in(id as u64, (self.hot == id || self.active == id) as u8 as f32, 0.02, r.grow(4.0));
            self.c.disc(x, y, THUMB + grow * 1.5, 0xFFFFFF);
            self.c.disc(x, y, 3.5, ACCENT);
            self.ring(id, r, 6.0);
        }
        *value != before
    }
}

/// The app's line drawings, on a grid of 24 by 24.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon { Home, Screen, Cooling, Lighting, Audio, Devices, Settings, Globe, Play, Picture, Layout, Power, More, Info }

impl Icon {
    fn lines(self) -> Vec<Vec<(f32, f32)>> {
        /// Part of a circle or an ellipse, between two angles in degrees, clockwise from the right.
        fn arc(x: f32, y: f32, rx: f32, ry: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
            let n = ((to - from).abs() / 18.0).ceil().max(2.0) as i32;
            (0..=n).map(|i| { let a = (from + (to - from) * i as f32 / n as f32).to_radians(); (x + rx * a.cos(), y + ry * a.sin()) }).collect()
        }
        match self {
            Icon::Home => vec![vec![(3.0, 11.0), (12.0, 3.0), (21.0, 11.0), (21.0, 20.5), (15.0, 20.5), (15.0, 15.0), (9.0, 15.0), (9.0, 20.5), (3.0, 20.5), (3.0, 11.0)]],
            Icon::Screen => vec![arc(12.0, 12.0, 9.0, 9.0, 0.0, 360.0), vec![(12.0, 8.0), (12.0, 12.0), (15.0, 14.0)]],
            Icon::Cooling => {
                let mut v = vec![arc(12.0, 12.0, 2.0, 2.0, 0.0, 360.0)];
                // Four blades, each a loop that starts and ends at the hub.
                for q in 0..4 {
                    let blade = [(12.0f32, 10.0f32), (12.4, 6.5), (13.8, 3.8), (16.0, 3.0), (17.8, 4.2), (17.6, 7.0), (16.0, 9.0), (14.0, 10.0)];
                    v.push(blade.iter().map(|&(x, y)| { let (dx, dy) = (x - 12.0, y - 12.0); match q { 0 => (x, y), 1 => (12.0 - dy, 12.0 + dx), 2 => (12.0 - dx, 12.0 - dy), _ => (12.0 + dy, 12.0 - dx) } }).collect());
                }
                v
            }
            Icon::Lighting => {
                let mut bulb = vec![(9.0, 16.0), (8.6, 14.4)];
                bulb.extend(arc(12.0, 9.0, 6.0, 6.0, 130.0, 410.0));
                bulb.extend([(15.4, 14.4), (15.0, 16.0), (9.0, 16.0)]);
                vec![bulb, vec![(9.0, 18.5), (15.0, 18.5)], vec![(10.0, 21.0), (14.0, 21.0)]]
            }
            Icon::Audio => vec![arc(12.0, 12.5, 8.5, 8.5, 180.0, 360.0), vec![(3.5, 12.5), (3.5, 19.5), (7.5, 19.5), (7.5, 13.5), (3.5, 13.5)], vec![(20.5, 12.5), (20.5, 19.5), (16.5, 19.5), (16.5, 13.5), (20.5, 13.5)]],
            Icon::Settings => vec![vec![(4.0, 7.0), (14.0, 7.0)], vec![(18.0, 7.0), (20.0, 7.0)], vec![(4.0, 17.0), (8.0, 17.0)], vec![(12.0, 17.0), (20.0, 17.0)], vec![(16.0, 5.0), (16.0, 9.0)], vec![(10.0, 15.0), (10.0, 19.0)]],
            // A plug.
            Icon::Devices => vec![vec![(9.0, 3.0), (9.0, 8.0)], vec![(15.0, 3.0), (15.0, 8.0)], vec![(5.5, 8.0), (18.5, 8.0)], vec![(7.0, 8.0), (7.0, 12.0)], arc(12.0, 12.0, 5.0, 5.0, 0.0, 180.0), vec![(17.0, 12.0), (17.0, 8.0)], vec![(12.0, 17.0), (12.0, 21.0)]],
            Icon::Globe => vec![arc(12.0, 12.0, 9.0, 9.0, 0.0, 360.0), arc(12.0, 12.0, 4.0, 9.0, 0.0, 360.0), vec![(3.0, 12.0), (21.0, 12.0)]],
            Icon::Play => vec![vec![(8.0, 5.0), (19.0, 12.0), (8.0, 19.0), (8.0, 5.0)]],
            Icon::Picture => vec![vec![(3.0, 5.0), (21.0, 5.0), (21.0, 19.0), (3.0, 19.0), (3.0, 5.0)], vec![(3.0, 16.0), (9.0, 10.5), (14.0, 15.5), (16.5, 13.0), (21.0, 17.0)], arc(16.0, 9.0, 1.4, 1.4, 0.0, 360.0)],
            Icon::Layout => vec![arc(12.0, 13.0, 8.0, 8.0, 150.0, 390.0), vec![(12.0, 13.0), (15.5, 8.5)]],
            Icon::Power => vec![vec![(12.0, 3.0), (12.0, 12.0)], arc(12.0, 12.5, 8.0, 8.0, -45.0, 225.0)],
            Icon::Info => vec![arc(12.0, 12.0, 9.0, 9.0, 0.0, 360.0), vec![(12.0, 11.0), (12.0, 16.5)], vec![(12.0, 7.5), (12.0, 7.6)]],
            Icon::More => [6.0, 12.0, 18.0].iter().map(|&x| vec![(x, 12.0), (x + 0.1, 12.0)]).collect(),
        }
    }
}

fn lighter(c: u32) -> u32 { [16, 8, 0].iter().map(|s| (((c >> s & 255) * 5 / 4).min(255)) << s).sum() }

/// The place of a mouse message, in window units.
pub fn mouse_at(l: isize, scale: f32) -> (f32, f32) { (l as i16 as f32 / scale, (l >> 16) as i16 as f32 / scale) }

/// The wheel message gives a place on the display; this turns it into one in the window.
pub fn wheel_at(h: H, l: isize) -> isize {
    let mut p = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
    unsafe { ScreenToClient(h, &mut p) };
    (p.y << 16 | p.x & 0xFFFF) as isize
}

pub fn display_scale() -> f32 {
    const LOGPIXELSX: i32 = 88;
    unsafe {
        let dc = GetDC(0);
        let d = GetDeviceCaps(dc, LOGPIXELSX);
        ReleaseDC(0, dc);
        d.max(96) as f32 / 96.0
    }
}

/// Creates a window whose inside has this size, in the middle of the screen or over its owner. Not yet visible.
/// Lets Windows 11's Mica, the blurred wallpaper, show behind a window. False where Windows has none, and the window stays as it is.
pub fn mica(hwnd: H) -> bool {
    const BACKDROP: u32 = 38;
    const FIRST: u32 = 22621; // Windows 11 22H2
    const MICA: i32 = 2;
    if crate::diag::windows_build() < FIRST { return false; }
    unsafe { DwmSetWindowAttribute(hwnd, BACKDROP, &MICA, 4) == 0 && DwmExtendFrameIntoClientArea(hwnd, &[-1; 4]) == 0 }
}

pub fn create_window(class: &str, title: &str, proc: WNDPROC, style: u32, size: (f32, f32), owner: H) -> H {
    let c = crate::util::wide(class);
    let s = display_scale();
    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        const DOUBLE_CLICKS: u32 = 8;
        // Registering again fails harmlessly.
        RegisterClassW(&WNDCLASSW {
            style: DOUBLE_CLICKS, proc, cls_extra: 0, wnd_extra: 0, instance: inst, icon: LoadImageW(inst, 1 as _, 1, 0, 0, 0x8040), cursor: 0,
            background: 0, menu: std::ptr::null(), name: c.as_ptr(),
        });
        let mut r = RECT { l: 0, t: 0, r: (size.0 * s) as i32, b: (size.1 * s) as i32 };
        AdjustWindowRectEx(&mut r, style, 0, 0);
        let mut area = RECT::default();
        const WORK_AREA: u32 = 0x30;
        SystemParametersInfoW(WORK_AREA, 0, &mut area as *mut RECT as Ptr, 0);
        let (w, h) = ((r.r - r.l).min(area.r - area.l), (r.b - r.t).min(area.b - area.t));
        let mut over = area;
        if owner != 0 { GetWindowRect(owner, &mut over); }
        let x = ((over.l + over.r - w) / 2).clamp(area.l, (area.r - w).max(area.l));
        let y = ((over.t + over.b - h) / 2).clamp(area.t, (area.b - h).max(area.t));
        let hwnd = CreateWindowExW(0, c.as_ptr(), crate::util::wide(title).as_ptr(), style, x, y, w, h, owner, 0, inst, std::ptr::null_mut());
        const DARK_TITLE: u32 = 20;
        DwmSetWindowAttribute(hwnd, DARK_TITLE, &1, 4);
        hwnd
    }
}

/// The program's own icon in a size, or 0 in a build without one.
pub fn app_icon(size: i32) -> H { unsafe { LoadImageW(GetModuleHandleW(std::ptr::null()), 1 as _, 1, size, size, 0) } }
