//! The lights of Keychron keyboards that run QMK, over their cable or their 2.4 GHz receiver. The keyboard runs its effects itself;
//! the app picks them the way VIA does, and on firmware that can, sets the color of every key.
//! Nothing is stored in the keyboard: plugged in anew, it has its own lighting again.
//! The protocol facts come from Keychron's firmware source; see README.

use crate::glow::{Info, Lamp};
use crate::hid::{ask, Found, Hid, Reports};
use crate::light::{Light, Mode, Pace};
use crate::util::*;
use std::time::{Duration, Instant};

const VENDOR: u32 = 0x3434;
/// The V1 Max with a knob, ANSI.
const V1_MAX: u32 = 0x0913;
/// The interface QMK keyboards take commands on.
const RAW: (u16, u16) = (0xFF60, 0x61);
/// Reports are 32 bytes, after the id 0 that Windows wants.
const LENGTH: usize = 33;

const SET: u8 = 0x07;
const GET: u8 = 0x08;
const RGB_MATRIX: u8 = 3;
const BRIGHTNESS: u8 = 1;
const EFFECT: u8 = 2;
const SPEED: u8 = 3;
const COLOR: u8 = 4;
const REFUSED: u8 = 0xFF;

const FEATURES: u8 = 0xA2;
const KEY_COLORS: u8 = 0xA8;
const LED_COUNT: u8 = 5;
const SET_STYLE: u8 = 8;
const SET_COLORS: u8 = 10;
const PER_KEY: u8 = 23;
const BREATHING: u8 = 2;
const PROTOCOL: u8 = 0x01;

/// The receiver, and what it answers itself: the keyboard it is linked to, and its firmware.
const RECEIVER: u32 = 0xD030;
const LINKED: u8 = 0xB2;
const RECEIVER_FIRMWARE: u8 = 0xB3;
/// A sleeping keyboard takes a moment.
const PATIENCE: u64 = 1500;

/// Over the receiver every message costs battery, so the keyboard is seldom asked whether it is still there.
const WIRELESS_CHECK: Duration = Duration::from_secs(60);
/// And colors the app changes itself change this often.
const WIRELESS_FRAME: f64 = 1.0;
/// Keys in one report.
const PER_REPORT: usize = 9;

/// The keys of a V1 Max with a knob, ANSI, in the order of their LEDs: left edge, top and width, in keys.
pub const KEYS: [(f32, f32, f32); 81] = {
    let mut k = [(0.0, 0.0, 1.0); 81];
    const fn row(k: &mut [(f32, f32, f32); 81], mut at: usize, y: f32, keys: &[(f32, f32)]) {
        let mut i = 0;
        while i < keys.len() { k[at] = (keys[i].0, y, keys[i].1); at += 1; i += 1; }
    }
    row(&mut k, 0, 0.0, &[(0.0, 1.0), (1.25, 1.0), (2.25, 1.0), (3.25, 1.0), (4.25, 1.0), (5.5, 1.0), (6.5, 1.0), (7.5, 1.0), (8.5, 1.0), (9.75, 1.0), (10.75, 1.0), (11.75, 1.0), (12.75, 1.0), (14.0, 1.0)]);
    row(&mut k, 14, 1.25, &[(0.0, 1.0), (1.0, 1.0), (2.0, 1.0), (3.0, 1.0), (4.0, 1.0), (5.0, 1.0), (6.0, 1.0), (7.0, 1.0), (8.0, 1.0), (9.0, 1.0), (10.0, 1.0), (11.0, 1.0), (12.0, 1.0), (13.0, 2.0), (15.25, 1.0)]);
    row(&mut k, 29, 2.25, &[(0.0, 1.5), (1.5, 1.0), (2.5, 1.0), (3.5, 1.0), (4.5, 1.0), (5.5, 1.0), (6.5, 1.0), (7.5, 1.0), (8.5, 1.0), (9.5, 1.0), (10.5, 1.0), (11.5, 1.0), (12.5, 1.0), (13.5, 1.5), (15.25, 1.0)]);
    row(&mut k, 44, 3.25, &[(0.0, 1.75), (1.75, 1.0), (2.75, 1.0), (3.75, 1.0), (4.75, 1.0), (5.75, 1.0), (6.75, 1.0), (7.75, 1.0), (8.75, 1.0), (9.75, 1.0), (10.75, 1.0), (11.75, 1.0), (12.75, 2.25), (15.25, 1.0)]);
    row(&mut k, 58, 4.25, &[(0.0, 2.25), (2.25, 1.0), (3.25, 1.0), (4.25, 1.0), (5.25, 1.0), (6.25, 1.0), (7.25, 1.0), (8.25, 1.0), (9.25, 1.0), (10.25, 1.0), (11.25, 1.0), (12.25, 1.75), (14.25, 1.0)]);
    row(&mut k, 71, 5.25, &[(0.0, 1.25), (1.25, 1.25), (2.5, 1.25), (3.75, 6.25), (10.0, 1.0), (11.0, 1.0), (12.0, 1.0), (13.25, 1.0), (14.25, 1.0), (15.25, 1.0)]);
    k
};
/// The size of the board, in keys.
pub const BOARD: (f32, f32) = (16.25, 6.25);

