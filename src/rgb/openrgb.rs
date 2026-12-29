//! OpenRGB's own drivers for lights on USB (https://openrgb.org, GPL-2.0-or-later), by Adam Honse and the OpenRGB
//! contributors. They are in C++ and run in a program of their own, LightDrivers.exe, which is built from the folder
//! openrgb. Which devices they know is in openrgb.txt, so that program only starts once a device's lights are run
//! from here, one for each device, and ends with them. A driver that crashes takes nothing else along.

use super::Leds;
use crate::hid::Found;
use crate::util::log;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const EXE: &str = "LightDrivers.exe";
/// Most LEDs that can be set for a strip the device cannot count.
pub const MOST: usize = 300;

/// A kind of device OpenRGB has a driver for. What is None can be anything.
#[derive(Debug, PartialEq)]
pub struct Model { pub vendor: u32, pub product: Option<u32>, hid: bool, interface: Option<i32>, page: Option<u16>, usage: Option<u16>, bluetooth: Option<bool>, pub name: &'static str }

pub fn models() -> &'static [Model] {
    static MODELS: OnceLock<Vec<Model>> = OnceLock::new();
    MODELS.get_or_init(|| include_str!("openrgb.txt").lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
        let f: Vec<&'static str> = l.split('\t').collect();
        let n = |i: usize| u32::from_str_radix(f.get(i)?, 16).ok();
        const BLUETOOTH: u32 = 2;
        Some(Model { hid: f[0] == "hid", vendor: n(1)?, product: n(2), interface: n(3).map(|v| v as i32), page: n(4).map(|v| v as u16), usage: n(5).map(|v| v as u16), bluetooth: n(6).map(|b| b == BLUETOOTH), name: f.get(7)?.trim() })
    }).collect())
}

/// Devices that parts of this app look after: the Lian Li hubs and the Kraken Elite V2.
pub(super) fn ours(vendor: u32, product: u32) -> bool { matches!((vendor, product), (crate::lianli::VENDOR, 0x7750 | 0xA100..=0xA105) | (crate::usb::VENDOR, crate::usb::PRODUCT)) }

/// The driver for a HID interface.
pub fn model(f: &Found) -> Option<&'static Model> {
    if ours(f.vendor, f.product) { return None; }
    let bluetooth = f.path.to_lowercase().contains("vid&");
    models().iter().find(|m| m.hid && m.vendor == f.vendor && m.product.is_none_or(|p| p == f.product) && m.interface.is_none_or(|i| i == f.interface())
        && m.page.is_none_or(|p| p == f.usage.0) && m.usage.is_none_or(|u| u == f.usage.1) && m.bluetooth.is_none_or(|b| b == bluetooth))
}

/// The driver for a device that is not reached as HID.
pub fn usb_model(vendor: u32, product: u32) -> Option<&'static Model> {
    if ours(vendor, product) { return None; }
    models().iter().find(|m| !m.hid && m.vendor == vendor && m.product == Some(product))
}

/// OpenRGB's name for a device, from its list. None for one that is not there, or only among all of a maker's.
pub fn listed(vendor: u32, product: u32) -> Option<String> { models().iter().filter(|m| m.vendor == vendor && m.product == Some(product)).find_map(|m| m.label()) }

impl Model {
    /// OpenRGB's name, unless it stands for many kinds of devices.
    pub fn label(&self) -> Option<String> { self.product.map(|_| self.name.trim_end_matches(" controller").into()) }

    /// It sits in the PC, going by the driver's name for it.
    pub fn inside(&self) -> bool {
        let n = self.name.to_lowercase();
        ["mystic light ms_7", "mystic light common", "polychrome", "motherboard", "deskmini", "internal usb", "commander", "lighting node", "uni hub", "link system hub", "fan controller", "rgb controller", "led controller", "strimer",
            "ryujin", "ryuo", "liquid", "aio", "hydro", "h100i", "h115i", "h150i", "kraken", "hue", "smart device", "riing", "tt ", "thermaltake", "ek loop", "case", "cooler master argb", "cooler master rgb", "small argb", "gpu", "zalman", "universal screen", "nollie",
            "srgbmods", "addressable rgb", "wraith", "ls100", "ls120", "cryorig", "castor", "cpu cooler", "arctic", "drgb", "hyte"].iter().any(|w| n.contains(w))
            && !["keyboard", "mouse", "monitor", "headset", "poseidon"].iter().any(|w| n.contains(w))
    }

