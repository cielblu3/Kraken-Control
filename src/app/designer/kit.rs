//! The designer's own controls: boxes to type in, drop-down lists with a search, a colour picker, line icons.

use super::*;
use kraken_lcd::tiny_skia::{self, LineCap, LineJoin, Paint, PathBuilder, Stroke, Transform};

/// What typing in a box changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Target { Field(&'static str), Bg(&'static str), Name, Layer(usize), ElementName(usize), Place(char), Custom(bool), Hex, Search }

pub struct Edit {
    pub id: u32,
    pub target: Target,
    pub text: String,
    /// Places in characters: where the caret is, and the other end of the selection.
    pub caret: usize,
    pub anchor: usize,
    pub area: bool,
    pub max: usize,
    pub numeric: bool,
    pub rect: Rc,
    pub original: String,
    pub scroll: f32,
}

/// Where a picture chosen in the file window goes.
pub enum PickFor { NewPicture(Vec<(String, Json)>), Field(&'static str), Background, Slide }

#[derive(Clone, Debug)]
pub enum ListFor { Field(&'static str), Bg(&'static str), Preset, Shape }

#[derive(Clone, Debug)]
pub enum ColorFor { Field(&'static str), Bg(&'static str) }

pub enum Popup {
    List { anchor: Rc, at: Rc, opts: Vec<(String, String)>, current: String, what: ListFor, fonts: bool, hi: usize, scroll: f32, search: String },
    Color { anchor: Rc, at: Rc, what: ColorFor, hsv: [f32; 3], value: String, grab: u8 },
}

impl Popup {
    pub fn rect(&self) -> Rc { match self { Popup::List { at, .. } | Popup::Color { at, .. } => *at } }
    pub fn anchor(&self) -> Rc { match self { Popup::List { anchor, .. } | Popup::Color { anchor, .. } => *anchor } }
    pub fn color_value(&self) -> Option<String> { if let Popup::Color { value, .. } = self { Some(value.clone()) } else { None } }
}

const POP: u32 = 9000;
const ROW: f32 = 30.0;

fn chars(s: &str) -> usize { s.chars().count() }
fn byte_at(s: &str, i: usize) -> usize { s.char_indices().nth(i).map_or(s.len(), |(b, _)| b) }

impl Ed {
    // ---- typing ----
    pub(super) fn start_edit(&mut self, target: Target, value: &str, max: usize, area: bool, rect: Rc) {
        let n = chars(value);
        let numeric = matches!(target, Target::Place(_) | Target::Custom(_)) || matches!(&target, Target::Field(k) | Target::Bg(k) if self.is_number_field(k));
        self.edit = Some(Edit { id: 0, target, text: value.to_string(), caret: n, anchor: 0, area, max, numeric, rect, original: value.to_string(), scroll: 0.0 });
        self.redraw();
    }

    fn is_number_field(&self, k: &str) -> bool {
        let f = self.sel.first().and_then(|i| self.l.elements.get(*i)).and_then(|e| e.field(k)).or_else(|| self.l.background.field(k));
        f.is_some_and(|f| matches!(f.t, model::T::Num { .. } | model::T::Int { .. }))
    }

    /// Ends typing and keeps what was typed.
    pub(super) fn commit_edit(&mut self) {
        let Some(e) = self.edit.take() else { return };
        self.apply_text(&e.target, &e.text, true);
        self.redraw();
    }

    fn cancel_edit(&mut self) {
        let Some(e) = self.edit.take() else { return };
        if e.text != e.original && matches!(e.target, Target::Name | Target::Field(_)) && !e.numeric { self.apply_text(&e.target, &e.original, false); }
        if e.target == Target::Search { self.close_popup(); }
        self.redraw();
    }

    /// What typing does: at once for words, when done for numbers and names.
    fn apply_text(&mut self, t: &Target, text: &str, done: bool) {
        let number = text.trim().replace(',', ".").parse::<f64>().ok();
        match t {
            Target::Field(k) if self.is_number_field(k) => if done { if let Some(v) = number { self.set_all(k, V::N(v)); } },
            Target::Bg(k) if self.is_number_field(k) => if done { if let Some(v) = number { self.set_bg(k, V::N(v)); } },
            Target::Field(k) => { self.set_all(k, V::S(text.to_string())); }
            Target::Bg(k) => { self.set_bg(k, V::S(text.to_string())); }
            Target::Name => {
                let n: String = text.trim().chars().take(60).collect();
                self.l.name = if n.is_empty() { "My Layout".into() } else { n };
                self.changed();
            }
            Target::Layer(i) | Target::ElementName(i) => if done && *i < self.l.elements.len() {
                let v: String = text.trim().chars().take(40).collect();
                let mut plain = self.l.elements[*i].clone();
                plain.set("name", V::S(String::new()));
                let name = if v == Ed::label(&plain) { String::new() } else { v };
                self.l.elements[*i].set("name", V::S(name));
                self.changed();
            },
            Target::Place(c) => if done { if let Some(v) = number { self.place4(*c, v); } },
            Target::Custom(w) => if done {
                if let Some(v) = number {
                    let v = v.round().clamp(64.0, 2048.0) as f32;
                    if *w { self.sw = v; } else { self.sh = v; }
                    self.preset = "custom".into();
                    self.zoom = None;
                    self.stage_dirty = true;
                    self.thumbs.clear();
                }
            },
            Target::Hex => {
                let mut v = text.trim().to_lowercase();
                if !v.starts_with('#') { v.insert(0, '#'); }
                if from_hex(&v).is_some() { self.set_color(&v, true); }
            }
            Target::Search => if let Some(Popup::List { search, hi, scroll, .. }) = &mut self.popup { *search = text.to_string(); *hi = 0; *scroll = 0.0; },
        }
    }

    pub(super) fn edit_key(&mut self, k: u32) {
        let ctrl = unsafe { GetKeyState(17) } < 0;
        let shift = unsafe { GetKeyState(16) } < 0;
        if self.edit.as_ref().is_some_and(|e| e.target == Target::Search) && matches!(k, VK_UP | VK_DOWN | VK_RETURN | VK_ESCAPE | VK_PRIOR | VK_NEXT) { self.popup_key(k); return; }
        let Some(e) = self.edit.as_mut() else { return };
        let n = chars(&e.text);
        let (lo, hi) = (e.caret.min(e.anchor), e.caret.max(e.anchor));
        let mut typed = false;
        match k {
            VK_LEFT => { e.caret = if !shift && lo != hi { lo } else { e.caret.saturating_sub(1) }; if !shift { e.anchor = e.caret; } }
            VK_RIGHT => { e.caret = if !shift && lo != hi { hi } else { (e.caret + 1).min(n) }; if !shift { e.anchor = e.caret; } }
            VK_HOME | VK_END => {
                let (start, end) = line_bounds(&e.text, e.caret);
                e.caret = if k == VK_HOME { if ctrl { 0 } else { start } } else if ctrl { n } else { end };
                if !shift { e.anchor = e.caret; }
            }
            VK_UP | VK_DOWN if e.area => {
                let (start, _) = line_bounds(&e.text, e.caret);
                let col = e.caret - start;
                let lines: Vec<&str> = e.text.split('\n').collect();
                let row = e.text.chars().take(e.caret).filter(|c| *c == '\n').count();
                let to = if k == VK_UP { row.checked_sub(1) } else if row + 1 < lines.len() { Some(row + 1) } else { None };
                if let Some(to) = to {
                    let base: usize = lines[..to].iter().map(|l| chars(l) + 1).sum();
                    e.caret = base + col.min(chars(lines[to]));
                    if !shift { e.anchor = e.caret; }
                }
            }
            8 | VK_DELETE => {
                let (a, b) = if lo != hi { (lo, hi) } else if k == 8 { (lo.saturating_sub(1), lo) } else { (lo, (lo + 1).min(n)) };
                let (ba, bb) = (byte_at(&e.text, a), byte_at(&e.text, b));
                e.text.replace_range(ba..bb, "");
                e.caret = a;
                e.anchor = a;
                typed = true;
            }
            VK_RETURN if !e.area => { self.commit_edit(); return; }
            VK_ESCAPE => { self.cancel_edit(); return; }
            _ if ctrl && k == b'A' as u32 => { e.anchor = 0; e.caret = n; }
            _ if ctrl && (k == b'C' as u32 || k == b'X' as u32) => {
                if lo != hi {
                    let s: String = e.text.chars().skip(lo).take(hi - lo).collect();
                    kraken::diag::copy_to_clipboard(self.hwnd, &s);
                    if k == b'X' as u32 { let (ba, bb) = (byte_at(&e.text, lo), byte_at(&e.text, hi)); e.text.replace_range(ba..bb, ""); e.caret = lo; e.anchor = lo; typed = true; }
                }
            }
            _ if ctrl && k == b'V' as u32 => { if let Some(t) = clipboard_text() { self.insert(&t); } return; }
            _ => return,
        }
        if typed { self.edited(); }
        self.redraw();
    }

    pub(super) fn char_typed(&mut self, c: u32) {
        if self.edit.is_none() { return; }
        let ctrl = unsafe { GetKeyState(17) } < 0;
        if ctrl && c < 32 { return; }
        let Some(ch) = char::from_u32(c) else { return };
        if ch == '\r' || ch == '\n' {
            if self.edit.as_ref().is_some_and(|e| e.area) { self.insert("\n"); }
            return;
        }
        self.insert(&ch.to_string());
    }

    fn insert(&mut self, t: &str) {
        let Some(e) = self.edit.as_mut() else { return };
        let t: String = if e.area { t.replace("\r\n", "\n") } else { t.replace(['\r', '\n'], " ") };
        let (lo, hi) = (e.caret.min(e.anchor), e.caret.max(e.anchor));
        let room = e.max.saturating_sub(chars(&e.text) - (hi - lo));
        let t: String = t.chars().take(room).collect();
        let (ba, bb) = (byte_at(&e.text, lo), byte_at(&e.text, hi));
        e.text.replace_range(ba..bb, &t);
        e.caret = lo + chars(&t);
        e.anchor = e.caret;
        self.edited();
        self.redraw();
    }

    /// Words typed take effect at once, as the old page's did.
    fn edited(&mut self) {
        let Some(e) = &self.edit else { return };
        let (t, text) = (e.target.clone(), e.text.clone());
        if !e.numeric && !matches!(t, Target::Layer(_) | Target::ElementName(_)) { self.apply_text(&t, &text, false); }
    }

    /// A box to type in. Words change the layout as they are typed; numbers and names when Enter is pressed or it is left.
    pub(super) fn text_box(&mut self, id: u32, r: Rc, value: &str, target: Target, max: usize, area: bool) {
        let over = self.ui.touch(id, r, Cursor::Text);
        let mine = self.edit.as_ref().is_some_and(|e| e.target == target);
        let font = if area { Font::Normal } else { Font::Normal };
        if over && matches!(self.ui.ev, Ev::Down | Ev::Double) {
            if !mine { self.commit_edit(); self.start_edit(target.clone(), value, max, area, r); }
            let at = self.caret_at(r, self.ui.mouse);
            if let Some(e) = self.edit.as_mut() {
                e.rect = r;
                e.id = id;
                if self.ui.ev == Ev::Double || !mine { e.anchor = 0; e.caret = chars(&e.text); if self.ui.ev != Ev::Double && mine { e.caret = at; e.anchor = at; } }
                else { e.caret = at; if unsafe { GetKeyState(16) } >= 0 { e.anchor = at; } }
            }
            self.redraw();
        } else if self.ui.ev == Ev::Move && self.ui.active == id && mine {
            let at = self.caret_at(r, self.ui.mouse);
            if let Some(e) = self.edit.as_mut() { e.caret = at; }
            self.redraw();
        }
        if let Some(e) = self.edit.as_mut().filter(|e| e.target == target) { e.rect = r; e.id = id; }
        if !self.ui.draws(r) { return; }
        let editing = self.edit.as_ref().filter(|e| e.target == target);
        let lit = self.ui.hover(id, r);
        self.ui.c.round(r, 6.0, if editing.is_some() { ACCENT } else { mix(BORDER, 0x3A424C, lit) }, 1.0);
        self.ui.c.round(r.grow(-1.0), 5.0, RAISED, 1.0);
        let inner = rc(r.x + 6.0, r.y + 1.0, r.w - 12.0, r.h - 2.0);
        self.ui.c.set_clip(Some(inner.and(&self.ui.view)));
        let line_h = 18.0;
        match editing {
            None => {
                if area {
                    for (n, l) in value.split('\n').enumerate() { self.ui.c.text(rc(inner.x, inner.y + 3.0 + n as f32 * line_h, inner.w, line_h), l, font, TEXT2, Align::Left, false); }
                } else { self.ui.c.text(inner, value, font, TEXT2, Align::Left, false); }
            }
            Some(e) => {
                let (text, caret, anchor) = (e.text.clone(), e.caret, e.anchor);
                let (lo, hi) = (caret.min(anchor), caret.max(anchor));
                // Moves the text sideways so the caret stays in the box.
                let cx = self.ui.c.measure(&text.chars().take(caret).collect::<String>().rsplit('\n').next().unwrap_or("").to_string(), font, None).0;
                let mut scroll = e.scroll;
                if cx - scroll > inner.w - 2.0 { scroll = cx - inner.w + 2.0; }
                if cx - scroll < 0.0 { scroll = cx; }
                if let Some(e) = self.edit.as_mut() { e.scroll = scroll; }
                let mut start = 0usize;
                for (n, l) in text.split('\n').enumerate() {
                    let len = chars(l);
                    let y = if area { inner.y + 3.0 + n as f32 * line_h } else { inner.y + (inner.h - line_h) / 2.0 };
                    let x0 = inner.x - if area { 0.0 } else { scroll };
                    let (a, b) = (lo.max(start).min(start + len), hi.max(start).min(start + len));
                    if a < b || (lo < start + len + 1 && hi > start + len && lo != hi) {
                        let wa = self.ui.c.measure(&l.chars().take(a - start).collect::<String>(), font, None).0;
                        let wb = self.ui.c.measure(&l.chars().take(b - start).collect::<String>(), font, None).0;
                        self.ui.c.fill(rc(x0 + wa, y, (wb - wa).max(3.0), line_h), 0x2B5763);
                    }
                    self.ui.c.text(rc(x0, y, 4000.0, line_h), l, font, TEXT2, Align::Left, false);
                    if caret >= start && caret <= start + len {
                        let w = self.ui.c.measure(&l.chars().take(caret - start).collect::<String>(), font, None).0;
                        self.ui.c.fill(rc(x0 + w, y + 1.0, 1.0, line_h - 2.0), TEXT2);
                    }
                    start += len + 1;
                    if !area { break; }
                }
            }
        }
        let v = self.ui.view;
        self.ui.set_view(v);
    }

    /// The character nearest to a place in a box.
    fn caret_at(&mut self, r: Rc, p: (f32, f32)) -> usize {
        let Some(e) = &self.edit else { return 0 };
        let (text, area, scroll) = (e.text.clone(), e.area, e.scroll);
        let inner_x = r.x + 6.0 - if area { 0.0 } else { scroll };
        let lines: Vec<&str> = text.split('\n').collect();
        let row = if area { (((p.1 - r.y - 4.0) / 18.0).floor().max(0.0) as usize).min(lines.len() - 1) } else { 0 };
        let base: usize = lines[..row].iter().map(|l| chars(l) + 1).sum();
        let l = lines[row];
        let mut best = (0usize, f32::MAX);
        let mut s = String::new();
        for (i, ch) in std::iter::once('\0').chain(l.chars()).enumerate() {
            if i > 0 { s.push(ch); }
            let w = self.ui.c.measure(&s, Font::Normal, None).0;
            let d = (inner_x + w - p.0).abs();
            if d < best.1 { best = (i, d); }
        }
        base + best.0
    }

    /// A box for a number: typed, and kept when Enter is pressed or it is left.
    pub(super) fn number_box(&mut self, id: u32, r: Rc, v: f64, target: Target) {
        let text = num_text(v);
        self.text_box(id, r, &text, target, 12, false);
    }

    // ---- drop-down lists ----
    /// A button that opens a list, showing the chosen option. `fonts`: each option is shown in its font.
    pub(super) fn drop_list(&mut self, id: u32, r: Rc, opts: Vec<(String, String)>, current: &str, what: ListFor, fonts: bool) {
        let hit = self.ui.press(id, r);
        let open = matches!(&self.popup, Some(Popup::List { anchor, .. }) if *anchor == r);
        if self.ui.draws(r) {
            let lit = self.ui.hover(id, r);
            self.ui.c.round(r, 6.0, if open { ACCENT } else { BORDER }, 1.0);
            self.ui.c.round(r.grow(-1.0), 5.0, mix(RAISED, CHOSEN, lit), 1.0);
            let label = opts.iter().find(|o| o.0 == current).map_or(current.to_string(), |o| o.1.clone());
            let t = rc(r.x + 8.0, r.y, r.w - 30.0, r.h);
            let v = self.ui.view;
            self.ui.c.set_clip(Some(t.and(&v)));
            if fonts { let f = self.face(current, 14); self.ui.c.text_in(t, &label, f, TEXT2, Align::Left); } else { self.ui.c.text(t, &label, Font::Normal, TEXT2, Align::Left, false); }
            self.ui.set_view(v);
            self.ui.c.text(rc(r.right() - 24.0, r.y, 18.0, r.h), "▾", Font::Normal, SOFT2, Align::Center, false);
            self.ui.ring(id, r, 6.0);
        }
        if hit || (self.ui.focus == id && self.ui.key() == Some(VK_DOWN)) {
            if open { self.close_popup(); return; }
            self.open_list(r, opts, current, what, fonts);
        }
    }

    fn open_list(&mut self, anchor: Rc, opts: Vec<(String, String)>, current: &str, what: ListFor, fonts: bool) {
        self.commit_edit();
        let (ww, wh) = self.ui.size();
        let search = opts.len() > 12;
        let width = anchor.w.max(if fonts { 300.0 } else { 0.0 }).max(opts.iter().map(|o| self.ui.c.measure(&o.1, Font::Normal, None).0 * if fonts { 1.25 } else { 1.0 } + 44.0).fold(0.0, f32::max).min(if fonts { 420.0 } else { 320.0 }));
        let full = opts.len() as f32 * ROW + 8.0 + if search { 36.0 } else { 0.0 };
        let below = wh - anchor.bottom() - 8.0;
        let above = anchor.y - 8.0;
        let h = full.min(360.0).min(below.max(above) - 8.0).max(80.0);
        let y = if h <= below || below >= above { anchor.bottom() + 4.0 } else { (anchor.y - 4.0 - h).max(8.0) };
        let x = anchor.x.clamp(8.0, (ww - width - 8.0).max(8.0));
        let hi = opts.iter().position(|o| o.0 == current).unwrap_or(0);
        let scroll = ((hi as f32 * ROW) - (h - 60.0) / 2.0).max(0.0);
        self.popup = Some(Popup::List { anchor, at: rc(x, y, width, h), opts, current: current.to_string(), what, fonts, hi, scroll, search: String::new() });
        if search { self.start_edit(Target::Search, "", 40, false, rc(x + 4.0, y + 4.0, width - 8.0, 28.0)); }
        self.redraw();
    }

    fn list_shown(opts: &[(String, String)], search: &str) -> Vec<usize> {
        let q = search.to_lowercase();
        opts.iter().enumerate().filter(|(_, o)| q.is_empty() || o.1.to_lowercase().contains(&q)).map(|(i, _)| i).collect()
    }

    pub(super) fn popup_key(&mut self, k: u32) {
        match &mut self.popup {
            Some(Popup::List { opts, search, hi, scroll, at, .. }) => {
                let shown = Self::list_shown(opts, search);
                let n = shown.len();
                match k {
                    VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT if n > 0 => {
                        let step: i32 = match k { VK_UP => -1, VK_DOWN => 1, VK_PRIOR => -8, _ => 8 };
                        *hi = (*hi as i32 + step).clamp(0, n as i32 - 1) as usize;
                        let list_h = at.h - 8.0 - if opts.len() > 12 { 36.0 } else { 0.0 };
                        let y = *hi as f32 * ROW;
                        if y < *scroll { *scroll = y; }
                        if y + ROW > *scroll + list_h { *scroll = y + ROW - list_h; }
                    }
                    VK_RETURN => { let pick = shown.get(*hi).map(|i| opts[*i].0.clone()); if let Some(v) = pick { self.choose(v); } else { self.close_popup(); } }
                    VK_ESCAPE => { self.edit = None; self.close_popup(); }
                    _ => {}
                }
            }
            Some(Popup::Color { .. }) => if matches!(k, VK_ESCAPE | VK_RETURN) { self.close_popup(); },
            None => {}
        }
        self.redraw();
    }

    /// An option picked from a list.
    fn choose(&mut self, v: String) {
        let what = match &self.popup { Some(Popup::List { what, .. }) => what.clone(), _ => return };
        self.edit = None;
        self.close_popup();
        match what {
            ListFor::Field(k) => {
                let Some(f) = self.sel.first().and_then(|i| self.l.elements.get(*i)).and_then(|e| e.field(k)) else { return };
                let val = pick_value(f, &v);
                self.set_all(k, val);
            }
            ListFor::Bg(k) => { if let Some(f) = self.l.background.field(k) { let val = pick_value(f, &v); self.set_bg(k, val); } }
            ListFor::Preset => {
                if v == "custom" { self.preset = "custom".into(); self.redraw(); } else { self.use_preset(&v); }
            }
            ListFor::Shape => { self.round = v == "round"; self.preset = "custom".into(); self.stage_dirty = true; self.thumbs.clear(); }
        }
        self.redraw();
    }

    // ---- colours ----
    /// A swatch that opens the colour picker.
    pub(super) fn color_button(&mut self, id: u32, r: Rc, value: &str, what: ColorFor) {
        let hit = self.ui.press(id, r);
        if self.ui.draws(r) {
            let lit = self.ui.hover(id, r);
            self.ui.c.round(r, 6.0, mix(0x4A525D, 0x8A939D, lit), 1.0);
            self.ui.c.round(r.grow(-1.0), 5.0, from_hex(value).unwrap_or(0), 1.0);
            self.ui.ring(id, r, 6.0);
        }
        if hit {
            let open = matches!(&self.popup, Some(Popup::Color { anchor, .. }) if *anchor == r);
            self.close_popup();
            if open { return; }
            self.commit_edit();
            let (ww, wh) = self.ui.size();
            let n = self.palette().len();
            let h = 10.0 + 140.0 + 10.0 + 12.0 + 10.0 + 28.0 + 8.0 + ((n + 7) / 8) as f32 * 25.0 + 6.0;
            let w = 236.0;
            let below = wh - r.bottom() - 8.0;
            let y = if h <= below { r.bottom() + 4.0 } else { (r.y - 4.0 - h).max(8.0) };
            let x = r.x.clamp(8.0, (ww - w - 8.0).max(8.0));
            let c = from_hex(value).unwrap_or(0);
            self.popup = Some(Popup::Color { anchor: r, at: rc(x, y, w, h), what, hsv: rgb_to_hsv(c), value: value.to_string(), grab: 0 });
            self.redraw();
        }
    }

    fn palette(&self) -> Vec<String> {
        let t = model::THEMES[self.theme].2;
        let mut v: Vec<String> = RECENT.lock().unwrap().clone();
        for c in [t[0], t[1], t[2], t[3], t[4], "#ffffff", "#000000", "#ff4d4d", "#f6c892", "#7bd88f", "#3da5ff", "#ff3df2"] { if !v.iter().any(|x| x == c) { v.push(c.to_string()); } }
        v.truncate(16);
        v
    }

    /// A colour picked: the popup shows it and the layout gets it.
    fn set_color(&mut self, v: &str, from_hex_box: bool) {
        let what = match &mut self.popup {
            Some(Popup::Color { value, hsv, what, .. }) => { *value = v.to_string(); if !from_hex_box { } else { *hsv = rgb_to_hsv(from_hex(v).unwrap_or(0)); } what.clone() }
            _ => return,
        };
        match what { ColorFor::Field(k) => self.set_all(k, V::S(v.to_string())), ColorFor::Bg(k) => self.set_bg(k, V::S(v.to_string())) }
    }

    // ---- the pop-up on top of everything ----
    pub(super) fn popup_pass(&mut self) {
        let Some(at) = self.popup.as_ref().map(|p| p.rect()) else { return };
        self.ui.set_view(at.grow(12.0));
        if self.ui.draws(at.grow(12.0)) {
            for g in 1..=6 { self.ui.c.round(at.grow(g as f32 * 1.5).moved(0.0, 4.0), 10.0 + g as f32, 0x000000, 0.07); }
            self.ui.c.round(at, 8.0, POP_EDGE, 1.0);
            self.ui.c.round(at.grow(-1.0), 7.0, POP_BACK, 1.0);
        }
        self.ui.set_view(at);
        // Wheel and clicks outside are handled before; inside, the pop-up owns the mouse.
        if matches!(self.popup, Some(Popup::List { .. })) { self.list_pass(at); } else { self.color_pass(at); }
    }

    fn list_pass(&mut self, at: Rc) {
        let Some(Popup::List { opts, current, fonts, hi, scroll, search, .. }) = &self.popup else { return };
        let (opts, current, fonts, mut hi, mut scroll, search) = (opts.clone(), current.clone(), *fonts, *hi, *scroll, search.clone());
        let has_search = opts.len() > 12;
        let mut top = at.y + 4.0;
        if has_search {
            self.text_box(POP, rc(at.x + 4.0, top, at.w - 8.0, 28.0), &search, Target::Search, 40, false);
            if search.is_empty() && self.ui.draws(at) && self.edit.as_ref().is_none_or(|e| e.text.is_empty()) { self.ui.c.text(rc(at.x + 12.0, top, 120.0, 28.0), "Search", Font::Normal, MUTED2, Align::Left, false); }
            top += 36.0;
        }
        let list = rc(at.x + 4.0, top, at.w - 8.0, at.bottom() - 4.0 - top);
        let shown = Self::list_shown(&opts, &search);
        let most = (shown.len() as f32 * ROW - list.h).max(0.0);
        if let Ev::Wheel(d) = self.ui.ev { if self.ui.over(at) { scroll = (scroll - d * 3.0 * ROW).clamp(0.0, most); } }
        scroll = scroll.clamp(0.0, most);
        self.ui.set_view(list);
        let mut picked = None;
        if shown.is_empty() && self.ui.draws(list) { self.ui.c.text(rc(list.x + 10.0, list.y, list.w, ROW), "Nothing found", Font::Normal, MUTED2, Align::Left, false); }
        let first = (scroll / ROW).floor() as usize;
        for (n, &i) in shown.iter().enumerate().skip(first) {
            let r = rc(list.x, list.y + n as f32 * ROW - scroll, list.w, ROW);
            if r.y > list.bottom() { break; }
            let id = POP + 10 + n as u32;
            if self.ui.grab(id, r, Cursor::Hand) {
                if self.ui.ev == Ev::Move && hi != n { hi = n; self.redraw(); }
                if self.ui.ev == Ev::Up && self.ui.active == id { picked = Some(opts[i].0.clone()); }
            }
            if self.ui.draws(r) {
                if n == hi { self.ui.c.round(r, 5.0, CHOSEN, 1.0); }
                let on = opts[i].0 == current;
                let color = if on { ACCENT } else { TEXT2 };
                let t = rc(r.x + 10.0, r.y, r.w - 16.0, r.h);
                let label = if on { format!("✓ {}", opts[i].1) } else { opts[i].1.clone() };
                if fonts { let f = self.face(&opts[i].0, 15); self.ui.c.text_in(t, &label, f, color, Align::Left); } else { self.ui.c.text(t, &label, Font::Normal, color, Align::Left, false); }
            }
        }
        if most > 0.0 && self.ui.draws(list) {
            let th = (list.h * list.h / (most + list.h)).max(24.0);
            let ty = list.y + (list.h - th) * scroll / most;
            self.ui.c.round(rc(list.right() - 5.0, ty, 4.0, th), 2.0, 0x2A3038, 1.0);
        }
        if let Some(Popup::List { hi: h, scroll: s, .. }) = &mut self.popup { *h = hi; *s = scroll; }
        if let Some(v) = picked { self.choose(v); }
    }

    fn color_pass(&mut self, at: Rc) {
        let Some(Popup::Color { hsv, value, grab, .. }) = &self.popup else { return };
        let (mut hsv, value, mut grab) = (*hsv, value.clone(), *grab);
        let sv = rc(at.x + 10.0, at.y + 10.0, at.w - 20.0, 140.0);
        let hue = rc(sv.x, sv.bottom() + 10.0, sv.w, 12.0);
        let m = self.ui.mouse;
        let mut changed = false;
        let over_sv = self.ui.grab(POP + 1, sv, Cursor::Cross);
        let over_hue = self.ui.grab(POP + 2, hue.grow(3.0), Cursor::Hand);
        if self.ui.ev == Ev::Down { grab = if over_sv { 1 } else if over_hue { 2 } else { 0 }; }
        if matches!(self.ui.ev, Ev::Down | Ev::Move) && self.ui.active != 0 {
            if grab == 1 { hsv[1] = ((m.0 - sv.x) / sv.w).clamp(0.0, 1.0); hsv[2] = 1.0 - ((m.1 - sv.y) / sv.h).clamp(0.0, 1.0); changed = true; }
            if grab == 2 { hsv[0] = ((m.0 - hue.x) / hue.w).clamp(0.0, 1.0) * 359.0; changed = true; }
        }
        if self.ui.ev == Ev::Up { grab = 0; }
        let s = self.ui.c.scale;
        if self.ui.draws(sv) {
            let (w, h) = ((sv.w * s).round() as usize, (sv.h * s).round() as usize);
            let base = hsv_to_rgb([hsv[0], 1.0, 1.0]);
            let px: Vec<u32> = (0..w * h).map(|i| { let (x, y) = ((i % w) as f32 / (w - 1).max(1) as f32, (i / w) as f32 / (h - 1).max(1) as f32); let v = 1.0 - y; mix(mix(0xFFFFFF, base, x), 0, 1.0 - v) }).collect();
            let p = self.ui.c.to_px(sv);
            self.ui.c.put_scaled(p, &px, w, h, 6.0 * s);
            let kx = sv.x + hsv[1] * sv.w;
            let ky = sv.y + (1.0 - hsv[2]) * sv.h;
            self.ui.c.disc(kx, ky, 8.0, 0x000000);
            self.ui.c.disc(kx, ky, 7.0, 0xFFFFFF);
            self.ui.c.disc(kx, ky, 5.0, from_hex(&value).unwrap_or(0));
        }
        if self.ui.draws(hue) {
            let (w, h) = ((hue.w * s).round() as usize, (hue.h * s).round() as usize);
            let px: Vec<u32> = (0..w * h).map(|i| hsv_to_rgb([(i % w) as f32 / (w - 1).max(1) as f32 * 359.0, 1.0, 1.0])).collect();
            let p = self.ui.c.to_px(hue);
            self.ui.c.put_scaled(p, &px, w, h, 6.0 * s);
            let kx = hue.x + hsv[0] / 359.0 * hue.w;
            self.ui.c.disc(kx, hue.y + 6.0, 8.0, 0x333333);
            self.ui.c.disc(kx, hue.y + 6.0, 6.0, 0xFFFFFF);
        }
        let row = rc(sv.x, hue.bottom() + 10.0, sv.w, 28.0);
        let typing = self.edit.as_ref().is_some_and(|e| e.target == Target::Hex);
        self.text_box(POP + 3, row, &value, Target::Hex, 7, false);
        let _ = typing;
        let pal = self.palette();
        let cw = (sv.w - 7.0 * 5.0) / 8.0;
        for (n, c) in pal.iter().enumerate() {
            let r = rc(sv.x + (n % 8) as f32 * (cw + 5.0), row.bottom() + 8.0 + (n / 8) as f32 * 25.0, cw, 20.0);
            if self.ui.press(POP + 20 + n as u32, r) { hsv = rgb_to_hsv(from_hex(c).unwrap_or(0)); if let Some(Popup::Color { hsv: h, .. }) = &mut self.popup { *h = hsv; } self.set_color(c, false); return; }
            if self.ui.draws(r) { self.ui.c.round(r, 4.0, 0x4A525D, 1.0); self.ui.c.round(r.grow(-1.0), 3.0, from_hex(c).unwrap_or(0), 1.0); }
        }
        if let Some(Popup::Color { hsv: h, grab: g, .. }) = &mut self.popup { *h = hsv; *g = grab; }
        if changed {
            let v = hex(hsv_to_rgb(hsv));
            if self.edit.as_ref().is_some_and(|e| e.target == Target::Hex) { self.edit = None; }
            self.set_color(&v, false);
        }
    }

    /// Notes over everything: the note at the bottom, the size or angle by the mouse, an element being dragged in.
    pub(super) fn overlays(&mut self) {
        if self.ui.ev != Ev::Draw { return; }
        let (w, h) = self.ui.size();
        self.ui.set_view(rc(0.0, 0.0, w, h));
        if let Some(t) = self.tip.clone() {
            let m = self.ui.mouse;
            let tw = self.ui.c.measure(&t, Font::Fine, None).0 + 16.0;
            let r = rc(m.0 + 14.0, m.1 + 18.0, tw, 22.0);
            self.ui.c.round(r, 6.0, POP_EDGE, 1.0);
            self.ui.c.round(r.grow(-1.0), 5.0, POP_BACK, 1.0);
            self.ui.c.text(r, &t, Font::Fine, TEXT2, Align::Center, false);
        }
        if let Some(t) = self.toast.clone() {
            let tw = self.ui.c.measure(&t, Font::Normal, None).0 + 32.0;
            let r = rc(((w - tw) / 2.0).round(), h - 80.0 - 36.0, tw, 36.0);
            self.ui.c.round(r, 8.0, BORDER, 1.0);
            self.ui.c.round(r.grow(-1.0), 7.0, RAISED, 1.0);
            self.ui.c.text(r, &t, Font::Normal, TEXT2, Align::Center, false);
        }
        if let Some((kind, _, true)) = self.add_drag {
            let m = self.ui.mouse;
            let r = rc(m.0 - 52.0, m.1 - 39.0, 104.0, 78.0);
            self.ui.c.round(r, 10.0, PICKED_EDGE, 0.9);
            self.ui.c.round(r.grow(-1.0), 9.0, PICKED, 0.9);
            self.tile_art(kind, rc(r.x + 22.0, r.y + 22.0, 60.0, 34.0), ON_SOFT);
        }
    }

    // ---- line icons, drawn from the same SVG as the old page's ----
    /// A line drawing on a 24 x 24 grid, in a colour, filling a square.
    pub(super) fn icon(&mut self, markup: &'static str, r: Rc, color: u32, stroke: f32) {
        if !self.ui.draws(r) { return; }
        let s = self.ui.c.scale;
        let n = (r.w.min(r.h) * s).round().max(4.0) as u32;
        let key = (markup.as_ptr() as usize, n, (stroke * 10.0) as u32);
        if !self.icons.contains_key(&key) {
            let cov = raster(markup, n, stroke, 24.0);
            self.icons.insert(key, (cov, n as i32));
        }
        let (cov, n) = &self.icons[&key];
        let x = ((r.x + (r.w - *n as f32 / s) / 2.0) * s).round() as i32;
        let y = ((r.y + (r.h - *n as f32 / s) / 2.0) * s).round() as i32;
        let (cov, n) = (cov.clone(), *n);
        self.ui.c.mask(x, y, n, n, &cov, color, 1.0);
    }

    /// The same for a drawing on a grid of another size, stretched to a rectangle.
    pub(super) fn art(&mut self, markup: &'static str, r: Rc, grid: (f32, f32), color: u32, stroke: f32, fill: bool) {
        if !self.ui.draws(r) { return; }
        let s = self.ui.c.scale;
        let (w, h) = ((r.w * s).round().max(2.0) as u32, (r.h * s).round().max(2.0) as u32);
        let key = (markup.as_ptr() as usize ^ (fill as usize) << 60, w << 16 | h, (stroke * 10.0) as u32);
        if !self.icons.contains_key(&key) {
            let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
            if let Some(p) = kraken_lcd::svg::icon_path(markup) {
                let t = Transform::from_scale(w as f32 / grid.0, h as f32 / grid.1);
                let mut paint = Paint::default();
                paint.set_color_rgba8(255, 255, 255, 255);
                paint.anti_alias = true;
                if fill { pm.fill_path(&p, &paint, tiny_skia::FillRule::Winding, t, None); }
                else { pm.stroke_path(&p, &paint, &Stroke { width: stroke, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }, t, None); }
            }
            let cov = pm.data().chunks_exact(4).map(|p| p[3]).collect();
            self.icons.insert(key, (cov, w as i32));
        }
        let (cov, _) = self.icons[&key].clone();
        let (x, y) = ((r.x * s).round() as i32, (r.y * s).round() as i32);
        self.ui.c.mask(x, y, w as i32, h as i32, &cov, color, 1.0);
    }

    /// A Windows font by its name, for showing fonts in their own letters.
    pub(super) fn face(&mut self, name: &str, size: i32) -> H {
        let key = format!("{name}\u{1}{size}");
        if let Some(f) = self.faces.get(&key) { return *f; }
        if self.faces.len() > 400 { for f in self.faces.values() { unsafe { DeleteObject(*f); } } self.faces.clear(); }
        let px = -(size as f32 * self.ui.c.scale).round() as i32;
        let f = unsafe { CreateFontW(px, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(name).as_ptr()) };
        self.faces.insert(key, f);
        f
    }

    /// A group of settings with a heading that folds it away. Gives whether it is open, and moves `y` past the heading.
    pub(super) fn section(&mut self, id: u32, x: f32, y: &mut f32, w: f32, name: &str) -> bool {
        let open = !shut().as_ref().is_some_and(|s| s.contains(name));
        let r = rc(x, *y + 10.0, w, 30.0);
        if self.ui.draws(rc(x, *y, w, 40.0)) { self.ui.c.fill(rc(x, *y + 10.0, w, 1.0), BORDER); }
        if self.ui.press(id, r) {
            let mut g = shut();
            let s = g.as_mut().unwrap();
            if open { s.insert(name.to_string()); } else { s.remove(name); }
            self.redraw();
        }
        if self.ui.draws(r) {
            let lit = self.ui.hover(id, r);
            self.ui.c.text(rc(x, r.y + 2.0, w - 20.0, 28.0), name, Font::Bold, mix(SOFT2, TEXT2, lit), Align::Left, false);
            self.ui.c.text(rc(x + w - 18.0, r.y + 2.0, 18.0, 28.0), if open { "▾" } else { "▸" }, Font::Small, MUTED2, Align::Center, false);
        }
        *y += 40.0;
        open
    }
}

/// The value of an option picked from a list, as the field keeps it.
fn pick_value(f: &model::Field, v: &str) -> V {
    match f.t {
        model::T::Pick { opts, .. } => match opts.iter().find(|o| match o.0 { model::PV::S(s) => s == v, model::PV::N(n) => num_text(n) == v }) {
            Some((model::PV::N(n), _)) => V::N(*n),
            _ => V::S(v.to_string()),
        },
        _ => V::S(v.to_string()),
    }
}

/// A number as typed: no more decimals than it has, at most three.
pub fn num_text(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

/// The start and end of the line the caret is on, in characters.
fn line_bounds(text: &str, caret: usize) -> (usize, usize) {
    let cs: Vec<char> = text.chars().collect();
    let mut s = caret.min(cs.len());
    while s > 0 && cs[s - 1] != '\n' { s -= 1; }
    let mut e = caret.min(cs.len());
    while e < cs.len() && cs[e] != '\n' { e += 1; }
    (s, e)
}

/// A line drawing as coverage, n pixels square.
fn raster(markup: &str, n: u32, stroke: f32, grid: f32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(n, n).unwrap();
    if let Some(p) = kraken_lcd::svg::icon_path(markup) {
        let k = n as f32 / grid;
        let mut paint = Paint::default();
        paint.set_color_rgba8(255, 255, 255, 255);
        paint.anti_alias = true;
        pm.stroke_path(&p, &paint, &Stroke { width: stroke, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }, Transform::from_scale(k, k), None);
    }
    let _ = PathBuilder::new();
    pm.data().chunks_exact(4).map(|p| p[3]).collect()
}

fn clipboard_text() -> Option<String> {
    const UNICODE_TEXT: u32 = 13;
    unsafe {
        if OpenClipboard(0) == 0 { return None; }
        let h = GetClipboardData(UNICODE_TEXT);
        let mut out = None;
        if h != 0 {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let n = (0..1 << 20).take_while(|&i| *p.add(i) != 0).count();
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out
    }
}

pub fn rgb_to_hsv(c: u32) -> [f32; 3] {
    let (r, g, b) = ((c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let d = mx - mn;
    let mut h = 0.0;
    if d > 0.0 { h = if mx == r { ((g - b) / d) % 6.0 } else if mx == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 }; }
    [(h * 60.0 + 360.0) % 360.0, if mx > 0.0 { d / mx } else { 0.0 }, mx]
}

pub fn hsv_to_rgb([h, s, v]: [f32; 3]) -> u32 {
    let f = |n: f32| { let k = (n + h / 60.0) % 6.0; v - v * s * k.min(4.0 - k).clamp(0.0, 1.0) };
    let c = |x: f32| (x * 255.0).round().clamp(0.0, 255.0) as u32;
    c(f(5.0)) << 16 | c(f(3.0)) << 8 | c(f(1.0))
}

trait Moved { fn moved(&self, dx: f32, dy: f32) -> Rc; }
impl Moved for Rc { fn moved(&self, dx: f32, dy: f32) -> Rc { rc(self.x + dx, self.y + dy, self.w, self.h) } }
