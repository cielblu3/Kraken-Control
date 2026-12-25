//! Owns the cooler and the fan hub on one background thread. Either works without the other. The window says what it wants; the worker sends
//! it, and sends all of it again whenever the cooler (re)connects.

use crate::cpu::{Reading, Smoother};
use crate::curve::{self, Channel, Plan, TempSource};
use crate::device::{Error, LcdKind, Status, LCD_SIZE};
use crate::devices::{About, Cooler, FanHub};
use crate::gpu;
use crate::light::{self, Light, Mode, Zone};
use crate::settings::media_cache;
use crate::util::log;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Link { Searching, Connected, NotFound, Failed }

pub enum Event {
    Link(Link, String),
    /// What the cooler is, before it is said to be connected.
    Cooler(About),
    Status(Status),
    /// The CPU temperature used for the curves and the reading behind it.
    Cpu(Option<f64>, Reading),
    Upload(f64),
    /// None when the screen was updated, otherwise what went wrong.
    ScreenDone(Option<String>),
    /// The cooler's own brightness and rotation (quarter turns), after connecting.
    Panel(i32, i32),
    /// LED counts of each ring on the pump and on the fans, after connecting.
    Lights(Vec<usize>, Vec<usize>),
    /// The hub that drives the fans instead of the cooler: its name, or why it is not
    /// driving them. None when the fans are on the cooler.
    Hub(Option<Result<String, String>>),
    /// The duty and speed of the fans on the hub, while no cooler is connected to report them with.
    Fans(i32, i32),
}

const PUMP: u8 = 1;
const FAN: u8 = 2;
const PANEL: u8 = 4;
const MEDIA: u8 = 8;
const LIGHTS: u8 = 16;
const FRAME: u8 = 32;
const HUB: u8 = 64;
const ALL: u8 = 31;

#[derive(Default)]
struct Wants {
    todo: u8,
    stop: bool,
    reconnect: bool,
    /// Another cooler is to be run, so this one gets its curves back.
    let_go: bool,
    /// The window is open and wants to see readings.
    watched: bool,
    refresh: bool,
    /// A light besides the cooler's follows the liquid.
    liquid: bool,
    plans: [Option<Plan>; 2],
    /// The hub the fans are on, by its driver, or empty for the cooler.
    hub: String,
    brightness: i32,
    orientation: i32,
    screen: Option<LcdKind>,
    /// The pump ring, the fans, and the outer ring of fans on a hub.
    lights: [Light; 3],
    test_until: Option<Instant>,
    /// The newest picture of the web page, as an image file.
    page: Option<Vec<u8>>,
    /// Or a finished picture: LCD_SIZE x LCD_SIZE pixels, already turned.
    pixels: Option<Vec<u32>>,
}

// Light effects are sent as single pictures. The older commands get no answer, so they stay at four a
// second. The newer ones are confirmed by the cooler, which drops pictures sent faster than it can
// show: they are sent as fast as it confirms them, up to LIGHT_FASTEST, and slowed when it falls behind.
const LIGHT_INTERVAL: Duration = Duration::from_millis(250);
const LIGHT_FASTEST: Duration = Duration::from_millis(33);
/// How often the frame rate of moving lights is written to the log.
const LIGHT_LOG: Duration = Duration::from_secs(60);
// A screen upload disturbs the ring for a moment, so the lights are repeated for a while.
const REPAINT_TIME: Duration = Duration::from_secs(8);
// Colors are stored once they stop changing, and shown again now and then: others saw single
// LEDs of this cooler turn green after a while.
const STORE_DELAY: Duration = Duration::from_millis(600);
const REFRESH: Duration = Duration::from_secs(10);
const TEST_TIME: Duration = Duration::from_secs(30);
const SECOND: Duration = Duration::from_secs(1);
/// How often the connection is checked while nobody looks.
const IDLE_CHECK: Duration = Duration::from_secs(10);
/// How often the liquid is read while a hub follows it, and how often a missing hub is looked for.
const HUB_CHECK: Duration = Duration::from_secs(2);
const HUB_RETRY: Duration = Duration::from_secs(5);
/// How often a missing cooler is looked for, and how soon one that was lost.
const RETRY: Duration = Duration::from_secs(3);
const RETRY_LOST: Duration = Duration::from_millis(1500);
/// Fans on a hub are left at least this fast where no liquid can say how fast they should be.
const LEFT_ALONE: i32 = 60;
/// Live pictures: at most 10 a second, below the 12 others measured as safe, and one a
/// second when nothing changes, so the screen does not fall back to something else.
/// The shortest time between two pictures of a web page; the page decides how often they come.
const FRAME_GAP: Duration = Duration::from_millis(12);
const FRAME_REPEAT: Duration = Duration::from_secs(1);
/// Frames above this size are sent with fewer colors. Others measured up to 390 KB.
const FRAME_TARGET: usize = 450 * 1024;

