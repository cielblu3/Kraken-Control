//! DeepCool LT360 Vision (USB 3633:002e). Only its screen talks to the PC: the pump, fans and
//! lights are on the motherboard's headers.
//!
//! Alpha: the protocol comes from the deepcool-lt360-driver project (MIT), which recovered it from
//! DeepCool's own app. It has not been checked on a real screen here.
//!
//! The screen keeps nothing. The PC sends every picture as a JPEG of 480 x 854, about 30 a second
//! at most, so GIFs, the temperature screen and web pages are all drawn here and streamed.

use crate::area::Area;
use crate::cpu::{Reading, Smoother};
use crate::devices::{self, About};
use crate::media::{self, MediaFile};
use crate::paint::{rc, Align, Canvas, Font};
use crate::util::log;
use crate::worker::Link;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const VENDOR: u32 = 0x3633;
pub const PRODUCT: u32 = 0x002E;
pub const ABOUT: About = About { name: "DeepCool LT360 Vision", short: "LT360 Vision", family: "LT360", screen: Some(SCREEN), pump: false, fans: false, keeps: false, trust: crate::devices::Trust::Reported };
pub const NAME: &str = ABOUT.name;
/// As it is seen: the panel lies on its side.
pub const SCREEN: devices::Screen = devices::Screen { width: HEIGHT, height: WIDTH, round: false };
/// The panel's own size, upright.
pub const WIDTH: usize = 480;
pub const HEIGHT: usize = 854;

const PACKET: usize = 512;
const CHUNK: usize = 505;
/// DeepCool's app sends a picture every 33 ms.
const FRAME_GAP: Duration = Duration::from_millis(33);
/// A picture that stays the same is sent again this often, as the screen is used to a steady stream.
const REPEAT: Duration = Duration::from_millis(200);
const QUALITY: u32 = 90;
/// Converted GIF frames are kept up to this many bytes. Past that, they are drawn again each time.
const KEEP_BYTES: usize = 96 << 20;
const SEARCH: Duration = Duration::from_secs(5);
const SECOND: Duration = Duration::from_secs(1);

// ---- the protocol --------------------------------------------------------------

fn sum16(b: &[u8]) -> u16 { b.iter().fold(0u32, |s, &x| s.wrapping_add(x as u32)) as u16 }

/// A command for the second pipe: AA 2E, the payload padded to 42 bytes, then the sum of all before.
pub fn command(payload: &[u8]) -> Vec<u8> {
    let mut c = vec![0u8; 46];
    c[..2].copy_from_slice(&[0xAA, 0x2E]);
    let n = payload.len().min(42);
    c[2..2 + n].copy_from_slice(&payload[..n]);
    let s = sum16(&c[..44]);
    c[44..].copy_from_slice(&s.to_le_bytes());
    c
}

/// Sent once after opening, before the first picture.
pub fn start_command() -> Vec<u8> { command(&[0x05, 0x01]) }
/// Brightness from 0 to 100, with temperatures in °C.
pub fn brightness_command(b: i32) -> Vec<u8> { command(&[0x04, 0, b.clamp(0, 100) as u8, 0]) }

/// A JPEG as the 512-byte packets of the first pipe: a start, the data in pieces of 505 bytes, a finish.
pub fn image_packets(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity((data.len() / CHUNK + 3) * PACKET);
    let mut p = [0u8; PACKET];
    p[..6].copy_from_slice(b"Start\x01");
    p[6..10].copy_from_slice(&(data.len() as u32).to_le_bytes());
    p[10..12].copy_from_slice(&sum16(data).to_le_bytes());
    p[12..14].copy_from_slice(&(data.len().div_ceil(CHUNK) as u16).to_le_bytes());
    out.extend_from_slice(&p);
    // As DeepCool's app does it: when the last piece is exactly full, an empty one follows.
    for i in 0..=data.len() / CHUNK {
        let piece = &data[i * CHUNK..((i + 1) * CHUNK).min(data.len())];
        let mut p = [0u8; PACKET];
        p[..5].copy_from_slice(b"trans");
        p[5..7].copy_from_slice(&((i + 1) as u16).to_le_bytes());
        p[7..7 + piece.len()].copy_from_slice(piece);
        out.extend_from_slice(&p);
    }
    let mut p = [0u8; PACKET];
    p[..10].copy_from_slice(b"DCLdfinish");
    out.extend_from_slice(&p);
    out
}

