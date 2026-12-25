//! The setup program, also installed as the uninstaller. The window runs as the normal user;
//! only the copying step asks Windows for administrator rights.
#![windows_subsystem = "windows"]

use halcyon::install::{close_running_app, Installer};
use halcyon::paint::{rc, Align, Font, Rc};
use halcyon::ui::*;
use halcyon::util::*;
use halcyon::win::*;
use halcyon::VERSION;
use std::cell::RefCell;

const OK: i32 = 0;
const FAILED: i32 = 1;
const NO_SENSOR: i32 = 10;
const NEEDS_RESTART: i32 = 11;
const TITLE: &str = "Halcyon Control Setup";

// Files carried inside this program.
const APP: usize = 101;
const SENSOR: usize = 102;
const DRIVER: usize = 103;
const NOTICE: usize = 104;
const DRIVERS: usize = 105;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |s: &str| args.iter().any(|a| a == s);
    let code = if has("--do-install") { elevated(|| install(has("--desktop"), has("--cpu"))) }
        else if has("--do-uninstall") { elevated(uninstall) }
        else if has("--uninstall") { ask_uninstall() }
        else { show_window() };
    std::process::exit(code);
}

fn elevated(work: impl Fn() -> Result<i32, String>) -> i32 {
    // The service runs the app while it is closed; stopping the service ends that copy first.
    for s in [halcyon::service::NAME, halcyon::service::FORMER] { let _ = halcyon::service::stop(s); }
    if !close_running_app() { message(0, "Halcyon Control is still running. Quit it and try again.", TITLE, 0x10); return FAILED; }
    work().unwrap_or_else(|e| { message(0, &e, TITLE, 0x10); FAILED })
}

fn install(desktop: bool, cpu: bool) -> Result<i32, String> {
    let i = Installer::default();
    let app = resource(APP);
    if app.is_empty() { return Err("This setup file is incomplete.".into()); }
    // Kraken Control and its service would run the same cooler.
    halcyon::service::remove(halcyon::service::FORMER)?;
    i.install(app, resource(DRIVERS), &std::env::current_exe().map_err(|e| e.to_string())?, desktop || i.former_desktop_icon())?;
    i.remove_former();
    if !cpu { i.remove_sensor()?; return Ok(OK); }
    // The app works without the CPU temperature, so a problem here does not undo the installation.
    Ok(match i.install_sensor(resource(SENSOR), resource(NOTICE), resource(DRIVER)) {
        Ok(restart) => if restart { NEEDS_RESTART } else { OK },
        Err(e) => {
            message(0, &format!("Halcyon Control is installed, but the CPU temperature is not available:\n\n{e}\n\nSpeeds will follow the liquid temperature."), TITLE, 0x30);
            NO_SENSOR
        }
    })
}

fn uninstall() -> Result<i32, String> {
    let i = Installer::default();
    i.remove_sensor()?;
    i.uninstall()?;
    i.remove_folder_later();
    Ok(OK)
}

/// Runs this program again as administrator and returns its result.
fn run_elevated(arguments: &str) -> i32 {
    let exe = std::env::current_exe().map(|p| wide_path(&p)).unwrap_or_default();
    let (verb, args) = (wide("runas"), wide(arguments));
    unsafe {
        let mut e: SHELLEXECUTEINFOW = std::mem::zeroed();
        e.size = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        e.mask = 0x40 | 0x100; // keep the process, finish before returning
        (e.verb, e.file, e.params, e.show) = (verb.as_ptr(), exe.as_ptr(), args.as_ptr(), 1);
        if ShellExecuteExW(&mut e) == 0 || e.process == 0 { return FAILED; } // the permission prompt was declined
        WaitForSingleObject(e.process, u32::MAX);
        let mut code = 1;
        GetExitCodeProcess(e.process, &mut code);
        CloseHandle(e.process);
        code as i32
    }
}

fn ask_uninstall() -> i32 {
    const YES_NO_QUESTION: u32 = 4 | 0x20;
    const YES: i32 = 6;
    let t = "Remove Halcyon Control from this PC?\n\nA cooler that can then follows its liquid temperature by itself. Your settings are kept in case you install it again.\n\nThe PawnIO driver stays, because other programs may use it. You can remove it under Windows Settings, Apps.";
    if message(0, t, "Halcyon Control", YES_NO_QUESTION) != YES || run_elevated("--do-uninstall") != OK { return 1; }
    autostart::set("", false);
    0
}

// ---- window -----------------------------------------------------------------

const SIZE: (f32, f32) = (424.0, 422.0);
const FINISHED: u32 = WM_APP;

struct Window { hwnd: H, ui: Ui, logo: H, auto: bool, desktop: bool, cpu: bool, busy: bool, done: bool, note: &'static str }

thread_local! { static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) }; }

