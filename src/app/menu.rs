//! Drop-down menus drawn like the rest of the app and like the LCD Designer's, in place of Windows' own:
//! a dark rounded panel with a light edge, the chosen item checked in the accent color, the one under the mouse lit.

use halcyon::paint::{rc, Align, Canvas, Font, Rc};
use halcyon::ui::{display_scale, ACCENT, CHOSEN, MUTED, TEXT, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP};
use halcyon::util::wide;
use halcyon::win::*;
use std::cell::{Cell, RefCell};

const PANEL: u32 = 0x1C2026;
const EDGE: u32 = 0x343B45;
const PAD: f32 = 4.0;
const ROW: f32 = 32.0;
const SEP: f32 = 9.0;
const SIDE: f32 = 10.0;
const ARROW: f32 = 18.0;

#[derive(Clone)]
pub enum Entry {
    Item { id: usize, text: String, checked: bool, grayed: bool },
    Sep,
    Sub(String, Vec<Entry>),
    /// The items after it go in a column of their own.
    Column,
}

pub fn item(id: usize, text: impl Into<String>) -> Entry { Entry::Item { id, text: text.into(), checked: false, grayed: false } }
pub fn check(id: usize, text: impl Into<String>, on: bool) -> Entry { Entry::Item { id, text: text.into(), checked: on, grayed: false } }
pub fn gray(text: impl Into<String>) -> Entry { Entry::Item { id: 0, text: text.into(), checked: false, grayed: true } }

impl Entry {
    fn can_pick(&self) -> bool { matches!(self, Entry::Item { grayed: false, .. } | Entry::Sub(..)) }
}

struct Level {
    hwnd: H,
    entries: Vec<Entry>,
    /// Each entry's place in the window, in the app's units.
    rows: Vec<Rc>,
    size: (f32, f32),
    /// The window on the screen, in pixels.
    at: RECT,
    c: Canvas,
    hot: Option<usize>,
    /// The entry of the level before that opened this one.
    from: usize,
    own_edge: bool,
}

thread_local! {
    static LEVELS: RefCell<Vec<Level>> = const { RefCell::new(Vec::new()) };
    static CANCEL: Cell<bool> = const { Cell::new(false) };
}

