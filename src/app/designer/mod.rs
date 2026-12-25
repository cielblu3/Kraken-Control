//! The LCD Designer: the editor of layouts for the cooler's screen, drawn by the app itself like its other windows.
//! The layout in the middle is drawn by halcyon-lcd, exactly as the screen shows it. Saving, files and pictures go
//! through the app (main.rs), by the same messages the web page of earlier versions sent.

mod inspector;
mod kit;
mod side;
mod stage;

use crate::native::{self, Gather};
use crate::web::Canvas;
use crate::{Msg, Tell};
use halcyon::layout;
use halcyon::media::MediaFile;
use halcyon::paint::{rc, Align, Font, Rc};
use halcyon::ui::*;
use halcyon::util::{log, wide};
use halcyon::win::*;
use halcyon_lcd::draw::Fit;
use halcyon_lcd::json::Json;
use halcyon_lcd::model::{self, Element, Layout, V};
use halcyon_lcd::{Media, Pixmap, Renderer};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub use kit::Popup;

// ---- sizes of the window's parts --------------------------------------------------------------
const BAR: f32 = 56.0;
const RAIL: f32 = 56.0;
const LEFT: f32 = 250.0;
const RIGHT: f32 = 300.0;

// ---- colors that only the designer uses -------------------------------------------------------
const PANEL_BACK: u32 = 0x121519;
const BAR_BACK: u32 = 0x101317;
const VIEW_BACK: u32 = 0x0A0C0E;
const POP_BACK: u32 = 0x1C2026;
const POP_EDGE: u32 = 0x343B45;
const GUIDE: u32 = 0xFF6FB5;
const GOOD: u32 = 0x4FD18B;
const TEXT2: u32 = 0xE9ECEF;
const SOFT2: u32 = 0xB4BBC3;
const MUTED2: u32 = 0x8C959F;
const ON_SOFT: u32 = 0x9FEAF6;
const PICK_BACK: u32 = 0x1A2F34;

// ---- timers -------------------------------------------------------------------------------------
const T_SNAP: usize = 1;
const T_TICK: usize = 2;
const T_ANIM: usize = 3;
const T_TOAST: usize = 4;
const T_GLIDE: usize = 9;

/// Up to this many elements in a layout.
const MOST: usize = 80;

/// The screens a layout can be made for: key, name, width, height, round.
const PRESETS: [(&str, &str, u32, u32, bool); 4] = [
    ("kraken", "NZXT Kraken Elite (640 round)", 640, 640, true),
    ("kraken-small", "NZXT Kraken 2023 (240 round)", 240, 240, true),
    ("lt360", "DeepCool LT360 Vision (854 × 480)", 854, 480, false),
    ("lt360-tall", "DeepCool LT360 Vision upright (480 × 854)", 480, 854, false),
];

/// What the left side shows.
#[derive(Clone, Copy, PartialEq)]
enum Panel { Add, Layers, Layouts, Themes }

/// A copy of elements, and colors picked lately: kept while the app runs.
static CLIP: Mutex<Option<String>> = Mutex::new(None);
static RECENT: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Groups of settings folded away, by name; the less used start folded.
static SHUT: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub struct Ed {
    pub hwnd: H,
    ui: Ui,
    tell: Tell,
    l: Layout,
    /// The screen designed for.
    sw: f32,
    sh: f32,
    round: bool,
    connected: Option<Canvas>,
    preset: String,
    sel: Vec<usize>,
    /// The layout as last saved, and copies for undo and redo.
    saved: String,
    past: Vec<String>,
    future: Vec<String>,
    told_dirty: Option<bool>,
    // The view in the middle: how far zoomed (None fits it), moved, and where the screen is in it.
    zoom: Option<f32>,
    pan: (f32, f32),
    k: f32,
    at: (f32, f32),
    view: Rc,
    snap: bool,
    grid: bool,
    space: bool,
    theme: usize,
    recolor: bool,
    panel: Panel,
    tab: &'static str,
    kept: Vec<Layout>,
    fonts: Vec<String>,
    r: Renderer,
    media: AsyncMedia,
    /// Readings, gathered once a second on a thread of their own so the window never waits for them.
    readings: Receiver<[Option<f64>; 14]>,
    /// The thread that draws the layout, so the window keeps answering (and the preview keeps moving) while it draws.
    worker: Sender<ToWorker>,
    drawn: Receiver<Picture>,
    /// A picture is being drawn; another is wanted once it is done.
    drawing: bool,
    again: bool,
    /// A menu to open once the message being handled is done, so the preview goes on while it is open.
    pending_menu: Option<(MenuFor, RECT, Vec<crate::menu::Entry>)>,
    /// The picture of the layout, its size in pixels, and each element's size in the screen's pixels.
    stage: Vec<u32>,
    stage_wh: (usize, usize),
    /// The picture the layout is drawn into, kept so it is not made again each time.
    canvas_px: Option<Pixmap>,
    /// While elements are moved: the layout below them, the moved ones, and the layout above them, drawn once.
    layers: Option<Layers>,
    /// The view's dots and the screen's bezel, drawn once for this view and screen.
    view_back: Option<([i32; 10], Vec<u32>)>,
    stage_dirty: bool,
    moving: bool,
    boxes: Vec<Option<(f32, f32)>>,
    drag: Option<stage::Drag>,
    guides: Vec<stage::Guide>,
    band: Option<Rc>,
    tip: Option<String>,
    popup: Option<Popup>,
    edit: Option<kit::Edit>,
    toast: Option<String>,
    left_scroll: f32,
    left_height: f32,
    right_scroll: f32,
    right_height: f32,
    /// A layer being dragged to another place in the list, and where it would go.
    layer_drag: Option<(usize, Option<usize>, f32)>,
    /// The layer row under the mouse, whose lock and eye show.
    layer_hover: Option<usize>,
    /// What is still fading, to be drawn again at the next frame.
    glide: Option<Rc>,
    /// An element being dragged from the Add panel onto the screen.
    add_drag: Option<(&'static str, (f32, f32), bool)>,
    thumbs: HashMap<String, (Vec<u32>, usize, usize)>,
    icons: HashMap<(usize, u32, u32), (Vec<u8>, i32)>,
    faces: HashMap<String, H>,
    /// Where a picture chosen in the file window goes.
    picking: Option<kit::PickFor>,
    tracking: bool,
}

thread_local! { static ED: RefCell<Option<Box<Ed>>> = const { RefCell::new(None) }; }

/// Runs `f` on the designer, unless it is closed or busy (a menu or a message box of its own is open).
fn with<R>(f: impl FnOnce(&mut Ed) -> R) -> Option<R> { ED.with(|e| e.try_borrow_mut().ok().and_then(|mut e| e.as_mut().map(|e| f(e)))) }

// ---- what the rest of the app calls -------------------------------------------------------------

/// Opens the designer for a screen of this size and shape, or brings it to the front.
pub fn open(canvas: Canvas, tell: Tell) {
    if let Some(h) = with(|e| { e.connected_now(canvas); e.hwnd }) {
        unsafe { if IsIconic(h) != 0 { ShowWindow(h, 9); } SetForegroundWindow(h); }
        return;
    }
    if let Err(e) = layout::prepare() { log(&format!("Designer: the folder could not be made: {e}")); }
    const ORDINARY: u32 = 0x00CF0000;
    let hwnd = create_window("HalcyonControlDesigner2", "LCD Designer", proc, ORDINARY, (1320.0, 860.0), 0);
    let t = Instant::now();
    let mut ui = Ui::new(display_scale());
    ui.smooth = true;
    ui.c.glass = mica(hwnd);
    let glass = ui.c.glass;
    let mut rr = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rr) };
    ui.c.resize(rr.r, rr.b);
    let mut r = Renderer::new(native::fonts());
    r.editor = true;
    let (worker, drawn) = start_worker(hwnd);
    let (sw, sh, round) = (canvas.0 as f32, canvas.1 as f32, canvas.2);
    let saved = std::fs::read_to_string(layout::layout_path()).ok().and_then(|t| Layout::parse(&t).ok());
    let l = saved.clone().unwrap_or_else(|| model::starter("cpu-gpu", sw as f64, sh as f64));
    let mut ed = Box::new(Ed {
        hwnd, ui, tell, saved: saved.map(|l| text_of(&l)).unwrap_or_default(), l, sw, sh, round, connected: Some(canvas), preset: "connected".into(), sel: vec![],
        past: vec![], future: vec![], told_dirty: None, zoom: None, pan: (0.0, 0.0), k: 1.0, at: (0.0, 0.0), view: Rc::default(), snap: true, grid: false, space: false,
        theme: 0, recolor: true, panel: Panel::Add, tab: "data", kept: vec![], fonts: default_fonts(), r, media: AsyncMedia::default(), readings: gather_readings(), worker, drawn, drawing: false, again: false, pending_menu: None,
        stage: vec![], stage_wh: (0, 0), canvas_px: None, layers: None, view_back: None, stage_dirty: true, moving: false, boxes: vec![], drag: None, guides: vec![], band: None, tip: None, popup: None, edit: None,
        toast: None, left_scroll: 0.0, left_height: 0.0, right_scroll: 0.0, right_height: 0.0, layer_drag: None, layer_hover: None, glide: None, add_drag: None, thumbs: HashMap::new(),
        icons: HashMap::new(), faces: HashMap::new(), picking: None, tracking: false,
    });
    ed.snapshot();
    ed.layout_view();
    ed.render();
    log(&format!("Designer: ready in {} ms", t.elapsed().as_millis()));
    ED.with(|e| *e.borrow_mut() = Some(ed));
    unsafe {
        SetTimer(hwnd, T_TICK, 1000, 0);
        let icons = [app_icon(GetSystemMetrics(49)), app_icon(GetSystemMetrics(11))];
        for (i, icon) in icons.iter().enumerate() { SendMessageW(hwnd, WM_SETICON, i, *icon); }
        const TITLE_COLOR: u32 = 35;
        if !glass { DwmSetWindowAttribute(hwnd, TITLE_COLOR, &0x171310, 4); }
    }
    crate::bring(hwnd, 1);
    with(|e| e.send("hello", ""));
}

