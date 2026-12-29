//! What devices are to the rest of the app. A driver says what it found and what that can do. The worker, the
//! settings and the pages go by this, not by the maker.
//!
//! Support for another device is a driver that implements one of the traits here, and its line in the lists below:
//! a `Cooler` runs its own pump, fans, lights and screen, a `FanHub` runs fans in the cooler's place, and anything
//! that only has lights is a `glow::Lamp`, listed in `rgb`. A screen that keeps nothing and wants a steady stream of
//! pictures has a thread of its own, see `deepcool`.

use crate::curve::{Channel, Point};
use crate::device::{Error, LcdKind, Status};
use crate::light::{Light, Mode, Zone};
use std::io::Read;
use std::sync::Mutex;
use std::time::Duration;

/// How sure it is that a driver works.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Trust {
    /// Tried by the people who make this app.
    Confirmed,
    /// Somebody who has one said so.
    Reported,
    Untested,
}

impl Trust {
    pub fn name(self) -> &'static str { match self { Trust::Confirmed => "Confirmed", Trust::Reported => "Reported Working", Trust::Untested => "Not Tested Yet" } }
}

/// A screen, in pixels as they are seen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Screen { pub width: usize, pub height: usize, pub round: bool }

/// What a cooler is and what this app can do with it.
#[derive(Clone, PartialEq, Debug)]
pub struct About {
    /// What the log and the demo call it. The pages show the name the device gives itself, see `cooler_name`.
    pub name: &'static str,
    pub screen: Option<Screen>,
    pub pump: bool,
    /// It has a header for fans.
    pub fans: bool,
    /// It stores a curve and follows the liquid by itself. Another one is told its speeds by this app, which therefore asks for `status` often.
    pub keeps: bool,
    pub trust: Trust,
}

/// A cooler that is plugged in and left alone until it is turned on.
#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    /// Its USB ids, as the settings have them.
    pub id: String,
    /// As it calls itself.
    pub name: String,
    pub about: About,
    /// The maker's program, which has to be closed.
    pub rival: &'static str,
}

/// A connected cooler. One that lacks something leaves out what goes with it. Every `Err(String)` and `Error::Link`
/// means that the connection is gone.
pub trait Cooler: Send {
    fn about(&self) -> About;
    /// A line for the diagnostic report, such as its firmware.
    fn detail(&self) -> String;
    fn status(&mut self) -> Result<Status, String>;
    /// Has a channel follow the liquid, also when this app is closed if the cooler can.
    fn set_curve(&mut self, ch: Channel, points: &[Point]) -> Result<(), String>;

    /// LEDs of each ring in a zone.
    fn rings(&self, _: Zone) -> &[usize] { &[] }
    /// Sets every LED of a zone, and with `store` keeps the colors in the cooler. False when it did not confirm them in time.
    fn set_lights(&mut self, _: Zone, _colors: &[u32], _store: bool) -> Result<bool, String> { Ok(true) }
    /// It answers each picture of its lights, so they may be sent as fast as it does.
    fn confirms_lights(&self) -> bool { false }
    /// How long the last answer took.
    fn light_answer(&self) -> Duration { Duration::ZERO }

    /// The screen's brightness and its rotation in quarter turns.
    fn panel(&self) -> (i32, i32) { (100, 0) }
    fn set_screen(&mut self, _brightness: i32, _orientation: i32) -> Result<(), String> { Ok(()) }
    fn show_temperature(&mut self) -> Result<(), Error> { no_screen() }
    fn show_media(&mut self, _: LcdKind, _data: &mut dyn Read, _len: usize, _progress: &mut dyn FnMut(f64)) -> Result<(), Error> { no_screen() }
    fn stream_frame(&mut self, _q565: &[u8]) -> Result<(), Error> { no_screen() }
}

fn no_screen() -> Result<(), Error> { Err(Error::Screen("This cooler has no screen.".into())) }

/// A connected hub that runs fans in place of the cooler's header. It cannot follow a temperature by itself.
pub trait FanHub: Send {
    fn name(&self) -> &str;
    /// The speed last sent, in percent.
    fn duty(&self) -> Option<i32>;
    /// Has the next speed sent even if it is the same.
    fn forget(&mut self);
    fn set_duty(&mut self, duty: i32) -> Result<(), String>;
    /// Called every few seconds, for a hub that takes its fans back when it hears nothing.
    fn keep(&mut self) -> Result<(), String> { Ok(()) }
    /// The fans' mean speed in rpm.
    fn speed(&mut self) -> Result<i32, String>;
    /// Gets lighting ready for the inner and the outer ring of the fans. `light_step` sends it in pieces, and is true while there is more.
    fn queue_light(&mut self, _inner: &Light, _outer: &Light, _temps: [Option<f64>; 3]) {}
    fn light_step(&mut self) -> Result<bool, String> { Ok(false) }
    /// Hands the fans back to the motherboard.
    fn release(&mut self) -> Result<(), String>;
}