/// Held while the converted image is read or replaced.
pub static MEDIA_FILE: Mutex<()> = Mutex::new(());

type Shared = Arc<(Mutex<Wants>, Condvar)>;

pub struct Worker { shared: Shared, thread: Option<std::thread::JoinHandle<()>> }

impl Worker {
    pub fn start(
        open: impl FnMut() -> Result<Option<Box<dyn Cooler>>, String> + Send + 'static,
        open_hub: impl FnMut(&str) -> Result<Option<Box<dyn FanHub>>, String> + Send + 'static,
        read_cpu: impl FnMut() -> Reading + Send + 'static,
        gpu: gpu::Monitor,
        tell: impl Fn(Event) + Send + 'static,
    ) -> Worker {
        let shared: Shared = Arc::new((Mutex::new(Wants { brightness: -1, orientation: -1, ..Default::default() }), Condvar::new()));
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("Cooler".into()).stack_size(256 * 1024).spawn(move || {
            let now = Instant::now();
            Run {
                shared: s, open: Box::new(open), open_hub: Box::new(open_hub), hub: None, hub_id: String::new(), hub_retry: now, hub_told: None, liquid: None, hub_lights: true, hub_busy: false, hub_heat: None, read_cpu: Box::new(read_cpu), gpu, gpu_temp: Smoother::default(), next_gpu: now, tell: Box::new(tell), cpu: Smoother::default(), cpu_problem: None,
                held: [None; 2], start: now, next_status: now, next_cpu: now, next_lights: Some(now), store: Store::No, repaint_until: now, cpu_logged: false,
                light_gap: LIGHT_FASTEST, light_frames: 0, light_missed: 0, light_logged: now,
                live: Live::default(), not_found_logged: false,
            }.run()
        }).expect("no thread");
        Worker { shared, thread: Some(thread) }
    }

    fn want(&self, todo: u8, set: impl FnOnce(&mut Wants)) {
        let mut w = self.shared.0.lock().unwrap();
        set(&mut w);
        w.todo |= todo;
        self.shared.1.notify_one();
    }

    /// Drives the fans through a hub, by its driver, or through the cooler's fan header when that is empty.
    pub fn use_hub(&self, id: &str) { self.want(FAN | HUB, |w| w.hub = id.into()); }
    pub fn set_speed(&self, ch: Channel, plan: Plan) { self.want(if ch == Channel::Pump { PUMP } else { FAN }, |w| w.plans[ch as usize] = Some(plan)); }
    pub fn set_lights(&self, ring: Light, fans: Light) { self.set_all_lights(ring, fans.clone(), fans); }
    /// The same with lighting of its own for the outer ring of the fans on a hub.
    pub fn set_all_lights(&self, ring: Light, fans: Light, outer: Light) { self.want(LIGHTS, |w| w.lights = [ring, fans, outer]); }
    /// Shows the test picture for half a minute in the zones this program controls.
    pub fn test_lights(&self) { self.want(LIGHTS, |w| w.test_until = Some(Instant::now() + TEST_TIME)); }
    /// Reports the liquid's temperature also while nobody watches.
    pub fn follow_liquid(&self, on: bool) { self.want(0, |w| w.liquid = on); }
    pub fn set_panel(&self, b: i32, o: i32) { self.want(PANEL, |w| { w.brightness = b; w.orientation = o; }); }
    /// Shows the temperature screen, or the converted image from its file.
    pub fn show(&self, kind: LcdKind) { self.want(MEDIA, |w| w.screen = Some(kind)); }
    /// For waking from sleep: the cooler may have lost its settings.
    pub fn reconnect(&self) { self.want(0, |w| w.reconnect = true); }
    /// Lets go of the cooler and opens the one that is chosen now.
    pub fn change_cooler(&self) { self.want(0, |w| (w.let_go, w.reconnect) = (true, true)); }
    /// Hands over a picture of the web page for the screen.
    pub fn frames(&self) -> Frames { Frames(self.shared.clone(), None) }
    pub fn watch(&self, on: bool) { self.want(0, |w| { w.watched = on; w.refresh = on; }); }

