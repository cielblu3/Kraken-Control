//! Which programs run, for switching profiles while a game or app is open.

use halcyon::settings::Rule;
use halcyon::win::*;

/// The first rule whose program runs, by its place in the list.
pub fn first_running(rules: &[Rule]) -> Option<usize> {
    if rules.is_empty() { return None; }
    let names: Vec<String> = halcyon::diag::processes().into_iter().map(|p| p.1.to_lowercase()).collect();
    rules.iter().position(|r| names.iter().any(|n| *n == r.app.to_lowercase()))
}

/// Programs with a window on the desktop now, by file name, to pick from.
pub fn with_windows() -> Vec<String> {
    unsafe extern "system" fn each(h: H, l: isize) -> i32 {
        const EXSTYLE: i32 = -20;
        const TOOL_WINDOW: isize = 0x80;
        let pids = &mut *(l as *mut Vec<u32>);
        if IsWindowVisible(h) != 0 && GetWindowTextLengthW(h) > 0 && GetWindowLongPtrW(h, EXSTYLE) & TOOL_WINDOW == 0 {
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            if !pids.contains(&pid) { pids.push(pid); }
        }
        1
    }
    let mut pids: Vec<u32> = vec![];
    unsafe { EnumWindows(each, &mut pids as *mut Vec<u32> as isize) };
    let me = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase())).unwrap_or_default();
    const SKIP: [&str; 4] = ["explorer.exe", "applicationframehost.exe", "textinputhost.exe", "systemsettings.exe"];
    let mut names: Vec<String> = halcyon::diag::processes().into_iter()
        .filter(|p| pids.contains(&p.0))
        .map(|p| p.1)
        .filter(|n| { let l = n.to_lowercase(); l != me && !SKIP.contains(&l.as_str()) })
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup_by_key(|n| n.to_lowercase());
    names
}
