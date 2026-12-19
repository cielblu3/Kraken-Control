//! Reads GIFs and images with Windows' own decoder and converts them for the cooler's screen.

use crate::area::Area;
use crate::device::{LcdKind, LCD_SIZE, LCD_UNITS};
use crate::win::*;
use std::ptr::null_mut;
use crate::video::{self, Video};
use std::cell::RefCell;
use std::sync::{Arc, OnceLock};

fn start_gdiplus() {
    static STARTED: OnceLock<usize> = OnceLock::new();
    STARTED.get_or_init(|| unsafe {
        let mut token = 0;
        GdiplusStartup(&mut token, &GdiplusStartupInput { version: 1, debug: 0, no_thread: 0, no_codecs: 0 }, null_mut());
        token
    });
}

/// A GIF, still image or video, rendered to frames on request.
pub struct MediaFile {
    image: Ptr,
    stream: Ptr,
    dimension: GUID,
    pub width: u32,
    pub height: u32,
    /// Per-frame delay in hundredths of a second. One entry for a still image.
    pub delays: Vec<u32>,
    /// A video's frames, and the last one read back.
    video: Option<(Arc<Video>, RefCell<Option<(usize, Box<MediaFile>)>>)>,
}

unsafe impl Send for MediaFile {}

impl Drop for MediaFile {
    fn drop(&mut self) {
        unsafe {
            if !self.image.is_null() { GdipDisposeImage(self.image); }
            if !self.stream.is_null() {
                // IUnknown::Release is the third entry of every COM table.
                let table = *(self.stream as *const *const usize);
                let release: unsafe extern "system" fn(Ptr) -> u32 = std::mem::transmute(*table.add(2));
                release(self.stream);
            }
        }
    }
}

impl MediaFile {
    pub fn open(path: &std::path::Path) -> Result<MediaFile, String> {
        if video::is_video(path) { return Self::from_video(video::open(path)?); }
        Self::from_bytes(&std::fs::read(path).map_err(|e| e.to_string())?)
    }

    fn from_video(v: Arc<Video>) -> Result<MediaFile, String> {
        if v.jpegs.is_empty() { return Err("This video has no frames Windows could read.".into()); }
        Ok(MediaFile { image: null_mut(), stream: null_mut(), dimension: GUID::default(), width: v.width, height: v.height, delays: v.delays.clone(), video: Some((v, RefCell::new(None))) })
    }

    /// Runs `f` with the frame as a picture of its own: itself, or for a video the frame read back.
    fn with_frame<R>(&self, frame: usize, f: impl FnOnce(&MediaFile, usize) -> R) -> R {
        let Some((v, last)) = &self.video else { return f(self, frame) };
        let i = frame.min(v.jpegs.len() - 1);
        let mut last = last.borrow_mut();
        if last.as_ref().is_none_or(|l| l.0 != i) {
            match MediaFile::from_bytes(&v.jpegs[i]).map(MediaFile::unpacked) { Ok(m) => *last = Some((i, Box::new(m))), Err(_) => *last = None }
        }
        match last.as_ref() { Some((_, m)) => f(m, 0), None => f(&MediaFile::blank(self.width, self.height), 0) }
    }

    /// The picture as plain pixels in memory. Drawing a JPEG scaled straight from its file makes Windows unpack it
    /// many times over (about 50 ms for a 640 x 640 frame, against 3 ms this way).
    fn unpacked(self) -> MediaFile {
        const RGB32: i32 = 0x22009;
        const WRITE: u32 = 2;
        const READ_INTO_OWN: u32 = 1 | 4;
        unsafe {
            let (w, h) = (self.width as i32, self.height as i32);
            let mut image = null_mut();
            if GdipCreateBitmapFromScan0(w, h, 0, RGB32, null_mut(), &mut image) != 0 || image.is_null() { return self; }
            let plain = MediaFile { image, stream: null_mut(), dimension: GUID::default(), width: self.width, height: self.height, delays: vec![10], video: None };
            let mut to = BitmapData { w: 0, h: 0, stride: 0, format: 0, scan0: null_mut(), reserved: 0 };
            let r = [0, 0, w, h];
            if GdipBitmapLockBits(plain.image, &r, WRITE, RGB32, &mut to) != 0 { return self; }
            let mut from = BitmapData { w: w as u32, h: h as u32, stride: to.stride, format: RGB32, scan0: to.scan0, reserved: 0 };
            let ok = GdipBitmapLockBits(self.image, &r, READ_INTO_OWN, RGB32, &mut from) == 0 && GdipBitmapUnlockBits(self.image, &mut from) == 0;
            GdipBitmapUnlockBits(plain.image, &mut to);
            if ok { plain } else { self }
        }
    }

