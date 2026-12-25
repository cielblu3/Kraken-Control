//! File and registry work of the setup program.

use crate::util::*;
use crate::win::*;
use crate::{diag, service, usb};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub const NAME: &str = "Halcyon Control";
pub const QUIT_EVENT: &str = "HalcyonControl.Quit";
const EXE: &str = "HalcyonControl.exe";
// The same before 4.0.
const FORMER_NAME: &str = "Kraken Control";
const FORMER_QUIT_EVENT: &str = "KrakenControl.Quit";
const FORMER_EXE: &str = "KrakenControl.exe";
const FORMER_SENSOR_EXE: &str = "KrakenSensor.exe";
const FORMER_UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\KrakenControl";
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\HalcyonControl";
const DRIVER_VERSION: [u32; 3] = [2, 2, 0];
const NO_WINDOW: u32 = 0x0800_0000;

pub const SENSOR_EXE: &str = "HalcyonService.exe";
pub const NOTICE: &str = "THIRD-PARTY.txt";
/// The GPL goes along with the app.
const LICENSE: (&str, &[u8]) = ("LICENSE.txt", include_bytes!("../LICENSE"));
/// Parts of version 1.3's service, which this version no longer needs.
const OLD_SENSOR_FILES: [&str; 9] = [
    "BlackSharp.Core.dll", "DiskInfoToolkit.dll", "HidSharp.dll", "LibreHardwareMonitorLib.dll", "RAMSPDToolkit-NDD.dll", "System.Buffers.dll",
    "System.Memory.dll", "System.Numerics.Vectors.dll", "System.Runtime.CompilerServices.Unsafe.dll",
];

/// The places are fields so tests can redirect them.
pub struct Installer { pub folder: PathBuf, pub start_menu: PathBuf, pub desktop: PathBuf, pub hive: H, pub root: String }

/// One of Windows' own folders, asked from Windows because environment variables can be changed by anyone.
fn known_folder(id: i32) -> PathBuf {
    let mut p = [0u16; 260];
    unsafe { SHGetFolderPathW(0, id, 0, 0, p.as_mut_ptr()) };
    PathBuf::from(narrow(&p))
}
fn system32() -> PathBuf { known_folder(0x25) }

impl Default for Installer {
    fn default() -> Self {
        Installer {
            folder: known_folder(0x26).join(NAME),
            start_menu: known_folder(0x17),
            desktop: known_folder(0x19),
            hive: HKLM,
            root: String::new(),
        }
    }
}

impl Installer {
    pub fn exe(&self) -> PathBuf { self.folder.join(EXE) }
    fn drivers(&self) -> PathBuf { self.folder.join(crate::rgb::openrgb::EXE) }
    fn uninstaller(&self) -> PathBuf { self.folder.join("Uninstall.exe") }
    fn sensor_folder(&self) -> PathBuf { self.folder.join("Sensor") }
    fn links(&self) -> [PathBuf; 2] { [&self.start_menu, &self.desktop].map(|d| d.join(format!("{NAME}.lnk"))) }
    fn key(&self) -> String { format!("{}{UNINSTALL}", self.root) }

    pub fn install(&self, app: &[u8], drivers: &[u8], setup: &Path, desktop_icon: bool) -> Result<(), String> {
        std::fs::create_dir_all(&self.folder).map_err(|e| e.to_string())?;
        put(&self.exe(), app)?;
        put(&self.drivers(), drivers)?;
        put(&self.folder.join(LICENSE.0), LICENSE.1)?;
        let me = std::fs::read(setup).map_err(|e| e.to_string())?;
        if !same(setup, &self.uninstaller()) { put(&self.uninstaller(), &me)?; }
        let [menu, desktop] = self.links();
        shortcut(&menu, &self.exe())?;
        if desktop_icon { shortcut(&desktop, &self.exe())?; }

        let k = Key::create(self.hive, &self.key())?;
        let exe = self.exe().display().to_string();
        k.set_text("DisplayName", NAME)?;
        k.set_text("DisplayVersion", crate::VERSION)?;
        k.set_text("DisplayIcon", &exe)?;
        k.set_text("Publisher", NAME)?;
        k.set_text("InstallLocation", &self.folder.display().to_string())?;
        k.set_text("UninstallString", &format!("\"{}\" --uninstall", self.uninstaller().display()))?;
        k.set_number("EstimatedSize", ((app.len() + drivers.len() + me.len()) / 1024) as u32)?;
        k.set_number("NoModify", 1)?;
        k.set_number("NoRepair", 1)
    }

    /// Removes what `install` created. The uninstaller itself is in use, so its folder goes last, separately.
    pub fn uninstall(&self) -> Result<(), String> {
        remove(&self.exe())?;
        remove(&self.drivers())?;
        remove(&self.folder.join(LICENSE.0))?;
        for l in self.links() { remove(&l)?; }
        delete_key(self.hive, &self.key());
        Ok(())
    }