    pub fn stop(&mut self) {
        self.want(0, |w| w.stop = true);
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}

impl Drop for Worker { fn drop(&mut self) { self.stop(); } }

/// Passes pictures of the web page to the worker, and to a DeepCool screen if there is one.
/// The newest one replaces any not yet sent.
#[derive(Clone)]
pub struct Frames(Shared, Option<crate::deepcool::Pages>);
impl Frames {
    pub fn with(self, p: crate::deepcool::Pages) -> Frames { Frames(self.0, Some(p)) }
    pub fn send(&self, image: Vec<u8>) {
        if let Some(p) = &self.1 { p.send(&image); }
        let mut w = self.0 .0.lock().unwrap();
        if w.screen != Some(LcdKind::Web) { return; }
        w.page = Some(image);
        w.todo |= FRAME;
        self.0 .1.notify_one();
    }
    /// Hands over a finished picture for the screen, drawn by this program.
    pub fn send_pixels(&self, px: Vec<u32>) {
        let mut w = self.0 .0.lock().unwrap();
        if w.screen != Some(LcdKind::Web) || px.len() != LCD_SIZE * LCD_SIZE { return; }
        w.pixels = Some(px);
        w.todo |= FRAME;
        self.0 .1.notify_one();
    }
    /// True when a web page is on the screen and the last picture was taken in, so a new one is welcome.
    pub fn wanted(&self) -> bool {
        if self.1.as_ref().is_some_and(|p| p.wanted()) { return true; }
        let w = self.0 .0.lock().unwrap();
        w.screen == Some(LcdKind::Web) && w.page.is_none() && w.pixels.is_none()
    }
}

/// The web page on the screen.
#[derive(Default)]
struct Live {
    /// The last picture and its rotation, to convert again when the rotation changes.
    page: Vec<u8>,
    turns: i32,
    frame: Vec<u8>,
    changed: bool,
    sent: Option<Instant>,
    next: Option<Instant>,
    refused: u32,
    shown: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Store { No, At(Instant), BeforeScreen }

#[derive(Clone, Copy, PartialEq)]
enum Held { Liquid, Duty(i32) }

struct Run {
    shared: Shared,
    open: Box<dyn FnMut() -> Result<Option<Box<dyn Cooler>>, String>>,
    open_hub: Box<dyn FnMut(&str) -> Result<Option<Box<dyn FanHub>>, String>>,
    hub: Option<Box<dyn FanHub>>,
    /// The driver of the hub that is or was open.
    hub_id: String,
    /// When to look for a missing hub again.
    hub_retry: Instant,
    /// What the window was last told about the hub.
    hub_told: Option<Result<String, String>>,
    /// The newest liquid temperature, for a hub that follows it.
    liquid: Option<f64>,
    /// The hub's lights still have to be set.
    hub_lights: bool,
    /// Lighting is on its way to the hub.
    hub_busy: bool,
    /// The colors Temperature Color last sent to the hub, and when to look again.
    hub_heat: Option<([u32; 2], Instant)>,
    read_cpu: Box<dyn FnMut() -> Reading>,
    gpu: gpu::Monitor,
    /// The graphics card's temperature, evened out, while a curve follows it.
    gpu_temp: Smoother,
    next_gpu: Instant,
    tell: Box<dyn Fn(Event)>,
    cpu: Smoother,
    cpu_problem: Option<String>,
    /// What each channel of the cooler was last told.
    held: [Option<Held>; 2],
    start: Instant,
    next_status: Instant,
    next_cpu: Instant,
    next_lights: Option<Instant>,
    store: Store,
    repaint_until: Instant,
    cpu_logged: bool,
    /// Time between pictures of moving lights, and counts for the log.
    light_gap: Duration,
    light_frames: u32,
    light_missed: u32,
    light_logged: Instant,
    live: Live,
    /// "Not found" was logged and has not changed since.
    not_found_logged: bool,
}

impl Run {
    /// Sleeps until there is something to do or the time has come.
    fn wait(&self, until: Instant) {
        let w = self.shared.0.lock().unwrap();
        let _ = self.shared.1.wait_timeout_while(w, until.saturating_duration_since(Instant::now()), |w| w.todo == 0 && !w.stop && !w.reconnect && !w.refresh);
    }

    /// The same while there is neither a cooler nor a hub, and nobody looks, when only stopping matters.
    fn pause(&self, until: Instant) {
        let w = self.shared.0.lock().unwrap();
        let _ = self.shared.1.wait_timeout_while(w, until.saturating_duration_since(Instant::now()), |w| !w.stop && !w.reconnect && !w.watched && w.hub.is_empty());
    }

