//! Kraken Control. While its window is closed, this program is one thread that talks to the cooler
//! and one that waits for the tray icon. The window and everything it needs exist only while it is open.
#![windows_subsystem = "windows"]

mod apps;
mod picker;
mod gpu;
mod overlay;
mod prompt;
mod update;
mod web;
mod window;

use kraken::area::Area;
use kraken::cpu::{self, Reading};
use kraken::curve::Channel;
use kraken::device::{Device, LcdKind, Status};
use kraken::media::{self, MediaFile};
use kraken::paint;
use kraken::settings::{media_cache, Look, NightMode, Settings, Target};
use kraken::util::*;
use kraken::win::*;
use kraken::worker::{Event, Link, Worker, MEDIA_FILE};
use kraken::{deepcool, diag, layout, sim, ui, usb};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use window::Win;

/// What other threads report to the window thread.
pub enum Msg {
    Worker(Event),
    /// Frames for the preview, with their delays in hundredths of a second.
    Preview(u32, Preview),
    Progress(u32, f64),
    Converted { job: u32, kind: LcdKind, path: String, area: Option<Area>, note: String },
    Failed(u32, String),
    Picked(Option<String>),
    /// The picture is read, so the "Position and Size" window can open.
    AreaReady(MediaFile, Area, Option<(usize, usize)>),
    AreaChosen(Option<Area>),
    /// From the web page window: show this page on the screen.
    WebChosen(String),
    /// A picture of the page on the screen, as a PNG file.
    WebPicture(Vec<u8>),
    WebProblem(String),
    WebLoaded,
    /// From the LCD designer's page: a name, a line break, then what goes with it.
    Designer(String),
    /// An answer for the designer's page, once a file window has closed.
    DesignerReply(String, String),
    /// From the DeepCool LT360 Vision's screen.
    Deep(deepcool::Event),
    /// A newer version is out, by its tag.
    Update(String),
    /// A program was chosen to switch profiles for.
    PickedApp(Option<String>),
}

#[derive(Default)]
/// Frames are size x size, or size x height for a wide screen.
pub struct Preview { pub size: usize, pub height: usize, pub frames: Vec<Vec<u16>>, pub delays: Vec<u32> }

/// Sends a message and wakes the window thread.
#[derive(Clone)]
pub struct Tell { tx: Sender<Msg>, host: H }
impl Tell { pub fn send(&self, m: Msg) { let _ = self.tx.send(m); unsafe { PostMessageW(self.host, NEWS, 0, 0) }; } }

/// Work that opens or closes windows. It runs when nothing else is using the app's data.
pub enum Act {
    None,
    Quit,
    Close,
    ChooseFile,
    ChooseArea,
    /// Opens the "Position and Size" window for a picture read on another thread.
    OpenPicker(MediaFile, Area, Option<(usize, usize)>),
    /// The menu of saved pictures, at this place in the window.
    SavedMenu(RECT),
    WebPage,
    /// The LCD designer's window.
    OpenDesigner,
    /// The drop-down for what the screen shows, at this place in the window.
    ShowMenu(RECT),
    Temperature,
    Fill(bool),
    /// Pictures a second of the web page.
    FrameRate(u32),
    /// Quarter turns clockwise.
    Turn(i32),
    CopyReport,
    Color { fans: bool, index: Option<usize>, color: u32 },
    Tray,
    /// The menus of profiles and of apps that switch them, at this place in the window.
    ProfileMenu(RECT),
    RulesMenu(RECT),
    /// What to switch to while this program runs.
    RuleTarget(String),
    UseProfile(usize),
    Overlay(bool),
    /// The menu of hours for the start (true) or end of the night.
    HourMenu(bool, RECT),
    GetUpdate,
    SkipUpdate,
}

/// A program from the list is running: what to go back to when it closes.
pub struct Auto { app: String, before: Look, profile: String }

pub struct App {
    pub host: H,
    pub settings: Settings,
    pub worker: Worker,
    /// The DeepCool LT360 Vision's screen, which shows the same as the Kraken's.
    pub deep: deepcool::Screen,
    pub deep_link: Link,
    pub deep_detail: String,
    pub demo: bool,
    pub exe: String,
    rx: Receiver<Msg>,
    pub tell: Tell,
    tray_icon: H,
    pub link: Link,
    pub link_detail: String,
    pub status: Option<Status>,
    /// The Lian Li hub's name, or why it does not drive the fans; None while the fans are on the Kraken.
    pub hub: Option<Result<String, String>>,
    pub cpu: Option<f64>,
    pub cpu_now: Reading,
    pub lights: Option<(usize, usize)>,
    /// The cooler's own brightness and rotation.
    panel: (i32, i32),
    /// Whether the cooler has told its brightness yet.
    panel_seen: bool,
    /// The line under the picture, and whether it is a problem.
    pub info: (String, bool),
    pub progress: Option<f64>,
    sent_note: String,
    /// Count conversions and previews, so a slow old one cannot overwrite a newer one.
    convert_job: Arc<AtomicU32>,
    preview_job: Arc<AtomicU32>,
    pub picking: bool,
    pub win: Option<Win>,
    place: Option<RECT>,
    /// What the drop-down shows while a choice is not applied yet.
    choice: Option<window::Show>,
    pub auto: Option<Auto>,
    /// The brightness the night or idle schedule holds the screen at.
    pub dark: Option<i32>,
    /// A newer version, by its tag, and whether the tray said so.
    pub update: Option<String>,
    update_told: bool,
}

const NEWS: u32 = WM_APP;
const TRAY: u32 = WM_APP + 1;
pub const SAVE_TIMER: usize = 1;
pub const PUMP_TIMER: usize = 2;
pub const FAN_TIMER: usize = 3;
const APPS_TIMER: usize = 4;
const SCHEDULE_TIMER: usize = 5;
const UPDATE_TIMER: usize = 6;

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

/// Runs something with the app's data, then whatever window work it asked for.
/// Does nothing while the data is in use, which happens when Windows calls back during our own calls.
pub fn with_app(f: impl FnOnce(&mut App) -> Act) { perform(ask(f)); }

/// The same, leaving the window work to the caller.
pub fn ask(f: impl FnOnce(&mut App) -> Act) -> Act { APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f))).unwrap_or(Act::None) }

