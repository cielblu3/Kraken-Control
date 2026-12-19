//! Temperature-to-speed curves: the maths, the presets and the editing of points.

pub const MIN_TEMP: f64 = 20.0;
/// At this liquid temperature both the pump and the fans run at 100 %.
pub const CRITICAL: f64 = 59.0;
pub const MAX_CPU: f64 = 100.0;
pub const MIN_PUMP: i32 = 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point { pub temp: f64, pub duty: f64 }

pub type Curve = Vec<Point>;

pub fn points(v: &[(i32, i32)]) -> Curve { v.iter().map(|&(t, d)| Point { temp: t as f64, duty: d as f64 }).collect() }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Channel { Pump, Fan }

impl Channel { pub fn min_duty(self) -> i32 { if self == Channel::Pump { MIN_PUMP } else { 0 } } }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SpeedMode { Quiet, Balanced, Performance, Custom, Fixed }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TempSource { Cpu, Gpu, Liquid }

/// Duty for a temperature. Always 100 % from `critical` on.
pub fn duty_at(points: &[Point], temp: f64, min: i32, critical: f64) -> i32 {
    if temp >= critical { return 100; }
    let Some(last) = points.last() else { return 100 }; // no curve: fail towards more cooling
    let mut duty = last.duty;
    if temp <= points[0].temp { duty = points[0].duty; }
    else if let Some(i) = (1..points.len()).find(|&i| temp <= points[i].temp) {
        let (a, b) = (points[i - 1], points[i]);
        duty = if b.temp <= a.temp { b.duty } else { a.duty + (b.duty - a.duty) * (temp - a.temp) / (b.temp - a.temp) };
    }
    duty.clamp(min as f64, 100.0).round_ties_even() as i32
}

/// The table to store in the cooler while the program sets a duty from the CPU temperature.
/// Hot liquid still raises it, also when this program or the PC no longer answers.
pub fn hold(duty: i32) -> Curve { points(&[(MIN_TEMP as i32, duty), (48, duty), (CRITICAL as i32, 100)]) }

pub fn cpu_preset(ch: Channel, m: SpeedMode) -> Curve {
    use SpeedMode::*;
    points(match (ch, m) {
        (Channel::Pump, Quiet) => &[(30, 45), (60, 55), (75, 70), (90, 100)],
        (Channel::Pump, Performance) => &[(30, 75), (55, 85), (70, 100)],
        (Channel::Pump, _) => &[(30, 55), (55, 65), (70, 80), (85, 100)],
        (Channel::Fan, Quiet) => &[(40, 25), (60, 30), (75, 50), (92, 100)],
        (Channel::Fan, Performance) => &[(30, 50), (50, 65), (65, 85), (80, 100)],
        (Channel::Fan, _) => &[(35, 30), (55, 40), (70, 60), (87, 100)],
    })
}

pub fn liquid_preset(ch: Channel, m: SpeedMode) -> Curve {
    use SpeedMode::*;
    points(match (ch, m) {
        (Channel::Pump, Quiet) => &[(20, 50), (35, 55), (45, 75), (55, 100)],
        (Channel::Pump, Performance) => &[(20, 80), (30, 90), (40, 100)],
        (Channel::Pump, _) => &[(20, 60), (35, 70), (45, 85), (55, 100)],
        (Channel::Fan, Quiet) => &[(20, 25), (33, 30), (40, 50), (50, 80), (57, 100)],
        (Channel::Fan, Performance) => &[(20, 50), (30, 65), (38, 90), (45, 100)],
        (Channel::Fan, _) => &[(20, 30), (32, 40), (40, 65), (50, 100)],
    })
}

/// What a channel should do: a curve for the CPU's or the GPU's temperature, or none to follow the liquid, and the liquid curve.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan { pub chip: Option<(TempSource, Curve)>, pub liquid: Curve }

