//! The parts of the Windows API this program uses.
#![allow(non_snake_case, non_camel_case_types, clippy::too_many_arguments, clippy::missing_safety_doc, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Any Windows handle.
pub type H = isize;
pub type Ptr = *mut c_void;
pub const INVALID: H = -1;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct POINT { pub x: i32, pub y: i32 }

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct RECT { pub l: i32, pub t: i32, pub r: i32, pub b: i32 }

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct GUID(pub u32, pub u16, pub u16, pub [u8; 8]);

#[repr(C)]
pub struct MSG { pub hwnd: H, pub msg: u32, pub w: usize, pub l: isize, pub time: u32, pub pt: POINT, pub private: u32 }

pub type WNDPROC = unsafe extern "system" fn(H, u32, usize, isize) -> isize;

#[repr(C)]
pub struct WNDCLASSW {
    pub style: u32, pub proc: WNDPROC, pub cls_extra: i32, pub wnd_extra: i32, pub instance: H,
    pub icon: H, pub cursor: H, pub background: H, pub menu: *const u16, pub name: *const u16,
}

#[repr(C)]
#[derive(Default)]
pub struct MONITORINFO { pub size: u32, pub monitor: RECT, pub work: RECT, pub flags: u32 }

#[repr(C)]
pub struct PAINTSTRUCT { pub hdc: H, pub erase: i32, pub rc: RECT, pub restore: i32, pub inc: i32, pub reserved: [u8; 32] }

#[repr(C)]
pub struct BITMAPINFO {
    pub size: u32, pub width: i32, pub height: i32, pub planes: u16, pub bits: u16, pub compression: u32,
    pub image_size: u32, pub xppm: i32, pub yppm: i32, pub used: u32, pub important: u32, pub masks: [u32; 3],
}

#[repr(C)]
pub struct MINMAXINFO { pub reserved: POINT, pub max_size: POINT, pub max_pos: POINT, pub min_track: POINT, pub max_track: POINT }

#[repr(C)]
pub struct TRACKMOUSEEVENT { pub size: u32, pub flags: u32, pub hwnd: H, pub hover: u32 }

#[repr(C)]
pub struct NOTIFYICONDATAW {
    pub size: u32, pub hwnd: H, pub id: u32, pub flags: u32, pub callback: u32, pub icon: H, pub tip: [u16; 128],
    pub state: u32, pub state_mask: u32, pub info: [u16; 256], pub version: u32, pub title: [u16; 64], pub info_flags: u32,
    pub guid: GUID, pub balloon_icon: H,
}

#[repr(C)]
pub struct OVERLAPPED { pub internal: usize, pub internal_high: usize, pub offset: u32, pub offset_high: u32, pub event: H }

#[repr(C)]
#[derive(Default)]
pub struct MEMORYSTATUSEX { pub size: u32, pub load: u32, pub total: u64, pub free: u64, pub rest: [u64; 5] }

#[repr(C)]
pub struct SECURITY_ATTRIBUTES { pub size: u32, pub descriptor: Ptr, pub inherit: i32 }

#[repr(C)]
pub struct PROCESSENTRY32W {
    pub size: u32, pub usage: u32, pub pid: u32, pub heap: usize, pub module: u32, pub threads: u32, pub parent: u32,
    pub pri: i32, pub flags: u32, pub name: [u16; 260],
}

#[repr(C)]
pub struct OSVERSIONINFOW { pub size: u32, pub major: u32, pub minor: u32, pub build: u32, pub platform: u32, pub sp: [u16; 128] }

#[repr(C)]
pub struct SHELLEXECUTEINFOW {
    pub size: u32, pub mask: u32, pub hwnd: H, pub verb: *const u16, pub file: *const u16, pub params: *const u16,
    pub dir: *const u16, pub show: i32, pub inst: H, pub idlist: Ptr, pub class: *const u16, pub key: H, pub hotkey: u32,
    pub icon: H, pub process: H,
}

#[repr(C)]
pub struct CHOOSECOLORW {
    pub size: u32, pub owner: H, pub instance: H, pub rgb: u32, pub custom: *mut u32, pub flags: u32, pub data: isize,
    pub hook: usize, pub template: *const u16,
}

