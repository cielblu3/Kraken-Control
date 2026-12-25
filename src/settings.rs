//! Settings. The file is the same as in version 1.3, so either version can read the other's.

use crate::area::Area;
use crate::curve::*;
use crate::device::LcdKind;
use crate::light::Light;
use crate::util::{folder, log};
use std::fmt::Write;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub pump: Speed,
    pub fan: Speed,
    /// The hub the fans are on, by its driver, or empty for the cooler's own header. Not part of profiles.
    pub fan_hub: String,
    /// The cooler that was turned on, by its USB ids, or empty for a Kraken Elite V2. Not part of profiles.
    pub cooler: String,
    /// The devices besides the cooler whose lights this app has run. A device keeps its place here while the app runs.
    pub lamps: Vec<Lit>,
    /// Switching the sound to a headset. Not part of profiles.
    pub audio: crate::audio::Options,
    /// The sound devices to go back to, by Windows' ids.
    pub audio_before: crate::audio::Before,
    pub ring_light: Light,
    pub fan_light: Light,
    /// The outer ring of fans on a Lian Li hub, when it is lit unlike the inner one.
    pub outer_light: Option<Light>,
    /// The fans use the pump ring's lighting.
    pub lights_together: bool,
    pub screen: LcdKind,
    pub media: String,
    /// The web page shown in Web mode.
    pub web: String,
    /// Web pages shown before, newest first.
    pub pages: Vec<String>,
    /// The last web page address typed, kept while the designer's layout is shown.
    pub web_custom: String,
    /// The designer's layout (its JSON) kept with a profile. Empty in the settings themselves: the
    /// layout lives in the designer's folder, and the app fills this in when it keeps a profile.
    pub layout: String,
    /// Pictures a second taken of the web page.
    pub web_fps: u32,
    pub fill: bool,
    /// The area chosen by hand, or none to go by `fill`.
    pub area: Option<Area>,
    /// -1 until the user changes it: keep what the cooler has.
    pub brightness: i32,
    pub orientation: i32,
    pub keep_running: bool,
    pub show_tray: bool,
    pub tray_hint_shown: bool,
    /// GIFs, images and videos shown before, newest first, to switch between.
    pub saved: Vec<Saved>,
    /// CPU and GPU temperatures drawn over the GIF or image, sent live.
    pub overlay: bool,
    pub profiles: Vec<Profile>,
    /// The profile last switched to, or empty.
    pub profile: String,
    /// Profiles or pictures to switch to while an app runs.
    pub rules: Vec<Rule>,
    pub night: Night,
    /// Minutes without input after which the screen turns off, or 0.
    pub idle_off: u32,
    /// The screen is turned off by hand, until it is turned on again.
    pub screen_off: bool,
    /// Temperatures in the window and on the screens this app draws are in °F.
    pub fahrenheit: bool,
    /// The groups of devices folded on the Devices page, one bit each. Not part of profiles.
    pub folded: u32,
    /// Devices the user turned on or decided to leave off, so they are not new any more.
    pub met: Vec<String>,
    /// A cooler was connected before, so it is worth a word when none is.
    pub had_cooler: bool,
    pub check_updates: bool,
    /// Writes what happens to log.txt, for finding problems. On for a new install.
    pub log: bool,
    /// The service runs the cooler while the app is closed, from startup on.
    pub service: bool,
    /// A newer version the user chose not to be told about again.
    pub update_skipped: String,
}

/// One of the devices in rgb. Only its light is part of profiles.
/// The keyboard and the graphics card came first, and have elements of their own in the file.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Lit {
    /// As rgb::Device has it, such as 1532:0221.
    pub id: String,
    pub on: bool,
    pub light: Light,
    /// LEDs on each channel, for a device that cannot tell.
    pub leds: Vec<usize>,
    /// Its lights go out while the PC sleeps. Only for memory, which stays powered then.
    pub dark: bool,
}
pub const MAX_LAMPS: usize = 12;

