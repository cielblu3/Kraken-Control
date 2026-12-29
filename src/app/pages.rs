//! The pages of the main window. Each draws itself at a place and returns its lower end.

use super::*;
use crate::History;
use halcyon::devices::Trust;

const PUMP_COLOR: u32 = ACCENT;
const FAN_COLOR: u32 = LIVE;

const GO_SCREEN: u32 = 1;
const GO_COOLING: u32 = 2;
const GO_LIGHTING: u32 = 3;

const FILTER: u32 = 20;
const SHAPE: u32 = 30;
const TURN: u32 = 35;
const BRIGHT: u32 = 40;
const DESIGN: u32 = 41;
const ADD: u32 = 42;
const AREA: u32 = 43;
const FILL: u32 = 44;
const OVERLAY: u32 = 47;
const RATE: u32 = 50;
const SETUP: u32 = 54;
const SCREEN_ON: u32 = 55;
const TILE: u32 = 1000; // two numbers each: the tile, and the button that removes it

const PRESET: u32 = 100;
const EDIT: u32 = 106; // one for each channel
const FOLLOW: u32 = 115;
const GRAPH: u32 = 120;
const FIXED_SPEED: u32 = 121;
const HEADER: u32 = 127;

const TOGETHER: u32 = 200;
const WHICH: u32 = 201;
const COLOR: u32 = 215;
const ADD_COLOR: u32 = 224;
const SWATCH: u32 = 230;
const CUSTOM: u32 = 240;
const PACE: u32 = 241;
const LEVEL: u32 = 247;
const TEST: u32 = 248;
const DIRECTION: u32 = 250;
const RINGS: u32 = 252;
const HEAT_FROM: u32 = 256;
const FILL_ALL: u32 = 260;
const CLEAR_ALL: u32 = 261;
const LEDS: u32 = 262;
const EFFECT: u32 = 270; // one for each of light::MODES

const SOUND_ON: u32 = 580;
const SOUND_BACK: u32 = 581;
const SOUND_MIC: u32 = 582;
const SOUND_NOW: u32 = 583;

const AUTOSTART: u32 = 601;
const KEEP: u32 = 602;
const TRAY: u32 = 603;
const RULES: u32 = 607;
const NIGHT: u32 = 610;
const FROM: u32 = 615;
const TO: u32 = 616;
const IDLE: u32 = 620;
const UPDATES: u32 = 625;
const LOG: u32 = 626;
const SERVICE: u32 = 627;
const UNIT: u32 = 628;
const FOLD: u32 = 630; // one for each group of devices
const USE_HUB: u32 = 640; // one for each hub
const USE_COOLER: u32 = 646; // one for each cooler that has to be turned on
const USE_LAMP: u32 = 650; // one for each device with lights
const OFF_ASLEEP: u32 = 690;
const USE_HEADSET: u32 = 691;
const GO_DEVICES: u32 = 692;
const COUNT_LEDS: u32 = 5000; // one for each channel of each of them
const COUNTED: u32 = 40;
const LEAVE_OFF: u32 = 800; // one for each device
const NOTES: u32 = 900; // one for each device

/// The presets as the window names them.
pub const PRESETS: [&str; 4] = ["Silent", "Balanced", "Performance", "Custom"];
pub const PRESET_MODES: [SpeedMode; 4] = [SpeedMode::Quiet, SpeedMode::Balanced, SpeedMode::Performance, SpeedMode::Custom];

fn mode_name(m: SpeedMode) -> &'static str { PRESET_MODES.iter().position(|p| *p == m).map_or("Fixed Speed", |i| PRESETS[i]) }
fn source_name(s: TempSource) -> &'static str { match s { TempSource::Cpu => "CPU", TempSource::Gpu => "GPU", TempSource::Liquid => "Liquid" } }

// ---- devices ------------------------------------------------------------------

/// What a device is to the pages. A hub and a device with lights by their places in `App::hubs` and `App::rgb`.
#[derive(PartialEq, Clone, Copy)]
enum Kind { Cooler, Offer(usize), Hub(usize), Panel, Lamp(usize), Headset }

pub struct Device {
    /// What the settings know it by.
    id: String,
    kind: Kind,
    group: Group,
    pub name: String,
    pub connected: bool,
    /// This app does something with it. One that is only connected is left alone.
    pub running: bool,
    trust: Trust,
    pub problem: bool,
    state: &'static str,
    detail: String,
    caps: Vec<String>,
}

/// The devices connected now, and only those: one that is not found gives no entry here, so it is
/// on no page. They come group by group.
pub fn devices(a: &App) -> Vec<Device> {
    let mut v: Vec<Device> = cooler(a).into_iter().chain((0..a.offers.len()).filter_map(|i| offer(a, i))).chain((0..a.hubs.len()).filter_map(|i| hub(a, i))).chain(panel(a)).chain((0..a.rgb.len()).filter_map(|i| lamp(a, i))).chain(headset(a)).collect();
    v.sort_by_key(|d| d.group as u8);
    v
}

/// Whether nobody has turned a device on or decided against it yet.
pub fn is_new(a: &App, d: &Device) -> bool { !d.running && !d.problem && !a.settings.met.contains(&d.id) && known(a, &d.id).is_none() }

/// How a device is doing, or None while it is not there.
fn link_state(a: &App, l: Link) -> Option<(bool, &'static str)> {
    match l { Link::Connected => Some((true, if a.demo { "Simulated" } else { "Running" })), Link::Failed => Some((false, "Connection Problem")), _ => None }
}

fn cooler(a: &App) -> Option<Device> {
    let (connected, state) = link_state(a, a.link)?;
    let c = &a.cooler;
    let id = a.offer_used().map_or("cooler".into(), |i| offer_id(&a.offers[i]));
    let own_fans = c.fans && a.settings.fan_hub.is_empty();
    let has = |i: usize| a.lights.as_ref().is_some_and(|l| !if i == 0 { &l.0 } else { &l.1 }.is_empty());
    let mut caps = vec![];
    if let Some(s) = c.screen { caps.push(format!("{} Screen {} × {}", if s.round { "Round" } else { "Wide" }, s.width, s.height)); }
    if c.pump { caps.push("Pump".into()); }
    if own_fans { caps.push("Fan Header".into()); }
    if (a.lights.is_none() && a.offer_used().is_none()) || has(0) { caps.push("Pump Ring Lighting".into()); }
    if own_fans && has(1) { caps.push("Fan Lighting".into()); }
    Some(Device { id, kind: Kind::Cooler, group: Group::Cooling, name: a.cooler_name.clone(), connected, running: connected, trust: c.trust, problem: !connected, state, detail: if connected { String::new() } else { a.link_detail.clone() }, caps })
}

/// Its lights can be a device of their own with the same ids.
fn offer_id(o: &halcyon::devices::Offer) -> String { format!("cooler {}", o.id) }

/// A cooler that is left alone until it is turned on here.
fn offer(a: &App, i: usize) -> Option<Device> {
    let o = a.offers.get(i)?;
    if a.offer_used() == Some(i) && link_state(a, a.link).is_some() { return None; } // the running one is `cooler`
    let caps = [(o.about.pump, "Pump"), (o.about.fans, "Fan Header")].into_iter().filter(|c| c.0).map(|c| c.1.to_string()).collect();
    Some(Device { id: offer_id(o), kind: Kind::Offer(i), group: Group::Cooling, name: o.name.clone(), connected: true, running: false, trust: o.about.trust, problem: false, state: "Off", detail: String::new(), caps })
}

/// A hub shows while it is plugged in, used or not, as this is where it is switched on.
fn hub(a: &App, i: usize) -> Option<Device> {
    let h = a.hubs.get(i)?;
    let detail = match &a.hub { Some(Err(e)) if a.settings.fan_hub == h.id => e.clone(), _ => String::new() };
    let connected = detail.is_empty();
    let (_, state) = link_state(a, if connected { Link::Connected } else { Link::Failed })?;
    let running = connected && a.settings.fan_hub == h.id;
    Some(Device { id: h.id.into(), kind: Kind::Hub(i), group: Group::Cooling, name: h.name.clone(), connected, running, trust: h.trust, problem: !connected, state, detail, caps: if h.rings.0 > 0 { vec!["Fans".into(), "Fan Lighting".into()] } else { vec!["Fans".into()] } })
}

/// A screen that is all this app can reach of its cooler.
fn panel(a: &App) -> Option<Device> {
    let (connected, state) = link_state(a, a.deep_link)?;
    let (c, s) = (halcyon::deepcool::ABOUT, halcyon::deepcool::SCREEN);
    Some(Device { id: "panel".into(), kind: Kind::Panel, group: Group::Cooling, name: a.deep_name.clone(), connected, running: connected, trust: c.trust, problem: !connected, state, detail: if connected { String::new() } else { a.deep_detail.clone() }, caps: vec![format!("Wide Screen {} × {}", s.width, s.height)] })
}

/// A device with lights. Like a hub, each shows while it is plugged in, as this is where it is switched on.
fn lamp(a: &App, i: usize) -> Option<Device> {
    let d = a.rgb.get(i)?;
    let detail = known(a, &d.id).map_or(String::new(), |n| problem(a, n));
    let connected = detail.is_empty();
    let (_, state) = link_state(a, if connected { Link::Connected } else { Link::Failed })?;
    Some(Device { id: d.id.clone(), kind: Kind::Lamp(i), group: d.group(), name: d.name.clone(), connected, running: connected && runs(a, d), trust: d.trust(), problem: !connected, state, detail, caps: d.tags().into_iter().map(String::from).collect() })
}

/// A headset the sound can switch to.
fn headset(a: &App) -> Option<Device> {
    if !a.headset { return None; }
    let (connected, state) = link_state(a, Link::Connected)?;
    Some(Device { id: "headset".into(), kind: Kind::Headset, group: Group::Desk, name: a.headset_name.clone(), connected, running: a.settings.audio.on, trust: Trust::Confirmed, problem: false, state, detail: String::new(), caps: vec!["Sound Switching".into()] })
}

/// Whether a page has something to show for the devices connected now.
pub fn has(a: &App, p: Page) -> bool {
    match p {
        Page::Screen => a.any_screen() || (a.has_cooler() && a.cooler.screen.is_some()),
        Page::Cooling => !channels(a).is_empty(),
        Page::Lighting => !zones(a).is_empty(),
        Page::Audio => a.headset,
        Page::Home | Page::Devices | Page::Settings => true,
    }
}

/// The number of a device in the settings, once its lights have been run from here.
fn known(a: &App, id: &str) -> Option<usize> { a.settings.lamps.iter().position(|o| o.id == id) }

/// Whether a device's lights are run from here.
fn runs(a: &App, d: &rgb::Device) -> bool { known(a, &d.id).is_some_and(|n| a.settings.lamps[n].on) }

/// What is wrong with a device whose lights are run from here.
fn problem(a: &App, n: usize) -> String { match a.glow_state.get(n) { Some(Some(Err(e))) if a.settings.lamps[n].on => e.clone(), _ => String::new() } }

/// What one of them has, while this app runs its lights.
fn glowing(a: &App, n: usize) -> Option<&halcyon::glow::Info> {
    if !a.settings.lamps.get(n)?.on { return None; }
    a.glow_state.get(n)?.as_ref()?.as_ref().ok()
}

/// The hub that is to run the fans, by its place in `App::hubs`, if it is plugged in.
fn hub_used(a: &App) -> Option<usize> { a.hubs.iter().position(|h| h.id == a.settings.fan_hub) }

/// What runs the fans, or None when that is a hub which is not plugged in.
fn fans_from(a: &App) -> Option<String> { if a.settings.fan_hub.is_empty() { Some("Cooler Fan Header".to_string()) } else { hub_used(a).map(|i| a.hubs[i].name.clone()) } }

/// The pump and the fans that this app runs, by their places in CHANNELS.
fn channels(a: &App) -> Vec<usize> {
    let cooler = a.has_cooler();
    let fans = if a.settings.fan_hub.is_empty() { cooler && a.cooler.fans } else { hub_used(a).is_some() };
    [(cooler && a.cooler.pump).then_some(0), fans.then_some(1)].into_iter().flatten().collect()
}

/// The duty and the speed of a channel now.
fn turning(a: &App, k: usize) -> Option<(i32, i32)> { if k == 0 { a.status.map(|s| (s.pump_duty, s.pump_rpm)) } else { a.fans_now() } }

// ---- parts the pages share -----------------------------------------------------

/// A page's name and a line about it. Returns its height.
fn heading(u: &mut Ui, at: Rc, title: &str, about: &str) -> f32 {
    u.label(rc(at.x, at.y, at.w, 32.0), title, Font::Page, TEXT, Align::Left);
    u.label(rc(at.x, at.y + 36.0, at.w, 20.0), about, Font::Medium, MUTED, Align::Left);
    74.0
}

fn small_label(u: &mut Ui, x: f32, y: f32, w: f32, t: &str) { u.label(rc(x, y, w, 16.0), t, Font::Fine, MUTED, Align::Left); }

/// What the cooler's screen shows: its name and its kind.
fn on_screen(a: &App) -> (String, &'static str) {
    let s = &a.settings;
    match s.screen {
        LcdKind::None => ("Nothing Chosen Yet".into(), "The cooler shows what it had before"),
        LcdKind::Temperature => (Tile::Temperature.name(a), "Live stats"),
        LcdKind::Stats => (Tile::Stats.name(a), "Live stats"),
        LcdKind::Web if halcyon::layout::is_designer(&s.web) => (if a.layout_now.is_empty() { "LCD Designer".into() } else { a.layout_now.clone() }, "Designer layout"),
        LcdKind::Web => (crate::web::address_shown(&s.web), "Web page"),
        _ => (file_name(&s.media).to_string(), if is_video(&s.media) { "Video" } else { "GIF or image" }),
    }
}

fn file_name(p: &str) -> &str { p.rsplit(['\\', '/']).next().unwrap_or(p) }
fn is_video(p: &str) -> bool { halcyon::video::is_video(std::path::Path::new(p)) }

/// The preview of the cooler's screen, in the middle of a width. Returns its height.
fn lcd(a: &App, w: &mut Win, x: f32, y: f32, width: f32) -> f32 {
    const ROUND: f32 = 236.0;
    const EDGE: u32 = 0x1F242B;
    let picture = !w.preview.frames.is_empty();
    let (dw, dh, edge) = if w.wide { (WIDE.0 + 14.0, WIDE.1 + 14.0, 7.0) } else { (ROUND, ROUND, 10.0) };
    let d = rc((x + (width - dw) / 2.0).round(), y, dw, dh);
    w.picture_at = (d.x + edge, d.y + edge);
    if !w.ui.draws(d) { w.live.push(d); return dh; }
    let (outer, inner) = if w.wide { (14.0, 8.0) } else { (dw / 2.0, dw / 2.0 - edge) };
    w.ui.c.round(d, outer, EDGE, 1.0);
    w.ui.c.round(d.grow(-edge), inner, RING_BACK, 1.0);
    let mid = d.y + dh / 2.0;
    if w.dark {
        w.ui.icon(Icon::Power, rc(d.x + dw / 2.0 - 13.0, mid - 26.0, 26.0, 26.0), IDLE_DOT);
        w.ui.label(rc(d.x, mid + 8.0, dw, 20.0), "Screen Off", Font::Normal, MUTED, Align::Center);
    } else if picture {
        w.draw_picture();
        if w.overlay && !w.wide { w.live.push(rc(w.picture_at.0 + 16.0, w.picture_at.1 + 130.0, PICTURE - 32.0, 66.0)); }
    } else {
        w.live.push(d);
        match a.settings.screen {
            LcdKind::Stats if !w.wide => crate::overlay::draw_stats(&mut w.ui.c, w.picture_at.0, w.picture_at.1, PICTURE),
            LcdKind::Temperature | LcdKind::Stats => {
                // Without a Kraken there is no liquid temperature, so the screen shows the CPU's.
                let show = |t: Option<f64>| t.map_or("--".to_string(), |t| format!("{:.0}°", degrees(t)));
                let (big, small) = if w.wide {
                    let mut under = vec![];
                    if let Some(s) = a.status { under.push(format!("Liquid {:.1} {}", degrees(s.liquid), unit())); }
                    if let Some(p) = a.cpu_now.power { under.push(format!("{p:.0} W")); }
                    (show(a.cpu_now.temp), if under.is_empty() { "CPU".into() } else { format!("CPU   {}", under.join("   ")) })
                } else { (a.status.map_or("--".into(), |s| format!("{:.0}", s.liquid)), "Liquid °C".to_string()) }; // the cooler draws this one itself, in °C
                w.ui.c.text(rc(d.x, mid - 50.0, dw, 72.0), &big, Font::Huge, TEXT, Align::Center, false);
                w.ui.c.text(rc(d.x, mid + 26.0, dw, 20.0), &small, Font::Normal, 0xC9CFD5, Align::Center, false);
            }
            k => {
                let icon = match k { LcdKind::Web if halcyon::layout::is_designer(&a.settings.web) => Icon::Layout, LcdKind::Web => Icon::Globe, _ => Icon::Picture };
                w.ui.icon(icon, rc(d.x + dw / 2.0 - 18.0, mid - 18.0, 36.0, 36.0), IDLE_DOT);
            }
        }
    }
    dh
}

