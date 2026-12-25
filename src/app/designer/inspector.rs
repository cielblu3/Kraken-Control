//! The settings on the right: of what is selected, by tab, or of the background; lining up and exact numbers below.

use super::*;
use halcyon_lcd::model::{Field, PV, T};

const HEAD: u32 = 5000;
const TABS_ID: u32 = 5010;
const FOOT: u32 = 5020;
const FIELD: u32 = 6000;
const EXTRA: u32 = 8000;

const TABS: [(&str, &str); 4] = [("data", "Data"), ("look", "Look"), ("motion", "Motion"), ("when", "When")];
const READING_STYLES: [(&str, &str); 5] = [("number", "Number"), ("arc", "Arc"), ("ring", "Ring"), ("semi", "Half"), ("bar", "Bar")];
const COMMON: [&str; 11] = ["x", "y", "size", "rot", "opacity", "hidden", "locked", "sx", "sy", "name", "group"];

const TIPS: [(&str, &str); 5] = [
    ("Keys", "Ctrl+Z undo, Ctrl+Y redo, Ctrl+C copy, Ctrl+V paste, Ctrl+D duplicate, Ctrl+G group, Ctrl+A all, Delete removes, arrows nudge (Shift for more), [ and ] move back and forward. Ctrl+wheel zooms, Space and drag moves the view."),
    ("Sizes", "Size is how tall the digits are for every reading, whichever its style, and how tall the letters are in Text and Clock. Corners of the frame keep the proportions, the sides stretch one way; Shift keeps the proportions there too."),
    ("Clock Formats", "HH:mm is 14:05, h:mm a is 2:05 PM, ss adds seconds. dddd d MMMM is Monday 16 December, ddd and MMM are short names, yyyy the year. Text in single quotes stays as it is."),
    ("Readings in Text", "A Text element can show readings: {cpu.temp}, {gpu.temp}, {cpu.load}, {liquid}, {pump}, {fan} and any other reading by its name, with :1 or :2 for decimals, like \"CPU {cpu.temp:1}\"."),
    ("Your Own Pages", "Pages shown with Web Integration get the same readings offline: window.halcyonControl.data, and a \"halcyoncontrol-data\" event on window about once a second."),
];