#[derive(Clone, Debug, PartialEq)]
pub struct Speed {
    pub mode: SpeedMode,
    pub source: TempSource,
    pub fixed: i32,
    /// The highest speed the curves may ask for, in percent.
    pub max: i32,
    pub cpu_custom: Curve,
    pub gpu_custom: Curve,
    pub custom: Curve,
}

impl Default for Speed {
    fn default() -> Self { Speed { mode: SpeedMode::Balanced, source: TempSource::Cpu, fixed: 70, max: 100, cpu_custom: vec![], gpu_custom: vec![], custom: vec![] } }
}

fn sorted(c: &Curve) -> Curve { let mut c = c.clone(); c.sort_by(|a, b| a.temp.total_cmp(&b.temp)); c }

/// No point above the chosen top speed.
fn capped(mut c: Curve, max: i32) -> Curve { for p in &mut c { p.duty = p.duty.min(max as f64); } c }

impl Speed {
    /// The curve to store in the cooler for the chosen mode.
    pub fn liquid_curve(&self, ch: Channel) -> Curve {
        match self.mode {
            SpeedMode::Fixed => points(&[(MIN_TEMP as i32, self.fixed)]),
            SpeedMode::Custom if !self.custom.is_empty() => capped(sorted(&self.custom), self.max),
            m => capped(liquid_preset(ch, m), self.max),
        }
    }

    pub fn cpu_curve(&self, ch: Channel) -> Curve {
        capped(if self.mode == SpeedMode::Custom && !self.cpu_custom.is_empty() { sorted(&self.cpu_custom) } else { cpu_preset(ch, self.mode) }, self.max)
    }

    /// Graphics cards run about as hot as processors, so they share the presets.
    pub fn gpu_curve(&self, ch: Channel) -> Curve {
        capped(if self.mode == SpeedMode::Custom && !self.gpu_custom.is_empty() { sorted(&self.gpu_custom) } else { cpu_preset(ch, self.mode) }, self.max)
    }

    /// The curve for the temperature this follows.
    pub fn curve(&self, ch: Channel) -> Curve { match self.source { TempSource::Cpu => self.cpu_curve(ch), TempSource::Gpu => self.gpu_curve(ch), TempSource::Liquid => self.liquid_curve(ch) } }

    /// Keeps a curve shaped by hand for the temperature this follows.
    pub fn shape(&mut self, ch: Channel, c: Curve) {
        self.choose(ch, SpeedMode::Custom);
        match self.source { TempSource::Cpu => self.cpu_custom = c, TempSource::Gpu => self.gpu_custom = c, TempSource::Liquid => self.custom = c }
    }

    /// Older versions had a Max Speed slider that capped the curves. The curve alone sets the top speed now,
    /// so an old cap is folded into the curves once, and they keep running as they did.
    pub fn fold_max(&mut self, ch: Channel) {
        let max = self.max.clamp(0, 100);
        self.max = 100;
        if max >= 100 { return; }
        match self.mode {
            SpeedMode::Custom | SpeedMode::Fixed => {
                if self.custom.is_empty() { self.custom = liquid_preset(ch, SpeedMode::Balanced); }
                if self.cpu_custom.is_empty() { self.cpu_custom = cpu_preset(ch, SpeedMode::Balanced); }
            }
            m => { self.custom = liquid_preset(ch, m); self.cpu_custom = cpu_preset(ch, m); self.mode = SpeedMode::Custom; }
        }
        self.custom = capped(std::mem::take(&mut self.custom), max);
        self.cpu_custom = capped(std::mem::take(&mut self.cpu_custom), max);
    }

    pub fn wants(&self, s: TempSource) -> bool { self.mode != SpeedMode::Fixed && self.source == s }

    pub fn plan(&self, ch: Channel) -> Plan { Plan { chip: (self.mode != SpeedMode::Fixed && self.source != TempSource::Liquid).then(|| (self.source, self.curve(ch))), liquid: self.liquid_curve(ch) } }

