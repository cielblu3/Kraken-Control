//! Lights of any maker that follow the HID standard behind Windows' Dynamic Lighting: LampArray, on the usage page
//! "Lighting and Illumination" of the HID Usage Tables 1.4, by the USB Implementers Forum. The order of the fields is
//! the one of Microsoft's example (ArduinoHidForWindows, MIT); their sizes and the reports' ids come from the device.

use super::{parts, Leds};
use crate::hid::{Feature, Field, Found};
use std::time::{Duration, Instant};

/// The usage page, and the usage of the interface.
pub const USAGE: (u16, u16) = (0x59, 0x01);
/// More lamps than any device has.
const MOST: u32 = 2000;
/// Lamps further apart than this from top to bottom are on different rows of keys, in micrometers.
const ROW: i64 = 9000;
const KEYBOARD: u32 = 1;

// The reports.
const ATTRIBUTES: u16 = 0x02;
const REQUEST: u16 = 0x20;
const RESPONSE: u16 = 0x22;
const UPDATE: u16 = 0x50;
const CONTROL: u16 = 0x70;
// Their fields.
const COUNT: u16 = 0x03;
const KIND: u16 = 0x07;
const INTERVAL: u16 = 0x08;
const LAMP: u16 = 0x21;
const X: u16 = 0x23;
const Y: u16 = 0x24;
const LEVELS: u16 = 0x28;
const PROGRAMMABLE: u16 = 0x2C;
const RED: u16 = 0x51;
const FLAGS: u16 = 0x55;
const AUTONOMOUS: u16 = 0x71;

/// Motherboards of ASUS. Lights run from here kept them from their own effects until the PC was started again.
fn left_out(f: &Found) -> bool { f.vendor == 0x0B05 && f.name.to_uppercase().contains("AURA") }

/// The name of a device that has such lights here.
pub fn name(f: &Found) -> Option<String> {
    if f.usage != USAGE || left_out(f) || super::openrgb::ours(f.vendor, f.product) { return None; }
    // Lists show the first word as the maker.
    Some(match f.name.split_whitespace().collect::<Vec<_>>().join(" ") { n if n.is_empty() => "Dynamic Lighting Device".into(), n if !n.contains(' ') => format!("{n} Lights"), n => n })
}

/// The connection to a device, real or simulated. Reports start with their id.
pub trait Pipe: Send {
    fn set(&mut self, report: &[u8]) -> Result<(), String>;
    fn get(&mut self, id: u8) -> Result<Vec<u8>, String>;
    /// The fields of its feature reports.
    fn fields(&self) -> Vec<Field>;
}

impl Pipe for Feature {
    fn set(&mut self, report: &[u8]) -> Result<(), String> { crate::hid::Reports::write(self, report) }
    fn get(&mut self, id: u8) -> Result<Vec<u8>, String> { self.ask_for(id) }
    fn fields(&self) -> Vec<Field> { Feature::fields(self) }
}

/// Where the fields of a report lie: usage, first byte and length.
#[derive(Debug)]
struct Layout { id: u8, fields: Vec<(u16, usize, usize)>, length: usize }

impl Layout {
    fn new(all: &[Field], report: u16) -> Result<Layout, String> {
        let own: Vec<&Field> = all.iter().filter(|f| f.report == report).collect();
        let id = own.first().ok_or("The device does not describe its lamps the way the standard says.")?.id;
        let mut order: Vec<(u16, usize)> = match report {
            ATTRIBUTES => vec![(COUNT, 2), (0x04, 4), (0x05, 4), (0x06, 4), (KIND, 4), (INTERVAL, 4)],
            REQUEST => vec![(LAMP, 2)],
            RESPONSE => vec![(LAMP, 2), (X, 4), (Y, 4), (0x25, 4), (0x27, 4), (0x26, 4), (LEVELS, 1), (0x29, 1), (0x2A, 1), (0x2B, 1), (PROGRAMMABLE, 1), (0x2D, 1)],
            CONTROL => vec![(AUTONOMOUS, 1)],
            _ => vec![(COUNT, 1), (FLAGS, 1)],
        };
        if report == UPDATE {
            // Lamps in one report: a list of their numbers, then a color for each.
            let n = own.iter().filter(|f| f.usage == LAMP).map(|f| f.count).sum::<usize>();
            if !(1..=64).contains(&n) { return Err(format!("The device takes {n} lamps at once, which this app cannot send.")); }
            order.extend(std::iter::repeat_n((LAMP, 2), n));
            order.extend((0..n).flat_map(|_| (0..4).map(|c| (RED + c, 1))));
        }
        let mut length = 1;
        let mut fields = vec![];
        for (usage, usual) in order {
            // What is smaller than a byte is padded to one.
            let bytes = own.iter().find(|f| f.usage == usage).map_or(usual, |f| f.bits.div_ceil(8));
            if !(1..=4).contains(&bytes) { return Err("The device describes its lamps with numbers of an unknown size.".into()); }
            fields.push((usage, length, bytes));
            length += bytes;
        }
        Ok(Layout { id, fields, length })
    }

