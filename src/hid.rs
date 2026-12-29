//! HID devices that take plain reports, found by vendor and by the usage of the interface. Used for
//! lights besides the cooler's: Keychron keyboards and the devices in rgb.

use crate::util::*;
use crate::win::*;
use std::ptr::null_mut;

/// The connection to a device, real or simulated. Reports start with their id, 0 when the device numbers none.
pub trait Reports: Send {
    fn write(&mut self, report: &[u8]) -> Result<(), String>;
    /// One report, or None when none arrived in time.
    fn read(&mut self, ms: u32) -> Result<Option<Vec<u8>>, String>;
    /// Forgets reports that arrived earlier.
    fn flush(&mut self);
}

/// Sends a question and waits for the report that answers it. Others in between are skipped.
pub fn ask(p: &mut dyn Reports, question: &[u8], ms: u64, answers: impl Fn(&[u8]) -> bool) -> Result<Option<Vec<u8>>, String> {
    p.flush();
    p.write(question)?;
    let until = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    loop {
        let left = until.saturating_duration_since(std::time::Instant::now()).as_millis() as u32;
        if left == 0 { return Ok(None); }
        match p.read(left)? {
            None => return Ok(None),
            Some(r) if answers(&r) => return Ok(Some(r)),
            _ => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found { pub path: String, pub vendor: u32, pub product: u32, pub usage: (u16, u16), pub name: String }

/// A name a device gives itself, fit to be read: "Some-Fan-Hub-v1.4" becomes "Some Fan Hub".
pub fn tidy(name: &str) -> String {
    let mut n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((front, v)) = n.rsplit_once(['-', '_', ' ']) {
        let number = v.strip_prefix(['v', 'V']).unwrap_or("");
        if number.contains('.') && number.chars().all(|c| c.is_ascii_digit() || c == '.') { n = front.trim().into(); }
    }
    if !n.contains(' ') && n.matches(['-', '_']).count() > 1 { n = n.replace(['-', '_'], " "); }
    n
}

/// The maker's name goes in front of a product's that says little by itself, such as "USB Receiver".
pub fn with_maker(maker: &str, product: &str) -> String {
    let first = maker.split_whitespace().next().unwrap_or("").to_lowercase();
    let known = first.chars().any(|c| c.is_alphabetic()) && !product.to_lowercase().contains(&first);
    if product.is_empty() || !known || tidy(product).split(' ').count() > 2 { product.into() } else { format!("{} {product}", maker.trim()) }
}

/// OpenRGB's name for a device. For one it does not list, what the device calls itself, or what Windows heard from it when it was plugged in.
pub fn reported(vendor: u32, product: u32) -> Option<String> {
    crate::rgb::openrgb::listed(vendor, product).or_else(|| look(|v| v == vendor).iter().filter(|f| f.product == product).find_map(|f| f.called())).or_else(|| crate::usb::described(vendor, product))
}

impl Found {
    /// The name the device gives itself, if any.
    pub fn called(&self) -> Option<String> { Some(tidy(&self.name)).filter(|n| !n.is_empty()) }

    /// The number of the USB interface, 0 when the device has only one.
    pub fn interface(&self) -> i32 { self.path.to_lowercase().split("mi_").nth(1).and_then(|n| i32::from_str_radix(n.get(..2)?, 16).ok()).unwrap_or(0) }
}

/// The vendor and product in the path of an interface. Over Bluetooth the vendor has two more digits in
/// front, which say who gave out the number.
pub fn ids(path: &str) -> Option<(u32, u32)> {
    let low = path.to_lowercase();
    let after = |tag: &str| { let t = low.split(tag).nth(1)?; Some(&t[..t.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(t.len())]) };
    let vendor = after("vid_").or_else(|| after("vid&"))?;
    let product = after("pid_").or_else(|| after("pid&"))?;
    Some((u32::from_str_radix(vendor.get(vendor.len().checked_sub(4)?..)?, 16).ok()?, u32::from_str_radix(product.get(..4)?, 16).ok()?))
}

/// Every HID interface of a vendor: usage page and usage, and the name the device gives itself.
pub fn find(vendor: u32) -> Vec<Found> { look(|v| v == vendor) }

/// The same for every vendor.
pub fn all() -> Vec<Found> { look(|_| true) }

/// The vendor and product of every HID device, without asking any of them.
pub fn plugged() -> Vec<(u32, u32)> {
    let mut hid = GUID::default();
    unsafe { HidD_GetHidGuid(&mut hid) };
    crate::usb::interface_paths(&hid).iter().filter_map(|p| ids(p)).collect()
}

/// Asks without opening the device for reading, so it also works while another program uses it.
pub fn look(wanted: impl Fn(u32) -> bool) -> Vec<Found> {
    let mut hid = GUID::default();
    unsafe { HidD_GetHidGuid(&mut hid) };
    crate::usb::interface_paths(&hid).into_iter().filter_map(|path| {
        let (vendor, product) = ids(&path).filter(|i| wanted(i.0))?;
        unsafe {
            let h = CreateFileW(wide(&path).as_ptr(), 0, SHARE_RW, std::ptr::null(), OPEN_EXISTING, 0, 0);
            if h == INVALID { return None; }
            let mut text = [0u16; 127];
            let name = if HidD_GetProductString(h, text.as_mut_ptr(), 254) != 0 { narrow(&text).trim().to_string() } else { String::new() };
            let mut text = [0u16; 127];
            let maker = if HidD_GetManufacturerString(h, text.as_mut_ptr(), 254) != 0 { narrow(&text) } else { String::new() };
            let name = with_maker(&maker, &name);
            let c = caps(h);
            CloseHandle(h);
            c.map(|c| Found { path, vendor, product, usage: (c[1], c[0]), name })
        }
    }).collect()
}

fn caps(h: H) -> Option<HIDP_CAPS> {
    let mut c: HIDP_CAPS = [0; 32];
    unsafe {
        let mut data = null_mut();
        if HidD_GetPreparsedData(h, &mut data) == 0 { return None; }
        HidP_GetCaps(data, &mut c);
        HidD_FreePreparsedData(data);
    }
    Some(c)
}

pub struct Hid { file: H, event: H, input: Vec<u8>, output: usize }

impl Drop for Hid { fn drop(&mut self) { unsafe { CloseHandle(self.file); CloseHandle(self.event); } } }

impl Hid {
    pub fn open(path: &str) -> Result<Hid, String> {
        let file = crate::usb::open_path(path).map_err(error_text)?;
        let mut d = Hid { file, event: unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) }, input: vec![], output: 0 };
        let c = caps(file).ok_or("The device did not describe its reports.")?;
        (d.input, d.output) = (vec![0; c[2] as usize], c[3] as usize);
        if c[2] == 0 || c[3] == 0 { return Err("The device takes no commands here.".into()); }
        Ok(d)
    }

    /// The longest reports it sends and takes.
    pub fn lengths(&self) -> (usize, usize) { (self.input.len(), self.output) }

    /// Waits for an operation started with `ov`. Bytes moved, or None on timeout.
    fn complete(&self, started: i32, ov: &mut OVERLAPPED, ms: u32) -> Result<Option<u32>, String> {
        const IO_PENDING: u32 = 997;
        const ABORTED: u32 = 995;
        unsafe {
            if started == 0 { let e = last_error(); if e != IO_PENDING { return Err(error_text(e)); } }
            if WaitForSingleObject(self.event, ms) != 0 { CancelIoEx(self.file, ov); }
            // Windows owns the buffer until the final state is known.
            let mut moved = 0;
            if GetOverlappedResult(self.file, ov, &mut moved, 1) != 0 { return Ok(Some(moved)); }
            let e = last_error();
            if e == ABORTED { Ok(None) } else { Err(error_text(e)) }
        }
    }

    fn overlapped(&self) -> OVERLAPPED { OVERLAPPED { internal: 0, internal_high: 0, offset: 0, offset_high: 0, event: self.event } }
}

impl Reports for Hid {
    fn write(&mut self, report: &[u8]) -> Result<(), String> {
        let mut buf = vec![0u8; self.output];
        let n = report.len().min(self.output);
        buf[..n].copy_from_slice(&report[..n]);
        let mut ov = self.overlapped();
        let started = unsafe { WriteFile(self.file, buf.as_ptr(), buf.len() as u32, null_mut(), &mut ov) };
        self.complete(started, &mut ov, 1000)?.map(|_| ()).ok_or("The device did not take a command in time.".into())
    }

    fn read(&mut self, ms: u32) -> Result<Option<Vec<u8>>, String> {
        let mut ov = self.overlapped();
        let started = unsafe { ReadFile(self.file, self.input.as_mut_ptr(), self.input.len() as u32, null_mut(), &mut ov) };
        Ok(self.complete(started, &mut ov, ms)?.filter(|&n| n > 0).map(|n| self.input[..n as usize].to_vec()))
    }

    fn flush(&mut self) { unsafe { HidD_FlushQueue(self.file) }; }
}

/// Numbers in a feature report, as the device describes them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    pub id: u8,
    /// The usage of the group they are in, which says what the report is for.
    pub report: u16,
    pub usage: u16,
    pub bits: usize,
    pub count: usize,
}

