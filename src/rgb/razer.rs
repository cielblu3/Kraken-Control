//! Razer keyboards, mice, laptops and accessories with Chroma lights.
//! Ported from OpenRGB's RazerController, by Adam Honse and others (GPL-2.0-or-later), which builds on OpenRazer.
//! Left out: headsets with commands of their own, a few early mice and keypads, and devices over Bluetooth.

use super::{parts, Leds, Turns};
use crate::hid::{Found, Reports};
use std::time::Duration;

pub const VENDOR: u32 = 0x1532;
/// A feature report: its id, then 90 bytes.
pub const LENGTH: usize = 91;
/// The most LEDs of a row that fit in one report.
const WIDEST: usize = 25;
/// These take colors only after they are told that a program is in charge.
const NEED_SOFTWARE_MODE: [u32; 3] = [0x0F26, 0x0F07, 0x0068];

/// How a device takes its colors.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Standard, Extended, Linear }
use Kind::*;

#[derive(PartialEq, Debug)]
pub struct Model {
    pub product: u32,
    pub name: &'static str,
    pub kind: Kind,
    /// The number commands carry, which differs between devices.
    transaction: u8,
    /// The light whose brightness is set.
    led: u8,
    pub rows: usize,
    pub columns: usize,
    /// Where it takes commands: interface, or -1 for any, usage page or 0 for any, and usage.
    pub at: &'static [(i32, u16, u16)],
}

/// The model of a found interface, if that is the one that takes commands.
pub fn model(f: &Found) -> Option<&'static Model> {
    let i = f.interface();
    MODELS.iter().find(|m| m.product == f.product).filter(|m| m.at.iter().any(|a| (a.0 == -1 || a.0 == i) && (a.1 == 0 || (a.1, a.2) == f.usage)))
}

pub struct Razer { pipe: Box<dyn Reports>, turns: Turns, model: &'static Model, ready: bool }

impl Razer {
    pub fn new(pipe: Box<dyn Reports>, model: &'static Model) -> Result<Razer, String> { Ok(Razer { pipe, turns: Turns::new(r"Global\RazerLinkReadWriteGuardMutex"), model, ready: false }) }

    /// `size` is what the device is told about the length, which is not always that of `arguments`.
    fn tell(&mut self, class: u8, command: u8, size: usize, arguments: &[u8]) -> Result<(), String> {
        let mut r = [0; LENGTH];
        if self.model.name.starts_with("Razer Leviathan") { r[0] = 7; }
        (r[2], r[6], r[7], r[8]) = (self.model.transaction, size as u8, class, command);
        r[9..9 + arguments.len()].copy_from_slice(arguments);
        r[89] = r[3..89].iter().fold(0, |a, b| a ^ b);
        let pipe = &mut self.pipe;
        self.turns.during(|| pipe.write(&r))?;
        std::thread::sleep(Duration::from_millis(1));
        Ok(())
    }

    /// Nothing here is stored in the device.
    fn prepare(&mut self) -> Result<(), String> {
        let m = self.model;
        if NEED_SOFTWARE_MODE.contains(&m.product) { self.tell(0x00, 0x04, 2, &[3, 0])?; }
        let full = if m.product == 0x0098 { 100 } else { 255 };
        if m.kind == Extended { self.tell(0x0F, 0x04, 3, &[0, m.led, full]) } else { self.tell(0x03, 0x03, 3, &[0, m.led, full]) }
    }
}

impl Leds for Razer {
    fn strips(&self) -> Vec<(String, usize)> { vec![(String::new(), self.model.columns); self.model.rows] }

    fn send(&mut self, colors: &[u32]) -> Result<(), String> {
        if !self.ready { self.prepare()?; self.ready = true; }
        let last = self.model.columns as u8 - 1;
        for (y, row) in colors.chunks(self.model.columns).enumerate() {
            let rgb: Vec<u8> = row.iter().flat_map(|&c| parts(c)).collect();
            let y = y as u8;
            let with = |head: &[u8]| [head, &rgb].concat();
            match self.model.kind {
                Extended => { let a = with(&[0, 0, y, 0, last]); self.tell(0x0F, 0x03, a.len(), &a)?; }
                Standard => { let a = with(&[0xFF, y, 0, last]); self.tell(0x03, 0x0B, a.len(), &a)?; }
                Linear => { let a = with(&[0, last]); self.tell(0x03, 0x0C, 0x32, &a)?; }
            }
        }
        if self.model.kind == Extended { self.tell(0x0F, 0x02, 0x0C, &[0, 0, 8]) } else { self.tell(0x03, 0x0A, 2, &[5, 0]) }
    }

