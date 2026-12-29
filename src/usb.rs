//! The two USB channels of the real cooler: HID reports for commands, WinUSB for the picture.

use crate::device::{Pipe, Report};
use crate::util::*;
use crate::win::*;
use std::ptr::null_mut;

pub const VENDOR: u32 = 0x1E71;
pub const PRODUCT: u32 = 0x3012;

/// Paths of every present device interface of the given class.
pub(crate) fn interface_paths(class: &GUID) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        const PRESENT_INTERFACES: u32 = 2 | 0x10;
        let set = SetupDiGetClassDevsW(class, std::ptr::null(), 0, PRESENT_INTERFACES);
        if set == INVALID { return out; }
        let mut d = SP_DEVICE_INTERFACE_DATA { size: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, class: GUID::default(), flags: 0, reserved: 0 };
        let mut i = 0;
        while SetupDiEnumDeviceInterfaces(set, null_mut(), class, i, &mut d) != 0 {
            i += 1;
            let mut need = 0;
            SetupDiGetDeviceInterfaceDetailW(set, &d, null_mut(), 0, &mut need, null_mut());
            if need == 0 { continue; }
            let mut buf = vec![0u32; need as usize / 4 + 2];
            buf[0] = 8; // the fixed part of the structure on 64-bit Windows
            if SetupDiGetDeviceInterfaceDetailW(set, &d, buf.as_mut_ptr() as Ptr, need, &mut need, null_mut()) != 0 {
                let chars = std::slice::from_raw_parts((buf.as_ptr() as *const u16).add(2), buf.len() * 2 - 2);
                out.push(narrow(chars));
            }
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    out
}

/// A Kraken, ready to use. None when it is not connected.
pub fn open_kraken(m: &'static crate::device::Model) -> Result<Option<Box<dyn crate::devices::Cooler>>, String> {
    Ok(match Usb::open(m)? { Some(u) => Some(Box::new(crate::device::Device::of(Box::new(u), m)?)), None => None })
}

/// HID interface paths of all NZXT devices.
pub fn find_nzxt() -> Vec<String> {
    let mut hid = GUID::default();
    unsafe { HidD_GetHidGuid(&mut hid) };
    let mut v = interface_paths(&hid);
    v.retain(|p| p.to_lowercase().contains("vid_1e71"));
    v
}

pub(crate) fn open_path(path: &str) -> Result<H, u32> {
    let h = unsafe { CreateFileW(wide(path).as_ptr(), GENERIC_RW, SHARE_RW, std::ptr::null(), OPEN_EXISTING, OVERLAPPED_FLAG, 0) };
    if h == INVALID { Err(last_error()) } else { Ok(h) }
}

pub struct Usb {
    hid: H,
    event: H,
    input: Vec<u8>,
    output: Vec<u8>,
    bulk: Result<Bulk, String>,
}

struct Bulk { file: H, usb: H, pipe: u8 }

impl Drop for Bulk { fn drop(&mut self) { unsafe { WinUsb_Free(self.usb); CloseHandle(self.file); } } }

impl Drop for Usb { fn drop(&mut self) { unsafe { CloseHandle(self.hid); CloseHandle(self.event); } } }

impl Usb {
    /// Opens the cooler. None when it is not connected.
    pub fn open(m: &crate::device::Model) -> Result<Option<Usb>, String> {
        let mut problem = None;
        for path in find_nzxt() {
            if !path.to_lowercase().contains(&format!("pid_{:04x}", m.product)) { continue; }
            match Self::open_hid(&path) {
                Ok(mut u) => {
                    if m.about.screen.is_none() { u.bulk = Err("No screen is run from here.".into()); return Ok(Some(u)); }
                    u.bulk = Bulk::open();
                    if let Err(e) = &u.bulk { log(&format!("LCD upload unavailable: {e}")); }
                    return Ok(Some(u));
                }
                Err(e) => { log(&format!("HID interface not opened: {e}")); problem = Some(e); }
            }
        }
        match problem {
            Some(e) => Err(format!("The cooler was found but could not be opened: {e}")),
            None => Ok(None),
        }
    }

