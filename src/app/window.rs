//! The main window.

use crate::{ask, perform, with_app, Act, App, Preview};
use kraken::curve::{self, Channel, Editor, Speed, SpeedMode, TempSource};
use kraken::device::LcdKind;
use kraken::light::{self, Light, Mode, Pace};
use kraken::paint::{rc, Align, Font, Rc};
use kraken::settings::NightMode;
use kraken::ui::*;
use kraken::util::{autostart, narrow, wide};
use kraken::win::*;
use kraken::worker::Link;

// Numbers of the controls. Rows of options use the numbers after theirs too.
const CHOOSE: u32 = 1;
const AREA: u32 = 2;
const MENU: u32 = 3;
const SAVED: u32 = 5;
const RATE: u32 = 90;
const WEB: u32 = 4;
const FILL: u32 = 10;
const TURN: u32 = 15;
const BRIGHT: u32 = 20;
const PUMP: u32 = 100;
const FAN: u32 = 200;
const FAN_ON: u32 = 250;
const TOGETHER: u32 = 300;
const TEST: u32 = 301;
const RING_LIGHT: u32 = 400;
const FAN_LIGHT: u32 = 500;
const AUTOSTART: u32 = 601;
const KEEP: u32 = 602;
const TRAY: u32 = 603;
const REPORT: u32 = 604;
const QUIT: u32 = 605;
const PROFILE: u32 = 606;
const RULES: u32 = 607;
const NIGHT: u32 = 610;
const FROM: u32 = 615;
const TO: u32 = 616;
const IDLE: u32 = 620;
const UPDATES: u32 = 625;
const OVERLAY: u32 = 630;
const GET_UPDATE: u32 = 910;
const NAV: u32 = 920;
const SKIP_UPDATE: u32 = 911;
const FIXED: u32 = 900; // from here on outside the scrolling part
const BAR: u32 = 900;

const ANIMATION: usize = 1;
const CAM_CHECK: usize = 2;
const COPIED: usize = 3;
/// Sent at each refresh of the screen while something glides.
const FRAME: u32 = WM_APP + 20;

const PICTURE: f32 = 244.0;
/// The LT360 Vision's preview, in the screen's shape of 854 by 480.
const WIDE: (f32, f32) = (282.0, 158.5);
const RING_BACK: u32 = 0x07080A;

/// The pages of the window, picked at its top.
#[derive(Clone, Copy, PartialEq)]
pub enum Page { Home, Devices, Settings }
const PAGES: [Page; 3] = [Page::Home, Page::Devices, Page::Settings];

pub struct Win {
    pub hwnd: H,
    pub page: Page,
    pub ui: Ui,
    pub cam: bool,
    /// NZXT devices seen when the cooler was not found.
    pub products: Vec<String>,
    /// Places that show readings.
    pub live: Vec<Rc>,
    scroll: f32,
    /// Where the wheel asked the scrolling part to go; `scroll` glides there.
    scroll_to: f32,
    /// What is gliding and has to be drawn again at the next frame.
    gliding: Option<Rc>,
    /// A page just picked, fading in from a picture of it: it costs a blend a frame, not a drawing.
    fade: Option<Fade>,
    fade_soon: bool,
    last_frame: std::time::Instant,
    /// Height of everything in the scrolling part, and the part itself.
    content: f32,
    view: Rc,
    bar_grab: f32,
    editors: [Editor; 2],
    preview: Preview,
    frame: usize,
    picture_at: (f32, f32),
    /// The preview shows the LT360 Vision's wide screen.
    pub wide: bool,
    report_label: &'static str,
    test_note: &'static str,
    pub autostart: bool,
    /// Readings are drawn over the preview, as over the screen.
    pub overlay: bool,
    /// Where the button of the apps menu is, for the menu that follows it.
    rules_at: RECT,
    icons: [H; 3],
    tracking: bool,
}

impl Drop for Win { fn drop(&mut self) { for i in self.icons { if i != 0 { unsafe { DestroyIcon(i) }; } } } }

impl Win {
    pub fn new(place: Option<RECT>) -> Win {
        const ORDINARY: u32 = 0x00CF0000;
        let hwnd = create_window("KrakenControlWindow", "Kraken Control", window_proc, ORDINARY, (984.0, 801.0), 0);
        let s = display_scale();
        let icons = unsafe { [app_icon(GetSystemMetrics(49)), app_icon(GetSystemMetrics(11)), app_icon((30.0 * s) as i32)] };
        unsafe {
            for (i, icon) in icons[..2].iter().enumerate() { SendMessageW(hwnd, WM_SETICON, i, *icon); }
            if let Some(p) = place { SetWindowPos(hwnd, 0, p.l, p.t, p.r - p.l, p.b - p.t, 0x14); }
            DragAcceptFiles(hwnd, 1);
            SetTimer(hwnd, CAM_CHECK, 5000, 0);
        }
        let mut ui = Ui::new(s);
        ui.smooth = true;
        let mut r = RECT::default();
        unsafe { GetClientRect(hwnd, &mut r) };
        ui.c.resize(r.r, r.b);
        Win {
            hwnd, page: Page::Home, ui, cam: false, products: vec![], live: vec![], scroll: 0.0, scroll_to: 0.0, gliding: None, fade: None, fade_soon: false, last_frame: std::time::Instant::now(), content: 0.0, view: Rc::default(), bar_grab: 0.0,
            editors: [Editor::new(curve::MIN_PUMP), Editor::new(0)], preview: Preview::default(), frame: 0, picture_at: (0.0, 0.0), wide: false,
            report_label: "Copy Diagnostic Report", test_note: "", autostart: false, overlay: false, rules_at: RECT::default(), icons, tracking: false,
        }
    }

    /// Size of preview frames in display pixels.
    pub fn preview_dims(&self) -> (usize, usize) {
        let s = self.ui.c.scale;
        if self.wide { ((WIDE.0 * s).round() as usize, (WIDE.1 * s).round() as usize) } else { let n = (PICTURE * s).round() as usize; (n, n) }
    }

    fn picture_rect(&self) -> Rc { let (w, h) = if self.wide { WIDE } else { (PICTURE, PICTURE) }; rc(self.picture_at.0, self.picture_at.1, w, h) }

    pub fn set_preview(&mut self, p: Preview) {
        self.preview = p;
        self.frame = 0;
        unsafe { if self.preview.frames.len() > 1 { SetTimer(self.hwnd, ANIMATION, self.preview.delays[0] * 10, 0); } else { KillTimer(self.hwnd, ANIMATION); } }
    }

    pub fn has_no_picture(&self) -> bool { self.preview.frames.is_empty() }

    pub fn rules_button(&self) -> RECT { self.rules_at }

    /// Draws only the next picture of a GIF.
    fn next_frame(&mut self) {
        if self.preview.frames.len() < 2 { return; }
        self.frame = (self.frame + 1) % self.preview.frames.len();
        unsafe { SetTimer(self.hwnd, ANIMATION, self.preview.delays[self.frame] * 10, 0) };
        self.draw_picture_now();
    }

    /// Draws only the picture, at once.
    pub fn draw_picture_now(&mut self) {
        // Only Home shows the screen; the other pages must not get it painted over them.
        if self.page != Page::Home || self.fade.is_some() || self.preview.frames.is_empty() || unsafe { IsIconic(self.hwnd) } != 0 { return; }
        let r = self.picture_rect().and(&self.view);
        if r.h <= 0.0 { return; }
        self.ui.c.set_clip(Some(r));
        self.draw_picture();
        unsafe {
            let dc = GetDC(self.hwnd);
            self.ui.c.show(dc, self.ui.c.to_px(r));
            ReleaseDC(self.hwnd, dc);
        }
    }

    fn draw_picture(&mut self) {
        let (p, at) = (&self.preview, self.picture_at);
        let (w, h) = self.preview_dims();
        let f = &p.frames[self.frame];
        // A preview made for the other screen, until the new one is ready.
        if (p.height != 0) != self.wide || p.size != w || f.len() != w * h { return; }
        if self.wide { self.ui.c.rect_picture(at.0, at.1, w, h, f) } else {
            self.ui.c.round_picture(at.0, at.1, p.size, f, RING_BACK);
            // The overlay goes to the Kraken's round screen only.
            if self.overlay { crate::overlay::draw(&mut self.ui.c, at.0, at.1, PICTURE); }
        }
    }

    pub fn say_copied(&mut self, ok: bool) {
        self.report_label = if ok { "Copied" } else { "The clipboard is busy, try again" };
        unsafe { SetTimer(self.hwnd, COPIED, 2500, 0); InvalidateRect(self.hwnd, std::ptr::null(), 0); }
    }
}

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
static RUN: AtomicBool = AtomicBool::new(false);
static POSTED: AtomicBool = AtomicBool::new(false);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static PACER: std::sync::OnceLock<std::thread::Thread> = std::sync::OnceLock::new();

/// Frames come at the screen's own refresh, from a thread that waits for it, rather than from a timer,
/// which comes only every 15.6 ms and unevenly. The thread sleeps while nothing glides.
fn pace(hwnd: H, on: bool) {
    if RUN.load(Ordering::Acquire) == on { return; }
    TARGET.store(hwnd as isize, Ordering::Release);
    RUN.store(on, Ordering::Release);
    if !on { return; }
    let t = PACER.get_or_init(|| std::thread::spawn(|| loop {
        if !RUN.load(Ordering::Acquire) { std::thread::park(); continue; }
        let t0 = std::time::Instant::now();
        // Waits for the next refresh. Without desktop composition it returns at once, so wait a frame's time.
        let ok = unsafe { DwmFlush() } >= 0;
        if !ok || t0.elapsed().as_millis() < 2 { std::thread::sleep(std::time::Duration::from_millis(7)); }
        if !POSTED.swap(true, Ordering::AcqRel) { unsafe { PostMessageW(TARGET.load(Ordering::Acquire) as H, FRAME, 0, 0) }; }
    }).thread().clone());
    t.unpark();
}

