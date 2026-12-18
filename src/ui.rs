//! A small set of controls. The window describes all its controls anew for every event and every
//! drawing; nothing else is kept. A pass either handles one event or draws, never both.

use crate::paint::{rc, Align, Canvas, Font, Rc};
use crate::win::*;
use std::collections::HashMap;
use std::time::Instant;

pub const BACK: u32 = 0x0D0F12;
pub const CARD: u32 = 0x16191E;
pub const BORDER: u32 = 0x23282F;
pub const RAISED: u32 = 0x232830;
pub const CHOSEN: u32 = 0x333A44;
pub const TEXT: u32 = 0xE9ECEF;
pub const SOFT: u32 = 0xB4BBC3;
pub const MUTED: u32 = 0x8C959F;
pub const ACCENT: u32 = 0x4FD1E8;
pub const PRIMARY: u32 = 0x3EC6DE;
/// Text on the primary colour.
pub const ON_PRIMARY: u32 = 0x062027;
pub const WARN: u32 = 0xF6C892;
pub const LIVE: u32 = 0xF0A35E;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ev { Draw, Move, Down, Double, Up, Right, Wheel(f32), Key(u32) }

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
pub enum Cursor { Arrow = 32512, Hand = 32649, SizeNwse = 32642, SizeNesw = 32643, SizeAll = 32646 }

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
    /// Controls drawn now cannot be used: they are greyed out.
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

/// Blends two colours: t = 0 gives a, 1 gives b.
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

    /// Moves a value a step towards `target`, about 90% of the way in a tenth of a second, and gives it.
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
    fn hover(&mut self, id: u32, r: Rc) -> f32 { let on = (self.hot == id) as u8 as f32; self.ease_in(id as u64, on, 0.02, r) }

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
            if k < 1.0 { self.c.outline(b, 5.0, 1.4, mix(MUTED, TEXT, lit), 1.0 - k); }
            if k > 0.0 {
                self.c.round(b, 5.0, ACCENT, k);
                let ink = mix(ACCENT, BACK, k);
                self.c.line((x + 4.2, y + 11.2), (x + 7.0, y + 14.0), 1.8, ink);
                self.c.line((x + 7.0, y + 14.0), (x + 12.0, y + 8.2), 1.8, ink);
            }
            self.c.text(rc(x + 24.0, y, w, 22.0), t, Font::Normal, mix(SOFT, TEXT, lit), Align::Left, false);
            self.ring(id, r, 4.0);
        }
        (hit, w)
    }

    /// A row of options. Gives the one just picked. The options take the numbers after `id`.
    pub fn segments(&mut self, id: u32, x: f32, y: f32, options: &[&str], chosen: Option<usize>) -> (Option<usize>, f32) {
        const H: f32 = 32.0;
        let widths: Vec<f32> = options.iter().map(|t| self.c.measure(t, Font::Normal, None).0 + 22.0).collect();
        let all = rc(x, y, widths.iter().sum::<f32>() + 4.0, H);
        if self.draws(all) {
            self.c.round(all, H / 2.0, BACK, 1.0);
            self.c.outline(all, H / 2.0, 1.0, BORDER, 1.0);
            // The chosen option's pill slides to a new choice.
            if let Some(c) = chosen.filter(|c| *c < widths.len()) {
                let (tx, tw) = (x + 2.0 + widths[..c].iter().sum::<f32>(), widths[c]);
                let px = self.ease_in(EASE_GLIDE | (id as u64) << 1, tx - x, 0.3, all) + x;
                let pw = self.ease_in(EASE_GLIDE | (id as u64) << 1 | 1, tw, 0.3, all);
                let r = rc(px, y + 2.0, pw, H - 4.0);
                self.c.round(r, r.h / 2.0, ACCENT, 0.16);
                self.c.outline(r, r.h / 2.0, 1.0, ACCENT, 0.55);
            }
        }
        let mut picked = None;
        let mut at = x + 2.0;
        for (i, (t, w)) in options.iter().zip(&widths).enumerate() {
            let one = id + i as u32;
            let r = rc(at, y + 2.0, *w, H - 4.0);
            if self.press(one, r) && chosen != Some(i) { picked = Some(i); }
            if self.draws(r) {
                let on = chosen == Some(i);
                let lit = self.hover(one, r);
                if !on && lit > 0.0 { self.c.round(r, r.h / 2.0, RAISED, lit); }
                self.c.text(r, t, if on { Font::Bold } else { Font::Normal }, if on { 0xD8F7FC } else { mix(SOFT, TEXT, lit) }, Align::Center, false);
                self.ring(one, r, r.h / 2.0);
            }
            at += w;
        }
        (picked, all.w)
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
