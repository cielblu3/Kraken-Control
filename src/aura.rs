//! Strips and fans on the addressable headers of ASUS motherboards with an Aura USB controller. The app
//! sends every colour itself, so all of its effects work here; nothing is stored on the board. The lights
//! on the board itself, its Polymo panel and its 12 V headers are left to ASUS.
//! The protocol facts come from OpenRGB, and those about controllers with more than
//! four headers from Coolwave; see README.

use crate::glow::{Info, Lamp};
use crate::hid::{ask, Hid, Reports};
use crate::light::Light;
use crate::util::*;
use std::time::Duration;

const VENDOR: u32 = 0x0B05;
/// Motherboard controllers, which all speak this protocol.
const PRODUCTS: [u32; 5] = [0x18F3, 0x1939, 0x19AF, 0x1AA6, 0x1BED];
const REPORT: u8 = 0xEC;
const LENGTH: usize = 65;
/// What firmware calls the channel of the first addressable header, if it lists its channels.
const HEADER: u8 = 0x20;
/// LEDs in one report.
const PER_REPORT: usize = 20;
/// The most addressable headers this app has a length for, and LEDs on each.
pub const HEADERS: usize = 4;
pub const MAX_LEDS: i32 = 120;
/// What a header is taken to hold until the user says otherwise. LEDs that are not there do no harm.
pub const USUAL_LEDS: i32 = 60;

fn interfaces() -> Vec<crate::hid::Found> {
    let mut v = crate::hid::find(VENDOR);
    // 19AF has several interfaces, and only this one takes the light commands.
    v.retain(|f| PRODUCTS.contains(&f.product) && (f.product != 0x19AF || f.usage == (0xFF72, 0xA1)));
    v
}

/// The board's name, if it has a controller this app knows.
pub fn plugged() -> Option<String> { (!interfaces().is_empty()).then(board_name) }

/// All ASUS USB devices Windows sees, for the diagnostic report.
pub fn products() -> Vec<String> {
    let mut v: Vec<String> = crate::hid::find(VENDOR).iter().map(|f| format!("0b05:{:04x} ({:04X}/{:X})", f.product, f.usage.0, f.usage.1)).collect();
    v.sort();
    v.dedup();
    v
}

/// What the controller last said it has, for the diagnostic report.
static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
pub fn last() -> String { LAST.lock().unwrap().clone() }

fn board_name() -> String {
    let n = Key::open(crate::win::HKLM, r"HARDWARE\DESCRIPTION\System\BIOS").and_then(|k| k.text("BaseBoardProduct")).unwrap_or_default();
    let n = n.trim();
    if n.is_empty() { "ASUS Motherboard".into() } else if n.to_uppercase().starts_with("ASUS") { n.into() } else { format!("ASUS {n}") }
}

pub struct Board {
    pipe: Box<dyn Reports>,
    name: String,
    /// Where each addressable header takes its colours.
    headers: Vec<u8>,
    /// Newer controllers do without the switch older ones need.
    newer: bool,
    /// The headers' effect channels, which have to be told that the app sends the colours.
    channels: Vec<u8>,
    /// LEDs on each addressable header, as set by the user.
    lengths: [i32; HEADERS],
    /// This app has taken over the headers.
    taken: bool,
    /// What each strip was last sent.
    sent: std::collections::HashMap<u8, Vec<u32>>,
}

/// Opens the board's controller. None when there is none.
pub fn open() -> Result<Option<Box<dyn Lamp>>, String> {
    let mut problem = None;
    for f in interfaces() {
        match Hid::open(&f.path).and_then(|h| Board::new(Box::new(h), board_name())) {
            Ok(b) => return Ok(Some(Box::new(b))),
            Err(e) => { log(&format!("Aura {:04x} not opened: {e}", f.product)); problem = Some(e); }
        }
    }
    problem.map_or(Ok(None), Err)
}