/// Tells the designer which screen is connected now.
pub fn canvas(c: Canvas) { with(|e| e.connected_now(c)); }

/// The designer's window, for file windows to belong to; 0 when closed.
pub fn window() -> H { with(|e| e.hwnd).unwrap_or(0) }

/// The designer has changes that are not saved.
pub fn unsaved() -> bool { with(|e| e.dirty()).unwrap_or(false) }

/// Closes the designer at once.
pub fn close() {
    let ed = ED.with(|e| e.try_borrow_mut().ok().and_then(|mut e| e.take()));
    if let Some(ed) = ed {
        unsafe { DestroyWindow(ed.hwnd); }
        for f in ed.faces.values() { unsafe { DeleteObject(*f); } }
    }
}

/// An answer from the app: a name, then what goes with it.
pub fn reply(name: &str, text: &str) {
    if name == "save-close" { with(|e| e.save("close")); return; }
    with(|e| {
        match name {
            "picked" => if model::is_media(text) { if let Some(p) = e.picking.take() { e.picked(p, text.to_string()); } },
            "imported" => match Layout::parse(text) {
                Ok(l) => if e.leaving() { let n = l.name.clone(); e.open_layout(l, false); e.say(&format!("Imported \"{n}\". Save to keep it.")); },
                Err(_) => e.say("That file is not a layout."),
            },
            "saved" => e.say("Saved."),
            "shown" => e.say("On the screen."),
            "exported" => e.say(&format!("Exported to {text}.")),
            "error" => e.say(text),
            "fonts" => {
                let mut list: Vec<String> = text.lines().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 64).map(String::from).collect();
                if !list.is_empty() {
                    list.push("Yuji Syuku".into());
                    list.sort_by_key(|s| s.to_lowercase());
                    list.dedup();
                    e.fonts = list;
                }
            }
            "layouts" => { e.kept = text.split('\u{1}').filter(|t| !t.trim().is_empty()).filter_map(|t| Layout::parse(t).ok()).collect(); }
            "reload" => if let Some(l) = std::fs::read_to_string(layout::layout_path()).ok().and_then(|t| Layout::parse(&t).ok()) { e.open_layout(l, true); },
            "canvas" => {
                let p: Vec<&str> = text.split(' ').collect();
                if p.len() == 3 { e.connected_now((p[0].parse().unwrap_or(640), p[1].parse().unwrap_or(640), p[2] != "rect")); }
            }
            _ => {}
        }
        e.redraw();
    });
}

fn default_fonts() -> Vec<String> {
    ["Yuji Syuku", "Bahnschrift", "Bahnschrift Condensed", "Segoe UI", "Segoe UI Semibold", "Segoe UI Black", "Consolas", "Arial", "Arial Black", "Georgia", "Impact", "Trebuchet MS", "Verdana", "Courier New", "Times New Roman"]
        .iter().map(|s| s.to_string()).collect()
}

fn text_of(l: &Layout) -> String { l.to_json().write() }

// ---- pictures and videos, read in the background so the window never waits -------------------

struct Pic { file: MediaFile, ends: Vec<f64>, frames: HashMap<(usize, u32, u32, u8), Arc<Pixmap>>, bytes: usize }

enum Load { Reading(Receiver<Option<MediaFile>>), Ready(Box<Pic>), Failed }

#[derive(Default)]
struct AsyncMedia { files: HashMap<String, Load>, /** a file was read since the last look */ fresh: bool }

impl AsyncMedia {
    fn get(&mut self, src: &str) -> Option<&mut Pic> {
        if !self.files.contains_key(src) {
            let (tx, rx) = channel();
            let path: PathBuf = layout::dir().join(src);
            let name = src.to_string();
            std::thread::spawn(move || {
                let f = MediaFile::open(&path).map_err(|e| log(&format!("Designer: {name} could not be read: {e}"))).ok();
                let _ = tx.send(f);
            });
            self.files.insert(src.to_string(), Load::Reading(rx));
        }
        let slot = self.files.get_mut(src)?;
        if let Load::Reading(rx) = slot {
            match rx.try_recv() {
                Ok(Some(file)) => {
                    let mut t = 0.0;
                    let ends = file.delays.iter().map(|d| { t += *d as f64 * 10.0; t }).collect();
                    *slot = Load::Ready(Box::new(Pic { file, ends, frames: HashMap::new(), bytes: 0 }));
                    self.fresh = true;
                }
                Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => *slot = Load::Failed,
                Err(_) => {}
            }
        }
        match self.files.get_mut(src)? { Load::Ready(p) => Some(p), _ => None }
    }
    /// Pictures are still being read.
    fn waiting(&self) -> bool { self.files.values().any(|l| matches!(l, Load::Reading(_))) }
}

impl Media for AsyncMedia {
    fn picture(&mut self, src: &str, w: u32, h: u32, fit: Fit, ms: f64) -> Option<Arc<Pixmap>> {
        let p = self.get(src)?;
        let total = *p.ends.last().unwrap_or(&0.0);
        let frame = if total > 0.0 && p.ends.len() > 1 { let t = ms % total; p.ends.iter().position(|e| t < *e).unwrap_or(0) } else { 0 };
        let f = match fit { Fit::Cover => 0, Fit::Contain => 1, Fit::Stretch => 2 };
        let key = (frame, w, h, f);
        if let Some(pm) = p.frames.get(&key) { return Some(pm.clone()); }
        let mut px = vec![];
        p.file.render_alpha(frame, w as usize, h as usize, f, &mut px);
        let mut data = Vec::with_capacity(px.len() * 4);
        for v in px { data.extend_from_slice(&[(v >> 16) as u8, (v >> 8) as u8, v as u8, (v >> 24) as u8]); }
        let pm = Arc::new(Pixmap::from_vec(data, halcyon_lcd::draw::size(w, h)?)?);
        // A GIF's frames are kept when the whole animation fits in 24 MB, so it plays without being read again;
        // longer ones and videos keep only the newest frame. At most 32 MB a file, so memory stays flat.
        let size = (w * h * 4) as usize;
        let same = |k: &(usize, u32, u32, u8)| (k.1, k.2, k.3) == (w, h, f);
        if p.ends.len().max(1) * size > 24 << 20 { p.frames.retain(|k, _| !same(k)); }
        if p.bytes + size > 32 << 20 { p.frames.retain(|k, _| same(k)); }
        if p.frames.len() * size + size > 32 << 20 { p.frames.clear(); }
        p.bytes = p.frames.values().map(|pm| pm.data().len()).sum::<usize>() + size;
        p.frames.insert(key, pm.clone());
        Some(pm)
    }
    fn aspect(&mut self, src: &str) -> Option<f32> { self.get(src).map(|p| p.file.width as f32 / p.file.height.max(1) as f32) }
    fn moving(&mut self, src: &str) -> bool { self.get(src).is_some_and(|p| p.ends.len() > 1) }
}

