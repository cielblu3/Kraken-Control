//! Small helpers: text for Windows, errors, the log, the registry.

use crate::win::*;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

pub fn wide_path(p: &std::path::Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// Text up to the first zero.
pub fn narrow(s: &[u16]) -> String {
    let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..n])
}

/// Windows' own words for an error code, with the number.
pub fn error_text(code: u32) -> String {
    let s = std::io::Error::from_raw_os_error(code as i32).to_string();
    s.replace("(os error", "(")
        .replace("( ", "(")
}

pub fn last_error() -> u32 { std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32 }

/// Where settings, the log and the converted image live.
pub static FOLDER: OnceLock<PathBuf> = OnceLock::new();

pub fn folder() -> &'static PathBuf {
    FOLDER.get_or_init(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("HalcyonControl"))
}

/// What the app was called before 4.0, in the names of its folders, objects and registry values.
pub const FORMER: &str = "KrakenControl";

/// Copies the settings, the converted image and the designer's layouts from the folder of Kraken Control, unless there
/// are settings here already. The old folder stays as it was, for going back. True when something was brought over.
pub fn bring_over(old: &std::path::Path, new: &std::path::Path) -> std::io::Result<bool> {
    const SETTINGS: &str = "settings.xml";
    if new.join(SETTINGS).exists() || !old.join(SETTINGS).is_file() { return Ok(false); }
    std::fs::create_dir_all(new)?;
    if old.join("Designer").is_dir() { copy_folder(&old.join("Designer"), &new.join("Designer"))?; }
    if old.join("screen.bin").is_file() { std::fs::copy(old.join("screen.bin"), new.join("screen.bin"))?; }
    // Last, so that a copy that was cut short is made again.
    std::fs::copy(old.join(SETTINGS), new.join("settings.xml.tmp"))?;
    std::fs::rename(new.join("settings.xml.tmp"), new.join(SETTINGS))?;
    Ok(true)
}

fn copy_folder(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for f in std::fs::read_dir(from)? {
        let f = f?;
        if f.file_type()?.is_dir() { copy_folder(&f.path(), &to.join(f.file_name()))?; } else { std::fs::copy(f.path(), to.join(f.file_name()))?; }
    }
    Ok(())
}

/// Temperatures are shown in °F. Set from the settings.
pub static FAHRENHEIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// A temperature in °C as it is shown, in the unit chosen.
pub fn degrees(c: f64) -> f64 { if FAHRENHEIT.load(std::sync::atomic::Ordering::Relaxed) { c * 1.8 + 32.0 } else { c } }
pub fn unit() -> &'static str { if FAHRENHEIT.load(std::sync::atomic::Ordering::Relaxed) { "°F" } else { "°C" } }

/// Set when the service runs the app as its stand-in: it reads the user's settings but writes nothing
/// there, and keeps its log next to itself instead.
pub static HEADLESS_LOG: OnceLock<PathBuf> = OnceLock::new();
pub fn headless() -> bool { HEADLESS_LOG.get().is_some() }

pub fn log_path() -> PathBuf { HEADLESS_LOG.get().cloned().unwrap_or_else(|| folder().join("log.txt")) }

/// Off when the user turned the diagnostic log off in Settings: nothing is written then.
pub static LOGGING: AtomicBool = AtomicBool::new(true);

pub fn log(message: &str) {
    if !LOGGING.load(Ordering::Relaxed) { return; }
    static LAST: Mutex<String> = Mutex::new(String::new());
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if *last == message { return; } // the reconnect loop would repeat itself every few seconds
    *last = message.to_string();
    let path = log_path();
    if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
    if std::fs::metadata(&path).map(|m| m.len() > 512 * 1024).unwrap_or(false) { let _ = std::fs::remove_file(&path); }
    let mut t = [0u16; 8];
    unsafe { GetLocalTime(&mut t) };
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(&path) {
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02}  {}\r", t[0], t[1], t[3], t[4], t[5], t[6], message);
    }
}

/// Removes the instance part of a device path, which can hold the cooler's serial number.
pub fn hide_serial(path: &str) -> String {
    let mut parts: Vec<&str> = path.split('#').collect();
    if parts.len() > 2 { parts[2] = "…"; }
    parts.join("#")
}

pub fn message(owner: H, text: &str, title: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide(title).as_ptr(), flags) }
}

/// A resource of this program, by type and number.
pub fn resource(id: usize) -> &'static [u8] {
    const RCDATA: usize = 10;
    unsafe {
        let r = FindResourceW(0, id as *const u16, RCDATA as *const u16);
        if r == 0 { return &[]; }
        std::slice::from_raw_parts(LockResource(LoadResource(0, r)), SizeofResource(0, r) as usize)
    }
}