    /// Kraken Control had an icon on the desktop.
    pub fn former_desktop_icon(&self) -> bool { self.desktop.join(format!("{FORMER_NAME}.lnk")).is_file() }

    /// Removes the files of Kraken Control, as this app was called before 4.0, from the folder next to this one. Files that
    /// are not its own stay. What cannot be removed does no harm, so it is only logged.
    pub fn remove_former(&self) {
        let folder = self.folder.with_file_name(FORMER_NAME);
        let sensor = folder.join("Sensor");
        let mut files: Vec<PathBuf> = [FORMER_EXE, crate::rgb::openrgb::EXE, LICENSE.0, "Uninstall.exe"].iter().map(|f| folder.join(f)).collect();
        files.extend(OLD_SENSOR_FILES.iter().chain(&[FORMER_SENSOR_EXE, NOTICE, "log.txt", "stand-in-log.txt"]).map(|f| sensor.join(f)));
        files.extend([&self.start_menu, &self.desktop].map(|d| d.join(format!("{FORMER_NAME}.lnk"))));
        for f in files { if let Err(e) = remove(&f) { log(&format!("Not removed: {e}")); } }
        for d in [&sensor, &folder] { let _ = std::fs::remove_dir(d); } // only works when it is empty
        delete_key(self.hive, &format!("{}{FORMER_UNINSTALL}", self.root));
        if self.root.is_empty() { remove_shared(&crate::handoff::former_shared_folder()); }
    }

    /// Deletes the uninstaller and its folder. The running uninstaller cannot delete itself, so whatever
    /// is still there goes at the next restart, by Windows. The folder goes only if it is empty.
    pub fn remove_folder_later(&self) {
        const DELAY_UNTIL_REBOOT: u32 = 4;
        let file = self.uninstaller();
        let gone = [!file.exists() || std::fs::remove_file(&file).is_ok(), std::fs::remove_dir(&self.folder).is_ok()];
        for (p, gone) in [file, self.folder.clone()].into_iter().zip(gone) {
            if gone || !p.exists() { continue; }
            if unsafe { MoveFileExW(wide_path(&p).as_ptr(), std::ptr::null(), DELAY_UNTIL_REBOOT) } == 0 {
                log(&format!("{} could not be set to go at the next restart.", p.display()));
            }
        }
    }

    // ---- CPU temperature service ------------------------------------------

    /// Copies the service, adds the PawnIO driver when it is missing or older, and starts the service.
    /// Everything runs from Program Files, which only administrators can change.
    /// True when Windows has to restart first.
    pub fn install_sensor(&self, sensor: &[u8], notice: &[u8], driver: &[u8]) -> Result<bool, String> {
        service::stop(service::NAME)?;
        self.write_sensor(sensor, notice)?;
        let mut restart = false;
        if installed_driver().is_none_or(|v| v < DRIVER_VERSION) {
            let setup = self.sensor_folder().join("PawnIO_setup.exe");
            put(&setup, driver)?;
            let code = run(&setup, &["-install", "-silent"], 180);
            remove(&setup)?;
            match code? { 0 => {} 3010 => restart = true, c => return Err(format!("The PawnIO driver setup ended with code {c}.")) }
        }
        service::install(&self.sensor_folder().join(SENSOR_EXE)).map_err(|e| format!("The CPU temperature service could not be added. {e}"))?;
        Ok(restart)
    }

    pub fn write_sensor(&self, sensor: &[u8], notice: &[u8]) -> Result<(), String> {
        let f = self.sensor_folder();
        std::fs::create_dir_all(&f).map_err(|e| e.to_string())?;
        put(&f.join(SENSOR_EXE), sensor)?;
        put(&f.join(NOTICE), notice)?;
        for old in OLD_SENSOR_FILES { remove(&f.join(old))?; }
        Ok(())
    }

    /// Removes the service. The PawnIO driver stays, because other programs may use it.
    pub fn remove_sensor(&self) -> Result<(), String> { service::remove(service::NAME)?; self.remove_sensor_files() }

    pub fn remove_sensor_files(&self) -> Result<(), String> {
        let f = self.sensor_folder();
        for name in OLD_SENSOR_FILES.iter().chain(&[SENSOR_EXE, NOTICE]) { remove(&f.join(name))?; }
        let _ = std::fs::remove_file(f.join("log.txt"));
        let _ = std::fs::remove_file(f.join("stand-in-log.txt"));
        let _ = std::fs::remove_dir(&f); // only works when that leaves it empty
        remove_shared(&crate::handoff::shared_folder());
        Ok(())
    }
}

fn remove_shared(folder: &Path) { let _ = std::fs::remove_file(folder.join("owner.txt")); let _ = std::fs::remove_dir(folder); }

