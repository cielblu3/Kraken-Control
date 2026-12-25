//! The service stands in for the app while the app is closed: from startup, at the sign-in screen and
//! after quitting. It runs the app itself without a window (--headless), with the settings of whoever
//! opened the app last, and closes it as soon as the app opens again, so only one program talks to
//! the cooler at a time.

use crate::util::{FORMER as FORMER_FOLDER, *};
use crate::win::*;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

/// Held by the app for as long as it runs. The service makes it, so ordinary accounts may open it.
const APP_MUTEX: &str = "HalcyonControl.App";
/// Set while the stand-in is not running.
const FREE_EVENT: &str = "HalcyonControl.Free";
/// The same names before 4.0, for a PC that still has the service of Kraken Control.
const FORMER: (&str, &str) = ("KrakenControl.App", "KrakenControl.Free");
/// What the stand-in adds to the names of its single-instance objects.
pub const HEADLESS: &str = ".Headless";
const SYNCHRONIZE: u32 = 0x100000;

/// For tests without administrator rights: HALCYON_HANDOFF_TEST=folder keeps everything in this session.
fn test_folder() -> Option<PathBuf> { std::env::var_os("HALCYON_HANDOFF_TEST").map(PathBuf::from) }
fn name(n: &str) -> Vec<u16> { wide(&format!("{}\\{n}", if test_folder().is_some() { "Local" } else { "Global" })) }

/// Shared by every account: says whose settings the stand-in uses.
pub fn shared_folder() -> PathBuf {
    if let Some(f) = test_folder() { return f; }
    program_data().join("HalcyonControl")
}
pub fn former_shared_folder() -> PathBuf { program_data().join(FORMER_FOLDER) }

fn program_data() -> PathBuf {
    let mut p = [0u16; 260];
    unsafe { SHGetFolderPathW(0, 0x23, 0, 0, p.as_mut_ptr()) };
    PathBuf::from(narrow(&p))
}
fn owner_file() -> PathBuf { shared_folder().join("owner.txt") }

/// Whether the service that can stand in has run on this PC.
pub fn available() -> bool { shared_folder().is_dir() }

/// For the app: the stand-in uses these settings from now on, or does not run when `on` is false.
pub fn tell_owner(folder: &Path, on: bool) {
    if !available() { return; }
    let file = owner_file();
    // A new file each time, so it belongs to whoever wrote it last.
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let text = format!("{}\r\n{}\r\n", folder.display(), if on { "on" } else { "off" });
    if let Err(e) = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &file)) {
        let _ = std::fs::remove_file(&tmp);
        log(&format!("Could not tell the service which settings to use: {e}"));
    }
}

/// The settings folder the stand-in should use, if it should run.
fn owner() -> Option<PathBuf> {
    let text = std::fs::read_to_string(owner_file()).ok()?;
    let mut lines = text.lines();
    let folder = PathBuf::from(lines.next()?.trim().trim_end_matches('\\'));
    (lines.next()?.trim() == "on" && folder.is_absolute() && folder.join("settings.xml").is_file()).then_some(folder)
}

/// For the app, before it touches the cooler: says it runs, and waits until the stand-in has let go.
/// The app keeps the mutex until it ends; Windows lets go of it then, also after a crash.
pub fn claim() { for (app, free) in [(APP_MUTEX, FREE_EVENT), FORMER] { claim_from(app, free); } }

fn claim_from(app: &str, free: &str) {
    unsafe {
        let m = OpenMutexW(SYNCHRONIZE, 0, name(app).as_ptr());
        if m == 0 { return; } // no service, or one from before 3.2
        match WaitForSingleObject(m, 3000) {
            0 | 0x80 => {}
            _ => { CloseHandle(m); return; } // the app of another account that is signed in
        }
        let free = OpenEventW(SYNCHRONIZE, 0, name(free).as_ptr());
        if free == 0 { return; }
        let t = Instant::now();
        if WaitForSingleObject(free, 10_000) != 0 { log("The service did not let go of the cooler in time"); }
        else if t.elapsed() > Duration::from_millis(100) { log(&format!("Took over from the service in {} ms", t.elapsed().as_millis())); }
        CloseHandle(free);
    }
}

/// A security descriptor from its text form, freed when dropped.
struct Sd(Ptr);
impl Sd {
    fn new(text: &str) -> Sd {
        let mut sd = null_mut();
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(text).as_ptr(), 1, &mut sd, null_mut()) };
        Sd(sd)
    }
    fn attributes(&self) -> SECURITY_ATTRIBUTES { SECURITY_ATTRIBUTES { size: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, descriptor: self.0, inherit: 0 } }
}
impl Drop for Sd { fn drop(&mut self) { if !self.0.is_null() { unsafe { LocalFree(self.0) }; } } }

struct Child { process: H, folder: PathBuf, started: Instant }

