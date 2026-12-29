//! The main window.

use crate::{ask, perform, with_app, Act, App, Preview};
use halcyon::curve::{self, Channel, Editor, SpeedMode, TempSource};
use halcyon::device::LcdKind;
use halcyon::light::{self, Light, Mode};
use halcyon::rgb::{self, Group, Surface};
use halcyon::paint::{rc, Align, Font, Rc};
use halcyon::settings::NightMode;
use halcyon::ui::*;
use halcyon::util::{autostart, degrees, narrow, unit};
use halcyon::win::*;
use halcyon::worker::Link;
use std::collections::HashMap;

#[path = "pages.rs"]
mod pages;
pub use pages::{edit_light, Target, Tile, PRESETS, PRESET_MODES};

// Numbers of the controls. Rows of options use the numbers after theirs too.
const REPORT: u32 = 604;
const QUIT: u32 = 605;
const GET_UPDATE: u32 = 9010;
const SKIP_UPDATE: u32 = 9011;
const NAV: u32 = 9020;
const PROFILES: u32 = 9030;
const PROFILE_MENU: u32 = 9045;
const DEVICES: u32 = 9048;
const FIXED: u32 = 9000; // from here on outside the scrolling part
const BAR: u32 = 9000;

/// The sidebar's width, the space around a page, and the widest a page gets.
const SIDEBAR: f32 = 212.0;
const MARGIN: f32 = 28.0;
const WIDEST: f32 = 1240.0;

const ANIMATION: usize = 1;
const CAM_CHECK: usize = 2;
const COPIED: usize = 3;
const LIGHTS_FRAME: usize = 4;
/// Sent at each refresh of the screen while something glides.
const FRAME: u32 = WM_APP + 20;

/// Across the cooler's screen in the preview.
const PICTURE: f32 = 216.0;
/// The LT360 Vision's preview, in the screen's shape of 854 by 480.
const WIDE: (f32, f32) = (240.0, 135.0);
const RING_BACK: u32 = 0x090B0D;

/// The pages of the window, picked in its sidebar.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page { Home, Screen, Cooling, Lighting, Audio, Devices, Settings }
const PAGES: [(Page, &str, Icon); 7] = [(Page::Home, "Home", Icon::Home), (Page::Screen, "Screen", Icon::Screen), (Page::Cooling, "Cooling", Icon::Cooling), (Page::Lighting, "Lighting", Icon::Lighting), (Page::Audio, "Audio", Icon::Audio), (Page::Devices, "Devices", Icon::Devices), (Page::Settings, "Settings", Icon::Settings)];

pub struct Win {
    pub hwnd: H,
    pub page: Page,
    pub ui: Ui,
    pub cam: bool,
    /// Barracuda Switch, which this app took over from, is still running.
    pub old_switch: bool,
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
    /// The screen is dark: by hand, at night or while the PC is idle.
    pub dark: bool,
    /// The curve being edited, 0 for the pump and 1 for the fans, and the zone of the lights being edited.
    edit: usize,
    light: usize,
    /// The rings being edited of fans that have two, and the color a swatch changes.
    rings: usize,
    slot: usize,
    /// Where the lights are shown, and since when they move.
    light_at: Rc,
    light_start: std::time::Instant,
    /// Which kinds of pictures the gallery shows.
    filter: usize,
    /// The gallery's small pictures, by their key, and the pictures whose file is gone.
    pub thumbs: HashMap<String, Vec<u16>>,
    pub gone: Vec<String>,
    report_label: &'static str,
    test_note: &'static str,
    pub autostart: bool,
    /// Readings are drawn over the preview, as over the screen.
    pub overlay: bool,
    /// Where the button of the apps menu is, for the menu that follows it.
    rules_at: RECT,
    /// The devices whose notes were opened on the Devices page.
    notes: Vec<String>,
    icons: [H; 2],
    tracking: bool,
}

impl Drop for Win { fn drop(&mut self) { for i in self.icons { if i != 0 { unsafe { DestroyIcon(i) }; } } } }