    fn open_hid(path: &str) -> Result<Usb, String> {
        let hid = open_path(path).map_err(error_text)?;
        let mut u = Usb { hid, event: unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) }, input: vec![], output: vec![], bulk: Err(String::new()) };
        let mut caps: HIDP_CAPS = [0; 32];
        unsafe {
            let mut data = null_mut();
            if HidD_GetPreparsedData(hid, &mut data) == 0 { return Err("The device did not describe its reports.".into()); }
            HidP_GetCaps(data, &mut caps);
            HidD_FreePreparsedData(data);
        }
        log(&format!("HID opened: input {} bytes, output {} bytes, usage page 0x{:X}", caps[2], caps[3], caps[1]));
        if caps[2] < 64 || caps[3] < 64 { return Err("Not the cooler's control interface.".into()); }
        u.input = vec![0; caps[2] as usize];
        u.output = vec![0; caps[3] as usize];
        Ok(u)
    }

    /// Waits for an operation that was started with `ov`. Bytes moved, or None on timeout.
    fn complete(&self, started: i32, ov: &mut OVERLAPPED, ms: u32) -> Result<Option<u32>, u32> {
        const IO_PENDING: u32 = 997;
        const ABORTED: u32 = 995;
        unsafe {
            if started == 0 {
                let e = last_error();
                if e != IO_PENDING { return Err(e); }
            }
            if WaitForSingleObject(self.event, ms) != 0 { CancelIoEx(self.hid, ov); }
            // Always wait for the final state: Windows owns the buffer until then,
            // and a report may have landed between the timeout and the cancel.
            let mut moved = 0;
            if GetOverlappedResult(self.hid, ov, &mut moved, 1) != 0 { return Ok(Some(moved)); }
            let e = last_error();
            if e == ABORTED { Ok(None) } else { Err(e) }
        }
    }

    fn overlapped(&self) -> OVERLAPPED { OVERLAPPED { internal: 0, internal_high: 0, offset: 0, offset_high: 0, event: self.event } }
}

impl Pipe for Usb {
    /// The cooler uses numbered reports and its command byte is the report id, so the command goes
    /// first with nothing before it. Windows wants the length of the longest report (512 bytes here).
    fn write(&mut self, command: &[u8]) -> Result<(), String> {
        self.output.fill(0);
        let n = command.len().min(self.output.len());
        self.output[..n].copy_from_slice(&command[..n]);
        let what = format!("Sending command {:02X} {:02X}", command[0], command[1]);
        let mut ov = self.overlapped();
        let started = unsafe { WriteFile(self.hid, self.output.as_ptr(), self.output.len() as u32, null_mut(), &mut ov) };
        match self.complete(started, &mut ov, 2000) {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(format!("{what} timed out.")),
            Err(e) => Err(format!("{what} failed: {}", error_text(e))),
        }
    }

    fn read(&mut self, ms: u32) -> Result<Option<Report>, String> {
        self.input.fill(0);
        let mut ov = self.overlapped();
        let started = unsafe { ReadFile(self.hid, self.input.as_mut_ptr(), self.input.len() as u32, null_mut(), &mut ov) };
        match self.complete(started, &mut ov, ms) {
            Ok(Some(n)) if n > 0 => Ok(Some(self.input[..64].try_into().unwrap())),
            Ok(_) => Ok(None),
            Err(e) => Err(format!("Reading from the cooler failed: {}", error_text(e))),
        }
    }

    fn flush(&mut self) { unsafe { HidD_FlushQueue(self.hid) }; }

    fn screen_problem(&self) -> Option<String> { self.bulk.as_ref().err().cloned() }

    fn send_bulk(&mut self, mut data: &[u8]) -> Result<(), String> {
        let b = self.bulk.as_ref().map_err(|e| e.clone())?;
        while !data.is_empty() {
            let mut sent = 0;
            if unsafe { WinUsb_WritePipe(b.usb, b.pipe, data.as_ptr(), data.len() as u32, &mut sent, null_mut()) } == 0 { return Err(error_text(last_error())); }
            if sent == 0 { return Err("The screen stopped accepting data.".into()); }
            data = &data[sent as usize..];
        }
        Ok(())
    }
}

