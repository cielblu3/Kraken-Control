//! Web pages on the cooler's screen, as NZXT CAM shows them. Microsoft's WebView2, part of Windows,
//! draws the page in a window nobody sees, and pictures of it go to the screen up to ten times a second.
//! WebView2 is started only while a web page is chosen or being set up, and closed completely otherwise.
//! It is loaded the way OpenWebView2Loader does, so no extra DLL has to come along.

use crate::{Msg, Tell};
use kraken::layout;
use kraken::paint::{rc, Align, Rc};
use kraken::sensor::cpu_name;
use kraken::ui::*;
use kraken::util::*;
use kraken::win::*;
use kraken::worker::Frames;
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};

type HR = i32;
const E_NOINTERFACE: HR = 0x8000_4002u32 as i32;
const E_POINTER: HR = 0x8000_4003u32 as i32;

/// Calls method `$i` of a COM object.
macro_rules! call {
    ($o:expr, $i:expr $(, $t:ty = $a:expr)*) => {{
        let o: Ptr = $o;
        let f: unsafe extern "system" fn(Ptr $(, $t)*) -> HR = std::mem::transmute(*(*(o as *const *const usize)).add($i));
        f(o $(, $a)*)
    }};
}

const fn iid(a: u32, b: u16, c: u16, d: [u8; 8]) -> GUID { GUID(a, b, c, d) }
const IUNKNOWN: GUID = iid(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const ENV_DONE: GUID = iid(0x4e8a3389, 0xc9d8, 0x4bd2, [0xb6, 0xb5, 0x12, 0x4f, 0xee, 0x6c, 0xc1, 0x4d]);
const CONTROLLER_DONE: GUID = iid(0x6c4819f3, 0xc9b7, 0x4260, [0x81, 0x27, 0xc9, 0xf5, 0xbd, 0xe7, 0xf6, 0x8c]);
const CAPTURE_DONE: GUID = iid(0x697e05e9, 0x3d8f, 0x45fa, [0x96, 0xf4, 0x8f, 0xfe, 0x1e, 0xde, 0xda, 0xf5]);
const SCRIPT_DONE: GUID = iid(0x49511172, 0xcc67, 0x4bca, [0x99, 0x23, 0x13, 0x71, 0x12, 0xf4, 0xc4, 0xcc]);
const ADD_SCRIPT_DONE: GUID = iid(0xb99369f3, 0x9b11, 0x47b5, [0xbc, 0x6f, 0x8e, 0x78, 0x95, 0xfc, 0xea, 0x17]);
const NAVIGATED: GUID = iid(0xd33a35bf, 0x1c49, 0x4f98, [0x93, 0xab, 0x00, 0x6e, 0x05, 0x33, 0xfe, 0x1c]);
const PROCESS_FAILED: GUID = iid(0x79e0aea4, 0x990b, 0x42d9, [0xaa, 0x1d, 0x0f, 0xcc, 0x2e, 0x5b, 0xc7, 0xf1]);
const NEW_WINDOW: GUID = iid(0xd4c185fe, 0xc81c, 0x4989, [0x97, 0xaf, 0x2d, 0x3f, 0xa7, 0xab, 0x56, 0x51]);
const CONTROLLER2: GUID = iid(0xc979903e, 0xd4ca, 0x4228, [0x92, 0xeb, 0x47, 0xee, 0x3f, 0xa9, 0x6e, 0xab]);
const CONTROLLER3: GUID = iid(0xf9614724, 0x5d2b, 0x41dc, [0xae, 0xf7, 0x73, 0xd6, 0x2b, 0x51, 0x54, 0x3b]);
const WEBVIEW8: GUID = iid(0xE9632730, 0x6E1E, 0x43AB, [0xB7, 0xB8, 0x7B, 0x2C, 0x9E, 0x62, 0xE0, 0x94]);
const WEBVIEW4: GUID = iid(0x20d02d59, 0x6df2, 0x42dc, [0xbd, 0x06, 0xf9, 0x8a, 0x69, 0x4b, 0x13, 0x02]);
const DOWNLOAD: GUID = iid(0xefedc989, 0xc396, 0x41ca, [0x83, 0xf7, 0x07, 0xf8, 0x45, 0xa5, 0x57, 0x24]);
const OPTIONS: GUID = iid(0x2fde08a8, 0x1e9a, 0x4766, [0x8c, 0x05, 0x95, 0xa9, 0xce, 0xb9, 0xd1, 0xc5]);
const WEBVIEW3: GUID = iid(0xa0d6df20, 0x3b92, 0x416d, [0xaa, 0x0c, 0x43, 0x7a, 0x9c, 0x72, 0x78, 0x57]);
const MESSAGE: GUID = iid(0x57213f19, 0x00e6, 0x49fa, [0x8e, 0x07, 0x89, 0x8e, 0xa0, 0x1e, 0xcb, 0xd2]);

/// A reference to a COM object, released when dropped.
struct Com(Ptr);
impl Com {
    /// Keeps an object WebView2 lends to a callback.
    unsafe fn keep(p: usize) -> Option<Com> { if p == 0 { return None; } call!(p as Ptr, 1); Some(Com(p as Ptr)) }
    /// Calls a method that hands out an object.
    unsafe fn get(&self, i: usize) -> Option<Com> {
        let mut p = null_mut();
        if call!(self.0, i, *mut Ptr = &mut p) < 0 || p.is_null() { None } else { Some(Com(p)) }
    }
    unsafe fn query(&self, iid: &GUID) -> Option<Com> {
        let mut p = null_mut();
        if call!(self.0, 0, *const GUID = iid, *mut Ptr = &mut p) < 0 || p.is_null() { None } else { Some(Com(p)) }
    }
}
impl Drop for Com { fn drop(&mut self) { unsafe { call!(self.0, 2); } } }

// ---- callbacks: one kind of object for all of them -------------------------------------------

/// Every WebView2 callback has one method after IUnknown's, with at most two arguments.
#[repr(C)]
struct Handler { vtbl: &'static HandlerVtbl, refs: AtomicU32, iid: GUID, f: Box<dyn FnMut(usize, usize)> }
#[repr(C)]
struct HandlerVtbl {
    qi: unsafe extern "system" fn(*mut Handler, *const GUID, *mut Ptr) -> HR,
    add: unsafe extern "system" fn(*mut Handler) -> u32,
    release: unsafe extern "system" fn(*mut Handler) -> u32,
    invoke: unsafe extern "system" fn(*mut Handler, usize, usize) -> HR,
}
static HANDLER: HandlerVtbl = HandlerVtbl { qi: h_qi, add: h_add, release: h_release, invoke: h_invoke };

unsafe extern "system" fn h_qi(h: *mut Handler, iid: *const GUID, out: *mut Ptr) -> HR {
    if out.is_null() { return E_POINTER; }
    if *iid == IUNKNOWN || *iid == (*h).iid { *out = h as Ptr; h_add(h); 0 } else { *out = null_mut(); E_NOINTERFACE }
}
unsafe extern "system" fn h_add(h: *mut Handler) -> u32 { (*h).refs.fetch_add(1, Ordering::Relaxed) + 1 }
unsafe extern "system" fn h_release(h: *mut Handler) -> u32 {
    let n = (*h).refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if n == 0 { drop(Box::from_raw(h)); }
    n
}
unsafe extern "system" fn h_invoke(h: *mut Handler, a: usize, b: usize) -> HR { ((*h).f)(a, b); 0 }

/// Gives WebView2 a callback; it keeps it as long as it needs it.
unsafe fn handing(iid: GUID, f: impl FnMut(usize, usize) + 'static, call: impl FnOnce(Ptr) -> HR) -> HR {
    let h = Box::into_raw(Box::new(Handler { vtbl: &HANDLER, refs: AtomicU32::new(1), iid, f: Box::new(f) }));
    let r = call(h as Ptr);
    h_release(h);
    r
}

// ---- environment options: only the browser's command line matters ----------------------------

/// Pictures are taken of a window nobody sees, so the browser must not pause it for being hidden.
/// Drawing runs in a GPU process of its own: inside the browser process, as before 2.7.3, a graphics card that reset
/// (on resizing a window, for one) left pictures and text black for good, as nothing could start drawing again.
const BROWSER_ARGUMENTS: &str = "--disable-features=CalculateNativeWinOcclusion --disable-background-timer-throttling \
    --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --autoplay-policy=no-user-gesture-required --mute-audio";

type Text = unsafe extern "system" fn(Ptr, *mut *mut u16) -> HR;
type Ignore = unsafe extern "system" fn(Ptr, usize) -> HR;
#[repr(C)]
struct OptionsVtbl {
    qi: unsafe extern "system" fn(Ptr, *const GUID, *mut Ptr) -> HR,
    add: unsafe extern "system" fn(Ptr) -> u32,
    release: unsafe extern "system" fn(Ptr) -> u32,
    arguments: Text, set_arguments: Ignore,
    language: Text, set_language: Ignore,
    version: Text, set_version: Ignore,
    single_sign_on: unsafe extern "system" fn(Ptr, *mut i32) -> HR, set_single_sign_on: Ignore,
}
#[repr(C)]
struct Options { vtbl: &'static OptionsVtbl }
static OPTIONS_OBJECT: Options = Options { vtbl: &OptionsVtbl {
    qi: o_qi, add: o_count, release: o_count, arguments: o_arguments, set_arguments: o_ignore, language: o_empty, set_language: o_ignore,
    version: o_version, set_version: o_ignore, single_sign_on: o_no, set_single_sign_on: o_ignore,
} };

unsafe extern "system" fn o_qi(o: Ptr, iid: *const GUID, out: *mut Ptr) -> HR {
    if *iid == IUNKNOWN || *iid == OPTIONS { *out = o; 0 } else { *out = null_mut(); E_NOINTERFACE }
}
unsafe extern "system" fn o_count(_: Ptr) -> u32 { 1 } // never freed
unsafe fn o_text(s: &str, out: *mut *mut u16) -> HR {
    let w = wide(s);
    let p = CoTaskMemAlloc(w.len() * 2) as *mut u16;
    if p.is_null() { return E_POINTER; }
    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
    *out = p;
    0
}
unsafe extern "system" fn o_arguments(_: Ptr, out: *mut *mut u16) -> HR { o_text(BROWSER_ARGUMENTS, out) }
unsafe extern "system" fn o_empty(_: Ptr, out: *mut *mut u16) -> HR { o_text("", out) }
unsafe extern "system" fn o_version(_: Ptr, out: *mut *mut u16) -> HR { o_text("86.0.616.0", out) }
unsafe extern "system" fn o_no(_: Ptr, out: *mut i32) -> HR { *out = 0; 0 }
unsafe extern "system" fn o_ignore(_: Ptr, _: usize) -> HR { 0 }

fn options() -> Ptr { &OPTIONS_OBJECT as *const Options as Ptr }

// ---- state ----------------------------------------------------------------------------------

struct View { controller: Com, view: Com }

#[derive(Clone, Copy, PartialEq)]
enum Kind { Screen, Setup, Designer }

/// A screen's width, height and whether it is round.
pub type Canvas = (u32, u32, bool);
pub const ROUND: Canvas = (640, 640, true);

#[derive(Default)]
struct State {
    env: Option<Com>,
    starting: bool,
    tell: Option<Tell>,
    frames: Option<Frames>,
    /// The page wanted on the cooler's screen, the window it is drawn in, and its view.
    screen_url: Option<String>,
    screen_host: H,
    screen: Option<View>,
    /// The screen view's size and shape, or None for the Kraken's round 640 x 640.
    canvas: Option<Canvas>,
    /// The LCD designer's window, its view, and the screen it designs for.
    designer: Option<DesignerWindow>,
    designer_view: Option<View>,
    designer_canvas: Option<Canvas>,
    /// The designer's page has changes that are not saved.
    designer_dirty: bool,
    /// Pump and fan speeds in rpm.
    pump: Option<f64>,
    fan: Option<f64>,
    /// The visible window for setting up a page.
    setup_url: Option<String>,
    setup: Option<View>,
    window: Option<SetupWindow>,
    /// Readings for the page.
    liquid: Option<f64>,
    cpu: Option<f64>,
    times: (u64, u64),
    load: f64,
    pictures: u32,
    /// The main window is open and shows the page as it plays, and when it last got a picture.
    watched: bool,
    shown_at: Option<std::time::Instant>,
    /// The last picture, and how many pictures to skip because the page stays the same.
    last: Vec<u8>,
    same: u32,
    skip: u32,
    clock: Option<CpuClock>,
    power: Option<f64>,
    /// The graphics card, once looked for; None inside when there is none.
    gpu: Option<Option<kraken::gpu::Gpu>>,
}

/// The processor's clock as Task Manager shows it: its performance in percent of the base clock.
pub struct CpuClock { query: H, counter: H, base: f64, max: f64 }
impl CpuClock {
    pub fn open() -> Option<CpuClock> {
        let base = unsafe {
            let mut k = 0;
            if RegOpenKeyExW(HKLM, wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0").as_ptr(), 0, KEY_READ, &mut k) != 0 { return None; }
            let (mut v, mut len, mut kind) = (0u32, 4u32, 0u32);
            let r = RegQueryValueExW(k, wide("~MHz").as_ptr(), null_mut(), &mut kind, &mut v as *mut u32 as *mut u8, &mut len);
            RegCloseKey(k);
            if r != 0 || kind != 4 || v == 0 { return None; }
            v as f64
        };
        unsafe {
            let (mut query, mut counter) = (0, 0);
            if PdhOpenQueryW(null(), 0, &mut query) != 0 { return None; }
            let path = wide(r"\Processor Information(_Total)\% Processor Performance");
            if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0 { PdhCloseQuery(query); return None; }
            PdhCollectQueryData(query);
            Some(CpuClock { query, counter, base, max: base })
        }
    }
    /// The clock in MHz since the last call.
    pub fn read(&mut self) -> f64 {
        const DOUBLE: u32 = 0x200;
        let mut v = PDH_FMT_COUNTERVALUE::default();
        let ok = unsafe { PdhCollectQueryData(self.query) == 0 && PdhGetFormattedCounterValue(self.counter, DOUBLE, null_mut(), &mut v) == 0 };
        let mhz = if ok && v.value.is_finite() { self.base * v.value / 100.0 } else { 0.0 };
        self.max = self.max.max(mhz);
        mhz
    }
}
impl Drop for CpuClock { fn drop(&mut self) { unsafe { PdhCloseQuery(self.query) }; } }

thread_local! {
    static WEB: RefCell<State> = RefCell::new(State::default());
    static CAPTURING: Cell<bool> = const { Cell::new(false) };
    static FPS: Cell<u32> = const { Cell::new(15) };
    /// The designer's layout on the screen says nothing on it moves: then twice a second is enough.
    static STILL: Cell<bool> = const { Cell::new(false) };
    /// Windows is about to turn the display off or sleep: the page is closed and no pictures are taken.
    static ASLEEP: Cell<bool> = const { Cell::new(false) };
}

/// Runs something with the state. WebView2 calls back only from the message loop, so the state is
/// free then; when it is not, the call is skipped.
fn with<T: Default>(f: impl FnOnce(&mut State) -> T) -> T {
    WEB.with(|w| w.try_borrow_mut().map(|mut w| f(&mut w)).unwrap_or_else(|_| { log("Web page: busy"); T::default() }))
}

fn tell(s: &State, m: Msg) { if let Some(t) = &s.tell { t.send(m); } }

const CAPTURE_TIMER: usize = 1;
const DATA_TIMER: usize = 2;
const IDLE_TIMER: usize = 5;
const RETRY_TIMER: usize = 3;
const RESTART_TIMER: usize = 4;
/// Pictures taken a second at most. The cooler side sends at most ten a second.
/// Pictures a second, as chosen in the main window.
pub const FRAME_RATES: [u32; 3] = [15, 30, 60];
fn capture_ms() -> u32 { let ms = 1000 / FPS.get().clamp(1, 60); if STILL.get() { ms.max(500) } else { ms } }

// ---- what the app calls ---------------------------------------------------------------------

/// Shows a web page on the cooler's screen from now on.
/// The page is drawn at `canvas`; pages made for NZXT CAM get the round 640 x 640 they expect.
pub fn show(url: &str, canvas: Canvas, frames: Frames, t: Tell) {
    // The designer's layouts are drawn by the app itself now; WebView2 is only for web pages.
    if layout::is_designer(url) { hide_page(); crate::native::show(canvas, frames, t); return; }
    crate::native::stop();
    let rebuild = with(|s| {
        s.frames = Some(frames);
        s.tell = Some(t);
        let same = s.screen_url.as_deref() == Some(url);
        s.screen_url = Some(url.to_string());
        let canvas = Some(canvas).filter(|c| *c != ROUND);
        if s.canvas != canvas { s.canvas = canvas; return s.screen.is_some(); }
        if let (Some(v), false) = (&s.screen, same) { navigate(v, &screen_address(url)); }
        false
    });
    if rebuild { rebuild_screen(); } else { start(); }
}

/// The screen's size changed, as another cooler was connected or the screen was turned.
pub fn set_canvas(canvas: Canvas) {
    crate::native::set_canvas(canvas);
    let rebuild = with(|s| {
        let canvas = Some(canvas).filter(|c| *c != ROUND);
        if s.canvas == canvas { return false; }
        s.canvas = canvas;
        s.screen.is_some()
    });
    if rebuild { rebuild_screen(); }
}

/// Makes the screen's view again, for a new size. WebView2 itself stays.
fn rebuild_screen() {
    let (v, host) = with(|s| { s.last.clear(); (s.screen.take(), std::mem::take(&mut s.screen_host)) });
    close(v);
    CAPTURING.set(false);
    unsafe { if host != 0 { DestroyWindow(host); } }
    start();
}

/// The designer's layout was saved: the screen shows it now.
pub fn reload_screen() {
    crate::native::reload();
    let view = with(|s| s.screen.as_ref().filter(|_| s.screen_url.as_deref().is_some_and(layout::is_designer)).map(|v| v.view.0 as usize));
    if let Some(view) = view { run_script(view, "if(window.kcReload)window.kcReload();"); }
}

fn run_script(view: usize, script: &str) {
    let script = wide(script);
    unsafe { handing(SCRIPT_DONE, |_, _| {}, |h| call!(view as Ptr, 29, *const u16 = script.as_ptr(), Ptr = h)); }
}

/// Opens the LCD designer, for a screen of this size and shape.
pub fn open_designer(canvas: Canvas, t: Tell) {
    let open = with(|s| {
        s.tell = Some(t);
        s.designer_canvas = Some(canvas);
        if let Some(w) = &s.designer {
            unsafe { if IsIconic(w.hwnd) != 0 { ShowWindow(w.hwnd, 9); } SetForegroundWindow(w.hwnd); }
            return false;
        }
        true
    });
    if !open { return; }
    if let Err(e) = layout::prepare() { log(&format!("Designer: the folder could not be made: {e}")); }
    let w = DesignerWindow::new();
    with(|s| s.designer = Some(w));
    start();
}

/// Tells the designer which screen is connected now.
pub fn designer_canvas(canvas: Canvas) {
    let changed = with(|s| { let c = s.designer_canvas != Some(canvas); s.designer_canvas = Some(canvas); c && s.designer_view.is_some() });
    if changed { designer_reply("canvas", &format!("{} {} {}", canvas.0, canvas.1, if canvas.2 { "round" } else { "rect" })); }
}

/// The window the designer's file windows belong to.
pub fn designer_window() -> H { with(|s| s.designer.as_ref().map_or(0, |w| w.hwnd)) }

/// Answers the designer page: a name, then what goes with it.
pub fn designer_reply(name: &str, text: &str) {
    let view = with(|s| s.designer_view.as_ref().map(|v| v.view.0 as usize));
    let Some(view) = view else { return };
    let m = wide(&format!("{name}\n{text}"));
    unsafe { call!(view as Ptr, 33, *const u16 = m.as_ptr()); }
}

/// The pump's and the fans' speeds, for pages.
pub fn cooler(pump: Option<f64>, fan: Option<f64>) { crate::native::cooler(pump, fan); with(|s| { s.pump = pump; s.fan = fan; }); }

/// Sets how many pictures a second are taken of the page, and tells the page.
pub fn set_frame_rate(fps: u32) {
    let fps = fps.clamp(1, 60);
    FPS.set(fps);
    crate::native::set_frame_rate(fps);
    let view = with(|s| {
        if s.screen_host != 0 && s.screen.is_some() { unsafe { SetTimer(s.screen_host, CAPTURE_TIMER, capture_ms(), 0) }; }
        s.screen.as_ref().map(|v| v.view.0 as usize)
    });
    if let Some(view) = view {
        let script = wide(&format!("if(window.nzxt&&window.nzxt.v1)window.nzxt.v1.targetFps={fps};"));
        unsafe { handing(SCRIPT_DONE, |_, _| {}, |h| call!(view as Ptr, 29, *const u16 = script.as_ptr(), Ptr = h)); }
    }
}

/// Closes the page on the cooler's screen, and WebView2 too unless the setup window is open.
pub fn hide() {
    crate::native::stop();
    hide_page();
}

/// Closes the web page on the screen, and WebView2 too unless a window of it is open.
fn hide_page() {
    let (v, host) = with(|s| { s.screen_url = None; s.last.clear(); (s.screen.take(), std::mem::take(&mut s.screen_host)) });
    close(v);
    CAPTURING.set(false); // a picture being taken is never finished once its view is closed
    unsafe { if host != 0 { DestroyWindow(host); } }
    let env = with(finish);
    drop(env);
}

/// Opens the window for setting up a page.
pub fn open_setup(url: &str, t: Tell) {
    let open = with(|s| {
        s.tell = Some(t);
        if let Some(w) = &s.window {
            unsafe { if IsIconic(w.hwnd) != 0 { ShowWindow(w.hwnd, 9); } SetForegroundWindow(w.hwnd); }
            return false;
        }
        true
    });
    if !open { return; }
    // Made outside the state, as Windows calls the new window while making it.
    let w = SetupWindow::new(url);
    with(|s| { s.window = Some(w); s.setup_url = Some(url.to_string()).filter(|u| !u.is_empty()); });
    start();
}

/// Whether the main window is open, so pictures of the page go to its preview.
pub fn watch(on: bool) { crate::native::watch(on); with(|s| { s.watched = on; s.shown_at = None; }); }

/// Sends the last picture of the page again, for a window that just opened.
pub fn picture_again() { if crate::native::running() { crate::native::picture_again(); return; } with(|s| if !s.last.is_empty() { tell(s, Msg::WebPicture(s.last.clone())); }); }

/// Everything closes, for quitting.
pub fn stop() {
    hide();
    close_setup();
    close_designer();
}

/// The newest readings, passed to the page once a second.
pub fn readings(liquid: Option<f64>, cpu: Option<f64>) { crate::native::readings(liquid, cpu); with(|s| { if liquid.is_some() { s.liquid = liquid; } s.cpu = cpu; }); }

/// The processor's power in watts, from the sensor service.
pub fn cpu_power(w: Option<f64>) { crate::native::cpu_power(w); with(|s| s.power = w); }

/// For the message loop: Enter in the address box opens the page.
pub fn key(m: &MSG) -> bool {
    const VK_RETURN: usize = 13;
    if m.msg != WM_KEYDOWN || m.w != VK_RETURN { return false; }
    let hit = with(|s| s.window.as_ref().is_some_and(|w| w.edit == m.hwnd));
    if hit { open_typed(); }
    hit
}

/// The site's name, to show under the picture.
pub fn address_shown(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split(['/', '?', '#']).next().unwrap_or("").to_string()
}

/// Makes a typed address usable: only web addresses, with https:// when none is given.
pub fn clean(typed: &str) -> Option<String> {
    let t = typed.trim();
    if t.is_empty() || t.chars().any(|c| c.is_whitespace() || c.is_control()) { return None; }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") { return Some(t.to_string()); }
    if t.contains("://") || lower.starts_with("javascript:") || lower.starts_with("data:") || lower.starts_with("file:") { return None; }
    Some(format!("https://{t}"))
}

/// Pages made for NZXT CAM show their screen view when the address has kraken=1.
pub fn screen_address(url: &str) -> String {
    let (base, fragment) = url.split_once('#').map_or((url, None), |(a, b)| (a, Some(b)));
    let mut s = format!("{base}{}kraken=1", if base.contains('?') { "&" } else { "?" });
    if let Some(f) = fragment { s.push('#'); s.push_str(f); }
    s
}

// ---- starting and closing WebView2 ------------------------------------------------------------

/// The browser part of WebView2, found the way Microsoft's loader finds it.
fn runtime_dll() -> Option<Vec<u16>> {
    const CLIENT: &str = r"SOFTWARE\Microsoft\EdgeUpdate\ClientState\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    const READ_32BIT_VIEW: u32 = 0x20019 | 0x200;
    for root in [HKLM, HKCU] {
        unsafe {
            let mut k = 0;
            if RegOpenKeyExW(root, wide(CLIENT).as_ptr(), 0, READ_32BIT_VIEW, &mut k) != 0 { continue; }
            let mut buf = vec![0u16; 1024];
            let mut len = (buf.len() * 2) as u32;
            let mut kind = 0;
            let r = RegQueryValueExW(k, wide("EBWebView").as_ptr(), null_mut(), &mut kind, buf.as_mut_ptr() as *mut u8, &mut len);
            RegCloseKey(k);
            if r != 0 || kind != 1 { continue; }
            let dll = std::path::Path::new(&narrow(&buf)).join(r"EBWebView\x64\EmbeddedBrowserWebView.dll");
            if dll.is_file() { return Some(wide_path(&dll)); }
        }
    }
    None
}

fn data_folder() -> Vec<u16> {
    let local = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from);
    let demo = folder().starts_with(std::env::temp_dir());
    let f = match local { Some(l) if !demo => l.join(r"KrakenControl\WebView"), _ => folder().join("WebView") };
    wide_path(&f)
}

/// Starts WebView2 if needed, then makes the views that are wanted.
fn start() {
    let go = with(|s| {
        if s.env.is_some() { return false; }
        if s.starting { return false; }
        s.starting = true;
        true
    });
    if !go { return make_views(); }
    let problem = unsafe {
        type Create = unsafe extern "system" fn(u32, i32, *const u16, Ptr, Ptr) -> HR;
        CoInitializeEx(null_mut(), 2); // WebView2 wants a single-threaded apartment on this thread
        let dll = runtime_dll().map(|d| LoadLibraryExW(d.as_ptr(), 0, 8)).unwrap_or(0);
        let create = if dll == 0 { 0 } else { GetProcAddress(dll, b"CreateWebViewEnvironmentWithOptionsInternal\0".as_ptr()) };
        if create == 0 {
            Some("Web pages need Microsoft Edge WebView2 Runtime, which is part of Windows 11. It was not found on this PC.".to_string())
        } else {
            let create: Create = std::mem::transmute(create);
            let folder = data_folder();
            let r = handing(ENV_DONE, |hr, env| {
                let env = if (hr as i32) < 0 { log(&format!("Web page: WebView2 did not start ({:08X})", hr as u32)); None } else { Com::keep(env) };
                let ok = env.is_some();
                with(|s| {
                    s.starting = false;
                    s.env = env;
                    if !ok { tell(s, Msg::WebProblem("WebView2 did not start. Details are in the log.".into())); }
                });
                if ok { make_views(); }
            }, |h| create(1, 0, folder.as_ptr(), options(), h));
            (r < 0).then(|| format!("WebView2 did not start ({:08X}).", r as u32))
        }
    };
    if let Some(p) = problem {
        log(&format!("Web page: {p}"));
        with(|s| { s.starting = false; tell(s, Msg::WebProblem(p)); });
    }
}

/// Makes the screen view and the setup view when wanted and not there yet.
fn make_views() {
    let todo = with(|s| {
        let Some(env) = &s.env else { return vec![] };
        let mut todo = vec![];
        if s.screen_url.is_some() && s.screen.is_none() && s.screen_host == 0 {
            s.screen_host = screen_host(s.canvas.unwrap_or(ROUND));
            todo.push((Kind::Screen, s.screen_host, env.0 as usize));
        }
        if let Some(w) = s.window.as_mut().filter(|w| !w.creating && s.setup.is_none()) {
            w.creating = true;
            todo.push((Kind::Setup, w.hwnd, env.0 as usize));
        }
        if let Some(w) = s.designer.as_mut().filter(|w| !w.creating && s.designer_view.is_none()) {
            w.creating = true;
            todo.push((Kind::Designer, w.hwnd, env.0 as usize));
        }
        todo
    });
    for (kind, host, env) in todo {
        let r = unsafe {
            handing(CONTROLLER_DONE, move |hr, c| {
                let c = if (hr as i32) < 0 { None } else { Com::keep(c) };
                made(kind, host, c, hr as u32);
            }, |h| call!(env as Ptr, 3, H = host, Ptr = h))
        };
        if r < 0 { made(kind, host, None, r as u32); }
    }
}

/// A new view: set it up and load its page.
fn made(kind: Kind, host: H, controller: Option<Com>, hr: u32) {
    let Some(controller) = controller else {
        log(&format!("Web page: the view could not be made ({hr:08X})"));
        with(|s| tell(s, Msg::WebProblem("WebView2 could not show the page. Details are in the log.".into())));
        return;
    };
    let Some(view) = (unsafe { controller.get(25) }) else { return };
    let v = View { controller, view };
    let (cw, ch, round) = with(|s| s.canvas).unwrap_or(ROUND);
    unsafe {
        // The designer's page and pictures come from a folder on this PC, under a made-up address.
        if let (Some(v3), Ok(dir)) = (v.view.query(&WEBVIEW3), layout::prepare()) {
            const ALLOW: i32 = 1;
            let r = call!(v3.0, 71, *const u16 = wide(layout::HOST).as_ptr(), *const u16 = wide_path(&dir).as_ptr(), i32 = ALLOW);
            if r < 0 { log(&format!("Designer: the folder could not be mapped ({:08X})", r as u32)); }
        }
        if let Some(c2) = v.controller.query(&CONTROLLER2) { call!(c2.0, 27, u32 = 0x0000_00FF); } // opaque black
        if let Some(settings) = v.view.get(3) {
            call!(settings.0, 8, i32 = 0); // no alert boxes that would stop the page
            call!(settings.0, 10, i32 = 0); // no status bar
            if kind != Kind::Setup { call!(settings.0, 12, i32 = 0); call!(settings.0, 18, i32 = 0); }
            if kind == Kind::Screen { call!(settings.0, 14, i32 = 0); }
        }
        if let Some(v8) = v.view.query(&WEBVIEW8) { call!(v8.0, 84, i32 = 1); }
        let mut token = 0i64;
        handing(NAVIGATED, move |_, args| navigated(kind, args), |h| call!(v.view.0, 15, Ptr = h, *mut i64 = &mut token));
        handing(PROCESS_FAILED, move |_, args| failed(kind, args), |h| call!(v.view.0, 25, Ptr = h, *mut i64 = &mut token));
        // Pages may not save files on this PC: every download is cancelled before it starts.
        if let Some(v4) = v.view.query(&WEBVIEW4) {
            handing(DOWNLOAD, |_, args| { if args != 0 { call!(args as Ptr, 5, i32 = 1); call!(args as Ptr, 9, i32 = 1); } }, |h| call!(v4.0, 75, Ptr = h, *mut i64 = &mut token));
        }
        if kind == Kind::Designer {
            // The designer's page asks the program for files and to save its layout.
            handing(MESSAGE, |_, args| designer_message(args), |h| call!(v.view.0, 34, Ptr = h, *mut i64 = &mut token));
           handing(NEW_WINDOW, |_, args| { if args != 0 { call!(args as Ptr, 6, i32 = 1); } }, |h| call!(v.view.0, 44, Ptr = h, *mut i64 = &mut token));
        }
        if kind == Kind::Screen {
            // The designer's layout says whether anything on it moves; other pages say nothing and are pictured as fast as chosen.
            handing(MESSAGE, |_, args| screen_message(args), |h| call!(v.view.0, 34, Ptr = h, *mut i64 = &mut token));
            // The screen view is the cooler's screen at scale 1: 640 by 640 as NZXT CAM makes it, or the designer's canvas.
            if let Some(c3) = v.controller.query(&CONTROLLER3) { call!(c3.0, 31, i32 = 0); call!(c3.0, 29, f64 = 1.0); }
            let r = RECT { l: 0, t: 0, r: cw as i32, b: ch as i32 };
            call!(v.controller.0, 6, *const RECT = &r);
            // Pages must not open more windows from the hidden one.
            handing(NEW_WINDOW, |_, args| { if args != 0 { call!(args as Ptr, 6, i32 = 1); } }, |h| call!(v.view.0, 44, Ptr = h, *mut i64 = &mut token));
            // The screen takes 10 pictures a second, so the page needs to draw no more often than that.
            // Animations driven by script are slowed to that pace, which saves drawing work.
            let script = wide(&concat!(
                "window.nzxt=window.nzxt||{};window.nzxt.v1=Object.assign(window.nzxt.v1||{},{width:WIDTH,height:HEIGHT,shape:'NZXTSHAPE',targetFps:FPS});",
                "window.krakenControl=Object.assign(window.krakenControl||{},{version:1,width:WIDTH,height:HEIGHT,shape:'SHAPE'});",
                "(function(){var ids=0,wait={};",
                "window.requestAnimationFrame=function(cb){var id=++ids,gap=1000/((window.nzxt.v1&&window.nzxt.v1.targetFps)||15);",
                "wait[id]=setTimeout(function(){delete wait[id];cb(performance.now());},gap-performance.now()%gap);return id;};",
                "window.cancelAnimationFrame=function(id){clearTimeout(wait[id]);delete wait[id];};})();"
            ).replace("FPS", &FPS.get().to_string()).replace("WIDTH", &cw.to_string()).replace("HEIGHT", &ch.to_string())
                .replace("NZXTSHAPE", if round { "circle" } else { "rectangle" }).replace("SHAPE", if round { "round" } else { "rect" }));
            handing(ADD_SCRIPT_DONE, |_, _| {}, |h| call!(v.view.0, 27, *const u16 = script.as_ptr(), Ptr = h));
        }
    }
    let keep = with(|s| {
        match kind {
            Kind::Screen if s.screen_url.is_some() && s.screen_host == host => {
                unsafe { SetTimer(host, IDLE_TIMER, 5000, 0); }
                if ASLEEP.get() { return Some(v); } // paused while it was being made: made again on input
                navigate(&v, &screen_address(s.screen_url.as_deref().unwrap_or("")));
                STILL.set(false); // until the page says otherwise
                unsafe { SetTimer(host, CAPTURE_TIMER, capture_ms(), 0); SetTimer(host, DATA_TIMER, 1000, 0); }
                s.screen = Some(v);
                None
            }
            Kind::Designer if s.designer.as_ref().is_some_and(|w| w.hwnd == host) => {
                if let Some(w) = s.designer.as_mut() { w.creating = false; w.fit(&v); }
                let (w, h, round) = s.designer_canvas.unwrap_or(ROUND);
                navigate(&v, &layout::editor_url(w, h, round));
                s.designer_view = Some(v);
                None
            }
            Kind::Setup if s.window.as_ref().is_some_and(|w| w.hwnd == host) => {
                if let Some(w) = s.window.as_mut() { w.creating = false; w.fit(&v); }
                if let Some(u) = &s.setup_url { navigate(&v, u); }
                s.setup = Some(v);
                None
            }
            _ => Some(v), // no longer wanted
        }
    });
    close(keep);
    if kind == Kind::Designer {
        // The keyboard goes to the page. Outside the state, as the page's window is told at once.
        let c = with(|s| s.designer_view.as_ref().map(|v| v.controller.0 as usize));
        if let Some(c) = c { unsafe { call!(c as Ptr, 12, i32 = 0); } }
    }
}

fn navigate(v: &View, url: &str) {
    let r = unsafe { call!(v.view.0, 5, *const u16 = wide(url).as_ptr()) };
    if r < 0 { log(&format!("Web page: the address was refused ({:08X})", r as u32)); }
}

fn navigated(kind: Kind, args: usize) {
    let mut ok = 0i32;
    let mut status = 0i32;
    unsafe { if args != 0 { call!(args as Ptr, 3, *mut i32 = &mut ok); call!(args as Ptr, 4, *mut i32 = &mut status); } }
    if ok != 0 { if kind == Kind::Screen { with(|s| tell(s, Msg::WebLoaded)); } return; }
    log(&format!("Web page: loading failed, status {status}"));
    if kind != Kind::Screen { return; }
    // Maybe there is no internet yet, right after Windows starts: try again a little later.
    with(|s| {
        tell(s, Msg::WebProblem("The web page could not be loaded. Trying again every 30 seconds.".into()));
        unsafe { SetTimer(s.screen_host, RETRY_TIMER, 30_000, 0) };
    });
}

fn failed(kind: Kind, args: usize) {
    // What stopped: 0 is WebView2 itself, with every view; 1 to 3 a page's own process; 6 the one that draws.
    let mut what = -1i32;
    if args != 0 { unsafe { call!(args as Ptr, 3, *mut i32 = &mut what); } }
    log(&format!("Web page: the browser part stopped ({}, kind {what})", match kind { Kind::Screen => "screen", Kind::Setup => "setup", Kind::Designer => "designer" }));
    // It was left black until the app was started again. Now it starts again by itself, after the event.
    // A GPU process or a helper that stops is started again by WebView2 itself, and the pages keep going.
    let page = matches!(what, 1..=3);
    unsafe {
        if what == 0 { SetTimer(0, 0, 500, restart_browser as *const () as usize); }
        else if kind == Kind::Designer && page { SetTimer(0, 0, 300, reload_designer as *const () as usize); }
        else if kind == Kind::Screen && page { with(|s| SetTimer(s.screen_host, RESTART_TIMER, 3000, 0)); }
    }
}

/// WebView2 itself stopped, so all its views are gone: they are made again, from a new start.
unsafe extern "system" fn restart_browser(_: H, _: u32, id: usize, _: u32) {
    KillTimer(0, id);
    let (screen, designer, setup, env, host) = with(|s| {
        s.last.clear();
        s.starting = false;
        if let Some(w) = s.designer.as_mut() { w.creating = false; }
        if let Some(w) = s.window.as_mut() { w.creating = false; }
        (s.screen.take(), s.designer_view.take(), s.setup.take(), s.env.take(), std::mem::take(&mut s.screen_host))
    });
    for v in [screen, designer, setup] { close(v); }
    if host != 0 { DestroyWindow(host); }
    CAPTURING.set(false);
    drop(env);
    log("Web page: starting WebView2 again");
    start();
}

/// The designer's page stopped or hung: it is loaded again, with the layout last saved.
unsafe extern "system" fn reload_designer(_: H, _: u32, id: usize, _: u32) {
    KillTimer(0, id);
    let view = with(|s| s.designer_view.as_ref().map(|v| v.view.0 as usize));
    if let Some(v) = view { call!(v as Ptr, 31); }
}

/// Closes a view, outside of the state, as closing can call back.
fn close(v: Option<View>) {
    if let Some(v) = v { unsafe { call!(v.controller.0, 24); } }
}

/// Lets WebView2 go when nothing uses it, which ends its processes.
fn finish(s: &mut State) -> Option<Com> {
    if s.screen_url.is_some() || s.window.is_some() || s.designer.is_some() || s.starting { return None; }
    s.frames = None;
    s.clock = None;
    s.gpu = None;
    s.env.take()
}

fn close_setup() {
    let (v, w) = with(|s| { s.setup_url = None; (s.setup.take(), s.window.take()) });
    close(v);
    if let Some(w) = w { w.destroy(); }
    let env = with(finish);
    drop(env);
}

// ---- the hidden window and the pictures --------------------------------------------------------

fn screen_host(c: Canvas) -> H {
    let class = wide("KrakenControlWebScreen");
    unsafe {
        let inst = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW { style: 0, proc: screen_proc, cls_extra: 0, wnd_extra: 0, instance: inst, icon: 0, cursor: 0, background: 0, menu: null(), name: class.as_ptr() });
        const TOOL_NO_ACTIVATE: u32 = 0x80 | 0x0800_0000;
        const POPUP: u32 = 0x8000_0000;
        // Far outside every display. It counts as shown, so the browser keeps drawing.
        let h = CreateWindowExW(TOOL_NO_ACTIVATE, class.as_ptr(), wide("Kraken Control web page").as_ptr(), POPUP, -24000, -24000, c.0 as i32, c.1 as i32, 0, 0, inst, null_mut());
        ShowWindow(h, 4);
        h
    }
}

unsafe extern "system" fn screen_proc(h: H, msg: u32, w: usize, l: isize) -> isize {
    if msg != WM_TIMER { return DefWindowProcW(h, msg, w, l); }
    match w {
        CAPTURE_TIMER => capture(),
        DATA_TIMER => send_readings(),
        IDLE_TIMER => check_idle(),
        RETRY_TIMER => { KillTimer(h, w); with(|s| { if let (Some(v), Some(u)) = (&s.screen, &s.screen_url) { navigate(v, &screen_address(u)); } }); }
        RESTART_TIMER => {
            KillTimer(h, w);
            let url = with(|s| s.screen_url.clone());
            if let Some((url, frames, t, c)) = url.and_then(|u| with(|s| Some((u, s.frames.clone()?, s.tell.clone()?, s.canvas.unwrap_or(ROUND))))) {
                hide();
                show(&url, c, frames, t);
            }
        }
        _ => {}
    }
    0
}

/// Seconds without input after which Windows turns the display off, and after which it sleeps,
/// as the power plan in use says for mains or battery. 0 for never.
fn windows_idle_limits() -> (u32, u32) {
    const VIDEO: GUID = GUID(0x7516b95f, 0xf776, 0x4464, [0x8c, 0x53, 0x06, 0x16, 0x7f, 0x40, 0xcc, 0x99]);
    const VIDEO_OFF: GUID = GUID(0x3c0bc021, 0xc8a8, 0x4e07, [0xa9, 0x73, 0x6b, 0x14, 0xcb, 0xcb, 0x2b, 0x7e]);
    const SLEEP: GUID = GUID(0x238c9fa8, 0x0aad, 0x41ed, [0x83, 0xf4, 0x97, 0xbe, 0x24, 0x2c, 0x8f, 0x20]);
    const SLEEP_AFTER: GUID = GUID(0x29f6c1db, 0x86da, 0x48c5, [0x9f, 0xdb, 0xf2, 0xb6, 0x7b, 0x1f, 0x44, 0xda]);
    unsafe {
        let mut scheme: *mut GUID = null_mut();
        if PowerGetActiveScheme(0, &mut scheme) != 0 || scheme.is_null() { return (0, 0); }
        let mut power = [1u8; 12];
        let battery = GetSystemPowerStatus(&mut power) != 0 && power[0] == 0;
        let read = |sub: &GUID, setting: &GUID| {
            let mut v = 0u32;
            let r = if battery { PowerReadDCValueIndex(0, scheme, sub, setting, &mut v) } else { PowerReadACValueIndex(0, scheme, sub, setting, &mut v) };
            if r == 0 { v } else { 0 }
        };
        let limits = (read(&VIDEO, &VIDEO_OFF), read(&SLEEP, &SLEEP_AFTER));
        LocalFree(scheme as Ptr);
        limits
    }
}

/// What every program together asks of Windows now: 1 keep running, 2 keep the display on, 0x40 away mode.
fn requested() -> u32 {
    let mut state = 0u32;
    const SYSTEM_EXECUTION_STATE: i32 = 16;
    let r = unsafe { CallNtPowerInformation(SYSTEM_EXECUTION_STATE, null_mut(), 0, &mut state as *mut u32 as Ptr, 4) };
    if r != 0 { u32::MAX } else { state } // not known: everything counts as wanted
}

thread_local! {
    /// While the page is closed: the display was turned off, and sleep was asked for.
    static DONE: Cell<(bool, bool)> = const { Cell::new((false, false)) };
}

/// A playing video and the pictures taken of the page each make the browser keep the display on,
/// which keeps Windows from sleeping too. Hiding the page was not enough for either, so shortly
/// before Windows would turn the display off or sleep, the page is closed; its window and timers stay,
/// and the cooler keeps its last picture. Any input opens the page again.
/// Windows starts counting again from when the page lets go, which would make the display go off
/// and the PC sleep at about twice the time set. So when the time set has passed with no input and
/// no other program keeps the display on (or the PC awake), the app turns the display off (or puts
/// the PC to sleep) itself, as Windows would have.
fn check_idle() {
    let (display, sleep) = windows_idle_limits();
    let first = [display, sleep].into_iter().filter(|s| *s > 0).min().unwrap_or(0);
    let mut info = [8u32, 0];
    let idle = unsafe { if GetLastInputInfo(&mut info) != 0 { GetTickCount().wrapping_sub(info[1]) / 1000 } else { 0 } };
    // Checked every 5 seconds: 10 early, so nothing is held when the time comes.
    let asleep = first > 0 && idle + 10 >= first;
    if asleep != ASLEEP.get() {
        ASLEEP.set(asleep);
        DONE.set((false, false));
        log(&if asleep { format!("Web page: closed after {idle} s without input, so Windows can turn the display off ({display} s) and sleep ({sleep} s)") }
            else { format!("Web page: opened again, input {idle} s ago") });
        if asleep {
            let v = with(|s| s.screen.take());
            close(v);
            CAPTURING.set(false); // a picture being taken is never finished once its view is closed
        } else {
            rebuild_screen();
            return;
        }
    }
    if !asleep { return; }
    let (mut off, mut slept) = DONE.get();
    if display > 0 && idle >= display && !off {
        off = true;
        let wanted = requested();
        if wanted & 2 == 0 {
            log("Web page: turning the display off, as Windows would have by now");
            const WM_SYSCOMMAND: u32 = 0x112;
            const SC_MONITORPOWER: usize = 0xF170;
            unsafe { PostMessageW(0xFFFF, WM_SYSCOMMAND, SC_MONITORPOWER, 2) };
        } else {
            log(&format!("Web page: another program keeps the display on ({wanted:#x})"));
        }
    }
    if sleep > 0 && idle >= sleep && !slept {
        slept = true;
        let wanted = requested();
        if wanted & (1 | 2 | 0x40) == 0 {
            log("Web page: sleeping, as Windows would have by now");
            unsafe { SetSuspendState(0, 0, 0) };
        } else {
            log(&format!("Web page: another program keeps the PC awake ({wanted:#x})"));
        }
    }
    DONE.set((off, slept));
}

/// Takes a picture of the page when the cooler is ready for one.
fn capture() {
    if CAPTURING.get() || ASLEEP.get() { return; }
    let view = with(|s| {
        if s.skip > 0 { s.skip -= 1; return None; }
        let wanted = s.frames.as_ref().is_some_and(|f| f.wanted());
        s.screen.as_ref().filter(|_| wanted).map(|v| v.view.0 as usize)
    });
    let Some(view) = view else { return };
    unsafe {
        let stream = SHCreateMemStream(null(), 0);
        if stream.is_null() { return; }
        CAPTURING.set(true);
        let st = stream as usize;
        // JPEG: the browser makes it many times faster than PNG, which cost it about 2% of the CPU at 10 a second.
        const JPEG: i32 = 1;
        let r = handing(CAPTURE_DONE, move |hr, _| captured(hr as i32, st as Ptr), |h| call!(view as Ptr, 30, i32 = JPEG, Ptr = stream, Ptr = h));
        if r < 0 { CAPTURING.set(false); call!(stream, 2); }
    }
}

fn captured(hr: HR, stream: Ptr) {
    CAPTURING.set(false);
    let bytes = unsafe {
        let b = if hr < 0 { vec![] } else { stream_bytes(stream) };
        call!(stream, 2);
        b
    };
    if bytes.is_empty() { return; }
    with(|s| {
        // A page that stays the same is looked at less often, up to twice a second.
        if bytes == s.last { s.same += 1; s.skip = s.same.min(4); return; }
        s.same = 0;
        s.last.clone_from(&bytes);
        s.pictures += 1;
        // The open main window shows the page as it plays, up to 20 pictures a second.
        if s.watched && s.shown_at.is_none_or(|t| t.elapsed().as_millis() >= 45) {
            s.shown_at = Some(std::time::Instant::now());
            tell(s, Msg::WebPicture(bytes.clone()));
        }
        if let Some(f) = &s.frames { f.send(bytes); }
    });
}

unsafe fn stream_bytes(s: Ptr) -> Vec<u8> {
    let mut size = 0u64;
    if call!(s, 5, i64 = 0, u32 = 2, *mut u64 = &mut size) < 0 || size == 0 || size > 64 << 20 { return vec![]; }
    call!(s, 5, i64 = 0, u32 = 0, *mut u64 = null_mut());
    let mut v = vec![0u8; size as usize];
    let mut got = 0u32;
    if call!(s, 3, *mut u8 = v.as_mut_ptr(), u32 = size as u32, *mut u32 = &mut got) < 0 { return vec![]; }
    v.truncate(got as usize);
    v
}

// ---- readings for the page, in the form NZXT CAM gives them ------------------------------------

fn send_readings() {
    let script = with(|s| {
        if s.screen.is_none() && s.designer_view.is_none() { return None; }
        // Processor load since last time.
        let (mut idle, mut kernel, mut user) = (0u64, 0u64, 0u64);
        unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        let total = kernel + user;
        let (busy, all) = (total.wrapping_sub(s.times.1).wrapping_sub(idle.wrapping_sub(s.times.0)), total.wrapping_sub(s.times.1));
        if s.times.1 != 0 && all > 0 { s.load = (busy as f64 / all as f64).clamp(0.0, 1.0); }
        s.times = (idle, total);
        let mut m = MEMORYSTATUSEX { size: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe { GlobalMemoryStatusEx(&mut m) };
        if s.clock.is_none() { s.clock = CpuClock::open(); }
        let clock = s.clock.as_mut().map_or((0.0, 0.0, 0.0), |c| (c.read(), c.base, c.max));
        let g = s.gpu.get_or_insert_with(kraken::gpu::Gpu::open).as_mut().map(|g| g.read());
        let gpu = g.as_ref().map(kraken::gpu::json);
        let gib = |b: u64| b as f64 / (1u64 << 30) as f64;
        let flat = layout::Readings {
            cpu_temp: s.cpu, cpu_load: Some(s.load * 100.0), cpu_clock: Some(clock.0).filter(|c| *c > 0.0), cpu_power: s.power,
            gpu_temp: g.as_ref().and_then(|g| g.temperature), gpu_load: g.as_ref().and_then(|g| g.load).map(|l| l * 100.0),
            gpu_clock: g.as_ref().and_then(|g| g.frequency), gpu_power: g.as_ref().and_then(|g| g.power), gpu_fan: g.as_ref().and_then(|g| g.fan),
            liquid: s.liquid, pump: s.pump, fan: s.fan, ram_used: Some(gib(m.total - m.free)), ram_total: Some(gib(m.total)),
        };
        // Pages made for NZXT CAM get its form; any page gets window.krakenControl.data and an event.
        Some(format!(concat!("(function(d,f){{var v=window.nzxt&&window.nzxt.v1;if(v&&typeof v.onMonitoringDataUpdate=='function')v.onMonitoringDataUpdate(d);",
            "var k=window.krakenControl=window.krakenControl||{{}};k.data=f;try{{window.dispatchEvent(new CustomEvent('krakencontrol-data',{{detail:f}}));}}catch(e){{}}}})({},{})"),
            readings_json(s.load, clock, s.cpu, s.power, s.liquid, m.total, m.total - m.free, gpu.as_deref()), layout::json(&flat)))
    });
    let Some(script) = script else { return };
    let views = with(|s| [s.screen.as_ref(), s.designer_view.as_ref()].into_iter().flatten().map(|v| v.view.0 as usize).collect::<Vec<_>>());
    for view in views { run_script(view, &script); }
}

/// The readings as NZXT CAM's web integration passes them (its version 1 types).
#[allow(clippy::too_many_arguments)]
pub fn readings_json(load: f64, clock: (f64, f64, f64), cpu: Option<f64>, power: Option<f64>, liquid: Option<f64>, total: u64, used: u64, gpu: Option<&str>) -> String {
    let (maker, name) = cpu_name();
    let name: String = name.chars().filter(|c| !matches!(c, '"' | '\\') && !c.is_control()).collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mib = |b: u64| b / (1024 * 1024);
    format!(
        concat!(
            "{{\"cpus\":[{{\"name\":\"{}\",\"manufacturer\":\"{}\",\"codeName\":\"\",\"socket\":\"\",\"numCores\":{},\"numThreads\":{},",
            "\"load\":{:.3},\"temperature\":{:.1},\"minTemperature\":0,\"maxTemperature\":100,\"frequency\":{:.0},\"stockFrequency\":{:.0},\"maxFrequency\":{:.0},",
            "\"fanSpeed\":0,\"minFanSpeed\":0,\"maxFanSpeed\":0,\"tdp\":0,\"power\":{:.1}}}],",
            "\"gpus\":[{}],\"ram\":{{\"totalSize\":{},\"inUse\":{},\"modules\":[]}},\"kraken\":{{\"liquidTemperature\":{:.1}}}}}"
        ),
        name, maker, threads, threads, load, cpu.unwrap_or(0.0), clock.0, clock.1, clock.2, power.unwrap_or(0.0), gpu.unwrap_or(""), mib(total), mib(used), liquid.unwrap_or(0.0)
    )
}

// ---- the setup window ------------------------------------------------------------------------

/// A window with an address box over the page, for designing it on pages that have a designer.
/// It shares the hidden view's storage, so what is made here shows on the screen.
struct SetupWindow { hwnd: H, edit: H, font: H, brush: H, ui: Ui, creating: bool }

const BAR: f32 = 92.0;
const OPEN: u32 = 1;
const SHOW: u32 = 2;
const BOX: Rc = rc(16.0, 14.0, 0.0, 36.0);

impl SetupWindow {
    fn new(url: &str) -> SetupWindow {
        const ORDINARY: u32 = 0x00CF0000;
        let hwnd = create_window("KrakenControlWebSetup", "Web page for the cooler's screen", setup_proc, ORDINARY, (1000.0, 780.0), 0);
        let s = display_scale();
        let mut ui = Ui::new(s);
        unsafe {
            let font = CreateFontW(-(15.0 * s) as i32, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
            const CHILD_VISIBLE_TAB_SCROLL: u32 = 0x4000_0000 | 0x1000_0000 | 0x0001_0000 | 0x80;
            let edit = CreateWindowExW(0, wide("EDIT").as_ptr(), wide(url).as_ptr(), CHILD_VISIBLE_TAB_SCROLL, 0, 0, 10, 10, hwnd, 0, GetModuleHandleW(null()), null_mut());
            const WM_SETFONT: u32 = 0x30;
            SendMessageW(edit, WM_SETFONT, font as usize, 0);
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            ui.c.resize(r.r, (BAR * s) as i32);
            let w = SetupWindow { hwnd, edit, font, brush: CreateSolidBrush(bgr(RAISED)), ui, creating: false };
            w.place_edit(r.r);
            ShowWindow(hwnd, 1);
            SetForegroundWindow(hwnd);
            SetFocus(edit);
            const SELECT: u32 = 0xB1;
            SendMessageW(edit, SELECT, 0, -1);
            w
        }
    }

    fn width(&self) -> f32 { self.ui.c.w as f32 / self.ui.c.scale }

    fn place_edit(&self, px_width: i32) {
        let s = self.ui.c.scale;
        let w = px_width as f32 / s;
        let b = edit_box(w);
        unsafe { SetWindowPos(self.edit, 0, ((b.x + 10.0) * s) as i32, ((b.y + 8.0) * s) as i32, ((b.w - 20.0) * s) as i32, (21.0 * s) as i32, 0x14) };
    }

    /// Puts the page under the bar.
    fn fit(&self, v: &View) {
        let mut r = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut r);
            r.t = (BAR * self.ui.c.scale) as i32;
            if r.b < r.t { r.b = r.t; }
            call!(v.controller.0, 6, *const RECT = &r);
        }
    }

    fn text(&self) -> String {
        unsafe {
            let n = GetWindowTextLengthW(self.edit).max(0) as usize;
            let mut b = vec![0u16; n + 1];
            GetWindowTextW(self.edit, b.as_mut_ptr(), b.len() as i32);
            narrow(&b)
        }
    }

    fn destroy(self) {
        unsafe { DestroyWindow(self.hwnd); DeleteObject(self.font); DeleteObject(self.brush); }
    }

    fn pass(&mut self, ev: Ev, dirty: Rc) -> Option<u32> {
        let width = self.width();
        let u = &mut self.ui;
        u.begin(ev, dirty);
        if ev == Ev::Draw {
            u.c.fill(rc(0.0, 0.0, width, BAR), BACK);
            u.c.round(edit_box(width), 6.0, RAISED, 1.0);
        }
        let mut hit = None;
        let b = edit_box(width);
        if u.button(OPEN, rc(b.right() + 8.0, b.y, 80.0, 36.0), "Open", Some(RAISED)) { hit = Some(OPEN); }
        if u.button(SHOW, rc(b.right() + 96.0, b.y, 170.0, 36.0), "Show on the Screen", Some(PRIMARY)) { hit = Some(SHOW); }
        u.note(16.0, 60.0, width - 32.0, "Type the address of a page made for NZXT CAM's web integration and press Open. Pages with a designer can be set up here. Then press Show on the Screen.", MUTED, Align::Left);
        if u.end() { unsafe { InvalidateRect(self.hwnd, null(), 0) }; }
        hit
    }
}

fn edit_box(width: f32) -> Rc { rc(BOX.x, BOX.y, (width - BOX.x - 16.0 - 96.0 - 178.0).max(80.0), BOX.h) }


/// Windows wants colours as blue, green, red.
fn bgr(c: u32) -> u32 { (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF) }

/// Opens what is typed in the setup window.
fn open_typed() {
    let r = with(|s| {
        let w = s.window.as_ref()?;
        let url = clean(&w.text());
        if url.is_none() { return Some(Err(())); }
        s.setup_url = url.clone();
        if let Some(v) = &s.setup { navigate(v, url.as_deref().unwrap_or("")); }
        Some(Ok(()))
    });
    if r == Some(Err(())) { with(|s| { if let Some(w) = &s.window { message(w.hwnd, "Please type a web address, such as https://example.com/page.", "Web page", 0x40); } }); }
    if r == Some(Ok(())) { start(); }
}

fn show_typed() {
    let r = with(|s| s.window.as_ref().map(|w| (clean(&w.text()), w.hwnd)));
    match r {
        Some((Some(url), _)) => with(|s| tell(s, Msg::WebChosen(url))),
        Some((None, h)) => { message(h, "Please type a web address, such as https://example.com/page.", "Web page", 0x40); }
        None => {}
    }
}

unsafe extern "system" fn setup_proc(h: H, msg: u32, wp: usize, l: isize) -> isize {
    let event = |ev: Ev, at: Option<isize>| {
        let hit = with(|s| {
            let w = s.window.as_mut()?;
            if let Some(l) = at { w.ui.mouse = mouse_at(l, w.ui.c.scale); }
            w.pass(ev, Rc::default())
        });
        match hit { Some(OPEN) => open_typed(), Some(SHOW) => show_typed(), _ => {} }
    };
    const WM_CTLCOLOREDIT: u32 = 0x133;
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            with(|s| {
                let Some(w) = s.window.as_mut() else { return };
                let (r, k) = (ps.rc, w.ui.c.scale);
                w.pass(Ev::Draw, rc(r.l as f32 / k, r.t as f32 / k, (r.r - r.l) as f32 / k, (r.b - r.t) as f32 / k));
                w.ui.c.show(dc, r);
            });
            EndPaint(h, &ps);
        }
        WM_ERASEBKGND => return 1,
        WM_SIZE => with(|s| {
            let Some(w) = s.window.as_mut() else { return };
            let px = (l & 0xFFFF) as i32;
            w.ui.c.resize(px, (BAR * w.ui.c.scale) as i32);
            w.place_edit(px);
            if let Some(v) = &s.setup { w.fit(v); }
            InvalidateRect(h, null(), 0);
        }),
        WM_MOVE => with(|s| { if let Some(v) = &s.setup { call!(v.controller.0, 23); } }),
        WM_CTLCOLOREDIT => {
            SetTextColor(wp as H, bgr(TEXT));
            SetBkColor(wp as H, bgr(RAISED));
            return with(|s| s.window.as_ref().map_or(0, |w| w.brush));
        }
        WM_MOUSEMOVE => event(Ev::Move, Some(l)),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { SetCapture(h); event(Ev::Down, Some(l)); }
        WM_LBUTTONUP => { ReleaseCapture(); event(Ev::Up, Some(l)); }
        WM_SETCURSOR if l as u16 == 1 && wp as H == h => { let c = with(|s| s.window.as_ref().map_or(Cursor::Arrow as usize, |w| w.ui.cursor as usize)); SetCursor(LoadCursorW(0, c as *const u16)); }
        WM_CLOSE => close_setup(),
        _ => return DefWindowProcW(h, msg, wp, l),
    }
    0
}