// ---- the editor's work --------------------------------------------------------------------------

impl Ed {
    fn redraw(&self) { unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) }; }

    fn send(&self, name: &str, text: &str) { self.tell.send(Msg::Designer(format!("{name}\n{text}"))); }

    /// Shows a short note at the bottom for a few seconds.
    fn say(&mut self, t: &str) {
        self.toast = Some(t.to_string());
        unsafe { SetTimer(self.hwnd, T_TOAST, 2600, 0) };
        self.redraw();
    }

    fn dirty(&self) -> bool { text_of(&self.l) != self.saved }

    /// The layout changed: draw it again, keep a copy for undo soon, and say whether it is saved.
    fn changed(&mut self) {
        self.stage_dirty = true;
        unsafe { SetTimer(self.hwnd, T_SNAP, 250, 0) };
        self.tell_dirty();
        self.redraw();
    }

    fn tell_dirty(&mut self) {
        let d = self.dirty();
        if self.told_dirty != Some(d) { self.told_dirty = Some(d); self.send("dirty", if d { "1" } else { "0" }); }
    }

    // ---- undo and redo: a copy of the layout after each pause in changes ----
    fn snapshot(&mut self) {
        unsafe { KillTimer(self.hwnd, T_SNAP) };
        let s = text_of(&self.l);
        if self.past.last() != Some(&s) {
            self.past.push(s);
            if self.past.len() > 150 { self.past.remove(0); }
            self.future.clear();
        }
        self.tell_dirty();
    }
    fn undo(&mut self) {
        self.snapshot();
        if self.past.len() < 2 { return; }
        if let Some(s) = self.past.pop() { self.future.push(s); }
        if let Some(s) = self.past.last().cloned() { self.load(&s); }
    }
    fn redo(&mut self) {
        let Some(s) = self.future.pop() else { return };
        self.past.push(s.clone());
        self.load(&s);
    }
    fn load(&mut self, s: &str) {
        if let Ok(l) = Layout::parse(s) { self.l = l; }
        let n = self.l.elements.len();
        self.sel.retain(|i| *i < n);
        self.edit = None;
        self.stage_dirty = true;
        self.tell_dirty();
        self.redraw();
    }

    /// Shows another layout. `kept`: it is as it was saved.
    fn open_layout(&mut self, l: Layout, kept: bool) {
        self.l = l;
        self.sel.clear();
        self.edit = None;
        self.popup = None;
        if kept { self.saved = text_of(&self.l); }
        self.changed();
    }

    /// Before another layout is opened: changes are saved or given up. False to stay.
    fn leaving(&mut self) -> bool {
        self.snapshot();
        if !self.dirty() || self.past.len() < 2 { return true; }
        let text = format!("Save the changes to \"{}\" first?", self.l.name);
        const YES_NO_CANCEL: u32 = 3 | 0x20;
        match unsafe { MessageBoxW(self.hwnd, wide(&text).as_ptr(), wide("LCD Designer").as_ptr(), YES_NO_CANCEL) } {
            6 => { self.save("save"); true }
            7 => true,
            _ => false,
        }
    }

    /// Saves the layout through the app; `then` is save, show or close.
    fn save(&mut self, then: &str) {
        self.commit_edit();
        let text = text_of(&self.l);
        self.saved = text.clone();
        self.tell_dirty();
        self.send(then, &text);
        self.redraw();
    }

    fn connected_now(&mut self, c: Canvas) {
        let was = self.connected;
        self.connected = Some(c);
        if self.preset == "connected" && was != Some(c) { self.use_preset("connected"); }
    }

    /// Designs for another screen.
    fn use_preset(&mut self, key: &str) {
        self.preset = key.to_string();
        if key == "connected" {
            if let Some(c) = self.connected { (self.sw, self.sh, self.round) = (c.0 as f32, c.1 as f32, c.2); }
        } else if let Some(p) = PRESETS.iter().find(|p| p.0 == key) {
            (self.sw, self.sh, self.round) = (p.2 as f32, p.3 as f32, p.4);
        }
        self.zoom = None;
        self.stage_dirty = true;
        self.thumbs.clear();
        self.redraw();
    }

    // ---- elements ----
    fn chosen(&self) -> Vec<&Element> { self.sel.iter().filter_map(|i| self.l.elements.get(*i)).collect() }

    fn select(&mut self, list: Vec<usize>) {
        self.commit_edit();
        let n = self.l.elements.len();
        let mut s: Vec<usize> = list.into_iter().filter(|i| *i < n).collect();
        s.sort_unstable();
        s.dedup();
        if s != self.sel { self.right_scroll = 0.0; }
        self.sel = s;
        self.redraw();
    }

    /// The element and the rest of its group.
    fn group_of(&self, i: usize) -> Vec<usize> {
        let g = self.l.elements[i].s("group");
        if g.is_empty() { vec![i] } else { self.l.elements.iter().enumerate().filter(|(_, e)| e.s("group") == g).map(|(j, _)| j).collect() }
    }

    fn toggle(&mut self, list: Vec<usize>) {
        if list.iter().all(|i| self.sel.contains(i)) { let s = self.sel.iter().copied().filter(|j| !list.contains(j)).collect(); self.select(s); }
        else { let mut s = self.sel.clone(); s.extend(list); self.select(s); }
    }

    /// Puts the elements in another order, keeping the same ones selected.
    fn reorder(&mut self, order: Vec<usize>) {
        let old = std::mem::take(&mut self.l.elements);
        let sel: Vec<usize> = order.iter().enumerate().filter(|(_, o)| self.sel.contains(o)).map(|(n, _)| n).collect();
        self.l.elements = order.iter().map(|&i| old[i].clone()).collect();
        self.sel = sel;
        self.changed();
    }

    fn move_layer(&mut self, from: usize, to: usize) {
        let n = self.l.elements.len();
        if from == to || from >= n || to >= n { return; }
        let mut order: Vec<usize> = (0..n).collect();
        let x = order.remove(from);
        order.insert(to, x);
        self.sel = vec![from];
        self.reorder(order);
    }

    fn forward(&mut self, by: i32) {
        let n = self.l.elements.len();
        if self.sel.is_empty() { return; }
        let sel = self.sel.clone();
        if by.abs() > 1 {
            let rest: Vec<usize> = (0..n).filter(|i| !sel.contains(i)).collect();
            let order = if by > 0 { [rest, sel].concat() } else { [sel, rest].concat() };
            self.reorder(order);
            return;
        }
        let mut order: Vec<usize> = (0..n).collect();
        let steps: Vec<usize> = if by > 0 { (0..n).rev().collect() } else { (0..n).collect() };
        for i in steps {
            let j = i as i32 + by;
            if j < 0 || j >= n as i32 { continue; }
            let j = j as usize;
            if sel.contains(&order[i]) && !sel.contains(&order[j]) { order.swap(i, j); }
        }
        self.reorder(order);
    }

    fn group(&mut self) {
        if self.sel.len() < 2 { return; }
        let g = new_group();
        for &i in &self.sel { self.l.elements[i].set("group", V::S(g.clone())); }
        // Together in the list, where the one in front is.
        let top = *self.sel.last().unwrap();
        let n = self.l.elements.len();
        let mut order: Vec<usize> = (0..=top).filter(|i| !self.sel.contains(i)).collect();
        order.extend(self.sel.iter().copied());
        order.extend(top + 1..n);
        self.reorder(order);
        self.say("Grouped. Double-click one of them on the screen to pick it alone.");
    }

    fn ungroup(&mut self) {
        let gone: HashSet<String> = self.chosen().iter().map(|e| e.s("group").to_string()).filter(|g| !g.is_empty()).collect();
        for e in &mut self.l.elements { if gone.contains(e.s("group")) { e.set("group", V::S(String::new())); } }
        self.changed();
    }

    fn remove(&mut self) {
        if self.sel.is_empty() { return; }
        let sel = std::mem::take(&mut self.sel);
        let mut i = 0;
        self.l.elements.retain(|_| { let keep = !sel.contains(&i); i += 1; keep });
        self.changed();
    }

    fn duplicate(&mut self) {
        let list: Vec<Json> = self.chosen().iter().map(|e| {
            let mut c = (*e).clone();
            c.set("x", V::N((e.n("x") + 0.04).clamp(0.0, 1.0)));
            c.set("y", V::N((e.n("y") + 0.04).clamp(0.0, 1.0)));
            c.set("locked", V::B(false));
            c.to_json()
        }).collect();
        self.paste(list);
    }

    fn copy(&mut self) {
        if self.sel.is_empty() { return; }
        let text = Json::Arr(self.chosen().iter().map(|e| e.to_json()).collect()).write();
        *CLIP.lock().unwrap() = Some(text);
        let n = self.sel.len();
        self.say(&if n == 1 { "Copied one element.".to_string() } else { format!("Copied {n} elements.") });
    }

    fn paste_clip(&mut self) {
        let Some(text) = CLIP.lock().unwrap().clone() else { return };
        let Ok(Json::Arr(list)) = Json::parse(&text) else { return };
        let list = list.into_iter().map(|mut e| {
            for k in ["x", "y"] { if let Some(v) = e.get(k).and_then(Json::as_f64) { set_json(&mut e, k, Json::Num((v + 0.03).clamp(0.0, 1.0))); } }
            e
        }).collect();
        self.paste(list);
    }

    /// Adds elements given as JSON, kept within the format's limits, and selects them.
    fn paste(&mut self, list: Vec<Json>) {
        let room = MOST.saturating_sub(self.l.elements.len());
        let wanted = list.len();
        let doc = Json::Obj(vec![("version".into(), Json::Num(model::VERSION)), ("elements".into(), Json::Arr(list))]);
        let mut ok = model::normalize(&doc).elements;
        ok.truncate(room);
        if ok.is_empty() { if wanted > 0 { self.say("A layout can have up to 80 elements."); } return; }
        // Copies of a group are a group of their own.
        let mut map: HashMap<String, String> = HashMap::new();
        for e in &mut ok {
            let g = e.s("group").to_string();
            if !g.is_empty() { let n = map.entry(g).or_insert_with(new_group).clone(); e.set("group", V::S(n)); }
        }
        let start = self.l.elements.len();
        let n = ok.len();
        self.l.elements.extend(ok);
        self.sel = (start..start + n).collect();
        self.right_scroll = 0.0;
        self.changed();
    }

    /// Adds an element of a kind from the Add panel, at a place on the screen (0 to 1).
    fn add(&mut self, kind: &'static str, x: f64, y: f64) {
        if self.l.elements.len() >= MOST { self.say("A layout can have up to 80 elements."); return; }
        let t = model::THEMES[self.theme].2;
        let (accent, accent2, text, muted, track) = (t[0], t[1], t[2], t[3], t[4]);
        let kind_of = match kind { "number" => "sensor", "ring" | "arc" | "bar" => "gauge", k => k };
        let mut o: Vec<(String, Json)> = vec![("type".into(), Json::Str(kind_of.into())), ("x".into(), Json::Num(x)), ("y".into(), Json::Num(y))];
        let mut put = |k: &str, v: &str| o.push((k.to_string(), Json::Str(v.to_string())));
        match kind_of {
            "sensor" => { put("label", "CPU"); put("color", text); put("labelColor", muted); }
            "gauge" => { put("style", kind); put("labelColor", text); put("color", accent); put("track", track); put("textColor", text); }
            "graph" => { put("color", accent); put("track", track); put("textColor", text); }
            "shape" | "icon" => { put("color", accent); put("color2", accent2); }
            "text" | "clock" => put("color", text),
            _ => {}
        }
        self.tab = "data";
        if kind_of == "image" { self.pick_media(kit::PickFor::NewPicture(o)); return; }
        self.paste(vec![Json::Obj(o)]);
    }

    /// Asks the app for a picture; it copies it next to the layout and answers with its name.
    fn pick_media(&mut self, p: kit::PickFor) {
        self.picking = Some(p);
        self.send("pick-media", "");
    }

    fn picked(&mut self, p: kit::PickFor, path: String) {
        match p {
            kit::PickFor::NewPicture(mut o) => { o.push(("src".into(), Json::Str(path))); self.paste(vec![Json::Obj(o)]); }
            kit::PickFor::Field(k) => { self.set_all(k, V::S(path)); }
            kit::PickFor::Background => { self.l.background.set("media", V::S(path)); self.changed(); }
            kit::PickFor::Slide => {
                let mut list = self.l.background.list("slides").to_vec();
                if list.len() < 30 { list.push(path); }
                self.l.background.set("slides", V::L(list));
                self.changed();
            }
        }
    }

    /// Sets a setting of every selected element, within its limits.
    fn set_all(&mut self, k: &str, v: V) {
        let j = to_json(&v);
        for &i in &self.sel { if let Some(e) = self.l.elements.get_mut(i) { e.set_json(k, &j); } }
        self.changed();
    }

    fn set_bg(&mut self, k: &str, v: V) {
        let j = to_json(&v);
        self.l.background.set_json(k, &j);
        self.changed();
    }

    /// A reading shown as a Number or as a gauge; what both have goes across.
    fn set_reading_style(&mut self, i: usize, style: &str) {
        let e = &self.l.elements[i];
        let now = if e.kind == "sensor" { "number" } else { e.s("style") };
        if now == style { return; }
        let Json::Obj(mut o) = e.to_json() else { return };
        let get = |o: &Vec<(String, Json)>, k: &str| o.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.clone());
        let put = |o: &mut Vec<(String, Json)>, k: &str, v: Json| { o.retain(|(key, _)| key != k); o.push((k.to_string(), v)); };
        if e.kind == "gauge" && style != "number" { put(&mut o, "style", Json::Str(style.into())); }
        else if style == "number" { o = model::gauge_to_number(&o); }
        else {
            let t = model::THEMES[self.theme].2;
            put(&mut o, "type", Json::Str("gauge".into()));
            put(&mut o, "style", Json::Str(style.into()));
            if let Some(c) = get(&o, "color") { put(&mut o, "textColor", c); }
            if let Some(w) = get(&o, "weight") { put(&mut o, "valueWeight", w); }
            put(&mut o, "valueSize", Json::Num(1.0));
            let ls = get(&o, "labelSize").and_then(|v| v.as_f64()).unwrap_or(0.38);
            put(&mut o, "labelSize", Json::Num((ls * 3.0).clamp(0.3, 4.0)));
            let above = get(&o, "labelPos").and_then(|v| v.as_str().map(String::from)).as_deref() == Some("above");
            put(&mut o, "labelPos", Json::Str(if above { "above" } else { "below" }.into()));
            put(&mut o, "color", Json::Str(t[0].into()));
            put(&mut o, "track", Json::Str(t[4].into()));
        }
        let doc = Json::Obj(vec![("version".into(), Json::Num(model::VERSION)), ("elements".into(), Json::Arr(vec![Json::Obj(o)]))]);
        if let Some(n) = model::normalize(&doc).elements.pop() { self.l.elements[i] = n; }
    }

    /// Makes an element `kx` times as wide and `ky` times as high as `was`. What has a width and height of its own is
    /// made anew at that size, so lines and letters keep theirs; the rest is stretched.
    fn resize_to(e: &mut Element, was: &Element, kx: f64, ky: f64) {
        let to = |e: &mut Element, k: &str, v: f64| e.set_json(k, &Json::Num(v));
        if (kx - ky).abs() < 1e-6 { to(e, "size", was.n("size") * kx); return; }
        if e.kind == "shape" && e.s("shape") == "line" {
            to(e, "size", was.n("size") * kx);
            let b = if was.n("border") > 0.0 { was.n("border") } else { 0.015 };
            to(e, "border", b * ky / kx);
            return;
        }
        if e.kind == "shape" || e.kind == "graph" {
            to(e, "size", was.n("size") * kx);
            to(e, "aspect", was.n("aspect") * kx / ky);
            if e.kind == "graph" { to(e, "thickness", was.n("thickness") / kx); to(e, "textSize", was.n("textSize") / kx); }
            else if was.n("border") > 0.0 { to(e, "border", was.n("border") / kx); }
            return;
        }
        if e.kind == "gauge" && e.s("style") == "bar" {
            to(e, "size", was.n("size") * kx);
            to(e, "thickness", was.n("thickness") * ky / kx);
            to(e, "valueSize", was.n("valueSize") / kx);
            to(e, "labelSize", was.n("labelSize") / kx);
            return;
        }
        to(e, "sx", was.n("sx") * kx);
        to(e, "sy", was.n("sy") * ky);
    }

    fn apply_theme(&mut self, id: usize) {
        let t = model::THEMES[id].2;
        let (accent, accent2, text, muted, track, bg, bg2) = (t[0], t[1], t[2], t[3], t[4], t[5], t[6]);
        let s = |v: &str| V::S(v.to_string());
        let b = &mut self.l.background;
        b.set("color", s(bg));
        b.set("color2", s(bg2));
        if b.s("type") == "color" { b.set("type", s("gradient")); }
        for e in &mut self.l.elements {
            match e.kind.as_str() {
                "sensor" => { e.set("color", s(text)); e.set("labelColor", s(muted)); e.set("color2", s(accent)); e.set("glowColor", s(accent)); }
                "gauge" => { e.set("color", s(accent)); e.set("color2", s(accent2)); e.set("track", s(track)); e.set("textColor", s(text)); e.set("labelColor", s(text)); }
                "graph" => { e.set("color", s(accent)); e.set("textColor", s(text)); }
                "text" | "clock" => { let m = e.s("color") == "#8c959f"; e.set("color", s(if m { muted } else { text })); e.set("color2", s(accent)); e.set("glowColor", s(accent)); }
                "shape" | "icon" => { e.set("color", s(accent)); e.set("color2", s(accent2)); e.set("glowColor", s(accent)); }
                _ => {}
            }
            if e.b("panel") { e.set("panelColor", s(bg)); }
        }
        self.changed();
        self.say(&format!("{} colors applied. Ctrl+Z takes them back.", model::THEMES[id].1));
    }

    /// The name shown for an element in Layers and at the top of its settings.
    fn label(e: &Element) -> String {
        if !e.s("name").is_empty() { return e.s("name").to_string(); }
        match e.kind.as_str() {
            "sensor" | "gauge" | "graph" => model::sensor(e.s("sensor")).map_or("Reading", |s| s.name).to_string(),
            "text" => e.s("text").lines().next().filter(|l| !l.is_empty()).unwrap_or("(empty)").to_string(),
            "clock" => e.s("format").to_string(),
            "shape" => model::SHAPES.iter().find(|s| matches!(s.0, model::PV::S(x) if x == e.s("shape"))).map_or("Shape", |s| s.1).to_string(),
            "icon" => model::ICONS.iter().find(|i| i.0 == e.s("icon")).map_or("Icon", |i| i.1).to_string(),
            _ => if e.s("src").is_empty() { "No Picture Yet".into() } else { e.s("src").trim_start_matches("media/").to_string() },
        }
    }

    fn type_name(e: &Element) -> &'static str {
        match e.kind.as_str() {
            "gauge" => match e.s("style") { "arc" => "Arc Gauge", "ring" => "Ring Gauge", "semi" => "Half Gauge", _ => "Bar" },
            "sensor" => "Number", "graph" => "Graph", "text" => "Text", "clock" => "Clock", "shape" => "Shape", "icon" => "Icon", _ => "Picture",
        }
    }

    // ---- drawing the layout ----
    /// Draws the layout at the size it is shown, and learns each element's size.
    fn render(&mut self) {
        let s = self.ui.c.scale;
        // At most 2048 pixels across: zoomed in further, the picture is enlarged.
        let mut f = self.k * s;
        f = f.min(2048.0 / self.sw.max(self.sh)).max(0.05);
        if self.drag.as_ref().is_some_and(|d| d.draft()) { f *= 0.5; }
        let (w, h) = ((self.sw * f).round().max(1.0) as u32, (self.sh * f).round().max(1.0) as u32);
        if self.compose_moving(w, h) { self.stage_dirty = false; return; }
        self.layers = None;
        // Drawn on the drawing thread, except while resizing or turning (the new size is needed at once) and the first time.
        let now = self.stage.is_empty() || self.drag.as_ref().is_some_and(|d| d.draft() || d.sizing());
        if !now { self.render_later(w, h, f); return; }
        let mut px = match self.canvas_px.take() {
            Some(mut p) if p.width() == w && p.height() == h => { p.fill(halcyon_lcd::tiny_skia::Color::TRANSPARENT); p }
            _ => { let Some(p) = Pixmap::new(w, h) else { return }; p }
        };
        self.r.unit = f;
        let drawn = self.r.draw(&self.l, &mut px, &mut self.media, native::local_time());
        self.moving = drawn.moving || self.media.waiting();
        // Graphs that scroll are smooth enough at 8 frames a second here; animations and videos get 25.
        let gap = if drawn.lively || self.media.waiting() { 40 } else { 125 };
        self.stage.resize((w * h) as usize, 0);
        for (o, p) in self.stage.iter_mut().zip(px.data().chunks_exact(4)) { *o = (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32; }
        self.stage_wh = (w as usize, h as usize);
        self.canvas_px = Some(px);
        let k = self.sw / w as f32;
        self.boxes = self.r.boxes.iter().map(|b| b.map(|(bw, bh)| (bw * k, bh * k))).collect();
        self.stage_dirty = false;
        unsafe { if self.moving { SetTimer(self.hwnd, T_ANIM, gap, 0); } else { KillTimer(self.hwnd, T_ANIM); } }
    }

    /// Asks the drawing thread for a new picture of the layout; the window keeps the last one until it comes.
    fn render_later(&mut self, w: u32, h: u32, unit: f32) {
        self.stage_dirty = false;
        // The window's own pictures start loading too, for when it draws the layout itself (moving, resizing).
        let bg = &self.l.background;
        let srcs: Vec<String> = std::iter::once(bg.s("media").to_string()).chain(bg.list("slides").iter().cloned())
            .chain(self.l.elements.iter().map(|e| e.s("src").to_string())).filter(|s| !s.is_empty()).collect();
        for src in srcs { self.media.get(&src); }
        if self.drawing { self.again = true; return; }
        self.drawing = true;
        let _ = self.worker.send(ToWorker::Draw { l: self.l.clone(), w, h, unit, try_anim: self.r.try_anim.clone() });
    }

    /// A picture came from the drawing thread.
    fn took_picture(&mut self) {
        let Some(p) = self.drawn.try_iter().last() else { return };
        self.drawing = false;
        // While elements are dragged, the window draws them itself.
        let busy = self.drag.as_ref().is_some_and(|d| d.moving_list().is_some() || d.draft() || d.sizing());
        if !busy {
            let k = self.sw / p.w as f32;
            let boxes: Vec<_> = p.boxes.iter().map(|b| b.map(|(bw, bh)| (bw * k, bh * k))).collect();
            // A selected element has a new size: the inspector's X, Y, W and H follow, so all of the window is drawn again.
            if self.sel.iter().any(|&i| boxes.get(i) != self.boxes.get(i)) { self.redraw(); }
            self.boxes = boxes;
            self.stage = p.px;
            self.stage_wh = (p.w as usize, p.h as usize);
            self.moving = p.moving;
            // Videos are read at up to 20 frames a second, so more pictures than that would show nothing new.
            let gap = if p.lively { 50 } else { 125 };
            unsafe { if self.moving { SetTimer(self.hwnd, T_ANIM, gap, 0); } else { KillTimer(self.hwnd, T_ANIM); } }
            unsafe { InvalidateRect(self.hwnd, &self.ui.c.to_px(self.view), 0) };
        }
        if std::mem::take(&mut self.again) { self.stage_dirty = true; unsafe { InvalidateRect(self.hwnd, &self.ui.c.to_px(self.view), 0) }; }
    }

    /// While elements are moved, the picture is put together from three layers drawn when the move started,
    /// the moved ones shifted, so a move costs no drawing. Only when the moved elements are next to each other in the list.
    fn compose_moving(&mut self, w: u32, h: u32) -> bool {
        let Some(list) = self.drag.as_ref().and_then(|d| d.moving_list()).map(|l| l.to_vec()) else { return false };
        let (lo, hi) = (*list.iter().min().unwrap(), *list.iter().max().unwrap());
        if (lo..=hi).any(|i| !list.contains(&i) && !self.l.elements[i].b("hidden")) { return false; }
        let first = &self.l.elements[list[0]];
        let now = (first.n("x"), first.n("y"));
        if self.layers.as_ref().is_none_or(|l| l.list != list || l.wh != (w, h)) {
            let boxes = std::mem::take(&mut self.r.boxes);
            let (still, unit) = (self.r.still, self.r.unit);
            self.r.still = true;
            self.r.unit = w as f32 / self.sw.max(1.0);
            let base = self.l.clone();
            let part = |keep: &dyn Fn(usize) -> bool, bg: bool, r: &mut Renderer, media: &mut AsyncMedia| {
                let mut l = base.clone();
                for (i, e) in l.elements.iter_mut().enumerate() { if !keep(i) { e.set("hidden", V::B(true)); } }
                let mut px = Pixmap::new(w, h)?;
                r.no_bg = !bg;
                r.draw(&l, &mut px, media, native::local_time());
                r.no_bg = false;
                Some(px)
            };
            let below = part(&|i| i < lo, true, &mut self.r, &mut self.media);
            let mid = part(&|i| i >= lo && i <= hi, false, &mut self.r, &mut self.media);
            let above = part(&|i| i > hi, false, &mut self.r, &mut self.media);
            (self.r.still, self.r.unit, self.r.boxes) = (still, unit, boxes);
            let (Some(below), Some(mid), Some(above)) = (below, mid, above) else { return false };
            let ink = ink_of(&mid);
            self.layers = Some(Layers { list, wh: (w, h), at: now, below, mid, above, ink, last: None });
        }
        let ly = self.layers.as_mut().unwrap();
        let (ox, oy) = (((now.0 - ly.at.0) * w as f64).round() as i32, ((now.1 - ly.at.1) * h as f64).round() as i32);
        let (w, h) = (w as usize, h as usize);
        // Only where the moved elements were and are now is put together again.
        let shifted = |(x0, y0, x1, y1): (i32, i32, i32, i32), (dx, dy): (i32, i32)| (x0 + dx, y0 + dy, x1 + dx, y1 + dy);
        let area = match ly.last {
            Some(last) if self.stage.len() == w * h && self.stage_wh == (w, h) => {
                let (a, b) = (shifted(ly.ink, last), shifted(ly.ink, (ox, oy)));
                (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
            }
            _ => { self.stage.resize(w * h, 0); (0, 0, w as i32, h as i32) }
        };
        let area = (area.0.max(0), area.1.max(0), area.2.min(w as i32), area.3.min(h as i32));
        ly.last = Some((ox, oy));
        if area.2 > area.0 && area.3 > area.1 {
            let below = ly.below.data();
            for y in area.1 as usize..area.3 as usize {
                for x in area.0 as usize..area.2 as usize {
                    let p = &below[(y * w + x) * 4..];
                    self.stage[y * w + x] = (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32;
                }
            }
            over_rgb(&mut self.stage, w, h, ly.mid.data(), ox, oy, area);
            over_rgb(&mut self.stage, w, h, ly.above.data(), 0, 0, area);
        }
        self.stage_wh = (w, h);
        true
    }

    // ---- one pass over all controls: an event, or drawing ----
    fn pass(&mut self, ev: Ev, dirty: Rc) {
        self.ui.begin(ev, dirty);
        let (w, h) = self.ui.size();
        self.view = rc(RAIL + LEFT, BAR, (w - RAIL - LEFT - RIGHT).max(100.0), h - BAR);
        self.layout_view();
        // A click outside the box being typed in ends the typing.
        if matches!(ev, Ev::Down | Ev::Double | Ev::Right) { if let Some(e) = &self.edit { if !e.rect.has(self.ui.mouse.0, self.ui.mouse.1) { self.commit_edit(); } } }
        // A pop-up takes the mouse when it is over it; a click outside closes it.
        let over_popup = self.popup.as_ref().is_some_and(|p| p.rect().has(self.ui.mouse.0, self.ui.mouse.1));
        if matches!(ev, Ev::Down | Ev::Right) && self.popup.is_some() && !over_popup {
            let anchor_hit = self.popup.as_ref().is_some_and(|p| p.anchor().has(self.ui.mouse.0, self.ui.mouse.1));
            self.close_popup();
            if anchor_hit { self.ui.end(); self.redraw(); return; }
        }
        let keep_mouse = self.ui.mouse;
        if over_popup && ev != Ev::Draw { self.ui.mouse = (-1.0, -1.0); }
        if ev == Ev::Draw && self.stage_dirty { self.render(); }
        if let Ev::Key(k) = ev { self.key(k); }
        if let Ev::Char(c) = ev { self.char_typed(c); }

        self.stage_pass();
        // Drawing only the stage (a new picture of the layout): the panels around it, untouched, are left out.
        let hits = |r: Rc| ev != Ev::Draw || (r.x < dirty.right() && dirty.x < r.right() && r.y < dirty.bottom() && dirty.y < r.bottom());
        if hits(rc(0.0, 0.0, w, BAR)) { self.top_bar(); }
        if hits(rc(0.0, BAR, RAIL + LEFT, h - BAR)) { self.left_side(); }
        if hits(rc(w - RIGHT, BAR, RIGHT, h - BAR)) { self.right_side(); }
        self.ui.set_view(rc(0.0, 0.0, w, h));
        self.ui.mouse = keep_mouse;
        self.popup_pass();
        self.overlays();
        if self.ui.end() && ev != Ev::Draw {
            // While dragging on the stage, only the stage is drawn again; the rest follows when the mouse is let go.
            if self.drag.is_some() && self.popup.is_none() { unsafe { InvalidateRect(self.hwnd, &self.ui.c.to_px(self.view), 0); } return; }
            match self.ui.redraw_area { Some(r) => unsafe { InvalidateRect(self.hwnd, &self.ui.c.to_px(r), 0); }, None => self.redraw() }
        }
    }

    /// Keys the editor itself answers.
    fn key(&mut self, k: u32) {
        let ctrl = unsafe { GetKeyState(17) } < 0;
        let shift = unsafe { GetKeyState(16) } < 0;
        if ctrl && k == b'S' as u32 { self.save("save"); return; }
        if ctrl && (k == 0xBB || k == 0x6B) { let z = self.k * 1.25; self.zoom_to(z, None); return; }
        if ctrl && (k == 0xBD || k == 0x6D) { let z = self.k * 0.8; self.zoom_to(z, None); return; }
        if ctrl && (k == b'0' as u32 || k == 0x60) { self.zoom = None; self.stage_dirty = true; self.redraw(); return; }
        if self.edit.is_some() { self.edit_key(k); return; }
        if self.popup.is_some() { self.popup_key(k); return; }
        if self.ui.focus != 0 && matches!(k, VK_SPACE | VK_RETURN) && self.ui.keys { return; }
        match k {
            VK_SPACE => { self.space = true; }
            _ if ctrl && k == b'Z' as u32 && !shift => self.undo(),
            _ if ctrl && (k == b'Y' as u32 || (k == b'Z' as u32 && shift)) => self.redo(),
            _ if ctrl && k == b'V' as u32 => self.paste_clip(),
            _ if ctrl && k == b'A' as u32 => { let all = (0..self.l.elements.len()).collect(); self.select(all); }
            _ if self.sel.is_empty() => {}
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let step = if shift { 10.0 } else { 1.0 };
                let (dx, dy) = match k { VK_LEFT => (-step, 0.0), VK_RIGHT => (step, 0.0), VK_UP => (0.0, -step), _ => (0.0, step) };
                let (sw, sh) = (self.sw as f64, self.sh as f64);
                for &i in &self.sel.clone() {
                    let e = &mut self.l.elements[i];
                    if e.b("locked") { continue; }
                    let (x, y) = (e.n("x"), e.n("y"));
                    e.set("x", V::N((x + dx / sw).clamp(-0.5, 1.5)));
                    e.set("y", V::N((y + dy / sh).clamp(-0.5, 1.5)));
                }
                self.changed();
                self.ui.used = true;
            }
            VK_DELETE | 8 => self.remove(),
            _ if ctrl && k == b'D' as u32 => self.duplicate(),
            _ if ctrl && k == b'G' as u32 => if shift { self.ungroup() } else { self.group() },
            _ if ctrl && k == b'C' as u32 => self.copy(),
            _ if ctrl && k == b'X' as u32 => { self.copy(); self.remove(); }
            0xDD => self.forward(1),
            0xDB => self.forward(-1),
            VK_ESCAPE => self.select(vec![]),
            _ => {}
        }
    }

    /// The menu of the right mouse button.
    fn menu(&mut self) {
        use crate::menu::{gray, item, Entry};
        let n = self.sel.len();
        let mut m = vec![];
        let on = |id: usize, t: &str, live: bool| if live { item(id, t) } else { gray(t) };
        if n > 0 {
            let locked = self.chosen().iter().all(|e| e.b("locked"));
            let hidden = self.chosen().iter().all(|e| e.b("hidden"));
            let grouped = self.chosen().iter().any(|e| !e.s("group").is_empty());
            m.extend([item(1, "Copy\tCtrl+C"), item(2, "Paste\tCtrl+V"), item(3, "Duplicate\tCtrl+D"), on(4, "Rename", n == 1), Entry::Sep,
                on(5, "Group\tCtrl+G", n > 1), on(6, "Ungroup\tCtrl+Shift+G", grouped), item(7, if locked { "Unlock" } else { "Lock" }), item(8, if hidden { "Show" } else { "Hide" }), Entry::Sep,
                item(9, "Bring Forward\t]"), item(10, "Send Back\t["), item(11, "Bring to Front"), item(12, "Send to the Back"), Entry::Sep, item(13, "Delete\tDel")]);
        } else {
            m.extend([item(2, "Paste\tCtrl+V"), item(14, "Select All\tCtrl+A")]);
        }
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) };
        self.pending_menu = Some((MenuFor::Context, RECT { l: p.x, t: p.y, r: p.x, b: p.y }, m));
    }

    /// What was picked in a menu opened by `pending_menu`.
    fn menu_chosen(&mut self, what: MenuFor, pick: usize) {
        if let MenuFor::Export = what {
            let text = text_of(&self.l);
            match pick { 1 => self.send("export", &text), 2 => self.send("export-bundle", &text), _ => {} }
            self.redraw();
            return;
        }
        let all = |ed: &mut Ed, k: &str| { let v = !ed.chosen().iter().all(|e| e.b(k)); ed.set_all(k, V::B(v)); };
        match pick {
            1 => self.copy(), 2 => self.paste_clip(), 3 => self.duplicate(), 4 => { let i = self.sel[0]; self.rename(i); }
            5 => self.group(), 6 => self.ungroup(), 7 => all(self, "locked"), 8 => all(self, "hidden"),
            9 => self.forward(1), 10 => self.forward(-1), 11 => self.forward(99), 12 => self.forward(-99), 13 => self.remove(),
            14 => { let a = (0..self.l.elements.len()).collect(); self.select(a); }
            _ => {}
        }
        self.redraw();
    }

    /// Starts typing a new name for a layer in its row.
    fn rename(&mut self, i: usize) {
        self.panel = Panel::Layers;
        let name = Self::label(&self.l.elements[i]);
        self.start_edit(kit::Target::Layer(i), &name, 40, false, Rc::default());
    }

    fn close_popup(&mut self) {
        if let Some(Popup::Color { .. }) = &self.popup {
            if let Some(v) = self.popup.as_ref().and_then(|p| p.color_value()) {
                let mut r = RECENT.lock().unwrap();
                if !r.contains(&v) { r.insert(0, v); r.truncate(8); }
            }
        }
        self.popup = None;
        self.r.try_anim = None;
        self.redraw();
    }

    /// The window closes: unsaved changes are saved first, given up, or it stays open.
    /// Closes the window once the current message is done (the editor is in use until then).
    fn close_soon(&self) { unsafe { PostMessageW(self.hwnd, WM_APP + 1, 0, 0) }; }

    fn closing(&mut self) {
        self.commit_edit();
        if !self.dirty() { self.close_soon(); return; }
        const YES_NO_CANCEL_WARN: u32 = 3 | 0x30;
        match unsafe { MessageBoxW(self.hwnd, wide("The layout has changes that are not saved. Save them before closing?").as_ptr(), wide("LCD Designer").as_ptr(), YES_NO_CANCEL_WARN) } {
            6 => self.save("close"),
            7 => self.close_soon(),
            _ => {}
        }
    }

    fn tick(&mut self) {
        let Some(now) = self.readings.try_iter().last() else { return };
        self.r.readings(&now);
        let _ = self.worker.send(ToWorker::Readings(now));
        self.stage_dirty = true;
        self.render();
        if self.drag.is_some() { unsafe { InvalidateRect(self.hwnd, &self.ui.c.to_px(self.view), 0) }; }
    }
}

