//! Kraken Control. While its window is closed, this program is one thread that talks to the cooler
//! and one that waits for the tray icon. The window and everything it needs exist only while it is open.
#![windows_subsystem = "windows"]

mod picker;
mod gpu;
mod web;
mod window;

use kraken::area::Area;
use kraken::cpu::{self, Reading};
use kraken::curve::Channel;
use kraken::device::{Device, LcdKind, Status};
use kraken::media::{self, MediaFile};
use kraken::paint;
use kraken::settings::{media_cache, Settings};
use kraken::util::*;
use kraken::win::*;
use kraken::worker::{Event, Link, Worker, MEDIA_FILE};
use kraken::{deepcool, diag, sim, ui, usb};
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
    /// From the DeepCool LT360 Vision's screen.
    Deep(deepcool::Event),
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
}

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
    pub cpu: Option<f64>,
    pub cpu_now: Reading,
    pub lights: Option<(usize, usize)>,
    /// The cooler's own brightness and rotation.
    panel: (i32, i32),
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
}

const NEWS: u32 = WM_APP;
const TRAY: u32 = WM_APP + 1;
pub const SAVE_TIMER: usize = 1;
pub const PUMP_TIMER: usize = 2;
pub const FAN_TIMER: usize = 3;

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

/// Runs something with the app's data, then whatever window work it asked for.
/// Does nothing while the data is in use, which happens when Windows calls back during our own calls.
pub fn with_app(f: impl FnOnce(&mut App) -> Act) { perform(ask(f)); }

