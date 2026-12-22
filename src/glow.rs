//! Lights besides the cooler's: the motherboard's and the keyboard's. Each has a thread of its own,
//! so nothing they do can hold up each other, the pump or the fans, and they work without a cooler.

use crate::aura::HEADERS;
use crate::cpu::{Reading, Smoother};
use crate::curve::TempSource;
use crate::gpu;
use crate::light::{Light, Mode};
use crate::util::log;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Which of them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lit { Board = 0, Keys = 1 }
pub const ALL: [Lit; 2] = [Lit::Board, Lit::Keys];

/// What a connected device has.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub name: String,
    /// LEDs of its own, 0 when it does not say.
    pub leds: usize,
    /// Addressable headers, on a motherboard.
    pub headers: usize,
    /// The width and height of a motherboard's Polymo panel.
    pub panel: Option<(usize, usize)>,
    /// It can have a colour for each LED.
    pub paint: bool,
}

/// A connected device with lights.
pub trait Lamp: Send {
    fn info(&self) -> Info;
    fn set_lengths(&mut self, _: [i32; HEADERS]) {}
    /// The light of a motherboard's panel, and the temperature it follows.
    fn set_panel(&mut self, _: &Light, _: Option<f64>) {}
    /// Shows a light as it is at a moment. Sends only what changed.
    fn show(&mut self, l: &Light, seconds: f64, temp: Option<f64>, testing: bool) -> Result<(), String>;
    /// The app has to keep sending for this light to move.
    fn moves(&self, l: &Light) -> bool;
    /// Fails when the device is gone.
    fn alive(&mut self) -> Result<(), String>;
}

/// The device's state, or None while the app leaves it alone.
pub struct Event(pub Lit, pub Option<Result<Info, String>>);

pub type Open = Box<dyn FnMut() -> Result<Option<Box<dyn Lamp>>, String> + Send>;

/// Pictures of moving lights: 20 a second.
const FRAME: Duration = Duration::from_millis(50);
const SECOND: Duration = Duration::from_secs(1);
/// How often a missing device is looked for, and a connected one asked whether it is still there.
const CHECK: Duration = Duration::from_secs(5);
const TEST_TIME: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Wants {
    stop: bool,
    reconnect: [bool; 2],
    changed: [bool; 2],
    on: [bool; 2],
    lights: [Light; 2],
    lengths: [i32; HEADERS],
    panel: Light,
    liquid: Option<f64>,
    test_until: [Option<Instant>; 2],
}

pub struct Glow { shared: Arc<(Mutex<Wants>, Condvar)>, threads: Vec<std::thread::JoinHandle<()>> }

impl Glow {
    pub fn start(open: [Open; 2], read_cpu: impl FnMut() -> Reading + Send + 'static, gpu: gpu::Monitor, tell: impl Fn(Event) + Send + 'static) -> Glow {
        let shared = Arc::new((Mutex::new(Wants::default()), Condvar::new()));
        let read: Arc<Mutex<dyn FnMut() -> Reading + Send>> = Arc::new(Mutex::new(read_cpu));
        let tell: Arc<Mutex<dyn Fn(Event) + Send>> = Arc::new(Mutex::new(tell));
        let threads = ALL.into_iter().zip(open).filter_map(|(which, open)| {
            let (s, read, gpu, tell) = (shared.clone(), read.clone(), gpu.clone(), tell.clone());
            std::thread::Builder::new().name(format!("Lights {which:?}")).stack_size(256 * 1024).spawn(move || run(which, s, open, read, gpu, tell)).ok()
        }).collect();
        Glow { shared, threads }
    }

    fn want(&self, set: impl FnOnce(&mut Wants)) {
        set(&mut self.shared.0.lock().unwrap());
        self.shared.1.notify_all();
    }

    /// Runs a device's lights from here, or leaves them alone.
    pub fn set(&self, which: Lit, on: bool, l: Light) {
        let i = which as usize;
        self.want(|w| if w.on[i] != on || w.lights[i] != l { w.on[i] = on; w.lights[i] = l; w.changed[i] = true; });
    }
    /// LEDs on each of the motherboard's addressable headers.
    pub fn set_lengths(&self, l: [i32; HEADERS]) { self.want(|w| if w.lengths != l { w.lengths = l; w.changed[0] = true; }); }
    /// The light of the motherboard's panel.
    pub fn set_panel(&self, l: Light) { self.want(|w| if w.panel != l { w.panel = l; w.changed[0] = true; }); }
    /// The liquid's temperature, which only the cooler knows.
    pub fn set_liquid(&self, t: Option<f64>) { self.shared.0.lock().unwrap().liquid = t; }
    pub fn test(&self, which: Lit) { self.want(|w| { w.test_until[which as usize] = Some(Instant::now() + TEST_TIME); w.changed[which as usize] = true; }); }
    /// For waking from sleep: devices may have lost what they were told.
    pub fn reconnect(&self) { self.want(|w| w.reconnect = [true; 2]); }
}

impl Drop for Glow {
    fn drop(&mut self) {
        self.want(|w| w.stop = true);
        for t in self.threads.drain(..) { let _ = t.join(); }
    }
}