    /// Nothing to draw, for a frame that could not be read.
    fn blank(width: u32, height: u32) -> MediaFile { MediaFile { image: null_mut(), stream: null_mut(), dimension: GUID::default(), width, height, delays: vec![10], video: None } }

    /// From the bytes of an image file. Windows keeps its own copy.
    pub fn from_bytes(bytes: &[u8]) -> Result<MediaFile, String> {
        start_gdiplus();
        const FRAME_DELAY: u32 = 0x5100;
        const GIF: GUID = GUID(0xb96b3cb0, 0x0728, 0x11d3, [0x9d, 0x7b, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e]);
        unsafe {
            let mut m = MediaFile { image: null_mut(), stream: SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32), dimension: GUID::default(), width: 0, height: 0, delays: vec![], video: None };
            if m.stream.is_null() || GdipLoadImageFromStream(m.stream, &mut m.image) != 0 { return Err("This file is not an image Windows can read.".into()); }
            GdipGetImageWidth(m.image, &mut m.width);
            GdipGetImageHeight(m.image, &mut m.height);
            if m.width == 0 || m.height == 0 { return Err("This image is empty.".into()); }
            let mut format = GUID::default();
            GdipGetImageRawFormat(m.image, &mut format);
            let mut frames = 1;
            if format == GIF {
                GdipImageGetFrameDimensionsList(m.image, &mut m.dimension, 1);
                GdipImageGetFrameCount(m.image, &m.dimension, &mut frames);
            }
            let mut raw: Vec<u32> = vec![];
            let mut size = 0;
            if frames > 1 && GdipGetPropertyItemSize(m.image, FRAME_DELAY, &mut size) == 0 {
                // A header of 24 bytes, then the values the header points to.
                let mut buf = vec![0u64; size as usize / 8 + 1];
                if GdipGetPropertyItem(m.image, FRAME_DELAY, size, buf.as_mut_ptr() as *mut u8) == 0 {
                    let head = buf.as_ptr() as *const u32;
                    let (n, p) = (*head.add(1) as usize / 4, *(head.add(4) as *const *const u32));
                    raw = std::slice::from_raw_parts(p, n).to_vec();
                }
            }
            // Browsers also treat 0 and 1 as 10.
            m.delays = (0..frames.max(1) as usize).map(|i| raw.get(i).copied().filter(|&d| d >= 2).unwrap_or(10)).collect();
            Ok(m)
        }
    }

    pub fn frames(&self) -> usize { self.delays.len() }
    /// A video longer than what is kept of it.
    pub fn cut_short(&self) -> bool { self.video.as_ref().is_some_and(|v| v.0.cut) }
    pub fn whole(&self) -> Area { Area::whole(self.width as f64, self.height as f64) }

    /// Renders part of a frame as size x size 0x00RRGGBB pixels on black. `turns` are clockwise quarter turns.
    pub fn render(&self, frame: usize, size: usize, area: Area, turns: i32, px: &mut Vec<u32>) {
        const RGB32: i32 = 0x22009; // 32 bits per pixel, the fourth byte unused
        let (w, h) = (self.width as f64, self.height as f64);
        // A picture that already has the size wanted, such as a web page, is copied as it is.
        let copied = self.video.is_none() && self.frames() == 1 && self.width as usize == size && self.height as usize == size && area.clamped(w, h).size > 0.999_999 && unsafe {
            const READ_INTO_OWN: u32 = 1 | 4;
            px.clear();
            px.resize(size * size, 0);
            let mut d = BitmapData { w: size as u32, h: size as u32, stride: size as i32 * 4, format: RGB32, scan0: px.as_mut_ptr() as *mut u8, reserved: 0 };
            let r = [0, 0, size as i32, size as i32];
            GdipBitmapLockBits(self.image, &r, READ_INTO_OWN, RGB32, &mut d) == 0 && GdipBitmapUnlockBits(self.image, &mut d) == 0
        };
        if copied { for p in px.iter_mut() { *p &= 0xFFFFFF; } } else {
            let a = area.clamped(w, h);
            let side = a.size * w.min(h);
            self.draw(frame, size, size, (a.x * w - side / 2.0, a.y * h - side / 2.0, side, side), px);
        }
        if turns & 3 != 0 {
            let src = std::mem::replace(px, vec![0; size * size]);
            let n = size - 1;
            for y in 0..size {
                for x in 0..size {
                    px[y * size + x] = match turns & 3 { 1 => src[(n - x) * size + y], 2 => src[(n - y) * size + n - x], _ => src[x * size + n - y] };
                }
            }
        }
    }

    /// Renders a frame as w x h pixels on black: filling them and cutting off what sticks out, or whole.
    pub fn render_fit(&self, frame: usize, w: usize, h: usize, fill: bool, px: &mut Vec<u32>) {
        let (iw, ih) = (self.width as f64, self.height as f64);
        let s = if fill { (w as f64 / iw).max(h as f64 / ih) } else { (w as f64 / iw).min(h as f64 / ih) };
        let (fw, fh) = (w as f64 / s, h as f64 / s);
        self.draw(frame, w, h, ((iw - fw) / 2.0, (ih - fh) / 2.0, fw, fh), px);
    }

    /// Renders the part of a frame an area picks as w x h pixels on black, for a screen of that shape.
    pub fn render_area(&self, frame: usize, w: usize, h: usize, area: Area, px: &mut Vec<u32>) {
        let (iw, ih, aspect) = (self.width as f64, self.height as f64, w as f64 / h as f64);
        let a = area.clamped_for(iw, ih, aspect);
        let (fw, fh) = a.frame(iw, ih, aspect);
        self.draw(frame, w, h, (a.x * iw - fw / 2.0, a.y * ih - fh / 2.0, fw, fh), px);
    }

    /// Draws the part of a frame from `left`, `top`, `fw` by `fh` picture pixels, as w x h pixels on black.
    fn draw(&self, frame: usize, w: usize, h: usize, (left, top, fw, fh): (f64, f64, f64, f64), px: &mut Vec<u32>) { self.draw_as(frame, w, h, (left, top, fw, fh), px, false) }

    /// Draws as `draw` does, or with see-through parts kept (premultiplied 0xAARRGGBB) when `alpha`.
    fn draw_as(&self, frame: usize, w: usize, h: usize, (left, top, fw, fh): (f64, f64, f64, f64), px: &mut Vec<u32>, alpha: bool) {
        const RGB32: i32 = 0x22009;
        const PARGB32: i32 = 0xE200B;
        let format = if alpha { PARGB32 } else { RGB32 };
        const HIGH_QUALITY_BICUBIC: i32 = 7;
        const HIGH_QUALITY: i32 = 2;
        const TILE_FLIP_XY: i32 = 3;
        const PIXELS: i32 = 2;
        px.clear();
        px.resize(w * h, 0);
        self.with_frame(frame, |m, frame| unsafe {
            if m.image.is_null() { return; }
            if m.frames() > 1 { GdipImageSelectActiveFrame(m.image, &m.dimension, frame as u32); }
            let (iw, ih) = (m.width as f64, m.height as f64);
            // A video's frames are copied or scaled here: Windows' own scaling takes 30 to 100 ms for each.
            if self.video.is_some() && fw / w as f64 <= 2.0 && fh / h as f64 <= 2.0 {
                const READ: u32 = 1;
                let mut d = BitmapData { w: 0, h: 0, stride: 0, format: 0, scan0: null_mut(), reserved: 0 };
                if GdipBitmapLockBits(m.image, &[0, 0, m.width as i32, m.height as i32], READ, RGB32, &mut d) == 0 {
                    let fits = d.stride == d.w as i32 * 4;
                    if fits { scale(std::slice::from_raw_parts(d.scan0 as *const u32, d.w as usize * d.h as usize), d.w as usize, d.h as usize, (left, top, fw, fh), px, w, h); }
                    GdipBitmapUnlockBits(m.image, &mut d);
                    if fits { return; }
                }
            }
            let (mut bmp, mut g, mut attr) = (null_mut(), null_mut(), null_mut());
            GdipCreateBitmapFromScan0(w as i32, h as i32, w as i32 * 4, format, px.as_mut_ptr() as *mut u8, &mut bmp);
            GdipGetImageGraphicsContext(bmp, &mut g);
            GdipSetInterpolationMode(g, HIGH_QUALITY_BICUBIC);
            GdipSetPixelOffsetMode(g, HIGH_QUALITY);
            GdipCreateImageAttributes(&mut attr);
            GdipSetImageAttributesWrapMode(attr, TILE_FLIP_XY, 0, 0); // avoids dark fringes at the edges
            let (sx, sy) = (w as f64 / fw, h as f64 / fh);
            // Only the part of the picture inside the area is drawn, so a tight area stays fast.
            let (x0, y0, x1, y1) = (left.max(0.0), top.max(0.0), iw.min(left + fw), ih.min(top + fh));
            if x1 > x0 && y1 > y0 {
                let at = |x: f64, y: f64| PointF { x: ((x - left) * sx) as f32, y: ((y - top) * sy) as f32 };
                let corners = [at(x0, y0), at(x1, y0), at(x0, y1)];
                GdipDrawImagePointsRect(g, m.image, corners.as_ptr(), 3, x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32, PIXELS, attr, null_mut(), null_mut());
            }
            GdipDisposeImageAttributes(attr);
            GdipDeleteGraphics(g);
            GdipDisposeImage(bmp);
        });
        if !alpha { for p in px.iter_mut() { *p &= 0xFFFFFF; } }
    }

    /// A frame as w x h premultiplied 0xAARRGGBB pixels, see-through parts kept: filling them (cutting off what sticks
    /// out), whole, or stretched to them.
    pub fn render_alpha(&self, frame: usize, w: usize, h: usize, fit: u8, px: &mut Vec<u32>) {
        let (iw, ih) = (self.width as f64, self.height as f64);
        let rect = match fit {
            2 => (0.0, 0.0, iw, ih),
            _ => {
                let s = if fit == 0 { (w as f64 / iw).max(h as f64 / ih) } else { (w as f64 / iw).min(h as f64 / ih) };
                let (fw, fh) = (w as f64 / s, h as f64 / s);
                ((iw - fw) / 2.0, (ih - fh) / 2.0, fw, fh)
            }
        };
        self.draw_as(frame, w, h, rect, px, true);
    }
}

