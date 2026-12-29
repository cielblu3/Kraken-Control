//! Corsair Commander Core, the box between a Corsair iCUE Elite cooler and the PC, and the Commander Core XT, which only runs fans.
//! The protocol facts come from the liquidctl, FanControl.CorsairLink and OpenLinkHub projects; see README.
//! The device takes one speed for each channel and does not follow a temperature it is told to, so this program does that. It
//! runs the curves that iCUE stored in it when this program lets go of it.

use crate::curve::{self, Channel, Point};
use crate::device::Status;
use crate::devices::{About, Cooler, FanHub, Hub, Trust};
use crate::hid::{ask, Found, Hid, Reports};
use crate::rgb::Turns;
use crate::util::log;
use std::time::{Duration, Instant};

pub const VENDOR: u32 = 0x1B1C;
/// As the settings name the fan controller.
pub const ID: &str = "CommanderCoreXT";
const XT: u32 = 0x0C2A;
/// Corsair's pumps are not run slower than this, in percent.
const LEAST_PUMP: i32 = 50;
/// Others share the device under this name, so they take turns.
const MUTEX: &str = r"Global\CorsairLinkReadWriteGuardMutex";
/// Commands go to one of several handles. OpenRGB's driver, which may run the lights, uses number 0.
const HANDLE: u8 = 1;
/// Without a word for a while, the device goes back to its own curves.
const KEEP: Duration = Duration::from_secs(5);

// What can be opened, and the kind of data in it.
const SPEEDS: (u8, u8) = (0x17, 0x06);
const CONNECTED: (u8, u8) = (0x1A, 0x09);
const TEMPERATURES: (u8, u8) = (0x21, 0x10);
const DUTIES: (u8, u8) = (0x18, 0x07);

/// The cooler with a product id.
pub fn cooler(product: u32) -> Option<About> {
    let name = match product { 0x0C1C => "Corsair Commander Core", 0x0C32 => "Corsair Commander ST", _ => return None };
    Some(About { name, screen: None, pump: true, fans: true, keeps: false, trust: Trust::Untested })
}

/// The interface that takes commands.
pub fn is_control(f: &Found) -> bool { f.vendor == VENDOR && f.interface() == 0 && f.usage == (0xFF42, 1) }

fn path(product: impl Fn(u32) -> bool) -> Option<String> { crate::hid::find(VENDOR).into_iter().find(|f| is_control(f) && product(f.product)).map(|f| f.path) }

struct Link { pipe: Box<dyn Reports>, turns: Turns, firmware: String }

impl Link {
    fn new(pipe: Box<dyn Reports>) -> Result<Link, String> {
        let mut l = Link { pipe, turns: Turns::new(MUTEX), firmware: String::new() };
        l.software(true)?;
        let f = l.turn(|p| tell(p, &[0x02, 0x13]))?;
        l.firmware = format!("{}.{}.{}", f[4], f[5], u16::from_le_bytes([f[6], f[7]]));
        Ok(l)
    }

    fn turn<T>(&mut self, f: impl FnOnce(&mut dyn Reports) -> Result<T, String>) -> Result<T, String> {
        let p = &mut self.pipe;
        self.turns.during(|| f(p.as_mut()))
    }

    /// This program sets the speeds, or the device does.
    fn software(&mut self, on: bool) -> Result<(), String> { self.turn(|p| tell(p, &[0x01, 0x03, 0x00, 1 + on as u8])).map(|_| ()) }

    /// The number of entries, and the entries.
    fn read(&mut self, what: (u8, u8)) -> Result<(usize, Vec<u8>), String> {
        let r = self.turn(|p| {
            opened(p, what.0, |p| tell(p, &[0x08, HANDLE]))
        })?;
        if r[4] != what.1 || r[5] != 0 { return Err(format!("The {} answered with something else (asked {:02X}, got {:02X}).", "Commander Core", what.1, r[4])); }
        Ok((r[6] as usize, r[7..].to_vec()))
    }

    fn connected(&mut self) -> Result<Vec<bool>, String> { let (n, v) = self.read(CONNECTED)?; Ok(v.iter().take(n).map(|&b| b == 7).collect()) }
    fn speeds(&mut self) -> Result<Vec<i32>, String> { let (n, v) = self.read(SPEEDS)?; Ok(v.chunks_exact(2).take(n).map(|b| u16::from_le_bytes([b[0], b[1]]) as i32).collect()) }

    /// The liquid's temperature, or None when its sensor does not answer.
    fn liquid(&mut self) -> Result<Option<f64>, String> {
        let (n, v) = self.read(TEMPERATURES)?;
        Ok((n > 0 && v[0] == 0).then(|| u16::from_le_bytes([v[1], v[2]]) as f64 / 10.0).filter(|&t| crate::cpu::plausible(t)))
    }

