//! What can be found out about this PC when something does not work.

use crate::cpu;
use crate::util::*;
use crate::win::*;
use std::fmt::Write;

/// Process id and file name of every running program.
pub fn processes() -> Vec<(u32, String)> {
    let mut out = vec![];
    unsafe {
        const PROCESSES: u32 = 2;
        let snap = CreateToolhelp32Snapshot(PROCESSES, 0);
        if snap == INVALID { return out; }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.size = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e);
        while more != 0 {
            out.push((e.pid, narrow(&e.name)));
            more = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

pub fn cam_running() -> bool { processes().iter().any(|p| p.1.to_uppercase().starts_with("NZXT CAM")) }

/// The separate program that switched the sound to the headset before this app did.
pub fn old_switch_running() -> bool { processes().iter().any(|p| p.1.eq_ignore_ascii_case("barracuda-switch.exe")) }

/// Product ids of the NZXT devices Windows sees, such as "3012".
pub fn nzxt_products() -> Vec<String> {
    let mut ids: Vec<String> = crate::usb::find_nzxt().iter().filter_map(|p| p.to_lowercase().split("pid_").nth(1)?.get(..4).map(String::from)).collect();
    ids.sort();
    ids.dedup();
    ids
}

fn windows() -> OSVERSIONINFOW {
    unsafe {
        let mut v: OSVERSIONINFOW = std::mem::zeroed();
        v.size = std::mem::size_of::<OSVERSIONINFOW>() as u32;
        RtlGetVersion(&mut v);
        v
    }
}
pub fn windows_version() -> String { let v = windows(); format!("{}.{}.{}", v.major, v.minor, v.build) }
pub fn windows_build() -> u32 { windows().build }

/// Every HID device by its ids, with what it says it is, for a device that no driver knows yet.
/// Its serial number is left out. `known` holds the ids that a driver knows.
pub fn hid_devices(found: &[crate::hid::Found], known: &[String]) -> Vec<String> {
    let mut list: Vec<(String, String, Vec<String>)> = vec![];
    for f in found {
        let id = format!("{:04x}:{:04x}", f.vendor, f.product);
        let kind = match f.usage { (1, 2) => "mouse".into(), (1, 6) => "keyboard".into(), (0x59, _) => "Windows Dynamic Lighting".into(), (page, usage) => format!("{page:04X}/{usage:X}") };
        let i = list.iter().position(|d| d.0 == id).unwrap_or_else(|| { list.push((id, String::new(), vec![])); list.len() - 1 });
        if list[i].1.is_empty() { list[i].1 = f.name.clone(); }
        if !list[i].2.contains(&kind) { list[i].2.push(kind); }
    }
    list.sort();
    list.into_iter().map(|(id, name, kinds)| {
        let driver = if known.iter().any(|k| k.eq_ignore_ascii_case(&id)) { "" } else { ", no driver" };
        format!("{id} {}: {}{driver}", if name.is_empty() { "(no name)" } else { &name }, kinds.join(", "))
    }).collect()
}

/// The ids of the connected devices that a driver of this app knows.
fn known_devices() -> Vec<String> {
    use crate::audio::barracuda;
    let mut v: Vec<String> = crate::rgb::plugged().into_iter().map(|d| d.id).collect();
    v.push(format!("{:04x}:{:04x}", crate::usb::VENDOR, crate::usb::PRODUCT));
    v.extend(crate::devices::offers(&crate::hid::plugged()).into_iter().map(|o| o.id));
    if crate::commander::plugged().is_some() { v.push("1b1c:0c2a".into()); }
    if crate::lianli::plugged().is_some() { v.extend(crate::lianli::products().iter().map(|p| format!("{:04x}:{p}", crate::lianli::VENDOR))); }
    if crate::keychron::plugged().is_some() { v.extend(crate::keychron::products().iter().filter_map(|p| p.split(' ').next().map(String::from))); }
    v.extend(crate::hid::find(barracuda::VENDOR).iter().filter(|f| barracuda::is_receiver(f)).map(|f| format!("{:04x}:{:04x}", f.vendor, f.product)));
    v
}

pub fn report() -> String {
    let mut s = String::new();
    let ids: Vec<String> = nzxt_products().iter().map(|i| format!("1e71:{i}")).collect();
    let cpu = cpu::Reader::new(cpu::SHARED_NAME).read();
    let _ = writeln!(s, "Halcyon Control diagnostic report\nVersion: {}\nWindows: {}", crate::VERSION, windows_version());
    let _ = writeln!(s, "NZXT CAM running: {}", if cam_running() { "yes" } else { "no" });
    let _ = writeln!(s, "NZXT USB devices: {}  (Kraken Elite V2 is 1e71:3012)", if ids.is_empty() { "none".into() } else { ids.join(", ") });
    let lian: Vec<String> = crate::lianli::products().iter().map(|i| format!("0cf2:{i}")).collect();
    let lconnect = processes().iter().any(|p| p.1.to_lowercase().starts_with("l-connect"));
    let _ = writeln!(s, "Lian Li USB devices: {}  (UNI HUB SL-INF is 0cf2:a102), L-Connect running: {}", if lian.is_empty() { "none".into() } else { lian.join(", ") }, if lconnect { "yes" } else { "no" });
    let list = |v: Vec<String>| if v.is_empty() { "none".into() } else { v.join(", ") };
    let _ = writeln!(s, "Keychron USB devices: {}", list(crate::keychron::products()));
    if !crate::keychron::last().is_empty() { let _ = writeln!(s, "Keychron receiver: {}", crate::keychron::last()); }
    let trixx = processes().iter().any(|p| p.1.to_lowercase().starts_with("trixx"));
    let _ = writeln!(s, "Graphics cards: {}, TriXX running: {}", list(crate::gpu::cards().iter().map(|c| format!("{:04x}:{:04x} by {:04x}:{:04x}", c.0, c.1, c.2 & 0xFFFF, c.2 >> 16)).collect()), if trixx { "yes" } else { "no" });
    if !crate::sapphire::last().is_empty() { let _ = writeln!(s, "Sapphire light controller: {}", crate::sapphire::last()); }
    let _ = writeln!(s, "Other RGB devices: {}", list(crate::rgb::plugged().into_iter().map(|d| format!("{} ({})", d.name, d.id)).collect()));
    let _ = writeln!(s, "Memory: {}", list(crate::rgb::ram::installed().iter().map(|(p, k)| format!("{p} {k}").trim().to_string()).collect()));
    for l in crate::rgb::last() { let _ = writeln!(s, "  {l}"); }
    let _ = writeln!(s, "Headset receivers: {}, Barracuda Switch running: {}", list(crate::hid::find(crate::audio::barracuda::VENDOR).iter().filter(|f| crate::audio::barracuda::is_receiver(f)).map(|f| format!("1532:{:04x}", f.product)).collect()), if old_switch_running() { "yes" } else { "no" });
    let _ = writeln!(s, "Mice, keyboards and other HID devices:");
    let hid = hid_devices(&crate::hid::all(), &known_devices());
    for l in if hid.is_empty() { vec!["none".to_string()] } else { hid } { let _ = writeln!(s, "  {l}"); }
    let _ = writeln!(s, "CPU temperature: {}{}\n\nLog:", cpu.temp.map_or("none. ".into(), |t| format!("{t:.1} °C, ")), cpu.detail);
    match std::fs::read(log_path()) {
        Ok(b) => {
            let text = String::from_utf8_lossy(&b);
            let lines: Vec<&str> = text.lines().collect();
            for l in &lines[lines.len().saturating_sub(60)..] { let _ = writeln!(s, "{}", l.trim_end()); }
        }
        Err(e) => { let _ = writeln!(s, "(no log: {e})"); }
    }
    s.replace('\n', "\r\n")
}

pub fn copy_to_clipboard(owner: H, text: &str) -> bool {
    const MOVEABLE: u32 = 2;
    const UNICODE_TEXT: u32 = 13;
    let data = wide(text);
    unsafe {
        if OpenClipboard(owner) == 0 { return false; }
        EmptyClipboard();
        let mem = GlobalAlloc(MOVEABLE, data.len() * 2);
        let p = GlobalLock(mem);
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(data.as_ptr() as *const u8, p, data.len() * 2);
            GlobalUnlock(mem);
        }
        let ok = !p.is_null() && SetClipboardData(UNICODE_TEXT, mem) != 0;
        if !ok { GlobalFree(mem); }
        CloseClipboard();
        ok
    }
}
