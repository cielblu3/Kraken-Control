//! Designer layouts on the cooler's screen, drawn by the app itself (halcyon-lcd), without a browser.
//! One thread draws them while a layout is chosen; it stops when another screen mode is picked.

use crate::web::{Canvas, CpuClock};
use crate::{Msg, Tell};
use halcyon::layout;
use halcyon::media::{self, MediaFile};
use halcyon::util::log;
use halcyon::win::*;
use halcyon::worker::Frames;
use halcyon_lcd::{draw::Fit, model, Clock, Fonts, Layout, Media, Pixmap, Renderer};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

enum Cmd { Canvas(Canvas), Reload, Fps(u32), Watch(bool), Again, Stop }

/// Readings that come from elsewhere in the app.
#[derive(Clone, Copy, Default)]
struct Inputs { liquid: Option<f64>, cpu: Option<f64>, power: Option<f64>, pump: Option<f64>, fan: Option<f64> }

struct Control { tx: Sender<Cmd> }

static CONTROL: Mutex<Option<Control>> = Mutex::new(None);
static INPUTS: Mutex<Inputs> = Mutex::new(Inputs { liquid: None, cpu: None, power: None, pump: None, fan: None });
static SETTINGS: Mutex<(u32, bool)> = Mutex::new((15, false));

fn send(c: Cmd) -> bool { CONTROL.lock().unwrap().as_ref().is_some_and(|k| k.tx.send(c).is_ok()) }

/// Whether the layout is being drawn now.
pub fn running() -> bool { CONTROL.lock().unwrap().is_some() }

/// Draws the designer's layout on the screen from now on, at the screen's size and shape.
pub fn show(canvas: Canvas, frames: Frames, t: Tell) {
    if send(Cmd::Canvas(canvas)) { return; }
    let (tx, rx) = channel();
    *CONTROL.lock().unwrap() = Some(Control { tx });
    let spawned = std::thread::Builder::new().name("layout".into()).spawn(move || {
        if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(canvas, frames, t, rx))) {
            log(&format!("Layout: drawing stopped: {:?}", e.downcast_ref::<&str>()));
        }
    });
    if spawned.is_err() { *CONTROL.lock().unwrap() = None; }
}

pub fn set_canvas(canvas: Canvas) { send(Cmd::Canvas(canvas)); }
/// The layout was saved or changed: draw the new one.
pub fn reload() { send(Cmd::Reload); }
pub fn set_frame_rate(fps: u32) { SETTINGS.lock().unwrap().0 = fps; send(Cmd::Fps(fps)); }
pub fn watch(on: bool) { SETTINGS.lock().unwrap().1 = on; send(Cmd::Watch(on)); }
pub fn picture_again() { send(Cmd::Again); }
pub fn stop() { if let Some(c) = CONTROL.lock().unwrap().take() { let _ = c.tx.send(Cmd::Stop); } }

pub fn readings(liquid: Option<f64>, cpu: Option<f64>) { let mut i = INPUTS.lock().unwrap(); if liquid.is_some() { i.liquid = liquid; } i.cpu = cpu; }
pub fn cpu_power(w: Option<f64>) { INPUTS.lock().unwrap().power = w; }
pub fn cooler(pump: Option<f64>, fan: Option<f64>) { let mut i = INPUTS.lock().unwrap(); i.pump = pump; i.fan = fan; }

/// The layout chosen, or the first starter when none was ever saved.
fn load(w: u32, h: u32) -> Layout {
    match std::fs::read_to_string(layout::layout_path()) {
        Ok(t) => Layout::parse(&t).unwrap_or_else(|e| { log(&format!("Layout: could not be read ({e}); showing a starter")); model::starter("cpu-gpu", w as f64, h as f64) }),
        Err(_) => model::starter("cpu-gpu", w as f64, h as f64),
    }
}

pub(crate) fn fonts() -> Fonts {
    let t = Instant::now();
    let mut f = Fonts::new();
    f.load_system();
    // The fonts that come with the app, put in the designer's folder.
    if let Ok(d) = layout::prepare() {
        if let Ok(list) = std::fs::read_dir(d.join("fonts")) {
            for p in list.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf"))) { f.load_file(&p); }
        }
    }
    // Fonts that programs installed from elsewhere, known only to the registry.
    for path in registry_fonts() { f.load_file(&path); }
    log(&format!("Layout: {} fonts ready in {} ms", f.count(), t.elapsed().as_millis()));
    f
}