/// What a profile keeps: the speeds, the lights and what the screen shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub pump: Speed,
    pub fan: Speed,
    pub ring_light: Light,
    pub fan_light: Light,
    pub outer_light: Option<Light>,
    /// The other devices' lights, by their ids. One that is not here has its default.
    pub lamp_lights: Vec<(String, Light)>,
    pub lights_together: bool,
    pub screen: LcdKind,
    pub media: String,
    pub web: String,
    /// The designer's layout, when the screen shows it.
    pub layout: String,
    pub fill: bool,
    pub area: Option<Area>,
    pub overlay: bool,
    pub brightness: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile { pub name: String, pub look: Look }
pub const MAX_PROFILES: usize = 10;

/// What an app switches to while it runs.
#[derive(Clone, Debug, PartialEq)]
pub enum Target { Profile(String), Picture(String) }

/// `app` is a program's file name, such as game.exe.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule { pub app: String, pub target: Target }
pub const MAX_RULES: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NightMode { Never, Dim, Off }

/// The screen at night, from one whole hour to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Night { pub mode: NightMode, pub from: u32, pub to: u32 }

impl Default for Night { fn default() -> Self { Night { mode: NightMode::Never, from: 22, to: 7 } } }

impl Night {
    /// Whether an hour of the day (0 to 23) is in the night.
    pub fn covers(&self, hour: u32) -> bool {
        if self.mode == NightMode::Never || self.from == self.to { return false; }
        if self.from < self.to { hour >= self.from && hour < self.to } else { hour >= self.from || hour < self.to }
    }
}

/// The brightness of a dimmed screen.
pub const DIM: i32 = 20;

/// A picture shown before, and how it was shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved { pub path: String, pub fill: bool, pub area: Option<Area> }

pub const MAX_SAVED: usize = 12;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            pump: Speed::default(), fan: Speed::default(), fan_hub: String::new(), cooler: String::new(), lamps: vec![], audio: crate::audio::Options { on: false, back: true, microphone: false }, audio_before: [None, None], ring_light: Light::default(), fan_light: Light::default(), outer_light: None, lights_together: true,
            screen: LcdKind::None, media: String::new(), web: String::new(), web_custom: String::new(), pages: vec![], layout: String::new(), web_fps: 15, fill: true, area: None, brightness: -1, orientation: -1,
            keep_running: true, show_tray: true, tray_hint_shown: false, saved: vec![],
            overlay: false, profiles: vec![], profile: String::new(), rules: vec![], night: Night::default(), idle_off: 0, screen_off: false, fahrenheit: false, folded: 0, met: vec![], had_cooler: false, check_updates: true, log: true, service: true, update_skipped: String::new(),
        }
    }
}

fn path() -> PathBuf { folder().join("settings.xml") }
/// The converted image, so it can be shown again after a restart without the original.
pub fn media_cache() -> PathBuf { folder().join("screen.bin") }

impl Settings {
    pub fn load() -> Settings {
        let Ok(text) = std::fs::read_to_string(path()) else { return Settings::default() };
        let mut s = Self::parse(&text).unwrap_or_else(|| { log("Settings could not be read, using defaults"); Settings::default() });
        // Versions before 3.0 kept only the last page.
        if s.pages.is_empty() && !s.web_custom.is_empty() { s.pages.push(s.web_custom.clone()); }
        s
    }

    pub fn save(&self) {
        if crate::util::headless() { return; }
        let tmp = folder().join("settings.xml.tmp");
        let r = std::fs::create_dir_all(folder()).and_then(|_| std::fs::write(&tmp, self.text())).and_then(|_| std::fs::rename(&tmp, path()));
        if let Err(e) = r { log(&format!("Settings could not be saved: {e}")); }
    }

    /// Puts the picture first in the saved ones, with how it is shown.
    pub fn remember(&mut self, s: Saved) {
        self.saved.retain(|o| !o.path.eq_ignore_ascii_case(&s.path));
        self.saved.insert(0, s);
        self.saved.truncate(MAX_SAVED);
    }