fn show_window() -> i32 {
    const WITHOUT_RESIZING: u32 = 0x00CA0000;
    let hwnd = create_window("HalcyonControlSetup", TITLE, proc, WITHOUT_RESIZING, SIZE, 0);
    let mut ui = Ui::new(display_scale());
    let mut r = RECT::default();
    unsafe { GetClientRect(hwnd, &mut r) };
    ui.c.resize(r.r, r.b);
    let logo = app_icon((96.0 * ui.c.scale) as i32);
    let w = Window { hwnd, ui, logo, auto: true, desktop: false, cpu: true, busy: false, done: false, note: "Replaces Kraken Control and keeps its settings." };
    WINDOW.with(|k| *k.borrow_mut() = Some(w));
    unsafe {
        ShowWindow(hwnd, 1);
        let mut m: MSG = std::mem::zeroed();
        loop {
            MsgWaitForMultipleObjectsEx(0, std::ptr::null(), u32::MAX, 0x4FF, 4);
            while PeekMessageW(&mut m, 0, 0, 0, 1) != 0 {
                if m.msg == 0x12 { return 0; }
                DispatchMessageW(&m);
            }
        }
    }
}

impl Window {
    fn pass(&mut self, ev: Ev, dirty: Rc) {
        let u = &mut self.ui;
        u.begin(ev, dirty);
        let w = SIZE.0 - 64.0;
        if ev == Ev::Draw {
            u.c.fill(rc(0.0, 0.0, SIZE.0, SIZE.1), BACK);
            if self.logo != 0 { u.c.icon(self.logo, rc(SIZE.0 / 2.0 - 48.0, 24.0, 96.0, 96.0)); }
        }
        u.label(rc(32.0, 134.0, w, 28.0), &format!("Halcyon Control {VERSION}"), Font::Title, TEXT, Align::Center);
        u.label(rc(32.0, 164.0, w, 18.0), &format!("Installs to {}", Installer::default().folder.display()), Font::Normal, MUTED, Align::Center);
        let (mut a, mut d, mut c) = (self.auto, self.desktop, self.cpu);
        u.checkbox(1, 70.0, 204.0, "Start with Windows, in the Background", &mut a);
        u.checkbox(2, 70.0, 232.0, "Add a Desktop Icon", &mut d);
        u.checkbox(3, 70.0, 260.0, "Add the Halcyon Control Service", &mut c);
        if !self.busy && !self.done { (self.auto, self.desktop, self.cpu) = (a, d, c); }
        u.note(94.0, 283.0, 270.0, "Reads the CPU temperature (with the PawnIO driver) and runs the cooler from startup.", MUTED, Align::Left);
        let label = if self.done { "Start Halcyon Control" } else { "Install" };
        let hit = u.button(4, rc(32.0, 332.0, w, 38.0), label, Some(if self.busy { RAISED } else { PRIMARY })) || (ev == Ev::Key(VK_RETURN) && u.focus == 0);
        u.note(32.0, 382.0, w, self.note, MUTED, Align::Center);
        if u.end() { unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) }; }
        if hit && !self.busy { self.go(); }
    }

    fn go(&mut self) {
        let exe = Installer::default().exe();
        if self.done {
            let _ = std::process::Command::new(exe).spawn();
            unsafe { PostMessageW(self.hwnd, WM_CLOSE, 0, 0) };
            return;
        }
        self.busy = true;
        self.note = "Installing. Windows will ask for permission.";
        let args = format!("--do-install{}{}", if self.desktop { " --desktop" } else { "" }, if self.cpu { " --cpu" } else { "" });
        let h = self.hwnd;
        std::thread::spawn(move || unsafe { PostMessageW(h, FINISHED, run_elevated(&args) as usize, 0) });
    }

    fn finished(&mut self, code: i32) {
        self.busy = false;
        self.done = code != FAILED && matches!(code, OK | NO_SENSOR | NEEDS_RESTART);
        if self.done { autostart::set(&Installer::default().exe().display().to_string(), self.auto); }
        self.note = match code {
            OK => "Installed. You can delete this setup file.",
            NEEDS_RESTART => "Installed. Restart the PC once to get the CPU temperature.",
            NO_SENSOR => "Installed without the CPU temperature. You can run this setup again later.",
            _ => "The installation did not finish. You can try again.",
        };
        unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
    }
}

unsafe extern "system" fn proc(h: H, msg: u32, wp: usize, l: isize) -> isize {
    let with = |f: &mut dyn FnMut(&mut Window)| WINDOW.with(|w| if let Ok(mut w) = w.try_borrow_mut() { if let Some(w) = w.as_mut() { f(w) } });
    let event = |ev: Ev, at: Option<isize>| with(&mut |w| { if let Some(l) = at { w.ui.mouse = mouse_at(l, w.ui.c.scale); } w.pass(ev, Rc::default()); });
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            with(&mut |w| { w.pass(Ev::Draw, rc(0.0, 0.0, SIZE.0, SIZE.1)); w.ui.c.show(dc, ps.rc); });
            EndPaint(h, &ps);
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => event(Ev::Move, Some(l)),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { SetCapture(h); event(Ev::Down, Some(l)); }
        WM_LBUTTONUP => { ReleaseCapture(); event(Ev::Up, Some(l)); }
        WM_KEYDOWN => event(Ev::Key(wp as u32), None),
        WM_SETCURSOR if l as u16 == 1 => with(&mut |w| { SetCursor(LoadCursorW(0, w.ui.cursor as usize as *const u16)); }),
        FINISHED => with(&mut |w| w.finished(wp as i32)),
        WM_DESTROY => PostQuitMessage(0),
        WM_CLOSE => {
            let mut busy = false;
            with(&mut |w| busy = w.busy);
            if !busy { DestroyWindow(h); }
        }
        _ => return DefWindowProcW(h, msg, wp, l),
    }
    0
}