impl Win {
    pub fn new(place: Option<RECT>) -> Win {
        const ORDINARY: u32 = 0x00CF0000;
        let hwnd = create_window("HalcyonControlWindow", "Halcyon Control", window_proc, ORDINARY, (1180.0, 744.0), 0);
        let s = display_scale();
        let icons = unsafe { [app_icon(GetSystemMetrics(49)), app_icon(GetSystemMetrics(11))] };
        unsafe {
            for (i, icon) in icons.iter().enumerate() { SendMessageW(hwnd, WM_SETICON, i, *icon); }
            if let Some(p) = place { SetWindowPos(hwnd, 0, p.l, p.t, p.r - p.l, p.b - p.t, 0x14); }
            DragAcceptFiles(hwnd, 1);
            SetTimer(hwnd, CAM_CHECK, 5000, 0);
        }
        let mut ui = Ui::new(s);
        ui.smooth = true;
        ui.c.glass = mica(hwnd);
        const TITLE_COLOR: u32 = 35; // on Windows 11; refused elsewhere
        if !ui.c.glass { unsafe { DwmSetWindowAttribute(hwnd, TITLE_COLOR, &0x0E0C0A, 4) }; }
        let mut r = RECT::default();
        unsafe { GetClientRect(hwnd, &mut r) };
        ui.c.resize(r.r, r.b);
        Win {
            hwnd, page: Page::Home, ui, cam: false, old_switch: false, products: vec![], live: vec![], scroll: 0.0, scroll_to: 0.0, gliding: None, fade: None, fade_soon: false, last_frame: std::time::Instant::now(), content: 0.0, view: Rc::default(), bar_grab: 0.0,
            editors: [Editor::new(curve::MIN_PUMP), Editor::new(0)], preview: Preview::default(), frame: 0, picture_at: (0.0, 0.0), wide: false, dark: false, edit: 0, light: 0, rings: pages::BOTH, slot: 0, light_at: Rc::default(), light_start: std::time::Instant::now(), filter: 0, thumbs: HashMap::new(), gone: vec![],
            report_label: "Copy Diagnostic Report", test_note: "", autostart: false, overlay: false, rules_at: RECT::default(), notes: vec![], icons, tracking: false,
        }
    }

    /// Size of preview frames in display pixels.
    pub fn preview_dims(&self) -> (usize, usize) {
        let s = self.ui.c.scale;
        if self.wide { ((WIDE.0 * s).round() as usize, (WIDE.1 * s).round() as usize) } else { let n = (PICTURE * s).round() as usize; (n, n) }
    }

    /// Across a thumbnail in display pixels.
    pub fn thumb_px(&self) -> usize { (crate::thumbs::SIZE * self.ui.c.scale).round() as usize }