    /// Puts a web page first in the ones shown before.
    pub fn remember_page(&mut self, url: &str) {
        self.pages.retain(|p| p != url);
        self.pages.insert(0, url.to_string());
        self.pages.truncate(MAX_SAVED);
    }

    pub fn look(&self) -> Look {
        Look {
            pump: self.pump.clone(), fan: self.fan.clone(), ring_light: self.ring_light.clone(), fan_light: self.fan_light.clone(), outer_light: self.outer_light.clone(),
            lamp_lights: self.lamps.iter().filter(|o| o.light != Light::default()).map(|o| (o.id.clone(), o.light.clone())).collect(), lights_together: self.lights_together,
            screen: self.screen, media: self.media.clone(), web: self.web.clone(), layout: self.layout.clone(), fill: self.fill, area: self.area, overlay: self.overlay, brightness: self.brightness,
        }
    }

    pub fn set_look(&mut self, l: &Look) {
        let l = l.clone();
        self.set_lamp_lights(&l.lamp_lights);
        (self.pump, self.fan, self.ring_light, self.fan_light, self.outer_light, self.lights_together) = (l.pump, l.fan, l.ring_light, l.fan_light, l.outer_light, l.lights_together);
        (self.screen, self.media, self.web, self.layout, self.fill, self.area, self.overlay, self.brightness) = (l.screen, l.media, l.web, l.layout, l.fill, l.area, l.overlay, l.brightness);
    }

    pub fn set_lamp_lights(&mut self, lights: &[(String, Light)]) {
        for (id, _) in lights { self.lamp(id); } // also one not run from here yet, so it has its light once it is
        for o in &mut self.lamps { o.light = lights.iter().find(|l| l.0 == o.id).map(|l| l.1.clone()).unwrap_or_default(); }
    }

    /// The number of a device in `lamps`, added if it is new and there is room.
    pub fn lamp(&mut self, id: &str) -> Option<usize> {
        self.lamps.iter().position(|o| o.id == id).or_else(|| {
            if id.is_empty() || self.lamps.len() >= MAX_LAMPS { return None; }
            self.lamps.push(Lit { id: id.into(), ..Default::default() });
            Some(self.lamps.len() - 1)
        })
    }

    pub fn profile_index(&self, name: &str) -> Option<usize> { self.profiles.iter().position(|p| p.name == name) }

    /// The fans' own lighting, or the ring's when they go together.
    pub fn fan_lighting(&self) -> &Light { if self.lights_together { &self.ring_light } else { &self.fan_light } }
    /// The lighting of the fans' outer ring.
    pub fn outer_lighting(&self) -> &Light { match &self.outer_light { Some(l) if !self.lights_together => l, _ => self.fan_lighting() } }

    /// The lighting of one of the other devices.
    pub fn lamp_lighting(&self, i: usize) -> &Light { if self.lights_together { &self.ring_light } else { &self.lamps[i].light } }

