//! Light effects. The cooler rejects its built-in effects on this model, so effects are sent as
//! single pictures a few times a second. A Lian Li hub runs most effects itself.

use crate::curve::TempSource;

/// The cooler's two light channels. The values are the masks used on the wire.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Zone { Ring = 1, Fans = 2 }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Unchanged, Off, Solid, Breathing, Fade, Rainbow,
    // Drawn by this program, for the Kraken.
    Wave, Marquee, Alternating, Candle, Starry,
    // Run by a Lian Li hub.
    Cycle, Neon, Meteor, Tide, Runway, Staggered, Mixing, ColorCycle, Stack, StackMulti, Groove, Render, Tunnel,
    // A colour from a temperature, and one for each LED.
    Temperature, Paint,
    // Run by a Keychron keyboard, besides Cycle.
    Chevron, OutIn, Pinwheel, Spiral, Beacon, Raindrops, PixelRain, DigitalRain, Heatmap, Reactive, ReactiveWide, Splash, SolidSplash,
    // Drawn by this program, for a motherboard's panel.
    Pulse,
}

use Mode::*;
/// Every effect and its name.
pub const MODES: [(Mode, &str); 40] = [
    (Unchanged, "Don't Change"), (Off, "Off"), (Solid, "Solid"), (Breathing, "Breathing"), (Fade, "Fade"), (Rainbow, "Rainbow"),
    (Wave, "Spectrum Wave"), (Marquee, "Marquee"), (Alternating, "Alternating"), (Candle, "Candle"), (Starry, "Starry Night"),
    (Cycle, "Spectrum Cycle"), (Neon, "Neon"), (Meteor, "Meteor"), (Tide, "Tide"), (Runway, "Runway"), (Staggered, "Staggered"), (Mixing, "Mixing"),
    (ColorCycle, "Color Cycle"), (Stack, "Stack"), (StackMulti, "Stack Multi Color"), (Groove, "Groove"), (Render, "Render"), (Tunnel, "Tunnel"),
    (Temperature, "Temperature Colour"), (Paint, "Custom Paint"),
    (Chevron, "Chevron"), (OutIn, "Out and In"), (Pinwheel, "Pinwheel"), (Spiral, "Spiral"), (Beacon, "Beacon"), (Raindrops, "Raindrops"), (PixelRain, "Pixel Rain"), (DigitalRain, "Digital Rain"),
    (Heatmap, "Typing Heatmap"), (Reactive, "Key Press"), (ReactiveWide, "Key Press Wide"), (Splash, "Rainbow Splash"), (SolidSplash, "Splash"), (Pulse, "Chrono Pulse"),
];
/// One heartbeat, from the left to the right and from the top to the bottom of a panel.
const BEAT: [(f64, f64); 7] = [(0.0, 0.5), (0.3, 0.5), (0.4, 0.1), (0.52, 0.9), (0.62, 0.3), (0.68, 0.5), (1.0, 0.5)];
pub const SIMPLE: [Mode; 6] = [Unchanged, Off, Solid, Breathing, Fade, Rainbow];
pub const MOVING: [Mode; 5] = [Wave, Marquee, Alternating, Candle, Starry];
pub const SMART: [Mode; 2] = [Temperature, Paint];

