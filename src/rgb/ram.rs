//! Corsair memory with lights, reached over the wire the memory's own chips are on (SMBus).
//! Ported from OpenRGB's CorsairDRAMController, by Adam Honse and Erik Gilling (GPL-2.0-or-later).
//!
//! That wire needs administrator rights, so the service does the talking: `serve` runs there, and `Ram` here
//! only passes it colors through shared memory. What the service takes from there is nothing but colors.
//! It writes to a stick's light controller alone, and only after that said what it is. The addresses of the
//! chips that hold the memory's settings (0x50 to 0x57) are never used, not even for reading.

use super::{parts, Leds, Turns};
use crate::cpu::{self, View};
use crate::sensor::Module;
use crate::util::*;
use crate::win::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const ID: &str = "ram:corsair";
/// The most sticks, and LEDs on one.
const STICKS: usize = 8;
const LEDS: usize = 12;

// ---- finding the memory in the PC's own list ------------------------------------

/// Makers, part numbers and kinds of the memory installed, from the list the BIOS leaves for Windows. Asks no hardware.
pub fn installed() -> &'static [(String, String, &'static str)] {
    static LIST: OnceLock<Vec<(String, String, &'static str)>> = OnceLock::new();
    LIST.get_or_init(|| unsafe {
        const RSMB: u32 = 0x5253_4D42;
        let n = GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0);
        let mut b = vec![0; n as usize];
        let n = GetSystemFirmwareTable(RSMB, 0, b.as_mut_ptr(), n) as usize;
        b.truncate(n);
        memory(b.get(8..).unwrap_or(&[]))
    })
}

/// The memory in a SMBIOS table.
pub fn memory(mut t: &[u8]) -> Vec<(String, String, &'static str)> {
    const DEVICE: u8 = 17;
    let mut found = vec![];
    while t.len() > 4 {
        let n = (t[1] as usize).max(4);
        // The texts follow, each with a zero, and one more zero after the last.
        let Some(end) = t.get(n..).and_then(|s| s.windows(2).position(|w| w == [0, 0])) else { break };
        let (fixed, texts) = (&t[..n], &t[n..n + end]);
        if fixed[0] == DEVICE && n > 0x1A && fixed[0x0C..0x0E] != [0, 0] && fixed[0x1A] > 0 {
            let text = |at: usize| (fixed[at] as usize).checked_sub(1).and_then(|i| texts.split(|&b| b == 0).nth(i)).map_or(String::new(), |p| String::from_utf8_lossy(p).trim().to_string());
            found.push((text(0x17), text(0x1A), match fixed[0x12] { 0x1A => "DDR4", 0x22 => "DDR5", _ => "" }));
        }
        t = &t[n + end + 2..];
    }
    found
}

/// Whether this is Corsair's memory with lights, by its part number.
pub fn lit(part: &str, kind: &str) -> bool {
    // Vengeance RGB and RGB Pro SL, RGB Pro, RGB RS, Dominator Platinum RGB and Titanium RGB.
    matches!((part.get(..3).unwrap_or(""), kind), ("CMH", "DDR4" | "DDR5") | ("CMW", "DDR4") | ("CMG" | "CMT", _) | ("CMP", "DDR5"))
}