impl Bulk {
    /// Opens the LCD data interface, or says why it could not.
    fn open() -> Result<Bulk, String> {
        let (file, usb, pipes) = open_winusb(VENDOR, PRODUCT)?;
        let pipe = pipes[0];
        unsafe {
            const TRANSFER_TIMEOUT: u32 = 3;
            WinUsb_SetPipePolicy(usb, pipe, TRANSFER_TIMEOUT, 4, &10000);
        }
        log(&format!("LCD data interface opened, pipe 0x{pipe:02X}"));
        Ok(Bulk { file, usb, pipe })
    }
}

/// Opens the first WinUSB interface of a device that has bulk OUT pipes, and lists them.
fn open_winusb(vendor: u32, product: u32) -> Result<(H, H, Vec<u8>), String> {
        let tag = format!("vid_{vendor:04x}&pid_{product:04x}");
        let mut tried: Vec<String> = vec![];
        let mut problem = "Windows shows no WinUSB interface for the screen.".to_string();
        for g in classes(vendor, product) {
            for path in interface_paths(&g) {
                let p = path.to_lowercase();
                if !p.contains(&tag) || tried.contains(&p) { continue; }
                tried.push(p);
                let file = match open_path(&path) {
                    Ok(h) => h,
                    Err(e) => {
                        problem = error_text(e);
                        log(&format!("LCD interface not opened ({problem}): {}", hide_serial(&path)));
                        continue;
                    }
                };
                unsafe {
                    let mut usb = 0;
                    if WinUsb_Initialize(file, &mut usb) == 0 {
                        // Expected for the composite parent device, which is not a WinUSB function.
                        log(&format!("Not a WinUSB interface ({}): {}", error_text(last_error()), hide_serial(&path)));
                        CloseHandle(file);
                        continue;
                    }
                    let pipes = out_pipes(usb);
                    if pipes.is_empty() { WinUsb_Free(usb); CloseHandle(file); continue; }
                    return Ok((file, usb, pipes));
                }
            }
        }
        Err(problem)
}

unsafe fn out_pipes(usb: H) -> Vec<u8> {
    const BULK: i32 = 2;
    let mut d = [0u8; 9];
    let mut out = vec![];
    if WinUsb_QueryInterfaceSettings(usb, 0, &mut d) == 0 { return out; }
    for i in 0..d[4] {
        let mut p = WINUSB_PIPE_INFORMATION::default();
        if WinUsb_QueryPipe(usb, 0, i, &mut p) != 0 && p.kind == BULK && p.id & 0x80 == 0 { out.push(p.id); }
    }
    out
}

/// Windows has seen the device since it was installed.
fn known(vendor: u32, product: u32) -> bool {
    let prefix = format!("VID_{vendor:04X}&PID_{product:04X}");
    Key::open(HKLM, r"SYSTEM\CurrentControlSet\Enum\USB").map(|k| k.children()).unwrap_or_default().iter().any(|n| n.to_uppercase().starts_with(&prefix))
}

/// Classes the interface may be registered under: the device's own, then the generic ones.
fn classes(vendor: u32, product: u32) -> Vec<GUID> {
        let mut found = vec![];
        let base = r"SYSTEM\CurrentControlSet\Enum\USB";
        let prefix = format!("VID_{vendor:04X}&PID_{product:04X}");
        for name in Key::open(HKLM, base).map(|k| k.children()).unwrap_or_default() {
            if !name.to_uppercase().starts_with(&prefix) { continue; }
            let dev = format!(r"{base}\{name}");
            for inst in Key::open(HKLM, &dev).map(|k| k.children()).unwrap_or_default() {
                let Some(k) = Key::open(HKLM, &format!(r"{dev}\{inst}\Device Parameters")) else { continue };
                for v in ["DeviceInterfaceGUIDs", "DeviceInterfaceGUID"] {
                    if let Some(t) = k.text(v) { found.extend(t.split('\0').filter_map(parse_guid)); }
                }
            }
        }
        found.push(parse_guid("dee824ef-729b-4a0e-9c14-b7117d33a817").unwrap()); // any WinUSB device
        found.push(parse_guid(USB_DEVICE).unwrap());
        found
}