/// Reads packets made by `image_packets` back into the JPEG, checking them on the way.
pub fn read_packets(packets: &[u8]) -> Result<Vec<u8>, String> {
    if packets.len() < 3 * PACKET || packets.len() % PACKET != 0 { return Err("Wrong length.".into()); }
    let mut parts = packets.chunks(PACKET);
    let start = parts.next().unwrap();
    if &start[..6] != b"Start\x01" { return Err("No start.".into()); }
    let len = u32::from_le_bytes(start[6..10].try_into().unwrap()) as usize;
    let sum = u16::from_le_bytes(start[10..12].try_into().unwrap());
    let mut data = vec![];
    let mut finished = false;
    for (i, p) in parts.enumerate() {
        if &p[..10] == b"DCLdfinish" { finished = true; break; }
        if &p[..5] != b"trans" || u16::from_le_bytes([p[5], p[6]]) as usize != i + 1 { return Err(format!("Packet {} is wrong.", i + 1)); }
        data.extend_from_slice(&p[7..]);
    }
    if !finished || data.len() < len { return Err("Cut short.".into()); }
    data.truncate(len);
    if sum16(&data) != sum { return Err("Wrong sum.".into()); }
    Ok(data)
}

// ---- pictures ------------------------------------------------------------------

/// The size to draw in for a rotation in clockwise quarter turns: wide, or tall when turned by 90° or 270°.
pub fn canvas(turns: i32) -> (usize, usize) { if turns & 1 == 0 { (HEIGHT, WIDTH) } else { (WIDTH, HEIGHT) } }

/// Quarter turns clockwise from the drawing to the panel. DeepCool's app turns a wide drawing
/// by 270° and a tall one by 180° when nothing is rotated.
fn panel_turns(turns: i32) -> i32 { (3 + turns) & 3 }

/// Turns w x h pixels clockwise by quarter turns.
pub fn turn(px: &[u32], w: usize, h: usize, q: i32) -> (Vec<u32>, usize, usize) {
    match q & 3 {
        0 => (px.to_vec(), w, h),
        2 => (px.iter().rev().copied().collect(), w, h),
        q => {
            let mut out = vec![0; w * h];
            for y in 0..w {
                for x in 0..h {
                    out[y * h + x] = if q == 1 { px[(h - 1 - x) * w + y] } else { px[x * w + w - 1 - y] };
                }
            }
            (out, h, w)
        }
    }
}

