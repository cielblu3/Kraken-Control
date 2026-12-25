//! Stands in for the cooler in tests and in demo mode (--demo). It models the documented
//! firmware behavior, including the two LCD quirks: the slot on display cannot be deleted,
//! and a switch sent right after a GIF upload is acknowledged but ignored.

use crate::cpu::Reading;
use crate::device::{Pipe, Report, LCD_UNITS};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

#[derive(Default)]
struct Bucket { units: usize, data: Option<Vec<u8>> }

pub struct Sim {
    replies: VecDeque<Report>,
    buckets: [Option<Bucket>; 16],
    duties: [[u8; 40]; 2],
    incoming: Vec<u8>,
    receiving: Option<usize>,
    start: Instant,
    switch_ready: Instant,
    pub settle_ms: u64,
    pub fixed_temp: Option<f64>,
    pub mode: u8,
    bucket: usize,
    pub brightness: u8,
    pub orientation: u8,
    /// Every command received, kept only for tests.
    pub keep: bool,
    pub sent: Vec<Vec<u8>>,
    stored: [[u8; 120]; 2],
    /// LED colors on show, green-red-blue, for the ring and the fans.
    pub lights: [[u8; 120]; 2],
    /// False for a firmware without the 0x26 light commands.
    pub live_lights: bool,
    /// It sends its state without being asked, as the X53 family does.
    pub talks: bool,
    /// A command Windows refuses.
    pub refused: u8,
    /// Live frames received, and the newest one.
    pub frames: usize,
    pub live: Option<Vec<u8>>,
    /// Bulk data without the screen's go-ahead: what put real coolers into their bootloader.
    pub unasked_frames: usize,
    streaming: Option<usize>,
    /// For the demo: where to keep a picture of the live frames, now and then.
    pub save_live: Option<std::path::PathBuf>,
    saved_at: Option<Instant>,
}

impl Default for Sim {
    fn default() -> Self {
        Sim {
            replies: VecDeque::new(), buckets: Default::default(), duties: [[60; 40], [40; 40]], incoming: vec![], receiving: None,
            start: Instant::now(), switch_ready: Instant::now(), settle_ms: 900, fixed_temp: None, mode: 2, bucket: 0, brightness: 50,
            orientation: 0, keep: false, sent: vec![], stored: [[0; 120]; 2], lights: [[0; 120]; 2], live_lights: true, talks: false, refused: 0, frames: 0, live: None, unasked_frames: 0, streaming: None,
            save_live: None, saved_at: None,
        }
    }
}

fn blank(a: u8, b: u8) -> Report { let mut r = [0; 64]; r[0] = a; r[1] = b; r }
fn colors(c: &[u8]) -> [u8; 120] { c[4..124].try_into().unwrap() }

/// A CPU that is sometimes busy.
pub fn cpu() -> Reading {
    let s = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    Reading { temp: Some(if s % 40.0 < 15.0 { 74.0 } else { 48.0 } + 4.0 * s.sin()), detail: "Simulated CPU".into(), power: Some(40.0 + 20.0 * (s * 0.3).sin()) }
}

/// A graphics card that works along.
pub fn gpu() -> crate::gpu::Monitor {
    crate::gpu::Monitor::new(|| Some(Box::new(|| {
        let s = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
        crate::gpu::Reading { name: "Simulated GPU".into(), load: Some(0.7 + 0.2 * (s * 0.2).sin()), temperature: Some(56.0 + 5.0 * (s * 0.1).sin()), power: Some(205.0 + 25.0 * (s * 0.2).sin()), ..Default::default() }
    })))
}

impl Sim {
    /// What the panel is showing, bulk header included.
    pub fn displayed(&self) -> Option<&Vec<u8>> {
        if self.mode != 4 { return None; }
        self.buckets[self.bucket].as_ref()?.data.as_ref()
    }

    fn reply(&mut self, a: u8, b: u8, ok: bool) { let mut r = blank(a, b); r[14] = if ok { 1 } else { 9 }; self.replies.push_back(r); }

    fn status(&self) -> Report {
        let t = self.fixed_temp.unwrap_or_else(|| 32.5 + 2.5 * (self.start.elapsed().as_secs_f64() / 12.0).sin());
        let i = (t as usize).clamp(20, 59) - 20;
        let (pump, fan) = (self.duties[0][i], self.duties[1][i]);
        let mut r = blank(0x75, 1);
        r[15] = t as u8;
        r[16] = (t.fract() * 10.0) as u8;
        r[17..19].copy_from_slice(&(28 * pump as u16).to_le_bytes());
        r[19] = pump;
        r[23..25].copy_from_slice(&(18 * fan as u16).to_le_bytes());
        r[25] = fan;
        r
    }