struct Fade { start: std::time::Instant, px: Vec<u32>, at: RECT }

impl Fade {
    const TIME: f32 = 0.22;
    fn done(&self) -> bool { self.start.elapsed().as_secs_f32() >= Self::TIME }
    /// How far it has faded in, and how many pixels lower it still is.
    fn level(&self, scale: f32) -> (f32, i32) {
        let t = (self.start.elapsed().as_secs_f32() / Self::TIME).min(1.0);
        let e = 1.0 - (1.0 - t).powi(3);
        (e, ((1.0 - e) * 12.0 * scale).round() as i32)
    }
}

/// One refresh of the screen while something moves.
fn frame(a: &mut App) {
    let Some(w) = a.win.as_mut() else { return };
    let now = std::time::Instant::now();
    let dt = now.duration_since(w.last_frame).as_secs_f32().min(1.0 / 20.0);
    w.last_frame = now;
    let (s, view, hwnd) = (w.ui.c.scale, w.view, w.hwnd);
    let vp = w.ui.c.to_px(view);
    let mut strips = vec![];
    if let Some(f) = &w.fade {
        if f.done() {
            w.fade = None;
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        } else {
            let (k, dy) = f.level(s);
            w.ui.c.fade_in(f.at, &f.px, dy, BACK, k, vp);
            strips.push(None);
        }
    } else if w.scroll != w.scroll_to {
        // Moves what is already drawn and draws only the rows that come in.
        let gap = (w.scroll_to - w.scroll) * s;
        let mut dy = (gap * (1.0 - (-dt * 16.0).exp())).round() as i32;
        if gap.abs() < 1.5 { dy = gap.round() as i32; }
        if dy == 0 && gap.abs() >= 0.5 { dy = gap.signum() as i32; }
        if dy == 0 { w.scroll_to = w.scroll; } else {
            w.scroll += dy as f32 / s;
            if (w.scroll_to - w.scroll).abs() * s < 0.5 { w.scroll_to = w.scroll; }
            w.ui.c.shift_rows(vp, dy);
            let n = dy.unsigned_abs() as f32 / s + 2.0;
            strips.push(Some(if dy > 0 { rc(view.x, view.bottom() - n, view.w, n) } else { rc(view.x, view.y, view.w, n) }));
            strips.push(Some(rc(view.right() - 18.0, view.y, 18.0, view.h)));
        }
    }
    let gliding = w.gliding;
    for r in strips.iter().flatten() { pass(a, Ev::Draw, r.and(&view)); }
    let Some(w) = a.win.as_ref() else { return };
    unsafe {
        if !strips.is_empty() { let dc = GetDC(hwnd); w.ui.c.show(dc, vp); ReleaseDC(hwnd, dc); }
        if let Some(g) = gliding { InvalidateRect(hwnd, &w.ui.c.to_px(g.grow(2.0)), 0); }
    }
    // Nothing left to move: let the next drawing decide whether to stop.
    if w.fade.is_none() && w.scroll == w.scroll_to && gliding.is_none() { pace(hwnd, false); }
}

/// Draws a part of the window at once.
pub fn draw_now(a: &mut App, r: Rc) {
    let Some(r) = a.win.as_ref().map(|w| r.and(&w.view)).filter(|r| r.w > 0.0 && r.h > 0.0) else { return };
    pass(a, Ev::Draw, r);
    let Some(w) = &a.win else { return };
    unsafe {
        let dc = GetDC(w.hwnd);
        w.ui.c.show(dc, w.ui.c.to_px(r));
        ReleaseDC(w.hwnd, dc);
    }
}

/// Handles one event or draws, over all controls.
fn pass(a: &mut App, ev: Ev, dirty: Rc) -> Act {
    let Some(mut w) = a.win.take() else { return Act::None };
    w.ui.begin(ev, dirty);
    let mut act = Act::None;
    let (width, height) = w.ui.size();
    if ev == Ev::Draw { w.ui.c.fill(rc(0.0, 0.0, width, height), BACK); }

    // ---- header and footer ----
    let deep = a.deep_link == Link::Connected;
    let (text, dot) = match a.link {
        Link::Connected if a.demo && deep => ("Demo mode, simulated coolers", LIVE),
        Link::Connected if a.demo => ("Demo mode, simulated cooler", LIVE),
        Link::Connected if deep => ("Kraken Elite V2 and LT360 Vision connected", 0x5CCB8A),
        _ if deep && a.demo => ("Demo mode, simulated LT360 Vision", LIVE),
        _ if deep => ("LT360 Vision connected, screen only", 0x5CCB8A),
        Link::Connected => ("Kraken Elite V2 connected", 0x5CCB8A),
        Link::NotFound => ("Cooler not found", 0xE5705F),
        Link::Failed => ("Connection problem", 0xE5705F),
        Link::Searching => ("Looking for the cooler", MUTED),
    };
    let u = &mut w.ui;
    if u.draws(rc(0.0, 0.0, width, 62.0)) {
        if w.icons[2] != 0 { u.c.icon(w.icons[2], rc(24.0, 18.0, 30.0, 30.0)); }
        u.c.text(rc(65.0, 18.0, 300.0, 30.0), "Kraken Control", Font::Title, TEXT, Align::Left, false);
    }
    let nav_x = 65.0 + u.c.measure("Kraken Control", Font::Title, None).0 + 28.0;
    if let Some(i) = u.segments(NAV, nav_x, 17.0, &["Home", "Devices", "Settings"], PAGES.iter().position(|p| *p == w.page)).0 {
        w.page = PAGES[i];
        (w.scroll, w.scroll_to) = (0.0, 0.0);
        (w.fade, w.fade_soon) = (None, true);
        u.used = true;
    }
    if u.draws(rc(0.0, 0.0, width, 62.0)) {
        let tw = u.c.measure(text, Font::Normal, None).0;
        let pill = rc(width - 24.0 - tw - 40.0, 17.0, tw + 40.0, 33.0);
        u.c.round(pill, 16.5, BORDER, 1.0);
        u.c.round(pill.grow(-1.0), 15.5, CARD, 1.0);
        u.c.text(rc(pill.x + 26.0, 18.0, tw + 2.0, 30.0), text, Font::Normal, SOFT, Align::Left, false);
        u.c.disc(pill.x + 15.0, 33.5, 7.0, dot);
        u.c.disc(pill.x + 15.0, 33.5, 7.0, CARD);
        u.c.round(rc(pill.x + 8.0, 26.5, 14.0, 14.0), 7.0, dot, 0.25);
        u.c.disc(pill.x + 15.0, 33.5, 4.0, dot);
    }
    let mut top = 62.0;
    let mut banner = match a.link {
        _ if a.deep_only() => "The LT360 Vision's pump, fans and lights run from the motherboard, so set them in the BIOS or the motherboard's app. Here you can set its screen. Pump, Fans and Lighting are greyed out because they are for a Kraken Elite V2.".to_string(),
        Link::NotFound if w.products.is_empty() => "Windows does not see any NZXT device on this PC. Check that this is the PC with the Kraken and that its USB cable is plugged into the motherboard.".to_string(),
        Link::NotFound => format!("Found NZXT device {}, but not the Kraken Elite V2 (1e71:3012). Please copy the diagnostic report below and send it.", w.products.iter().map(|p| format!("1e71:{p}")).collect::<Vec<_>>().join(", ")),
        Link::Failed => format!("{} Trying again every few seconds.", a.link_detail),
        _ => String::new(),
    };
    if a.deep_link == Link::Failed { banner = format!("{}{}LT360 Vision: {}", banner, if banner.is_empty() { "" } else { "\n" }, a.deep_detail); }
    if w.cam { banner = format!("NZXT CAM is running and will fight this app for the cooler. Quit it from its tray icon and turn off its Start with Windows option.{}{banner}", if banner.is_empty() { "" } else { "\n" }); }
    if !banner.is_empty() {
        let h = u.c.measure(&banner, Font::Normal, Some(width - 76.0)).1 + 20.0;
        let r = rc(24.0, top, width - 48.0, h);
        if u.draws(r) { u.c.round(r, 8.0, 0x3A2A17, 1.0); u.c.text(rc(38.0, top + 10.0, width - 76.0, h), &banner, Font::Normal, WARN, Align::Left, true); }
        top += h + 14.0;
    }
    if let Some(tag) = a.update.clone() {
        let r = rc(24.0, top, width - 48.0, 46.0);
        if u.draws(r) {
            u.c.round(r, 8.0, 0x12313A, 1.0);
            u.c.text(rc(38.0, top, width - 300.0, 46.0), &format!("Kraken Control {} is out.", tag.trim_start_matches('v')), Font::Normal, TEXT, Align::Left, false);
        }
        if u.button(GET_UPDATE, rc(r.right() - 214.0, top + 6.0, 110.0, 34.0), "Download", Some(PRIMARY)) { act = Act::GetUpdate; }
        if u.button(SKIP_UPDATE, rc(r.right() - 96.0, top + 6.0, 86.0, 34.0), "Not Now", Some(RAISED)) { act = Act::SkipUpdate; }
        top += 46.0 + 14.0;
    }

    let y = height;

    // ---- the scrolling part ----
    let view = rc(0.0, top, width, (y - top).max(0.0));
    w.view = view;
    let most = (w.content - view.h).max(0.0);
    if let Ev::Wheel(d) = ev { if u.over(view) { w.scroll_to = w.scroll_to.clamp(0.0, most) - d * 90.0; } }
    match u.key() { Some(VK_PRIOR) if u.focus == 0 => w.scroll_to -= view.h * 0.8, Some(VK_NEXT) if u.focus == 0 => w.scroll_to += view.h * 0.8, _ => {} }
    if most > 0.0 {
        let track = rc(width - 14.0, top, 8.0, view.h);
        let th = (view.h * view.h / w.content).max(30.0);
        let space = view.h - th;
        let thumb = rc(track.x, top + w.scroll.clamp(0.0, most) / most * space, 8.0, th);
        u.grab(BAR, track.grow(3.0), Cursor::Arrow);
        if u.active == BAR && matches!(ev, Ev::Down | Ev::Double) { w.bar_grab = if u.over(thumb.grow(3.0)) { u.mouse.1 - thumb.y } else { th / 2.0 }; }
        if u.active == BAR && matches!(ev, Ev::Down | Ev::Double | Ev::Move) {
            w.scroll = ((u.mouse.1 - w.bar_grab - top) / space.max(1.0) * most).clamp(0.0, most);
            w.scroll_to = w.scroll;
        }
        if u.draws(track) { let t = rc(thumb.x + 1.0, thumb.y, 6.0, th); u.c.round(t, 3.0, if u.hot == BAR || u.active == BAR { MUTED } else { CHOSEN }, 1.0); }
    }
    w.scroll_to = w.scroll_to.clamp(0.0, most);
    w.scroll = w.scroll.clamp(0.0, most);
    let origin = top - w.scroll;
    w.ui.set_view(view);
    w.live.clear();
    w.overlay = a.overlay_wanted();
    let bottom = match w.page {
        Page::Home => home_page(a, &mut w, &mut act, origin, width),
        Page::Devices => devices_page(a, &mut w, origin, width),
        Page::Settings => settings_page(a, &mut w, &mut act, origin, width),
    };
    w.content = bottom - origin;
    if ev == Ev::Draw {
        let vp = w.ui.c.to_px(view);
        if w.fade_soon && dirty.holds(&view) {
            w.fade_soon = false;
            w.fade = Some(Fade { start: std::time::Instant::now(), px: w.ui.c.copy_out(vp), at: vp });
        }
        if let Some(f) = &w.fade { let (k, dy) = f.level(w.ui.c.scale); w.ui.c.fade_in(f.at, &f.px, dy, BACK, k, w.ui.c.to_px(dirty)); }
    }

    // The wheel only sets where to scroll to; the frames that follow draw it.
    let redraw = w.ui.end() && !matches!(ev, Ev::Wheel(_));
    if ev == Ev::Draw {
        // Keep drawing what glides, frame by frame; stop once a drawing of all of it finds it still.
        let covered = w.gliding.is_none_or(|g| dirty.holds(&g));
        let now = if w.ui.moving_all { rc(0.0, 0.0, width, height) } else { w.ui.moving_area };
        if w.ui.moving { w.gliding = Some(match w.gliding { Some(g) if !covered => g.or(&now), _ => now }); }
        else if covered { w.gliding = None; }
    }
    if ev == Ev::Draw || w.scroll != w.scroll_to || w.fade_soon {
        let busy = w.fade.is_some() || w.fade_soon || w.scroll != w.scroll_to;
        if w.gliding.is_some() || busy { if !RUN.load(Ordering::Acquire) { w.last_frame = std::time::Instant::now(); } pace(w.hwnd, true); } else { pace(w.hwnd, false); }
    }
    if ev == Ev::Key(VK_TAB) && w.ui.focus < FIXED {
        // Bring the control into view.
        if let Some(r) = w.ui.focus_place() {
            if r.y < view.y + 8.0 { w.scroll_to -= view.y + 8.0 - r.y; }
            if r.bottom() > view.bottom() - 8.0 { w.scroll_to += r.bottom() - view.bottom() + 8.0; }
        }
    }
    if redraw {
        match w.ui.redraw_area {
            Some(r) if ev == Ev::Move => unsafe { InvalidateRect(w.hwnd, &w.ui.c.to_px(r), 0); },
            _ => unsafe { InvalidateRect(w.hwnd, std::ptr::null(), 0); },
        }
    }
    a.win = Some(w);
    act
}

