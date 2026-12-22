//! Which part of a picture the screen shows, and placing the picture on the screen by mouse.

pub const MIN_SIZE: f64 = 0.1;
/// How much smaller than fitting it whole a picture can be made.
pub const MAX_OUT: f64 = 4.0;

/// The center is a fraction of the picture's width and height. The size is the screen's shorter
/// side as a fraction of the picture's shorter side: 1 fills a round screen, and above the size
/// that takes in the whole picture, the picture is smaller than the screen with black around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area { pub x: f64, pub y: f64, pub size: f64 }

/// The screen's width and height for a shorter side, by its shape (width over height).
fn frame_dims(short: f64, aspect: f64) -> (f64, f64) { if aspect >= 1.0 { (short * aspect, short) } else { (short, short / aspect) } }

/// The size at which the screen just takes in the whole picture.
fn whole_size(w: f64, h: f64, aspect: f64) -> f64 { let (fw, fh) = frame_dims(1.0, aspect); (w / fw).max(h / fh) / w.min(h) }

/// The size at which the picture just covers the screen.
fn fill_size(w: f64, h: f64, aspect: f64) -> f64 { let (fw, fh) = frame_dims(1.0, aspect); (w / fw).min(h / fh) / w.min(h) }

impl Area {
    pub const FILLED: Area = Area { x: 0.5, y: 0.5, size: 1.0 };

    /// The whole picture on the round screen.
    pub fn whole(w: f64, h: f64) -> Area { Area::whole_for(w, h, 1.0) }
    pub fn whole_for(w: f64, h: f64, aspect: f64) -> Area { Area { size: whole_size(w, h, aspect), ..Area::FILLED } }
    pub fn filled_for(w: f64, h: f64, aspect: f64) -> Area { Area { size: fill_size(w, h, aspect), ..Area::FILLED } }

    pub fn clamped(self, w: f64, h: f64) -> Area { self.clamped_for(w, h, 1.0) }

    /// Keeps the screen on the picture, or the picture on the screen where the picture is smaller.
    pub fn clamped_for(self, w: f64, h: f64, aspect: f64) -> Area {
        let size = self.size.min(MAX_OUT * whole_size(w, h, aspect)).max(MIN_SIZE);
        let (fw, fh) = frame_dims(size * w.min(h), aspect);
        // `span` is the screen's side as a fraction of the picture along that axis.
        let center = |c: f64, span: f64| c.max((span / 2.0).min(1.0 - span / 2.0)).min((span / 2.0).max(1.0 - span / 2.0));
        Area { size, x: center(self.x, fw / w), y: center(self.y, fh / h) }
    }

    /// The screen's width and height in picture pixels.
    pub fn frame(&self, w: f64, h: f64, aspect: f64) -> (f64, f64) { frame_dims(self.size * w.min(h), aspect) }
}

/// The picture behind a screen that stays put: drag to move it, turn the wheel to resize it.
pub struct Placement { w: f64, h: f64, aspect: f64, area: Area }

impl Placement {
    /// `aspect` is the screen's width over its height.
    pub fn new(w: f64, h: f64, aspect: f64, a: Area) -> Placement { Placement { w, h, aspect, area: a.clamped_for(w, h, aspect) } }

    pub fn area(&self) -> Area { self.area }
    pub fn set(&mut self, a: Area) { self.area = a.clamped_for(self.w, self.h, self.aspect); }
    pub fn fill(&mut self) { self.set(Area::filled_for(self.w, self.h, self.aspect)); }
    pub fn whole(&mut self) { self.set(Area::whole_for(self.w, self.h, self.aspect)); }
    pub fn center(&mut self) { self.set(Area { x: 0.5, y: 0.5, ..self.area }); }

    /// Moves the picture by fractions of the screen's width and height.
    pub fn drag(&mut self, dx: f64, dy: f64) {
        let (fw, fh) = self.area.frame(self.w, self.h, self.aspect);
        self.set(Area { x: self.area.x - dx * fw / self.w, y: self.area.y - dy * fh / self.h, ..self.area });
    }

    /// Makes the picture `factor` times as large on the screen.
    pub fn zoom(&mut self, factor: f64) { self.set(Area { size: self.area.size / factor, ..self.area }); }

    /// The picture's size, where 100 just covers the screen.
    pub fn percent(&self) -> i32 { (fill_size(self.w, self.h, self.aspect) / self.area.size * 100.0).round() as i32 }
    pub fn set_percent(&mut self, p: i32) { self.set(Area { size: fill_size(self.w, self.h, self.aspect) * 100.0 / p.max(1) as f64, ..self.area }); }
}