/// Scales the part of `src` (sw x sh pixels) from `left`, `top`, `fw` by `fh` to w x h opaque pixels, blending neighbours.
/// What lies outside the picture is left as it is in `out`.
fn scale(src: &[u32], sw: usize, sh: usize, (left, top, fw, fh): (f64, f64, f64, f64), out: &mut [u32], w: usize, h: usize) {
    const OPAQUE: u32 = 0xFF00_0000;
    // For each pixel: the two neighbours it lies between and how far along, in 256ths; None outside the picture.
    let spots = |n: usize, from: f64, len: f64, size: usize| -> Vec<Option<(usize, usize, u32)>> {
        (0..n).map(|i| {
            let p = from + (i as f64 + 0.5) * len / n as f64;
            if p < 0.0 || p > size as f64 { return None; }
            let q = ((p - 0.5).clamp(0.0, (size - 1) as f64) * 256.0).round() as usize;
            Some((q >> 8, ((q >> 8) + 1).min(size - 1), (q & 255) as u32))
        }).collect()
    };
    let mix = |a: u32, b: u32, f: u32| {
        let rb = ((a & 0xFF00FF) * (256 - f) + (b & 0xFF00FF) * f) >> 8 & 0xFF00FF;
        let g = ((a >> 8 & 0xFF) * (256 - f) + (b >> 8 & 0xFF) * f) & 0xFF00;
        rb | g
    };
    let (xs, ys) = (spots(w, left, fw, sw), spots(h, top, fh, sh));
    let Some(first) = xs.iter().position(|x| x.is_some()) else { return };
    let xs: Vec<_> = xs.into_iter().flatten().collect();
    let same = xs.iter().enumerate().all(|(i, x)| x.2 == 0 && x.0 == xs[0].0 + i);
    let row = |y: usize, to: &mut Vec<u32>| {
        let s = &src[y * sw..(y + 1) * sw];
        to.clear();
        if same { to.extend_from_slice(&s[xs[0].0..xs[0].0 + xs.len()]); } else { to.extend(xs.iter().map(|&(a, b, f)| mix(s[a], s[b], f))); }
    };
    // The two source rows last scaled across are kept: enlarging, most rows use them again.
    let (mut a, mut b, mut at) = (vec![], vec![], (usize::MAX, usize::MAX));
    for (y, spot) in ys.iter().enumerate() {
        let Some((y0, y1, f)) = *spot else { continue };
        if at.0 != y0 { if at.1 == y0 { std::mem::swap(&mut a, &mut b); at = (y0, usize::MAX); } else { row(y0, &mut a); at.0 = y0; } }
        let to = &mut out[y * w + first..y * w + first + xs.len()];
        if f == 0 { for (o, p) in to.iter_mut().zip(&a) { *o = p | OPAQUE; } continue; }
        if at.1 != y1 { row(y1, &mut b); at.1 = y1; }
        for ((o, &p), &q) in to.iter_mut().zip(&a).zip(&b) { *o = mix(p, q, f) | OPAQUE; }
    }
}

