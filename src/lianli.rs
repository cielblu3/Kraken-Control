//! Lian Li UNI FAN hubs (UNI HUB SL, AL, SL-INF and their V2 models, USB 0cf2), as another place
//! to drive the fans from, for people who do not use the fans that came with the Kraken.
//! The protocol facts come from the uni-sync, liquidctl and lian-li-linux projects; see README.
//! Every hub has four fan groups. All four get the same speed, the one the fan curve asks for.

use crate::light::{Light, Mode, Pace};
use crate::util::*;
use crate::win::*;
use std::ptr::null_mut;
use std::time::Duration;

pub const VENDOR: u32 = 0x0CF2;
/// As the settings name it.
pub const ID: &str = "LianLi";
const REPORT: u8 = 0xE0;
const GROUPS: u8 = 4;
/// A pause after each command: others saw commands sent closer together get lost.
const PAUSE: Duration = Duration::from_millis(20);

/// The hubs known to speak this protocol, by product id. Only the log has these names.
pub fn name(product: u32) -> Option<&'static str> {
    Some(match product {
        0x7750 | 0xA100 => "UNI HUB SL",
        0xA101 => "UNI HUB AL",
        0xA102 => "UNI HUB SL-INF",
        0xA103 | 0xA105 => "UNI HUB SL V2",
        0xA104 => "UNI HUB AL V2",
        _ => return None,
    })
}

fn v2(product: u32) -> bool { matches!(product, 0xA103..=0xA105) }

/// LEDs of the inner and the outer ring of each fan. SL fans have one ring.
pub fn rings(product: u32) -> (usize, usize) { if matches!(product, 0xA101 | 0xA102 | 0xA104) { (8, 12) } else { (16, 0) } }

/// The most fans on each of the hub's four groups.
pub fn fans_per_group(product: u32) -> usize { if v2(product) { 6 } else { 4 } }

/// The hub's number for an effect it runs itself, or None for a steady picture made here.
/// Off, Static, Breathing, Rainbow and the one used for Fade were in use before 3.0. The others come from
/// OpenRGB's controllers for these hubs and have not been tried on a hub by this project.
fn mode_code(product: u32, m: Mode, outer: bool) -> Option<u8> {
    use Mode::*;
    let al = matches!(product, 0xA101 | 0xA104);
    Some(match m {
        Off | Unchanged => 0,
        Solid => 1,
        Breathing | Candle => 2,
        Rainbow | Wave => match (al && outer, product) { (true, 0xA101) => 40, (true, _) => 43, _ => 5 },
        Fade => match (al && outer, product) { (true, 0xA101) => 43, (true, _) => 46, (_, 0xA101 | 0xA102 | 0xA104) => 24, _ => 35 },
        // AL fans number their effects in their own way, and only these two are the same for both rings.
        Meteor if product == 0xA101 => 0x19,
        Runway if product == 0xA101 => 0x1A,
        _ if al => return None,
        Cycle => 0x04, Staggered => 0x18, Tide => 0x1A, Runway => 0x1C, Mixing => 0x1E, Stack => 0x20, StackMulti => 0x21, Neon => 0x22, ColorCycle => 0x23, Meteor => 0x24,
        Groove | Render | Tunnel if !matches!(product, 0xA102 | 0xA103 | 0xA105) => return None,
        Groove => 0x27, Render => 0x28, Tunnel => 0x29,
        _ => return None,
    })
}

/// The effects to offer for a hub's own: those it runs, less any that Rainbow or Fade already stands for.
pub fn hub_modes(product: u32) -> Vec<Mode> {
    use Mode::*;
    let taken = [mode_code(product, Rainbow, false), mode_code(product, Fade, false)];
    [Cycle, Neon, Meteor, Tide, Runway, Staggered, Mixing, ColorCycle, Stack, StackMulti, Groove, Render, Tunnel].into_iter()
        .filter(|&m| { let c = mode_code(product, m, false); c.is_some() && !taken.contains(&c) }).collect()
}

