//! Windows' sound devices, and which one is the default. Called through COM tables, like Media Foundation.

use crate::util::wide;
use crate::video::{method, Com};
use crate::win::*;
use std::ptr::null_mut;

type Hr = i32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flow { Output, Microphone }

#[derive(Clone, Debug, PartialEq)]
pub struct Endpoint { pub id: String, pub name: String }

/// The sound devices of this PC, real or simulated.
pub trait Sounds: Send {
    /// Runs once, on the thread that uses it.
    fn begin(&mut self) {}
    /// Those that are plugged in and not turned off in Windows.
    fn active(&self, flow: Flow) -> Result<Vec<Endpoint>, String>;
    fn default_id(&self, flow: Flow) -> Option<String>;
    /// Makes one the default for sound, media and calls.
    fn set_default(&mut self, id: &str) -> Result<(), String>;
}

const ENUMERATOR: GUID = GUID(0xBCDE0395, 0xE52F, 0x467C, [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E]);
const IID_ENUMERATOR: GUID = GUID(0xA95664D2, 0x9614, 0x4F35, [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6]);
// Windows has no public call that changes the default device. This is the undocumented interface its own
// Sound control panel uses.
const POLICY: GUID = GUID(0x870AF99C, 0x171D, 0x4F9E, [0xAF, 0x0D, 0xE6, 0x3D, 0xF4, 0x0C, 0x2B, 0xC9]);
const IID_POLICY: GUID = GUID(0xF8679F50, 0x850A, 0x41CF, [0x9C, 0x72, 0x43, 0x0F, 0x29, 0x02, 0x90, 0xC8]);
const SET_DEFAULT: usize = 13;

const IN_ANY_PROCESS: u32 = 0x17;
const ACTIVE: u32 = 1;
const ROLES: [u32; 3] = [0, 1, 2]; // sound, media, calls

#[repr(C)]
struct PropertyKey(GUID, u32);
const FRIENDLY_NAME: PropertyKey = PropertyKey(GUID(0xA45C254E, 0xDF1C, 0x4EFD, [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0]), 14);
#[repr(C)]
struct PropVariant { kind: u16, reserved: [u16; 3], text: *mut u16, more: usize }

fn check(r: Hr) -> Result<(), String> { if r >= 0 { Ok(()) } else { Err(format!("Windows refused it ({:08X}).", r as u32)) } }

fn create(class: &GUID, iid: &GUID) -> Result<Com, String> {
    let mut o = null_mut();
    check(unsafe { CoCreateInstance(class, null_mut(), IN_ANY_PROCESS, iid, &mut o) })?;
    Ok(Com(o))
}

/// Text that Windows allocated, which is freed here.
unsafe fn take_text(p: *mut u16) -> String {
    if p.is_null() { return String::new(); }
    let n = (0..).take_while(|&i| *p.add(i) != 0).count();
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
    CoTaskMemFree(p as _);
    s
}

unsafe fn id_of(device: &Com) -> Result<String, String> {
    let mut p = null_mut();
    check(method::<unsafe extern "system" fn(Ptr, *mut *mut u16) -> Hr>(device.0, 5)(device.0, &mut p))?;
    Ok(take_text(p))
}

unsafe fn name_of(device: &Com) -> Option<String> {
    const READ: u32 = 0;
    const TEXT: u16 = 31;
    let mut store = null_mut();
    check(method::<unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> Hr>(device.0, 4)(device.0, READ, &mut store)).ok()?;
    let store = Com(store);
    let mut v = PropVariant { kind: 0, reserved: [0; 3], text: null_mut(), more: 0 };
    check(method::<unsafe extern "system" fn(Ptr, *const PropertyKey, *mut PropVariant) -> Hr>(store.0, 5)(store.0, &FRIENDLY_NAME, &mut v)).ok()?;
    if v.kind == TEXT { Some(take_text(v.text)) } else { PropVariantClear(&mut v as *mut _ as Ptr); None }
}

pub struct Windows;

impl Sounds for Windows {
    fn begin(&mut self) { unsafe { CoInitializeEx(null_mut(), 0) }; }

    fn active(&self, flow: Flow) -> Result<Vec<Endpoint>, String> {
        let e = create(&ENUMERATOR, &IID_ENUMERATOR)?;
        let mut out = vec![];
        unsafe {
            let mut list = null_mut();
            check(method::<unsafe extern "system" fn(Ptr, u32, u32, *mut Ptr) -> Hr>(e.0, 3)(e.0, flow as u32, ACTIVE, &mut list))?;
            let list = Com(list);
            let mut n = 0u32;
            check(method::<unsafe extern "system" fn(Ptr, *mut u32) -> Hr>(list.0, 3)(list.0, &mut n))?;
            for i in 0..n {
                // One can vanish between counting and reading.
                let mut d = null_mut();
                if method::<unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> Hr>(list.0, 4)(list.0, i, &mut d) < 0 { continue; }
                let d = Com(d);
                if let Ok(id) = id_of(&d) { out.push(Endpoint { id, name: name_of(&d).unwrap_or_default() }); }
            }
        }
        Ok(out)
    }

    fn default_id(&self, flow: Flow) -> Option<String> {
        let e = create(&ENUMERATOR, &IID_ENUMERATOR).ok()?;
        unsafe {
            let mut d = null_mut();
            check(method::<unsafe extern "system" fn(Ptr, u32, u32, *mut Ptr) -> Hr>(e.0, 4)(e.0, flow as u32, ROLES[0], &mut d)).ok()?;
            id_of(&Com(d)).ok()
        }
    }

    fn set_default(&mut self, id: &str) -> Result<(), String> {
        let p = create(&POLICY, &IID_POLICY)?;
        let id = wide(id);
        for role in ROLES { check(unsafe { method::<unsafe extern "system" fn(Ptr, *const u16, u32) -> Hr>(p.0, SET_DEFAULT)(p.0, id.as_ptr(), role) })?; }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Goes through Windows' real interfaces. The id cannot exist, so nothing on the PC changes.
    #[test]
    fn windows_answers() {
        std::thread::spawn(|| {
            let mut w = Windows;
            w.begin();
            for f in [Flow::Output, Flow::Microphone] {
                let all = w.active(f).unwrap();
                if let Some(d) = w.default_id(f) { assert!(all.iter().any(|e| e.id == d && !e.name.is_empty())); }
            }
            assert!(w.set_default("{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}").is_err());
        }).join().unwrap();
    }
}