/// The middle of each key, from 0 to 1 across the board and down it.
pub fn middles() -> Vec<(f32, f32)> { KEYS.iter().map(|&(x, y, w)| ((x + w / 2.0) / BOARD.0, (y + 0.5) / BOARD.1)).collect() }

/// As the settings name it.
pub const ID: &str = "keychron";

/// The effects the keyboard runs by itself, besides the simple ones.
pub const MODES: [Mode; 14] = [Mode::Cycle, Mode::Chevron, Mode::OutIn, Mode::Pinwheel, Mode::Spiral, Mode::Beacon, Mode::Raindrops, Mode::PixelRain, Mode::DigitalRain,
    Mode::Heatmap, Mode::Reactive, Mode::ReactiveWide, Mode::Splash, Mode::SolidSplash];

/// The keyboard's number for an effect it runs itself. All of Keychron's QMK keyboards with RGB use the same ones.
fn code(m: Mode) -> Option<u8> {
    use Mode::*;
    Some(match m {
        Off => 0, Solid => 1, Cycle => 4, Rainbow => 5, Chevron => 7, OutIn => 8, Pinwheel => 10, Spiral => 11, Beacon => 13, Raindrops => 14, PixelRain => 15,
        Heatmap => 16, DigitalRain => 17, Reactive => 18, ReactiveWide => 19, Splash => 21, SolidSplash => 22,
        _ => return None,
    })
}

fn interfaces() -> Vec<Found> { let mut v = crate::hid::find(VENDOR); v.retain(|f| f.usage == RAW); v }

fn full_name(n: &str) -> String { if n.is_empty() { "Keychron Keyboard".into() } else if n.to_lowercase().starts_with("keychron") { n.into() } else { format!("Keychron {n}") } }

/// The name of the connected keyboard, or of its receiver.
pub fn plugged() -> Option<String> { interfaces().first().map(|f| full_name(&f.name)) }

/// All Keychron devices Windows sees, for the diagnostic report.
pub fn products() -> Vec<String> {
    let mut v: Vec<String> = crate::hid::find(VENDOR).iter().map(|f| format!("3434:{:04x} ({:04X}/{:X})", f.product, f.usage.0, f.usage.1)).collect();
    v.sort();
    v.dedup();
    v
}

/// What the receiver last said, for the diagnostic report.
static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
pub fn last() -> String { LAST.lock().unwrap().clone() }

/// Opens the first keyboard that answers. None when there is none.
pub fn open() -> Result<Option<Box<dyn Lamp>>, String> {
    let mut problem = None;
    for f in interfaces() {
        match Hid::open(&f.path).and_then(|h| Keyboard::new(Box::new(h), full_name(&f.name), f.product)) {
            Ok(k) => return Ok(Some(Box::new(k))),
            Err(e) => problem = Some(e),
        }
    }
    problem.map_or(Ok(None), Err)
}

/// A color as the keyboard takes it: hue, saturation and value, each 0 to 255.
pub fn hsv(c: u32) -> [u8; 3] {
    let [r, g, b] = [16, 8, 0].map(|s| (c >> s & 255) as f64);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    if d == 0.0 { return [0, 0, hi as u8]; }
    let h = if hi == r { (g - b) / d } else if hi == g { 2.0 + (b - r) / d } else { 4.0 + (r - g) / d };
    [((h / 6.0).rem_euclid(1.0) * 255.0).round() as u8, (d / hi * 255.0).round() as u8, hi as u8]
}

/// What the keyboard was last told, so only changes are sent.
#[derive(Default, Clone, PartialEq)]
struct Told { effect: Option<u8>, color: Option<[u8; 2]>, brightness: Option<u8>, speed: Option<u8>, keys: Vec<[u8; 2]> }