/// Drop-down and tray menus are Windows' own; this makes them dark, like the rest of the app.
/// Windows has no documented way for menus, so this uses the one File Explorer and many apps use (uxtheme 135 and 136),
/// and does nothing where it is not there.
fn dark_menus() {
    unsafe {
        let dll = LoadLibraryExW(wide("uxtheme.dll").as_ptr(), 0, 0x800);
        if dll == 0 || diag::windows_build() < 18362 { return; }
        let (set, flush) = (GetProcAddress(dll, 135 as *const u8), GetProcAddress(dll, 136 as *const u8));
        if set == 0 || flush == 0 { return; }
        const FORCE_DARK: i32 = 2;
        let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
        let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
        set(FORCE_DARK);
        flush();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |s: &str| args.iter().any(|a| a == s);
    if args.first().is_some_and(|a| a == "--pick") { return pick_file(&args); }
    // --demo simulates a Kraken; --lt360 adds a simulated LT360 Vision and --no-kraken leaves the Kraken out.
    let demo = has("--demo");
    // KRAKEN_DEMO_NAME=x runs a second demo beside the first, with its own folder (for testing).
    let other = std::env::var("KRAKEN_DEMO_NAME").ok().filter(|n| demo && !n.is_empty() && n.len() <= 16 && n.chars().all(|c| c.is_ascii_alphanumeric()));
    let suffix = match &other { Some(n) => format!(".Demo.{n}"), None if demo => ".Demo".to_string(), None => String::new() };
    if demo { let _ = FOLDER.set(std::env::temp_dir().join(format!("KrakenControlDemo{}", other.as_deref().unwrap_or("")))); }
    std::panic::set_hook(Box::new(|e| {
        log(&format!("Crash: {e}"));
        message(0, &format!("Kraken Control ran into a problem and has to close.\n\nDetails: {}", log_path().display()), "Kraken Control", 0x10);
    }));
    unsafe {
        let show = CreateEventW(std::ptr::null(), 0, 0, wide(&format!("KrakenControl.Show{suffix}")).as_ptr());
        CreateMutexW(std::ptr::null(), 0, wide(&format!("KrakenControl.Single{suffix}")).as_ptr());
        const ALREADY_EXISTS: u32 = 183;
        if last_error() == ALREADY_EXISTS {
            // Already running: bring that window up. It may have no tray icon to click.
            if !has("--minimized") { AllowSetForegroundWindow(u32::MAX); SetEvent(show); }
            return;
        }
        let quit = CreateEventW(std::ptr::null(), 0, 0, wide(&format!("{}{suffix}", kraken::install::QUIT_EVENT)).as_ptr());
        log(&format!("Started, version {}, Windows {}{}", kraken::VERSION, diag::windows_version(), if demo { ", demo" } else { "" }));
        dark_menus();
        start(demo, demo && has("--lt360"), demo && has("--no-kraken"));
        if demo && has("--update-test") { with_app(|a| { a.tell.send(Msg::Update("v9.9.9".into())); Act::None }); }
        if demo && has("--designer") { perform(Act::OpenDesigner); }
        if !has("--minimized") { open_window(); }
        if let Some(f) = args.iter().find(|a| !a.starts_with("--") && Path::new(a).is_file()) { with_app(|a| { a.open_media(f, true, None); Act::None }); }

        let signals = [show, quit];
        loop {
            let mut m: MSG = std::mem::zeroed();
            while PeekMessageW(&mut m, 0, 0, 0, 1) != 0 {
                const WM_QUIT: u32 = 0x12;
                if m.msg == WM_QUIT { return; }
                if web::key(&m) { continue; }
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            const ALL_INPUT: u32 = 0x4FF;
            const ALSO_EARLIER_INPUT: u32 = 4;
            match MsgWaitForMultipleObjectsEx(2, signals.as_ptr(), u32::MAX, ALL_INPUT, ALSO_EARLIER_INPUT) { 0 => open_window(), 1 => perform(Act::Quit), _ => {} }
        }
    }
}

fn start(demo: bool, lt360: bool, no_kraken: bool) {
    let host = unsafe {
        let class = wide("KrakenControlHost");
        let inst = GetModuleHandleW(std::ptr::null());
        RegisterClassW(&WNDCLASSW { style: 0, proc: host_proc, cls_extra: 0, wnd_extra: 0, instance: inst, icon: 0, cursor: 0, background: 0, menu: std::ptr::null(), name: class.as_ptr() });
        // An ordinary window that is never shown: Windows tells it about sleep, sign-out and a restarted taskbar.
        CreateWindowExW(0, class.as_ptr(), wide("Kraken Control").as_ptr(), 0, 0, 0, 0, 0, 0, 0, inst, std::ptr::null_mut())
    };
    let (tx, rx) = channel();
    let tell = Tell { tx, host };
    let t = tell.clone();
    let tell_worker = move |e| t.send(Msg::Worker(e));
    let t = tell.clone();
    let tell_deep = move |e| t.send(Msg::Deep(e));
    let deep = if demo {
        let screen = deepcool::SimScreen::default();
        screen.0.lock().unwrap().save_to = Some(folder().join("lt360.jpg"));
        deepcool::Screen::start(move || Ok(lt360.then(|| Box::new(screen.clone()) as Box<dyn deepcool::Pipe>)), sim::cpu, tell_deep)
    } else {
        let mut sensor = cpu::Reader::new(cpu::SHARED_NAME);
        deepcool::Screen::start(deepcool::open_usb, move || sensor.read(), tell_deep)
    };
    let worker = if demo && no_kraken {
        Worker::start(|| Ok(None), || Ok(None), sim::cpu, tell_worker)
    } else if demo {
        let pipe = sim::SimPipe::default();
        pipe.sim.lock().unwrap().save_live = Some(folder().join("live.jpg"));
        let hub = kraken::lianli::SimHub::default();
        Worker::start(move || Device::new(Box::new(pipe.clone())).map(Some), move || kraken::lianli::Hub::new(Box::new(hub.clone()), 0xA102).map(Some), sim::cpu, tell_worker)
    } else {
        let mut sensor = cpu::Reader::new(cpu::SHARED_NAME);
        Worker::start(|| usb::Usb::open()?.map(|u| Device::new(Box::new(u))).transpose(), kraken::lianli::UsbHub::open, move || sensor.read(), tell_worker)
    };
    let settings = Settings::load();
    let mut app = App {
        host, worker, deep, deep_link: Link::Searching, deep_detail: String::new(), demo, rx, tell, tray_icon: ui::app_icon(unsafe { GetSystemMetrics(49) }), link: Link::Searching, link_detail: String::new(), status: None, hub: None,
        exe: std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        cpu: None, cpu_now: Reading::default(), lights: None, panel: (50, 0), panel_seen: false, info: (String::new(), false), progress: None, sent_note: String::new(),
        convert_job: Default::default(), preview_job: Default::default(), picking: false, win: None, place: None, choice: None, settings,
        auto: None, dark: None, update: None, update_told: false,
    };
    app.worker.use_hub(app.settings.lian_li);
    app.send_speed(Channel::Pump);
    app.send_speed(Channel::Fan);
    app.send_lights();
    let s = &app.settings;
    if s.brightness >= 0 || s.orientation >= 0 { app.worker.set_panel(s.brightness, s.orientation); }
    web::set_frame_rate(s.web_fps);
    let mut convert = false;
    app.deep_sync();
    if s.screen == LcdKind::Web { app.worker.show(LcdKind::Web); web::show(&s.web, app.screen_canvas(), app.frames(), app.tell.clone()); }
    else if s.screen == LcdKind::Temperature { app.worker.show(s.screen); }
    else if s.screen != LcdKind::None {
        // Without the converted picture, which an app's picture replaced at the last quit, make it again.
        convert = !media_cache().is_file() && Path::new(&s.media).is_file();
        if !convert { app.show_stored(); }
    }
    if app.settings.show_tray { app.tray(0, None); }
    app.check_schedule();
    app.arm_timers();
    unsafe { SetTimer(app.host, UPDATE_TIMER, 20_000, 0) };
    APP.with(|a| *a.borrow_mut() = Some(app));
    if convert { with_app(|a| { a.reconvert(); Act::None }); }
}

fn open_window() {
    with_app(|a| {
        if let Some(w) = &a.win {
            unsafe {
                if IsIconic(w.hwnd) != 0 { ShowWindow(w.hwnd, 9); }
                SetForegroundWindow(w.hwnd);
            }
            return Act::None;
        }
        a.info = Default::default();
        a.progress = None;
        a.win = Some(Win::new(a.place));
        let wide = a.preview_wide();
        let on = !a.demo && kraken::util::autostart::is_on(&a.exe);
        if let Some(w) = &mut a.win { w.wide = wide; w.autostart = on; }
        a.worker.watch(true);
        web::watch(true);
        let s = &a.settings;
        if matches!(s.screen, LcdKind::Gif | LcdKind::Static) {
            if Path::new(&s.media).is_file() { let (p, area) = (s.media.clone(), s.area); a.open_media(&p, false, area); }
        } else if s.screen == LcdKind::None { a.info.0 = "Drop a GIF, image or video here, or choose one.".into(); }
        else if s.screen == LcdKind::Web { a.info.0 = "Showing a web page.".into(); web::picture_again(); }
        a.check_cam();
        Act::None
    });
    let h = APP.with(|a| a.borrow().as_ref().and_then(|a| a.win.as_ref().map(|w| w.hwnd))).unwrap_or(0);
    unsafe { ShowWindow(h, 1); SetForegroundWindow(h); }
}

pub fn perform(act: Act) {
    match act {
        Act::None => {}
        Act::Quit | Act::Close => {
            let mut quit = matches!(act, Act::Quit);
            let mut h = 0;
            with_app(|a| {
                quit |= !a.settings.keep_running;
                if quit {
                    a.leave_auto();
                    // The cooler keeps what it was last told: do not leave it dark with nothing to light it again.
                    if a.dark.take().is_some() { a.send_panel(); }
                }
                a.settings.save();
                if let Some(w) = a.win.take() {
                    h = w.hwnd;
                    let mut r = RECT::default();
                    unsafe { if IsIconic(h) == 0 && GetWindowRect(h, &mut r) != 0 { a.place = Some(r); } }
                    a.preview_job.fetch_add(1, Ordering::Relaxed);
                    a.worker.watch(false);
                    web::watch(false);
                }
                if quit { a.convert_job.fetch_add(1, Ordering::Relaxed); a.tray(2, None); }
                else if a.settings.show_tray && !a.settings.tray_hint_shown {
                    a.settings.tray_hint_shown = true;
                    a.settings.save();
                    a.tray(1, Some(("Kraken Control is still running", "Right-click the tray icon to quit.")));
                }
                Act::None
            });
            unsafe { if h != 0 { DestroyWindow(h); } }
            if quit {
                web::stop();
                overlay::stop();
                APP.with(|a| a.borrow_mut().take()); // ends the worker, which hands the speeds over to the cooler
                unsafe { PostQuitMessage(0) };
            }
        }
        Act::ChooseFile => with_app(|a| {
            let Some(w) = a.win.as_ref().filter(|_| !a.picking) else { return Act::None };
            // The file window loads a lot of Windows' own code, so it runs in a program of its own that ends with it.
            let (exe, tell, owner) = (a.exe.clone(), a.tell.clone(), w.hwnd.to_string());
            let dir = Path::new(&a.settings.media).parent().map(PathBuf::from).unwrap_or_default();
            unsafe { AllowSetForegroundWindow(u32::MAX) };
            a.picking = true;
            std::thread::spawn(move || {
                let out = std::process::Command::new(exe).arg("--pick").arg(owner).arg(dir).output();
                if let Err(e) = &out { log(&format!("File window: {e}")); }
                tell.send(Msg::Picked(out.ok().and_then(|o| String::from_utf8(o.stdout).ok()).filter(|s| !s.is_empty())));
            });
            Act::None
        }),
        Act::ChooseArea => with_app(|a| {
            let s = &a.settings;
            if !Path::new(&s.media).is_file() { a.set_info("Choose a GIF or image first.", false); return Act::None; }
            // A video takes a moment to read, so it is read on another thread.
            let (path, area, fill, tell) = (s.media.clone(), s.area, s.fill, a.tell.clone());
            let shape = a.deep_only().then(|| deepcool::canvas(a.turns()));
            a.picking = true;
            std::thread::spawn(move || match MediaFile::open(Path::new(&path)) {
                Ok(m) => {
                    let (w, h, aspect) = (m.width as f64, m.height as f64, shape.map_or(1.0, |(sw, sh)| sw as f64 / sh as f64));
                    let start = area.unwrap_or(if fill { Area::filled_for(w, h, aspect) } else { Area::whole_for(w, h, aspect) });
                    tell.send(Msg::AreaReady(m, start, shape));
                }
                Err(e) => { tell.send(Msg::AreaChosen(None)); tell.send(Msg::Failed(0, e)); }
            });
            Act::None
        }),
        Act::OpenPicker(m, start, shape) => {
            let Some((owner, tell)) = APP.with(|a| a.borrow().as_ref().and_then(|a| a.win.as_ref().map(|w| (w.hwnd, a.tell.clone())))) else {
                with_app(|a| { a.picking = false; Act::None });
                return;
            };
            picker::open(owner, m, start, shape, tell);
        }
        Act::SavedMenu(r) => {
            let Some((owner, saved, now)) = APP.with(|a| a.borrow().as_ref().and_then(|a| a.win.as_ref().map(|w| (w.hwnd, a.settings.saved.clone(), a.settings.media.clone())))) else { return };
            let Some(choice) = window::saved_menu(owner, r, &saved, &now) else { return };
            with_app(|a| {
                match choice {
                    window::SavedChoice::Show(i) => if let Some(s) = a.settings.saved.get(i).cloned() {
                        if !Path::new(&s.path).is_file() { a.set_info("That file is gone. It was moved or deleted.", true); return Act::None; }
                        a.settings.fill = s.fill;
                        a.open_media(&s.path, true, s.area);
                    },
                    window::SavedChoice::Forget(i) => if i < a.settings.saved.len() { a.settings.saved.remove(i); a.save_soon(); a.redraw(); },
                }
                Act::None
            });
        }
        Act::WebPage => {
            let Some((url, tell)) = APP.with(|a| a.borrow().as_ref().map(|a| (a.settings.web_custom.clone(), a.tell.clone()))) else { return };
            web::open_setup(&url, tell);
        }
        Act::OpenDesigner => {
            let Some((canvas, tell)) = APP.with(|a| a.borrow().as_ref().map(|a| (a.cooler_canvas(), a.tell.clone()))) else { return };
            web::open_designer(canvas, tell);
        }
        Act::ShowMenu(r) => {
            let Some((owner, now, deep_only)) = APP.with(|a| a.borrow().as_ref().and_then(|a| a.win.as_ref().map(|w| (w.hwnd, a.showing(), a.deep_only())))) else { return };
            let Some(show) = window::show_menu(owner, r, now, deep_only) else { return };
            let next = ask(|a| {
                a.choice = Some(show);
                a.redraw();
                match show {
                    window::Show::Temperature => Act::Temperature,
                    window::Show::Web if a.settings.web_custom.is_empty() => Act::WebPage,
                    window::Show::Web => { let u = a.settings.web_custom.clone(); a.show_web(u); Act::None }
                    window::Show::Designer => { a.show_web(layout::URL.to_string()); Act::OpenDesigner }
                    window::Show::Picture if Path::new(&a.settings.media).is_file() && !matches!(a.settings.screen, LcdKind::Gif | LcdKind::Static) => {
                        let (p, area) = (a.settings.media.clone(), a.settings.area);
                        a.open_media(&p, true, area);
                        Act::None
                    }
                    window::Show::Picture if matches!(a.settings.screen, LcdKind::Gif | LcdKind::Static) => Act::None,
                    window::Show::Picture => Act::ChooseFile,
                }
            });
            perform(next);
        }
        Act::Temperature => with_app(|a| { a.show_temperature(); Act::None }),
        Act::Fill(f) => with_app(|a| { a.set_fill(f); Act::None }),
        Act::FrameRate(n) => with_app(|a| { a.settings.web_fps = n; web::set_frame_rate(n); a.save_soon(); a.redraw(); Act::None }),
        Act::Turn(t) => with_app(|a| { a.set_turns(t); Act::None }),
        Act::CopyReport => {
            let deep = APP.with(|a| a.borrow().as_ref().map(|a| a.deep_state())).unwrap_or_default();
            let text = diag::report().replacen("\r\n\r\nLog:", &format!("\r\nGraphics card: {}\r\n{}: {deep}\r\n\r\nLog:", gpu::describe(), deepcool::NAME), 1);
            with_app(|a| { if let Some(w) = &mut a.win { w.say_copied(diag::copy_to_clipboard(w.hwnd, &text)); } Act::None });
        }
        Act::Color { fans, index, color } => {
            let owner = APP.with(|a| a.borrow().as_ref().and_then(|a| a.win.as_ref().map(|w| w.hwnd))).unwrap_or(0);
            let Some(c) = window::pick_color(owner, color) else { return };
            with_app(|a| {
                let l = if fans { &mut a.settings.fan_light } else { &mut a.settings.ring_light };
                match index { Some(i) if i < l.colors.len() => l.colors[i] = c, None => l.colors.push(c), _ => {} }
                a.lights_changed();
                a.redraw();
                Act::None
            });
        }
        Act::Tray => with_app(|a| { a.tray(if a.settings.show_tray { 0 } else { 2 }, None); Act::None }),
        Act::UseProfile(i) => with_app(|a| { a.use_profile(i); Act::None }),
        Act::Overlay(on) => with_app(|a| { a.settings.overlay = on; a.save_soon(); a.show_stored(); a.redraw(); Act::None }),
        Act::GetUpdate => with_app(|a| { if let Some(t) = &a.update { update::open_page(&update::page(t)); } Act::None }),
        Act::SkipUpdate => with_app(|a| { if let Some(t) = a.update.take() { a.settings.update_skipped = t; a.save_soon(); } a.redraw(); Act::None }),
        Act::HourMenu(start, r) => {
            let Some((owner, now)) = APP.with(|a| a.borrow().as_ref().and_then(|a| a.win.as_ref().map(|w| (w.hwnd, if start { a.settings.night.from } else { a.settings.night.to })))) else { return };
            let Some(h) = window::hour_menu(owner, r, now) else { return };
            with_app(|a| { if start { a.settings.night.from = h } else { a.settings.night.to = h } a.schedule_changed(); Act::None });
        }
        Act::ProfileMenu(r) => {
            let Some((owner, names, active)) = APP.with(|a| a.borrow().as_ref().and_then(|a| a.win.as_ref().map(|w| (w.hwnd, a.settings.profiles.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), a.settings.profile.clone())))) else { return };
            let Some(choice) = window::profile_menu(owner, r, &names, &active) else { return };
            let unused = (1..).map(|n| format!("Profile {n}")).find(|n| !names.contains(n)).unwrap_or_default();
            match choice {
                window::ProfileChoice::Use(i) => with_app(|a| { a.use_profile(i); Act::None }),
                window::ProfileChoice::New => {
                    if names.len() >= kraken::settings::MAX_PROFILES { message(owner, "There can be up to 10 profiles. Delete one to make room.", "Kraken Control", 0x40); return; }
                    let Some(name) = prompt::ask(owner, "Save Profile", "Name for the fans, pump, lighting and screen as they are now:", &unused) else { return };
                    with_app(|a| { a.save_profile(&name); Act::None });
                }
                window::ProfileChoice::Update => with_app(|a| { a.save_profile(&active); Act::None }),
                window::ProfileChoice::Rename => {
                    let Some(name) = prompt::ask(owner, "Rename Profile", "New name:", &active) else { return };
                    if name != active && names.contains(&name) { message(owner, "A profile already has that name.", "Kraken Control", 0x30); return; }
                    with_app(|a| {
                        let s = &mut a.settings;
                        if let Some(i) = s.profile_index(&active) { s.profiles[i].name = name.clone(); }
                        for r in &mut s.rules { if r.target == Target::Profile(active.clone()) { r.target = Target::Profile(name.clone()); } }
                        s.profile = name;
                        a.save_soon();
                        a.redraw();
                        Act::None
                    });
                }
                window::ProfileChoice::Delete => {
                    const YES_NO: u32 = 4 | 0x30;
                    const YES: i32 = 6;
                    let used = APP.with(|a| a.borrow().as_ref().map(|a| a.settings.rules.iter().filter(|r| r.target == Target::Profile(active.clone())).count())).unwrap_or(0);
                    let also = if used > 0 { format!("\n\nThe {used} app {} that switch to it will be removed too.", if used == 1 { "rule" } else { "rules" }) } else { String::new() };
                    if message(owner, &format!("Delete the profile \"{active}\"?{also}"), "Kraken Control", YES_NO) != YES { return; }
                    with_app(|a| {
                        let s = &mut a.settings;
                        s.profiles.retain(|p| p.name != active);
                        s.rules.retain(|r| r.target != Target::Profile(active.clone()));
                        s.profile.clear();
                        a.save_soon();
                        a.arm_timers();
                        a.redraw();
                        Act::None
                    });
                }
            }
        }
        Act::RulesMenu(r) => {
            let Some((owner, rules)) = APP.with(|a| a.borrow().as_ref().and_then(|a| a.win.as_ref().map(|w| (w.hwnd, a.settings.rules.clone())))) else { return };
            let Some(choice) = window::rules_menu(owner, r, &rules, &apps::with_windows()) else { return };
            match choice {
                window::RuleChoice::Remove(i) => with_app(|a| { if i < a.settings.rules.len() { a.settings.rules.remove(i); } a.save_soon(); a.arm_timers(); a.redraw(); Act::None }),
                window::RuleChoice::Add(app) => perform(Act::RuleTarget(app)),
                window::RuleChoice::Browse => with_app(|a| {
                    let Some(w) = a.win.as_ref().filter(|_| !a.picking) else { return Act::None };
                    let (exe, tell, owner) = (a.exe.clone(), a.tell.clone(), w.hwnd.to_string());
                    unsafe { AllowSetForegroundWindow(u32::MAX) };
                    a.picking = true;
                    std::thread::spawn(move || {
                        let out = std::process::Command::new(exe).arg("--pick").arg(owner).arg("").arg("--apps").output();
                        tell.send(Msg::PickedApp(out.ok().and_then(|o| String::from_utf8(o.stdout).ok()).filter(|s| !s.is_empty())));
                    });
                    Act::None
                }),
            }
        }
        Act::RuleTarget(app) => {
            let Some((owner, at, profiles, saved)) = APP.with(|a| a.borrow().as_ref().and_then(|a| a.win.as_ref().map(|w| (w.hwnd, w.rules_button(), a.settings.profiles.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), a.settings.saved.clone())))) else { return };
            if profiles.is_empty() && saved.is_empty() { message(owner, "Save a profile, or show a GIF, image or video, to have something to switch to.", "Kraken Control", 0x40); return; }
            let Some(target) = window::target_menu(owner, at, &app, &profiles, &saved) else { return };
            with_app(|a| {
                let s = &mut a.settings;
                s.rules.retain(|r| !r.app.eq_ignore_ascii_case(&app));
                if s.rules.len() < kraken::settings::MAX_RULES { s.rules.push(kraken::settings::Rule { app, target }); }
                a.save_soon();
                a.arm_timers();
                a.check_apps();
                a.redraw();
                Act::None
            });
        }
    }
}