impl Board {
    /// Asks the controller what it has. The lights are not touched before the first effect.
    pub fn new(pipe: Box<dyn Reports>, name: String) -> Result<Board, String> {
        let mut b = Board { pipe, name, headers: vec![], newer: false, channels: vec![],
            lengths: [USUAL_LEDS; HEADERS], taken: false, sent: Default::default() };
        let version = b.ask(&[REPORT, 0x82], 0x02)?.map(|r| r[2..18].iter().take_while(|&&c| c != 0).map(|&c| c as char).collect::<String>()).unwrap_or_default();
        let table = match b.ask(&[REPORT, 0xB0], 0x30)? { Some(r) => r[4..64].to_vec(), None => return Err("The motherboard's light controller did not say what it has.".into()) };
        // Six bytes for each header: whether it is there, what it is, and its LEDs.
        let count = (table[0x02] as usize).min(8);
        for i in 0..count {
            let h = &table[3 + 6 * i..9 + 6 * i];
            match h[1] {
                _ if h[0] == 0 && count > HEADERS => {}
                0 => b.headers.push(i as u8),
                // A Polymo panel or a cooler's connector.
                _ => b.newer = true,
            }
        }
        b.headers.truncate(HEADERS);
        b.newer |= count > HEADERS;
        let kinds = b.kinds()?;
        // Firmware that lists its channels calls header n 0x20 + n. Any other, such as a panel's, is never touched.
        // On the rest, one for the board's own lights comes first if it has any, but AULA3-AR32 starts with the headers.
        let board = (count > HEADERS || (table[0x1B] > 0 && !version.starts_with("AULA3-AR32"))) as u8;
        b.channels = if kinds.is_empty() { b.headers.iter().map(|h| h + board).collect() }
            else { b.headers.iter().filter_map(|h| kinds.iter().find(|k| k.1 == HEADER + h).map(|k| k.0)).collect() };
        let about = format!("{version}, addressable headers {:?} on channels {:?}, all channels {kinds:02X?}, table {table:02X?}", b.headers, b.channels);
        log(&format!("Aura controller ready: {about}"));
        *LAST.lock().unwrap() = about;
        if b.headers.is_empty() { return Err("The motherboard's light controller reports no RGB headers.".into()); }
        Ok(b)
    }

    fn send(&mut self, r: &[u8]) -> Result<(), String> {
        let mut buf = [0u8; LENGTH];
        buf[..r.len()].copy_from_slice(r);
        self.pipe.write(&buf).map_err(|e| format!("The motherboard's lights: {e}"))
    }

    /// Asks a question and gives the answer, always of full length.
    fn ask(&mut self, r: &[u8], answer: u8) -> Result<Option<Vec<u8>>, String> {
        let mut buf = [0u8; LENGTH];
        buf[..r.len()].copy_from_slice(r);
        for _ in 0..2 {
            if let Some(mut a) = ask(&mut *self.pipe, &buf, 500, |a| a.len() > 1 && a[0] == REPORT && a[1] == answer)? { a.resize(LENGTH, 0); return Ok(Some(a)); }
        }
        Ok(None)
    }

    /// The effect channels and what each one is, on firmware that tells.
    fn kinds(&mut self) -> Result<Vec<(u8, u8)>, String> {
        let mut v = vec![];
        for c in 0..16 {
            self.send(&[REPORT, 0x31, c])?;
            let mut q = [0u8; LENGTH];
            (q[0], q[1]) = (REPORT, 0xB1);
            match ask(&mut *self.pipe, &q, 300, |a| a.len() > 5 && a[0] == REPORT && a[1] == 0x31)? {
                Some(a) if a[2] == c && a[3] != 0 => v.push((c, a[3])),
                _ => break,
            }
        }
        Ok(v)
    }

    /// Turns the controller's own effects off on the headers, so that they show what the app sends.
    fn take(&mut self) -> Result<(), String> {
        if !self.newer {
            self.send(&[REPORT, 0x52, 0x53, 0x00, 0x01])?;
            let _ = self.pipe.read(100)?;
            std::thread::sleep(Duration::from_millis(50));
        }
        for c in self.channels.clone() { self.send(&[REPORT, 0x35, c, 0, 0, 0xFF])?; }
        self.taken = true;
        Ok(())
    }

    /// The headers in use: where each goes, its LEDs and its colour for Test Lights.
    fn strips(&self) -> Vec<(u8, usize, u32)> {
        self.headers.iter().enumerate().filter(|(h, _)| self.lengths[*h] > 0).map(|(h, &to)| (to, self.lengths[h] as usize, TEST[h])).collect()
    }

    fn update(&mut self, to: u8, now: Vec<u32>) -> Result<(), String> {
        if self.sent.get(&to) != Some(&now) { self.colors(to, &now)?; self.sent.insert(to, now); }
        Ok(())
    }

    fn colors(&mut self, to: u8, leds: &[u32]) -> Result<(), String> {
        const LAST: u8 = 0x80;
        let parts = leds.chunks(PER_REPORT).count();
        for (i, part) in leds.chunks(PER_REPORT).enumerate() {
            let mut r = vec![REPORT, 0x40, to | if i + 1 == parts { LAST } else { 0 }, (i * PER_REPORT) as u8, part.len() as u8];
            r.extend(part.iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]));
            self.send(&r)?;
        }
        Ok(())
    }
}

/// For Test Lights: the headers red, green, blue and yellow.
const TEST: [u32; HEADERS] = [0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00];

impl Lamp for Board {
    fn info(&self) -> Info { Info { name: self.name.clone(), leds: 0, headers: self.headers.len(), paint: true } }