/// The cooler's screen, profiles, readings, pump, fans and lighting. Returns the lower end.
fn home_page(a: &mut App, w: &mut Win, act: &mut Act, origin: f32, width: f32) -> f32 {
    let (connected, deep) = (a.link == Link::Connected, a.deep_link == Link::Connected);
    let left = screen_card(a, w, act, rc(24.0, origin, 330.0, 0.0));
    let left = profiles_card(a, w, act, rc(24.0, left + 16.0, 330.0, 0.0)) + 12.0;

    let (x, cw) = (370.0, width - 24.0 - 370.0);
    let mut y = origin;
    let mut temps = vec![];
    if let Some(t) = a.cpu_now.temp.filter(|_| connected || deep) { temps.push(("CPU", format!("{t:.0} °C"))); }
    if let Some(s) = a.status { temps.push(("Liquid", format!("{:.1} °C", s.liquid))); }
    // Each reading in its own chip.
    let mut cx = x;
    for (name, value) in &temps {
        let (nw, vw) = (w.ui.c.measure(name, Font::Normal, None).0, w.ui.c.measure("100.0 °C", Font::Medium, None).0);
        let r = rc(cx, y, nw + vw + 40.0, 36.0);
        if w.ui.draws(r) {
            w.ui.c.round(r, 18.0, BORDER, 1.0);
            w.ui.c.round(r.grow(-1.0), 17.0, CARD, 1.0);
            w.ui.c.text(rc(r.x + 16.0, r.y, nw + 2.0, r.h), name, Font::Normal, MUTED, Align::Left, false);
            w.ui.c.text(rc(r.x + nw + 26.0, r.y, vw + 2.0, r.h), value, Font::Medium, TEXT, Align::Left, false);
        }
        w.live.push(r);
        cx += r.w + 10.0;
    }
    if temps.is_empty() { w.live.push(rc(x, y, cw, 36.0)); }
    y += 50.0;
    if let Some(t) = a.cpu_note() { y += w.ui.note(x + 4.0, y, cw - 8.0, &t, WARN, Align::Left) + 12.0; }

    // Only the screen of an LT360 Vision is connected to the PC, so the rest can't be used.
    let greyed = a.deep_only();
    let greyed_from = y;
    w.ui.disabled = greyed;
    for (i, ch) in [Channel::Pump, Channel::Fan].into_iter().enumerate() {
        let mut now = a.status.map(|s| if i == 0 { format!("{} rpm · {}%", s.pump_rpm, s.pump_duty) } else { format!("{} rpm · {}%", s.fan_rpm, s.fan_duty) }).unwrap_or_default();
        let lian_li = i == 1 && a.settings.lian_li;
        match &a.hub {
            Some(Err(_)) if lian_li => now = "Lian Li hub not found".into(),
            None if lian_li && connected => now = "Looking for the hub".into(),
            _ => {}
        }
        let s = if i == 0 { &mut a.settings.pump } else { &mut a.settings.fan };
        let temp = if s.source == TempSource::Cpu { a.cpu } else { a.status.map(|s| s.liquid) };
        let (h, changed) = speed_card(&mut w.ui, &mut w.live, &mut w.editors[i], rc(x, y, cw, 0.0), ch, s, &now, temp);
        if changed { a.speed_soon(ch); }
        if lian_li {
            // The fans run from a Lian Li hub, chosen on the Devices page.
            let fx = x + 18.0 + w.ui.c.measure("Fans", Font::Heading, None).0 + 12.0;
            w.ui.label(rc(fx, y + 18.0, 200.0, 22.0), "via Lian Li hub", Font::Normal, MUTED, Align::Left);
        }
        y += h + 16.0;
    }
    y += lighting_card(a, w, act, rc(x, y, cw, 0.0)) + 12.0;
    w.ui.disabled = false;
    if greyed {
        let r = rc(x - 2.0, greyed_from - 2.0, cw + 4.0, y - 12.0 - greyed_from + 4.0);
        if w.ui.draws(r) { w.ui.c.round(r, 15.0, BACK, 0.62); }
    }
    y += w.ui.note(x + 4.0, y, cw - 8.0, "Drag a point to move it, double-click to add one, and right-click to remove one. The highest point of a curve is the fastest it will run.\n\nCPU curves need this app running. If it is closed, or the CPU temperature can't be read, the cooler follows its liquid temperature instead. Once the liquid reaches 59 °C, the pump and fans always run at 100% to keep the cooler safe.", MUTED, Align::Left) + 12.0;
    y.max(left)
}

/// A device's name and, on the right, how it is doing.
fn device_head(u: &mut Ui, x: f32, y: f32, iw: f32, name: &str, state: &str, dot: u32) {
    u.label(rc(x, y, iw, 22.0), name, Font::Heading, TEXT, Align::Left);
    let tw = u.c.measure(state, Font::Normal, None).0;
    let r = rc(x + iw - tw - 2.0, y, tw + 2.0, 22.0);
    u.label(r, state, Font::Normal, SOFT, Align::Left);
    if u.draws(rc(r.x - 18.0, y, 12.0, 22.0)) { u.c.disc(r.x - 12.0, y + 11.0, 4.5, dot); }
}

const GOOD: u32 = 0x5CCB8A;
const BAD: u32 = 0xE5705F;

