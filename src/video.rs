//! Reads videos, such as H.264 MP4 files, with Windows' own Media Foundation. Its libraries are
//! loaded only when a video is opened, so the app stays small otherwise. The frames are kept as
//! JPEGs, small enough for the screens, and then used like the frames of a GIF.

use crate::util::{log, wide};
use crate::win::*;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::{Arc, Mutex, OnceLock, Weak};

/// Longest side of the frames kept: the LT360 Vision's screen is 854 wide.
const MAX_SIDE: usize = 854;
const MAX_FPS: i64 = 20;
const MAX_SECONDS: i64 = 45;
/// The most memory the frames may take.
const MAX_BYTES: usize = 64 << 20;
const QUALITY: u32 = 88;

pub const EXTENSIONS: [&str; 7] = ["mp4", "m4v", "mov", "mkv", "webm", "wmv", "avi"];

pub fn is_video(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

pub struct Video {
    pub width: u32,
    pub height: u32,
    pub jpegs: Vec<Vec<u8>>,
    /// In hundredths of a second, as for a GIF.
    pub delays: Vec<u32>,
    /// The video was longer than what is kept.
    pub cut: bool,
}

/// Opens a video, or gives the one already open. Only one is read at a time, so the preview and
/// the screens asking at once share the work.
pub fn open(path: &Path) -> Result<Arc<Video>, String> {
    static BUSY: Mutex<()> = Mutex::new(());
    static OPEN: Mutex<Vec<(PathBuf, Option<std::time::SystemTime>, Weak<Video>)>> = Mutex::new(Vec::new());
    let _one = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    open.retain(|e| e.2.strong_count() > 0);
    if let Some(v) = open.iter().find(|e| e.0 == path && e.1 == changed).and_then(|e| e.2.upgrade()) { return Ok(v); }
    drop(open);
    let started = std::time::Instant::now();
    let v = Arc::new(decode(path)?);
    log(&format!("Video read: {}x{}, {} frames, {} KB, in {:.1} s{}", v.width, v.height, v.jpegs.len(), v.jpegs.iter().map(|j| j.len()).sum::<usize>() / 1024,
        started.elapsed().as_secs_f64(), if v.cut { ", cut short" } else { "" }));
    OPEN.lock().unwrap_or_else(|e| e.into_inner()).push((path.to_path_buf(), changed, Arc::downgrade(&v)));
    Ok(v)
}

// ---- Media Foundation, called through its COM tables ----------------------------

type Hr = i32;

const ENABLE_VIDEO_PROCESSING: GUID = GUID(0xfb394f3d, 0xccf1, 0x42ee, [0xbb, 0xb3, 0xf9, 0xb8, 0x45, 0xd5, 0x68, 0x1d]);
const MT_MAJOR_TYPE: GUID = GUID(0x48eba18e, 0xf8c9, 0x4687, [0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f]);
const MT_SUBTYPE: GUID = GUID(0xf7e34c9a, 0x42e8, 0x4714, [0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5]);
const MT_FRAME_SIZE: GUID = GUID(0x1652c33d, 0xd6b2, 0x4012, [0xb8, 0x34, 0x72, 0x03, 0x08, 0x49, 0xa3, 0x7d]);
const MT_DEFAULT_STRIDE: GUID = GUID(0x644b4e48, 0x1e02, 0x4516, [0xb0, 0xeb, 0xc0, 0x1c, 0xa9, 0xd4, 0x9a, 0xc6]);
pub const MEDIATYPE_VIDEO: GUID = GUID(0x73646976, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);
pub const FORMAT_RGB32: GUID = GUID(0x00000016, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);
const IID_2D_BUFFER: GUID = GUID(0x7dc9d5f9, 0x9ed9, 0x44ec, [0x9b, 0xbf, 0x06, 0x00, 0xbb, 0x58, 0x9f, 0xbb]);

const ALL_STREAMS: u32 = 0xFFFF_FFFE;
const FIRST_VIDEO: u32 = 0xFFFF_FFFC;
const END_OF_STREAM: u32 = 2;
const TYPE_CHANGED: u32 = 0x20;

/// The entry `i` of a COM object's table.
pub unsafe fn method<T: Copy>(obj: Ptr, i: usize) -> T {
    let table = *(obj as *const *const usize);
    std::mem::transmute_copy(&*table.add(i))
}

/// A COM object, released when dropped.
pub struct Com(pub Ptr);
impl Drop for Com {
    fn drop(&mut self) { if !self.0.is_null() { unsafe { method::<unsafe extern "system" fn(Ptr) -> u32>(self.0, 2)(self.0) }; } }
}

// IMFAttributes, which media types and samples start with.
pub unsafe fn get_u32(o: Ptr, k: &GUID) -> Option<u32> { let mut v = 0; (method::<unsafe extern "system" fn(Ptr, *const GUID, *mut u32) -> Hr>(o, 7)(o, k, &mut v) >= 0).then_some(v) }
pub unsafe fn get_u64(o: Ptr, k: &GUID) -> Option<u64> { let mut v = 0; (method::<unsafe extern "system" fn(Ptr, *const GUID, *mut u64) -> Hr>(o, 8)(o, k, &mut v) >= 0).then_some(v) }
pub unsafe fn set_u32(o: Ptr, k: &GUID, v: u32) -> Hr { method::<unsafe extern "system" fn(Ptr, *const GUID, u32) -> Hr>(o, 21)(o, k, v) }
pub unsafe fn set_u64(o: Ptr, k: &GUID, v: u64) -> Hr { method::<unsafe extern "system" fn(Ptr, *const GUID, u64) -> Hr>(o, 22)(o, k, v) }
pub unsafe fn set_guid(o: Ptr, k: &GUID, v: &GUID) -> Hr { method::<unsafe extern "system" fn(Ptr, *const GUID, *const GUID) -> Hr>(o, 24)(o, k, v) }

/// What is used from Media Foundation's libraries.
pub struct Mf {
    pub create_attributes: unsafe extern "system" fn(*mut Ptr, u32) -> Hr,
    pub create_media_type: unsafe extern "system" fn(*mut Ptr) -> Hr,
    pub create_sample: unsafe extern "system" fn(*mut Ptr) -> Hr,
    pub create_memory_buffer: unsafe extern "system" fn(u32, *mut Ptr) -> Hr,
    reader_from_url: unsafe extern "system" fn(*const u16, Ptr, *mut Ptr) -> Hr,
    pub writer_from_url: unsafe extern "system" fn(*const u16, Ptr, Ptr, *mut Ptr) -> Hr,
}

/// Loads Media Foundation the first time it is needed.
pub fn mf() -> Result<&'static Mf, String> {
    static MF: OnceLock<Result<Mf, String>> = OnceLock::new();
    MF.get_or_init(|| unsafe {
        const SYSTEM32_ONLY: u32 = 0x800;
        let missing = "Windows has no Media Foundation, which plays videos. On an N edition of Windows, add the Media Feature Pack.".to_string();
        let (plat, rw) = (LoadLibraryExW(wide("mfplat.dll").as_ptr(), 0, SYSTEM32_ONLY), LoadLibraryExW(wide("mfreadwrite.dll").as_ptr(), 0, SYSTEM32_ONLY));
        if plat == 0 || rw == 0 { return Err(missing); }
        let get = |m: H, n: &str| GetProcAddress(m, n.as_ptr());
        let p = [get(plat, "MFStartup\0"), get(plat, "MFCreateAttributes\0"), get(plat, "MFCreateMediaType\0"), get(plat, "MFCreateSample\0"),
            get(plat, "MFCreateMemoryBuffer\0"), get(rw, "MFCreateSourceReaderFromURL\0"), get(rw, "MFCreateSinkWriterFromURL\0")];
        if p.contains(&0) { return Err(missing); }
        let startup: unsafe extern "system" fn(u32, u32) -> Hr = std::mem::transmute(p[0]);
        const VERSION: u32 = 0x0002_0070;
        const LITE: u32 = 1;
        let hr = startup(VERSION, LITE);
        if hr < 0 { return Err(format!("Media Foundation could not start ({hr:#x}).")); }
        Ok(Mf {
            create_attributes: std::mem::transmute(p[1]), create_media_type: std::mem::transmute(p[2]), create_sample: std::mem::transmute(p[3]),
            create_memory_buffer: std::mem::transmute(p[4]), reader_from_url: std::mem::transmute(p[5]), writer_from_url: std::mem::transmute(p[6]),
        })
    }).as_ref().map_err(|e| e.clone())
}

