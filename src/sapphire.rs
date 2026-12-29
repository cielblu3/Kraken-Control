//! The lights of a Sapphire NITRO+ RX 9070 XT. A small controller on the card runs them, and AMD's driver
//! passes commands on to it. It takes one color for all of its lights and has a few effects of its own.
//! The protocol facts come from OpenRGB; see README.

use crate::glow::{Info, Lamp};
use crate::light::{Light, Mode, Pace};
use crate::util::log;
use std::time::{Duration, Instant};

const AMD: u32 = 0x1002;
const RX_9070: u32 = 0x7550;
/// The two versions of the card, as the maker's half of the PCI id: card, then maker.
const CARDS: [u32; 2] = [0xE4891DA2, 0x48921DA2];
/// The controller's address on the card's own bus. Nothing else on the bus is ever spoken to.
pub const ADDRESS: u8 = 0x28;

const EXTERNAL: u8 = 0x0F;
const MODE: u8 = 0x10;
const CYCLE_SPEED: u8 = 0x13;
const RAINBOW_SPEED: u8 = 0x15;
const RED: u8 = 0x1A;

const RAINBOW: u8 = 0;
const CYCLE: u8 = 2;
const CUSTOM: u8 = 6;
const OFF: u8 = 7;

/// Colors the app changes: one a second, as it is not known how much the controller likes to be written to.
const STEP: f64 = 0.95;
const CHECK: Duration = Duration::from_secs(60);

/// As the settings name it.
pub const ID: &str = "sapphire";

/// Effects of its own that the card adds to the simple ones.
pub const MODES: [Mode; 2] = [Mode::Cycle, Mode::External];

/// One byte to or from one of the controller's registers.
pub trait Registers: Send {
    fn read(&mut self, register: u8) -> Result<u8, String>;
    fn write(&mut self, register: u8, value: u8) -> Result<(), String>;
}

fn ours(c: &(u32, u32, u32)) -> bool { c.0 == AMD && c.1 == RX_9070 && CARDS.contains(&c.2) }

/// What Windows calls the card, if there is one this app knows.
pub fn plugged() -> Option<String> {
    // Cards do not come and go, but at the start of Windows their driver may take a while.
    static FOUND: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if let Some(c) = FOUND.get().is_none().then(crate::gpu::cards).and_then(|c| c.into_iter().find(ours)) { let _ = FOUND.set(crate::gpu::card_name(c).unwrap_or("Graphics Card".into())); }
    FOUND.get().cloned()
}

/// What the controller last said, for the diagnostic report.
static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
pub fn last() -> String { LAST.lock().unwrap().clone() }

/// Opens the card's light controller. None when there is no such card.
pub fn open() -> Result<Option<Box<dyn Lamp>>, String> {
    let Some(name) = plugged() else { return Ok(None) };
    let Some(card) = crate::gpu::cards().into_iter().find(ours) else { return Ok(None) };
    let bus = crate::gpu::Bus::open(card, ADDRESS).ok_or("AMD's driver gives no way to the card's lights.")?;
    Ok(Some(Box::new(Card::new(Box::new(bus), name)?)))
}

pub struct Card {
    bus: Box<dyn Registers>,
    name: String,
    /// What each register was last told.
    told: std::collections::HashMap<u8, u8>,
    drawn: Option<(Light, f64)>,
    checked: Instant,
}

impl Card {
    /// Only reads. A controller that does not look like the known one is left alone.
    pub fn new(mut bus: Box<dyn Registers>, name: String) -> Result<Card, String> {
        let (mode, external) = match (bus.read(MODE), bus.read(EXTERNAL)) {
            (Ok(m), Ok(e)) => (m, e),
            (Err(e), _) | (_, Err(e)) => { *LAST.lock().unwrap() = format!("no answer, {e}"); return Err("The graphics card's lights do not answer. Close Sapphire TriXX if it is open.".into()); }
        };
        let about = format!("effect {mode}, lit from outside: {external}");
        log(&format!("Sapphire light controller: {about}"));
        *LAST.lock().unwrap() = about;
        if mode > OFF || external > 1 { return Err("The graphics card's light controller is not one this app knows, so it is left alone.".into()); }
        Ok(Card { bus, name, told: Default::default(), drawn: None, checked: Instant::now() })
    }