/// Each kind of device the app can run, with what it does and how it is doing. Returns the lower end.
fn devices_page(a: &mut App, w: &mut Win, origin: f32, width: f32) -> f32 {
    let cw = (width - 48.0).min(896.0);
    let (x, iw) = (24.0 + 18.0, cw - 36.0);
    let mut y = origin;
    let u = &mut w.ui;
    let demo = a.demo;
    let link = |l: Link| match l {
        Link::Connected if demo => ("Simulated", LIVE),
        Link::Connected => ("Connected", GOOD),
        Link::NotFound => ("Not Connected", MUTED),
        Link::Failed => ("Connection Problem", BAD),
        Link::Searching => ("Looking", MUTED),
    };
    let tall = |u: &Ui, t: &str| if t.is_empty() { 0.0 } else { u.c.measure(t, Font::Normal, Some(iw)).1 + 8.0 };

    // NZXT Kraken Elite V2.
    let (state, dot) = link(a.link);
    let about = "Runs the screen, the pump, the fans on its fan header and the lighting.";
    let now = a.status.map(|s| format!("Liquid {:.1} °C    Pump {} rpm    Fans {} rpm", s.liquid, s.pump_rpm, s.fan_rpm)).unwrap_or_default();
    let detail = if a.link == Link::Failed { a.link_detail.clone() } else { String::new() };
    let h = 18.0 + 22.0 + 10.0 + tall(u, about) + if now.is_empty() { 0.0 } else { 26.0 } + tall(u, &detail) + 10.0;
    u.card(rc(24.0, y, cw, h));
    device_head(u, x, y + 18.0, iw, "NZXT Kraken Elite V2", state, dot);
    let mut iy = y + 50.0;
    iy += u.note(x, iy, iw, about, MUTED, Align::Left) + 8.0;
    if !now.is_empty() { let r = rc(x, iy, iw, 20.0); u.label(r, &now, Font::Medium, TEXT, Align::Left); w.live.push(r); iy += 26.0; }
    if !detail.is_empty() { u.note(x, iy, iw, &detail, WARN, Align::Left); }
    y += h + 16.0;

    // Lian Li UNI FAN hub.
    let on = a.settings.lian_li;
    let (state, dot, detail) = match &a.hub {
        _ if !on => ("Off", MUTED, String::new()),
        Some(Ok(name)) => ("Connected", GOOD, name.clone()),
        Some(Err(e)) => ("Not Found", BAD, e.clone()),
        None => ("Looking", MUTED, String::new()),
    };
    let about = if on { "Lian Li: the fans on a UNI FAN hub (SL, AL, SL-INF or V2) follow the fan curve and the fans' lighting while this app runs. The hub plays the lighting effects itself, so they look a little different from the pump ring, and Test Lights leaves them alone. Close L-Connect first. When this app closes, the hub keeps the speed the liquid asks for at that moment." }
        else { "Fans on a UNI FAN hub (SL, AL, SL-INF or V2) can follow the fan curve and the fans' lighting instead of the Kraken's fan header. The pump stays on the Kraken." };
    let h = 18.0 + 22.0 + 14.0 + 22.0 + 12.0 + tall(u, &detail) + tall(u, about) + 10.0;
    u.card(rc(24.0, y, cw, h));
    device_head(u, x, y + 18.0, iw, "Lian Li UNI FAN Hub", state, dot);
    let mut iy = y + 54.0;
    let mut use_hub = on;
    if u.checkbox(FAN_ON, x, iy, "Run the Fans From This Hub", &mut use_hub).0 { a.settings.lian_li = use_hub; a.fan_controller_changed(); }
    iy += 34.0;
    if !detail.is_empty() { iy += u.note(x, iy, iw, &detail, if a.hub.as_ref().is_some_and(|h| h.is_err()) { WARN } else { TEXT }, Align::Left) + 8.0; }
    u.note(x, iy, iw, about, MUTED, Align::Left);
    y += h + 16.0;

    // DeepCool LT360 Vision.
    let (state, dot) = link(a.deep_link);
    let about = "Runs the screen only. Its pump, fans and lights are run by the motherboard, so set them in the BIOS or the motherboard's app.";
    let detail = if a.deep_link == Link::Failed { a.deep_detail.clone() } else { String::new() };
    let h = 18.0 + 22.0 + 10.0 + tall(u, about) + tall(u, &detail) + 10.0;
    u.card(rc(24.0, y, cw, h));
    device_head(u, x, y + 18.0, iw, "DeepCool LT360 Vision", state, dot);
    let iy = y + 50.0 + u.note(x, y + 50.0, iw, about, MUTED, Align::Left) + 8.0;
    if !detail.is_empty() { u.note(x, iy, iw, &detail, WARN, Align::Left); }
    y += h + 12.0;
    y
}

/// How the app behaves, and the screen's schedule. Returns the lower end.
fn settings_page(a: &mut App, w: &mut Win, act: &mut Act, origin: f32, width: f32) -> f32 {
    let cw = ((width - 48.0 - 16.0) / 2.0).min(440.0);
    let left = general_card(a, w, act, rc(24.0, origin, cw, 0.0));
    let right = schedule_card(a, w, act, rc(24.0 + cw + 16.0, origin, cw, 0.0));
    left.max(right) + 12.0
}

