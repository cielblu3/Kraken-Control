//! The bar at the top, the rail of panels and the panel on the left: adding elements, layers, layouts and themes.

use super::*;

pub const UNDO: &str = r#"<path d="M9 14 4 9l5-5"/><path d="M4 9h11a5 5 0 0 1 0 10h-3"/>"#;
pub const REDO: &str = r#"<path d="m15 14 5-5-5-5"/><path d="M20 9H9a5 5 0 0 0 0 10h3"/>"#;
pub const EYE: &str = r#"<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#;
pub const EYE_OFF: &str = r#"<path d="M3 3l18 18M10.6 5.1A10 10 0 0 1 12 5c6.5 0 10 7 10 7a17 17 0 0 1-3.2 4M6.6 6.6C3.8 8.4 2 12 2 12s3.5 7 10 7a9.6 9.6 0 0 0 5.4-1.6"/>"#;
pub const LOCK: &str = r#"<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>"#;
pub const UNLOCK: &str = r#"<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 7.5-2"/>"#;
pub const BIN: &str = r#"<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5"/>"#;
pub const TWO: &str = r#"<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>"#;
pub const BACKGROUND: &str = r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="5.5"/>"#;

const PANELS: [(Panel, &str, &str); 4] = [
    (Panel::Add, "Add", r#"<path d="M12 5v14M5 12h14"/>"#),
    (Panel::Layers, "Layers", r#"<path d="m12 3 9 5-9 5-9-5zM3 13l9 5 9-5"/>"#),
    (Panel::Layouts, "Layouts", r#"<rect x="3" y="3" width="8" height="8" rx="2"/><rect x="13" y="3" width="8" height="8" rx="2"/><rect x="3" y="13" width="8" height="8" rx="2"/><rect x="13" y="13" width="8" height="8" rx="2"/>"#),
    (Panel::Themes, "Themes", r#"<path d="M12 3c3.5 4.5 6 7.8 6 11a6 6 0 0 1-12 0c0-3.2 2.5-6.5 6-11z"/><path d="M12 17a3 3 0 0 0 3-3"/>"#),
];

/// The kinds of element that can be added, with their names.
const TILES: [(&str, &str); 10] = [("number", "Number"), ("ring", "Ring Gauge"), ("arc", "Arc Gauge"), ("bar", "Bar"), ("graph", "Graph"), ("text", "Text"), ("clock", "Clock"), ("shape", "Shape"), ("icon", "Icon"), ("image", "Picture")];

/// Small drawings of each kind of element, on a 24 x 24 grid.
pub fn type_icon(e: &Element) -> &'static str {
    let k = if e.kind == "gauge" { e.s("style") } else { e.kind.as_str() };
    match k {
        "sensor" => r#"<path d="M6 7 9 5v14M6 19h6M14 8a3 3 0 1 1 5 2.5L14 19h6"/>"#,
        "arc" => r#"<path d="M6.5 18.5a8.5 8.5 0 1 1 11 0"/><path d="M12 12l3-4"/>"#,
        "ring" => r#"<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="3.5"/>"#,
        "semi" => r#"<path d="M3.5 16a8.5 8.5 0 0 1 17 0"/>"#,
        "bar" => r#"<rect x="3" y="9" width="18" height="6" rx="3"/><path d="M6 12h7"/>"#,
        "graph" => r#"<path d="M3 17l5-6 4 3 4-8 5 6"/>"#,
        "text" => r#"<path d="M5 6V4h14v2M12 4v16M9 20h6"/>"#,
        "clock" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"#,
        "shape" => r#"<rect x="3" y="3" width="11" height="11" rx="2"/><circle cx="15.5" cy="15.5" r="5.5"/>"#,
        "icon" => model::icon(e.s("icon")).unwrap_or(r#"<circle cx="12" cy="12" r="9"/>"#),
        _ => r#"<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="8.5" cy="9.5" r="1.5"/><path d="m4 18 5-5 4 4 3-3 5 4"/>"#,
    }
}

const TOP: u32 = 10;
const RAIL_ID: u32 = 30;
const TILE: u32 = 1000;
const LAYER: u32 = 2000;
const KEPT: u32 = 3000;
const START: u32 = 3500;
const THEME: u32 = 3800;
const LEFT_ID: u32 = 990;

impl Ed {
    pub(super) fn top_bar(&mut self) {
        let (w, _) = self.ui.size();
        let bar = rc(0.0, 0.0, w, BAR);
        self.ui.set_view(bar);
        if self.ui.draws(bar) { self.ui.c.fill(bar, BAR_BACK); self.ui.c.fill(rc(0.0, BAR - 1.0, w, 1.0), BORDER); }
        self.ui.label(rc(18.0, 7.0, 200.0, 14.0), "LCD Designer", Font::Small, MUTED2, Align::Left);
        let name = self.l.name.clone();
        self.text_box(TOP, rc(14.0, 23.0, 228.0, 26.0), &name, kit::Target::Name, 60, false);
        let dirty = self.dirty();
        let (t, c) = if dirty { ("Unsaved Changes", WARN) } else { ("Saved", GOOD) };
        if self.ui.draws(rc(254.0, 0.0, 140.0, BAR)) {
            self.ui.c.disc(258.0, BAR / 2.0, 3.5, c);
            self.ui.c.text(rc(267.0, 0.0, 120.0, BAR), t, Font::Fine, c, Align::Left, false);
        }
        let x = 254.0 + 20.0 + self.ui.c.measure(t, Font::Fine, None).0 + 8.0;
        self.ui.disabled = self.past.len() < 2;
        if self.icon_button(TOP + 1, rc(x, 11.0, 34.0, 34.0), side::UNDO, SOFT2) { self.undo(); }
        self.ui.disabled = self.future.is_empty();
        if self.icon_button(TOP + 2, rc(x + 36.0, 11.0, 34.0, 34.0), side::REDO, SOFT2) { self.redo(); }
        self.ui.disabled = false;
        // On the right, from the right.
        let mut rx = w - 14.0;
        let mut place = |t: &str, ed: &Ed| { let bw = ed.ui.c.measure(t, Font::Bold, None).0 + 30.0; rx -= bw; let r = rc(rx, 11.0, bw, 34.0); rx -= 8.0; r };
        let show = place("Show on Screen", self);
        let save = place("Save", self);
        let export = place("Export ▾", self);
        let import = place("Import", self);
        if self.ui.button(TOP + 3, show, "Show on Screen", Some(PRIMARY)) { self.save("show"); }
        if self.save_button(TOP + 4, save) { self.save("save"); }
        if self.ui.button(TOP + 5, export, "Export ▾", Some(RAISED)) {
            use crate::menu::item;
            let p = self.ui.c.to_px(export);
            let (mut a, mut b) = (POINT { x: p.l, y: p.t }, POINT { x: p.r, y: p.b });
            unsafe { ClientToScreen(self.hwnd, &mut a); ClientToScreen(self.hwnd, &mut b); }
            let pick = crate::menu::pick(self.hwnd, RECT { l: a.x, t: a.y, r: b.x, b: b.y }, vec![item(1, "Layout File (.json)"), item(2, "Layout With Its Pictures (.zip)")]);
            let text = text_of(&self.l);
            match pick { 1 => self.send("export", &text), 2 => self.send("export-bundle", &text), _ => {} }
            self.redraw();
        }
        if self.ui.button(TOP + 6, import, "Import", Some(RAISED)) { self.send("import", ""); }
    }

    fn save_button(&mut self, id: u32, r: Rc) -> bool {
        let hit = self.ui.press(id, r);
        if self.ui.draws(r) {
            let lit = self.ui.hover(id, r);
            self.ui.c.round(r, 9.0, 0x24515B, 1.0);
            self.ui.c.round(r.grow(-1.0), 8.0, mix(0x12272C, 0x183840, lit), 1.0);
            self.ui.c.text(r, "Save", Font::Normal, 0x7FE0F0, Align::Center, false);
            self.ui.ring(id, r, 9.0);
        }
        hit
    }

    /// A small button that is only a line icon.
    pub(super) fn icon_button(&mut self, id: u32, r: Rc, icon: &'static str, color: u32) -> bool {
        let hit = self.ui.press(id, r);
        if self.ui.draws(r) {
            let lit = self.ui.hover(id, r);
            if lit > 0.0 && !self.ui.disabled { self.ui.c.round(r, 7.0, RAISED, lit); }
            let c = if self.ui.disabled { mix(color, BAR_BACK, 0.6) } else { mix(color, TEXT2, lit) };
            self.icon(icon, rc(r.x + (r.w - 16.0) / 2.0, r.y + (r.h - 16.0) / 2.0, 16.0, 16.0), c, 2.0);
            self.ui.ring(id, r, 7.0);
        }
        hit
    }

    pub(super) fn left_side(&mut self) {
        let (_, h) = self.ui.size();
        let rail = rc(0.0, BAR, RAIL, h - BAR);
        self.ui.set_view(rail);
        if self.ui.draws(rail) { self.ui.c.fill(rail, BAR_BACK); self.ui.c.fill(rc(RAIL - 1.0, BAR, 1.0, h - BAR), BORDER); }
        for (n, (p, name, art)) in PANELS.iter().enumerate() {
            let r = rc(5.5, BAR + 8.0 + n as f32 * 52.0, 45.0, 48.0);
            let id = RAIL_ID + n as u32;
            if self.ui.press(id, r) { self.panel = *p; self.left_scroll = 0.0; self.redraw(); }
            if self.ui.draws(r) {
                let on = self.panel == *p;
                let lit = self.ui.hover(id, r);
                if on { self.ui.c.round(r, 8.0, PICK_BACK, 1.0); } else if lit > 0.0 { self.ui.c.round(r, 8.0, CARD, lit); }
                let c = if on { ON_SOFT } else { mix(MUTED2, TEXT2, lit) };
                self.icon(art, rc(r.x + 13.5, r.y + 8.0, 18.0, 18.0), c, 2.0);
                self.ui.c.text(rc(r.x, r.y + 28.0, r.w, 14.0), name, Font::Small, c, Align::Center, false);
                self.ui.ring(id, r, 8.0);
            }
        }
        let area = rc(RAIL, BAR, LEFT, h - BAR);
        self.ui.set_view(area);
        if self.ui.draws(area) { self.ui.c.fill(area, PANEL_BACK); self.ui.c.fill(rc(RAIL + LEFT - 1.0, BAR, 1.0, h - BAR), BORDER); }
        let most = (self.left_height - area.h).max(0.0);
        if let Ev::Wheel(d) = self.ui.ev { if self.ui.over(area) { self.left_scroll = (self.left_scroll - d * 60.0).clamp(0.0, most); self.redraw(); } }
        self.left_scroll = self.left_scroll.clamp(0.0, most);
        let x = RAIL + 14.0;
        let w = LEFT - 28.0;
        let mut y = BAR + 14.0 - self.left_scroll;
        match self.panel {
            Panel::Add => self.add_panel(x, &mut y, w),
            Panel::Layers => self.layers_panel(x, &mut y, w),
            Panel::Layouts => self.layouts_panel(x, &mut y, w),
            Panel::Themes => self.themes_panel(x, &mut y, w),
        }
        self.left_height = y + self.left_scroll + 14.0 - BAR;
        if most > 0.0 && self.ui.draws(area) {
            let th = (area.h * area.h / self.left_height).max(30.0);
            let ty = area.y + (area.h - th) * self.left_scroll / most;
            self.ui.c.round(rc(area.right() - 8.0, ty, 5.0, th), 2.5, 0x2A3038, 1.0);
        }
        let _ = LEFT_ID;
    }

    fn heading(&mut self, x: f32, y: &mut f32, w: f32, t: &str) {
        self.ui.label(rc(x, *y, w, 20.0), t, Font::Bold, SOFT2, Align::Left);
        *y += 28.0;
    }

    pub(super) fn note_at(&mut self, x: f32, y: &mut f32, w: f32, t: &str) {
        let h = self.ui.c.measure(t, Font::Fine, Some(w)).1;
        let r = rc(x, *y, w, h + 2.0);
        if self.ui.draws(r) { self.ui.c.text(r, t, Font::Fine, MUTED2, Align::Left, true); }
        *y += h + 8.0;
    }

    fn add_panel(&mut self, x: f32, y: &mut f32, w: f32) {
        self.heading(x, y, w, "Add an Element");
        let tw = (w - 8.0) / 2.0;
        for (n, (kind, name)) in TILES.iter().enumerate() {
            let r = rc(x + (n % 2) as f32 * (tw + 8.0), *y + (n / 2) as f32 * 86.0, tw, 78.0);
            let id = TILE + n as u32;
            let over = self.ui.touch(id, r, Cursor::Hand);
            match self.ui.ev {
                Ev::Down if over => self.add_drag = Some((kind, self.ui.mouse, false)),
                Ev::Move if self.ui.active == id => if let Some((k, at, moved)) = self.add_drag {
                    let far = (self.ui.mouse.0 - at.0).hypot(self.ui.mouse.1 - at.1) >= 6.0;
                    if far || moved { self.add_drag = Some((k, at, true)); self.redraw(); }
                },
                Ev::Up if self.ui.active == id => {
                    let d = self.add_drag.take();
                    match d {
                        Some((k, _, true)) => if let Some((px, py)) = self.drop_point() { self.add(k, px, py); },
                        Some((k, _, false)) if over => self.add(k, 0.5, 0.5),
                        _ => {}
                    }
                    self.redraw();
                }
                Ev::Key(VK_RETURN | VK_SPACE) if self.ui.focus == id => self.add(kind, 0.5, 0.5),
                _ => {}
            }
            if self.ui.draws(r) {
                let lit = self.ui.hover(id, r);
                self.ui.c.round(r, 10.0, mix(BORDER, PICKED_EDGE, lit), 1.0);
                self.ui.c.round(r.grow(-1.0), 9.0, CARD, 1.0);
                let c = mix(SOFT2, TEXT2, lit);
                self.tile_art(kind, rc(r.x + (r.w - 60.0) / 2.0, r.y + 12.0, 60.0, 34.0), c);
                self.ui.c.text(rc(r.x, r.y + 52.0, r.w, 18.0), name, Font::Fine, c, Align::Center, false);
                self.ui.ring(id, r, 10.0);
            }
        }
        *y += 5.0 * 86.0 + 4.0;
        self.note_at(x, y, w, "Click to put one in the centre, or drag it onto the screen.");
    }

    /// The small drawing on a tile of the Add panel, 60 by 34.
    pub(super) fn tile_art(&mut self, kind: &str, r: Rc, ink: u32) {
        const TRACK: u32 = 0x333B45;
        match kind {
            "number" => self.ui.c.text(r, "62°", Font::Page, ink, Align::Center, false),
            "ring" => {
                self.art(r#"<circle cx="30" cy="17" r="13"/>"#, r, (60.0, 34.0), TRACK, 5.0, false);
                self.art(r#"<path d="M30 4a13 13 0 1 1-12 18"/>"#, r, (60.0, 34.0), ACCENT, 5.0, false);
            }
            "arc" => {
                self.art(r#"<path d="M20 29a15 15 0 1 1 20 0"/>"#, r, (60.0, 34.0), TRACK, 5.0, false);
                self.art(r#"<path d="M20 29a15 15 0 0 1 14-26"/>"#, r, (60.0, 34.0), ACCENT, 5.0, false);
            }
            "bar" => {
                self.art(r#"<path d="M8 17h44"/>"#, r, (60.0, 34.0), TRACK, 5.0, false);
                self.art(r#"<path d="M8 17h28"/>"#, r, (60.0, 34.0), ACCENT, 5.0, false);
            }
            "graph" => self.art(r#"<path d="M6 26l10-9 9 5 11-15 8 9 10-6"/>"#, r, (60.0, 34.0), ACCENT, 2.5, false),
            "text" => self.ui.c.text(r, "Aa", Font::Page, ink, Align::Center, false),
            "clock" => self.ui.c.text(r, "14:05", Font::Mid, ink, Align::Center, false),
            "shape" => {
                self.art(r#"<rect x="12" y="5" width="22" height="22" rx="5"/>"#, r, (60.0, 34.0), mix(CARD, ACCENT, 0.3), 0.0, true);
                self.art(r#"<rect x="12" y="5" width="22" height="22" rx="5"/>"#, r, (60.0, 34.0), ACCENT, 2.0, false);
                self.art(r#"<circle cx="38" cy="21" r="10"/>"#, r, (60.0, 34.0), mix(CARD, 0xA970FF, 0.35), 0.0, true);
                self.art(r#"<circle cx="38" cy="21" r="10"/>"#, r, (60.0, 34.0), 0xA970FF, 2.0, false);
            }
            "icon" => self.icon(model::icon("cpu").unwrap_or(""), rc(r.x + 15.0, r.y + 2.0, 30.0, 30.0), ACCENT, 1.8),
            _ => self.art(r#"<rect x="12" y="3" width="36" height="28" rx="4"/><circle cx="22" cy="12" r="3"/><path d="m14 28 11-10 8 7 5-5 9 8"/>"#, r, (60.0, 34.0), ink, 2.0, false),
        }
    }

    fn layers_panel(&mut self, x: f32, y: &mut f32, w: f32) {
        self.heading(x, y, w, "Layers");
        let n = self.l.elements.len();
        if n == 0 { self.note_at(x, y, w, "Nothing yet. Add something first."); }
        let top = *y;
        // A row being dragged: where it would go.
        if let Some((from, _, _)) = self.layer_drag {
            if self.ui.ev == Ev::Move {
                let row = ((self.ui.mouse.1 - top) / 38.0).floor();
                let to = if row < 0.0 { n - 1 } else { n.saturating_sub(1 + row as usize).min(n - 1) };
                self.layer_drag = Some((from, Some(to), self.ui.mouse.1));
                self.redraw();
            }
        }
        let mut over_any = false;
        for row in 0..n {
            let i = n - 1 - row;
            let r = rc(x - 6.0, *y, w + 12.0, 38.0);
            let id = LAYER + i as u32 * 4;
            let e = self.l.elements[i].clone();
            let renaming = self.edit.as_ref().is_some_and(|ed| ed.target == kit::Target::Layer(i));
            let (lock_r, eye_r) = (rc(r.right() - 56.0, r.y + 9.0, 22.0, 22.0), rc(r.right() - 30.0, r.y + 9.0, 22.0, 22.0));
            let lit = self.ui.hover(id, r);
            let over_row = self.ui.over(r);
            over_any |= over_row;
            // The row under the mouse changed: both rows are drawn again, so the lock and eye show only on the one under it.
            if over_row && self.ui.ev == Ev::Move && self.layer_hover != Some(i) {
                self.layer_hover = Some(i);
                self.redraw();
            }
            let on = self.sel.contains(&i);
            let grouped = !e.s("group").is_empty();
            let rr = if grouped { rc(r.x + 10.0, r.y, r.w - 10.0, r.h) } else { r };
            // The row's back goes first, under its buttons.
            if self.ui.draws(r) {
                if on { self.ui.c.round(rr, 8.0, PICKED_EDGE, 1.0); self.ui.c.round(rr.grow(-1.0), 7.0, PICK_BACK, 1.0); }
                else if lit > 0.0 { self.ui.c.round(rr, 8.0, CARD, lit); }
            }
            if !renaming {
                let show_buttons = over_row;
                if (show_buttons || e.b("locked")) && self.icon_button(id + 1, lock_r, if e.b("locked") { side::LOCK } else { side::UNLOCK }, if e.b("locked") { ACCENT } else { MUTED2 }) {
                    let v = !e.b("locked"); self.l.elements[i].set("locked", V::B(v)); self.changed();
                }
                if (show_buttons || e.b("hidden")) && self.icon_button(id + 2, eye_r, if e.b("hidden") { side::EYE_OFF } else { side::EYE }, if e.b("hidden") { ACCENT } else { MUTED2 }) {
                    let v = !e.b("hidden"); self.l.elements[i].set("hidden", V::B(v)); self.changed();
                }
            }
            let over = self.ui.touch(id, r, Cursor::Hand);
            let ctrl = unsafe { GetKeyState(16) } < 0 || unsafe { GetKeyState(17) } < 0;
            match self.ui.ev {
                Ev::Down if over && !renaming => { self.layer_drag = Some((i, None, self.ui.mouse.1)); }
                Ev::Double if over && !renaming => { self.layer_drag = None; self.select(vec![i]); self.rename(i); }
                Ev::Up if self.ui.active == id => {
                    let d = self.layer_drag.take();
                    match d {
                        Some((from, Some(to), _)) if from != to => self.move_layer(from, to),
                        _ if over => if ctrl { self.toggle(vec![i]); } else { self.select(vec![i]); },
                        _ => {}
                    }
                }
                Ev::Right if self.ui.over(r) => { if !self.sel.contains(&i) { self.select(vec![i]); } self.menu(); }
                Ev::Key(VK_RETURN | VK_SPACE) if self.ui.focus == id => self.select(vec![i]),
                _ => {}
            }
            if self.ui.draws(r) {
                if grouped { self.ui.c.fill(rc(r.x + 6.0, r.y + 4.0, 2.0, r.h - 8.0), PICKED_EDGE); }
                let ix = rr.x + 8.0;
                self.icon(side::type_icon(&e), rc(ix, r.y + 10.0, 18.0, 18.0), SOFT2, 1.8);
                let tx = ix + 26.0;
                let tw = (lock_r.x - tx - 4.0).max(10.0);
                let fade = if e.b("hidden") { 0.55 } else { 0.0 };
                if !renaming {
                    self.ui.c.text(rc(tx, r.y + 3.0, tw, 17.0), &Ed::label(&e), Font::Normal, mix(TEXT2, PANEL_BACK, fade), Align::Left, false);
                    let sub = format!("{}{}", Ed::type_name(&e), if grouped { " · Grouped" } else { "" });
                    self.ui.c.text(rc(tx, r.y + 20.0, tw, 15.0), &sub, Font::Small, mix(MUTED2, PANEL_BACK, fade), Align::Left, false);
                }
                if let Some((from, Some(to), _)) = self.layer_drag { if to == i && from != i { self.ui.c.fill(rc(r.x, if from > i { r.bottom() - 2.0 } else { r.y }, r.w, 2.0), ACCENT); } }
                self.ui.ring(id, r, 8.0);
            }
            if renaming {
                let label = Ed::label(&e);
                self.text_box(id + 3, rc(r.x + 34.0, r.y + 6.0, r.w - 40.0, 26.0), &label, kit::Target::Layer(i), 40, false);
            }
            *y += 38.0;
        }
        if !over_any && self.ui.ev == Ev::Move && self.layer_hover.take().is_some() { self.redraw(); }
        *y += 8.0;
        if self.ui.button(LAYER - 1, rc(x, *y, w, 32.0), "Background", Some(RAISED)) { self.select(vec![]); }
        *y += 42.0;
        self.note_at(x, y, w, "The top of the list is in front. Drag to reorder, double-click to rename, right-click for more. Shift or Ctrl+click picks several.");
    }

    /// A small still picture of a layout, cut to the screen's shape.
    fn thumb(&mut self, l: &Layout, r: Rc) {
        if !self.ui.draws(r) { return; }
        let s = self.ui.c.scale;
        let big = self.sw.max(self.sh);
        let (w, h) = ((r.w * self.sw / big * s).round().max(2.0) as u32, (r.w * self.sh / big * s).round().max(2.0) as u32);
        let key = format!("{}|{w}x{h}|{}", text_of(l), self.round);
        if !self.thumbs.contains_key(&key) {
            let Some(mut pm) = Pixmap::new(w, h) else { return };
            self.r.unit = w as f32 / self.sw.max(1.0);
            self.r.picture_of(l, &mut pm, &mut self.media, kraken_lcd::Clock { year: 2026, month: 1, day: 5, weekday: 1, hour: 14, minute: 5, second: 0 });
            let px = pm.data().chunks_exact(4).map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect();
            if self.thumbs.len() > 80 { self.thumbs.clear(); }
            self.thumbs.insert(key.clone(), (px, w as usize, h as usize));
        }
        let (px, pw, ph) = &self.thumbs[&key];
        let (dw, dh) = (*pw as f32 / s, *ph as f32 / s);
        let at = rc(r.x + (r.w - dw) / 2.0, r.y + (r.h - dh) / 2.0, dw, dh);
        let radius = if self.round { dw.min(dh) / 2.0 } else { 5.0 };
        let p = self.ui.c.to_px(at);
        let (px, pw, ph) = (px.clone(), *pw, *ph);
        self.ui.c.put_scaled(p, &px, pw, ph, radius * s);
    }

    fn thumb_grid(&mut self, base: u32, x: f32, y: &mut f32, w: f32, items: Vec<(Layout, String, bool)>) -> Option<usize> {
        let cw = (w - 12.0) / 3.0;
        let mut picked = None;
        for (n, (l, name, on)) in items.iter().enumerate() {
            let r = rc(x + (n % 3) as f32 * (cw + 6.0), *y + (n / 3) as f32 * 116.0, cw, 110.0);
            let id = base + n as u32;
            if self.ui.press(id, r) { picked = Some(n); }
            if self.ui.draws(r) {
                let lit = self.ui.hover(id, r);
                if lit > 0.0 { self.ui.c.round(r, 8.0, CARD, lit); }
                let t = rc(r.x + (r.w - 66.0) / 2.0, r.y + 6.0, 66.0, 66.0);
                let big = self.sw.max(self.sh);
                let (tw, th) = (66.0 * self.sw / big, 66.0 * self.sh / big);
                let edge = rc(t.x + (66.0 - tw) / 2.0, t.y + (66.0 - th) / 2.0, tw, th);
                let rad = if self.round { tw.min(th) / 2.0 } else { 5.0 };
                self.ui.c.round(edge.grow(2.0), rad + 2.0, if *on { ACCENT } else { 0x2A3038 }, 1.0);
                self.thumb(l, t);
                self.ui.c.text(rc(r.x + 2.0, r.y + 76.0, r.w - 4.0, 30.0), name, Font::Small, if *on { ON_SOFT } else { mix(SOFT2, TEXT2, lit) }, Align::Center, true);
                self.ui.ring(id, r, 8.0);
            }
        }
        *y += ((items.len() + 2) / 3) as f32 * 116.0 + 6.0;
        picked
    }

    fn layouts_panel(&mut self, x: f32, y: &mut f32, w: f32) {
        self.heading(x, y, w, "Your Layouts");
        if self.kept.is_empty() { self.note_at(x, y, w, "Layouts you save are kept here by their name."); }
        else {
            let items: Vec<(Layout, String, bool)> = self.kept.iter().map(|l| (l.clone(), l.name.clone(), l.name == self.l.name)).collect();
            if let Some(n) = self.thumb_grid(KEPT, x, y, w, items) {
                let l = self.kept[n].clone();
                if !(l.name == self.l.name && !self.dirty()) && self.leaving() {
                    let name = l.name.clone();
                    self.open_layout(l, true);
                    self.say(&format!("\"{name}\" is open. Show on Screen puts it on the cooler."));
                }
            }
        }
        *y += 6.0;
        self.heading(x, y, w, "Starters");
        let (sw, sh) = (self.sw as f64, self.sh as f64);
        let items: Vec<(Layout, String, bool)> = model::STARTERS.iter().map(|(id, name)| (model::starter(id, sw, sh), name.to_string(), false)).collect();
        if let Some(n) = self.thumb_grid(START, x, y, w, items) {
            if self.leaving() {
                let mut l = model::starter(model::STARTERS[n].0, sw, sh);
                let first = l.name.clone();
                // A name of its own, so saving it does not replace a layout of yours.
                let mut k = 2;
                while self.kept.iter().any(|x| x.name == l.name) { l.name = format!("{first} {k}"); k += 1; }
                let name = l.name.clone();
                self.open_layout(l, false);
                self.say(&format!("{name} laid out for this screen. Ctrl+Z takes it back."));
            }
        }
    }

    fn themes_panel(&mut self, x: f32, y: &mut f32, w: f32) {
        self.heading(x, y, w, "Themes");
        let mut on = self.recolour;
        if self.ui.checkbox(THEME - 1, x, *y, "Recolour the whole layout", &mut on).0 { self.recolour = on; }
        *y += 34.0;
        for (n, (_, name, t)) in model::THEMES.iter().enumerate() {
            let r = rc(x, *y, w, 44.0);
            let id = THEME + n as u32;
            if self.ui.press(id, r) { self.theme = n; if self.recolour { self.apply_theme(n); } self.redraw(); }
            if self.ui.draws(r) {
                let chosen = self.theme == n;
                let lit = self.ui.hover(id, r);
                self.ui.c.round(r, 10.0, if chosen { PICKED_EDGE } else { mix(BORDER, 0x3A424C, lit) }, 1.0);
                self.ui.c.round(r.grow(-1.0), 9.0, if chosen { PICK_BACK } else { mix(CARD, RAISED, lit) }, 1.0);
                self.ui.c.text(rc(r.x + 12.0, r.y, r.w - 90.0, r.h), name, Font::Normal, if chosen { ON_SOFT } else { TEXT2 }, Align::Left, false);
                for (k, c) in [t[0], t[1], t[6]].iter().enumerate() {
                    let cx = r.right() - 70.0 + k as f32 * 24.0 + 9.0;
                    self.ui.c.disc(cx, r.y + 22.0, 9.5, 0x3A3F46);
                    self.ui.c.disc(cx, r.y + 22.0, 8.5, from_hex(c).unwrap_or(0));
                }
                self.ui.ring(id, r, 10.0);
            }
            *y += 50.0;
        }
        self.note_at(x, y, w, "New elements take the colours of the theme chosen here.");
    }
}
