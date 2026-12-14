//! The "Choose visible area" window.

use crate::{Msg, Tell};
use kraken::area::{Area, AreaEditor, Grab, CANVAS};
use kraken::media::MediaFile;
use kraken::paint::{rc, Align, Rc};
use kraken::ui::*;
use kraken::win::*;
use std::cell::RefCell;

struct Picker {
    hwnd: H,
    owner: H,
    ui: Ui,
    editor: AreaEditor,
    media: MediaFile,
    frame: usize,
    /// The current picture, drawn when its time comes, so a long GIF takes no memory.
    px: Vec<u32>,
    tell: Tell,
}

thread_local! { static PICKER: RefCell<Option<Picker>> = const { RefCell::new(None) }; }

const SIZE: (f32, f32) = (480.0, 564.0);
const FRAME: Rc = rc(20.0, 68.0, CANVAS as f32, CANVAS as f32);
const EDITOR: u32 = 1;
const FILL: u32 = 2;
const WHOLE: u32 = 3;
const CANCEL: u32 = 4;
const USE: u32 = 5;

pub fn open(owner: H, media: MediaFile, start: Area, tell: Tell) {
    const DIALOG: u32 = 0x80C80000;
    let hwnd = create_window("KrakenControlArea", "Choose visible area", picker_proc, DIALOG, SIZE, owner);
    let mut ui = Ui::new(display_scale());
    let mut r = RECT::default();
    unsafe { GetClientRect(hwnd, &mut r) };
    ui.c.resize(r.r, r.b);
    ui.focus = EDITOR;
    let editor = AreaEditor::new(media.width as f64, media.height as f64, start);
    let mut p = Picker { hwnd, owner, ui, editor, media, frame: 0, px: vec![], tell };
    p.show_frame();
    PICKER.with(|k| *k.borrow_mut() = Some(p));
    unsafe { EnableWindow(owner, 0); ShowWindow(hwnd, 1); }
}

impl Picker {
    fn size(&self) -> usize { (FRAME.w * self.ui.c.scale).round() as usize }

    fn show_frame(&mut self) {
        let s = self.size();
        self.media.render(self.frame, s, self.media.whole(), 0, &mut self.px);
        unsafe {
            if self.media.frames() > 1 { SetTimer(self.hwnd, 1, self.media.delays[self.frame] * 10, 0); }
            InvalidateRect(self.hwnd, &self.ui.c.to_px(FRAME), 0);
        }
    }

    /// Handles one event or draws. An answer closes the window.
    fn pass(&mut self, ev: Ev, dirty: Rc) -> Option<Option<Area>> {
        let size = self.size() as i32;
        let (u, e) = (&mut self.ui, &mut self.editor);
        u.begin(ev, dirty);
        if ev == Ev::Draw { u.c.fill(rc(0.0, 0.0, SIZE.0, SIZE.1), BACK); }
        u.note(20.0, 18.0, FRAME.w, "The circle is what the screen shows. Drag it to move it. Drag a corner or scroll to resize it.", TEXT, Align::Left);

        u.touch(EDITOR, FRAME, Cursor::Arrow);
        let p = ((u.mouse.0 - FRAME.x) as f64, (u.mouse.1 - FRAME.y) as f64);
        match ev {
            Ev::Down | Ev::Double if u.active == EDITOR => e.press(p),
            Ev::Move if u.active == EDITOR => e.move_to(p),
            Ev::Up => e.grab = Grab::None,
            Ev::Wheel(d) => { e.zoom(0.92f64.powf(d as f64)); u.used = true; }
            Ev::Key(k) if u.focus == EDITOR => {
                match k {
                    VK_LEFT => e.nudge(-0.01, 0.0), VK_RIGHT => e.nudge(0.01, 0.0), VK_UP => e.nudge(0.0, -0.01), VK_DOWN => e.nudge(0.0, 0.01),
                    0xBB | 0x6B => e.zoom(1.04), 0xBD | 0x6D => e.zoom(0.96), _ => {}
                }
            }
            _ => {}
        }
        if u.over(FRAME) || u.active == EDITOR {
            let g = if e.grab == Grab::None { e.at(p) } else { e.grab };
            u.cursor = match g { Grab::None => Cursor::Arrow, Grab::Move => Cursor::SizeAll, Grab::Corner(0 | 2) => Cursor::SizeNwse, Grab::Corner(_) => Cursor::SizeNesw };
        }
        if u.draws(FRAME) {
            u.set_view(FRAME);
            u.c.picture(FRAME.x, FRAME.y, size, &self.px);
            let (x, y, s) = e.frame();
            let f = rc(FRAME.x + x as f32, FRAME.y + y as f32, s as f32, s as f32);
            let (cx, cy, k) = (f.x + f.w / 2.0, f.y + f.h / 2.0, f.w / 2.0);
            u.c.shade_outside(FRAME, cx, cy, k, 0x080A0C, 0.69);
            u.c.outline(f, 0.0, 1.0, 0xFFFFFF, 0.56);
            u.c.outline(f, k, 2.5, ACCENT, 1.0);
            for (x, y) in e.corners() {
                let at = |v: f64, start: f32| start + (v as f32 - 6.0).clamp(0.0, CANVAS as f32 - 12.0);
                u.c.round(rc(at(x, FRAME.x), at(y, FRAME.y), 12.0, 12.0), 3.0, 0xFFFFFF, 1.0);
            }
            u.set_view(rc(0.0, 0.0, SIZE.0, SIZE.1));
        }

        let y = FRAME.bottom() + 11.0;
        let mut answer = None;
        if u.button(FILL, rc(20.0, y, 60.0, 34.0), "Fill", Some(RAISED)) { e.set(Area::FILLED); }
        if u.button(WHOLE, rc(88.0, y, 90.0, 34.0), "Fit whole", Some(RAISED)) { let w = e.whole(); e.set(w); }
        if u.button(CANCEL, rc(250.0, y, 80.0, 34.0), "Cancel", Some(RAISED)) || ev == Ev::Key(VK_ESCAPE) { answer = Some(None); }
        if u.button(USE, rc(338.0, y, 122.0, 34.0), "Use this area", Some(PRIMARY)) || (ev == Ev::Key(VK_RETURN) && u.focus <= EDITOR) { answer = Some(Some(e.area())); }
        if u.end() { unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) }; }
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
        WM_TIMER => with(|p| { p.frame = (p.frame + 1) % p.media.frames(); p.show_frame(); None }),
        WM_CLOSE => with(|_| Some(None)),
        _ => return DefWindowProcW(h, msg, wp, l),
    }
    0
}