    /// Sets the speed of every channel, in percent.
    fn set(&mut self, duties: &[i32]) -> Result<(), String> {
        let mut c = vec![0x06, HANDLE];
        c.extend((duties.len() as u16 * 4 + 3).to_le_bytes());
        c.extend([0, 0, DUTIES.1, 0, duties.len() as u8]);
        for (i, &d) in duties.iter().enumerate() { c.extend([i as u8, 0, d as u8, 0]); }
        for again in [true, false] {
            let r = self.turn(|p| opened(p, DUTIES.0, |p| tell(p, &c)))?;
            if r[3] == 0 { return Ok(()); }
            // Another program, such as a driver for the lights, may have handed it back to its own curves.
            if again { self.software(true)?; } else { return Err(format!("The device refused the speeds ({:02X}).", r[3])); }
        }
        Ok(())
    }
}

/// Sends a command and waits for the answer to it, which repeats its first byte.
fn tell(p: &mut dyn Reports, command: &[u8]) -> Result<Vec<u8>, String> {
    let mut r = vec![0, 0x08];
    r.extend(command);
    r.resize(r.len().max(65), 0);
    ask(p, &r, 500, |a| a.len() >= 64 && a[2] == command[0])?.ok_or_else(|| format!("The Commander Core did not answer command {:02X}.", command[0]))
}

/// Does something with one of the things the device lets a program open.
fn opened(p: &mut dyn Reports, what: u8, f: impl FnOnce(&mut dyn Reports) -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
    // In case an earlier program left it open.
    tell(p, &[0x05, 0x01, HANDLE, what])?;
    tell(p, &[0x0D, HANDLE, what])?;
    let r = f(p);
    tell(p, &[0x05, 0x01, HANDLE, what])?;
    r
}

/// The mean of the fans that turn.
fn mean(v: impl Iterator<Item = i32>) -> i32 { let v: Vec<i32> = v.filter(|&r| r > 0).collect(); if v.is_empty() { 0 } else { v.iter().sum::<i32>() / v.len() as i32 } }

/// A cooler with the pump on the first channel and fans on the others.
pub struct Core {
    link: Link,
    about: About,
    channels: usize,
    curves: [Vec<Point>; 2],
    sent: [i32; 2],
    /// The liquid's temperature is gone, and everything runs at full speed.
    lost: bool,
}

impl Core {
    pub fn new(pipe: Box<dyn Reports>, about: About) -> Result<Core, String> {
        let mut link = Link::new(pipe)?;
        let on = link.connected()?;
        if on.is_empty() { return Err("The Commander Core reports no pump and no fans.".into()); }
        log(&format!("{} ready: firmware {}, connected {on:?}", about.name, link.firmware));
        Ok(Core { link, about, channels: on.len(), curves: [vec![], vec![]], sent: [100; 2], lost: false })
    }

    /// Opens the cooler with a product id.
    pub fn open(product: u32) -> Result<Option<Box<dyn Cooler>>, String> {
        let (Some(about), Some(path)) = (cooler(product), path(|p| p == product)) else { return Ok(None) };
        Ok(Some(Box::new(Core::new(Box::new(Hid::open(&path)?), about)?)))
    }

    /// Sets the speeds that go with the liquid's temperature now. They are sent each time, so the device stays with this program.
    fn drive(&mut self) -> Result<f64, String> {
        let liquid = self.link.liquid()?;
        // A curve not known yet, or a temperature that is gone, means full speed.
        let duty = |i: usize, least: i32| liquid.map_or(100, |t| curve::duty_at(&self.curves[i], t, least, curve::CRITICAL));
        self.sent = [duty(0, LEAST_PUMP), duty(1, 0)];
        let all: Vec<i32> = (0..self.channels).map(|c| self.sent[(c > 0) as usize]).collect();
        self.link.set(&all)?;
        self.lost = liquid.is_none();
        liquid.ok_or("The cooler does not report the liquid's temperature, so the pump and the fans run at full speed.".into())
    }
}

impl Cooler for Core {
    fn about(&self) -> About { self.about.clone() }
    fn detail(&self) -> String { format!("Firmware {}", self.link.firmware) }
    fn status(&mut self) -> Result<Status, String> {
        let liquid = self.drive()?;
        let rpm = self.link.speeds()?;
        Ok(Status { liquid, pump_rpm: rpm.first().copied().unwrap_or(0), pump_duty: self.sent[0], fan_rpm: mean(rpm.iter().skip(1).copied()), fan_duty: self.sent[1] })
    }
    fn set_curve(&mut self, ch: Channel, points: &[Point]) -> Result<(), String> {
        self.curves[ch as usize] = points.to_vec();
        self.drive().map(|_| ())
    }
}

/// Hands the cooler back to its own curves, unless it has no temperature to follow.
impl Drop for Core { fn drop(&mut self) { if !self.lost { let _ = self.link.software(false); } } }