/// What the screen shows, as the drop-down names it.
#[derive(Clone, Copy, PartialEq)]
pub enum Show { Picture, Web, Designer, Temperature }
/// Without a Kraken there is no liquid temperature, so the screen shows the CPU's.
pub fn show_names(deep_only: bool) -> [&'static str; 4] { ["GIF or Image", "Web Integration", "LCD Designer", if deep_only { "CPU Temperature" } else { "Liquid Temperature" }] }

/// The picture and everything about the cooler's screen. Returns its lower end.
fn screen_card(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    let (x, iw) = (at.x + 18.0, at.w - 36.0);
    let info = a.info.0.clone();
    let ih = if info.is_empty() { 18.0 } else { w.ui.c.measure(&info, Font::Normal, Some(iw)).1.max(18.0) };
    let show = a.showing();
    let applied = matches!(a.settings.screen, LcdKind::Gif | LcdKind::Static);
    let area = applied;
    let saved = !a.settings.saved.is_empty();
    let buttons = match show { Show::Picture => 1.0 + area as u8 as f32 + saved as u8 as f32, Show::Web | Show::Designer => 1.0, Show::Temperature => 0.0 };
    let overlay_row = show == Show::Picture && applied && !w.wide;
    let rows = if (show == Show::Picture && applied) || matches!(show, Show::Web | Show::Designer) { 3.0 } else { 2.0 } + overlay_row as u8 as f32;
    let top = 0.0;
    let pic_h = if w.wide { WIDE.1 + 12.0 } else { 270.0 };
    let card = rc(at.x, at.y, at.w, 18.0 + top + pic_h + 12.0 + 18.0 + 3.0 + ih + 12.0 + 38.0 + buttons * 43.0 + 8.0 + rows * 38.0 + 14.0);
    let picture = !w.preview.frames.is_empty();
    w.ui.card(card);
    let disc = if w.wide { rc(x, at.y + 18.0 + top, iw, pic_h) } else { rc(at.x + 30.0, at.y + 18.0 + top, 270.0, 270.0) };
    w.picture_at = if w.wide { (disc.x + 6.0, disc.y + 6.0) } else { (disc.x + 13.0, disc.y + 13.0) };
    if w.wide {
        if w.ui.draws(disc) {
            w.ui.c.round(disc, 13.0, 0x31373F, 1.0);
            w.ui.c.round(disc.grow(-4.0), 10.0, 0, 1.0);
            if picture { w.draw_picture(); } else {
                // The temperature screen, as the LT360 Vision draws it.
                let t = a.cpu_now.temp.map_or("--".into(), |t| format!("{t:.0}°"));
                w.ui.c.text(rc(disc.x, disc.y + 22.0, disc.w, 20.0), "CPU", Font::Normal, MUTED, Align::Center, false);
                w.ui.c.text(rc(disc.x, disc.y + 40.0, disc.w, 80.0), &t, Font::Huge, TEXT, Align::Center, false);
                let mut d = vec![];
                if let Some(s) = a.status { d.push(format!("Liquid {:.1} °C", s.liquid)); }
                if let Some(p) = a.cpu_now.power { d.push(format!("{p:.0} W")); }
                w.ui.c.text(rc(disc.x, disc.y + 122.0, disc.w, 22.0), &d.join("   "), Font::Medium, ACCENT, Align::Center, false);
            }
        }
        if !picture { w.live.push(disc); }
    } else if w.ui.draws(disc) {
        w.ui.c.round(disc, 135.0, 0x31373F, 1.0);
        w.ui.c.round(disc.grow(-5.0), 130.0, RING_BACK, 1.0);
        if picture { w.draw_picture(); } else {
            let t = a.status.map_or("--".into(), |s| format!("{:.0}", s.liquid));
            w.ui.c.text(rc(disc.x, disc.y + 78.0, 270.0, 80.0), &t, Font::Huge, TEXT, Align::Center, false);
            w.ui.c.text(rc(disc.x, disc.y + 162.0, 270.0, 20.0), "Liquid °C", Font::Normal, MUTED, Align::Center, false);
        }
    }
    if !picture && !w.wide { w.live.push(rc(disc.x + 60.0, disc.y + 78.0, 150.0, 80.0)); }
    if picture && w.overlay && !w.wide { w.live.push(rc(w.picture_at.0 + 20.0, w.picture_at.1 + 150.0, PICTURE - 40.0, 70.0)); }

    let wide = w.wide;
    let u = &mut w.ui;
    let mut y = disc.bottom() + 12.0;
    let web_name = crate::web::address_shown(&a.settings.web);
    let name = match a.settings.screen {
        LcdKind::None | LcdKind::Temperature => "",
        LcdKind::Web if kraken::layout::is_designer(&a.settings.web) => "LCD Designer",
        LcdKind::Web => &web_name,
        _ => a.settings.media.rsplit(['\\', '/']).next().unwrap_or(""),
    };
    u.label(rc(x, y, iw, 18.0), name, Font::Normal, TEXT, Align::Center);
    y += 21.0;
    if !info.is_empty() { u.note(x, y, iw, &info, if a.info.1 { 0xF09A8C } else { MUTED }, Align::Center); }
    y += ih + 4.0;
    if let Some(p) = a.progress {
        let r = rc(x, y, iw, 4.0);
        if u.draws(r) { u.c.round(r, 2.0, RAISED, 1.0); u.c.round(rc(x, y, iw * p as f32, 4.0), 2.0, ACCENT, 1.0); }
    }
    y += 8.0;

    let label = |u: &mut Ui, y: f32, t: &str| u.label(rc(x, y, 84.0, 32.0), t, Font::Normal, MUTED, Align::Left);
    // A drop-down: a button that opens a menu under itself.
    label(u, y + 2.0, "Show");
    let r = rc(x + 84.0, y, iw - 84.0, 35.0);
    if u.button(MENU, r, "", Some(RAISED)) && !a.picking { *act = Act::ShowMenu(u.c.to_px(r)); }
    u.label(rc(r.x + 14.0, r.y, r.w - 40.0, r.h), show_names(a.deep_only())[show as usize], Font::Normal, TEXT, Align::Left);
    u.label(rc(r.right() - 30.0, r.y, 20.0, r.h), "▾", Font::Normal, SOFT, Align::Center);
    y += 35.0 + 8.0;
    match show {
        Show::Picture => {
            if u.button(CHOOSE, rc(x, y, iw, 35.0), "Choose GIF, Image or Video", Some(PRIMARY)) && !a.picking { *act = Act::ChooseFile; }
            let mut by = y + 43.0;
            if area {
                if u.button(AREA, rc(x, by, iw, 35.0), "Position and Size", Some(RAISED)) && !a.picking { *act = Act::ChooseArea; }
                by += 43.0;
            }
            if saved {
                label(u, by + 2.0, "Saved");
                let r = rc(x + 84.0, by, iw - 84.0, 35.0);
                if u.button(SAVED, r, "", Some(RAISED)) && !a.picking { *act = Act::SavedMenu(u.c.to_px(r)); }
                let n = a.settings.saved.len();
                u.label(rc(r.x + 14.0, r.y, r.w - 40.0, r.h), &format!("{n} {}", if n == 1 { "Picture" } else { "Pictures" }), Font::Normal, TEXT, Align::Left);
                u.label(rc(r.right() - 30.0, r.y, 20.0, r.h), "▾", Font::Normal, SOFT, Align::Center);
            }
        }
        Show::Web => { if u.button(WEB, rc(x, y, iw, 35.0), "Choose Web Page", Some(PRIMARY)) { *act = Act::WebPage; } }
        Show::Designer => { if u.button(WEB, rc(x, y, iw, 35.0), "Open Designer", Some(PRIMARY)) { *act = Act::OpenDesigner; } }
        Show::Temperature => {}
    }
    y += buttons * 43.0 + 8.0;

    let mut fill = None;
    if matches!(show, Show::Web | Show::Designer) {
        label(u, y, "Frame Rate");
        let names: Vec<String> = crate::web::FRAME_RATES.iter().map(|n| n.to_string()).collect();
        let names: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        let now = crate::web::FRAME_RATES.iter().position(|&n| n == a.settings.web_fps);
        if let Some(i) = u.segments(RATE, x + 84.0, y, &names, now).0 { *act = Act::FrameRate(crate::web::FRAME_RATES[i]); }
        y += 38.0;
    }
    if show == Show::Picture && applied {
        label(u, y, "Scale");
        let chosen = if a.settings.area.is_some() { None } else { Some(!a.settings.fill as usize) };
        fill = u.segments(FILL, x + 84.0, y, &["Fill", "Fit"], chosen).0;
        y += 38.0;
        if !wide {
            label(u, y, "Overlay");
            if let Some(i) = u.segments(OVERLAY, x + 84.0, y, &["Off", "CPU and GPU Temps"], Some(a.settings.overlay as usize)).0 { *act = Act::Overlay(i == 1); }
            y += 38.0;
        }
    }
    label(u, y, "Rotation");
    let turn = u.segments(TURN, x + 84.0, y, &["0°", "90°", "180°", "270°"], Some(a.turns() as usize & 3)).0;
    label(u, y + 38.0, "Brightness");
    let mut b = a.brightness();
    let dimmed = u.slider(BRIGHT, rc(x + 84.0, y + 38.0, iw - 126.0, 32.0), 0, 100, 10, &mut b);
    u.label(rc(x + iw - 42.0, y + 38.0, 42.0, 32.0), &format!("{b}%"), Font::Normal, TEXT, Align::Right);

    if dimmed {
        a.settings.brightness = b;
        a.send_panel();
        a.save_soon();
    }
    if let Some(i) = fill { *act = Act::Fill(i == 0); }
    if let Some(i) = turn { *act = Act::Turn(i as i32); }
    card.bottom()
}

/// How the app itself behaves. Returns its lower end.
fn general_card(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    let (x, iw) = (at.x + 18.0, at.w - 36.0);
    let hidden = "The tray icon is hidden. To open this window again, start Kraken Control once more. It will not start twice.";
    let note = if a.settings.show_tray { 0.0 } else { w.ui.c.measure(hidden, Font::Normal, Some(iw)).1 + 10.0 };
    let card = rc(at.x, at.y, at.w, 18.0 + 22.0 + 14.0 + 4.0 * 36.0 + note + 14.0 + 35.0 + 12.0 + 18.0 + 16.0);
    let u = &mut w.ui;
    u.card(card);
    let mut y = at.y + 18.0;
    u.label(rc(x, y, iw, 22.0), "General", Font::Heading, TEXT, Align::Left);
    y += 36.0;
    let mut on = w.autostart;
    if u.checkbox(AUTOSTART, x, y, "Start with Windows", &mut on).0 && !a.demo {
        autostart::set(&a.exe, on);
        w.autostart = autostart::is_on(&a.exe); // shows the truth if Windows refused
    }
    y += 36.0;
    if u.checkbox(KEEP, x, y, "Keep Running When Closed", &mut a.settings.keep_running).0 { a.save_soon(); }
    y += 36.0;
    if u.checkbox(TRAY, x, y, "Show Tray Icon", &mut a.settings.show_tray).0 { a.save_soon(); *act = Act::Tray; }
    y += 36.0;
    if note > 0.0 { u.note(x, y, iw, hidden, WARN, Align::Left); y += note; }
    if u.checkbox(UPDATES, x, y, "Check for Updates", &mut a.settings.check_updates).0 { a.save_soon(); if !a.settings.check_updates { a.update = None; } }
    y += 36.0 + 14.0;
    let qw = 80.0;
    if u.button(REPORT, rc(x, y, iw - qw - 10.0, 35.0), w.report_label, Some(RAISED)) { *act = Act::CopyReport; }
    if u.button(QUIT, rc(x + iw - qw, y, qw, 35.0), "Quit", Some(RAISED)) { *act = Act::Quit; }
    y += 35.0 + 12.0;
    u.label(rc(x, y, iw, 18.0), &format!("Version {}", kraken::VERSION), Font::Small, MUTED, Align::Left);
    card.bottom()
}

/// The cooler's screen at night and while nobody uses the PC. Returns its lower end.
fn schedule_card(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    let (x, iw) = (at.x + 18.0, at.w - 36.0);
    let night = a.settings.night;
    let about = "Dims or turns off the cooler's screen at night, or when the PC is not used for a while.";
    let ah = w.ui.c.measure(about, Font::Normal, Some(iw)).1;
    let rows = if night.mode == NightMode::Never { 2.0 } else { 3.0 };
    let card = rc(at.x, at.y, at.w, 18.0 + 22.0 + 14.0 + ah + 14.0 + rows * 38.0 + 12.0);
    let u = &mut w.ui;
    u.card(card);
    let mut y = at.y + 18.0;
    u.label(rc(x, y, iw, 22.0), "Screen Schedule", Font::Heading, TEXT, Align::Left);
    y += 36.0;
    y += u.note(x, y, iw, about, MUTED, Align::Left) + 14.0;
    let label = |u: &mut Ui, y: f32, t: &str| u.label(rc(x, y, 84.0, 32.0), t, Font::Normal, MUTED, Align::Left);
    label(u, y, "At Night");
    let modes = [NightMode::Never, NightMode::Dim, NightMode::Off];
    if let Some(i) = u.segments(NIGHT, x + 84.0, y, &["Stay On", "Dim", "Turn Off"], modes.iter().position(|m| *m == night.mode)).0 {
        a.settings.night.mode = modes[i];
        a.schedule_changed();
    }
    y += 38.0;
    if night.mode != NightMode::Never {
        label(u, y, "From");
        for (i, (id, hour)) in [(FROM, night.from), (TO, night.to)].into_iter().enumerate() {
            let r = rc(x + 84.0 + i as f32 * 120.0, y, 92.0, 32.0);
            if u.button(id, r, "", Some(RAISED)) { *act = Act::HourMenu(i == 0, u.c.to_px(r)); }
            u.label(rc(r.x + 12.0, r.y, r.w - 30.0, r.h), &format!("{hour:02}:00"), Font::Normal, TEXT, Align::Left);
            u.label(rc(r.right() - 26.0, r.y, 18.0, r.h), "▾", Font::Normal, SOFT, Align::Center);
        }
        u.label(rc(x + 84.0 + 92.0, y, 28.0, 32.0), "to", Font::Normal, MUTED, Align::Center);
        y += 38.0;
    }
    label(u, y, "When Idle");
    const IDLE_MINUTES: [u32; 3] = [0, 10, 30];
    if let Some(i) = u.segments(IDLE, x + 84.0, y, &["Stay On", "Off in 10 Min", "Off in 30 Min"], IDLE_MINUTES.iter().position(|m| *m == a.settings.idle_off)).0 {
        a.settings.idle_off = IDLE_MINUTES[i];
        a.schedule_changed();
    }
    card.bottom()
}

/// Saved profiles, and the apps that switch to them. Returns its lower end.
fn profiles_card(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    let (x, iw) = (at.x + 18.0, at.w - 36.0);
    let s = &a.settings;
    let note = match &a.auto {
        Some(au) => format!("{} is running. Switches back when it closes.", au.app),
        None if s.rules.is_empty() => "Switch profiles here or from the tray icon. An app can also switch the profile or picture while it runs.".to_string(),
        None => "Switches while one of these apps runs, and switches back when it closes.".to_string(),
    };
    let nh = w.ui.c.measure(&note, Font::Normal, Some(iw)).1;
    let card = rc(at.x, at.y, at.w, 18.0 + 22.0 + 14.0 + 2.0 * 43.0 + nh + 4.0 + 16.0);
    let u = &mut w.ui;
    u.card(card);
    let mut y = at.y + 18.0;
    u.label(rc(x, y, iw, 22.0), "Profiles", Font::Heading, TEXT, Align::Left);
    y += 36.0;
    let label = |u: &mut Ui, y: f32, t: &str| u.label(rc(x, y + 2.0, 84.0, 32.0), t, Font::Normal, MUTED, Align::Left);
    let rules = match s.rules.len() { 0 => "None".to_string(), 1 => s.rules[0].app.clone(), n => format!("{n} Apps") };
    let profile = if s.profiles.is_empty() { "Save Current…".to_string() } else if s.profile.is_empty() { "Choose…".to_string() } else { s.profile.clone() };
    for (id, name, text) in [(PROFILE, "Profile", profile), (RULES, "Apps", rules)] {
        label(u, y, name);
        let r = rc(x + 84.0, y, iw - 84.0, 35.0);
        if u.button(id, r, "", Some(RAISED)) && !a.picking { *act = if id == PROFILE { Act::ProfileMenu(u.c.to_px(r)) } else { Act::RulesMenu(u.c.to_px(r)) }; }
        if id == RULES { w.rules_at = u.c.to_px(r); }
        u.label(rc(r.x + 14.0, r.y, r.w - 40.0, r.h), &text, Font::Normal, TEXT, Align::Left);
        u.label(rc(r.right() - 30.0, r.y, 20.0, r.h), "▾", Font::Normal, SOFT, Align::Center);
        y += 43.0;
    }
    u.note(x, y + 2.0, iw, &note, MUTED, Align::Left);
    card.bottom()
}

const CHECKED: u32 = 8;
const GREYED: u32 = 1;
const SEPARATOR: u32 = 0x800;
const POPUP: u32 = 0x10;

/// Shows a menu under a place in the window and returns the number of the item picked, or 0.
fn menu_at(owner: H, m: H, at: RECT) -> usize {
    unsafe {
        let mut p = POINT { x: at.l, y: at.b };
        ClientToScreen(owner, &mut p);
        const RETURN_CHOICE: u32 = 0x100;
        let choice = TrackPopupMenu(m, RETURN_CHOICE, p.x, p.y, 0, owner, std::ptr::null()) as usize;
        DestroyMenu(m); // and its submenus with it
        choice
    }
}

fn item(m: H, flags: u32, id: usize, text: &str) { unsafe { AppendMenuW(m, flags, id, wide(&text.replace('&', "&&")).as_ptr()) }; }

pub enum ProfileChoice { Use(usize), New, Update, Rename, Delete }

pub fn profile_menu(owner: H, at: RECT, names: &[String], active: &str) -> Option<ProfileChoice> {
    let m = unsafe { CreatePopupMenu() };
    for (i, n) in names.iter().enumerate() { item(m, if n == active { CHECKED } else { 0 }, 100 + i, n); }
    if !names.is_empty() { item(m, SEPARATOR, 0, ""); }
    item(m, 0, 1, "Save Current as New Profile…");
    if !active.is_empty() {
        item(m, 0, 2, &format!("Update \"{active}\" to Current"));
        item(m, 0, 3, &format!("Rename \"{active}\"…"));
        item(m, 0, 4, &format!("Delete \"{active}\""));
    }
    match menu_at(owner, m, at) { 0 => None, 1 => Some(ProfileChoice::New), 2 => Some(ProfileChoice::Update), 3 => Some(ProfileChoice::Rename), 4 => Some(ProfileChoice::Delete), n => Some(ProfileChoice::Use(n - 100)) }
}

pub enum RuleChoice { Remove(usize), Add(String), Browse }

/// The apps that switch, each with a way to remove it, and the running apps to add.
pub fn rules_menu(owner: H, at: RECT, rules: &[kraken::settings::Rule], running: &[String]) -> Option<RuleChoice> {
    use kraken::settings::Target;
    let m = unsafe { CreatePopupMenu() };
    for (i, r) in rules.iter().enumerate() {
        let to = match &r.target { Target::Profile(p) => p.clone(), Target::Picture(p) => p.rsplit(['\\', '/']).next().unwrap_or(p).to_string() };
        let sub = unsafe { CreatePopupMenu() };
        item(sub, 0, 100 + i, "Remove");
        unsafe { AppendMenuW(m, POPUP, sub as usize, wide(&format!("{}  →  {}", r.app, to).replace('&', "&&")).as_ptr()) };
    }
    if !rules.is_empty() { item(m, SEPARATOR, 0, ""); }
    let add = unsafe { CreatePopupMenu() };
    for (i, n) in running.iter().take(40).enumerate() { item(add, 0, 1000 + i, n); }
    if !running.is_empty() { item(add, SEPARATOR, 0, ""); }
    item(add, 0, 1, "Browse…");
    unsafe { AppendMenuW(m, POPUP, add as usize, wide("Add App").as_ptr()) };
    match menu_at(owner, m, at) {
        0 => None,
        1 => Some(RuleChoice::Browse),
        n if n >= 1000 => running.get(n - 1000).map(|a| RuleChoice::Add(a.clone())),
        n => Some(RuleChoice::Remove(n - 100)),
    }
}

/// What an app switches to: a profile or a saved picture.
pub fn target_menu(owner: H, at: RECT, app: &str, profiles: &[String], saved: &[kraken::settings::Saved]) -> Option<kraken::settings::Target> {
    use kraken::settings::Target;
    let m = unsafe { CreatePopupMenu() };
    item(m, GREYED, 0, &format!("While {app} runs, switch to:"));
    for (i, p) in profiles.iter().enumerate() { item(m, 0, 100 + i, &format!("Profile: {p}")); }
    if !profiles.is_empty() && !saved.is_empty() { item(m, SEPARATOR, 0, ""); }
    for (i, s) in saved.iter().enumerate() { item(m, 0, 1000 + i, &format!("Picture: {}", s.path.rsplit(['\\', '/']).next().unwrap_or(&s.path))); }
    match menu_at(owner, m, at) {
        0 => None,
        n if n >= 1000 => saved.get(n - 1000).map(|s| Target::Picture(s.path.clone())),
        n => profiles.get(n - 100).map(|p| Target::Profile(p.clone())),
    }
}

/// An hour of the day, for the night.
pub fn hour_menu(owner: H, at: RECT, now: u32) -> Option<u32> {
    let m = unsafe { CreatePopupMenu() };
    for h in 0..24u32 { item(m, if h == now { CHECKED } else { 0 } | if h == 12 { 0x20 } else { 0 }, 100 + h as usize, &format!("{h:02}:00")); } // two columns
    match menu_at(owner, m, at) { 0 => None, n => Some((n - 100) as u32) }
}

/// Opens the drop-down's menu under it and returns the choice.
pub fn show_menu(owner: H, at: RECT, now: Show, deep_only: bool) -> Option<Show> {
    unsafe {
        let m = CreatePopupMenu();
        for (i, n) in show_names(deep_only).iter().enumerate() {
            const CHECKED: u32 = 8;
            AppendMenuW(m, if i == now as usize { CHECKED } else { 0 }, i + 1, wide(n).as_ptr());
        }
        let mut p = POINT { x: at.l, y: at.b };
        ClientToScreen(owner, &mut p);
        const RETURN_CHOICE: u32 = 0x100;
        let choice = TrackPopupMenu(m, RETURN_CHOICE, p.x, p.y, 0, owner, std::ptr::null());
        DestroyMenu(m);
        [Show::Picture, Show::Web, Show::Designer, Show::Temperature].get((choice as usize).wrapping_sub(1)).copied()
    }
}
/// What was picked in the menu of saved pictures.
pub enum SavedChoice { Show(usize), Forget(usize) }

/// Opens the menu of saved pictures under its button and returns the choice.
pub fn saved_menu(owner: H, at: RECT, saved: &[kraken::settings::Saved], now: &str) -> Option<SavedChoice> {
    const CHECKED: u32 = 8;
    const GREYED: u32 = 1;
    const SEPARATOR: u32 = 0x800;
    const POPUP: u32 = 0x10;
    unsafe {
        let m = CreatePopupMenu();
        let forget = CreatePopupMenu();
        for (i, s) in saved.iter().enumerate() {
            let name = s.path.rsplit(['\\', '/']).next().unwrap_or(&s.path).replace('&', "&&");
            let gone = !std::path::Path::new(&s.path).is_file();
            let flags = if s.path.eq_ignore_ascii_case(now) { CHECKED } else { 0 } | if gone { GREYED } else { 0 };
            AppendMenuW(m, flags, i + 1, wide(&if gone { format!("{name} (missing)") } else { name.clone() }).as_ptr());
            AppendMenuW(forget, 0, 100 + i, wide(&name).as_ptr());
        }
        AppendMenuW(m, SEPARATOR, 0, std::ptr::null());
        AppendMenuW(m, POPUP, forget as usize, wide("Remove From Saved").as_ptr());
        let mut p = POINT { x: at.l, y: at.b };
        ClientToScreen(owner, &mut p);
        const RETURN_CHOICE: u32 = 0x100;
        let choice = TrackPopupMenu(m, RETURN_CHOICE, p.x, p.y, 0, owner, std::ptr::null()) as usize;
        DestroyMenu(m); // and the submenu with it
        match choice { 0 => None, 1..100 => Some(SavedChoice::Show(choice - 1)), _ => Some(SavedChoice::Forget(choice - 100)) }
    }
}

fn speed_card(u: &mut Ui, live: &mut Vec<Rc>, e: &mut Editor, at: Rc, ch: Channel, s: &mut Speed, now: &str, temp: Option<f64>) -> (f32, bool) {
    const MODES: [SpeedMode; 5] = [SpeedMode::Quiet, SpeedMode::Balanced, SpeedMode::Performance, SpeedMode::Custom, SpeedMode::Fixed];
    let base = if ch == Channel::Pump { PUMP } else { FAN };
    let fixed = s.mode == SpeedMode::Fixed;
    let card = rc(at.x, at.y, at.w, 96.0 + 18.0 + if fixed { 50.0 } else { 150.0 });
    let (x, iw) = (at.x + 18.0, at.w - 36.0);
    let mut changed = false;
    u.card(card);
    u.label(rc(x, at.y + 18.0, 200.0, 22.0), if ch == Channel::Pump { "Pump" } else { "Fans" }, Font::Heading, TEXT, Align::Left);
    let r = rc(x + iw - 200.0, at.y + 18.0, 200.0, 22.0);
    u.label(r, now, Font::Medium, MUTED, Align::Right);
    live.push(r);
    let y = at.y + 52.0;
    let mode = MODES.iter().position(|m| *m == s.mode);
    if let Some(i) = u.segments(base, x, y, &["Quiet", "Balanced", "Performance", "Custom", "Fixed"], mode).0 { s.choose(ch, MODES[i]); changed = true; }
    if !fixed {
        let names = ["CPU", "Liquid"];
        let w = names.iter().map(|t| u.c.measure(t, Font::Normal, None).0 + 22.0).sum::<f32>() + 4.0;
        let fw = u.c.measure("Follows", Font::Normal, None).0 + 10.0;
        u.label(rc(x + iw - w - fw, y, fw, 32.0), "Follows", Font::Normal, MUTED, Align::Left);
        if let Some(i) = u.segments(base + 10, x + iw - w, y, &names, Some((s.source == TempSource::Liquid) as usize)).0 {
            s.source = if i == 0 { TempSource::Cpu } else { TempSource::Liquid };
            changed = true;
        }
    }
    let r = rc(x, at.y + 96.0, iw, if fixed { 50.0 } else { 150.0 });
    if fixed {
        u.label(rc(r.x, r.y, 100.0, r.h), "Speed", Font::Normal, MUTED, Align::Left);
        changed |= u.slider(base + 20, rc(r.x + 100.0, r.y, r.w - 156.0, r.h), ch.min_duty(), 100, 5, &mut s.fixed);
        u.label(rc(r.right() - 48.0, r.y, 48.0, r.h), &format!("{}%", s.fixed), Font::Normal, TEXT, Align::Right);
        return (card.h, changed);
    }

    let cpu = s.source == TempSource::Cpu;
    (e.w, e.h, e.max_t) = (r.w as f64, r.h as f64, if cpu { curve::MAX_CPU } else { curve::CRITICAL });
    e.points = if cpu { s.cpu_curve(ch) } else { s.liquid_curve(ch) };
    e.max_duty = 100;
    let id = base + 30;
    let p = ((u.mouse.0 - r.x) as f64, (u.mouse.1 - r.y) as f64);
    let over = u.grab(id, r, Cursor::Arrow);
    let before = (e.drag, e.hover);
    let mut edited = match u.ev {
        Ev::Down | Ev::Double if over => e.press(p, u.ev == Ev::Double),
        Ev::Right if over => e.remove_at(p),
        Ev::Move if over || u.active == id => e.move_to(p),
        Ev::Move => { e.hover = None; false }
        Ev::Up => { e.drag = None; false }
        _ => false,
    };
    if u.active != id { e.drag = None; }
    if (over && e.hover.is_some()) || e.drag.is_some() { u.cursor = Cursor::Hand; }
    if edited {
        // Shaping a preset turns it into the custom curve.
        s.choose(ch, SpeedMode::Custom);
        if cpu { s.cpu_custom = e.points.clone() } else { s.custom = e.points.clone() }
    }
    edited |= changed;
    if before != (e.drag, e.hover) { u.used = true; }
    live.push(r);
    if u.draws(r) { draw_curve(u, e, r, temp); }
    (card.h, edited)
}

fn draw_curve(u: &mut Ui, e: &Editor, r: Rc, now: Option<f64>) {
    let at = |t: f64, d: f64| { let p = e.screen(t, d); (r.x + p.0 as f32, r.y + p.1 as f32) };
    // The safety rule (100 % from the end of the axis on) is left out of the drawing.
    let duty = |t: f64| curve::duty_at(&e.points, t, e.min_duty, e.max_t + 1.0) as f64;
    u.c.round(r, 10.0, 0x101317, 1.0);
    let (x0, x1, base) = (at(curve::MIN_TEMP, 0.0).0, at(e.max_t, 0.0).0, at(0.0, 0.0).1);
    for d in [0, 50, 100] {
        let y = at(0.0, d as f64).1;
        u.c.fill(rc(x0, y, x1 - x0, 1.0), RAISED);
        u.c.text(rc(r.x, y - 8.0, Editor::LEFT as f32 - 6.0, 16.0), &format!("{d}%"), Font::Small, MUTED, Align::Right, false);
    }
    for t in (20..=e.max_t as i32).step_by(10) {
        let (x, y) = at(t as f64, 100.0);
        u.c.fill(rc(x, y, 1.0, base - y), RAISED);
        u.c.text(rc(x - 20.0, base + 4.0, 40.0, 16.0), &format!("{t}°"), Font::Small, MUTED, Align::Center, false);
    }
    let pts: Vec<(f32, f32)> = (curve::MIN_TEMP as i32..=e.max_t as i32).map(|t| at(t as f64, duty(t as f64))).collect();
    u.c.under(&pts, base, ACCENT, 0.13);
    for p in pts.windows(2) { u.c.line(p[0], p[1], 2.0, ACCENT); }
    if let Some(t) = now {
        let t = t.clamp(curve::MIN_TEMP, e.max_t);
        let (x, mut y) = at(t, 100.0);
        while y < base { u.c.fill(rc(x - 0.75, y, 1.5, 3.0f32.min(base - y)), LIVE); y += 6.0; }
        let p = at(t, duty(t));
        u.c.disc(p.0, p.1, 4.0, LIVE);
    }
    for (i, p) in e.points.iter().enumerate() {
        let on = e.drag.or(e.hover) == Some(i);
        let (x, y) = at(p.temp, p.duty);
        let k = if on { 7.0 } else { 6.0 };
        u.c.disc(x, y, k, ACCENT);
        if !on { u.c.disc(x, y, k - 2.0, 0x101317); continue; }
        let t = format!("{}% at {} °C", p.duty, p.temp);
        let tw = u.c.measure(&t, Font::Small, None).0 + 4.0;
        let tx = (x - tw / 2.0).clamp(r.x + Editor::LEFT as f32, r.right() - Editor::RIGHT as f32 - tw);
        u.c.text(rc(tx, if y - r.y > 36.0 { y - 26.0 } else { y + 10.0 }, tw, 16.0), &t, Font::Small, 0xFFFFFF, Align::Center, false);
    }
}

const ROW: f32 = 42.0;

fn light_height(l: &Light) -> f32 { 32.0 + ROW * (l.uses_colors() as u8 + l.animated() as u8 + (l.uses_colors() || l.animated()) as u8) as f32 }

fn lighting_card(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    let (x, iw) = (at.x + 18.0, at.w - 36.0);
    let problem = match a.lights {
        Some((0, 0)) => "The cooler reports no RGB lights.",
        Some((0, _)) => "The cooler reports no lights on the pump, only on the fans.",
        Some((_, 0)) if a.settings.lian_li => "",
        Some((_, 0)) => "The cooler reports no RGB fans. Fans connected to the motherboard or another controller cannot be controlled here.",
        _ => "",
    };
    let u = &mut w.ui;
    let tall = |u: &Ui, t: &str, gap: f32| if t.is_empty() { 0.0 } else { u.c.measure(t, Font::Normal, Some(iw)).1 + gap };
    let s = &mut a.settings;
    let mut h = 18.0 + 22.0 + 12.0 + 22.0 + 14.0 + 18.0 + 8.0 + light_height(&s.ring_light) + 16.0 + 35.0 + 18.0;
    if !s.lights_together { h += 18.0 + 18.0 + 8.0 + light_height(&s.fan_light); }
    h += tall(u, w.test_note, 10.0) + tall(u, problem, 12.0);
    let card = rc(at.x, at.y, at.w, h);
    u.card(card);
    let mut y = at.y + 18.0;
    u.label(rc(x, y, iw, 22.0), "Lighting", Font::Heading, TEXT, Align::Left);
    y += 34.0;
    let mut changed = u.checkbox(TOGETHER, x, y, "Use the Same Lighting for the Pump and Fans", &mut s.lights_together).0;
    y += 36.0;
    u.label(rc(x, y, iw, 18.0), if s.lights_together { "Pump Ring and Fans" } else { "Pump Ring" }, Font::Normal, MUTED, Align::Left);
    y += 26.0;
    changed |= light_rows(u, act, RING_LIGHT, x, y, iw, &mut s.ring_light);
    y += light_height(&s.ring_light);
    if !s.lights_together {
        u.label(rc(x, y + 18.0, iw, 18.0), "Fans", Font::Normal, MUTED, Align::Left);
        y += 44.0;
        changed |= light_rows(u, act, FAN_LIGHT, x, y, iw, &mut s.fan_light);
        y += light_height(&s.fan_light);
    }
    y += 16.0;
    if u.button(TEST, rc(x, y, 100.0, 35.0), "Test Lights", Some(RAISED)) {
        let none = s.ring_light.mode == Mode::Unchanged && s.fan_lighting().mode == Mode::Unchanged;
        w.test_note = if none { "Choose an effect first. The app only changes lights you have set." }
            else { "For 30 seconds the pump ring shows four equal quarters: red, green, blue, white. The fans are red, green and blue, each with one white light." };
        if !none { a.worker.test_lights(); }
    }
    y += 35.0;
    if !w.test_note.is_empty() { y += 10.0 + u.note(x, y + 10.0, iw, w.test_note, MUTED, Align::Left); }
    if !problem.is_empty() { u.note(x, y + 12.0, iw, problem, WARN, Align::Left); }
    if changed { a.lights_changed(); }
    h
}

fn light_rows(u: &mut Ui, act: &mut Act, id: u32, x: f32, mut y: f32, w: f32, l: &mut Light) -> bool {
    const MODES: [Mode; 6] = [Mode::Unchanged, Mode::Off, Mode::Solid, Mode::Breathing, Mode::Fade, Mode::Rainbow];
    const PACES: [Pace; 3] = [Pace::Slow, Pace::Normal, Pace::Fast];
    let mut changed = false;
    let before = l.clone(); // the rows drawn below still belong to this
    if let Some(i) = u.segments(id, x, y, &["Don't Change", "Off", "Solid", "Breathing", "Fade", "Rainbow"], MODES.iter().position(|m| *m == l.mode)).0 { l.choose(MODES[i]); changed = true; }
    y += ROW;
    let label = |u: &mut Ui, y: f32, t: &str| u.label(rc(x, y, 84.0, 32.0), t, Font::Normal, MUTED, Align::Left);
    if before.uses_colors() {
        label(u, y, "Colors");
        let mut at = x + 84.0;
        for i in 0..before.shown() {
            let (one, r, color) = (id + 20 + i as u32, rc(at, y + 1.0, 30.0, 30.0), before.colors[i]);
            if u.press(one, r) { *act = Act::Color { fans: id == FAN_LIGHT, index: Some(i), color }; }
            let remove = (u.ev == Ev::Right && u.over(r)) || (u.focus == one && u.key() == Some(VK_DELETE));
            if remove && before.removable() && !changed { l.colors.remove(i); changed = true; }
            if u.draws(r) {
                u.c.disc(at + 15.0, y + 16.0, 12.0, color);
                u.c.outline(r.grow(-3.0), 12.0, 1.5, 0xFFFFFF, if u.hot == one { 0.8 } else { 0.35 });
                u.ring(one, r, 15.0);
            }
            at += 35.0;
        }
        if l.mode != Mode::Solid && before.shown() < light::MAX_COLORS {
            if u.button(id + 19, rc(at + 2.0, y + 1.0, 48.0, 30.0), "Add", Some(RAISED)) { *act = Act::Color { fans: id == FAN_LIGHT, index: None, color: *before.colors.last().unwrap_or(&light::DEFAULT_COLOR) }; }
            at += 58.0;
        }
        if before.removable() { u.label(rc(at + 4.0, y, (x + w - at - 4.0).max(0.0), 32.0), "Right-click a colour to remove it", Font::Small, MUTED, Align::Left); }
        y += ROW;
    }
    if before.animated() {
        label(u, y, "Speed");
        if let Some(i) = u.segments(id + 10, x + 84.0, y, &["Slow", "Normal", "Fast"], PACES.iter().position(|p| *p == l.pace)).0 { l.pace = PACES[i]; changed = true; }
        y += ROW;
    }
    if before.uses_colors() || before.animated() {
        label(u, y, "Brightness");
        changed |= u.slider(id + 15, rc(x + 84.0, y, w - 84.0 - 56.0, 32.0), 5, 100, 10, &mut l.brightness);
        u.label(rc(x + w - 48.0, y, 48.0, 32.0), &format!("{}%", l.brightness), Font::Normal, TEXT, Align::Right);
    }
    changed
}

/// Windows' own colour window.
pub fn pick_color(owner: H, color: u32) -> Option<u32> {
    thread_local! { static CUSTOM: std::cell::Cell<[u32; 16]> = const { std::cell::Cell::new([0xFFFFFF; 16]) }; }
    let swap = |c: u32| c >> 16 & 255 | c & 0xFF00 | (c & 255) << 16;
    let mut custom = CUSTOM.with(|c| c.get());
    unsafe {
        let mut c: CHOOSECOLORW = std::mem::zeroed();
        c.size = std::mem::size_of::<CHOOSECOLORW>() as u32;
        c.owner = owner;
        c.rgb = swap(color);
        c.custom = custom.as_mut_ptr();
        c.flags = 1 | 2; // start with this colour, fully open
        let ok = ChooseColorW(&mut c) != 0;
        CUSTOM.with(|k| k.set(custom));
        ok.then(|| swap(c.rgb))
    }
}

unsafe extern "system" fn window_proc(h: H, msg: u32, wp: usize, l: isize) -> isize {
    let event = |ev: Ev, at: Option<isize>| with_app(|a| {
        if let (Some(w), Some(l)) = (&mut a.win, at) { w.ui.mouse = mouse_at(l, w.ui.c.scale); }
        pass(a, ev, Rc::default())
    });
    match msg {
        WM_PAINT => {
            let mut p: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut p);
            with_app(|a| {
                let Some(s) = a.win.as_ref().map(|w| w.ui.c.scale) else { return Act::None };
                let r = p.rc;
                pass(a, Ev::Draw, rc(r.l as f32 / s, r.t as f32 / s, (r.r - r.l) as f32 / s, (r.b - r.t) as f32 / s));
                if let Some(w) = &a.win { w.ui.c.show(dc, r); }
                Act::None
            });
            EndPaint(h, &p);
        }
        WM_ERASEBKGND => return 1,
        FRAME => {
            POSTED.store(false, Ordering::Release);
            with_app(|a| { frame(a); Act::None });
            UpdateWindow(h);
        }
        WM_SIZE => with_app(|a| {
            if let Some(w) = a.win.as_mut().filter(|_| wp != 1) {
                w.ui.c.resize(l as i16 as i32, (l >> 16) as i16 as i32);
                InvalidateRect(h, std::ptr::null(), 0);
            }
            Act::None
        }),
        WM_GETMINMAXINFO => {
            let s = display_scale();
            (*(l as *mut MINMAXINFO)).min_track = POINT { x: (900.0 * s) as i32, y: (560.0 * s) as i32 };
        }
        WM_MOUSEMOVE => {
            with_app(|a| {
                if let Some(w) = a.win.as_mut().filter(|w| !w.tracking) {
                    w.tracking = true;
                    TrackMouseEvent(&mut TRACKMOUSEEVENT { size: 24, flags: 2, hwnd: h, hover: 0 });
                }
                Act::None
            });
            event(Ev::Move, Some(l));
        }
        WM_MOUSELEAVE => {
            with_app(|a| { if let Some(w) = &mut a.win { w.tracking = false; if w.ui.active == 0 { w.ui.mouse = (-1.0, -1.0); } } Act::None });
            event(Ev::Move, None);
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { SetCapture(h); event(if msg == WM_LBUTTONDOWN { Ev::Down } else { Ev::Double }, Some(l)); }
        WM_LBUTTONUP => {
            let act = ask(|a| { if let Some(w) = &mut a.win { w.ui.mouse = mouse_at(l, w.ui.c.scale); } pass(a, Ev::Up, Rc::default()) });
            ReleaseCapture();
            perform(act);
        }
        WM_CAPTURECHANGED => with_app(|a| { if let Some(w) = &mut a.win { w.ui.active = 0; for e in &mut w.editors { e.drag = None; } } Act::None }),
        WM_RBUTTONDOWN => event(Ev::Right, Some(l)),
        WM_MOUSEWHEEL => event(Ev::Wheel((wp >> 16) as i16 as f32 / 120.0), Some(wheel_at(h, l))),
        WM_KEYDOWN => event(Ev::Key(wp as u32), None),
        WM_SETCURSOR if l as u16 == 1 => with_app(|a| { if let Some(w) = &a.win { SetCursor(LoadCursorW(0, w.ui.cursor as usize as *const u16)); } Act::None }),
        WM_TIMER => with_app(|a| {
            match wp {
                ANIMATION => if let Some(w) = &mut a.win { w.next_frame(); },
                CAM_CHECK => a.check_cam(),
                _ => { KillTimer(h, wp); if let Some(w) = &mut a.win { w.report_label = "Copy Diagnostic Report"; } a.redraw(); }
            }
            Act::None
        }),
        WM_DROPFILES => {
            let mut name = vec![0u16; 32768];
            DragQueryFileW(wp as H, 0, name.as_mut_ptr(), name.len() as u32);
            DragFinish(wp as H);
            with_app(|a| { a.open_media(&narrow(&name), true, None); Act::None });
        }
        WM_CLOSE => with_app(|_| Act::Close),
        _ => return DefWindowProcW(h, msg, wp, l),
    }
    0
}