    fn alive(&mut self) -> Result<(), String> { self.pipe.read(0).map(|_| ()) }

    fn about(&mut self) -> String {
        std::thread::sleep(Duration::from_millis(20));
        let answer = self.pipe.read(0).ok().flatten().filter(|a| a.len() == LENGTH).map(|a| match a[1] { 1 => "busy".into(), 2 => "done".into(), 3 => "failed".into(), 4 => "no answer from the device".into(), 5 => "not supported".into(), n => format!("status {n}") });
        format!("{} x {} LEDs, last command: {}", self.model.rows, self.model.columns, answer.unwrap_or("unknown".to_string()))
    }
}

#[rustfmt::skip]
const fn m(product: u32, name: &'static str, kind: Kind, transaction: u8, led: u8, rows: usize, columns: usize, at: &'static [(i32, u16, u16)]) -> Model {
    assert!(rows > 0 && columns > 0 && columns <= WIDEST);
    Model { product, name, kind, transaction, led, rows, columns, at }
}

/// From OpenRGB's device list and detector.
pub static MODELS: [Model; 178] = [
    m(0x0044, "Razer Mamba 2015 (Wired)", Linear, 0x3F, 5, 1, 15, &[(0, 0x1, 2)]),
    m(0x0045, "Razer Mamba (Wireless)", Linear, 0x3F, 5, 1, 15, &[(0, 0x1, 2)]),
    m(0x0046, "Razer Mamba Tournament Edition", Linear, 0x3F, 5, 1, 16, &[(0, 0x1, 2)]),
    m(0x004C, "Razer Diamondback Chroma", Linear, 0x3F, 5, 1, 21, &[(0, 0x1, 2)]),
    m(0x0050, "Razer Naga Hex V2", Standard, 0x3F, 5, 1, 3, &[(0, 0x1, 2)]),
    m(0x0053, "Razer Naga Chroma", Linear, 0x3F, 5, 1, 3, &[(0, 0x1, 2)]),
    m(0x0059, "Razer Lancehead 2017 (Wired)", Extended, 0x3F, 5, 1, 16, &[(0, 0x1, 2)]),
    m(0x005A, "Razer Lancehead 2017 (Wireless)", Extended, 0x3F, 5, 1, 16, &[(0, 0x1, 2)]),
    m(0x005C, "Razer DeathAdder Elite", Extended, 0x3F, 0, 1, 2, &[(0, 0x1, 2)]),
    m(0x0060, "Razer Lancehead Tournament Edition", Extended, 0x3F, 5, 1, 16, &[(0, 0x1, 2)]),
    m(0x0064, "Razer Basilisk", Extended, 0x3F, 5, 1, 2, &[(0, 0x1, 2)]),
    m(0x0065, "Razer Basilisk Essential", Extended, 0x3F, 5, 1, 1, &[(0, 0x1, 2)]),
    m(0x0067, "Razer Naga Trinity", Extended, 0x3F, 5, 1, 3, &[(0, 0x1, 2)]),
    m(0x0068, "Razer Firefly Hyperflux", Extended, 0x3F, 0, 1, 14, &[(0, 0x1, 2)]),
    m(0x0069, "Razer Mamba Hyperflux (Wired)", Extended, 0x3F, 0, 1, 2, &[(0, 0x1, 2)]),
    m(0x006A, "Razer Abyssus Elite DVa Edition", Extended, 0x3F, 5, 1, 1, &[(0, 0x1, 2)]),
    m(0x006B, "Razer Abyssus Essential", Extended, 0x3F, 5, 1, 1, &[(0, 0x1, 2)]),
    m(0x006C, "Razer Mamba Elite", Extended, 0x1F, 0, 1, 20, &[(0, 0x1, 2)]),
    m(0x006E, "Razer DeathAdder Essential", Extended, 0x3F, 5, 1, 2, &[(0, 0x1, 2)]),
    m(0x006F, "Razer Lancehead 2019 (Wireless)", Extended, 0x3F, 5, 1, 16, &[(0, 0x1, 2)]),
    m(0x0070, "Razer Lancehead 2019 (Wired)", Extended, 0x3F, 5, 1, 16, &[(0, 0x1, 2)]),
    m(0x0071, "Razer DeathAdder Essential (White Edition)", Extended, 0x3F, 5, 1, 2, &[(0, 0x1, 2)]),
    m(0x0072, "Razer Mamba 2018 (Wireless)", Extended, 0x3F, 5, 1, 2, &[(0, 0x1, 2)]),
    m(0x0073, "Razer Mamba 2018 (Wired)", Extended, 0x3F, 5, 1, 2, &[(0, 0x1, 2)]),
    m(0x0078, "Razer Viper", Extended, 0x3F, 4, 1, 1, &[(0, 0x1, 2)]),
    m(0x007A, "Razer Viper Ultimate (Wired)", Extended, 0x3F, 5, 1, 1, &[(0, 0x1, 2)]),
    m(0x007B, "Razer Viper Ultimate (Wireless)", Extended, 0x3F, 5, 1, 1, &[(0, 0x1, 2)]),
    m(0x007C, "Razer DeathAdder V2 (Wired)", Extended, 0x3F, 5, 1, 1, &[(0, 0x1, 2)]),
    m(0x007D, "Razer DeathAdder V2 (Wireless)", Extended, 0x3F, 5, 1, 1, &[(0, 0x1, 2)]),
    m(0x007E, "Razer Mouse Dock Chroma", Extended, 0x3F, 5, 1, 1, &[(0, 0x1, 2)]),
    m(0x0084, "Razer DeathAdder V2", Extended, 0x1F, 0, 1, 2, &[(0, 0x1, 2)]),
    m(0x0085, "Razer Basilisk V2", Extended, 0x3F, 5, 1, 2, &[(0, 0x1, 2)]),
    m(0x0086, "Razer Basilisk Ultimate", Extended, 0x1F, 0, 1, 14, &[(0, 0x1, 2)]),
    m(0x0088, "Razer Basilisk Ultimate (Wireless)", Extended, 0x1F, 0, 1, 14, &[(0, 0x1, 2)]),
    m(0x008A, "Razer Viper Mini", Extended, 0x3F, 4, 1, 1, &[(0, 0x1, 2)]),
    m(0x008C, "Razer DeathAdder V2 Mini", Extended, 0x1F, 0, 1, 1, &[(0, 0x1, 2)]),
    m(0x008D, "Razer Naga Left Handed", Extended, 0x1F, 0, 1, 3, &[(0, 0x1, 2)]),
    m(0x008F, "Razer Naga Pro (Wired)", Extended, 0x1F, 5, 1, 3, &[(0, 0x1, 2)]),
    m(0x0090, "Razer Naga Pro (Wireless)", Extended, 0x1F, 5, 1, 3, &[(0, 0x1, 2)]),
    m(0x0091, "Razer Viper 8kHz", Extended, 0x1F, 5, 1, 1, &[(0, 0x1, 2)]),
    m(0x0093, "Razer Naga Classic", Extended, 0x1F, 0, 1, 3, &[(0, 0x1, 2)]),
    m(0x0098, "Razer DeathAdder Essential V2", Extended, 0x1F, 0, 1, 2, &[(0, 0x1, 2)]),
    m(0x0099, "Razer Basilisk V3", Extended, 0x1F, 0, 1, 11, &[(3, 0xC, 1)]),
    m(0x00A3, "Razer Cobra", Extended, 0x1F, 5, 1, 1, &[(0, 0x1, 2)]),
    m(0x00A4, "Razer Mouse Dock Pro", Extended, 0xFF, 0, 1, 9, &[(0, 0x1, 2)]),
    m(0x00A7, "Razer Naga Pro V2 (Wired)", Extended, 0x1F, 0, 1, 2, &[(0, 0x1, 2)]),
    m(0x00A8, "Razer Naga Pro V2 (Wireless)", Extended, 0x1F, 0, 1, 2, &[(0, 0x1, 2)]),
    m(0x00AA, "Razer Basilisk V3 Pro (Wired)", Extended, 0x1F, 0, 1, 13, &[(0, 0x1, 2)]),
    m(0x00AB, "Razer Basilisk V3 Pro (Wireless)", Extended, 0x1F, 0, 1, 13, &[(0, 0x1, 2)]),
    m(0x00AF, "Razer Cobra Pro (Wired)", Extended, 0x1F, 0, 1, 11, &[(0, 0x1, 2)]),
    m(0x00B0, "Razer Cobra Pro (Wireless)", Extended, 0x1F, 0, 1, 11, &[(0, 0x1, 2)]),
    m(0x00B9, "Razer Basilisk V3 X HyperSpeed", Extended, 0x1F, 0, 1, 1, &[(0, 0x1, 2)]),
    m(0x00CB, "Razer Basilisk V3 35K", Extended, 0x1F, 0, 1, 11, &[(3, 0xC, 1)]),
    m(0x00CC, "Razer Basilisk V3 Pro 35K (Wired)", Extended, 0x1F, 0, 1, 13, &[(0, 0x1, 2)]),
    m(0x00CD, "Razer Basilisk V3 Pro 35K (Wireless)", Extended, 0x1F, 0, 1, 13, &[(0, 0x1, 2)]),
    m(0x00D6, "Razer Basilisk V3 Pro 35K Phantom Green Edition (Wired)", Extended, 0x1F, 0, 1, 13, &[(0, 0x1, 2)]),
    m(0x00D7, "Razer Basilisk V3 Pro 35K Phantom Green Edition (Wireless)", Extended, 0x1F, 0, 1, 13, &[(0, 0x1, 2)]),
    m(0x00E2, "Razer Basilisk V4 Pro (Wired)", Extended, 0x1F, 0, 1, 13, &[(3, 0xC, 1)]),
    m(0x00E3, "Razer Basilisk V4 Pro (Wireless)", Extended, 0x1F, 0, 1, 13, &[(3, 0xC, 1)]),
    m(0x00E7, "Razer Naga Pro V3 (Wired)", Extended, 0x1F, 0, 1, 3, &[(-1, 0x1, 3)]),
    m(0x00E8, "Razer Naga Pro V3 (Wireless)", Extended, 0x1F, 0, 1, 3, &[(-1, 0x1, 3)]),
    m(0x00F1, "Razer Mouse Dock V2 Pro", Extended, 0xFF, 0, 1, 8, &[(3, 0xC, 1)]),
    m(0x0203, "Razer BlackWidow Chroma", Standard, 0x3F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x0204, "Razer DeathStalker Chroma", Linear, 0x3F, 5, 1, 12, &[(2, 0x1, 2)]),
    m(0x0205, "Razer Blade Stealth (2016)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0209, "Razer BlackWidow Chroma Tournament Edition", Standard, 0x3F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x020F, "Razer Blade (2016)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0210, "Razer Blade Pro (2016)", Standard, 0x3F, 5, 6, 25, &[(2, 0x1, 2)]),
    m(0x0211, "Razer Blackwidow Chroma Overwatch", Standard, 0x3F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x0215, "Razer Core", Standard, 0x3F, 5, 1, 9, &[(0, 0xFF00, 1)]),
    m(0x0216, "Razer BlackWidow X Chroma", Standard, 0x3F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x021A, "Razer BlackWidow X Chroma Tournament Edition", Standard, 0x3F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x021E, "Razer Ornata Chroma", Extended, 0x3F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x0220, "Razer Blade Stealth (Late 2016)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0221, "Razer BlackWidow Chroma V2", Standard, 0x3F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x0224, "Razer Blade (Late 2016)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0225, "Razer Blade Pro (2017)", Standard, 0x3F, 5, 6, 25, &[(2, 0x1, 2)]),
    m(0x0226, "Razer Huntsman Elite", Extended, 0x3F, 5, 9, 22, &[(2, 0x1, 2)]),
    m(0x0227, "Razer Huntsman", Extended, 0x3F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x0228, "Razer BlackWidow Elite", Extended, 0x1F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x022A, "Razer Cynosa Chroma", Extended, 0x3F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x022B, "Razer Tartarus V2", Extended, 0x1F, 0, 4, 6, &[(2, 0x1, 2)]),
    m(0x022D, "Razer Blade Stealth (2017)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x022F, "Razer Blade Pro (2017 FullHD)", Standard, 0x3F, 5, 6, 25, &[(2, 0x1, 2)]),
    m(0x0232, "Razer Blade Stealth (Late 2017)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0233, "Razer Blade 15 (2018 Advanced)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0234, "Razer Blade Pro (2019)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0239, "Razer Blade Stealth (2019)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x023A, "Razer Blade 15 (2019 Advanced)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x023B, "Razer Blade 15 (2018 Base)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x023F, "Razer Cynosa Lite", Extended, 0x3F, 5, 1, 1, &[(2, 0x1, 2)]),
    m(0x0240, "Razer Blade 15 (2018 Mercury)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0241, "Razer BlackWidow 2019", Extended, 0x1F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x0243, "Razer Huntsman Tournament Edition", Extended, 0x3F, 5, 6, 18, &[(2, 0x1, 2)]),
    m(0x0244, "Razer Tartarus Pro", Extended, 0x1F, 0, 1, 21, &[(2, 0x1, 2)]),
    m(0x0245, "Razer Blade 15 (2019 Mercury)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0246, "Razer Blade 15 (2019 Base)", Standard, 0x3F, 5, 1, 1, &[(2, 0x1, 2)]),
    m(0x024A, "Razer Blade Stealth (Late 2019)", Standard, 0x3F, 5, 1, 1, &[(2, 0x1, 2)]),
    m(0x024C, "Razer Blade Pro (Late 2019)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x024D, "Razer Blade 15 (2019 Studio)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x024E, "Razer Blackwidow V3", Extended, 0x3F, 5, 6, 22, &[(3, 0xC, 1)]),
    m(0x0252, "Razer Blade Stealth (2020)", Standard, 0x3F, 5, 1, 1, &[(2, 0x1, 2)]),
    m(0x0253, "Razer Blade 15 (2020 Advanced)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0255, "Razer Blade 15 (2020 Base)", Standard, 0x3F, 5, 1, 16, &[(2, 0x1, 2)]),
    m(0x0256, "Razer Blade Pro 17 (2020)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0257, "Razer Huntsman Mini", Extended, 0x3F, 5, 5, 15, &[(2, 0x1, 2)]),
    m(0x0258, "Razer BlackWidow V3 Mini (Wired)", Extended, 0x1F, 5, 5, 16, &[(3, 0xC, 1)]),
    m(0x0259, "Razer Blade Stealth (Late 2020)", Standard, 0x3F, 5, 1, 16, &[(2, 0x1, 2)]),
    m(0x025A, "Razer BlackWidow V3 Pro (Wired)", Extended, 0x3F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x025C, "Razer BlackWidow V3 Pro (Wireless)", Extended, 0x3F, 5, 6, 22, &[(3, 0xC, 1)]),
    m(0x025D, "Razer Ornata Chroma V2", Extended, 0x1F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x025E, "Razer Cynosa v2", Extended, 0x1F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x0266, "Razer Huntsman V2 Analog", Extended, 0x3F, 5, 9, 22, &[(3, 0xC, 1)]),
    m(0x0268, "Razer Blade (Late 2020)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x026A, "Razer Book 13 (2020)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x026B, "Razer Huntsman V2 TKL", Extended, 0x3F, 5, 6, 17, &[(3, 0xC, 1)]),
    m(0x026C, "Razer Huntsman V2", Extended, 0x3F, 5, 6, 22, &[(3, 0xC, 1)]),
    m(0x026D, "Razer Blade 15 (2021 Advanced)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x026F, "Razer Blade 15 (2021 Base)", Standard, 0x3F, 5, 1, 16, &[(2, 0x1, 2)]),
    m(0x0271, "Razer BlackWidow V3 Mini (Wireless)", Extended, 0x9F, 5, 5, 16, &[(3, 0xC, 1)]),
    m(0x0276, "Razer Blade 15 (Late 2021 Advanced)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x0279, "Razer Blade Pro 17 (2021)", Standard, 0x3F, 5, 6, 16, &[(2, 0x1, 2)]),
    m(0x027A, "Razer Blade 15 (2021 Base)", Standard, 0x1F, 5, 1, 16, &[(2, 0x1, 2)]),
    m(0x0282, "Razer Huntsman Mini Analog", Extended, 0x1F, 5, 5, 15, &[(3, 0xC, 1)]),
    m(0x0287, "Razer Blackwidow V4", Extended, 0x1F, 5, 8, 23, &[(3, 0x1, 0), (3, 0xC, 1)]),
    m(0x028A, "Razer Blade 15 (2022)", Standard, 0x1F, 0, 6, 16, &[(2, 0x1, 2)]),
    m(0x028D, "Razer Blackwidow V4 Pro", Extended, 0x1F, 5, 8, 23, &[(3, 0x1, 0), (3, 0xC, 1)]),
    m(0x028F, "Razer Ornata V3", Extended, 0x1F, 5, 1, 10, &[(2, 0x1, 2)]),
    m(0x0290, "Razer DeathStalker V2 Pro (Wireless)", Extended, 0x9F, 0, 6, 22, &[(2, 0x1, 2)]),
    m(0x0292, "Razer DeathStalker V2 Pro (Wired)", Extended, 0x9F, 0, 6, 22, &[(3, 0xC, 1)]),
    m(0x0293, "Razer Blackwidow V4 X", Extended, 0x1F, 5, 6, 22, &[(2, 0x1, 2)]),
    m(0x0294, "Razer Ornata V3 X", Extended, 0x1F, 5, 1, 1, &[(2, 0x1, 2)]),
    m(0x0295, "Razer Deathstalker V2", Extended, 0x1F, 5, 6, 22, &[(3, 0xC, 1)]),
    m(0x0296, "Razer DeathStalker V2 Pro TKL (Wireless)", Extended, 0x9F, 0, 6, 17, &[(2, 0x1, 2)]),
    m(0x0298, "Razer DeathStalker V2 Pro TKL (Wired)", Extended, 0x1F, 0, 6, 17, &[(3, 0xC, 1)]),
    m(0x029D, "Razer Blade 14 (2023)", Standard, 0x1F, 0, 6, 16, &[(2, 0x1, 2)]),
    m(0x02A1, "Razer Ornata V3 rev2", Extended, 0x1F, 5, 1, 10, &[(2, 0x1, 2)]),
    m(0x02A2, "Razer Ornata V3 X Rev2", Extended, 0x1F, 5, 1, 1, &[(2, 0x1, 2)]),
    m(0x02A3, "Razer Ornata V3 TKL", Extended, 0x1F, 5, 1, 8, &[(2, 0x1, 2)]),
    m(0x02A5, "Razer Blackwidow V4 75% (Wired)", Extended, 0x1F, 5, 6, 18, &[(3, 0x1, 0)]),
    m(0x02A6, "Razer Huntsman V3 Pro", Extended, 0x3F, 5, 6, 22, &[(3, 0xC, 1)]),
    m(0x02A7, "Razer Huntsman V3 Pro TKL White", Extended, 0x3F, 5, 6, 19, &[(3, 0xC, 1)]),
    m(0x02B3, "Razer Blackwidow V4 Pro 75% (Wired)", Extended, 0x1F, 5, 6, 18, &[(3, 0xC, 1)]),
    m(0x02B4, "Razer Blackwidow V4 Pro 75% (Wireless)", Extended, 0x1F, 5, 6, 18, &[(2, 0x1, 2)]),
    m(0x02D2, "Razer Blackwidow V4 Low Profile TKL (Wireless)", Extended, 0x9F, 5, 6, 18, &[(2, 0x1, 2)]),
    m(0x02D4, "Razer Blackwidow V4 Low Profile TKL (Wired)", Extended, 0x1F, 5, 6, 18, &[(3, 0xC, 1)]),
    m(0x02D5, "Razer Blackwidow V4 TKL (Wireless)", Extended, 0x9F, 5, 6, 18, &[(2, 0x1, 2)]),
    m(0x02D7, "Razer Blackwidow V4 TKL (Wired)", Extended, 0x1F, 5, 6, 18, &[(3, 0xC, 1)]),
    m(0x02E4, "Razer Huntsman V3 HE Magnetic Mini", Extended, 0x3F, 5, 6, 22, &[(3, 0xC, 1)]),
    m(0x0517, "Razer Nommo Chroma", Extended, 0x3F, 5, 2, 24, &[(1, 0x1, 3), (0, 0x1, 0)]),
    m(0x0518, "Razer Nommo Pro", Extended, 0x3F, 5, 2, 8, &[(1, 0x1, 3), (0, 0x1, 0)]),
    m(0x0532, "Razer Leviathan V2", Extended, 0x1F, 0, 2, 9, &[(2, 0xC, 1)]),
    m(0x054A, "Razer Leviathan V2 X", Extended, 0x1F, 0, 1, 14, &[(0, 0xC, 1)]),
    m(0x0A24, "Razer BlackWidow V3 TKL", Extended, 0x3F, 5, 6, 18, &[(2, 0x1, 2)]),
    m(0x0C00, "Razer Firefly", Linear, 0x3F, 5, 1, 15, &[(0, 0x1, 2)]),
    m(0x0C01, "Razer Goliathus", Extended, 0x3F, 0, 1, 1, &[(0, 0x1, 2)]),
    m(0x0C02, "Razer Goliathus Extended", Extended, 0x3F, 0, 1, 1, &[(0, 0x1, 2)]),
    m(0x0C04, "Razer Firefly V2", Extended, 0x3F, 0, 1, 19, &[(0, 0x1, 2)]),
    m(0x0C05, "Razer Strider Chroma", Extended, 0x3F, 0, 1, 19, &[(0, 0x1, 2)]),
    m(0x0C06, "Razer Goliathus Chroma 3XL", Extended, 0x1F, 0, 1, 1, &[(0, 0x1, 2)]),
    m(0x0C08, "Razer Firefly V2 Pro", Extended, 0x1F, 0, 1, 17, &[(0, 0x1, 2)]),
    m(0x0F03, "Razer Tiamat 7.1 V2", Extended, 0x3F, 5, 1, 17, &[(0, 0x0, 0)]),
    m(0x0F07, "Razer Chroma Mug Holder", Linear, 0x3F, 5, 1, 15, &[(0, 0x1, 2)]),
    m(0x0F08, "Razer Base Station Chroma", Extended, 0x3F, 0, 1, 15, &[(0, 0x1, 2)]),
    m(0x0F09, "Razer Chroma HDK", Extended, 0x3F, 0, 4, 16, &[(2, 0x1, 2)]),
    m(0x0F0D, "Razer Laptop Stand Chroma", Extended, 0x1F, 0, 1, 15, &[(0, 0x1, 2)]),
    m(0x0F0E, "Razer Chroma PC Case Lighting Kit", Extended, 0x3F, 5, 2, 16, &[(2, 0x1, 2)]),
    m(0x0F13, "Lian Li O11 Dynamic - Razer Edition", Extended, 0x1F, 0, 4, 16, &[(2, 0x1, 2)]),
    m(0x0F19, "Razer Kraken Kitty Edition", Extended, 0x1F, 5, 1, 4, &[(1, 0x1, 3)]),
    m(0x0F1A, "Razer Core X", Extended, 0x3F, 0, 1, 16, &[(2, 0x1, 2)]),
    m(0x0F1B, "Razer Seiren Emote", Extended, 0x3F, 5, 4, 16, &[(-1, 0xC, 1)]),
    m(0x0F1D, "Razer Mouse Bungee V3 Chroma", Extended, 0x1F, 0, 1, 8, &[(0, 0x1, 2)]),
    m(0x0F20, "Razer Base Station V2 Chroma", Extended, 0x1F, 0, 1, 8, &[(0, 0x1, 2)]),
    m(0x0F21, "Razer Thunderbolt 4 Dock Chroma", Extended, 0x3F, 5, 1, 12, &[(1, 0x1, 3), (-1, 0xC, 1)]),
    m(0x0F26, "Razer Charging Pad Chroma", Extended, 0x1F, 0, 1, 10, &[(0, 0xC, 1)]),
    m(0x0F28, "Razer Raptor 27 (165 Hz)", Extended, 0x1F, 0, 1, 12, &[(0, 0xC, 1)]),
    m(0x0F2B, "Razer Laptop Stand Chroma V2", Extended, 0x1F, 0, 1, 15, &[(0, 0x1, 2)]),
    m(0x0F52, "Razer Thunderbolt 5 Dock Chroma", Extended, 0x3F, 5, 1, 12, &[(-1, 0xC, 1)]),
];
