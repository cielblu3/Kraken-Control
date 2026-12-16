//! Settings. The file is the same as in version 1.3, so either version can read the other's.

use crate::area::Area;
use crate::curve::*;
use crate::device::LcdKind;
use crate::light::{Light, Mode, Pace};
use crate::util::{folder, log};
use std::fmt::Write;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub pump: Speed,
    pub fan: Speed,
    pub ring_light: Light,
    pub fan_light: Light,
    /// The fans use the pump ring's lighting.
    pub lights_together: bool,
    pub screen: LcdKind,
    pub media: String,
    /// The web page shown in Web mode.
    pub web: String,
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
}

/// A picture shown before, and how it was shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved { pub path: String, pub fill: bool, pub area: Option<Area> }

pub const MAX_SAVED: usize = 12;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            pump: Speed::default(), fan: Speed::default(), ring_light: Light::default(), fan_light: Light::default(), lights_together: true,
            screen: LcdKind::None, media: String::new(), web: String::new(), web_fps: 15, fill: true, area: None, brightness: -1, orientation: -1,
            keep_running: true, show_tray: true, tray_hint_shown: false, saved: vec![],
        }
    }
}

fn path() -> PathBuf { folder().join("settings.xml") }
/// The converted image, so it can be shown again after a restart without the original.
pub fn media_cache() -> PathBuf { folder().join("screen.bin") }

impl Settings {
    pub fn load() -> Settings {
        let Ok(text) = std::fs::read_to_string(path()) else { return Settings::default() };
        Self::parse(&text).unwrap_or_else(|| { log("Settings could not be read, using defaults"); Settings::default() })
    }

    pub fn save(&self) {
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

    /// The fans' own lighting, or the ring's when they go together.
    pub fn fan_lighting(&self) -> &Light { if self.lights_together { &self.ring_light } else { &self.fan_light } }

    pub fn text(&self) -> String {
        let mut s = String::from("<?xml version=\"1.0\"?>\r\n<AppSettings xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">\r\n");
        for (name, v) in [("Pump", &self.pump), ("Fan", &self.fan)] {
            let _ = write!(s, "  <{name}>\r\n    <Source>{:?}</Source>\r\n    <CpuCustom>{}</CpuCustom>\r\n    <Mode>{:?}</Mode>\r\n    <FixedDuty>{}</FixedDuty>\r\n    <MaxDuty>{}</MaxDuty>\r\n    <Custom>{}</Custom>\r\n  </{name}>\r\n",
                v.source, curve_text(&v.cpu_custom), v.mode, v.fixed, v.max, curve_text(&v.custom));
        }
        for (name, v) in [("RingLight", &self.ring_light), ("FanLight", &self.fan_light)] {
            let colors: String = v.colors.iter().map(|c| format!("<int>{c}</int>")).collect();
            let _ = write!(s, "  <{name}>\r\n    <Mode>{:?}</Mode>\r\n    <Colors>{colors}</Colors>\r\n    <Brightness>{}</Brightness>\r\n    <Speed>{:?}</Speed>\r\n  </{name}>\r\n", v.mode, v.brightness, v.pace);
        }
        let _ = write!(s, "  <LightsTogether>{}</LightsTogether>\r\n  <Screen>{:?}</Screen>\r\n  <MediaPath>{}</MediaPath>\r\n  <Fill>{}</Fill>\r\n", self.lights_together,
            if self.screen == LcdKind::Web { LcdKind::None } else { self.screen }, escape(&self.media), self.fill); // so version 1.3 can still read it
        if !self.web.is_empty() { let _ = write!(s, "  <WebPage show=\"{}\">{}</WebPage>\r\n", self.screen == LcdKind::Web, escape(&self.web)); }
        let _ = write!(s, "  <WebFrameRate>{}</WebFrameRate>\r\n", self.web_fps);
        if let Some(a) = self.area { let _ = write!(s, "  <Area>\r\n    <X>{}</X>\r\n    <Y>{}</Y>\r\n    <Size>{}</Size>\r\n  </Area>\r\n", a.x, a.y, a.size); }
        if !self.saved.is_empty() {
            s.push_str("  <Saved>\r\n");
            for p in &self.saved {
                let area = p.area.map_or(String::new(), |a| format!(" X=\"{}\" Y=\"{}\" Size=\"{}\"", a.x, a.y, a.size));
                let _ = write!(s, "    <Picture Fill=\"{}\"{area}>{}</Picture>\r\n", p.fill, escape(&p.path));
            }
            s.push_str("  </Saved>\r\n");
        }
        let _ = write!(s, "  <Brightness>{}</Brightness>\r\n  <Orientation>{}</Orientation>\r\n  <KeepInTray>{}</KeepInTray>\r\n  <ShowTray>{}</ShowTray>\r\n  <TrayHintShown>{}</TrayHintShown>\r\n</AppSettings>\r\n",
            self.brightness, self.orientation, self.keep_running, self.show_tray, self.tray_hint_shown);
        s
    }

    pub fn parse(text: &str) -> Option<Settings> {
        let doc = Node::parse(text)?;
        if doc.name != "AppSettings" { return None; }
        let mut s = Settings::default();
        for n in &doc.children {
            match n.name.as_str() {
                "Pump" => s.pump = speed(n),
                "Fan" => s.fan = speed(n),
                "RingLight" => s.ring_light = light(n),
                "FanLight" => s.fan_light = light(n),
                "LightsTogether" => s.lights_together = n.text == "true",
                "Screen" => s.screen = pick(&n.text, &[LcdKind::None, LcdKind::Temperature, LcdKind::Static, LcdKind::Gif], s.screen),
                "MediaPath" => s.media = n.text.clone(),
                "WebPage" => { s.web = n.text.clone(); if n.attribute("show") == Some("true") && !s.web.is_empty() { s.screen = LcdKind::Web; } }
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
                _ => {}
            }
        }
        Some(s)
    }
}

/// The option whose name is `text`.
fn pick<T: Copy + std::fmt::Debug>(text: &str, all: &[T], default: T) -> T { all.iter().copied().find(|v| format!("{v:?}") == text).unwrap_or(default) }

fn speed(n: &Node) -> Speed {
    use SpeedMode::*;
    let d = Speed::default();
    Speed {
        mode: pick(n.value("Mode"), &[Quiet, Balanced, Performance, Custom, Fixed], d.mode),
        source: pick(n.value("Source"), &[TempSource::Cpu, TempSource::Liquid], d.source),
        fixed: n.value("FixedDuty").parse().unwrap_or(d.fixed).clamp(0, 100),
        max: n.value("MaxDuty").parse().unwrap_or(d.max).clamp(30, 100),
        cpu_custom: n.curve("CpuCustom"),
        custom: n.curve("Custom"),
    }
}

fn light(n: &Node) -> Light {
    let d = Light::default();
    Light {
        mode: pick(n.value("Mode"), &[Mode::Unchanged, Mode::Off, Mode::Solid, Mode::Breathing, Mode::Fade, Mode::Rainbow], d.mode),
        colors: n.child("Colors").map(|c| c.children.iter().filter_map(|v| v.text.parse::<i32>().ok()).map(|v| v as u32 & 0xFFFFFF).take(crate::light::MAX_COLORS).collect()).unwrap_or_default(),
        brightness: n.value("Brightness").parse().unwrap_or(d.brightness).clamp(5, 100),
        pace: pick(n.value("Speed"), &[Pace::Slow, Pace::Normal, Pace::Fast], d.pace),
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