const ALIGNS: [(&str, &str, &str); 8] = [
    ("left", "Left", r#"<path d="M4 3v18M8 7h10M8 12h6M8 17h12"/>"#), ("center", "Center", r#"<path d="M12 3v18M6 7h12M8 12h8M5 17h14"/>"#),
    ("right", "Right", r#"<path d="M20 3v18M6 7h10M10 12h6M4 17h12"/>"#), ("top", "Top", r#"<path d="M3 4h18M7 8v10M12 8v6M17 8v12"/>"#),
    ("middle", "Middle", r#"<path d="M3 12h18M7 6v12M12 8v8M17 5v14"/>"#), ("bottom", "Bottom", r#"<path d="M3 20h18M7 6v10M12 10v6M17 4v12"/>"#),
    ("across", "Space Evenly Across", r#"<path d="M4 4v16M20 4v16M9 8h2v8H9zM13 8h2v8h-2z"/>"#), ("down", "Space Evenly Down", r#"<path d="M4 4h16M4 20h16M8 9v2h8V9zM8 13v2h8v-2z"/>"#),
];

/// The tab a setting is on; empty for those set on the screen itself.
fn tab_of(kind: &str, f: &Field) -> &'static str {
    let g = f.group;
    if g == "none" || f.k == "x" || f.k == "y" { return ""; }
    if matches!(f.k, "anim" | "animTime" | "flow") { return "motion"; }
    if g == "Warning" || g == "Visibility" { return "when"; }
    if !g.is_empty() && g != "Label" { return "look"; }
    if COMMON.contains(&f.k) || matches!(f.k, "unitOwn" | "unitColor" | "unitSize" | "align") { return "look"; }
    if matches!(kind, "shape" | "icon" | "image") { return if matches!(f.k, "shape" | "icon" | "src") { "data" } else { "look" }; }
    "data"
}

/// Two fields are the same setting, for elements of different kinds.
fn same(a: &Field, b: &Field) -> bool {
    a.k == b.k && a.group == b.group && std::mem::discriminant(&a.t) == std::mem::discriminant(&b.t) && match (a.t, b.t) { (T::Pick { opts: x, .. }, T::Pick { opts: y, .. }) => x == y, _ => true }
}

impl Ed {
    pub(super) fn right_side(&mut self) {
        let (w, h) = self.ui.size();
        let x0 = w - RIGHT;
        let all = rc(x0, BAR, RIGHT, h - BAR);
        self.ui.set_view(all);
        if self.ui.draws(all) { self.ui.c.fill(all, PANEL_BACK); self.ui.c.fill(rc(x0, BAR, 1.0, h - BAR), BORDER); }
        let n = self.sel.len();
        let x = x0 + 14.0;
        let iw = RIGHT - 28.0;
        // The head: what is selected, its name and two tools.
        let mut y = BAR + 14.0;
        let who = rc(x, y, iw, 40.0);
        if n == 0 {
            self.icon(side::BACKGROUND, rc(x, y + 10.0, 20.0, 20.0), ACCENT, 1.8);
            self.ui.label(rc(x + 30.0, y + 2.0, iw - 30.0, 20.0), "Background", Font::Bold, TEXT2, Align::Left);
            self.ui.label(rc(x + 30.0, y + 21.0, iw - 30.0, 15.0), "Click an element to change it", Font::Small, MUTED2, Align::Left);
        } else {
            let e = self.l.elements[self.sel[0]].clone();
            let tx = x + 30.0;
            let tw = iw - 30.0 - 68.0;
            if n > 1 {
                self.icon(side::TWO, rc(x, y + 10.0, 20.0, 20.0), ACCENT, 1.8);
                self.ui.label(rc(tx, y + 2.0, tw, 20.0), &format!("{n} Elements"), Font::Bold, TEXT2, Align::Left);
                self.ui.label(rc(tx, y + 21.0, tw, 15.0), "Settings they share change together", Font::Small, MUTED2, Align::Left);
            } else {
                self.icon(side::type_icon(&e), rc(x, y + 10.0, 20.0, 20.0), ACCENT, 1.8);
                let label = Ed::label(&e);
                let i = self.sel[0];
                self.text_box(HEAD, rc(tx - 6.0, y, tw, 24.0), &label, kit::Target::ElementName(i), 40, false);
                self.ui.label(rc(tx, y + 24.0, tw, 15.0), Ed::type_name(&e), Font::Small, MUTED2, Align::Left);
            }
            if self.icon_button(HEAD + 1, rc(who.right() - 66.0, y + 4.0, 32.0, 32.0), side::TWO, SOFT2) { self.duplicate(); }
            if self.icon_button(HEAD + 2, rc(who.right() - 32.0, y + 4.0, 32.0, 32.0), side::BIN, SOFT2) { self.remove(); return; }
        }
        y += 40.0;
        // The settings every selected element has.
        let fields: Vec<&'static Field> = if n == 0 { vec![] } else {
            let first = self.l.elements[self.sel[0]].kind.clone();
            let chosen: Vec<Element> = self.chosen().into_iter().cloned().collect();
            model::fields(&first).iter().filter(|f| chosen.iter().all(|o| model::fields(&o.kind).iter().any(|g| same(f, g)) && f.show.is_none_or(|s| s(o)))).collect()
        };
        let kind = if n == 0 { String::new() } else { self.l.elements[self.sel[0]].kind.clone() };
        let readings = n > 0 && self.chosen().iter().all(|o| o.kind == "sensor" || o.kind == "gauge");
        if n > 0 {
            let has = |t: &str| fields.iter().any(|f| tab_of(&kind, f) == t) || (t == "data" && readings);
            if !has(self.tab) { if let Some(t) = TABS.iter().find(|t| has(t.0)) { self.tab = t.0; } }
            y += 10.0;
            let shown: Vec<(&str, &str)> = TABS.iter().copied().filter(|t| has(t.0)).collect();
            let tw = (RIGHT - 16.0) / shown.len().max(1) as f32;
            if self.ui.draws(rc(x0, y, RIGHT, 40.0)) { self.ui.c.fill(rc(x0, y + 37.0, RIGHT, 1.0), BORDER); }
            for (k, (id, name)) in shown.iter().enumerate() {
                let r = rc(x0 + 8.0 + k as f32 * tw, y, tw, 38.0);
                let cid = TABS_ID + k as u32;
                if self.ui.press(cid, r) { self.tab = TABS.iter().find(|t| t.0 == *id).unwrap().0; self.right_scroll = 0.0; self.close_popup(); self.redraw(); }
                if self.ui.draws(r) {
                    let on = self.tab == *id;
                    let lit = self.ui.hover(cid, r);
                    self.ui.c.text(r, name, Font::Normal, if on { ON_SOFT } else { mix(MUTED2, TEXT2, lit) }, Align::Center, false);
                    if on { self.ui.c.fill(rc(r.x, r.y + 35.0, r.w, 2.0), ACCENT); }
                    self.ui.ring(cid, r, 4.0);
                }
            }
            y += 38.0;
        }
        // The foot: lining up and exact numbers.
        let foot_h = if n > 0 { 92.0 } else { 0.0 };
        let props = rc(x0 + 1.0, y, RIGHT - 1.0, h - y - foot_h);
        self.ui.set_view(props);
        let most = (self.right_height - props.h).max(0.0);
        if let Ev::Wheel(d) = self.ui.ev { if self.ui.over(props) && self.popup.is_none() { self.right_scroll = (self.right_scroll - d * 60.0).clamp(0.0, most); self.redraw(); } }
        self.right_scroll = self.right_scroll.clamp(0.0, most);
        let mut py = y + 8.0 - self.right_scroll;
        if n == 0 { self.background_props(x, &mut py, iw); } else { self.element_props(x, &mut py, iw, &fields, &kind, readings); }
        self.right_height = py + self.right_scroll + 20.0 - y;
        if most > 0.0 && self.ui.draws(props) {
            let th = (props.h * props.h / self.right_height).max(30.0);
            let ty = props.y + (props.h - th) * self.right_scroll / most;
            self.ui.c.round(rc(props.right() - 8.0, ty, 5.0, th), 2.5, 0x2A3038, 1.0);
        }
        if n > 0 { self.foot(rc(x0 + 1.0, h - foot_h, RIGHT - 1.0, foot_h)); }
    }

    fn background_props(&mut self, x: f32, y: &mut f32, w: f32) {
        let b = self.l.background.clone();
        for (k, f) in model::background_fields().iter().enumerate() {
            if f.show.is_some_and(|s| !s(&b)) { continue; }
            self.field_row(FIELD + k as u32 * 8, f, &b, x, y, w, false, true);
        }
        *y += 6.0;
        for (k, (name, text)) in TIPS.iter().enumerate() {
            if self.section(EXTRA + 100 + k as u32, x, y, w, name) { self.note_at(x, y, w, text); }
        }
    }

    fn element_props(&mut self, x: f32, y: &mut f32, w: f32, fields: &[&'static Field], kind: &str, readings: bool) {
        let e = self.l.elements[self.sel[0]].clone();
        let chosen: Vec<Element> = self.chosen().into_iter().cloned().collect();
        if self.tab == "data" && readings {
            let bw = (w - 4.0 * 6.0) / 5.0;
            for (k, (id, name)) in READING_STYLES.iter().enumerate() {
                let r = rc(x + k as f32 * (bw + 6.0), *y + 4.0, bw, 50.0);
                let on = chosen.iter().all(|o| (if o.kind == "sensor" { "number" } else { o.s("style") }) == *id);
                let cid = EXTRA + k as u32;
                if self.ui.press(cid, r) { for i in self.sel.clone() { self.set_reading_style(i, id); } self.changed(); }
                if self.ui.draws(r) {
                    let lit = self.ui.hover(cid, r);
                    self.ui.c.round(r, 8.0, if on { PICKED_EDGE } else { BORDER }, 1.0);
                    self.ui.c.round(r.grow(-1.0), 7.0, if on { PICKED } else { mix(CARD, RAISED, lit) }, 1.0);
                    let c = if on { ON_SOFT } else { mix(SOFT2, TEXT2, lit) };
                    let art = side::type_icon(&{ let mut t = Element { kind: if *id == "number" { "sensor".into() } else { "gauge".into() }, vals: vec![] }; t.vals.push(("style", V::S(id.to_string()))); t });
                    self.icon(art, rc(r.x + (r.w - 22.0) / 2.0, r.y + 7.0, 22.0, 22.0), c, 1.8);
                    self.ui.c.text(rc(r.x, r.y + 31.0, r.w, 14.0), name, Font::Small, c, Align::Center, false);
                    self.ui.ring(cid, r, 8.0);
                }
            }
            *y += 64.0;
        }
        if self.tab == "motion" {
            if let Some(f) = fields.iter().find(|f| f.k == "anim") {
                if let T::Pick { opts, .. } = f.t {
                    let bw = (w - 12.0) / 3.0;
                    let mut pointed = None;
                    for (k, (v, name)) in opts.iter().enumerate() {
                        let PV::S(v) = v else { continue };
                        let r = rc(x + (k % 3) as f32 * (bw + 6.0), *y + (k / 3) as f32 * 40.0, bw, 34.0);
                        let cid = EXTRA + 10 + k as u32;
                        let on = chosen.iter().all(|o| o.s("anim") == *v);
                        if self.ui.press(cid, r) { self.set_all("anim", V::S(v.to_string())); }
                        if self.ui.over(r) { pointed = Some(v.to_string()); }
                        if self.ui.draws(r) {
                            let lit = self.ui.hover(cid, r);
                            self.ui.c.round(r, 8.0, if on { PICKED_EDGE } else { BORDER }, 1.0);
                            self.ui.c.round(r.grow(-1.0), 7.0, if on { PICKED } else { mix(CARD, RAISED, lit) }, 1.0);
                            self.ui.c.text(r, name, Font::Fine, if on { ON_SOFT } else { mix(SOFT2, TEXT2, lit) }, Align::Center, false);
                            self.ui.ring(cid, r, 8.0);
                        }
                    }
                    // The element itself shows what it would do while one is pointed at.
                    if self.ui.ev == Ev::Move {
                        let now = self.r.try_anim.as_ref().map(|t| t.1.clone());
                        if now != pointed { self.r.try_anim = pointed.map(|p| (self.sel.clone(), p)); self.stage_dirty = true; self.redraw(); }
                    }
                    *y += ((opts.len() + 2) / 3) as f32 * 40.0 + 4.0;
                    self.note_at(x, y, w, "Point at one to see it on the screen.");
                }
            }
        } else if self.r.try_anim.is_some() { self.r.try_anim = None; self.stage_dirty = true; }
        let mut group = "";
        let mut open = true;
        let titles = |g: &str| match g { "Visibility" => "Show Only When", "Warning" => "Warning Color", g => g }.to_string();
        let all = model::fields(kind);
        for f in fields {
            if tab_of(kind, f) != self.tab || f.k == "anim" { continue; }
            let g = f.group;
            if g != group {
                group = g;
                let sect = (!g.is_empty() && g != "Effects") || (self.tab == "look" && !g.is_empty());
                let idx = all.iter().position(|x| x.k == f.k).unwrap_or(0) as u32;
                open = if sect { self.section(EXTRA + 200 + idx, x, y, w, &titles(g)) } else { true };
            }
            if !open { continue; }
            let k = all.iter().position(|x| x.k == f.k).unwrap_or(0) as u32;
            let mixed = chosen.iter().any(|o| o.get(f.k) != e.get(f.k));
            self.field_row(FIELD + k * 8, f, &e, x, y, w, mixed, false);
            if f.k == "max" && chosen.iter().all(|o| o.kind == "gauge") {
                if self.ui.button(EXTRA + 40, rc(x, *y, w, 30.0), "Use the Reading’s Usual Range", Some(RAISED)) {
                    for &i in &self.sel.clone() {
                        let o = &mut self.l.elements[i];
                        if let Some(s) = model::sensor(o.s("sensor")) { o.set_json("min", &Json::Num(s.min)); o.set_json("max", &Json::Num(s.max)); }
                    }
                    self.changed();
                }
                *y += 38.0;
            }
            if f.k == "opacity" && chosen.iter().any(|o| o.n("sx") != 1.0 || o.n("sy") != 1.0) {
                if self.ui.button(EXTRA + 41, rc(x, *y, w, 30.0), "Undo Stretching", Some(RAISED)) {
                    for &i in &self.sel.clone() { let o = &mut self.l.elements[i]; o.set("sx", V::N(1.0)); o.set("sy", V::N(1.0)); }
                    self.changed();
                }
                *y += 38.0;
            }
        }
        if self.tab == "when" { *y += 4.0; self.note_at(x, y, w, "Values are in °C for temperatures. While an element would be hidden, the designer only fades it."); }
    }

    /// The range a value is likely in: that of the reading it belongs to.
    fn usual(f: &Field, e: &Element) -> Option<(f64, f64)> {
        let key = if f.k == "whenAt" { e.s("whenSensor") } else { e.s("sensor") };
        if matches!(f.k, "min" | "max" | "warnAt" | "whenAt") { model::sensor(key).map(|s| (s.min, s.max)) } else { None }
    }

    /// One setting: its name on the left and its control on the right.
    #[allow(clippy::too_many_arguments)]
    fn field_row(&mut self, id: u32, f: &'static Field, e: &Element, x: f32, y: &mut f32, w: f32, mixed: bool, bg: bool) {
        let cx = x + 100.0;
        let cw = w - 100.0;
        let row_h: f32 = 28.0;
        let top = *y + 3.0;
        let lines = self.ui.c.measure(f.name, Font::Normal, Some(92.0)).1;
        let label_r = rc(x, top, 92.0, row_h.max(lines + 4.0));
        if self.ui.draws(label_r) {
            self.ui.c.text(rc(x, top + ((row_h - lines) / 2.0).max(0.0), 92.0, lines + 2.0), f.name, Font::Normal, MUTED2, Align::Left, true);
            if mixed { self.ui.c.text(rc(x, top + row_h - 6.0, 92.0, 12.0), "(mixed)", Font::Small, WARN, Align::Left, false); }
        }
        let k = f.k;
        let tgt = if bg { kit::Target::Bg(k) } else { kit::Target::Field(k) };
        let mut h = row_h;
        match f.t {
            T::Num { min, max, .. } | T::Int { min, max, .. } => {
                let step = if let T::Num { step, .. } = f.t { step } else { 1.0 };
                let (lo, hi) = Self::usual(f, e).unwrap_or((min, max));
                let v = e.n(k);
                let steps = ((hi - lo) / step).round().max(1.0) as i32;
                let mut iv = (((v - lo) / step).round() as i32).clamp(0, steps);
                if self.ui.slider(id, rc(cx, top, cw - 64.0, row_h), 0, steps, (steps / 10).max(1), &mut iv) {
                    let nv = lo + iv as f64 * step;
                    if self.edit.as_ref().is_some_and(|ed| ed.target == tgt) { self.edit = None; }
                    if bg { self.set_bg(k, V::N(nv)); } else { self.set_all(k, V::N(nv)); }
                }
                self.number_box(id + 1, rc(cx + cw - 58.0, top, 58.0, row_h), v, tgt);
            }
            T::Bool(_) => {
                let mut on = e.b(k);
                if self.ui.checkbox(id, cx, top + 3.0, "", &mut on).0 { if bg { self.set_bg(k, V::B(on)); } else { self.set_all(k, V::B(on)); } }
            }
            T::Color(_) => {
                let v = e.s(k).to_string();
                self.color_button(id, rc(cx, top + 1.0, 44.0, 26.0), &v, if bg { kit::ColorFor::Bg(k) } else { kit::ColorFor::Field(k) });
            }
            T::Text { max, area, .. } => {
                let v = e.s(k).to_string();
                if area { h = 50.0; }
                self.text_box(id, rc(cx, top, cw, h), &v, tgt, max, area);
            }
            T::Font(_) => {
                let v = e.s(k).to_string();
                let mut opts: Vec<(String, String)> = self.fonts.iter().map(|f| (f.clone(), f.clone())).collect();
                if !opts.iter().any(|o| o.0 == v) { opts.insert(0, (v.clone(), v.clone())); }
                self.drop_list(id, rc(cx, top, cw, row_h), opts, &v, if bg { kit::ListFor::Bg(k) } else { kit::ListFor::Field(k) }, true);
            }
            T::Sensor(_) => {
                let v = e.s(k).to_string();
                let opts = model::SENSORS.iter().map(|s| (s.key.to_string(), s.name.to_string())).collect();
                self.drop_list(id, rc(cx, top, cw, row_h), opts, &v, if bg { kit::ListFor::Bg(k) } else { kit::ListFor::Field(k) }, false);
            }
            T::Icon(_) => {
                let v = e.s(k).to_string();
                let opts = model::ICONS.iter().map(|i| (i.0.to_string(), i.1.to_string())).collect();
                self.drop_list(id, rc(cx, top, cw, row_h), opts, &v, if bg { kit::ListFor::Bg(k) } else { kit::ListFor::Field(k) }, false);
            }
            T::Pick { opts, .. } => {
                let cur = match e.get(k) { Some(V::N(n)) => kit::num_text(*n), _ => e.s(k).to_string() };
                let list: Vec<(String, String)> = opts.iter().map(|(v, name)| (match v { PV::S(s) => s.to_string(), PV::N(n) => kit::num_text(*n) }, name.to_string())).collect();
                if k == "align" || k == "tempUnit" {
                    let names: Vec<&str> = list.iter().map(|o| o.1.as_str()).collect();
                    let at = list.iter().position(|o| o.0 == cur);
                    if let Some(p) = self.ui.segments_in(id, rc(cx, top - 2.0, cw, 32.0), &names, at) {
                        let v = list[p].0.clone();
                        if bg { self.set_bg(k, V::S(v)); } else { self.set_all(k, V::S(v)); }
                    }
                } else {
                    self.drop_list(id, rc(cx, top, cw, row_h), list, &cur, if bg { kit::ListFor::Bg(k) } else { kit::ListFor::Field(k) }, false);
                }
            }
            T::Media => {
                let v = e.s(k).to_string();
                let bw = if v.is_empty() { cw } else { (cw - 6.0) / 2.0 };
                if self.ui.button(id, rc(cx, top, bw, row_h), if v.is_empty() { "Choose" } else { "Change" }, Some(RAISED)) {
                    self.pick_media(if bg { kit::PickFor::Background } else { kit::PickFor::Field(k) });
                }
                if !v.is_empty() {
                    if self.ui.button(id + 1, rc(cx + bw + 6.0, top, bw, row_h), "Clear", Some(RAISED)) { if bg { self.set_bg(k, V::S(String::new())); } else { self.set_all(k, V::S(String::new())); } }
                    let name = v.trim_start_matches("media/").to_string();
                    self.ui.label(rc(x, top + row_h + 4.0, w, 16.0), &name, Font::Fine, MUTED2, Align::Left);
                    h += 22.0;
                }
            }
            T::Slides => {
                let list = e.list(k).to_vec();
                let mut yy = top;
                for (n, s) in list.iter().enumerate() {
                    self.ui.label(rc(cx, yy, cw - 34.0, row_h), s.trim_start_matches("media/"), Font::Fine, MUTED2, Align::Left);
                    if self.ui.button(0x7100_0000 + n as u32, rc(cx + cw - 30.0, yy, 30.0, row_h), "✕", Some(RAISED)) {
                        let mut l = list.clone();
                        l.remove(n);
                        self.set_bg(k, V::L(l));
                        return;
                    }
                    yy += row_h + 4.0;
                }
                if self.ui.button(id + 1, rc(cx, yy, cw, row_h), if list.is_empty() { "Add Pictures…" } else { "Add Another Picture…" }, Some(RAISED)) { self.pick_media(kit::PickFor::Slide); }
                h = yy + row_h - top;
            }
        }
        *y += h.max(row_h).max(lines + 6.0) + 6.0 + if mixed { 4.0 } else { 0.0 };
    }

    fn foot(&mut self, r: Rc) {
        self.ui.set_view(r);
        if self.ui.draws(r) { self.ui.c.fill(r, BAR_BACK); self.ui.c.fill(rc(r.x, r.y, r.w, 1.0), BORDER); }
        let n = self.sel.len();
        let x = r.x + 13.0;
        let w = r.w - 26.0;
        let list: Vec<&(&str, &str, &str)> = ALIGNS.iter().filter(|a| n > 2 || !matches!(a.0, "across" | "down")).collect();
        let bw = (w - (list.len() - 1) as f32 * 2.0) / list.len() as f32;
        for (k, (how, _, art)) in list.iter().enumerate() {
            let b = rc(x + k as f32 * (bw + 2.0), r.y + 10.0, bw, 28.0);
            if self.icon_button(FOOT + k as u32, b, art, SOFT2) { self.align(how); }
        }
        let frame = self.frame();
        let locked = self.chosen().iter().any(|e| e.b("locked"));
        let cw = (w - 18.0) / 4.0;
        for (k, c) in ['X', 'Y', 'W', 'H'].iter().enumerate() {
            let b = rc(x + k as f32 * (cw + 6.0), r.y + 48.0, cw, 30.0);
            let v = frame.map(|f| match c { 'X' => f.0, 'Y' => f.1, 'W' => f.2, _ => f.3 }.round() as f64);
            if self.ui.draws(b) { self.ui.c.text(rc(b.x + 6.0, b.y, 14.0, b.h), &c.to_string(), Font::Small, MUTED2, Align::Left, false); }
            self.ui.disabled = frame.is_none() || locked || (n > 1 && (*c == 'W' || *c == 'H'));
            let tb = rc(b.x + 18.0, b.y, b.w - 18.0, b.h);
            if self.ui.disabled { if self.ui.draws(b) { self.ui.c.round(tb, 6.0, CARD, 1.0); if let Some(v) = v { self.ui.c.text(rc(tb.x + 6.0, tb.y, tb.w, tb.h), &kit::num_text(v), Font::Fine, MUTED2, Align::Left, false); } } }
            else { self.number_box(FOOT + 20 + k as u32, tb, v.unwrap_or(0.0), kit::Target::Place(*c)); }
            self.ui.disabled = false;
        }
    }
}