struct Layers { list: Vec<usize>, wh: (u32, u32), at: (f64, f64), below: Pixmap, mid: Pixmap, above: Pixmap, /** where the moved layer has ink */ ink: (i32, i32, i32, i32), last: Option<(i32, i32)> }

/// The smallest rectangle holding every pixel of a picture that is not clear.
fn ink_of(p: &Pixmap) -> (i32, i32, i32, i32) {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (y, row) in p.data().chunks_exact(w * 4).enumerate() {
        let Some(a) = row.chunks_exact(4).position(|q| q[3] != 0) else { continue };
        let b = row.chunks_exact(4).rposition(|q| q[3] != 0).unwrap_or(a);
        (x0, x1, y0, y1) = (x0.min(a), x1.max(b + 1), y0.min(y), y + 1);
    }
    if x1 <= x0 { (0, 0, 0, 0) } else { (x0 as i32, y0 as i32, x1 as i32, y1 as i32) }
}

/// Puts a picture (premultiplied RGBA, the same size) over plain RGB pixels, shifted by (ox, oy), within an area.
fn over_rgb(out: &mut [u32], w: usize, h: usize, src: &[u8], ox: i32, oy: i32, (ax0, ay0, ax1, ay1): (i32, i32, i32, i32)) {
    for y in ay0.max(0)..ay1.min(h as i32) {
        let sy = y - oy;
        if sy < 0 || sy >= h as i32 { continue; }
        let (x0, x1) = (ox.max(0).max(ax0), (w as i32 + ox).min(w as i32).min(ax1));
        let row = &src[sy as usize * w * 4..][..w * 4];
        let out_row = &mut out[y as usize * w..][..w];
        for x in x0..x1 {
            let si = (x - ox) as usize * 4;
            let a = row[si + 3] as u32;
            if a == 0 { continue; }
            let o = &mut out_row[x as usize];
            if a == 255 { *o = (row[si] as u32) << 16 | (row[si + 1] as u32) << 8 | row[si + 2] as u32; continue; }
            let (k, d) = (255 - a, *o);
            let ch = |s: u8, sh: u32| ((s as u32 + ((d >> sh & 255) * k + 127) / 255).min(255)) << sh;
            *o = ch(row[si], 16) | ch(row[si + 1], 8) | ch(row[si + 2], 0);
        }
    }
}