/// The same, leaving the window work to the caller.
pub fn ask(f: impl FnOnce(&mut App) -> Act) -> Act { APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f))).unwrap_or(Act::None) }

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |s: &str| args.iter().any(|a| a == s);
    if args.first().is_some_and(|a| a == "--pick") { return pick_file(&args); }
    // --demo simulates a Kraken; --lt360 adds a simulated LT360 Vision and --no-kraken leaves the Kraken out.
    let demo = has("--demo");
    let suffix = if demo { ".Demo" } else { "" };
    if demo { let _ = FOLDER.set(std::env::temp_dir().join("KrakenControlDemo")); }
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
        start(demo, demo && has("--lt360"), demo && has("--no-kraken"));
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
        Worker::start(|| Ok(None), sim::cpu, tell_worker)
    } else if demo {
        let pipe = sim::SimPipe::default();
        Worker::start(move || Device::new(Box::new(pipe.clone())).map(Some), sim::cpu, tell_worker)
    } else {
        let mut sensor = cpu::Reader::new(cpu::SHARED_NAME);
        Worker::start(|| usb::Usb::open()?.map(|u| Device::new(Box::new(u))).transpose(), move || sensor.read(), tell_worker)
    };
    let settings = Settings::load();
    let app = App {
        host, worker, deep, deep_link: Link::Searching, deep_detail: String::new(), demo, rx, tell, tray_icon: ui::app_icon(unsafe { GetSystemMetrics(49) }), link: Link::Searching, link_detail: String::new(), status: None,
        exe: std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        cpu: None, cpu_now: Reading::default(), lights: None, panel: (50, 0), info: (String::new(), false), progress: None, sent_note: String::new(),
        convert_job: Default::default(), preview_job: Default::default(), picking: false, win: None, place: None, choice: None, settings,
    };
    app.send_speed(Channel::Pump);
    app.send_speed(Channel::Fan);
    app.send_lights();
    let s = &app.settings;
    if s.brightness >= 0 || s.orientation >= 0 { app.worker.set_panel(s.brightness, s.orientation); }
    web::set_frame_rate(s.web_fps);
    app.deep_sync();
    if s.screen == LcdKind::Web { app.worker.show(LcdKind::Web); web::show(&s.web, app.frames(), app.tell.clone()); }
    else if s.screen == LcdKind::Temperature || (s.screen != LcdKind::None && media_cache().is_file()) { app.worker.show(s.screen); }
    if s.show_tray { app.tray(0, false); }
    APP.with(|a| *a.borrow_mut() = Some(app));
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
        let s = &a.settings;
        if matches!(s.screen, LcdKind::Gif | LcdKind::Static) {
            if Path::new(&s.media).is_file() { let (p, area) = (s.media.clone(), s.area); a.open_media(&p, false, area); }
        } else if s.screen == LcdKind::None { a.info.0 = "Drop a GIF or image here, or choose one.".into(); }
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
                a.settings.save();
                quit |= !a.settings.keep_running;
                if let Some(w) = a.win.take() {
                    h = w.hwnd;
                    let mut r = RECT::default();
                    unsafe { if IsIconic(h) == 0 && GetWindowRect(h, &mut r) != 0 { a.place = Some(r); } }
                    a.preview_job.fetch_add(1, Ordering::Relaxed);
                    a.worker.watch(false);
                }
                if quit { a.convert_job.fetch_add(1, Ordering::Relaxed); a.tray(2, false); }
                else if a.settings.show_tray && !a.settings.tray_hint_shown {
                    a.settings.tray_hint_shown = true;
                    a.settings.save();
                    a.tray(1, true);
                }
                Act::None
            });
            unsafe { if h != 0 { DestroyWindow(h); } }
            if quit {
                web::stop();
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
            let Some((url, tell)) = APP.with(|a| a.borrow().as_ref().map(|a| (a.settings.web.clone(), a.tell.clone()))) else { return };
            web::open_setup(&url, tell);
        }
        Act::ShowMenu(r) => {
            let Some((owner, now, deep_only)) = APP.with(|a| a.borrow().as_ref().and_then(|a| a.win.as_ref().map(|w| (w.hwnd, a.showing(), a.deep_only())))) else { return };
            let Some(show) = window::show_menu(owner, r, now, deep_only) else { return };
            let next = ask(|a| {
                a.choice = Some(show);
                a.redraw();
                match show {
                    window::Show::Temperature => Act::Temperature,
                    window::Show::Web if a.settings.web.is_empty() => Act::WebPage,
                    window::Show::Web => { let u = a.settings.web.clone(); a.show_web(u); Act::None }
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
        Act::Tray => with_app(|a| { a.tray(if a.settings.show_tray { 0 } else { 2 }, false); Act::None }),
    }
}

impl App {
    pub fn redraw(&self) { if let Some(w) = &self.win { unsafe { InvalidateRect(w.hwnd, std::ptr::null(), 0) }; } }

    /// What the drop-down shows.
    pub fn showing(&self) -> window::Show {
        self.choice.unwrap_or(match self.settings.screen {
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
        self.deep.set_brightness(self.brightness());
    }

    /// The preview takes the LT360 Vision's wide shape when that is the cooler connected.
    /// With a Kraken, or with nothing connected, it stays the Kraken's round screen.
    pub fn preview_wide(&self) -> bool { self.deep_only() }

    /// Makes the preview again when the screen it shows changes shape.
    fn sync_preview(&mut self) {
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
    fn send_lights(&self) { self.worker.set_lights(self.settings.ring_light.clone(), self.settings.fan_lighting().clone()); }
    pub fn lights_changed(&self) { self.send_lights(); self.save_soon(); }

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

    /// Adds (0), changes (1) or removes (2) the tray icon.
    fn tray(&self, op: u32, hint: bool) {
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hwnd = self.host;
        d.id = 1;
        d.flags = 1 | 2 | 4 | if hint { 0x10 } else { 0 }; // callback, icon, name, hint
        d.callback = TRAY;
        d.icon = self.tray_icon;
        let put = |to: &mut [u16], s: &str| for (a, b) in to.iter_mut().zip(wide(s)) { *a = b; };
        put(&mut d.tip, "Kraken Control");
        if hint {
            put(&mut d.title, "Kraken Control is still running");
            put(&mut d.info, "Right-click the tray icon to quit.");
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
        self.convert_job.fetch_add(1, Ordering::Relaxed);
        self.preview_job.fetch_add(1, Ordering::Relaxed);
        self.choice = None;
        let same = self.settings.screen == LcdKind::Web && self.settings.web == url;
        (self.settings.screen, self.settings.web) = (LcdKind::Web, url);
        self.settings.save();
        if same { return; }
        if let Some(w) = &mut self.win { w.set_preview(Preview::default()); }
        self.set_info("Loading the page", false);
        self.worker.show(LcdKind::Web);
        self.deep_sync();
        web::show(&self.settings.web, self.frames(), self.tell.clone());
    }

    fn show_temperature(&mut self) {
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
        self.worker.set_panel(self.settings.brightness, t);
        self.deep_sync();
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
                    self.worker.show(kind);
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
                Msg::WebPicture(png) => if self.settings.screen == LcdKind::Web && self.showing() == window::Show::Web { self.web_picture(&png) },
                Msg::WebProblem(e) => self.set_info(&e, true),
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
                    self.cpu_now = r;
                    self.redraw_live();
                },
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
            Event::Status(s) => { web::readings(Some(s.liquid), self.cpu); self.deep.set_liquid(Some(s.liquid)); self.status = Some(s); self.redraw_live(); }
            Event::Cpu(t, r) => {
                web::readings(None, t);
                web::cpu_power(r.power);
                let was = self.cpu_note();
                (self.cpu, self.cpu_now) = (t, r);
                if self.cpu_note() == was { self.redraw_live() } else { self.redraw() }
            }
            Event::Upload(p) => self.set_progress("Sending to the screen", p),
            Event::ScreenDone(Some(problem)) => self.set_info(&problem, true),
            Event::ScreenDone(None) => { let t = if self.settings.screen == LcdKind::Temperature { String::new() } else { format!("On the screen.{}", self.sent_note) }; self.set_info(&t, false); }
            Event::Panel(b, o) => { self.panel = (b, o); self.deep_sync(); self.redraw(); }
            Event::Lights(r, f) => { self.lights = Some((r, f)); self.redraw(); }
        }
    }

    /// Shows a picture of the web page in the window, if it is open.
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
                match w { SAVE_TIMER => a.settings.save(), PUMP_TIMER => a.send_speed(Channel::Pump), FAN_TIMER => a.send_speed(Channel::Fan), _ => {} }
                Act::None
            });
        }
        WM_POWERBROADCAST if w == RESUMED => with_app(|a| { a.worker.reconnect(); a.deep.reconnect(); Act::None }),
        WM_ENDSESSION if w != 0 => perform(Act::Quit),
        _ => {
            thread_local! { static TASKBAR: u32 = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) }; }
            if msg == TASKBAR.with(|t| *t) { with_app(|a| { if a.settings.show_tray { a.tray(0, false); } Act::None }); }
            return DefWindowProcW(h, msg, w, l);
        }
    }
    if msg == WM_POWERBROADCAST { 1 } else { 0 }
}