pub struct Keyboard { pipe: Box<dyn Reports>, name: String, leds: usize, told: Told, per_key: bool,
    /// Reached through the receiver.
    wireless: bool,
    /// It did not answer lately: asleep, switched off or out of reach. It may have forgotten its lights.
    silent: bool,
    wanted: Told,
    checked: Instant,
    drawn: Option<(Light, f64)>,
}

impl Keyboard {
    pub fn new(pipe: Box<dyn Reports>, name: String, product: u32) -> Result<Keyboard, String> {
        let mut k = Keyboard { pipe, name, leds: 0, told: Told::default(), per_key: false, wireless: false, silent: false, wanted: Told::default(), checked: Instant::now(), drawn: None };
        let mut trouble = "The keyboard did not answer.";
        let mut about = String::new();
        if product == RECEIVER {
            let firmware = k.ask(&[RECEIVER_FIRMWARE])?.map_or("unknown".into(), |a| a[1..].iter().take_while(|c| (32..127).contains(*c)).map(|&c| c as char).collect::<String>());
            let link = k.ask(&[LINKED])?;
            let (keyboard, linked) = link.map_or((0, false), |a| (u16::from_le_bytes([a[4], a[5]]), a[6] != 0));
            about = format!("Receiver firmware {firmware}, keyboard 3434:{keyboard:04x}, linked: {}", if linked { "yes" } else { "no" });
            trouble = if linked { "The receiver has the keyboard, but the keyboard does not take light commands through it. Its firmware leaves that out; use the cable, or firmware that has it." }
                else { "The receiver has no keyboard. Set the keyboard's switch to 2.4G, press a key, and pair it again if that does not help (hold Fn and 4 for 4 seconds)." };
            *LAST.lock().unwrap() = about.clone();
        }
        // Through a receiver the keyboard adds its own vendor and product, as Windows only sees the receiver's.
        let mut hello = k.ask(&[PROTOCOL])?;
        if hello.is_none() && product == RECEIVER { hello = k.ask(&[PROTOCOL])?; }
        let hello = hello.ok_or(trouble)?;
        if !about.is_empty() { *LAST.lock().unwrap() = format!("{about}, takes light commands"); }
        let own = |i: usize| (hello[i] as u32) << 8 | hello[i + 1] as u32;
        k.wireless = own(3) == VENDOR;
        let product = if k.wireless { own(5) } else { product };
        if k.wireless { k.name = if product == V1_MAX { "Keychron V1 Max (2.4 GHz)".into() } else { "Keychron Keyboard (2.4 GHz)".into() }; }
        let now = k.ask(&[GET, RGB_MATRIX, EFFECT])?;
        if now.is_none() { return Err("This keyboard's firmware does not let apps set its lights. Updating it at launcher.keychron.com may help.".into()); }
        // Bit 7 of the first byte: a color for each key.
        let features = k.ask(&[FEATURES])?.map_or([0; 2], |a| [a[2], a[3]]);
        if features[0] & 0x80 != 0 { k.leds = k.ask(&[KEY_COLORS, LED_COUNT])?.filter(|a| a[2] == 0).map_or(0, |a| a[3] as usize); }
        // Painting needs the place of every key, which is known for this one layout.
        k.per_key = product == V1_MAX && k.leds == KEYS.len();
        log(&format!("Keychron ready: {} (3434:{product:04x}), {} LEDs, features {features:02X?}, effect now {}", k.name, k.leds, now.map_or(0, |a| a[3])));
        Ok(k)
    }

    /// Sends a command and waits for the keyboard's answer, without the report's id. None when it refuses or does not answer.
    fn ask(&mut self, command: &[u8]) -> Result<Option<Vec<u8>>, String> {
        if self.wireless && self.silent && command[0] != PROTOCOL { return Ok(None); }
        let mut r = [0u8; LENGTH];
        r[1..1 + command.len()].copy_from_slice(command);
        // Lighting commands are answered with their first bytes repeated.
        let same = command.len().min(2);
        let head = command[..same].to_vec();
        let a = ask(&mut *self.pipe, &r, PATIENCE, |a| a.len() == LENGTH && (a[1..1 + same] == head[..] || (a[1] == REFUSED && a[2..1 + same] == head[1..])))
            .map_err(|e| format!("The keyboard: {e}"))?;
        self.silent = a.is_none();
        Ok(a.filter(|a| a[1] != REFUSED).map(|a| a[1..].to_vec()))
    }