    fn tell(&mut self, register: u8, value: u8) -> Result<(), String> {
        if self.told.get(&register) == Some(&value) { return Ok(()); }
        self.bus.write(register, value).map_err(|e| format!("The graphics card's lights: {e}"))?;
        self.told.insert(register, value);
        Ok(())
    }

    fn effect(&mut self, mode: u8) -> Result<(), String> { self.tell(EXTERNAL, 0)?; self.tell(MODE, mode) }

    fn color(&mut self, c: u32) -> Result<(), String> {
        for (i, v) in [c >> 16, c >> 8, c].into_iter().enumerate() { self.tell(RED + i as u8, v as u8)?; }
        self.effect(CUSTOM)
    }
}

impl Lamp for Card {
    fn info(&self) -> Info { Info { name: self.name.clone(), leds: 1, paint: false, strips: vec![], counted: vec![], still: false } }

    fn show(&mut self, l: &Light, seconds: f64, temp: Option<f64>, testing: bool) -> Result<(), String> {
        if testing { self.drawn = None; return self.color(0xFFFFFF); }
        if self.moves(l) {
            if self.drawn.as_ref().is_some_and(|(old, at)| old == l && (0.0..STEP).contains(&(seconds - at))) { return Ok(()); }
            self.drawn = Some((l.clone(), seconds));
        } else { self.drawn = None; }
        let pick = |v: [u8; 5]| v[match l.pace { Pace::Slowest => 0, Pace::Slow => 1, Pace::Normal => 2, Pace::Fast => 3, Pace::Fastest => 4 }];
        match l.mode {
            Mode::Unchanged => Ok(()),
            Mode::Off => self.effect(OFF),
            Mode::External => self.tell(EXTERNAL, 1),
            Mode::Rainbow => { self.tell(RAINBOW_SPEED, pick([10, 50, 100, 170, 250]))?; self.effect(RAINBOW) }
            // The time between steps, so less is faster.
            Mode::Cycle => { self.tell(CYCLE_SPEED, pick([30, 20, 12, 6, 1]))?; self.effect(CYCLE) }
            Mode::Paint => self.color(Light { mode: Mode::Solid, colors: vec![l.color_at(0)], ..l.clone() }.whole(0.0, None)),
            _ => self.color(l.whole(seconds, temp)),
        }
    }

    fn moves(&self, l: &Light) -> bool { l.animated() && !matches!(l.mode, Mode::Rainbow | Mode::Cycle) }

    fn alive(&mut self) -> Result<(), String> {
        if self.checked.elapsed() < CHECK { return Ok(()); }
        self.checked = Instant::now();
        self.bus.read(MODE).map(|_| ()).map_err(|e| format!("The graphics card's lights: {e}"))
    }
}

// ---- the simulated card, for tests and demo mode -----------------------------

#[derive(Clone, Default)]
pub struct SimCard { pub state: std::sync::Arc<std::sync::Mutex<SimCardState>> }

pub struct SimCardState { pub registers: [u8; 256], pub written: Vec<(u8, u8)>, pub gone: bool }
impl Default for SimCardState { fn default() -> Self { let mut r = [0; 256]; r[EXTERNAL as usize] = 1; SimCardState { registers: r, written: vec![], gone: false } } }

impl Registers for SimCard {
    fn read(&mut self, r: u8) -> Result<u8, String> { let s = self.state.lock().unwrap(); if s.gone { Err("error -1".into()) } else { Ok(s.registers[r as usize]) } }
    fn write(&mut self, r: u8, v: u8) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        if s.gone { return Err("error -1".into()); }
        s.registers[r as usize] = v;
        s.written.push((r, v));
        Ok(())
    }
}