/// Starts the thread that reads the PC's sensors for the layout once a second. It ends with the editor.
fn gather_readings() -> Receiver<[Option<f64>; 14]> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new().name("designer readings".into()).spawn(move || {
        let mut g = Gather::new();
        while tx.send(g.read()).is_ok() { std::thread::sleep(std::time::Duration::from_secs(1)); }
    });
    rx
}

fn new_group() -> String {
    static N: Mutex<u64> = Mutex::new(0);
    let mut n = N.lock().unwrap();
    *n += 1;
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64 % 1_000_000_000).unwrap_or(0);
    format!("g{}{}", radix36(t), radix36(*n))
}

fn radix36(mut n: u64) -> String {
    let mut s = vec![];
    loop { s.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]); n /= 36; if n == 0 { break; } }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

fn to_json(v: &V) -> Json {
    match v { V::N(n) => Json::Num(*n), V::B(b) => Json::Bool(*b), V::S(s) => Json::Str(s.clone()), V::L(l) => Json::Arr(l.iter().map(|s| Json::Str(s.clone())).collect()) }
}

fn set_json(o: &mut Json, k: &str, v: Json) {
    if let Json::Obj(list) = o { list.retain(|(key, _)| key != k); list.push((k.to_string(), v)); }
}

fn shut() -> std::sync::MutexGuard<'static, Option<HashSet<String>>> {
    let mut g = SHUT.lock().unwrap();
    if g.is_none() { *g = Some(["Effects", "Panel", "Keys", "Sizes", "Clock Formats", "Readings in Text", "Your Own Pages"].iter().map(|s| s.to_string()).collect()); }
    g
}