impl Mode {
    pub fn name(self) -> &'static str { MODES.iter().find(|m| m.0 == self).map_or("", |m| m.1) }
    /// Every kind of light can do it.
    pub fn common(self) -> bool { SIMPLE.contains(&self) || SMART.contains(&self) }
    /// The fewest and the most colours it uses.
    pub fn colors(self) -> (usize, usize) {
        match self {
            Solid | Starry | Stack | Groove | Reactive | ReactiveWide | SolidSplash => (1, 1),
            Breathing | Paint => (1, MAX_COLORS),
            Fade => (2, MAX_COLORS),
            Marquee | Pulse => (1, 2),
            Alternating | Meteor | Tide | Runway | Staggered | Mixing => (2, 2),
            ColorCycle => (3, 3),
            Render | Tunnel => (4, 4),
            _ => (0, 0),
        }
    }
    /// Has a direction, on the Kraken and on a hub that runs it.
    pub fn directed(self) -> bool { matches!(self, Rainbow | Wave | Marquee | ColorCycle | Stack | StackMulti | Groove | Render | Tunnel) }
    pub fn animated(self) -> bool { !matches!(self, Unchanged | Off | Solid | Temperature | Paint) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pace { Slowest, Slow, Normal, Fast, Fastest }
pub const PACES: [Pace; 5] = [Pace::Slowest, Pace::Slow, Pace::Normal, Pace::Fast, Pace::Fastest];

pub const MAX_COLORS: usize = 6;
pub const DEFAULT_COLOR: u32 = 0x4FC3D9;
/// What an effect that needs more colours than chosen starts with.
const MORE: [u32; 6] = [DEFAULT_COLOR, 0x7C3AED, 0xF0A35E, 0x4FD18B, 0xEF4B5A, 0xE8ECEF];
/// LEDs a painting made for every kind of light has, as one ring.
pub const PAINTED: usize = 24;

#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub mode: Mode,
    /// Colours as 0xRRGGBB.
    pub colors: Vec<u32>,
    pub brightness: i32,
    pub pace: Pace,
    /// Runs to the left, counter-clockwise on a ring, rather than to the right.
    pub left: bool,
    /// What Temperature Colour follows.
    pub source: TempSource,
    /// The colour of each LED for Custom Paint, all rings in a row, or one ring that each ring copies.
    pub paint: Vec<u32>,
}

impl Default for Light { fn default() -> Self { Light { mode: Unchanged, colors: vec![], brightness: 100, pace: Pace::Normal, left: false, source: TempSource::Cpu, paint: vec![] } } }

impl Light {
    pub fn animated(&self) -> bool { self.mode.animated() }
    pub fn uses_colors(&self) -> bool { self.mode.colors().1 > 0 }

    /// Colours shown for editing, and whether one of them may be removed.
    pub fn shown(&self) -> usize { self.colors.len().min(self.mode.colors().1) }
    pub fn removable(&self) -> bool { self.shown() > self.mode.colors().0 }

    pub fn choose(&mut self, m: Mode) {
        self.mode = m;
        if m == Pulse && self.colors.is_empty() { self.colors.push(0xFF1E2D); }
        // Start each effect with the colours it needs.
        while self.colors.len() < m.colors().0 { let c = MORE.into_iter().find(|c| !self.colors.contains(c)).unwrap_or(DEFAULT_COLOR); self.colors.push(c); }
    }

    /// The colour of every LED at a moment, for several rings of lights in a row. Each ring has its own full rainbow.
    pub fn frame(&self, rings: &[usize], seconds: f64) -> Vec<u32> { self.picture(rings, seconds, None) }

    /// The same, with the temperature that Temperature Colour follows.
    pub fn picture(&self, rings: &[usize], seconds: f64, temp: Option<f64>) -> Vec<u32> {
        let cycle = match self.pace { Pace::Slowest => 20.0, Pace::Slow => 12.0, Pace::Normal => 6.0, Pace::Fast => 3.0, Pace::Fastest => 1.8 };
        let turn = seconds / cycle;
        let total: usize = rings.iter().sum();
        let mut out = Vec::with_capacity(total);
        for &n in rings {
            for i in 0..n {
                let (c, level) = match self.mode {
                    Temperature => (rgb(temp.map_or(0x8A939D, heat)), 1.0),
                    Paint => (rgb(self.painted(out.len(), total, i, n)), 1.0),
                    _ => self.led(i, n, out.len(), turn),
                };
                let [r, g, b] = c.map(|v| (v * level * self.brightness as f64 / 100.0).round_ties_even() as u32);
                out.push(r << 16 | g << 8 | b);
            }
        }
        out
    }

    /// The one colour of a light that is the same all over, as a keyboard shows the effects that every kind of light can do.
    pub fn whole(&self, seconds: f64, temp: Option<f64>) -> u32 { self.picture(&[1], seconds, temp)[0] }