    fn set_lengths(&mut self, l: [i32; HEADERS]) {
        // Turn off what a shorter strip leaves out.
        if self.taken { for (h, to) in self.headers.clone().into_iter().enumerate() { if l[h] < self.lengths[h] { let _ = self.colors(to, &vec![0; self.lengths[h] as usize]); self.sent.remove(&to); } } }
        self.lengths = l.map(|n| n.clamp(0, MAX_LEDS));
    }

    fn show(&mut self, l: &Light, seconds: f64, temp: Option<f64>, testing: bool) -> Result<(), String> {
        if !self.taken { self.take()?; }
        let strips = self.strips();
        let counts: Vec<usize> = strips.iter().map(|s| s.1).collect();
        let all = l.strips(&counts, seconds, temp);
        let mut from = 0;
        for (to, n, test) in strips {
            self.update(to, if testing { vec![test; n] } else { all[from..from + n].to_vec() })?;
            from += n;
        }
        Ok(())
    }

    fn moves(&self, l: &Light) -> bool { l.animated() }

    /// The board is soldered in, but its controller restarts after sleep.
    fn alive(&mut self) -> Result<(), String> { self.send(&[REPORT, 0x82]) }
}

// ---- the simulated controller, for tests and demo mode -----------------------

#[derive(Clone, Default)]
pub struct SimAura { pub state: std::sync::Arc<std::sync::Mutex<SimAuraState>> }

#[derive(Default)]
pub struct SimAuraState {
    pub sent: Vec<Vec<u8>>,
    answers: std::collections::VecDeque<Vec<u8>>,
    channel: u8,
    /// Effect channels that take colours from the app.
    pub direct: Vec<u8>,
    /// The LEDs of each place that takes colours, once shown.
    pub leds: [Vec<u32>; 7],
    coming: [Vec<u32>; 7],
    /// Answers as a ROG Crosshair X870E Dark Hero does, with its panel.
    pub dark_hero: bool,
    pub gone: bool,
}

impl SimAuraState {
    /// The colour one LED holds, also beyond the end of the strip as last sent.
    pub fn coming_led(&self, strip: usize, i: usize) -> u32 { self.coming[strip].get(i).copied().unwrap_or(0) }
}

impl Reports for SimAura {
    fn write(&mut self, r: &[u8]) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        if s.gone { return Err("The device is not connected. (1167)".into()); }
        if r.len() != LENGTH || r[0] != REPORT { return Err("The parameter is incorrect. (87)".into()); }
        s.sent.push(r.to_vec());
        let mut a = vec![0u8; LENGTH];
        a[0] = REPORT;
        match r[1] {
            0x82 => { a[1] = 0x02; a[2..17].copy_from_slice(b"AULA3-AR32-0304"); s.answers.push_back(a); }
            0xB0 if s.dark_hero => {
                a[1] = 0x30;
                a[4..7].copy_from_slice(&[0x10, 0x1F, 5]);
                for (i, h) in [[1, 0, 0, 0x78], [1, 0, 0, 0x78], [1, 0, 0, 0x78], [1, 0x83, 10, 15], [1, 5, 0, 0x30]].iter().enumerate() { a[7 + 6 * i..11 + 6 * i].copy_from_slice(h); }
                s.answers.push_back(a);
            }
            0xB0 => { a[1] = 0x30; a[4 + 0x02] = 3; a[4 + 0x1B] = 7; a[4 + 0x1D] = 1; s.answers.push_back(a); }
            0x31 => s.channel = r[2],
            // A real one's answers.
            0xB1 if s.dark_hero => { a[1] = 0x31; a[2] = s.channel; a[3] = [0x20, 0x21, 0x22, 0x24].get(s.channel as usize).copied().unwrap_or(if s.channel < 14 { 0x23 } else { 0 }); s.answers.push_back(a); }
            0xB1 => { a[1] = 0x31; a[2] = s.channel; a[3] = [0x10, 0x11, 0x12, 0x20, 0x21, 0x22].get(s.channel as usize).copied().unwrap_or(0); a[5] = 120; s.answers.push_back(a); }
            0x35 if r[5] == 0xFF => s.direct.push(r[2]),
            0x40 => {
                let (to, from, n) = ((r[2] & 0x0F) as usize, r[3] as usize, r[4] as usize);
                if to > 6 || n > PER_REPORT { return Err("The parameter is incorrect. (87)".into()); }
                let new: Vec<u32> = r[5..5 + 3 * n].chunks(3).map(|c| (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32).collect();
                let v = &mut s.coming[to];
                if v.len() < from + n { v.resize(from + n, 0); }
                v[from..from + n].copy_from_slice(&new);
                if r[2] & 0x80 != 0 { s.leds[to] = s.coming[to].clone(); }
            }
            _ => {}
        }
        Ok(())
    }

    fn read(&mut self, _: u32) -> Result<Option<Vec<u8>>, String> { Ok(self.state.lock().unwrap().answers.pop_front()) }
    fn flush(&mut self) { self.state.lock().unwrap().answers.clear(); }
}