    pub fn text(&self) -> String {
        let mut s = String::from("<?xml version=\"1.0\"?>\r\n<AppSettings xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">\r\n");
        look_text(&mut s, &self.look(), "  ");
        let _ = write!(s, "  <WebFrameRate>{}</WebFrameRate>\r\n", self.web_fps);
        if !self.web_custom.is_empty() { let _ = write!(s, "  <CustomWebPage>{}</CustomWebPage>\r\n", escape(&self.web_custom)); }
        if !self.pages.is_empty() {
            s.push_str("  <WebPages>\r\n");
            for p in &self.pages { let _ = write!(s, "    <Page>{}</Page>\r\n", escape(p)); }
            s.push_str("  </WebPages>\r\n");
        }
        if self.screen_off { s.push_str("  <ScreenOff>true</ScreenOff>\r\n"); }
        if self.folded != 0 { let _ = write!(s, "  <FoldedDevices>{}</FoldedDevices>\r\n", self.folded); }
        for id in &self.met { let _ = write!(s, "  <KnownDevice>{}</KnownDevice>\r\n", escape(id)); }
        if self.had_cooler { s.push_str("  <HadCooler>true</HadCooler>\r\n"); }
        if self.fahrenheit { s.push_str("  <Fahrenheit>true</Fahrenheit>\r\n"); }
        if !self.fan_hub.is_empty() { let _ = write!(s, "  <FanController>{}</FanController>\r\n", escape(&self.fan_hub)); }
        if !self.cooler.is_empty() { let _ = write!(s, "  <Cooler>{}</Cooler>\r\n", escape(&self.cooler)); }
        for (id, _, name) in NAMED { if let Some(o) = self.lamps.iter().find(|o| o.id == id) { let _ = write!(s, "  <{name}>{}</{name}>\r\n", o.on); } }
        let _ = write!(s, "  <HeadsetSound On=\"{}\" Back=\"{}\" Microphone=\"{}\"", self.audio.on, self.audio.back, self.audio.microphone);
        for (k, v) in ["OutputBefore", "MicrophoneBefore"].iter().zip(&self.audio_before) { if let Some(v) = v { let _ = write!(s, " {k}=\"{}\"", attribute(v)); } }
        s.push_str(" />\r\n");
        for o in self.lamps.iter().filter(|o| !NAMED.iter().any(|n| n.0 == o.id)) {
            let leds: Vec<String> = o.leds.iter().map(|n| n.to_string()).collect();
            let _ = write!(s, "  <OtherLights Id=\"{}\" On=\"{}\" Leds=\"{}\"{} />\r\n", attribute(&o.id), o.on, leds.join(" "), if o.dark { " OffAsleep=\"true\"" } else { "" });
        }
        if !self.saved.is_empty() {
            s.push_str("  <Saved>\r\n");
            for p in &self.saved {
                let area = p.area.map_or(String::new(), |a| format!(" X=\"{}\" Y=\"{}\" Size=\"{}\"", a.x, a.y, a.size));
                let _ = write!(s, "    <Picture Fill=\"{}\"{area}>{}</Picture>\r\n", p.fill, escape(&p.path));
            }
            s.push_str("  </Saved>\r\n");
        }
        if !self.profiles.is_empty() {
            s.push_str("  <Profiles>\r\n");
            for p in &self.profiles {
                let _ = write!(s, "    <Profile Name=\"{}\">\r\n", attribute(&p.name));
                look_text(&mut s, &p.look, "      ");
                s.push_str("    </Profile>\r\n");
            }
            s.push_str("  </Profiles>\r\n");
        }
        if !self.profile.is_empty() { let _ = write!(s, "  <ActiveProfile>{}</ActiveProfile>\r\n", escape(&self.profile)); }
        if !self.rules.is_empty() {
            s.push_str("  <AutoSwitch>\r\n");
            for r in &self.rules {
                let (kind, to) = match &r.target { Target::Profile(p) => ("Profile", p), Target::Picture(p) => ("Picture", p) };
                let _ = write!(s, "    <Rule App=\"{}\" {kind}=\"{}\" />\r\n", attribute(&r.app), attribute(to));
            }
            s.push_str("  </AutoSwitch>\r\n");
        }
        let n = self.night;
        let _ = write!(s, "  <Night Mode=\"{:?}\" From=\"{}\" To=\"{}\" />\r\n  <IdleOff>{}</IdleOff>\r\n  <CheckUpdates>{}</CheckUpdates>\r\n  <DiagnosticLog>{}</DiagnosticLog>\r\n  <RunAsService>{}</RunAsService>\r\n", n.mode, n.from, n.to, self.idle_off, self.check_updates, self.log, self.service);
        if !self.update_skipped.is_empty() { let _ = write!(s, "  <UpdateSkipped>{}</UpdateSkipped>\r\n", escape(&self.update_skipped)); }
        let _ = write!(s, "  <Orientation>{}</Orientation>\r\n  <KeepInTray>{}</KeepInTray>\r\n  <ShowTray>{}</ShowTray>\r\n  <TrayHintShown>{}</TrayHintShown>\r\n</AppSettings>\r\n",
            self.orientation, self.keep_running, self.show_tray, self.tray_hint_shown);
        s
    }

    pub fn parse(text: &str) -> Option<Settings> {
        let doc = Node::parse(text)?;
        if doc.name != "AppSettings" { return None; }
        let mut s = Settings::default();
        for n in &doc.children { s.read(n); }
        if s.web_custom.is_empty() && !s.web.is_empty() && !crate::layout::is_designer(&s.web) { s.web_custom = s.web.clone(); }
        Some(s)
    }

    /// Takes in one element of the settings file.
    fn read(&mut self, n: &Node) {
        let s = self;
        {
            match n.name.as_str() {
                "Pump" => { s.pump = speed(n); s.pump.fold_max(crate::curve::Channel::Pump); }
                "Fan" => { s.fan = speed(n); s.fan.fold_max(crate::curve::Channel::Fan); }
                "RingLight" => s.ring_light = light(n),
                "FanLight" => s.fan_light = light(n),
                "OuterLight" => s.outer_light = Some(light(n)),
                "FanController" => s.fan_hub = n.text.trim().into(),
                "Cooler" => s.cooler = n.text.trim().into(),
                "OtherLight" => if let Some(i) = s.lamp(n.attribute("Id").unwrap_or("")) { s.lamps[i].light = light(n); },
                "OtherLights" => if let Some(i) = s.lamp(n.attribute("Id").unwrap_or("")) {
                    s.lamps[i].on = n.attribute("On") == Some("true");
                    s.lamps[i].dark = n.attribute("OffAsleep") == Some("true");
                    s.lamps[i].leds = n.attribute("Leds").unwrap_or("").split_whitespace().filter_map(|v| v.parse().ok()).map(|v: usize| v.min(crate::rgb::openrgb::MOST)).take(40).collect();
                },
                "HeadsetSound" => {
                    let is = |k: &str| n.attribute(k) == Some("true");
                    s.audio = crate::audio::Options { on: is("On"), back: is("Back"), microphone: is("Microphone") };
                    s.audio_before = ["OutputBefore", "MicrophoneBefore"].map(|k| n.attribute(k).filter(|v| !v.is_empty()).map(String::from));
                }
                "LightsTogether" => s.lights_together = n.text == "true",
                "Screen" => s.screen = pick(&n.text, &[LcdKind::None, LcdKind::Temperature, LcdKind::Stats, LcdKind::Static, LcdKind::Gif], s.screen),
                "MediaPath" => s.media = n.text.clone(),
                "WebPage" => { s.web = n.text.clone(); if n.attribute("show") == Some("true") && !s.web.is_empty() { s.screen = LcdKind::Web; } }
                "CustomWebPage" => s.web_custom = n.text.clone(),
                "WebPages" => s.pages = n.children.iter().filter(|p| p.name == "Page" && !p.text.is_empty()).map(|p| p.text.clone()).take(MAX_SAVED).collect(),
                "ScreenOff" => s.screen_off = n.text == "true",
                "FoldedDevices" => s.folded = n.text.trim().parse().unwrap_or(0),
                "KnownDevice" => if !n.text.is_empty() && s.met.len() < 100 { s.met.push(n.text.clone()); },
                "HadCooler" => s.had_cooler = n.text == "true",
                "Fahrenheit" => s.fahrenheit = n.text == "true",
                "Layout" => s.layout = n.text.clone(),
                "WebFrameRate" => s.web_fps = match n.text.parse().unwrap_or(15) { ..=22 => 15, 23..=45 => 30, _ => 60 },
                "Fill" => s.fill = n.text == "true",
                "Area" => s.area = (|| Some(Area { x: n.number("X")?, y: n.number("Y")?, size: n.number("Size")? }))(),
                "Brightness" => s.brightness = n.text.parse().unwrap_or(-1).clamp(-1, 100),
                "Orientation" => s.orientation = n.text.parse().unwrap_or(-1).clamp(-1, 3),
                "KeepInTray" => s.keep_running = n.text == "true",
                "ShowTray" => s.show_tray = n.text == "true",
                "TrayHintShown" => s.tray_hint_shown = n.text == "true",
                "Saved" => s.saved = n.children.iter().filter(|p| p.name == "Picture" && !p.text.is_empty()).take(MAX_SAVED).map(|p| {
                    let get = |k: &str| p.attribute(k).and_then(|v| v.parse().ok()).filter(|v: &f64| v.is_finite());
                    Saved { path: p.text.clone(), fill: p.attribute("Fill") != Some("false"), area: (|| Some(Area { x: get("X")?, y: get("Y")?, size: get("Size")? }))() }
                }).collect(),
                "Overlay" => s.overlay = n.text == "true",
                "Profiles" => s.profiles = n.children.iter().filter(|p| p.name == "Profile").filter_map(|p| {
                    let name = p.attribute("Name").filter(|n| !n.trim().is_empty())?.to_string();
                    let mut t = Settings::default();
                    for c in &p.children { t.read(c); }
                    Some(Profile { name, look: t.look() })
                }).take(MAX_PROFILES).collect(),
                "ActiveProfile" => s.profile = n.text.clone(),
                "AutoSwitch" => s.rules = n.children.iter().filter(|r| r.name == "Rule").filter_map(|r| {
                    let app = r.attribute("App").filter(|a| !a.trim().is_empty())?.to_string();
                    let target = if let Some(p) = r.attribute("Profile") { Target::Profile(p.into()) } else { Target::Picture(r.attribute("Picture")?.into()) };
                    Some(Rule { app, target })
                }).take(MAX_RULES).collect(),
                "Night" => {
                    let hour = |k: &str, d: u32| n.attribute(k).and_then(|v| v.parse().ok()).filter(|h| *h < 24).unwrap_or(d);
                    let mode = pick(n.attribute("Mode").unwrap_or(""), &[NightMode::Never, NightMode::Dim, NightMode::Off], NightMode::Never);
                    s.night = Night { mode, from: hour("From", 22), to: hour("To", 7) };
                }
                "IdleOff" => s.idle_off = n.text.parse().unwrap_or(0).min(240),
                "CheckUpdates" => s.check_updates = n.text != "false",
                "DiagnosticLog" => s.log = n.text != "false",
                "RunAsService" => s.service = n.text != "false",
                "UpdateSkipped" => s.update_skipped = n.text.clone(),
                name => for (id, light_name, on_name) in NAMED {
                    if name != light_name && name != on_name { continue; }
                    // Earlier versions wrote a light also for a device that is not run from here.
                    let Some(i) = s.lamp(id) else { continue };
                    if name == on_name { s.lamps[i].on = n.text == "true"; } else { s.lamps[i].light = light(n); }
                },
            }
        }
    }
}

/// Devices with elements of their own in the file, for their light and for whether it is run from here.
/// Versions before 4.0 can read the file this way, and this version theirs.
const NAMED: [(&str, &str, &str); 2] = [(crate::keychron::ID, "KeyLight", "KeyboardLights"), (crate::sapphire::ID, "CardLight", "GraphicsCardLights")];

/// The parts of the file that a profile keeps too.
fn look_text(s: &mut String, l: &Look, ind: &str) {
    for (name, v) in [("Pump", &l.pump), ("Fan", &l.fan)] {
        let _ = write!(s, "{ind}<{name}>\r\n{ind}  <Source>{:?}</Source>\r\n{ind}  <CpuCustom>{}</CpuCustom>\r\n{ind}  <GpuCustom>{}</GpuCustom>\r\n{ind}  <Mode>{:?}</Mode>\r\n{ind}  <FixedDuty>{}</FixedDuty>\r\n{ind}  <MaxDuty>{}</MaxDuty>\r\n{ind}  <Custom>{}</Custom>\r\n{ind}</{name}>\r\n",
            v.source, curve_text(&v.cpu_custom), curve_text(&v.gpu_custom), v.mode, v.fixed, v.max, curve_text(&v.custom));
    }
    for (name, v) in [("RingLight", Some(&l.ring_light)), ("FanLight", Some(&l.fan_light)), ("OuterLight", l.outer_light.as_ref())] {
        if let Some(v) = v { light_text(s, name, "", v, ind); }
    }
    for (id, v) in &l.lamp_lights {
        match NAMED.iter().find(|n| n.0 == id) { Some(n) => light_text(s, n.1, "", v, ind), None => light_text(s, "OtherLight", &format!(" Id=\"{}\"", attribute(id)), v, ind) }
    }
    let _ = write!(s, "{ind}<LightsTogether>{}</LightsTogether>\r\n{ind}<Screen>{:?}</Screen>\r\n{ind}<MediaPath>{}</MediaPath>\r\n{ind}<Fill>{}</Fill>\r\n", l.lights_together,
        if l.screen == LcdKind::Web { LcdKind::None } else { l.screen }, escape(&l.media), l.fill); // so version 1.3 can still read it
    if !l.web.is_empty() { let _ = write!(s, "{ind}<WebPage show=\"{}\">{}</WebPage>\r\n", l.screen == LcdKind::Web, escape(&l.web)); }
    if !l.layout.is_empty() { let _ = write!(s, "{ind}<Layout>{}</Layout>\r\n", escape(&l.layout)); }
    if let Some(a) = l.area { let _ = write!(s, "{ind}<Area>\r\n{ind}  <X>{}</X>\r\n{ind}  <Y>{}</Y>\r\n{ind}  <Size>{}</Size>\r\n{ind}</Area>\r\n", a.x, a.y, a.size); }
    if l.overlay { let _ = write!(s, "{ind}<Overlay>true</Overlay>\r\n"); }
    let _ = write!(s, "{ind}<Brightness>{}</Brightness>\r\n", l.brightness);
}

fn light_text(s: &mut String, name: &str, attributes: &str, v: &Light, ind: &str) {
    let colors: String = v.colors.iter().map(|c| format!("<int>{c}</int>")).collect();
    let _ = write!(s, "{ind}<{name}{attributes}>\r\n{ind}  <Mode>{:?}</Mode>\r\n{ind}  <Colors>{colors}</Colors>\r\n{ind}  <Brightness>{}</Brightness>\r\n{ind}  <Speed>{:?}</Speed>\r\n", v.mode, v.brightness, v.pace);
    if v.left { let _ = write!(s, "{ind}  <Left>true</Left>\r\n"); }
    if v.source != TempSource::Cpu { let _ = write!(s, "{ind}  <Follows>{:?}</Follows>\r\n", v.source); }
    if !v.paint.is_empty() { let _ = write!(s, "{ind}  <Paint>{}</Paint>\r\n", v.paint.iter().map(|c| format!("{c:06X}")).collect::<Vec<_>>().join(" ")); }
    let _ = write!(s, "{ind}</{name}>\r\n");
}

fn attribute(s: &str) -> String { escape(s).replace('"', "&quot;") }

/// The option whose name is `text`.
fn pick<T: Copy + std::fmt::Debug>(text: &str, all: &[T], default: T) -> T { all.iter().copied().find(|v| format!("{v:?}") == text).unwrap_or(default) }

fn speed(n: &Node) -> Speed {
    use SpeedMode::*;
    let d = Speed::default();
    Speed {
        mode: pick(n.value("Mode"), &[Quiet, Balanced, Performance, Custom, Fixed], d.mode),
        source: pick(n.value("Source"), &[TempSource::Cpu, TempSource::Gpu, TempSource::Liquid], d.source),
        fixed: n.value("FixedDuty").parse().unwrap_or(d.fixed).clamp(0, 100),
        max: n.value("MaxDuty").parse().unwrap_or(d.max).clamp(30, 100),
        cpu_custom: n.curve("CpuCustom"),
        gpu_custom: n.curve("GpuCustom"),
        custom: n.curve("Custom"),
    }
}

fn light(n: &Node) -> Light {
    let d = Light::default();
    Light {
        mode: pick(n.value("Mode"), &crate::light::MODES.map(|m| m.0), d.mode),
        colors: n.child("Colors").map(|c| c.children.iter().filter_map(|v| v.text.parse::<i32>().ok()).map(|v| v as u32 & 0xFFFFFF).take(crate::light::MAX_COLORS).collect()).unwrap_or_default(),
        brightness: n.value("Brightness").parse().unwrap_or(d.brightness).clamp(5, 100),
        pace: pick(n.value("Speed"), &crate::light::PACES, d.pace),
        left: n.value("Left") == "true",
        source: pick(n.value("Follows"), &[TempSource::Cpu, TempSource::Gpu, TempSource::Liquid], d.source),
        paint: n.value("Paint").split_whitespace().filter_map(|c| u32::from_str_radix(c, 16).ok()).map(|c| c & 0xFFFFFF).take(256).collect(),
    }
}

fn curve_text(c: &Curve) -> String { c.iter().map(|p| format!("<CurvePoint Temp=\"{}\" Duty=\"{}\" />", p.temp, p.duty)).collect() }

fn escape(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") }

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let Some(end) = rest[i..].find(';') else { rest = &rest[i..]; break };
        let name = &rest[i + 1..i + end];
        match name {
            "amp" => out.push('&'), "lt" => out.push('<'), "gt" => out.push('>'), "quot" => out.push('"'), "apos" => out.push('\''),
            _ => {
                let code = name.strip_prefix("#x").and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| name.strip_prefix('#')?.parse().ok());
                out.extend(code.and_then(char::from_u32));
            }
        }
        rest = &rest[i + end + 1..];
    }
    out + rest
}

