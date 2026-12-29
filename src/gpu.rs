//! Graphics card readings for web pages: name, load, temperature, clock, fan speed and power.
//! Windows itself gives most of them (the same source as Task Manager). NVIDIA's driver also
//! and AMD's drivers also give the power in watts, through their own libraries.

use crate::util::wide;
use crate::win::*;
use std::ptr::{null, null_mut};

#[derive(Clone, Default, Debug)]
pub struct Reading {
    pub name: String,
    /// 0 to 1.
    pub load: Option<f64>,
    pub temperature: Option<f64>,
    pub frequency: Option<f64>,
    pub max_frequency: Option<f64>,
    pub fan: Option<f64>,
    pub power: Option<f64>,
}

pub struct Gpu {
    name: String,
    luid: (u32, i32),
    adapter: u32,
    nvml: Option<Nvml>,
    adl: Option<Adl>,
    load: Option<Load>,
    max_frequency: f64,
}

impl Drop for Gpu {
    fn drop(&mut self) {
        if self.adapter != 0 { unsafe { D3DKMTCloseAdapter(&self.adapter) }; }
    }
}

impl Gpu {
    /// The card with the most memory of its own. None when there is only the built-in display adapter.
    pub fn open() -> Option<Gpu> {
        let (name, luid, vendor) = biggest_card()?;
        let mut open = [0u32; 3];
        open[0] = luid.0;
        open[1] = luid.1 as u32;
        let adapter = if unsafe { D3DKMTOpenAdapterFromLuid(open.as_mut_ptr()) } == 0 { open[2] } else { 0 };
        const NVIDIA: u32 = 0x10DE;
        const AMD: u32 = 0x1002;
        let nvml = if vendor == NVIDIA { Nvml::open() } else { None };
        let adl = if vendor == AMD { Adl::open(&name) } else { None };
        let load = if nvml.is_none() && adl.is_none() { Load::open(luid) } else { None };
        Some(Gpu { name, luid, adapter, nvml, adl, load, max_frequency: 0.0 })
    }

    /// Where the readings come from, for the diagnostic report.
    pub fn source(&self) -> &'static str {
        if self.nvml.is_some() { "NVIDIA driver" } else if self.adl.is_some() { "AMD driver" } else { "Windows" }
    }

    pub fn read(&mut self) -> Reading {
        let mut r = Reading { name: self.name.clone(), ..Default::default() };
        if self.adapter != 0 {
            // D3DKMT_ADAPTER_PERFDATA: temperature in tenths of a degree, fan in rpm.
            let mut a = [0u8; 64];
            if query(self.adapter, ADAPTER_PERFDATA, &mut a) {
                let fan = u32::from_le_bytes(a[48..52].try_into().unwrap());
                let temp = u32::from_le_bytes(a[56..60].try_into().unwrap());
                if temp > 0 && temp < 1500 { r.temperature = Some(temp as f64 / 10.0); }
                if fan > 0 && fan < 20000 { r.fan = Some(fan as f64); }
            }
            // D3DKMT_NODE_PERFDATA for the first engine, which draws: clock in hertz.
            let mut n = [0u8; 64];
            if query(self.adapter, NODE_PERFDATA, &mut n) {
                let hz = u64::from_le_bytes(n[8..16].try_into().unwrap());
                let max = u64::from_le_bytes(n[16..24].try_into().unwrap());
                if hz > 0 { r.frequency = Some(hz as f64 / 1e6); }
                if max > 0 { self.max_frequency = self.max_frequency.max(max as f64 / 1e6); }
            }
        }
        if let Some(n) = &self.nvml {
            let v = n.read();
            r.load = v.load.or(r.load);
            r.temperature = v.temperature.or(r.temperature);
            r.frequency = v.frequency.or(r.frequency);
            r.power = v.power;
            if let Some(m) = v.max_frequency { self.max_frequency = self.max_frequency.max(m); }
        }
        if let Some(a) = &self.adl {
            let v = a.read();
            r.load = v.load.or(r.load);
            r.temperature = v.temperature.or(r.temperature);
            r.frequency = v.frequency.or(r.frequency);
            r.fan = v.fan.or(r.fan);
            r.power = v.power;
        }
        if let Some(l) = &mut self.load { r.load = l.read(); }
        if let Some(f) = r.frequency { self.max_frequency = self.max_frequency.max(f); }
        if self.max_frequency > 0.0 { r.max_frequency = Some(self.max_frequency); }
        let _ = self.luid;
        r
    }
}