#[repr(C)]
pub struct OPENFILENAMEW {
    pub size: u32, pub owner: H, pub instance: H, pub filter: *const u16, pub custom: *mut u16, pub custom_len: u32,
    pub filter_index: u32, pub file: *mut u16, pub file_len: u32, pub title_buf: *mut u16, pub title_len: u32,
    pub dir: *const u16, pub title: *const u16, pub flags: u32, pub file_offset: u16, pub ext_offset: u16,
    pub def_ext: *const u16, pub data: isize, pub hook: usize, pub template: *const u16, pub reserved: Ptr,
    pub reserved2: u32, pub flags_ex: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SERVICE_STATUS {
    pub kind: u32, pub state: u32, pub accepts: u32, pub exit: u32, pub specific_exit: u32, pub checkpoint: u32, pub wait_hint: u32,
}

#[repr(C)]
pub struct SERVICE_TABLE_ENTRYW { pub name: *const u16, pub main: Option<unsafe extern "system" fn(u32, *const *const u16)> }

#[repr(C)]
pub struct SC_ACTION { pub kind: i32, pub delay: u32 }

#[repr(C)]
pub struct SERVICE_FAILURE_ACTIONSW { pub reset: u32, pub reboot: *const u16, pub command: *const u16, pub count: u32, pub actions: *const SC_ACTION }

#[link(name = "kernel32")]
extern "system" {
    pub fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    pub fn CreateFileW(path: *const u16, access: u32, share: u32, sec: *const SECURITY_ATTRIBUTES, disp: u32, flags: u32, template: H) -> H;
    pub fn ReadFile(h: H, buf: *mut u8, len: u32, read: *mut u32, ov: *mut OVERLAPPED) -> i32;
    pub fn WriteFile(h: H, buf: *const u8, len: u32, written: *mut u32, ov: *mut OVERLAPPED) -> i32;
    pub fn GetOverlappedResult(h: H, ov: *mut OVERLAPPED, moved: *mut u32, wait: i32) -> i32;
    pub fn CancelIoEx(h: H, ov: *mut OVERLAPPED) -> i32;
    pub fn DeviceIoControl(h: H, code: u32, input: *const c_void, in_len: u32, out: *mut c_void, out_len: u32, ret: *mut u32, ov: *mut OVERLAPPED) -> i32;
    pub fn CloseHandle(h: H) -> i32;
    pub fn CreateEventW(sec: *const SECURITY_ATTRIBUTES, manual: i32, initial: i32, name: *const u16) -> H;
    pub fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> H;
    pub fn SetEvent(h: H) -> i32;
    pub fn CreateMutexW(sec: *const SECURITY_ATTRIBUTES, owner: i32, name: *const u16) -> H;
    pub fn ReleaseMutex(h: H) -> i32;
    pub fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> H;
    pub fn ResetEvent(h: H) -> i32;
    pub fn GetCurrentProcess() -> H;
    pub fn ResumeThread(h: H) -> u32;
    pub fn CreateDirectoryW(path: *const u16, sec: *const SECURITY_ATTRIBUTES) -> i32;
    pub fn CreateJobObjectW(sec: *const SECURITY_ATTRIBUTES, name: *const u16) -> H;
    pub fn SetInformationJobObject(job: H, class: i32, info: *const c_void, len: u32) -> i32;
    pub fn AssignProcessToJobObject(job: H, process: H) -> i32;
    pub fn WaitForSingleObject(h: H, ms: u32) -> u32;
    pub fn WaitForMultipleObjects(n: u32, handles: *const H, all: i32, ms: u32) -> u32;
    pub fn GetSystemFirmwareTable(provider: u32, table: u32, buf: *mut u8, len: u32) -> u32;
    pub fn GetModuleHandleW(name: *const u16) -> H;
    pub fn LoadLibraryExW(name: *const u16, file: H, flags: u32) -> H;
    pub fn GetProcAddress(module: H, name: *const u8) -> usize;
    pub fn FreeLibrary(module: H) -> i32;
    pub fn CreateFileMappingW(file: H, sec: *const SECURITY_ATTRIBUTES, protect: u32, hi: u32, lo: u32, name: *const u16) -> H;
    pub fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> H;
    pub fn MapViewOfFile(map: H, access: u32, hi: u32, lo: u32, len: usize) -> *mut u8;
    pub fn UnmapViewOfFile(p: *const u8) -> i32;
    pub fn QueryPerformanceCounter(v: *mut i64) -> i32;
    pub fn QueryPerformanceFrequency(v: *mut i64) -> i32;
    pub fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> H;
    pub fn Process32FirstW(snap: H, e: *mut PROCESSENTRY32W) -> i32;
    pub fn Process32NextW(snap: H, e: *mut PROCESSENTRY32W) -> i32;
    pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> H;
    pub fn TerminateProcess(h: H, code: u32) -> i32;
    pub fn GetExitCodeProcess(h: H, code: *mut u32) -> i32;
    pub fn QueryFullProcessImageNameW(h: H, flags: u32, buf: *mut u16, len: *mut u32) -> i32;
    pub fn GlobalAlloc(flags: u32, len: usize) -> H;
    pub fn GlobalLock(h: H) -> *mut u8;
    pub fn GlobalUnlock(h: H) -> i32;
    pub fn GlobalFree(h: H) -> H;
    pub fn LocalFree(p: Ptr) -> Ptr;
    pub fn GetLocalTime(t: *mut [u16; 8]);
    pub fn FindResourceW(module: H, name: *const u16, kind: *const u16) -> H;
    pub fn LoadResource(module: H, res: H) -> H;
    pub fn LockResource(h: H) -> *const u8;
    pub fn SizeofResource(module: H, res: H) -> u32;
    pub fn SetThreadAffinityMask(thread: H, mask: usize) -> usize;
    pub fn GetCurrentThread() -> H;
    pub fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    pub fn GlobalMemoryStatusEx(m: *mut MEMORYSTATUSEX) -> i32;
    pub fn GetTickCount() -> u32;
    /// The first byte is 0 when running on battery, 1 on mains power.
    pub fn GetSystemPowerStatus(s: *mut [u8; 12]) -> i32;
}

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassW(c: *const WNDCLASSW) -> u16;
    pub fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: H, menu: H, inst: H, param: Ptr) -> H;
    pub fn DestroyWindow(h: H) -> i32;
    pub fn DefWindowProcW(h: H, msg: u32, w: usize, l: isize) -> isize;
    pub fn PeekMessageW(m: *mut MSG, h: H, lo: u32, hi: u32, remove: u32) -> i32;
    pub fn TranslateMessage(m: *const MSG) -> i32;
    pub fn DispatchMessageW(m: *const MSG) -> isize;
    pub fn PostMessageW(h: H, msg: u32, w: usize, l: isize) -> i32;
    pub fn PostQuitMessage(code: i32);
    pub fn MsgWaitForMultipleObjectsEx(n: u32, handles: *const H, ms: u32, wake: u32, flags: u32) -> u32;
    pub fn RegisterWindowMessageW(name: *const u16) -> u32;
    pub fn ShowWindow(h: H, cmd: i32) -> i32;
    pub fn IsIconic(h: H) -> i32;
    pub fn SetForegroundWindow(h: H) -> i32;
    pub fn AllowSetForegroundWindow(pid: u32) -> i32;
    pub fn EnableWindow(h: H, on: i32) -> i32;
    pub fn GetClientRect(h: H, r: *mut RECT) -> i32;
    pub fn GetWindowRect(h: H, r: *mut RECT) -> i32;
    pub fn AdjustWindowRectEx(r: *mut RECT, style: u32, menu: i32, ex: u32) -> i32;
    pub fn SetWindowPos(h: H, after: H, x: i32, y: i32, w: i32, hh: i32, flags: u32) -> i32;
    pub fn FillRect(dc: H, r: *const RECT, brush: H) -> i32;
    pub fn InvalidateRect(h: H, r: *const RECT, erase: i32) -> i32;
    pub fn UpdateWindow(h: H) -> i32;
    pub fn BeginPaint(h: H, p: *mut PAINTSTRUCT) -> H;
    pub fn EndPaint(h: H, p: *const PAINTSTRUCT) -> i32;
    pub fn GetDC(h: H) -> H;
    pub fn ReleaseDC(h: H, dc: H) -> i32;
    pub fn SetCapture(h: H) -> H;
    pub fn ReleaseCapture() -> i32;
    pub fn GetKeyState(vk: i32) -> i16;
    pub fn SetTimer(h: H, id: usize, ms: u32, f: usize) -> usize;
    pub fn KillTimer(h: H, id: usize) -> i32;
    pub fn LoadCursorW(inst: H, name: *const u16) -> H;
    pub fn SetCursor(c: H) -> H;
    pub fn LoadImageW(inst: H, name: *const u16, kind: u32, w: i32, h: i32, flags: u32) -> H;
    pub fn DrawIconEx(dc: H, x: i32, y: i32, icon: H, w: i32, h: i32, step: u32, brush: H, flags: u32) -> i32;
    pub fn DestroyIcon(i: H) -> i32;
    pub fn DrawTextW(dc: H, s: *const u16, n: i32, r: *mut RECT, flags: u32) -> i32;
    pub fn GetSystemMetrics(i: i32) -> i32;
    pub fn SystemParametersInfoW(a: u32, p: u32, v: Ptr, f: u32) -> i32;
    pub fn TrackMouseEvent(t: *mut TRACKMOUSEEVENT) -> i32;
    pub fn GetCursorPos(p: *mut POINT) -> i32;
    pub fn ScreenToClient(h: H, p: *mut POINT) -> i32;
    pub fn ClientToScreen(h: H, p: *mut POINT) -> i32;
    pub fn CreatePopupMenu() -> H;
    pub fn AppendMenuW(m: H, flags: u32, id: usize, text: *const u16) -> i32;
    pub fn TrackPopupMenu(m: H, flags: u32, x: i32, y: i32, r: i32, h: H, rc: *const RECT) -> i32;
    pub fn DestroyMenu(m: H) -> i32;
    pub fn MessageBoxW(h: H, text: *const u16, title: *const u16, flags: u32) -> i32;
    pub fn OpenClipboard(h: H) -> i32;
    pub fn EmptyClipboard() -> i32;
    pub fn SetClipboardData(format: u32, h: H) -> H;
    pub fn CloseClipboard() -> i32;
    pub fn GetClipboardData(format: u32) -> H;
    pub fn SendMessageW(h: H, msg: u32, w: usize, l: isize) -> isize;
    pub fn SetWindowTextW(h: H, s: *const u16) -> i32;
    pub fn GetWindowTextW(h: H, s: *mut u16, n: i32) -> i32;
    pub fn GetWindowTextLengthW(h: H) -> i32;
    pub fn SetFocus(h: H) -> H;
    pub fn IsWindow(h: H) -> i32;
    pub fn GetForegroundWindow() -> H;
    pub fn GetCapture() -> H;
    pub fn MonitorFromPoint(p: POINT, flags: u32) -> H;
    pub fn GetMonitorInfoW(m: H, info: *mut MONITORINFO) -> i32;
    pub fn GetLastInputInfo(i: *mut [u32; 2]) -> i32;
    pub fn EnumWindows(f: unsafe extern "system" fn(H, isize) -> i32, l: isize) -> i32;
    pub fn IsWindowVisible(h: H) -> i32;
    pub fn GetWindowThreadProcessId(h: H, pid: *mut u32) -> u32;
    pub fn GetWindowLongPtrW(h: H, i: i32) -> isize;
    pub fn DialogBoxIndirectParamW(inst: H, t: *const u8, owner: H, f: unsafe extern "system" fn(H, u32, usize, isize) -> isize, l: isize) -> isize;
    pub fn EndDialog(h: H, r: isize) -> i32;
    pub fn GetDlgItem(h: H, id: i32) -> H;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(dc: H) -> H;
    pub fn DeleteDC(dc: H) -> i32;
    pub fn CreateDIBSection(dc: H, bi: *const BITMAPINFO, usage: u32, bits: *mut *mut u32, section: H, offset: u32) -> H;
    pub fn SelectObject(dc: H, o: H) -> H;
    pub fn DeleteObject(o: H) -> i32;
    pub fn BitBlt(dc: H, x: i32, y: i32, w: i32, h: i32, src: H, sx: i32, sy: i32, op: u32) -> i32;
    pub fn SetDIBitsToDevice(dc: H, x: i32, y: i32, w: u32, h: u32, sx: i32, sy: i32, start: u32, lines: u32, bits: *const c_void, bi: *const BITMAPINFO, usage: u32) -> i32;
    pub fn CreateFontW(h: i32, w: i32, esc: i32, ori: i32, weight: i32, it: u32, ul: u32, so: u32, cs: u32, op: u32, cp: u32, q: u32, pf: u32, face: *const u16) -> H;
    pub fn SetTextColor(dc: H, c: u32) -> u32;
    pub fn SetBkMode(dc: H, m: i32) -> i32;
    pub fn IntersectClipRect(dc: H, l: i32, t: i32, r: i32, b: i32) -> i32;
    pub fn SelectClipRgn(dc: H, rgn: H) -> i32;
    pub fn GdiFlush() -> i32;
    pub fn GetTextFaceW(dc: H, n: i32, name: *mut u16) -> i32;
    pub fn GetDeviceCaps(dc: H, i: i32) -> i32;
    pub fn SetBkColor(dc: H, c: u32) -> u32;
    pub fn CreateSolidBrush(c: u32) -> H;
    /// `lf` is a LOGFONTW (92 bytes); `f` gets an ENUMLOGFONTEXW, which starts with one.
    pub fn EnumFontFamiliesExW(dc: H, lf: *const u8, f: unsafe extern "system" fn(*const u8, *const u8, u32, isize) -> i32, l: isize, flags: u32) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(op: u32, d: *const NOTIFYICONDATAW) -> i32;
    pub fn DragAcceptFiles(h: H, on: i32);
    pub fn DragQueryFileW(drop: H, i: u32, buf: *mut u16, n: u32) -> u32;
    pub fn DragFinish(drop: H);
    pub fn SHGetFolderPathW(h: H, id: i32, token: H, flags: u32, path: *mut u16) -> i32;
    pub fn ShellExecuteExW(e: *mut SHELLEXECUTEINFOW) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegOpenKeyExW(k: H, sub: *const u16, opt: u32, access: u32, out: *mut H) -> i32;
    pub fn RegCreateKeyExW(k: H, sub: *const u16, r: u32, class: *const u16, opt: u32, access: u32, sec: Ptr, out: *mut H, disp: *mut u32) -> i32;
    pub fn RegCloseKey(k: H) -> i32;
    pub fn RegQueryValueExW(k: H, name: *const u16, r: Ptr, kind: *mut u32, data: *mut u8, len: *mut u32) -> i32;
    pub fn RegSetValueExW(k: H, name: *const u16, r: u32, kind: u32, data: *const u8, len: u32) -> i32;
    pub fn RegDeleteValueW(k: H, name: *const u16) -> i32;
    pub fn RegDeleteTreeW(k: H, sub: *const u16) -> i32;
    pub fn RegEnumKeyExW(k: H, i: u32, name: *mut u16, len: *mut u32, r: Ptr, class: *mut u16, class_len: *mut u32, time: Ptr) -> i32;
    pub fn RegEnumValueW(k: H, i: u32, name: *mut u16, len: *mut u32, r: Ptr, kind: *mut u32, data: *mut u8, data_len: *mut u32) -> i32;
    pub fn OpenProcessToken(process: H, access: u32, token: *mut H) -> i32;
    pub fn CreateRestrictedToken(token: H, flags: u32, n_disable: u32, disable: Ptr, n_delete: u32, delete: Ptr, n_restrict: u32, restrict: Ptr, out: *mut H) -> i32;
    pub fn CreateProcessAsUserW(token: H, app: *const u16, cmd: *mut u16, psec: *const SECURITY_ATTRIBUTES, tsec: *const SECURITY_ATTRIBUTES, inherit: i32, flags: u32, env: Ptr, dir: *const u16, si: *const c_void, pi: *mut [usize; 3]) -> i32;
    pub fn ConvertStringSecurityDescriptorToSecurityDescriptorW(s: *const u16, rev: u32, out: *mut Ptr, len: *mut u32) -> i32;
    pub fn OpenSCManagerW(machine: *const u16, db: *const u16, access: u32) -> H;
    pub fn OpenServiceW(m: H, name: *const u16, access: u32) -> H;
    pub fn CreateServiceW(m: H, name: *const u16, display: *const u16, access: u32, kind: u32, start: u32, err: u32, path: *const u16, group: *const u16, tag: *mut u32, deps: *const u16, user: *const u16, pw: *const u16) -> H;
    pub fn ChangeServiceConfigW(s: H, kind: u32, start: u32, err: u32, path: *const u16, group: *const u16, tag: *mut u32, deps: *const u16, user: *const u16, pw: *const u16, display: *const u16) -> i32;
    pub fn ChangeServiceConfig2W(s: H, level: u32, info: *const c_void) -> i32;
    pub fn QueryServiceStatus(s: H, st: *mut SERVICE_STATUS) -> i32;
    pub fn ControlService(s: H, code: u32, st: *mut SERVICE_STATUS) -> i32;
    pub fn StartServiceW(s: H, n: u32, args: *const *const u16) -> i32;
    pub fn DeleteService(s: H) -> i32;
    pub fn CloseServiceHandle(s: H) -> i32;
    pub fn StartServiceCtrlDispatcherW(t: *const SERVICE_TABLE_ENTRYW) -> i32;
    pub fn RegisterServiceCtrlHandlerExW(name: *const u16, f: unsafe extern "system" fn(u32, u32, Ptr, Ptr) -> u32, ctx: Ptr) -> H;
    pub fn SetServiceStatus(h: H, s: *const SERVICE_STATUS) -> i32;
}