/// Makes w x h pixels (0x00RRGGBB) into dw x dh.
pub fn shrink(px: &[u32], w: usize, h: usize, dw: usize, dh: usize) -> Vec<u32> {
    start_gdiplus();
    const RGB32: i32 = 0x22009;
    const HIGH_QUALITY_BILINEAR: i32 = 6;
    const HIGH_QUALITY: i32 = 2;
    const TILE_FLIP_XY: i32 = 3;
    const PIXELS: i32 = 2;
    let mut out = vec![0u32; dw * dh];
    unsafe {
        let (mut src, mut bmp, mut g, mut attr) = (null_mut(), null_mut(), null_mut(), null_mut());
        GdipCreateBitmapFromScan0(w as i32, h as i32, w as i32 * 4, RGB32, px.as_ptr() as *mut u8, &mut src);
        GdipCreateBitmapFromScan0(dw as i32, dh as i32, dw as i32 * 4, RGB32, out.as_mut_ptr() as *mut u8, &mut bmp);
        GdipGetImageGraphicsContext(bmp, &mut g);
        GdipSetInterpolationMode(g, HIGH_QUALITY_BILINEAR);
        GdipSetPixelOffsetMode(g, HIGH_QUALITY);
        GdipCreateImageAttributes(&mut attr);
        GdipSetImageAttributesWrapMode(attr, TILE_FLIP_XY, 0, 0);
        let corners = [PointF { x: 0.0, y: 0.0 }, PointF { x: dw as f32, y: 0.0 }, PointF { x: 0.0, y: dh as f32 }];
        GdipDrawImagePointsRect(g, src, corners.as_ptr(), 3, 0.0, 0.0, w as f32, h as f32, PIXELS, attr, null_mut(), null_mut());
        GdipDisposeImageAttributes(attr);
        GdipDeleteGraphics(g);
        GdipDisposeImage(bmp);
        GdipDisposeImage(src);
    }
    for p in out.iter_mut() { *p &= 0xFFFFFF; }
    out
}
/// Encodes w x h pixels (0x00RRGGBB) as a JPEG with Windows' own encoder.
pub fn jpeg(px: &[u32], w: usize, h: usize, quality: u32) -> Result<Vec<u8>, String> {
    start_gdiplus();
    const RGB32: i32 = 0x22009;
    const JPEG: GUID = GUID(0x557cf401, 0x1a04, 0x11d3, [0x9a, 0x73, 0x00, 0x00, 0xf8, 0x1e, 0xf3, 0x2e]);
    const QUALITY: GUID = GUID(0x1d5be4b5, 0xfa4a, 0x452d, [0x9c, 0xdd, 0x5d, 0xb3, 0x51, 0x05, 0xe7, 0xeb]);
    const LONG: u32 = 4;
    assert_eq!(px.len(), w * h);
    let q = quality.min(100);
    unsafe {
        let mut bmp = null_mut();
        if GdipCreateBitmapFromScan0(w as i32, h as i32, w as i32 * 4, RGB32, px.as_ptr() as *mut u8, &mut bmp) != 0 { return Err("The picture could not be made.".into()); }
        let stream = SHCreateMemStream(std::ptr::null(), 0);
        if stream.is_null() { GdipDisposeImage(bmp); return Err("No memory for the picture.".into()); }
        let params = EncoderParameters { count: 1, param: EncoderParameter { guid: QUALITY, values: 1, kind: LONG, value: &q } };
        let r = GdipSaveImageToStream(bmp, stream, &JPEG, &params);
        GdipDisposeImage(bmp);
        // IStream: Read is entry 3, Seek entry 5, Release entry 2.
        let table = *(stream as *const *const usize);
        let read: unsafe extern "system" fn(Ptr, *mut u8, u32, *mut u32) -> i32 = std::mem::transmute(*table.add(3));
        let seek: unsafe extern "system" fn(Ptr, i64, u32, *mut u64) -> i32 = std::mem::transmute(*table.add(5));
        let release: unsafe extern "system" fn(Ptr) -> u32 = std::mem::transmute(*table.add(2));
        let mut out = vec![];
        let mut size = 0u64;
        if r == 0 && seek(stream, 0, 2, &mut size) >= 0 && size > 0 && seek(stream, 0, 0, null_mut()) >= 0 {
            out = vec![0u8; size as usize];
            let mut got = 0;
            if read(stream, out.as_mut_ptr(), size as u32, &mut got) < 0 { out.clear(); } else { out.truncate(got as usize); }
        }
        release(stream);
        if out.is_empty() { Err(format!("The picture could not be made into a JPEG ({r}).")) } else { Ok(out) }
    }
}