    fn set(&mut self, what: u8, v: &[u8]) -> Result<(), String> {
        let mut c = vec![SET, RGB_MATRIX, what];
        c.extend(v);
        // An answer that is lost is no reason to stop: the next change tries again.
        if self.ask(&c)?.is_none() && !self.wireless { log("The keyboard did not confirm a light command"); }
        Ok(())
    }

    /// Over the receiver the keyboard breathes by itself, as sending it every step would drain its battery.
    fn code(&self, m: Mode) -> Option<u8> { if self.wireless && m == Mode::Breathing { Some(BREATHING) } else { code(m) } }

    fn tell(&mut self, t: Told) -> Result<(), String> {
        if !t.keys.is_empty() && t.keys != self.told.keys {
            if self.told.keys.is_empty() { self.ask(&[KEY_COLORS, SET_STYLE, 0])?; }
            for (i, part) in t.keys.chunks(PER_REPORT).enumerate() {
                let from = i * PER_REPORT;
                if self.told.keys.get(from..from + part.len()) == Some(part) { continue; }
                let mut c = vec![KEY_COLORS, SET_COLORS, from as u8, part.len() as u8];
                c.extend(part.iter().flat_map(|k| [k[0], k[1], 255]));
                self.ask(&c)?;
            }
            self.told.keys = t.keys.clone();
        }
        // The effect goes last, so it starts with its own color, speed and brightness.
        if let Some(v) = t.color.filter(|_| t.color != self.told.color) { self.set(COLOR, &v)?; self.told.color = t.color; }
        if let Some(v) = t.speed.filter(|_| t.speed != self.told.speed) { self.set(SPEED, &[v])?; self.told.speed = t.speed; }
        if let Some(v) = t.brightness.filter(|_| t.brightness != self.told.brightness) { self.set(BRIGHTNESS, &[v])?; self.told.brightness = t.brightness; }
        if let Some(v) = t.effect.filter(|_| t.effect != self.told.effect) { self.set(EFFECT, &[v])?; self.told.effect = t.effect; }
        Ok(())
    }
}

impl Lamp for Keyboard {
    fn info(&self) -> Info { Info { name: self.name.clone(), leds: self.leds, paint: self.per_key, strips: vec![], counted: vec![], still: false } }

    fn show(&mut self, l: &Light, seconds: f64, temp: Option<f64>, testing: bool) -> Result<(), String> {
        if self.wireless && !testing && self.moves(l) {
            if self.drawn.as_ref().is_some_and(|(old, at)| old == l && (0.0..WIRELESS_FRAME).contains(&(seconds - at))) { return Ok(()); }
            self.drawn = Some((l.clone(), seconds));
        } else { self.drawn = None; }
        let percent = |p: i32| (p.clamp(0, 100) * 255 / 100) as u8;
        let speed = match l.pace { Pace::Slowest => 30, Pace::Slow => 75, Pace::Normal => 127, Pace::Fast => 185, Pace::Fastest => 245 };
        let t = if testing { Told { effect: Some(1), color: Some([0, 0]), brightness: Some(255), ..Default::default() } }
            else if l.mode == Mode::Off { Told { effect: Some(0), ..Default::default() } }
            else if l.mode == Mode::Paint && self.per_key {
                // The keyboard has one brightness for all keys, so a key cannot be dark by itself: it is white.
                let keys = Light { brightness: 100, ..l.clone() }.keys(&middles(), 0.0, None).into_iter().map(|c| { let [h, s, _] = hsv(c); [h, s] }).collect();
                Told { effect: Some(PER_KEY), brightness: Some(percent(l.brightness)), speed: Some(speed), keys, ..Default::default() }
            } else if let Some(c) = self.code(l.mode).filter(|&c| c > 1) {
                let [h, s, v] = hsv(l.color_at(0));
                // Effects that bring their own colors take the saturation from here.
                let own = l.uses_colors();
                Told { effect: Some(c), color: Some(if own { [h, s] } else { [0, 255] }), brightness: Some((percent(l.brightness) as u32 * if own { v as u32 } else { 255 } / 255) as u8), speed: Some(speed), ..Default::default() }
            } else {
                // One color all over, which the app changes: solid, breathing, fade and temperature.
                let whole = if l.mode == Mode::Paint { Light { mode: Mode::Solid, colors: vec![l.color_at(0)], ..l.clone() } } else { l.clone() };
                let [h, s, v] = hsv(whole.whole(seconds, temp));
                Told { effect: Some(1), color: Some([h, s]), brightness: Some(v), ..Default::default() }
            };
        self.wanted = t.clone();
        self.tell(t)
    }