    /// Strips of lights in a row. A painting has at most PAINTED colours for each strip, spread over it.
    pub fn strips(&self, strips: &[usize], seconds: f64, temp: Option<f64>) -> Vec<u32> {
        if self.mode != Paint { return self.picture(strips, seconds, temp); }
        let shown: Vec<usize> = strips.iter().map(|&n| n.min(PAINTED)).collect();
        let small = self.picture(&shown, seconds, temp);
        let mut from = 0;
        let mut out = vec![];
        for (&n, &s) in strips.iter().zip(&shown) {
            out.extend((0..n).map(|i| small[from + i * s / n]));
            from += s;
        }
        out
    }

    /// A sketch of what a keyboard does with this light. `at` is the middle of each key, from 0 to 1 across the board
    /// and down it. The real effects run on the keyboard; this only has to look like them.
    pub fn keys(&self, at: &[(f32, f32)], seconds: f64, temp: Option<f64>) -> Vec<u32> {
        let cycle = match self.pace { Pace::Slowest => 20.0, Pace::Slow => 12.0, Pace::Normal => 6.0, Pace::Fast => 3.0, Pace::Fastest => 1.8 };
        let turn = seconds / cycle;
        const DARK: [f64; 3] = [0.0; 3];
        // Keys pressed in the sketch: one at a time, always the same ones.
        let press = |n: i64| at[(noise_at(n as u64 * 13 + 5) * at.len() as f64) as usize % at.len().max(1)];
        let beat = turn * 6.0;
        at.iter().enumerate().map(|(k, &(x, y))| {
            // The board is about three times as wide as it is high.
            let (px, py) = ((x as f64 - 0.5) * 3.0, y as f64 - 0.5);
            let (far, angle) = (px.hypot(py), py.atan2(px) / std::f64::consts::TAU);
            let hits = |reach: &dyn Fn(f64, f64) -> f64| (0..4).map(|b| {
                let n = beat.floor() as i64 - b;
                let (hx, hy) = press(n.max(0));
                reach(((x - hx) as f64 * 3.0).hypot((y - hy) as f64), beat - n as f64)
            }).fold(0.0, f64::max);
            let ripple = |d: f64, age: f64| (1.0 - ((d - age * 0.7) * 4.0).abs()).max(0.0) * (1.0 - age / 4.0).max(0.0);
            let (c, level) = match self.mode {
                Paint => (rgb(self.painted(k, at.len(), (x * 0.999 * PAINTED as f32) as usize, PAINTED)), 1.0),
                Rainbow => (hue(x as f64 - turn), 1.0),
                Chevron => (hue(x as f64 + py.abs() * 0.4 - turn), 1.0),
                OutIn => (hue(far * 0.6 + turn), 1.0),
                Pinwheel => (hue(angle + turn), 1.0),
                Spiral => (hue(far * 0.6 - angle + turn), 1.0),
                Beacon => { let (s, c) = (turn * std::f64::consts::TAU).sin_cos(); (hue((px * c + py * s) * 0.4), 1.0) }
                Raindrops => (hue(noise_at(k as u64 * 31 + (turn * 3.0 + noise_at(k as u64) * 5.0) as u64)), 1.0),
                PixelRain => { let s = k as u64 * 31 + (turn * 5.0 + noise_at(k as u64) * 5.0) as u64; if noise_at(s + 9000) < 0.5 { (DARK, 0.0) } else { (hue(noise_at(s)), 1.0) } }
                DigitalRain => {
                    let column = (x * 16.0) as u64;
                    let drop = fract(turn * 2.0 + noise_at(column * 77)) * 2.0;
                    ([20.0, 255.0, 40.0], (1.0 - (drop - y as f64) * 1.4).clamp(0.0, 1.0) * (y as f64 <= drop) as u8 as f64)
                }
                Heatmap => { let h = hits(&|d, age| (1.0 - d * 2.2).max(0.0) * (1.0 - age / 4.0)); (hue(0.66 * (1.0 - h)), h) }
                Reactive => (self.color(0), hits(&|d, age| if d < 0.02 { 1.0 - age / 4.0 } else { 0.0 })),
                ReactiveWide => (self.color(0), hits(&|d, age| (1.0 - d * 1.6 - age / 4.0).max(0.0))),
                Splash => (hue(far + turn), hits(&ripple)),
                SolidSplash => (self.color(0), hits(&ripple)),
                Pulse => {
                    // A heartbeat that is drawn from left to right and fades, with a second one behind it for depth.
                    let head = fract(turn * 2.0) * 1.5;
                    let line = |x: f64, y: f64| {
                        let far = BEAT.windows(2).map(|w| {
                            let ((ax, ay), (bx, by)) = (w[0], w[1]);
                            let (dx, dy) = ((bx - ax) * 1.5, by - ay);
                            let t = (((x - ax) * 1.5 * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                            ((x - ax) * 1.5 - t * dx).hypot(y - ay - t * dy)
                        }).fold(9.0, f64::min);
                        let age = head - x;
                        (1.0 - (far - 0.05).max(0.0) / 0.09).max(0.0) * if age < 0.0 { 0.12 } else { (-age * 1.5).exp().max(0.12) }
                    };
                    let (front, back) = (line(x as f64, y as f64), line(x as f64 - 0.09, y as f64 - 0.12) * 0.35);
                    if front >= back { (self.color(0), front) } else { (if self.colors.len() > 1 { self.color(1) } else { self.color(0) }, back) }
                }
                _ => return self.whole(seconds, temp),
            };
            let [r, g, b] = c.map(|v| (v * level.clamp(0.0, 1.0) * self.brightness as f64 / 100.0).round() as u32);
            r << 16 | g << 8 | b
        }).collect()
    }

    /// The painted colour of LED `k` of `total`, the `i`th of `n` in its ring.
    pub fn painted(&self, k: usize, total: usize, i: usize, n: usize) -> u32 {
        let at = if self.paint.len() == total { k } else { i * self.paint.len() / n.max(1) };
        self.paint.get(at).copied().unwrap_or(0)
    }

    /// One LED of a moving or still effect: its colour and how bright it is. `k` counts over all rings.
    fn led(&self, i: usize, n: usize, k: usize, turn: f64) -> ([f64; 3], f64) {
        let place = i as f64 / n as f64;
        let step = turn.floor() as usize;
        let part = turn - turn.floor();
        // How far along something is that runs round the ring.
        let run = fract(if self.left { place + turn } else { place - turn });
        let wave = |x: f64| 0.5 - 0.5 * (std::f64::consts::TAU * x).cos();
        // A light with a tail behind it, at `at` on the ring.
        let comet = |at: f64| (1.0 - fract(at - place) / 0.4).max(0.0).powf(1.5);
        const DARK: [f64; 3] = [0.0; 3];
        match self.mode {
            Solid => (self.color(0), 1.0),
            // One colour per breath, changing at the dimmest point.
            Breathing => (self.color(step), 0.08 + 0.92 * wave(turn)),
            Fade | Staggered => (blend(self.color(step), self.color(step + 1), part), 1.0),
            Rainbow => (hue(run), 1.0),
            // A soft band of light that runs round while its colour goes through the rainbow.
            Wave => (hue(turn / 3.0 + place * 0.3), 0.12 + 0.88 * wave(run + 0.5)),
            Marquee => {
                let at = fract(run * (n as f64 / 8.0).max(1.0).round());
                if at < 0.36 { (self.color(0), 1.0) } else if at < 0.62 && self.colors.len() > 1 { (self.color(1), 1.0) } else { (DARK, 0.0) }
            }
            Alternating => (self.color(i / (n / 8).max(1) + (turn * 4.0).floor() as usize), 1.0),
            Candle => {
                let flicker = 0.55 * noise(k / 3, turn * 14.0) + 0.45 * noise(k + 500, turn * 22.0);
                (blend(rgb(0xD2560F), rgb(0xFFA040), flicker), 0.35 + 0.65 * flicker)
            }
            Starry => {
                // Each LED has its own time to light up.
                let at = turn * 1.5 + noise_at(k as u64 * 7 + 3) * 4.0;
                let lit = if noise_at(k as u64 * 31 + at.floor() as u64 * 101) < 0.35 { wave(fract(at)) } else { 0.0 };
                (blend(self.color(0).map(|v| v * 0.18), rgb(0xF2F6FF), lit), 1.0)
            }
            Cycle => (hue(turn), 1.0),
            Neon => (hue(turn + (i % 2) as f64 * 0.5), 1.0),
            Meteor => (self.color(step), comet(part)),
            Tide => (self.color(step + (place < part) as usize + 1), 1.0),
            Runway => (self.color(step), comet(1.0 - (1.0 - 2.0 * part).abs())),
            Mixing => (blend(self.color(0), self.color(1), wave(place + turn)), 1.0),
            ColorCycle => (self.color((run * 3.0) as usize), 1.0),
            Stack => (self.color(0), (place < part) as u8 as f64),
            StackMulti => (hue(place), (place < part) as u8 as f64),
            Groove => (self.color(0), wave(run * 2.0)),
            Render => (self.color(step + (fract(part + place * 0.5) < 0.5) as usize), 1.0),
            Tunnel => (self.color((run * 4.0) as usize), 1.0),
            // A keyboard's own effects are drawn by `keys`; a ring only gives an idea of them.
            Chevron | OutIn | Pinwheel | Spiral | Beacon | Raindrops | PixelRain | DigitalRain | Heatmap | Splash => (hue(run), 1.0),
            Reactive | ReactiveWide | SolidSplash | Pulse => (self.color(0), wave(turn)),
            _ => (DARK, 0.0),
        }
    }

    fn color(&self, i: usize) -> [f64; 3] { rgb(self.color_at(i)) }

    /// One of the colours this effect uses, over and over.
    pub fn color_at(&self, i: usize) -> u32 { match self.shown() { 0 => DEFAULT_COLOR, n => self.colors[i % n] } }
}

fn rgb(c: u32) -> [f64; 3] { [c >> 16 & 255, c >> 8 & 255, c & 255].map(|v| v as f64) }
fn fract(v: f64) -> f64 { v - v.floor() }
fn blend(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] { [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t) }

/// Always the same number from 0 to 1 for the same seed.
fn noise_at(seed: u64) -> f64 {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5DEE_CE66_D1CE_4E5B;
    x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ x >> 31) >> 12) as f64 / (1u64 << 52) as f64
}

/// Noise that changes smoothly with time.
fn noise(k: usize, t: f64) -> f64 {
    let (s, p) = (t.floor() as u64, fract(t));
    let at = |s: u64| noise_at(k as u64 * 7919 + s * 104_729);
    let p = p * p * (3.0 - 2.0 * p);
    at(s) * (1.0 - p) + at(s + 1) * p
}

/// The colours of Temperature Colour and where they are, in °C.
pub const HEAT: [(f64, u32); 5] = [(30.0, 0x3D7BFF), (45.0, 0x3EC6E0), (60.0, 0x4FD18B), (75.0, 0xF0A35E), (90.0, 0xEF4B5A)];

/// The colour for a temperature: blue when cool, red when hot.
pub fn heat(t: f64) -> u32 {
    let t = t.clamp(HEAT[0].0, HEAT[4].0);
    let i = HEAT.windows(2).position(|w| t <= w[1].0).unwrap_or(3);
    let ((a, from), (b, to)) = (HEAT[i], HEAT[i + 1]);
    let [r, g, b] = blend(rgb(from), rgb(to), (t - a) / (b - a)).map(|v| v.round() as u32);
    r << 16 | g << 8 | b
}

fn hue(h: f64) -> [f64; 3] {
    let h = fract(h) * 6.0;
    let x = 255.0 * (1.0 - (h % 2.0 - 1.0).abs());
    match h as i32 {
        0 => [255.0, x, 0.0], 1 => [x, 255.0, 0.0], 2 => [0.0, 255.0, x],
        3 => [0.0, x, 255.0], 4 => [x, 0.0, 255.0], _ => [255.0, 0.0, x],
    }
}

/// A picture that shows how the LEDs are wired: one ring in four quarters, red, green, blue
/// and white in LED order; several fans in one of those colours each, with the first LED white.
pub fn test_pattern(rings: &[usize]) -> Vec<u32> {
    const C: [u32; 4] = [0xFF0000, 0x00FF00, 0x0000FF, 0xFFFFFF];
    let single = rings.len() == 1;
    rings.iter().enumerate().flat_map(|(r, &n)| (0..n).map(move |i| if single { C[i * 4 / n] } else if i == 0 { C[3] } else { C[r % 3] })).collect()
}