/// The last minute of a reading as a line.
fn spark(u: &mut Ui, r: Rc, v: &std::collections::VecDeque<f32>, least: f32, color: u32) {
    if v.len() < 2 || !u.draws(r) { return; }
    let (mut lo, mut hi) = v.iter().fold((f32::MAX, f32::MIN), |(l, h), &x| (l.min(x), h.max(x)));
    if hi - lo < least { let m = (hi + lo) / 2.0; (lo, hi) = (m - least / 2.0, m + least / 2.0); }
    let step = r.w / (History::KEPT - 1) as f32;
    let from = r.right() - step * (v.len() - 1) as f32;
    let at = |i: usize| (from + i as f32 * step, r.bottom() - 2.0 - (v[i] - lo) / (hi - lo) * (r.h - 4.0));
    for i in 1..v.len() { u.c.line(at(i - 1), at(i), 1.8, color); }
}

// ---- Home -----------------------------------------------------------------------

pub fn home(a: &mut App, w: &mut Win, at: Rc) -> f32 {
    let about = match &a.auto {
        Some(au) => format!("{} is running. Its profile or picture stays until it closes.", au.app()),
        None if devices(a).is_empty() => "No supported device is connected. What you set here is kept for when one is.".into(),
        None if a.settings.profile.is_empty() => "Your PC at a glance.".into(),
        None => format!("Everything is running on the {} profile.", a.settings.profile),
    };
    let (text, dot) = connected_line(a);
    let pw = w.ui.c.measure(&text, Font::Normal, None).0 + 46.0;
    let mut y = at.y + heading(&mut w.ui, rc(at.x, at.y, at.w - pw - 12.0, 0.0), "Home", &about);
    let pill = rc(at.right() - pw, at.y + 16.0, pw, 36.0);
    if w.ui.press(GO_DEVICES, pill) { w.go(Page::Devices); }
    if w.ui.draws(pill) {
        let lit = w.ui.hover(GO_DEVICES, pill);
        w.ui.c.round(pill, 18.0, mix(BORDER, PICKED_EDGE, lit), 1.0);
        w.ui.c.round(pill.grow(-1.0), 17.0, mix(CARD, 0x1A1E24, lit), 1.0);
        w.ui.c.disc(pill.x + 18.0, pill.y + 18.5, 4.0, dot);
        w.ui.c.text(rc(pill.x + 30.0, pill.y, pw - 34.0, 36.0), &text, Font::Normal, 0xC9CFD5, Align::Left, false);
        w.ui.ring(GO_DEVICES, pill, 18.0);
    }

    // The screen, or the lights where there is none.
    let zones = zones(a);
    let left = if has(a, Page::Screen) || !zones.is_empty() { 330.0 } else { -20.0 };
    let card = if has(a, Page::Screen) { screen_card(a, w, rc(at.x, y, left, 0.0)) } else if !zones.is_empty() { lights_card(a, w, rc(at.x, y, left, 0.0), &zones) } else { rc(at.x, y, 0.0, 382.0) };
    // The readings. A PC without a pump shows no pump.
    let cooler = a.has_cooler();
    let on = channels(a);
    let g = a.gpu_now.clone().unwrap_or_default();
    let temp = |t: Option<f64>| t.map_or("--".to_string(), |t| format!("{:.0}", degrees(t)));
    let watts = |name: &str, p: Option<f64>| p.map_or(name.to_string(), |p| format!("{name} · {p:.0} W"));
    let mut tiles = vec![
        (watts("CPU", a.cpu_now.power), a.cpu_name.clone(), temp(a.cpu_now.temp), unit(), ACCENT, History::CPU, 4.0),
        (watts("GPU", g.power), crate::short_chip(&g.name), temp(g.temperature), unit(), ACCENT, History::GPU, 4.0),
    ];
    if cooler { tiles.push(("Liquid".into(), "Cooler".into(), temp(a.status.map(|s| s.liquid)), unit(), ACCENT, History::LIQUID, 2.0)); }
    tiles.push(("Load".into(), g.load.map_or(String::new(), |l| format!("GPU {:.0}%", l * 100.0)), a.cpu_load.map_or("--".into(), |l| format!("{:.0}", l * 100.0)), "% CPU", ACCENT, History::LOAD, 20.0));
    for &k in &on {
        let t = turning(a, k);
        tiles.push((NAMES[k].into(), t.map_or(String::new(), |t| format!("{}%", t.0)), t.map_or("--".into(), |t| t.1.to_string()), "rpm", LIVE, [History::PUMP, History::FANS][k], 80.0));
    }
    // An even number fills the rows.
    if tiles.len() % 2 == 1 { tiles.push(("Memory".into(), if a.memory.1 > 0 { format!("{} GB", a.memory.1) } else { String::new() }, format!("{:.0}", a.memory.0), "%", ACCENT, History::MEMORY, 10.0)); }
    const GAP: f32 = 14.0;
    let (tx, tw) = (at.x + left + 20.0, at.w - left - 20.0);
    let cols = if tw < 380.0 { 1 } else { 2 };
    let cw = (tw - GAP * (cols - 1) as f32) / cols as f32;
    let n = tiles.len().div_ceil(2) as f32;
    let th = if cols == 2 { ((card.h - (n - 1.0) * GAP) / n).floor() } else { 96.0 };
    for (i, (label, sub, value, unit, color, which, least)) in tiles.iter().enumerate() {
        let r = rc(tx + (i % cols) as f32 * (cw + GAP), y + (i / cols) as f32 * (th + GAP), cw, th);
        w.live.push(r);
        if !w.ui.draws(r) { continue; }
        let u = &mut w.ui;
        u.card(r);
        let lw = u.c.measure(label, Font::Normal, None).0 + 4.0;
        u.c.text(rc(r.x + 18.0, r.y + 14.0, lw, 20.0), label, Font::Normal, MUTED, Align::Left, false);
        u.c.text(rc(r.x + 24.0 + lw, r.y + 14.0, (cw - 42.0 - lw).max(0.0), 20.0), sub, Font::Normal, MUTED, Align::Right, false);
        let vw = u.c.measure(value, Font::Big, None).0;
        let base = r.bottom() - 16.0 - 38.0;
        u.c.text(rc(r.x + 18.0, base, vw + 4.0, 38.0), value, Font::Big, TEXT, Align::Left, false);
        u.c.text(rc(r.x + 18.0 + vw + 5.0, base + 11.0, 60.0, 24.0), unit, Font::Medium, MUTED, Align::Left, false);
        let sw = (cw * 0.42).min(170.0);
        spark(u, rc(r.right() - 18.0 - sw, base - 4.0, sw, 42.0), a.history.of(*which), *least, *color);
    }
    let rows = tiles.len().div_ceil(cols) as f32;
    y = card.bottom().max(y + rows * (th + GAP) - GAP) + 20.0;

    // Cooling and lighting in a line each, which lead to their pages.
    let (p, s) = (&a.settings.pump, &a.settings.fan);
    let one = |s: &curve::Speed| if s.mode == SpeedMode::Fixed { mode_name(s.mode).to_string() } else { format!("{}, follows {}", mode_name(s.mode), source_name(s.source)) };
    let cooling = if on.len() == 1 { one(a.speed(CHANNELS[on[0]])) }
        else if p.mode == s.mode && (p.source == s.source || p.mode == SpeedMode::Fixed) { one(p) }
        else if p.mode == s.mode { format!("{}, pump {}, fans {}", mode_name(p.mode), source_name(p.source), source_name(s.source)) }
        else { format!("Pump {}, fans {}", mode_name(p.mode), mode_name(s.mode)) };
    let now = on.iter().filter_map(|&k| Some(format!("{} {}%", NAMES[k], turning(a, k)?.0))).collect::<Vec<_>>().join(" · ");
    let looks: Vec<Light> = zones.iter().map(|z| lighting_of(a, z.place, false)).collect();
    let lights = match looks.first() {
        Some(l) if looks.iter().all(|o| o.mode == l.mode && describe(o) == describe(l) && (0..l.shown()).all(|i| o.color_at(i) == l.color_at(i))) => if looks.len() == 1 || l.mode == Mode::Unchanged { describe(l) } else { format!("{} everywhere", describe(l)) },
        _ => "Different on each device".into(),
    };
    let mut ways = vec![];
    if !on.is_empty() { ways.push((GO_COOLING, "Cooling", cooling)); }
    if !zones.is_empty() && has(a, Page::Screen) { ways.push((GO_LIGHTING, "Lighting", lights)); }
    if ways.is_empty() { return y - 20.0; }
    let half = if ways.len() == 1 { at.w } else { (at.w - 20.0) / 2.0 };
    for (place, (id, title, text)) in ways.into_iter().enumerate() {
        let i = if id == GO_COOLING { 0 } else { 1 };
        let r = rc(at.x + place as f32 * (half + 20.0), y, half, 76.0);
        if w.ui.press(id, r) { w.go(if i == 0 { Page::Cooling } else { Page::Lighting }); }
        if i == 0 { w.live.push(r); }
        if !w.ui.draws(r) { continue; }
        let u = &mut w.ui;
        let lit = u.hover(id, r);
        u.c.round(r, 14.0, mix(BORDER, PICKED_EDGE, lit), 1.0);
        u.c.round(r.grow(-1.0), 13.0, mix(CARD, 0x1A1E24, lit), 1.0);
        let right = if i == 0 { u.c.measure(&now, Font::Normal, None).0 + 4.0 } else { 30.0 };
        u.c.text(rc(r.x + 18.0, r.y + 14.0, 200.0, 18.0), title, Font::Normal, MUTED, Align::Left, false);
        u.c.text(rc(r.x + 18.0, r.y + 36.0, r.w - 50.0 - right, 24.0), &text, Font::Heading, TEXT, Align::Left, false);
        if i == 0 { u.c.text(rc(r.right() - 18.0 - right, r.y, right, r.h), &now, Font::Normal, MUTED, Align::Right, false); }
        else {
            // A dot of each device's color.
            small_ring(u, r.right() - 32.0, r.y + r.h / 2.0, |k| led(&looks[k * looks.len() / RING], k, RING));
        }
        u.ring(id, r, 14.0);
    }
    y + 76.0
}

const RING: usize = 24;
/// A small still picture of lights.
fn small_ring(u: &mut Ui, cx: f32, cy: f32, color: impl Fn(usize) -> u32) {
    for k in 0..RING { let p = (k as f32 * 360.0 / RING as f32).to_radians(); u.c.disc(cx + 8.5 * p.cos(), cy + 8.5 * p.sin(), 4.0, color(k)); }
}

fn progress(u: &mut Ui, r: Rc, p: f64) { if u.draws(r) { u.c.round(r, 2.0, RAISED, 1.0); u.c.round(rc(r.x, r.y, r.w * p as f32, r.h), 2.0, ACCENT, 1.0); } }

/// What the screen shows, on the Home page. Returns its card.
fn screen_card(a: &App, w: &mut Win, at: Rc) -> Rc {
    let y = at.y;
    let problem = a.info.1;
    let busy = a.progress.is_some() || problem;
    let nh = if problem { w.ui.c.measure(&a.info.0, Font::Normal, Some(at.w - 44.0)).1.max(18.0) } else { 18.0 };
    let card = rc(at.x, at.y, at.w, 22.0 + 18.0 + 16.0 + 236.0 + 14.0 + 20.0 + nh + 16.0 + 42.0 + 22.0);
    w.ui.card(card);
    let (x, iw) = (card.x + 22.0, at.w - 44.0);
    w.ui.label(rc(x, y + 20.0, 100.0, 20.0), if w.dark || !a.any_screen() { "Screen" } else { "Screen, live" }, Font::Normal, MUTED, Align::Left);
    w.ui.label(rc(x + 100.0, y + 20.0, iw - 100.0, 20.0), if !a.any_screen() { "" } else if w.wide { &a.deep_name } else { &a.cooler_name }, Font::Normal, MUTED, Align::Right);
    let drop = if w.wide { (236.0 - WIDE.1 - 14.0) / 2.0 } else { 0.0 };
    lcd(a, w, x, y + 56.0 + drop, iw);
    let (name, kind) = on_screen(a);
    let mut ly = y + 56.0 + 236.0 + 14.0;
    w.ui.label(rc(x, ly, iw, 20.0), &name, Font::Bold, TEXT, Align::Center);
    ly += 20.0;
    let (line, color) = if busy { (a.info.0.as_str(), if problem { 0xF09A8C } else { MUTED }) } else { (kind, MUTED) };
    if problem { w.ui.note(x, ly, iw, line, color, Align::Center); } else { w.ui.label(rc(x, ly, iw, 18.0), line, Font::Fine, color, Align::Center); }
    ly += nh;
    if let Some(p) = a.progress { progress(&mut w.ui, rc(x, ly + 6.0, iw, 4.0), p); }
    if way_button(&mut w.ui, GO_SCREEN, rc(x, card.bottom() - 64.0, iw, 42.0), "Change Screen") { w.go(Page::Screen); }
    card
}

/// The button that leads from a card to its page.
fn way_button(u: &mut Ui, id: u32, r: Rc, t: &str) -> bool {
    let pressed = u.press(id, r);
    if u.draws(r) {
        let lit = u.hover(id, r);
        u.c.round(r, 10.0, mix(0x2F5F69, ACCENT, lit * 0.5), 1.0);
        u.c.round(r.grow(-1.0), 9.0, mix(0x12272C, PICKED, lit), 1.0);
        u.c.text(r, t, Font::Medium, mix(0x7FE0F0, TEXT, lit * 0.5), Align::Center, false);
        u.ring(id, r, 10.0);
    }
    pressed
}

/// The lights of each device, on the Home page of a PC without a screen.
fn lights_card(a: &App, w: &mut Win, at: Rc, zones: &[Zoned]) -> Rc {
    const MOST: usize = 5;
    let card = rc(at.x, at.y, at.w, 382.0);
    let (x, iw) = (card.x + 22.0, at.w - 44.0);
    let u = &mut w.ui;
    u.card(card);
    u.label(rc(x, at.y + 20.0, iw, 20.0), "Lights", Font::Normal, MUTED, Align::Left);
    if zones.len() > MOST { u.label(rc(x, at.y + 20.0, iw, 20.0), &format!("{} more", zones.len() - MOST), Font::Normal, MUTED, Align::Right); }
    for (i, z) in zones.iter().take(MOST).enumerate() {
        let r = rc(x, at.y + 54.0 + i as f32 * 50.0, iw, 44.0);
        if !u.draws(r) { continue; }
        u.c.text(rc(r.x, r.y, iw, 20.0), &z.name, Font::Normal, TEXT, Align::Left, false);
        let l = lighting_of(a, z.place, false);
        const N: usize = 14;
        let step = iw / N as f32;
        for k in 0..N { u.c.round(rc(r.x + k as f32 * step, r.y + 24.0, step - 4.0, 10.0), 3.0, led(&l, k, N), 1.0); }
    }
    if way_button(u, GO_LIGHTING, rc(x, card.bottom() - 64.0, iw, 42.0), "Change Lights") { w.go(Page::Lighting); }
    card
}

