//! NZXT Kraken X42, X52, X62 and X72 (USB 1e71:170e). The protocol facts come from the liquidctl project; see README.
//! The cooler stores a speed for some temperatures of the liquid and follows them by itself. It sends its state without being asked.

use crate::curve::{self, Channel, Point};
use crate::device::Status;
use crate::devices::{About, Cooler, Trust};
use crate::hid::{Hid, Reports};
use crate::util::log;
use crate::usb::VENDOR;
use std::time::Instant;

pub const PRODUCT: u32 = 0x170E;
pub const ABOUT: About = About { name: "NZXT Kraken X42 / X52 / X62 / X72", short: "Kraken X2", family: "Kraken", screen: None, pump: true, fans: true, keeps: true, trust: Trust::Untested };
/// These pumps are not run slower than this, in percent.
const LEAST_PUMP: i32 = 50;
const HOTTEST: i32 = 60;

/// The temperatures it stores a speed for, the same for both channels.
fn steps() -> impl Iterator<Item = i32> { (20..50).chain((50..=HOTTEST).step_by(2)) }

pub struct Kraken { pipe: Box<dyn Reports>, firmware: [u8; 4], curves: [Vec<Point>; 2] }

impl Kraken {
    pub fn new(pipe: Box<dyn Reports>) -> Result<Kraken, String> {
        let mut k = Kraken { pipe, firmware: [0; 4], curves: [vec![], vec![]] };
        let r = k.report()?;
        k.firmware.copy_from_slice(&r[0xB..0xF]);
        if k.firmware[0] < 3 { return Err(format!("The cooler's firmware {} is too old to store a curve. NZXT CAM can update it.", k.version())); }
        log(&format!("{} ready: firmware {}", ABOUT.name, k.version()));
        Ok(k)
    }

    pub fn open() -> Result<Option<Box<dyn Cooler>>, String> {
        let Some(f) = crate::hid::find(VENDOR).into_iter().find(|f| f.product == PRODUCT) else { return Ok(None) };
        Ok(Some(Box::new(Kraken::new(Box::new(Hid::open(&f.path)?))?)))
    }

    fn version(&self) -> String { format!("{}.{}.{}", self.firmware[0], self.firmware[2], self.firmware[3]) }

    /// The next report about its state.
    fn report(&mut self) -> Result<Vec<u8>, String> {
        self.pipe.flush();
        let from = Instant::now();
        while from.elapsed().as_millis() < 3000 {
            match self.pipe.read(1500)? { Some(r) if r.len() > 0xE && r[0] == 4 => return Ok(r), _ => {} }
        }
        Err("The cooler does not report its state.".into())
    }

    fn duty(&self, ch: Channel, t: f64) -> i32 { curve::duty_at(&self.curves[ch as usize], t, if ch == Channel::Pump { LEAST_PUMP } else { 0 }, curve::CRITICAL) }
}

impl Cooler for Kraken {
    fn about(&self) -> About { ABOUT }
    fn detail(&self) -> String { format!("Firmware {}", self.version()) }
    fn status(&mut self) -> Result<Status, String> {
        let r = self.report()?;
        let liquid = r[1] as f64 + r[2] as f64 / 10.0;
        if !crate::cpu::plausible(liquid) { return Err("The cooler reports an invalid temperature.".into()); }
        let rpm = |i: usize| u16::from_be_bytes([r[i], r[i + 1]]) as i32;
        // It does not say what share of the top speed that is, but it is what the curve asks for.
        Ok(Status { liquid, fan_rpm: rpm(3), pump_rpm: rpm(5), pump_duty: self.duty(Channel::Pump, liquid), fan_duty: self.duty(Channel::Fan, liquid) })
    }
    fn set_curve(&mut self, ch: Channel, points: &[Point]) -> Result<(), String> {
        self.curves[ch as usize] = points.to_vec();
        let base = if ch == Channel::Pump { 0xC0 } else { 0x80 };
        for (i, t) in steps().enumerate() {
            let duty = self.duty(ch, t as f64) as u8;
            self.pipe.write(&[0x02, 0x4D, base + i as u8, t as u8, duty])?;
        }
        Ok(())
    }
}