/// Just enough XML for the settings file.
#[derive(Default, Debug)]
struct Node { name: String, attributes: Vec<(String, String)>, text: String, children: Vec<Node> }

impl Node {
    fn parse(s: &str) -> Option<Node> {
        let mut open = vec![Node::default()];
        let mut rest = s.trim_start_matches('\u{feff}');
        while let Some(i) = rest.find('<') {
            let top = open.last_mut()?;
            if top.children.is_empty() { top.text.push_str(&unescape(&rest[..i])); }
            let end = rest[i..].find('>')? + i;
            let tag = &rest[i + 1..end];
            rest = &rest[end + 1..];
            if tag.starts_with(['?', '!']) { continue; }
            if let Some(name) = tag.strip_prefix('/') {
                let mut done = open.pop()?;
                if done.name != name.trim() { return None; }
                if !done.children.is_empty() { done.text.clear(); }
                open.last_mut()?.children.push(done);
                continue;
            }
            let body = tag.trim_end_matches('/');
            let mut n = Node { name: body.split_whitespace().next()?.to_string(), ..Default::default() };
            let mut a = &body[n.name.len()..];
            while let Some(eq) = a.find("=\"") {
                let close = a[eq + 2..].find('"')? + eq + 2;
                n.attributes.push((a[..eq].trim().to_string(), unescape(&a[eq + 2..close])));
                a = &a[close + 1..];
            }
            if tag.ends_with('/') { open.last_mut()?.children.push(n); } else { open.push(n); }
        }
        if open.len() != 1 { return None; }
        open.pop()?.children.pop()
    }

    fn child(&self, name: &str) -> Option<&Node> { self.children.iter().find(|c| c.name == name) }
    fn value(&self, name: &str) -> &str { self.child(name).map_or("", |c| &c.text) }
    fn attribute(&self, name: &str) -> Option<&str> { self.attributes.iter().find(|a| a.0 == name).map(|a| a.1.as_str()) }
    fn number(&self, name: &str) -> Option<f64> { self.value(name).parse().ok().filter(|v: &f64| v.is_finite()) }
    fn curve(&self, name: &str) -> Curve {
        let Some(c) = self.child(name) else { return vec![] };
        c.children.iter().filter_map(|p| {
            let get = |k: &str| p.attributes.iter().find(|a| a.0 == k)?.1.parse().ok().filter(|v: &f64| v.is_finite());
            Some(Point { temp: get("Temp")?, duty: get("Duty")? })
        }).collect()
    }
}
