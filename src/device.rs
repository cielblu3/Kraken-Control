//! NZXT Kraken Elite V2 (sold as Kraken Elite 2024, USB 1e71:3012), and the pump and fans of others that speak the same way.
//! The protocol facts come from the liquidctl, OpenKraken and sanshoku projects; see README.

use crate::curve::{self, Channel, Point};
use crate::devices::{About, Cooler, Screen, Trust};
use crate::light::Zone;
use crate::util::log;
use std::io::Read;
use std::time::{Duration, Instant};

pub const LCD_SIZE: usize = 640;
pub const ABOUT: About = About {
    name: "NZXT Kraken Elite V2", short: "Kraken Elite V2", family: "Kraken",
    screen: Some(Screen { width: LCD_SIZE, height: LCD_SIZE, round: true }), pump: true, fans: true, keeps: true, trust: Trust::Confirmed,
};

/// A cooler that takes these commands.
#[derive(Debug)]
pub struct Model {
    pub product: u32,
    pub about: About,
    /// Its speed commands name the channel once more. The first ones have zeros there.
    newer: bool,
    /// It answers when it is asked for its state. The X53 family only sends it now and then.
    answers: bool,
}
pub static ELITE_V2: Model = Model { product: crate::usb::PRODUCT, about: ABOUT, newer: true, answers: true };
const fn other(product: u32, name: &'static str, short: &'static str, fans: bool, newer: bool, answers: bool) -> Model {
    Model { product, about: About { name, short, family: "Kraken", screen: None, pump: true, fans, keeps: true, trust: Trust::Untested }, newer, answers }
}
/// Without their screens and lights: those need testing on the coolers themselves.
static OTHERS: [Model; 6] = [
    other(0x2007, "NZXT Kraken X53 / X63 / X73", "Kraken X3", false, false, false), other(0x2014, "NZXT Kraken X53 / X63 / X73 RGB", "Kraken X3 RGB", false, false, false),
    other(0x3008, "NZXT Kraken Z53 / Z63 / Z73", "Kraken Z3", true, false, true), other(0x300E, "NZXT Kraken 2023", "Kraken 2023", true, true, true),
    other(0x300C, "NZXT Kraken Elite 2023", "Kraken Elite", true, true, true), other(0x3014, "NZXT Kraken Plus 2024", "Kraken Plus", true, true, true),
];
pub fn model(product: u32) -> Option<&'static Model> { OTHERS.iter().chain([&ELITE_V2]).find(|m| m.product == product) }
/// LCD memory in 1 KiB units.
pub const LCD_UNITS: usize = 24320;

const CHUNK: usize = 2 * 1024 * 1024;
const BUCKETS: u8 = 16;
/// Largest live frame accepted. A frame of nothing but single pixels is about 1.2 MB.
pub const STREAM_LIMIT: usize = 640 * 640 * 3 + 9;
const MAGIC: [u8; 12] = [0x12, 0xFA, 0x01, 0xE8, 0xAB, 0xCD, 0xEF, 0x98, 0x76, 0x54, 0x32, 0x10];

/// The first 64 bytes of a received report, id included.
pub type Report = [u8; 64];

/// The connection to a cooler, real or simulated.
pub trait Pipe: Send {
    fn write(&mut self, command: &[u8]) -> Result<(), String>;
    /// One report, or None when none arrived in time.
    fn read(&mut self, ms: u32) -> Result<Option<Report>, String>;
    fn flush(&mut self);
    /// Why pictures cannot be sent, if so.
    fn screen_problem(&self) -> Option<String>;
    fn send_bulk(&mut self, data: &[u8]) -> Result<(), String>;
}

#[derive(Clone, Copy, PartialEq, Debug)]
/// Stats are the CPU and GPU temperatures, drawn by this program and sent live.
pub enum LcdKind { None, Temperature, Static, Gif, Web, Stats }

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Status { pub liquid: f64, pub pump_rpm: i32, pub pump_duty: i32, pub fan_rpm: i32, pub fan_duty: i32 }

#[derive(Debug)]
pub enum Error {
    /// The connection failed.
    Link(String),
    /// Only the screen refused something. Cooling control still works.
    Screen(String),
}