    /// Only what the app draws needs one picture after another.
    fn moves(&self, l: &Light) -> bool { matches!(l.mode, Mode::Breathing | Mode::Fade) && self.code(l.mode).is_none() }

    /// Asking changes nothing, so keys that adjust the lights keep working.
    fn alive(&mut self) -> Result<(), String> {
        if !self.wireless { return self.ask(&[PROTOCOL]).map(|_| ()); }
        if !self.silent && self.checked.elapsed() < WIRELESS_CHECK {
            // Fails when the receiver is gone, without a message to the keyboard.
            return self.pipe.read(1).map(|_| ()).map_err(|e| format!("The keyboard: {e}"));
        }
        self.checked = Instant::now();
        let was = self.silent;
        if self.ask(&[PROTOCOL])?.is_some() && was {
            self.told = Told::default();
            self.tell(self.wanted.clone())?;
        }
        Ok(())
    }
}

// ---- the simulated keyboard, for tests and demo mode --------------------------

#[derive(Clone, Default)]
pub struct SimKeys { pub state: std::sync::Arc<std::sync::Mutex<SimKeysState>> }

#[derive(Default)]
pub struct SimKeysState {
    pub sent: Vec<Vec<u8>>,
    answers: std::collections::VecDeque<Vec<u8>>,
    /// Brightness, effect, speed, hue and saturation, as VIA numbers them.
    pub rgb: [u8; 5],
    pub keys: Vec<[u8; 3]>,
    /// Firmware from before colors for each key.
    pub old: bool,
    pub gone: bool,
    /// Behind a receiver, and out of its reach.
    pub wireless: bool,
    pub asleep: bool,
    /// Behind a receiver, with firmware that takes no commands through it.
    pub deaf: bool,
}

impl Reports for SimKeys {
    fn write(&mut self, r: &[u8]) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        if s.gone { return Err("The device is not connected. (1167)".into()); }
        if r.len() != LENGTH || r[0] != 0 { return Err("The parameter is incorrect. (87)".into()); }
        s.sent.push(r[1..].to_vec());
        if s.wireless && r[1] == LINKED {
            let mut a = vec![0u8; LENGTH];
            a[1..8].copy_from_slice(&[LINKED, 1, 0x34, 0x34, 0x13, 0x09, !s.asleep as u8]);
            s.answers.push_back(a);
            return Ok(());
        }
        if s.asleep || s.deaf { return Ok(()); }
        s.keys.resize(KEYS.len(), [0; 3]);
        let mut a = r.to_vec();
        let d = &mut a[1..];
        match (d[0], d[1]) {
            (PROTOCOL, _) => { d[2] = 12; if s.wireless { d[3..7].copy_from_slice(&[0x34, 0x34, 0x09, 0x13]); } }
            (SET, RGB_MATRIX) => match d[2] { COLOR => { s.rgb[3] = d[3]; s.rgb[4] = d[4]; } v @ 1..=3 => s.rgb[v as usize - 1] = d[3], _ => {} },
            (GET, RGB_MATRIX) => if let v @ 1..=3 = d[2] { d[3] = s.rgb[v as usize - 1]; },
            (FEATURES, _) if !s.old => { d[1] = 0; d[2] = 0x87; d[3] = 3; }
            (KEY_COLORS, LED_COUNT) if !s.old => { d[2] = 0; d[3] = KEYS.len() as u8; }
            (KEY_COLORS, SET_STYLE) if !s.old => d[2] = 0,
            (KEY_COLORS, SET_COLORS) if !s.old => {
                let (from, n) = (d[2] as usize, d[3] as usize);
                if n > PER_REPORT || from + n > KEYS.len() { d[2] = 1; } else {
                    for i in 0..n { s.keys[from + i] = [d[4 + 3 * i], d[5 + 3 * i], d[6 + 3 * i]]; }
                    d[2] = 0;
                }
            }
            _ => d[0] = REFUSED,
        }
        s.answers.push_back(a);
        Ok(())
    }

    fn read(&mut self, _: u32) -> Result<Option<Vec<u8>>, String> {
        let mut s = self.state.lock().unwrap();
        if s.gone { return Err("The device is not connected. (1167)".into()); }
        Ok(s.answers.pop_front())
    }
    fn flush(&mut self) { self.state.lock().unwrap().answers.clear(); }
}