// ---- registry ----------------------------------------------------------------

pub struct Key(H);
impl Drop for Key { fn drop(&mut self) { unsafe { RegCloseKey(self.0) }; } }

impl Key {
    pub fn open(root: H, path: &str) -> Option<Key> {
        let mut k = 0;
        (unsafe { RegOpenKeyExW(root, wide(path).as_ptr(), 0, KEY_READ, &mut k) } == 0).then_some(Key(k))
    }

    pub fn create(root: H, path: &str) -> Result<Key, String> {
        let mut k = 0;
        let e = unsafe { RegCreateKeyExW(root, wide(path).as_ptr(), 0, std::ptr::null(), 0, KEY_READ | KEY_WRITE, std::ptr::null_mut(), &mut k, std::ptr::null_mut()) };
        if e == 0 { Ok(Key(k)) } else { Err(error_text(e as u32)) }
    }

    /// A text value, or a list of them joined by zeros.
    pub fn text(&self, name: &str) -> Option<String> {
        let (mut kind, mut len) = (0, 0);
        let n = wide(name);
        unsafe {
            if RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null_mut(), &mut kind, std::ptr::null_mut(), &mut len) != 0 { return None; }
            if !matches!(kind, 1 | 2 | 7) { return None; }
            let mut buf = vec![0u16; len as usize / 2 + 1];
            len = buf.len() as u32 * 2;
            if RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null_mut(), &mut kind, buf.as_mut_ptr() as *mut u8, &mut len) != 0 { return None; }
            Some(String::from_utf16_lossy(&buf[..len as usize / 2]).trim_end_matches('\0').to_string())
        }
    }

    pub fn set_text(&self, name: &str, v: &str) -> Result<(), String> {
        let d = wide(v);
        self.set(name, 1, d.as_ptr() as *const u8, d.len() as u32 * 2)
    }

    pub fn set_number(&self, name: &str, v: u32) -> Result<(), String> { self.set(name, 4, &v as *const u32 as *const u8, 4) }

    fn set(&self, name: &str, kind: u32, p: *const u8, len: u32) -> Result<(), String> {
        let e = unsafe { RegSetValueExW(self.0, wide(name).as_ptr(), 0, kind, p, len) };
        if e == 0 { Ok(()) } else { Err(error_text(e as u32)) }
    }

    pub fn delete_value(&self, name: &str) { unsafe { RegDeleteValueW(self.0, wide(name).as_ptr()) }; }

    pub fn children(&self) -> Vec<String> {
        let mut out = vec![];
        loop {
            let mut name = [0u16; 256];
            let mut len = 256;
            let e = unsafe { RegEnumKeyExW(self.0, out.len() as u32, name.as_mut_ptr(), &mut len, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
            if e != 0 { return out; }
            out.push(narrow(&name));
        }
    }
}

pub fn delete_key(root: H, path: &str) { unsafe { RegDeleteTreeW(root, wide(path).as_ptr()) }; }

/// The per-user "start with Windows" entry.
pub mod autostart {
    use super::*;
    const PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "HalcyonControl";

    fn command(exe: &str) -> String { format!("\"{exe}\" --minimized") }

    /// On for this program file. Windows may hand back the path in other letter case.
    pub fn is_on(exe: &str) -> bool { Key::open(HKCU, PATH).and_then(|k| k.text(NAME)).is_some_and(|v| v.eq_ignore_ascii_case(&command(exe))) }

    /// Turns it on for this program file, or off for any.
    pub fn set(exe: &str, on: bool) {
        let r = Key::create(HKCU, PATH).and_then(|k| { k.delete_value(FORMER); if on { k.set_text(NAME, &command(exe)) } else { k.delete_value(NAME); Ok(()) } });
        if let Err(e) = r { log(&format!("Start with Windows could not be changed: {e}")); }
    }
}

/// Whether a version such as "v2.5.0" or "2.5.0-alpha.3" comes after another. A pre-release comes before its release.
pub fn newer(version: &str, than: &str) -> bool {
    fn parts(v: &str) -> (Vec<u64>, Option<Vec<u64>>) {
        let v = v.trim().trim_start_matches(['v', 'V']);
        let (main, pre) = v.split_once('-').map_or((v, None), |(m, p)| (m, Some(p)));
        let numbers = |s: &str| s.split('.').map(|n| n.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect::<Vec<u64>>();
        (numbers(main), pre.map(numbers))
    }
    let (a, b) = (parts(version), parts(than));
    if a.0 != b.0 { return a.0 > b.0; }
    match (a.1, b.1) { (None, Some(_)) => true, (Some(x), Some(y)) => x > y, _ => false }
}