    pub fn choose(&mut self, ch: Channel, m: SpeedMode) {
        if m == SpeedMode::Custom {
            if self.custom.is_empty() { self.custom = liquid_preset(ch, self.mode); }
            if self.cpu_custom.is_empty() { self.cpu_custom = cpu_preset(ch, self.mode); }
            if self.gpu_custom.is_empty() { self.gpu_custom = cpu_preset(ch, self.mode); }
        }
        self.mode = m;
    }
}

/// Editing a curve by mouse. Coordinates are relative to the editor's top left corner.
pub struct Editor {
    pub points: Curve,
    pub min_duty: i32,
    pub max_duty: i32,
    /// From this temperature on the speed is always 100 %.
    pub max_t: f64,
    /// Right end of the temperature axis.
    pub axis: f64,
    pub w: f64,
    pub h: f64,
    pub drag: Option<usize>,
    pub hover: Option<usize>,
}

impl Editor {
    pub const LEFT: f64 = 38.0;
    pub const TOP: f64 = 22.0;
    pub const RIGHT: f64 = 12.0;
    pub const BOTTOM: f64 = 24.0;
    const GRAB: f64 = 16.0;

    pub fn new(min_duty: i32) -> Self { Editor { points: vec![], min_duty, max_duty: 100, max_t: CRITICAL, axis: CRITICAL, w: 500.0, h: 150.0, drag: None, hover: None } }

    pub fn screen(&self, t: f64, d: f64) -> (f64, f64) {
        (Self::LEFT + (t - MIN_TEMP) / (self.axis - MIN_TEMP) * (self.w - Self::LEFT - Self::RIGHT),
         Self::TOP + (1.0 - d / 100.0) * (self.h - Self::TOP - Self::BOTTOM))
    }

    fn value(&self, p: (f64, f64)) -> Point {
        let t = MIN_TEMP + (p.0 - Self::LEFT) / (self.w - Self::LEFT - Self::RIGHT) * (self.axis - MIN_TEMP);
        let d = 100.0 * (1.0 - (p.1 - Self::TOP) / (self.h - Self::TOP - Self::BOTTOM));
        Point { temp: t.clamp(MIN_TEMP, self.max_t - 1.0).round(), duty: d.clamp(self.min_duty as f64, self.max_duty.max(self.min_duty) as f64).round() }
    }

    pub fn hit(&self, p: (f64, f64)) -> Option<usize> {
        let mut best = None;
        let mut near = Self::GRAB;
        for (i, q) in self.points.iter().enumerate() {
            let s = self.screen(q.temp, q.duty);
            let d = (s.0 - p.0).hypot(s.1 - p.1);
            if d < near { near = d; best = Some(i); }
        }
        best
    }

    /// Takes hold of a point, or adds one on a double click. True when the curve changed.
    pub fn press(&mut self, p: (f64, f64), double: bool) -> bool {
        self.drag = self.hit(p);
        if self.drag.is_some() || !double || self.points.len() >= 10 { return false; }
        let n = self.value(p);
        if self.points.iter().any(|q| q.temp == n.temp) { return false; }
        let at = self.points.iter().position(|q| q.temp > n.temp).unwrap_or(self.points.len());
        self.points.insert(at, n);
        self.drag = Some(at);
        true
    }

    pub fn move_to(&mut self, p: (f64, f64)) -> bool {
        let Some(i) = self.drag else { self.hover = self.hit(p); return false };
        let mut n = self.value(p);
        // Points keep their order, at least one degree apart.
        let lo = if i > 0 { self.points[i - 1].temp + 1.0 } else { MIN_TEMP };
        let hi = if i + 1 < self.points.len() { self.points[i + 1].temp - 1.0 } else { self.max_t - 1.0 };
        n.temp = n.temp.min(hi).max(lo);
        if n == self.points[i] { return false; }
        self.points[i] = n;
        true
    }

    pub fn remove_at(&mut self, p: (f64, f64)) -> bool {
        let Some(i) = self.hit(p) else { return false };
        if self.points.len() <= 2 || self.drag.is_some() { return false; }
        self.points.remove(i);
        self.hover = None;
        true
    }
}
