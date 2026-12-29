//! The devices that only have lights: what they are called, where they are listed and what can be done with them.
//! The drivers in this folder draw each LED themselves. They are ports of OpenRGB's
//! (https://openrgb.org, GPL-2.0-or-later), by Adam Honse and the OpenRGB contributors; see each file.
//! Another maker's driver needs a list of its devices, and a `Leds` that sends them their colors.
//! `openrgb` runs OpenRGB's own drivers, for all the devices that none here knows.
//! `lamparray` runs whatever is left and follows the standard behind Windows' Dynamic Lighting.
//! A device that runs effects itself, such as those of `keychron` and `sapphire`, is a `Lamp` of its own.
//!
//! Finding devices only reads the list Windows keeps. A device is opened once its lights are run from here.

pub mod aura;
pub mod corsair;
pub mod lamparray;
pub mod nzxt;
pub mod openrgb;
pub mod ram;
pub mod razer;

use crate::devices::Trust;
use crate::glow::{Info, Lamp};
use crate::hid::{Feature, Found, Hid, Reports};
use crate::light::{Light, Mode};
use crate::util::*;
use crate::win::*;
use std::sync::Mutex;

/// Most LEDs of one strip or row that the window draws and paints one by one. Longer ones are stretched.
pub const DRAWN: usize = 24;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Maker { Keychron, Sapphire, Razer(&'static razer::Model), Corsair(&'static corsair::Model), Nzxt(&'static nzxt::Model), Memory, OpenRgb(&'static openrgb::Model), LampArray, Aura }

/// A device that is plugged in.
#[derive(Clone, PartialEq, Debug)]
pub struct Device {
    /// Its USB ids, such as 1532:0221, or a name such as ram::ID. Two of the same kind count as one.
    pub id: String,
    pub name: String,
    pub maker: Maker,
}

/// What the devices are listed under.
#[derive(PartialEq, PartialOrd, Clone, Copy, Debug)]
pub enum Group { Cooling, Inside, Desk }

impl Group {
    pub fn name(self) -> &'static str { match self { Group::Cooling => "Cooling", Group::Inside => "Inside the PC", Group::Desk => "On the Desk" } }
}

/// How a device's lights lie, for the preview.
#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Surface {
    /// The strips or rows it reports.
    Strips,
    /// The keys in keychron::KEYS.
    Keys,
    /// One strip with one color.
    Bar,
}

impl Device {
    fn new(id: &str, name: String, maker: Maker) -> Device { Device { id: id.into(), name, maker } }

    pub fn group(&self) -> Group {
        match self.maker { Maker::Keychron | Maker::Razer(_) | Maker::LampArray => Group::Desk, Maker::OpenRgb(m) if !m.inside() => Group::Desk, _ => Group::Inside }
    }
    pub fn surface(&self) -> Surface { match self.maker { Maker::Keychron => Surface::Keys, Maker::Sapphire => Surface::Bar, _ => Surface::Strips } }