// ---- fitting into the screen's memory -------------------------------------------

pub struct Converted { pub kind: LcdKind, pub data: Vec<u8>, pub used: usize, pub total: usize, pub colors: usize }

#[derive(Clone, Copy)]
struct Level { colors: usize, dither: bool, step: usize }
const fn level(colors: usize, dither: bool, step: usize) -> Level { Level { colors, dither, step } }

/// From best to smallest. The first that fits in the screen's memory is used.
const LEVELS: [Level; 12] = [
    level(256, true, 1), level(256, false, 1), level(128, false, 1), level(64, false, 1), level(64, false, 2), level(32, false, 2),
    level(32, false, 3), level(32, false, 4), level(32, false, 6), level(16, false, 8), level(16, false, 12), level(16, false, 20),
];

pub const DEFAULT_LIMIT: usize = (LCD_UNITS - 1) * 1024;

/// Converts for the screen. `progress` gets the part done and returns false to stop.
pub fn encode(m: &MediaFile, area: Area, turns: i32, limit: usize, progress: &mut dyn FnMut(f64) -> bool) -> Result<Converted, String> {
    let total = m.frames();
    if total == 1 {
        let mut px = vec![];
        m.render(0, LCD_SIZE, area, turns, &mut px);
        let data = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 0]).collect();
        return Ok(Converted { kind: LcdKind::Static, data, used: 1, total: 1, colors: 0 });
    }
    for l in LEVELS {
        if total / l.step < 2 && l.step > 1 { break; }
        if estimate(m, area, turns, l) > limit as f64 * 1.1 { continue; }
        if let Some(data) = try_encode(m, area, turns, l, limit, progress)? {
            return Ok(Converted { kind: LcdKind::Gif, data, used: total.div_ceil(l.step), total, colors: l.colors });
        }
    }
    Err("This GIF is too long for the screen's 24 MB memory. Try a shorter one.".into())
}