const NODE_PERFDATA: u32 = 61;
const ADAPTER_PERFDATA: u32 = 62;

fn query(adapter: u32, kind: u32, out: &mut [u8]) -> bool {
    #[repr(C)]
    struct Query { adapter: u32, kind: u32, data: *mut u8, size: u32 }
    let size = if kind == NODE_PERFDATA { 56 } else { 64 };
    out.fill(0);
    let q = Query { adapter, kind, data: out.as_mut_ptr(), size };
    unsafe { D3DKMTQueryAdapterInfo(&q as *const Query as Ptr) == 0 }
}

/// Name, LUID and maker of the card with the most memory of its own.
fn biggest_card() -> Option<(String, (u32, i32), u32)> {
    let mut best: Option<(u64, String, (u32, i32), u32)> = None;
    each_card(|d, vendor| {
        let word = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
        let memory = u64::from_le_bytes(d[272..280].try_into().unwrap());
        if best.as_ref().is_some_and(|b| b.0 >= memory) { return; }
        best = Some((memory, description(d), (word(296), word(300) as i32), vendor));
    });
    best.map(|b| (b.1, b.2, b.3))
}

/// The PCI ids of every card: maker of the chip, chip, and the card's own id with its maker in the lower half.
pub fn cards() -> Vec<(u32, u32, u32)> {
    let mut v = vec![];
    each_card(|d, vendor| {
        let word = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
        let c = (vendor, word(260), word(264));
        if !v.contains(&c) { v.push(c); }
    });
    v
}

/// What Windows calls a card, by the ids that `cards` gives.
pub fn card_name(card: (u32, u32, u32)) -> Option<String> {
    let mut name = None;
    each_card(|d, vendor| {
        let word = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
        if name.is_none() && (vendor, word(260), word(264)) == card { name = Some(description(d)).filter(|n| !n.is_empty()); }
    });
    name
}

fn description(d: &[u8; 312]) -> String {
    let text: Vec<u16> = d[..256].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&text).trim().into()
}

/// Calls `f` with Windows' description and the maker of each real card.
fn each_card(mut f: impl FnMut(&[u8; 312], u32)) {
    const FACTORY1: GUID = GUID(0x770aae78, 0xf26f, 0x4dba, [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87]);
    const SOFTWARE: u32 = 2;
    const MICROSOFT: u32 = 0x1414;
    unsafe {
        let mut factory: Ptr = null_mut();
        if CreateDXGIFactory1(&FACTORY1, &mut factory) < 0 || factory.is_null() { return; }
        for i in 0..8u32 {
            let mut a: Ptr = null_mut();
            let enum1: unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> i32 = std::mem::transmute(vtable(factory, 12));
            if enum1(factory, i, &mut a) < 0 || a.is_null() { break; }
            let mut d = [0u8; 312];
            let desc1: unsafe extern "system" fn(Ptr, *mut u8) -> i32 = std::mem::transmute(vtable(a, 10));
            let ok = desc1(a, d.as_mut_ptr()) >= 0;
            release(a);
            if !ok { continue; }
            let word = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
            let (vendor, flags) = (word(256), word(304));
            if flags & SOFTWARE != 0 || vendor == MICROSOFT { continue; }
            f(&d, vendor);
        }
        release(factory);
    }
}

unsafe fn vtable(o: Ptr, i: usize) -> usize { *(*(o as *const *const usize)).add(i) }
unsafe fn release(o: Ptr) {
    let f: unsafe extern "system" fn(Ptr) -> u32 = std::mem::transmute(vtable(o, 2));
    f(o);
}

/// Load from the GPU Engine counters, as Task Manager counts it: the busiest engine of the card.
struct Load { query: H, counter: H, luid: String }

impl Load {
    fn open(luid: (u32, i32)) -> Option<Load> {
        unsafe {
            let (mut query, mut counter) = (0, 0);
            if PdhOpenQueryW(null(), 0, &mut query) != 0 { return None; }
            if PdhAddEnglishCounterW(query, wide(r"\GPU Engine(*)\Utilization Percentage").as_ptr(), 0, &mut counter) != 0 { PdhCloseQuery(query); return None; }
            PdhCollectQueryData(query);
            Some(Load { query, counter, luid: format!("luid_0x{:08x}_0x{:08x}_", luid.1 as u32, luid.0) })
        }
    }