/// A device that takes its commands as feature reports. Windows keeps mice and keyboards to itself, but lets
/// everyone send them these, so it is opened for neither reading nor writing.
pub struct Feature { file: H, length: usize }

impl Drop for Feature { fn drop(&mut self) { unsafe { CloseHandle(self.file) }; } }

impl Feature {
    pub fn open(path: &str) -> Result<Feature, String> {
        let file = unsafe { CreateFileW(wide(path).as_ptr(), 0, SHARE_RW, std::ptr::null(), OPEN_EXISTING, 0, 0) };
        if file == INVALID { return Err(error_text(last_error())); }
        let mut f = Feature { file, length: 0 };
        f.length = caps(file).ok_or("The device did not describe its reports.")?[4] as usize;
        if f.length == 0 { return Err("The device takes no commands here.".into()); }
        Ok(f)
    }

    /// The feature report with an id, as it is now.
    pub fn ask_for(&self, id: u8) -> Result<Vec<u8>, String> {
        let mut b = vec![0; self.length];
        b[0] = id;
        if unsafe { HidD_GetFeature(self.file, b.as_mut_ptr(), b.len() as u32) } == 0 { Err(error_text(last_error())) } else { Ok(b) }
    }

    /// What is in the feature reports.
    pub fn fields(&self) -> Vec<Field> {
        const FEATURE: i32 = 2;
        const SUCCESS: i32 = 0x0011_0000;
        let (mut v, mut data) = (vec![], null_mut());
        unsafe {
            if HidD_GetPreparsedData(self.file, &mut data) == 0 { return v; }
            let mut c: HIDP_CAPS = [0; 32];
            HidP_GetCaps(data, &mut c);
            let (mut buttons, mut values) = (c[29], c[30]);
            let mut caps = vec![HIDP_FIELD_CAPS::default(); buttons.max(values).max(1) as usize];
            if values > 0 && HidP_GetValueCaps(FEATURE, caps.as_mut_ptr(), &mut values, data) == SUCCESS {
                v.extend(caps[..(values as usize).min(caps.len())].iter().map(|c| c.field(c.bits as usize, c.count as usize)));
            }
            // A number of one bit is listed as a button.
            if buttons > 0 && HidP_GetButtonCaps(FEATURE, caps.as_mut_ptr(), &mut buttons, data) == SUCCESS {
                v.extend(caps[..(buttons as usize).min(caps.len())].iter().map(|c| c.field(1, 1)));
            }
            HidD_FreePreparsedData(data);
        }
        v
    }
}

impl Reports for Feature {
    fn write(&mut self, report: &[u8]) -> Result<(), String> {
        let mut b = report.to_vec();
        b.resize(self.length.max(b.len()), 0);
        if unsafe { HidD_SetFeature(self.file, b.as_mut_ptr(), b.len() as u32) } == 0 { Err(error_text(last_error())) } else { Ok(()) }
    }

    /// What the device has to say now. It does not wait.
    fn read(&mut self, _: u32) -> Result<Option<Vec<u8>>, String> {
        let mut b = vec![0; self.length];
        if unsafe { HidD_GetFeature(self.file, b.as_mut_ptr(), b.len() as u32) } == 0 { Err(error_text(last_error())) } else { Ok(Some(b)) }
    }

    fn flush(&mut self) {}
}