/// The size expected from converting up to five frames.
fn estimate(m: &MediaFile, area: Area, turns: i32, l: Level) -> f64 {
    let frames = m.frames().div_ceil(l.step);
    let samples = 5.min(frames - 1);
    let mut sum = 0;
    let mut px = vec![];
    for s in 0..samples {
        let f = (1 + s * (frames - 1) / samples) * l.step;
        let mut w = GifWriter::new(LCD_SIZE, l.colors, l.dither);
        m.render(f - l.step, LCD_SIZE, area, turns, &mut px);
        w.skip(&px);
        m.render(f, LCD_SIZE, area, turns, &mut px);
        w.add(&px, 1);
        sum += w.out.len();
    }
    sum as f64 / samples as f64 * frames as f64
}

fn try_encode(m: &MediaFile, area: Area, turns: i32, l: Level, limit: usize, progress: &mut dyn FnMut(f64) -> bool) -> Result<Option<Vec<u8>>, String> {
    let mut w = GifWriter::new(LCD_SIZE, l.colors, l.dither);
    let mut px = vec![];
    for (i, d) in m.delays.chunks(l.step).enumerate() {
        m.render(i * l.step, LCD_SIZE, area, turns, &mut px);
        w.add(&px, d.iter().sum());
        if w.out.len() >= limit { return Ok(None); }
        if !progress((i * l.step + 1) as f64 / m.frames() as f64) { return Err("Stopped.".into()); }
    }
    w.out.push(0x3B);
    Ok(Some(w.out))
}

// ---- GIF writing ----------------------------------------------------------------

const BAYER: [i32; 64] = [
    0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26,
    12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30, 54, 22,
    3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25,
    15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21,
];

/// How much brighter or darker a pixel counts before rounding, so flat areas blend instead of banding.
pub fn bayer(x: usize, y: usize) -> i32 { BAYER[(y & 7) * 8 + (x & 7)] - 32 }

const CELLS: usize = 32768;
#[derive(Clone, Copy, Default)]
struct Cell { n: u32, r: u32, g: u32, b: u32 }

struct Group { cells: Vec<u16>, count: u64, axis: u32, range: i32 }

impl Group {
    fn new(cells: Vec<u16>, all: &[Cell]) -> Group {
        let mut g = Group { count: cells.iter().map(|&c| all[c as usize].n as u64).sum(), cells, axis: 0, range: -1 };
        for shift in [5, 10, 0] { // green first: the eye is most sensitive to it
            let (lo, hi) = g.cells.iter().fold((31, 0), |(lo, hi), c| { let v = (c >> shift & 31) as i32; (v.min(lo), v.max(hi)) });
            if hi - lo > g.range { g.range = hi - lo; g.axis = shift; }
        }
        g
    }
}

const HASH: usize = 16384;

/// Writes a looping GIF with one palette per frame. Each frame stores only the rectangle
/// that changed since the previous one.
pub struct GifWriter {
    pub out: Vec<u8>,
    size: usize,
    max_colors: usize,
    dither: bool,
    previous: Vec<u32>,
    cells: Vec<Cell>,
    hash: Vec<(u32, u32, u32)>, // stamp, key, code
    stamp: u32,
}

