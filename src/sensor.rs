//! Reads the CPU temperature through the PawnIO driver. The driver runs only the two small signed
//! modules included here, which can do nothing but read such registers.

use crate::cpu::{plausible, Reading};
use crate::util::*;
use crate::win::*;
use std::arch::x86_64::__cpuid;

const INTEL: &[u8] = include_bytes!("../pawnio/IntelMSR.bin");
const AMD: &[u8] = include_bytes!("../pawnio/AMDFamily17.bin");

/// A PawnIO module loaded into the driver.
struct Module(H);
impl Drop for Module { fn drop(&mut self) { unsafe { CloseHandle(self.0) }; } }

impl Module {
    fn load(code: &[u8]) -> Result<Module, u32> {
        const LOAD: u32 = 41394 << 16 | 0x821 << 2;
        unsafe {
            let h = CreateFileW(wide(r"\\?\GLOBALROOT\Device\PawnIO").as_ptr(), GENERIC_RW, SHARE_RW, std::ptr::null(), OPEN_EXISTING, 0, 0);
            if h == INVALID { return Err(last_error()); }
            let m = Module(h);
            let mut n = 0;
            if DeviceIoControl(h, LOAD, code.as_ptr() as *const _, code.len() as u32, std::ptr::null_mut(), 0, &mut n, std::ptr::null_mut()) == 0 { return Err(last_error()); }
            Ok(m)
        }
    }

    /// Calls one of the module's functions with one number and returns the one it gives back.
    fn call(&self, name: &str, arg: u64) -> Option<u64> {
        const EXECUTE: u32 = 41394 << 16 | 0x841 << 2;
        let mut input = [0u8; 40];
        input[..name.len()].copy_from_slice(name.as_bytes());
        input[32..].copy_from_slice(&arg.to_le_bytes());
        let (mut out, mut n) = (0u64, 0);
        let ok = unsafe { DeviceIoControl(self.0, EXECUTE, input.as_ptr() as *const _, 40, &mut out as *mut u64 as *mut _, 8, &mut n, std::ptr::null_mut()) };
        (ok != 0).then_some(out)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Maker { Intel, Amd, Other }

pub struct Sensor { name: String, maker: Maker, module: Result<Module, u32>, pci: H }

impl Drop for Sensor { fn drop(&mut self) { unsafe { CloseHandle(self.pci) }; } }

impl Sensor {
    pub fn open() -> Sensor {
        let v = __cpuid(0);
        let vendor: Vec<u8> = [v.ebx, v.edx, v.ecx].iter().flat_map(|r| r.to_le_bytes()).collect();
        let id = __cpuid(1).eax;
        let family = (id >> 8 & 15) + if id >> 8 & 15 == 15 { id >> 20 & 255 } else { 0 };
        let maker = match (vendor.as_slice(), family) { (b"GenuineIntel", 6) => Maker::Intel, (b"AuthenticAMD", 0x17..) => Maker::Amd, _ => Maker::Other };
        let name: Vec<u8> = if __cpuid(0x8000_0000).eax < 0x8000_0004 { vendor }
            else { (0x8000_0002..=0x8000_0004u32).flat_map(|i| { let r = __cpuid(i); [r.eax, r.ebx, r.ecx, r.edx] }).flat_map(|r| r.to_le_bytes()).collect() };
        Sensor {
            name: String::from_utf8_lossy(&name).trim_matches(['\0', ' ']).split_whitespace().collect::<Vec<_>>().join(" "),
            maker,
            module: match maker { Maker::Intel => Module::load(INTEL), Maker::Amd => Module::load(AMD), Maker::Other => Err(0) },
            // Hardware monitors agree to take turns on this register with this mutex.
            pci: unsafe { CreateMutexW(std::ptr::null(), 0, wide(r"Global\Access_PCI").as_ptr()) },
        }
    }

    pub fn read(&self) -> Reading {
        const MISSING: [u32; 2] = [2, 3];
        let none = |why: &str| Reading { temp: None, detail: format!("{}{why}", self.name) };
        if self.maker == Maker::Other { return none(" is not supported."); }
        let m = match &self.module {
            Ok(m) => m,
            Err(e) if MISSING.contains(e) => return none(" needs the PawnIO driver. Run the setup program to add it."),
            Err(e) => return none(&format!(": the PawnIO driver could not be used. {}", error_text(*e))),
        };
        let (temp, what) = if self.maker == Maker::Intel { (intel(m), "CPU Package") } else { (self.amd(m), "Core (Tctl/Tdie)") };
        match temp.filter(|&t| plausible(t)) {
            Some(t) => Reading { temp: Some(t), detail: format!("{}, {what}", self.name) },
            None => none(" gave no temperature. Restarting the PC may help."),
        }
    }

    fn amd(&self, m: &Module) -> Option<f64> {
        const THERMAL: u64 = 0x59800;
        const ABANDONED: u32 = 0x80;
        unsafe {
            let w = WaitForSingleObject(self.pci, 500);
            if w != 0 && w != ABANDONED { return None; }
            let v = m.call("ioctl_read_smn", THERMAL);
            ReleaseMutex(self.pci);
            Some(amd_temp(v? as u32, &self.name))
        }
    }
}

/// Decodes AMD's temperature register. Some models report more than the real value by design.
pub fn amd_temp(v: u32, name: &str) -> f64 {
    let mut t = (v >> 21) as f64 * 0.125;
    if v & 0x80000 != 0 || v & 0x30000 == 0x30000 { t -= 49.0; } // the register's second range
    let offsets = [("1600X", 20.0), ("1700X", 20.0), ("1800X", 20.0), ("2700X", 10.0), ("Threadripper 19", 27.0), ("Threadripper 29", 27.0)];
    t - offsets.iter().find(|o| name.contains(o.0)).map_or(0.0, |o| o.1)
}

/// Intel gives the distance to the highest allowed temperature.
pub fn intel_temp(limit: Option<u64>, v: u64) -> Option<f64> {
    let max = limit.map(|l| l >> 16 & 255).filter(|&m| m > 0).unwrap_or(100) as f64;
    (v & 1 << 31 != 0).then(|| max - (v >> 16 & 127) as f64)
}

fn intel(m: &Module) -> Option<f64> {
    const READ: &str = "ioctl_read_msr";
    const LIMIT: u64 = 0x1A2;
    const PACKAGE: u64 = 0x1B1;
    const CORE: u64 = 0x19C;
    let limit = m.call(READ, LIMIT);
    let whole_chip = __cpuid(6).eax & 1 << 6 != 0;
    if whole_chip { if let Some(t) = m.call(READ, PACKAGE).and_then(|v| intel_temp(limit, v)) { return Some(t); } }
    // Older models only have one sensor in each core.
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get().min(64));
    let mut hottest: Option<f64> = None;
    for c in 0..cores {
        let before = unsafe { SetThreadAffinityMask(GetCurrentThread(), 1 << c) };
        if before == 0 { continue; }
        if let Some(t) = m.call(READ, CORE).and_then(|v| intel_temp(limit, v)) { hottest = Some(hottest.map_or(t, |h| h.max(t))); }
        unsafe { SetThreadAffinityMask(GetCurrentThread(), before) };
    }
    hottest
}