impl From<String> for Error { fn from(s: String) -> Self { Error::Link(s) } }
fn screen<T>(s: &str) -> Result<T, Error> { Err(Error::Screen(s.into())) }

pub struct Device {
    model: &'static Model,
    pipe: Box<dyn Pipe>,
    pub firmware: String,
    pub brightness: i32,
    pub orientation: i32,
    /// LEDs of each ring of lights: the pump ring, and every fan by itself.
    rings: [Vec<usize>; 2],
    old_lights: bool,
    lights_checked: bool,
    /// How long the cooler took to confirm the last light command.
    pub light_answer: Duration,
    /// Pauses before repeating the "show this" command after a GIF upload.
    pub switch_pauses: Vec<u64>,
}

impl Device {
    pub fn new(pipe: Box<dyn Pipe>) -> Result<Device, String> { Self::of(pipe, &ELITE_V2) }

    pub fn of(pipe: Box<dyn Pipe>, model: &'static Model) -> Result<Device, String> {
        let mut d = Device {
            model, pipe, firmware: String::new(), brightness: 0, orientation: 0, rings: [vec![], vec![]],
            old_lights: false, lights_checked: false, light_answer: Duration::ZERO, switch_pauses: vec![1000, 1500],
        };
        d.send(&[0x70, 0x02, 0x01, 0xB8, 0x01])?; // status interval: 0.5 s
        d.send(&[0x70, 0x01])?;
        let fw = d.require("firmware", &[0x10, 0x01])?;
        d.firmware = format!("{}.{}.{}", fw[0x11], fw[0x12], fw[0x13]);
        if model.about.screen.is_none() {
            log(&format!("Cooler ready: {}, firmware {}", model.about.name, d.firmware));
            return Ok(d);
        }
        let lcd = d.require("screen info", &[0x30, 0x01])?;
        d.brightness = lcd[0x18] as i32;
        d.orientation = (lcd[0x1A] & 3) as i32;
        d.read_lights()?;
        log(&format!("Cooler ready: firmware {}, brightness {}, rotation {}", d.firmware, d.brightness, d.orientation * 90));
        Ok(d)
    }

    pub fn screen_available(&self) -> bool { self.pipe.screen_problem().is_none() }

    // ---- messaging -------------------------------------------------------

    fn send(&mut self, command: &[u8]) -> Result<(), String> {
        let mut r = [0u8; 512];
        r[..command.len()].copy_from_slice(command);
        self.pipe.write(&r[..command.len().max(64)])
    }

    fn wait(&mut self, ms: u64, wanted: impl Fn(&Report) -> bool) -> Result<Option<Report>, String> {
        let until = Instant::now() + Duration::from_millis(ms);
        loop {
            let left = until.saturating_duration_since(Instant::now()).as_millis() as u32;
            if left == 0 { return Ok(None); }
            match self.pipe.read(left)? {
                None => return Ok(None),
                Some(r) if wanted(&r) => return Ok(Some(r)),
                _ => {}
            }
        }
    }

    /// Sends a command and returns the matching reply, if any. Replies use the command byte
    /// plus one; unrelated status reports are skipped.
    fn ask(&mut self, command: &[u8]) -> Result<Option<Report>, String> {
        self.pipe.flush();
        self.send(command)?;
        let (a, b) = (command[0] + 1, command[1]);
        let r = self.wait(1000, |r| r[0] == a && r[1] == b)?;
        if r.is_none() { log(&format!("No answer to command {:02X} {:02X}", command[0], command[1])); }
        Ok(r)
    }

    fn require(&mut self, what: &str, command: &[u8]) -> Result<Report, String> {
        for _ in 0..3 { if let Some(r) = self.ask(command)? { return Ok(r); } }
        Err(format!("The cooler did not answer ({what})."))
    }

