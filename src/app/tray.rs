//! The small panel a click on the tray icon opens: temperatures, speeds, the profile, the preset and
//! the screen's switch. Its window exists only while it is open, and closes when anything else is clicked.

use crate::{ask, perform, with_app, Act, App};
use halcyon::paint::{rc, Align, Font, Rc};
use halcyon::ui::*;
use halcyon::util::{degrees, wide};
use halcyon::win::*;

const WIDTH: f32 = 340.0;
const BACKGROUND: u32 = 0x121519;
const INSET: u32 = 0x181C21;

const PROFILE: u32 = 10;
const PRESET: u32 = 30;
const LCD: u32 = 40;
const OPEN: u32 = 41;
const QUIT: u32 = 42;

const CLOSE: u32 = WM_APP + 30;

pub struct Panel { pub hwnd: H, ui: Ui, live: Rc, tracking: bool }

/// Makes the panel's window above the tray. Not yet visible.
pub fn open(a: &mut App) {
    let s = display_scale();
    let mut ui = Ui::new(s);
    ui.c.resize((WIDTH * s).round() as i32, 1);
    let hwnd = unsafe {
        let class = wide("HalcyonControlPanel");
        let inst = GetModuleHandleW(std::ptr::null());
        const DROP_SHADOW: u32 = 0x20000;
        RegisterClassW(&WNDCLASSW { style: DROP_SHADOW, proc: panel_proc, cls_extra: 0, wnd_extra: 0, instance: inst, icon: 0, cursor: 0, background: 0, menu: std::ptr::null(), name: class.as_ptr() });
        const POPUP: u32 = 0x8000_0000;
        const TOOL: u32 = 0x80;
        const TOPMOST: u32 = 8;
        CreateWindowExW(TOOL | TOPMOST, class.as_ptr(), wide("Halcyon Control").as_ptr(), POPUP, 0, 0, 1, 1, 0, 0, inst, std::ptr::null_mut())
    };
    if hwnd == 0 { return; }
    a.panel_window = Some(Panel { hwnd, ui, live: Rc::default(), tracking: false });
    // A pass that draws nothing tells how tall it is.
    let (_, height) = pass(a, Ev::Move, Rc::default());
    let Some(p) = a.panel_window.as_mut() else { return };
    let (w, h) = ((WIDTH * s).round() as i32, (height * s).round() as i32);
    p.ui.c.resize(w, h);
    unsafe {
        let mut at = POINT::default();
        GetCursorPos(&mut at);
        let mut m = MONITORINFO { size: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        const NEAREST: u32 = 2;
        GetMonitorInfoW(MonitorFromPoint(at, NEAREST), &mut m);
        let (work, gap) = (m.work, (10.0 * s) as i32);
        let x = (at.x - w / 2).clamp(work.l + gap, (work.r - w - gap).max(work.l + gap));
        let y = if at.y > (work.t + work.b) / 2 { (work.b - h - gap).max(work.t) } else { work.t + gap };
        const NO_ACTIVATE: u32 = 0x10;
        SetWindowPos(hwnd, 0, x, y, w, h, NO_ACTIVATE | 4);
        const CORNERS: u32 = 33;
        const EDGE_COLOR: u32 = 34;
        DwmSetWindowAttribute(hwnd, CORNERS, &2, 4);
        DwmSetWindowAttribute(hwnd, EDGE_COLOR, &0x362F2A, 4);
    }
}

/// Draws the readings again.
pub fn refresh(a: &App) { if let Some(p) = &a.panel_window { unsafe { InvalidateRect(p.hwnd, &p.ui.c.to_px(p.live), 0) }; } }
pub fn redraw(a: &App) { if let Some(p) = &a.panel_window { unsafe { InvalidateRect(p.hwnd, std::ptr::null(), 0) }; } }

/// Handles one event or draws. Gives what to do and the lower end.
fn pass(a: &mut App, ev: Ev, dirty: Rc) -> (Act, f32) {
    let Some(mut p) = a.panel_window.take() else { return (Act::None, 0.0) };
    let u = &mut p.ui;
    u.begin(ev, dirty);
    let mut act = Act::None;
    let (width, height) = u.size();
    if ev == Ev::Draw { u.c.fill(rc(0.0, 0.0, width, height), BACKGROUND); }
    let (x, iw) = (18.0, WIDTH - 36.0);
    let mut y = 16.0;

    u.label(rc(x, y, 160.0, 22.0), "Halcyon Control", Font::Bold, TEXT, Align::Left);
    let (text, dot) = crate::window::connected_line(a);
    let tw = u.c.measure(&text, Font::Fine, None).0 + 2.0;
    u.label(rc(x + iw - tw, y, tw, 22.0), &text, Font::Fine, MUTED, Align::Left);
    if u.draws(rc(x + iw - tw - 14.0, y, 10.0, 22.0)) { u.c.disc(x + iw - tw - 10.0, y + 11.5, 3.5, dot); }
    y += 36.0;

    let cooler = a.has_cooler();
    let live_top = y;
    let show = |t: Option<f64>| t.map_or("--".to_string(), |t| format!("{:.0}°", degrees(t)));
    let mut temps = vec![("CPU", show(a.cpu_now.temp), TEXT), ("GPU", show(a.gpu_now.as_ref().and_then(|g| g.temperature)), TEXT)];
    if cooler { temps.push(("Liquid", show(a.status.map(|s| s.liquid)), ACCENT)); }
    let n = temps.len() as f32;
    let tile = (iw - 8.0 * (n - 1.0)) / n;
    for (i, (name, value, color)) in temps.iter().enumerate() {
        let r = rc(x + i as f32 * (tile + 8.0), y, tile, 68.0);
        if u.draws(r) {
            u.c.round(r, 10.0, BORDER, 1.0);
            u.c.round(r.grow(-1.0), 9.0, INSET, 1.0);
            u.c.text(rc(r.x, r.y + 10.0, r.w, 16.0), name, Font::Small, MUTED, Align::Center, false);
            u.c.text(rc(r.x, r.y + 28.0, r.w, 30.0), value, Font::Mid, *color, Align::Center, false);
        }
    }
    y += 68.0 + 12.0;
    if cooler {
        let rpm = |v: Option<i32>| v.map_or("--".to_string(), |v| v.to_string());
        u.label(rc(x + 2.0, y, iw / 2.0, 18.0), &format!("Pump {} rpm", rpm(a.status.map(|s| s.pump_rpm))), Font::Normal, MUTED, Align::Left);
        u.label(rc(x + iw / 2.0, y, iw / 2.0 - 2.0, 18.0), &format!("Fans {} rpm", rpm(a.status.map(|s| s.fan_rpm))), Font::Normal, MUTED, Align::Right);
        y += 18.0 + 14.0;
    }
    p.live = rc(x, live_top, iw, y - live_top);

    if !a.settings.profiles.is_empty() {
        u.label(rc(x, y, iw, 16.0), "Profile", Font::Fine, MUTED, Align::Left);
        y += 22.0;
        let names: Vec<&str> = a.settings.profiles.iter().map(|p| p.name.as_str()).collect();
        for (row, three) in names.chunks(3).enumerate() {
            let on = three.iter().position(|n| *n == a.settings.profile);
            // The last row keeps the width of the others.
            let w = if names.len() > 3 { (iw - 6.0) / 3.0 * three.len() as f32 + 6.0 } else { iw };
            if let Some(i) = u.segments_in(PROFILE + row as u32 * 3, rc(x, y, w, 40.0), three, on) { act = Act::UseProfile(row * 3 + i); }
            y += 44.0;
        }
        y += 10.0;
    }
    if cooler {
        u.label(rc(x, y, iw, 16.0), "Cooling", Font::Fine, MUTED, Align::Left);
        y += 22.0;
        let now = a.preset().filter(|i| *i < 3);
        if let Some(i) = u.segments_in(PRESET, rc(x, y, iw, 40.0), &crate::window::PRESETS[..3], now) { a.choose_preset(i); }
        y += 54.0;
    }
    let mut on = !a.settings.screen_off;
    let r = rc(x + 2.0, y, iw - 4.0, 30.0);
    if u.switch(LCD, r, "LCD Screen On", &mut on) { a.set_screen_on(on); }
    y += 30.0 + 18.0;
    if u.button(OPEN, rc(x, y, iw - 52.0, 40.0), "Open Halcyon Control", Some(PRIMARY)) { act = Act::OpenWindow; }
    let q = rc(x + iw - 44.0, y, 44.0, 40.0);
    if u.quiet_button(QUIT, q, "") { act = Act::Quit; }
    u.icon(Icon::Power, rc(q.x + 14.0, q.y + 12.0, 16.0, 16.0), 0xC9CFD5);
    y += 40.0 + 18.0;

    if u.end() { unsafe { InvalidateRect(p.hwnd, std::ptr::null(), 0) }; }
    if ev == Ev::Key(VK_ESCAPE) { act = Act::ClosePanel; }
    a.panel_window = Some(p);
    (act, y)
}

unsafe extern "system" fn panel_proc(h: H, msg: u32, wp: usize, l: isize) -> isize {
    const ACTIVATE: u32 = 6;
    let event = |ev: Ev, at: Option<isize>| {
        let act = ask(|a| {
            if let (Some(p), Some(l)) = (&mut a.panel_window, at) { p.ui.mouse = mouse_at(l, p.ui.c.scale); }
            pass(a, ev, Rc::default()).0
        });
        perform(act);
    };
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            with_app(|a| {
                let Some(s) = a.panel_window.as_ref().map(|p| p.ui.c.scale) else { return Act::None };
                let r = ps.rc;
                pass(a, Ev::Draw, rc(r.l as f32 / s, r.t as f32 / s, (r.r - r.l) as f32 / s, (r.b - r.t) as f32 / s));
                if let Some(p) = &a.panel_window { p.ui.c.show(dc, r); }
                Act::None
            });
            EndPaint(h, &ps);
        }
        WM_ERASEBKGND => return 1,
        // Something else was clicked. Posted, as this can come while the app's data is in use.
        ACTIVATE if wp & 0xFFFF == 0 => { PostMessageW(h, CLOSE, 0, 0); }
        CLOSE | WM_CLOSE => perform(Act::ClosePanel),
        WM_MOUSEMOVE => {
            with_app(|a| {
                if let Some(p) = a.panel_window.as_mut().filter(|p| !p.tracking) {
                    p.tracking = true;
                    TrackMouseEvent(&mut TRACKMOUSEEVENT { size: 24, flags: 2, hwnd: h, hover: 0 });
                }
                Act::None
            });
            event(Ev::Move, Some(l));
        }
        WM_MOUSELEAVE => {
            with_app(|a| { if let Some(p) = &mut a.panel_window { p.tracking = false; if p.ui.active == 0 { p.ui.mouse = (-1.0, -1.0); } } Act::None });
            event(Ev::Move, None);
        }
        WM_LBUTTONDOWN => { SetCapture(h); event(Ev::Down, Some(l)); }
        WM_LBUTTONUP => { ReleaseCapture(); event(Ev::Up, Some(l)); }
        WM_KEYDOWN => event(Ev::Key(wp as u32), None),
        WM_SETCURSOR if l as u16 == 1 => with_app(|a| { if let Some(p) = &a.panel_window { SetCursor(LoadCursorW(0, p.ui.cursor as usize as *const u16)); } Act::None }),
        _ => return DefWindowProcW(h, msg, wp, l),
    }
    0
}