    /// The first field with a usage.
    fn read(&self, r: &[u8], usage: u16) -> u32 {
        let Some(&(_, at, n)) = self.fields.iter().find(|f| f.0 == usage) else { return 0 };
        (0..n).fold(0, |v, i| v | (r.get(at + i).copied().unwrap_or(0) as u32) << (8 * i))
    }

    fn blank(&self) -> Vec<u8> { let mut r = vec![0; self.length]; r[0] = self.id; r }

    /// Sets the field with a usage that has `nth` like it before.
    fn write(&self, r: &mut [u8], usage: u16, nth: usize, v: u32) {
        let Some(&(_, at, n)) = self.fields.iter().filter(|f| f.0 == usage).nth(nth) else { return };
        r[at..at + n].copy_from_slice(&v.to_le_bytes()[..n]);
    }

    fn with(&self, usage: u16, v: u32) -> Vec<u8> { let mut r = self.blank(); self.write(&mut r, usage, 0, v); r }
}

#[derive(Clone, Debug)]
struct Lamp { id: u32, x: i64, y: i64, levels: [u32; 4], programmable: bool }

pub struct LampArray {
    pipe: Box<dyn Pipe>,
    attributes: Layout,
    update: Layout,
    control: Layout,
    /// In the order they are drawn.
    lamps: Vec<Lamp>,
    rows: Vec<usize>,
    /// The device takes no more updates than one in this time.
    interval: Duration,
    sent: Option<Instant>,
    kind: u32,
}

impl LampArray {
    pub fn new(mut pipe: Box<dyn Pipe>) -> Result<LampArray, String> {
        let f = pipe.fields();
        let (attributes, request, response) = (Layout::new(&f, ATTRIBUTES)?, Layout::new(&f, REQUEST)?, Layout::new(&f, RESPONSE)?);
        let (update, control) = (Layout::new(&f, UPDATE)?, Layout::new(&f, CONTROL)?);
        let a = pipe.get(attributes.id)?;
        let (count, kind) = (attributes.read(&a, COUNT), attributes.read(&a, KIND));
        if !(1..=MOST).contains(&count) { return Err(format!("The device reports {count} lamps.")); }
        let mut lamps = vec![];
        for id in 0..count {
            pipe.set(&request.with(LAMP, id))?;
            let r = pipe.get(response.id)?;
            if response.read(&r, LAMP) != id { return Err(format!("The device did not describe lamp {id}.")); }
            let place = |u| response.read(&r, u) as i32 as i64;
            lamps.push(Lamp { id, x: place(X), y: place(Y), levels: std::array::from_fn(|c| response.read(&r, LEVELS + c as u16)), programmable: response.read(&r, PROGRAMMABLE) != 0 });
        }
        let rows = if kind == KEYBOARD { rows(&mut lamps) } else { vec![lamps.len()] };
        let interval = Duration::from_micros(attributes.read(&a, INTERVAL) as u64).min(Duration::from_secs(1));
        let mut l = LampArray { pipe, attributes, update, control, lamps, rows, interval, sent: None, kind };
        l.autonomous(false)?;
        Ok(l)
    }

    /// The device shows effects of its own, or what it is sent.
    fn autonomous(&mut self, on: bool) -> Result<(), String> { let r = self.control.with(AUTONOMOUS, on as u32); self.pipe.set(&r) }
}

/// Sorts the lamps of a keyboard by its rows, from left to right. The number in each row, or one row when they do not lie in rows.
fn rows(lamps: &mut [Lamp]) -> Vec<usize> {
    lamps.sort_by_key(|l| l.y);
    let mut v: Vec<usize> = vec![];
    let mut top = 0;
    for l in lamps.iter() {
        if v.is_empty() || l.y - top > ROW { v.push(0); top = l.y; }
        *v.last_mut().unwrap() += 1;
    }
    if v.len() > 9 { lamps.sort_by_key(|l| l.id); return vec![lamps.len()]; }
    let mut at = 0;
    for &n in &v { lamps[at..at + n].sort_by_key(|l| l.x); at += n; }
    v
}

impl Leds for LampArray {
    fn strips(&self) -> Vec<(String, usize)> { self.rows.iter().map(|&n| (String::new(), n)).collect() }