// ---- the LCD designer's window ----------------------------------------------------------------

/// A window that is all page: the designer, built into the program and shown from the designer's folder.
struct DesignerWindow { hwnd: H, creating: bool }

impl DesignerWindow {
    fn new() -> DesignerWindow {
        const ORDINARY: u32 = 0x00CF0000;
        let hwnd = create_window("KrakenControlDesigner", "LCD Designer", designer_proc, ORDINARY, (1320.0, 860.0), 0);
        crate::bring(hwnd, 1);
        unsafe {
            // Readings for the page's preview, when the screen's page does not already fetch them.
            SetTimer(hwnd, DATA_TIMER, 1000, 0);
        }
        DesignerWindow { hwnd, creating: false }
    }

    fn fit(&self, v: &View) {
        let mut r = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut r); call!(v.controller.0, 6, *const RECT = &r); }
    }
}

/// A message from the designer's page, passed on to the app.
fn screen_message(args: usize) {
    let Some(text) = message_text(args) else { return };
    let still = match text.as_str() { "pace\nstill" => true, "pace\nmoving" => false, _ => return };
    if STILL.replace(still) == still { return; }
    log(&format!("Screen: the layout {}, a picture every {} ms", if still { "is still" } else { "moves" }, capture_ms()));
    with(|s| { if s.screen_host != 0 && s.screen.is_some() { unsafe { SetTimer(s.screen_host, CAPTURE_TIMER, capture_ms(), 0) }; } });
}

