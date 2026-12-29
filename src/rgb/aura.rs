//! Strips and fans on the addressable headers of ASUS motherboards with an Aura USB controller. The lights on the
//! board itself, a Polymo panel and 12 V headers are not run from here. Nothing is stored on the board.
//! The commands come from OpenRGB's AsusAuraUSBController, by Martin Hartl and the OpenRGB contributors
//! (GPL-2.0-or-later), the layout of controllers with more than four headers from Coolwave
//! (https://github.com/xnixy/coolwave).

use super::{openrgb::Counted, parts, Leds};
use crate::hid::{ask, Found, Reports};
use std::time::Duration;

pub const VENDOR: u32 = 0x0B05;
/// Motherboard controllers, which all speak this protocol.
const PRODUCTS: [u32; 5] = [0x18F3, 0x1939, 0x19AF, 0x1AA6, 0x1BED];
const REPORT: u8 = 0xEC;
const LENGTH: usize = 65;
/// What firmware calls the channel of the first addressable header, if it lists its channels.
const HEADER: u8 = 0x20;
/// LEDs in one report.
const PER_REPORT: usize = 20;
const HEADERS: usize = 4;
/// The most LEDs on a header.
pub const MOST: usize = 120;

/// The interface that takes the commands. 19AF has several.
pub fn takes(f: &Found) -> bool { f.vendor == VENDOR && PRODUCTS.contains(&f.product) && (f.product != 0x19AF || f.usage == (0xFF72, 0xA1)) }

struct Header {
    /// Where it takes its colors.
    to: u8,
    /// Its effect channel, which has to be told that the app sends the colors.
    channel: Option<u8>,
    /// As counted by the user. A header without any is not touched.
    leds: usize,
    taken: bool,
    sent: Vec<u32>,
}

pub struct Board {
    pipe: Box<dyn Reports>,
    headers: Vec<Header>,
    /// Newer controllers do without the switch older ones need.
    newer: bool,
    switched: bool,
    about: String,
}

impl Board {
    /// Asks the controller what it has, and leaves the lights alone.
    pub fn new(pipe: Box<dyn Reports>, leds: &[usize]) -> Result<Board, String> {
        let mut b = Board { pipe, headers: vec![], newer: false, switched: false, about: String::new() };
        let version = b.ask(&[REPORT, 0x82], 0x02)?.map(|r| r[2..18].iter().take_while(|&&c| c != 0).map(|&c| c as char).collect::<String>()).unwrap_or_default();
        let table = b.ask(&[REPORT, 0xB0], 0x30)?.ok_or("The motherboard's light controller did not say what it has.")?[4..64].to_vec();
        // Six bytes for each header: whether it is there, what it is, and its LEDs.
        let count = (table[0x02] as usize).min(8);
        let mut found = vec![];
        for i in 0..count {
            let h = &table[3 + 6 * i..9 + 6 * i];
            match h[1] {
                _ if h[0] == 0 && count > HEADERS => {}
                0 => found.push(i as u8),
                // A Polymo panel or a cooler's connector.
                _ => b.newer = true,
            }
        }
        found.truncate(HEADERS);
        b.newer |= count > HEADERS;
        let kinds = b.kinds()?;
        // Firmware that lists its channels calls header n 0x20 + n. Any other, such as a panel's, is never touched.
        // On the rest, one for the board's own lights comes first if it has any, but AULA3-AR32 starts with the headers.
        let board = (count > HEADERS || (table[0x1B] > 0 && !version.starts_with("AULA3-AR32"))) as u8;
        b.headers = found.iter().enumerate().map(|(i, &to)| Header {
            to, leds: leds.get(i).copied().unwrap_or(0).min(MOST), taken: false, sent: vec![],
            channel: if kinds.is_empty() { Some(to + board) } else { kinds.iter().find(|k| k.1 == HEADER + to).map(|k| k.0) },
        }).collect();
        b.about = format!("{version}, addressable headers {found:?} on channels {:?}, LEDs {:?}, all channels {kinds:02X?}, table {table:02X?}",
            b.headers.iter().map(|h| h.channel).collect::<Vec<_>>(), b.headers.iter().map(|h| h.leds).collect::<Vec<_>>());
        if b.headers.is_empty() { return Err("The motherboard's light controller reports no addressable RGB headers.".into()); }
        Ok(b)
    }

    fn write(&mut self, r: &[u8]) -> Result<(), String> {
        let mut buf = [0; LENGTH];
        buf[..r.len()].copy_from_slice(r);
        self.pipe.write(&buf)
    }

    /// Asks a question and gives the answer, always of full length.
    fn ask(&mut self, r: &[u8], answer: u8) -> Result<Option<Vec<u8>>, String> {
        let mut buf = [0; LENGTH];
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
            self.write(&[REPORT, 0x31, c])?;
            let mut q = [0; LENGTH];
            (q[0], q[1]) = (REPORT, 0xB1);
            match ask(&mut *self.pipe, &q, 300, |a| a.len() > 5 && a[0] == REPORT && a[1] == 0x31)? {
                Some(a) if a[2] == c && a[3] != 0 => v.push((c, a[3])),
                _ => break,
            }
        }
        Ok(v)
    }

    /// Turns the controller's own effects off on a header, so that it shows what the app sends.
    fn take(&mut self, i: usize) -> Result<(), String> {
        if !self.newer && !self.switched {
            self.write(&[REPORT, 0x52, 0x53, 0x00, 0x01])?;
            let _ = self.pipe.read(100)?;
            std::thread::sleep(Duration::from_millis(50));
        }
        self.switched = true;
        if let Some(c) = self.headers[i].channel { self.write(&[REPORT, 0x35, c, 0, 0, 0xFF])?; }
        self.headers[i].taken = true;
        Ok(())
    }

    fn colors(&mut self, to: u8, leds: &[u32]) -> Result<(), String> {
        const LAST: u8 = 0x80;
        let count = leds.chunks(PER_REPORT).count();
        for (i, part) in leds.chunks(PER_REPORT).enumerate() {
            let mut r = vec![REPORT, 0x40, to | if i + 1 == count { LAST } else { 0 }, (i * PER_REPORT) as u8, part.len() as u8];
            r.extend(part.iter().flat_map(|&c| parts(c)));
            self.write(&r)?;
        }
        Ok(())
    }
}

impl Leds for Board {
    fn strips(&self) -> Vec<(String, usize)> { self.headers.iter().enumerate().map(|(i, h)| (format!("Header {}", i + 1), h.leds)).collect() }
    fn counted(&self) -> Vec<Counted> { (0..self.headers.len()).map(|i| Counted { name: format!("Header {}", i + 1), strip: i, most: MOST }).collect() }

    fn send(&mut self, colors: &[u32]) -> Result<(), String> {
        let mut rest = colors;
        for i in 0..self.headers.len() {
            let (own, next) = rest.split_at(self.headers[i].leds);
            rest = next;
            if own.is_empty() || self.headers[i].sent == own { continue; }
            let to = self.headers[i].to;
            if self.headers[i].taken { self.colors(to, own)?; } else {
                self.take(i)?;
                // Dark beyond the end: more may have been lit before somebody counted fewer.
                let mut all = own.to_vec();
                all.resize(MOST, 0);
                self.colors(to, &all)?;
            }
            self.headers[i].sent = own.to_vec();
        }
        Ok(())
    }

    /// The board is soldered in, but its controller restarts after sleep.
    fn alive(&mut self) -> Result<(), String> { self.write(&[REPORT, 0x82]) }

    fn about(&mut self) -> String { self.about.clone() }
}