/// Font files listed in the registry that are not in the usual font folders.
fn registry_fonts() -> Vec<PathBuf> {
    let mut out = vec![];
    let windows = std::env::var_os("SYSTEMROOT").map(|r| PathBuf::from(r).join("Fonts")).unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"));
    for root in [HKLM, HKCU] {
        unsafe {
            let mut k = 0;
            if RegOpenKeyExW(root, halcyon::util::wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts").as_ptr(), 0, KEY_READ, &mut k) != 0 { continue; }
            for i in 0..4000 {
                let (mut name, mut data) = ([0u16; 512], [0u16; 1024]);
                let (mut nl, mut dl, mut kind) = (name.len() as u32, (data.len() * 2) as u32, 0u32);
                let r = RegEnumValueW(k, i, name.as_mut_ptr(), &mut nl, std::ptr::null_mut(), &mut kind, data.as_mut_ptr() as *mut u8, &mut dl);
                if r == 259 { break; }
                if r != 0 || (kind != 1 && kind != 2) { continue; }
                let text = String::from_utf16_lossy(&data[..(dl as usize / 2)]).trim_end_matches('\0').to_string();
                let p = PathBuf::from(&text);
                // A bare file name is in the Windows font folder, which is read already.
                if p.is_absolute() && !p.starts_with(&windows) && p.is_file() { out.push(p); }
            }
            RegCloseKey(k);
        }
    }
    out
}

/// Notes in the log what a layout needs and what it got, so a layout that looks wrong can be looked into.
fn describe(l: &Layout, r: &mut Renderer) {
    let bg = &l.background;
    let mut lines = vec![format!("Layout: \"{}\", {} elements, background {}{}", l.name, l.elements.len(), bg.s("type"),
        match bg.s("type") { "media" => format!(" {}", bg.s("media")), "slides" => format!(" of {} pictures", bg.list("slides").len()), _ => String::new() })];
    let mut seen = vec![];
    for e in &l.elements {
        let font = e.s("font");
        if font.is_empty() || seen.contains(&font.to_string()) { continue; }
        seen.push(font.to_string());
        let p = r.fonts.pick(font, 400.0, false);
        lines.push(format!("Layout: font \"{font}\" is drawn with {}", r.fonts.describe(&p)));
    }
    for l in lines { log(&l); }
}

pub(crate) fn local_time() -> Clock {
    let mut t = [0u16; 8];
    unsafe { GetLocalTime(&mut t) };
    Clock { year: t[0] as i32, month: t[1] as u32, weekday: t[2] as u32, day: t[3] as u32, hour: t[4] as u32, minute: t[5] as u32, second: t[6] as u32 }
}

/// What the layout's readings come from: the processor's load and clock, memory and the graphics card read here.
pub(crate) struct Gather { times: (u64, u64), load: f64, clock: Option<CpuClock>, gpu: Option<Option<halcyon::gpu::Gpu>> }

impl Gather {
    pub(crate) fn new() -> Gather { Gather { times: (0, 0), load: 0.0, clock: None, gpu: None } }
    pub(crate) fn read(&mut self) -> [Option<f64>; 14] {
        let (mut idle, mut kernel, mut user) = (0u64, 0u64, 0u64);
        unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        let total = kernel + user;
        let (busy, all) = (total.wrapping_sub(self.times.1).wrapping_sub(idle.wrapping_sub(self.times.0)), total.wrapping_sub(self.times.1));
        if self.times.1 != 0 && all > 0 { self.load = (busy as f64 / all as f64).clamp(0.0, 1.0); }
        self.times = (idle, total);
        let mut m = MEMORYSTATUSEX { size: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe { GlobalMemoryStatusEx(&mut m) };
        if self.clock.is_none() { self.clock = CpuClock::open(); }
        let clock = self.clock.as_mut().map(|c| c.read()).filter(|c| *c > 0.0);
        let g = self.gpu.get_or_insert_with(halcyon::gpu::Gpu::open).as_mut().map(|g| g.read());
        let gib = |b: u64| b as f64 / (1u64 << 30) as f64;
        let i = *INPUTS.lock().unwrap();
        let (used, total_ram) = (gib(m.total - m.free), gib(m.total));
        let ram_load = if total_ram > 0.0 { Some(used / total_ram * 100.0) } else { None };
        // In the order of halcyon_lcd::model::SENSORS.
        [i.cpu, Some(self.load * 100.0), clock, i.power,
            g.as_ref().and_then(|g| g.temperature), g.as_ref().and_then(|g| g.load).map(|l| l * 100.0), g.as_ref().and_then(|g| g.frequency),
            g.as_ref().and_then(|g| g.power), g.as_ref().and_then(|g| g.fan),
            i.liquid, i.pump, i.fan, ram_load, Some(used)]
    }
}

fn run(canvas: Canvas, frames: Frames, tell: Tell, rx: Receiver<Cmd>) {
    let mut canvas = canvas;
    let mut r = Renderer::new(fonts());
    let mut pics = WinMedia::default();
    let mut gather = Gather::new();
    let mut layout = load(canvas.0, canvas.1);
    describe(&layout, &mut r);
    let mut px = Pixmap::new(canvas.0, canvas.1).unwrap();
    let (mut fps, mut watched) = *SETTINGS.lock().unwrap();
    let mut last_pixels: Vec<u8> = vec![];
    let mut last_jpeg: Vec<u8> = vec![];
    let mut next_reading = Instant::now();
    let mut next_frame = Instant::now();
    let mut shown_at: Option<Instant> = None;
    let mut force = true;
    loop {
        let wait = next_frame.min(next_reading).saturating_duration_since(Instant::now());
        match rx.recv_timeout(wait) {
            Ok(Cmd::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Cmd::Canvas(c)) => if c != canvas { canvas = c; px = Pixmap::new(c.0, c.1).unwrap(); layout = load(c.0, c.1); force = true; next_frame = Instant::now(); },
            Ok(Cmd::Reload) => { layout = load(canvas.0, canvas.1); describe(&layout, &mut r); pics.clear(); force = true; next_frame = Instant::now(); }
            Ok(Cmd::Fps(f)) => fps = f,
            Ok(Cmd::Watch(on)) => { watched = on; shown_at = None; }
            Ok(Cmd::Again) => if !last_jpeg.is_empty() { tell.send(Msg::WebPicture(last_jpeg.clone())); },
            Err(RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        if now >= next_reading {
            next_reading = now + Duration::from_secs(1);
            r.readings(&gather.read());
        }
        if now < next_frame { continue; }
        // A layout that nothing moves in is drawn twice a second; one that moves, at the frame rate chosen.
        let drawn = r.draw(&layout, &mut px, &mut pics, local_time());
        let gap = if drawn.moving { 1000 / fps.clamp(1, 60) as u64 } else { 500 };
        next_frame = now + Duration::from_millis(gap);
        if !force && px.data() == last_pixels.as_slice() { continue; }
        if !frames.wanted() && !watched { continue; }
        let rgb: Vec<u32> = px.data().chunks_exact(4).map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect();
        let Ok(jpeg) = media::jpeg(&rgb, canvas.0 as usize, canvas.1 as usize, 92) else { continue };
        force = false;
        last_pixels.clear();
        last_pixels.extend_from_slice(px.data());
        // The open main window shows the screen as it plays, up to 20 pictures a second.
        if watched && shown_at.is_none_or(|t| t.elapsed().as_millis() >= 45) { shown_at = Some(Instant::now()); tell.send(Msg::WebPicture(jpeg.clone())); }
        if frames.wanted() { frames.send(jpeg.clone()); }
        last_jpeg = jpeg;
    }
}

// ---- pictures, GIFs and videos of layouts, read by Windows -------------------------------------

struct Pic { file: MediaFile, ends: Vec<f64>, frames: HashMap<(usize, u32, u32, u8), Arc<Pixmap>>, bytes: usize }

#[derive(Default)]
struct WinMedia { files: HashMap<String, Option<Pic>> }

impl WinMedia {
    fn clear(&mut self) { self.files.clear(); }
    fn get(&mut self, src: &str) -> Option<&mut Pic> {
        if !self.files.contains_key(src) {
            let path: PathBuf = layout::dir().join(src);
            let pic = MediaFile::open(&path).map_err(|e| log(&format!("Layout: {src} could not be read: {e}"))).ok().map(|file| {
                let mut t = 0.0;
                let ends = file.delays.iter().map(|d| { t += *d as f64 * 10.0; t }).collect();
                Pic { file, ends, frames: HashMap::new(), bytes: 0 }
            });
            self.files.insert(src.to_string(), pic);
        }
        self.files.get_mut(src).and_then(|p| p.as_mut())
    }
}

impl Media for WinMedia {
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