unsafe fn tray_menu(h: H) {
    let m = CreatePopupMenu();
    AppendMenuW(m, 0, 1, wide("Open").as_ptr());
    AppendMenuW(m, 0, 2, wide("Quit").as_ptr());
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    SetForegroundWindow(h); // so the menu closes when clicking elsewhere
    const RETURN_CHOICE: u32 = 0x100;
    let choice = TrackPopupMenu(m, RETURN_CHOICE, p.x, p.y, 0, h, std::ptr::null());
    DestroyMenu(m);
    match choice { 1 => open_window(), 2 => perform(Act::Quit), _ => {} }
}

/// `--pick <window> <folder>`: shows the file window and prints the chosen path.
fn pick_file(args: &[String]) {
    use std::io::Write;
    const EXPLORER_EXISTING_KEEP_DIR: u32 = 0x80000 | 0x1000 | 0x800 | 0x8 | 4;
    let mut file = vec![0u16; 32768];
    let filter = wide("GIFs, images and videos\0*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.mp4;*.m4v;*.mov;*.mkv;*.wmv;*.avi\0All files\0*.*\0");
    let (title, dir) = (wide("Choose a GIF, image or video"), wide(args.get(2).map_or("", |s| s)));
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
        o.flags = EXPLORER_EXISTING_KEEP_DIR;
        if GetOpenFileNameW(&mut o) != 0 { let _ = std::io::stdout().write_all(narrow(&file).as_bytes()); }
    }
}