    /// The maker's program, which would send colors of its own.
    pub fn rival(&self) -> &'static str {
        match self.vendor {
            0x046D => "Logitech G HUB",
            0x1038 => "SteelSeries GG",
            0x1B1C => "Corsair iCUE",
            0x1532 => "Razer Synapse",
            0x0951 | 0x03F0 => "HyperX NGENUITY",
            0x2516 => "Cooler Master's software",
            0x264A => "TT RGB Plus",
            0x0B05 => "ASUS Armoury Crate",
            0x1462 | 0x0DB0 => "MSI Center",
            0x1044 | 0x0414 => "Gigabyte Control Center",
            0x1E7D | 0x10F5 => "the Roccat or Turtle Beach software",
            0x0CF2 | 0x0416 => "Lian Li L-Connect",
            0x1E71 => "NZXT CAM",
            0x3434 => "Keychron Launcher",
            0x31E3 | 0x03EB => "Wootility",
            0x26CE => "ASRock Polychrome",
            0x187C => "Alienware Command Center",
            _ => "the maker's lighting program",
        }
    }
}

/// The program with the drivers, next to the app. Nowhere else, as the app also runs as a service: in Program Files, only administrators can change it.
pub fn exe() -> Option<PathBuf> { std::env::current_exe().ok()?.parent().map(|p| p.join(EXE)).filter(|p| p.is_file()) }

/// What the program shows for vendor and product 0, a small keyboard and a strip, for tests and the demo.
pub static SIMULATED: Model = Model { vendor: 0, product: Some(0), hid: false, interface: None, page: None, usage: None, bluetooth: None, name: "Simulated Keyboard" };

/// A strip whose LEDs somebody has to count: its name, its place among the strips, and the most LEDs it takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Counted { pub name: String, pub strip: usize, pub most: usize }

/// What the program said about a device before it was ready.
#[derive(Default, Debug)]
struct Said { names: Vec<String>, strips: Vec<(String, usize)>, counted: Vec<Counted>, stores: bool, notes: Vec<String> }

impl Said {
    /// Takes a line. Some once there is no more to come.
    fn line(&mut self, l: &str) -> Option<Result<(), String>> {
        let f: Vec<&str> = l.trim_end().split('\t').collect();
        match f[0] {
            "device" => { self.names.push(f.get(1).unwrap_or(&"").to_string()); self.stores |= f.get(2) == Some(&"1"); }
            "strip" if f.len() > 3 => {
                let most: usize = f[3].parse().unwrap_or(0);
                if most > 0 { self.counted.push(Counted { name: f[1].into(), strip: self.strips.len(), most: most.min(MOST) }); }
                self.strips.push((f[1].into(), f[2].parse().unwrap_or(0)));
            }
            "log" => self.notes.push(f[1..].join(" ")),
            "ready" => return Some(Ok(())),
            "error" => return Some(Err(f.get(1).unwrap_or(&"The driver gave up.").to_string())),
            _ => {}
        }
        None
    }
}

/// The picture to send next, or the end.
#[derive(Default)]
struct Next { colors: Option<String>, ping: bool, end: bool }

/// A device's driver, running.
pub struct Driver { child: Child, next: Arc<(Mutex<Next>, Condvar)>, lines: Receiver<String>, said: Said, asked: u32, there: Box<dyn Fn() -> bool + Send> }

impl Driver {
    /// `there` tells whether the device is still plugged in, as many drivers would not notice.
    pub fn start(exe: &Path, vendor: u32, product: u32, leds: &[usize], there: Box<dyn Fn() -> bool + Send>) -> Result<Driver, String> {
        const NO_WINDOW: u32 = 0x0800_0000;
        const PATIENCE: Duration = Duration::from_secs(25);
        let sizes: Vec<String> = leds.iter().map(|n| n.to_string()).collect();
        let mut c = Command::new(exe);
        c.args(["open", &format!("{vendor:04x}"), &format!("{product:04x}")]);
        if !sizes.is_empty() { c.arg(sizes.join(",")); }
        let mut child = c.creation_flags(NO_WINDOW).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("The drivers in {EXE} could not be started: {e}"))?;
        let (mut input, output) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (tx, lines) = std::sync::mpsc::channel();
        let next: Arc<(Mutex<Next>, Condvar)> = Default::default();
        let mut d = Driver { child, next: next.clone(), lines, said: Said::default(), asked: 0, there };
        let small = || std::thread::Builder::new().stack_size(128 * 1024);
        small().name("Driver answers".into()).spawn(move || for l in BufReader::new(output).lines() { let Ok(l) = l else { break }; if tx.send(l).is_err() { break; } }).map_err(|e| e.to_string())?;
        // Pictures go out on a thread of their own: one that the device had no time for is replaced by the next.
        small().name("Driver colors".into()).spawn(move || loop {
            let (colors, ping) = {
                let mut n = next.1.wait_while(next.0.lock().unwrap(), |n| !n.end && !n.ping && n.colors.is_none()).unwrap();
                if n.end && n.colors.is_none() { return; }
                (n.colors.take(), std::mem::take(&mut n.ping))
            };
            let mut t = colors.unwrap_or_default();
            if ping { t.push_str("p\n"); }
            if input.write_all(t.as_bytes()).and_then(|_| input.flush()).is_err() { return; }
        }).map_err(|e| e.to_string())?;

