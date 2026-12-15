//! Passes the CPU temperature from the sensor service to the app. Reading the sensor needs
//! administrator rights, so only the small service has them; the app can read this memory but not write it.
//! The layout is the same as in version 1.3.

use crate::util::*;
use crate::win::*;

pub const SHARED_NAME: &str = r"Global\KrakenControl.CpuSensor";
const SIZE: usize = 512;
const MAX_AGE: f64 = 5.0;
/// Where the power is kept, after the text. Version 2.2 and older leave it at 0.
const POWER_AT: usize = SIZE - 8;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Reading {
    /// CPU temperature in °C, if there is one.
    pub temp: Option<f64>,
    /// The sensor's name, or why there is no temperature.
    pub detail: String,
    /// The whole processor's power in watts, if the sensor can read it.
    pub power: Option<f64>,
}

/// Without its driver the CPU reports 0.
pub fn plausible(t: f64) -> bool { t > 1.0 && t < 130.0 }

fn ticks() -> i64 { let mut v = 0; unsafe { QueryPerformanceCounter(&mut v) }; v } // counts the same in every process
fn per_second() -> i64 { let mut v = 1; unsafe { QueryPerformanceFrequency(&mut v) }; v }

struct View { map: H, p: *mut u8 }
unsafe impl Send for View {}
impl Drop for View { fn drop(&mut self) { unsafe { UnmapViewOfFile(self.p); CloseHandle(self.map); } } }

/// The service's side.
pub struct Writer(View);

impl Writer {
    pub fn new(name: &str) -> Result<Writer, String> {
        const READ_WRITE_PAGE: u32 = 4;
        unsafe {
            // Full control for the system and the creator, reading for signed-in users.
            let mut sd = std::ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(wide("D:P(A;;GA;;;SY)(A;;GA;;;OW)(A;;GR;;;AU)").as_ptr(), 1, &mut sd, std::ptr::null_mut()) == 0 { return Err(error_text(last_error())); }
            let sa = SECURITY_ATTRIBUTES { size: 24, descriptor: sd, inherit: 0 };
            let map = CreateFileMappingW(INVALID, &sa, READ_WRITE_PAGE, 0, SIZE as u32, wide(name).as_ptr());
            let e = last_error();
            LocalFree(sd);
            if map == 0 { return Err(error_text(e)); }
            const ALREADY_EXISTS: u32 = 183;
            let p = if e == ALREADY_EXISTS { std::ptr::null_mut() } else { MapViewOfFile(map, 2, 0, 0, SIZE) };
            if p.is_null() { CloseHandle(map); return Err(error_text(e)); }
            Ok(Writer(View { map, p }))
        }
    }

    /// Makes the memory once nothing holds an older copy open. After the service restarts, the app may
    /// still hold the old memory for a few seconds, until it sees that it stopped changing. `wait`
    /// pauses between tries and returns false to give up.
    pub fn new_when_free(name: &str, mut wait: impl FnMut() -> bool) -> Option<Writer> {
        loop {
            if let Ok(w) = Writer::new(name) { return Some(w); }
            if !wait() { return None; }
        }
    }

    pub fn write(&self, r: &Reading) {
        let text = &r.detail.as_bytes()[..r.detail.len().min(POWER_AT - 20)];
        unsafe {
            let p = self.0.p;
            std::ptr::copy_nonoverlapping(text.as_ptr(), p.add(20), text.len());
            (p.add(16) as *mut i32).write_volatile(text.len() as i32);
            (p.add(POWER_AT) as *mut f64).write_volatile(r.power.unwrap_or(f64::NAN));
            (p as *mut f64).write_volatile(r.temp.unwrap_or(f64::NAN));
            (p.add(8) as *mut i64).write_volatile(ticks());
        }
    }
}

/// The app's side. Keeps the memory open between readings.
pub struct Reader { name: String, view: Option<View> }

impl Reader {
    pub fn new(name: &str) -> Reader { Reader { name: name.into(), view: None } }

    pub fn read(&mut self) -> Reading {
        let none = |s: &str| Reading { temp: None, detail: s.into(), power: None };
        unsafe {
            if self.view.is_none() {
                const READ: u32 = 4;
                let map = OpenFileMappingW(READ, 0, wide(&self.name).as_ptr());
                if map == 0 {
                    let e = last_error();
                    return if e == 2 { none("The CPU temperature service is not running. Run the setup program to add it.") }
                        else { none(&format!("The CPU temperature could not be read: {}", error_text(e))) };
                }
                let p = MapViewOfFile(map, READ, 0, 0, SIZE);
                if p.is_null() { let e = last_error(); CloseHandle(map); return none(&format!("The CPU temperature could not be read: {}", error_text(e))); }
                self.view = Some(View { map, p });
            }
            let p = self.view.as_ref().unwrap().p;
            let age = (ticks() - (p.add(8) as *const i64).read_volatile()) as f64 / per_second() as f64;
            if age > MAX_AGE {
                self.view = None; // a restarted service uses new memory
                return none("The CPU temperature service stopped answering.");
            }
            let n = (p.add(16) as *const i32).read_volatile().clamp(0, POWER_AT as i32 - 20) as usize;
            let t = (p as *const f64).read_volatile();
            let w = (p.add(POWER_AT) as *const f64).read_volatile();
            let power = (w > 0.5 && w < 1000.0).then_some(w);
            Reading { temp: plausible(t).then_some(t), detail: String::from_utf8_lossy(std::slice::from_raw_parts(p.add(20), n)).into(), power }
        }
    }
}

/// Evens out the CPU temperature, which jumps by 20 degrees in a second: up quickly, down slowly.
#[derive(Default)]
pub struct Smoother { pub value: Option<f64>, missed: i32 }

impl Smoother {
    /// Call once a second. None when there has been no reading for a while.
    pub fn next(&mut self, reading: Option<f64>) -> Option<f64> {
        const HOLD_SECONDS: i32 = 5;
        if let Some(r) = reading {
            self.missed = 0;
            self.value = Some(self.value.map_or(r, |v| v + (r - v) * if r > v { 0.4 } else { 0.1 }));
        } else {
            self.missed += 1;
            if self.missed > HOLD_SECONDS { self.value = None; }
        }
        self.value
    }
}