/// The memory as the PC's list has it, such as "Corsair DDR5 CMH32GX5M2B6000Z30".
pub fn label(maker: &str, part: &str, kind: &str) -> String { [maker, kind, part].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ") }

pub fn plugged() -> Option<String> { installed().iter().find(|(_, p, k)| lit(p, k)).map(|(m, p, k)| label(m, p, k)) }

// ---- the sticks -------------------------------------------------------------------

/// The wire. Each call is one exchange, which fails when nobody answers.
pub trait Wire {
    fn read(&mut self, bus: usize, at: u8, register: u8) -> Result<u8, String>;
    fn write(&mut self, bus: usize, at: u8, register: u8, value: u8) -> Result<(), String>;
    fn block(&mut self, bus: usize, at: u8, register: u8, data: &[u8]) -> Result<(), String>;
}

/// Where Corsair's light controllers can be.
fn places() -> impl Iterator<Item = u8> { (0x58..=0x5F).chain(0x18..=0x1F) }

const START_BUFFER: u8 = 0x21;
const COLORS: u8 = 0x31;
const MORE_COLORS: u8 = 0x32;
const NEXT_BYTE: u8 = 0x40;
const CHECKSUM: u8 = 0x42;
const SIGNATURE: [(u8, &[u8]); 2] = [(0x43, &[0x1A, 0x1B, 0x1C]), (0x44, &[0x01, 0x03, 0x04])];
const ABOUT: u8 = 0x61;
const CORSAIR: u16 = 0x1B1C;
/// From this version on, colors can be shown without storing them in the stick.
const DIRECT: u8 = 4;

struct Model { products: &'static [u16], name: &'static str, leds: usize, reverse: bool }
const fn m(products: &'static [u16], name: &'static str, leds: usize, reverse: bool) -> Model { Model { products, name, leds, reverse } }
static MODELS: [Model; 9] = [
    m(&[0x0100, 0x0101], "Vengeance RGB Pro DDR4", 10, false), m(&[0x0200, 0x0201], "Dominator Platinum RGB DDR4", 12, true),
    m(&[0x0300, 0x0301], "Vengeance RGB Pro SL DDR4", 10, false), m(&[0x0400, 0x0401], "Vengeance RGB RS DDR4", 6, false),
    m(&[0x0600, 0x0601], "Dominator Platinum RGB DDR5", 12, true), m(&[0x0800, 0x0801, 0x0810, 0x0811], "Dominator Titanium RGB DDR5", 12, true),
    m(&[0x0700, 0x0701, 0x0900, 0x0901, 0x0910, 0x0911], "Vengeance RGB DDR5", 10, false),
    m(&[0x0A00, 0x0A01, 0x0A10, 0x0A11], "Vengeance Shugo Series DDR5", 10, false), m(&[0x0B00, 0x0B01], "Vengeance RGB RS DDR5", 6, false),
];

/// A stick whose lights can be run.
pub struct Stick { bus: usize, at: u8, model: &'static Model }

/// CRC-8 with the polynomial 0x07.
fn crc(data: &[u8]) -> u8 { data.iter().fold(0, |c, b| (0..8).fold(c ^ b, |c: u8, _| c << 1 ^ if c & 0x80 != 0 { 7 } else { 0 })) }

/// Looks for sticks, by reading only, and then asks each found light controller what it is. Returns the ones that can be run, and what all said.
pub fn look(w: &mut dyn Wire, pause: Duration) -> (Vec<Stick>, String) {
    let mut found = vec![];
    for bus in 0..2 {
        for at in places() {
            if SIGNATURE.iter().all(|(r, v)| w.read(bus, at, *r).is_ok_and(|a| v.contains(&a))) { found.push((bus, at)); }
            std::thread::sleep(pause);
        }
    }
    let (mut sticks, mut said) = (vec![], vec![]);
    for (bus, at) in found.into_iter().take(STICKS) {
        let mut answer = Err(String::new());
        for _ in 0..3 { answer = ask(w, bus, at); if answer.is_ok() { break; } }
        said.push(format!("{bus}:{at:02x} {}", match answer {
            Err(e) => e,
            Ok(a) => {
                let two = |i: usize| u16::from_le_bytes([a[i], a[i + 1]]);
                let model = MODELS.iter().find(|m| two(0) == CORSAIR && m.products.contains(&two(2)));
                if let Some(model) = model.filter(|_| a[28] >= DIRECT) { sticks.push(Stick { bus, at, model }); }
                format!("{} ({:04x}:{:04x}), firmware {}.{}.{}, protocol {}{}", model.map_or("unknown", |m| m.name), two(0), two(2), a[9], a[8], two(10), a[28], if a[28] < DIRECT { ", too old for this app" } else { "" })
            }
        }));
    }
    (sticks, said.join("; "))
}

/// What a light controller says about itself.
fn ask(w: &mut dyn Wire, bus: usize, at: u8) -> Result<[u8; 32], String> {
    w.write(bus, at, ABOUT, 0)?;
    w.write(bus, at, START_BUFFER, 0)?;
    let mut a = [0; 32];
    for b in &mut a { *b = w.read(bus, at, NEXT_BYTE)?; }
    if w.read(bus, at, CHECKSUM)? == crc(&a) { Ok(a) } else { Err("gave a garbled answer".into()) }
}

impl Stick {
    /// Shows a color on each LED, without storing it.
    fn show(&self, w: &mut dyn Wire, colors: &[[u8; 3]]) -> Result<(), String> {
        let mut p = vec![self.model.leds as u8];
        if self.model.reverse { p.extend(colors.iter().rev().flatten()); } else { p.extend(colors.iter().flatten()); }
        p.push(crc(&p));
        // The first part is always a full one.
        p.resize(p.len().max(32), 0);
        w.block(self.bus, self.at, COLORS, &p[..32])?;
        if p.len() > 32 { w.block(self.bus, self.at, MORE_COLORS, &p[32..])?; }
        Ok(())
    }
}

/// The memory's wire of an AMD chipset, through PawnIO's module for it.
struct Amd { modules: [Module; 2], turns: Turns }

impl Amd {
    fn open() -> Result<Amd, String> {
        const MODULE: &[u8] = include_bytes!("../../pawnio/SmbusPIIX4.bin");
        /// The module sleeps while it waits, instead of keeping a core busy.
        const SLEEP: u64 = 2;
        if crate::sensor::cpu_name().0 != "AMD" { return Err("Lights on memory work only with AMD processors so far.".into()); }
        let load = || -> Result<Module, String> {
            let m = Module::load(MODULE).map_err(|e| match e {
                2 | 3 => "The PawnIO driver is missing. Run the setup program to add it.".into(),
                50 => "This motherboard's memory bus is not supported.".into(),
                _ => format!("The memory bus could not be used. {}", error_text(e)),
            })?;
            let _ = m.run("ioctl_set_sleep_mode", &[SLEEP], &mut []);
            Ok(m)
        };
        // Programs that use this wire agree to take turns with this mutex.
        Ok(Amd { modules: [load()?, load()?], turns: Turns::new(r"Global\Access_SMBUS.HTP.Method") })
    }

    fn exchange(&mut self, bus: usize, at: u8, reading: bool, register: u8, kind: u64, data: &[u8]) -> Result<u8, String> {
        if !places().any(|p| p == at) { return Err("not a light controller".into()); }
        let mut b = [0u8; 40];
        b[..data.len()].copy_from_slice(data);
        let mut input = [at as u64, reading as u64, register as u64, kind, 0, 0, 0, 0, 0];
        for (i, c) in b.chunks(8).enumerate() { input[4 + i] = u64::from_le_bytes(c.try_into().unwrap()); }
        let m = &self.modules[bus];
        self.turns.only(|| {
            // The first wire can be switched to other places. It goes back to where it was.
            let mut before = [0u64];
            m.run("ioctl_piix4_port_sel", &[bus as u64], &mut before).map_err(error_text)?;
            let mut out = [0u64; 5];
            let r = m.run("ioctl_smbus_xfer", &input, &mut out).map_err(error_text);
            if bus == 0 && before[0] != 0 { let _ = m.run("ioctl_piix4_port_sel", &before.clone(), &mut before); }
            r.map(|_| out[0] as u8)
        }).unwrap_or_else(|| Err("another program keeps the memory bus busy".into()))
    }
}

impl Wire for Amd {
    fn read(&mut self, bus: usize, at: u8, register: u8) -> Result<u8, String> { self.exchange(bus, at, true, register, 2, &[]) }
    fn write(&mut self, bus: usize, at: u8, register: u8, value: u8) -> Result<(), String> { self.exchange(bus, at, false, register, 2, &[value]).map(|_| ()) }
    fn block(&mut self, bus: usize, at: u8, register: u8, data: &[u8]) -> Result<(), String> {
        let mut b = vec![data.len() as u8];
        b.extend(data);
        self.exchange(bus, at, false, register, 5, &b).map(|_| ())
    }
}

// ---- between the app and the service ------------------------------------------------

const SIZE: usize = 1024;
/// What the app wants. The number at 0 is odd while the app writes.
mod want { pub const TURN: usize = 0; pub const ON: usize = 4; pub const LOOK: usize = 8; pub const COUNT: usize = 12; pub const TICKS: usize = 16; pub const COLORS: usize = 24; pub const DARK: usize = 1000; }
/// What the service says. The number of the search it answers comes last.
mod state { pub const LOOK: usize = 0; pub const STICKS: usize = 4; pub const TICKS: usize = 8; pub const LEDS: usize = 16; pub const LENGTH: usize = 24; pub const TEXT: usize = 28; }

/// How long the service goes on without a word from the app.
const PATIENCE: f64 = 15.0;
/// Pictures of moving lights, at most ten a second, to leave the wire to others.
const GAP: Duration = Duration::from_millis(100);
/// How soon it looks again when there was nothing.
const AGAIN: Duration = Duration::from_secs(60);

fn get<T: Copy>(v: &View, at: usize) -> T { assert!(at + std::mem::size_of::<T>() <= SIZE); unsafe { (v.p.add(at) as *const T).read_volatile() } }
fn put<T: Copy>(v: &View, at: usize, x: T) { assert!(at + std::mem::size_of::<T>() <= SIZE); unsafe { (v.p.add(at) as *mut T).write_volatile(x) } }

fn names(place: &str) -> [String; 3] { ["Wanted", "State", "Go"].map(|n| format!("{place}HalcyonControl.Ram.{n}")) }

/// The app's choice whether the lights go out while the PC sleeps. The service hears of it with the next word from the app.
static DARK: AtomicBool = AtomicBool::new(false);
pub fn off_asleep(on: bool) { DARK.store(on, Ordering::Relaxed); }

/// Passes on to the thread with the lights that the PC is about to sleep, or woke up.
pub struct Power { sleep: H, dark: H, wake: H, wanted: AtomicBool }

impl Power {
    pub fn get() -> &'static Power {
        static POWER: OnceLock<Power> = OnceLock::new();
        let event = || unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        POWER.get_or_init(|| Power { sleep: event(), dark: event(), wake: event(), wanted: AtomicBool::new(false) })
    }

    /// Returns once the lights are out, or after the time that can be spared: Windows gives everybody two seconds.
    pub fn sleep(&self) {
        if !self.wanted.load(Ordering::SeqCst) { return; }
        unsafe {
            ResetEvent(self.dark);
            ResetEvent(self.wake);
            SetEvent(self.sleep);
            if WaitForSingleObject(self.dark, 1500) != 0 { log("Memory lights: could not be turned off in time for sleep"); }
        }
    }
    pub fn wake(&self) { unsafe { ResetEvent(self.sleep); SetEvent(self.wake) }; }
}

/// For the service: runs the memory's lights whenever the app asks, until `stop` is set. Does nothing on a PC without such memory.
pub fn serve(stop: H, power: &Power) {
    if plugged().is_none() { return; }
    serve_with(stop, power, r"Global\", Duration::from_millis(10), || Amd::open().map(|a| Box::new(a) as _));
}

pub fn serve_with(stop: H, power: &Power, place: &str, pause: Duration, mut open: impl FnMut() -> Result<Box<dyn Wire>, String>) {
    let [wanted, state, go] = names(place);
    // Signed-in users may ask for colors, and read the state. Existing names are never taken over.
    const ASK: &str = "D:P(A;;GA;;;SY)(A;;GA;;;OW)(A;;0x6;;;AU)S:(ML;;NW;;;ME)";
    const READ: &str = "D:P(A;;GA;;;SY)(A;;GA;;;OW)(A;;GR;;;AU)";
    const SIGNAL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;OW)(A;;0x100002;;;AU)S:(ML;;NW;;;ME)";
    let waited = |ms: u32| unsafe { WaitForSingleObject(stop, ms) == 0 };
    let (w, s, go) = loop {
        if let (Ok(w), Ok(s), Ok(e)) = (cpu::make(&wanted, ASK, SIZE), cpu::make(&state, READ, SIZE), cpu::make_event(&go, SIGNAL)) { break (w, s, e); }
        if waited(1000) { return; }
    };
    let mut wire: Option<Box<dyn Wire>> = None;
    let mut sticks: Vec<Stick> = vec![];
    let (mut looked, mut shown) = (0u32, 0u32);
    let mut last: Option<(Instant, String)> = None;
    loop {
        put(&s, state::TICKS, cpu::ticks());
        power.wanted.store(shown != 0 && !sticks.is_empty() && get::<u32>(&w, want::DARK) == 1, Ordering::SeqCst);
        let busy = get::<u32>(&w, want::ON) == 1 && cpu::age(get(&w, want::TICKS)) < PATIENCE;
        match unsafe { WaitForMultipleObjects(3, [stop, power.sleep, go.0].as_ptr(), 0, if busy { 2000 } else { u32::MAX }) } {
            0 => return,
            1 => {
                if let Some(o) = &mut wire {
                    for s in &sticks { let black = vec![[0; 3]; s.model.leds]; let _ = s.show(&mut **o, &black).or_else(|_| s.show(&mut **o, &black)); }
                }
                log("Memory lights: off for sleep");
                unsafe { SetEvent(power.dark) };
                // Time asleep does not count. Should the PC not sleep after all, the lights come back after a while.
                if unsafe { WaitForMultipleObjects(2, [stop, power.wake].as_ptr(), 0, 15_000) } == 0 { return; }
                shown = 0;
                unsafe { SetEvent(go.0) };
                continue;
            }
            _ => {}
        }
        if get::<u32>(&w, want::ON) != 1 || cpu::age(get(&w, want::TICKS)) >= PATIENCE { wire = None; sticks.clear(); continue; }

        let look_for = get::<u32>(&w, want::LOOK);
        if look_for != looked {
            // An app that keeps asking for what is not there does not get the wire searched each time.
            let text = match &last { Some((t, text)) if t.elapsed() < AGAIN => text.clone(), _ => {
                sticks.clear();
                let text = match open() {
                    Err(e) => e,
                    Ok(mut o) => {
                        let (found, said) = look(&mut *o, pause);
                        wire = Some(o);
                        sticks = found;
                        if !sticks.is_empty() { said }
                        else if said.is_empty() { "No light controller answered on the memory bus. Close Corsair iCUE and other lighting programs; the app looks again in a minute.".into() }
                        else { format!("The memory's light controllers cannot be run: {said}.") }
                    }
                };
                log(&format!("Memory lights: {text}"));
                last = sticks.is_empty().then(|| (Instant::now(), text.clone()));
                text
            } };
            say(&s, &sticks, &text);
            (looked, shown) = (look_for, 0);
            put(&s, state::TICKS, cpu::ticks());
            put(&s, state::LOOK, looked);
        }
        let Some((turn, colors)) = picture(&w).filter(|p| p.0 != shown) else { continue };
        if colors.len() != sticks.iter().map(|s| s.model.leds).sum::<usize>() { continue; }
        shown = turn;
        let Some(o) = &mut wire else { continue };
        let mut rest = &colors[..];
        let done = sticks.iter().try_for_each(|s| {
            let (own, next) = rest.split_at(s.model.leds);
            rest = next;
            s.show(&mut **o, own).or_else(|_| s.show(&mut **o, own))
        });
        if let Err(e) = done {
            log(&format!("Memory lights: {e}"));
            sticks.clear();
            say(&s, &sticks, &format!("The memory's lights stopped answering: {e}"));
        }
        if waited(GAP.as_millis() as u32) { return; }
    }
}

fn say(s: &View, sticks: &[Stick], text: &str) {
    for (i, t) in sticks.iter().enumerate() { put(s, state::LEDS + i, t.model.leds as u8); }
    let text = &text.as_bytes()[..text.len().min(SIZE - state::TEXT)];
    for (i, &b) in text.iter().enumerate() { put(s, state::TEXT + i, b); }
    put(s, state::LENGTH, text.len() as u32);
    put(s, state::STICKS, sticks.len() as u32);
}

/// The colors the app wants, unless it is just changing them.
fn picture(w: &View) -> Option<(u32, Vec<[u8; 3]>)> {
    let turn: u32 = get(w, want::TURN);
    let n = (get::<u32>(w, want::COUNT) as usize).min(STICKS * LEDS);
    let colors = (0..n).map(|i| get(w, want::COLORS + i * 3)).collect();
    std::sync::atomic::fence(Ordering::SeqCst);
    (turn != 0 && turn & 1 == 0 && get::<u32>(w, want::TURN) == turn).then_some((turn, colors))
}

/// The app's side.
pub struct Ram { wanted: View, state: View, go: cpu::Event, look: u32, sticks: Vec<usize> }

impl Ram {
    pub fn open() -> Result<Ram, String> { Ram::open_at(r"Global\") }

    pub fn open_at(place: &str) -> Result<Ram, String> {
        const READ: u32 = 4;
        const READ_WRITE: u32 = 6;
        const MISSING: &str = "Needs the Halcyon Control Service of this version. Run the setup program, with the service checked.";
        let [wanted, state, go] = names(place);
        let (Ok(wanted), Ok(state), Some(go)) = (cpu::open(&wanted, READ_WRITE, SIZE), cpu::open(&state, READ, SIZE), cpu::open_event(&go)) else { return Err(MISSING.into()) };
        let look = get::<u32>(&state, state::LOOK).wrapping_add(1).max(1);
        let mut r = Ram { wanted, state, go, look, sticks: vec![] };
        put(&r.wanted, want::COUNT, 0u32);
        put(&r.wanted, want::LOOK, look);
        put(&r.wanted, want::ON, 1u32);
        r.wake();
        let start = Instant::now();
        while get::<u32>(&r.state, state::LOOK) != look {
            if start.elapsed() > Duration::from_secs(20) { return Err("The Halcyon Control Service did not answer.".into()); }
            std::thread::sleep(Duration::from_millis(50));
        }
        let n = (get::<u32>(&r.state, state::STICKS) as usize).min(STICKS);
        if n == 0 { return Err(r.text()); }
        r.sticks = (0..n).map(|i| (get::<u8>(&r.state, state::LEDS + i) as usize).min(LEDS)).collect();
        Ok(r)
    }

    fn wake(&self) {
        put(&self.wanted, want::DARK, DARK.load(Ordering::Relaxed) as u32);
        put(&self.wanted, want::TICKS, cpu::ticks());
        unsafe { SetEvent(self.go.0) };
    }

    fn text(&self) -> String {
        let n = (get::<u32>(&self.state, state::LENGTH) as usize).min(SIZE - state::TEXT);
        String::from_utf8_lossy(&(0..n).map(|i| get(&self.state, state::TEXT + i)).collect::<Vec<u8>>()).into()
    }
}

impl Drop for Ram { fn drop(&mut self) { put(&self.wanted, want::ON, 0u32); self.wake(); } }

impl Leds for Ram {
    fn strips(&self) -> Vec<(String, usize)> { self.sticks.iter().enumerate().map(|(i, &n)| (format!("Stick {}", i + 1), n)).collect() }

    fn send(&mut self, colors: &[u32]) -> Result<(), String> {
        let turn = get::<u32>(&self.wanted, want::TURN) | 1;
        put(&self.wanted, want::TURN, turn);
        for (i, &c) in colors.iter().take(STICKS * LEDS).enumerate() { put(&self.wanted, want::COLORS + i * 3, parts(c)); }
        put(&self.wanted, want::COUNT, colors.len() as u32);
        put(&self.wanted, want::TURN, turn.wrapping_add(1).max(2));
        self.wake();
        Ok(())
    }

    fn alive(&mut self) -> Result<(), String> {
        self.wake();
        if cpu::age(get(&self.state, state::TICKS)) > 10.0 { return Err("The Halcyon Control Service stopped answering.".into()); }
        if get::<u32>(&self.state, state::STICKS) == 0 { return Err(self.text()); }
        if get::<u32>(&self.state, state::LOOK) != self.look { return Err("Another copy of the app runs these lights.".into()); }
        Ok(())
    }

    fn about(&mut self) -> String { self.text() }
}