impl App {
    pub fn redraw(&self) { if let Some(w) = &self.win { unsafe { InvalidateRect(w.hwnd, std::ptr::null(), 0) }; } }

    /// What the drop-down shows.
    pub fn showing(&self) -> window::Show {
        self.choice.unwrap_or(match self.settings.screen {
            LcdKind::Web if layout::is_designer(&self.settings.web) => window::Show::Designer,
            LcdKind::Web => window::Show::Web,
            LcdKind::Temperature => window::Show::Temperature,
            _ => window::Show::Picture,
        })
    }

    /// Tells the LT360 Vision's screen what to show.
    pub fn deep_sync(&self) {
        let s = &self.settings;
        let source = match s.screen {
            LcdKind::Web => deepcool::Source::Web,
            LcdKind::Temperature => deepcool::Source::Temperature,
            LcdKind::Gif | LcdKind::Static if Path::new(&s.media).is_file() => deepcool::Source::Picture { path: s.media.clone(), fill: s.fill, area: s.area },
            _ => deepcool::Source::Off,
        };
        self.deep.show(source, self.turns());
        self.deep.set_brightness(self.dark.unwrap_or(self.brightness()));
    }

    /// The preview takes the LT360 Vision's wide shape when that is the cooler connected.
    /// With a Kraken, or with nothing connected, it stays the Kraken's round screen.
    pub fn preview_wide(&self) -> bool { self.deep_only() }