/// The lowest speed the hub's fans keep turning at, in percent of their top speed:
/// SL and AL fans run from 800 of 1900 rpm, SL-INF from 200 of 2100, the V2 fans from 250 of 2000.
pub fn min_duty(product: u32) -> i32 {
    match product {
        0x7750 | 0xA100 | 0xA101 => 42,
        0xA102 => 10,
        _ => 13,
    }
}

/// The command that hands a group to the motherboard's fan header, or takes it back.
fn sync_command(product: u32) -> u8 {
    match product {
        0x7750 | 0xA100 => 0x31,
        0xA101 => 0x42,
        _ => 0x62,
    }
}

/// The connection to a hub, real or simulated. Reports start with their id, 0xE0.
pub trait HubPipe: Send {
    fn send(&mut self, report: &[u8]) -> Result<(), String>;
    /// A color list, which goes as an output report rather than a feature report.
    fn colors(&mut self, report: &[u8]) -> Result<(), String>;
    /// The hub's input report, id included.
    fn input(&mut self) -> Result<Vec<u8>, String>;
}

pub struct Hub {
    pipe: Box<dyn HubPipe>,
    pub product: u32,
    /// The speed last sent, in percent.
    pub duty: Option<i32>,
    /// Lighting on its way: a list of colors, if it needs one, and the command after it.
    pending: std::collections::VecDeque<(Option<Vec<u8>>, Vec<u8>)>,
}

impl Hub {
    /// Takes all four groups away from the motherboard, so this program sets their speed.
    pub fn new(pipe: Box<dyn HubPipe>, product: u32) -> Result<Hub, String> {
        let mut h = Hub { pipe, product, duty: None, pending: Default::default() };
        h.motherboard(false)?;
        log(&format!("Lian Li hub ready: {} (0cf2:{product:04x})", h.name()));
        Ok(h)
    }

    pub fn name(&self) -> &'static str { name(self.product).unwrap_or("Lian Li hub") }

    fn send(&mut self, r: &[u8]) -> Result<(), String> {
        let done = self.pipe.send(r);
        std::thread::sleep(PAUSE);
        done
    }

    /// Lets the motherboard's fan header drive the fans (on), or this program (off).
    pub fn motherboard(&mut self, on: bool) -> Result<(), String> {
        let sub = sync_command(self.product);
        for g in 0..GROUPS { self.send(&[REPORT, 0x10, sub, (0x10 << g) | ((on as u8) << g)])?; }
        if on { self.duty = None; }
        Ok(())
    }

    /// Sets every group to a speed in percent. The hub keeps it until told otherwise.
    pub fn set_duty(&mut self, duty: i32) -> Result<(), String> {
        let b = duty.clamp(min_duty(self.product), 100) as u8;
        for g in 0..GROUPS { self.send(&[REPORT, 0x20 | g, 0, b])?; }
        self.duty = Some(duty);
        Ok(())
    }

    /// The speed of each group in rpm.
    pub fn rpm(&mut self) -> Result<[i32; 4], String> {
        self.send(&[REPORT, 0x50, 0x00])?;
        let r = self.pipe.input()?;
        let at = if v2(self.product) { 2 } else { 1 };
        if r.len() < at + 8 { return Err("The Lian Li hub sent a short report.".into()); }
        Ok(std::array::from_fn(|i| u16::from_be_bytes([r[at + 2 * i], r[at + 2 * i + 1]]) as i32))
    }

