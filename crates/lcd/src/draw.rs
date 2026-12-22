//! Draws a layout: the background, then each element with its panel, glow, shadow, blend and animation.
//! Sizes and effects follow what the web designer drew, so layouts look the same as before.

use crate::effects;
use crate::fonts::{Fonts, Pick, Shaped};
use crate::model::{self, gauge_k, Element, Layout};
use crate::svg;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;
use tiny_skia::*;

/// The time of day for clocks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clock { pub year: i32, pub month: u32, pub day: u32, /** 0 is Sunday */ pub weekday: u32, pub hour: u32, pub minute: u32, pub second: u32 }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit { Cover, Contain, Stretch }

/// Pictures, GIFs and videos of a layout, by their name such as "media/cat.gif". The platform reads them.
pub trait Media {
    /// The picture at this moment (milliseconds since drawing began), w x h, premultiplied.
    fn picture(&mut self, src: &str, w: u32, h: u32, fit: Fit, ms: f64) -> Option<Arc<Pixmap>>;
    /// The picture's aspect, width over height, once read.
    fn aspect(&mut self, src: &str) -> Option<f32>;
    /// Whether it moves by itself (a GIF or video).
    fn moving(&mut self, src: &str) -> bool;
}

/// No pictures at all.
pub struct NoMedia;
impl Media for NoMedia {
    fn picture(&mut self, _: &str, _: u32, _: u32, _: Fit, _: f64) -> Option<Arc<Pixmap>> { None }
    fn aspect(&mut self, _: &str) -> Option<f32> { None }
    fn moving(&mut self, _: &str) -> bool { false }
}

/// A picture size, for making pictures from pixels.
pub fn size(w: u32, h: u32) -> Option<IntSize> { IntSize::from_wh(w, h) }

/// What drawing found out.
#[derive(Clone, Copy, Debug, Default)]
pub struct Drawn {
    /// Something moves by itself, so the layout should be drawn again soon (up to the frame rate).
    pub moving: bool,
    /// What moves needs a smooth frame rate (animations, GIFs, videos); graphs that scroll do well with fewer frames.
    pub lively: bool,
}

struct Kept { elements: Vec<Element>, held: [Option<(u64, u64)>; 14], at: u64, clock: Clock, unit: u32, editor: bool, picture: Pixmap, boxes: Vec<Option<(f32, f32)>>, drawn: Drawn }

#[derive(Default)]
struct GraphState { lo: Option<f64>, hi: Option<f64>, painted: f64, lag: f64, lagged: f64 }

/// Draws layouts, keeping the readings of the last ten minutes for graphs.
pub struct Renderer {
    pub fonts: Fonts,
    start: Instant,
    held: [Option<(f64, f64)>; 14],
    history: Vec<VecDeque<(f64, f64)>>,
    graphs: HashMap<usize, GraphState>,
    slide: Option<(usize, usize, f64)>,
    icons: HashMap<&'static str, Option<Path>>,
    bg_cache: Option<(usize, u32, Arc<Pixmap>)>,
    plain_bg: Option<((Element, u32, u32), Pixmap)>,
    /// A picture of the layout in which nothing moves and readings are made up, for the gallery.
    pub still: bool,
    ms_override: Option<f64>,
    /// Drawn for the editor: an element whose condition is not met is faded, not left out.
    pub editor: bool,
    /// Pixels of the picture for each pixel of the real screen, so the smallest text stays in step when drawn smaller or bigger.
    pub unit: f32,
    /// Leaves the background out, for drawing some elements on their own over a clear picture.
    pub no_bg: bool,
    /// The elements drawn over a moving background, kept while nothing about them changes.
    kept: Option<Kept>,
    /// After drawing: each element's size, stretched but not turned, in pixels of the picture; None when not drawn.
    pub boxes: Vec<Option<(f32, f32)>>,
    /// Shows these elements with this animation, to try it out in the editor.
    pub try_anim: Option<(Vec<usize>, String)>,
}

#[derive(Clone)]
enum Shade { Solid(Color), Linear(Point, Point, Vec<(f32, Color)>), Image(Arc<Pixmap>, Transform) }

#[derive(Clone)]
enum Op { Fill(Path, Shade, FillRule), Stroke(Path, Shade, Stroke) }

/// An element laid out: its box, and what to paint inside it, in its own pixels.
#[derive(Default)]
struct Built { w: f32, h: f32, panel: Vec<Op>, glow: Vec<Op>, plain: Vec<Op>, glow_r: f32, backdrop: Option<(Path, f32)>, /** what glows is cut to this box */ clip: Option<(f32, f32, f32, f32)> }

/// A piece of text of one font and size.
struct Span { text: String, pick: Pick, size: f32, spacing: f32, color: Option<Color>, opacity: f32 }

/// A line of spans, laid out: each span's shape, and the line's width and extent above and below the baseline.
struct Line { parts: Vec<(Shaped, usize)>, width: f32, above: f32, below: f32, spans: Vec<Span> }
impl Line { fn height(&self) -> f32 { self.above + self.below } }

pub fn color(hex: &str) -> Color {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    Color::from_rgba8(p(0), p(2), p(4), 255)
}
fn with_alpha(mut c: Color, a: f32) -> Color { c.set_alpha((c.alpha() * a).clamp(0.0, 1.0)); c }
fn mix(a: Color, b: Color, t: f32) -> Color {
    let l = |x: f32, y: f32| ((x + (y - x) * t) * 255.0).round() / 255.0;
    Color::from_rgba(l(a.red(), b.red()), l(a.green(), b.green()), l(a.blue(), b.blue()), 1.0).unwrap_or(a)
}

/// CSS linear-gradient(angle) across a box: its start and end points.
fn css_line(angle: f32, x: f32, y: f32, w: f32, h: f32) -> (Point, Point) {
    let a = angle.to_radians();
    let (dx, dy) = (a.sin(), -a.cos());
    let len = (w * dx).abs() + (h * dy).abs();
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    (Point::from_xy(cx - dx * len / 2.0, cy - dy * len / 2.0), Point::from_xy(cx + dx * len / 2.0, cy + dy * len / 2.0))
}
fn css_gradient(angle: f32, x: f32, y: f32, w: f32, h: f32, a: Color, b: Color) -> Shade {
    let (p0, p1) = css_line(angle, x, y, w.max(0.01), h.max(0.01));
    Shade::Linear(p0, p1, vec![(0.0, a), (1.0, b)])
}

fn rrect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    // CSS shrinks radii that do not fit, keeping corners round.
    svg::round_rect(&mut pb, x, y, w.max(0.01), h.max(0.01), r.min(w / 2.0).min(h / 2.0));
    pb.finish()
}
fn ellipse_path(x: f32, y: f32, w: f32, h: f32) -> Option<Path> { Rect::from_xywh(x, y, w.max(0.01), h.max(0.01)).and_then(PathBuilder::from_oval) }
/// A circular arc, from angle a0 to a1 in degrees, clockwise on screen from the right.
fn arc_path(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let n = ((a1 - a0).abs() / 45.0).ceil().max(1.0) as usize;
    let step = (a1 - a0) / n as f32;
    let pt = |a: f32| { let t = a.to_radians(); (cx + r * t.cos(), cy + r * t.sin()) };
    let (x0, y0) = pt(a0);
    pb.move_to(x0, y0);
    let k = 4.0 / 3.0 * (step.to_radians() / 4.0).tan();
    let mut a = a0;
    for _ in 0..n {
        let (t0, t1) = (a.to_radians(), (a + step).to_radians());
        let (p0, p3) = ((cx + r * t0.cos(), cy + r * t0.sin()), (cx + r * t1.cos(), cy + r * t1.sin()));
        let (d0, d3) = ((-r * t0.sin(), r * t0.cos()), (-r * t1.sin(), r * t1.cos()));
        pb.cubic_to(p0.0 + k * d0.0, p0.1 + k * d0.1, p3.0 - k * d3.0, p3.1 - k * d3.1, p3.0, p3.1);
        a += step;
    }
    pb.finish()
}
fn line_path(x0: f32, y0: f32, x1: f32, y1: f32) -> Option<Path> { let mut pb = PathBuilder::new(); pb.move_to(x0, y0); pb.line_to(x1, y1); pb.finish() }
fn stroke(width: f32, round: bool) -> Stroke {
    Stroke { width, line_cap: if round { LineCap::Round } else { LineCap::Butt }, line_join: LineJoin::Round, ..Default::default() }
}