    /// The connected screen's size and shape, as the preview takes it.
    pub fn cooler_canvas(&self) -> web::Canvas {
        if self.deep_only() { let (w, h) = deepcool::canvas(self.turns()); (w as u32, h as u32, false) } else { web::ROUND }
    }

    /// The size the screen's page is drawn at: the designer's layout fills the connected screen,
    /// pages made for NZXT CAM get the round screen they were made for.
    pub fn screen_canvas(&self) -> web::Canvas {
        if layout::is_designer(&self.settings.web) { self.cooler_canvas() } else { web::ROUND }
    }

    /// Tells the screen's page and the designer the screen's size.
    fn canvas_changed(&self) {
        if self.settings.screen == LcdKind::Web { web::set_canvas(self.screen_canvas()); }
        web::designer_canvas(self.cooler_canvas());
    }

    /// Makes the preview again when the screen it shows changes shape.
    fn sync_preview(&mut self) {
        self.canvas_changed();
        let wide = self.preview_wide();
        let Some(w) = &mut self.win else { return };
        if w.wide == wide { return; }
        w.wide = wide;
        w.set_preview(Preview::default());
        let s = &self.settings;
        match s.screen {
            LcdKind::Gif | LcdKind::Static if Path::new(&s.media).is_file() => { let (p, area) = (s.media.clone(), s.area); self.open_media(&p, false, area); }
            LcdKind::Web => web::picture_again(),
            _ => {}
        }
        self.redraw();
    }

    /// The LT360 Vision is connected and the Kraken is not.
    pub fn deep_only(&self) -> bool { self.deep_link == Link::Connected && self.link != Link::Connected }

    fn deep_state(&self) -> String {
        match self.deep_link {
            Link::Connected => "connected".into(),
            Link::Failed => self.deep_detail.clone(),
            Link::NotFound => "not found".into(),
            Link::Searching => "looking".into(),
        }
    }