    /// Starts light effects on every fan, for the inner and the outer ring of fans that have two.
    /// Nothing is sent yet: `light_step` sends it piece by piece, as the hub needs a pause after each.
    pub fn queue_light(&mut self, inner: &Light, outer: &Light, temp: [Option<f64>; 3]) {
        self.pending.clear();
        let fans = fans_per_group(self.product);
        for g in 0..GROUPS {
            let mut any = false;
            let lights = if rings(self.product).1 > 0 { vec![(g * 2, inner, false), (g * 2 + 1, outer, true)] } else { vec![(g, inner, false)] };
            for (port, l, is_outer) in lights {
                if l.mode == Mode::Unchanged { continue; }
                any = true;
                let leds = if is_outer { rings(self.product).1 } else { rings(self.product).0 };
                let code = mode_code(self.product, l.mode, is_outer);
                // Steady effects take a color for every LED; moving ones a palette of four per fan.
                let list: Vec<u32> = match (l.mode, code) {
                    (Mode::Breathing, _) => (0..fans * leds).map(|i| l.color_at(i / leds)).collect(),
                    (_, Some(c)) if c > 1 => (0..fans * 4).map(|i| l.color_at(i)).collect(),
                    _ => Light { brightness: 100, ..l.clone() }.picture(&vec![leds; fans], 0.0, temp[l.source as usize]),
                };
                let speed = match l.pace { Pace::Slowest => 2, Pace::Slow => 1, Pace::Normal => 0, Pace::Fast => 255, Pace::Fastest => 254 };
                let brightness = match l.brightness { b if b <= 0 => 8, 1..=24 => 4, 25..=49 => 3, 50..=74 => 2, 75..=99 => 1, _ => 0 };
                let mut colors = vec![REPORT, 0x30 | port];
                colors.extend(list.iter().flat_map(|&c| [(c >> 16) as u8, c as u8, (c >> 8) as u8])); // the hub wants red, blue, green
                self.pending.push_back((Some(colors), vec![REPORT, 0x10 | port, code.unwrap_or(1), speed, (l.left && l.mode.directed()) as u8, brightness]));
            }
            if any { self.pending.push_back((None, vec![REPORT, 0x60, 0, if matches!(self.product, 0xA103 | 0xA105) { 4 } else { 1 }])); }
        }
    }

    /// Sends the next piece of the lighting. True while there is more.
    pub fn light_step(&mut self) -> Result<bool, String> {
        let Some((colors, command)) = self.pending.pop_front() else { return Ok(false) };
        if let Some(c) = colors {
            self.pipe.colors(&c)?;
            std::thread::sleep(PAUSE);
        }
        self.send(&command)?;
        Ok(!self.pending.is_empty())
    }

    /// The same effect on both rings, at once.
    pub fn set_light(&mut self, l: &Light) -> Result<(), String> {
        self.queue_light(l, l, [None; 3]);
        while self.light_step()? {}
        Ok(())
    }

    /// One number for the window: the mean of the groups that turn.
    pub fn mean_rpm(rpm: &[i32; 4]) -> i32 {
        let on: Vec<i32> = rpm.iter().copied().filter(|&r| r > 0).collect();
        if on.is_empty() { 0 } else { on.iter().sum::<i32>() / on.len() as i32 }
    }
}

impl crate::devices::FanHub for Hub {
    fn name(&self) -> &str { self.name() }
    fn duty(&self) -> Option<i32> { self.duty }
    fn forget(&mut self) { self.duty = None; }
    fn set_duty(&mut self, duty: i32) -> Result<(), String> { self.set_duty(duty) }
    fn speed(&mut self) -> Result<i32, String> { self.rpm().map(|r| Hub::mean_rpm(&r)) }
    fn queue_light(&mut self, inner: &Light, outer: &Light, temps: [Option<f64>; 3]) { self.queue_light(inner, outer, temps) }
    fn light_step(&mut self) -> Result<bool, String> { self.light_step() }
    fn release(&mut self) -> Result<(), String> { self.motherboard(true) }
}

// ---- the real hub ----------------------------------------------------------

/// HID interface paths of all Lian Li hubs Windows sees.
pub fn find() -> Vec<String> {
    let mut hid = GUID::default();
    unsafe { HidD_GetHidGuid(&mut hid) };
    let mut v = crate::usb::interface_paths(&hid);
    v.retain(|p| p.to_lowercase().contains("vid_0cf2"));
    v
}

fn product_of(path: &str) -> Option<u32> { u32::from_str_radix(path.to_lowercase().split("pid_").nth(1)?.get(..4)?, 16).ok() }

/// The first known hub that is plugged in.
pub fn plugged() -> Option<crate::devices::Hub> { find().iter().filter_map(|p| product_of(p)).find_map(about) }

