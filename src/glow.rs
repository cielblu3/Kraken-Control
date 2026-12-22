//! Lights besides the cooler's: the keyboard's, the graphics card's, and those of the devices in rgb. Each has a
//! thread of its own, so nothing they do can hold up each other, the pump or the fans, and they work without a cooler.

use crate::cpu::{Reading, Smoother};
use crate::curve::TempSource;
use crate::gpu;
use crate::light::{Light, Mode};
use crate::util::log;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Which of them. The others are numbered as in the settings.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lit { Keys, Card, Other(usize) }

impl Lit {
    pub fn index(self) -> usize { match self { Lit::Keys => 0, Lit::Card => 1, Lit::Other(i) => 2 + i } }
}

/// What a connected device has.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub name: String,
    /// LEDs of its own, 0 when it does not say.
    pub leds: usize,
    /// It can have a color for each LED.
    pub paint: bool,
    /// Its strips, or the rows of its surface, with a name and a number of LEDs. Empty where the window knows its shape.
    pub strips: Vec<(String, usize)>,
}

/// A connected device with lights.
pub trait Lamp: Send {
    fn info(&self) -> Info;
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
struct Wants { stop: bool, liquid: Option<f64>, each: Vec<Want> }

/// What one device should do.
#[derive(Default)]
struct Want { reconnect: bool, changed: bool, on: bool, light: Light, test_until: Option<Instant> }

type Shared = Arc<(Mutex<Wants>, Condvar)>;
type ReadCpu = Arc<Mutex<dyn FnMut() -> Reading + Send>>;
type Tell = Arc<Mutex<dyn Fn(Event) + Send>>;

pub struct Glow { shared: Shared, threads: Vec<std::thread::JoinHandle<()>>, read_cpu: ReadCpu, gpu: gpu::Monitor, tell: Tell }

impl Glow {
    /// Looks after the keyboard and the graphics card; `add` takes more.
    pub fn start(open: [Open; 2], read_cpu: impl FnMut() -> Reading + Send + 'static, gpu: gpu::Monitor, tell: impl Fn(Event) + Send + 'static) -> Glow {
        let mut g = Glow { shared: Default::default(), threads: vec![], read_cpu: Arc::new(Mutex::new(read_cpu)), gpu, tell: Arc::new(Mutex::new(tell)) };
        for o in open { g.add(o); }
        g
    }

    /// Looks after one more device. The first is the keyboard, the second the card, then come the others.
    pub fn add(&mut self, open: Open) {
        let i = {
            let mut w = self.shared.0.lock().unwrap();
            w.each.push(Want::default());
            w.each.len() - 1
        };
        let which = match i { 0 => Lit::Keys, 1 => Lit::Card, _ => Lit::Other(i - 2) };
        let (s, read, gpu, tell) = (self.shared.clone(), self.read_cpu.clone(), self.gpu.clone(), self.tell.clone());
        self.threads.extend(std::thread::Builder::new().name(format!("Lights {which:?}")).stack_size(256 * 1024).spawn(move || run(which, s, open, read, gpu, tell)).ok());
    }

    fn want(&self, set: impl FnOnce(&mut Wants)) {
        set(&mut self.shared.0.lock().unwrap());
        self.shared.1.notify_all();
    }

    /// Runs a device's lights from here, or leaves them alone.
    pub fn set(&self, which: Lit, on: bool, l: Light) {
        self.want(|w| if let Some(w) = w.each.get_mut(which.index()).filter(|w| w.on != on || w.light != l) { (w.on, w.light, w.changed) = (on, l, true); });
    }
    /// The liquid's temperature, which only the cooler knows.
    pub fn set_liquid(&self, t: Option<f64>) { self.shared.0.lock().unwrap().liquid = t; }
    pub fn test(&self, which: Lit) { self.want(|w| if let Some(w) = w.each.get_mut(which.index()) { (w.test_until, w.changed) = (Some(Instant::now() + TEST_TIME), true); }); }
    /// For waking from sleep: devices may have lost what they were told.
    pub fn reconnect(&self) { self.want(|w| for w in &mut w.each { w.reconnect = true; }); }
    /// Opens one of them anew.
    pub fn reopen(&self, which: Lit) { self.want(|w| if let Some(w) = w.each.get_mut(which.index()) { w.reconnect = true; }); }
}

impl Drop for Glow {
    fn drop(&mut self) {
        self.want(|w| w.stop = true);
        for t in self.threads.drain(..) { let _ = t.join(); }
    }
}

/// One device: the connection, and when something is due.
struct Slot { open: Open, lamp: Option<Box<dyn Lamp>>, retry: Instant, next: Option<Instant>, check: Instant, told: Option<Result<Info, String>> }

fn run(which: Lit, shared: Shared, open: Open, read_cpu: ReadCpu, gpu: gpu::Monitor, tell: Tell) {
    let i = which.index();
    let for_gpu = gpu::FOR_LIGHTS << i;
    let start = Instant::now();
    let mut slot = Slot { open, lamp: None, retry: start, next: None, check: start, told: None };
    let (mut cpu, mut card) = (Smoother::default(), Smoother::default());
    let mut next_temp = start;
    loop {
        let (on, light, liquid, test, changed) = {
            let mut w = shared.0.lock().unwrap();
            if w.stop { break; }
            let liquid = w.liquid;
            let w = &mut w.each[i];
            if std::mem::take(&mut w.reconnect) { slot.lamp = None; slot.retry = Instant::now(); }
            (w.on, w.light.clone(), liquid, w.test_until, std::mem::take(&mut w.changed))
        };
        // Temperatures are only read while a light follows them.
        let follows = |t: TempSource| on && light.mode == Mode::Temperature && light.source == t;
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

        let state = if on { slot.step(&light, temps[light.source as usize], (Instant::now() - start).as_secs_f64(), test, changed) }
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
        let _ = shared.1.wait_timeout_while(w, until.saturating_duration_since(Instant::now()), |w| !w.stop && !w.each[i].reconnect && !w.each[i].changed);
    }
    gpu.want(for_gpu, false);
}

impl Slot {
    /// Opens the device if it is missing, sends what is due, and says how it is doing.
    fn step(&mut self, l: &Light, temp: Option<f64>, seconds: f64, test: Option<Instant>, changed: bool) -> Option<Result<Info, String>> {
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
            let testing = test.is_some_and(|t| now < t);
            if l.mode != Mode::Unchanged && (fresh || self.next.is_some_and(|t| now >= t)) {
                lamp.show(l, seconds, temp, testing)?;
                self.next = if testing { test } else if lamp.moves(l) { Some(now + FRAME) } else if l.mode == Mode::Temperature { Some(now + SECOND) } else { None };
            } else if l.mode == Mode::Unchanged { self.next = None; }
            if now >= self.check { self.check = now + CHECK; lamp.alive()?; }
            Ok(lamp.info())
        })();
        if done.is_err() { self.lamp = None; self.next = None; self.retry = now + CHECK; }
        Some(done)
    }
}
