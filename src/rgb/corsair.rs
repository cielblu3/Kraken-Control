//! Corsair Lighting Node devices and the Commander Pro.
//! Ported from OpenRGB's CorsairLightingNodeController, by Adam Honse (GPL-2.0-or-later).

use super::{parts, Leds, Turns};
use crate::hid::Reports;

pub const VENDOR: u32 = 0x1B1C;
/// Reports are 64 bytes, after the id 0 that Windows wants.
const LENGTH: usize = 65;
/// The most LEDs a channel can have.
pub const MOST: usize = 204;

const FIRMWARE: u8 = 0x02;
const DIRECT: u8 = 0x32;
const COMMIT: u8 = 0x33;
const PORT_STATE: u8 = 0x38;
/// The computer sets the colors, not the device.
const SOFTWARE: u8 = 2;
/// LEDs in one report, which holds one of red, green and blue.
const PER_REPORT: usize = 50;

#[derive(PartialEq, Debug)]
pub struct Model { pub product: u32, pub name: &'static str, pub channels: usize }

const fn m(product: u32, name: &'static str, channels: usize) -> Model { Model { product, name, channels } }
static MODELS: [Model; 7] = [
    m(0x0C1A, "Corsair Lighting Node Core", 1), m(0x0C0B, "Corsair Lighting Node Pro", 2), m(0x0C10, "Corsair Commander Pro", 2), m(0x0C1E, "Corsair LS100 Lighting Kit", 1),
    m(0x1D00, "Corsair Obsidian 1000D", 2), m(0x1D04, "Corsair SPEC-OMEGA RGB", 2), m(0x0C23, "Corsair LT100", 2),
];
pub fn model(product: u32) -> Option<&'static Model> { MODELS.iter().find(|m| m.product == product) }

pub struct Node { pipe: Box<dyn Reports>, turns: Turns, leds: Vec<usize>, firmware: String }

impl Node {
    pub fn new(pipe: Box<dyn Reports>, m: &Model, leds: &[usize]) -> Result<Node, String> {
        let mut n = Node { pipe, turns: Turns::new(r"Global\CorsairLinkReadWriteGuardMutex"), leds: (0..m.channels).map(|c| leds.get(c).copied().unwrap_or(0).min(MOST)).collect(), firmware: "firmware unknown".into() };
        if let Some(a) = n.tell(&[FIRMWARE])?.filter(|a| a.len() > 4) { n.firmware = format!("firmware {}.{}.{}", a[2], a[3], a[4]); }
        Ok(n)
    }

    /// Sends a command. The device answers each, and is not asked for more before that.
    fn tell(&mut self, command: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let mut r = [0; LENGTH];
        r[1..=command.len()].copy_from_slice(command);
        let pipe = &mut self.pipe;
        self.turns.during(|| { pipe.write(&r)?; pipe.read(15) })
    }
}

impl Leds for Node {
    fn strips(&self) -> Vec<(String, usize)> { self.leds.iter().enumerate().filter(|c| *c.1 > 0).map(|(c, &n)| (format!("Channel {}", c + 1), n)).collect() }

    fn send(&mut self, colors: &[u32]) -> Result<(), String> {
        let mut rest = colors;
        for c in 0..self.leds.len() {
            let (own, next) = rest.split_at(self.leds[c]);
            rest = next;
            if own.is_empty() { continue; }
            self.tell(&[PORT_STATE, c as u8, SOFTWARE])?;
            for (k, part) in own.chunks(PER_REPORT).enumerate() {
                for color in 0..3 {
                    let mut r = vec![DIRECT, c as u8, (k * PER_REPORT) as u8, part.len() as u8, color as u8];
                    r.extend(part.iter().map(|&c| parts(c)[color]));
                    self.tell(&r)?;
                }
            }
        }
        self.tell(&[COMMIT, 0xFF]).map(|_| ())
    }

    /// Without a word for 20 seconds, the device goes back to its own lighting.
    fn alive(&mut self) -> Result<(), String> { self.tell(&[COMMIT, 0xFF]).map(|_| ()) }

    fn about(&mut self) -> String { format!("{}, LEDs {:?}", self.firmware, self.leds) }
}