    /// Its name where there is little room.
    pub fn short(&self) -> String {
        match self.maker { Maker::Keychron => self.name.trim_start_matches("Keychron ").into(), Maker::Sapphire => "Graphics Card".into(), _ => self.name.clone() }
    }
    /// What the user would call it in a sentence.
    pub fn called(&self) -> &str { match self.maker { Maker::Keychron => "keyboard", Maker::Sapphire => "graphics card", _ => &self.name } }
    /// What it can do, as tags.
    pub fn tags(&self) -> Vec<&'static str> {
        match self.maker { Maker::Keychron => vec!["Key Lighting"], Maker::Sapphire => vec!["Card Lighting"], Maker::OpenRgb(_) => vec!["LED Lighting", "OpenRGB Driver"], Maker::LampArray => vec!["LED Lighting", "Dynamic Lighting"], _ => vec!["LED Lighting"] }
    }
    pub fn trust(&self) -> Trust {
        // Of the memory and the keyboards, one of each has been tried.
        match self.maker {
            Maker::Keychron if self.name.contains("V1 Max") => Trust::Confirmed,
            Maker::Memory if self.name.contains("DDR5 CMH") => Trust::Confirmed,
            Maker::Sapphire => Trust::Confirmed,
            _ => Trust::Untested,
        }
    }
    /// The checkbox that has this app run its lights.
    pub fn switch(&self) -> &'static str {
        match self.maker { Maker::Keychron => "Run the Keyboard's Lights", Maker::Sapphire => "Run the Card's Lights", _ => "Run This Device's Lights" }
    }
    /// The effects it runs itself or that only it has, and their heading. None for a device whose effects this app draws.
    pub fn own_effects(&self) -> Option<(&'static str, Vec<Mode>)> {
        match self.maker {
            Maker::Keychron => Some(("KEYBOARD EFFECTS", crate::keychron::MODES.to_vec())),
            Maker::Sapphire => Some(("CARD EFFECTS", crate::sapphire::MODES.to_vec())),
            _ => None,
        }
    }
    /// It stays powered while the PC sleeps, and its lights can be put out then.
    pub fn sleeps(&self) -> bool { self.maker == Maker::Memory }

    /// Channels whose LEDs somebody has to count, as the device cannot. OpenRGB's drivers only tell once they run, see glow::Info.
    pub fn counted(&self) -> usize { if let Maker::Corsair(m) = self.maker { m.channels } else { 0 } }

    /// The maker's program, which has to be closed.
    pub fn rival(&self) -> &'static str { match self.maker { Maker::Keychron => "Keychron Launcher", Maker::Sapphire => "Sapphire TriXX", Maker::Razer(_) => "Razer Synapse", Maker::Corsair(_) | Maker::Memory => "Corsair iCUE", Maker::Nzxt(_) => "NZXT CAM", Maker::OpenRgb(m) => m.rival(), Maker::LampArray => "the maker's lighting program", Maker::Aura => "ASUS Armoury Crate" } }

    /// What to know before running its lights from here, or while they are.
    pub fn advice(&self, on: bool) -> String {
        if self.maker == Maker::Keychron {
            return if on { "Works by cable or with the 2.4 GHz receiver, not over Bluetooth. Unchecked, it keeps this lighting until it is switched off." }
                else { "Runs the keys' lighting by cable or 2.4 GHz receiver. Close Keychron Launcher first. Nothing is stored in the keyboard." }.into();
        }
        if self.maker == Maker::Sapphire {
            return "Goes through AMD's driver, so nothing else has to be installed. Close Sapphire TriXX first. Unchecked, the app no longer changes the card's lights.".into();
        }
        if self.maker == Maker::Memory {
            return "Close Corsair iCUE and other lighting programs first. The lights share a bus with the chips that hold the memory's settings. \
                The app never uses those chips' addresses, but some PCs had trouble starting after other lighting programs used that bus. Goes through the Halcyon Control Service, and saves nothing in the memory.".into();
        }
        if self.maker == Maker::Aura {
            const PANEL: &str = "On a board with a Polymo panel, the panel went dark while its headers were run from here, until the PC was shut down and started again.";
            return if on { format!("Runs the addressable RGB headers only. A header is left alone while it has 0 LEDs. {PANEL}") }
                else { format!("Runs the addressable RGB headers of the motherboard, not the lights on the board itself. {PANEL} Close ASUS Armoury Crate first. The app saves nothing on the board.") };
        }
        if let (Maker::LampArray, false) = (self.maker, on) {
            return "Follows the standard behind Windows' Dynamic Lighting. First turn off Use Dynamic Lighting on My Devices in Windows Settings > Personalization > Dynamic Lighting, and close the maker's lighting program. Unchecked, the device goes back to its own lighting.".into();
        }
        if let (Maker::OpenRgb(m), false) = (self.maker, on) {
            let maybe = if m.product.is_none() { " Not every device of this kind has lights, and only turning it on tells." } else { "" };
            return format!("Close {} first, and OpenRGB if you have it. OpenRGB's driver for this device then runs in the background while the app does.{maybe}", self.rival());
        }
        let count = if self.counted() > 0 { " It cannot tell how many LEDs are connected, so set them here; the arrow keys change a number by one." } else { "" };
        if on { format!("Please report how it goes, with the diagnostic report.{count}") } else { format!("Close {} first. The app saves nothing in the device.", self.rival()) }
    }
}