/// Width, height and row stride in bytes of the frames the reader gives.
unsafe fn frame_size(reader: Ptr) -> Result<(usize, usize, isize), String> {
    let mut t = null_mut();
    if method::<unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> Hr>(reader, 6)(reader, FIRST_VIDEO, &mut t) < 0 { return Err("The video's format could not be read.".into()); }
    let t = Com(t);
    let size = get_u64(t.0, &MT_FRAME_SIZE).unwrap_or(0);
    let (w, h) = ((size >> 32) as usize, (size & 0xFFFF_FFFF) as usize);
    if w == 0 || h == 0 || w > 8192 || h > 8192 { return Err("The video's size could not be read.".into()); }
    // Without a stride given, RGB frames are stored bottom row first.
    let stride = get_u32(t.0, &MT_DEFAULT_STRIDE).map_or(-(w as isize * 4), |s| s as i32 as isize);
    Ok((w, h, stride))
}

/// Copies a frame out of a sample as 0x00RRGGBB pixels, top row first.
unsafe fn pixels(sample: Ptr, w: usize, h: usize, stride: isize, px: &mut Vec<u32>) -> bool {
    let mut b = null_mut();
    if method::<unsafe extern "system" fn(Ptr, *mut Ptr) -> Hr>(sample, 41)(sample, &mut b) < 0 { return false; }
    let buffer = Com(b);
    px.clear();
    px.resize(w * h, 0);
    let copy = |px: &mut Vec<u32>, first: *const u8, pitch: isize| {
        for y in 0..h {
            let row = std::slice::from_raw_parts(first.offset(y as isize * pitch) as *const u32, w);
            px[y * w..(y + 1) * w].copy_from_slice(row);
        }
    };
    // A 2D buffer knows its own layout.
    let mut two = null_mut();
    if method::<unsafe extern "system" fn(Ptr, *const GUID, *mut Ptr) -> Hr>(buffer.0, 0)(buffer.0, &IID_2D_BUFFER, &mut two) >= 0 && !two.is_null() {
        let two = Com(two);
        let (mut first, mut pitch) = (null_mut::<u8>(), 0i32);
        if method::<unsafe extern "system" fn(Ptr, *mut *mut u8, *mut i32) -> Hr>(two.0, 3)(two.0, &mut first, &mut pitch) >= 0 {
            if pitch.unsigned_abs() as usize >= w * 4 { copy(px, first, pitch as isize); }
            method::<unsafe extern "system" fn(Ptr) -> Hr>(two.0, 4)(two.0);
            return pitch.unsigned_abs() as usize >= w * 4;
        }
    }
    let (mut data, mut max, mut len) = (null_mut::<u8>(), 0u32, 0u32);
    if method::<unsafe extern "system" fn(Ptr, *mut *mut u8, *mut u32, *mut u32) -> Hr>(buffer.0, 3)(buffer.0, &mut data, &mut max, &mut len) < 0 { return false; }
    let ok = len as usize >= stride.unsigned_abs() * h && stride.unsigned_abs() >= w * 4;
    if ok {
        let first = if stride < 0 { data.add(stride.unsigned_abs() * (h - 1)) } else { data };
        copy(px, first, stride);
    }
    method::<unsafe extern "system" fn(Ptr) -> Hr>(buffer.0, 4)(buffer.0);
    ok
}