    fn run(&mut self) {
        let mut dev: Option<Box<dyn Cooler>> = None;
        let mut look = Instant::now();
        loop {
            let busy = {
                let mut w = self.shared.0.lock().unwrap();
                if w.stop { break; }
                if std::mem::take(&mut w.reconnect) {
                    let old = dev.take();
                    look = Instant::now();
                    if std::mem::take(&mut w.let_go) {
                        drop(w);
                        if let Some(mut d) = old { self.hand_back(d.as_mut()); }
                        self.liquid = None;
                        continue;
                    }
                }
                // The window shows the CPU without a cooler too.
                w.watched || !w.hub.is_empty()
            };
            if dev.is_none() && Instant::now() >= look {
                dev = self.connect();
                look = Instant::now() + RETRY;
            }
            if dev.is_none() && !busy && self.hub.is_none() { self.pause(look); continue; }
            match self.step(&mut dev) {
                Ok(until) => self.wait(if dev.is_none() { until.min(look) } else { until }),
                Err(e) => {
                    log(&format!("Connection lost: {e}"));
                    (self.tell)(Event::Link(Link::Failed, e));
                    dev = None;
                    look = Instant::now() + RETRY_LOST;
                }
            }
        }
        // The hub cannot follow anything by itself: leave it at the speed the liquid asks for now.
        if let Some(h) = self.hub.as_mut() {
            let plan = self.shared.0.lock().unwrap().plans[1].clone();
            let duty = match (plan, self.liquid) {
                (Some(p), Some(t)) => Some(curve::duty_at(&p.liquid, t, 0, curve::CRITICAL)),
                (Some(p), None) if p.liquid.len() == 1 && p.chip.is_none() => None, // a fixed speed stays
                _ => h.duty().filter(|&d| d < LEFT_ALONE).map(|_| LEFT_ALONE),
            };
            if let Some(duty) = duty {
                match h.set_duty(duty) { Ok(()) => log(&format!("Fan hub left at {duty}%")), Err(e) => log(&format!("Fan hub: {e}")) }
            }
        }
        self.gpu.want(gpu::FOR_CURVES, false);
        // Nobody follows the CPU from here on, so let the cooler follow its liquid by itself.
        let Some(mut d) = dev else { return };
        // A brightness asked for just before stopping, such as lighting the screen again after the night.
        let (todo, b, o) = { let w = self.shared.0.lock().unwrap(); (w.todo, w.brightness, w.orientation) };
        if todo & PANEL != 0 && (b >= 0 || o >= 0) { let now = d.panel(); let _ = d.set_screen(if b >= 0 { b } else { now.0 }, if o >= 0 { o } else { now.1 }); }
        self.hand_back(d.as_mut());
    }

    /// Has the cooler follow its liquid where it was held at a speed.
    fn hand_back(&mut self, d: &mut dyn Cooler) {
        for ch in [Channel::Pump, Channel::Fan] {
            if !matches!(self.held[ch as usize], Some(Held::Duty(_))) { continue; }
            let plan = self.shared.0.lock().unwrap().plans[ch as usize].clone();
            if let Some(Err(e)) = plan.map(|p| d.set_curve(ch, &p.liquid)) { log(&format!("The liquid curves could not be stored on exit: {e}")); }
        }
    }

    fn connect(&mut self) -> Option<Box<dyn Cooler>> {
        match (self.open)() {
            Ok(Some(d)) => {
                self.not_found_logged = false;
                self.shared.0.lock().unwrap().todo = ALL;
                self.next_status = Instant::now();
                (self.tell)(Event::Cooler(d.about()));
                let (b, o) = d.panel();
                (self.tell)(Event::Panel(b, o));
                (self.tell)(Event::Lights(d.rings(Zone::Ring).to_vec(), d.rings(Zone::Fans).to_vec()));
                (self.tell)(Event::Link(Link::Connected, d.detail()));
                Some(d)
            }
            Ok(None) => {
                let ids = crate::diag::nzxt_products();
                // Once: someone with only a DeepCool screen would otherwise get this every few seconds.
                if !std::mem::replace(&mut self.not_found_logged, true) { log(&format!("Cooler not found. NZXT devices present: {}", if ids.is_empty() { "none".into() } else { ids.join(", ") })); }
                (self.tell)(Event::Link(Link::NotFound, String::new()));
                None
            }
            Err(e) => {
                log(&format!("Connecting failed: {e}"));
                (self.tell)(Event::Link(Link::Failed, e));
                None
            }
        }
    }