    fn send(&mut self, colors: &[u32]) -> Result<(), String> {
        if let Some(t) = self.sent { std::thread::sleep(self.interval.saturating_sub(t.elapsed())); }
        let each = self.update.fields.iter().filter(|f| f.0 == LAMP).count();
        let all: Vec<(&Lamp, u32)> = self.lamps.iter().zip(colors.iter().copied()).collect();
        let last = all.chunks(each).count();
        for (k, part) in all.chunks(each).enumerate() {
            let mut r = self.update.with(COUNT, part.len() as u32);
            // Nothing changes until the last report says that all colors are there.
            self.update.write(&mut r, FLAGS, 0, (k + 1 == last) as u32);
            for (i, &(l, color)) in part.iter().enumerate() {
                self.update.write(&mut r, LAMP, i, l.id);
                let [red, green, blue] = parts(color);
                // A lamp of one fixed color only has an intensity.
                let bright = if l.programmable { 255 } else { red.max(green).max(blue) };
                for (c, v) in [red, green, blue, bright].into_iter().enumerate() {
                    if l.programmable || c == 3 { self.update.write(&mut r, RED + c as u16, i, (v as u32 * l.levels[c].min(255) + 127) / 255); }
                }
            }
            self.pipe.set(&r)?;
        }
        self.sent = Some(Instant::now());
        Ok(())
    }

    fn alive(&mut self) -> Result<(), String> { self.pipe.get(self.attributes.id).map(|_| ()) }

    fn about(&mut self) -> String {
        format!("Dynamic Lighting, kind {}, {} lamps in rows of {:?}, {} per report, {} ms between updates", self.kind, self.lamps.len(), self.rows, self.update.fields.iter().filter(|f| f.0 == LAMP).count(), self.interval.as_millis())
    }
}

/// Gives the lights back to the device, or to Windows.
impl Drop for LampArray { fn drop(&mut self) { let _ = self.autonomous(true); } }

// ---- a simulated device, for tests and demo mode ------------------------------

/// A keyboard of 3 rows with 6 lamps each, numbered by columns, the way some matrixes are.
#[derive(Clone, Default)]
pub struct SimLamps { pub state: std::sync::Arc<std::sync::Mutex<SimLampsState>> }

#[derive(Default)]
pub struct SimLampsState { pub shown: [u32; 18], pub updates: usize, pub hosted: bool, pub gone: bool, asked: usize, waiting: Vec<(usize, u32)> }

impl Pipe for SimLamps {
    fn fields(&self) -> Vec<Field> {
        let f = |id, report, usage, bits, count| Field { id, report, usage, bits, count };
        vec![f(0x41, ATTRIBUTES, COUNT, 16, 1), f(0x42, REQUEST, LAMP, 16, 1), f(0x43, RESPONSE, LAMP, 16, 1), f(0x44, UPDATE, COUNT, 8, 1), f(0x44, UPDATE, LAMP, 16, 8), f(0x46, CONTROL, AUTONOMOUS, 1, 1)]
    }
    fn set(&mut self, r: &[u8]) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        if s.gone { return Err("The device is not connected. (1167)".into()); }
        match r[0] {
            0x42 => s.asked = u16::from_le_bytes([r[1], r[2]]) as usize,
            0x46 => s.hosted = r[1] == 0,
            0x44 => {
                for i in 0..r[1] as usize {
                    let c = &r[19 + 4 * i..];
                    s.waiting.push((r[3 + 2 * i] as usize, (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32));
                }
                if r[2] == 1 { for (i, c) in std::mem::take(&mut s.waiting) { s.shown[i] = c; } s.updates += 1; }
            }
            _ => return Err("The parameter is incorrect. (87)".into()),
        }
        Ok(())
    }
    fn get(&mut self, id: u8) -> Result<Vec<u8>, String> {
        let mut s = self.state.lock().unwrap();
        if s.gone { return Err("The device is not connected. (1167)".into()); }
        let mut r = vec![id];
        match id {
            0x41 => { r.extend(18u16.to_le_bytes()); for v in [120_000u32, 60_000, 30_000, KEYBOARD, 10_000] { r.extend(v.to_le_bytes()); } }
            0x43 => {
                let i = s.asked;
                r.extend((i as u16).to_le_bytes());
                for v in [(i / 3) as u32 * 19_050, (i % 3) as u32 * 19_050, 0, 4000, 1] { r.extend(v.to_le_bytes()); }
                r.extend([255, 255, 255, 1, 1, 0]);
                s.asked = (i + 1) % 18;
            }
            _ => return Err("The parameter is incorrect. (87)".into()),
        }
        Ok(r)
    }
}