    fn read(&mut self) -> Option<f64> {
        const DOUBLE: u32 = 0x200;
        const MORE_DATA: u32 = 0x800007D2;
        #[repr(C)]
        struct Item { name: *const u16, status: u32, value: f64 }
        unsafe {
            if PdhCollectQueryData(self.query) != 0 { return None; }
            let (mut size, mut count) = (0u32, 0u32);
            if PdhGetFormattedCounterArrayW(self.counter, DOUBLE, &mut size, &mut count, null_mut()) != MORE_DATA { return None; }
            let mut buf = vec![0u64; size as usize / 8 + 1];
            if PdhGetFormattedCounterArrayW(self.counter, DOUBLE, &mut size, &mut count, buf.as_mut_ptr() as Ptr) != 0 { return None; }
            let items = std::slice::from_raw_parts(buf.as_ptr() as *const Item, count as usize);
            let mut engines: Vec<(String, f64)> = Vec::new();
            for it in items {
                if it.status > 1 || it.name.is_null() { continue; }
                let n = (0..).take_while(|&i| *it.name.add(i) != 0).count();
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(it.name, n)).to_ascii_lowercase();
                let Some(at) = name.find(&self.luid) else { continue };
                // "..._luid_0x..._0x..._phys_0_eng_3_engtype_3D": one engine, used by one process.
                let engine = name[at..].split("_engtype").next().unwrap_or("").to_string();
                match engines.iter_mut().find(|e| e.0 == engine) { Some(e) => e.1 += it.value, None => engines.push((engine, it.value)) }
            }
            Some((engines.iter().map(|e| e.1).fold(0.0, f64::max) / 100.0).clamp(0.0, 1.0))
        }
    }
}

impl Drop for Load { fn drop(&mut self) { unsafe { PdhCloseQuery(self.query) }; } }

/// NVIDIA's management library, installed with its driver.
struct Nvml { dll: H, device: Ptr }

impl Nvml {
    fn open() -> Option<Nvml> {
        const SYSTEM32_ONLY: u32 = 0x800;
        unsafe {
            let mut dll = LoadLibraryExW(wide("nvml.dll").as_ptr(), 0, SYSTEM32_ONLY);
            if dll == 0 {
                // Newer drivers keep it only in their own folder in the driver store.
                const NEXT_TO_IT: u32 = 8;
                if let Some(p) = driver_store_nvml() { dll = LoadLibraryExW(wide(&p.to_string_lossy()).as_ptr(), 0, NEXT_TO_IT); }
            }
            if dll == 0 { return None; }
            let n = Nvml { dll, device: null_mut() };
            let init: Option<unsafe extern "system" fn() -> i32> = n.f("nvmlInit_v2\0");
            if init.map_or(true, |f| f() != 0) { return None; }
            let mut n = n;
            let get: Option<unsafe extern "system" fn(u32, *mut Ptr) -> i32> = n.f("nvmlDeviceGetHandleByIndex_v2\0");
            if get.map_or(true, |f| f(0, &mut n.device) != 0) { return None; }
            Some(n)
        }
    }

    unsafe fn f<T>(&self, name: &str) -> Option<T> {
        let p = GetProcAddress(self.dll, name.as_ptr());
        (p != 0).then(|| std::mem::transmute_copy(&p))
    }

    fn read(&self) -> Reading {
        let mut r = Reading::default();
        unsafe {
            let d = self.device;
            let mut v = 0u32;
            if let Some(f) = self.f::<unsafe extern "system" fn(Ptr, *mut u32) -> i32>("nvmlDeviceGetPowerUsage\0") { if f(d, &mut v) == 0 { r.power = Some(v as f64 / 1000.0); } }
            if let Some(f) = self.f::<unsafe extern "system" fn(Ptr, u32, *mut u32) -> i32>("nvmlDeviceGetTemperature\0") { if f(d, 0, &mut v) == 0 { r.temperature = Some(v as f64); } }
            if let Some(f) = self.f::<unsafe extern "system" fn(Ptr, u32, *mut u32) -> i32>("nvmlDeviceGetClockInfo\0") { if f(d, 0, &mut v) == 0 { r.frequency = Some(v as f64); } }
            if let Some(f) = self.f::<unsafe extern "system" fn(Ptr, u32, *mut u32) -> i32>("nvmlDeviceGetMaxClockInfo\0") { if f(d, 0, &mut v) == 0 && v > 0 { r.max_frequency = Some(v as f64); } }
            let mut u = [0u32; 2];
            if let Some(f) = self.f::<unsafe extern "system" fn(Ptr, *mut u32) -> i32>("nvmlDeviceGetUtilizationRates\0") { if f(d, u.as_mut_ptr()) == 0 { r.load = Some(u[0] as f64 / 100.0); } }
        }
        r
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        unsafe {
            if let Some(f) = self.f::<unsafe extern "system" fn() -> i32>("nvmlShutdown\0") { f(); }
            FreeLibrary(self.dll);
        }
    }
}