fn same(a: &Path, b: &Path) -> bool { matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b) }

/// A file can stay locked for a moment after its program closed.
fn retry(path: &Path, f: impl Fn() -> std::io::Result<()>) -> Result<(), String> {
    let mut tries = 0;
    loop {
        match f() {
            Err(e) if tries >= 12 => return Err(format!("{}: {e}", path.display())),
            Err(_) => { tries += 1; std::thread::sleep(Duration::from_millis(400)); }
            Ok(()) => return Ok(()),
        }
    }
}

fn put(path: &Path, data: &[u8]) -> Result<(), String> { retry(path, || std::fs::write(path, data)) }
fn remove(path: &Path) -> Result<(), String> { retry(path, || match std::fs::remove_file(path) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e), _ => Ok(()) }) }

fn installed_driver() -> Option<[u32; 3]> {
    let v = Key::open(HKLM, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO")?.text("DisplayVersion")?;
    let mut n = v.split('.').map(|p| p.parse().unwrap_or(0));
    Some([n.next()?, n.next().unwrap_or(0), n.next().unwrap_or(0)])
}

fn run(exe: &Path, args: &[&str], seconds: u64) -> Result<i32, String> {
    let mut p = Command::new(exe).args(args).current_dir(system32()).creation_flags(NO_WINDOW).spawn().map_err(|e| e.to_string())?;
    let until = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(s) = p.try_wait().map_err(|e| e.to_string())? { return Ok(s.code().unwrap_or(-1)); }
        if Instant::now() > until { return Err(format!("{} did not finish.", exe.display())); }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Creates a shortcut with Windows' ShellLink object.
fn shortcut(link: &Path, target: &Path) -> Result<(), String> {
    type Text = unsafe extern "system" fn(Ptr, *const u16) -> i32;
    type Query = unsafe extern "system" fn(Ptr, *const GUID, *mut Ptr) -> i32;
    type Save = unsafe extern "system" fn(Ptr, *const u16, i32) -> i32;
    type Release = unsafe extern "system" fn(Ptr) -> u32;
    let id = |s| usb::parse_guid(s).unwrap();
    let (class, link_w, persist) = (id("00021401-0000-0000-C000-000000000046"), id("000214F9-0000-0000-C000-000000000046"), id("0000010b-0000-0000-C000-000000000046"));
    unsafe {
        let method = |o: Ptr, i: usize| *(*(o as *const *const usize)).add(i);
        let ok = |e: i32| if e >= 0 { Ok(()) } else { Err(format!("The shortcut could not be created ({e:X}).")) };
        CoInitializeEx(std::ptr::null_mut(), 2);
        let mut l = std::ptr::null_mut();
        ok(CoCreateInstance(&class, std::ptr::null_mut(), 1, &link_w, &mut l))?;
        // Positions in IShellLinkW's and IPersistFile's tables.
        let set = |i: usize, t: &[u16]| std::mem::transmute::<usize, Text>(method(l, i))(l, t.as_ptr());
        set(20, &wide_path(target));
        set(9, &wide_path(target.parent().unwrap_or(target)));
        set(7, &wide("Pumps, fans, lights and screens"));
        let mut f = std::ptr::null_mut();
        let mut r = ok(std::mem::transmute::<usize, Query>(method(l, 0))(l, &persist, &mut f));
        if r.is_ok() {
            r = ok(std::mem::transmute::<usize, Save>(method(f, 6))(f, wide_path(link).as_ptr(), 1));
            std::mem::transmute::<usize, Release>(method(f, 2))(f);
        }
        std::mem::transmute::<usize, Release>(method(l, 2))(l);
        r
    }
}

/// Closes every running copy of the app, wherever it was started from. False if one remains.
pub fn close_running_app() -> bool {
    const MAY_SIGNAL: u32 = 2;
    const SYNC_QUERY_END: u32 = 0x100000 | 0x1000 | 1;
    unsafe {
        for event in [QUIT_EVENT, FORMER_QUIT_EVENT] {
            let quit = OpenEventW(MAY_SIGNAL, 0, wide(event).as_ptr());
            if quit != 0 { SetEvent(quit); CloseHandle(quit); }
        }
        let mut clear = true;
        for (pid, name) in diag::processes() {
            // Exactly the app's name, so this setup and its copies are left alone.
            if pid == std::process::id() || ![EXE, FORMER_EXE].iter().any(|e| name.eq_ignore_ascii_case(e)) { continue; }
            let h = OpenProcess(SYNC_QUERY_END, 0, pid);
            if h == 0 { const GONE: u32 = 87; clear &= last_error() == GONE; continue; }
            if WaitForSingleObject(h, 6000) != 0 {
                TerminateProcess(h, 1);
                clear &= WaitForSingleObject(h, 4000) == 0;
            }
            CloseHandle(h);
        }
        clear
    }
}