impl GifWriter {
    pub fn new(size: usize, max_colors: usize, dither: bool) -> GifWriter {
        let mut out = b"GIF89a".to_vec();
        let s = (size as u16).to_le_bytes();
        out.extend([s[0], s[1], s[0], s[1], 0x70, 0, 0]); // no global palette
        out.extend(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\x00\x00\x00"); // loop forever
        GifWriter { out, size, max_colors, dither, previous: vec![], cells: vec![Cell::default(); CELLS], hash: vec![(0, 0, 0); HASH], stamp: 0 }
    }

    fn short(&mut self, v: usize) { self.out.extend((v as u16).to_le_bytes()); }

    /// Takes a frame as already on screen without writing it.
    pub fn skip(&mut self, px: &[u32]) { self.previous = px.to_vec(); }

    /// The rectangle that differs from the previous frame: left, top, width, height.
    fn changed(&self, px: &[u32]) -> (usize, usize, usize, usize) {
        let n = self.size;
        if self.previous.is_empty() { return (0, 0, n, n); }
        let (mut x0, mut x1, mut y0, mut y1) = (n, 0, n, 0);
        for (y, (a, b)) in px.chunks_exact(n).zip(self.previous.chunks_exact(n)).enumerate() {
            if a == b { continue; }
            let first = a.iter().zip(b).position(|(p, q)| p != q).unwrap();
            let last = a.iter().zip(b).rposition(|(p, q)| p != q).unwrap();
            x0 = x0.min(first);
            x1 = x1.max(last);
            y0 = y0.min(y);
            y1 = y;
        }
        if x0 == n { return (0, 0, 1, 1); } // unchanged: one pixel keeps the timing
        (x0, y0, x1 - x0 + 1, y1 - y0 + 1)
    }

    pub fn add(&mut self, px: &[u32], delay: u32) {
        let (x0, y0, w, h) = self.changed(px);
        let (palette, idx) = self.quantize(px, x0, y0, w, h);
        self.previous.clear();
        self.previous.extend_from_slice(px);
        let mut bits = 2;
        while 1 << bits < palette.len() { bits += 1; }

        self.out.extend([0x21, 0xF9, 4, 1 << 2]); // leave the frame in place for the next one
        self.short(delay.min(65535) as usize);
        self.out.extend([0, 0, 0x2C]);
        for v in [x0, y0, w, h] { self.short(v); }
        self.out.push(0x80 | (bits - 1) as u8);
        for i in 0..1 << bits {
            let c = palette.get(i).copied().unwrap_or(0);
            self.out.extend([(c >> 16) as u8, (c >> 8) as u8, c as u8]);
        }
        self.lzw(&idx, bits);
    }

    /// Colour reduction: median cut over 15-bit colour cells.
    fn quantize(&mut self, px: &[u32], x0: usize, y0: usize, w: usize, h: usize) -> (Vec<u32>, Vec<u8>) {
        self.cells.fill(Cell::default());
        let mut at = Vec::with_capacity(w * h);
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let c = px[y * self.size + x];
                let (r, g, b) = (c >> 16 & 255, c >> 8 & 255, c & 255);
                let d = if self.dither { bayer(x, y) >> 3 } else { 0 }; // -4 to 3: half a cell
                let near = |v: u32| ((v as i32 + d).clamp(0, 255) >> 3) as usize;
                let cell = near(r) << 10 | near(g) << 5 | near(b);
                at.push(cell as u16);
                let s = &mut self.cells[cell];
                s.n += 1; s.r += r; s.g += g; s.b += b;
            }
        }
        let used: Vec<u16> = (0..CELLS as u16).filter(|&c| self.cells[c as usize].n > 0).collect();
        let mut groups = vec![Group::new(used, &self.cells)];
        while groups.len() < self.max_colors {
            let score = |g: &Group| g.range as f64 * (g.count as f64).sqrt();
            let best = (0..groups.len()).max_by(|&a, &b| score(&groups[a]).total_cmp(&score(&groups[b]))).unwrap();
            if groups[best].range <= 0 { break; }
            let mut g = groups.swap_remove(best);
            g.cells.sort_unstable_by_key(|c| (c >> g.axis & 31, *c));
            let (mut run, mut cut) = (0, 1);
            for (i, &c) in g.cells[..g.cells.len() - 1].iter().enumerate() {
                run += self.cells[c as usize].n as u64;
                cut = i + 1;
                if run >= g.count / 2 { break; }
            }
            let right = g.cells.split_off(cut);
            groups.push(Group::new(g.cells, &self.cells));
            groups.push(Group::new(right, &self.cells));
        }
        let mut map = vec![0u8; CELLS];
        let palette = groups.iter().enumerate().map(|(i, group)| {
            let (mut r, mut g, mut b) = (0u64, 0u64, 0u64);
            for &c in &group.cells {
                let s = self.cells[c as usize];
                r += s.r as u64; g += s.g as u64; b += s.b as u64;
                map[c as usize] = i as u8;
            }
            let n = group.count;
            (((r + n / 2) / n) << 16 | ((g + n / 2) / n) << 8 | (b + n / 2) / n) as u32
        }).collect();
        (palette, at.iter().map(|&c| map[c as usize]).collect())
    }

    fn lzw(&mut self, data: &[u8], min_bits: u32) {
        self.out.push(min_bits as u8);
        let mut block = Vec::with_capacity(255);
        let (mut buf, mut held) = (0u32, 0u32);
        let out = &mut self.out;
        let mut put = |out: &mut Vec<u8>, b: u8| {
            block.push(b);
            if block.len() == 255 { out.push(255); out.append(&mut block); }
        };
        let mut emit = |out: &mut Vec<u8>, code: u32, width: u32, last: bool| {
            buf |= code << held;
            held += width;
            while held >= 8 { put(out, buf as u8); buf >>= 8; held -= 8; }
            if last && held > 0 { put(out, buf as u8); }
        };
        let clear = 1u32 << min_bits;
        let (mut width, mut next) = (min_bits + 1, clear + 2);
        self.stamp += 1;
        emit(out, clear, width, false);
        let mut prefix = data[0] as u32;
        for &b in &data[1..] {
            let key = prefix << 8 | b as u32;
            let mut slot = (key.wrapping_mul(2654435761) >> 18) as usize;
            while self.hash[slot].0 == self.stamp && self.hash[slot].1 != key { slot = (slot + 1) & (HASH - 1); }
            if self.hash[slot].0 == self.stamp { prefix = self.hash[slot].2; continue; }
            emit(out, prefix, width, false);
            if next == 4096 {
                emit(out, clear, width, false);
                width = min_bits + 1;
                next = clear + 2;
                self.stamp += 1;
            } else {
                // The decoder is one entry behind, so the width grows when this code is added.
                if next == 1 << width { width += 1; }
                self.hash[slot] = (self.stamp, key, next);
                next += 1;
            }
            prefix = b as u32;
        }
        emit(out, prefix, width, false);
        if next == 1 << width && width < 12 { width += 1; }
        emit(out, clear + 1, width, true);
        if !block.is_empty() { out.push(block.len() as u8); out.append(&mut block); }
        out.push(0);
    }
}