/// nvml.dll in the newest NVIDIA display driver folder of the driver store.
fn driver_store_nvml() -> Option<std::path::PathBuf> {
    let windows = std::env::var_os("SystemRoot")?;
    let store = std::path::Path::new(&windows).join(r"System32\DriverStore\FileRepository");
    let mut found: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(store).ok()?.flatten()
        .filter(|e| e.file_name().to_string_lossy().to_ascii_lowercase().starts_with("nv_dispi.inf"))
        .map(|e| e.path().join("nvml.dll"))
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
        .collect();
    found.sort();
    found.pop().map(|f| f.1)
}

/// One of the 256-byte texts in AMD's description of a card.
fn text_at(c: &[u8], o: usize) -> String { String::from_utf8_lossy(&c[o..o + 256].iter().copied().take_while(|&b| b != 0).collect::<Vec<u8>>()).into_owned() }

/// The index AMD's library has for a card with these PCI ids.
pub fn adapter_of(list: &[Vec<u8>], (vendor, chip, card): (u32, u32, u32)) -> Option<i32> {
    const PNP: usize = 1312;
    let id = format!("VEN_{vendor:04X}&DEV_{chip:04X}&SUBSYS_{card:08X}");
    list.iter().find(|c| text_at(c, PNP).to_uppercase().contains(&id)).map(|c| i32::from_le_bytes(c[4..8].try_into().unwrap()))
}

/// One device on an AMD card's own I2C bus, reached through the driver.
pub struct Bus { adl: Adl, address: u8 }
// The library's context is only used by the thread that holds this.
unsafe impl Send for Bus {}

impl Bus {
    pub fn open(card: (u32, u32, u32), address: u8) -> Option<Bus> {
        let (mut adl, list) = Adl::load()?;
        adl.index = adapter_of(&list, card)?;
        Some(Bus { adl, address })
    }

    fn transfer(&self, write: bool, offset: i32, data: &mut [u8]) -> Result<(), String> {
        /// ADLI2C.
        #[repr(C)]
        struct Transfer { size: i32, line: i32, address: i32, offset: i32, action: i32, khz: i32, length: i32, data: *mut u8 }
        const _: () = assert!(std::mem::size_of::<Transfer>() == 40);
        const CARD_MAKERS_LINE: i32 = 1;
        let mut t = Transfer { size: std::mem::size_of::<Transfer>() as i32, line: CARD_MAKERS_LINE, address: (self.address as i32) << 1, offset, action: if write { 2 } else { 1 }, khz: 100, length: data.len() as i32, data: data.as_mut_ptr() };
        unsafe {
            let f: unsafe extern "system" fn(Ptr, i32, *mut Transfer) -> i32 = self.adl.f("ADL2_Display_WriteAndReadI2C\0").ok_or("AMD's driver cannot do this")?;
            match f(self.adl.context, self.adl.index, &mut t) { 0 => Ok(()), e => Err(format!("AMD's driver answered {e}")) }
        }
    }
}

impl crate::sapphire::Registers for Bus {
    fn read(&mut self, register: u8) -> Result<u8, String> { let mut b = [0u8]; self.transfer(false, register as i32, &mut b)?; Ok(b[0]) }
    fn write(&mut self, register: u8, value: u8) -> Result<(), String> { self.transfer(true, 0, &mut [register, value]) }
}

/// AMD's display library, installed with its driver.
struct Adl { dll: H, context: Ptr, index: i32 }