fn message_text(args: usize) -> Option<String> {
    if args == 0 { return None; }
    unsafe {
        let mut p: *mut u16 = null_mut();
        if call!(args as Ptr, 5, *mut *mut u16 = &mut p) < 0 || p.is_null() { return None; }
        let n = (0..).take_while(|&i| *p.add(i) != 0).count();
        let t = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        CoTaskMemFree(p as Ptr);
        Some(t)
    }
}

fn designer_message(args: usize) {
    if args == 0 { return; }
    let text = unsafe {
        let mut p: *mut u16 = null_mut();
        if call!(args as Ptr, 5, *mut *mut u16 = &mut p) < 0 || p.is_null() { return; }
        let n = (0..).take_while(|&i| *p.add(i) != 0).count();
        let t = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        CoTaskMemFree(p as Ptr);
        t
    };
    with(|s| tell(s, Msg::Designer(text)));
}

/// Whether the designer's page has changes that are not saved.
/// The designer is open with changes not saved yet.
pub fn designer_unsaved() -> bool { with(|s| s.designer_dirty) }
pub fn designer_dirty(dirty: bool) { with(|s| s.designer_dirty = dirty); }

/// Closes the designer, after its page saved the layout.
pub fn close_designer_now() { close_designer(); }

/// The font families on this PC, for the designer's font list. Vertical (@) fonts are left out.
pub fn font_names() -> Vec<String> {
    unsafe extern "system" fn each(lf: *const u8, _metrics: *const u8, _kind: u32, out: isize) -> i32 {
        let out = &mut *(out as *mut Vec<String>);
        let face = lf.add(28) as *const u16; // LOGFONTW.lfFaceName
        let n = (0..32).take_while(|&i| *face.add(i) != 0).count();
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(face, n));
        if !name.is_empty() && !name.starts_with('@') && !out.contains(&name) { out.push(name); }
        (out.len() < 2000) as i32
    }
    let mut out: Vec<String> = vec![];
    unsafe {
        let dc = GetDC(0);
        let mut lf = [0u8; 92];
        lf[23] = 1; // DEFAULT_CHARSET: every family once per script, joined above
        EnumFontFamiliesExW(dc, lf.as_ptr(), each, &mut out as *mut Vec<String> as isize, 0);
        ReleaseDC(0, dc);
    }
    out.sort_by_key(|s| s.to_lowercase());
    out
}

