//! Light effects. The cooler rejects its built-in effects on this model, so effects are sent as
//! single pictures a few times a second.

/// The cooler's two light channels. The values are the masks used on the wire.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Zone { Ring = 1, Fans = 2 }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode { Unchanged, Off, Solid, Breathing, Fade, Rainbow }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pace { Slow, Normal, Fast }

pub const MAX_COLORS: usize = 6;
pub const DEFAULT_COLOR: u32 = 0x4FC3D9;

#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub mode: Mode,
    /// Colours as 0xRRGGBB.
    pub colors: Vec<u32>,
    pub brightness: i32,
    pub pace: Pace,
}

impl Default for Light { fn default() -> Self { Light { mode: Mode::Unchanged, colors: vec![], brightness: 100, pace: Pace::Normal } } }

impl Light {
    pub fn animated(&self) -> bool { matches!(self.mode, Mode::Breathing | Mode::Fade | Mode::Rainbow) }
    pub fn uses_colors(&self) -> bool { matches!(self.mode, Mode::Solid | Mode::Breathing | Mode::Fade) }

    /// Colours shown for editing, and whether one of them may be removed.
    pub fn shown(&self) -> usize { if self.mode == Mode::Solid { self.colors.len().min(1) } else { self.colors.len() } }
    pub fn removable(&self) -> bool { self.mode != Mode::Solid && self.colors.len() > if self.mode == Mode::Fade { 2 } else { 1 } }

    pub fn choose(&mut self, m: Mode) {
        self.mode = m;
        // Start each effect with enough colours to see it.
        const SECOND: u32 = 0x7C3AED;
        if self.colors.is_empty() { self.colors.push(DEFAULT_COLOR); }
        if m == Mode::Fade && self.colors.len() == 1 { self.colors.push(if self.colors[0] == SECOND { DEFAULT_COLOR } else { SECOND }); }
    }

    /// The colour of every LED at a moment, for several rings of lights in a row. Each ring has its own full rainbow.
    pub fn frame(&self, rings: &[usize], seconds: f64) -> Vec<u32> {
        let cycle = match self.pace { Pace::Slow => 12.0, Pace::Normal => 6.0, Pace::Fast => 3.0 };
        let turn = seconds / cycle;
        rings.iter().flat_map(|&n| (0..n).map(move |i| self.led(i as f64 / n as f64, turn))).collect()
    }

    fn led(&self, place: f64, turn: f64) -> u32 {
        let mut level = self.brightness as f64 / 100.0;
        let step = turn.floor();
        let c = match self.mode {
            Mode::Unchanged | Mode::Off => [0.0; 3],
            Mode::Solid => self.color(0),
            Mode::Breathing => {
                // One colour per breath, changing at the dimmest point.
                level *= 0.08 + 0.92 * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * turn).cos());
                self.color(step as usize)
            }
            Mode::Fade => {
                let (a, b) = (self.color(step as usize), self.color(step as usize + 1));
                [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * (turn - step))
            }
            Mode::Rainbow => hue(place + turn),
        };
        let [r, g, b] = c.map(|v| (v * level).round_ties_even() as u32);
        r << 16 | g << 8 | b
    }

    fn color(&self, i: usize) -> [f64; 3] {
        let c = if self.colors.is_empty() { DEFAULT_COLOR } else { self.colors[i % self.colors.len()] };
        [c >> 16 & 255, c >> 8 & 255, c & 255].map(|v| v as f64)
    }
}

fn hue(h: f64) -> [f64; 3] {
    let h = (h - h.floor()) * 6.0;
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