unsafe extern "system" fn adl_alloc(size: i32) -> Ptr { CoTaskMemAlloc(size.max(0) as usize) }

impl Adl {
    /// Loads the library, without a card yet, and gives its list of them. Several entries can share a card.
    fn load() -> Option<(Adl, Vec<Vec<u8>>)> {
        const SYSTEM32_ONLY: u32 = 0x800;
        const INFO_SIZE: usize = 1572;
        unsafe {
            let dll = LoadLibraryExW(wide("atiadlxx.dll").as_ptr(), 0, SYSTEM32_ONLY);
            if dll == 0 { return None; }
            let mut a = Adl { dll, context: null_mut(), index: -1 };
            let create: Option<unsafe extern "system" fn(unsafe extern "system" fn(i32) -> Ptr, i32, *mut Ptr) -> i32> = a.f("ADL2_Main_Control_Create\0");
            if create.map_or(true, |f| f(adl_alloc, 1, &mut a.context) != 0) { a.context = null_mut(); return None; }
            let count: unsafe extern "system" fn(Ptr, *mut i32) -> i32 = a.f("ADL2_Adapter_NumberOfAdapters_Get\0")?;
            let infos: unsafe extern "system" fn(Ptr, *mut u8, i32) -> i32 = a.f("ADL2_Adapter_AdapterInfo_Get\0")?;
            let mut n = 0;
            if count(a.context, &mut n) != 0 || n <= 0 || n > 256 { return None; }
            let mut buf = vec![0u8; INFO_SIZE * n as usize];
            if infos(a.context, buf.as_mut_ptr(), buf.len() as i32) != 0 { return None; }
            Some((a, buf.chunks(INFO_SIZE).map(<[u8]>::to_vec).collect()))
        }
    }

    fn open(name: &str) -> Option<Adl> {
        let (mut a, list) = Adl::load()?;
        // The first with the same name as the card found is used.
        let mut first_amd = -1;
        for c in &list {
            let int = |o: usize| i32::from_le_bytes(c[o..o + 4].try_into().unwrap());
            if int(276) != 1002 { continue; }
            if first_amd < 0 { first_amd = int(4); }
            if text_at(c, 280).trim() == name.trim() { a.index = int(4); break; }
        }
        if a.index < 0 { a.index = first_amd; }
        if a.index < 0 || a.data().is_none() { return None; }
        Some(a)
    }

    unsafe fn f<T>(&self, name: &str) -> Option<T> {
        let p = GetProcAddress(self.dll, name.as_ptr());
        (p != 0).then(|| std::mem::transmute_copy(&p))
    }

    /// The driver's sensor list: for each sensor, whether it is there and its value.
    fn data(&self) -> Option<Vec<(i32, i32)>> {
        unsafe {
            let get: unsafe extern "system" fn(Ptr, i32, *mut i32) -> i32 = self.f("ADL2_New_QueryPMLogData_Get\0")?;
            let mut out = vec![0i32; 1 + 256 * 2];
            if get(self.context, self.index, out.as_mut_ptr()) != 0 { return None; }
            Some(out[1..].chunks(2).map(|c| (c[0], c[1])).collect())
        }
    }

    fn read(&self) -> Reading {
        const GFX_CLOCK: usize = 1;
        const EDGE: usize = 8;
        const FAN_RPM: usize = 14;
        const ACTIVITY: usize = 19;
        const ASIC_POWER: usize = 23;
        const BOARD_POWER: usize = 73;
        let mut r = Reading::default();
        let Some(d) = self.data() else { return r };
        let get = |i: usize| d.get(i).filter(|s| s.0 != 0).map(|s| s.1 as f64);
        r.frequency = get(GFX_CLOCK).filter(|&v| v > 0.0);
        r.temperature = get(EDGE).filter(|&v| v > 0.0);
        r.fan = get(FAN_RPM);
        r.load = get(ACTIVITY).map(|v| (v / 100.0).clamp(0.0, 1.0));
        r.power = get(BOARD_POWER).filter(|&v| v > 0.0).or(get(ASIC_POWER).filter(|&v| v > 0.0));
        r
    }
}

impl Drop for Adl {
    fn drop(&mut self) {
        unsafe {
            if !self.context.is_null() {
                if let Some(f) = self.f::<unsafe extern "system" fn(Ptr) -> i32>("ADL2_Main_Control_Destroy\0") { f(self.context); }
            }
            FreeLibrary(self.dll);
        }
    }
}