    /// Pictures of the web page go to both screens.
    fn frames(&self) -> kraken::worker::Frames { self.worker.frames().with(self.deep.pages()) }

    pub fn brightness(&self) -> i32 { if self.settings.brightness >= 0 { self.settings.brightness } else { self.panel.0 } }
    pub fn turns(&self) -> i32 { if self.settings.orientation >= 0 { self.settings.orientation } else { self.panel.1 } }

    pub fn save_soon(&self) { unsafe { SetTimer(self.host, SAVE_TIMER, 400, 0) }; }
    pub fn speed_soon(&self, ch: Channel) { unsafe { SetTimer(self.host, PUMP_TIMER + ch as usize, 250, 0) }; self.save_soon(); }
    fn send_speed(&self, ch: Channel) { self.worker.set_speed(ch, if ch == Channel::Pump { &self.settings.pump } else { &self.settings.fan }.plan(ch)); }
    /// Moves the fans between the Kraken's fan header and a Lian Li hub.
    pub fn fan_controller_changed(&mut self) {
        log(&format!("Fans: {}", if self.settings.lian_li { "Lian Li hub" } else { "Kraken" }));
        if !self.settings.lian_li { self.hub = None; }
        self.worker.use_hub(self.settings.lian_li);
        self.save_soon();
        self.redraw();
    }
    fn send_lights(&self) { self.worker.set_lights(self.settings.ring_light.clone(), self.settings.fan_lighting().clone()); }
    pub fn lights_changed(&self) { self.send_lights(); self.save_soon(); }

    /// The brightness and rotation to the cooler, with the night or idle schedule taken in.
    pub fn send_panel(&self) { self.worker.set_panel(self.dark.unwrap_or(self.settings.brightness), self.settings.orientation); self.deep.set_brightness(self.dark.unwrap_or(self.brightness())); }

    // ---- profiles and apps that switch them ----

    pub fn use_profile(&mut self, i: usize) {
        let Some(p) = self.settings.profiles.get(i).cloned() else { return };
        log(&format!("Profile: {}", p.name));
        self.settings.profile = p.name;
        self.apply_look(&p.look);
    }

    /// Keeps the speeds, lights and screen as they are now under a name, replacing a profile of that name.
    fn save_profile(&mut self, name: &str) {
        let look = self.current_look();
        let s = &mut self.settings;
        match s.profile_index(name) {
            Some(i) => s.profiles[i].look = look,
            None if s.profiles.len() < kraken::settings::MAX_PROFILES => s.profiles.push(kraken::settings::Profile { name: name.to_string(), look }),
            None => return,
        }
        s.profile = name.to_string();
        self.save_soon();
        self.redraw();
    }

    /// The look as it is now, with the designer's layout when the screen shows it.
    fn current_look(&self) -> Look {
        let mut l = self.settings.look();
        let designer = l.screen == LcdKind::Web && layout::is_designer(&l.web);
        l.layout = if designer { std::fs::read_to_string(layout::layout_path()).unwrap_or_default() } else { String::new() };
        l
    }

    /// Switches the speeds, the lights and the screen to a profile's.
    fn apply_look(&mut self, l: &Look) {
        let before = self.current_look();
        let s = &mut self.settings;
        (s.pump, s.fan, s.ring_light, s.fan_light, s.lights_together) = (l.pump.clone(), l.fan.clone(), l.ring_light.clone(), l.fan_light.clone(), l.lights_together);
        (s.brightness, s.overlay) = (l.brightness, l.overlay);
        self.send_speed(Channel::Pump);
        self.send_speed(Channel::Fan);
        self.send_lights();
        if l.brightness >= 0 { self.send_panel(); }
        let same_screen = before.screen == l.screen && before.media == l.media && before.fill == l.fill && before.area == l.area && before.web == l.web && (l.layout.is_empty() || before.layout == l.layout);
        if !same_screen {
            match l.screen {
                LcdKind::Web if !l.web.is_empty() => {
                    // A profile with a designer layout puts it back, and an open designer shows it too.
                    if layout::is_designer(&l.web) && !l.layout.is_empty() && before.layout != l.layout {
                        if let Err(e) = layout::save(&l.layout) { log(&format!("Profile: the layout could not be put back: {e}")); }
                        web::designer_reply("reload", "");
                    }
                    if before.screen == LcdKind::Web && before.web == l.web { web::reload_screen(); } else { self.show_web(l.web.clone()); }
                }
                LcdKind::Temperature => self.show_temperature(),
                LcdKind::Gif | LcdKind::Static if Path::new(&l.media).is_file() => { self.settings.fill = l.fill; self.open_media(&l.media, true, l.area); }
                LcdKind::Gif | LcdKind::Static => self.set_info("The profile's picture is gone. It was moved or deleted.", true),
                _ => {}
            }
        } else if before.overlay != l.overlay { self.show_stored(); }
        self.save_soon();
        self.redraw();
    }

    /// Shows a GIF, image or video, the way it was shown last if it is among the saved ones.
    fn show_picture(&mut self, path: &str) {
        if !Path::new(path).is_file() { log(&format!("Switching: {path:?} is gone")); return; }
        let saved = self.settings.saved.iter().find(|s| s.path.eq_ignore_ascii_case(path)).cloned();
        if let Some(s) = &saved { self.settings.fill = s.fill; }
        self.open_media(path, true, saved.and_then(|s| s.area));
    }

    /// Switches when a program from the list starts, and back when none of them runs.
    pub fn check_apps(&mut self) {
        let hit = apps::first_running(&self.settings.rules).map(|i| self.settings.rules[i].clone());
        let now = hit.as_ref().map(|r| r.app.to_lowercase());
        if now == self.auto.as_ref().map(|a| a.app.to_lowercase()) { return; }
        let before = self.auto.take().map(|a| (a.before, a.profile)).unwrap_or_else(|| (self.current_look(), self.settings.profile.clone()));
        match hit {
            Some(rule) => {
                log(&format!("{} is running: switching", rule.app));
                match &rule.target {
                    Target::Profile(p) => if let Some(i) = self.settings.profile_index(p) { self.use_profile(i) },
                    Target::Picture(p) => self.show_picture(p),
                }
                self.auto = Some(Auto { app: rule.app, before: before.0, profile: before.1 });
            }
            None => {
                log("Switching back");
                self.settings.profile = before.1;
                self.apply_look(&before.0);
            }
        }
    }

    /// On quitting while an app's profile is on: keep what was there before it.
    fn leave_auto(&mut self) {
        let Some(a) = self.auto.take() else { return };
        let now = self.settings.look();
        if (now.media.as_str(), now.area, now.fill) != (a.before.media.as_str(), a.before.area, a.before.fill) {
            // The cooler holds the app's picture: make the old one again at the next start.
            let _file = MEDIA_FILE.lock().unwrap_or_else(|e| e.into_inner());
            let _ = std::fs::remove_file(media_cache());
        }
        if !a.before.layout.is_empty() && layout::is_designer(&a.before.web) { let _ = layout::save(&a.before.layout); }
        self.settings.set_look(&a.before);
        self.settings.layout.clear();
        self.settings.profile = a.profile;
    }

    // ---- what is sent to the screen ----

    pub fn overlay_wanted(&self) -> bool {
        let s = &self.settings;
        s.overlay && matches!(s.screen, LcdKind::Gif | LcdKind::Static) && Path::new(&s.media).is_file()
    }

    /// Shows the converted picture, or the readings drawn over it, sent live.
    fn show_stored(&mut self) {
        if self.overlay_wanted() {
            let s = &self.settings;
            overlay::start(&s.media, s.area, s.fill, self.turns(), self.worker.frames(), self.demo);
            overlay::pause(self.dark == Some(0));
            self.worker.show(LcdKind::Web);
        } else {
            overlay::stop();
            if matches!(self.settings.screen, LcdKind::Gif | LcdKind::Static) && media_cache().is_file() { self.worker.show(self.settings.screen); }
        }
    }

    // ---- the screen at night and when nobody is there ----