/// What a found interface belongs to, if a driver knows it and it is the one that takes commands.
fn known(vendor: u32, f: &Found) -> Option<Device> {
    let maker = match vendor {
        razer::VENDOR => Maker::Razer(razer::model(f)?),
        corsair::VENDOR => Maker::Corsair(corsair::model(f.product)?),
        nzxt::VENDOR => Maker::Nzxt(nzxt::model(f.product)?),
        aura::VENDOR if aura::takes(f) => Maker::Aura,
        _ => return None,
    };
    Some(Device { id: usb_id(vendor, f.product), name: openrgb::listed(vendor, f.product).or_else(|| f.called()).unwrap_or_else(|| unnamed(vendor, f.product)), maker })
}

/// For a device that does not say what it is.
fn unnamed(vendor: u32, product: u32) -> String { format!("Lights {}", usb_id(vendor, product)) }

fn usb_id(vendor: u32, product: u32) -> String { format!("{vendor:04x}:{product:04x}") }

/// The devices OpenRGB has a driver for, of those that are plugged in as HID or as another kind of USB device.
pub fn for_openrgb(hid: &[Found], usb: &[(u32, u32)]) -> Vec<Device> {
    let hid = hid.iter().filter_map(|f| { let m = openrgb::model(f)?; Some(Device { id: usb_id(f.vendor, f.product), name: m.label().or_else(|| f.called()).unwrap_or_else(|| unnamed(f.vendor, f.product)), maker: Maker::OpenRgb(m) }) });
    let usb = usb.iter().filter_map(|&(v, p)| { let m = openrgb::usb_model(v, p)?; Some(Device { id: usb_id(v, p), name: m.label().or_else(|| crate::usb::described(v, p)).unwrap_or_else(|| unnamed(v, p)), maker: Maker::OpenRgb(m) }) });
    let mut v: Vec<Device> = vec![];
    for d in hid.chain(usb) { if !v.iter().any(|o| o.id == d.id) { v.push(d); } }
    v
}

/// The devices with standard lights that no other driver knows.
pub fn for_windows(hid: &[Found], known: &[Device]) -> Vec<Device> {
    let mut v: Vec<Device> = vec![];
    for f in hid {
        let Some(name) = lamparray::name(f) else { continue };
        let id = usb_id(f.vendor, f.product);
        if !known.iter().chain(&v).any(|o| o.id == id) { v.push(Device { id, name, maker: Maker::LampArray }); }
    }
    v
}

/// A device is still plugged in.
fn there(vendor: u32, product: u32) -> bool { crate::usb::plugged().contains(&(vendor, product)) || crate::hid::plugged().contains(&(vendor, product)) }

fn interfaces() -> Vec<(Device, String)> {
    [razer::VENDOR, corsair::VENDOR, nzxt::VENDOR, aura::VENDOR].into_iter().flat_map(|v| crate::hid::find(v).into_iter().filter_map(move |f| Some((known(v, &f)?, f.path)))).collect()
}

/// The devices plugged in now that a driver knows. The keyboard and the graphics card come first.
pub fn plugged() -> Vec<Device> {
    let mut v: Vec<Device> = vec![];
    for (d, _) in interfaces() { if !v.iter().any(|o| o.id == d.id) { v.push(d); } }
    let keyboard = crate::keychron::plugged();
    let hid = crate::hid::all();
    if openrgb::exe().is_some() {
        for d in for_openrgb(&hid, &crate::usb::plugged()) { if !v.iter().any(|o| o.id == d.id) { v.push(d); } }
    }
    v.extend(for_windows(&hid, &v));
    if keyboard.is_some() { v.retain(|d| !d.id.starts_with("3434:")); }
    v.extend(ram::plugged().map(|name| Device { id: ram::ID.into(), name, maker: Maker::Memory }));
    v.sort_by(|a, b| a.name.cmp(&b.name));
    first(keyboard, crate::sapphire::plugged()).chain(v).collect()
}

fn first(keyboard: Option<String>, card: Option<String>) -> impl Iterator<Item = Device> {
    keyboard.map(|n| Device::new(crate::keychron::ID, n, Maker::Keychron)).into_iter().chain(card.map(|n| Device::new(crate::sapphire::ID, n, Maker::Sapphire)))
}