    /// Does what is due and returns when the next thing is.
    fn step(&mut self, dev: &mut Option<Box<dyn Cooler>>) -> Result<Instant, String> {
        let (watched, follows_cpu, follows_gpu, follows_liquid, liquid_too, streaming, use_hub) = {
            let mut w = self.shared.0.lock().unwrap();
            if std::mem::take(&mut w.refresh) { self.next_status = Instant::now(); self.next_cpu = self.next_status; }
            let follows = |s| w.plans.iter().flatten().any(|p| p.chip.as_ref().is_some_and(|c| c.0 == s)) || w.lights.iter().any(|l| l.mode == Mode::Temperature && l.source == s);
            (w.watched, follows(TempSource::Cpu), follows(TempSource::Gpu), w.lights.iter().any(|l| l.mode == Mode::Temperature && l.source == TempSource::Liquid) || w.liquid, w.liquid, w.screen == Some(LcdKind::Web), w.hub.clone())
        };
        self.hub_link(&use_hub);
        let use_hub = !use_hub.is_empty();
        // A web page gets the readings too.
        let watched = watched || streaming;
        let uses_cpu = watched || follows_cpu;
        if uses_cpu && Instant::now() >= self.next_cpu {
            // Before applying changes, so the first speed after connecting already fits the CPU.
            self.next_cpu = Instant::now() + SECOND;
            let r = (self.read_cpu)();
            let t = self.cpu.next(r.temp);
            let problem = t.is_none().then(|| r.detail.clone());
            if problem != self.cpu_problem || !self.cpu_logged { log(&format!("CPU temperature: {}{}", if t.is_none() { "none. " } else { "" }, r.detail)); }
            self.cpu_logged = true;
            self.cpu_problem = problem;
            if watched { (self.tell)(Event::Cpu(t, r)); }
        }
        self.gpu.want(gpu::FOR_CURVES, follows_gpu);
        if !follows_gpu { self.gpu_temp = Smoother::default(); }
        else if Instant::now() >= self.next_gpu {
            self.next_gpu = Instant::now() + SECOND;
            self.gpu_temp.next(self.gpu.latest().and_then(|r| r.temperature).filter(|&t| crate::cpu::plausible(t)));
        }
        let todo = std::mem::take(&mut self.shared.0.lock().unwrap().todo);
        if todo & FAN != 0 { if let Some(h) = self.hub.as_mut() { h.forget(); } }
        if todo & LIGHTS != 0 { self.hub_lights = true; }
        // The hub first, so it does not wait for a picture on its way to the screen.
        if use_hub { self.follow_hub(); }
        if let Some(d) = dev.as_deref_mut() {
            self.apply(d, todo)?;
            self.follow(d, Channel::Pump)?; // sends only what changed
            if !use_hub { self.follow(d, Channel::Fan)?; }
        }
        if self.hub_lights && self.hub.is_some() {
            // The hub runs its own effects, so the fans' lighting is sent once, when it changes.
            self.hub_lights = false;
            let [_, inner, outer] = self.shared.0.lock().unwrap().lights.clone();
            let temps = self.temps();
            self.hub_heat = [&inner, &outer].into_iter().find(|l| l.mode == Mode::Temperature).map(|_| ([&inner, &outer].map(|l| heat_of(l, temps)), Instant::now() + SECOND));
            if let Some(h) = self.hub.as_mut() { h.queue_light(&inner, &outer, temps); self.hub_busy = true; }
        }
        // Temperature Color is sent again once the color has changed enough to see.
        if let Some((sent, due)) = self.hub_heat.filter(|_| !self.hub_busy && self.hub.is_some()) {
            if Instant::now() >= due {
                let lights = self.shared.0.lock().unwrap().lights.clone();
                let temps = self.temps();
                let now = [heat_of(&lights[1], temps), heat_of(&lights[2], temps)];
                self.hub_heat = Some((sent, Instant::now() + SECOND));
                if (0..2).any(|i| far(sent[i], now[i])) { self.hub_lights = true; }
            }
        }
        // One piece of the hub's lighting at a time, so pictures for the screen are not held up.
        if self.hub_busy {
            match self.hub.as_mut().map(|h| h.light_step()) { Some(Ok(more)) => self.hub_busy = more, Some(Err(e)) => { self.hub_busy = false; self.hub_lost(e); } None => self.hub_busy = false }
        }
        let mut until = Instant::now() + IDLE_CHECK;
        if use_hub && self.hub.is_none() { until = until.min(self.hub_retry); }
        if uses_cpu { until = until.min(self.next_cpu); }
        if follows_gpu { until = until.min(self.next_gpu); }
        if let Some((_, t)) = self.hub_heat.filter(|_| self.hub.is_some()) { until = until.min(t); }
        if let Some(d) = dev.as_deref_mut() {
            if Instant::now() >= self.next_status {
                self.next_status = Instant::now() + if watched { SECOND } else if use_hub || follows_liquid || !d.about().keeps { HUB_CHECK } else { IDLE_CHECK };
                let mut s = d.status()?;
                self.liquid = Some(s.liquid);
                if use_hub {
                    // The fans' speed comes from the hub; the cooler's fan header has nothing on it.
                    (s.fan_rpm, s.fan_duty) = (0, 0);
                    if let Some(h) = self.hub.as_mut().filter(|_| watched) {
                        match h.speed() {
                            Ok(r) => (s.fan_rpm, s.fan_duty) = (r, h.duty().unwrap_or(0)),
                            Err(e) => self.hub_lost(e),
                        }
                    }
                }
                if watched || liquid_too { (self.tell)(Event::Status(s)); }
            }
            until = until.min(self.next_status);
            if let Some(t) = self.lights(d)? { until = until.min(t); }
            if streaming { if let Some(t) = self.stream(d)? { until = until.min(t); } } else { self.live = Live::default(); }
        } else if let Some(h) = self.hub.as_mut().filter(|_| use_hub && watched) {
            if Instant::now() >= self.next_status {
                self.next_status = Instant::now() + SECOND;
                match h.speed() { Ok(r) => (self.tell)(Event::Fans(h.duty().unwrap_or(0), r)), Err(e) => self.hub_lost(e) }
            }
            until = until.min(self.next_status);
        }
        if self.hub_busy || (self.hub_lights && self.hub.is_some()) { until = Instant::now(); }
        Ok(until)
    }