unsafe extern "system" fn proc(h: H, msg: u32, wp: usize, l: isize) -> isize {
    let mouse = |e: &mut Ed, l: isize| e.ui.mouse = mouse_at(l, e.ui.c.scale);
    let handled = match msg {
        WM_PAINT => {
            let mut p: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut p);
            let done = with(|e| {
                let s = e.ui.c.scale;
                let r = p.rc;
                e.pass(Ev::Draw, rc(r.l as f32 / s, r.t as f32 / s, (r.r - r.l) as f32 / s, (r.b - r.t) as f32 / s));
                e.ui.c.show(dc, r);
                // Something is still fading (a highlight): that part is drawn again at the next frame, until it is done.
                if e.ui.moving {
                    let (w, h) = e.ui.size();
                    let now = if e.ui.moving_all { rc(0.0, 0.0, w, h) } else { e.ui.moving_area };
                    e.glide = Some(match e.glide { Some(g) => g.or(&now), None => now });
                    SetTimer(e.hwnd, T_GLIDE, 15, 0);
                }
            });
            EndPaint(h, &p);
            done
        }
        WM_ERASEBKGND => return 1,
        WM_SIZE => with(|e| if wp != 1 { e.ui.c.resize(l as i16 as i32, (l >> 16) as i16 as i32); e.stage_dirty = true; e.redraw(); }),
        WM_GETMINMAXINFO => {
            let s = display_scale();
            (*(l as *mut MINMAXINFO)).min_track = POINT { x: (1000.0 * s) as i32, y: (600.0 * s) as i32 };
            Some(())
        }
        WM_MOUSEMOVE => with(|e| {
            if !e.tracking { e.tracking = true; TrackMouseEvent(&mut TRACKMOUSEEVENT { size: 24, flags: 2, hwnd: h, hover: 0 }); }
            mouse(e, l);
            e.pass(Ev::Move, Rc::default());
        }),
        WM_MOUSELEAVE => with(|e| { e.tracking = false; if e.ui.active == 0 && e.drag.is_none() { e.ui.mouse = (-1.0, -1.0); } e.pass(Ev::Move, Rc::default()); }),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { SetCapture(h); with(|e| { mouse(e, l); e.pass(if msg == WM_LBUTTONDOWN { Ev::Down } else { Ev::Double }, Rc::default()); }) }
        WM_LBUTTONUP => { let r = with(|e| { mouse(e, l); e.pass(Ev::Up, Rc::default()); }); if GetCapture() == h { ReleaseCapture(); } r }
        WM_MBUTTONDOWN => { SetCapture(h); with(|e| { mouse(e, l); e.start_pan(); }) }
        WM_MBUTTONUP => { let r = with(|e| { mouse(e, l); e.end_drag(); }); ReleaseCapture(); r }
        WM_CAPTURECHANGED => with(|e| if e.drag.is_some() || e.ui.active != 0 { e.end_drag(); e.ui.active = 0; e.redraw(); }),
        WM_RBUTTONDOWN => with(|e| { mouse(e, l); e.pass(Ev::Right, Rc::default()); }),
        WM_MOUSEWHEEL => with(|e| { mouse(e, wheel_at(h, l)); e.pass(Ev::Wheel((wp >> 16) as i16 as f32 / 120.0), Rc::default()); }),
        WM_KEYDOWN => with(|e| e.pass(Ev::Key(wp as u32), Rc::default())),
        WM_KEYUP => with(|e| if wp as u32 == VK_SPACE { e.space = false; }),
        WM_CHAR => with(|e| if wp >= 32 || wp == 13 || wp == 10 { e.pass(Ev::Char(wp as u32), Rc::default()); }),
        WM_KILLFOCUS => with(|e| e.space = false),
        WM_SETCURSOR if l as u16 == 1 => with(|e| { SetCursor(LoadCursorW(0, e.cursor() as usize as *const u16)); }),
        WM_TIMER => with(|e| match wp {
            T_SNAP => e.snapshot(),
            T_TICK => e.tick(),
            // A new picture is asked for; the window is drawn when it comes. While dragging, the window draws it itself.
            T_ANIM => { e.stage_dirty = true; e.render(); if e.drag.is_some() { InvalidateRect(h, &e.ui.c.to_px(e.view), 0); } }
            T_GLIDE => { KillTimer(h, T_GLIDE); if let Some(g) = e.glide.take() { InvalidateRect(h, &e.ui.c.to_px(g.grow(2.0)), 0); } }
            T_TOAST => { KillTimer(h, T_TOAST); e.toast = None; e.redraw(); }
            _ => {}
        }),
        WM_CLOSE => with(|e| e.closing()),
        m if m == WM_APP + 2 => with(|e| e.took_picture()),
        m if m == WM_APP + 1 => { close(); Some(()) }
        _ => None,
    };
    // A menu asked for while handling this message opens now, with the editor free, so drawing goes on under it.
    while let Some((what, at, m, owner)) = with(|e| e.pending_menu.take().map(|(w, a, m)| (w, a, m, e.hwnd))).flatten() {
        let pick = crate::menu::pick(owner, at, m);
        with(|e| e.menu_chosen(what, pick));
    }
    if handled.is_some() { 0 } else { DefWindowProcW(h, msg, wp, l) }
}