/// One device: the connection, and when something is due.
struct Slot { open: Open, lamp: Option<Box<dyn Lamp>>, retry: Instant, next: Option<Instant>, check: Instant, told: Option<Result<Info, String>> }

fn run(which: Lit, shared: Arc<(Mutex<Wants>, Condvar)>, open: Open, read_cpu: Arc<Mutex<dyn FnMut() -> Reading + Send>>, gpu: gpu::Monitor, tell: Arc<Mutex<dyn Fn(Event) + Send>>) {
    let i = which as usize;
    let for_gpu = [gpu::FOR_BOARD, gpu::FOR_KEYS][i];
    let start = Instant::now();
    let mut slot = Slot { open, lamp: None, retry: start, next: None, check: start, told: None };
    let (mut cpu, mut card) = (Smoother::default(), Smoother::default());
    let mut next_temp = start;
    loop {
        let (on, light, lengths, panel, liquid, test, changed) = {
            let mut w = shared.0.lock().unwrap();
            if w.stop { break; }
            if std::mem::take(&mut w.reconnect[i]) { slot.lamp = None; slot.retry = Instant::now(); }
            (w.on[i], w.lights[i].clone(), w.lengths, w.panel.clone(), w.liquid, w.test_until[i], std::mem::take(&mut w.changed[i]))
        };
        // Temperatures are only read while a light follows them.
        let follows = |t: TempSource| [Some(&light), (which == Lit::Board).then_some(&panel)].into_iter().flatten().any(|l| on && l.mode == Mode::Temperature && l.source == t);
        let (warm_cpu, warm_gpu) = (follows(TempSource::Cpu), follows(TempSource::Gpu));
        gpu.want(for_gpu, warm_gpu);
        if !warm_cpu { cpu = Smoother::default(); }
        if !warm_gpu { card = Smoother::default(); }
        if (warm_cpu || warm_gpu) && Instant::now() >= next_temp {
            next_temp = Instant::now() + SECOND;
            if warm_cpu { cpu.next((read_cpu.lock().unwrap())().temp); }
            if warm_gpu { card.next(gpu.latest().and_then(|r| r.temperature).filter(|&t| crate::cpu::plausible(t))); }
        }
        let temps = [cpu.value, card.value, liquid];

        let state = if on { slot.step(&light, lengths, (&panel, temps[panel.source as usize]), temps[light.source as usize], (Instant::now() - start).as_secs_f64(), test, changed) }
            else { slot.lamp = None; slot.next = None; slot.retry = Instant::now(); None };
        if state != slot.told {
            if let Some(Err(e)) = &state { log(&format!("{which:?} lights: {e}")); }
            slot.told = state.clone();
            (tell.lock().unwrap())(Event(which, state));
        }
        let mut until = Instant::now() + Duration::from_secs(60);
        if warm_cpu || warm_gpu { until = until.min(next_temp); }
        if on { until = until.min(if slot.lamp.is_some() { slot.next.map_or(slot.check, |n| n.min(slot.check)) } else { slot.retry }); }
        let w = shared.0.lock().unwrap();
        let _ = shared.1.wait_timeout_while(w, until.saturating_duration_since(Instant::now()), |w| !w.stop && !w.reconnect[i] && !w.changed[i]);
    }
    gpu.want(for_gpu, false);
}

impl Slot {
    /// Opens the device if it is missing, sends what is due, and says how it is doing.
    fn step(&mut self, l: &Light, lengths: [i32; HEADERS], panel: (&Light, Option<f64>), temp: Option<f64>, seconds: f64, test: Option<Instant>, changed: bool) -> Option<Result<Info, String>> {
        let now = Instant::now();
        let mut fresh = changed;
        if self.lamp.is_none() {
            if now < self.retry { return self.told.clone(); }
            self.retry = now + CHECK;
            match (self.open)() {
                Ok(Some(d)) => { self.lamp = Some(d); self.check = now + CHECK; fresh = true; }
                Ok(None) => return Some(Err("Not found.".into())),
                // Asking a device that does not answer takes a while.
                Err(e) => { self.retry = Instant::now() + CHECK; return Some(Err(e)); }
            }
        }
        let lamp = self.lamp.as_mut()?;
        let done = (|| {
            if fresh { lamp.set_lengths(lengths); }
            lamp.set_panel(panel.0, panel.1);
            let has_panel = lamp.info().panel.is_some();
            let (idle, warm) = (l.mode == Mode::Unchanged && !(has_panel && panel.0.mode != Mode::Unchanged), l.mode == Mode::Temperature || (has_panel && panel.0.mode == Mode::Temperature));
            let testing = test.is_some_and(|t| now < t);
            if !idle && (fresh || self.next.is_some_and(|t| now >= t)) {
                lamp.show(l, seconds, temp, testing)?;
                self.next = if testing { test } else if lamp.moves(l) { Some(now + FRAME) } else if warm { Some(now + SECOND) } else { None };
            } else if idle { self.next = None; }
            if now >= self.check { self.check = now + CHECK; lamp.alive()?; }
            Ok(lamp.info())
        })();
        if done.is_err() { self.lamp = None; self.next = None; self.retry = now + CHECK; }
        Some(done)
    }
}