/// Reads the card once a second on a thread of its own while someone wants it, and lets go of the
/// driver's library as soon as nobody does. A driver that hangs then never holds up the cooler.
#[derive(Clone)]
pub struct Monitor(std::sync::Arc<(Opener, std::sync::Mutex<Watched>)>);

pub type Source = Box<dyn FnMut() -> Reading>;
type Opener = Box<dyn Fn() -> Option<Source> + Send + Sync>;

#[derive(Default)]
struct Watched { wanted: u32, running: bool, latest: Option<(std::time::Instant, Reading)> }

/// Who wants the readings.
pub const FOR_CURVES: u32 = 1;
pub const FOR_WINDOW: u32 = 2;
pub const FOR_SCREEN: u32 = 4;
/// The first of the lights in glow; each has the next bit.
pub const FOR_LIGHTS: u32 = 8;

impl Monitor {
    pub fn new(open: impl Fn() -> Option<Source> + Send + Sync + 'static) -> Monitor { Monitor(std::sync::Arc::new((Box::new(open), Default::default()))) }

    /// The PC's own graphics card.
    pub fn real() -> Monitor { Monitor::new(|| Gpu::open().map(|mut g| Box::new(move || g.read()) as Source)) }

    pub fn want(&self, who: u32, on: bool) {
        let mut w = self.0 .1.lock().unwrap();
        if on { w.wanted |= who } else { w.wanted &= !who }
        if w.wanted == 0 || w.running { return; }
        let me = self.clone();
        w.running = std::thread::Builder::new().name("GPU".into()).spawn(move || me.run()).is_ok();
    }

    /// The newest reading, unless it is old.
    pub fn latest(&self) -> Option<Reading> {
        const MAX_AGE: u64 = 4;
        self.0 .1.lock().unwrap().latest.as_ref().filter(|l| l.0.elapsed().as_secs() < MAX_AGE).map(|l| l.1.clone())
    }

    fn run(&self) {
        use std::time::{Duration, Instant};
        /// A card that gave nothing is looked for again this often: its driver may have been updated or restarted.
        const RETRY: Duration = Duration::from_secs(20);
        let mut source = (self.0 .0)();
        let mut good = Instant::now();
        loop {
            let r = source.as_mut().map(|s| s());
            if r.as_ref().is_some_and(|r| r.temperature.is_some() || r.load.is_some()) { good = Instant::now(); }
            else if good.elapsed() >= RETRY { source = None; source = (self.0 .0)().or(source); good = Instant::now(); }
            {
                let mut w = self.0 .1.lock().unwrap();
                w.latest = r.map(|r| (Instant::now(), r));
                if w.wanted == 0 { (w.running, w.latest) = (false, None); return; }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

/// One line about the graphics card for the diagnostic report.
pub fn describe() -> String {
    let Some(mut g) = Gpu::open() else { return "none found".into() };
    let r = g.read();
    let v = |x: Option<f64>, unit: &str| x.map_or("-".into(), |x| format!("{x:.0}{unit}"));
    format!("{}, from the {}: load {}, {}, {}, fan {}, power {}",
        r.name, g.source(), v(r.load.map(|l| l * 100.0), "%"), v(r.temperature, " °C"), v(r.frequency, " MHz"), v(r.fan, " rpm"), v(r.power, " W"))
}

/// The card's readings as one entry of NZXT CAM's "gpus" list.
pub fn json(r: &Reading) -> String {
    let n = |v: Option<f64>| v.map_or("0".to_string(), |v| format!("{v:.1}"));
    let name: String = r.name.chars().filter(|c| !matches!(c, '"' | '\\') && !c.is_control()).collect();
    format!(
        concat!("{{\"name\":\"{}\",\"load\":{},\"temperature\":{},\"minTemperature\":0,\"maxTemperature\":100,",
            "\"frequency\":{},\"minFrequency\":0,\"maxFrequency\":{},\"stockFrequency\":{},",
            "\"fanSpeed\":{},\"minFanSpeed\":0,\"maxFanSpeed\":0,\"power\":{}}}"),
        name, r.load.map_or("0".into(), |v| format!("{v:.3}")), n(r.temperature), n(r.frequency), n(r.max_frequency), n(r.max_frequency), n(r.fan), n(r.power)
    )
}