    /// The brightness the schedule wants now, if any.
    fn scheduled(&self) -> Option<i32> {
        let s = &self.settings;
        if s.idle_off > 0 && self.auto.is_none() {
            let mut info = [8u32, 0];
            let idle = unsafe { if GetLastInputInfo(&mut info) != 0 { GetTickCount().wrapping_sub(info[1]) } else { 0 } };
            if idle >= s.idle_off * 60_000 { return Some(0); }
        }
        let mut t = [0u16; 8];
        unsafe { GetLocalTime(&mut t) };
        if !s.night.covers(t[4] as u32) { return None; }
        Some(if s.night.mode == NightMode::Dim { kraken::settings::DIM.min(self.brightness()) } else { 0 })
    }

    pub fn check_schedule(&mut self) {
        let want = self.scheduled();
        if want == self.dark { return; }
        // The cooler's own brightness, to go back to afterwards.
        if self.settings.brightness < 0 {
            // Wait for the Kraken to say. Without one, the LT360 Vision goes by the same default.
            if !self.panel_seen && self.link == Link::Searching { return; }
            self.settings.brightness = self.panel.0;
            self.save_soon();
        }
        log(&format!("Screen: {}", match want { Some(0) => "off by schedule".into(), Some(b) => format!("dimmed to {b}%"), None => "back to normal".into() }));
        self.dark = want;
        overlay::pause(want == Some(0));
        self.send_panel();
        self.redraw();
    }

    pub fn schedule_changed(&mut self) {
        self.save_soon();
        self.check_schedule();
        self.arm_timers();
        self.redraw();
    }

    /// Timers run only for what is in use.
    pub fn arm_timers(&self) {
        let s = &self.settings;
        unsafe {
            if !s.rules.is_empty() || self.auto.is_some() { SetTimer(self.host, APPS_TIMER, 3000, 0); } else { KillTimer(self.host, APPS_TIMER); }
            if s.night.mode != NightMode::Never || s.idle_off > 0 || self.dark.is_some() { SetTimer(self.host, SCHEDULE_TIMER, 10_000, 0); } else { KillTimer(self.host, SCHEDULE_TIMER); }
        }
    }

    pub fn set_info(&mut self, text: &str, problem: bool) {
        self.info = (text.into(), problem);
        self.progress = None;
        self.redraw();
    }

    fn set_progress(&mut self, what: &str, p: f64) {
        let text = if p > 0.0 { format!("{what} {}%", (p * 100.0) as i32) } else { what.into() };
        if text == self.info.0 && self.progress.is_some() { return; }
        self.set_info(&text, false);
        self.progress = Some(p);
    }

    /// Adds (0), changes (1) or removes (2) the tray icon, with a note to show.
    fn tray(&self, op: u32, hint: Option<(&str, &str)>) {
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hwnd = self.host;
        d.id = 1;
        d.flags = 1 | 2 | 4 | if hint.is_some() { 0x10 } else { 0 }; // callback, icon, name, hint
        d.callback = TRAY;
        d.icon = self.tray_icon;
        let put = |to: &mut [u16], s: &str| for (a, b) in to.iter_mut().zip(wide(s)) { *a = b; };
        put(&mut d.tip, "Kraken Control");
        if let Some((title, text)) = hint {
            put(&mut d.title, title);
            put(&mut d.info, text);
        }
        unsafe { Shell_NotifyIconW(op, &d) };
    }

    pub fn check_cam(&mut self) {
        let cam = !self.demo && diag::cam_running();
        if let Some(w) = &mut self.win { if w.cam != cam { w.cam = cam; self.redraw(); } }
    }

    /// Leaves the web page, when the screen is to show something else.
    fn leave_web(&mut self) {
        if self.settings.screen == LcdKind::Web { web::hide(); }
    }

    fn show_web(&mut self, url: String) {
        overlay::stop();
        self.convert_job.fetch_add(1, Ordering::Relaxed);
        self.preview_job.fetch_add(1, Ordering::Relaxed);
        self.choice = None;
        let same = self.settings.screen == LcdKind::Web && self.settings.web == url;
        if !layout::is_designer(&url) { self.settings.web_custom.clone_from(&url); }
        (self.settings.screen, self.settings.web) = (LcdKind::Web, url);
        self.settings.save();
        if same { return; }
        if let Some(w) = &mut self.win { w.set_preview(Preview::default()); }
        self.set_info("Loading the page", false);
        self.worker.show(LcdKind::Web);
        self.deep_sync();
        web::show(&self.settings.web, self.screen_canvas(), self.frames(), self.tell.clone());
    }

    fn show_temperature(&mut self) {
        overlay::stop();
        self.choice = None;
        self.leave_web();
        self.convert_job.fetch_add(1, Ordering::Relaxed);
        self.preview_job.fetch_add(1, Ordering::Relaxed);
        self.settings.screen = LcdKind::Temperature;
        self.save_soon();
        if let Some(w) = &mut self.win { w.set_preview(Preview::default()); }
        self.set_info("", false);
        self.worker.show(LcdKind::Temperature);
        self.deep_sync();
    }

    fn set_fill(&mut self, fill: bool) {
        self.settings.fill = fill;
        self.settings.area = None;
        self.save_soon();
        self.reconvert();
    }

    fn set_turns(&mut self, t: i32) {
        self.settings.orientation = t;
        self.send_panel();
        self.deep_sync();
        self.canvas_changed();
        self.save_soon();
        self.reconvert();
    }

    fn reconvert(&mut self) {
        if !matches!(self.settings.screen, LcdKind::Gif | LcdKind::Static) { return; }
        let (path, area) = (self.settings.media.clone(), self.settings.area);
        if Path::new(&path).is_file() { self.open_media(&path, true, area); }
        else { self.set_info("The original file is gone. Choose it again to change how it is shown.", true); }
    }

    /// Loads the preview and, when asked to, converts the file and sends it to the cooler.
    /// Without `chosen` the area goes by the Fill setting.
    pub fn open_media(&mut self, path: &str, send: bool, chosen: Option<Area>) {
        let preview_size = self.win.as_ref().map(|w| w.preview_dims());
        let preview = self.preview_job.fetch_add(1, Ordering::Relaxed) + 1;
        let convert = if send { self.set_progress("Preparing", 0.0); self.convert_job.fetch_add(1, Ordering::Relaxed) + 1 } else { 0 };
        if send && self.settings.screen == LcdKind::Web { self.choice = Some(window::Show::Picture); }
        let (previews, converts) = (self.preview_job.clone(), self.convert_job.clone());
        let (path, fill, turns, tell) = (path.to_string(), self.settings.fill, self.turns(), self.tell.clone());
        std::thread::spawn(move || {
            let m = match MediaFile::open(Path::new(&path)) {
                Ok(m) => m,
                Err(e) => {
                    log(&format!("Could not use {:?} file: {e}", Path::new(&path).extension().unwrap_or_default()));
                    return tell.send(Msg::Failed(convert, e));
                }
            };
            let area = chosen.unwrap_or(if fill { Area::FILLED } else { m.whole() });
            if let Some((pw, ph)) = preview_size {
                const MOST_MEMORY: usize = 14 << 20;
                let step = m.frames().div_ceil((MOST_MEMORY / (pw * ph * 2)).max(1));
                let wide = pw != ph;
                let mut p = Preview { size: pw, height: if wide { ph } else { 0 }, ..Default::default() };
                let mut px = vec![];
                for (i, d) in m.delays.chunks(step).enumerate() {
                    if previews.load(Ordering::Relaxed) != preview { break; }
                    // The wide screen is filled or fitted; the visible area is for the round one.
                    match chosen { _ if !wide => m.render(i * step, pw, area, 0, &mut px), Some(a) => m.render_area(i * step, pw, ph, a, &mut px), None => m.render_fit(i * step, pw, ph, fill, &mut px) }
                    p.frames.push(paint::small_colors(&px, pw));
                    p.delays.push(d.iter().sum());
                }
                tell.send(Msg::Preview(preview, p));
            }
            let current = || converts.load(Ordering::Relaxed) == convert;
            if !send || !current() { return; }
            let mut shown = 0;
            let r = media::encode(&m, area, turns, media::DEFAULT_LIMIT, &mut |p| {
                let percent = (p * 100.0) as i32;
                if percent != shown { shown = percent; tell.send(Msg::Progress(convert, p)); }
                current()
            });
            let cut = m.cut_short();
            drop(m);
            let saved = r.and_then(|r| {
                if !current() { return Err(String::new()); }
                let _file = MEDIA_FILE.lock().unwrap_or_else(|e| e.into_inner());
                let _ = std::fs::create_dir_all(folder());
                std::fs::write(media_cache(), &r.data).map_err(|e| format!("The converted image could not be saved: {e}"))?;
                let mut note = if r.used < r.total { format!(" Uses {} of {} frames to fit the screen's memory.", r.used, r.total) } else { String::new() };
                if cut { note.push_str(" Only the start of the video is used."); }
                Ok(Msg::Converted { job: convert, kind: r.kind, path, area: chosen, note })
            });
            match saved { Ok(m) => tell.send(m), Err(e) => { if current() { log(&e); tell.send(Msg::Failed(convert, e)); } } }
        });
    }