/// A drawing of the canvas size as the JPEG the panel takes.
fn to_jpeg(px: &[u32], turns: i32) -> Result<Vec<u8>, String> {
    let (w, h) = canvas(turns);
    let (p, pw, ph) = turn(px, w, h, panel_turns(turns));
    debug_assert_eq!((pw, ph), (WIDTH, HEIGHT));
    media::jpeg(&p, pw, ph, QUALITY)
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Readings { cpu: Option<f64>, power: Option<f64>, liquid: Option<f64> }

/// The temperature screen: the CPU large, and what else is known under it.
fn temperature_picture(c: &mut Canvas, turns: i32, r: Readings) -> Vec<u32> {
    let (w, h) = canvas(turns);
    c.resize(w as i32, h as i32);
    let (uw, uh) = (w as f32 / c.scale, h as f32 / c.scale);
    c.fill(rc(0.0, 0.0, uw, uh), 0);
    let mut lines = vec![];
    if let Some(t) = r.liquid { lines.push(format!("Liquid {:.1} {}", crate::util::degrees(t), crate::util::unit())); }
    if let Some(p) = r.power { lines.push(format!("{p:.0} W")); }
    let detail = lines.join("   ");
    let y = (uh - 150.0) / 2.0;
    c.text(rc(0.0, y, uw, 24.0), "CPU", Font::Heading, 0x8A94A3, Align::Center, false);
    let t = r.cpu.map_or("--".into(), |t| format!("{:.0}°", crate::util::degrees(t)));
    c.text(rc(0.0, y + 24.0, uw, 86.0), &t, Font::Huge, 0xFFFFFF, Align::Center, false);
    if !detail.is_empty() { c.text(rc(0.0, y + 116.0, uw, 30.0), &detail, Font::Title, 0x4FD1E8, Align::Center, false); }
    c.pixels()
}

// ---- the connection ------------------------------------------------------------

/// The screen's two pipes, real or simulated.
pub trait Pipe: Send {
    fn command(&mut self, c: &[u8]) -> Result<(), String>;
    /// Packets made by `image_packets`.
    fn image(&mut self, packets: &[u8]) -> Result<(), String>;
}

struct UsbScreen { usb: crate::usb::WinUsb, image: u8, command: u8 }

impl Pipe for UsbScreen {
    fn command(&mut self, c: &[u8]) -> Result<(), String> { self.usb.write(self.command, c) }
    fn image(&mut self, packets: &[u8]) -> Result<(), String> { self.usb.write(self.image, packets) }
}

/// Opens the real screen. None when it is not plugged in.
pub fn open_usb() -> Result<Option<Box<dyn Pipe>>, String> {
    let Some(usb) = crate::usb::WinUsb::open(VENDOR, PRODUCT)? else { return Ok(None) };
    let mut pipes = usb.pipes.clone();
    pipes.sort();
    if pipes.len() < 2 { return Err(format!("Its screen has {} pipes for data, but 2 were expected.", pipes.len())); }
    log(&format!("{NAME}: screen opened, pipes 0x{:02X} and 0x{:02X}", pipes[0], pipes[1]));
    Ok(Some(Box::new(UsbScreen { usb, image: pipes[0], command: pipes[1] })))
}

/// A simulated screen that checks what it gets, for the demo and the tests.
#[derive(Clone, Default)]
pub struct SimScreen(pub Arc<Mutex<SimLog>>);

#[derive(Default)]
pub struct SimLog {
    pub commands: Vec<Vec<u8>>,
    pub pictures: usize,
    /// The last JPEG.
    pub last: Vec<u8>,
    /// Where the demo keeps the last picture, about once a second.
    pub save_to: Option<PathBuf>,
    saved: Option<Instant>,
}

impl Pipe for SimScreen {
    fn command(&mut self, c: &[u8]) -> Result<(), String> {
        if c.len() != 46 || c[..2] != [0xAA, 0x2E] { return Err("Bad command.".into()); }
        self.0.lock().unwrap().commands.push(c.to_vec());
        Ok(())
    }
    fn image(&mut self, packets: &[u8]) -> Result<(), String> {
        let jpeg = read_packets(packets)?;
        let mut s = self.0.lock().unwrap();
        if s.commands.first() != Some(&start_command()) { return Err("A picture before the start command.".into()); }
        s.pictures += 1;
        if let Some(p) = s.save_to.clone().filter(|_| s.saved.is_none_or(|t| t.elapsed() >= SECOND)) {
            s.saved = Some(Instant::now());
            let _ = std::fs::write(p, &jpeg);
        }
        s.last = jpeg;
        Ok(())
    }
}

// ---- the worker ----------------------------------------------------------------

/// What the screen shows.
#[derive(Clone, PartialEq, Debug)]
pub enum Source { Off, Picture { path: String, fill: bool, area: Option<Area> }, Web, Temperature }

pub enum Event {
    Link(Link, String),
    /// The CPU reading, once a second while the screen is connected.
    Cpu(Reading),
}

struct Wants {
    source: Source,
    turns: i32,
    brightness: i32,
    changed: bool,
    brightness_changed: bool,
    /// The newest picture of the web page, as an image file.
    page: Option<Vec<u8>>,
    liquid: Option<f64>,
    connected: bool,
    stop: bool,
    reconnect: bool,
}

type Shared = Arc<(Mutex<Wants>, Condvar)>;

/// Owns the screen on a thread of its own.
pub struct Screen { shared: Shared, thread: Option<std::thread::JoinHandle<()>> }

impl Screen {
    pub fn start(
        open: impl FnMut() -> Result<Option<Box<dyn Pipe>>, String> + Send + 'static,
        read_cpu: impl FnMut() -> Reading + Send + 'static,
        tell: impl Fn(Event) + Send + 'static,
    ) -> Screen {
        let w = Wants { source: Source::Off, turns: 0, brightness: 50, changed: false, brightness_changed: false, page: None, liquid: None, connected: false, stop: false, reconnect: false };
        let shared: Shared = Arc::new((Mutex::new(w), Condvar::new()));
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("LT360".into()).stack_size(256 * 1024).spawn(move || {
            Run { shared: s, open: Box::new(open), read_cpu: Box::new(read_cpu), tell: Box::new(tell), readings: Readings::default(), cpu: Smoother::default(), next_cpu: Instant::now(), content: Content::None, sent: None, canvas: None }.run()
        }).expect("no thread");
        Screen { shared, thread: Some(thread) }
    }

    fn want(&self, f: impl FnOnce(&mut Wants)) {
        let mut w = self.shared.0.lock().unwrap();
        f(&mut w);
        self.shared.1.notify_one();
    }

    pub fn show(&self, source: Source, turns: i32) {
        self.want(|w| if w.source != source || w.turns != turns { (w.source, w.turns, w.changed) = (source, turns, true); w.page = None; });
    }
    pub fn set_brightness(&self, b: i32) { self.want(|w| if w.brightness != b { (w.brightness, w.brightness_changed) = (b, true); }); }
    pub fn set_liquid(&self, t: Option<f64>) { self.shared.0.lock().unwrap().liquid = t; }
    /// For waking from sleep.
    pub fn reconnect(&self) { self.want(|w| w.reconnect = true); }
    pub fn pages(&self) -> Pages { Pages(self.shared.clone()) }

    pub fn stop(&mut self) {
        self.want(|w| w.stop = true);
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}

impl Drop for Screen { fn drop(&mut self) { self.stop(); } }

/// Passes pictures of the web page to the screen.
#[derive(Clone)]
pub struct Pages(Shared);

impl Pages {
    pub fn send(&self, image: &[u8]) {
        let mut w = self.0 .0.lock().unwrap();
        if w.source != Source::Web || !w.connected { return; }
        w.page = Some(image.to_vec());
        self.0 .1.notify_one();
    }
    /// True when the screen shows the web page and has taken in the last picture.
    pub fn wanted(&self) -> bool { let w = self.0 .0.lock().unwrap(); w.source == Source::Web && w.connected && w.page.is_none() }
}

/// A GIF or image, converted frame by frame when first shown.
struct Clip {
    media: MediaFile,
    fill: bool,
    /// Where the picture goes on the screen, when placed by hand.
    area: Option<Area>,
    turns: i32,
    jpegs: Vec<Option<Vec<u8>>>,
    kept: usize,
    /// When each frame ends, in milliseconds from the start of the loop.
    ends: Vec<u64>,
    start: Instant,
    shown: Option<usize>,
}

impl Clip {
    fn total(&self) -> u64 { *self.ends.last().unwrap_or(&0) }

    fn frame_at(&self, now: Instant) -> (usize, Option<Instant>) {
        let total = self.total();
        if self.ends.len() < 2 || total == 0 { return (0, None); }
        let e = (now - self.start).as_millis() as u64;
        let t = e % total;
        let i = self.ends.partition_point(|&end| end <= t).min(self.ends.len() - 1);
        (i, Some(self.start + Duration::from_millis(e - t + self.ends[i])))
    }

    fn jpeg(&mut self, i: usize) -> Result<Vec<u8>, String> {
        if let Some(j) = &self.jpegs[i] { return Ok(j.clone()); }
        let (w, h) = canvas(self.turns);
        let mut px = vec![];
        match self.area { Some(a) => self.media.render_area(i, w, h, a, &mut px), None => self.media.render_fit(i, w, h, self.fill, &mut px) }
        let j = to_jpeg(&px, self.turns)?;
        if self.kept + j.len() <= KEEP_BYTES { self.kept += j.len(); self.jpegs[i] = Some(j.clone()); }
        Ok(j)
    }
}

/// A picture that is sent again and again, and whether it is new.
struct Still { jpeg: Vec<u8>, fresh: bool }

enum Content { None, Clip(Box<Clip>), Page(Still, i32), Temperature(Still, i32, Readings) }

struct Run {
    shared: Shared,
    open: Box<dyn FnMut() -> Result<Option<Box<dyn Pipe>>, String>>,
    read_cpu: Box<dyn FnMut() -> Reading>,
    tell: Box<dyn Fn(Event)>,
    readings: Readings,
    /// Rides out a missed reading for a few seconds, as the fan curves do, so the screen doesn't flash "--".
    cpu: Smoother,
    next_cpu: Instant,
    content: Content,
    /// When the last picture went out, and whether one has since the content changed.
    sent: Option<Instant>,
    canvas: Option<Canvas>,
}

impl Run {
    fn pause(&self, d: Duration) {
        let w = self.shared.0.lock().unwrap();
        let _ = self.shared.1.wait_timeout_while(w, d, |w| !w.stop && !w.reconnect);
    }

    fn wait(&self, until: Instant) {
        let w = self.shared.0.lock().unwrap();
        let _ = self.shared.1.wait_timeout_while(w, until.saturating_duration_since(Instant::now()), |w| !w.stop && !w.reconnect && !w.changed && !w.brightness_changed && w.page.is_none());
    }

    fn connected(&self, on: bool) { self.shared.0.lock().unwrap().connected = on; }

    fn run(&mut self) {
        let mut pipe: Option<Box<dyn Pipe>> = None;
        let mut told: Option<(Link, String)> = None;
        let mut say = |run: &Run, l: Link, d: String| if told.as_ref() != Some(&(l, d.clone())) {
            if l == Link::Failed { log(&format!("{NAME}: {d}")); }
            told = Some((l, d.clone()));
            (run.tell)(Event::Link(l, d));
        };
        loop {
            {
                let mut w = self.shared.0.lock().unwrap();
                if w.stop { break; }
                if std::mem::take(&mut w.reconnect) && pipe.is_some() { pipe = None; w.connected = false; }
            }
            let Some(p) = pipe.as_mut() else {
                match (self.open)() {
                    Ok(Some(mut p)) => match self.greet(p.as_mut()) {
                        Ok(()) => { pipe = Some(p); say(self, Link::Connected, String::new()); }
                        Err(e) => { say(self, Link::Failed, e); self.pause(SEARCH); }
                    },
                    Ok(None) => { say(self, Link::NotFound, String::new()); self.pause(SEARCH); }
                    Err(e) => { say(self, Link::Failed, e); self.pause(SEARCH); }
                }
                continue;
            };
            match self.step(p.as_mut()) {
                Ok(until) => self.wait(until),
                Err(e) => {
                    say(self, Link::Failed, format!("Connection lost: {e}"));
                    pipe = None;
                    self.connected(false);
                    self.pause(Duration::from_millis(1500));
                }
            }
        }
    }

    fn greet(&mut self, p: &mut dyn Pipe) -> Result<(), String> {
        p.command(&start_command())?;
        let b = {
            let mut w = self.shared.0.lock().unwrap();
            (w.changed, w.brightness_changed, w.connected) = (true, false, true);
            w.brightness
        };
        if let Err(e) = p.command(&brightness_command(b)) { self.connected(false); return Err(e); }
        self.next_cpu = Instant::now();
        Ok(())
    }

    /// Does what is due and returns when the next thing is.
    fn step(&mut self, p: &mut dyn Pipe) -> Result<Instant, String> {
        let (changed, brightness, page, source, turns) = {
            let mut w = self.shared.0.lock().unwrap();
            self.readings.liquid = w.liquid;
            let b = std::mem::take(&mut w.brightness_changed).then_some(w.brightness);
            (std::mem::take(&mut w.changed), b, w.page.take(), w.source.clone(), w.turns)
        };
        if let Some(b) = brightness { p.command(&brightness_command(b))?; }
        let now = Instant::now();
        if now >= self.next_cpu {
            self.next_cpu = now + SECOND;
            let mut r = (self.read_cpu)();
            r.temp = self.cpu.next(r.temp);
            (self.readings.cpu, self.readings.power) = (r.temp, r.power);
            (self.tell)(Event::Cpu(r));
        }
        if changed { self.prepare(&source, turns); }
        let mut content = std::mem::replace(&mut self.content, Content::None);
        let next = self.deliver(p, &mut content, page);
        self.content = content;
        Ok(next?.unwrap_or(self.next_cpu).min(self.next_cpu))
    }

    fn prepare(&mut self, source: &Source, turns: i32) {
        self.sent = None;
        self.content = match source {
            Source::Off => Content::None,
            Source::Web => Content::Page(Still { jpeg: vec![], fresh: false }, turns),
            Source::Temperature => Content::Temperature(Still { jpeg: vec![], fresh: false }, turns, Readings::default()),
            Source::Picture { path, fill, area } => match MediaFile::open(std::path::Path::new(path)) {
                Ok(m) => {
                    let mut ends = vec![];
                    let mut t = 0;
                    for d in &m.delays { t += *d as u64 * 10; ends.push(t); }
                    log(&format!("{NAME}: showing a picture of {} frames", ends.len()));
                    Content::Clip(Box::new(Clip { jpegs: vec![None; m.frames()], media: m, fill: *fill, area: *area, turns, kept: 0, ends, start: Instant::now(), shown: None }))
                }
                Err(e) => { log(&format!("{NAME}: the picture could not be read: {e}")); Content::None }
            },
        };
    }

    /// Sends the next picture when it is due, and says when the next one is.
    fn deliver(&mut self, p: &mut dyn Pipe, content: &mut Content, page: Option<Vec<u8>>) -> Result<Option<Instant>, String> {
        let now = Instant::now();
        let gap_done = self.sent.is_none_or(|t| now >= t + FRAME_GAP);
        let repeat_at = self.sent.map_or(now, |t| t + REPEAT);
        match content {
            Content::None => Ok(None),
            Content::Clip(c) => {
                let (i, change) = c.frame_at(now);
                let new = c.shown != Some(i);
                if (new && gap_done) || now >= repeat_at {
                    let j = c.jpeg(i).map_err(|e| { log(&format!("{NAME}: {e}")); e });
                    if let Ok(j) = j { self.send(p, &j)?; c.shown = Some(i); }
                }
                let after_gap = self.sent.map_or(now, |t| t + FRAME_GAP);
                let repeat = self.sent.map_or(now, |t| t + REPEAT);
                Ok(Some(change.map_or(repeat, |t| t.max(after_gap).min(repeat))))
            }
            Content::Page(s, turns) => {
                if let Some(bytes) = page {
                    match MediaFile::from_bytes(&bytes) {
                        Ok(m) => {
                            let (w, h) = canvas(*turns);
                            let mut px = vec![];
                            // NZXT web integrations are drawn for a round screen, so the page is shown whole.
                            m.render_fit(0, w, h, false, &mut px);
                            if let Ok(j) = to_jpeg(&px, *turns) { if j != s.jpeg { (s.jpeg, s.fresh) = (j, true); } }
                        }
                        Err(e) => log(&format!("{NAME}: web page picture could not be read: {e}")),
                    }
                }
                self.still(p, s)
            }
            Content::Temperature(s, turns, drawn) => {
                if *drawn != self.readings || s.jpeg.is_empty() {
                    *drawn = self.readings;
                    let c = self.canvas.get_or_insert_with(|| Canvas::new(2.5));
                    let px = temperature_picture(c, *turns, self.readings);
                    if let Ok(j) = to_jpeg(&px, *turns) { (s.jpeg, s.fresh) = (j, true); }
                }
                self.still(p, s)
            }
        }
    }

    fn still(&mut self, p: &mut dyn Pipe, s: &mut Still) -> Result<Option<Instant>, String> {
        if s.jpeg.is_empty() { return Ok(None); }
        let now = Instant::now();
        let due = self.sent.map_or(now, |t| t + if s.fresh { FRAME_GAP } else { REPEAT });
        if now >= due { self.send(p, &s.jpeg)?; s.fresh = false; }
        Ok(Some(self.sent.map_or(now, |t| t + REPEAT)))
    }

    fn send(&mut self, p: &mut dyn Pipe, jpeg: &[u8]) -> Result<(), String> {
        let first = self.sent.is_none();
        p.image(&image_packets(jpeg))?;
        self.sent = Some(Instant::now());
        if first { log(&format!("{NAME}: on the screen, {} KB a picture", jpeg.len() / 1024)); }
        Ok(())
    }
}
