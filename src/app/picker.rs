//! The "Position and Size" window: the screen stays put, and the picture moves and resizes behind it.

use crate::{Msg, Tell};
use halcyon::area::{Area, Placement};
use halcyon::media::MediaFile;
use halcyon::paint::{rc, Align, Rc};
use halcyon::ui::*;
use halcyon::win::*;
use std::cell::RefCell;

struct Picker {
    hwnd: H,
    owner: H,
    ui: Ui,
    place: Placement,
    media: MediaFile,
    /// None for the round Kraken screen, else the wide screen's drawing size.
    shape: Option<(usize, usize)>,
    frame: usize,
    /// The screen as it would look, drawn again when the picture moves or its next frame comes.
    px: Vec<u32>,
    shown: Option<(usize, Area)>,
    /// Where the screen may be drawn; smaller when Windows gives the window less room.
    canvas: Rc,
    /// The mouse at the last drag step.
    last: (f32, f32),
    tell: Tell,
}

thread_local! { static PICKER: RefCell<Option<Picker>> = const { RefCell::new(None) }; }

const SIZE: (f32, f32) = (480.0, 662.0);
const CANVAS: Rc = rc(20.0, 68.0, 440.0, 440.0);
/// Room under the screen for the size, the three buttons and Cancel and Use This.
const BELOW: f32 = 154.0;
const EDITOR: u32 = 1;
const SLIDER: u32 = 2;
const FILL: u32 = 3;
const WHOLE: u32 = 4;
const CENTER: u32 = 5;
const CANCEL: u32 = 6;
const USE: u32 = 7;

pub fn open(owner: H, media: MediaFile, start: Area, shape: Option<(usize, usize)>, tell: Tell) {
    const DIALOG: u32 = 0x80C80000;
    let hwnd = create_window("HalcyonControlArea", "Position and Size", picker_proc, DIALOG, SIZE, owner);
    let mut ui = Ui::new(display_scale());
    let mut r = RECT::default();
    unsafe { GetClientRect(hwnd, &mut r) };
    ui.c.resize(r.r, r.b);
    ui.focus = EDITOR;
    let aspect = shape.map_or(1.0, |(w, h)| w as f64 / h as f64);
    let place = Placement::new(media.width as f64, media.height as f64, aspect, start);
    // On a small screen at a large scale Windows may give the window less height than asked: the screen shrinks, the buttons stay.
    let side = (ui.size().1 - CANVAS.y - BELOW).clamp(160.0, CANVAS.h);
    let canvas = rc(CANVAS.x + (CANVAS.w - side) / 2.0, CANVAS.y, side, side);
    let p = Picker { hwnd, owner, ui, place, media, shape, frame: 0, px: vec![], shown: None, canvas, last: (0.0, 0.0), tell };
    p.next_frame_later();
    PICKER.with(|k| *k.borrow_mut() = Some(p));
    unsafe { EnableWindow(owner, 0); ShowWindow(hwnd, 1); }
}

impl Picker {
    /// Where the screen is drawn: all of the canvas for the round one, else its shape inside.
    fn screen(&self) -> Rc {
        let c = self.canvas;
        match self.shape {
            None => c,
            Some((w, h)) if w >= h => { let sh = c.w * h as f32 / w as f32; rc(c.x, c.y + (c.h - sh) / 2.0, c.w, sh) }
            Some((w, h)) => { let sw = c.h * w as f32 / h as f32; rc(c.x + (c.w - sw) / 2.0, c.y, sw, c.h) }
        }
    }

    fn px_size(&self) -> (usize, usize) { let (s, r) = (self.ui.c.scale, self.screen()); ((r.w * s).round() as usize, (r.h * s).round() as usize) }

    /// Draws the screen again when the picture or the frame changed.
    fn render(&mut self) {
        let now = (self.frame, self.place.area());
        if self.shown == Some(now) { return; }
        self.shown = Some(now);
        let (w, h) = self.px_size();
        if self.shape.is_none() { self.media.render(self.frame, w, now.1, 0, &mut self.px) } else { self.media.render_area(self.frame, w, h, now.1, &mut self.px) }
    }

    fn next_frame_later(&self) {
        if self.media.frames() > 1 { unsafe { SetTimer(self.hwnd, 1, self.media.delays[self.frame] * 10, 0) }; }
    }