/// A Commander Core XT.
pub struct Fans { link: Link, channels: usize, duty: Option<i32>, said: Instant }

impl Fans {
    pub fn new(pipe: Box<dyn Reports>) -> Result<Fans, String> {
        let mut link = Link::new(pipe)?;
        let on = link.connected()?;
        log(&format!("{NAME} ready: firmware {}, connected {on:?}", link.firmware));
        Ok(Fans { link, channels: on.len(), duty: None, said: Instant::now() })
    }

    pub fn open() -> Result<Option<Fans>, String> { path(|p| p == XT).map(|p| Fans::new(Box::new(Hid::open(&p)?))).transpose() }

    fn send(&mut self, duty: i32) -> Result<(), String> { self.said = Instant::now(); self.link.set(&vec![duty.clamp(0, 100); self.channels]) }
}

const NAME: &str = "Corsair Commander Core XT";

/// The fan controller, while it is plugged in.
pub fn plugged() -> Option<Hub> {
    path(|p| p == XT).map(|_| Hub { id: ID, name: crate::hid::reported(VENDOR, XT).unwrap_or("Fan Hub".into()), maker: "Corsair", rings: (0, 0), fans: 0, modes: vec![], rival: "Corsair iCUE", trust: Trust::Untested })
}

impl FanHub for Fans {
    fn name(&self) -> &str { NAME }
    fn duty(&self) -> Option<i32> { self.duty }
    fn forget(&mut self) { self.duty = None; }
    fn set_duty(&mut self, duty: i32) -> Result<(), String> { self.send(duty)?; self.duty = Some(duty); Ok(()) }
    fn speed(&mut self) -> Result<i32, String> { Ok(mean(self.link.speeds()?.into_iter())) }
    fn release(&mut self) -> Result<(), String> { self.duty = None; self.link.software(false) }
    fn keep(&mut self) -> Result<(), String> { match self.duty { Some(d) if self.said.elapsed() >= KEEP => self.send(d), _ => Ok(()) } }
}

// ---- a simulated device, for tests and demo mode ------------------------------

#[derive(Clone, Default)]
pub struct SimCore { pub state: std::sync::Arc<std::sync::Mutex<SimCoreState>> }

pub struct SimCoreState { pub software: bool, pub duties: [u8; 7], pub liquid: Option<f64>, pub gone: bool, open: Option<u8>, answers: std::collections::VecDeque<Vec<u8>> }

impl Default for SimCoreState { fn default() -> Self { SimCoreState { software: false, duties: [70; 7], liquid: Some(31.5), gone: false, open: None, answers: Default::default() } } }

impl Reports for SimCore {
    fn write(&mut self, r: &[u8]) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        if s.gone { return Err("The device is not connected. (1167)".into()); }
        if r[..2] != [0, 8] { return Err("Not a command.".into()); }
        let c = &r[2..];
        let mut a = vec![0; 97];
        a[2] = c[0];
        match (c[0], c[1]) {
            (0x01, 0x03) => s.software = c[3] == 2,
            (0x02, 0x13) => a[4..8].copy_from_slice(&[2, 10, 219, 0]),
            (0x05, 0x01) => s.open = None,
            (0x0D, HANDLE) => if s.open.replace(c[2]).is_some() { a[3] = 3; },
            (0x08, HANDLE) => match s.open {
                Some(0x17) => { a[4] = 6; a[6] = 7; for i in 0..5 { let v = if i == 0 { 28 } else { 18 } * s.duties[i] as u16; a[7 + 2 * i..9 + 2 * i].copy_from_slice(&v.to_le_bytes()); } }
                Some(0x1A) => { a[4] = 9; a[6..14].copy_from_slice(&[7, 7, 7, 7, 7, 7, 1, 1]); }
                Some(0x21) => { a[4] = 0x10; a[6] = 2; a[7] = s.liquid.is_none() as u8; a[8..10].copy_from_slice(&((s.liquid.unwrap_or(0.0) * 10.0) as u16).to_le_bytes()); a[10] = 1; }
                _ => a[3] = 1,
            },
            (0x06, HANDLE) => if !s.software || s.open != Some(0x18) { a[3] = 1; } else {
                if c[2..10] != [31, 0, 0, 0, 7, 0, 7, 0] { return Err(format!("Bad speeds {:02X?}", &c[..12])); }
                for i in 0..7 { let e = &c[9 + 4 * i..]; s.duties[e[0] as usize] = e[2]; }
            },
            _ => a[3] = 5,
        }
        s.answers.push_back(a);
        Ok(())
    }
    fn read(&mut self, _: u32) -> Result<Option<Vec<u8>>, String> { Ok(self.state.lock().unwrap().answers.pop_front()) }
    fn flush(&mut self) { self.state.lock().unwrap().answers.clear(); }
}