fn close_designer() {
    with(|s| s.designer_dirty = false);
    let (v, w) = with(|s| (s.designer_view.take(), s.designer.take()));
    close(v);
    if let Some(w) = w { unsafe { DestroyWindow(w.hwnd); } }
    let env = with(finish);
    drop(env);
}

unsafe extern "system" fn designer_proc(h: H, msg: u32, wp: usize, l: isize) -> isize {
    const WM_ACTIVATE: u32 = 6;
    match msg {
        // Minimised, the page stops drawing; the app keeps every page drawing otherwise, for the cooler's screen.
        WM_SIZE => with(|s| { if let (Some(w), Some(v)) = (&s.designer, &s.designer_view) { call!(v.controller.0, 4, i32 = (wp != 1) as i32); if wp != 1 { w.fit(v); } } }),
        WM_MOVE => with(|s| { if let Some(v) = &s.designer_view { call!(v.controller.0, 23); } }),
        // Keys go to the page when the window is switched to. This was done on every WM_SETFOCUS,
        // which also comes while the page's own pop-ups (drop-down lists, colour windows) open, and
        // pulling focus back closed them at once. Now it happens only when the window itself is
        // activated, and outside the state, as the page may call back.
        WM_ACTIVATE if wp & 0xFFFF != 0 && (wp >> 16) & 0xFFFF == 0 => {
            let c = with(|s| s.designer_view.as_ref().map(|v| v.controller.0 as usize));
            if let Some(c) = c { call!(c as Ptr, 12, i32 = 0); }
            return DefWindowProcW(h, msg, wp, l);
        }
        WM_TIMER if wp == DATA_TIMER => { if with(|s| s.screen.is_none()) { send_readings(); } }
        WM_ERASEBKGND => {
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            let b = CreateSolidBrush(bgr(BACK));
            FillRect(wp as H, &r, b);
            DeleteObject(b);
            return 1;
        }
        WM_CLOSE => {
            if !with(|s| s.designer_dirty) { close_designer(); return 0; }
            const YES_NO_CANCEL_WARN: u32 = 3 | 0x30;
            match MessageBoxW(h, wide("The layout has changes that are not saved. Save them before closing?").as_ptr(), wide("LCD Designer").as_ptr(), YES_NO_CANCEL_WARN) {
                6 => designer_reply("save-close", ""), // Yes: the page saves, then the app closes the window
                7 => close_designer(),                 // No
                _ => {}                                // Cancel
            }
        }
        _ => return DefWindowProcW(h, msg, wp, l),
    }
    0
}