/// Shows a menu under `under` (a place on the screen, in pixels; above it when there is no room below) and returns
/// the number of the item picked, or 0.
pub fn pick(owner: H, under: RECT, entries: Vec<Entry>) -> usize {
    if LEVELS.with(|l| !l.borrow().is_empty()) { return 0; }
    let root = open(owner, entries, under, false, 0);
    LEVELS.with(|l| l.borrow_mut().push(root));
    let first = LEVELS.with(|l| l.borrow()[0].hwnd);
    unsafe {
        ShowWindow(first, 4); // without taking the focus
        let fg = GetForegroundWindow();
        CANCEL.set(false);
        SetCapture(first);
        let (mut choice, mut armed) = (0, false);
        let mut m: MSG = std::mem::zeroed();
        loop {
            if CANCEL.get() || GetForegroundWindow() != fg { break; }
            if PeekMessageW(&mut m, 0, 0, 0, 1) == 0 {
                const ALL_INPUT: u32 = 0x4FF;
                const INPUT_AVAILABLE: u32 = 4;
                MsgWaitForMultipleObjectsEx(0, std::ptr::null(), 200, ALL_INPUT, INPUT_AVAILABLE);
                continue;
            }
            const QUIT: u32 = 0x12;
            match m.msg {
                QUIT => { PostQuitMessage(m.w as i32); break; }
                0x200 | 0xA0 => { if let Some((_, Some(_))) = hit(m.pt) { armed = true; } hover(owner, m.pt); }
                0x201 | 0x204 | 0x207 | 0xA1 | 0xA4 | 0xA7 => {
                    if hit(m.pt).is_none() { break; }
                    armed = true;
                }
                0x202 | 0x205 | 0xA2 | 0xA5 => {
                    if !armed { continue; }
                    if let Some((li, Some(ei))) = hit(m.pt) {
                        if let Some(id) = LEVELS.with(|l| match &l.borrow()[li].entries[ei] { Entry::Item { id, grayed: false, .. } => Some(*id), _ => None }) { choice = id; break; }
                    }
                }
                0x100 | 0x104 => {
                    let key = m.w as u32;
                    const ALT: u32 = 18;
                    const F10: u32 = 121;
                    match key {
                        VK_ESCAPE | ALT | F10 => { if depth() > 1 { close_after(depth() - 2); } else { break; } }
                        VK_LEFT => { if depth() > 1 { close_after(depth() - 2); } }
                        VK_UP | VK_DOWN => step(if key == VK_UP { -1 } else { 1 }),
                        VK_RIGHT | VK_RETURN | VK_SPACE => {
                            let li = depth() - 1;
                            let at = LEVELS.with(|l| { let l = l.borrow(); l[li].hot.map(|h| (h, matches!(l[li].entries[h], Entry::Sub(..)), match &l[li].entries[h] { Entry::Item { id, .. } => *id, _ => 0 })) });
                            match at {
                                Some((h, true, _)) => { open_sub(owner, li, h); step(1); }
                                Some((_, false, id)) if key != VK_RIGHT && id != 0 => { choice = id; break; }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
                0x101 | 0x102 | 0x105 | 0x106 | 0x20A | 0x20E => {}
                _ => { TranslateMessage(&m); DispatchMessageW(&m); }
            }
        }
        if GetCapture() == first { ReleaseCapture(); }
        close_after(0);
        let root = LEVELS.with(|l| l.borrow_mut().pop());
        if let Some(r) = root { DestroyWindow(r.hwnd); }
        choice
    }
}

fn depth() -> usize { LEVELS.with(|l| l.borrow().len()) }

/// The level and the entry under a point on the screen.
fn hit(p: POINT) -> Option<(usize, Option<usize>)> {
    LEVELS.with(|l| {
        let l = l.borrow();
        for (li, v) in l.iter().enumerate().rev() {
            if p.x < v.at.l || p.x >= v.at.r || p.y < v.at.t || p.y >= v.at.b { continue; }
            let s = v.c.scale;
            let (x, y) = ((p.x - v.at.l) as f32 / s, (p.y - v.at.t) as f32 / s);
            return Some((li, v.rows.iter().position(|r| r.has(x, y))));
        }
        None
    })
}

fn hover(owner: H, p: POINT) {
    let Some((li, Some(ei))) = hit(p) else { return };
    let (pickable, sub, open_from) = LEVELS.with(|l| {
        let l = l.borrow();
        (l[li].entries[ei].can_pick(), matches!(l[li].entries[ei], Entry::Sub(..)), l.get(li + 1).map(|n| n.from))
    });
    if !pickable { return; }
    set_hot(li, Some(ei));
    if open_from == Some(ei) { close_after(li + 1); return; }
    close_after(li);
    if sub { open_sub(owner, li, ei); }
}

fn set_hot(li: usize, hot: Option<usize>) {
    LEVELS.with(|l| {
        let mut l = l.borrow_mut();
        let v = &mut l[li];
        if v.hot != hot { v.hot = hot; draw(v); }
    });
}

/// Moves the lit item in the last level up or down, past lines and grayed items.
fn step(by: i32) {
    LEVELS.with(|l| {
        let mut l = l.borrow_mut();
        let v = l.last_mut().unwrap();
        let n = v.entries.len() as i32;
        let mut i = v.hot.map_or(if by > 0 { -1 } else { n }, |h| h as i32);
        for _ in 0..n {
            i = (i + by).rem_euclid(n);
            if v.entries[i as usize].can_pick() { v.hot = Some(i as usize); draw(v); return; }
        }
    });
}

/// Closes the levels after this one.
fn close_after(li: usize) {
    let gone: Vec<H> = LEVELS.with(|l| { let mut l = l.borrow_mut(); let n = l.len(); if n > li + 1 { l.drain(li + 1..).map(|v| v.hwnd).collect() } else { vec![] } });
    for h in gone { unsafe { DestroyWindow(h) }; }
}

fn open_sub(owner: H, li: usize, ei: usize) {
    if LEVELS.with(|l| l.borrow().get(li + 1).is_some_and(|n| n.from == ei)) { return; }
    close_after(li);
    let (entries, beside) = LEVELS.with(|l| {
        let l = l.borrow();
        let v = &l[li];
        let (s, r) = (v.c.scale, v.rows[ei]);
        let e = match &v.entries[ei] { Entry::Sub(_, e) => e.clone(), _ => vec![] };
        (e, RECT { l: v.at.l + (r.x * s) as i32, t: v.at.t + (r.y * s) as i32, r: v.at.l + (r.right() * s) as i32, b: v.at.t + (r.bottom() * s) as i32 })
    });
    if entries.is_empty() { return; }
    let level = open(owner, entries, beside, true, ei);
    let h = level.hwnd;
    LEVELS.with(|l| l.borrow_mut().push(level));
    unsafe { ShowWindow(h, 4) };
}

/// Makes a level's window, drawn and placed but not shown.
fn open(owner: H, entries: Vec<Entry>, anchor: RECT, beside: bool, from: usize) -> Level {
    let s = display_scale();
    let mut c = Canvas::new(s);
    let work = unsafe {
        let mut m = MONITORINFO { size: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        const NEAREST: u32 = 2;
        GetMonitorInfoW(MonitorFromPoint(POINT { x: (anchor.l + anchor.r) / 2, y: (anchor.t + anchor.b) / 2 }, NEAREST), &mut m);
        m.work
    };
    // Every column is as wide as the widest item, and no wider than half the screen.
    let tick = c.measure("✓ ", Font::Medium, None).0;
    let arrow = if entries.iter().any(|e| matches!(e, Entry::Sub(..))) { ARROW } else { 0.0 };
    let widest = entries.iter().map(|e| match e {
        // A shortcut after a tab goes at the right, with a gap before it.
        Entry::Item { text, checked, .. } => (match text.split_once('\t') {
            Some((name, keys)) => c.measure(name, Font::Medium, None).0 + 28.0 + c.measure(keys, Font::Medium, None).0,
            None => c.measure(text, Font::Medium, None).0,
        }) + if *checked { tick } else { 0.0 },
        Entry::Sub(text, _) => c.measure(text, Font::Medium, None).0,
        _ => 0.0,
    }).fold(0.0, f32::max);
    let min_w = if beside { 0.0 } else { (anchor.r - anchor.l) as f32 / s - 2.0 * PAD };
    let col = (widest + 2.0 * SIDE + arrow).max(min_w).max(120.0).min((work.r - work.l) as f32 / s / 2.0);
    let tallest = (work.b - work.t) as f32 / s - 2.0 * PAD;
    let (mut x, mut y, mut bottom) = (PAD, PAD, PAD);
    let mut rows = Vec::with_capacity(entries.len());
    for e in &entries {
        let h = match e { Entry::Sep => SEP, Entry::Column => 0.0, _ => ROW };
        if matches!(e, Entry::Column) || (y + h > tallest && y > PAD) { x += col; y = PAD; }
        rows.push(rc(x, y, col, h));
        y += h;
        bottom = bottom.max(y);
    }
    let size = (x + col + PAD, bottom + PAD);
    let (w, h) = ((size.0 * s).ceil() as i32, (size.1 * s).ceil() as i32);
    let gap = (2.0 * s) as i32;
    let (mut left, mut top);
    if beside {
        left = if anchor.r + gap + w <= work.r { anchor.r + gap } else { anchor.l - gap - w };
        top = anchor.t - (PAD * s) as i32;
    } else {
        left = anchor.l;
        top = if anchor.b + gap + h <= work.b || anchor.t - gap - h < work.t { anchor.b + gap } else { anchor.t - gap - h };
    }
    left = left.clamp(work.l, (work.r - w).max(work.l));
    top = top.clamp(work.t, (work.b - h).max(work.t));
    c.resize(w, h);
    let hwnd = unsafe {
        let class = wide("HalcyonControlMenu");
        let inst = GetModuleHandleW(std::ptr::null());
        const DROP_SHADOW: u32 = 0x20000;
        const ARROW_CURSOR: usize = 32512;
        RegisterClassW(&WNDCLASSW {
            style: DROP_SHADOW, proc: menu_proc, cls_extra: 0, wnd_extra: 0, instance: inst, icon: 0, cursor: LoadCursorW(0, ARROW_CURSOR as _),
            background: 0, menu: std::ptr::null(), name: class.as_ptr(),
        });
        const POPUP: u32 = 0x8000_0000;
        const TOOL: u32 = 0x80;
        const TOPMOST: u32 = 0x8;
        const NO_ACTIVATE: u32 = 0x0800_0000;
        CreateWindowExW(TOOL | TOPMOST | NO_ACTIVATE, class.as_ptr(), wide("").as_ptr(), POPUP, left, top, w, h, owner, 0, inst, std::ptr::null_mut())
    };
    // Windows 11 rounds the window and draws its edge; elsewhere the edge is drawn here.
    const CORNERS: u32 = 33;
    const EDGE_COLOR: u32 = 34;
    const ROUND: i32 = 2;
    let bgr = |c: u32| (c >> 16 & 255 | c & 0xFF00 | (c & 255) << 16) as i32;
    let own_edge = unsafe {
        DwmSetWindowAttribute(hwnd, CORNERS, &ROUND, 4) != 0 || DwmSetWindowAttribute(hwnd, EDGE_COLOR, &bgr(EDGE), 4) != 0
    };
    let mut v = Level { hwnd, entries, rows, size, at: RECT { l: left, t: top, r: left + w, b: top + h }, c, hot: None, from, own_edge };
    draw(&mut v);
    v
}

fn draw(v: &mut Level) {
    let c = &mut v.c;
    let all = rc(0.0, 0.0, v.size.0, v.size.1);
    c.fill(all, PANEL);
    if v.own_edge { c.outline(all, 0.0, 1.0, EDGE, 1.0); }
    for (i, (e, r)) in v.entries.iter().zip(&v.rows).enumerate() {
        match e {
            Entry::Sep => c.fill(rc(r.x + 6.0, r.y + (SEP / 2.0).floor(), r.w - 12.0, 1.0), EDGE),
            Entry::Column => {}
            Entry::Item { text, checked, grayed, .. } => {
                if v.hot == Some(i) { c.round(*r, 5.0, CHOSEN, 1.0); }
                let color = if *grayed { MUTED } else if *checked { ACCENT } else { TEXT };
                let (name, keys) = text.split_once('\t').unwrap_or((text.as_str(), ""));
                let t = if *checked { format!("✓ {name}") } else { name.to_string() };
                c.text(rc(r.x + SIDE, r.y, r.w - 2.0 * SIDE, r.h), &t, Font::Medium, color, Align::Left, false);
                if !keys.is_empty() { c.text(rc(r.x + SIDE, r.y, r.w - 2.0 * SIDE, r.h), keys, Font::Medium, MUTED, Align::Right, false); }
            }
            Entry::Sub(text, _) => {
                if v.hot == Some(i) { c.round(*r, 5.0, CHOSEN, 1.0); }
                c.text(rc(r.x + SIDE, r.y, r.w - 2.0 * SIDE - ARROW, r.h), text, Font::Medium, TEXT, Align::Left, false);
                c.text(rc(r.right() - SIDE - ARROW, r.y, ARROW, r.h), "›", Font::Medium, MUTED, Align::Right, false);
            }
        }
    }
    unsafe { InvalidateRect(v.hwnd, std::ptr::null(), 0) };
}

unsafe extern "system" fn menu_proc(h: H, msg: u32, w: usize, l: isize) -> isize {
    const PAINT: u32 = 0xF;
    const ERASE: u32 = 0x14;
    const MOUSE_ACTIVATE: u32 = 0x21;
    const CAPTURE_CHANGED: u32 = 0x215;
    match msg {
        PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            LEVELS.with(|v| if let Ok(v) = v.try_borrow() { if let Some(v) = v.iter().find(|v| v.hwnd == h) { v.c.show(dc, ps.rc); } });
            EndPaint(h, &ps);
            0
        }
        ERASE => 1,
        MOUSE_ACTIVATE => 3, // do not take the focus
        CAPTURE_CHANGED => {
            let to = l as H;
            if !LEVELS.with(|v| v.try_borrow().is_ok_and(|v| v.iter().any(|v| v.hwnd == to))) { CANCEL.set(true); }
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