/// cubic-bezier(x1, y1, x2, y2) easing at progress t.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let f = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 { let m = (lo + hi) / 2.0; if f(x1, x2, m) < t { lo = m; } else { hi = m; } }
    f(y1, y2, (lo + hi) / 2.0)
}
fn ease_in_out(t: f32) -> f32 { bezier(0.42, 0.0, 0.58, 1.0, t) }
/// A value along keyframes (offset, value), each stretch eased in and out.
fn keyframes(k: &[(f32, f32)], t: f32, linear: bool) -> f32 {
    for w in k.windows(2) {
        if t <= w[1].0 {
            let p = ((t - w[0].0) / (w[1].0 - w[0].0)).clamp(0.0, 1.0);
            let e = if linear { p } else { ease_in_out(p) };
            return w[0].1 + (w[1].1 - w[0].1) * e;
        }
    }
    k.last().map_or(0.0, |l| l.1)
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Formats a time: HH H hh h mm ss a dddd ddd dd d MMMM MMM MM M yyyy yy, 'quoted text'.
pub fn clock_text(fmt: &str, t: &Clock) -> String {
    const TOKENS: [&str; 18] = ["dddd", "ddd", "dd", "d", "MMMM", "MMM", "MM", "M", "yyyy", "yy", "HH", "H", "hh", "h", "mm", "ss", "a", "'"];
    let h12 = if t.hour % 12 == 0 { 12 } else { t.hour % 12 };
    let day = DAYS[t.weekday as usize % 7];
    let month = MONTHS[(t.month.max(1) as usize - 1) % 12];
    let mut out = String::new();
    let mut rest = fmt;
    while !rest.is_empty() {
        if let Some(tok) = TOKENS.iter().find(|k| rest.starts_with(**k)) {
            if *tok == "'" {
                if let Some(end) = rest[1..].find('\'') { out.push_str(&rest[1..1 + end]); rest = &rest[end + 2..]; continue; }
                out.push('\''); rest = &rest[1..]; continue;
            }
            out.push_str(&match *tok {
                "HH" => format!("{:02}", t.hour), "H" => t.hour.to_string(), "hh" => format!("{h12:02}"), "h" => h12.to_string(),
                "mm" => format!("{:02}", t.minute), "ss" => format!("{:02}", t.second), "a" => (if t.hour < 12 { "AM" } else { "PM" }).into(),
                "dddd" => day.into(), "ddd" => day[..3].into(), "dd" => format!("{:02}", t.day), "d" => t.day.to_string(),
                "MMMM" => month.into(), "MMM" => month[..3].into(), "MM" => format!("{:02}", t.month), "M" => t.month.to_string(),
                "yyyy" => t.year.to_string(), "yy" => format!("{:02}", t.year.rem_euclid(100)), _ => String::new(),
            });
            rest = &rest[tok.len()..];
        } else {
            let c = rest.chars().next().unwrap();
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// A reading as text, in the element's unit.
pub fn shown(v: Option<f64>, key: &str, temp_unit: &str, decimals: usize, with_unit: bool) -> String {
    let unit = model::sensor(key).map_or("", |s| s.unit);
    let Some(v) = v else { return format!("--{}", if with_unit && unit == "°C" { "°" } else { "" }) };
    let f = unit == "°C" && temp_unit == "F";
    let t = format!("{:.*}", decimals, if f { v * 9.0 / 5.0 + 32.0 } else { v });
    let t = if t.starts_with('-') && t[1..].chars().all(|c| c == '0' || c == '.') { t[1..].to_string() } else { t };
    if !with_unit { return t; }
    if unit == "°C" { return t + if f { "°F" } else { "°" }; }
    if unit == "%" { t + "%" } else { format!("{t} {unit}") }
}

impl Renderer {
    pub fn new(fonts: Fonts) -> Renderer {
        Renderer { fonts, start: Instant::now(), held: [None; 14], history: (0..14).map(|_| VecDeque::new()).collect(), graphs: HashMap::new(), slide: None,
            icons: HashMap::new(), bg_cache: None, plain_bg: None, still: false, ms_override: None, editor: false, boxes: vec![], try_anim: None, unit: 1.0, no_bg: false, kept: None }
    }

    fn ms(&self) -> f64 { self.ms_override.unwrap_or_else(|| self.start.elapsed().as_secs_f64() * 1000.0) }
    /// Sets the time drawing goes by, for tests. None goes back to the real time.
    pub fn set_time(&mut self, ms: Option<f64>) { self.ms_override = ms; }

    /// New readings, in the order of `model::SENSORS`. About once a second.
    pub fn readings(&mut self, values: &[Option<f64>; 14]) {
        let now = self.ms();
        for (i, v) in values.iter().enumerate() {
            if let Some(v) = v.filter(|v| v.is_finite()) {
                self.held[i] = Some((now, v));
                self.history[i].push_back((now, v));
            }
            while self.history[i].front().is_some_and(|p| now - p.0 > 600_000.0) { self.history[i].pop_front(); }
        }
    }

    /// Made-up readings for the last three minutes, for pictures of layouts and for trying things out.
    pub fn demo_readings(&mut self) {
        let now = self.ms();
        for s in (0..=180).rev() {
            let t = now - s as f64 * 1000.0;
            let v = demo(t + 1.7e12);
            for (i, x) in v.iter().enumerate() { if let Some(x) = x { self.history[i].push_back((t, *x)); self.held[i] = Some((t, *x)); } }
        }
    }

    /// A still picture of a layout with made-up readings, for small pictures of layouts. What is kept for drawing the
    /// layout in use (readings, graphs, pictures) is left as it was.
    pub fn picture_of(&mut self, layout: &Layout, out: &mut Pixmap, media: &mut dyn Media, clock: Clock) {
        let held = self.held;
        let history = std::mem::replace(&mut self.history, (0..14).map(|_| VecDeque::new()).collect());
        let graphs = std::mem::take(&mut self.graphs);
        let (slide, bg, plain, boxes) = (self.slide.take(), self.bg_cache.take(), self.plain_bg.take(), std::mem::take(&mut self.boxes));
        let (still, editor, tried, time) = (self.still, self.editor, self.try_anim.take(), self.ms_override);
        self.still = true;
        self.editor = false;
        self.ms_override = Some(41_000.0);
        self.demo_readings();
        self.draw(layout, out, media, clock);
        self.held = held;
        self.history = history;
        self.graphs = graphs;
        (self.slide, self.bg_cache, self.plain_bg, self.boxes) = (slide, bg, plain, boxes);
        (self.still, self.editor, self.try_anim, self.ms_override) = (still, editor, tried, time);
    }

    /// The reading now. One missing for a moment keeps its last value for up to 5 seconds, so it does not flash "--".
    pub fn read(&self, key: &str) -> Option<f64> {
        let i = model::SENSORS.iter().position(|s| s.key == key)?;
        self.held[i].filter(|h| self.still || self.ms() - h.0 < 5000.0).map(|h| h.1)
    }

    fn history(&self, key: &str) -> &VecDeque<(f64, f64)> {
        let i = model::SENSORS.iter().position(|s| s.key == key).unwrap_or(0);
        &self.history[i]
    }

    /// Text with readings in braces: {cpu.temp}, or {cpu.temp:1} for one decimal.
    fn with_readings(&self, text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(i) = rest.find('{') {
            out.push_str(&rest[..i]);
            let after = &rest[i + 1..];
            if let Some(end) = after.find('}') {
                let inner = &after[..end];
                let (key, dec) = inner.split_once(':').map_or((inner, None), |(k, d)| (k, Some(d)));
                let ok_key = !key.is_empty() && key.chars().all(|c| c.is_ascii_lowercase() || c == '.');
                let ok_dec = dec.is_none_or(|d| d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()));
                if ok_key && ok_dec && model::sensor(key).is_some() {
                    let d = dec.and_then(|d| d.parse::<usize>().ok()).unwrap_or(0).min(2);
                    out.push_str(&shown(self.read(key), key, "C", d, true));
                    rest = &after[end + 1..];
                    continue;
                }
            }
            out.push('{');
            rest = after;
        }
        out.push_str(rest);
        out
    }

    // ---- text ---------------------------------------------------------------------------------

    fn span(&mut self, text: &str, family: &str, weight: f32, italic: bool, size: f32, spacing_em: f32, color: Option<Color>) -> Span {
        let pick = self.fonts.pick(family, weight, italic);
        Span { text: text.to_string(), pick, size, spacing: spacing_em * size, color, opacity: 1.0 }
    }

    /// Lays out spans on a line whose spacing is `lh` times each span's size; `strut` is the block's own font and size.
    fn line(&mut self, spans: Vec<Span>, lh: f32, strut: Option<(Pick, f32)>) -> Line {
        let (mut width, mut above, mut below) = (0.0f32, 0.0f32, 0.0f32);
        let mut ext = |pick: &Pick, size: f32, fonts: &Fonts| {
            let (a, d) = fonts.metrics(pick);
            let (a, d) = (a * size, d * size);
            let half = (lh * size - (a + d)) / 2.0;
            above = above.max(a + half);
            below = below.max(d + half);
        };
        if let Some((p, s)) = strut { ext(&p, s, &self.fonts); }
        let mut parts = vec![];
        for (i, s) in spans.iter().enumerate() {
            if s.text.is_empty() { continue; }
            let shaped = self.fonts.shape(&s.text, s.pick, s.size, s.spacing);
            ext(&s.pick, s.size, &self.fonts);
            width += shaped.width;
            parts.push((shaped, i));
        }
        Line { parts, width, above, below, spans }
    }

    /// Paints a line with its left edge at x and its top at y: fills (and outlines) per span.
    #[allow(clippy::too_many_arguments)]
    fn paint_line(&mut self, out: &mut Vec<Op>, line: &Line, x: f32, y: f32, main: &Shade, outline: Option<(f32, Color)>, opacity: f32) {
        let base = y + line.above;
        let mut at = x;
        for (shaped, i) in &line.parts {
            let s = &line.spans[*i];
            let Some(path) = self.fonts.outline(shaped, at, base) else { at += shaped.width; continue };
            let shade = match s.color { Some(c) => Shade::Solid(with_alpha(c, s.opacity * opacity)), None => fade(main, s.opacity * opacity) };
            if let Some((w, c)) = outline { out.push(Op::Stroke(path.clone(), Shade::Solid(c), stroke(w * 2.0, true))); }
            // A font without a bold of its own is made bolder by drawing round its edge too.
            if Fonts::synth_bold(shaped) { out.push(Op::Stroke(path.clone(), shade.clone(), stroke(s.size / 24.0, true))); }
            out.push(Op::Fill(path, shade, FillRule::Winding));
            at += shaped.width;
        }
    }

    // ---- elements -------------------------------------------------------------------------------

    fn build(&mut self, e: &Element, i: usize, px: f32, media: &mut dyn Media) -> Built {
        let mut b = match e.kind.as_str() {
            "sensor" => self.sensor(e, px),
            "gauge" if e.s("style") == "bar" => self.bar(e, px),
            "gauge" => self.gauge(e, px),
            "graph" => self.graph(e, i, px),
            "text" => { let t = e.s("text").to_string(); let t = if t.contains('{') { self.with_readings(&t) } else { t }; self.text_block(e, &t, px) }
            "clock" => { let c = self.clock_now(); let t = clock_text(e.s("format"), &c); self.text_block(e, &t, px) }
            "shape" => shape(e, px),
            "icon" => self.icon(e, px),
            "image" => image(e, px, media, self.ms()),
            _ => Built::default(),
        };
        if e.b("panel") {
            let (pv, ph) = (e.f("panelPad") * px * 0.6, e.f("panelPad") * px * 0.9);
            let shift = Transform::from_translate(ph, pv);
            for ops in [&mut b.glow, &mut b.plain] { for op in ops.iter_mut() { *op = move_op(op, shift); } }
            if let Some(c) = &mut b.clip { c.0 += ph; c.1 += pv; }
            b.w += 2.0 * ph;
            b.h += 2.0 * pv;
            let r = e.f("panelRadius") * px * 0.6;
            if let Some(p) = rrect_path(0.0, 0.0, b.w, b.h, r) {
                b.panel.push(Op::Fill(p.clone(), Shade::Solid(with_alpha(color(e.s("panelColor")), e.f("panelOpacity"))), FillRule::Winding));
                if e.n("panelBlur") > 0.0 { b.backdrop = Some((p, e.f("panelBlur") * px * 0.3)); }
            }
        }
        b
    }

    fn clock_now(&self) -> Clock { if self.still { Clock { year: 2026, month: 1, day: 5, weekday: 1, hour: 14, minute: 5, second: 0 } } else { CLOCK.with(|c| c.get()) } }

    fn reading_spans(&mut self, e: &Element, v: Option<f64>, size: f32, family: &str, weight: f32, unit_size: f32, plain: Option<Color>) -> Vec<Span> {
        let key = e.s("sensor");
        let d = e.n("decimals") as usize;
        let all = shown(v, key, e.s("tempUnit"), d, e.b("unit"));
        let bare = shown(v, key, e.s("tempUnit"), d, false);
        let unit = all[bare.len()..].to_string();
        let upper = |s: &str| if e.b("upper") { s.to_uppercase() } else { s.to_string() };
        let (italic, sp) = (e.b("italic"), e.f("spacing"));
        let mut spans = vec![self.span(&upper(&format!("{}{}", e.s("prefix"), bare)), family, weight, italic, size, sp, plain)];
        if !unit.is_empty() {
            let c = if e.b("unitOwn") { Some(color(e.s("unitColor"))) } else { plain };
            let mut u = self.span(&upper(&unit), family, weight, italic, size * unit_size, 0.0, c);
            u.spacing = sp * size;
            spans.push(u);
        }
        if !e.s("suffix").is_empty() { spans.push(self.span(&upper(e.s("suffix")), family, weight, italic, size, sp, plain)); }
        spans
    }

    fn warned(e: &Element, v: Option<f64>) -> bool { e.b("warn") && v.is_some_and(|v| v >= e.n("warnAt")) }

    fn sensor(&mut self, e: &Element, px: f32) -> Built {
        let mut b = Built { glow_r: e.f("glow") * px * 0.35, ..Default::default() };
        let v = self.read(e.s("sensor"));
        let warn = Self::warned(e, v);
        let font = e.s("font").to_string();
        let label = e.s("label").to_string();
        let side = !label.is_empty() && matches!(e.s("labelPos"), "left" | "right");
        let lsize = px * e.f("labelSize");
        let lline = (!label.is_empty()).then(|| { let s = self.span(&label, &font, e.f("labelWeight"), false, lsize, 0.04, Some(color(e.s("labelColor")))); let p = s.pick; self.line(vec![s], 1.05, Some((p, lsize))) });
        let main = if warn { Shade::Solid(color(e.s("warnColor"))) } else { Shade::Solid(color(e.s("color"))) };
        let spans = self.reading_spans(e, v, px, &font, e.f("weight"), e.f("unitSize"), None);
        let strut = (spans[0].pick, px);
        let vline = self.line(spans, e.f("lineHeight"), Some(strut));
        let outline = (e.n("outline") > 0.0).then(|| (e.f("outline") * px * 0.5, color(e.s("outlineColor"))));
        let align = e.s("align").to_string();
        let place = |w: f32, lw: f32| match align.as_str() { "left" => 0.0, "right" => w - lw, _ => (w - lw) / 2.0 };
        let (mut vx, mut vy, vw) = (0.0f32, 0.0f32, vline.width);
        let _ = vx;
        if side {
            let l = lline.as_ref().unwrap();
            let gap = px * 0.15;
            b.w = l.width + gap + vw;
            b.h = l.height().max(vline.height());
            let (lx, x2) = if e.s("labelPos") == "right" { (vw + gap, 0.0) } else { (0.0, l.width + gap) };
            vx = x2;
            vy = (b.h - vline.height()) / 2.0;
            self.paint_line(&mut b.plain, l, lx, (b.h - l.height()) / 2.0, &Shade::Solid(Color::WHITE), None, 1.0);
        } else {
            let lw = lline.as_ref().map_or(0.0, |l| l.width);
            b.w = vw.max(lw);
            let gap = px * 0.06;
            if let Some(l) = &lline {
                if e.s("labelPos") == "below" {
                    self.paint_line(&mut b.plain, l, place(b.w, l.width), vline.height() + gap, &Shade::Solid(Color::WHITE), None, 1.0);
                } else {
                    self.paint_line(&mut b.plain, l, place(b.w, l.width), 0.0, &Shade::Solid(Color::WHITE), None, 1.0);
                    vy = l.height() + gap;
                }
                b.h = vline.height() + gap + l.height();
            } else { b.h = vline.height(); }
            vx = place(b.w, vw);
        }
        let main = if e.b("gradient") && !warn { css_gradient(e.f("gradAngle"), if side { vx } else { 0.0 }, vy, if side { vw } else { b.w }, vline.height(), color(e.s("color")), color(e.s("color2"))) } else { main };
        self.paint_line(&mut b.glow, &vline, vx, vy, &main, outline, 1.0);
        b
    }

    fn text_block(&mut self, e: &Element, text: &str, px: f32) -> Built {
        let mut b = Built { glow_r: e.f("glow") * px * 0.35, ..Default::default() };
        let font = e.s("font").to_string();
        let text = if e.b("upper") { text.to_uppercase() } else { text.to_string() };
        let lh = e.f("lineHeight");
        let mut lines = vec![];
        for t in text.split('\n') {
            let s = self.span(t, &font, e.f("weight"), e.b("italic"), px, e.f("spacing"), None);
            let p = s.pick;
            lines.push(self.line(vec![s], lh, Some((p, px))));
        }
        b.w = lines.iter().map(|l| l.width).fold(0.0, f32::max);
        b.h = lines.iter().map(|l| l.height()).sum();
        let main = if e.b("gradient") { css_gradient(e.f("gradAngle"), 0.0, 0.0, b.w, b.h, color(e.s("color")), color(e.s("color2"))) } else { Shade::Solid(color(e.s("color"))) };
        let outline = (e.n("outline") > 0.0).then(|| (e.f("outline") * px * 0.5, color(e.s("outlineColor"))));
        let mut y = 0.0;
        for l in &lines {
            let x = match e.s("align") { "left" => 0.0, "right" => b.w - l.width, _ => (b.w - l.width) / 2.0 };
            self.paint_line(&mut b.glow, l, x, y, &main, outline, 1.0);
            y += l.height();
        }
        b
    }

    fn tint(e: &Element, v: Option<f64>, k: f32) -> Color {
        if Self::warned(e, v) { return color(e.s("warnColor")); }
        if e.b("heat") && k > 0.6 { return mix(color(e.s("color")), color(e.s("color2")), (k - 0.6) / 0.4); }
        color(e.s("color"))
    }

    fn frac(e: &Element, v: Option<f64>) -> f32 {
        let (lo, hi) = (e.n("min"), if e.n("max") > e.n("min") { e.n("max") } else { e.n("min") + 1.0 });
        v.map_or(0.0, |v| ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32)
    }

    fn value_line(&mut self, e: &Element, v: Option<f64>, size: f32) -> Line {
        let font = e.s("font").to_string();
        let warn = Self::warned(e, v);
        let c = if warn { color(e.s("warnColor")) } else { color(e.s("textColor")) };
        let key = e.s("sensor");
        let d = e.n("decimals") as usize;
        let all = shown(v, key, e.s("tempUnit"), d, e.b("unit"));
        let bare = shown(v, key, e.s("tempUnit"), d, false);
        let unit = all[bare.len()..].to_string();
        let mut spans = vec![self.span(&bare, &font, e.f("valueWeight"), false, size, 0.0, Some(c))];
        if !unit.is_empty() {
            let uc = if e.b("unitOwn") { color(e.s("unitColor")) } else { c };
            spans.push(self.span(&unit, &font, e.f("valueWeight"), false, size * e.f("unitSize"), 0.0, Some(uc)));
        }
        let p = spans[0].pick;
        self.line(spans, 1.05, Some((p, size)))
    }

    fn label_line(&mut self, e: &Element, size: f32) -> Line {
        let font = e.s("font").to_string();
        let mut s = self.span(e.s("label"), &font, 700.0, false, size * e.f("labelSize"), 0.04, Some(color(e.s("labelColor"))));
        s.opacity = e.f("labelOpacity");
        let (p, z) = (s.pick, s.size);
        self.line(vec![s], 1.05, Some((p, z)))
    }

    fn gauge(&mut self, e: &Element, px: f32) -> Built {
        let style = e.s("style").to_string();
        let v = self.read(e.s("sensor"));
        let k = Self::frac(e, v);
        let sw = (px * e.f("thickness")).max(1.0);
        let r = (px - sw) / 2.0;
        let sweep = match style.as_str() { "ring" => 360.0, "semi" => 180.0, _ => e.f("sweep") };
        let turn = match style.as_str() { "ring" => -90.0, "semi" => 180.0, _ => 90.0 + (360.0 - sweep) / 2.0 };
        let h = if style == "semi" { px / 2.0 + sw / 2.0 } else { px };
        let mut b = Built { w: px, h, glow_r: e.f("glow") * sw * 2.0 * 0.35, ..Default::default() };
        let c = px / 2.0;
        let mirror = if e.b("reverse") { Transform::from_row(-1.0, 0.0, 0.0, 1.0, px, 0.0) } else { Transform::identity() };
        let round = e.b("round");
        let mut svg_ops = vec![];
        if let Some(p) = arc_path(c, c, r, turn, turn + sweep) { svg_ops.push(Op::Stroke(p, Shade::Solid(with_alpha(color(e.s("track")), e.f("trackOpacity"))), stroke(sw, round))); }
        if k > 0.0 { if let Some(p) = arc_path(c, c, r, turn, turn + sweep * k) { svg_ops.push(Op::Stroke(p, Shade::Solid(Self::tint(e, v, k)), stroke(sw, round))); } }
        let ticks = e.n("ticks") as usize;
        if ticks > 0 {
            let steps = if sweep >= 360.0 { ticks } else { (ticks - 1).max(1) } as f32;
            let (ro, ri) = { let ro = r - sw / 2.0 - px * 0.025; (ro, ro - px * 0.07) };
            for t in 0..ticks {
                let a = (turn + sweep * t as f32 / steps).to_radians();
                if let Some(p) = line_path(c + a.cos() * ri, c + a.sin() * ri, c + a.cos() * ro, c + a.sin() * ro) {
                    svg_ops.push(Op::Stroke(p, Shade::Solid(with_alpha(color(e.s("textColor")), 0.6)), stroke((px * 0.014).max(1.5), true)));
                }
            }
        }
        if e.b("needle") {
            let nw = (px * 0.018).max(1.5);
            let a = (turn + sweep * k).to_radians();
            let len = r - sw * 0.2;
            if let Some(p) = line_path(c, c, c + a.cos() * len, c + a.sin() * len) { svg_ops.push(Op::Stroke(p, Shade::Solid(color(e.s("needleColor"))), stroke(nw, true))); }
            if let Some(p) = PathBuilder::from_circle(c, c, nw * 1.8) { svg_ops.push(Op::Fill(p, Shade::Solid(color(e.s("needleColor"))), FillRule::Winding)); }
        }
        b.glow = svg_ops.iter().map(|op| move_op(op, mirror)).collect();
        // The value and label, stacked in the middle (at the bottom of a half circle).
        let mut lines = vec![];
        let above = e.s("labelPos") == "above";
        let has_label = !e.s("label").is_empty();
        if has_label && above { lines.push(self.label_line(e, px * 0.09)); }
        if e.b("value") { let vs = px * if style == "semi" { 0.22 } else { 0.27 } * e.f("valueSize"); lines.push(self.value_line(e, v, vs)); }
        if has_label && !above { lines.push(self.label_line(e, px * 0.09)); }
        let total: f32 = lines.iter().map(|l| l.height()).sum();
        let mut y = if style == "semi" { h - sw * 0.2 - total } else { (h - total) / 2.0 };
        for l in &lines {
            self.paint_line(&mut b.plain, l, (px - l.width) / 2.0, y, &Shade::Solid(Color::WHITE), None, 1.0);
            y += l.height();
        }
        b
    }

    fn bar(&mut self, e: &Element, px: f32) -> Built {
        let v = self.read(e.s("sensor"));
        let k = Self::frac(e, v);
        let t = (px * e.f("thickness")).max(2.0);
        let mut b = Built { glow_r: e.f("glow") * t * 3.0 * 0.35, ..Default::default() };
        let size = (px * 0.09).max(10.0 * self.unit);
        let label = (!e.s("label").is_empty()).then(|| self.label_line(e, size));
        let value = e.b("value").then(|| self.value_line(e, v, size * e.f("valueSize")));
        let mut row_h = 0.0;
        let mut top = 0.0;
        let gap = 14.0;
        let row_w = label.as_ref().map_or(0.0, |l| l.width) + value.as_ref().map_or(0.0, |l| l.width) + if label.is_some() && value.is_some() { gap } else { 0.0 };
        b.w = px.max(row_w);
        if label.is_some() || value.is_some() {
            let above = label.iter().chain(value.iter()).map(|l| l.above).fold(0.0, f32::max);
            let below = label.iter().chain(value.iter()).map(|l| l.below).fold(0.0, f32::max);
            row_h = above + below;
            if let Some(l) = &label { self.paint_line(&mut b.plain, l, 0.0, above - l.above, &Shade::Solid(Color::WHITE), None, 1.0); }
            if let Some(l) = &value { self.paint_line(&mut b.plain, l, b.w - l.width, above - l.above, &Shade::Solid(Color::WHITE), None, 1.0); }
            top = row_h + t * 0.5;
        }
        b.h = top + t;
        let _ = row_h;
        let rad = if e.b("round") { t / 2.0 } else { 0.0 };
        if let Some(p) = rrect_path(0.0, top, px, t, rad) { b.glow.push(Op::Fill(p, Shade::Solid(with_alpha(color(e.s("track")), e.f("trackOpacity"))), FillRule::Winding)); }
        let fw = k * px;
        if fw > 0.0 {
            let x = if e.b("reverse") { px - fw } else { 0.0 };
            let r = rad.min(fw / 2.0);
            let mut pb = PathBuilder::new();
            svg::round_rect_xy(&mut pb, x, top, fw, t, r, if fw < t && rad > 0.0 { r } else { rad });
            if let Some(p) = pb.finish() { b.glow.push(Op::Fill(p, Shade::Solid(Self::tint(e, v, k)), FillRule::Winding)); }
        }
        b
    }

    fn graph(&mut self, e: &Element, i: usize, px: f32) -> Built {
        let (w, h) = (px, px / e.f("aspect"));
        let sw = (e.f("thickness") * px).max(1.0);
        let mut b = Built { w, h, glow_r: e.f("glow") * h * 0.3 * 0.35, ..Default::default() };
        let tc = color(e.s("textColor"));
        if e.b("grid") {
            for k in 1..4 {
                let kf = k as f32 / 4.0;
                for p in [line_path(0.0, h * kf, w, h * kf), line_path(w * kf, 0.0, w * kf, h)].into_iter().flatten() {
                    b.glow.push(Op::Stroke(p, Shade::Solid(with_alpha(tc, 0.12)), stroke(1.0, false)));
                }
            }
        }
        let key = e.s("sensor").to_string();
        let span_ms = e.n("seconds") * 1000.0;
        let flow = e.b("flow") && !self.still;
        let now_real = self.ms();
        let all: Vec<(f64, f64)> = self.history(&key).iter().copied().collect();
        let st = self.graphs.entry(i).or_insert_with(|| GraphState { lag: 2300.0, ..Default::default() });
        let mut now = now_real;
        if flow {
            let recent = &all[all.len().saturating_sub(9)..];
            let gaps = recent.windows(2).map(|p| p[1].0 - p[0].0).fold(1000.0f64, f64::max);
            let want = (gaps * 2.3).clamp(2300.0, 8000.0);
            let k = if st.lagged > 0.0 { 1.0 - (-(now_real - st.lagged) / if want > st.lag { 300.0 } else { 4000.0 }).exp() } else { 1.0 };
            st.lag += (want - st.lag) * k;
            st.lagged = now_real;
            now -= st.lag;
            if let Some(l) = all.last() { now = now.min(l.0); }
        }
        let calm = match e.s("smooth") { "soft" => 1, "calmest" => 3, _ => 0 };
        let mut pts: Vec<(f64, f64)> = all.iter().copied().filter(|p| now - p.0 <= span_ms + 2000.0 * (calm as f64 + 1.0)).collect();
        if calm > 0 {
            let src = pts.clone();
            pts = src.iter().enumerate().map(|(i, p)| { let near = &src[i.saturating_sub(calm)..(i + calm + 1).min(src.len())]; (p.0, near.iter().map(|q| q.1).sum::<f64>() / near.len() as f64) }).collect();
        }
        let ahead: Vec<f64> = pts.iter().filter(|p| p.0 > now).map(|p| p.1).collect();
        let mut cut: isize = -1;
        let last = match all.last() { Some(l) if now_real - l.0 < 5000.0 || self.still => Some(l.1), _ => pts.last().map(|p| p.1) };
        if flow {
            if let Some(after) = pts.iter().position(|p| p.0 > now) {
                if after == 0 { pts.clear(); } else { pts.truncate(after + 2); cut = after as isize; }
            }
        }
        let c = if Self::warned(e, last) { color(e.s("warnColor")) } else { color(e.s("color")) };
        // The label and value along the top.
        let top = if e.b("value") || !e.s("label").is_empty() { (h * 0.6).min(h * 0.28 * e.f("textSize")) } else { sw };
        if e.b("value") || !e.s("label").is_empty() {
            let size = (px * 0.05 * e.f("textSize")).max(10.0 * self.unit);
            let font = e.s("font").to_string();
            let l = self.span(e.s("label"), &font, 600.0, false, size, 0.0, Some(tc));
            let p = l.pick;
            let ll = self.line(vec![l], 1.05, Some((p, size)));
            self.paint_line(&mut b.plain, &ll, 0.0, 0.0, &Shade::Solid(tc), None, 1.0);
            if e.b("value") {
                let t = shown(last, &key, e.s("tempUnit"), e.n("decimals") as usize, true);
                let s = self.span(&t, &font, 600.0, false, size, 0.0, Some(tc));
                let vl = self.line(vec![s], 1.05, Some((p, size)));
                self.paint_line(&mut b.plain, &vl, w - vl.width, 0.0, &Shade::Solid(tc), None, 1.0);
            }
        }
        if pts.len() < 2 || cut == 0 { return b; }
        let st = self.graphs.get_mut(&i).unwrap();
        let (mut lo, mut hi) = (e.n("min"), e.n("max"));
        if e.b("auto") {
            let seen: Vec<f64> = pts.iter().filter(|p| now - p.0 <= span_ms).map(|p| p.1).chain(ahead.iter().copied()).collect();
            if !seen.is_empty() {
                lo = seen.iter().copied().fold(f64::INFINITY, f64::min);
                hi = seen.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let pad = ((hi - lo) * 0.15).max(1.0);
                lo -= pad; hi += pad;
            }
            let k = if st.lo.is_none() || self.still { 1.0 } else { 1.0 - (-(now_real - st.painted) / 350.0).exp() };
            st.painted = now_real;
            let l2 = st.lo.map_or(lo, |s| s + (lo - s) * k);
            let h2 = st.hi.map_or(hi, |s| s + (hi - s) * k);
            st.lo = Some(l2); st.hi = Some(h2);
            lo = l2; hi = h2;
        }
        if hi <= lo { hi = lo + 1.0; }
        let (wf, hf, topf, swf) = (w as f64, h as f64, top as f64, sw as f64);
        let xy: Vec<(f64, f64)> = pts.iter().map(|p| (wf - (now - p.0) / span_ms * wf, topf + (1.0 - ((p.1 - lo) / (hi - lo)).clamp(0.0, 1.0)) * (hf - topf - swf))).collect();
        let lim = |y: f64| y.clamp(topf, hf - swf);
        let lerp = |p: (f64, f64), q: (f64, f64), t: f64| (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
        let smooth = e.s("smooth") != "off";
        let mut pb = PathBuilder::new();
        let mut ab = PathBuilder::new();
        pb.move_to(xy[0].0 as f32, xy[0].1 as f32);
        ab.move_to(xy[0].0 as f32, xy[0].1 as f32);
        let mut end = xy[0];
        let upto = if cut > 0 { cut as usize } else { xy.len() - 1 };
        let mut ymin = xy[0].1;
        for i in 1..=upto.min(xy.len() - 1) {
            let (bp, cp) = (xy[i - 1], xy[i]);
            let mut q = [bp, bp, cp, cp];
            if smooth {
                let (a, d2) = (xy[i.saturating_sub(2)], xy[(i + 1).min(xy.len() - 1)]);
                q = [bp, (bp.0 + (cp.0 - a.0) / 6.0, lim(bp.1 + (cp.1 - a.1) / 6.0)), (cp.0 - (d2.0 - bp.0) / 6.0, lim(cp.1 - (d2.1 - bp.1) / 6.0)), cp];
            }
            if i as isize == cut {
                // The last piece, cut where it meets the right edge.
                let at = |t: f64| { let r = lerp(q[1], q[2], t); let m1 = lerp(lerp(q[0], q[1], t), r, t); let m2 = lerp(r, lerp(q[2], q[3], t), t); (m1, m2, lerp(m1, m2, t)) };
                let (mut l2, mut h2) = (0.0, 1.0);
                for _ in 0..16 { let t = (l2 + h2) / 2.0; if at(t).2 .0 < wf { l2 = t; } else { h2 = t; } }
                let t = l2;
                let q1 = lerp(q[0], q[1], t);
                let (m1, _, e2) = at(t);
                q = [bp, q1, m1, e2];
            }
            for pb in [&mut pb, &mut ab] {
                if smooth { pb.cubic_to(q[1].0 as f32, q[1].1 as f32, q[2].0 as f32, q[2].1 as f32, q[3].0 as f32, q[3].1 as f32); } else { pb.line_to(q[3].0 as f32, q[3].1 as f32); }
            }
            ymin = ymin.min(q[1].1).min(q[2].1).min(q[3].1);
            end = q[3];
        }
        let Some(line) = pb.finish() else { return b };
        // Old readings slide out at the left edge, cut off there.
        b.clip = Some((0.0, -sw * 2.0, w, h + sw * 4.0));
        if e.b("fill") {
            ab.line_to(end.0 as f32, h);
            ab.line_to(xy[0].0 as f32, h);
            ab.close();
            if let Some(area) = ab.finish() {
                let g = Shade::Linear(Point::from_xy(0.0, ymin as f32), Point::from_xy(0.0, h), vec![(0.0, with_alpha(c, e.f("fillOpacity"))), (1.0, with_alpha(c, 0.0))]);
                b.glow.push(Op::Fill(area, g, FillRule::Winding));
            }
        }
        b.glow.push(Op::Stroke(line, Shade::Solid(c), Stroke { width: sw, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }));
        b
    }

    fn icon(&mut self, e: &Element, px: f32) -> Built {
        let key = model::ICONS.iter().find(|i| i.0 == e.s("icon")).map_or("cpu", |i| i.0);
        let path = self.icons.entry(key).or_insert_with(|| svg::icon_path(model::icon(key).unwrap_or(""))).clone();
        let mut b = Built { w: px, h: px, glow_r: e.f("glow") * px * 0.35, ..Default::default() };
        let k = px / 24.0;
        if let Some(p) = path.and_then(|p| p.transform(Transform::from_scale(k, k))) {
            b.glow.push(Op::Stroke(p, Shade::Solid(color(e.s("color"))), Stroke { width: e.f("stroke") * k, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }));
        }
        b
    }

    // ---- the whole layout -----------------------------------------------------------------------

    /// Draws the layout onto `out` (its size is the screen's), with the time of day for clocks.
    pub fn draw(&mut self, layout: &Layout, out: &mut Pixmap, media: &mut dyn Media, clock: Clock) -> Drawn {
        CLOCK.with(|c| c.set(clock));
        let mut drawn = Drawn::default();
        let ms = self.ms();
        if !self.no_bg { self.background(layout, out, media, ms, &mut drawn); }
        // Over a moving background (a video or GIF) the elements mostly stay as they are: they are drawn into a picture of
        // their own, kept, and put over each new frame. They are drawn again when the layout, a reading or the clock changes,
        // and ten times a second while a graph scrolls. Not for blends and blurs, which need what is behind them.
        let keep = drawn.moving && !self.no_bg && !self.still && self.try_anim.is_none() && layout.elements.iter().all(|e| e.b("hidden")
            || (matches!(e.s("blend"), "" | "normal") && e.n("panelBlur") <= 0.0 && e.s("anim") == "none" && !(e.kind == "image" && !e.s("src").is_empty() && media.moving(e.s("src")))));
        if !keep { self.kept = None; return self.elements(layout, out, media, ms, drawn); }
        let flows = layout.elements.iter().any(|e| !e.b("hidden") && e.kind == "graph" && e.b("flow"));
        let at = if flows { (ms / 100.0).floor() * 100.0 } else { (ms / 1000.0).floor() * 1000.0 };
        let held = self.held.map(|h| h.map(|(t, v)| (t.to_bits(), v.to_bits())));
        let same = self.kept.as_ref().is_some_and(|k| k.elements == layout.elements && k.held == held && k.at == at.to_bits() && k.clock == clock
            && k.unit == self.unit.to_bits() && k.editor == self.editor && k.picture.width() == out.width() && k.picture.height() == out.height());
        if !same {
            let Some(mut picture) = Pixmap::new(out.width(), out.height()) else { return self.elements(layout, out, media, ms, drawn) };
            let real = self.ms_override;
            self.ms_override = Some(at);
            let d = self.elements(layout, &mut picture, media, at, Drawn::default());
            self.ms_override = real;
            self.kept = Some(Kept { elements: layout.elements.clone(), held, at: at.to_bits(), clock, unit: self.unit.to_bits(), editor: self.editor, picture, boxes: self.boxes.clone(), drawn: d });
        }
        let k = self.kept.as_ref().unwrap();
        effects::over(out, &k.picture, 0, 0, 1.0);
        self.boxes.clone_from(&k.boxes);
        drawn.moving |= k.drawn.moving;
        drawn.lively |= k.drawn.lively;
        drawn
    }

    /// Draws the elements of a layout over what is in `out`.
    fn elements(&mut self, layout: &Layout, out: &mut Pixmap, media: &mut dyn Media, ms: f64, mut drawn: Drawn) -> Drawn {
        let (w, h) = (out.width() as f32, out.height() as f32);
        let m = w.min(h);
        self.boxes.clear();
        self.boxes.resize(layout.elements.len(), None);
        for (i, e) in layout.elements.iter().enumerate() {
            if e.b("hidden") { continue; }
            let mut faded = false;
            if e.s("when") != "always" {
                let v = self.read(e.s("whenSensor"));
                let on = v.is_some_and(|v| if e.s("when") == "above" { v >= e.n("whenAt") } else { v < e.n("whenAt") });
                if !on && !self.editor { continue; }
                faded = !on;
            }
            if e.kind == "graph" && e.b("flow") && !self.still { drawn.moving = true; }
            if e.kind == "image" && !e.s("src").is_empty() && media.moving(e.s("src")) && !self.still { drawn.moving = true; drawn.lively = true; }
            let px = e.f("size") * m / if e.kind == "gauge" { gauge_k(e.s("style")) as f32 } else { 1.0 };
            let built = self.build(e, i, px, media);
            let clip = built.clip;
            self.boxes[i] = Some((built.w * e.f("sx"), built.h * e.f("sy")));
            // Where it goes: centered on its place, turned, stretched, mirrored and animated about its middle.
            let (mut opacity, mut scale, mut rot, mut lift) = (e.f("opacity"), 1.0f32, 0.0f32, 0.0f32);
            let tried = self.try_anim.as_ref().filter(|t| t.0.contains(&i)).map(|t| t.1.clone());
            let anim = tried.as_deref().unwrap_or(e.s("anim"));
            if anim != "none" && !self.still {
                drawn.moving = true;
                drawn.lively = true;
                let period = e.n("animTime") * 1000.0;
                let t = ((ms % period) / period) as f32;
                let base = e.f("opacity");
                match anim {
                    "pulse" => scale = keyframes(&[(0.0, 1.0), (0.5, 1.08), (1.0, 1.0)], t, false),
                    "breathe" => opacity = keyframes(&[(0.0, base), (0.5, 0.35), (1.0, base)], t, false),
                    "blink" => opacity = keyframes(&[(0.0, base), (0.5, 0.0), (1.0, base)], t, false),
                    "float" => lift = keyframes(&[(0.0, 0.0), (0.5, -0.08), (1.0, 0.0)], t, false) * built.h,
                    "spin" => rot = keyframes(&[(0.0, 0.0), (1.0, 360.0)], t, true),
                    "sway" => rot = keyframes(&[(0.0, 0.0), (0.25, -6.0), (0.75, 6.0), (1.0, 0.0)], t, false),
                    _ => {}
                }
            }
            let (fx, fy) = match e.s("flip") { "h" => (-1.0, 1.0), "v" => (1.0, -1.0), "both" => (-1.0, -1.0), _ => (1.0, 1.0) };
            let t = Transform::from_translate(e.f("x") * w, e.f("y") * h + lift)
                .pre_concat(Transform::from_rotate(rot))
                .pre_concat(Transform::from_scale(fx * scale, fy * scale))
                .pre_concat(Transform::from_rotate(e.f("rot")))
                .pre_concat(Transform::from_scale(e.f("sx"), e.f("sy")))
                .pre_translate(-built.w / 2.0, -built.h / 2.0);
            if faded { opacity *= 0.25; }
            self.composite(e, px, &built, t, opacity, clip, out);
        }
        drawn
    }

    fn background(&mut self, layout: &Layout, out: &mut Pixmap, media: &mut dyn Media, ms: f64, drawn: &mut Drawn) {
        let bg = &layout.background;
        let (w, h) = (out.width() as f32, out.height() as f32);
        let full = Rect::from_xywh(0.0, 0.0, w, h).unwrap();
        // A plain or gradient background is the same every time: kept, and copied.
        let plain = matches!(bg.s("type"), "color" | "gradient") || (bg.s("type") == "media" && bg.s("media").is_empty()) || (bg.s("type") == "slides" && bg.list("slides").is_empty());
        if plain {
            if let Some((key, pic)) = &self.plain_bg { if *key == (bg.clone(), out.width(), out.height()) { out.data_mut().copy_from_slice(pic.data()); return; } }
        }
        let mut paint = Paint::default();
        if bg.s("type") == "gradient" {
            let (c1, c2) = (color(bg.s("color")), color(bg.s("color2")));
            paint.shader = if bg.b("radial") {
                let r = (w * w + h * h).sqrt() / 2.0;
                RadialGradient::new(Point::from_xy(w / 2.0, h / 2.0), 0.0, Point::from_xy(w / 2.0, h / 2.0), r, vec![GradientStop::new(0.0, c2), GradientStop::new(1.0, c1)], SpreadMode::Pad, Transform::identity())
                    .unwrap_or(Shader::SolidColor(c1))
            } else {
                let (p0, p1) = css_line(bg.f("angle"), 0.0, 0.0, w, h);
                LinearGradient::new(p0, p1, vec![GradientStop::new(0.0, c1), GradientStop::new(1.0, c2)], SpreadMode::Pad, Transform::identity()).unwrap_or(Shader::SolidColor(c1))
            };
        } else { paint.set_color(color(bg.s("color"))); }
        out.fill_rect(full, &paint, Transform::identity(), None);
        let fit = match bg.s("fit") { "contain" => Fit::Contain, "stretch" => Fit::Stretch, _ => Fit::Cover };
        let pics: Vec<String> = match bg.s("type") {
            "media" if !bg.s("media").is_empty() => vec![bg.s("media").to_string()],
            "slides" => bg.list("slides").to_vec(),
            _ => vec![],
        };
        if !pics.is_empty() {
            // Which slide shows goes by the clock; a new one fades in over a second.
            let n = pics.len();
            let which = if n > 1 && !self.still { ((ms / (bg.n("interval") * 1000.0)).floor() as usize) % n } else { 0 };
            let (cur, prev, since) = match self.slide { Some((c, p, s)) if c == which && n > 1 => (c, p, s), Some((c, _, _)) if n > 1 && c != which && c < n => (which, c, ms), _ => (which, which, ms - 10_000.0) };
            self.slide = Some((cur, prev, since));
            let k = ((ms - since) / 1000.0).clamp(0.0, 1.0) as f32;
            let k = bezier(0.25, 0.1, 0.25, 1.0, k);
            if k < 1.0 { drawn.moving = true; drawn.lively = true; }
            let blur = bg.f("blur") * w.min(h) * 0.04;
            let mut order = vec![];
            if k < 1.0 && prev != cur { order.push((prev, 1.0 - k)); }
            order.push((cur, if prev != cur { k } else { 1.0 }));
            order.sort_by_key(|o| o.0);
            for (idx, alpha) in order {
                let src = &pics[idx.min(n - 1)];
                if media.moving(src) && !self.still { drawn.moving = true; drawn.lively = true; }
                let Some(pic) = media.picture(src, w as u32, h as u32, fit, ms) else { continue };
                let pic = if blur > 0.3 { self.blurred(&pic, blur) } else { pic };
                let t = if blur > 0.3 { Transform::from_translate(w / 2.0, h / 2.0).pre_scale(1.06, 1.06).pre_translate(-w / 2.0, -h / 2.0) } else { Transform::identity() };
                // A picture made at the screen's size (as videos and GIFs are) is copied over as it is, which is much faster.
                if pic.width() == out.width() && pic.height() == out.height() && t == Transform::identity() { effects::over(out, &pic, 0, 0, alpha); continue; }
                let p = Paint { shader: Pattern::new(pic.as_ref().as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, alpha, t), ..Default::default() };
                out.fill_rect(full, &p, Transform::identity(), None);
            }
        }
        if bg.n("dim") > 0.0 {
            let mut p = Paint::default();
            p.set_color(Color::from_rgba(0.0, 0.0, 0.0, bg.f("dim")).unwrap());
            out.fill_rect(full, &p, Transform::identity(), None);
        }
        if plain { self.plain_bg = Some(((bg.clone(), out.width(), out.height()), out.clone())); }
    }

    fn blurred(&mut self, pic: &Arc<Pixmap>, sigma: f32) -> Arc<Pixmap> {
        let key = Arc::as_ptr(pic) as usize;
        if let Some((k, s, b)) = &self.bg_cache { if *k == key && *s == sigma.to_bits() { return b.clone(); } }
        let mut copy = (**pic).clone();
        effects::blur_pixmap(&mut copy, sigma, true);
        let b = Arc::new(copy);
        self.bg_cache = Some((key, sigma.to_bits(), b.clone()));
        b
    }

    #[allow(clippy::too_many_arguments)]
    fn composite(&mut self, e: &Element, px: f32, b: &Built, t: Transform, opacity: f32, clip: Option<(f32, f32, f32, f32)>, out: &mut Pixmap) {
        let s = (t.sx * t.sy - t.kx * t.ky).abs().sqrt().max(0.01);
        let glow = e.n("glow") > 0.0 && b.glow_r > 0.0;
        let shadow = e.b("shadow");
        let blend = match e.s("blend") { "screen" => BlendMode::Screen, "lighten" => BlendMode::Lighten, "overlay" => BlendMode::Overlay, "multiply" => BlendMode::Multiply, "difference" => BlendMode::Difference, _ => BlendMode::SourceOver };
        let layered = glow || shadow || opacity < 0.999 || blend != BlendMode::SourceOver || b.backdrop.is_some();
        if !layered {
            draw_ops(out, &b.panel, t, None);
            draw_ops(out, &b.glow, t, clip);
            draw_ops(out, &b.plain, t, None);
            return;
        }
        // The element's own picture, over the part of the screen it can reach.
        let glow_sigma = if glow { b.glow_r / 2.0 * s } else { 0.0 };
        let (sdx, sdy) = if shadow { let (x, y) = (e.f("shadowX") * px, e.f("shadowY") * px); (t.sx * x + t.kx * y, t.ky * x + t.sy * y) } else { (0.0, 0.0) };
        let shadow_sigma = if shadow { e.f("shadowBlur") * px * 0.25 / 2.0 * s } else { 0.0 };
        let margin = 3.0 * (glow_sigma + shadow_sigma) + sdx.abs().max(sdy.abs()) + 2.0;
        let Some(ink) = ink_bounds([&b.panel, &b.glow, &b.plain], t) else { return };
        let x0 = (ink.left() - margin).floor().max(0.0);
        let y0 = (ink.top() - margin).floor().max(0.0);
        let x1 = (ink.right() + margin).ceil().min(out.width() as f32);
        let y1 = (ink.bottom() + margin).ceil().min(out.height() as f32);
        if x1 <= x0 || y1 <= y0 { return; }
        let (lw, lh) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let Some(mut layer) = Pixmap::new(lw, lh) else { return };
        let lt = t.post_translate(-x0, -y0);
        if let Some((path, r)) = &b.backdrop {
            // Blur behind the panel: what is drawn so far, blurred, inside the panel's shape.
            // Only what is behind the panel itself counts, its edges repeated outwards, as browsers do it.
            let bb = path.clone().transform(t).map(|p| p.bounds());
            let area = bb.and_then(|bb| IntRect::from_ltrb(bb.left().floor().max(0.0) as i32, bb.top().floor().max(0.0) as i32,
                bb.right().ceil().min(out.width() as f32) as i32, bb.bottom().ceil().min(out.height() as f32) as i32));
            if let Some(area) = area {
                if let Some(mut behind) = out.clone_rect(area) {
                    effects::blur_pixmap(&mut behind, r * s, true);
                    let at = Transform::from_translate(area.x() as f32 - x0, area.y() as f32 - y0);
                    let p = Paint { shader: Pattern::new(behind.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, 1.0, at), ..Default::default() };
                    layer.fill_path(path, &p, FillRule::Winding, lt, None);
                }
            }
        }
        draw_ops(&mut layer, &b.panel, lt, None);
        if glow {
            if let Some(mut g) = Pixmap::new(lw, lh) {
                draw_ops(&mut g, &b.glow, lt, clip);
                let gc = color(e.s("glowColor"));
                if let Some(halo) = effects::shadow_of(&g, glow_sigma, 0, 0, [gc.red(), gc.green(), gc.blue(), 1.0]) {
                    if b.panel.is_empty() && b.backdrop.is_none() { layer = halo; } else { effects::over(&mut layer, &halo, 0, 0, 1.0); }
                }
                effects::over(&mut layer, &g, 0, 0, 1.0);
            }
        } else { draw_ops(&mut layer, &b.glow, lt, clip); }
        draw_ops(&mut layer, &b.plain, lt, None);
        let layer = if shadow {
            let sc = color(e.s("shadowColor"));
            match effects::shadow_of(&layer, shadow_sigma, sdx.round() as i32, sdy.round() as i32, [sc.red(), sc.green(), sc.blue(), 1.0]) {
                Some(mut sh) => { effects::over(&mut sh, &layer, 0, 0, 1.0); sh }
                None => layer,
            }
        } else { layer };
        if blend == BlendMode::SourceOver { effects::over(out, &layer, x0 as i32, y0 as i32, opacity); }
        else { out.draw_pixmap(x0 as i32, y0 as i32, layer.as_ref(), &PixmapPaint { opacity, blend_mode: blend, quality: FilterQuality::Nearest }, Transform::identity(), None); }
    }
}

thread_local! {
    static CLOCK: std::cell::Cell<Clock> = std::cell::Cell::new(Clock::default());
}

fn fade(s: &Shade, a: f32) -> Shade {
    if a >= 0.999 { return s.clone(); }
    match s {
        Shade::Solid(c) => Shade::Solid(with_alpha(*c, a)),
        Shade::Linear(p0, p1, stops) => Shade::Linear(*p0, *p1, stops.iter().map(|(o, c)| (*o, with_alpha(*c, a))).collect()),
        other => other.clone(),
    }
}

fn move_op(op: &Op, t: Transform) -> Op {
    let mv = |p: &Path| p.clone().transform(t).unwrap_or_else(|| p.clone());
    let sh = |s: &Shade| match s {
        Shade::Linear(a, b, st) => { let (mut a, mut b) = (*a, *b); t.map_point(&mut a); t.map_point(&mut b); Shade::Linear(a, b, st.clone()) }
        Shade::Image(p, it) => Shade::Image(p.clone(), it.post_concat(t)),
        s => s.clone(),
    };
    match op {
        Op::Fill(p, s, r) => Op::Fill(mv(p), sh(s), *r),
        Op::Stroke(p, s, st) => { let k = (t.sx * t.sy - t.kx * t.ky).abs().sqrt(); let mut st = st.clone(); st.width *= k; Op::Stroke(mv(p), sh(s), st) }
    }
}

/// Where the ops paint on the screen, at most.
fn ink_bounds(lists: [&Vec<Op>; 3], t: Transform) -> Option<Rect> {
    let (mut l, mut tp, mut r, mut bt) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for op in lists.into_iter().flatten() {
        let (path, grow) = match op { Op::Fill(p, ..) => (p, 0.0), Op::Stroke(p, _, st) => (p, st.width / 2.0 + st.width * 0.5) };
        let bb = path.bounds();
        let k = (t.sx * t.sy - t.kx * t.ky).abs().sqrt();
        let corners = [(bb.left(), bb.top()), (bb.right(), bb.top()), (bb.left(), bb.bottom()), (bb.right(), bb.bottom())];
        for (x, y) in corners {
            let mut p = Point::from_xy(x, y);
            t.map_point(&mut p);
            let g = grow * k + 1.0;
            l = l.min(p.x - g); tp = tp.min(p.y - g); r = r.max(p.x + g); bt = bt.max(p.y + g);
        }
    }
    Rect::from_ltrb(l, tp, r, bt)
}

fn draw_ops(out: &mut Pixmap, ops: &[Op], t: Transform, clip: Option<(f32, f32, f32, f32)>) {
    let mask = clip.and_then(|(x, y, w, h)| {
        let mut m = Mask::new(out.width(), out.height())?;
        let r = Rect::from_xywh(x, y, w, h)?;
        m.fill_path(&PathBuilder::from_rect(r), FillRule::Winding, true, t);
        Some(m)
    });
    for op in ops {
        let (path, shade) = match op { Op::Fill(p, s, _) | Op::Stroke(p, s, _) => (p, s) };
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        match shade {
            Shade::Solid(c) => paint.set_color(*c),
            Shade::Linear(a, b, stops) => {
                paint.shader = LinearGradient::new(*a, *b, stops.iter().map(|(o, c)| GradientStop::new(*o, *c)).collect(), SpreadMode::Pad, Transform::identity())
                    .unwrap_or(Shader::SolidColor(stops.first().map_or(Color::WHITE, |s| s.1)));
            }
            Shade::Image(pic, it) => paint.shader = Pattern::new(pic.as_ref().as_ref(), SpreadMode::Pad, FilterQuality::Bicubic, 1.0, *it),
        }
        match op {
            Op::Fill(_, _, rule) => out.fill_path(path, &paint, *rule, t, mask.as_ref()),
            Op::Stroke(_, _, st) => out.stroke_path(path, &paint, st, t, mask.as_ref()),
        }
    }
}

fn shape(e: &Element, px: f32) -> Built {
    let kind = e.s("shape");
    let w = px;
    let h = if kind == "line" { ((if e.n("border") > 0.0 { e.f("border") } else { 0.015 }) * px).max(1.0) } else { px / e.f("aspect") };
    let mut b = Built { w, h, glow_r: e.f("glow") * px * 0.3 * 0.35, ..Default::default() };
    let c = color(e.s("color"));
    let fill = if e.b("gradient") { css_gradient(e.f("angle"), 0.0, 0.0, w, h, c, color(e.s("color2"))) } else { Shade::Solid(c) };
    match kind {
        "ring" => {
            let bw = ((if e.n("border") > 0.0 { e.f("border") } else { 0.06 }) * px).max(1.0);
            let mut pb = PathBuilder::new();
            if let Some(r) = Rect::from_xywh(0.0, 0.0, w, h) { pb.push_oval(r); }
            if let Some(r) = Rect::from_xywh(bw, bw, (w - 2.0 * bw).max(0.01), (h - 2.0 * bw).max(0.01)) { pb.push_oval(r); }
            if let Some(p) = pb.finish() { b.glow.push(Op::Fill(p, Shade::Solid(c), FillRule::EvenOdd)); }
        }
        "ellipse" => {
            if let Some(p) = ellipse_path(0.0, 0.0, w, h) { b.glow.push(Op::Fill(p, fill, FillRule::Winding)); }
            let bw = e.f("border") * px;
            if bw > 0.0 {
                let mut pb = PathBuilder::new();
                if let Some(r) = Rect::from_xywh(0.0, 0.0, w, h) { pb.push_oval(r); }
                if let Some(r) = Rect::from_xywh(bw, bw, (w - 2.0 * bw).max(0.01), (h - 2.0 * bw).max(0.01)) { pb.push_oval(r); }
                if let Some(p) = pb.finish() { b.glow.push(Op::Fill(p, Shade::Solid(color(e.s("borderColor"))), FillRule::EvenOdd)); }
            }
        }
        "line" => { if let Some(p) = rrect_path(0.0, 0.0, w, h, h / 2.0) { b.glow.push(Op::Fill(p, fill, FillRule::Winding)); } }
        _ => {
            let r = (e.f("radius") * w.min(h) * 2.0).min(w / 2.0).min(h / 2.0);
            if let Some(p) = rrect_path(0.0, 0.0, w, h, r) { b.glow.push(Op::Fill(p, fill, FillRule::Winding)); }
            let bw = e.f("border") * px;
            if bw > 0.0 {
                let mut pb = PathBuilder::new();
                svg::round_rect(&mut pb, 0.0, 0.0, w, h, r);
                svg::round_rect(&mut pb, bw, bw, (w - 2.0 * bw).max(0.01), (h - 2.0 * bw).max(0.01), (r - bw).max(0.0));
                if let Some(p) = pb.finish() { b.glow.push(Op::Fill(p, Shade::Solid(color(e.s("borderColor"))), FillRule::EvenOdd)); }
            }
        }
    }
    b
}

fn image(e: &Element, px: f32, media: &mut dyn Media, ms: f64) -> Built {
    let src = e.s("src");
    let mut b = Built { w: px, h: px * 0.6, glow_r: e.f("glow") * px * 0.3 * 0.35, ..Default::default() };
    if src.is_empty() { return b; }
    let bw = e.f("border") * px;
    let round = e.b("round");
    let aspect = media.aspect(src).unwrap_or(1.0).max(0.01);
    let (w, h) = if round { (px, px) } else { let cw = (px - 2.0 * bw).max(1.0); (px, cw / aspect + 2.0 * bw) };
    b.w = w;
    b.h = h;
    let (cw, ch) = ((w - 2.0 * bw).max(1.0), (h - 2.0 * bw).max(1.0));
    let outer = if round { w / 2.0 } else { e.f("radius") * px };
    let inner = (outer - bw).max(0.0);
    let (iw, ih) = (cw.round().max(1.0) as u32, ch.round().max(1.0) as u32);
    if let Some(pic) = media.picture(src, iw, ih, if round { Fit::Cover } else { Fit::Stretch }, ms) {
        let mut pic = pic;
        if (e.n("saturate") - 1.0).abs() > 1e-3 || (e.n("bright") - 1.0).abs() > 1e-3 {
            let mut c = (*pic).clone();
            effects::saturate_brightness(&mut c, e.f("saturate"), e.f("bright"));
            pic = Arc::new(c);
        }
        let it = Transform::from_translate(bw, bw).pre_scale(cw / iw as f32, ch / ih as f32);
        let clip = if round { ellipse_path(bw, bw, cw, ch) } else { rrect_path(bw, bw, cw, ch, inner) };
        if let Some(p) = clip { b.glow.push(Op::Fill(p, Shade::Image(pic, it), FillRule::Winding)); }
    }
    if bw > 0.0 {
        let mut pb = PathBuilder::new();
        if round {
            if let Some(r) = Rect::from_xywh(0.0, 0.0, w, h) { pb.push_oval(r); }
            if let Some(r) = Rect::from_xywh(bw, bw, cw, ch) { pb.push_oval(r); }
        } else {
            svg::round_rect(&mut pb, 0.0, 0.0, w, h, outer);
            svg::round_rect(&mut pb, bw, bw, cw, ch, inner);
        }
        if let Some(p) = pb.finish() { b.glow.push(Op::Fill(p, Shade::Solid(color(e.s("borderColor"))), FillRule::EvenOdd)); }
    }
    b
}

/// Made-up readings, in the order of `model::SENSORS`, that drift up and down.
pub fn demo(at_ms: f64) -> [Option<f64>; 14] {
    let t = at_ms / 1000.0;
    let w = |a: f64, b: f64, p: f64| Some(a + (b - a) * (0.5 + 0.5 * (t / p).sin()));
    [w(44.0, 71.0, 7.0), w(8.0, 64.0, 5.0), w(3600.0, 5200.0, 4.0), w(35.0, 110.0, 6.0), w(41.0, 66.0, 9.0), w(3.0, 92.0, 6.0), w(900.0, 2800.0, 5.0),
        w(25.0, 280.0, 7.0), w(0.0, 1600.0, 11.0), w(29.5, 33.5, 13.0), w(1900.0, 2400.0, 10.0), w(700.0, 1300.0, 12.0), w(38.0, 52.0, 15.0), w(12.0, 17.0, 15.0)]
}