    /// Converts the newest picture of the web page and sends it when due.
    fn stream(&mut self, d: &mut dyn Cooler) -> Result<Option<Instant>, String> {
        let (page, pixels, turns) = {
            let mut w = self.shared.0.lock().unwrap();
            (w.page.take(), w.pixels.take(), if w.orientation >= 0 { w.orientation } else { d.panel().1 })
        };
        let l = &mut self.live;
        if let Some(px) = pixels {
            l.page.clear();
            let mut frame = crate::media::q565(&px, LCD_SIZE, LCD_SIZE, 0);
            for shift in 1..=3 { if frame.len() <= FRAME_TARGET { break; } frame = crate::media::q565(&px, LCD_SIZE, LCD_SIZE, shift); }
            if frame != l.frame { l.frame = frame; l.changed = true; }
        }
        let page = page.filter(|p| *p != l.page); // the same picture again needs no work
        if page.is_some() || (turns != l.turns && !l.page.is_empty()) {
            if let Some(p) = page { l.page = p; }
            l.turns = turns;
            match crate::media::MediaFile::from_bytes(&l.page) {
                Ok(m) => {
                    let mut px = vec![];
                    m.render(0, LCD_SIZE, m.whole(), turns, &mut px);
                    let mut frame = crate::media::q565(&px, LCD_SIZE, LCD_SIZE, 0);
                    for shift in 1..=3 { if frame.len() <= FRAME_TARGET { break; } frame = crate::media::q565(&px, LCD_SIZE, LCD_SIZE, shift); }
                    if frame != l.frame { l.frame = frame; l.changed = true; }
                }
                Err(e) => log(&format!("Web page picture could not be read: {e}")),
            }
        }
        let now = Instant::now();
        if l.frame.is_empty() { return Ok(None); }
        let due = if l.changed { l.next.unwrap_or(now) } else { l.sent.map_or(now, |t| t + FRAME_REPEAT) };
        if now < due { return Ok(Some(due)); }
        let result = d.stream_frame(&l.frame);
        l.next = Some(Instant::now() + FRAME_GAP);
        match result {
            Ok(()) => {
                (l.sent, l.changed, l.refused) = (Some(Instant::now()), false, 0);
                if !l.shown { l.shown = true; log(&format!("Screen: showing live pictures, {} KB each", l.frame.len() / 1024)); (self.tell)(Event::ScreenDone(None)); }
            }
            Err(Error::Link(e)) => return Err(e),
            Err(Error::Screen(e)) => {
                l.refused += 1;
                log(&format!("Screen: {e}"));
                if l.refused >= 3 {
                    // Do not keep pushing at a screen that refuses.
                    let mut w = self.shared.0.lock().unwrap();
                    w.screen = None;
                    w.page = None;
                    w.pixels = None;
                    drop(w);
                    self.live = Live::default();
                    (self.tell)(Event::ScreenDone(Some(format!("{e} The web page was stopped."))));
                    return Ok(None);
                }
            }
        }
        Ok(Some(if l.changed { l.next.unwrap_or(now) } else { l.sent.unwrap_or(now) + FRAME_REPEAT }))
    }

    fn follow(&mut self, d: &mut dyn Cooler, ch: Channel) -> Result<(), String> {
        let i = ch as usize;
        let Some(plan) = self.shared.0.lock().unwrap().plans[i].clone() else { return Ok(()) };
        let Some((curve, t)) = self.chip(&plan) else {
            if self.held[i] == Some(Held::Liquid) { return Ok(()); }
            d.set_curve(ch, &plan.liquid)?;
            self.held[i] = Some(Held::Liquid);
            return Ok(());
        };
        let duty = curve::duty_at(curve, t, ch.min_duty(), curve::MAX_CPU);
        // Small changes are not worth a command or the change in sound.
        if let Some(Held::Duty(now)) = self.held[i] {
            if duty == now || ((duty - now).abs() < 2 && duty != 100 && duty != ch.min_duty()) { return Ok(()); }
        }
        d.set_curve(ch, &curve::hold(duty))?;
        self.held[i] = Some(Held::Duty(duty));
        Ok(())
    }

