//! The square part of a picture that fills the round screen, and choosing it by mouse.

pub const MIN_SIZE: f64 = 0.1;

/// The centre is a fraction of the picture's width and height, the size a fraction of its shorter
/// side. A size above 1 takes in the whole picture with black bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area { pub x: f64, pub y: f64, pub size: f64 }

impl Area {
    pub const FILLED: Area = Area { x: 0.5, y: 0.5, size: 1.0 };

    pub fn whole(w: f64, h: f64) -> Area { Area { size: w.max(h) / w.min(h), ..Area::FILLED } }

    /// Keeps the area on the picture, or the picture inside the area where the area is larger.
    pub fn clamped(self, w: f64, h: f64) -> Area {
        let shorter = w.min(h);
        let size = self.size.min(w.max(h) / shorter).max(MIN_SIZE);
        // `span` is the side of the area as a fraction of the picture along that axis.
        let centre = |c: f64, span: f64| c.max((span / 2.0).min(1.0 - span / 2.0)).min((span / 2.0).max(1.0 - span / 2.0));
        Area { size, x: centre(self.x, size * shorter / w), y: centre(self.y, size * shorter / h) }
    }
}

/// Edge length of the square canvas the picture is fitted into.
pub const CANVAS: f64 = 440.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grab { None, Move, Corner(usize) }

/// A frame over the whole picture. Drag it to move it, drag a corner or turn the wheel to resize it.
pub struct AreaEditor { w: f64, h: f64, area: Area, pub grab: Grab, last: (f64, f64), anchor: (f64, f64) }

impl AreaEditor {
    pub fn new(w: f64, h: f64, a: Area) -> AreaEditor { AreaEditor { w, h, area: a.clamped(w, h), grab: Grab::None, last: (0.0, 0.0), anchor: (0.0, 0.0) } }

    pub fn area(&self) -> Area { self.area }
    pub fn set(&mut self, a: Area) { self.area = a.clamped(self.w, self.h); }
    pub fn whole(&self) -> Area { Area::whole(self.w, self.h) }

    /// Canvas pixels per picture pixel.
    fn scale(&self) -> f64 { CANVAS / self.w.max(self.h) }
    fn shorter(&self) -> f64 { self.w.min(self.h) }

    /// Left, top and side of the frame on the canvas.
    pub fn frame(&self) -> (f64, f64, f64) {
        let (s, side) = (self.scale(), self.area.size * self.shorter() * self.scale());
        (CANVAS / 2.0 + (self.area.x - 0.5) * self.w * s - side / 2.0, CANVAS / 2.0 + (self.area.y - 0.5) * self.h * s - side / 2.0, side)
    }

    fn set_frame(&mut self, cx: f64, cy: f64, side: f64) {
        let s = self.scale();
        self.set(Area { x: 0.5 + (cx - CANVAS / 2.0) / (self.w * s), y: 0.5 + (cy - CANVAS / 2.0) / (self.h * s), size: side / (self.shorter() * s) });
    }

    pub fn corners(&self) -> [(f64, f64); 4] { let (x, y, s) = self.frame(); [(x, y), (x + s, y), (x + s, y + s), (x, y + s)] }

    /// What a press at this point would take hold of.
    pub fn at(&self, p: (f64, f64)) -> Grab {
        const HANDLE: f64 = 18.0;
        if let Some(i) = self.corners().iter().position(|c| (c.0 - p.0).hypot(c.1 - p.1) <= HANDLE) { return Grab::Corner(i); }
        let (x, y, s) = self.frame();
        if p.0 >= x && p.1 >= y && p.0 <= x + s && p.1 <= y + s { Grab::Move } else { Grab::None }
    }

    pub fn press(&mut self, p: (f64, f64)) {
        self.grab = self.at(p);
        self.last = p;
        if let Grab::Corner(i) = self.grab { self.anchor = self.corners()[(i + 2) % 4]; }
    }

    pub fn move_to(&mut self, p: (f64, f64)) {
        let (x, y, side) = self.frame();
        let (cx, cy) = (x + side / 2.0, y + side / 2.0);
        match self.grab {
            Grab::None => {}
            Grab::Move => { self.set_frame(cx + p.0 - self.last.0, cy + p.1 - self.last.1, side); self.last = p; }
            Grab::Corner(_) => {
                // The opposite corner stays where it was, as far as the picture allows.
                let a = self.anchor;
                let min = MIN_SIZE * self.shorter() * self.scale();
                let side = (p.0 - a.0).abs().max((p.1 - a.1).abs()).min(CANVAS).max(min);
                let (sx, sy) = (if cx >= a.0 { 0.5 } else { -0.5 }, if cy >= a.1 { 0.5 } else { -0.5 });
                self.set_frame(a.0 + sx * side, a.1 + sy * side, side);
            }
        }
    }

    pub fn zoom(&mut self, factor: f64) { self.set(Area { size: self.area.size * factor, ..self.area }); }
    pub fn nudge(&mut self, dx: f64, dy: f64) { self.set(Area { x: self.area.x + dx, y: self.area.y + dy, ..self.area }); }
}
