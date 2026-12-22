//! NZXT's lighting controllers: Hue 2, Smart Device V2, RGB & Fan Controller, RGB Controller, and the lights of the Kraken X3.
//! The fans on them are left alone. The Kraken Elite V2 has a driver of its own, in device.rs.
//! Ported from OpenRGB's NZXTHue2Controller, by Adam Honse and others (GPL-2.0-or-later).

use super::{parts, Leds};
use crate::hid::{ask, Reports};

pub const VENDOR: u32 = crate::usb::VENDOR;
/// Reports are 64 bytes, and their first byte is their id.
const LENGTH: usize = 64;
/// The most LEDs of a channel that can have colors of their own, and how many go in one report.
const MOST: usize = 40;
const PER_REPORT: usize = 20;
const ACCESSORIES: usize = 6;

#[derive(PartialEq, Debug)]
pub struct Model { pub product: u32, pub name: &'static str, pub channels: usize }

const fn m(product: u32, name: &'static str, channels: usize) -> Model { Model { product, name, channels } }
static MODELS: [Model; 17] = [
    m(0x2001, "NZXT Hue 2", 4), m(0x2002, "NZXT Hue 2 Ambient", 2), m(0x2006, "NZXT Smart Device V2", 2), m(0x200D, "NZXT Smart Device V2", 2), m(0x200F, "NZXT Smart Device V2", 2),
    m(0x2009, "NZXT RGB & Fan Controller", 2), m(0x2010, "NZXT RGB & Fan Controller", 2), m(0x200E, "NZXT RGB & Fan Controller", 2), m(0x2011, "NZXT RGB & Fan Controller", 6),
    m(0x2019, "NZXT RGB & Fan Controller", 6), m(0x2020, "NZXT RGB & Fan Controller", 6), m(0x201F, "NZXT RGB & Fan Controller", 6), m(0x2022, "NZXT RGB & Fan Controller 2024", 6),
    m(0x2012, "NZXT RGB Controller", 3), m(0x2021, "NZXT RGB Controller", 3), m(0x2007, "NZXT Kraken X3 Lights", 3), m(0x2014, "NZXT Kraken X3 RGB Lights", 3),
];
pub fn model(product: u32) -> Option<&'static Model> { MODELS.iter().find(|m| m.product == product) }

/// The LEDs of an accessory, by the number the controller gives it.
fn leds(accessory: u8) -> usize {
    match accessory {
        0x01 | 0x04 | 0x0A => 10,
        0x02 | 0x05 | 0x0B | 0x0C | 0x10 | 0x17..=0x19 => 8,
        0x06 => 6,
        0x08 => 14,
        0x09 => 15,
        0x11 => 1,
        0x13 | 0x14 => 18,
        0x15 | 0x16 => 20,
        0x1C => 16,
        0x1D..=0x1F | 0x2A => 24,
        _ => 0,
    }
}

pub struct Hue { pipe: Box<dyn Reports>, leds: Vec<usize>, about: String }

impl Hue {
    pub fn new(mut pipe: Box<dyn Reports>, m: &Model) -> Result<Hue, String> {
        let mut question = [0; LENGTH];
        question[..2].copy_from_slice(&[0x20, 0x03]);
        // It reports on its fans all the time, so others arrive in between.
        let a = ask(&mut *pipe, &question, 3000, |a| a.len() >= 15 + ACCESSORIES * m.channels && a[..2] == [0x21, 0x03])?.ok_or("The controller did not say what is connected to it. Close NZXT CAM if it is open.")?;
        let list = &a[15..15 + ACCESSORIES * m.channels];
        let about = format!("accessories {}", list.chunks(ACCESSORIES).map(|c| c.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(", "));
        let leds: Vec<usize> = list.chunks(ACCESSORIES).map(|c| c.iter().map(|&b| leds(b)).sum::<usize>().min(MOST)).collect();
        if leds.iter().all(|n| *n == 0) { return Err(format!("The controller reports no lights this app knows ({about}).")); }
        Ok(Hue { pipe, leds, about })
    }

    fn tell(&mut self, command: &[u8]) -> Result<(), String> {
        let mut r = [0; LENGTH];
        r[..command.len()].copy_from_slice(command);
        self.pipe.write(&r)
    }
}

impl Leds for Hue {
    fn strips(&self) -> Vec<(String, usize)> { self.leds.iter().enumerate().filter(|c| *c.1 > 0).map(|(c, &n)| (format!("Channel {}", c + 1), n)).collect() }

    fn send(&mut self, colors: &[u32]) -> Result<(), String> {
        let mut rest = colors;
        for c in 0..self.leds.len() {
            let (own, next) = rest.split_at(self.leds[c]);
            rest = next;
            if own.is_empty() { continue; }
            for (group, part) in own.chunks(PER_REPORT).enumerate() {
                let mut r = vec![0x22, 0x10 | group as u8, 1 << c, 0];
                r.extend(part.iter().flat_map(|&c| { let [r, g, b] = parts(c); [g, r, b] }));
                self.tell(&r)?;
            }
            self.tell(&[0x22, 0xA0, 1 << c, 0, 0x01, 0, 0, 0x28, 0, 0, 0x80, 0, 0x32, 0, 0, 0x01])?;
        }
        Ok(())
    }

    /// Reading fails once it is unplugged, and is over at once while nothing is waiting.
    fn alive(&mut self) -> Result<(), String> { self.pipe.read(1).map(|_| ()) }

    fn about(&mut self) -> String { self.about.clone() }
}