/// Compresses pixels for the screen's live mode: "q565", a variant of QOI with 16-bit colours.
/// Only plain pixels and repeats are used, the two codes others confirmed on this cooler.
/// `shift` drops more low bits of each colour, for fewer and longer repeats.
pub fn q565(px: &[u32], width: usize, height: usize, shift: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len() / 2);
    out.extend(b"q565");
    out.extend((width as u16).to_le_bytes());
    out.extend((height as u16).to_le_bytes());
    let keep = |c: u32, bits: u32| (c >> (8 - bits + shift)) << shift;
    let (mut last, mut run) = (u32::MAX, 0u8);
    for &p in &px[..width * height] {
        let v = keep(p >> 16 & 255, 5) << 11 | keep(p >> 8 & 255, 6) << 5 | keep(p & 255, 5);
        if v == last {
            run += 1;
            if run == 62 { out.push(0xC0 | 61); run = 0; }
            continue;
        }
        if run > 0 { out.push(0xC0 | (run - 1)); run = 0; }
        out.push(0xFE);
        out.extend((v as u16).to_le_bytes());
        last = v;
    }
    if run > 0 { out.push(0xC0 | (run - 1)); }
    out.push(0xFF);
    out
}

/// The pixels of a q565 stream as written by `q565`, for checks.
pub fn q565_pixels(data: &[u8]) -> Option<(usize, Vec<u16>)> {
    if !data.starts_with(b"q565") || data.len() < 9 { return None; }
    let w = u16::from_le_bytes([data[4], data[5]]) as usize;
    let h = u16::from_le_bytes([data[6], data[7]]) as usize;
    let (mut px, mut i) = (Vec::with_capacity(w * h), 8);
    loop {
        match *data.get(i)? {
            0xFF => break,
            0xFE => { px.push(u16::from_le_bytes([*data.get(i + 1)?, *data.get(i + 2)?])); i += 3; }
            b if b >= 0xC0 => { let last = *px.last()?; px.extend(std::iter::repeat_n(last, (b & 63) as usize + 1)); i += 1; }
            _ => return None,
        }
    }
    (px.len() == w * h).then_some((w, px))
}