// ---- Screen -----------------------------------------------------------------------

/// Something in the gallery that can go on the cooler's screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Tile {
    /// The temperature screen the cooler draws itself.
    Temperature,
    Stats,
    /// A layout of the LCD designer, by name.
    Layout(String),
    /// A GIF, image or video, by path.
    Picture(String),
    /// A web page, by address.
    Page(String),
}

impl Tile {
    fn name(&self, a: &App) -> String {
        match self {
            Tile::Temperature if a.deep_only() => "CPU Temperature".into(),
            Tile::Temperature => "Liquid Temperature".into(),
            Tile::Stats => "CPU and GPU".into(),
            Tile::Layout(n) => n.clone(),
            Tile::Picture(p) => file_name(p).to_string(),
            Tile::Page(u) => crate::web::address_shown(u),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Tile::Temperature | Tile::Stats => "Live stats",
            Tile::Layout(_) => "Designer layout",
            Tile::Picture(p) if is_video(p) => "Video",
            Tile::Picture(_) => "GIF or image",
            Tile::Page(_) => "Web page",
        }
    }

    /// Which of the filters after "All" it belongs to.
    fn filter(&self) -> usize { match self { Tile::Temperature | Tile::Stats => 1, Tile::Layout(_) => 2, Tile::Picture(p) if is_video(p) => 4, Tile::Picture(_) => 3, Tile::Page(_) => 5 } }

    fn key(&self) -> String { match self { Tile::Layout(n) => crate::thumbs::layout_key(n), Tile::Page(u) => crate::thumbs::page_key(u), Tile::Picture(p) => p.clone(), _ => String::new() } }

    fn shown(&self, a: &App) -> bool {
        let s = &a.settings;
        match self {
            Tile::Temperature => s.screen == LcdKind::Temperature || (s.screen == LcdKind::Stats && a.deep_only()),
            Tile::Stats => s.screen == LcdKind::Stats,
            Tile::Layout(n) => s.screen == LcdKind::Web && halcyon::layout::is_designer(&s.web) && *n == a.layout_now,
            Tile::Picture(p) => matches!(s.screen, LcdKind::Gif | LcdKind::Static) && p.eq_ignore_ascii_case(&s.media),
            Tile::Page(u) => s.screen == LcdKind::Web && *u == s.web,
        }
    }
}

const FILTERS: [&str; 6] = ["All", "Stats", "Designer", "GIFs and Images", "Videos", "Web Pages"];

fn gallery(a: &App) -> Vec<Tile> {
    let mut v = vec![Tile::Temperature];
    // Drawn for the round screen only.
    if !a.deep_only() { v.push(Tile::Stats); }
    v.extend(a.layouts.iter().map(|l| Tile::Layout(l.name.clone())));
    v.extend(a.settings.saved.iter().map(|s| Tile::Picture(s.path.clone())));
    v.extend(a.settings.pages.iter().map(|p| Tile::Page(p.clone())));
    v
}

pub fn screen(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    let y = at.y + heading(&mut w.ui, at, "Screen", "Click anything in the gallery to put it on the screen.");
    const PANEL: f32 = 290.0;
    let gw = at.w - PANEL - 20.0;
    let mut gy = y;

    // The filters, in as many lines as they need.
    let mut fx = at.x;
    for (i, t) in FILTERS.into_iter().enumerate() {
        let tw = w.ui.c.measure(t, Font::Normal, None).0 + 30.0;
        if fx + tw > at.x + gw && fx > at.x { fx = at.x; gy += 42.0; }
        if w.ui.chip(FILTER + i as u32, rc(fx, gy, tw, 34.0), t, w.filter == i, 17.0, None) { w.filter = i; }
        fx += tw + 8.0;
    }
    gy += 34.0 + 14.0;

    let tiles: Vec<Tile> = gallery(a).into_iter().filter(|t| w.filter == 0 || t.filter() == w.filter).collect();
    const GAP: f32 = 12.0;
    const TALL: f32 = 162.0;
    let cols = (((gw + GAP) / (132.0 + GAP)).floor() as usize).clamp(1, 7);
    let cw = (gw - GAP * (cols - 1) as f32) / cols as f32;
    for (i, t) in tiles.iter().enumerate() {
        let r = rc(at.x + (i % cols) as f32 * (cw + GAP), gy + (i / cols) as f32 * (TALL + GAP), cw, TALL);
        tile(a, w, act, TILE + 2 * i as u32, r, t);
    }
    let mut left = gy + tiles.len().div_ceil(cols) as f32 * (TALL + GAP) - GAP;
    if tiles.is_empty() {
        let t = match w.filter { 2 => "No layouts yet. Open the LCD Designer to make one.", 5 => "No web pages yet. Add one with the button on the right.", _ => "Nothing here yet. Drop a file on this window, or add one with the button on the right." };
        left = gy + 10.0 + w.ui.note(at.x + 2.0, gy + 10.0, gw - 4.0, t, MUTED, Align::Left);
    }
    left.max(screen_panel(a, w, act, rc(at.x + gw + 20.0, y, PANEL, 0.0)))
}

/// One picture in the gallery.
fn tile(a: &App, w: &mut Win, act: &mut Act, id: u32, r: Rc, t: &Tile) {
    let on = t.shown(a);
    let key = t.key();
    let gone = w.gone.contains(&key);
    // The button that removes it is asked first, as it lies over the tile.
    let can_remove = !on && !matches!(t, Tile::Temperature | Tile::Stats);
    let x = rc(r.right() - 30.0, r.y + 6.0, 24.0, 24.0);
    let over_x = can_remove && w.ui.over(x);
    let remove = can_remove && ((w.ui.hot == id || w.ui.hot == id + 1 || w.ui.over(r)) && w.ui.grab(id + 1, x, Cursor::Hand) && w.ui.ev == Ev::Up && w.ui.active == id + 1);
    if remove || (can_remove && w.ui.focus == id && w.ui.key() == Some(VK_DELETE)) { *act = Act::Forget(t.clone()); w.ui.used = true; }
    else if !over_x && w.ui.press(id, r) && !on && !a.picking { *act = Act::Show(t.clone()); }
    if matches!(t, Tile::Temperature | Tile::Stats) { w.live.push(r); }
    if !w.ui.draws(r) { return; }
    let lit = w.ui.hover(id, r).max((w.ui.hot == id + 1) as u8 as f32);
    let k = w.ui.ease_in(EASE_OWN | id as u64, on as u8 as f32, 0.02, r);
    w.ui.c.round(r, 12.0, mix(mix(BORDER, 0x3A424C, lit), ACCENT, k), 1.0);
    w.ui.c.round(r.grow(-1.5), 10.5, mix(CARD, 0x1A1E24, lit), 1.0);

    const OUT: f32 = 92.0;
    let d = rc((r.x + (r.w - OUT) / 2.0).round(), r.y + 12.0, OUT, OUT);
    let (cx, cy) = (d.x + OUT / 2.0, d.y + OUT / 2.0);
    let wide = w.wide;
    // A wide screen's tiles show the middle of the picture, in its shape.
    let d = if wide { rc(d.x, d.y + 18.0, OUT, 56.0) } else { d };
    w.ui.c.round(d, if wide { 9.0 } else { OUT / 2.0 }, 0x1F242B, 1.0);
    w.ui.c.round(d.grow(-5.0), if wide { 5.0 } else { OUT / 2.0 - 5.0 }, RING_BACK, 1.0);
    let n = w.thumb_px();
    if let Some(px) = w.thumbs.get(&key).filter(|p| p.len() == n * n && !gone) {
        if wide {
            let h = (46.0 * w.ui.c.scale).round() as usize;
            let skip = (n - h) / 2;
            w.ui.c.rect_picture(d.x + 5.0, d.y + 5.0, n, h, &px[skip * n..(skip + h) * n]);
        } else { w.ui.c.round_picture(d.x + 5.0, d.y + 5.0, n, px, 0x1F242B); }
    } else {
        let show = |t: Option<f64>| t.map_or("--".to_string(), |t| format!("{:.0}°", degrees(t)));
        let text = match t {
            Tile::Temperature if a.deep_only() => Some((show(a.cpu_now.temp), "CPU".to_string())),
            Tile::Temperature => Some((a.status.map_or("--".into(), |s| format!("{:.0}", s.liquid)), "Liquid °C".to_string())),
            Tile::Stats => Some((show(a.cpu_now.temp), format!("GPU {}", show(a.gpu_now.as_ref().and_then(|g| g.temperature))))),
            _ => None,
        };
        match text {
            Some((big, small)) => {
                w.ui.c.text(rc(d.x, cy - 24.0, OUT, 30.0), &big, Font::Thin, TEXT, Align::Center, false);
                w.ui.c.text(rc(d.x, cy + 7.0, OUT, 14.0), &small, Font::Small, 0xC9CFD5, Align::Center, false);
            }
            None => {
                let icon = match t { Tile::Layout(_) => Icon::Layout, Tile::Page(_) => Icon::Globe, Tile::Picture(p) if is_video(p) => Icon::Play, _ => Icon::Picture };
                w.ui.icon(icon, rc(cx - 14.0, cy - 14.0, 28.0, 28.0), 0x5A636E);
            }
        }
    }
    w.ui.c.text(rc(r.x + 8.0, r.y + 112.0, r.w - 16.0, 18.0), &t.name(a), Font::Fine, if gone { MUTED } else { TEXT }, Align::Center, false);
    let (tag, color) = if on { ("On screen", 0x7FE0F0) } else if gone { ("File missing", 0xF09A8C) } else { (t.kind(), DIM) };
    w.ui.c.text(rc(r.x + 8.0, r.y + 131.0, r.w - 16.0, 16.0), tag, Font::Small, color, Align::Center, false);
    if can_remove && lit > 0.0 {
        let hot = w.ui.hot == id + 1;
        w.ui.c.round(x, 7.0, if hot { 0x4A2A2A } else { RAISED }, lit);
        let (c, color) = ((x.x + 12.0, x.y + 12.0), mix(CARD, if hot { 0xF09A8C } else { SOFT }, lit));
        w.ui.c.line((c.0 - 4.0, c.1 - 4.0), (c.0 + 4.0, c.1 + 4.0), 1.6, color);
        w.ui.c.line((c.0 + 4.0, c.1 - 4.0), (c.0 - 4.0, c.1 + 4.0), 1.6, color);
    }
    w.ui.ring(id, r, 12.0);
}

/// The preview and the options of what is on the screen. Returns its lower end.
fn screen_panel(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    let (x, iw) = (at.x + 18.0, at.w - 36.0);
    let s = &a.settings;
    let picture = matches!(s.screen, LcdKind::Gif | LcdKind::Static);
    let web = s.screen == LcdKind::Web;
    let designer = web && halcyon::layout::is_designer(&s.web);
    let info = a.info.0.clone();
    let ih = if info.is_empty() { 0.0 } else { w.ui.c.measure(&info, Font::Normal, Some(iw)).1 + 6.0 };
    let chips: Vec<(String, bool, bool)> = devices(a).into_iter().filter(|d| d.connected && match d.kind { Kind::Cooler => a.cooler.screen.is_some(), k => k == Kind::Panel }).map(|d| { let deep = d.kind == Kind::Panel; (if deep { &a.deep_name } else { &a.cooler_name }.clone(), w.wide == deep, deep) }).collect();
    let both = chips.len() > 1;
    let overlay = picture && !w.wide;
    let lh = if w.wide { WIDE.1 + 14.0 } else { 236.0 };
    let options = if picture { 60.0 + 46.0 + overlay as u8 as f32 * 60.0 } else if designer { 60.0 } else if web { 60.0 + 46.0 } else { 0.0 };
    let h = 18.0 + 34.0 + 14.0 + lh + 12.0 + 20.0 + if both { 20.0 } else { 0.0 } + ih + 10.0 + 30.0 + 8.0 + 60.0 + 54.0 + options + 48.0 + 46.0 + 10.0;
    w.ui.card(rc(at.x, at.y, at.w, h));
    let mut y = at.y + 18.0;

    // One for each screen connected.
    if chips.is_empty() {
        w.ui.label(rc(x, y, iw, 34.0), if a.link == Link::Searching { "Looking for a screen" } else { "No screen connected" }, Font::Normal, MUTED, Align::Center);
    }
    let one = (iw - 6.0 * (chips.len().max(1) - 1) as f32) / chips.len().max(1) as f32;
    for (i, (name, on, deep)) in chips.iter().enumerate() {
        if w.ui.chip(SHAPE + i as u32, rc(x + i as f32 * (one + 6.0), y, one, 34.0), name, *on, 8.0, None) && !on { *act = Act::PreviewDeep(*deep); }
    }
    y += 34.0 + 14.0;
    lcd(a, w, x, y, iw);
    y += lh + 12.0;
    let u = &mut w.ui;
    let (name, _) = on_screen(a);
    let lw = u.c.measure("On screen: ", Font::Normal, None).0;
    let nw = u.c.measure(&name, Font::Normal, None).0.min(iw - lw) + 2.0;
    let sx = x + (iw - lw - nw) / 2.0;
    u.label(rc(sx, y, lw + 2.0, 20.0), "On screen: ", Font::Normal, MUTED, Align::Left);
    u.label(rc(sx + lw, y, nw, 20.0), &name, Font::Normal, TEXT, Align::Left);
    y += 20.0;
    if both { u.label(rc(x, y, iw, 18.0), "Both screens show the same.", Font::Fine, MUTED, Align::Center); y += 20.0; }
    if ih > 0.0 { u.note(x, y + 4.0, iw, &info, if a.info.1 { 0xF09A8C } else { MUTED }, Align::Center); y += ih; }
    if let Some(p) = a.progress { progress(u, rc(x, y + 4.0, iw, 4.0), p); }
    y += 10.0;

    let mut lit = !a.settings.screen_off;
    if u.switch(SCREEN_ON, rc(x, y, iw, 30.0), "LCD Screen On", &mut lit) { a.set_screen_on(lit); }
    y += 38.0;
    small_label(u, x, y, iw, "Rotation");
    if let Some(i) = u.segments_in(TURN, rc(x, y + 20.0, iw, 34.0), &["0°", "90°", "180°", "270°"], Some(a.turns() as usize & 3)) { *act = Act::Turn(i as i32); }
    y += 60.0;
    let mut b = a.brightness();
    small_label(u, x, y, 120.0, "Brightness");
    let dimmed = u.slider(BRIGHT, rc(x, y + 18.0, iw, 28.0), 0, 100, 10, &mut b);
    u.label(rc(x + iw - 60.0, y, 60.0, 16.0), &format!("{b}%"), Font::Fine, TEXT, Align::Right);
    y += 54.0;

    if picture {
        small_label(u, x, y, iw, "Scale");
        let chosen = if a.settings.area.is_some() { None } else { Some(!a.settings.fill as usize) };
        if let Some(i) = u.segments_in(FILL, rc(x, y + 20.0, iw, 34.0), &["Fill", "Fit"], chosen) { *act = Act::Fill(i == 0); }
        y += 60.0;
        if overlay {
            small_label(u, x, y, iw, "Temperatures Over It");
            if let Some(i) = u.segments_in(OVERLAY, rc(x, y + 20.0, iw, 34.0), &["Off", "CPU and GPU"], Some(a.settings.overlay as usize)) { *act = Act::Overlay(i == 1); }
            y += 60.0;
        }
        if u.quiet_button(AREA, rc(x, y, iw, 38.0), "Position and Size") && !a.picking { *act = Act::ChooseArea; }
        y += 46.0;
    } else if web {
        small_label(u, x, y, iw, "Frame Rate");
        let names: Vec<String> = crate::web::FRAME_RATES.iter().map(|n| n.to_string()).collect();
        let names: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        if let Some(i) = u.segments_in(RATE, rc(x, y + 20.0, iw, 34.0), &names, crate::web::FRAME_RATES.iter().position(|&n| n == a.settings.web_fps)) { *act = Act::FrameRate(crate::web::FRAME_RATES[i]); }
        y += 60.0;
        if !designer {
            if u.quiet_button(SETUP, rc(x, y, iw, 38.0), "Set Up This Web Page") { *act = Act::WebPage; }
            y += 46.0;
        }
    }
    if u.button(DESIGN, rc(x, y, iw, 40.0), "Open LCD Designer", Some(PRIMARY)) { *act = Act::OpenDesigner; }
    y += 48.0;
    let r = rc(x, y, iw, 38.0);
    if u.quiet_button(ADD, r, "Add GIF, Video or Web Page") && !a.picking { *act = Act::AddMenu(u.c.to_px(r)); }
    if dimmed {
        a.settings.brightness = b;
        a.send_panel();
        a.save_soon();
    }
    at.y + h
}