    pub fn status(&mut self) -> Result<Status, String> {
        let m = if self.model.answers { self.require("status", &[0x74, 0x01])? } else {
            self.pipe.flush();
            self.wait(3000, |r| r[0] == 0x75)?.ok_or("The cooler does not report its state.")?
        };
        if m[15] == 0xFF && m[16] == 0xFF { return Err("The cooler reports an invalid temperature.".into()); }
        Ok(Status {
            liquid: m[15] as f64 + m[16] as f64 / 10.0,
            pump_rpm: u16::from_le_bytes([m[17], m[18]]) as i32,
            pump_duty: m[19] as i32,
            ..if self.model.about.fans { Status {
            fan_rpm: u16::from_le_bytes([m[23], m[24]]) as i32,
            fan_duty: m[25] as i32,
            ..Default::default() } } else { Status::default() }
        })
    }

    /// Stores a duty for each liquid temperature from 20 to 59 °C in the cooler, which then
    /// follows it by itself, also when this program is closed.
    pub fn set_curve(&mut self, ch: Channel, points: &[Point]) -> Result<(), String> {
        let i = ch as u8;
        if ch == Channel::Fan && !self.model.about.fans { return Ok(()); }
        let mut c = if self.model.newer { vec![0x72, i + 1, 1, i] } else { vec![0x72, i + 1, 0, 0] };
        c.extend((curve::MIN_TEMP as i32..=curve::CRITICAL as i32).map(|t| curve::duty_at(points, t as f64, ch.min_duty(), curve::CRITICAL) as u8));
        self.send(&c)
    }

    // ---- lights ----------------------------------------------------------

    pub fn rings(&self, z: Zone) -> &[usize] { &self.rings[z as usize - 1] }
    pub fn leds(&self, z: Zone) -> usize { self.rings(z).iter().sum() }

    fn read_lights(&mut self) -> Result<(), String> {
        let Some(r) = self.ask(&[0x20, 0x03])? else { return Ok(()) }; // the rest works without lights
        self.rings = [rings_of(&r, 0), rings_of(&r, 1)];
        log(&format!("Lights: accessories {:02X?}, ring {:?} LEDs, fans {:?} LEDs", &r[14..27], self.rings[0], self.rings[1]));
        Ok(())
    }

    /// True once the newer light commands are known to work: they confirm each picture.
    pub fn confirms_lights(&self) -> bool { self.lights_checked && !self.old_lights }

    /// Sets every LED of a zone, at most 40.
    /// The cooler draws a live picture over a stored one, and shows the stored one again whenever
    /// the screen changes. So colors that should last are also stored, which takes about 0.4 s.
    /// All LEDs go in one report: split over two, some keep an old color.
    /// Returns false when the cooler did not confirm the live picture in time (it was busy).
    pub fn set_lights(&mut self, zone: Zone, colors: &[u32], store: bool) -> Result<bool, String> {
        let ch = zone as u8; // channel number and mask are the same for two channels
        let mut confirmed = true;
        if !self.old_lights {
            let r = self.light_command(500, &with_colors([0x26, 0x14, ch, ch], colors));
            // Windows refuses commands the firmware does not declare.
            let ok = match r { Err(e) if self.lights_checked => return Err(e), r => r.unwrap_or(false) };
            confirmed = ok;
            if !self.lights_checked {
                self.lights_checked = true;
                self.old_lights = !ok;
                log(if ok { "Lights: live commands accepted" } else { "Lights: live commands not answered, using the older ones" });
            }
        }
        if self.old_lights {
            self.send(&with_colors([0x22, 0x10, ch, 0], colors))?;
            self.send(&[0x22, 0xA0, ch, 0, 1, 0, 0, 0x28, 0, 0, 0x80, 0, 0x32, 0, 0, 1])?; // show
            return Ok(true);
        }
        if store {
            let stored = self.light_command(1000, &with_colors([0x26, 0x04, ch, 0], colors))?
                && self.light_command(1000, &[0x26, 0x06, ch, 0, 1, 0, 0, colors.len() as u8, 0, 0, 0x80, 0, 0x32, 0, 0, 1])?;
            if !stored { log(&format!("Lights: colors of zone {ch} were not stored")); }
        }
        Ok(confirmed)
    }

