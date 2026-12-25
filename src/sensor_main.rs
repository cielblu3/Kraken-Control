//! Windows service that reads the CPU temperature once a second and shares it read-only.
//! While the app is closed it also runs the app without a window, so the cooler keeps its curves,
//! lights and screen from startup on (see handoff.rs). It also reaches the lights on Corsair memory (see rgb/ram.rs).

use halcyon::cpu::{Writer, SHARED_NAME};
use halcyon::sensor::Sensor;
use halcyon::service::NAME;
use halcyon::util::wide;
use halcyon::win::*;
use std::sync::atomic::{AtomicIsize, Ordering};

static STOP: AtomicIsize = AtomicIsize::new(0);
/// Tells the memory's lights about sleep.
static POWER: std::sync::OnceLock<&halcyon::rgb::ram::Power> = std::sync::OnceLock::new();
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
    if let (Some(app), Some(_)) = (std::env::args().skip_while(|a| a != "--stand-in-test").nth(1), std::env::var_os("HALCYON_HANDOFF_TEST")) {
        // Runs only the stand-in part, in this session, until HalcyonStandInTestStop is set.
        let stop = unsafe { CreateEventW(std::ptr::null(), 1, 0, wide("HalcyonStandInTestStop").as_ptr()) };
        let _ = halcyon::util::FOLDER.set(std::env::temp_dir().join("HalcyonStandInTest"));
        return halcyon::handoff::serve(stop, app.into());
    }
    let name = wide(NAME);
    let table = [SERVICE_TABLE_ENTRYW { name: name.as_ptr(), main: Some(service) }, SERVICE_TABLE_ENTRYW { name: std::ptr::null(), main: None }];
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) };
}

fn tell(state: u32, exit: u32) {
    const OWN_PROCESS: u32 = 0x10;
    const STOP_SHUTDOWN_AND_POWER: u32 = 1 | 4 | 0x40;
    let s = SERVICE_STATUS { kind: OWN_PROCESS, state, accepts: if state == 4 { STOP_SHUTDOWN_AND_POWER } else { 0 }, exit, specific_exit: 0, checkpoint: 0, wait_hint: 5000 };
    unsafe { SetServiceStatus(STATUS.load(Ordering::SeqCst), &s) };
}

const STOPPED: u32 = 1;
const STOPPING: u32 = 3;
const RUNNING: u32 = 4;

unsafe extern "system" fn control(code: u32, event: u32, _: Ptr, _: Ptr) -> u32 {
    const NOT_IMPLEMENTED: u32 = 120;
    match code {
        1 | 5 => { tell(STOPPING, 0); SetEvent(STOP.load(Ordering::SeqCst)); 0 }
        4 => 0,
        // Windows waits for the answer before it sleeps.
        13 => {
            const SUSPEND: u32 = 4;
            const RESUMED: [u32; 2] = [7, 0x12];
            if let Some(p) = POWER.get() { if event == SUSPEND { p.sleep(); } else if RESUMED.contains(&event) { p.wake(); } }
            0
        }
        _ => NOT_IMPLEMENTED,
    }
}

unsafe extern "system" fn service(_: u32, _: *const *const u16) {
    let stop = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
    STOP.store(stop, Ordering::SeqCst);
    STATUS.store(RegisterServiceCtrlHandlerExW(wide(NAME).as_ptr(), control, std::ptr::null_mut()), Ordering::SeqCst);
    tell(RUNNING, 0);
    // The service's log goes next to it, in Program Files, where only administrators can write.
    let exe = std::env::current_exe().unwrap_or_default();
    if let Some(dir) = exe.parent() { let _ = halcyon::util::FOLDER.set(dir.to_path_buf()); }
    let app = exe.parent().and_then(|d| d.parent()).map(|d| d.join("HalcyonControl.exe")).filter(|p| p.is_file());
    let stand_in = app.map(|app| { let stop = stop as usize; std::thread::spawn(move || halcyon::handoff::serve(stop as isize, app)) });
    let power = *POWER.get_or_init(halcyon::rgb::ram::Power::get);
    let lights = { let stop = stop as usize; std::thread::spawn(move || halcyon::rgb::ram::serve(stop as isize, power)) };
    // An existing name is never taken over, as someone else may have made it. Until it is free the
    // service keeps trying, instead of stopping for good.
    let Some(shared) = Writer::new_when_free(SHARED_NAME, || WaitForSingleObject(stop, 1000) != 0) else {
        for t in stand_in.into_iter().chain([lights]) { let _ = t.join(); }
        return tell(STOPPED, 0);
    };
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
    for t in stand_in.into_iter().chain([lights]) { let _ = t.join(); }
    tell(STOPPED, 0);
}