/// A hub that is plugged in, used or not.
#[derive(Clone, PartialEq, Debug)]
pub struct Hub {
    /// Its driver, as the settings name it.
    pub id: &'static str,
    pub name: String,
    pub maker: &'static str,
    /// LEDs on the inner and the outer ring of each fan.
    pub rings: (usize, usize),
    /// The most fans on one of its groups.
    pub fans: usize,
    /// The effects it runs itself.
    pub modes: Vec<Mode>,
    /// The maker's program, which has to be closed.
    pub rival: &'static str,
    pub trust: Trust,
}

// ---- the drivers ---------------------------------------------------------------

/// The cooler that was turned on, by its USB ids, or empty for the Kraken Elite V2, which needs no turning on.
static CHOSEN: Mutex<String> = Mutex::new(String::new());
pub fn choose_cooler(id: &str) { *CHOSEN.lock().unwrap() = id.into(); }

/// Opens the cooler that was turned on, and without it a Kraken Elite V2.
pub fn open_cooler() -> Result<Option<Box<dyn Cooler>>, String> {
    let id = CHOSEN.lock().unwrap().clone();
    let found = match product(&id) {
        Some((crate::commander::VENDOR, p)) => crate::commander::Core::open(p)?,
        Some((crate::usb::VENDOR, crate::kraken_x2::PRODUCT)) => crate::kraken_x2::Kraken::open()?,
        Some((crate::usb::VENDOR, p)) => match crate::device::model(p) { Some(m) => crate::usb::open_kraken(m)?, None => None },
        _ => None,
    };
    if found.is_some() { return Ok(found); }
    crate::usb::open_kraken(&crate::device::ELITE_V2)
}

fn product(id: &str) -> Option<(u32, u32)> { let (v, p) = id.split_once(':')?; Some((u32::from_str_radix(v, 16).ok()?, u32::from_str_radix(p, 16).ok()?)) }

/// What a cooler calls itself, by its USB ids, or by those of the Kraken Elite V2 when they are empty.
pub fn cooler_name(id: &str) -> String {
    let (v, p) = product(id).unwrap_or((crate::usb::VENDOR, crate::usb::PRODUCT));
    crate::hid::reported(v, p).unwrap_or("Liquid Cooler".into())
}

/// In the demo, the cooler that was turned on.
pub fn demo_cooler() -> Option<About> { product(&CHOSEN.lock().unwrap()).and_then(|p| offers(&[p]).pop()).map(|o| o.about) }

/// The other coolers among the devices Windows sees. None is opened for this.
pub fn offers(plugged: &[(u32, u32)]) -> Vec<Offer> {
    let mut v: Vec<Offer> = vec![];
    for &(vendor, p) in plugged {
        let (about, rival) = match vendor {
            crate::commander::VENDOR => (crate::commander::cooler(p), "Corsair iCUE"),
            crate::usb::VENDOR if p == crate::kraken_x2::PRODUCT => (Some(crate::kraken_x2::ABOUT), "NZXT CAM"),
            crate::usb::VENDOR if p != crate::usb::PRODUCT => (crate::device::model(p).map(|m| m.about.clone()), "NZXT CAM"),
            _ => (None, ""),
        };
        let id = format!("{vendor:04x}:{p:04x}");
        if let Some(about) = about.filter(|_| !v.iter().any(|o| o.id == id)) { v.push(Offer { name: cooler_name(&id), id, about, rival }); }
    }
    v
}

/// The hubs that are plugged in, without opening them.
pub fn hubs() -> Vec<Hub> { crate::lianli::plugged().into_iter().chain(crate::commander::plugged()).collect() }

/// Opens a hub by its driver.
pub fn open_hub(id: &str) -> Result<Option<Box<dyn FanHub>>, String> {
    match id {
        crate::lianli::ID => Ok(crate::lianli::UsbHub::open()?.map(|h| Box::new(h) as _)),
        crate::commander::ID => Ok(crate::commander::Fans::open()?.map(|h| Box::new(h) as _)),
        _ => Ok(None),
    }
}

/// The maker of a hub's driver, for when the hub is not there to ask.
pub fn hub_maker(id: &str) -> &'static str { match id { crate::lianli::ID => "Lian Li", crate::commander::ID => "Corsair", _ => "fan" } }
