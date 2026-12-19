//! Layouts: what they hold, every setting's limits and default, and reading one from any JSON.
//! This is the same format the web designer of versions 2.6 to 3.0 wrote ("kraken-control-layout", version 3).

use crate::json::Json;
use std::sync::OnceLock;

pub const FORMAT: &str = "kraken-control-layout";
pub const VERSION: f64 = 3.0;

/// A reading: key, name, unit, decimals, lowest and highest usual value.
pub struct Sensor { pub key: &'static str, pub name: &'static str, pub unit: &'static str, pub decimals: u32, pub min: f64, pub max: f64 }
pub const SENSORS: [Sensor; 14] = [
    Sensor { key: "cpu.temp", name: "CPU Temperature", unit: "°C", decimals: 0, min: 0.0, max: 100.0 },
    Sensor { key: "cpu.load", name: "CPU Load", unit: "%", decimals: 0, min: 0.0, max: 100.0 },
    Sensor { key: "cpu.clock", name: "CPU Clock", unit: "MHz", decimals: 0, min: 0.0, max: 6000.0 },
    Sensor { key: "cpu.power", name: "CPU Power", unit: "W", decimals: 0, min: 0.0, max: 250.0 },
    Sensor { key: "gpu.temp", name: "GPU Temperature", unit: "°C", decimals: 0, min: 0.0, max: 100.0 },
    Sensor { key: "gpu.load", name: "GPU Load", unit: "%", decimals: 0, min: 0.0, max: 100.0 },
    Sensor { key: "gpu.clock", name: "GPU Clock", unit: "MHz", decimals: 0, min: 0.0, max: 3500.0 },
    Sensor { key: "gpu.power", name: "GPU Power", unit: "W", decimals: 0, min: 0.0, max: 450.0 },
    Sensor { key: "gpu.fan", name: "GPU Fan", unit: "rpm", decimals: 0, min: 0.0, max: 4000.0 },
    Sensor { key: "liquid", name: "Liquid Temperature", unit: "°C", decimals: 1, min: 20.0, max: 60.0 },
    Sensor { key: "pump", name: "Pump Speed", unit: "rpm", decimals: 0, min: 0.0, max: 3000.0 },
    Sensor { key: "fan", name: "Fan Speed", unit: "rpm", decimals: 0, min: 0.0, max: 2500.0 },
    Sensor { key: "ram.load", name: "RAM Load", unit: "%", decimals: 0, min: 0.0, max: 100.0 },
    Sensor { key: "ram.used", name: "RAM Used", unit: "GB", decimals: 1, min: 0.0, max: 64.0 },
];
pub fn sensor(key: &str) -> Option<&'static Sensor> { SENSORS.iter().find(|s| s.key == key) }

/// Simple line icons, as SVG on a 24 x 24 grid: key, name, drawing.
pub const ICONS: [(&str, &str, &str); 12] = [
    ("cpu", "CPU", r#"<rect x="6" y="6" width="12" height="12" rx="2"/><rect x="9.5" y="9.5" width="5" height="5" rx="1"/><path d="M9 2v3M12 2v3M15 2v3M9 19v3M12 19v3M15 19v3M2 9h3M2 12h3M2 15h3M19 9h3M19 12h3M19 15h3"/>"#),
    ("gpu", "Graphics Card", r#"<rect x="2" y="6" width="20" height="11" rx="2"/><circle cx="9" cy="11.5" r="3"/><circle cx="16.5" cy="11.5" r="1.5"/><path d="M5 17v3"/>"#),
    ("drop", "Liquid", r#"<path d="M12 3c3.5 4.5 6 7.8 6 11a6 6 0 0 1-12 0c0-3.2 2.5-6.5 6-11z"/>"#),
    ("fan", "Fan", r#"<circle cx="12" cy="12" r="2"/><path d="M12 10c-1-4 0-7 3-7s3 4-1 6M14 12c4-1 7 0 7 3s-4 3-6-1M12 14c1 4 0 7-3 7s-3-4 1-6M10 12c-4 1-7 0-7-3s4-3 6 1"/>"#),
    ("pump", "Pump", r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5l3.5 4.5-3.5 4.5-3.5-4.5z"/>"#),
    ("temp", "Thermometer", r#"<path d="M10 4a2 2 0 0 1 4 0v10a4 4 0 1 1-4 0z"/><path d="M12 9v7"/>"#),
    ("bolt", "Power", r#"<path d="M13 2 4 14h7l-1 8 9-12h-7z"/>"#),
    ("ram", "Memory", r#"<rect x="2" y="7" width="20" height="9" rx="1.5"/><path d="M6 10v3M10 10v3M14 10v3M18 10v3M5 16v2M9 16v2M15 16v2M19 16v2"/>"#),
    ("clock", "Clock", r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"#),
    ("flame", "Flame", r#"<path d="M12 3c1 3 5 5 5 10a5 5 0 0 1-10 0c0-2 1-3.5 2-4.5 0 2 1 3 2 3 0-3-1-5 1-8.5z"/>"#),
    ("gauge", "Speed", r#"<path d="M4 17a8 8 0 1 1 16 0"/><path d="m12 17 4-5"/>"#),
    ("heart", "Heart", r#"<path d="M12 20s-7-4.5-7-10a4 4 0 0 1 7-2.5A4 4 0 0 1 19 10c0 5.5-7 10-7 10z"/>"#),
];
pub fn icon(key: &str) -> Option<&'static str> { ICONS.iter().find(|i| i.0 == key).map(|i| i.2) }

/// Colour themes: key, name, then accent, accent2, text, muted, track, bg, bg2.
pub const THEMES: [(&str, &str, [&str; 7]); 7] = [
    ("ice", "Ice", ["#4fd1e8", "#9a7cf0", "#ffffff", "#8c959f", "#23282f", "#05080b", "#0d2233"]),
    ("ember", "Ember", ["#ff7a3d", "#ffcc33", "#fff4e6", "#b9937f", "#2c1f19", "#100604", "#3a1208"]),
    ("neon", "Neon", ["#39ff9f", "#ff3df2", "#f4fff9", "#9a8fb3", "#221a33", "#07010f", "#260848"]),
    ("ocean", "Ocean", ["#3da5ff", "#5ef1ff", "#eef7ff", "#87a0b8", "#162636", "#020a14", "#06304f"]),
    ("forest", "Forest", ["#7bd88f", "#e6c46b", "#f1f7ee", "#94a58f", "#1d2a1f", "#040a05", "#123020"]),
    ("sunset", "Sunset", ["#ff5e7e", "#ffb36b", "#fff2ee", "#bd969a", "#2e1b22", "#12050c", "#4a1430"]),
    ("mono", "Mono", ["#ffffff", "#9aa0a6", "#ffffff", "#7a7f85", "#26292d", "#000000", "#1b1d20"]),
];

/// A choice's value: most are words, a font's weight is a number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PV { S(&'static str), N(f64) }

#[derive(Clone, Debug, PartialEq)]
pub enum V { N(f64), B(bool), S(String), L(Vec<String>) }

#[derive(Clone, Copy, Debug)]
pub enum T {
    Num { def: f64, min: f64, max: f64, step: f64 },
    Int { def: f64, min: f64, max: f64 },
    Bool(bool),
    Color(&'static str),
    Text { def: &'static str, max: usize, area: bool },
    Font(&'static str),
    Sensor(&'static str),
    Icon(&'static str),
    Pick { def: PV, opts: &'static [(PV, &'static str)] },
    Media,
    Slides,
}

/// One setting: its key, kind, name in the editor, group there, and when it is shown.
#[derive(Clone, Copy)]
pub struct Field { pub k: &'static str, pub t: T, pub name: &'static str, pub group: &'static str, pub show: Option<fn(&Element) -> bool> }

const fn f(k: &'static str, t: T, name: &'static str) -> Field { Field { k, t, name, group: "", show: None } }
const fn num(k: &'static str, def: f64, name: &'static str, min: f64, max: f64, step: f64) -> Field { f(k, T::Num { def, min, max, step }, name) }
impl Field {
    const fn g(mut self, group: &'static str) -> Field { self.group = group; self }
    const fn when(mut self, show: fn(&Element) -> bool) -> Field { self.show = Some(show); self }
}
const fn int(k: &'static str, def: f64, name: &'static str, min: f64, max: f64) -> Field { f(k, T::Int { def, min, max }, name) }
const fn boolean(k: &'static str, def: bool, name: &'static str) -> Field { f(k, T::Bool(def), name) }
const fn color(k: &'static str, def: &'static str, name: &'static str) -> Field { f(k, T::Color(def), name) }
const fn text(k: &'static str, def: &'static str, name: &'static str, max: usize) -> Field { f(k, T::Text { def, max, area: false }, name) }
const fn pick(k: &'static str, def: PV, name: &'static str, opts: &'static [(PV, &'static str)]) -> Field { f(k, T::Pick { def, opts }, name) }

pub const WEIGHTS: &[(PV, &str)] = &[(PV::N(300.0), "Light"), (PV::N(400.0), "Regular"), (PV::N(600.0), "Semibold"), (PV::N(700.0), "Bold"), (PV::N(900.0), "Black")];
pub const ALIGNS: &[(PV, &str)] = &[(PV::S("left"), "Left"), (PV::S("center"), "Centre"), (PV::S("right"), "Right")];
pub const ANIMS: &[(PV, &str)] = &[(PV::S("none"), "None"), (PV::S("pulse"), "Pulse"), (PV::S("breathe"), "Breathe"), (PV::S("blink"), "Blink"), (PV::S("float"), "Float"), (PV::S("spin"), "Spin"), (PV::S("sway"), "Sway")];
const FLIPS: &[(PV, &str)] = &[(PV::S("none"), "None"), (PV::S("h"), "Left to Right"), (PV::S("v"), "Top to Bottom"), (PV::S("both"), "Both")];
const BLENDS: &[(PV, &str)] = &[(PV::S("normal"), "Normal"), (PV::S("screen"), "Screen"), (PV::S("lighten"), "Lighten"), (PV::S("overlay"), "Overlay"), (PV::S("multiply"), "Multiply"), (PV::S("difference"), "Difference")];
const WHENS: &[(PV, &str)] = &[(PV::S("always"), "Always"), (PV::S("above"), "When a Reading Is at or Above"), (PV::S("below"), "When a Reading Is Below")];
const TEMP_UNITS: &[(PV, &str)] = &[(PV::S("C"), "°C"), (PV::S("F"), "°F")];
const LABEL_POS: &[(PV, &str)] = &[(PV::S("above"), "Above"), (PV::S("below"), "Below"), (PV::S("left"), "Left"), (PV::S("right"), "Right")];
pub const GAUGE_STYLES: &[(PV, &str)] = &[(PV::S("arc"), "Arc"), (PV::S("ring"), "Ring"), (PV::S("semi"), "Half Circle"), (PV::S("bar"), "Bar")];
const GAUGE_LABEL_POS: &[(PV, &str)] = &[(PV::S("below"), "Below the Value"), (PV::S("above"), "Above the Value")];
const SMOOTHS: &[(PV, &str)] = &[(PV::S("off"), "Off"), (PV::S("curve"), "Curved"), (PV::S("soft"), "Curved and Calm"), (PV::S("calmest"), "Calmest")];
pub const SHAPES: &[(PV, &str)] = &[(PV::S("rect"), "Rectangle"), (PV::S("ellipse"), "Circle or Oval"), (PV::S("ring"), "Ring"), (PV::S("line"), "Line")];
const BG_TYPES: &[(PV, &str)] = &[(PV::S("color"), "Colour"), (PV::S("gradient"), "Gradient"), (PV::S("media"), "Picture, GIF or Video"), (PV::S("slides"), "Slideshow")];
const FITS: &[(PV, &str)] = &[(PV::S("cover"), "Fill"), (PV::S("contain"), "Fit Whole"), (PV::S("stretch"), "Stretch")];

fn is_temp(e: &Element) -> bool { sensor(e.s("sensor")).is_some_and(|s| s.unit == "°C") }
fn has_label(e: &Element) -> bool { !e.s("label").is_empty() }

fn common(size: f64) -> Vec<Field> {
    vec![
        num("x", 0.5, "Across", -0.5, 1.5, 0.005), num("y", 0.5, "Down", -0.5, 1.5, 0.005), num("size", size, "Size", 0.02, 2.0, 0.005),
        num("rot", 0.0, "Rotation", -180.0, 180.0, 1.0), num("opacity", 1.0, "Opacity", 0.05, 1.0, 0.05),
        boolean("hidden", false, "Hidden").g("none"), boolean("locked", false, "Locked").g("none"),
        num("sx", 1.0, "Stretched Across", 0.1, 10.0, 0.01).g("none"), num("sy", 1.0, "Stretched Down", 0.1, 10.0, 0.01).g("none"),
        text("name", "", "Name", 40).g("none"), text("group", "", "Group", 16).g("none"),
    ]
}

fn text_style(font: &'static str, weight: f64, col: &'static str) -> Vec<Field> {
    vec![
        f("font", T::Font(font), "Font").g("Style"), pick("weight", PV::N(weight), "Weight", WEIGHTS).g("Style"),
        boolean("italic", false, "Italic").g("Style"), boolean("upper", false, "Capitals").g("Style"),
        num("spacing", 0.0, "Letter Spacing", -0.1, 0.6, 0.01).g("Style"), num("lineHeight", 1.05, "Line Height", 0.6, 2.5, 0.05).g("Style"),
        color("color", col, "Colour").g("Style"), boolean("gradient", false, "Gradient").g("Style"),
        color("color2", "#4fd1e8", "Second Colour").g("Style").when(|e| e.b("gradient")),
        num("gradAngle", 180.0, "Gradient Angle", 0.0, 360.0, 5.0).g("Style").when(|e| e.b("gradient")),
        num("outline", 0.0, "Outline", 0.0, 0.1, 0.005).g("Style"), color("outlineColor", "#000000", "Outline Colour").g("Style").when(|e| e.n("outline") > 0.0),
    ]
}

fn more() -> Vec<Field> {
    let shadow = |e: &Element| e.b("shadow");
    vec![
        num("glow", 0.0, "Glow", 0.0, 1.0, 0.05).g("Effects"), color("glowColor", "#4fd1e8", "Glow Colour").g("Effects").when(|e| e.n("glow") > 0.0),
        boolean("shadow", false, "Shadow").g("Effects"),
        color("shadowColor", "#000000", "Shadow Colour").g("Effects").when(shadow),
        num("shadowBlur", 0.3, "Shadow Blur", 0.0, 1.0, 0.05).g("Effects").when(shadow),
        num("shadowX", 0.0, "Shadow Across", -0.5, 0.5, 0.01).g("Effects").when(shadow),
        num("shadowY", 0.06, "Shadow Down", -0.5, 0.5, 0.01).g("Effects").when(shadow),
        pick("flip", PV::S("none"), "Mirror", FLIPS).g("Effects"),
        pick("blend", PV::S("normal"), "Blend", BLENDS).g("Effects"),
        pick("anim", PV::S("none"), "Animation", ANIMS).g("Effects"),
        num("animTime", 2.0, "Seconds Each", 0.2, 20.0, 0.1).g("Effects").when(|e| e.s("anim") != "none"),
        pick("when", PV::S("always"), "Show", WHENS).g("Visibility"),
        f("whenSensor", T::Sensor("cpu.temp"), "Reading").g("Visibility").when(|e| e.s("when") != "always"),
        num("whenAt", 80.0, "Value", -1000.0, 100000.0, 1.0).g("Visibility").when(|e| e.s("when") != "always"),
    ]
}

fn panel() -> Vec<Field> {
    let on = |e: &Element| e.b("panel");
    vec![
        boolean("panel", false, "Background Panel").g("Panel"),
        color("panelColor", "#000000", "Colour").g("Panel").when(on),
        num("panelOpacity", 0.45, "Opacity", 0.05, 1.0, 0.05).g("Panel").when(on),
        num("panelRadius", 0.25, "Corners", 0.0, 1.0, 0.05).g("Panel").when(on),
        num("panelPad", 0.25, "Padding", 0.0, 1.0, 0.05).g("Panel").when(on),
        num("panelBlur", 0.0, "Blur Behind", 0.0, 1.0, 0.05).g("Panel").when(on),
    ]
}

fn warn() -> Vec<Field> {
    vec![
        boolean("warn", false, "Warning Colour").g("Warning"),
        num("warnAt", 80.0, "From", -100.0, 100000.0, 1.0).g("Warning").when(|e| e.b("warn")),
        color("warnColor", "#ff4d4d", "Colour").g("Warning").when(|e| e.b("warn")),
    ]
}

fn unit() -> Field { pick("tempUnit", PV::S("C"), "Temperature In", TEMP_UNITS).when(is_temp) }

fn circular(e: &Element) -> bool { matches!(e.s("style"), "arc" | "ring" | "semi") }

fn fields_for(kind: &str) -> Vec<Field> {
    let size = match kind { "sensor" | "gauge" => 0.11, "graph" => 0.55, "text" => 0.08, "clock" => 0.2, "shape" => 0.3, "icon" => 0.1, "image" => 0.4, _ => 0.1 };
    let mut v = common(size);
    match kind {
        "sensor" => {
            v.extend([
                f("sensor", T::Sensor("cpu.temp"), "Reading"), boolean("unit", true, "Show Unit"),
                num("unitSize", 1.0, "Unit Size", 0.2, 2.0, 0.05).when(|e| e.b("unit")), unit(),
                boolean("unitOwn", false, "Own Colour for the Unit").when(|e| e.b("unit")),
                color("unitColor", "#8c959f", "Unit Colour").when(|e| e.b("unit") && e.b("unitOwn")),
                int("decimals", 0.0, "Decimals", 0.0, 2.0),
                text("prefix", "", "Text Before", 20), text("suffix", "", "Text After", 20),
                pick("align", PV::S("center"), "Align", ALIGNS),
                text("label", "CPU", "Label", 40).g("Label"),
                pick("labelPos", PV::S("above"), "Position", LABEL_POS).g("Label").when(has_label),
                num("labelSize", 0.38, "Size", 0.1, 1.5, 0.01).g("Label").when(has_label),
                pick("labelWeight", PV::N(600.0), "Weight", WEIGHTS).g("Label").when(has_label),
                color("labelColor", "#8c959f", "Colour").g("Label").when(has_label),
            ]);
            v.extend(text_style("Bahnschrift", 700.0, "#ffffff"));
            v.extend(warn());
            v.extend(panel());
        }
        "gauge" => {
            v.extend([
                f("sensor", T::Sensor("cpu.temp"), "Reading"),
                pick("style", PV::S("arc"), "Style", GAUGE_STYLES).when(|_| false),
                num("min", 0.0, "Lowest", -1000.0, 100000.0, 1.0), num("max", 100.0, "Highest", -1000.0, 100000.0, 1.0),
                num("sweep", 270.0, "Arc Length (°)", 30.0, 360.0, 5.0).when(|e| e.s("style") == "arc"),
                boolean("reverse", false, "Fill the Other Way"),
                boolean("value", true, "Show Value"), boolean("unit", true, "Show Unit").when(|e| e.b("value")), unit(), int("decimals", 0.0, "Decimals", 0.0, 2.0),
                text("label", "CPU", "Label", 40),
                pick("labelPos", PV::S("below"), "Label Position", GAUGE_LABEL_POS).when(|e| has_label(e) && e.s("style") != "bar"),
                boolean("unitOwn", false, "Own Colour for the Unit").g("Text").when(|e| e.b("value") && e.b("unit")),
                color("unitColor", "#8c959f", "Unit Colour").g("Text").when(|e| e.b("value") && e.b("unit") && e.b("unitOwn")),
                num("unitSize", 1.0, "Unit Size", 0.3, 2.0, 0.05).g("Text").when(|e| e.b("value") && e.b("unit")),
                color("textColor", "#ffffff", "Value Colour").g("Text"), f("font", T::Font("Bahnschrift"), "Font").g("Text"),
                num("valueSize", 1.0, "Value Size", 0.3, 3.0, 0.05).g("Text").when(|e| e.b("value")),
                pick("valueWeight", PV::N(700.0), "Value Weight", WEIGHTS).g("Text").when(|e| e.b("value")),
                num("labelSize", 1.0, "Label Size", 0.3, 4.0, 0.05).g("Text").when(has_label),
                color("labelColor", "#ffffff", "Label Colour").g("Text").when(has_label),
                num("labelOpacity", 0.7, "Label Opacity", 0.1, 1.0, 0.05).g("Text").when(has_label),
                color("color", "#4fd1e8", "Colour").g("Look"),
                boolean("heat", true, "Hotter Colour Near the Top").g("Look"),
                color("color2", "#f0a35e", "Hot Colour").g("Look").when(|e| e.b("heat")),
                color("track", "#23282f", "Track").g("Look"),
                num("trackOpacity", 1.0, "Track Opacity", 0.0, 1.0, 0.05).g("Look"),
                num("thickness", 0.09, "Thickness", 0.02, 0.5, 0.01).g("Look"),
                boolean("round", true, "Round Ends").g("Look"),
                int("ticks", 0.0, "Tick Marks", 0.0, 30.0).g("Look").when(circular),
                boolean("needle", false, "Needle").g("Look").when(circular),
                color("needleColor", "#ffffff", "Needle Colour").g("Look").when(|e| e.b("needle") && circular(e)),
            ]);
            v.extend(warn());
            v.extend(panel());
        }
        "graph" => {
            v.extend([
                f("sensor", T::Sensor("cpu.temp"), "Reading"), int("seconds", 120.0, "Seconds Shown", 5.0, 600.0),
                pick("smooth", PV::S("curve"), "Smoothing", SMOOTHS),
                boolean("flow", true, "Scroll Smoothly"),
                boolean("auto", true, "Fit to the Readings"),
                num("min", 0.0, "Lowest", -1000.0, 100000.0, 1.0).when(|e| !e.b("auto")), num("max", 100.0, "Highest", -1000.0, 100000.0, 1.0).when(|e| !e.b("auto")),
                boolean("value", true, "Show Value"), text("label", "CPU", "Label", 40), unit(), int("decimals", 0.0, "Decimals", 0.0, 2.0),
                color("color", "#4fd1e8", "Line Colour").g("Look"), boolean("fill", true, "Fill Under the Line").g("Look"),
                num("fillOpacity", 0.45, "Fill Opacity", 0.05, 1.0, 0.05).g("Look").when(|e| e.b("fill")), boolean("grid", false, "Grid Lines").g("Look"),
                num("textSize", 1.0, "Text Size", 0.5, 3.0, 0.05).g("Look").when(|e| e.b("value") || has_label(e)),
                num("thickness", 0.012, "Line Width", 0.002, 0.06, 0.001).g("Look"), num("aspect", 2.4, "Width : Height", 0.5, 12.0, 0.1).g("Look"),
                color("textColor", "#ffffff", "Text Colour").g("Look"), f("font", T::Font("Bahnschrift"), "Font").g("Look"),
            ]);
            v.extend(warn());
            v.extend(panel());
        }
        "text" => {
            v.push(f("text", T::Text { def: "Text", max: 200, area: true }, "Text"));
            v.push(pick("align", PV::S("center"), "Align", ALIGNS));
            v.extend(text_style("Segoe UI", 400.0, "#ffffff"));
            v.extend(panel());
        }
        "clock" => {
            v.push(text("format", "HH:mm", "Format", 60));
            v.push(pick("align", PV::S("center"), "Align", ALIGNS));
            v.extend(text_style("Bahnschrift", 400.0, "#ffffff"));
            v.extend(panel());
        }
        "shape" => {
            v.extend([
                pick("shape", PV::S("rect"), "Shape", SHAPES),
                num("aspect", 1.6, "Width : Height", 0.1, 12.0, 0.05).when(|e| e.s("shape") != "line"),
                color("color", "#4fd1e8", "Colour"), boolean("gradient", false, "Gradient").when(|e| e.s("shape") != "ring"),
                color("color2", "#9a7cf0", "Second Colour").when(|e| e.b("gradient") && e.s("shape") != "ring"),
                num("angle", 135.0, "Angle", 0.0, 360.0, 5.0).when(|e| e.b("gradient") && e.s("shape") != "ring"),
                num("radius", 0.15, "Corners", 0.0, 0.5, 0.01).when(|e| e.s("shape") == "rect"),
                num("border", 0.0, "Line Width", 0.0, 0.2, 0.005),
                color("borderColor", "#ffffff", "Line Colour").when(|e| e.n("border") > 0.0 && e.s("shape") != "ring" && e.s("shape") != "line"),
            ]);
        }
        "icon" => {
            v.extend([f("icon", T::Icon("cpu"), "Icon"), color("color", "#4fd1e8", "Colour"), num("stroke", 1.8, "Line Width", 0.8, 3.5, 0.1)]);
        }
        "image" => {
            v.extend([
                f("src", T::Media, "Picture"), num("radius", 0.0, "Corners", 0.0, 0.5, 0.01), boolean("round", false, "Cut to a Circle"),
                num("border", 0.0, "Border", 0.0, 0.1, 0.005), color("borderColor", "#ffffff", "Border Colour").when(|e| e.n("border") > 0.0),
                num("saturate", 1.0, "Colour Strength", 0.0, 2.0, 0.05), num("bright", 1.0, "Brightness", 0.2, 2.0, 0.05),
            ]);
        }
        _ => {}
    }
    v.extend(more());
    v
}

pub const KINDS: [&str; 8] = ["sensor", "gauge", "graph", "text", "clock", "shape", "icon", "image"];

/// Every setting of an element of this kind, in order.
pub fn fields(kind: &str) -> &'static [Field] {
    static ALL: OnceLock<Vec<(&'static str, Vec<Field>)>> = OnceLock::new();
    let all = ALL.get_or_init(|| KINDS.iter().map(|k| (*k, fields_for(k))).collect());
    all.iter().find(|(k, _)| *k == kind).map_or(&[], |(_, v)| v.as_slice())
}

pub fn background_fields() -> &'static [Field] {
    static BG: OnceLock<Vec<Field>> = OnceLock::new();
    BG.get_or_init(|| {
        let picture = |b: &Element| matches!(b.s("type"), "media" | "slides");
        vec![
            pick("type", PV::S("color"), "Type", BG_TYPES),
            color("color", "#000000", "Colour"), color("color2", "#0d2233", "Second Colour").when(|b| b.s("type") == "gradient"),
            boolean("radial", false, "Round Gradient").when(|b| b.s("type") == "gradient"),
            num("angle", 160.0, "Angle", 0.0, 360.0, 5.0).when(|b| b.s("type") == "gradient" && !b.b("radial")),
            f("media", T::Media, "Picture").when(|b| b.s("type") == "media"),
            f("slides", T::Slides, "Pictures").when(|b| b.s("type") == "slides"),
            int("interval", 8.0, "Seconds Each", 2.0, 600.0).when(|b| b.s("type") == "slides"),
            pick("fit", PV::S("cover"), "Fit", FITS).when(picture),
            num("blur", 0.0, "Blur", 0.0, 1.0, 0.05).when(picture), num("dim", 0.0, "Darken", 0.0, 0.9, 0.05),
        ]
    })
}

/// An element, or the background: its kind and its settings in the order of its fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Element { pub kind: String, pub vals: Vec<(&'static str, V)> }

static EMPTY: String = String::new();

impl Element {
    pub fn get(&self, k: &str) -> Option<&V> { self.vals.iter().find(|(key, _)| *key == k).map(|(_, v)| v) }
    pub fn n(&self, k: &str) -> f64 { match self.get(k) { Some(V::N(n)) => *n, Some(V::B(b)) => *b as u8 as f64, _ => 0.0 } }
    pub fn f(&self, k: &str) -> f32 { self.n(k) as f32 }
    pub fn b(&self, k: &str) -> bool { matches!(self.get(k), Some(V::B(true))) }
    pub fn s(&self, k: &str) -> &str { match self.get(k) { Some(V::S(s)) => s, _ => &EMPTY } }
    pub fn list(&self, k: &str) -> &[String] { match self.get(k) { Some(V::L(l)) => l, _ => &[] } }
    pub fn set(&mut self, k: &str, v: V) {
        if let Some(slot) = self.vals.iter_mut().find(|(key, _)| *key == k) { slot.1 = v; }
    }
    /// The setting's field, for its limits.
    pub fn field(&self, k: &str) -> Option<&'static Field> {
        let list = if self.kind == "background" { background_fields() } else { fields(&self.kind) };
        list.iter().find(|f| f.k == k)
    }
    /// Sets a setting from JSON, kept within its limits.
    pub fn set_json(&mut self, k: &str, v: &Json) { if let Some(f) = self.field(k) { self.set(k, coerce(f, Some(v))); } }

    pub fn to_json(&self) -> Json {
        let mut o = vec![];
        if self.kind != "background" { o.push(("type".to_string(), Json::Str(self.kind.clone()))); }
        for (k, v) in &self.vals {
            o.push((k.to_string(), match v {
                V::N(n) => Json::Num(*n), V::B(b) => Json::Bool(*b), V::S(s) => Json::Str(s.clone()),
                V::L(l) => Json::Arr(l.iter().map(|s| Json::Str(s.clone())).collect()),
            }));
        }
        Json::Obj(o)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout { pub name: String, pub background: Element, pub elements: Vec<Element> }

impl Layout {
    pub fn to_json(&self) -> Json {
        Json::Obj(vec![
            ("format".into(), Json::Str(FORMAT.into())), ("version".into(), Json::Num(VERSION)), ("name".into(), Json::Str(self.name.clone())),
            ("background".into(), self.background.to_json()), ("elements".into(), Json::Arr(self.elements.iter().map(|e| e.to_json()).collect())),
        ])
    }
    pub fn parse(text: &str) -> Result<Layout, String> { Ok(normalize(&Json::parse(text)?)) }
}

pub fn is_media(s: &str) -> bool {
    s.strip_prefix("media/").is_some_and(|n| (1..=120).contains(&n.len()) && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' '))) && !s.contains("..")
}
pub fn is_video(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    [".mp4", ".m4v", ".webm", ".mov", ".mkv", ".wmv", ".avi"].iter().any(|e| l.ends_with(e))
}
fn is_font(s: &str) -> bool { !s.is_empty() && s.chars().count() <= 64 && !s.chars().any(|c| matches!(c, '"' | '<' | '>' | '\\' | ';' | '{' | '}') || (c as u32) < 0x20) }
fn is_color(s: &str) -> bool { s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit()) }

fn number(v: Option<&Json>) -> Option<f64> {
    match v? {
        Json::Num(n) if n.is_finite() => Some(*n),
        Json::Bool(b) => Some(*b as u8 as f64),
        Json::Str(s) if !s.trim().is_empty() => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

fn pv(p: PV) -> V { match p { PV::S(s) => V::S(s.into()), PV::N(n) => V::N(n) } }

/// One value, kept to what its field allows.
pub fn coerce(f: &Field, v: Option<&Json>) -> V {
    match f.t {
        T::Num { def, min, max, .. } => V::N(number(v).map_or(def, |n| n.clamp(min, max))),
        T::Int { def, min, max } => V::N(number(v).map_or(def, |n| n.round().clamp(min, max))),
        T::Bool(def) => V::B(v.and_then(Json::as_bool).unwrap_or(def)),
        T::Color(def) => V::S(v.and_then(Json::as_str).filter(|s| is_color(s)).map_or(def.to_string(), |s| s.to_ascii_lowercase())),
        T::Text { def, max, .. } => V::S(v.and_then(Json::as_str).map_or(def.to_string(), |s| s.encode_utf16().take(max).collect::<Vec<_>>().pipe(|u| String::from_utf16_lossy(&u)))),
        T::Font(def) => V::S(v.and_then(Json::as_str).filter(|s| is_font(s)).unwrap_or(def).to_string()),
        T::Sensor(def) => V::S(v.and_then(Json::as_str).filter(|s| sensor(s).is_some()).unwrap_or(def).to_string()),
        T::Icon(def) => V::S(v.and_then(Json::as_str).filter(|s| icon(s).is_some()).unwrap_or(def).to_string()),
        T::Pick { def, opts } => {
            let text = v.map(|v| match v { Json::Str(s) => s.clone(), Json::Num(n) => crate::json::num(*n), Json::Bool(b) => b.to_string(), _ => String::new() });
            let found = text.and_then(|t| opts.iter().find(|(o, _)| match o { PV::S(s) => *s == t, PV::N(n) => crate::json::num(*n) == t }));
            pv(found.map_or(def, |o| o.0))
        }
        T::Media => V::S(v.and_then(Json::as_str).filter(|s| is_media(s)).unwrap_or("").to_string()),
        T::Slides => V::L(v.and_then(Json::as_arr).map_or(vec![], |a| a.iter().filter_map(Json::as_str).filter(|s| is_media(s)).take(30).map(String::from).collect())),
    }
}

trait Pipe: Sized { fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R { f(self) } }
impl<T> Pipe for T {}

/// A Reading as a gauge is drawn around digits of its size: its ring is this many times bigger.
pub fn gauge_k(style: &str) -> f64 { match style { "semi" => 0.22, "bar" => 0.09, _ => 0.27 } }

/// An element of this kind from loose settings, with every other setting at its default.
pub fn element(kind: &str, src: &Json) -> Element {
    let vals = fields(kind).iter().map(|f| (f.k, coerce(f, src.get(f.k)))).collect();
    Element { kind: kind.to_string(), vals }
}

/// A layout as the program keeps it, from anything: unknown parts are left out, numbers kept in range.
pub fn normalize(raw: &Json) -> Layout {
    let empty = Json::Obj(vec![]);
    let r = if matches!(raw, Json::Obj(_)) { raw } else { &empty };
    let mut b = r.get("background").filter(|b| matches!(b, Json::Obj(_))).cloned().unwrap_or(Json::Obj(vec![]));
    if b.get("type").is_none() {
        // Version 1 had no type.
        let t = if b.get("media").and_then(Json::as_str).is_some_and(is_media) { "media" } else { "color" };
        if let Json::Obj(o) = &mut b { o.push(("type".into(), Json::Str(t.into()))); }
    }
    let background = Element { kind: "background".into(), vals: background_fields().iter().map(|f| (f.k, coerce(f, b.get(f.k)))).collect() };
    let name = r.get("name").and_then(Json::as_str).map(str::trim).filter(|s| !s.is_empty()).map_or("My Layout".to_string(), |s| s.chars().take(60).collect());
    let version = r.get("version").and_then(Json::as_f64).unwrap_or(0.0);
    let mut elements = vec![];
    for e in r.get("elements").and_then(Json::as_arr).unwrap_or(&[]).iter().take(80) {
        let Json::Obj(o) = e else { continue };
        let Some(mut kind) = e.get("type").and_then(Json::as_str).filter(|k| KINDS.contains(k)).map(String::from) else { continue };
        let mut src = o.clone();
        let has = |src: &Vec<(String, Json)>, k: &str| src.iter().any(|(key, _)| key == k);
        let get = |src: &Vec<(String, Json)>, k: &str| src.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.clone());
        let put = |src: &mut Vec<(String, Json)>, k: &str, v: Json| { src.retain(|(key, _)| key != k); src.push((k.to_string(), v)); };
        // Version 1 had bold instead of a weight.
        if !has(&src, "weight") { if let Some(Json::Bool(bold)) = get(&src, "bold") { put(&mut src, "weight", Json::Num(if bold { 700.0 } else { 400.0 })); } }
        // Before 2.7.3 a gauge's label took the text colour.
        if kind == "gauge" && !has(&src, "labelColor") { if let Some(Json::Str(c)) = get(&src, "textColor") { if is_color(&c) { put(&mut src, "labelColor", Json::Str(c)); } } }
        let style = get(&src, "style").and_then(|s| s.as_str().map(String::from)).unwrap_or_default();
        // Before version 3 a gauge's size was its ring; now it is its digits, as for a Number.
        if kind == "gauge" && version < 3.0 {
            if let Some(Json::Num(size)) = get(&src, "size") {
                let vs = get(&src, "valueSize").and_then(|v| v.as_f64()).unwrap_or(1.0);
                put(&mut src, "size", Json::Num(size * if style == "none" { 0.27 * vs } else { gauge_k(&style) }));
            }
        }
        // A gauge showing only its number is a Number reading now.
        if kind == "gauge" && style == "none" { src = gauge_to_number(&src); kind = "sensor".into(); }
        elements.push(element(&kind, &Json::Obj(src)));
    }
    Layout { name, background, elements }
}

/// A gauge's settings as a Number reading's.
pub fn gauge_to_number(g: &[(String, Json)]) -> Vec<(String, Json)> {
    let get = |k: &str| g.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.clone());
    let mut o: Vec<(String, Json)> = g.to_vec();
    let mut put = |k: &str, v: Json| { o.retain(|(key, _)| key != k); o.push((k.to_string(), v)); };
    put("type", Json::Str("sensor".into()));
    if let Some(c) = get("textColor") { put("color", c); }
    if let Some(w) = get("valueWeight") { put("weight", w); }
    let vs = get("valueSize").and_then(|v| v.as_f64());
    let style = get("style").and_then(|s| s.as_str().map(String::from)).unwrap_or_default();
    if let (Some(vs), Some(size)) = (vs, get("size").and_then(|v| v.as_f64())) { if style != "none" { put("size", Json::Num(size * vs)); } }
    let ls = get("labelSize").and_then(|v| v.as_f64()).unwrap_or(1.0);
    put("labelSize", Json::Num(ls / 3.0 / vs.unwrap_or(1.0)));
    put("labelWeight", Json::Num(700.0));
    put("labelPos", Json::Str(if get("labelPos").and_then(|v| v.as_str().map(String::from)).as_deref() == Some("above") { "above" } else { "below" }.into()));
    put("gradient", Json::Bool(false));
    o
}

/// Starter layouts: key and name.
pub const STARTERS: [(&str, &str); 10] = [("cpu-gpu", "CPU and GPU"), ("big-ring", "Single Big Ring"), ("clock", "Clock and Readings"), ("minimal", "Minimal"),
    ("dashboard", "Four Gauges"), ("graph", "Temperature Graph"), ("neon", "Neon Glow"), ("icons", "Icons and Readings"), ("liquid", "Liquid and Pump"), ("empty", "Empty")];

/// A starter layout, laid out for the screen's shape.
pub fn starter(id: &str, w: f64, h: f64) -> Layout {
    use Json::{Bool as B, Num as N, Str as S};
    let (wide, tall) = (w / h > 1.25, h / w > 1.25);
    let round = !wide && !tall;
    let name = STARTERS.iter().find(|s| s.0 == id).unwrap_or(&STARTERS[0]).1;
    let mut bg: Vec<(String, Json)> = vec![("type".into(), S("color".into())), ("color".into(), S("#000000".into()))];
    let mut els: Vec<Json> = vec![];
    let s = |t: &str| S(t.to_string());
    let mut add = |kind: &str, o: Vec<(&str, Json)>| {
        let mut v = vec![("type".to_string(), s(kind))];
        v.extend(o.into_iter().map(|(k, j)| (k.to_string(), j)));
        els.push(Json::Obj(v));
    };
    let mut set_bg = |pairs: Vec<(&str, Json)>| { bg = pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect(); };
    match id {
        "big-ring" => {
            set_bg(vec![("type", s("color")), ("color", s("#05080b"))]);
            add("gauge", vec![("x", N(0.5)), ("y", N(0.5)), ("size", N(0.86)), ("style", s("ring")), ("sensor", s("cpu.temp")), ("label", s("CPU")), ("thickness", N(0.07))]);
            add("sensor", vec![("x", N(0.5)), ("y", N(0.7)), ("size", N(0.055)), ("sensor", s("cpu.load")), ("label", s("")), ("weight", N(400.0)), ("color", s("#b4bbc3"))]);
        }
        "clock" => {
            if wide {
                add("clock", vec![("x", N(0.34)), ("y", N(0.44)), ("size", N(0.4)), ("format", s("HH:mm")), ("weight", N(700.0))]);
                add("clock", vec![("x", N(0.34)), ("y", N(0.72)), ("size", N(0.075)), ("format", s("dddd d MMMM")), ("color", s("#8c959f"))]);
                for (y, k, l) in [(0.24, "cpu.temp", "CPU"), (0.5, "gpu.temp", "GPU"), (0.76, "liquid", "Liquid")] {
                    add("sensor", vec![("x", N(0.8)), ("y", N(y)), ("size", N(0.1)), ("sensor", s(k)), ("label", s(l))]);
                }
            } else {
                add("clock", vec![("x", N(0.5)), ("y", N(0.38)), ("size", N(0.27)), ("format", s("HH:mm")), ("weight", N(700.0))]);
                add("clock", vec![("x", N(0.5)), ("y", N(0.555)), ("size", N(0.06)), ("format", s("dddd d MMMM")), ("color", s("#8c959f"))]);
                for (x, k, l) in [(0.3, "cpu.temp", "CPU"), (0.5, "gpu.temp", "GPU"), (0.7, "liquid", "Liquid")] {
                    add("sensor", vec![("x", N(x)), ("y", N(0.74)), ("size", N(0.08)), ("sensor", s(k)), ("label", s(l))]);
                }
            }
        }
        "minimal" => {
            set_bg(vec![("type", s("color")), ("color", s("#0b1a24"))]);
            add("text", vec![("x", N(0.5)), ("y", N(0.3)), ("size", N(0.07)), ("text", s("CPU")), ("color", s("#8c959f")), ("weight", N(700.0))]);
            add("sensor", vec![("x", N(0.5)), ("y", N(0.5)), ("size", N(0.3)), ("sensor", s("cpu.temp")), ("label", s("")), ("weight", N(400.0))]);
            add("gauge", vec![("x", N(0.5)), ("y", N(0.7)), ("size", N(if wide { 0.9 } else { 0.5 })), ("style", s("bar")), ("sensor", s("cpu.load")), ("thickness", N(0.06)), ("value", B(false)), ("label", s(""))]);
        }
        "dashboard" => {
            set_bg(vec![("type", s("gradient")), ("color", s("#04070b")), ("color2", s("#10202e")), ("radial", B(true))]);
            let g = [("cpu.temp", "CPU", "#4fd1e8"), ("cpu.load", "CPU Load", "#4fd1e8"), ("gpu.temp", "GPU", "#9a7cf0"), ("gpu.load", "GPU Load", "#9a7cf0")];
            let pos = if wide { [(0.14, 0.5), (0.38, 0.5), (0.62, 0.5), (0.86, 0.5)] } else if tall { [(0.5, 0.14), (0.5, 0.38), (0.5, 0.62), (0.5, 0.86)] } else { [(0.34, 0.34), (0.66, 0.34), (0.34, 0.66), (0.66, 0.66)] };
            let sz = if wide || tall { 0.4 } else { 0.3 };
            for (i, (k, l, c)) in g.iter().enumerate() {
                add("gauge", vec![("x", N(pos[i].0)), ("y", N(pos[i].1)), ("size", N(sz)), ("sensor", s(k)), ("label", s(l)), ("color", s(c)), ("thickness", N(0.1))]);
            }
        }
        "graph" => {
            set_bg(vec![("type", s("color")), ("color", s("#05080b"))]);
            add("graph", vec![("x", N(0.5)), ("y", N(if round { 0.6 } else { 0.62 })), ("size", N(if round { 0.72 } else { 0.86 })), ("sensor", s("cpu.temp")), ("label", s("Last 2 Minutes")),
                ("textColor", s("#8c959f")), ("aspect", N(if round { 2.2 } else if wide { 3.2 } else { 1.6 })), ("value", B(false))]);
            add("sensor", vec![("x", N(0.5)), ("y", N(if round { 0.3 } else { 0.22 })), ("size", N(if round { 0.16 } else { 0.14 })), ("sensor", s("cpu.temp")), ("label", s("CPU Temperature")), ("labelColor", s("#8c959f"))]);
        }
        "neon" => {
            set_bg(vec![("type", s("gradient")), ("color", s("#07010f")), ("color2", s("#260848")), ("angle", N(160.0))]);
            add("clock", vec![("x", N(0.5)), ("y", N(if wide { 0.4 } else { 0.36 })), ("size", N(if wide { 0.34 } else { 0.24 })), ("format", s("HH:mm")), ("font", s("Bahnschrift")), ("weight", N(300.0)),
                ("gradient", B(true)), ("color", s("#39ff9f")), ("color2", s("#ff3df2")), ("glow", N(0.6)), ("glowColor", s("#ff3df2"))]);
            add("sensor", vec![("x", N(0.36)), ("y", N(if wide { 0.76 } else { 0.68 })), ("size", N(0.09)), ("sensor", s("cpu.temp")), ("label", s("CPU")), ("color", s("#39ff9f")), ("labelColor", s("#9a8fb3")), ("glow", N(0.5)), ("glowColor", s("#39ff9f"))]);
            add("sensor", vec![("x", N(0.64)), ("y", N(if wide { 0.76 } else { 0.68 })), ("size", N(0.09)), ("sensor", s("gpu.temp")), ("label", s("GPU")), ("color", s("#ff3df2")), ("labelColor", s("#9a8fb3")), ("glow", N(0.5)), ("glowColor", s("#ff3df2"))]);
            add("shape", vec![("x", N(0.5)), ("y", N(if wide { 0.59 } else { 0.53 })), ("size", N(if round { 0.4 } else { 0.36 })), ("shape", s("line")), ("border", N(0.012)), ("color", s("#ff3df2")), ("glow", N(0.5)), ("glowColor", s("#ff3df2"))]);
        }
        "icons" => {
            set_bg(vec![("type", s("color")), ("color", s("#070a0e"))]);
            for (i, (ic, k, c)) in [("cpu", "cpu.temp", "#4fd1e8"), ("gpu", "gpu.temp", "#9a7cf0"), ("drop", "liquid", "#3da5ff"), ("fan", "fan", "#7bd88f")].iter().enumerate() {
                let y = if wide { 0.2 + i as f64 * 0.2 } else { 0.26 + i as f64 * 0.16 };
                let x = if wide { 0.34 } else { 0.36 };
                add("icon", vec![("x", N(x)), ("y", N(y)), ("size", N(if wide { 0.13 } else { 0.1 })), ("icon", s(ic)), ("color", s(c))]);
                add("sensor", vec![("x", N(x + if wide { 0.2 } else { 0.25 })), ("y", N(y)), ("size", N(if wide { 0.11 } else { 0.085 })), ("sensor", s(k)), ("label", s("")), ("color", s("#ffffff"))]);
            }
        }
        "liquid" => {
            set_bg(vec![("type", s("gradient")), ("color", s("#020a14")), ("color2", s("#06304f")), ("radial", B(true))]);
            add("gauge", vec![("x", N(0.5)), ("y", N(0.5)), ("size", N(if round { 0.84 } else { 0.8 })), ("style", s("arc")), ("sensor", s("liquid")), ("label", s("Liquid")), ("min", N(20.0)), ("max", N(50.0)),
                ("decimals", N(1.0)), ("color", s("#3da5ff")), ("color2", s("#ff5e7e")), ("thickness", N(0.06))]);
            add("sensor", vec![("x", N(if round { 0.36 } else { 0.15 })), ("y", N(if round { 0.82 } else { 0.5 })), ("size", N(0.06)), ("sensor", s("pump")), ("label", s("Pump")), ("weight", N(400.0))]);
            add("sensor", vec![("x", N(if round { 0.64 } else { 0.85 })), ("y", N(if round { 0.82 } else { 0.5 })), ("size", N(0.06)), ("sensor", s("fan")), ("label", s("Fans")), ("weight", N(400.0))]);
        }
        "empty" => {}
        _ => {
            let sz = if round { 0.4 } else { 0.74 };
            let p = if wide { [(0.27, 0.5), (0.73, 0.5)] } else if tall { [(0.5, 0.27), (0.5, 0.73)] } else { [(0.29, 0.5), (0.71, 0.5)] };
            add("gauge", vec![("x", N(p[0].0)), ("y", N(p[0].1)), ("size", N(sz)), ("sensor", s("cpu.temp")), ("label", s("CPU")), ("color", s("#4fd1e8"))]);
            add("gauge", vec![("x", N(p[1].0)), ("y", N(p[1].1)), ("size", N(sz)), ("sensor", s("gpu.temp")), ("label", s("GPU")), ("color", s("#9a7cf0"))]);
            if round {
                add("sensor", vec![("x", N(0.5)), ("y", N(0.2)), ("size", N(0.07)), ("sensor", s("liquid")), ("label", s("Liquid")), ("weight", N(400.0))]);
                add("sensor", vec![("x", N(0.5)), ("y", N(0.8)), ("size", N(0.07)), ("sensor", s("cpu.load")), ("label", s("Load")), ("weight", N(400.0))]);
            }
        }
    }
    normalize(&Json::Obj(vec![("name".into(), s(name)), ("background".into(), Json::Obj(bg)), ("elements".into(), Json::Arr(els))]))
}