    fn command(&mut self, c: &[u8]) -> Result<(), String> {
        if self.keep { self.sent.push(c.to_vec()); }
        // As Windows does for the real cooler: 512-byte reports with a report id it has.
        const IDS: [u8; 11] = [0x10, 0x20, 0x22, 0x26, 0x30, 0x32, 0x36, 0x38, 0x70, 0x72, 0x74];
        if c.len() > 512 || !IDS.contains(&c[0]) || c[0] == self.refused { return Err("The parameter is incorrect. (87)".into()); }
        let mut full = [0u8; 512];
        full[..c.len()].copy_from_slice(c);
        let c = &full;
        let zone = (c[2] as usize).wrapping_sub(1) & 1;
        match (c[0], c[1]) {
            (0x10, _) => { let mut r = blank(0x11, 1); r[0x11] = 1; r[0x12] = 2; self.replies.push_back(r); }
            (0x30, 1) => {
                // An unrelated status report first: the driver has to skip it.
                let s = self.status();
                let mut r = blank(0x31, 1);
                r[0x18] = self.brightness;
                r[0x1A] = self.orientation;
                self.replies.extend([s, r]);
            }
            (0x30, 2) => { self.brightness = c[3]; self.orientation = c[7]; }
            // As read from a real Elite: pump ring, and a three-fan kit.
            (0x20, _) => { let mut r = blank(0x21, 3); r[14] = 2; r[15] = 0x1E; r[21] = 0x1D; self.replies.push_back(r); }
            (0x22, 0xA0) => self.lights[zone] = self.stored[zone],
            (0x22, _) => self.stored[zone] = colors(c),
            (0x26, sub) if self.live_lights => {
                match sub {
                    0x14 => self.lights[zone] = colors(c), // over the stored picture
                    0x04 => self.stored[zone] = colors(c),
                    0x06 => self.lights[zone] = self.stored[zone],
                    _ => {}
                }
                let s = self.status();
                let mut r = blank(0xFF, 1);
                r[14] = c[0];
                r[15] = c[1];
                self.replies.extend([s, r]);
            }
            (0x72, ch) => self.duties[ch as usize - 1].copy_from_slice(&c[4..44]),
            (0x74, _) => { let s = self.status(); self.replies.push_back(s); }
            (0x32, 2) => {
                let b = c[2] as usize;
                let ok = !(self.mode == 4 && self.bucket == b);
                if ok { self.buckets[b] = None; }
                self.reply(0x33, 2, ok);
            }
            (0x32, _) => {
                let units = u16::from_le_bytes([c[6], c[7]]) as usize;
                let ok = self.buckets[c[2] as usize].is_none() && units <= LCD_UNITS;
                if ok { self.buckets[c[2] as usize] = Some(Bucket { units, data: None }); }
                self.reply(0x33, 1, ok);
            }
            (0x36, 1) if c[3] == 1 && c[4] == 8 => { self.streaming = Some(0); self.incoming.clear(); self.reply(0x37, 1, true); }
            (0x36, sub) => {
                if sub == 1 { self.receiving = Some(c[2] as usize); self.incoming.clear(); }
                if let (2, Some(b)) = (sub, self.receiving) {
                    let d = std::mem::take(&mut self.incoming);
                    let bucket = self.buckets[b].as_mut().ok_or("Upload without a slot.")?;
                    if d.len() > bucket.units * 1024 { return Err("Upload overran its slot.".into()); }
                    if d[12] == 1 { self.switch_ready = Instant::now() + Duration::from_millis(self.settle_ms); }
                    bucket.data = Some(d);
                    self.receiving = None;
                    self.lights = self.stored; // the real cooler shows its stored colors again
                }
                self.reply(0x37, sub, true);
            }
            (0x38, _) if c[2] == 2 => { self.mode = 2; self.reply(0x39, 1, true); }
            (0x38, _) => {
                let b = c[3] as usize;
                let ok = self.buckets[b].as_ref().is_some_and(|b| b.data.is_some());
                if ok && Instant::now() >= self.switch_ready { self.mode = c[2]; self.bucket = b; }
                self.reply(0x39, 1, ok);
            }
            _ => {}
        }
        Ok(())
    }
}

/// A connection to a shared simulated cooler.
#[derive(Clone, Default)]
pub struct SimPipe { pub sim: Arc<Mutex<Sim>>, pub no_screen: bool }

impl Pipe for SimPipe {
    fn write(&mut self, c: &[u8]) -> Result<(), String> { self.sim.lock().unwrap().command(c) }
    fn read(&mut self, _ms: u32) -> Result<Option<Report>, String> { let mut s = self.sim.lock().unwrap(); let r = s.replies.pop_front(); Ok(if s.talks { r.or_else(|| Some(s.status())) } else { r }) }
    fn flush(&mut self) { self.sim.lock().unwrap().replies.clear(); }
    fn screen_problem(&self) -> Option<String> { self.no_screen.then(|| "test".into()) }
    fn send_bulk(&mut self, data: &[u8]) -> Result<(), String> {
        let mut s = self.sim.lock().unwrap();
        if let Some(n) = s.streaming {
            // A live frame: a 20-byte header, then the picture.
            if n == 0 { s.streaming = Some(1); if data.len() != 20 || data[12] != 8 { return Err("Bad live header.".into()); } return Ok(()); }
            s.streaming = None;
            s.frames += 1;
            s.live = Some(data.to_vec());
            if let Some(p) = s.save_live.clone().filter(|_| s.saved_at.is_none_or(|t| t.elapsed().as_secs() >= 2)) {
                s.saved_at = Some(Instant::now());
                if let Some((w, px)) = crate::media::q565_pixels(data) {
                    let px: Vec<u32> = px.iter().map(|&v| { let v = v as u32; (v & 0xF800) << 8 | (v & 0x7E0) << 5 | (v & 0x1F) << 3 }).collect();
                    if let Ok(j) = crate::media::jpeg(&px, w, px.len() / w.max(1), 85) { let _ = std::fs::write(p, j); }
                }
            }
            return Ok(());
        }
        if s.receiving.is_none() { if data.len() == 20 && data[12] == 8 { s.unasked_frames += 1; } return Err("Bulk data without a started transfer.".into()); }
        s.incoming.extend_from_slice(data);
        Ok(())
    }
}
