//! Adding, starting, stopping and removing the CPU temperature service.

use crate::util::*;
use crate::win::*;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

pub const NAME: &str = "HalcyonControlService";
/// Its name before 4.0.
pub const FORMER: &str = "KrakenControlSensor";
const ALL_ACCESS: u32 = 0xF01FF;
const STOPPED: u32 = 1;
const RUNNING: u32 = 4;

struct Sc(H);
impl Drop for Sc { fn drop(&mut self) { unsafe { CloseServiceHandle(self.0) }; } }

fn check(ok: bool) -> Result<(), String> { if ok { Ok(()) } else { Err(error_text(last_error())) } }

fn manager() -> Result<Sc, String> {
    let m = unsafe { OpenSCManagerW(null(), null(), 0xF003F) };
    check(m != 0)?;
    Ok(Sc(m))
}

fn open(m: &Sc, name: &str) -> Result<Option<Sc>, String> {
    const DOES_NOT_EXIST: u32 = 1060;
    let s = unsafe { OpenServiceW(m.0, wide(name).as_ptr(), ALL_ACCESS) };
    if s != 0 { return Ok(Some(Sc(s))); }
    let e = last_error();
    if e == DOES_NOT_EXIST { Ok(None) } else { Err(error_text(e)) }
}

fn state(s: &Sc) -> u32 {
    let mut st: SERVICE_STATUS = unsafe { std::mem::zeroed() };
    unsafe { QueryServiceStatus(s.0, &mut st) };
    st.state
}

fn wait(s: &Sc, wanted: u32) -> Result<(), String> {
    let until = Instant::now() + Duration::from_secs(30);
    while state(s) != wanted {
        if Instant::now() > until || (wanted == RUNNING && state(s) == STOPPED) { return Err("The CPU temperature service did not respond.".into()); }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

pub fn stop(name: &str) -> Result<(), String> {
    let Some(s) = open(&manager()?, name)? else { return Ok(()) };
    if state(&s) == STOPPED { return Ok(()); }
    let mut st: SERVICE_STATUS = unsafe { std::mem::zeroed() };
    unsafe { ControlService(s.0, 1, &mut st) };
    wait(&s, STOPPED)
}

/// Adds the service, or points an existing one to this program, and starts it.
pub fn install(exe: &std::path::Path) -> Result<(), String> {
    const OWN_PROCESS: u32 = 0x10;
    const AUTOMATIC: u32 = 2;
    const NORMAL_ERRORS: u32 = 1;
    let m = manager()?;
    let path = wide(&format!("\"{}\"", exe.display())); // quoted, because the folder has spaces
    let title = wide("Halcyon Control Service");
    let s = match open(&m, NAME)? {
        Some(s) => {
            check(unsafe { ChangeServiceConfigW(s.0, OWN_PROCESS, AUTOMATIC, NORMAL_ERRORS, path.as_ptr(), null(), null_mut(), null(), null(), null(), title.as_ptr()) } != 0)?;
            s
        }
        None => {
            let s = unsafe { CreateServiceW(m.0, wide(NAME).as_ptr(), title.as_ptr(), ALL_ACCESS, OWN_PROCESS, AUTOMATIC, NORMAL_ERRORS, path.as_ptr(), null(), null_mut(), null(), null(), null()) };
            check(s != 0)?;
            Sc(s)
        }
    };
    const DESCRIPTION: u32 = 1;
    const FAILURE: u32 = 2;
    let text = wide("Reads the CPU temperature for Halcyon Control, and runs the cooler while the app is closed.");
    let restart = [SC_ACTION { kind: 1, delay: 5000 }, SC_ACTION { kind: 1, delay: 30000 }, SC_ACTION { kind: 1, delay: 60000 }];
    let failure = SERVICE_FAILURE_ACTIONSW { reset: 86400, reboot: null(), command: null(), count: 3, actions: restart.as_ptr() };
    unsafe {
        ChangeServiceConfig2W(s.0, DESCRIPTION, &text.as_ptr() as *const _ as *const _);
        ChangeServiceConfig2W(s.0, FAILURE, &failure as *const _ as *const _);
        check(StartServiceW(s.0, 0, null()) != 0)?;
    }
    wait(&s, RUNNING)
}

pub fn remove(name: &str) -> Result<(), String> {
    stop(name)?;
    if let Some(s) = open(&manager()?, name)? { check(unsafe { DeleteService(s.0) } != 0)?; }
    Ok(())
}