#[derive(Clone, Copy)]
enum MenuFor { Export, Context }

enum ToWorker { Draw { l: Layout, w: u32, h: u32, unit: f32, try_anim: Option<(Vec<usize>, String)> }, Readings([Option<f64>; 14]) }
struct Picture { px: Vec<u32>, w: u32, h: u32, boxes: Vec<Option<(f32, f32)>>, moving: bool, lively: bool }

/// Starts the thread that draws the layout for the window, with a renderer and pictures of its own. It ends with the editor.
fn start_worker(hwnd: H) -> (Sender<ToWorker>, Receiver<Picture>) {
    let (tx, rx) = channel::<ToWorker>();
    let (back, drawn) = channel::<Picture>();
    let _ = std::thread::Builder::new().name("designer drawing".into()).spawn(move || {
        let mut r = Renderer::new(native::fonts());
        r.editor = true;
        let mut media = AsyncMedia::default();
        let mut px: Option<Pixmap> = None;
        while let Ok(msg) = rx.recv() {
            // Only the newest drawing asked for counts; readings all go in, in order.
            let mut job = None;
            for m in std::iter::once(msg).chain(rx.try_iter()) {
                match m { ToWorker::Readings(v) => r.readings(&v), d @ ToWorker::Draw { .. } => job = Some(d) }
            }
            let Some(ToWorker::Draw { l, w, h, unit, try_anim }) = job else { continue };
            let mut p = match px.take() {
                Some(mut p) if p.width() == w && p.height() == h => { p.fill(halcyon_lcd::tiny_skia::Color::TRANSPARENT); p }
                _ => match Pixmap::new(w, h) { Some(p) => p, None => continue },
            };
            r.unit = unit;
            r.try_anim = try_anim;
            let d = r.draw(&l, &mut p, &mut media, native::local_time());
            let waiting = media.waiting();
            let out: Vec<u32> = p.data().chunks_exact(4).map(|q| (q[0] as u32) << 16 | (q[1] as u32) << 8 | q[2] as u32).collect();
            let pic = Picture { px: out, w, h, boxes: r.boxes.clone(), moving: d.moving || waiting, lively: d.lively || waiting };
            px = Some(p);
            if back.send(pic).is_err() { break; }
            unsafe { PostMessageW(hwnd, WM_APP + 2, 0, 0) };
        }
    });
    (tx, drawn)
}

/// Colors of the app as text: #rrggbb from 0xRRGGBB and back.
fn hex(c: u32) -> String { format!("#{:06x}", c & 0xFFFFFF) }
fn from_hex(s: &str) -> Option<u32> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 { return None; }
    u32::from_str_radix(h, 16).ok()
}

#[allow(dead_code)]
fn _unused(_: Align, _: Font, _: Duration) {}