        let until = Instant::now() + PATIENCE;
        loop {
            match d.lines.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(l) => match d.said.line(&l) { Some(Ok(())) => return Ok(d), Some(Err(e)) => return Err(d.failed(e)), None => {} },
                Err(RecvTimeoutError::Timeout) => return Err(d.failed("The device's driver did not get an answer in time.".into())),
                Err(RecvTimeoutError::Disconnected) => { let e = d.ended(); return Err(d.failed(e)); }
            }
        }
    }

    /// Keeps what the driver noted on the way in the log.
    fn failed(&self, e: String) -> String {
        for n in self.said.notes.iter().take(6) { log(&format!("LightDrivers: {n}")); }
        e
    }

    fn ended(&mut self) -> String {
        let code = self.child.wait().ok().and_then(|s| s.code()).unwrap_or(0);
        format!("The device's driver stopped (code {code:x}).")
    }

    fn tell(&self, set: impl FnOnce(&mut Next)) { set(&mut self.next.0.lock().unwrap()); self.next.1.notify_all(); }

    pub fn names(&self) -> &[String] { &self.said.names }
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.tell(|n| n.end = true);
        // Some drivers hand the lights back to the device first.
        let until = Instant::now() + Duration::from_millis(2500);
        while Instant::now() < until && matches!(self.child.try_wait(), Ok(None)) { std::thread::sleep(Duration::from_millis(20)); }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Leds for Driver {
    fn strips(&self) -> Vec<(String, usize)> { self.said.strips.clone() }

    fn send(&mut self, colors: &[u32]) -> Result<(), String> {
        let mut t = String::with_capacity(colors.len() * 6 + 2);
        t.push('c');
        for c in colors { for i in (0..6).rev() { t.push(char::from_digit(c >> (4 * i) & 15, 16).unwrap()); } }
        t.push('\n');
        self.tell(|n| n.colors = Some(t));
        Ok(())
    }

    fn alive(&mut self) -> Result<(), String> {
        for l in self.lines.try_iter() { if l.starts_with("ok") { self.asked = 0; } else { let _ = self.said.line(&l); } }
        if !matches!(self.child.try_wait(), Ok(None)) { return Err(self.ended()); }
        if !(self.there)() { return Err("The device is not connected.".into()); }
        // Asked every few seconds.
        const SILENT: u32 = 5;
        if self.asked >= SILENT { return Err("The device's driver no longer answers.".into()); }
        self.asked += 1;
        self.tell(|n| n.ping = true);
        Ok(())
    }

    fn about(&mut self) -> String {
        for l in self.lines.try_iter() { let _ = self.said.line(&l); }
        let mut t = format!("OpenRGB driver for {}, {} LEDs{}", self.said.names.join(" and "), self.said.strips.iter().map(|s| s.1).sum::<usize>(), if self.said.stores { ", stores each change" } else { "" });
        for n in self.said.notes.iter().take(6) { t.push_str("; "); t.push_str(n); }
        t
    }

    fn counted(&self) -> Vec<Counted> { self.said.counted.clone() }
    fn stores(&self) -> bool { self.said.stores }
}

/// Devices that did not work out are tried again after a longer and longer while, as each try starts a program.
static TRIES: Mutex<Option<HashMap<(u32, u32), (u32, Instant, String)>>> = Mutex::new(None);

pub fn open(vendor: u32, product: u32, leds: &[usize], there: Box<dyn Fn() -> bool + Send>) -> Result<Driver, String> {
    let exe = exe().ok_or_else(|| format!("{EXE} is missing. Please install the app again."))?;
    let key = (vendor, product);
    if let Some((_, until, e)) = TRIES.lock().unwrap().get_or_insert_with(HashMap::new).get(&key) { if Instant::now() < *until { return Err(e.clone()); } }
    let r = Driver::start(&exe, vendor, product, leds, there);
    let mut tries = TRIES.lock().unwrap();
    let tries = tries.get_or_insert_with(HashMap::new);
    match &r {
        Ok(d) => { tries.remove(&key); log(&format!("{vendor:04x}:{product:04x}: OpenRGB's driver for {} is running", d.names().join(" and "))); }
        Err(e) => {
            let n = tries.get(&key).map_or(0, |t| t.0) + 1;
            tries.insert(key, (n, Instant::now() + Duration::from_secs(5 << n.min(4)), e.clone()));
        }
    }
    r
}