// ---- Cooling ----------------------------------------------------------------------

/// What a page says when nothing connected has a pump, fans or lights for this app to run.
fn nothing_to_run(a: &App, u: &mut Ui, at: Rc, what: &str) -> f32 {
    let t = if a.deep_link == Link::Connected { format!("The {}'s pump, fans and lights are run by the motherboard, so there is nothing to set here. Set them in the BIOS or the motherboard's app.", a.deep_name) }
        else { format!("No device with {what} is connected. It appears here once it is, with the settings you had.") };
    let h = u.c.measure(&t, Font::Normal, Some(at.w - 36.0)).1 + 36.0;
    u.card(rc(at.x, at.y, at.w, h));
    u.note(at.x + 18.0, at.y + 18.0, at.w - 36.0, &t, MUTED, Align::Left);
    at.y + h
}

const CHANNELS: [Channel; 2] = [Channel::Pump, Channel::Fan];
const NAMES: [&str; 2] = ["Pump", "Fans"];
const COLORS: [u32; 2] = [PUMP_COLOR, FAN_COLOR];

pub fn cooling(a: &mut App, w: &mut Win, at: Rc) -> f32 {
    let on = channels(a);
    let about = if on.len() == 1 { "Drag a dot to change the curve." } else { "Pick a pump or a group of fans, then drag a dot to change its curve." };
    if on.is_empty() {
        let y = at.y + heading(&mut w.ui, at, "Cooling", "Pumps and fans.");
        return nothing_to_run(a, &mut w.ui, rc(at.x, y, at.w, 0.0), "a pump or fans");
    }
    if !on.contains(&w.edit) { w.edit = on[0]; }
    let presets: Vec<&str> = PRESETS.into_iter().chain(["Fixed"]).collect();
    let modes: Vec<SpeedMode> = PRESET_MODES.into_iter().chain([SpeedMode::Fixed]).collect();
    let widths = presets.iter().map(|t| w.ui.c.measure(t, Font::Normal, None).0 + 24.0).sum::<f32>() + 6.0;
    let beside = at.w > widths + 470.0;
    let mut y = at.y + heading(&mut w.ui, rc(at.x, at.y, at.w - if beside { widths + 12.0 } else { 0.0 }, 0.0), "Cooling", about);
    let mut changed = false;
    let (px, py) = if beside { (at.right() - widths, at.y + 16.0) } else { y += 46.0; (at.x, y - 48.0) };
    let ch = CHANNELS[w.edit];
    if let Some(i) = w.ui.segments(PRESET, px, py, &presets, modes.iter().position(|m| *m == a.speed(ch).mode)).0 { a.speed_mut(ch).choose(ch, modes[i]); changed = true; }
    if let Some(t) = a.cpu_note() { y += w.ui.note(at.x + 2.0, y, at.w - 4.0, &t, WARN, Align::Left) + 12.0; }

    // What each of them does now. The one picked is the one the graph and the presets are for.
    let lost = fans_from(a).is_none();
    let half = (at.w - 14.0) / 2.0;
    for (place, &k) in on.iter().enumerate() {
        let r = rc(at.x + place as f32 * (half + 14.0), y, if on.len() + lost as usize == 1 { at.w } else { half }, 84.0);
        let id = EDIT + k as u32;
        if w.ui.press(id, r) { w.edit = k; }
        w.live.push(r);
        if !w.ui.draws(r) { continue; }
        let from = if k == 0 { a.cooler_name.clone() } else { fans_from(a).unwrap_or_default() };
        let s = a.speed(CHANNELS[k]);
        let runs = if s.mode == SpeedMode::Fixed { mode_name(s.mode).to_string() } else { format!("{}, follows {}", mode_name(s.mode), source_name(s.source)) };
        let (duty, rpm) = turning(a, k).map_or(("--".into(), "--".into()), |t| (t.0.to_string(), t.1.to_string()));
        let u = &mut w.ui;
        let lit = u.hover(id, r);
        let p = u.ease_in(EASE_OWN | id as u64, (w.edit == k) as u8 as f32, 0.02, r);
        u.c.round(r, 14.0, mix(mix(BORDER, MUTED, lit * 0.4), ACCENT, p), 1.0);
        u.c.round(r.grow(-1.5), 12.5, mix(CARD, 0x16232A, p), 1.0);
        u.c.disc(r.x + 22.0, r.y + 24.5, 4.0, COLORS[k]);
        let tw = r.w - 36.0 - 110.0;
        u.c.text(rc(r.x + 36.0, r.y + 13.0, tw - 18.0, 22.0), NAMES[k], Font::Heading, TEXT, Align::Left, false);
        u.c.text(rc(r.x + 18.0, r.y + 38.0, tw, 18.0), &from, Font::Fine, MUTED, Align::Left, false);
        u.c.text(rc(r.x + 18.0, r.y + 56.0, tw, 18.0), &runs, Font::Fine, 0xC9CFD5, Align::Left, false);
        u.c.text(rc(r.right() - 118.0, r.y + 15.0, 100.0, 30.0), &format!("{duty}%"), Font::Title, COLORS[k], Align::Right, false);
        u.c.text(rc(r.right() - 118.0, r.y + 52.0, 100.0, 18.0), &format!("{rpm} rpm"), Font::Fine, MUTED, Align::Right, false);
        u.ring(id, r, 14.0);
    }
    if lost {
        // The hub's own card left the Devices page with it, so the way back is here.
        let r = rc(at.x + half + 14.0, y, half, 84.0);
        let u = &mut w.ui;
        u.card(r);
        let header = a.has_cooler() && a.cooler.fans;
        u.note(r.x + 18.0, r.y + 18.0, half - 36.0 - if header { 172.0 } else { 0.0 }, &format!("The fans are set to run from a {} hub, which is not connected.", halcyon::devices::hub_maker(&a.settings.fan_hub)), WARN, Align::Left);
        if header && u.quiet_button(HEADER, rc(r.right() - 178.0, r.y + 24.0, 160.0, 36.0), "Use Cooler Header") { a.run_fans_from(""); }
    }
    y += 84.0 + 14.0;

    let i = w.edit;
    let ch = CHANNELS[i];
    let (mode, source) = { let s = a.speed(ch); (s.mode, s.source) };
    let fixed = mode == SpeedMode::Fixed;
    let gh = (at.h - 342.0 - if fixed { 44.0 } else { 0.0 }).clamp(230.0, 420.0);
    let card = rc(at.x, y, at.w, 16.0 + 34.0 + 10.0 + gh + if fixed { 44.0 } else { 0.0 } + 12.0);
    let (x, iw) = (card.x + 18.0, card.w - 36.0);
    w.ui.card(card);
    let from = if i == 0 { a.cooler_name.clone() } else { fans_from(a).unwrap_or_default() };
    w.ui.label(rc(x, y + 16.0, iw - 280.0, 34.0), &format!("{}, {from}", NAMES[i]), Font::Heading, TEXT, Align::Left);
    if !fixed {
        let names = &["CPU", "GPU", "Liquid"][..if a.has_cooler() { 3 } else { 2 }];
        const SOURCES: [TempSource; 3] = [TempSource::Cpu, TempSource::Gpu, TempSource::Liquid];
        let sw = names.iter().map(|t| w.ui.c.measure(t, Font::Normal, None).0 + 24.0).sum::<f32>() + 6.0;
        let label = if i == 0 { "Follows" } else { "Follow" };
        let lw = w.ui.c.measure(label, Font::Normal, None).0 + 10.0;
        w.ui.label(rc(x + iw - sw - lw, y + 16.0, lw, 34.0), label, Font::Normal, MUTED, Align::Left);
        if let Some(k) = w.ui.segments(FOLLOW, x + iw - sw, y + 16.0, names, SOURCES.iter().position(|s| *s == source)).0 {
            let s = a.speed_mut(ch);
            s.source = SOURCES[k];
            // A custom curve that was never shaped for this temperature starts from the preset.
            let m = s.mode;
            s.choose(ch, m);
            changed = true;
        }
    }

    let r = rc(x, y + 60.0, iw, gh);
    let liquid_only = on.iter().all(|&k| { let s = a.speed(CHANNELS[k]); s.source == TempSource::Liquid || s.mode == SpeedMode::Fixed });
    let axis = if liquid_only { 60.0 } else { curve::MAX_CPU };
    for (k, c) in CHANNELS.into_iter().enumerate() {
        let s = a.speed(c);
        let e = &mut w.editors[k];
        (e.w, e.h, e.axis, e.max_duty) = (r.w as f64, r.h as f64, axis, 100);
        e.max_t = if s.source == TempSource::Liquid { curve::CRITICAL } else { curve::MAX_CPU };
        e.points = if s.mode == SpeedMode::Fixed { vec![] } else { s.curve(c) };
    }
    let u = &mut w.ui;
    let e = &mut w.editors[i];
    let p = ((u.mouse.0 - r.x) as f64, (u.mouse.1 - r.y) as f64);
    let over = u.grab(GRAPH, r, Cursor::Arrow);
    if !fixed {
        let before = (e.drag, e.hover);
        let edited = match u.ev {
            Ev::Down | Ev::Double if over => e.press(p, u.ev == Ev::Double),
            Ev::Right if over => e.remove_at(p),
            Ev::Move if over || u.active == GRAPH => e.move_to(p),
            Ev::Move => { e.hover = None; false }
            Ev::Up => { e.drag = None; false }
            _ => false,
        };
        if u.active != GRAPH { e.drag = None; }
        if (over && e.hover.is_some()) || e.drag.is_some() { u.cursor = Cursor::Hand; }
        if before != (e.drag, e.hover) { u.used = true; }
        // Shaping a preset turns it into the custom curve.
        if edited { let c = e.points.clone(); a.speed_mut(ch).shape(ch, c); changed = true; }
    }
    w.live.push(r);
    if w.ui.draws(r) { graph(a, w, r, axis, &on); }
    if fixed {
        let sy = r.bottom() + 4.0;
        w.ui.label(rc(x, sy, 110.0, 36.0), if i == 0 { "Pump Speed" } else { "Fan Speed" }, Font::Normal, MUTED, Align::Left);
        let s = a.speed_mut(ch);
        changed |= w.ui.slider(FIXED_SPEED, rc(x + 110.0, sy, iw - 166.0, 36.0), ch.min_duty(), 100, 5, &mut s.fixed);
        let t = format!("{}%", s.fixed);
        w.ui.label(rc(x + iw - 48.0, sy, 48.0, 36.0), &t, Font::Normal, TEXT, Align::Right);
    }
    if changed { a.speed_soon(ch); w.ui.used = true; }
    y = card.bottom() + 14.0;

    let hot = degrees(curve::CRITICAL);
    y + w.ui.note(at.x + 2.0, y, at.w - 4.0, &format!("Double-click the graph to add a dot, right-click a dot to remove it. {}", if a.has_cooler() { format!("CPU and GPU curves need this app running; without a reading, or when the app is closed, the cooler follows its liquid temperature. Once the liquid reaches {hot:.0} {}, the pump and fans run at 100% to keep the cooler safe.", unit()) } else { "The curve needs this app or its service running.".into() }), MUTED, Align::Left)
}

/// The curves: the one being edited with its dots, the others behind it.
fn graph(a: &App, w: &mut Win, r: Rc, axis: f64, on: &[usize]) {
    let i = w.edit;
    let Win { ui: u, editors, .. } = w;
    let e = &editors[i];
    let at = |t: f64, d: f64| { let p = e.screen(t, d); (r.x + p.0 as f32, r.y + p.1 as f32) };
    let (x0, x1, base) = (at(curve::MIN_TEMP, 0.0).0, at(axis, 0.0).0, at(0.0, 0.0).1);
    for d in [0, 25, 50, 75, 100] {
        let y = at(0.0, d as f64).1;
        u.c.fill(rc(x0, y, x1 - x0, 1.0), RAISED);
        u.c.text(rc(r.x - 4.0, y - 8.0, Editor::LEFT as f32 - 4.0, 16.0), &format!("{d}%"), Font::Small, DIM, Align::Right, false);
    }
    for t in (20..=axis as i32).step_by(10) {
        let (x, y) = at(t as f64, 100.0);
        u.c.fill(rc(x, y, 1.0, base - y), 0x1D2128);
        u.c.text(rc(x - 20.0, base + 5.0, 40.0, 16.0), &format!("{:.0}°", degrees(t as f64)), Font::Small, DIM, Align::Center, false);
    }
    // A curve as it runs: level before the first dot and after the last, and full speed where the safety rule starts.
    let line = |k: usize| -> Vec<(f32, f32)> {
        let (s, e) = (a.speed(CHANNELS[k]), &editors[k]);
        if s.mode == SpeedMode::Fixed { return vec![at(curve::MIN_TEMP, s.fixed as f64), at(axis, s.fixed as f64)]; }
        let end = e.max_t.min(axis);
        let (Some(first), Some(last)) = (e.points.first(), e.points.last()) else { return vec![] };
        let mut v = vec![at(curve::MIN_TEMP, first.duty)];
        v.extend(e.points.iter().map(|p| at(p.temp, p.duty)));
        v.push(at(end, last.duty));
        if e.max_t < axis { v.push(at(end, 100.0)); v.push(at(axis, 100.0)); }
        v
    };
    for &k in on.iter().filter(|k| **k != i) { for p in line(k).windows(2) { u.c.line(p[0], p[1], 2.0, mix(CARD, COLORS[k], 0.45)); } }
    let s = a.speed(CHANNELS[i]);
    let now = a.temp_of(s.source).filter(|_| s.mode != SpeedMode::Fixed);
    let mine = line(i);
    u.c.under(&mine, base, COLORS[i], 0.10);
    if let Some(t) = now {
        let (x, mut y) = at(t.clamp(curve::MIN_TEMP, axis), 100.0);
        while y < base { u.c.fill(rc(x.round() - 1.0, y, 2.0, 4.0f32.min(base - y)), LIVE); y += 8.0; }
        let label = format!("{} {:.0}°", source_name(s.source), degrees(t));
        u.c.text(rc((x - 50.0).clamp(r.x, r.right() - 100.0), r.y, 100.0, 18.0), &label, Font::Small, LIVE, Align::Center, false);
    }
    for p in mine.windows(2) { u.c.line(p[0], p[1], 2.5, COLORS[i]); }
    if s.mode == SpeedMode::Fixed { return; }
    for (n, p) in e.points.iter().enumerate() {
        let on = e.drag.or(e.hover) == Some(n);
        let (x, y) = at(p.temp, p.duty);
        let k = if on { 9.0 } else { 8.0 };
        u.c.disc(x, y, k, COLORS[i]);
        if !on { u.c.disc(x, y, k - 2.5, CARD); continue; }
        let t = format!("{}% at {:.0} {}", p.duty, degrees(p.temp), unit());
        let tw = u.c.measure(&t, Font::Fine, None).0 + 16.0;
        let tx = (x - tw / 2.0).clamp(r.x + Editor::LEFT as f32, r.right() - tw);
        let b = rc(tx, if y - r.y > 40.0 { y - 38.0 } else { y + 14.0 }, tw, 22.0);
        u.c.round(b, 6.0, RAISED, 1.0);
        u.c.text(b, &t, Font::Fine, 0xFFFFFF, Align::Center, false);
    }
}