/// What the app needs to know about a hub, by its product id.
pub fn about(product: u32) -> Option<crate::devices::Hub> {
    name(product)?;
    let name = crate::hid::reported(VENDOR, product).unwrap_or("Fan Hub".into());
    Some(crate::devices::Hub { id: ID, name, maker: "Lian Li", rings: rings(product), fans: fans_per_group(product), modes: hub_modes(product), rival: "L-Connect", trust: if product == 0xA102 { crate::devices::Trust::Confirmed } else { crate::devices::Trust::Untested } })
}

/// Product ids of the Lian Li devices Windows sees, such as "a102".
pub fn products() -> Vec<String> {
    let mut ids: Vec<String> = find().iter().filter_map(|p| product_of(p)).map(|p| format!("{p:04x}")).collect();
    ids.sort();
    ids.dedup();
    ids
}

pub struct UsbHub { file: H, event: H, feature: usize, output: usize, input: usize, use_output: bool }

impl Drop for UsbHub { fn drop(&mut self) { unsafe { CloseHandle(self.file); CloseHandle(self.event); } } }

impl UsbHub {
    /// Opens the first known hub. None when there is none.
    pub fn open() -> Result<Option<Hub>, String> {
        let mut problem = None;
        for path in find() {
            let Some(product) = product_of(&path).filter(|&p| name(p).is_some()) else { continue };
            match Self::open_path(&path) {
                Ok(u) => return Hub::new(Box::new(u), product).map(Some),
                Err(e) => { log(&format!("Lian Li interface not opened: {e}")); problem = Some(e); }
            }
        }
        match problem {
            Some(e) => Err(format!("The Lian Li hub was found but could not be opened: {e}")),
            None => Ok(None),
        }
    }

    fn open_path(path: &str) -> Result<UsbHub, String> {
        let file = crate::usb::open_path(path).map_err(error_text)?;
        let mut u = UsbHub { file, event: unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) }, feature: 0, output: 0, input: 0, use_output: false };
        let mut caps: HIDP_CAPS = [0; 32];
        unsafe {
            let mut data = null_mut();
            if HidD_GetPreparsedData(file, &mut data) == 0 { return Err("The hub did not describe its reports.".into()); }
            HidP_GetCaps(data, &mut caps);
            HidD_FreePreparsedData(data);
        }
        (u.input, u.output, u.feature) = (caps[2] as usize, caps[3] as usize, caps[4] as usize);
        log(&format!("Lian Li HID opened: input {}, output {}, feature {} bytes, usage page 0x{:X}", u.input, u.output, u.feature, caps[1]));
        if u.feature < 7 && u.output < 7 { return Err("Not the hub's control interface.".into()); }
        u.use_output = u.feature < 7;
        Ok(u)
    }

    fn write_output(&mut self, report: &[u8]) -> Result<(), String> {
        const IO_PENDING: u32 = 997;
        let mut buf = vec![0u8; self.output];
        buf[..report.len().min(self.output)].copy_from_slice(&report[..report.len().min(self.output)]);
        let mut ov = OVERLAPPED { internal: 0, internal_high: 0, offset: 0, offset_high: 0, event: self.event };
        unsafe {
            if WriteFile(self.file, buf.as_ptr(), buf.len() as u32, null_mut(), &mut ov) == 0 && last_error() != IO_PENDING { return Err(error_text(last_error())); }
            if WaitForSingleObject(self.event, 1000) != 0 { CancelIoEx(self.file, &mut ov); }
            let mut moved = 0;
            if GetOverlappedResult(self.file, &mut ov, &mut moved, 1) == 0 { return Err(error_text(last_error())); }
        }
        Ok(())
    }
}