/// Opens a device by its id. `leds` is how many LEDs each channel has, for those that cannot tell.
pub fn open(id: &str, leds: &[usize]) -> Result<Option<Box<dyn Lamp>>, String> {
    if id == crate::keychron::ID { return crate::keychron::open(); }
    if id == crate::sapphire::ID { return crate::sapphire::open(); }
    if id == ram::ID {
        let Some(name) = ram::plugged() else { return Ok(None) };
        let d = Device { id: id.into(), name, maker: Maker::Memory };
        return match ram::Ram::open() { Ok(r) => Ok(Some(Drawn::boxed(&d, Box::new(r)))), Err(e) => { note(id, &e); Err(e) } };
    }
    if let Some(d) = plugged().into_iter().find(|d| d.id == id && matches!(d.maker, Maker::OpenRgb(_))) {
        let Some((v, p)) = id.split_once(':').and_then(|(v, p)| Some((u32::from_str_radix(v, 16).ok()?, u32::from_str_radix(p, 16).ok()?))) else { return Ok(None) };
        return match openrgb::open(v, p, leds, Box::new(move || there(v, p))) { Ok(r) => Ok(Some(Drawn::boxed(&d, Box::new(r)))), Err(e) => { note(id, &e); Err(e) } };
    }
    if let Some(d) = plugged().into_iter().find(|d| d.id == id && d.maker == Maker::LampArray) {
        let Some(f) = crate::hid::all().into_iter().find(|f| f.usage == lamparray::USAGE && usb_id(f.vendor, f.product) == id) else { return Ok(None) };
        return match Feature::open(&f.path).and_then(|p| lamparray::LampArray::new(Box::new(p))) { Ok(l) => Ok(Some(Drawn::boxed(&d, Box::new(l)))), Err(e) => { note(id, &e); Err(e) } };
    }
    let mut problem = None;
    for (d, path) in interfaces().into_iter().filter(|d| d.0.id == id) {
        let pipe: Result<Box<dyn Reports>, String> = match d.maker {
            Maker::Razer(_) => Feature::open(&path).map(|f| Box::new(f) as _),
            _ => Hid::open(&path).map(|h| Box::new(h) as _),
        };
        match pipe.and_then(|p| start(&d, p, leds)) { Ok(l) => return Ok(Some(l)), Err(e) => problem = Some(e) }
    }
    problem.map_or(Ok(None), Err)
}

/// Gets a device ready to be lit.
pub fn start(d: &Device, pipe: Box<dyn Reports>, leds: &[usize]) -> Result<Box<dyn Lamp>, String> {
    let r = match d.maker {
        Maker::Razer(m) => razer::Razer::new(pipe, m).map(|x| Drawn::boxed(d, Box::new(x))),
        Maker::Corsair(m) => corsair::Node::new(pipe, m, leds).map(|x| Drawn::boxed(d, Box::new(x))),
        Maker::Nzxt(m) => nzxt::Hue::new(pipe, m).map(|x| Drawn::boxed(d, Box::new(x))),
        Maker::Aura => aura::Board::new(pipe, leds).map(|x| Drawn::boxed(d, Box::new(x))),
        Maker::Memory | Maker::Keychron | Maker::Sapphire | Maker::OpenRgb(_) | Maker::LampArray => return Err("These lights are not reached this way.".into()),
    };
    if let Err(e) = &r { note(&d.id, e); }
    r
}

/// What the devices last said, for the diagnostic report.
static LAST: Mutex<Vec<(String, String)>> = Mutex::new(vec![]);
fn note(id: &str, text: &str) {
    let mut v = LAST.lock().unwrap();
    if v.iter().any(|l| l.0 == id && l.1 == text) { return; }
    log(&format!("{id}: {text}"));
    v.retain(|l| l.0 != id);
    v.push((id.into(), text.into()));
}
pub fn last() -> Vec<String> { LAST.lock().unwrap().iter().map(|(id, t)| format!("{id}: {t}")).collect() }

/// LEDs that take a color each.
pub trait Leds: Send {
    /// The strips or rows, and how many LEDs each has. A name is empty when the rows make one surface.
    fn strips(&self) -> Vec<(String, usize)>;
    /// Shows a color on every LED, strip after strip.
    fn send(&mut self, colors: &[u32]) -> Result<(), String>;
    /// Called every few seconds. Fails when the device is gone.
    fn alive(&mut self) -> Result<(), String>;
    /// What the device said about itself, or about the last command.
    fn about(&mut self) -> String;
    /// Strips whose LEDs somebody has to count.
    fn counted(&self) -> Vec<openrgb::Counted> { vec![] }
    /// The device keeps each change in memory that wears out, so its lights must not change on their own.
    fn stores(&self) -> bool { false }
}