// ---- libraries loaded only when first used, to keep the background program small ----

unsafe fn find(dll: &str, name: &str) -> usize {
    const SYSTEM32_ONLY: u32 = 0x800;
    let m = LoadLibraryExW(crate::util::wide(dll).as_ptr(), 0, SYSTEM32_ONLY);
    let p = if m == 0 { 0 } else { GetProcAddress(m, name.as_ptr()) };
    if p == 0 { panic!("{} is missing {}", dll, name.trim_end_matches('\0')); }
    p
}

macro_rules! on_demand {
    ($dll:literal; $(fn $name:ident($($a:ident: $t:ty),*) -> $r:ty;)*) => { $(
        pub unsafe fn $name($($a: $t),*) -> $r {
            static AT: AtomicUsize = AtomicUsize::new(0);
            let mut p = AT.load(Ordering::Relaxed);
            if p == 0 {
                p = find($dll, concat!(stringify!($name), "\0"));
                AT.store(p, Ordering::Relaxed);
            }
            let f: unsafe extern "system" fn($($t),*) -> $r = std::mem::transmute(p);
            f($($a),*)
        }
    )* };
}

on_demand! { "winhttp.dll";
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> H;
    fn WinHttpConnect(s: H, server: *const u16, port: u16, r: u32) -> H;
    fn WinHttpOpenRequest(c: H, verb: *const u16, path: *const u16, version: *const u16, referrer: *const u16, types: *const *const u16, flags: u32) -> H;
    fn WinHttpAddRequestHeaders(r: H, headers: *const u16, len: u32, how: u32) -> i32;
    fn WinHttpSetTimeouts(h: H, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpSendRequest(r: H, headers: *const u16, len: u32, data: Ptr, data_len: u32, total: u32, ctx: usize) -> i32;
    fn WinHttpReceiveResponse(r: H, reserved: Ptr) -> i32;
    fn WinHttpQueryHeaders(r: H, level: u32, name: *const u16, buf: Ptr, len: *mut u32, index: *mut u32) -> i32;
    fn WinHttpReadData(r: H, buf: *mut u8, len: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(h: H) -> i32;
}

#[repr(C)]
pub struct SP_DEVICE_INTERFACE_DATA { pub size: u32, pub class: GUID, pub flags: u32, pub reserved: usize }

on_demand! { "setupapi.dll";
    fn SetupDiGetClassDevsW(g: *const GUID, e: *const u16, parent: H, flags: u32) -> H;
    fn SetupDiEnumDeviceInterfaces(set: H, info: Ptr, g: *const GUID, i: u32, d: *mut SP_DEVICE_INTERFACE_DATA) -> i32;
    fn SetupDiGetDeviceInterfaceDetailW(set: H, d: *const SP_DEVICE_INTERFACE_DATA, detail: Ptr, size: u32, need: *mut u32, info: Ptr) -> i32;
    fn SetupDiDestroyDeviceInfoList(set: H) -> i32;
}

on_demand! { "cfgmgr32.dll";
    fn CM_Locate_DevNodeW(node: *mut u32, id: *const u16, flags: u32) -> u32;
    fn CM_Get_DevNode_PropertyW(node: u32, key: *const (GUID, u32), kind: *mut u32, buf: *mut u16, bytes: *mut u32, flags: u32) -> u32;
}

/// HIDP_CAPS: usage, usage page, input, output and feature report length, then counts.
pub type HIDP_CAPS = [u16; 32];

/// HIDP_VALUE_CAPS, and HIDP_BUTTON_CAPS, which only leaves out some of it.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HIDP_FIELD_CAPS {
    pub page: u16, pub report: u8, alias: u8, bit_field: u16, link: u16, pub link_usage: u16, link_page: u16, flags: [u8; 6],
    pub bits: u16, pub count: u16, reserved: [u16; 5], units: [u32; 2], limits: [i32; 4],
    /// The usage, or the first of a range.
    pub usage: u16, more: [u16; 7],
}
const _: () = assert!(std::mem::size_of::<HIDP_FIELD_CAPS>() == 72);

impl HIDP_FIELD_CAPS {
    pub fn field(&self, bits: usize, count: usize) -> crate::hid::Field { crate::hid::Field { id: self.report, report: self.link_usage, usage: self.usage, bits, count } }
}

on_demand! { "hid.dll";
    fn HidD_GetHidGuid(g: *mut GUID) -> ();
    fn HidD_FlushQueue(h: H) -> u8;
    fn HidD_GetPreparsedData(h: H, data: *mut Ptr) -> u8;
    fn HidD_FreePreparsedData(data: Ptr) -> u8;
    fn HidP_GetValueCaps(kind: i32, caps: *mut HIDP_FIELD_CAPS, count: *mut u16, data: Ptr) -> i32;
    fn HidP_GetButtonCaps(kind: i32, caps: *mut HIDP_FIELD_CAPS, count: *mut u16, data: Ptr) -> i32;
    fn HidP_GetCaps(data: Ptr, caps: *mut HIDP_CAPS) -> i32;
    fn HidD_SetFeature(h: H, buf: *mut u8, len: u32) -> u8;
    fn HidD_GetFeature(h: H, buf: *mut u8, len: u32) -> u8;
    fn HidD_GetInputReport(h: H, buf: *mut u8, len: u32) -> u8;
    fn HidD_GetProductString(h: H, buf: *mut u16, bytes: u32) -> u8;
    fn HidD_GetManufacturerString(h: H, buf: *mut u16, bytes: u32) -> u8;
}

#[repr(C)]
#[derive(Default)]
pub struct WINUSB_PIPE_INFORMATION { pub kind: i32, pub id: u8, pub max_packet: u16, pub interval: u8 }

on_demand! { "winusb.dll";
    fn WinUsb_Initialize(h: H, usb: *mut H) -> i32;
    fn WinUsb_Free(usb: H) -> i32;
    fn WinUsb_QueryInterfaceSettings(usb: H, alt: u8, d: *mut [u8; 9]) -> i32;
    fn WinUsb_QueryPipe(usb: H, alt: u8, i: u8, p: *mut WINUSB_PIPE_INFORMATION) -> i32;
    fn WinUsb_SetPipePolicy(usb: H, pipe: u8, policy: u32, len: u32, v: *const u32) -> i32;
    fn WinUsb_WritePipe(usb: H, pipe: u8, buf: *const u8, len: u32, sent: *mut u32, ov: *mut OVERLAPPED) -> i32;
}

on_demand! { "powrprof.dll";
    fn PowerGetActiveScheme(root: H, scheme: *mut *mut GUID) -> u32;
    fn PowerReadACValueIndex(root: H, scheme: *const GUID, sub: *const GUID, setting: *const GUID, v: *mut u32) -> u32;
    fn PowerReadDCValueIndex(root: H, scheme: *const GUID, sub: *const GUID, setting: *const GUID, v: *mut u32) -> u32;
    fn CallNtPowerInformation(level: i32, input: Ptr, input_len: u32, output: Ptr, output_len: u32) -> i32;
    fn SetSuspendState(hibernate: u8, force: u8, no_wake_events: u8) -> u8;
}

on_demand! { "dwmapi.dll";
    fn DwmSetWindowAttribute(h: H, a: u32, v: *const i32, len: u32) -> i32;
    fn DwmExtendFrameIntoClientArea(h: H, margins: *const [i32; 4]) -> i32;
    fn DwmFlush() -> i32;
}

on_demand! { "comdlg32.dll";
    fn ChooseColorW(c: *mut CHOOSECOLORW) -> i32;
    fn GetOpenFileNameW(o: *mut OPENFILENAMEW) -> i32;
    fn GetSaveFileNameW(o: *mut OPENFILENAMEW) -> i32;
}

on_demand! { "ntdll.dll";
    fn RtlGetVersion(v: *mut OSVERSIONINFOW) -> i32;
}

on_demand! { "ole32.dll";
    fn CoInitializeEx(r: Ptr, flags: u32) -> i32;
    fn CoCreateInstance(clsid: *const GUID, outer: Ptr, ctx: u32, iid: *const GUID, out: *mut Ptr) -> i32;
    fn CoTaskMemAlloc(n: usize) -> Ptr;
    fn CoTaskMemFree(p: Ptr) -> ();
    fn PropVariantClear(p: Ptr) -> i32;
}

#[repr(C)]
#[derive(Default)]
pub struct PDH_FMT_COUNTERVALUE { pub status: u32, pub value: f64 }

on_demand! { "pdh.dll";
    fn PdhOpenQueryW(source: *const u16, user: usize, query: *mut H) -> u32;
    fn PdhAddEnglishCounterW(query: H, path: *const u16, user: usize, counter: *mut H) -> u32;
    fn PdhCollectQueryData(query: H) -> u32;
    fn PdhGetFormattedCounterValue(counter: H, format: u32, kind: *mut u32, v: *mut PDH_FMT_COUNTERVALUE) -> u32;
    fn PdhCloseQuery(query: H) -> u32;
    fn PdhGetFormattedCounterArrayW(counter: H, format: u32, size: *mut u32, count: *mut u32, items: Ptr) -> u32;
}

on_demand! { "gdi32.dll";
    fn D3DKMTOpenAdapterFromLuid(a: *mut u32) -> i32;
    fn D3DKMTQueryAdapterInfo(q: Ptr) -> i32;
    fn D3DKMTCloseAdapter(a: *const u32) -> i32;
}

on_demand! { "dxgi.dll";
    fn CreateDXGIFactory1(iid: *const GUID, out: *mut Ptr) -> i32;
}

on_demand! { "shlwapi.dll";
    fn SHCreateMemStream(p: *const u8, n: u32) -> Ptr;
}

#[repr(C)]
pub struct GdiplusStartupInput { pub version: u32, pub debug: usize, pub no_thread: i32, pub no_codecs: i32 }
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PointF { pub x: f32, pub y: f32 }
#[repr(C)]
pub struct EncoderParameters { pub count: u32, pub param: EncoderParameter }
/// Aligned to 8 by its pointer, so it starts at byte 8 of the parameters, as in C.
#[repr(C)]
pub struct EncoderParameter { pub guid: GUID, pub values: u32, pub kind: u32, pub value: *const u32 }
#[repr(C)]
pub struct BitmapData { pub w: u32, pub h: u32, pub stride: i32, pub format: i32, pub scan0: *mut u8, pub reserved: usize }

on_demand! { "gdiplus.dll";
    fn GdiplusStartup(token: *mut usize, i: *const GdiplusStartupInput, o: Ptr) -> i32;
    fn GdipLoadImageFromStream(s: Ptr, img: *mut Ptr) -> i32;
    fn GdipDisposeImage(img: Ptr) -> i32;
    fn GdipGetImageWidth(img: Ptr, v: *mut u32) -> i32;
    fn GdipGetImageHeight(img: Ptr, v: *mut u32) -> i32;
    fn GdipGetImageRawFormat(img: Ptr, g: *mut GUID) -> i32;
    fn GdipImageGetFrameDimensionsList(img: Ptr, g: *mut GUID, n: u32) -> i32;
    fn GdipImageGetFrameCount(img: Ptr, g: *const GUID, n: *mut u32) -> i32;
    fn GdipImageSelectActiveFrame(img: Ptr, g: *const GUID, i: u32) -> i32;
    fn GdipGetPropertyItemSize(img: Ptr, id: u32, n: *mut u32) -> i32;
    fn GdipGetPropertyItem(img: Ptr, id: u32, n: u32, buf: *mut u8) -> i32;
    fn GdipCreateBitmapFromScan0(w: i32, h: i32, stride: i32, format: i32, scan0: *mut u8, b: *mut Ptr) -> i32;
    fn GdipGetImageGraphicsContext(img: Ptr, g: *mut Ptr) -> i32;
    fn GdipDeleteGraphics(g: Ptr) -> i32;
    fn GdipGraphicsClear(g: Ptr, c: u32) -> i32;
    fn GdipSetInterpolationMode(g: Ptr, m: i32) -> i32;
    fn GdipSetPixelOffsetMode(g: Ptr, m: i32) -> i32;
    fn GdipCreateImageAttributes(a: *mut Ptr) -> i32;
    fn GdipDisposeImageAttributes(a: Ptr) -> i32;
    fn GdipSetImageAttributesWrapMode(a: Ptr, m: i32, c: u32, clamp: i32) -> i32;
    fn GdipDrawImagePointsRect(g: Ptr, img: Ptr, p: *const PointF, n: i32, x: f32, y: f32, w: f32, h: f32, unit: i32, a: Ptr, cb: Ptr, data: Ptr) -> i32;
    fn GdipImageRotateFlip(img: Ptr, k: i32) -> i32;
    fn GdipBitmapLockBits(img: Ptr, r: *const [i32; 4], flags: u32, format: i32, d: *mut BitmapData) -> i32;
    fn GdipBitmapUnlockBits(img: Ptr, d: *mut BitmapData) -> i32;
    fn GdipSaveImageToStream(img: Ptr, s: Ptr, encoder: *const GUID, params: *const EncoderParameters) -> i32;
}

pub const GENERIC_RW: u32 = 0xC000_0000;
pub const SHARE_RW: u32 = 3;
pub const OPEN_EXISTING: u32 = 3;
pub const OVERLAPPED_FLAG: u32 = 0x4000_0000;

pub const HKCU: H = 0x8000_0001u32 as i32 as isize;
pub const HKLM: H = 0x8000_0002u32 as i32 as isize;
pub const KEY_READ: u32 = 0x20019 | 0x100; // the 64-bit view
pub const KEY_WRITE: u32 = 0x20006 | 0x100;

pub const WM_DESTROY: u32 = 2;
pub const WM_MOVE: u32 = 3;
pub const WM_SIZE: u32 = 5;
pub const WM_SETFOCUS: u32 = 7;
pub const WM_PAINT: u32 = 0xF;
pub const WM_CLOSE: u32 = 0x10;
pub const WM_ENDSESSION: u32 = 0x16;
pub const WM_ERASEBKGND: u32 = 0x14;
pub const WM_SETCURSOR: u32 = 0x20;
pub const WM_GETMINMAXINFO: u32 = 0x24;
pub const WM_SETICON: u32 = 0x80;
pub const WM_KEYDOWN: u32 = 0x100;
pub const WM_KEYUP: u32 = 0x101;
pub const WM_CHAR: u32 = 0x102;
pub const WM_SYSKEYDOWN: u32 = 0x104;
pub const WM_MBUTTONDOWN: u32 = 0x207;
pub const WM_MBUTTONUP: u32 = 0x208;
pub const WM_KILLFOCUS: u32 = 8;
pub const WM_ENTERSIZEMOVE: u32 = 0x231;
pub const WM_EXITSIZEMOVE: u32 = 0x232;
pub const WM_TIMER: u32 = 0x113;
pub const WM_MOUSEMOVE: u32 = 0x200;
pub const WM_LBUTTONDOWN: u32 = 0x201;
pub const WM_LBUTTONUP: u32 = 0x202;
pub const WM_LBUTTONDBLCLK: u32 = 0x203;
pub const WM_RBUTTONDOWN: u32 = 0x204;
pub const WM_RBUTTONUP: u32 = 0x205;
pub const WM_MOUSEWHEEL: u32 = 0x20A;
pub const WM_CAPTURECHANGED: u32 = 0x215;
pub const WM_DEVICECHANGE: u32 = 0x219;
pub const WM_POWERBROADCAST: u32 = 0x218;
pub const WM_DROPFILES: u32 = 0x233;
pub const WM_MOUSELEAVE: u32 = 0x2A3;
pub const WM_APP: u32 = 0x8000;