impl HubPipe for UsbHub {
    /// L-Connect sends feature reports; uni-sync sends the same bytes as output reports. Feature
    /// reports are tried first, and output reports from the first refusal on, if the hub has them.
    fn send(&mut self, report: &[u8]) -> Result<(), String> {
        if !self.use_output {
            let mut buf = vec![0u8; self.feature];
            let n = report.len().min(self.feature);
            buf[..n].copy_from_slice(&report[..n]);
            if unsafe { HidD_SetFeature(self.file, buf.as_mut_ptr(), buf.len() as u32) } != 0 { return Ok(()); }
            let e = error_text(last_error());
            if self.output < 7 { return Err(format!("The Lian Li hub refused a command: {e}")); }
            log(&format!("Lian Li hub: feature report refused ({e}), using output reports"));
            self.use_output = true;
        }
        self.write_output(report).map_err(|e| format!("The Lian Li hub refused a command: {e}"))
    }

    /// The hub takes color lists as output reports. One longer than the report is cut short.
    fn colors(&mut self, report: &[u8]) -> Result<(), String> {
        if self.output < 7 { return self.send(&report[..report.len().min(self.feature.max(7))]); }
        let cut = &report[..report.len().min(self.output)];
        self.write_output(cut).map_err(|e| format!("The Lian Li hub refused its colors: {e}"))
    }

    fn input(&mut self) -> Result<Vec<u8>, String> {
        let mut buf = vec![0u8; self.input.max(65)];
        buf[0] = REPORT;
        if unsafe { HidD_GetInputReport(self.file, buf.as_mut_ptr(), self.input.max(9) as u32) } == 0 { return Err(format!("Reading the Lian Li hub failed: {}", error_text(last_error()))); }
        Ok(buf)
    }
}

// ---- the simulated hub, for tests and demo mode -----------------------------

#[derive(Clone, Default)]
pub struct SimHub {
    pub state: std::sync::Arc<std::sync::Mutex<SimHubState>>,
}

#[derive(Default)]
pub struct SimHubState {
    /// Groups the motherboard drives.
    pub motherboard: [bool; 4],
    pub speed: [u8; 4],
    pub sent: Vec<Vec<u8>>,
    /// The color list and effect of each port, as last sent.
    pub port_colors: [Vec<u8>; 8],
    pub port_mode: [u8; 8],
    /// Speed, direction and brightness of each port.
    pub port_how: [[u8; 3]; 8],
    pub commits: usize,
    /// Fail every command, as an unplugged hub does.
    pub gone: bool,
}

impl HubPipe for SimHub {
    fn send(&mut self, r: &[u8]) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        if s.gone { return Err("The device is not connected. (1167)".into()); }
        if r[0] != REPORT { return Err("The parameter is incorrect. (87)".into()); }
        s.sent.push(r.to_vec());
        match r[1] {
            0x10 if r[2] == 0x62 => for g in 0..4 { if r[3] & (0x10 << g) != 0 { s.motherboard[g] = r[3] & (1 << g) != 0; } },
            0x20..=0x23 => s.speed[(r[1] & 3) as usize] = r[3],
            0x10..=0x17 => { s.port_mode[(r[1] & 7) as usize] = r[2]; s.port_how[(r[1] & 7) as usize] = [r[3], r[4], r[5]]; }
            0x60 => s.commits += 1,
            _ => {}
        }
        Ok(())
    }

    fn colors(&mut self, r: &[u8]) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        if s.gone { return Err("The device is not connected. (1167)".into()); }
        if r[0] != REPORT || !(0x30..=0x37).contains(&r[1]) { return Err("The parameter is incorrect. (87)".into()); }
        s.port_colors[(r[1] & 7) as usize] = r[2..].to_vec();
        Ok(())
    }

    /// SL-INF fans: 2100 rpm at 100 %, with a little wobble; the motherboard's groups at 900 rpm.
    fn input(&mut self) -> Result<Vec<u8>, String> {
        let s = self.state.lock().unwrap();
        if s.gone { return Err("The device is not connected. (1167)".into()); }
        let wobble = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() % 13) as i32;
        let mut r = vec![0u8; 65];
        r[0] = REPORT;
        for g in 0..4 {
            let rpm = if s.motherboard[g] { 900 } else if s.speed[g] == 0 { 0 } else { s.speed[g] as i32 * 21 + wobble - 6 };
            r[1 + 2 * g..3 + 2 * g].copy_from_slice(&(rpm.max(0) as u16).to_be_bytes());
        }
        Ok(r)
    }
}