    fn news(&mut self) -> Act {
        while let Ok(m) = self.rx.try_recv() {
            let current = |job: u32| job == self.convert_job.load(Ordering::Relaxed);
            match m {
                Msg::Worker(e) => self.worker_news(e),
                Msg::Preview(job, p) => if job == self.preview_job.load(Ordering::Relaxed) { if let Some(w) = &mut self.win { w.set_preview(p); } self.redraw(); },
                Msg::Progress(job, p) => if current(job) { self.set_progress("Preparing", p) },
                Msg::Failed(job, e) => if job == 0 || current(job) { self.choice = None; self.set_info(&e, true) },
                Msg::Converted { job, kind, path, area, note } => if current(job) {
                    self.leave_web();
                    self.choice = None;
                    (self.settings.screen, self.settings.media, self.settings.area) = (kind, path.clone(), area);
                    let fill = self.settings.fill;
                    self.settings.remember(kraken::settings::Saved { path, fill, area });
                    self.settings.save();
                    self.show_stored();
                    self.deep_sync();
                    self.sent_note = note;
                    if self.deep_only() { let t = format!("On the screen.{}", self.sent_note); self.set_info(&t, false); }
                    else { self.set_progress(if self.link == Link::Connected { "Sending to the screen" } else { "Will be sent when the cooler connects" }, 0.0); }
                },
                Msg::Picked(p) => { self.picking = false; if let Some(p) = p { self.open_media(&p, true, None); } else { self.choice = None; self.redraw(); } }
                Msg::AreaReady(m, start, shape) => return Act::OpenPicker(m, start, shape),
                Msg::AreaChosen(a) => { self.picking = false; if a.is_some() { let p = self.settings.media.clone(); self.open_media(&p, true, a); } }
                Msg::WebChosen(url) => self.show_web(url),
                // Not once another choice is on its way: its preview would be painted over.
                Msg::WebPicture(png) => if self.settings.screen == LcdKind::Web && matches!(self.showing(), window::Show::Web | window::Show::Designer) { self.web_picture(&png) },
                Msg::WebProblem(e) => self.set_info(&e, true),
                Msg::Designer(m) => self.designer_message(&m),
                Msg::DesignerReply(name, text) => web::designer_reply(&name, &text),
                Msg::WebLoaded => if self.settings.screen == LcdKind::Web && (self.info.1 || self.deep_only()) { self.set_info("", false) },
                Msg::Deep(deepcool::Event::Link(l, d)) => {
                    (self.deep_link, self.deep_detail) = (l, d);
                    if l != Link::Connected && self.link != Link::Connected { self.cpu_now = Reading::default(); }
                    self.sync_preview();
                    self.redraw();
                }
                // Without a Kraken, the readings come from here.
                Msg::Deep(deepcool::Event::Cpu(r)) => if self.link != Link::Connected {
                    web::readings(None, r.temp);
                    web::cpu_power(r.power);
                    overlay::cpu(r.temp);
                    self.cpu_now = r;
                    self.redraw_live();
                },
                Msg::Update(tag) => if tag != self.settings.update_skipped && self.settings.check_updates {
                    if self.win.is_none() && self.settings.show_tray && !self.update_told {
                        self.update_told = true;
                        self.tray(1, Some((&format!("Kraken Control {} is out", tag.trim_start_matches('v')), "Open Kraken Control to get it.")));
                    }
                    self.update = Some(tag);
                    self.redraw();
                },
                Msg::PickedApp(p) => {
                    self.picking = false;
                    let name = p.as_deref().and_then(|p| Path::new(p.trim()).file_name()).map(|n| n.to_string_lossy().into_owned());
                    if let Some(n) = name { return Act::RuleTarget(n); }
                }
            }
        }
        Act::None
    }

    fn worker_news(&mut self, e: Event) {
        match e {
            Event::Link(l, d) => {
                self.link = l;
                self.link_detail = d;
                if l != Link::Connected {
                    self.status = None;
                    self.cpu = None;
                    self.deep.set_liquid(None);
                    // Without a Kraken the DeepCool screen gives the reading. The search for a Kraken says
                    // "not found" every few seconds, which used to clear it and made the CPU show "--".
                    if self.deep_link != Link::Connected { self.cpu_now = Reading::default(); }
                }
                if let Some(w) = &mut self.win { w.products = if l == Link::NotFound { diag::nzxt_products() } else { vec![] }; }
                self.sync_preview();
                self.redraw();
            }
            Event::Status(s) => { web::readings(Some(s.liquid), self.cpu); web::cooler(Some(s.pump_rpm as f64), Some(s.fan_rpm as f64)); self.deep.set_liquid(Some(s.liquid)); overlay::liquid(s.liquid); self.status = Some(s); self.redraw_live(); }
            Event::Cpu(t, r) => {
                web::readings(None, t);
                overlay::cpu(t);
                web::cpu_power(r.power);
                let was = self.cpu_note();
                (self.cpu, self.cpu_now) = (t, r);
                if self.cpu_note() == was { self.redraw_live() } else { self.redraw() }
            }
            Event::Upload(p) => self.set_progress("Sending to the screen", p),
            Event::ScreenDone(Some(problem)) => self.set_info(&problem, true),
            Event::ScreenDone(None) => { let t = if self.settings.screen == LcdKind::Temperature { String::new() } else { format!("On the screen.{}", self.sent_note) }; self.set_info(&t, false); }
            Event::Panel(b, o) => {
                self.panel = (b, o);
                if !self.panel_seen { self.panel_seen = true; self.check_schedule(); }
                if self.dark.is_some() { self.send_panel(); }
                self.deep_sync();
                self.redraw();
            }
            Event::Lights(r, f) => { self.lights = Some((r, f)); self.redraw(); }
            Event::Hub(h) => { self.hub = h; self.redraw_live(); }
        }
    }

