//! Windows service that reads the CPU temperature once a second and shares it read-only.
//! It takes no input from other programs.

use kraken::cpu::{Writer, SHARED_NAME};
use kraken::sensor::Sensor;
use kraken::service::NAME;
use kraken::util::wide;
use kraken::win::*;
use std::sync::atomic::{AtomicIsize, Ordering};

static STOP: AtomicIsize = AtomicIsize::new(0);
static STATUS: AtomicIsize = AtomicIsize::new(0);

fn main() {
    if std::env::args().any(|a| a == "--probe") {
        // Prints one reading, for checking by hand.
        let mut s = Sensor::open();
        s.read();
        std::thread::sleep(std::time::Duration::from_secs(1));
        let r = s.read();
        println!("{}{}{}", r.temp.map_or("no temperature, ".into(), |t| format!("{t:.1} C, ")), r.detail, r.power.map_or(String::new(), |w| format!(", {w:.1} W")));
        std::process::exit(r.temp.is_none() as i32);
    }
    let name = wide(NAME);
    let table = [SERVICE_TABLE_ENTRYW { name: name.as_ptr(), main: Some(service) }, SERVICE_TABLE_ENTRYW { name: std::ptr::null(), main: None }];
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) };
}

fn tell(state: u32, exit: u32) {
    const OWN_PROCESS: u32 = 0x10;
    const STOP_AND_SHUTDOWN: u32 = 1 | 4;
    let s = SERVICE_STATUS { kind: OWN_PROCESS, state, accepts: if state == 4 { STOP_AND_SHUTDOWN } else { 0 }, exit, specific_exit: 0, checkpoint: 0, wait_hint: 5000 };
    unsafe { SetServiceStatus(STATUS.load(Ordering::SeqCst), &s) };
}

const STOPPED: u32 = 1;
const STOPPING: u32 = 3;
const RUNNING: u32 = 4;

unsafe extern "system" fn control(code: u32, _: u32, _: Ptr, _: Ptr) -> u32 {
    const NOT_IMPLEMENTED: u32 = 120;
    match code {
        1 | 5 => { tell(STOPPING, 0); SetEvent(STOP.load(Ordering::SeqCst)); 0 }
        4 => 0,
        _ => NOT_IMPLEMENTED,
    }
}

unsafe extern "system" fn service(_: u32, _: *const *const u16) {
    let stop = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
    STOP.store(stop, Ordering::SeqCst);
    STATUS.store(RegisterServiceCtrlHandlerExW(wide(NAME).as_ptr(), control, std::ptr::null_mut()), Ordering::SeqCst);
    tell(RUNNING, 0);
    // An existing name is never taken over, as someone else may have made it. Until it is free the
    // service keeps trying, instead of stopping for good.
    let Some(shared) = Writer::new_when_free(SHARED_NAME, || WaitForSingleObject(stop, 1000) != 0) else { return tell(STOPPED, 0) };
    let mut sensor = Sensor::open();
    let mut missed = 0;
    loop {
        let r = sensor.read();
        missed = if r.temp.is_some() { 0 } else { missed + 1 };
        shared.write(&r);
        if missed >= 30 { missed = 0; sensor = Sensor::open(); } // the driver may have become available
        if WaitForSingleObject(stop, 1000) == 0 { break; }
    }
    drop(shared);
    tell(STOPPED, 0);
}