const USB_DEVICE: &str = "a5dcbf10-6530-11d2-901f-00c04fb951ed"; // any USB device

/// A device used only through WinUSB bulk OUT pipes, such as the DeepCool LT360 Vision's screen.
pub struct WinUsb { file: H, usb: H, pub pipes: Vec<u8> }

impl Drop for WinUsb { fn drop(&mut self) { unsafe { WinUsb_Free(self.usb); CloseHandle(self.file); } } }

unsafe impl Send for WinUsb {}

impl WinUsb {
    /// Opens the device. None when it is not plugged in.
    pub fn open(vendor: u32, product: u32) -> Result<Option<WinUsb>, String> {
        if !known(vendor, product) { return Ok(None); }
        let tag = format!("vid_{vendor:04x}&pid_{product:04x}");
        if !interface_paths(&parse_guid(USB_DEVICE).unwrap()).iter().any(|p| p.to_lowercase().contains(&tag)) { return Ok(None); }
        let (file, usb, pipes) = open_winusb(vendor, product).map_err(|e| {
            const ACCESS_DENIED: u32 = 5;
            if e == error_text(ACCESS_DENIED) { "Its screen is in use by another program, such as DeepCool's app. Quit that program.".to_string() }
            else { format!("Its screen could not be opened: {e} Windows may need a WinUSB driver for it, which DeepCool's app installs.") }
        })?;
        for &p in &pipes {
            const TRANSFER_TIMEOUT: u32 = 3;
            unsafe { WinUsb_SetPipePolicy(usb, p, TRANSFER_TIMEOUT, 4, &5000) };
        }
        Ok(Some(WinUsb { file, usb, pipes }))
    }

    pub fn write(&self, pipe: u8, mut data: &[u8]) -> Result<(), String> {
        while !data.is_empty() {
            let mut sent = 0;
            if unsafe { WinUsb_WritePipe(self.usb, pipe, data.as_ptr(), data.len() as u32, &mut sent, null_mut()) } == 0 { return Err(error_text(last_error())); }
            if sent == 0 { return Err("The screen stopped accepting data.".into()); }
            data = &data[sent as usize..];
        }
        Ok(())
    }
}

/// The name a USB device gave Windows when it was plugged in. The device itself is not asked.
pub fn described(vendor: u32, product: u32) -> Option<String> {
    const REPORTED: (GUID, u32) = (GUID(0x540b947e, 0x8b40, 0x45bc, [0xa8, 0xa2, 0x6a, 0x0b, 0x89, 0x4c, 0xbd, 0xa2]), 4);
    interface_paths(&parse_guid(USB_DEVICE)?).iter().filter(|p| crate::hid::ids(p) == Some((vendor, product))).find_map(|p| {
        // The path is the device's id with other separators, and the class at the end.
        let id = p.get(4..)?.rsplit_once('#')?.0.replace('#', "\\");
        let (mut node, mut kind, mut text, mut bytes) = (0, 0, [0u16; 128], 254);
        unsafe {
            if CM_Locate_DevNodeW(&mut node, wide(&id).as_ptr(), 0) != 0 { return None; }
            if CM_Get_DevNode_PropertyW(node, &REPORTED, &mut kind, text.as_mut_ptr(), &mut bytes, 0) != 0 { return None; }
        }
        Some(crate::hid::tidy(&narrow(&text))).filter(|n| !n.is_empty())
    })
}

/// The vendor and product of every USB device.
pub fn plugged() -> Vec<(u32, u32)> { parse_guid(USB_DEVICE).map_or(vec![], |g| interface_paths(&g).iter().filter_map(|p| crate::hid::ids(p)).collect()) }

pub fn parse_guid(s: &str) -> Option<GUID> {
    let hex: String = s.chars().filter(|c| !"{}-".contains(*c)).collect();
    if hex.len() != 32 { return None; }
    let v = u128::from_str_radix(&hex, 16).ok()?;
    Some(GUID((v >> 96) as u32, (v >> 80) as u16, (v >> 64) as u16, (v as u64).to_be_bytes()))
}