    /// Shows a picture of the web page in the window, if it is open.
    /// What the LCD designer's page asks for.
    fn designer_message(&mut self, m: &str) {
        let (name, text) = layout::split(m);
        match name {
            // The page has loaded: it gets the fonts on this PC.
            "hello" => web::designer_reply("fonts", &web::font_names().join("\n")),
            "dirty" => web::designer_dirty(text == "1"),
            "save" | "show" | "close" => match layout::save(text) {
                Ok(()) => {
                    if name == "show" {
                        if layout::is_designer(&self.settings.web) && self.settings.screen == LcdKind::Web { web::reload_screen(); }
                        else { self.show_web(layout::URL.to_string()); }
                        self.redraw();
                    } else { web::reload_screen(); }
                    if name == "close" { web::close_designer_now(); }
                    else { web::designer_reply(if name == "show" { "shown" } else { "saved" }, ""); }
                }
                Err(e) => web::designer_reply("error", &e),
            },
            "pick-media" | "import" | "export" | "export-bundle" => {
                // The file windows run in a program of their own, as for pictures, so this waits on another thread.
                let (exe, tell, owner, text) = (self.exe.clone(), self.tell.clone(), web::designer_window().to_string(), text.to_string());
                let kind = name.to_string();
                unsafe { AllowSetForegroundWindow(u32::MAX) };
                std::thread::spawn(move || {
                    let mode = match kind.as_str() { "pick-media" => "--media", "import" => "--layout", "export" => "--save-layout", _ => "--save-bundle" };
                    let out = std::process::Command::new(exe).arg("--pick").arg(owner).arg("").arg(mode).arg(layout::name_of(&text)).output();
                    let Some(path) = out.ok().and_then(|o| String::from_utf8(o.stdout).ok()).filter(|s| !s.is_empty()) else { return };
                    let path = PathBuf::from(path.trim());
                    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let zip = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
                    let reply = match kind.as_str() {
                        "pick-media" => layout::copy_media(&path).map(|p| ("picked", p)),
                        "import" if zip => std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| layout::unbundle(&b)).map(|t| ("imported", t)),
                        "import" => std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| String::from_utf8(b).map_err(|_| "That file is not a layout.".to_string()))
                            .and_then(|t| { let t = t.trim_start_matches('\u{feff}').to_string(); layout::check(&t).map(|_| ("imported", t)) }),
                        "export" => std::fs::write(&path, text.as_bytes()).map(|_| ("exported", file_name)).map_err(|e| e.to_string()),
                        _ => layout::bundle(&text).and_then(|z| std::fs::write(&path, z).map_err(|e| e.to_string())).map(|_| ("exported", file_name)),
                    };
                    let (n, t) = reply.unwrap_or_else(|e| ("error", e));
                    tell.send(Msg::DesignerReply(n.to_string(), t));
                });
            }
            _ => log(&format!("Designer: unknown message {name:?}")),
        }
    }

    fn web_picture(&mut self, png: &[u8]) {
        let Some(w) = &mut self.win else { return };
        if unsafe { IsIconic(w.hwnd) } != 0 { return; }
        let Ok(m) = MediaFile::from_bytes(png) else { return };
        let (pw, ph) = w.preview_dims();
        let mut px = vec![];
        if pw != ph { m.render_fit(0, pw, ph, false, &mut px) } else { m.render(0, pw, m.whole(), 0, &mut px) }
        let first = w.has_no_picture();
        w.set_preview(Preview { size: pw, height: if pw != ph { ph } else { 0 }, frames: vec![paint::small_colors(&px, pw)], delays: vec![0] });
        if first { self.redraw() } else { w.draw_picture_now(); }
    }

    /// Why CPU curves do not work at the moment.
    pub fn cpu_note(&self) -> Option<String> {
        let missing = self.link == Link::Connected && self.cpu.is_none() && !self.cpu_now.detail.is_empty() && (self.settings.pump.wants_cpu() || self.settings.fan.wants_cpu());
        missing.then(|| format!("No CPU temperature, so speeds follow the liquid for now. {}", self.cpu_now.detail))
    }

    /// Draws only the places that show readings, one by one, as Windows would join them into one large area.
    fn redraw_live(&mut self) {
        let Some(w) = &self.win else { return };
        if unsafe { IsIconic(w.hwnd) } != 0 { return; }
        for r in w.live.clone() { window::draw_now(self, r); }
    }
}

unsafe extern "system" fn host_proc(h: H, msg: u32, w: usize, l: isize) -> isize {
    const RESUMED: usize = 0x12;
    match msg {
        NEWS => with_app(|a| a.news()),
        TRAY if l as u32 == WM_LBUTTONDBLCLK => open_window(),
        TRAY if l as u32 == WM_RBUTTONUP => tray_menu(h),
        WM_TIMER => {
            KillTimer(h, w);
            with_app(|a| {
                match w {
                    SAVE_TIMER => a.settings.save(),
                    PUMP_TIMER => a.send_speed(Channel::Pump),
                    FAN_TIMER => a.send_speed(Channel::Fan),
                    APPS_TIMER => { a.check_apps(); a.arm_timers(); }
                    SCHEDULE_TIMER => { a.check_schedule(); a.arm_timers(); }
                    UPDATE_TIMER => {
                        if a.settings.check_updates { update::check(a.tell.clone()); }
                        unsafe { SetTimer(a.host, UPDATE_TIMER, 24 * 3600 * 1000, 0) };
                    }
                    _ => {}
                }
                Act::None
            });
        }
        WM_POWERBROADCAST if w == RESUMED => with_app(|a| { a.worker.reconnect(); a.deep.reconnect(); a.check_schedule(); Act::None }),
        WM_ENDSESSION if w != 0 => perform(Act::Quit),
        _ => {
            thread_local! { static TASKBAR: u32 = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) }; }
            if msg == TASKBAR.with(|t| *t) { with_app(|a| { if a.settings.show_tray { a.tray(0, None); } Act::None }); }
            return DefWindowProcW(h, msg, w, l);
        }
    }
    if msg == WM_POWERBROADCAST { 1 } else { 0 }
}

unsafe fn tray_menu(h: H) {
    const CHECKED: u32 = 8;
    const SEPARATOR: u32 = 0x800;
    let (names, active) = APP.with(|a| a.borrow().as_ref().map(|a| (a.settings.profiles.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), a.settings.profile.clone()))).unwrap_or_default();
    let m = CreatePopupMenu();
    AppendMenuW(m, 0, 1, wide("Open").as_ptr());
    if !names.is_empty() {
        AppendMenuW(m, SEPARATOR, 0, std::ptr::null());
        for (i, n) in names.iter().enumerate() { AppendMenuW(m, if *n == active { CHECKED } else { 0 }, 100 + i, wide(&n.replace('&', "&&")).as_ptr()); }
        AppendMenuW(m, SEPARATOR, 0, std::ptr::null());
    }
    AppendMenuW(m, 0, 2, wide("Quit").as_ptr());
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    SetForegroundWindow(h); // so the menu closes when clicking elsewhere
    const RETURN_CHOICE: u32 = 0x100;
    let choice = TrackPopupMenu(m, RETURN_CHOICE, p.x, p.y, 0, h, std::ptr::null());
    DestroyMenu(m);
    match choice { 1 => open_window(), 2 => perform(Act::Quit), n if n >= 100 => perform(Act::UseProfile(n as usize - 100)), _ => {} }
}

/// `--pick <window> <folder>`: shows the file window and prints the chosen path.
fn pick_file(args: &[String]) {
    use std::io::Write;
    const EXPLORER_EXISTING_KEEP_DIR: u32 = 0x80000 | 0x1000 | 0x800 | 0x8 | 4;
    const EXPLORER_ASK_OVERWRITE_KEEP_DIR: u32 = 0x80000 | 0x800 | 0x8 | 4 | 2;
    let mode = args.get(3).map_or("", |s| s.as_str());
    let mut file = vec![0u16; 32768];
    let (filter, title) = match mode {
        "--apps" => ("Programs\0*.exe\0", "Choose a game or app"),
        "--layout" => ("Layouts and bundles\0*.json;*.zip\0All files\0*.*\0", "Import a layout"),
        "--save-layout" => ("Layouts\0*.json\0", "Export the layout"),
        "--save-bundle" => ("Layouts with their pictures\0*.zip\0", "Export the layout with its pictures"),
        _ => ("GIFs, images and videos\0*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.mp4;*.m4v;*.mov;*.mkv;*.wmv;*.avi;*.webm\0All files\0*.*\0", "Choose a GIF, image or video"),
    };
    let save = mode == "--save-layout" || mode == "--save-bundle";
    let ext = if mode == "--save-bundle" { "zip" } else { "json" };
    if save {
        // The layout's name, given after the mode, or "layout".
        let name = args.get(4).filter(|n| !n.trim().is_empty()).map_or_else(|| format!("layout.{ext}"), |n| layout::media_name(Path::new(&format!("{n}.{ext}"))));
        for (a, b) in file.iter_mut().zip(name.encode_utf16()) { *a = b; }
    }
    let (filter, title, ext) = (wide(filter), wide(title), wide(ext));
    let dir = wide(args.get(2).map_or("", |s| s));
    unsafe {
        CoInitializeEx(std::ptr::null_mut(), 2);
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.size = std::mem::size_of::<OPENFILENAMEW>() as u32;
        o.owner = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        o.filter = filter.as_ptr();
        o.filter_index = 1;
        o.file = file.as_mut_ptr();
        o.file_len = file.len() as u32;
        o.title = title.as_ptr();
        if dir.len() > 1 { o.dir = dir.as_ptr(); }
        o.flags = if save { EXPLORER_ASK_OVERWRITE_KEEP_DIR } else { EXPLORER_EXISTING_KEEP_DIR };
        if save { o.def_ext = ext.as_ptr(); }
        let ok = if save { GetSaveFileNameW(&mut o) } else { GetOpenFileNameW(&mut o) };
        if ok != 0 { let _ = std::io::stdout().write_all(narrow(&file).as_bytes()); }
    }
}