// ---- Lighting ---------------------------------------------------------------------

const SWATCHES: [(&str, u32); 8] = [("Cyan", light::DEFAULT_COLOR), ("White", 0xE8ECEF), ("Orange", 0xF0A35E), ("Red", 0xEF4B5A), ("Purple", 0xA970FF), ("Pink", 0xFF6FB5), ("Green", 0x4FD18B), ("Blue", 0x3D7BFF)];
/// A light that is off, in a preview.
const UNLIT: u32 = 0x262B33;

/// The lighting in a few words.
fn describe(l: &Light) -> String {
    let name = l.mode.name();
    match l.mode {
        Mode::Unchanged => "Not Changed".into(),
        Mode::Solid | Mode::Breathing | Mode::Fade => match l.shown() {
            1 => format!("{name}, {}", SWATCHES.iter().find(|s| s.1 == l.color_at(0)).map_or("Custom", |s| s.0)),
            n => format!("{name}, {n} Colors"),
        },
        _ => name.into(),
    }
}

/// One of `n` lights as a small still picture shows it.
fn led(l: &Light, i: usize, n: usize) -> u32 {
    if l.mode == Mode::Unchanged { return 0x2F3640; }
    let c = Light { brightness: 35 + l.brightness * 65 / 100, ..l.clone() }.picture(&[n], 2.0, Some(50.0))[i];
    mix(UNLIT, c, [16, 8, 0].iter().map(|s| c >> s & 255).max().unwrap_or(0) as f32 / 110.0)
}