/// A device whose lights this app draws.
pub(crate) struct Drawn { id: String, info: Info, leds: Box<dyn Leds>, sent: Option<Vec<u32>>, last: Option<(Light, bool)> }

impl Drawn {
    pub(crate) fn boxed(d: &Device, leds: Box<dyn Leds>) -> Box<dyn Lamp> {
        let strips = leds.strips();
        Box::new(Drawn { id: d.id.clone(), info: Info { name: d.name.clone(), leds: strips.iter().map(|s| s.1).sum(), paint: true, strips, counted: leds.counted(), still: leds.stores() }, leds, sent: None, last: None })
    }
}

impl Lamp for Drawn {
    fn info(&self) -> Info { self.info.clone() }

    fn show(&mut self, l: &Light, seconds: f64, temp: Option<f64>, testing: bool) -> Result<(), String> {
        if self.info.still {
            let now = (l.clone(), testing);
            if self.last.as_ref() == Some(&now) { return Ok(()); }
            self.last = Some(now);
        }
        let n: Vec<usize> = self.info.strips.iter().map(|s| s.1).collect();
        let colors = if testing { vec![0xFFFFFF; self.info.leds] } else { colors(l, &n, seconds, temp) };
        if self.sent.as_ref() == Some(&colors) { return Ok(()); }
        self.leds.send(&colors)?;
        if self.sent.replace(colors).is_none() { note(&self.id, &self.leds.about()); }
        Ok(())
    }

    fn moves(&self, l: &Light) -> bool { l.animated() && !self.info.still }

    fn alive(&mut self) -> Result<(), String> { self.leds.alive() }
}

/// The color of every LED. A painting is made for the LEDs the window draws, and stretched over longer strips.
pub fn colors(l: &Light, strips: &[usize], seconds: f64, temp: Option<f64>) -> Vec<u32> {
    if l.mode != Mode::Paint { return l.picture(strips, seconds, temp); }
    let drawn: Vec<usize> = strips.iter().map(|&n| n.min(DRAWN)).collect();
    let p = l.picture(&drawn, seconds, temp);
    let mut at = 0;
    strips.iter().zip(&drawn).flat_map(|(&n, &d)| { let from = at; at += d; (0..n).map(move |i| from + i * d / n) }).map(|i| p[i]).collect()
}

/// Red, green and blue.
fn parts(c: u32) -> [u8; 3] { [(c >> 16) as u8, (c >> 8) as u8, c as u8] }

/// Programs that talk to the same maker's devices take turns by holding a mutex with an agreed name.
pub(crate) struct Turns(H);
unsafe impl Send for Turns {}
impl Turns {
    pub(crate) fn new(name: &str) -> Turns { Turns(unsafe { CreateMutexW(std::ptr::null(), 0, wide(name).as_ptr()) }) }
    /// Runs `f` when it is this program's turn, or anyway once the other one took too long.
    pub(crate) fn during<T>(&self, f: impl FnOnce() -> T) -> T {
        const ABANDONED: u32 = 0x80;
        let mine = self.0 != 0 && matches!(unsafe { WaitForSingleObject(self.0, 500) }, 0 | ABANDONED);
        let r = f();
        if mine { unsafe { ReleaseMutex(self.0) }; }
        r
    }
}
impl Turns {
    /// Runs `f` only when it is this program's turn, for a bus where taking it out of turn can do harm.
    fn only<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        const ABANDONED: u32 = 0x80;
        if self.0 == 0 || !matches!(unsafe { WaitForSingleObject(self.0, 500) }, 0 | ABANDONED) { return None; }
        let r = f();
        unsafe { ReleaseMutex(self.0) };
        Some(r)
    }
}
impl Drop for Turns { fn drop(&mut self) { if self.0 != 0 { unsafe { CloseHandle(self.0) }; } } }

// ---- simulated devices, for tests and demo mode -------------------------------

#[derive(Clone, Default)]
pub struct SimLeds { pub state: std::sync::Arc<Mutex<SimLedsState>> }

#[derive(Default)]
pub struct SimLedsState {
    pub sent: Vec<Vec<u8>>,
    pub gone: bool,
    /// The accessories an NZXT controller reports, six for each channel.
    pub accessories: Vec<u8>,
    answers: std::collections::VecDeque<Vec<u8>>,
}