    /// Sends a light command and waits until the cooler confirms it; it drops pictures sent faster.
    /// The confirmation also holds the serial number, so it must not be logged.
    fn light_command(&mut self, ms: u64, command: &[u8]) -> Result<bool, String> {
        self.pipe.flush();
        self.send(command)?;
        let (a, b) = (command[0], command[1]);
        let sent = Instant::now();
        let r = self.wait(ms, |r| r[0] == 0xFF && r[1] == 1 && r[14] == a && r[15] == b)?.is_some();
        if r { self.light_answer = sent.elapsed(); }
        Ok(r)
    }

    // ---- screen ----------------------------------------------------------

    pub fn set_screen(&mut self, brightness: i32, orientation: i32) -> Result<(), String> {
        if self.model.about.screen.is_none() { return Ok(()); }
        self.brightness = brightness.clamp(0, 100);
        self.orientation = orientation & 3;
        self.send(&[0x30, 0x02, 0x01, self.brightness as u8, 0, 0, 1, self.orientation as u8])
    }

    /// Shows the cooler's built-in liquid temperature screen.
    pub fn show_temperature(&mut self) -> Result<(), Error> {
        if self.model.about.screen.is_none() { return screen("The screen of this cooler is not run from here yet."); }
        if self.switch(2)? { Ok(()) } else { screen("The screen did not switch to the temperature view.") }
    }

    /// Sends a picture: raw RGBX pixels for Static, a GIF file for Gif.
    pub fn show_media(&mut self, kind: LcdKind, data: &mut dyn Read, len: usize, progress: &mut dyn FnMut(f64)) -> Result<(), Error> {
        if let Some(e) = self.pipe.screen_problem() { return screen(&format!("The screen's data connection could not be opened. {e}")); }
        let units = (MAGIC.len() + 8 + len).div_ceil(1024);
        if units > LCD_UNITS { return screen("The image is too large for the screen's memory."); }

        // Free everything first. The bucket on display cannot be deleted, so move to the
        // temperature view; it stays visible until the upload is done.
        self.switch(2)?;
        for b in 0..BUCKETS {
            if self.delete(b)? || self.delete(b)? { continue; }
            log(&format!("LCD slot {b} was not freed"));
            if b == 0 { return screen("The screen's memory could not be cleared. Close NZXT CAM and try again."); }
        }

        self.ask(&[0x36, 0x03])?;
        let r = self.ask(&[0x32, 0x01, 0, 1, 0, 0, units as u8, (units >> 8) as u8, 1])?;
        if r.is_none_or(|r| r[14] != 1) { return screen("The screen refused to reserve memory for the image."); }
        self.ask(&[0x36, 0x01, 0])?;

        let mut header = MAGIC.to_vec();
        header.extend([if kind == LcdKind::Gif { 1 } else { 2 }, 0, 0, 0]);
        header.extend((len as u32).to_le_bytes());
        let mut sent = self.pipe.send_bulk(&header);
        let mut buf = vec![0u8; CHUNK.min(len)];
        let mut at = 0;
        while sent.is_ok() && at < len {
            let n = CHUNK.min(len - at);
            sent = data.read_exact(&mut buf[..n]).map_err(|e| e.to_string()).and_then(|_| self.pipe.send_bulk(&buf[..n]));
            at += n;
            progress(at as f64 / len as f64);
        }
        drop(buf);
        if let Err(e) = sent { return screen(&format!("Sending the image to the screen failed: {e}")); }
        self.ask(&[0x36, 0x02])?;

        let mut shown = self.switch(4)?;
        if kind == LcdKind::Gif {
            // Right after a large GIF the firmware acknowledges the switch without
            // acting on it, so it has to be repeated once the GIF has been taken in.
            for ms in self.switch_pauses.clone() {
                std::thread::sleep(Duration::from_millis(ms));
                shown |= self.switch(4)?;
            }
        }
        if !shown { return screen("The image was sent, but the screen did not switch to it."); }
        log(&format!("Screen updated: {kind:?}, {len} bytes"));
        Ok(())
    }