    /// Handles one event or draws. An answer closes the window.
    fn pass(&mut self, ev: Ev, dirty: Rc) -> Option<Option<Area>> {
        let screen = self.screen();
        let canvas = self.canvas;
        let (width, height) = self.ui.size();
        let before = self.place.area();
        let u = &mut self.ui;
        u.begin(ev, dirty);
        if ev == Ev::Draw { u.c.fill(rc(0.0, 0.0, width, height), BACK); }
        u.note(20.0, 18.0, CANVAS.w, "This is the screen. Drag the picture to move it, and scroll or use the slider to make it larger or smaller.", TEXT, Align::Left);

        let e = &mut self.place;
        let over = u.touch(EDITOR, canvas, Cursor::SizeAll);
        match ev {
            Ev::Down | Ev::Double if u.active == EDITOR => self.last = u.mouse,
            Ev::Move if u.active == EDITOR => {
                e.drag(((u.mouse.0 - self.last.0) / screen.w) as f64, ((u.mouse.1 - self.last.1) / screen.h) as f64);
                self.last = u.mouse;
            }
            Ev::Wheel(d) if over => e.zoom(1.08f64.powf(d as f64)),
            Ev::Key(k) if u.focus == EDITOR => match k {
                VK_LEFT => e.drag(-0.01, 0.0), VK_RIGHT => e.drag(0.01, 0.0), VK_UP => e.drag(0.0, -0.01), VK_DOWN => e.drag(0.0, 0.01),
                0xBB | 0x6B => e.zoom(1.04), 0xBD | 0x6D => e.zoom(1.0 / 1.04), _ => {}
            },
            _ => {}
        }

        let y = canvas.bottom() + 14.0;
        u.label(rc(20.0, y, 60.0, 32.0), "Size", halcyon::paint::Font::Normal, MUTED, Align::Left);
        let mut pct = e.percent().clamp(10, 400);
        if u.slider(SLIDER, rc(80.0, y, 300.0, 32.0), 10, 400, 10, &mut pct) { e.set_percent(pct); }
        u.label(rc(390.0, y, 70.0, 32.0), &format!("{}%", e.percent()), halcyon::paint::Font::Normal, TEXT, Align::Right);

        let y = y + 44.0;
        if u.button(FILL, rc(20.0, y, 60.0, 34.0), "Fill", Some(RAISED)) { e.fill(); }
        if u.button(WHOLE, rc(88.0, y, 90.0, 34.0), "Fit Whole", Some(RAISED)) { e.whole(); }
        if u.button(CENTER, rc(186.0, y, 74.0, 34.0), "Center", Some(RAISED)) { e.center(); }
        let y = y + 46.0;
        let mut answer = None;
        if u.button(CANCEL, rc(250.0, y, 80.0, 34.0), "Cancel", Some(RAISED)) || ev == Ev::Key(VK_ESCAPE) { answer = Some(None); }
        if u.button(USE, rc(338.0, y, 122.0, 34.0), "Use This", Some(PRIMARY)) || (ev == Ev::Key(VK_RETURN) && u.focus <= EDITOR) { answer = Some(Some(e.area())); }
        let moved = e.area() != before;

        if u.draws(canvas) {
            u.set_view(canvas);
            u.c.fill(canvas, 0x080A0C);
            u.set_view(rc(0.0, 0.0, width, height));
        }
        let redraw = u.end() || moved;
        if ev == Ev::Draw && self.ui.draws(canvas) {
            self.render();
            let (w, h) = self.px_size();
            let u = &mut self.ui;
            u.set_view(canvas);
            if self.shape.is_none() {
                u.c.picture(screen.x, screen.y, w as i32, &self.px);
                // The corners are cut off by the round screen.
                u.c.shade_outside(canvas, screen.x + screen.w / 2.0, screen.y + screen.h / 2.0, screen.w / 2.0, 0x080A0C, 0.78);
                u.c.outline(screen, screen.w / 2.0, 2.0, ACCENT, 1.0);
            } else {
                u.c.picture_wh(screen.x, screen.y, w as i32, h as i32, &self.px);
                u.c.outline(screen, 6.0, 2.0, ACCENT, 1.0);
            }
            u.set_view(rc(0.0, 0.0, width, height));
        }
        if redraw { unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) }; }
        answer
    }
}

fn with(f: impl FnOnce(&mut Picker) -> Option<Option<Area>>) {
    let answer = PICKER.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.as_mut().and_then(f)));
    let Some(a) = answer else { return };
    let Some(p) = PICKER.with(|p| p.borrow_mut().take()) else { return };
    // The owner has to be usable again before this window goes, or another program comes to the front.
    unsafe { EnableWindow(p.owner, 1); DestroyWindow(p.hwnd); SetForegroundWindow(p.owner); }
    p.tell.send(Msg::AreaChosen(a));
}

unsafe extern "system" fn picker_proc(h: H, msg: u32, wp: usize, l: isize) -> isize {
    let event = |ev: Ev, at: Option<isize>| with(|p| {
        if let Some(l) = at { p.ui.mouse = mouse_at(l, p.ui.c.scale); }
        p.pass(ev, Rc::default())
    });
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            with(|p| {
                let (r, s) = (ps.rc, p.ui.c.scale);
                p.pass(Ev::Draw, rc(r.l as f32 / s, r.t as f32 / s, (r.r - r.l) as f32 / s, (r.b - r.t) as f32 / s));
                p.ui.c.show(dc, r);
                None
            });
            EndPaint(h, &ps);
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => event(Ev::Move, Some(l)),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { SetCapture(h); event(Ev::Down, Some(l)); }
        WM_LBUTTONUP => { ReleaseCapture(); event(Ev::Up, Some(l)); }
        WM_MOUSEWHEEL => event(Ev::Wheel((wp >> 16) as i16 as f32 / 120.0), Some(wheel_at(h, l))),
        WM_KEYDOWN => event(Ev::Key(wp as u32), None),
        WM_SETCURSOR if l as u16 == 1 => with(|p| { SetCursor(LoadCursorW(0, p.ui.cursor as usize as *const u16)); None }),
        WM_TIMER => with(|p| {
            p.frame = (p.frame + 1) % p.media.frames();
            p.next_frame_later();
            InvalidateRect(p.hwnd, &p.ui.c.to_px(p.canvas), 0);
            None
        }),
        WM_CLOSE => with(|_| Some(None)),
        _ => return DefWindowProcW(h, msg, wp, l),
    }
    0
}