/// What stands in for a device in the demo.
#[derive(Clone)]
pub enum SimLamp { Leds(SimLeds), Keys(crate::keychron::SimKeys), Card(crate::sapphire::SimCard), Driver, Lamps(lamparray::SimLamps) }

impl SimLamp {
    pub fn open(&self, d: &Device, leds: &[usize]) -> Result<Box<dyn Lamp>, String> {
        Ok(match self {
            SimLamp::Leds(s) => start(d, Box::new(s.clone()), leds)?,
            SimLamp::Keys(k) => Box::new(crate::keychron::Keyboard::new(Box::new(k.clone()), d.name.clone(), 0x0913)?),
            SimLamp::Card(c) => Box::new(crate::sapphire::Card::new(Box::new(c.clone()), d.name.clone())?),
            SimLamp::Lamps(s) => Drawn::boxed(d, Box::new(lamparray::LampArray::new(Box::new(s.clone()))?)),
            SimLamp::Driver => Drawn::boxed(d, Box::new(openrgb::open(0, 0, leds, Box::new(|| true))?)),
        })
    }
}

/// The demo's devices: a keyboard, a graphics card, the three of `simulated`, one with standard lights, and one for OpenRGB's drivers where they are.
pub fn demo() -> Vec<(Device, SimLamp)> {
    let sims = [SimLamp::Keys(Default::default()), SimLamp::Card(Default::default())];
    first(Some("Keychron V1 Max".into()), Some("AMD Radeon RX 9070 XT".into())).zip(sims).chain(simulated().into_iter().map(|(d, s)| (d, SimLamp::Leds(s))))
        .chain([(Device::new("0000:0059", "Sample Mini Keyboard".into(), Maker::LampArray), SimLamp::Lamps(Default::default()))])
        .chain(openrgb::exe().map(|_| (Device::new("0000:0000", openrgb::SIMULATED.name.into(), Maker::OpenRgb(&openrgb::SIMULATED)), SimLamp::Driver))).collect()
}

/// Three devices of different makers, and what stands in for each.
pub fn simulated() -> Vec<(Device, SimLeds)> {
    [(razer::VENDOR, 0x0A24, vec![]), (corsair::VENDOR, 0x0C0B, vec![]), (nzxt::VENDOR, 0x2012, vec![0x13, 0x13, 0, 0, 0, 0, 0x04])].into_iter().filter_map(|(v, p, accessories)| {
        let usage = if v == razer::VENDOR { razer::MODELS.iter().find(|m| m.product == p)?.at[0] } else { (0, 0, 0) };
        let d = known(v, &Found { path: format!("mi_{:02x}", usage.0), vendor: v, product: p, usage: (usage.1, usage.2), name: String::new() })?;
        // What a real one would say it is.
        let d = Device { name: match d.maker { Maker::Razer(m) => m.name, Maker::Corsair(m) => m.name, Maker::Nzxt(m) => m.name, _ => "" }.into(), ..d };
        Some((d, SimLeds { state: std::sync::Arc::new(Mutex::new(SimLedsState { accessories, ..Default::default() })) }))
    }).collect()
}

impl Reports for SimLeds {
    fn write(&mut self, r: &[u8]) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        if s.gone { return Err("The device is not connected. (1167)".into()); }
        s.answers.clear();
        let answer = match r.len() {
            razer::LENGTH => { let mut a = r.to_vec(); a[1] = 2; a }
            64 if r[..2] == [0x20, 0x03] => { let mut a = vec![0; 64]; a[..2].copy_from_slice(&[0x21, 0x03]); a[15..15 + s.accessories.len()].copy_from_slice(&s.accessories); a }
            _ => { let mut a = vec![0; 17]; if r[1] == 2 { a[2..5].copy_from_slice(&[0, 10, 4]); } a }
        };
        s.answers.push_back(answer);
        s.sent.push(r.to_vec());
        // The demo runs for hours.
        if s.sent.len() > 20_000 { s.sent.drain(..10_000); }
        Ok(())
    }
    fn read(&mut self, _: u32) -> Result<Option<Vec<u8>>, String> {
        let mut s = self.state.lock().unwrap();
        if s.gone { return Err("The device is not connected. (1167)".into()); }
        Ok(s.answers.pop_front())
    }
    fn flush(&mut self) {}
}