    /// Puts one compressed (q565) frame straight on the screen, the way NZXT CAM shows web pages.
    /// The screen has to confirm before every frame: others found that frames sent without
    /// waiting put this cooler into its bootloader, which only a power cut at the wall undoes.
    pub fn stream_frame(&mut self, q565: &[u8]) -> Result<(), Error> {
        if let Some(e) = self.pipe.screen_problem() { return screen(&format!("The screen's data connection could not be opened. {e}")); }
        if q565.len() > STREAM_LIMIT || !q565.starts_with(b"q565") { return screen("A web page frame was not in the expected form."); }
        let ready = self.ask(&[0x36, 0x01, 0x00, 0x01, 0x08])?;
        if ready.is_none() { return screen("The screen did not accept a live picture."); }
        let mut header = MAGIC.to_vec();
        header.extend([8, 0, 0, 0]);
        header.extend((q565.len() as u32).to_le_bytes());
        self.pipe.send_bulk(&header).and_then(|_| self.pipe.send_bulk(q565)).map_err(|e| Error::Screen(format!("Sending a live picture failed: {e}")))
    }

    fn delete(&mut self, bucket: u8) -> Result<bool, String> { Ok(self.ask(&[0x32, 0x02, bucket])?.is_some_and(|r| r[14] == 1)) }
    fn switch(&mut self, mode: u8) -> Result<bool, String> { Ok(self.ask(&[0x38, 0x01, mode, 0])?.is_some_and(|r| r[14] == 1)) }
}

impl Cooler for Device {
    fn about(&self) -> About { self.model.about.clone() }
    fn detail(&self) -> String { format!("Firmware {}{}", self.firmware, if self.model.about.screen.is_none() || self.screen_available() { "" } else { ", screen upload unavailable" }) }
    fn status(&mut self) -> Result<Status, String> { self.status() }
    fn set_curve(&mut self, ch: Channel, points: &[Point]) -> Result<(), String> { self.set_curve(ch, points) }
    fn rings(&self, z: Zone) -> &[usize] { self.rings(z) }
    fn set_lights(&mut self, z: Zone, colors: &[u32], store: bool) -> Result<bool, String> { self.set_lights(z, colors, store) }
    fn confirms_lights(&self) -> bool { self.confirms_lights() }
    fn light_answer(&self) -> Duration { self.light_answer }
    fn panel(&self) -> (i32, i32) { (self.brightness, self.orientation) }
    fn set_screen(&mut self, brightness: i32, orientation: i32) -> Result<(), String> { self.set_screen(brightness, orientation) }
    fn show_temperature(&mut self) -> Result<(), Error> { self.show_temperature() }
    fn show_media(&mut self, kind: LcdKind, data: &mut dyn Read, len: usize, progress: &mut dyn FnMut(f64)) -> Result<(), Error> { self.show_media(kind, data, len, progress) }
    fn stream_frame(&mut self, q565: &[u8]) -> Result<(), Error> { self.stream_frame(q565) }
}

/// Each zone lists up to six accessory ids. The LED counts per id come from OpenRGB, OpenKraken and sanshoku.
fn rings_of(r: &Report, zone: usize) -> Vec<usize> {
    if zone >= r[14] as usize { return vec![]; }
    let mut left = 40; // the cooler drives 40 per zone
    r[15 + zone * 6..21 + zone * 6].iter().flat_map(|id| match id {
        0 => vec![],
        0x1E => vec![24],                        // pump ring
        0x1B | 0x1D | 0x1F | 0x2A => vec![8; 3], // three-fan frames
        0x1C | 0x29 => vec![8; 2],               // two-fan frames
        0x13 | 0x14 => vec![18],                 // F RGB fans
        0x15 | 0x16 => vec![20],                 // F RGB Duo fans
        _ => vec![8],                            // a single fan
    }).map(|n: usize| { let n = n.min(left); left -= n; n }).filter(|&n| n > 0).collect()
}

/// The cooler wants green, red, blue.
fn with_colors(head: [u8; 4], colors: &[u32]) -> Vec<u8> {
    let mut m = head.to_vec();
    m.extend(colors.iter().flat_map(|c| [(c >> 8) as u8, (c >> 16) as u8, *c as u8]));
    m
}