fn decode(path: &Path) -> Result<Video, String> {
    let mf = mf()?;
    unsafe {
        const MULTITHREADED: u32 = 0;
        CoInitializeEx(null_mut(), MULTITHREADED); // fine if the thread already chose otherwise
        let mut a = null_mut();
        if (mf.create_attributes)(&mut a, 1) < 0 { return Err("No memory for the video.".into()); }
        let attributes = Com(a);
        set_u32(attributes.0, &ENABLE_VIDEO_PROCESSING, 1); // converts to RGB
        let mut r = null_mut();
        let hr = (mf.reader_from_url)(wide(&path.to_string_lossy()).as_ptr(), attributes.0, &mut r);
        if hr < 0 { return Err(format!("Windows could not open this video ({hr:#x}).")); }
        let reader = Com(r);
        let select = method::<unsafe extern "system" fn(Ptr, u32, i32) -> Hr>(r, 4);
        select(r, ALL_STREAMS, 0);
        if select(r, FIRST_VIDEO, 1) < 0 { return Err("This file has no video in it.".into()); }
        let mut t = null_mut();
        (mf.create_media_type)(&mut t);
        let want = Com(t);
        set_guid(want.0, &MT_MAJOR_TYPE, &MEDIATYPE_VIDEO);
        set_guid(want.0, &MT_SUBTYPE, &FORMAT_RGB32);
        let hr = method::<unsafe extern "system" fn(Ptr, u32, Ptr, Ptr) -> Hr>(r, 7)(r, FIRST_VIDEO, null_mut(), want.0);
        if hr < 0 { return Err(format!("Windows cannot play this kind of video ({hr:#x}). H.264 MP4 files always work; WebM needs the free VP9 Video Extensions from the Microsoft Store.")); }
        let (mut w, mut h, mut stride) = frame_size(r)?;
        let read = method::<unsafe extern "system" fn(Ptr, u32, u32, *mut u32, *mut u32, *mut i64, *mut Ptr) -> Hr>(r, 9);
        let (mut jpegs, mut times, mut bytes, mut cut, mut size) = (vec![], vec![], 0usize, false, (0, 0));
        let (gap, mut next) = (10_000_000 / MAX_FPS, 0i64);
        let mut px = vec![];
        loop {
            let (mut index, mut flags, mut time, mut s) = (0u32, 0u32, 0i64, null_mut());
            let hr = read(r, FIRST_VIDEO, 0, &mut index, &mut flags, &mut time, &mut s);
            if hr < 0 {
                if jpegs.is_empty() { return Err(format!("The video could not be read ({hr:#x}).")); }
                cut = true;
                break;
            }
            let sample = Com(s);
            if flags & TYPE_CHANGED != 0 { (w, h, stride) = frame_size(reader.0)?; }
            if flags & END_OF_STREAM != 0 { break; }
            if sample.0.is_null() || time < next { continue; }
            if time > MAX_SECONDS * 10_000_000 || bytes > MAX_BYTES { cut = true; break; }
            next = if next + gap > time { next + gap } else { time + gap };
            if !pixels(sample.0, w, h, stride, &mut px) { continue; }
            let k = (MAX_SIDE as f64 / w.max(h) as f64).min(1.0);
            let (dw, dh) = (((w as f64 * k).round() as usize).max(1), ((h as f64 * k).round() as usize).max(1));
            for p in px.iter_mut() { *p &= 0xFFFFFF; }
            let small = if (dw, dh) == (w, h) { std::mem::take(&mut px) } else { crate::media::shrink(&px, w, h, dw, dh) };
            let j = crate::media::jpeg(&small, dw, dh, QUALITY)?;
            bytes += j.len();
            if jpegs.is_empty() { size = (dw as u32, dh as u32); }
            jpegs.push(j);
            times.push(time);
        }
        drop(reader);
        if jpegs.is_empty() { return Err("This video has no frames Windows could read.".into()); }
        // Each frame lasts until the next; rounded from the start, so the timing does not drift.
        let hundredths = |t: i64| (t + 50_000) / 100_000;
        let mut delays: Vec<u32> = times.windows(2).map(|p| (hundredths(p[1]) - hundredths(p[0])).max(2) as u32).collect();
        delays.push(delays.last().copied().unwrap_or(100 / MAX_FPS as u32));
        Ok(Video { width: size.0, height: size.1, jpegs, delays, cut })
    }
}
