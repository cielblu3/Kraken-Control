//! Reads the CPU temperature through the PawnIO driver. The driver runs only small signed
//! modules; the two here can do nothing but read such registers.

use crate::cpu::{plausible, Reading};
use crate::util::*;
use crate::win::*;
use std::arch::x86_64::__cpuid;

const INTEL: &[u8] = include_bytes!("../pawnio/IntelMSR.bin");
const AMD: &[u8] = include_bytes!("../pawnio/AMDFamily17.bin");

/// A PawnIO module loaded into the driver.
pub(crate) struct Module(H);
impl Drop for Module { fn drop(&mut self) { unsafe { CloseHandle(self.0) }; } }

impl Module {
    pub(crate) fn load(code: &[u8]) -> Result<Module, u32> {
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
    fn call(&self, name: &str, arg: u64) -> Option<u64> { let mut out = [0]; self.run(name, &[arg], &mut out).ok().map(|_| out[0]) }

    /// Calls one of the module's functions.
    pub(crate) fn run(&self, name: &str, args: &[u64], out: &mut [u64]) -> Result<(), u32> {
        const EXECUTE: u32 = 41394 << 16 | 0x841 << 2;
        let mut input = vec![0u8; 32];
        input[..name.len()].copy_from_slice(name.as_bytes());
        input.extend(args.iter().flat_map(|a| a.to_le_bytes()));
        let mut n = 0;
        let ok = unsafe { DeviceIoControl(self.0, EXECUTE, input.as_ptr() as *const _, input.len() as u32, out.as_mut_ptr() as *mut _, out.len() as u32 * 8, &mut n, std::ptr::null_mut()) };
        if ok != 0 { Ok(()) } else { Err(last_error()) }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Maker { Intel, Amd, Other }

pub struct Sensor { name: String, maker: Maker, module: Result<Module, u32>, pci: H, energy: Option<(u32, i64)> }

impl Drop for Sensor { fn drop(&mut self) { unsafe { CloseHandle(self.pci) }; } }

/// The processor's maker and name, as the processor reports them.
pub fn cpu_name() -> (&'static str, String) {
    let v = __cpuid(0);
    let vendor: Vec<u8> = [v.ebx, v.edx, v.ecx].iter().flat_map(|r| r.to_le_bytes()).collect();
    let maker = match vendor.as_slice() { b"GenuineIntel" => "Intel", b"AuthenticAMD" => "AMD", _ => "" };
    let name: Vec<u8> = if __cpuid(0x8000_0000).eax < 0x8000_0004 { vendor }
        else { (0x8000_0002..=0x8000_0004u32).flat_map(|i| { let r = __cpuid(i); [r.eax, r.ebx, r.ecx, r.edx] }).flat_map(|r| r.to_le_bytes()).collect() };
    (maker, String::from_utf8_lossy(&name).trim_matches(['\0', ' ']).split_whitespace().collect::<Vec<_>>().join(" "))
}

impl Sensor {
    pub fn open() -> Sensor {
        let v = __cpuid(0);
        let vendor: Vec<u8> = [v.ebx, v.edx, v.ecx].iter().flat_map(|r| r.to_le_bytes()).collect();
        let id = __cpuid(1).eax;
        let family = (id >> 8 & 15) + if id >> 8 & 15 == 15 { id >> 20 & 255 } else { 0 };
        let maker = match (vendor.as_slice(), family) { (b"GenuineIntel", 6) => Maker::Intel, (b"AuthenticAMD", 0x17..) => Maker::Amd, _ => Maker::Other };
        Sensor {
            name: cpu_name().1,
            maker,
            module: match maker { Maker::Intel => Module::load(INTEL), Maker::Amd => Module::load(AMD), Maker::Other => Err(0) },
            // Hardware monitors agree to take turns on this register with this mutex.
            pci: unsafe { CreateMutexW(std::ptr::null(), 0, wide(r"Global\Access_PCI").as_ptr()) },
            energy: None,
        }
    }

    pub fn read(&mut self) -> Reading {
        const MISSING: [u32; 2] = [2, 3];
        let power = if self.maker == Maker::Other { None } else { self.power() };
        let none = |why: &str| Reading { temp: None, detail: format!("{}{why}", self.name), power: None };
        if self.maker == Maker::Other { return none(" is not supported."); }
        let m = match &self.module {
            Ok(m) => m,
            Err(e) if MISSING.contains(e) => return none(" needs the PawnIO driver. Run the setup program to add it."),
            Err(e) => return none(&format!(": the PawnIO driver could not be used. {}", error_text(*e))),
        };
        let (temp, what) = if self.maker == Maker::Intel { (intel(m), "CPU Package") } else { (self.amd(m), "Core (Tctl/Tdie)") };
        match temp.filter(|&t| plausible(t)) {
            Some(t) => Reading { temp: Some(t), detail: format!("{}, {what}", self.name), power },
            None => none(" gave no temperature. Restarting the PC may help."),
        }
    }

    /// The processor's power since the last reading, from its energy counter (RAPL).
    fn power(&mut self) -> Option<f64> {
        let (units, counter) = if self.maker == Maker::Intel { (0x606, 0x611) } else { (0xC001_0299, 0xC001_029B) };
        let m = self.module.as_ref().ok()?;
        let unit = m.call("ioctl_read_msr", units)?;
        let joules = 1.0 / (1u64 << (unit >> 8 & 0x1F)) as f64;
        let now = m.call("ioctl_read_msr", counter)? as u32;
        let mut t = 0;
        unsafe { QueryPerformanceCounter(&mut t) };
        let before = self.energy.replace((now, t));
        let (then, t0) = before?;
        let mut f = 1;
        unsafe { QueryPerformanceFrequency(&mut f) };
        let seconds = (t - t0) as f64 / f as f64;
        let w = now.wrapping_sub(then) as f64 * joules / seconds;
        (seconds > 0.2 && w > 0.5 && w < 1000.0).then_some(w)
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