    /// The curve to follow and the temperature it goes by, or none to leave it to the liquid.
    fn chip<'a>(&self, plan: &'a Plan) -> Option<(&'a curve::Curve, f64)> {
        let (source, c) = plan.chip.as_ref()?;
        Some((c, if *source == TempSource::Gpu { self.gpu_temp.value } else { self.cpu.value }?))
    }

    /// The temperatures lights may follow, in the order of `TempSource`.
    fn temps(&self) -> [Option<f64>; 3] { [self.cpu.value, self.gpu_temp.value, self.liquid] }

    /// Opens the hub while it is wanted, and hands it back to the motherboard once it is not.
    fn hub_link(&mut self, id: &str) {
        if id != self.hub_id {
            if let Some(mut h) = self.hub.take() {
                match h.release() { Ok(()) => log(&format!("{} handed back to the motherboard", h.name())), Err(e) => log(&format!("{}: {e}", h.name())) }
            }
            self.hub_id = id.into();
            self.hub_retry = Instant::now();
        }
        if id.is_empty() { return self.hub_tell(None); }
        if self.hub.is_some() || Instant::now() < self.hub_retry { return; }
        self.hub_retry = Instant::now() + HUB_RETRY;
        match (self.open_hub)(id) {
            Ok(Some(h)) => { let n = h.name().to_string(); self.hub = Some(h); self.hub_lights = true; self.hub_tell(Some(Ok(n))); }
            Ok(None) => self.hub_tell(Some(Err(format!("{} hub not found", crate::devices::hub_maker(id))))),
            Err(e) => self.hub_tell(Some(Err(e))),
        }
    }

    fn hub_tell(&mut self, s: Option<Result<String, String>>) {
        if self.hub_told == s { return; }
        if let Some(Err(e)) = &s { log(&format!("Fan hub: {e}")); }
        self.hub_told = s.clone();
        (self.tell)(Event::Hub(s));
    }

    fn hub_lost(&mut self, e: String) {
        self.hub = None;
        self.hub_retry = Instant::now() + HUB_RETRY;
        self.hub_tell(Some(Err(e)));
    }

    /// The hub cannot store a curve, so this program sets its speed from the CPU or the liquid.
    fn follow_hub(&mut self) {
        let Some(plan) = self.shared.0.lock().unwrap().plans[Channel::Fan as usize].clone() else { return };
        let chip = self.chip(&plan);
        let Some(h) = self.hub.as_mut() else { return };
        if let Err(e) = h.keep() { return self.hub_lost(e); }
        let hot = self.liquid.is_some_and(|t| t >= curve::CRITICAL);
        let duty = match chip {
            Some((c, t)) => if hot { 100 } else { curve::duty_at(c, t, 0, curve::MAX_CPU) },
            // A fixed speed needs no temperature; a curve waits for the first liquid reading.
            _ => match self.liquid.or((plan.liquid.len() == 1).then_some(curve::MIN_TEMP)) {
                Some(t) => curve::duty_at(&plan.liquid, t, 0, curve::CRITICAL),
                None => return,
            },
        };
        if let Some(now) = h.duty() {
            if duty == now || ((duty - now).abs() < 2 && duty != 100 && duty != 0) { return; }
        }
        if let Err(e) = h.set_duty(duty) { self.hub_lost(e); }
    }

    fn apply(&mut self, d: &mut dyn Cooler, todo: u8) -> Result<(), String> {
        let (b, o, screen, use_hub) = { let w = self.shared.0.lock().unwrap(); (w.brightness, w.orientation, w.screen, !w.hub.is_empty()) };
        if todo & PUMP != 0 { self.held[0] = None; self.follow(d, Channel::Pump)?; }
        if todo & FAN != 0 {
            self.held[1] = None;
            if !use_hub { self.follow(d, Channel::Fan)?; }
        }
        if todo & LIGHTS != 0 { self.next_lights = Some(Instant::now()); self.store = Store::At(Instant::now() + STORE_DELAY); }
        let panel = todo & PANEL != 0 && (b >= 0 || o >= 0);
        let media = screen.filter(|&k| todo & MEDIA != 0 && k != LcdKind::None);
        // The cooler shows the stored colors when the screen changes, so store the current ones first.
        if panel || media.is_some() { self.store = Store::BeforeScreen; self.lights(d)?; }
        if panel { let now = d.panel(); d.set_screen(if b >= 0 { b } else { now.0 }, if o >= 0 { o } else { now.1 })?; }
        if let Some(kind) = media.filter(|&k| k != LcdKind::Web) {
            let problem = match self.show(d, kind) {
                Ok(()) => None,
                Err(Error::Screen(e)) => { log(&format!("Screen: {e}")); Some(e) }
                Err(Error::Link(e)) => return Err(e),
            };
            (self.tell)(Event::ScreenDone(problem));
            self.repaint_until = Instant::now() + REPAINT_TIME;
            self.next_lights = Some(Instant::now());
        }
        Ok(())
    }