/// The rings on a fan as its zone lights them: fan by fan, how many LEDs inside and outside.
/// On a graphics card, its lights as a strip; on the other devices, their strips or the rows of their surface.
/// `own` are the effects the device runs itself, with their heading; without them, this app draws the moving ones.
struct Zoned { name: String, about: String, group: Group, place: Place, surface: Surface, hub: bool, own: Option<(&'static str, Vec<Mode>)>, rings: [Vec<usize>; 2], strips: Vec<String>, paint: bool }
impl Zoned {
    fn cooler(name: &str, about: String, place: Place, rings: [Vec<usize>; 2]) -> Zoned { Zoned { name: name.into(), about, group: Group::Cooling, place, surface: Surface::Strips, hub: false, own: None, rings, strips: vec![], paint: true } }
    fn fans(&self) -> bool { self.place == Place::Fans }
    fn keys(&self) -> bool { self.surface == Surface::Keys }
}

/// The cooler's pump ring, the fans, or another device with lights by its number in the settings.
#[derive(Clone, Copy, PartialEq)]
pub enum Place { Ring, Fans, Lamp(usize) }
impl Place {
    fn lamp(self) -> Option<usize> { if let Place::Lamp(i) = self { Some(i) } else { None } }
}

/// Every place with lights this app can set, of the devices connected now.
fn zones(a: &App) -> Vec<Zoned> {
    let mut v = vec![];
    let cooler = a.has_cooler();
    let ring = if cooler { a.lights.as_ref().map_or(24, |l| l.0.iter().sum()) } else { 0 };
    if ring > 0 { v.push(Zoned::cooler("Pump Ring", format!("{} · {ring} LEDs", a.cooler_name), Place::Ring, [vec![ring], vec![]])); }
    if !a.settings.fan_hub.is_empty() {
        if let Some(h) = hub_used(a).map(|i| &a.hubs[i]).filter(|h| h.rings.0 > 0) {
            let (inner, outer) = h.rings;
            let about = format!("{}{}", h.name, if outer > 0 { " · Inner + Outer Rings" } else { "" });
            let rings = [vec![inner; h.fans], if outer > 0 { vec![outer; h.fans] } else { vec![] }];
            v.push(Zoned { hub: true, own: Some(("HUB EFFECTS", h.modes.clone())), ..Zoned::cooler("Fans", about, Place::Fans, rings) });
        }
    } else if let Some((_, f)) = a.lights.as_ref().filter(|l| cooler && !l.1.is_empty()) {
        v.push(Zoned::cooler("Fans", format!("Cooler Fan Header · {} LEDs", f.iter().sum::<usize>()), Place::Fans, [f.clone(), vec![]]));
    }
    for d in &a.rgb {
        let Some(n) = known(a, &d.id) else { continue };
        let Some(i) = glowing(a, n) else { continue };
        let maker = i.name.split(' ').next().unwrap_or("");
        let (name, about, rings, strips) = match d.surface() {
            Surface::Keys => ("Keyboard".to_string(), i.name.clone(), vec![halcyon::keychron::KEYS.len()], vec![]),
            Surface::Bar => (d.short(), i.name.clone(), vec![18], vec!["Light Bar".into()]),
            Surface::Strips if i.leds == 0 => continue,
            Surface::Strips => (i.name[maker.len()..].trim().into(), format!("{maker} · {} LEDs", i.leds), i.strips.iter().map(|s| s.1.min(rgb::DRAWN)).collect(), i.strips.iter().map(|s| s.0.clone()).collect()),
        };
        v.push(Zoned { name, about, group: d.group(), place: Place::Lamp(n), surface: d.surface(), hub: false, own: d.own_effects(), rings: [rings, vec![]], strips, paint: i.paint });
    }
    v.sort_by_key(|z| z.group as u8);
    v
}

/// The lighting of a place, and for fans with two rings that of the outer or the inner one.
fn lighting_of(a: &App, place: Place, outer: bool) -> Light {
    let s = &a.settings;
    match place { Place::Ring => &s.ring_light, Place::Lamp(i) => s.lamp_lighting(i), Place::Fans if outer => s.outer_lighting(), Place::Fans => s.fan_lighting() }.clone()
}

/// Which lighting is being edited: the zone, and for fans with two rings which of them.
#[derive(Clone, Copy, PartialEq)]
pub struct Target { pub place: Place, pub rings: usize }
pub const INNER: usize = 0;
pub const OUTER: usize = 1;
pub const BOTH: usize = 2;

/// Changes the lighting a target stands for, and sends it.
pub fn edit_light(a: &mut App, t: Target, f: impl Fn(&mut Light)) {
    let z = zones(a).into_iter().find(|z| z.place == t.place);
    let s = &mut a.settings;
    let [inner, outer] = z.map(|z| z.rings).unwrap_or_default();
    // A painting keeps a color for each LED it has been made for.
    let change = |l: &mut Light, rings: &[usize]| {
        f(l);
        let total = rings.iter().sum::<usize>();
        if l.mode == Mode::Paint && l.paint.len() != total {
            let mut p = Vec::with_capacity(total);
            for &n in rings { for i in 0..n { p.push(l.painted(p.len(), total, i, n)); } }
            l.paint = p;
        }
    };
    if s.lights_together { change(&mut s.ring_light, &[light::PAINTED]); }
    else if t.place == Place::Ring { change(&mut s.ring_light, &inner); }
    else if let Place::Lamp(i) = t.place { change(&mut s.lamps[i].light, &inner); }
    else if outer.is_empty() { change(&mut s.fan_light, &inner); }
    else {
        let mut o = s.outer_lighting().clone();
        if t.rings != OUTER { change(&mut s.fan_light, &inner); }
        if t.rings != INNER { change(&mut o, &outer); }
        s.outer_light = (o != s.fan_light || o.mode == Mode::Paint).then_some(o);
    }
    a.lights_changed();
}

/// The temperature a light can follow, as last read.
fn temp_now(a: &App, s: TempSource) -> Option<f64> {
    match s { TempSource::Cpu => a.cpu, TempSource::Gpu => a.gpu_now.as_ref().and_then(|g| g.temperature), TempSource::Liquid => a.status.as_ref().map(|s| s.liquid) }
}

/// One light of the preview: its middle, its size, whether it is on the outer ring, and its place in all of them and in its own ring.
/// A key is wider than high; `wide` is half of what it has more.
struct Dot { x: f32, y: f32, r: f32, wide: f32, outer: bool, k: usize, i: usize, n: usize }
impl Dot { fn far(&self, x: f32, y: f32) -> f32 { ((self.x - x).abs() - self.wide).max(0.0).hypot(self.y - y) } }

/// The top of the strips in the preview, how far apart they are, and how far down in each its lights are.
/// Rows without names are close together, as they make one surface.
fn strips_at(z: &Zoned, b: Rc) -> (f32, f32, f32) {
    let n = z.strips.len() as f32;
    let bare = !named(z, b);
    let step = if bare { (b.w / z.rings[0].iter().copied().max().unwrap_or(1).max(12) as f32).min(b.h / n) } else { (b.h / n).min(50.0) };
    (b.y + (b.h - step * n) / 2.0, step, if bare { step / 2.0 } else { step * 0.64 })
}

/// Whether the preview has room for the names of the strips above them.
fn named(z: &Zoned, b: Rc) -> bool { z.strips.iter().any(|s| !s.is_empty()) && b.h / z.strips.len() as f32 >= 44.0 }

/// How wide a key is in the preview.
fn key_size(b: Rc) -> f32 { (b.w / halcyon::keychron::BOARD.0).min(b.h / halcyon::keychron::BOARD.1) }

/// Where the lights of a zone are in the preview. LEDs run clockwise from the top.
fn dots(z: &Zoned, b: Rc) -> Vec<Dot> {
    let mut v = vec![];
    if z.keys() {
        use halcyon::keychron::{BOARD, KEYS};
        let unit = key_size(b);
        let (left, top) = (b.x + (b.w - unit * BOARD.0) / 2.0, b.y + (b.h - unit * BOARD.1) / 2.0);
        for (k, &(x, y, w)) in KEYS.iter().enumerate() {
            v.push(Dot { x: left + (x + w / 2.0) * unit, y: top + (y + 0.5) * unit, r: unit * 0.44, wide: (w - 1.0) / 2.0 * unit, outer: false, k, i: k, n: KEYS.len() });
        }
        return v;
    }
    if !z.strips.is_empty() {
        let (top, apart, down) = strips_at(z, b);
        for (s, &n) in z.rings[0].iter().enumerate() {
            let step = b.w / n.max(12) as f32;
            for i in 0..n {
                v.push(Dot { x: b.x + (i as f32 + 0.5) * step, y: top + s as f32 * apart + down, r: (step * 0.36).min(8.0).min(apart * 0.4), wide: 0.0, outer: false, k: z.rings[0][..s].iter().sum::<usize>() + i, i, n });
            }
        }
        return v;
    }
    let mut ring = |cx: f32, cy: f32, radius: f32, r: f32, outer: bool, k0: usize, n: usize| for i in 0..n {
        let p = (i as f32 / n as f32 * 360.0 - 90.0).to_radians();
        v.push(Dot { x: cx + radius * p.cos(), y: cy + radius * p.sin(), r, wide: 0.0, outer, k: k0 + i, i, n });
    };
    if !z.fans() {
        let n = z.rings[0][0];
        let d = b.w.min(b.h);
        ring(b.x + b.w / 2.0, b.y + b.h / 2.0, d * 0.43, (d * 1.1 / n as f32).min(d * 0.032), false, 0, n);
        return v;
    }
    for (f, (cx, cy, cell)) in fan_places(z, b).into_iter().enumerate() {
        let n = z.rings[0][f];
        let two = !z.rings[1].is_empty();
        ring(cx, cy, cell * if two { 0.23 } else { 0.38 }, cell * if two { 0.036 } else { 0.044 }, false, z.rings[0][..f].iter().sum(), n);
        if two { ring(cx, cy, cell * 0.41, cell * 0.042, true, z.rings[1][..f].iter().sum(), z.rings[1][f]); }
    }
    v
}

/// The middle of each fan in the preview, and the space it has.
fn fan_places(z: &Zoned, b: Rc) -> Vec<(f32, f32, f32)> {
    let n = z.rings[0].len();
    let cols = if b.w > b.h * 1.5 { n.min(6) } else { match n { 1 => 1, 2..=4 => 2, _ => 3 } };
    let rows = n.div_ceil(cols);
    let cell = (b.w / cols as f32).min(b.h / rows as f32);
    let top = b.y + (b.h - rows as f32 * cell) / 2.0;
    (0..n).map(|f| {
        let row = f / cols;
        let here = if row + 1 == rows { n - row * cols } else { cols };
        let left = b.x + (b.w - here as f32 * cell) / 2.0;
        (left + (f % cols) as f32 * cell + cell / 2.0, top + row as f32 * cell + cell / 2.0, cell)
    }).collect()
}

pub fn lighting(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    let mut y = at.y + heading(&mut w.ui, at, "Lighting", if a.settings.lights_together { "A change here goes to every device below." } else { "Pick a device, then an effect. Only effects that device can do are listed." });
    // One of them is there but its lights are not run from here yet.
    let unused: Vec<&str> = a.rgb.iter().filter(|d| !runs(a, d)).map(|d| d.called()).collect();
    if !unused.is_empty() {
        let (last, first) = unused.split_last().unwrap();
        let names = if first.is_empty() { last.to_string() } else { format!("{} and {last}", first.join(", ")) };
        let t = format!("Your {names} can be lit from here too. Turn {} on under Devices.", if first.is_empty() { "it" } else { "them" });
        y += w.ui.note(at.x + 2.0, y - 8.0, at.w - 4.0, &t, MUTED, Align::Left) + 6.0;
    }
    if let Some(d) = a.rgb.iter().find(|d| d.surface() == Surface::Strips && known(a, &d.id).and_then(|n| glowing(a, n)).is_some_and(|i| i.leds == 0)) {
        let t = format!("{} cannot tell how many LEDs it has. Set them under Devices.", d.name);
        y += w.ui.note(at.x + 2.0, y - 8.0, at.w - 4.0, &t, MUTED, Align::Left) + 6.0;
    }
    let zones = zones(a);
    if zones.is_empty() && !a.has_cooler() { return nothing_to_run(a, &mut w.ui, rc(at.x, y, at.w, 0.0), "lights"); }
    let problem = match &a.lights {
        _ if !a.has_cooler() || zones.get(w.light).is_some_and(|z| z.place.lamp().is_some()) => "",
        Some((r, f)) if r.is_empty() && f.is_empty() && a.settings.fan_hub.is_empty() => "The cooler reports no RGB lights.",
        Some((r, _)) if r.is_empty() => "The cooler reports no lights on the pump.",
        Some((_, f)) if f.is_empty() && a.settings.fan_hub.is_empty() => "The cooler reports no RGB fans. Fans connected to the motherboard or another controller cannot be lit from here.",
        _ => "",
    };
    if zones.is_empty() {
        w.ui.card(rc(at.x, y, at.w, 60.0));
        w.ui.note(at.x + 18.0, y + 20.0, at.w - 36.0, problem, WARN, Align::Left);
        return y + 60.0;
    }
    w.light = w.light.min(zones.len() - 1);

    // ---- one look for everything, and the zones ----
    if zones.len() > 1 {
        let u = &mut w.ui;
        let tw = u.c.measure("Same Lighting Everywhere", Font::Normal, None).0 + 24.0;
        let mut on = a.settings.lights_together;
        if u.checkbox(TOGETHER, at.right() - tw, at.y + 34.0, "Same Lighting Everywhere", &mut on).0 {
            a.settings.lights_together = on;
            let m = a.settings.ring_light.mode;
            // An effect only one kind of light can do gives way to the nearest one all can.
            if on && !m.common() { a.settings.ring_light.choose(if m.colors().1 == 0 { Mode::Rainbow } else { Mode::Breathing }); }
            a.lights_changed();
        }
    }
    // The devices, by where they are.
    const LIST: f32 = 264.0;
    const ROW: f32 = 58.0;
    let alone = zones.len() == 1;
    let mut ly = y;
    let mut group = None;
    for (i, z) in zones.iter().enumerate().filter(|_| !alone) {
        let u = &mut w.ui;
        if group != Some(z.group) {
            if group.is_some() { ly += 10.0; }
            group = Some(z.group);
            u.label(rc(at.x + 4.0, ly, LIST, 18.0), z.group.name(), Font::Fine, MUTED, Align::Left);
            ly += 24.0;
        }
        let (id, r) = (WHICH + i as u32, rc(at.x, ly, LIST, ROW));
        if u.press(id, r) { w.light = i; w.slot = 0; w.test_note = ""; }
        if u.draws(r) {
            let lit = u.hover(id, r);
            let k = u.ease_in(EASE_OWN | id as u64, (w.light == i) as u8 as f32, 0.02, r);
            u.c.round(r, 12.0, mix(mix(BORDER, MUTED, lit * 0.4), ACCENT, k), 1.0);
            u.c.round(r.grow(-1.5), 10.5, mix(CARD, 0x16232A, k), 1.0);
            let l = lighting_of(a, z.place, false);
            small_ring(u, r.x + 28.0, r.y + ROW / 2.0, |k| led(&l, k, RING));
            let about = if a.settings.lights_together { z.about.clone() } else { describe(&l) };
            u.c.text(rc(r.x + 52.0, r.y + 9.0, r.w - 62.0, 21.0), &z.name, Font::Bold, TEXT, Align::Left, false);
            u.c.text(rc(r.x + 52.0, r.y + 30.0, r.w - 62.0, 18.0), &about, Font::Fine, MUTED, Align::Left, false);
            u.ring(id, r, 12.0);
        }
        ly += ROW + 8.0;
    }
    let list_end = ly - 8.0;
    let at = if alone { at } else { rc(at.x + LIST + 16.0, at.y, at.w - LIST - 16.0, at.h) };

    let z = &zones[w.light];
    let together = a.settings.lights_together && zones.len() > 1;
    let shared = a.settings.lights_together;
    let two = !z.rings[1].is_empty() && !together;
    if !two { w.rings = BOTH; }
    let t = Target { place: z.place, rings: w.rings };
    let of = |a: &App, outer: bool| lighting_of(a, z.place, outer);
    let l = of(a, two && w.rings == OUTER);

    // ---- what the right side holds, to know its height before it is drawn ----
    // Beside the preview, or below it where there is no room.
    let beside = at.w >= 820.0;
    let left = if beside { 380.0 } else { at.w };
    let (rx, rw) = if beside { (at.x + left + 16.0, at.w - left - 16.0) } else { (at.x, at.w) };
    let (x, iw) = (rx + 18.0, rw - 36.0);
    let mut groups: Vec<(&str, Vec<Mode>)> = vec![("SIMPLE", light::SIMPLE.to_vec())];
    if !together { groups.push(z.own.clone().unwrap_or_else(|| ("MOVING", light::MOVING.to_vec()))); }
    groups.push(("SMART", light::SMART.to_vec()));
    if !z.paint && !together { for g in &mut groups { g.1.retain(|m| *m != Mode::Paint); } }
    groups.retain(|g| !g.1.is_empty());
    let mut places: Vec<(Mode, Rc)> = vec![]; // from the top of the groups
    let mut gy = 0.0;
    let mut heads = vec![];
    for (title, modes) in &groups {
        heads.push((*title, gy));
        gy += 22.0;
        let mut cx = 0.0;
        for &m in modes {
            let tw = w.ui.c.measure(m.name(), Font::Normal, None).0 + 26.0;
            if cx > 0.0 && cx + tw > iw { cx = 0.0; gy += 38.0; }
            places.push((m, rc(cx, gy, tw, 32.0)));
            cx += tw + 6.0;
        }
        gy += 46.0;
    }
    let (least, most) = l.mode.colors();
    let uses = most > 0;
    let warm = l.mode == Mode::Temperature;
    let lit = !matches!(l.mode, Mode::Unchanged | Mode::Off | Mode::External);
    let pal_w = SWATCHES.len() as f32 * 32.0 + 96.0;
    let slots_w = l.shown().max(least) as f32 * 46.0 + (l.shown() < most) as u8 as f32 * 46.0 + 8.0;
    let wrap = uses && slots_w + pal_w > iw;
    let ph = if problem.is_empty() { 0.0 } else { w.ui.c.measure(problem, Font::Normal, Some(iw)).1 + 12.0 };
    let rh = 18.0 + two as u8 as f32 * 48.0 + gy + lit as u8 as f32 * 12.0 + uses as u8 as f32 * (78.0 + wrap as u8 as f32 * 42.0) + (l.mode == Mode::Paint) as u8 as f32 * 46.0 + warm as u8 as f32 * 124.0 + lit as u8 as f32 * 128.0 + ph + 6.0;
    let (side, tall) = if beside { (left - 80.0, left - 80.0) } else { (left - 60.0, 160.0) };
    let drawn = "Moving effects on the cooler are drawn by the app, so it has to be running.".to_string();
    let note = if !w.test_note.is_empty() { w.test_note }
        else if l.mode == Mode::Paint && z.keys() { "Pick a color, then click or drag over the keys. The keyboard cannot turn off single keys, so an empty key is white." }
        else if l.mode == Mode::Paint { "Pick a color, then click or drag over the LEDs to paint them. Right-click turns one off." }
        else if warm { "Blue when cool, red when hot. Updates about every second." }
        else if z.hub { "A sketch of one fan group; all groups look the same. Hub effects run on the hub itself, so they stay smooth." }
        else if l.mode == Mode::Unchanged { "The lights stay as they are until you choose an effect." }
        else if z.keys() { "A sketch of the effect. The keyboard runs most effects itself and forgets them when unplugged; the app then sets them again." }
        else if l.mode == Mode::External { "The card follows whatever is connected to its RGB input, such as a cable from the motherboard's RGB header. Without one it may stay dark." }
        else if z.surface == Surface::Bar { "A sketch of the effect. The card has one color for all its lights. It runs Rainbow and Spectrum Cycle itself, at its own brightness; Breathing and Fade take a step a second." }
        else if z.place.lamp().is_some() { "A sketch of the effect. The app draws it, so it has to be running." }
        else { &drawn };
    let nw = if beside { left - 32.0 } else { left - 32.0 - 166.0 };
    let nh = w.ui.c.measure(note, Font::Fine, Some(nw)).1;
    // The height of the preview's card and of the one with the effects.
    let (ph_card, h) = if beside { let h = rh.max(50.0 + side + 18.0 + nh + 14.0 + 38.0 + 16.0); (h, h) } else { (48.0 + tall + 14.0 + nh.max(38.0) + 16.0, rh) };

    // ---- the preview ----
    let card = rc(at.x, y, left, ph_card);
    let picture = rc(at.x + (left - side) / 2.0, y + 48.0, side, tall);
    {
        let u = &mut w.ui;
        u.card(card);
        u.label(rc(at.x + 16.0, y + 14.0, 100.0, 20.0), "Preview", Font::Normal, MUTED, Align::Left);
        u.label(rc(at.x + 116.0, y + 14.0, left - 132.0, 20.0), &z.name, Font::Normal, MUTED, Align::Right);
        let all = dots(z, picture);
        let paint = l.mode == Mode::Paint;
        if paint { u.grab(LEDS, picture.grow(10.0), Cursor::Hand); }
        let stroke = paint && u.active == LEDS && matches!(u.ev, Ev::Down | Ev::Double | Ev::Move);
        let erase = paint && u.ev == Ev::Right && u.over(picture.grow(10.0));
        if stroke || erase {
            let (mx, my) = u.mouse;
            let far = |d: &Dot| d.far(mx, my);
            if let Some(d) = all.iter().min_by(|a, b| far(a).total_cmp(&far(b))).filter(|d| far(d) < d.r * 2.2 && (w.rings == BOTH || d.outer == (w.rings == OUTER))) {
                let c = if erase { 0 } else { l.color_at(w.slot) };
                // Both rings have paintings of their own; one look for everything is one ring of 24.
                let t = Target { rings: if !two { BOTH } else if d.outer { OUTER } else { INNER }, ..t };
                if of(a, d.outer).painted(d.k, z.rings[d.outer as usize].iter().sum(), d.i, d.n) != c {
                    edit_light(a, t, |l| if shared {
                        l.paint.resize(light::PAINTED, 0);
                        let p = light::PAINTED;
                        for k in d.i * p / d.n..((d.i + 1) * p / d.n).max(d.i * p / d.n + 1).min(p) { l.paint[k] = c; }
                    } else if let Some(v) = l.paint.get_mut(d.k) { *v = c; });
                    u.used = true;
                }
            }
        }
        w.light_at = picture.grow(14.0);
        if u.draws(w.light_at) {
            let (cx, cy) = (picture.x + side / 2.0, picture.y + tall / 2.0);
            if z.keys() {
                let b = halcyon::keychron::BOARD;
                let unit = key_size(picture);
                u.c.round(rc(cx - unit * b.0 / 2.0, cy - unit * b.1 / 2.0, unit * b.0, unit * b.1).grow(7.0), 9.0, 0x111418, 1.0);
            } else if !z.strips.is_empty() {
                let (top, apart, _) = strips_at(z, picture);
                for (i, t) in z.strips.iter().enumerate().filter(|_| named(z, picture)) { u.c.text(rc(picture.x, top + i as f32 * apart, side, 18.0), t, Font::Fine, MUTED, Align::Left, false); }
            } else if !z.fans() {
                u.c.disc(cx, cy, tall * 0.3, 0x1F242B);
                u.c.disc(cx, cy, tall * 0.3 - 8.0, 0x090B0D);
                if a.cooler.screen.is_some() { u.c.text(rc(cx - 40.0, cy - 10.0, 80.0, 20.0), "Screen", Font::Fine, DIM, Align::Center, false); }
            } else {
                for (fx, fy, cell) in fan_places(z, picture) { u.c.disc(fx, fy, cell * 0.47, 0x111418); u.c.disc(fx, fy, cell * 0.1, 0x1F242B); }
            }
            let seconds = w.light_start.elapsed().as_secs_f64();
            let pictures = [0, 1].map(|o| {
                let l = of(a, o == 1);
                if matches!(l.mode, Mode::Unchanged | Mode::External) { vec![0x2F3640; z.rings[o].iter().sum()] }
                else {
                    let l = Light { brightness: 35 + l.brightness * 65 / 100, ..l.clone() };
                    let temp = temp_now(a, l.source);
                    if l.mode == Mode::Paint && !z.paint { vec![l.color_at(0); z.rings[o].iter().sum()] }
                    else if z.keys() { l.keys(&halcyon::keychron::middles(), seconds, temp).into_iter().map(|c| if c == 0 && l.mode == Mode::Paint { 0xFFFFFF } else { c }).collect() }
                    else { l.picture(&z.rings[o], seconds, temp) }
                }
            });
            for d in &all {
                let c = pictures[d.outer as usize][d.k];
                let level = [16, 8, 0].iter().map(|s| c >> s & 255).max().unwrap_or(0) as f32 / 110.0;
                if z.keys() { u.c.round(rc(d.x - d.r - d.wide, d.y - d.r, 2.0 * (d.r + d.wide), 2.0 * d.r), d.r * 0.4, mix(UNLIT, c, level), 1.0); continue; }
                if level > 0.5 { u.c.round(rc(d.x - d.r * 1.9, d.y - d.r * 1.9, d.r * 3.8, d.r * 3.8), d.r * 1.9, c, 0.2); }
                u.c.disc(d.x, d.y, d.r, mix(UNLIT, c, level));
            }
            // The preview moves by itself, a few times a second, while it is on the screen.
            if of(a, false).animated() || of(a, true).animated() { unsafe { SetTimer(w.hwnd, LIGHTS_FRAME, 100, 0) }; }
        }
        let bottom = card.bottom() - 16.0;
        let (note_at, button) = if beside { (rc(at.x + 16.0, bottom - 38.0 - 14.0 - nh, nw, nh + 1.0), rc(at.x + 16.0, bottom - 38.0, nw, 38.0)) }
            else { (rc(at.x + 16.0, bottom - nh.max(38.0) / 2.0 - nh / 2.0, nw, nh + 1.0), rc(card.right() - 166.0, bottom - nh.max(38.0) / 2.0 - 19.0, 150.0, 38.0)) };
        if u.draws(note_at) { u.c.text(note_at, note, Font::Fine, MUTED, if beside { Align::Center } else { Align::Left }, true); }
        if u.quiet_button(TEST, button, "Test Lights") {
            let s = &a.settings;
            let extra = z.place.lamp();
            let none = if extra.is_some() { l.mode == Mode::Unchanged } else { s.ring_light.mode == Mode::Unchanged && s.fan_lighting().mode == Mode::Unchanged };
            w.test_note = if none { "Choose an effect first. The app only changes lights you have set." }
                else if z.keys() { "For 30 seconds the whole keyboard is white." }
                else if z.surface == Surface::Bar { "For 30 seconds the graphics card is white." }
                else if extra.is_some() { "For 30 seconds all its lights are white." }
                else if !s.fan_hub.is_empty() { "For 30 seconds the pump ring shows four equal quarters: red, green, blue, white. The hub's fans are left alone." }
                else { "For 30 seconds the pump ring shows four equal quarters: red, green, blue, white. Fans are red, green and blue, each with one white light." };
            if !none { match extra { Some(i) => a.test_glow(i), None => a.worker.test_lights() } }
        }
    }

    // ---- the effects and their settings ----
    if !beside { y = card.bottom() + 14.0; }
    let mut ry = y + 18.0;
    let u = &mut w.ui;
    u.card(rc(rx, y, rw, h));
    if two {
        u.label(rc(x, ry, 50.0, 34.0), "Rings", Font::Normal, MUTED, Align::Left);
        if let Some(i) = u.segments(RINGS, x + 50.0, ry, &["Inner", "Outer", "Both"], Some(w.rings)).0 { w.rings = i; w.slot = 0; }
        ry += 48.0;
    }
    for (t, gy) in heads { u.label(rc(x, ry + gy, iw, 16.0), t, Font::Small, DIM, Align::Left); }
    for (m, r) in places {
        let id = EFFECT + light::MODES.iter().position(|v| v.0 == m).unwrap_or(0) as u32;
        if u.chip(id, rc(x + r.x, ry + r.y, r.w, r.h), m.name(), l.mode == m, 8.0, None) && l.mode != m {
            edit_light(a, t, |l| l.choose(m));
            (w.slot, w.test_note) = (0, "");
        }
    }
    ry += gy;
    if lit { if u.draws(rc(x, ry, iw, 1.0)) { u.c.fill(rc(x, ry, iw, 1.0), 0x23272E); } ry += 12.0; }
    if uses {
        let n = l.shown().max(least);
        w.slot = w.slot.min(n - 1);
        let label = if l.mode == Mode::Paint { "Colors to Paint With".into() } else if least == most { format!("Colors ({most})") } else { format!("Colors (up to {most})") };
        small_label(u, x, ry, iw, &format!("{label}{}", if l.removable() { ", right-click one to remove it" } else { "" }));
        let mut cx = x;
        for i in 0..n {
            let (id, r) = (COLOR + i as u32, rc(cx, ry + 22.0, 38.0, 38.0));
            if u.press(id, r) { w.slot = i; }
            let remove = (u.ev == Ev::Right && u.over(r)) || (u.focus == id && u.key() == Some(VK_DELETE));
            if remove && l.removable() { edit_light(a, t, |l| if l.removable() && i < l.colors.len() { l.colors.remove(i); }); u.used = true; }
            swatch(u, id, r, l.color_at(i), w.slot == i);
            cx += 46.0;
        }
        if n < most {
            if u.quiet_button(ADD_COLOR, rc(cx, ry + 22.0, 38.0, 38.0), "+") {
                edit_light(a, t, |l| { let c = SWATCHES.iter().map(|s| s.1).find(|c| !l.colors.contains(c)).unwrap_or(light::DEFAULT_COLOR); l.colors.push(c); });
                w.slot = n;
            }
            cx += 46.0;
        }
        if wrap { cx = x; ry += 42.0; } else { cx += 8.0; }
        let now = l.color_at(w.slot);
        let slot = w.slot;
        let put = |l: &mut Light, c: u32| { while l.colors.len() <= slot { l.colors.push(light::DEFAULT_COLOR); } l.colors[slot] = c; };
        for (i, (_, color)) in SWATCHES.into_iter().enumerate() {
            let (id, r) = (SWATCH + i as u32, rc(cx, ry + 28.0, 26.0, 26.0));
            if u.press(id, r) && now != color { edit_light(a, t, |l| put(l, color)); }
            if u.draws(r) {
                let lit = u.hover(id, r);
                u.c.disc(r.x + 13.0, r.y + 13.0, 12.0 + lit, color);
                if now == color { u.c.outline(r.grow(2.0), 15.0, 1.5, TEXT, 1.0); }
                u.ring(id, r, 13.0);
            }
            cx += 32.0;
        }
        if u.quiet_button(CUSTOM, rc(cx + 4.0, ry + 25.0, 86.0, 32.0), "Custom\u{2026}") { *act = Act::Color { target: t, index: slot, color: now }; }
        ry += 78.0;
        if l.mode == Mode::Paint {
            if u.quiet_button(FILL_ALL, rc(x, ry - 4.0, 90.0, 34.0), "Fill All") { edit_light(a, t, |l| { let n = l.paint.len().max(1); l.paint = vec![now; n]; }); }
            if u.quiet_button(CLEAR_ALL, rc(x + 98.0, ry - 4.0, 90.0, 34.0), "Clear All") { edit_light(a, t, |l| l.paint.fill(0)); }
            ry += 46.0;
        }
    }
    if warm {
        const FROM: [TempSource; 3] = [TempSource::Cpu, TempSource::Gpu, TempSource::Liquid];
        u.label(rc(x, ry, 100.0, 34.0), "Color Follows", Font::Normal, MUTED, Align::Left);
        if let Some(i) = u.segments(HEAT_FROM, x + 102.0, ry, &["CPU", "GPU", "Liquid"], FROM.iter().position(|s| *s == l.source)).0 { edit_light(a, t, |l| l.source = FROM[i]); }
        let bar = rc(x, ry + 46.0, iw, 14.0);
        if u.draws(rc(x, ry + 46.0, iw, 70.0)) {
            let (lo, hi) = (light::HEAT[0].0, light::HEAT[4].0);
            u.c.round(rc(bar.x, bar.y, 14.0, 14.0), 7.0, light::heat(lo), 1.0);
            u.c.round(rc(bar.right() - 14.0, bar.y, 14.0, 14.0), 7.0, light::heat(hi), 1.0);
            let (n, span) = (96, bar.w - 14.0);
            for k in 0..n { let s = k as f32 / n as f32; u.c.fill(rc(bar.x + 7.0 + span * s, bar.y, span / n as f32 + 0.6, 14.0), light::heat(lo + (hi - lo) * s as f64)); }
            for (k, (d, _)) in light::HEAT.iter().enumerate() {
                let t = format!("{:.0}°", degrees(*d));
                let tw = u.c.measure(&t, Font::Small, None).0;
                u.c.text(rc(x + (iw - tw) * k as f32 / 4.0, ry + 63.0, tw + 2.0, 16.0), &t, Font::Small, DIM, Align::Left, false);
            }
            let text = match temp_now(a, l.source) {
                Some(v) => {
                    u.c.disc(x + 7.0, ry + 100.0, 7.0, light::heat(v));
                    format!("Now {:.0}°, so the lights are this color.", degrees(v))
                }
                None => { u.c.disc(x + 7.0, ry + 100.0, 7.0, 0x8A939D); "No reading yet, so the lights are gray.".into() }
            };
            u.c.text(rc(x + 22.0, ry + 90.0, iw - 22.0, 20.0), &text, Font::Normal, 0xC9CFD5, Align::Left, false);
        }
        ry += 124.0;
    }
    if lit {
        let half = (iw - 14.0) / 2.0;
        let (moves, directed) = (l.animated(), l.mode.directed() && z.surface == Surface::Strips);
        small_label(u, x, ry, half, "Speed");
        small_label(u, x + half + 14.0, ry, half, "Direction");
        u.disabled = !moves;
        let r = rc(x, ry + 20.0, half, 34.0);
        if let Some(i) = u.segments_in(PACE, r, &["1", "2", "3", "4", "5"], light::PACES.iter().position(|p| *p == l.pace).filter(|_| moves)) { edit_light(a, t, |l| l.pace = light::PACES[i]); }
        if !moves && u.draws(r) { u.c.round(r, 9.0, CARD, 0.6); }
        u.disabled = !directed;
        let r = rc(x + half + 14.0, ry + 20.0, half, 34.0);
        if let Some(i) = u.segments_in(DIRECTION, r, &["Left", "Right"], directed.then_some(!l.left as usize)) { edit_light(a, t, |l| l.left = i == 0); }
        if !directed && u.draws(r) { u.c.round(r, 9.0, CARD, 0.6); }
        u.disabled = false;
        ry += 68.0;
        small_label(u, x, ry, 100.0, "Brightness");
        u.label(rc(x + iw - 60.0, ry, 60.0, 16.0), &format!("{}%", l.brightness), Font::Fine, TEXT, Align::Right);
        let mut b = l.brightness;
        if u.slider(LEVEL, rc(x, ry + 18.0, iw, 32.0), 5, 100, 10, &mut b) { edit_light(a, t, |l| l.brightness = b); }
        ry += 60.0;
    }
    if ph > 0.0 { u.note(x, ry, iw, problem, WARN, Align::Left); }
    (y + h).max(list_end)
}

fn swatch(u: &mut Ui, id: u32, r: Rc, color: u32, on: bool) {
    if !u.draws(r) { return; }
    if on { u.c.round(r, 10.0, TEXT, 1.0); u.c.round(r.grow(-2.0), 8.0, CARD, 1.0); } else if u.hot == id { u.c.round(r, 10.0, 0x3A424C, 1.0); }
    u.c.round(r.grow(-3.0), 7.0, color, 1.0);
    u.ring(id, r, 10.0);
}

// ---- Audio ------------------------------------------------------------------------

/// Switching the sound to a headset when it turns on.
pub fn audio(a: &mut App, w: &mut Win, at: Rc) -> f32 {
    const ROW: f32 = 62.0;
    let mut y = at.y + heading(&mut w.ui, at, "Audio", "Send the sound to your headset when it turns on.");
    let old = w.old_switch;
    let u = &mut w.ui;
    let cw = at.w.min(640.0);
    let (x, iw) = (at.x + 18.0, cw - 36.0);
    let (on, s) = (a.settings.audio.on, a.sound.clone());
    let (state, dot) = match (on, s.receiver, s.on) {
        (false, ..) => ("Not in Use", IDLE_DOT),
        (_, false, _) => ("Receiver Not Found", IDLE_DOT),
        (_, _, Some(true)) => ("Headset On", ACCENT),
        (_, _, Some(false)) => ("Headset Off", IDLE_DOT),
        _ => ("Waiting for an Answer", IDLE_DOT),
    };
    let line = match (&s.output, on) {
        (Some(o), _) => format!("Sound goes to {o}"),
        (None, false) => "The sound does not follow the headset yet".into(),
        (None, true) if !s.receiver => "Plug in the headset's USB receiver".into(),
        _ => "Windows has no sound device".into(),
    };
    let card = rc(at.x, y, cw, 74.0);
    u.card(card);
    u.label(rc(x, y + 14.0, iw - 190.0, 22.0), &a.headset_name, Font::Heading, TEXT, Align::Left);
    u.label(rc(x, y + 40.0, iw, 18.0), &line, Font::Fine, MUTED, Align::Left);
    let sw = u.c.measure(state, Font::Fine, None).0 + 2.0;
    u.label(rc(x + iw - sw, y + 14.0, sw, 22.0), state, Font::Fine, MUTED, Align::Left);
    if u.draws(rc(x + iw - sw - 16.0, y + 14.0, 10.0, 22.0)) { u.c.disc(x + iw - sw - 11.0, y + 25.5, 3.5, dot); }
    y = card.bottom() + 16.0;

    let card = rc(at.x, y, cw, 4.0 + 3.0 * ROW);
    u.card(card);
    y += 2.0;
    let mut o = a.settings.audio;
    let rows = [(SOUND_ON, "Switch When the Headset Turns On", "Makes it the default device for sound, media and calls", &mut o.on),
        (SOUND_BACK, "Switch Back When It Turns Off", "Goes back to the device that was used before", &mut o.back),
        (SOUND_MIC, "Switch the Microphone Too", "Leave this off if you use a separate microphone", &mut o.microphone)];
    for (i, (id, name, about, value)) in rows.into_iter().enumerate() {
        if i > 0 && u.draws(rc(x, y, iw, 1.0)) { u.c.fill(rc(x, y, iw, 1.0), 0x20242B); }
        u.setting(id, rc(x, y, iw, ROW), name, about, value);
        y += ROW;
    }
    y = card.bottom() + 16.0;
    if u.quiet_button(SOUND_NOW, rc(at.x, y, 190.0, 38.0), "Use the Headset Now") { a.tell_audio(halcyon::audio::Order::UseHeadset); }
    y += 38.0;
    if o != a.settings.audio { a.settings.audio = o; a.audio_changed(); }
    let mut notes = vec![];
    if old { notes.push("Barracuda Switch is still running and does the same job. Exit it from its tray icon, and turn off its Start with Windows option.".to_string()); }
    notes.extend(s.problem);
    for n in notes { y += 14.0; y += u.note(at.x + 2.0, y, cw - 4.0, &n, WARN, Align::Left); }
    y + 14.0 + u.note(at.x + 2.0, y + 14.0, cw - 4.0, "Works while Halcyon Control runs, also in the tray. If the headset is not noticed, close Razer Synapse.", MUTED, Align::Left)
}

// ---- Settings ---------------------------------------------------------------------

pub fn settings(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    let y = at.y + heading(&mut w.ui, at, "Settings", "App options. Your devices have a page of their own.");
    let two = at.w >= 700.0;
    let cw = if two { (at.w - 20.0) / 2.0 } else { at.w };
    let mut left = general_card(a, w, act, rc(at.x, y, cw, 0.0)) + 16.0;
    let (rx, ry) = if two { (at.x + cw + 20.0, y) } else { (at.x, left) };
    let mut right = ry;
    if has(a, Page::Screen) { right = schedule_card(a, w, act, rc(rx, right, cw, 0.0)) + 16.0; }
    right = apps_card(a, w, act, rc(rx, right, cw, 0.0)) + 16.0;
    left = left.max(right);
    let mut y = left;
    let bw = 190.0;
    if w.ui.quiet_button(REPORT, rc(at.x, y, bw, 38.0), w.report_label) { *act = Act::CopyReport; }
    if w.ui.quiet_button(QUIT, rc(at.x + bw + 10.0, y, 180.0, 38.0), "Quit Halcyon Control") { *act = Act::Quit; }
    w.ui.label(rc(at.x + bw + 206.0, y, 200.0, 38.0), &format!("Version {}", halcyon::VERSION), Font::Fine, DIM, Align::Left);
    y += 38.0;
    y
}

/// How the app itself behaves.
fn general_card(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    const ROW: f32 = 62.0;
    let (x, iw) = (at.x + 18.0, at.w - 36.0);
    let card = rc(at.x, at.y, at.w, 4.0 + 6.0 * ROW + 58.0);
    let u = &mut w.ui;
    u.card(card);
    let mut y = at.y + 2.0;
    let line = |u: &mut Ui, y: f32| if u.draws(rc(x, y, iw, 1.0)) { u.c.fill(rc(x, y, iw, 1.0), 0x20242B) };
    let mut on = w.autostart;
    if u.setting(AUTOSTART, rc(x, y, iw, ROW), "Start With Windows", "Opens in the tray when you sign in", &mut on) && !a.demo {
        autostart::set(&a.exe, on);
        w.autostart = autostart::is_on(&a.exe); // shows the truth if Windows refused
    }
    y += ROW;
    line(u, y);
    if u.setting(KEEP, rc(x, y, iw, ROW), "Close to Tray", "The window closes, cooling keeps running", &mut a.settings.keep_running) { a.save_soon(); }
    y += ROW;
    line(u, y);
    let about = if a.demo || halcyon::handoff::available() { "Your devices run from startup, also with the app closed" } else { "Needs the service: run the setup again and check its service option" };
    if u.setting(SERVICE, rc(x, y, iw, ROW), "Run as a Service", about, &mut a.settings.service) {
        a.save_soon();
        if !a.demo { halcyon::handoff::tell_owner(halcyon::util::folder(), a.settings.service); }
    }
    y += ROW;
    line(u, y);
    let about = if a.settings.show_tray { "Click it for temperatures, profiles and presets" } else { "Hidden. Start Halcyon Control again to open this window" };
    if u.setting(TRAY, rc(x, y, iw, ROW), "Show Tray Icon", about, &mut a.settings.show_tray) { a.save_soon(); *act = Act::Tray; }
    y += ROW;
    line(u, y);
    if u.setting(UPDATES, rc(x, y, iw, ROW), "Check for Updates Daily", "Only asks, never installs by itself", &mut a.settings.check_updates) { a.save_soon(); if !a.settings.check_updates { a.update = None; } }
    y += ROW;
    line(u, y);
    if u.setting(LOG, rc(x, y, iw, ROW), "Keep a Diagnostic Log", "For bug reports. Turning it off deletes the log", &mut a.settings.log) {
        a.save_soon();
        halcyon::util::LOGGING.store(a.settings.log, std::sync::atomic::Ordering::Relaxed);
        if a.settings.log { halcyon::util::log("Diagnostic log turned on"); } else { let _ = std::fs::remove_file(halcyon::util::log_path()); }
    }
    y += ROW;
    line(u, y);
    u.label(rc(x, y, 200.0, 58.0), "Temperature Unit", Font::Medium, TEXT, Align::Left);
    if let Some(i) = u.segments_in(UNIT, rc(x + iw - 102.0, y + 12.0, 102.0, 34.0), &["°C", "°F"], Some(a.settings.fahrenheit as usize)) {
        a.settings.fahrenheit = i == 1;
        halcyon::util::FAHRENHEIT.store(i == 1, std::sync::atomic::Ordering::Relaxed);
        a.save_soon();
    }
    card.bottom()
}

/// The cooler's screen at night and while nobody uses the PC.
fn schedule_card(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    let (x, iw) = (at.x + 18.0, at.w - 36.0);
    let night = a.settings.night;
    let rows = if night.mode == NightMode::Never { 2.0 } else { 3.0 };
    let card = rc(at.x, at.y, at.w, 14.0 + 46.0 + rows * 44.0 + 8.0);
    let u = &mut w.ui;
    u.card(card);
    let mut y = at.y + 14.0;
    u.label(rc(x, y, iw, 20.0), "Night Screen Schedule", Font::Medium, TEXT, Align::Left);
    u.label(rc(x, y + 20.0, iw, 18.0), "Dims or turns off the screen at night, or while the PC is not used", Font::Fine, MUTED, Align::Left);
    y += 46.0;
    let label = |u: &mut Ui, y: f32, t: &str| u.label(rc(x, y, 84.0, 34.0), t, Font::Normal, MUTED, Align::Left);
    label(u, y, "At Night");
    let modes = [NightMode::Never, NightMode::Dim, NightMode::Off];
    let wide = (iw - 84.0).min(300.0);
    if let Some(i) = u.segments_in(NIGHT, rc(x + iw - wide, y, wide, 34.0), &["Stay On", "Dim", "Turn Off"], modes.iter().position(|m| *m == night.mode)) {
        a.settings.night.mode = modes[i];
        a.schedule_changed();
    }
    y += 44.0;
    if night.mode != NightMode::Never {
        label(u, y, "From");
        let one = (wide - 32.0) / 2.0;
        for (i, (id, hour)) in [(FROM, night.from), (TO, night.to)].into_iter().enumerate() {
            let r = rc(x + iw - wide + i as f32 * (one + 32.0), y, one, 34.0);
            if u.drop_down(id, r, &format!("{hour:02}:00")) { *act = Act::HourMenu(i == 0, u.c.to_px(r)); }
        }
        u.label(rc(x + iw - wide + one, y, 32.0, 34.0), "to", Font::Normal, MUTED, Align::Center);
        y += 44.0;
    }
    label(u, y, "When Idle");
    const IDLE_MINUTES: [u32; 3] = [0, 10, 30];
    if let Some(i) = u.segments_in(IDLE, rc(x + iw - wide, y, wide, 34.0), &["Stay On", "Off in 10 Min", "Off in 30 Min"], IDLE_MINUTES.iter().position(|m| *m == a.settings.idle_off)) {
        a.settings.idle_off = IDLE_MINUTES[i];
        a.schedule_changed();
    }
    card.bottom()
}

/// The apps that switch to a profile or a picture.
fn apps_card(a: &mut App, w: &mut Win, act: &mut Act, at: Rc) -> f32 {
    let (x, iw) = (at.x + 18.0, at.w - 36.0);
    let s = &a.settings;
    let note = match &a.auto {
        Some(au) => format!("{} is running now", au.app()),
        None => "Another profile or picture while it runs".into(),
    };
    let card = rc(at.x, at.y, at.w, 66.0);
    let u = &mut w.ui;
    u.card(card);
    let d = rc(x + iw - 130.0, at.y + 16.0, 130.0, 34.0);
    u.label(rc(x, at.y + 13.0, iw - 140.0, 20.0), "Switch With Apps", Font::Medium, TEXT, Align::Left);
    u.label(rc(x, at.y + 34.0, iw - 140.0, 18.0), &note, Font::Fine, MUTED, Align::Left);
    let rules = match s.rules.len() { 0 => "None".to_string(), 1 => s.rules[0].app.clone(), n => format!("{n} Apps") };
    if u.drop_down(RULES, d, &rules) && !a.picking { *act = Act::RulesMenu(u.c.to_px(d)); }
    w.rules_at = u.c.to_px(d);
    card.bottom()
}

// ---- Devices ----------------------------------------------------------------------

/// Every device connected, with what it can do and its own options. A new one is turned on here.
pub fn devices_page(a: &mut App, w: &mut Win, at: Rc) -> f32 {
    let mut y = at.y + heading(&mut w.ui, at, "Devices", "A new device is left alone until you turn it on here.");
    let found = devices(a);
    if found.is_empty() {
        let t = "Nothing is connected that this app has a driver for. A device appears here when it is plugged in. If one is missing, the diagnostic report in Settings lists every mouse, keyboard and other USB device by its number.";
        let h = w.ui.c.measure(t, Font::Normal, Some(at.w - 36.0)).1 + 36.0;
        w.ui.card(rc(at.x, y, at.w, h));
        w.ui.note(at.x + 18.0, y + 18.0, at.w - 36.0, t, MUTED, Align::Left);
        return y + h;
    }
    const GAP: f32 = 10.0;
    let cols = if at.w >= 640.0 { 2 } else { 1 };
    let cw = (at.w - GAP * (cols - 1) as f32) / cols as f32;
    let mut i = 0;
    while i < found.len() {
        let group = found[i].group;
        let n = found[i..].iter().take_while(|d| d.group == group).count();
        let folded = group_heading(a, &mut w.ui, rc(at.x, y, at.w, 32.0), &found[i..i + n]);
        y += 34.0;
        if !folded {
            // Each goes below the shorter column.
            let mut ends = [y; 2];
            for (k, d) in found[i..i + n].iter().enumerate() {
                let c = if cols == 2 && ends[1] < ends[0] { 1 } else { 0 };
                ends[c] = device_card(a, w, rc(at.x + c as f32 * (cw + GAP), ends[c], cw, 0.0), d, i + k) + GAP;
            }
            y = ends[0].max(ends[1]);
        }
        y += 4.0;
        i += n;
    }
    y - GAP
}

/// The name of a group. A click folds its devices away; the number stays, and turns red if one of them has a problem.
fn group_heading(a: &mut App, u: &mut Ui, r: Rc, of: &[Device]) -> bool {
    let group = of[0].group;
    let (id, bit) = (FOLD + group as u32, 1 << group as u32);
    if u.press(id, r) { a.settings.folded ^= bit; a.save_soon(); }
    let folded = a.settings.folded & bit != 0;
    if u.draws(r) {
        let lit = u.hover(id, r);
        if lit > 0.0 { u.c.round(r, 8.0, 0x171B20, lit); }
        let color = mix(SOFT, TEXT, lit);
        let (cx, cy) = (r.x + 13.0, r.y + 16.0);
        let tip = if folded { [(cx - 2.0, cy - 4.0), (cx + 2.0, cy), (cx - 2.0, cy + 4.0)] } else { [(cx - 4.0, cy - 2.0), (cx, cy + 2.0), (cx + 4.0, cy - 2.0)] };
        u.c.line(tip[0], tip[1], 1.5, color);
        u.c.line(tip[1], tip[2], 1.5, color);
        u.c.text(rc(r.x + 28.0, r.y, r.w - 80.0, r.h), group.name(), Font::Medium, color, Align::Left, false);
        u.c.text(rc(r.right() - 52.0, r.y, 40.0, r.h), &of.len().to_string(), Font::Normal, if of.iter().any(|d| d.problem) { BAD } else { MUTED }, Align::Right, false);
        u.ring(id, r, 8.0);
    }
    folded
}

/// One device. Returns the card's lower end.
fn device_card(a: &mut App, w: &mut Win, at: Rc, d: &Device, place: usize) -> f32 {
    let (x, y, iw) = (at.x + 18.0, at.y, at.w - 36.0);
    let u = &mut w.ui;
    let new = is_new(a, d);
    // A device with lights: its number in the settings, whether its lights are run from here, and the channels somebody has to count.
    let one = if let Kind::Lamp(i) = d.kind { a.rgb.get(i).cloned() } else { None };
    let n = one.as_ref().and_then(|o| known(a, &o.id));
    let on = n.is_some_and(|n| a.settings.lamps[n].on);
    let info = n.and_then(|n| glowing(a, n)).filter(|_| on);
    let still = info.is_some_and(|i| i.still);
    let mut counted: Vec<(String, usize)> = info.map_or(vec![], |i| i.counted.iter().take(COUNTED as usize).map(|c| (c.name.clone(), c.most)).collect());
    if on { counted.extend((0..one.as_ref().map_or(0, |o| o.counted())).map(|c| (format!("Channel {}", c + 1), halcyon::rgb::corsair::MOST))); }
    let channels = counted.len();
    let sleeps = on && one.as_ref().is_some_and(|o| o.sleeps());
    // The cooler that was turned on here, or could be.
    let offer = match d.kind { Kind::Offer(i) => Some(i), Kind::Cooler => a.offer_used(), _ => None };
    let option = offer.is_some() || !matches!(d.kind, Kind::Cooler | Kind::Panel);
    let about = match d.kind {
        Kind::Cooler | Kind::Offer(_) if offer.is_some() => {
            let o = &a.offers[offer.unwrap()];
            let screen = if o.about.name.contains("Kraken") && !o.about.name.contains(" X") { " Its screen stays as it is." } else { "" };
            let keeps = if o.about.keeps { "" } else { " While neither this app nor its service runs, it follows the curves iCUE stored in it." };
            if d.kind == Kind::Cooler { format!("Please report how it goes, with the diagnostic report.{screen}{keeps}") }
            else { format!("The pump and the fans follow the curves on the Cooling page. Close {} first.{}{screen}{keeps}", o.rival, if a.link == Link::Connected { format!(" It takes the place of the {}, as this app runs one cooler.", a.cooler_name) } else { String::new() }) }
        }
        Kind::Hub(i) => {
            let h = &a.hubs[i];
            let what = if h.rings.0 > 0 { "the fan curve and the fans' lighting" } else { "the fan curve" };
            if a.settings.fan_hub == h.id { format!("The fans on this hub follow {what} while this app runs. Close {} first.", h.rival) }
            else if a.has_cooler() { format!("The hub can follow {what} in place of the cooler's fan header. The pump stays on the cooler. Close {} first.", h.rival) }
            else { format!("The hub can follow {what}. Close {} first.", h.rival) }
        }
        Kind::Panel if d.connected => "Screen only. The motherboard runs its pump, fans and lights.".into(),
        Kind::Lamp(_) => one.as_ref().map_or(String::new(), |o| {
            let mut t = o.advice(on);
            if o.counted() == 0 && channels > 0 { t.push_str(" It cannot tell how many LEDs are connected, so set them here; the arrow keys change a number by one."); }
            if still { t.push_str(" This device stores each change in memory that wears out, so moving effects stand still on it."); }
            t
        }),
        Kind::Headset => "Makes it Windows' sound device when it turns on. Its options are on the Audio page.".into(),
        _ => String::new(),
    };
    // What to know before turning it on shows until it runs, as it does while there are LEDs nobody has counted. After that it is behind a button.
    let uncounted = n.is_some_and(|n| (0..channels).any(|c| a.settings.lamps[n].leds.get(c).copied().unwrap_or(0) == 0));
    let must = !d.running || uncounted;
    let button = !about.is_empty() && !must;
    let info_at = rc(x + iw - 20.0, y + 34.0, 24.0, 24.0);
    if button && u.press(NOTES + place as u32, info_at) {
        if w.notes.contains(&d.id) { w.notes.retain(|o| *o != d.id); } else { w.notes.push(d.id.clone()); }
    }
    let open = w.notes.contains(&d.id);
    let about = if must || open { about } else { String::new() };
    let tall = |u: &Ui, t: &str| if t.is_empty() { 0.0 } else { u.c.measure(t, Font::Normal, Some(iw)).1 + 8.0 };
    // How sure the driver is and what the device can do, in as many lines as they need.
    let color = match d.trust { Trust::Confirmed => 0x7FE0F0, Trust::Reported => MUTED, Trust::Untested => LIVE };
    let room = iw - if button { 28.0 } else { 0.0 };
    let (mut facts, mut fx, mut fy) = (vec![], 0.0, 0.0);
    for (k, t) in std::iter::once(d.trust.name()).chain(d.caps.iter().map(|c| c.as_str())).enumerate() {
        let tw = u.c.measure(t, Font::Fine, None).0 + 2.0;
        let mut dotted = k > 0;
        if dotted && fx + 14.0 + tw > room { (fx, fy, dotted) = (0.0, fy + 18.0, false); }
        if dotted { fx += 14.0; }
        facts.push((rc(fx, fy, tw, 18.0), t, dotted, if k == 0 { color } else { MUTED }));
        fx += tw;
    }
    // The second box goes beside the first where it fits.
    const ASLEEP: &str = "Turn Off While the PC Sleeps";
    let first = one.as_ref().filter(|_| sleeps).map_or(0.0, |o| 24.0 + u.c.measure(o.switch(), Font::Normal, None).0 + 24.0);
    let beside = sleeps && first + 24.0 + u.c.measure(ASLEEP, Font::Normal, None).0 <= iw;
    let boxes = option as u8 + (sleeps && !beside) as u8;
    let h = 12.0 + 22.0 + 2.0 + fy + 18.0 + if boxes > 0 { 2.0 + boxes as f32 * 28.0 } else { 0.0 } + channels as f32 * 32.0 + tall(u, &about) + tall(u, &d.detail) + 12.0;
    let card = rc(at.x, y, at.w, h);
    u.card(card);
    if new && u.draws(card) { u.c.outline(card, 14.0, 1.0, mix(CARD, LIVE, 0.6), 1.0); }
    let (state, dot) = if d.problem { (d.state, BAD) } else if d.running { (d.state, if a.demo { LIVE } else { ACCENT }) } else if new { ("New, Off", LIVE) } else { ("Off", IDLE_DOT) };
    let sw = u.c.measure(state, Font::Fine, None).0 + 2.0;
    u.label(rc(x, y + 12.0, iw - sw - 26.0, 22.0), &d.name, Font::Heading, TEXT, Align::Left);
    u.label(rc(x + iw - sw, y + 12.0, sw, 22.0), state, Font::Fine, MUTED, Align::Left);
    if u.draws(rc(x + iw - sw - 16.0, y + 12.0, 10.0, 22.0)) { u.c.disc(x + iw - sw - 11.0, y + 23.5, 3.5, dot); }
    for (r, t, dotted, color) in facts {
        let r = rc(x + r.x, y + 36.0 + r.y, r.w, r.h);
        if dotted && u.draws(r) { u.c.disc(r.x - 8.0, r.y + 9.5, 1.5, DIM); }
        u.label(r, t, Font::Fine, color, Align::Left);
    }
    if button && u.draws(info_at) {
        let id = NOTES + place as u32;
        let lit = u.hover(id, info_at);
        u.icon(Icon::Info, info_at.grow(-4.0), if open { ACCENT } else { mix(MUTED, TEXT, lit) });
        u.ring(id, info_at, 8.0);
    }
    let mut iy = y + 36.0 + fy + 18.0;
    if option { iy += 8.0; }
    if option {
        let changed = match d.kind {
            Kind::Cooler | Kind::Offer(_) => {
                let mut on = a.offer_used() == offer;
                let c = u.checkbox(USE_COOLER + offer.unwrap_or(0) as u32, x, iy, "Run This Cooler", &mut on).0;
                if c { let id = offer.filter(|_| on).map_or(String::new(), |i| a.offers[i].id.clone()); a.run_cooler(&id); }
                c
            }
            Kind::Hub(i) => {
                let id = a.hubs[i].id;
                let mut on = a.settings.fan_hub == id;
                let c = u.checkbox(USE_HUB + i as u32, x, iy, "Run the Fans From This Hub", &mut on).0;
                if c { a.run_fans_from(if on { id } else { "" }); }
                c
            }
            Kind::Lamp(i) => one.as_ref().is_some_and(|o| {
                let mut on = on;
                let c = u.checkbox(USE_LAMP + i as u32, x, iy, o.switch(), &mut on).0;
                if let Some(n) = Some(()).filter(|_| c).and_then(|_| a.settings.lamp(&o.id)) { a.use_glow(n, on); }
                c
            }),
            _ => {
                let mut on = a.settings.audio.on;
                let c = u.checkbox(USE_HEADSET, x, iy, "Switch the Sound to It", &mut on).0;
                if c { a.settings.audio.on = on; a.audio_changed(); }
                c
            }
        };
        if changed { a.met(&d.id); }
        if new && u.quiet_button(LEAVE_OFF + place as u32, rc(x + iw - 92.0, iy - 4.0, 92.0, 30.0), "Leave Off") { a.met(&d.id); }
        iy += 28.0;
    }
    if let Some(n) = n.filter(|_| sleeps) {
        let mut dark = a.settings.lamps[n].dark;
        let (bx, by) = if beside { (x + first, iy - 28.0) } else { (x, iy) };
        if u.checkbox(OFF_ASLEEP, bx, by, ASLEEP, &mut dark).0 { a.settings.lamps[n].dark = dark; a.lights_changed(); }
        if !beside { iy += 28.0; }
    }
    if let Some(n) = n {
        for (c, (name, most)) in counted.iter().enumerate() {
            let mut v = a.settings.lamps[n].leds.get(c).copied().unwrap_or(0) as i32;
            u.label(rc(x, iy, 80.0, 32.0), name, Font::Normal, MUTED, Align::Left);
            u.label(rc(x + iw - 70.0, iy, 70.0, 32.0), &format!("{v} LEDs"), Font::Normal, TEXT, Align::Right);
            if u.slider(COUNT_LEDS + n as u32 * COUNTED + c as u32, rc(x + 88.0, iy, iw - 88.0 - 82.0, 32.0), 0, *most as i32, 10, &mut v) { a.count_leds(n, c, v as usize); }
            iy += 32.0;
        }
    }
    if !about.is_empty() { iy += u.note(x, iy + 2.0, iw, &about, MUTED, Align::Left) + 8.0; }
    if !d.detail.is_empty() { u.note(x, iy + 2.0, iw, &d.detail, WARN, Align::Left); }
    y + h
}