    /// Goes to a page.
    pub fn go(&mut self, p: Page) {
        self.page = p;
        (self.scroll, self.scroll_to) = (0.0, 0.0);
        (self.fade, self.fade_soon) = (None, true);
        self.ui.used = true;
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
        // The other pages must not get the picture painted over them.
        if !matches!(self.page, Page::Home | Page::Screen) || self.dark || self.fade.is_some() || self.preview.frames.is_empty() || unsafe { IsIconic(self.hwnd) } != 0 { return; }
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

    sidebar(a, &mut w, &mut act, height);
    let u = &mut w.ui;
    let full = width - SIDEBAR;
    let inner = (full - 2.0 * MARGIN).min(WIDEST);
    let left = SIDEBAR + ((full - inner) / 2.0).floor();
    let mut top = 0.0;
    let mut banner = match a.link {
        _ if a.deep_only() => String::new(),
        Link::NotFound if !w.products.is_empty() && pages::devices(a).is_empty() => format!("Found NZXT device {}, which this app does not know yet. Please copy the diagnostic report in Settings and send it.", w.products.iter().map(|p| format!("1e71:{p}")).collect::<Vec<_>>().join(", ")),
        Link::NotFound if a.settings.had_cooler => "The cooler this app ran before is not connected. Check that its USB cable is plugged into the motherboard.".to_string(),
        Link::Failed => format!("{} Trying again every few seconds.", a.link_detail),
        _ => String::new(),
    };
    if a.deep_link == Link::Failed { banner = format!("{}{}{}: {}", banner, if banner.is_empty() { "" } else { "\n" }, a.deep_name, a.deep_detail); }
    if w.cam { banner = format!("NZXT CAM is running and will fight this app for the cooler. Quit it from its tray icon and turn off its Start with Windows option.{}{banner}", if banner.is_empty() { "" } else { "\n" }); }
    if !banner.is_empty() {
        top += 16.0;
        let h = u.c.measure(&banner, Font::Normal, Some(inner - 32.0)).1 + 22.0;
        let r = rc(left, top, inner, h);
        if u.draws(r) { u.c.round(r, 10.0, 0x3A2A17, 1.0); u.c.text(rc(left + 16.0, top + 11.0, inner - 32.0, h), &banner, Font::Normal, WARN, Align::Left, true); }
        top += h;
    }
    if let Some(tag) = a.update.clone() {
        top += 16.0;
        let r = rc(left, top, inner, 46.0);
        if u.draws(r) {
            u.c.round(r, 10.0, PICKED, 1.0);
            u.c.text(rc(left + 16.0, top, inner - 260.0, 46.0), &format!("Halcyon Control {} is out.", tag.trim_start_matches('v')), Font::Normal, TEXT, Align::Left, false);
        }
        if u.button(GET_UPDATE, rc(r.right() - 214.0, top + 6.0, 110.0, 34.0), "Download", Some(PRIMARY)) { act = Act::GetUpdate; }
        if u.button(SKIP_UPDATE, rc(r.right() - 96.0, top + 6.0, 86.0, 34.0), "Not Now", Some(RAISED)) { act = Act::SkipUpdate; }
        top += 46.0;
    }

    let y = height;

    // ---- the scrolling part ----
    let view = rc(SIDEBAR, top, full, (y - top).max(0.0));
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
    w.dark = a.dark == Some(0);
    let at = rc(left, origin + 24.0, inner, view.h);
    let bottom = match w.page {
        Page::Home => pages::home(a, &mut w, at),
        Page::Screen => pages::screen(a, &mut w, &mut act, at),
        Page::Cooling => pages::cooling(a, &mut w, at),
        Page::Lighting => pages::lighting(a, &mut w, &mut act, at),
        Page::Audio => pages::audio(a, &mut w, at),
        Page::Devices => pages::devices_page(a, &mut w, at),
        Page::Settings => pages::settings(a, &mut w, &mut act, at),
    } + 24.0;
    w.content = bottom - origin;
    if ev == Ev::Draw {
        let vp = w.ui.c.to_px(view);
        if w.fade_soon && dirty.holds(&view) {
            w.fade_soon = false;
            w.fade = Some(Fade { start: std::time::Instant::now(), px: w.ui.c.copy_out(vp), at: vp });
        }
        if let Some(f) = &w.fade { let (k, dy) = f.level(w.ui.c.scale); w.ui.c.fade_in(f.at, &f.px, dy, BACK, k, w.ui.c.to_px(dirty)); }
    }

    w.ui.set_view(rc(0.0, 0.0, width, height));
    device_names(a, &mut w.ui, height);

    // The wheel only sets where to scroll to; the frames that follow draw it.
    let named = w.ui.hot == DEVICES;
    let redraw = w.ui.end() && !matches!(ev, Ev::Wheel(_));
    // The names come and go over other things, which have to be drawn too.
    if named != (w.ui.hot == DEVICES) { w.ui.redraw_area = None; }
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

/// How many devices answer, for the line at the top of a page and in the tray's panel, and its dot.
pub fn connected_line(a: &App) -> (String, u32) {
    let found = pages::devices(a);
    let n = found.iter().filter(|d| d.running).count();
    let many = format!("{n} device{}", if n == 1 { "" } else { "s" });
    match a.link {
        _ if n > 0 && a.demo => (format!("{many}, demo"), LIVE),
        _ if n > 0 => (format!("{many} running"), if found.iter().any(|d| d.problem) { BAD } else { ACCENT }),
        Link::Searching => ("Looking for devices".into(), MUTED),
        Link::Failed => ("Connection problem".into(), BAD),
        _ if !found.is_empty() => ("No device turned on".into(), IDLE_DOT),
        _ => ("No device connected".into(), IDLE_DOT),
    }
}

const BAD: u32 = 0xE5705F;
const IDLE_DOT: u32 = 0x4A525C;

/// The pages, the profiles and the devices connected, along the left edge.
fn sidebar(a: &App, w: &mut Win, act: &mut Act, height: f32) {
    let u = &mut w.ui;
    let all = rc(0.0, 0.0, SIDEBAR, height);
    if u.draws(all) {
        u.c.fill(all, SIDE);
        u.c.fill(rc(SIDEBAR - 1.0, 0.0, 1.0, height), 0x1C2026);
    }
    let (x, iw) = (12.0, SIDEBAR - 25.0);
    let mut y = 18.0;
    let mut go = None;
    let found = pages::devices(a);
    let new = found.iter().filter(|d| pages::is_new(a, d)).count();
    // Only pages with something to show; the one that is open stays until another is picked.
    for (i, (page, name, icon)) in PAGES.into_iter().enumerate().filter(|(_, p)| p.0 == w.page || pages::has(a, p.0)) {
        let (id, r) = (NAV + i as u32, rc(x, y, iw, 44.0));
        if u.press(id, r) { go = Some(page); }
        if u.draws(r) {
            let lit = u.hover(id, r);
            let k = u.ease_in(EASE_OWN | id as u64, (w.page == page) as u8 as f32, 0.02, r);
            if lit > 0.0 { u.c.round(r, 10.0, 0x171B20, lit); }
            if k > 0.0 { u.c.round(r, 10.0, 0x1A2F34, k); }
            let color = mix(mix(SOFT, TEXT, lit), ON_PICKED, k);
            u.icon(icon, rc(r.x + 14.0, r.y + 12.0, 20.0, 20.0), color);
            u.c.text(rc(r.x + 46.0, r.y, r.w - 50.0, r.h), name, Font::Medium, color, Align::Left, false);
            if page == Page::Devices && new > 0 {
                let t = format!("{new} New");
                let tw = u.c.measure(&t, Font::Small, None).0 + 16.0;
                let b = rc(r.right() - tw - 10.0, r.y + 12.0, tw, 20.0);
                u.c.round(b, 10.0, 0x3A2A17, 1.0);
                u.c.text(b, &t, Font::Small, LIVE, Align::Center, false);
            }
            u.ring(id, r, 10.0);
        }
        y += 48.0;
    }

    // From the lower end up: how many devices there are, then as many profiles as fit. Resting on the number names them.
    let r = rc(x, height - 12.0 - 32.0, iw, 32.0);
    let devices_top = r.y - 10.0;
    if u.draws(rc(x, devices_top, iw, 1.0)) { u.c.fill(rc(x, devices_top, iw, 1.0), 0x1C2026); }
    if !found.is_empty() && u.press(DEVICES, r) { go = Some(Page::Devices); }
    if u.draws(r) {
        let n = found.iter().filter(|d| d.running).count();
        let (t, dot) = if found.is_empty() { (connected_line(a).0, IDLE_DOT) }
            else { (format!("{n} Device{} Running", if n == 1 { "" } else { "s" }), if found.iter().any(|d| d.problem) { BAD } else { ACCENT }) };
        let lit = if found.is_empty() { 0.0 } else { u.hover(DEVICES, r) };
        if lit > 0.0 { u.c.round(r, 8.0, 0x171B20, lit); }
        u.c.disc(x + 9.5, r.y + 16.5, 3.5, dot);
        u.c.text(rc(x + 21.0, r.y, iw - 25.0, r.h), &t, Font::Fine, mix(MUTED, TEXT, lit), Align::Left, false);
        u.ring(DEVICES, r, 8.0);
    }

    let names: Vec<&str> = a.settings.profiles.iter().map(|p| p.name.as_str()).collect();
    const ROW: f32 = 42.0;
    const HEAD: f32 = 32.0;
    let room = ((devices_top - 14.0 - y - HEAD) / ROW).floor().max(0.0) as usize;
    let shown = if names.len() <= room { names.len() } else { room.saturating_sub(1) };
    // One row for a button: to save the first profile, or to reach those that do not fit.
    let button = if names.is_empty() { Some("Save Current\u{2026}") } else if shown < names.len() { Some("All Profiles\u{2026}") } else { None }.filter(|_| room > 0);
    let mut py = devices_top - 14.0 - (shown + button.is_some() as usize) as f32 * ROW - HEAD;
    let mut menu = None;
    u.label(rc(x + 6.0, py, 100.0, 24.0), "PROFILE", Font::Small, DIM, Align::Left);
    let more = rc(x + iw - 30.0, py, 30.0, 24.0);
    if u.press(PROFILE_MENU, more) { menu = Some(more); }
    if u.draws(more) {
        let lit = u.hover(PROFILE_MENU, more);
        if lit > 0.0 { u.c.round(more, 7.0, RAISED, lit); }
        u.icon(Icon::More, rc(more.x + 7.0, more.y + 4.0, 16.0, 16.0), mix(MUTED, TEXT, lit));
        u.ring(PROFILE_MENU, more, 7.0);
    }
    py += HEAD;
    for (i, name) in names.iter().take(shown).enumerate() {
        let (id, r) = (PROFILES + i as u32, rc(x, py, iw, 38.0));
        let on = *name == a.settings.profile;
        if u.press(id, r) { *act = Act::UseProfile(i); }
        if u.draws(r) {
            let lit = u.hover(id, r);
            let k = u.ease_in(EASE_OWN | id as u64, on as u8 as f32, 0.02, r);
            if lit > 0.0 { u.c.round(r, 8.0, 0x171B20, lit); }
            if k > 0.0 { u.c.round(r, 8.0, PICKED_EDGE, k); u.c.round(r.grow(-1.0), 7.0, mix(SIDE, CARD, k), k); }
            u.c.disc(r.x + 16.0, r.y + 19.0, 4.0, mix(IDLE_DOT, ACCENT, k));
            u.c.text(rc(r.x + 30.0, r.y, r.w - 36.0, r.h), name, Font::Normal, mix(mix(MUTED, TEXT, lit), TEXT, k), Align::Left, false);
            u.ring(id, r, 8.0);
        }
        py += ROW;
    }
    if let Some(t) = button {
        let r = rc(x, py, iw, 38.0);
        if u.quiet_button(PROFILE_MENU + 1, r, t) { menu = Some(r); }
    }
    if let Some(r) = menu.filter(|_| !a.picking) { *act = Act::ProfileMenu(u.c.to_px(r)); }
    if let Some(p) = go { if p != w.page { w.go(p); } }
}

/// The names of the devices, over everything else, while the mouse or the keyboard is on their number.
fn device_names(a: &App, u: &mut Ui, height: f32) {
    if u.hot != DEVICES && !(u.keys && u.focus == DEVICES) { return; }
    const ROW: f32 = 26.0;
    let found = pages::devices(a);
    let lines: Vec<(String, u32)> = found.into_iter().map(|d| if d.problem { (format!("{}: Connection Problem", d.name), BAD) } else if d.running { (d.name, ACCENT) } else { (format!("{}: Off", d.name), IDLE_DOT) }).collect();
    let widest = lines.iter().map(|l| u.c.measure(&l.0, Font::Normal, None).0).fold(0.0, f32::max);
    let h = lines.len() as f32 * ROW + 16.0;
    let r = rc(12.0, height - 12.0 - 32.0 - 6.0 - h, (widest + 52.0).max(SIDEBAR - 25.0), h);
    if lines.is_empty() || !u.draws(r) { return; }
    u.c.round(r, 10.0, CHOSEN, 1.0);
    u.c.round(r.grow(-1.0), 9.0, CARD, 1.0);
    for (i, (name, dot)) in lines.iter().enumerate() {
        let y = r.y + 8.0 + i as f32 * ROW;
        u.c.disc(r.x + 17.5, y + ROW / 2.0 + 0.5, 3.5, *dot);
        u.c.text(rc(r.x + 32.0, y, r.w - 40.0, ROW), name, Font::Normal, TEXT, Align::Left, false);
    }
}

use crate::menu::{self, check, gray, item, Entry};

/// Shows a menu under a place in the window and returns the number of the item picked, or 0.
fn menu_at(owner: H, entries: Vec<Entry>, at: RECT) -> usize {
    let (mut a, mut b) = (POINT { x: at.l, y: at.t }, POINT { x: at.r, y: at.b });
    unsafe { ClientToScreen(owner, &mut a); ClientToScreen(owner, &mut b); }
    menu::pick(owner, RECT { l: a.x, t: a.y, r: b.x, b: b.y }, entries)
}

pub enum ProfileChoice { Use(usize), New, Update, Rename, Delete }

pub fn profile_menu(owner: H, at: RECT, names: &[String], active: &str) -> Option<ProfileChoice> {
    let mut m: Vec<Entry> = names.iter().enumerate().map(|(i, n)| check(100 + i, n.clone(), n == active)).collect();
    if !names.is_empty() { m.push(Entry::Sep); }
    m.push(item(1, "Save Current as New Profile…"));
    if !active.is_empty() {
        m.push(item(2, format!("Update \"{active}\" to Current")));
        m.push(item(3, format!("Rename \"{active}\"…")));
        m.push(item(4, format!("Delete \"{active}\"")));
    }
    match menu_at(owner, m, at) { 0 => None, 1 => Some(ProfileChoice::New), 2 => Some(ProfileChoice::Update), 3 => Some(ProfileChoice::Rename), 4 => Some(ProfileChoice::Delete), n => Some(ProfileChoice::Use(n - 100)) }
}

pub enum RuleChoice { Remove(usize), Add(String), Browse }

/// The apps that switch, each with a way to remove it, and the running apps to add.
pub fn rules_menu(owner: H, at: RECT, rules: &[halcyon::settings::Rule], running: &[String]) -> Option<RuleChoice> {
    use halcyon::settings::Target;
    let mut m = vec![];
    for (i, r) in rules.iter().enumerate() {
        let to = match &r.target { Target::Profile(p) => p.clone(), Target::Picture(p) => p.rsplit(['\\', '/']).next().unwrap_or(p).to_string() };
        m.push(Entry::Sub(format!("{}  →  {}", r.app, to), vec![item(100 + i, "Remove")]));
    }
    if !rules.is_empty() { m.push(Entry::Sep); }
    let mut add: Vec<Entry> = running.iter().take(40).enumerate().map(|(i, n)| item(1000 + i, n.clone())).collect();
    if !running.is_empty() { add.push(Entry::Sep); }
    add.push(item(1, "Browse…"));
    m.push(Entry::Sub("Add App".into(), add));
    match menu_at(owner, m, at) {
        0 => None,
        1 => Some(RuleChoice::Browse),
        n if n >= 1000 => running.get(n - 1000).map(|a| RuleChoice::Add(a.clone())),
        n => Some(RuleChoice::Remove(n - 100)),
    }
}

/// What an app switches to: a profile or a saved picture.
pub fn target_menu(owner: H, at: RECT, app: &str, profiles: &[String], saved: &[halcyon::settings::Saved]) -> Option<halcyon::settings::Target> {
    use halcyon::settings::Target;
    let mut m = vec![gray(format!("While {app} runs, switch to:"))];
    m.extend(profiles.iter().enumerate().map(|(i, p)| item(100 + i, format!("Profile: {p}"))));
    if !profiles.is_empty() && !saved.is_empty() { m.push(Entry::Sep); }
    m.extend(saved.iter().enumerate().map(|(i, s)| item(1000 + i, format!("Picture: {}", s.path.rsplit(['\\', '/']).next().unwrap_or(&s.path)))));
    match menu_at(owner, m, at) {
        0 => None,
        n if n >= 1000 => saved.get(n - 1000).map(|s| Target::Picture(s.path.clone())),
        n => profiles.get(n - 100).map(|p| Target::Profile(p.clone())),
    }
}

/// An hour of the day, for the night.
pub fn hour_menu(owner: H, at: RECT, now: u32) -> Option<u32> {
    let mut m = vec![];
    for h in 0..24u32 {
        if h == 12 { m.push(Entry::Column); } // two columns
        m.push(check(100 + h as usize, format!("{h:02}:00"), h == now));
    }
    match menu_at(owner, m, at) { 0 => None, n => Some((n - 100) as u32) }
}

/// What to add to the gallery: 1 for a file, 2 for a web page.
pub fn add_menu(owner: H, at: RECT) -> usize { menu_at(owner, vec![item(1, "GIF, Image or Video\u{2026}"), item(2, "Web Page\u{2026}")], at) }

/// Windows' own color window.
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
        c.flags = 1 | 2; // start with this color, fully open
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
            (*(l as *mut MINMAXINFO)).min_track = POINT { x: (940.0 * s) as i32, y: (560.0 * s) as i32 };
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
                LIGHTS_FRAME => {
                    KillTimer(h, wp);
                    // While a page fades in, the timer only comes again.
                    let now = a.win.as_ref().filter(|w| w.page == Page::Lighting && IsIconic(h) == 0 && IsWindowVisible(h) != 0).map(|w| (w.light_at, w.fade.is_none() && !w.fade_soon));
                    match now { Some((r, true)) => draw_now(a, r), Some(_) => { SetTimer(h, LIGHTS_FRAME, 100, 0); } None => {} }
                }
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