    fn show(&self, d: &mut dyn Cooler, kind: LcdKind) -> Result<(), Error> {
        if kind == LcdKind::Temperature { return d.show_temperature(); }
        // Read from disk while sending, so the image does not stay in memory.
        let _file = MEDIA_FILE.lock().unwrap_or_else(|e| e.into_inner());
        let mut f = std::fs::File::open(media_cache()).map_err(|e| Error::Screen(format!("The saved image could not be read: {e}")))?;
        let len = f.metadata().map(|m| m.len() as usize).unwrap_or(0);
        d.show_media(kind, &mut f, len, &mut |p| (self.tell)(Event::Upload(p)))
    }

    /// Sends the lights when due and returns when they are due next.
    fn lights(&mut self, d: &mut dyn Cooler) -> Result<Option<Instant>, String> {
        let now = Instant::now();
        let store_at = if let Store::At(t) = self.store { Some(t) } else { None };
        let due = [self.next_lights, store_at].into_iter().flatten().min();
        if self.store != Store::BeforeScreen && due.is_none_or(|t| now < t) { return Ok(due); }
        let (lights, test) = { let w = self.shared.0.lock().unwrap(); (w.lights.clone(), w.test_until) };
        let testing = test.is_some_and(|t| now < t);
        // An effect is only stored before the screen changes: storing pauses it for a moment.
        let before_screen = self.store == Store::BeforeScreen;
        let store = before_screen || store_at.is_some_and(|t| now >= t);
        if store { self.store = Store::No; }
        let (mut moving, mut warm, mut any, mut missed) = (false, false, false, false);
        for (zone, l) in [Zone::Ring, Zone::Fans].into_iter().zip(&lights) {
            let rings = d.rings(zone).to_vec();
            if l.mode == Mode::Unchanged || rings.is_empty() { continue; }
            any = true;
            let picture = if testing { light::test_pattern(&rings) } else { l.picture(&rings, (now - self.start).as_secs_f64(), self.temps()[l.source as usize]) };
            missed |= !d.set_lights(zone, &picture, store && !testing && (before_screen || !l.animated()))?;
            moving |= l.animated();
            warm |= l.mode == Mode::Temperature;
        }
        if moving && !testing { self.light_pace(d, missed); }
        let gap = if d.confirms_lights() { self.light_gap } else { LIGHT_INTERVAL };
        self.next_lights = any.then(|| now + if moving && !testing { gap } else if warm || now < self.repaint_until { SECOND } else { REFRESH });
        if let Some(t) = test.filter(|_| any) {
            if testing { self.next_lights = self.next_lights.map(|n| n.min(t)); }
            else {
                let mut w = self.shared.0.lock().unwrap();
                if w.test_until == test { w.test_until = None; self.store = Store::At(now + STORE_DELAY); }
            }
        }
        Ok([self.next_lights, if let Store::At(t) = self.store { Some(t) } else { None }].into_iter().flatten().min())
    }
}

impl Run {
    /// Speeds the moving lights up while the cooler keeps up, and slows them when it misses pictures.
    fn light_pace(&mut self, d: &dyn Cooler, missed: bool) {
        if !d.confirms_lights() { return; }
        self.light_frames += 1;
        if missed {
            self.light_missed += 1;
            self.light_gap = (self.light_gap * 2).min(LIGHT_INTERVAL);
        } else {
            // Back toward the fastest rate, a little at a time.
            self.light_gap = self.light_gap.saturating_sub(Duration::from_millis(5)).max(LIGHT_FASTEST);
        }
        let since = self.light_logged.elapsed();
        if since >= LIGHT_LOG {
            log(&format!("Lights: {:.1} pictures a second, {} not confirmed, last answer {} ms",
                self.light_frames as f64 / since.as_secs_f64(), self.light_missed, d.light_answer().as_millis()));
            (self.light_frames, self.light_missed, self.light_logged) = (0, 0, Instant::now());
        }
    }
}

fn heat_of(l: &Light, temps: [Option<f64>; 3]) -> u32 { if l.mode == Mode::Temperature { temps[l.source as usize].map_or(0, light::heat) } else { 0 } }

/// Two colors differ enough to see.
fn far(a: u32, b: u32) -> bool { [16, 8, 0].iter().any(|s| (a >> s & 255).abs_diff(b >> s & 255) >= 6) }