/// For the service: runs the stand-in whenever the app is closed and someone has chosen it, until `stop` is set.
pub fn serve(stop: H, exe: PathBuf) {
    unsafe {
        // Everyone may wait for these; only the service may change them.
        let sd = Sd::new("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x100000;;;AU)");
        let sa = sd.attributes();
        let app = CreateMutexW(&sa, 0, name(APP_MUTEX).as_ptr());
        let free = CreateEventW(&sa, 1, 1, name(FREE_EVENT).as_ptr());
        if app == 0 || free == 0 { return log(&format!("The service cannot stand in for the app: {}", error_text(last_error()))); }
        // Any account may write the owner file here; only the service reads it.
        let dir = Sd::new("D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1301bf;;;AU)");
        CreateDirectoryW(wide_path(&shared_folder()).as_ptr(), &dir.attributes());
        // Ends the stand-in should the service itself end without a goodbye.
        let job = CreateJobObjectW(null(), null());
        let mut limits = [0u64; 18];
        limits[2] = 0x2000; // kill on job close
        SetInformationJobObject(job, 9, limits.as_ptr().cast(), 144);

        let mut child: Option<Child> = None;
        let mut not_before = Instant::now();
        loop {
            let open = match WaitForSingleObject(app, 0) { 0 | 0x80 => { ReleaseMutex(app); false } _ => true };
            let wanted = if open { None } else { owner() };
            if child.as_ref().is_some_and(|c| wanted.as_ref() != Some(&c.folder)) {
                end(child.take().unwrap());
                SetEvent(free);
            }
            if let Some(c) = child.take_if(|c| WaitForSingleObject(c.process, 0) == 0) {
                let mut code = 0;
                GetExitCodeProcess(c.process, &mut code);
                CloseHandle(c.process);
                log(&format!("The stand-in ended by itself (code {code})"));
                if c.started.elapsed() < Duration::from_secs(60) { not_before = Instant::now() + Duration::from_secs(60); }
                SetEvent(free);
            }
            if let (None, Some(folder)) = (&child, wanted) {
                if Instant::now() >= not_before {
                    ResetEvent(free);
                    match start(&exe, &folder, job) {
                        Ok(process) => { log("Standing in for the app"); child = Some(Child { process, folder, started: Instant::now() }); }
                        Err(e) => { log(&format!("Could not stand in for the app: {e}")); not_before = Instant::now() + Duration::from_secs(60); SetEvent(free); }
                    }
                }
            }
            if WaitForSingleObject(stop, if child.is_some() { 500 } else { 1000 }) == 0 { break; }
        }
        if let Some(c) = child { end(c); }
        SetEvent(free);
        CloseHandle(job);
    }
}

/// Starts the app without a window, with no privileges, in a job that ends it with the service.
unsafe fn start(exe: &Path, folder: &Path, job: H) -> Result<H, String> {
    const DUPLICATE_ASSIGN_QUERY: u32 = 0x2 | 0x1 | 0x8;
    const DISABLE_MAX_PRIVILEGE: u32 = 1;
    const SUSPENDED: u32 = 4;
    const NO_WINDOW: u32 = 0x0800_0000;
    let (mut own, mut token) = (0, 0);
    if OpenProcessToken(GetCurrentProcess(), DUPLICATE_ASSIGN_QUERY, &mut own) == 0 { return Err(error_text(last_error())); }
    let ok = CreateRestrictedToken(own, DISABLE_MAX_PRIVILEGE, 0, null_mut(), 0, null_mut(), 0, null_mut(), &mut token);
    CloseHandle(own);
    if ok == 0 { return Err(error_text(last_error())); }
    let mut cmd = wide(&format!("\"{}\" --headless \"{}\"", exe.display(), folder.display()));
    let dir = exe.parent().map(wide_path);
    let mut si = [0usize; 13];
    si[0] = 13 * 8; // its size, in the first four bytes
    let mut pi = [0usize; 3];
    let ok = CreateProcessAsUserW(token, null(), cmd.as_mut_ptr(), null(), null(), 0, SUSPENDED | NO_WINDOW, null_mut(), dir.as_ref().map_or(null(), |d| d.as_ptr()), si.as_ptr().cast(), &mut pi);
    CloseHandle(token);
    if ok == 0 { return Err(error_text(last_error())); }
    let (process, thread) = (pi[0] as H, pi[1] as H);
    AssignProcessToJobObject(job, process);
    ResumeThread(thread);
    CloseHandle(thread);
    Ok(process)
}

/// Asks the stand-in to quit, which hands the speeds back to the cooler, and ends it if it does not.
unsafe fn end(c: Child) {
    const MAY_SIGNAL: u32 = 2;
    let quit = OpenEventW(MAY_SIGNAL, 0, wide(&format!("{}{HEADLESS}", crate::install::QUIT_EVENT)).as_ptr());
    if quit != 0 { SetEvent(quit); CloseHandle(quit); }
    if WaitForSingleObject(c.process, 4000) != 0 { log("The stand-in did not quit, ending it"); TerminateProcess(c.process, 1); WaitForSingleObject(c.process, 2000); }
    else { log("The stand-in let go of the cooler"); }
    CloseHandle(c.process);
}
