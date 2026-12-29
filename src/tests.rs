//! Checks against the simulated cooler, and against Windows' own GIF decoder.

use crate::area::*;
use crate::cpu::{self, Reading, Smoother};
use crate::curve::*;
use crate::device::*;
use crate::light::{self, Light, Mode, Pace, Zone};
use crate::devices::{About, Cooler, FanHub};
use crate::lianli::{Hub, SimHub};
use crate::media::*;
use crate::settings::Settings;
use crate::sim::{Sim, SimPipe};
use crate::util;
use crate::worker::{Event, Worker};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join("HalcyonControlTests2");
    let _ = std::fs::create_dir_all(&d);
    let _ = util::FOLDER.set(d.join("settings"));
    let _ = std::fs::create_dir_all(util::folder());
    d
}

fn pipe() -> SimPipe { let p = SimPipe::default(); { let mut s = p.sim.lock().unwrap(); s.keep = true; s.settle_ms = 0; } p }
fn open(p: &SimPipe) -> Device { dir(); let mut d = Device::new(Box::new(p.clone())).unwrap(); d.switch_pauses.clear(); d }
fn sim(p: &SimPipe) -> MutexGuard<'_, Sim> { p.sim.lock().unwrap() }
fn sleep(ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }
fn show(d: &mut Device, k: LcdKind, mut data: &[u8]) -> Result<(), Error> { let n = data.len(); d.show_media(k, &mut data, n, &mut |_| {}) }
fn c(t: i32, d: i32) -> Point { Point { temp: t as f64, duty: d as f64 } }

#[test]
fn cooling() {
    let p = pipe();
    sim(&p).fixed_temp = Some(34.5);
    let mut d = open(&p);
    assert_eq!((d.firmware.as_str(), d.brightness), ("1.2.0", 50));

    d.set_curve(Channel::Pump, &[c(20, 5)]).unwrap();
    let m = sim(&p).sent.last().unwrap().clone();
    assert_eq!((&m[..4], m.len()), (&[0x72, 1, 1, 0][..], 64));
    assert!(m[4] == 20 && m[42] == 20, "pump never below 20 %");
    assert!(m[43] == 100 && m[44] == 0, "100 % at 59 degrees");

    d.set_curve(Channel::Fan, &[c(30, 40), c(40, 60)]).unwrap();
    let m = sim(&p).sent.last().unwrap().clone();
    assert_eq!(&m[..4], &[0x72, 2, 1, 1]);
    assert_eq!([m[4], m[19], m[24], m[34]], [40, 50, 60, 60]);

    assert_eq!(d.status().unwrap(), Status { liquid: 34.5, pump_rpm: 560, pump_duty: 20, fan_rpm: 864, fan_duty: 48 });
    assert_eq!(duty_at(&[], 30.0, 0, CRITICAL), 100, "a missing curve fails to full speed");
    for ch in [Channel::Pump, Channel::Fan] {
        for m in [SpeedMode::Quiet, SpeedMode::Balanced, SpeedMode::Performance] {
            let (l, c) = (liquid_preset(ch, m), cpu_preset(ch, m));
            for t in 21..=59 { assert!(duty_at(&l, t as f64, 0, CRITICAL) >= duty_at(&l, t as f64 - 1.0, 0, CRITICAL)); }
            for t in 21..=100 { assert!(duty_at(&c, t as f64, 0, MAX_CPU) >= duty_at(&c, t as f64 - 1.0, 0, MAX_CPU)); }
            assert_eq!(duty_at(&c, 95.0, 0, MAX_CPU), 100);
        }
    }
}

/// A test GIF of a moving disc over a gradient, or of random noise.
fn make_gif(name: &str, n: usize, frames: usize, noise: bool) -> PathBuf {
    let mut w = GifWriter::new(n, 256, true);
    let mut rnd = 1u32;
    for f in 0..frames {
        let mut px = vec![0u32; n * n];
        for y in 0..n { for x in 0..n {
            rnd ^= rnd << 13; rnd ^= rnd >> 17; rnd ^= rnd << 5;
            let (dx, dy) = (x as f64 - n as f64 * (0.2 + 0.6 * f as f64 / frames as f64), y as f64 - n as f64 / 2.0);
            px[y * n + x] = if noise { rnd & 0xFFFFFF } else if dx * dx + dy * dy < (n * n) as f64 / 100.0 { 0xFFFFFF } else { ((x * 255 / n) << 16 | (y * 255 / n) << 8 | 80) as u32 };
        } }
        w.add(&px, 4 + f as u32 % 3);
    }
    w.out.push(0x3B);
    let p = dir().join(name);
    std::fs::write(&p, &w.out).unwrap();
    p
}

/// A 24-bit bitmap file.
fn make_bmp(name: &str, w: usize, h: usize, color: impl Fn(usize, usize) -> u32) -> PathBuf {
    let stride = (w * 3).div_ceil(4) * 4;
    let mut b = b"BM".to_vec();
    for v in [54 + stride * h, 0, 54, 40, w, h] { b.extend((v as u32).to_le_bytes()); }
    b.extend([1, 0, 24, 0]);
    b.extend([0; 24]);
    for y in (0..h).rev() {
        for x in 0..w { b.extend(&color(x, y).to_le_bytes()[..3]); }
        b.resize(b.len() + stride - w * 3, 0);
    }
    let p = dir().join(name);
    std::fs::write(&p, b).unwrap();
    p
}

fn mean_error(a: &[u32], b: &[u32]) -> f64 {
    let sum: u64 = a.iter().zip(b).map(|(a, b)| [0, 8, 16].iter().map(|s| (a >> s & 255).abs_diff(b >> s & 255) as u64).sum::<u64>()).sum();
    sum as f64 / a.len() as f64 / 3.0
}

#[test]
fn gif_conversion() {
    let src = make_gif("source.gif", 320, 12, false);
    let m = MediaFile::open(&src).unwrap();
    for turns in [0, 1, 2, 3] {
        let mut last = 0.0;
        let r = encode(&m, Area::FILLED, turns, DEFAULT_LIMIT, &mut |p| { last = p; true }).unwrap();
        assert_eq!((r.kind, r.used, r.total, last), (LcdKind::Gif, 12, 12, 1.0));
        let out = dir().join(format!("converted{turns}.gif"));
        std::fs::write(&out, &r.data).unwrap();
        let back = MediaFile::open(&out).unwrap();
        assert_eq!(back.delays, m.delays, "frames and timing kept");
        let (mut a, mut b) = (vec![], vec![]);
        for i in 0..12 {
            m.render(i, 640, Area::FILLED, turns, &mut a);
            back.render(i, 640, Area::FILLED, 0, &mut b);
            assert!(mean_error(&a, &b) < 4.0, "picture matches");
        }
    }
    let noisy = MediaFile::open(&make_gif("noise.gif", 320, 90, true)).unwrap();
    let t = Instant::now();
    let r = encode(&noisy, Area::FILLED, 0, DEFAULT_LIMIT, &mut |_| true).unwrap();
    println!("noise: {:.1} MB, {}/{} frames, {} colors, {:.1} s", r.data.len() as f64 / 1048576.0, r.used, r.total, r.colors, t.elapsed().as_secs_f64());
    assert!(r.data.len() < DEFAULT_LIMIT);
    let out = dir().join("noise-converted.gif");
    std::fs::write(&out, &r.data).unwrap();
    let back = MediaFile::open(&out).unwrap();
    assert_eq!(back.delays.iter().sum::<u32>(), noisy.delays.iter().sum::<u32>(), "total play time kept");
    assert!(encode(&m, Area::FILLED, 0, DEFAULT_LIMIT, &mut |_| false).is_err(), "can be stopped");

    let bad = dir().join("bad.gif");
    std::fs::write(&bad, "not an image").unwrap();
    assert!(MediaFile::open(&bad).is_err());
}

#[test]
fn still_images_and_areas() {
    let m = MediaFile::open(&make_bmp("still.bmp", 400, 200, |_, _| 0xC86432)).unwrap();
    let mid = (320 * 640 + 320) * 4;
    let d = encode(&m, Area::FILLED, 0, DEFAULT_LIMIT, &mut |_| true).unwrap().data;
    assert_eq!((d.len(), &d[mid..mid + 4]), (640 * 640 * 4, &[200, 100, 50, 0][..]));
    let d = encode(&m, m.whole(), 0, DEFAULT_LIMIT, &mut |_| true).unwrap().data;
    assert!(d[320 * 4] == 0 && d[mid] == 200, "fit leaves black bars");

    let m = MediaFile::open(&make_bmp("halves.bmp", 800, 400, |x, _| if x < 400 { 0xFF0000 } else { 0x0000FF })).unwrap();
    let at = |a, turns, x: usize, y: usize| { let mut px = vec![]; m.render(0, 640, a, turns, &mut px); px[y * 640 + x] };
    let right = Area { x: 0.9, y: 0.5, size: 0.3 };
    assert!(at(right, 0, 5, 5) == 0xFF && at(right, 0, 635, 635) == 0xFF);
    let half = Area { size: 0.5, ..Area::FILLED };
    assert!(at(half, 0, 300, 320) == 0xFF0000 && at(half, 0, 340, 320) == 0xFF);
    assert!(at(half, 1, 320, 300) == 0xFF0000 && at(half, 2, 340, 320) == 0xFF0000 && at(half, 3, 320, 340) == 0xFF0000, "clockwise turns");
    assert!(at(m.whole(), 0, 320, 20) == 0 && at(m.whole(), 0, 100, 320) == 0xFF0000);
}

#[test]
fn screen_upload() {
    let p = pipe();
    sim(&p).settle_ms = 100;
    let mut d = open(&p);
    d.switch_pauses = vec![150];
    let gif: Vec<u8> = (0..5_000_000u32).map(|i| (i * 7) as u8).collect();
    show(&mut d, LcdKind::Gif, &gif).unwrap();
    {
        let s = sim(&p);
        let on = s.displayed().unwrap();
        assert!(on[12] == 1 && on[16..20] == (gif.len() as u32).to_le_bytes() && on[20..] == gif[..]);
    }
    show(&mut d, LcdKind::Gif, &gif).unwrap();
    assert!(sim(&p).displayed().is_some(), "GIF replaces a playing GIF");
    let still = vec![0; 640 * 640 * 4];
    show(&mut d, LcdKind::Static, &still).unwrap();
    assert!(sim(&p).displayed().is_some_and(|s| s[12] == 2 && s.len() == still.len() + 20));
    d.show_temperature().unwrap();
    d.set_screen(80, 3).unwrap();
    { let s = sim(&p); assert_eq!((s.mode, s.brightness, s.orientation), (2, 80, 3)); }
    assert!(matches!(show(&mut d, LcdKind::Gif, &vec![0; 25 << 20]), Err(Error::Screen(_))), "too large");

    let mut q = pipe();
    q.no_screen = true;
    let mut d = open(&q);
    assert!(matches!(show(&mut d, LcdKind::Static, &still), Err(Error::Screen(_))) && d.status().is_ok());
}

#[test]
fn settings_file() {
    dir();
    let mut s = Settings { media: r"C:\a & b\ü<é>.gif".into(), screen: LcdKind::Gif, brightness: 70, area: Some(Area { x: 0.25, y: 0.5, size: 0.3 }), ..Default::default() };
    s.fan.mode = SpeedMode::Custom;
    s.fan.custom = vec![c(25, 33)];
    s.fan.cpu_custom = vec![c(30, 40), Point { temp: 80.5, duty: 90.0 }];
    s.ring_light = Light { mode: Mode::Fade, colors: vec![0xFF0000, 0x00FF00], brightness: 40, pace: Pace::Fast, ..Default::default() };
    s.fan_light = Light { mode: Mode::Temperature, pace: Pace::Fastest, left: true, source: TempSource::Liquid, ..Default::default() };
    s.outer_light = Some(Light { mode: Mode::Paint, paint: vec![0, 0x0000FF, 0xABCDEF], ..Default::default() });
    s.remember(crate::settings::Saved { path: r"C:\x\one.gif".into(), fill: true, area: None });
    s.remember(crate::settings::Saved { path: r"C:\x\two & <b>.mp4".into(), fill: false, area: Some(Area { x: 0.3, y: 0.7, size: 2.5 }) });
    s.remember(crate::settings::Saved { path: r"C:\X\ONE.gif".into(), fill: false, area: None });
    assert_eq!(s.saved.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(), [r"C:\X\ONE.gif", r"C:\x\two & <b>.mp4"], "newest first, once each");
    s.save();
    s.save();
    assert_eq!(Settings::load(), s);
    std::fs::write(util::folder().join("settings.xml"), "garbage").unwrap();
    assert_eq!(Settings::load(), Settings::default());
    assert_eq!(Settings::parse("<AppSettings><Pump><Mode>Quiet</Mode><Custom /></Pump><MediaPath /></AppSettings>").unwrap().pump.mode, SpeedMode::Quiet);
    for bad in ["", "<", "<a", "<a>", "</a>", "<a></b>", "<a b=\"", "<AppSettings><Pump></AppSettings>"] { assert!(Settings::parse(bad).is_none(), "{bad}"); }

    // A web page is kept apart, so version 1.3 still reads the file and shows no picture.
    let w = Settings { screen: LcdKind::Web, web: "https://example.com/a?b=1&c=<2>".into(), web_custom: "https://example.com/a?b=1&c=<2>".into(), ..Default::default() };
    let text = w.text();
    assert!(text.contains("<Screen>None</Screen>") && text.contains("<WebPage show=\"true\">"), "{text}");
    assert_eq!(Settings::parse(&text).unwrap(), w);
    let off = Settings { screen: LcdKind::Gif, ..w.clone() };
    assert_eq!(Settings::parse(&off.text()).unwrap(), off);
    // The service runs the cooler unless turned off; files from before 3.2 have no such element.
    assert!(Settings::parse("<AppSettings />").unwrap().service);
    let no = Settings { service: false, ..Default::default() };
    assert!(!Settings::parse(&no.text()).unwrap().service);
}

#[test]
fn live_frames() {
    // Compression: plain pixels and repeats, longest repeat 62.
    let px: Vec<u32> = (0..640 * 640).map(|i| if i < 1000 { 0xFF0000 } else if i % 7 == 0 { (i as u32).wrapping_mul(2654435761) & 0xFFFFFF } else { 0x00FF00 }).collect();
    let q = q565(&px, 640, 640, 0);
    let (w, back) = q565_pixels(&q).unwrap();
    assert_eq!(w, 640);
    let to565 = |p: u32| ((p >> 8 & 0xF800) | (p >> 5 & 0x07E0) | (p >> 3 & 0x1F)) as u16;
    assert!(back.iter().zip(&px).all(|(a, b)| *a == to565(*b)));
    assert!(q.len() <= STREAM_LIMIT);
    assert!(q565(&[0; 640 * 640], 640, 640, 0).len() < 7000, "black is about 6.6 KB");
    let worst: Vec<u32> = (0..640 * 640).map(|i| (i as u32).wrapping_mul(40503) & 0xFFFFFF).collect();
    assert!(q565(&worst, 640, 640, 0).len() <= STREAM_LIMIT);
    assert!(q565(&px, 640, 640, 2).len() < q.len(), "dropping bits makes longer repeats");

    // The screen confirms each frame before it is sent.
    let p = pipe();
    let mut d = open(&p);
    d.stream_frame(&q).unwrap();
    d.stream_frame(&q).unwrap();
    { let s = sim(&p); assert_eq!((s.frames, s.unasked_frames), (2, 0)); assert_eq!(s.live.as_ref(), Some(&q)); }
    assert!(matches!(d.stream_frame(b"not a frame"), Err(Error::Screen(_))));

    // Through the worker: a picture of a page, rotated, repeated now and then, never faster than 10 a second.
    let p = pipe();
    let w = worker(&p, Arc::new(Mutex::new(Some(50.0))), |_| {});
    let frames = w.frames();
    assert!(!frames.wanted());
    w.set_panel(-1, 1);
    w.show(LcdKind::Web);
    sleep(300);
    assert!(frames.wanted());
    let bmp = std::fs::read(make_bmp("page.bmp", 640, 640, |x, _| if x < 320 { 0xFF0000 } else { 0x0000FF })).unwrap();
    for _ in 0..30 { frames.send(bmp.clone()); sleep(20); }
    sleep(1300);
    let (n, live) = { let s = sim(&p); (s.frames, s.live.clone().unwrap()) };
    assert!((2..=4).contains(&n), "{n} frames: one for the picture, then one a second");
    let (_, back) = q565_pixels(&live).unwrap();
    // Turned a quarter clockwise, the left half (red) is now on top.
    assert_eq!((back[10 * 640 + 320], back[630 * 640 + 320]), (0xF800, 0x001F));
    assert_eq!(sim(&p).unasked_frames, 0);
    w.show(LcdKind::Temperature);
    sleep(300);
    assert!(!frames.wanted());
    let n = sim(&p).frames;
    frames.send(bmp);
    sleep(1200);
    assert_eq!(sim(&p).frames, n, "no frames once the web page is left");
}

#[test]
fn curve_editor() {
    let mut e = Editor::new(20);
    e.points = vec![c(20, 40), c(35, 60), c(50, 100)];
    let at = |e: &Editor, t: i32, d: i32| e.screen(t as f64, d as f64);
    e.press(at(&e, 35, 60), false); assert!(e.move_to(at(&e, 38, 75))); e.drag = None;
    assert_eq!(e.points[1], c(38, 75));
    e.press(at(&e, 38, 75), false); e.move_to(at(&e, 57, 0)); e.drag = None;
    assert_eq!(e.points[1], c(49, 20), "order and minimum speed kept");
    assert!(e.press(at(&e, 28, 90), true)); e.drag = None;
    assert!(e.points.len() == 4 && e.points[1] == c(28, 90));
    assert!(e.remove_at(at(&e, 28, 90)) && e.remove_at(at(&e, 20, 40)) && !e.remove_at(at(&e, 50, 100)), "two points always remain");
    let mut e = Editor { max_t: 100.0, axis: 100.0, ..Editor::new(0) };
    e.points = vec![c(30, 40), c(80, 80)];
    e.press(at(&e, 80, 80), false); e.move_to(at(&e, 92, 70));
    assert_eq!(e.points[1], c(92, 70), "points can go past 59 degrees");
}

#[test]
fn placing_pictures() {
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    // A 2:1 picture on the round screen: fill covers it, whole takes it all in.
    let mut p = Placement::new(800.0, 400.0, 1.0, Area::FILLED);
    assert_eq!(p.percent(), 100);
    p.drag(1.0, 0.0);
    assert!(near(p.area().x, 0.25), "the screen stays on the picture");
    p.whole();
    assert!(near(p.area().size, 2.0) && p.percent() == 50);
    p.drag(1.0, 1.0);
    assert!(near(p.area().x, 0.5), "a picture smaller than the screen only moves inside it, along the long side it fills");
    for _ in 0..80 { p.zoom(0.9); }
    assert!(near(p.area().size, MAX_OUT * 2.0), "it can be made a quarter of whole");
    p.drag(0.2, -0.2);
    let a = p.area();
    assert!(a.x < 0.5 && a.y > 0.5, "and placed anywhere on the screen: {a:?}");
    for _ in 0..80 { p.zoom(1.1); }
    assert!(near(p.area().size, MIN_SIZE));
    p.set_percent(200);
    assert!(near(p.area().size, 0.5));

    // The LT360 Vision's wide screen.
    let mut p = Placement::new(400.0, 400.0, 854.0 / 480.0, Area::FILLED);
    p.fill();
    assert!(near(p.area().size, 480.0 / 854.0) && p.percent() == 100);
    p.whole();
    assert!(near(p.area().size, 1.0));
    let m = MediaFile::open(&make_bmp("quarters.bmp", 400, 400, |x, y| if x < 200 && y < 200 { 0xFF0000 } else { 0x0000FF })).unwrap();
    let mut px = vec![];
    m.render_area(0, 854, 480, Area::whole_for(400.0, 400.0, 854.0 / 480.0), &mut px);
    assert!(px[240 * 854 + 100] == 0 && px[100 * 854 + 300] == 0xFF0000 && px[400 * 854 + 500] == 0xFF, "whole leaves bars at the sides");
    m.render_area(0, 854, 480, Area { x: 0.25, y: 0.25, size: 0.2 }, &mut px);
    assert!(px.iter().all(|&p| p == 0xFF0000), "a close-up of the red quarter");
    let small = Area { x: 0.5, y: 0.5, size: 4.0 };
    m.render_area(0, 854, 480, small, &mut px);
    assert!(px[210 * 854 + 377] == 0xFF0000 && px[240 * 854 + 300] == 0 && px[20 * 854 + 427] == 0, "small in the middle: {:x}", px[210 * 854 + 377]);
}

/// Makes an H.264 MP4 with Windows' own encoder: `frames` frames at 30 a second, red then blue.
fn make_video(name: &str, frames: usize) -> PathBuf {
    use crate::video::*;
    let path = dir().join(name);
    let _ = std::fs::remove_file(&path);
    let (w, h) = (320u32, 240u32);
    const H264: crate::win::GUID = crate::win::GUID(0x34363248, 0, 0x10, [0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]);
    const MAJOR: crate::win::GUID = crate::win::GUID(0x48eba18e, 0xf8c9, 0x4687, [0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f]);
    const SUB: crate::win::GUID = crate::win::GUID(0xf7e34c9a, 0x42e8, 0x4714, [0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5]);
    const SIZE: crate::win::GUID = crate::win::GUID(0x1652c33d, 0xd6b2, 0x4012, [0xb8, 0x34, 0x72, 0x03, 0x08, 0x49, 0xa3, 0x7d]);
    const RATE: crate::win::GUID = crate::win::GUID(0xc459a2e8, 0x3d2c, 0x4e44, [0xb1, 0x32, 0xfe, 0xe5, 0x15, 0x6c, 0x7b, 0xb0]);
    const BITRATE: crate::win::GUID = crate::win::GUID(0x20332624, 0xfb0d, 0x4d9e, [0xbd, 0x0d, 0xcb, 0xf6, 0x78, 0x6c, 0x10, 0x2e]);
    const INTERLACE: crate::win::GUID = crate::win::GUID(0xe2724bb8, 0xe676, 0x4806, [0xb4, 0xb2, 0xa8, 0xd6, 0xef, 0xb4, 0x4c, 0xcd]);
    const ASPECT: crate::win::GUID = crate::win::GUID(0xc6376a1e, 0x8d0a, 0x4027, [0xbe, 0x45, 0x6d, 0x9a, 0x0a, 0xd3, 0x9b, 0xb6]);
    type F<A> = A;
    let mf = mf().unwrap();
    unsafe {
        crate::win::CoInitializeEx(std::ptr::null_mut(), 0);
        let mut s = std::ptr::null_mut();
        assert!((mf.writer_from_url)(util::wide(&path.to_string_lossy()).as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), &mut s) >= 0);
        let writer = Com(s);
        let video_type = |sub: &crate::win::GUID| {
            let mut t = std::ptr::null_mut();
            (mf.create_media_type)(&mut t);
            set_guid(t, &MAJOR, &MEDIATYPE_VIDEO);
            set_guid(t, &SUB, sub);
            set_u64(t, &SIZE, (w as u64) << 32 | h as u64);
            set_u64(t, &RATE, 30 << 32 | 1);
            set_u64(t, &ASPECT, 1 << 32 | 1);
            set_u32(t, &INTERLACE, 2);
            Com(t)
        };
        let out = video_type(&H264);
        set_u32(out.0, &BITRATE, 800_000);
        let mut stream = 0u32;
        assert!(method::<F<unsafe extern "system" fn(crate::win::Ptr, crate::win::Ptr, *mut u32) -> i32>>(writer.0, 3)(writer.0, out.0, &mut stream) >= 0, "add stream");
        let input = video_type(&FORMAT_RGB32);
        let hr = method::<F<unsafe extern "system" fn(crate::win::Ptr, u32, crate::win::Ptr, crate::win::Ptr) -> i32>>(writer.0, 4)(writer.0, stream, input.0, std::ptr::null_mut());
        assert!(hr >= 0, "input type {hr:#x}");
        assert!(method::<F<unsafe extern "system" fn(crate::win::Ptr) -> i32>>(writer.0, 5)(writer.0) >= 0, "begin");
        let len = w * h * 4;
        for i in 0..frames {
            let color: u32 = if i < frames / 2 { 0xFF0000 } else { 0x0000FF };
            let mut b = std::ptr::null_mut();
            (mf.create_memory_buffer)(len, &mut b);
            let buffer = Com(b);
            let mut data = std::ptr::null_mut::<u8>();
            method::<F<unsafe extern "system" fn(crate::win::Ptr, *mut *mut u8, *mut u32, *mut u32) -> i32>>(b, 3)(b, &mut data, std::ptr::null_mut(), std::ptr::null_mut());
            std::slice::from_raw_parts_mut(data as *mut u32, (w * h) as usize).fill(color);
            method::<F<unsafe extern "system" fn(crate::win::Ptr) -> i32>>(b, 4)(b);
            method::<F<unsafe extern "system" fn(crate::win::Ptr, u32) -> i32>>(b, 6)(b, len);
            let mut s = std::ptr::null_mut();
            (mf.create_sample)(&mut s);
            let sample = Com(s);
            method::<F<unsafe extern "system" fn(crate::win::Ptr, crate::win::Ptr) -> i32>>(s, 42)(s, buffer.0);
            method::<F<unsafe extern "system" fn(crate::win::Ptr, i64) -> i32>>(s, 36)(s, i as i64 * 333_333);
            method::<F<unsafe extern "system" fn(crate::win::Ptr, i64) -> i32>>(s, 38)(s, 333_333);
            assert!(method::<F<unsafe extern "system" fn(crate::win::Ptr, u32, crate::win::Ptr) -> i32>>(writer.0, 6)(writer.0, stream, sample.0) >= 0, "write");
        }
        assert!(method::<F<unsafe extern "system" fn(crate::win::Ptr) -> i32>>(writer.0, 11)(writer.0) >= 0, "finish");
    }
    path
}

#[test]
fn videos() {
    let path = make_video("clip.mp4", 60);
    assert!(crate::video::is_video(&path) && !crate::video::is_video(std::path::Path::new("a.gif")));
    let m = MediaFile::open(&path).unwrap();
    assert_eq!((m.width, m.height), (320, 240));
    assert!((38..=42).contains(&m.frames()), "two seconds at 20 frames a second: {}", m.frames());
    let total: u32 = m.delays.iter().sum();
    assert!((195..=205).contains(&total), "lasts two seconds: {total}");
    let again = MediaFile::open(&path).unwrap();
    assert_eq!(again.frames(), m.frames(), "opened again from memory");
    let near = |p: u32, c: u32| [16, 8, 0].iter().all(|s| ((p >> s & 255) as i32 - (c >> s & 255) as i32).abs() < 40);
    let mut px = vec![];
    m.render(0, 200, Area::FILLED, 0, &mut px);
    assert!(near(px[100 * 200 + 100], 0xFF0000), "first frame red: {:06x}", px[100 * 200 + 100]);
    m.render(m.frames() - 1, 200, Area::FILLED, 0, &mut px);
    assert!(near(px[100 * 200 + 100], 0x0000FF), "last frame blue: {:06x}", px[100 * 200 + 100]);
    // Same size, enlarged, cut to a square, and whole with see-through bars above and below.
    for (w, h, fit) in [(320, 240, 2u8), (500, 375, 0), (300, 300, 0), (300, 300, 1), (200, 150, 0)] {
        m.render_alpha(0, w, h, fit, &mut px);
        assert_eq!(px.len(), w * h);
        for (x, y) in [(0, h / 2), (w - 1, h / 2), (w / 2, h / 2)] { let p = px[y * w + x]; assert!(p >> 24 == 255 && near(p, 0xFF0000), "{w}x{h} fit {fit}: {p:08x}"); }
        assert_eq!(px[0] == 0 && px[w * h - 1] == 0, fit == 1, "bars only when whole");
    }
    let r = encode(&m, Area::FILLED, 0, DEFAULT_LIMIT, &mut |_| true).unwrap();
    assert_eq!(r.kind, LcdKind::Gif, "the Kraken gets it as a GIF");
    std::fs::write(dir().join("broken.mp4"), b"not a video").unwrap();
    assert!(MediaFile::open(&dir().join("broken.mp4")).is_err());
}
#[test]
fn smoothing_and_shared_memory() {
    dir();
    let mut s = Smoother::default();
    s.next(Some(50.0));
    assert!(s.next(Some(80.0)).unwrap() > 60.0);
    let mut s = Smoother::default();
    s.next(Some(80.0));
    assert!(s.next(Some(50.0)).unwrap() > 75.0);
    for _ in 0..5 { assert!(s.next(None).is_some()); }
    assert!(s.next(None).is_none());

    let name = format!("HalcyonControl.Test.{}", std::process::id());
    let mut r = cpu::Reader::new(&name);
    assert!(r.read().detail.contains("not running"));
    let w = cpu::Writer::new(&name).unwrap();
    assert!(cpu::Writer::new(&name).is_err(), "an existing name is refused");
    w.write(&Reading { temp: Some(61.5), detail: "CPU Package °".into(), power: None });
    assert_eq!(r.read(), Reading { temp: Some(61.5), detail: "CPU Package °".into(), power: None });
    w.write(&Reading { temp: Some(61.5), detail: "x".into(), power: Some(87.5) });
    assert_eq!(r.read().power, Some(87.5), "power passed along");
    w.write(&Reading { temp: Some(0.0), detail: "x".into(), power: None });
    assert!(r.read().temp.is_none(), "zero is not a temperature");
    w.write(&Reading { temp: Some(50.0), detail: "x".into(), power: None });
    sleep(5300);
    assert!(r.read().temp.is_none(), "old readings are refused");
    w.write(&Reading { temp: Some(51.0), detail: "x".into(), power: None });
    assert_eq!(r.read().temp, Some(51.0), "recovers");
    // The service restarts while the app still holds the old memory.
    drop(w);
    assert!(cpu::Writer::new(&name).is_err());
    let mut tries = 0;
    let w = cpu::Writer::new_when_free(&name, || { r.read(); tries += 1; sleep(500); tries < 20 }).expect("the name comes free");
    w.write(&Reading { temp: Some(52.0), detail: "x".into(), power: None });
    assert_eq!(r.read().temp, Some(52.0), "readings come back after the service restarts");
}

fn worker(p: &SimPipe, cpu: Arc<Mutex<Option<f64>>>, tell: impl Fn(Event) + Send + 'static) -> Worker {
    let q = p.clone();
    dir();
    Worker::start(move || Device::new(Box::new(q.clone())).map(|mut d| { d.switch_pauses.clear(); Some(Box::new(d) as Box<dyn Cooler>) }), |_| Ok(None), move || Reading { temp: *cpu.lock().unwrap(), detail: "test".into(), power: None }, crate::gpu::Monitor::new(|| None), tell)
}

#[test]
fn worker_follows_cpu() {
    let p = pipe();
    sim(&p).fixed_temp = Some(30.0);
    let cpu = Arc::new(Mutex::new(Some(40.0)));
    let last = Arc::new(Mutex::new(Status::default()));
    let l = last.clone();
    let mut w = worker(&p, cpu.clone(), move |e| if let Event::Status(s) = e { *l.lock().unwrap() = s });
    w.watch(true);
    w.set_speed(Channel::Fan, Plan { chip: Some((TempSource::Cpu, vec![c(20, 20), c(100, 100)])), liquid: vec![c(20, 33)] });
    w.set_speed(Channel::Pump, Plan { chip: None, liquid: vec![c(20, 70)] });
    let sent = |ch: u8| sim(&p).sent.iter().rev().find(|m| m[0] == 0x72 && m[1] == ch).unwrap().clone();
    let count = || sim(&p).sent.iter().filter(|m| m[0] == 0x72).count();
    let now = || *last.lock().unwrap();
    sleep(2500);
    assert_eq!((now().fan_duty, now().pump_duty), (40, 70));
    let t = sent(2);
    assert!(t[32] == 40 && t[39] > 60 && t[43] == 100, "hot liquid still raises the fan");
    *cpu.lock().unwrap() = Some(90.0);
    sleep(9000);
    assert!(now().fan_duty >= 85, "speeds up under load");
    let n = count();
    sleep(3000);
    assert!(count() - n <= 1, "a steady temperature sends next to nothing");
    *cpu.lock().unwrap() = None;
    sleep(8000);
    assert_eq!(now().fan_duty, 33, "without a reading it follows the liquid");
    *cpu.lock().unwrap() = Some(60.0);
    w.watch(false);
    sleep(2500);
    assert_eq!(sent(2)[4], 60, "also without a window");
    w.stop();
    assert_eq!(sent(2)[4], 33, "closing hands over to the liquid curve");
}

#[test]
fn light_commands() {
    let p = pipe();
    let mut d = open(&p);
    assert_eq!((d.rings(Zone::Ring), d.rings(Zone::Fans)), (&[24][..], &[8, 8, 8][..]));
    let solid = Light { mode: Mode::Solid, colors: vec![0x102030], brightness: 50, pace: Pace::Normal, ..Default::default() };
    d.set_lights(Zone::Ring, &solid.frame(&[24], 0.0), true).unwrap();
    {
        let s = sim(&p);
        assert!(s.lights[0][..72].chunks(3).all(|l| l == [16, 8, 24]) && s.lights[0][72] == 0 && s.lights[1][0] == 0);
        assert!(s.sent.iter().filter(|m| m[0] == 0x26).count() == 3 && s.sent.iter().all(|m| m[0] != 0x22), "one report each");
    }
    let (ring, fans) = (light::test_pattern(&[24]), light::test_pattern(&[8, 8, 8]));
    assert_eq!([ring[5], ring[6], ring[23], fans[0], fans[1], fans[9], fans[23]], [0xFF0000, 0x00FF00, 0xFFFFFF, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF]);
    for refused in [false, true] { // older commands: no answer to the live ones, or Windows refuses them
        let p = pipe();
        if refused { sim(&p).refused = 0x26 } else { sim(&p).live_lights = false }
        let mut d = open(&p);
        d.set_lights(Zone::Fans, &fans, true).unwrap();
        d.set_lights(Zone::Ring, &ring, false).unwrap();
        let s = sim(&p);
        assert_eq!([s.lights[1][0], s.lights[1][4], s.lights[1][71], s.lights[1][72], s.lights[0][71]], [255, 255, 255, 0, 255]);
    }
}

#[test]
fn light_effects() {
    let l = |mode, colors: &[u32]| Light { mode, colors: colors.to_vec(), ..Default::default() };
    assert!(l(Mode::Off, &[]).frame(&[8], 3.0).iter().all(|&c| c == 0));
    let r = l(Mode::Rainbow, &[]);
    let f = r.frame(&[24], 0.0);
    assert_eq!([f[0], f[8], f[16]], [0xFF0000, 0x00FF00, 0x0000FF]);
    assert!(f != r.frame(&[24], 0.25) && mean_error(&f, &r.frame(&[24], 6.0)) < 1.0);
    let three = r.frame(&[8, 8, 8], 0.0);
    assert!(three.len() == 24 && three[4] == 0x00FFFF && three[..8] == three[16..]);
    let f = l(Mode::Fade, &[0xFF0000, 0x0000FF]);
    assert_eq!([0.0, 3.0, 6.0].map(|t| f.frame(&[1], t)[0]), [0xFF0000, 0x800080, 0x0000FF]);
    let b = l(Mode::Breathing, &[0xFF0000, 0x00FF00]);
    assert!(b.frame(&[1], 3.0)[0] == 0xFF0000 && b.frame(&[1], 9.0)[0] == 0x00FF00 && b.frame(&[1], 5.999)[0] >> 16 < 30);
}

#[test]
fn every_effect_draws() {
    use crate::light::MODES;
    for (m, name) in MODES {
        let mut l = Light { brightness: 100, ..Default::default() };
        l.choose(m);
        assert!(l.shown() >= m.colors().0, "{name} has the colors it needs");
        let seen: Vec<Vec<u32>> = (0..80).map(|t| l.frame(&[24, 8], t as f64 * 0.25)).collect();
        assert!(seen.iter().all(|f| f.len() == 32));
        let dark = matches!(m, Mode::Unchanged | Mode::Off | Mode::Paint | Mode::External);
        assert_eq!(seen.iter().flatten().all(|&c| c == 0), dark, "{name}");
        assert_eq!(seen.windows(2).any(|w| w[0] != w[1]), l.animated(), "{name} moves");
        if m.directed() && l.animated() {
            let left = Light { left: true, ..l.clone() };
            if !matches!(m, Mode::Stack | Mode::StackMulti | Mode::Render) { assert!((1..20).any(|t| left.frame(&[24], t as f64 * 0.3) != l.frame(&[24], t as f64 * 0.3)), "{name} has two directions"); }
        }
    }
    assert_eq!([0.0, 30.0, 60.0, 90.0, 120.0].map(light::heat), [0x3D7BFF, 0x3D7BFF, 0x4FD18B, 0xEF4B5A, 0xEF4B5A]);
    let warm = Light { mode: Mode::Temperature, ..Default::default() };
    assert_eq!(warm.picture(&[2], 0.0, Some(60.0)), [0x4FD18B; 2]);
    let mut p = Light { mode: Mode::Paint, paint: vec![0; 24], ..Default::default() };
    p.paint[0] = 0xFF0000;
    p.paint[12] = 0x00FF00;
    let f = p.frame(&[8, 8], 0.0);
    assert_eq!([f[0], f[4], f[8], f[12], f[1]], [0xFF0000, 0x00FF00, 0xFF0000, 0x00FF00, 0], "one ring is copied to each fan");
}

#[test]
fn hub_effects() {
    use crate::lianli::hub_modes;
    let h = SimHub::default();
    let mut hub = Hub::new(Box::new(h.clone()), 0xA102).unwrap();
    let mut inner = Light { pace: Pace::Fastest, left: true, brightness: 100, ..Default::default() };
    inner.choose(Mode::Tunnel);
    let mut paint = Light { mode: Mode::Paint, paint: vec![0; 48], ..Default::default() };
    paint.paint[13] = 0x112233;
    hub.queue_light(&inner, &paint, [None; 3]);
    while hub.light_step().unwrap() {}
    {
        let s = h.state.lock().unwrap();
        assert_eq!((s.port_mode[0], s.port_mode[1], s.port_mode[7]), (0x29, 1, 1), "a ring each");
        assert_eq!(s.port_how[0], [254, 1, 0]);
        assert_eq!(s.port_colors[1][13 * 3..13 * 3 + 3], [0x11, 0x33, 0x22]);
        assert_eq!(s.commits, 4);
    }
    let warm = Light { mode: Mode::Temperature, source: TempSource::Gpu, ..Default::default() };
    hub.queue_light(&warm, &Light::default(), [None, Some(90.0), None]);
    while hub.light_step().unwrap() {}
    assert_eq!(h.state.lock().unwrap().port_colors[0][..3], [0xEF, 0x5A, 0x4B]);
    assert_eq!(h.state.lock().unwrap().port_mode[1], 1, "a ring left as it is keeps what it had");
    assert!(hub_modes(0xA102).contains(&Mode::Tunnel) && !hub_modes(0xA100).contains(&Mode::Tunnel));
    assert!(!hub_modes(0xA102).contains(&Mode::Staggered) && !hub_modes(0xA100).contains(&Mode::ColorCycle), "Fade is that one already");
    assert!(hub_modes(0xA104).is_empty() && hub_modes(0xA101) == [Mode::Meteor, Mode::Runway]);
}

#[test]
fn worker_keeps_lights() {
    let p = pipe();
    let done = Arc::new(Mutex::new(None));
    let d = done.clone();
    let w = worker(&p, Default::default(), move |e| if let Event::ScreenDone(r) = e { *d.lock().unwrap() = Some(r) });
    let red = Light { mode: Mode::Solid, colors: vec![0xFF0000], ..Default::default() };
    w.set_lights(red, Light::default());
    sleep(900);
    let first = |p: &SimPipe| { let l = sim(p).lights; [l[0][0], l[0][1]] };
    assert_eq!(first(&p), [0, 255]);
    std::fs::write(crate::settings::media_cache(), vec![0; 640 * 640 * 4]).unwrap();
    w.show(LcdKind::Static);
    sleep(1200);
    assert_eq!(*done.lock().unwrap(), Some(None));
    assert!(sim(&p).displayed().is_some());
    assert_eq!(first(&p), [0, 255], "ring repaired after a screen upload");
    assert!(sim(&p).sent.iter().all(|m| (m[0] != 0x22 && m[0] != 0x26) || m[2] == 1), "lights left as they are are not written");

    w.test_lights();
    sleep(300);
    { let l = sim(&p).lights; assert!(l[0][1] == 255 && l[0][18] == 255 && l[0][71] == 255 && l[1][0] == 0); }
    sleep(31000);
    { let l = sim(&p).lights; assert!(l[0][1] == 255 && l[0][18] == 0 && l[0][71] == 0, "lights return after the test"); }

    w.set_lights(Light { mode: Mode::Rainbow, ..Default::default() }, Light::default());
    sleep(300);
    let count = |a: u8, b: u8| sim(&p).sent.iter().filter(|m| m[0] == a && m[1] == b).count();
    let (n, s) = (count(0x26, 0x14), count(0x74, 1));
    sleep(4000);
    assert!((40..=125).contains(&(count(0x26, 0x14) - n)) && count(0x74, 1) - s <= 1, "pictures as fast as the cooler confirms them (at most 30 a second), and few checks while nobody looks");
}
#[test]
fn cpu_registers() {
    use crate::sensor::*;
    let amd = |t: f64, flags: u32| ((t / 0.125) as u32) << 21 | flags;
    assert_eq!(amd_temp(amd(55.5, 0), "AMD Ryzen 5 3600"), 55.5);
    assert_eq!(amd_temp(amd(104.0, 0x80000), "AMD Ryzen 9 7950X"), 55.0);
    assert_eq!(amd_temp(amd(75.0, 0), "AMD Ryzen 7 1800X"), 55.0);
    assert_eq!(intel_temp(Some(95 << 16), 1 << 31 | 40 << 16), Some(55.0));
    assert_eq!(intel_temp(None, 1 << 31 | 40 << 16), Some(60.0));
    assert_eq!(intel_temp(None, 40 << 16), None, "not valid yet");
    let r = Sensor::open().read();
    println!("{r:?}");
    assert!(!r.detail.is_empty());
}

#[test]
fn installer() {
    use crate::install::*;
    use crate::util::{delete_key, Key};
    use crate::win::HKCU;
    let at = dir().join("install");
    let _ = std::fs::remove_dir_all(&at);
    let (menu, desktop) = (at.join("menu"), at.join("desktop"));
    for d in [&menu, &desktop] { std::fs::create_dir_all(d).unwrap(); }
    let setup = at.join("setup.exe");
    std::fs::write(&setup, "setup").unwrap();
    let i = Installer { folder: at.join("Program Files").join("Halcyon Control"), start_menu: menu.clone(), desktop: desktop.clone(), hive: HKCU, root: r"Software\HalcyonControlTests2\".into() };
    i.install(&[1, 2, 3], &[9], &setup, true).unwrap();
    i.install(&[1, 2, 3, 4], &[9, 9], &setup, true).unwrap(); // an update over the top
    let key = r"Software\HalcyonControlTests2\Software\Microsoft\Windows\CurrentVersion\Uninstall\HalcyonControl";
    assert_eq!(Key::open(HKCU, key).unwrap().text("DisplayVersion").as_deref(), Some(crate::VERSION));
    assert!(std::fs::read(i.exe()).unwrap().len() == 4 && i.folder.join("Uninstall.exe").is_file() && i.folder.join("LICENSE.txt").is_file());
    assert!(menu.join("Halcyon Control.lnk").is_file() && desktop.join("Halcyon Control.lnk").is_file());
    let s = i.folder.join("Sensor");
    std::fs::create_dir_all(&s).unwrap();
    std::fs::write(s.join("HidSharp.dll"), "old").unwrap();
    i.write_sensor(&[1], &[2]).unwrap();
    assert!(s.join(SENSOR_EXE).is_file() && !s.join("HidSharp.dll").exists(), "parts of 1.3 are cleaned up");
    i.remove_sensor_files().unwrap();
    assert!(!s.exists());
    i.uninstall().unwrap();
    i.remove_folder_later();
    for _ in 0..40 { if !i.folder.exists() { break; } sleep(250); }
    assert!(!i.folder.exists() && Key::open(HKCU, key).is_none() && !menu.join("Halcyon Control.lnk").exists() && !desktop.join("Halcyon Control.lnk").exists());

    // Kraken Control next to it goes, but not a file of somebody else.
    let old = i.folder.with_file_name("Kraken Control");
    std::fs::create_dir_all(old.join("Sensor")).unwrap();
    for f in ["KrakenControl.exe", "LightDrivers.exe", "LICENSE.txt", "Uninstall.exe", "notes.txt", r"Sensor\KrakenSensor.exe", r"Sensor\THIRD-PARTY.txt", r"Sensor\stand-in-log.txt"] { std::fs::write(old.join(f), "old").unwrap(); }
    for f in [&menu, &desktop] { std::fs::write(f.join("Kraken Control.lnk"), "old").unwrap(); }
    let key = r"Software\HalcyonControlTests2\Software\Microsoft\Windows\CurrentVersion\Uninstall\KrakenControl";
    Key::create(HKCU, key).unwrap().set_text("DisplayName", "Kraken Control").unwrap();
    assert!(i.former_desktop_icon());
    i.remove_former();
    assert_eq!(std::fs::read_dir(&old).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>(), ["notes.txt"]);
    assert!(!i.former_desktop_icon() && !menu.join("Kraken Control.lnk").exists() && Key::open(HKCU, key).is_none());
    i.remove_former(); // nothing left to remove
    delete_key(HKCU, r"Software\HalcyonControlTests2");
}

#[test]
fn settings_come_along_from_kraken_control() {
    let at = dir().join("former");
    let _ = std::fs::remove_dir_all(&at);
    let (old, new) = (at.join("KrakenControl"), at.join("HalcyonControl"));
    assert!(!util::bring_over(&old, &new).unwrap() && !new.exists(), "nothing to bring");
    std::fs::create_dir_all(old.join("Designer").join("images")).unwrap();
    for (f, t) in [("settings.xml", "mine"), ("screen.bin", "picture"), ("log.txt", "log"), (r"Designer\layout.json", "{}"), (r"Designer\images\a.png", "a")] { std::fs::write(old.join(f), t).unwrap(); }
    assert!(util::bring_over(&old, &new).unwrap());
    let read = |f: &str| std::fs::read_to_string(new.join(f)).ok();
    assert_eq!((read("settings.xml").as_deref(), read("screen.bin").as_deref(), read(r"Designer\images\a.png").as_deref(), read("log.txt")), (Some("mine"), Some("picture"), Some("a"), None));
    std::fs::write(new.join("settings.xml"), "changed").unwrap();
    assert!(!util::bring_over(&old, &new).unwrap());
    assert_eq!(read("settings.xml").as_deref(), Some("changed"), "only once");
    assert!(old.join("settings.xml").is_file(), "the old ones stay");
}

#[test]
fn deepcool_screen() {
    use crate::deepcool::*;
    dir();
    // The frames the notes give for DeepCool's own app.
    let mut start = vec![0xAA, 0x2E, 0x05, 0x01];
    start.resize(44, 0);
    start.extend([0xDE, 0x00]);
    assert_eq!(start_command(), start);
    let b = brightness_command(30);
    assert_eq!((&b[..5], &b[44..]), (&[0xAA, 0x2E, 0x04, 0x00, 0x1E][..], &[0xFA, 0x00][..]));
    for (len, packets) in [(1000, 4), (1010, 5), (1, 3)] {
        let data: Vec<u8> = (0..len).map(|i| (i * 7) as u8).collect();
        let p = image_packets(&data);
        assert_eq!(p.len(), packets * 512, "{len} bytes");
        assert_eq!(read_packets(&p).unwrap(), data);
    }

    // Turning: a 3 x 2 picture.
    let px = [1, 2, 3, 4, 5, 6];
    let (t, w, h) = turn(&px, 3, 2, 1);
    assert_eq!((w, h, t.as_slice()), (2, 3, &[4, 1, 5, 2, 6, 3][..]));
    assert_eq!(turn(&t, 2, 3, 3).0, px);
    assert_eq!(turn(&px, 3, 2, 2).0, [6, 5, 4, 3, 2, 1]);
    for turns in 0..4 { let (w, h) = canvas(turns); assert_eq!(w * h, WIDTH * HEIGHT); }

    let gradient: Vec<u32> = (0..WIDTH * HEIGHT).map(|i| ((i % WIDTH) * 255 / WIDTH) as u32 * 0x10101).collect();
    let j = jpeg(&gradient, WIDTH, HEIGHT, 90).unwrap();
    assert_eq!(&j[..2], &[0xFF, 0xD8]);
    let m = MediaFile::from_bytes(&j).unwrap();
    assert_eq!((m.width, m.height), (WIDTH as u32, HEIGHT as u32));
    let picture = dir().join("deepcool.jpg");
    std::fs::write(&picture, jpeg(&gradient[..640 * 400], 640, 400, 80).unwrap()).unwrap();

    let sim = SimScreen::default();
    let s2 = sim.clone();
    let mut screen = Screen::start(move || Ok(Some(Box::new(s2.clone()) as Box<dyn Pipe>)), || Reading { temp: Some(55.0), detail: String::new(), power: Some(80.0) }, |_| {});
    let shown = |n: usize| {
        let at = Instant::now();
        while sim.0.lock().unwrap().pictures < n && at.elapsed() < Duration::from_secs(10) { sleep(20); }
        let s = sim.0.lock().unwrap();
        let m = MediaFile::from_bytes(&s.last).unwrap();
        assert_eq!((m.width, m.height), (WIDTH as u32, HEIGHT as u32));
        s.pictures
    };
    screen.show(Source::Temperature, 0);
    let n = shown(1);
    {
        let s = sim.0.lock().unwrap();
        assert_eq!(s.commands, [start_command(), brightness_command(50)]);
    }
    // The same picture keeps coming, five a second.
    sleep(1000);
    let more = sim.0.lock().unwrap().pictures - n;
    assert!((3..=8).contains(&more), "{more} pictures in a second");

    screen.set_brightness(80);
    sleep(300);
    assert_eq!(sim.0.lock().unwrap().commands.last(), Some(&brightness_command(80)));

    screen.show(Source::Picture { path: picture.to_string_lossy().into(), fill: true, area: None }, 1);
    let before = sim.0.lock().unwrap().pictures;
    let n = shown(before + 1);
    // Filled: no black edge on the long sides of the panel.
    let s = sim.0.lock().unwrap().last.clone();
    let mut px = vec![];
    MediaFile::from_bytes(&s).unwrap().render_fit(0, WIDTH, HEIGHT, false, &mut px);
    assert!(px[HEIGHT / 2 * WIDTH] & 0xFF > 0 || px[HEIGHT / 2 * WIDTH + WIDTH - 1] & 0xFF > 0);

    let pages = screen.pages();
    assert!(!pages.wanted());
    screen.show(Source::Web, 0);
    sleep(100);
    assert!(pages.wanted());
    pages.send(&std::fs::read(&picture).unwrap());
    shown(n + 1);
    screen.stop();
}

#[test]
fn profiles_and_rules_round_trip() {
    use crate::settings::*;
    let mut s = Settings::default();
    s.media = r#"C:\Pics\a "b" & <c>.gif"#.into();
    s.overlay = true;
    s.brightness = 70;
    let mut l = s.look();
    l.screen = LcdKind::Gif;
    l.fill = false;
    l.area = Some(Area { x: 0.25, y: 0.5, size: 0.75 });
    let mut designed = s.look();
    designed.screen = LcdKind::Web;
    designed.web = crate::layout::URL.into();
    designed.layout = "{\"name\":\"A <b> & \\\"c\\\"\",\n \"elements\":[]}".into();
    s.profiles.push(Profile { name: "Designed".into(), look: designed });
    s.profiles.push(Profile { name: "Quiet".into(), look: s.look() });
    s.profiles.push(Profile { name: "Game \"Mode\"".into(), look: l.clone() });
    s.profile = "Quiet".into();
    s.rules.push(Rule { app: "game.exe".into(), target: Target::Profile("Game \"Mode\"".into()) });
    s.rules.push(Rule { app: "obs64.exe".into(), target: Target::Picture(r"C:\Pics\live.png".into()) });
    s.night = Night { mode: NightMode::Dim, from: 23, to: 6 };
    s.idle_off = 30;
    s.check_updates = false;
    s.folded = 5;
    s.update_skipped = "v2.6.0".into();
    let back = Settings::parse(&s.text()).unwrap();
    assert_eq!(back, s);
    let mut t = s.clone();
    t.set_look(&l);
    assert_eq!(t.look(), l);
    assert_eq!(t.profile_index("Game \"Mode\""), Some(2));
}

#[test]
fn night_hours() {
    use crate::settings::*;
    let n = Night { mode: NightMode::Off, from: 22, to: 7 };
    assert!(n.covers(22) && n.covers(0) && n.covers(6));
    assert!(!n.covers(7) && !n.covers(12) && !n.covers(21));
    let d = Night { mode: NightMode::Dim, from: 1, to: 5 };
    assert!(d.covers(1) && d.covers(4) && !d.covers(5) && !d.covers(0));
    assert!(!Night { mode: NightMode::Never, ..n }.covers(23));
    assert!(!Night { from: 3, to: 3, ..n }.covers(3));
}

#[test]
fn versions() {
    assert!(util::newer("v2.5.0", "2.4.3"));
    assert!(util::newer("2.10.0", "2.9.9"));
    assert!(!util::newer("v2.4.3", "2.4.3"));
    assert!(!util::newer("2.4.2", "2.4.3"));
    assert!(util::newer("2.5.0", "2.5.0-alpha.3"));
    assert!(util::newer("2.5.0-alpha.4", "2.5.0-alpha.3"));
    assert!(!util::newer("2.5.0-alpha.3", "2.5.0"));
    assert!(!util::newer("junk", "2.4.3"));
}

#[test]
fn designer_files() {
    use crate::layout;
    dir();
    // The folder, with no web page in it.
    let d = layout::prepare().unwrap();
    assert!(d.join("media").is_dir());
    assert!(!d.join("index.html").exists());
    // Layouts: saved as they come, but only what looks like one.
    let text = "{\"format\":\"kraken-control-layout\",\"version\":1,\"name\":\"Test\",\"elements\":[]}";
    layout::save(text).unwrap();
    assert_eq!(std::fs::read_to_string(layout::layout_path()).unwrap(), text);
    for bad in ["", "   ", "[1]", "not json", "{"] { assert!(layout::save(bad).is_err(), "{bad:?}"); }
    assert!(layout::check(&format!("{{{}}}", " ".repeat(layout::MAX_LAYOUT))).is_err());
    assert_eq!(std::fs::read_to_string(layout::layout_path()).unwrap(), text, "a refused layout leaves the saved one");
    // Pictures are copied under a name the page accepts, once.
    assert_eq!(layout::media_name(std::path::Path::new(r"C:\x\Cat (1)!.GIF")), "Cat _1__.gif");
    assert_eq!(layout::media_name(std::path::Path::new(r"C:\x\..\..\évil.png")), "_vil.png");
    let src = dir().join("designer cat.gif");
    std::fs::write(&src, b"GIF89a one").unwrap();
    let a = layout::copy_media(&src).unwrap();
    assert_eq!(a, "media/designer cat.gif");
    assert_eq!(layout::copy_media(&src).unwrap(), a, "the same file is not copied again");
    let other = dir().join("other").join("designer cat.gif");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&other, b"GIF89a two!").unwrap();
    assert_eq!(layout::copy_media(&other).unwrap(), "media/designer cat 1.gif");
    // Bundles: the layout and the pictures it uses, in one zip; taken back in with names kept apart.
    assert_eq!(layout::media_refs("{\"a\":\"media/x.png\",\"b\":[\"media/x.png\",\"media/../y.png\",\"media/y z.gif\"],\"c\":\"https://media/q\"}"), vec!["media/x.png", "media/y z.gif"]);
    let uses = "{\"name\": \"My \\\"Neon\\\" one\", \"background\":{\"media\":\"media/designer cat.gif\",\"slides\":[\"media/designer cat 1.gif\",\"media/gone.png\"]}}";
    assert_eq!(layout::name_of(uses), "My ");
    assert_eq!(layout::name_of("{\"name\":\"Neon Glow\"}"), "Neon Glow");
    assert_eq!(layout::name_of("{}"), "");
    let z = layout::bundle(uses).unwrap();
    let files = layout::unzip(&z).unwrap();
    assert_eq!(files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["layout.json", "media/designer cat.gif", "media/designer cat 1.gif"]);
    assert_eq!(files[1].1, b"GIF89a one");
    // Read back where both names are taken by other pictures: they get new names, and the layout follows.
    std::fs::write(d.join("media").join("designer cat.gif"), b"something else").unwrap();
    let back = layout::unbundle(&z).unwrap();
    assert!(back.contains("\"media/designer cat 2.gif\"") && back.contains("\"media/designer cat 1.gif\"") && back.contains("\"media/gone.png\""), "{back}");
    assert_eq!(std::fs::read(d.join("media").join("designer cat 2.gif")).unwrap(), b"GIF89a one");
    assert_eq!(layout::unbundle(&z).unwrap(), back, "the same bundle again adds nothing");
    let mut broken = z.clone();
    let i = broken.windows(10).position(|w| w == b"GIF89a one").unwrap();
    broken[i] = b'X';
    assert!(layout::unbundle(&broken).is_err(), "a damaged bundle is refused");
    assert!(layout::unzip(b"PK not a zip").is_err() && layout::unbundle(&layout::zip(&[("x.txt".into(), b"hi".to_vec())])).is_err());
    let _ = std::fs::remove_dir_all(d.join("media"));
    assert_eq!(layout::split("save\n{}\nx"), ("save", "{}\nx"));
    assert_eq!(layout::split("import"), ("import", ""));
}

#[test]
fn designer_readings() {
    use crate::layout::{json, Readings};
    assert_eq!(json(&Readings::default()), "{\"cpu\":{\"temp\":null,\"load\":null,\"clock\":null,\"power\":null},\"gpu\":{\"temp\":null,\"load\":null,\"clock\":null,\"power\":null,\"fan\":null},\"liquid\":null,\"pump\":null,\"fan\":null,\"ram\":{\"used\":null,\"total\":null,\"load\":null}}");
    let r = Readings { cpu_temp: Some(55.25), cpu_load: Some(12.0), liquid: Some(31.5), pump: Some(2100.0), ram_used: Some(8.0), ram_total: Some(32.0), gpu_power: Some(f64::NAN), ..Default::default() };
    let j = json(&r);
    assert!(j.contains("\"temp\":55.25,\"load\":12,") && j.contains("\"liquid\":31.5,\"pump\":2100,") && j.contains("\"used\":8,\"total\":32,\"load\":25}") && j.contains("\"power\":null,\"fan\""), "{j}");
}

#[test]
fn designer_settings() {
    let mut s = Settings { screen: LcdKind::Web, web: crate::layout::URL.into(), web_custom: "https://example.com/page".into(), ..Default::default() };
    let back = Settings::parse(&s.text()).unwrap();
    assert_eq!(back, s);
    // Files from before the designer keep their page as the one typed.
    s.web = "https://example.com/old".into();
    s.web_custom.clear();
    let text = s.text();
    assert_eq!(Settings::parse(&text).unwrap().web_custom, "https://example.com/old");
}

#[test]
fn lian_li_commands() {
    let h = SimHub::default();
    let mut hub = Hub::new(Box::new(h.clone()), 0xA102).unwrap();
    {
        let s = h.state.lock().unwrap();
        assert_eq!(s.sent[..4], [vec![0xE0, 0x10, 0x62, 0x10], vec![0xE0, 0x10, 0x62, 0x20], vec![0xE0, 0x10, 0x62, 0x40], vec![0xE0, 0x10, 0x62, 0x80]], "all four groups taken from the motherboard");
        assert_eq!(s.motherboard, [false; 4]);
    }
    hub.set_duty(55).unwrap();
    assert_eq!(h.state.lock().unwrap().sent.last().unwrap(), &vec![0xE0, 0x23, 0, 55]);
    hub.set_duty(0).unwrap();
    assert_eq!(h.state.lock().unwrap().speed, [10; 4], "never below the speed SL-INF fans keep turning at");
    hub.set_duty(100).unwrap();
    let r = hub.rpm().unwrap();
    assert!(r.iter().all(|&v| (2094..=2106).contains(&v)), "{r:?}");
    assert!((2094..=2106).contains(&Hub::mean_rpm(&r)));
    assert_eq!(Hub::mean_rpm(&[0, 1000, 0, 2000]), 1500);
    hub.set_light(&Light { mode: Mode::Solid, colors: vec![0x102030], brightness: 60, pace: Pace::Normal, ..Default::default() }).unwrap();
    {
        let s = h.state.lock().unwrap();
        assert_eq!((s.port_colors[0].len(), s.port_colors[7].len()), (4 * 8 * 3, 4 * 12 * 3), "inner and outer ring of four fans per port");
        assert_eq!(s.port_colors[3][..3], [0x10, 0x30, 0x20], "red, blue, green");
        assert_eq!((s.port_mode, s.commits), ([1; 8], 4));
        assert_eq!(s.sent.iter().rev().find(|m| m[1] == 0x15).unwrap(), &vec![0xE0, 0x15, 1, 0, 0, 2]);
    }
    hub.set_light(&Light { mode: Mode::Fade, colors: vec![0xFF0000, 0x0000FF], brightness: 100, pace: Pace::Fast, ..Default::default() }).unwrap();
    {
        let s = h.state.lock().unwrap();
        assert_eq!(s.port_mode, [24; 8]);
        assert_eq!((s.port_colors[1].len(), &s.port_colors[1][..6]), (4 * 4 * 3, &[255, 0, 0, 0, 255, 0][..]), "a palette of four per fan");
        assert_eq!(s.sent.last().unwrap(), &vec![0xE0, 0x60, 0, 1]);
    }
    hub.set_light(&Light { mode: Mode::Off, ..Default::default() }).unwrap();
    assert_eq!(h.state.lock().unwrap().port_mode, [0; 8]);
    hub.motherboard(true).unwrap();
    assert_eq!(h.state.lock().unwrap().motherboard, [true; 4]);
    h.state.lock().unwrap().gone = true;
    assert!(hub.set_duty(50).is_err());
}

#[test]
fn worker_drives_lian_li_hub() {
    let p = pipe();
    sim(&p).fixed_temp = Some(30.0);
    let h = SimHub::default();
    let cpu = Arc::new(Mutex::new(Some(40.0)));
    let (last, hub_news) = (Arc::new(Mutex::new(Status::default())), Arc::new(Mutex::new(None)));
    let (l, n) = (last.clone(), hub_news.clone());
    let q = p.clone();
    let hh = h.clone();
    let c2 = cpu.clone();
    dir();
    let mut w = Worker::start(move || Device::new(Box::new(q.clone())).map(|d| Some(Box::new(d) as Box<dyn Cooler>)), move |_| Hub::new(Box::new(hh.clone()), 0xA102).map(|h| Some(Box::new(h) as Box<dyn FanHub>)),
        move || Reading { temp: *c2.lock().unwrap(), detail: "test".into(), power: None }, crate::gpu::Monitor::new(|| None),
        move |e| match e { Event::Status(s) => *l.lock().unwrap() = s, Event::Hub(x) => *n.lock().unwrap() = Some(x), _ => {} });
    w.watch(true);
    w.use_hub("LianLi");
    w.set_speed(Channel::Fan, Plan { chip: Some((TempSource::Cpu, vec![c(20, 20), c(100, 100)])), liquid: vec![c(20, 33)] });
    w.set_speed(Channel::Pump, Plan { chip: None, liquid: vec![c(20, 70)] });
    w.set_lights(Light::default(), Light { mode: Mode::Rainbow, ..Default::default() });
    sleep(2500);
    let speed = || h.state.lock().unwrap().speed;
    assert_eq!(h.state.lock().unwrap().port_mode, [5; 8], "the fans' lighting goes to the hub");
    assert_eq!(speed(), [40; 4], "the hub follows the CPU");
    assert_eq!(*hub_news.lock().unwrap(), Some(Some(Ok("UNI HUB SL-INF".to_string()))));
    { let s = *last.lock().unwrap(); assert!(s.fan_duty == 40 && (830..=850).contains(&s.fan_rpm) && s.pump_duty == 70, "{s:?}"); }
    let kraken_fan = sim(&p).sent.iter().filter(|m| m[0] == 0x72 && m[1] == 2).count();
    assert_eq!(kraken_fan, 0, "the Kraken's fan header is left alone");
    *cpu.lock().unwrap() = Some(90.0);
    sleep(9000);
    assert!(speed().iter().all(|&v| v >= 85), "speeds up under load: {:?}", speed());
    *cpu.lock().unwrap() = None;
    sleep(8000);
    assert_eq!(speed(), [33; 4], "without a reading it follows the liquid");
    h.state.lock().unwrap().gone = true;
    sleep(3000);
    assert!(matches!(*hub_news.lock().unwrap(), Some(Some(Err(_)))), "an unplugged hub is reported");
    h.state.lock().unwrap().gone = false;
    sleep(6000);
    assert!(matches!(*hub_news.lock().unwrap(), Some(Some(Ok(_)))), "and found again");
    w.use_hub("");
    sleep(1500);
    assert_eq!(h.state.lock().unwrap().motherboard, [true; 4], "handed back to the motherboard");
    assert!(sim(&p).sent.iter().any(|m| m[0] == 0x72 && m[1] == 2), "the Kraken drives the fans again");
    assert_eq!(*hub_news.lock().unwrap(), Some(None));
    w.use_hub("LianLi");
    *cpu.lock().unwrap() = Some(60.0);
    sleep(2500);
    assert_eq!(speed(), [60; 4]);
    w.stop();
    assert_eq!(speed(), [33; 4], "closing leaves the hub at the liquid curve's speed");
}

#[test]
fn lian_li_setting() {
    let mut s = Settings::default();
    assert_eq!(Settings::parse(&s.text()).unwrap().fan_hub, "");
    s.fan_hub = crate::lianli::ID.into();
    assert_eq!(Settings::parse(&s.text()).unwrap().fan_hub, "LianLi");
    assert!(s.text().contains("<FanController>LianLi</FanController>"), "as 3.5 wrote it");
}

#[test]
fn old_max_speed_folds_into_the_curves() {
    use crate::curve::*;
    let mut s = Speed { mode: SpeedMode::Balanced, max: 75, ..Speed::default() };
    let before = s.liquid_curve(Channel::Pump);
    s.fold_max(Channel::Pump);
    assert_eq!(s.max, 100);
    assert_eq!(s.mode, SpeedMode::Custom);
    assert_eq!(s.liquid_curve(Channel::Pump), before);
    assert!(s.cpu_curve(Channel::Pump).iter().all(|p| p.duty <= 75.0));
    let mut t = Speed::default();
    t.fold_max(Channel::Fan);
    assert_eq!(t.mode, SpeedMode::Balanced);
}

#[test]
fn eased_values_glide_then_settle() {
    use crate::ui::*;
    let mut u = Ui::new(1.0);
    u.smooth = true;
    u.ease_from(EASE_OWN | 9, 0.0);
    let mut seen = vec![];
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        u.begin(Ev::Draw, crate::paint::rc(0.0, 0.0, 10.0, 10.0));
        seen.push((u.ease(EASE_OWN | 9, 1.0, 0.01), u.moving));
    }
    assert!(seen[0].0 > 0.0 && seen[0].0 < 0.6 && seen[0].1, "first step {:?}", seen[0]);
    assert_eq!(*seen.last().unwrap(), (1.0, false));
    u.begin(Ev::Move, crate::paint::rc(0.0, 0.0, 10.0, 10.0));
    assert_eq!(u.ease(EASE_OWN | 9, 0.0, 0.01), 1.0, "only drawing moves it");
}

#[test]
fn version_3_settings() {
    let mut s = Settings { screen: LcdKind::Stats, screen_off: true, fahrenheit: true, ..Default::default() };
    for p in ["https://a.example/?x=1&y=<2>", "https://b.example/", "https://a.example/?x=1&y=<2>"] { s.remember_page(p); }
    assert_eq!(s.pages, ["https://a.example/?x=1&y=<2>", "https://b.example/"], "newest first, once each");
    s.pump.source = TempSource::Gpu;
    s.pump.shape(Channel::Pump, vec![c(30, 40), c(80, 100)]);
    let back = Settings::parse(&s.text()).unwrap();
    assert_eq!(back, s);
    assert_eq!(back.pump.mode, SpeedMode::Custom);
    assert_eq!(back.pump.curve(Channel::Pump), vec![c(30, 40), c(80, 100)]);
}

#[test]
fn layouts_are_kept_by_name() {
    dir();
    let _ = std::fs::remove_dir_all(crate::layout::kept_dir());
    let one = |name: &str, n: i32| format!("{{\"name\":\"{name}\",\"v\":{n},\"items\":[]}}");
    crate::layout::keep(&one("Night: Blue?", 1)).unwrap();
    crate::layout::keep(&one("aurora", 2)).unwrap();
    crate::layout::keep(&one("Night: Blue?", 3)).unwrap();
    let k = crate::layout::kept();
    assert_eq!(k.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), ["aurora", "Night: Blue?"]);
    assert!(std::fs::read_to_string(&k[1].path).unwrap().contains("\"v\":3"), "the newer one replaces it");
    // Names without a letter a file name can have must not replace each other.
    crate::layout::keep(&one("\u{5922}", 4)).unwrap();
    crate::layout::keep(&one("\u{96ea}", 5)).unwrap();
    assert_eq!(crate::layout::kept().len(), 4);
    let _ = std::fs::remove_dir_all(crate::layout::kept_dir());
}

#[test]
fn worker_follows_gpu() {
    let p = pipe();
    sim(&p).fixed_temp = Some(30.0);
    dir();
    let gpu = crate::gpu::Monitor::new(|| Some(Box::new(|| crate::gpu::Reading { temperature: Some(75.0), ..Default::default() }) as crate::gpu::Source));
    let last = Arc::new(Mutex::new(Status::default()));
    let (l, q) = (last.clone(), p.clone());
    let mut w = Worker::start(move || Device::new(Box::new(q.clone())).map(|mut d| { d.switch_pauses.clear(); Some(Box::new(d) as Box<dyn Cooler>) }), |_| Ok(None), || Reading { temp: Some(30.0), detail: "test".into(), power: None }, gpu, move |e| if let Event::Status(s) = e { *l.lock().unwrap() = s });
    w.watch(true);
    w.set_speed(Channel::Pump, Plan { chip: None, liquid: vec![c(20, 70)] });
    w.set_speed(Channel::Fan, Plan { chip: Some((TempSource::Gpu, vec![c(20, 20), c(70, 90), c(100, 90)])), liquid: vec![c(20, 33)] });
    sleep(6000);
    assert_eq!(last.lock().unwrap().fan_duty, 90, "follows the GPU, not the cool CPU");
    w.stop();
}

#[test]
fn empty_text_has_no_size() {
    let c = crate::paint::Canvas::new(1.0);
    assert_eq!(c.measure("", crate::paint::Font::Normal, None), (0.0, 0.0));
    assert_eq!(c.measure("", crate::paint::Font::Normal, Some(100.0)), (0.0, 0.0));
}

/// Reads a video given by HALCYON_TEST_VIDEO with Windows' Media Foundation (run with --ignored).
#[test]
#[ignore]
fn video_from_env_reads() {
    let Ok(p) = std::env::var("HALCYON_TEST_VIDEO") else { return };
    let m = MediaFile::open(std::path::Path::new(&p)).expect("the video should open");
    println!("video {}x{}, {} frames", m.width, m.height, m.frames());
    let mut px = vec![];
    m.render_alpha(m.frames() / 2, 320, 320, 0, &mut px);
    assert!(px.iter().filter(|&&v| v & 0xFFFFFF != 0).count() > 1000, "the frame should not be black");
}

// ---- the keyboard's and the graphics card's lights ----

use crate::glow::{Event as GlowEvent, Glow, Info, Lamp};
use crate::keychron::{hsv, Keyboard, SimKeys};
use crate::sapphire::{Card, SimCard};

fn solid(c: u32) -> Light { Light { mode: Mode::Solid, colors: vec![c], ..Default::default() } }

#[test]
fn keychron_commands() {
    let sim = SimKeys::default();
    let s = || sim.state.lock().unwrap();
    let mut k = Keyboard::new(Box::new(sim.clone()), "V1 Max".into(), 0x0913).unwrap();
    assert_eq!(k.info(), Info { name: "V1 Max".into(), leds: 81, paint: true, strips: vec![], counted: vec![], still: false });
    assert!(s().sent.iter().all(|r| r[0] != 0x07), "opening it leaves the lights alone");
    k.show(&Light { brightness: 50, ..solid(0xFF0000) }, 0.0, None, false).unwrap();
    assert_eq!(s().rgb, [128, 1, 0, 0, 255]);
    k.show(&Light { mode: Mode::Splash, pace: Pace::Fast, ..Default::default() }, 0.0, None, false).unwrap();
    assert_eq!(s().rgb, [255, 21, 185, 0, 255]);
    k.show(&Light { mode: Mode::Reactive, colors: vec![0x0000FF], ..Default::default() }, 0.0, None, false).unwrap();
    assert_eq!(s().rgb, [255, 18, 127, 170, 255]);
    k.show(&Light { mode: Mode::Off, ..Default::default() }, 0.0, None, false).unwrap();
    assert_eq!(s().rgb[1], 0);
    let mut paint = vec![0x00FF00; 81];
    paint[80] = 0xFF0000;
    paint[0] = 0;
    let l = Light { mode: Mode::Paint, paint, ..Default::default() };
    s().sent.clear();
    k.show(&l, 0.0, None, false).unwrap();
    let now = { let s = s(); (s.rgb[1], s.keys[0], s.keys[1], s.keys[80]) };
    assert_eq!(now, (23, [0, 0, 255], [85, 255, 255], [0, 255, 255]));
    assert_eq!(s().sent.iter().filter(|r| r[..2] == [0xA8, 10]).count(), 9);
    s().sent.clear();
    k.show(&Light { paint: vec![0x00FF00; 81], ..l }, 0.0, None, false).unwrap();
    assert_eq!(s().sent.len(), 2, "only the reports with a changed key are sent");
    assert!(s().sent.iter().all(|r| r[0] != 0x09), "nothing is stored in the keyboard");
}

#[test]
fn keychron_over_its_receiver() {
    let sim = SimKeys::default();
    let s = || sim.state.lock().unwrap();
    s().wireless = true;
    let mut k = Keyboard::new(Box::new(sim.clone()), "Keychron Link".into(), 0xD030).unwrap();
    assert_eq!(k.info(), Info { name: "Keychron Link (2.4 GHz)".into(), leds: 81, paint: true, strips: vec![], counted: vec![], still: false });
    let breathing = Light { mode: Mode::Breathing, colors: vec![0x0000FF], ..Default::default() };
    assert!(!k.moves(&breathing), "it breathes by itself");
    k.show(&breathing, 0.0, None, false).unwrap();
    let rgb = s().rgb;
    assert_eq!((rgb[1], rgb[3]), (2, 170));
    s().sent.clear();
    k.alive().unwrap();
    assert!(s().sent.is_empty(), "checking on it does not wake it");
    let fade = Light { mode: Mode::Fade, colors: vec![0xFF0000, 0x00FF00], ..Default::default() };
    k.show(&fade, 10.0, None, false).unwrap();
    let n = s().sent.len();
    k.show(&fade, 10.5, None, false).unwrap();
    assert_eq!(s().sent.len(), n, "a fade takes one step a second");
    // Changed while it was switched off: it gets its light once it answers again.
    s().asleep = true;
    k.show(&solid(0xFF0000), 20.0, None, false).unwrap();
    k.alive().unwrap();
    { let mut s = s(); s.asleep = false; s.rgb = [9; 5]; }
    k.alive().unwrap();
    let rgb = s().rgb;
    assert_eq!([rgb[0], rgb[1], rgb[3], rgb[4]], [255, 1, 0, 255]);
    s().asleep = true;
    let why = |s: &SimKeys| Keyboard::new(Box::new(s.clone()), "Keychron Link".into(), 0xD030).err().unwrap();
    assert!(why(&sim).contains("has no keyboard"));
    { let mut s = s(); (s.asleep, s.deaf) = (false, true); }
    assert!(why(&sim).contains("firmware leaves that out"));
    assert!(crate::keychron::last().contains("3434:0913, linked: yes"));
    s().gone = true;
    assert!(k.alive().is_err());
}

#[test]
fn keychron_with_older_firmware() {
    let sim = SimKeys::default();
    sim.state.lock().unwrap().old = true;
    let mut k = Keyboard::new(Box::new(sim.clone()), "V1 Max".into(), 0x0913).unwrap();
    assert!(!k.info().paint);
    k.show(&Light { mode: Mode::Paint, colors: vec![0x00FF00], paint: vec![1; 24], ..Default::default() }, 0.0, None, false).unwrap();
    assert_eq!(sim.state.lock().unwrap().rgb, [255, 1, 0, 85, 255], "one color stands in for the painting");
}

#[test]
fn hsv_of_colors() {
    for (c, h) in [(0xFFFFFF, [0, 0, 255]), (0, [0, 0, 0]), (0xFF0000, [0, 255, 255]), (0x00FF00, [85, 255, 255]), (0x000080, [170, 255, 128]), (0xFF00FF, [212, 255, 255])] {
        let v = hsv(c);
        assert!((0..3).all(|i| v[i].abs_diff(h[i]) <= 1), "{c:06X}: {v:?}");
    }
}

#[test]
fn every_keyboard_effect_has_a_sketch() {
    let at = crate::keychron::middles();
    assert!(at.iter().all(|p| p.0 > 0.0 && p.0 < 1.0 && p.1 > 0.0 && p.1 < 1.0));
    for m in crate::keychron::MODES {
        let mut l = Light::default();
        l.choose(m);
        assert!((0..40).any(|t| l.keys(&at, t as f64 * 0.3, None).iter().any(|c| *c != 0)), "{m:?}");
        let mut s = Settings::default();
        let i = s.lamp("keychron").unwrap();
        s.lamps[i].light = l;
        assert_eq!(Settings::parse(&s.text()).unwrap().lamps, s.lamps, "{m:?} is kept");
    }
}

#[test]
fn sapphire_card() {
    let sim = SimCard::default();
    let mut c = Card::new(Box::new(sim.clone()), "C".into()).unwrap();
    let s = || sim.state.lock().unwrap();
    assert!(s().written.is_empty(), "opening only reads");
    c.show(&Light { brightness: 50, ..solid(0xFF8000) }, 0.0, None, false).unwrap();
    assert_eq!(s().written, [(0x1A, 128), (0x1B, 64), (0x1C, 0), (0x0F, 0), (0x10, 6)], "the color first, then the switch to it");
    s().written.clear();
    c.show(&Light { brightness: 50, ..solid(0xFF8000) }, 1.0, None, false).unwrap();
    assert!(s().written.is_empty(), "nothing is sent twice");
    c.show(&Light { mode: Mode::Rainbow, ..Default::default() }, 2.0, None, false).unwrap();
    c.show(&Light { mode: Mode::Cycle, pace: Pace::Fastest, ..Default::default() }, 3.0, None, false).unwrap();
    c.show(&Light { mode: Mode::Off, ..Default::default() }, 4.0, None, false).unwrap();
    assert_eq!(s().written, [(0x15, 100), (0x10, 0), (0x13, 1), (0x10, 2), (0x10, 7)]);
    s().written.clear();
    c.show(&Light { mode: Mode::External, ..Default::default() }, 5.0, None, false).unwrap();
    assert_eq!(s().written, [(0x0F, 1)], "the card follows its RGB input");
    c.show(&Light { mode: Mode::Off, ..Default::default() }, 6.0, None, false).unwrap();
    assert_eq!(s().written, [(0x0F, 1), (0x0F, 0)], "and is taken back");
    s().written.clear();
    // Twenty pictures a second are asked for, and the card is told one.
    let fade = Light { mode: Mode::Fade, colors: vec![0xFF0000, 0x0000FF], ..Default::default() };
    assert!(c.moves(&fade) && !c.moves(&Light { mode: Mode::Rainbow, ..Default::default() }));
    for i in 0..60 { c.show(&fade, 10.0 + i as f64 * 0.05, None, false).unwrap(); }
    assert!((4..=12).contains(&s().written.len()), "{:?}", s().written);
    c.show(&fade, 20.0, None, true).unwrap();
    assert_eq!(s().registers[0x1A..0x1D], [255, 255, 255]);
    s().gone = true;
    assert!(c.show(&solid(1), 30.0, None, false).is_err() && Card::new(Box::new(sim.clone()), "C".into()).is_err());
    // Something else at that address is not written to.
    let other = SimCard::default();
    other.state.lock().unwrap().registers[0x10] = 0xFF;
    assert!(Card::new(Box::new(other.clone()), "C".into()).is_err() && other.state.lock().unwrap().written.is_empty());
}

#[test]
fn amd_finds_the_card() {
    let entry = |index: i32, id: &str| { let mut c = vec![0u8; 1572]; c[4..8].copy_from_slice(&index.to_le_bytes()); c[1312..1312 + id.len()].copy_from_slice(id.as_bytes()); c };
    let list = [entry(0, r"PCI\VEN_1002&DEV_13C0&SUBSYS_88771043&REV_C1"), entry(5, r"PCI\VEN_1002&DEV_7550&SUBSYS_E4891DA2&REV_C0"), entry(6, r"PCI\VEN_1002&DEV_7550&SUBSYS_E4891DA2&REV_C0")];
    assert_eq!(crate::gpu::adapter_of(&list, (0x1002, 0x7550, 0xE4891DA2)), Some(5));
    assert_eq!(crate::gpu::adapter_of(&list, (0x1002, 0x7550, 0x48921DA2)), None, "never another card's bus");
}

/// The simulated device of a maker, opened.
fn simulated(vendor: &str, leds: &[usize]) -> (crate::rgb::SimLeds, Box<dyn Lamp>) {
    let (d, sim) = crate::rgb::simulated().into_iter().find(|d| d.0.id.starts_with(vendor)).unwrap();
    let lamp = crate::rgb::start(&d, Box::new(sim.clone()), leds).unwrap();
    (sim, lamp)
}

#[test]
fn report_lists_unknown_devices() {
    use crate::hid::{ids, Found};
    let usb = r"\\?\hid#vid_046d&pid_c547&mi_00#8&2a&0&0000#{4d1e55b2}";
    assert_eq!(ids(usb), Some((0x046D, 0xC547)));
    assert_eq!(ids(r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&02046d_pid&b034_rev&0011_e1#9&1"), Some((0x046D, 0xB034)));
    assert_eq!(ids(r"\\?\hid#converteddevice&col01#5&2"), None);
    let f = |vendor, product, usage, name: &str| Found { path: usb.into(), vendor, product, usage, name: name.into() };
    let found = [f(0x1E71, 0x3012, (0xFF00, 1), "Kraken"), f(0x046D, 0xC547, (1, 2), ""), f(0x046D, 0xC547, (1, 2), "USB Receiver"), f(0x046D, 0xC547, (0xFF00, 1), "USB Receiver")];
    assert_eq!(crate::diag::hid_devices(&found, &["1E71:3012".into()]), ["046d:c547 USB Receiver: mouse, FF00/1, no driver", "1e71:3012 Kraken: FF00/1"]);
}

#[test]
fn razer_reports() {
    use crate::rgb::razer::{Kind, LENGTH, MODELS};
    let (sim, mut l) = simulated("1532", &[]);
    let sent = || std::mem::take(&mut sim.state.lock().unwrap().sent);
    assert!(sent().is_empty(), "opening says nothing");
    assert_eq!((l.info().leds, l.info().strips.len()), (108, 6));
    l.show(&solid(0x102030), 0.0, None, false).unwrap();
    let s = sent();
    assert_eq!(s.len(), 8, "brightness, six rows, and showing them");
    assert!(s.iter().all(|r| r.len() == LENGTH && r[..2] == [0, 0] && r[2] == 0x3F && r[89] == r[3..89].iter().fold(0, |a, b| a ^ b) && r[90] == 0));
    assert_eq!(s[0][6..12], [3, 0x0F, 0x04, 0, 5, 255]);
    assert_eq!(s[2][6..17], [18 * 3 + 5, 0x0F, 0x03, 0, 0, 1, 0, 17, 0x10, 0x20, 0x30]);
    assert_eq!(s[7][6..12], [0x0C, 0x0F, 0x02, 0, 0, 8]);
    l.show(&solid(0x102030), 1.0, None, false).unwrap();
    assert!(sent().is_empty(), "nothing is sent twice");
    // A painting has a color for each LED.
    l.show(&Light { mode: Mode::Paint, paint: (0..108).collect(), ..Default::default() }, 2.0, None, false).unwrap();
    assert_eq!(sent()[5][14 + 17 * 3..14 + 18 * 3], [0, 0, 107]);
    sim.state.lock().unwrap().gone = true;
    assert!(l.alive().is_err() && l.show(&solid(1), 3.0, None, false).is_err());

    // The other two ways, and the whole list.
    let of = |kind: Kind| {
        let m = MODELS.iter().find(|m| m.kind == kind).unwrap();
        let sim = crate::rgb::SimLeds::default();
        let mut r = crate::rgb::razer::Razer::new(Box::new(sim.clone()), m).unwrap();
        crate::rgb::Leds::send(&mut r, &vec![0x010203; m.rows * m.columns]).unwrap();
        let s = std::mem::take(&mut sim.state.lock().unwrap().sent);
        assert_eq!(s.len(), m.rows + 2);
        (m.columns as u8, s[0].clone(), s[1].clone(), s[m.rows + 1].clone())
    };
    let (n, first, row, last) = of(Kind::Standard);
    assert_eq!((&first[6..9], &row[6..16], &last[6..11]), (&[3, 3, 3][..], &[n * 3 + 4, 3, 0x0B, 0xFF, 0, 0, n - 1, 1, 2, 3][..], &[2, 3, 0x0A, 5, 0][..]));
    let (n, _, row, last) = of(Kind::Linear);
    assert_eq!((&row[6..14], &last[6..11]), (&[0x32, 3, 0x0C, 0, n - 1, 1, 2, 3][..], &[2, 3, 0x0A, 5, 0][..]));
    for (i, m) in MODELS.iter().enumerate() { assert!(!m.at.is_empty() && MODELS[i + 1..].iter().all(|o| o.product != m.product), "{}", m.name); }
}

#[test]
fn razer_finds_the_right_interface() {
    let f = |path: &str, usage| crate::hid::Found { path: path.into(), vendor: 0x1532, product: 0x0A24, usage, name: String::new() };
    let model = |f| crate::rgb::razer::model(&f).map(|m| m.name);
    assert_eq!(model(f(r"\\?\hid#vid_1532&pid_0a24&mi_02#7&1&0&0000#{4d1e55b2}", (1, 2))), Some("Razer BlackWidow V3 TKL"));
    assert_eq!(model(f(r"\\?\HID#VID_1532&PID_0A24&MI_00#7&1&0&0000#{4d1e55b2}", (1, 2))), None);
    assert_eq!(model(f(r"\\?\hid#vid_1532&pid_0a24&mi_02&col01#7&1&0&0000#{4d1e55b2}", (12, 1))), None);
    assert_eq!(f("hid#vid_1532&pid_0044#7", (1, 2)).interface(), 0);
}

#[test]
fn corsair_reports() {
    let (sim, mut l) = simulated("1b1c", &[60, 0]);
    let sent = || std::mem::take(&mut sim.state.lock().unwrap().sent);
    assert_eq!(l.info().strips, [("Channel 1".to_string(), 60)]);
    assert_eq!(sent().iter().map(|r| r[1]).collect::<Vec<_>>(), [2], "opening only asks for the firmware");
    l.show(&solid(0x102030), 0.0, None, false).unwrap();
    let s = sent();
    assert!(s.iter().all(|r| r.len() == 65 && r[0] == 0));
    let heads: Vec<&[u8]> = s.iter().map(|r| &r[1..7]).collect();
    assert_eq!(heads, [&[0x38, 0, 2, 0, 0, 0][..], &[0x32, 0, 0, 50, 0, 0x10], &[0x32, 0, 0, 50, 1, 0x20], &[0x32, 0, 0, 50, 2, 0x30], &[0x32, 0, 50, 10, 0, 0x10], &[0x32, 0, 50, 10, 1, 0x20], &[0x32, 0, 50, 10, 2, 0x30], &[0x33, 0xFF, 0, 0, 0, 0]]);
    l.alive().unwrap();
    assert_eq!(sent()[0][1..3], [0x33, 0xFF], "or it goes back to its own lighting");
    // A painting has 24 colors at most, stretched over a longer strip.
    l.show(&Light { mode: Mode::Paint, paint: (1..=24).collect(), ..Default::default() }, 1.0, None, false).unwrap();
    let s = sent();
    assert_eq!((s[3][6], s[3][8], s[3][9], s[6][15]), (1, 1, 2, 24));
    let (_, none) = simulated("1b1c", &[]);
    assert_eq!(none.info().leds, 0);
}

#[test]
fn nzxt_reports() {
    let (sim, mut l) = simulated("1e71", &[]);
    let sent = || std::mem::take(&mut sim.state.lock().unwrap().sent);
    assert_eq!(l.info().strips, [("Channel 1".to_string(), 36), ("Channel 2".to_string(), 10)], "two fans and a strip");
    assert_eq!(sent().len(), 1);
    l.show(&solid(0x102030), 0.0, None, false).unwrap();
    let s = sent();
    assert!(s.iter().all(|r| r.len() == 64 && r[0] == 0x22));
    assert_eq!(s.iter().map(|r| r[1..7].to_vec()).collect::<Vec<_>>(), [[0x10, 1, 0, 0x20, 0x10, 0x30], [0x11, 1, 0, 0x20, 0x10, 0x30], [0xA0, 1, 0, 1, 0, 0], [0x10, 2, 0, 0x20, 0x10, 0x30], [0xA0, 2, 0, 1, 0, 0]]);
    assert_eq!((s[1][4 + 47], s[1][4 + 48]), (0x30, 0), "sixteen in the second report");
    assert_eq!(s[2][4..16], [1, 0, 0, 0x28, 0, 0, 0x80, 0, 0x32, 0, 0, 1]);
    assert!(crate::rgb::nzxt::model(crate::usb::PRODUCT).is_none(), "the cooler has a driver of its own");
    // Nothing connected to it.
    let (d, _) = crate::rgb::simulated().remove(2);
    assert!(crate::rgb::start(&d, Box::new(crate::rgb::SimLeds::default()), &[]).is_err());
}

#[test]
fn audio_settings() {
    let mut s = Settings::default();
    assert!(!s.audio.on && s.audio.back, "off until somebody turns it on");
    assert_eq!(Settings::parse(&s.text()).unwrap(), s);
    s.audio = crate::audio::Options { on: true, back: false, microphone: true };
    s.audio_before = [Some("{0.0.0.00000000}.{a&\"b}".into()), None];
    assert_eq!(Settings::parse(&s.text()).unwrap(), s);
    let old = Settings::parse("<AppSettings></AppSettings>").unwrap();
    assert_eq!(old.audio, Settings::default().audio, "a file from an earlier version");
}

#[test]
fn glow_settings() {
    let mut s = Settings::default();
    let t = Settings::parse(&s.text()).unwrap();
    assert!(t.lamps.is_empty());
    // Left over from a test version that lit the motherboard.
    assert!(Settings::parse(&s.text().replace("</AppSettings>", "  <MotherboardLights>true</MotherboardLights>\r\n  <HeaderLeds>1 2 3 4</HeaderLeds>\r\n</AppSettings>")).is_some());
    let (k, c) = (s.lamp("keychron").unwrap(), s.lamp("sapphire").unwrap());
    (s.lamps[k].on, s.lamps[c].on) = (true, true);
    s.lamps[c].light = Light { mode: Mode::External, ..Default::default() };
    s.lamps[k].light = Light { mode: Mode::Paint, paint: (0..81).collect(), ..Default::default() };
    s.profiles.push(crate::settings::Profile { name: "A".into(), look: s.look() });
    let i = s.lamp("1b1c:0c0b").unwrap();
    s.lamps[i] = crate::settings::Lit { id: "1b1c:0c0b".into(), on: true, light: solid(5), leds: vec![60, 0], dark: true };
    assert_eq!(s.lamp("1b1c:0c0b"), Some(i));
    s.profiles[0].look = s.look();
    assert_eq!(Settings::parse(&s.text()).unwrap(), s);
    let look = s.look();
    s.lamps[i].light = solid(9);
    s.set_look(&look);
    assert!(s.lamps[i].light == solid(5) && s.lamps[i].on, "a profile keeps the light, not whether it is run from here");
    for n in 0..20 { s.lamp(&format!("1532:{n:04x}")); }
    assert_eq!(s.lamps.len(), crate::settings::MAX_LAMPS);
    assert_eq!(s.lamp_lighting(c), &s.ring_light, "one look for everything includes the graphics card");
    s.lights_together = false;
    assert_eq!(s.lamp_lighting(c), &s.lamps[c].light);
}

#[test]
fn glow_runs_all() {
    dir();
    let (keys, card) = (SimKeys::default(), SimCard::default());
    let (k, v) = (keys.clone(), card.clone());
    let cpu = Arc::new(Mutex::new(Some(30.0)));
    let c = cpu.clone();
    let news: Arc<Mutex<Vec<(usize, Option<Result<Info, String>>)>>> = Default::default();
    let n = news.clone();
    const KEYS: usize = 0;
    const CARD: usize = 1;
    let mut g = Glow::start(move || Reading { temp: *c.lock().unwrap(), detail: "test".into(), power: None }, crate::gpu::Monitor::new(|| None), move |GlowEvent(w, s)| n.lock().unwrap().push((w, s)));
    g.add("K", Box::new(move || Keyboard::new(Box::new(k.clone()), "K".into(), 0x0913).map(|b| Some(Box::new(b) as Box<dyn Lamp>))));
    g.add("C", Box::new(move || Card::new(Box::new(v.clone()), "C".into()).map(|b| Some(Box::new(b) as Box<dyn Lamp>))));
    sleep(300);
    assert!(card.state.lock().unwrap().written.is_empty() && keys.state.lock().unwrap().sent.is_empty(), "nothing is touched before it is switched on");
    g.set(CARD, true, Light { mode: Mode::Temperature, ..Default::default() });
    g.set(KEYS, true, Light { mode: Mode::Temperature, source: TempSource::Cpu, ..Default::default() });
    sleep(1000);
    sleep(300);
    assert!(keys.state.lock().unwrap().rgb[3].abs_diff(hsv(crate::light::heat(30.0))[0]) <= 1);
    *cpu.lock().unwrap() = Some(95.0);
    sleep(8000);
    let hue = keys.state.lock().unwrap().rgb[3];
    assert!(hue < 20 || hue > 235, "a hot CPU turns the keyboard red: {hue}");
    { let s = card.state.lock().unwrap(); assert!(s.registers[0x1A] > 200 && s.registers[0x1C] < 110, "and the card: {:?}", &s.registers[0x1A..0x1D]); }
    g.set(KEYS, true, solid(0x00FF00));
    sleep(300);
    let count = keys.state.lock().unwrap().sent.len();
    sleep(1000);
    assert!(keys.state.lock().unwrap().sent.len() <= count + 1, "a still light needs no work");
    // Unplugged, and back.
    { let mut s = keys.state.lock().unwrap(); s.gone = true; s.rgb = [0; 5]; }
    sleep(6000);
    assert!(matches!(news.lock().unwrap().iter().rev().find(|e| e.0 == KEYS), Some((_, Some(Err(_))))));
    keys.state.lock().unwrap().gone = false;
    sleep(6000);
    assert_eq!(keys.state.lock().unwrap().rgb, [255, 1, 0, 85, 255], "plugged in again, it gets its light back");
    g.set(CARD, true, Light { mode: Mode::Breathing, pace: Pace::Fastest, colors: vec![0xFFFFFF], ..Default::default() });
    sleep(500);
    let count = card.state.lock().unwrap().written.len();
    sleep(2500);
    assert!((1..=12).contains(&(card.state.lock().unwrap().written.len() - count)), "moving effects move, gently");
    g.set(CARD, false, Light::default());
    sleep(200);
    let count = card.state.lock().unwrap().written.len();
    sleep(1500);
    assert_eq!(card.state.lock().unwrap().written.len(), count, "left alone once switched off");
    // One more device, which comes later.
    let (d, sim) = crate::rgb::simulated().remove(1);
    let s = sim.clone();
    g.add("N", Box::new(move || crate::rgb::start(&d, Box::new(s.clone()), &[8]).map(Some)));
    sleep(300);
    assert!(sim.state.lock().unwrap().sent.is_empty(), "not even opened before it is switched on");
    g.set(2, true, solid(0x00FF00));
    sleep(6500);
    let sent = sim.state.lock().unwrap().sent.clone();
    assert!(sent.len() > 5 && sent.last().unwrap()[1..3] == [0x33, 0xFF], "lit, and told now and then that somebody is there");
    assert!(matches!(news.lock().unwrap().last(), Some((2, Some(Ok(i)))) if i.leds == 8));
}

/// Memory sticks on a simulated bus: two that can be run, and what else could be there.
#[derive(Clone, Default)]
struct SimWire(std::sync::Arc<std::sync::Mutex<SimBus>>);
#[derive(Default)]
struct SimBus { protocol: u8, at: usize, writes: Vec<(usize, u8, u8, Vec<u8>)>, reads: usize, gone: bool }

impl SimWire {
    fn about(&self) -> [u8; 32] { let mut a = [0; 32]; a[..4].copy_from_slice(&[0x1C, 0x1B, 0x10, 0x09]); a[8..12].copy_from_slice(&[2, 1, 7, 0]); a[28] = self.0.lock().unwrap().protocol; a }
}
impl crate::rgb::ram::Wire for SimWire {
    fn read(&mut self, bus: usize, at: u8, register: u8) -> Result<u8, String> {
        assert!((0x18..=0x1F).contains(&at) || (0x58..=0x5F).contains(&at), "{at:02x} is none of our business");
        let a = self.about();
        let mut s = self.0.lock().unwrap();
        s.reads += 1;
        // Something else answers at 0x18.
        if s.gone || bus != 0 || ![0x18, 0x19, 0x1B].contains(&at) { return Err("nobody".into()); }
        if at == 0x18 { return Ok(0x1A); }
        Ok(match register { 0x43 => 0x1B, 0x44 => 0x04, 0x40 => { s.at += 1; a[s.at - 1] } 0x42 => crc8(&a), _ => 0 })
    }
    fn write(&mut self, bus: usize, at: u8, register: u8, value: u8) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        s.at = 0;
        s.writes.push((bus, at, register, vec![value]));
        Ok(())
    }
    fn block(&mut self, bus: usize, at: u8, register: u8, data: &[u8]) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        if s.gone { return Err("nobody".into()); }
        s.writes.push((bus, at, register, data.to_vec()));
        Ok(())
    }
}
/// The usual table-free CRC-8, bit by bit from the top.
fn crc8(d: &[u8]) -> u8 { let mut c = 0u32; for &b in d { c ^= (b as u32) << 8; for _ in 0..8 { c <<= 1; if c & 0x10000 != 0 { c ^= 0x10700; } } } (c >> 8) as u8 }

#[test]
fn memory_is_found_in_the_pcs_list() {
    use crate::rgb::ram::{lit, memory};
    assert_eq!(crc8(b"123456789"), 0xF4);
    let stick = |size: u16, kind: u8, part: &str| {
        let mut t = vec![0u8; 0x28];
        (t[0], t[1], t[0x12], t[0x17], t[0x1A]) = (17, 0x28, kind, 1, 2);
        t[0x0C..0x0E].copy_from_slice(&size.to_le_bytes());
        t.extend(format!("Corsair\0{part}  \0\0").bytes());
        t
    };
    let table = [vec![0, 4, 0, 0, 0, 0], stick(16384, 0x22, "CMH32GX5M2B6000Z30"), stick(0, 2, "NO DIMM"), stick(16384, 0x1A, "CMK16GX4M2"), vec![127, 4, 0, 0, 0, 0]].concat();
    assert_eq!(memory(&table), [("Corsair".to_string(), "CMH32GX5M2B6000Z30".to_string(), "DDR5"), ("Corsair".to_string(), "CMK16GX4M2".to_string(), "DDR4")]);
    assert_eq!(memory(&table[..60]), []);
    assert!(lit("CMH32GX5M2B6000Z30", "DDR5"));
    assert_eq!(crate::rgb::ram::label("Corsair", "CMH32GX5M2B6000Z30", "DDR5"), "Corsair DDR5 CMH32GX5M2B6000Z30");
    assert_eq!(crate::rgb::ram::label("", "X", ""), "X");
    assert!(!lit("CMK32GX5M2B6000Z30", "DDR5"), "has no lights");
    assert!(!lit("", "") && !lit("F5-6000J3038F16G", "DDR5"));
}

#[test]
fn glow_memory_through_the_service() {
    use crate::rgb::{ram, Leds};
    let place = format!("Local\\{}.", std::process::id());
    assert!(ram::Ram::open_at(&place).is_err_and(|e| e.contains("Service")));
    use crate::win::{CreateEventW, SetEvent};
    let stop = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    let sim = SimWire::default();
    sim.0.lock().unwrap().protocol = 4;
    let (s, p, opened) = (sim.clone(), place.clone(), std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let count = opened.clone();
    let service = std::thread::spawn(move || ram::serve_with(stop, ram::Power::get(), &p, Duration::ZERO, move || { count.fetch_add(1, std::sync::atomic::Ordering::SeqCst); Ok(Box::new(s.clone()) as _) }));
    sleep(300);
    assert_eq!(sim.0.lock().unwrap().reads, 0, "the bus is left alone until somebody asks");

    let mut r = ram::Ram::open_at(&place).unwrap();
    assert_eq!(r.strips(), [("Stick 1".to_string(), 10), ("Stick 2".to_string(), 10)]);
    assert!(r.about().contains("0:19 Vengeance RGB DDR5 (1b1c:0910), firmware 1.2.7, protocol 4"), "{}", r.about());
    let asked = std::mem::take(&mut sim.0.lock().unwrap().writes);
    assert!(asked.iter().all(|w| [0x19, 0x1B].contains(&w.1) && [0x61, 0x21].contains(&w.2)), "nothing but questions, and only to light controllers: {asked:?}");

    let colors: Vec<u32> = (0..20).map(|i| 0x010000 * i + 0xFF).collect();
    r.send(&colors).unwrap();
    sleep(300);
    let sent = std::mem::take(&mut sim.0.lock().unwrap().writes);
    assert_eq!(sent.iter().map(|w| (w.1, w.2, w.3.len())).collect::<Vec<_>>(), [(0x19, 0x31, 32), (0x1B, 0x31, 32)]);
    assert_eq!(sent[1].3[..7], [10, 10, 0, 0xFF, 11, 0, 0xFF]);
    assert_eq!(sent[1].3[31], crc8(&sent[1].3[..31]));

    // Many pictures at once: the last one counts, and the bus is not flooded.
    for i in 0..100 { r.send(&[i; 20]).unwrap(); sleep(5); }
    sleep(300);
    let sent = std::mem::take(&mut sim.0.lock().unwrap().writes);
    assert!(sent.len() < 30, "{}", sent.len());
    assert_eq!(sent.last().unwrap().3[1..4], [0, 0, 99]);
    r.alive().unwrap();
    sleep(2500);
    assert!(sim.0.lock().unwrap().writes.is_empty(), "a still picture needs no traffic");
    r.alive().unwrap();

    // Sleep: dark at once if so chosen, whatever the app still sends, and lit again afterwards.
    let power = ram::Power::get();
    power.sleep();
    assert!(sim.0.lock().unwrap().writes.is_empty(), "sleep changes nothing unless chosen");
    ram::off_asleep(true);
    r.alive().unwrap();
    sleep(300);
    power.sleep();
    let sent = std::mem::take(&mut sim.0.lock().unwrap().writes);
    assert!(sent.len() == 2 && sent.iter().all(|w| w.2 == 0x31 && w.3[1..31] == [0; 30]), "both sticks are dark before the PC sleeps: {sent:?}");
    r.send(&[7; 20]).unwrap();
    sleep(500);
    assert!(sim.0.lock().unwrap().writes.is_empty(), "and stay dark");
    power.wake();
    sleep(300);
    let sent = std::mem::take(&mut sim.0.lock().unwrap().writes);
    assert!(sent.len() == 2 && sent[0].3[1..4] == [0, 0, 7], "{sent:?}");

    // A bus that stops answering, and is not searched over and over.
    sim.0.lock().unwrap().gone = true;
    r.send(&[5; 20]).unwrap();
    sleep(300);
    assert!(r.alive().is_err_and(|e| e.contains("stopped answering")));
    drop(r);
    for _ in 0..3 { assert!(ram::Ram::open_at(&place).is_err_and(|e| e.contains("No light controller"))); }
    assert_eq!(opened.load(std::sync::atomic::Ordering::SeqCst), 2);
    unsafe { SetEvent(stop) };
    service.join().unwrap();
}

#[test]
fn memory_that_would_store_the_colors_is_left_alone() {
    let mut sim = SimWire::default();
    sim.0.lock().unwrap().protocol = 3;
    let (sticks, said) = crate::rgb::ram::look(&mut sim, Duration::ZERO);
    assert!(sticks.is_empty() && said.contains("protocol 3, too old"), "{said}");
}

// ---- the parts that do not go by the maker ----

/// Lines a 3.5 settings file has for the keyboard, the graphics card, another maker's device and a hub.
const FROM_3_5: &str = r#"<?xml version="1.0"?>
<AppSettings>
  <KeyLight><Mode>Solid</Mode><Colors><int>255</int></Colors><Brightness>80</Brightness><Speed>Normal</Speed></KeyLight>
  <CardLight><Mode>External</Mode><Colors></Colors><Brightness>100</Brightness><Speed>Normal</Speed></CardLight>
  <OtherLight Id="ram:corsair"><Mode>Rainbow</Mode><Colors></Colors><Brightness>100</Brightness><Speed>Fast</Speed></OtherLight>
  <LightsTogether>false</LightsTogether>
  <FanController>LianLi</FanController>
  <KeyboardLights>true</KeyboardLights>
  <GraphicsCardLights>true</GraphicsCardLights>
  <OtherLights Id="ram:corsair" On="true" Leds="" OffAsleep="true" />
  <Profiles>
    <Profile Name="Night">
      <KeyLight><Mode>Off</Mode><Colors></Colors><Brightness>100</Brightness><Speed>Normal</Speed></KeyLight>
      <LightsTogether>false</LightsTogether>
    </Profile>
  </Profiles>
</AppSettings>"#;

#[test]
fn settings_from_3_5_carry_over() {
    let mut s = Settings::parse(FROM_3_5).unwrap();
    let of = |s: &Settings, id: &str| s.lamps.iter().find(|l| l.id == id).cloned().unwrap();
    assert!(s.met.is_empty() && !s.had_cooler);
    let (keys, card, ram) = (of(&s, "keychron"), of(&s, "sapphire"), of(&s, "ram:corsair"));
    assert!(keys.on && keys.light.mode == Mode::Solid && keys.light.colors == [255] && keys.light.brightness == 80, "{keys:?}");
    assert!(card.on && card.light.mode == Mode::External, "{card:?}");
    assert!(ram.on && ram.dark && ram.light.mode == Mode::Rainbow, "{ram:?}");
    assert!(s.fan_hub == "LianLi" && s.lamps.len() == 3);

    // Written the way 3.5 reads it, so going back loses nothing.
    (s.met, s.had_cooler) = (vec!["1532:0a24".into(), "LianLi".into()], true);
    let text = s.text();
    assert!(Settings::parse(&text).is_some_and(|n| n.met == s.met && n.had_cooler));
    for part in ["<KeyboardLights>true</KeyboardLights>", "<GraphicsCardLights>true</GraphicsCardLights>", "<KeyLight>", "<CardLight>", "<OtherLight Id=\"ram:corsair\">", "<OtherLights Id=\"ram:corsair\" On=\"true\"", "<FanController>LianLi</FanController>"] {
        assert!(text.contains(part), "{part}");
    }
    assert!(!text.contains("Id=\"keychron\"") && !text.contains("Id=\"sapphire\""), "only once each");
    let again = Settings::parse(&text).unwrap();
    for id in ["keychron", "sapphire", "ram:corsair"] { assert_eq!(of(&again, id), of(&s, id)); }

    let night = s.profiles[0].look.clone();
    s.set_look(&night);
    assert_eq!(of(&s, "keychron").light.mode, Mode::Off);
    assert!(of(&s, "keychron").on && of(&s, "sapphire").light == Light::default(), "a profile keeps lights, not what is run from here");

    // A profile made with a keyboard, used where none was run yet.
    let mut fresh = Settings::default();
    fresh.set_look(&night);
    assert!(of(&fresh, "keychron").light.mode == Mode::Off && !of(&fresh, "keychron").on);
}

#[test]
fn a_hub_runs_without_a_cooler() {
    let h = SimHub::default();
    let hh = h.clone();
    let cpu = Arc::new(Mutex::new(Some(50.0)));
    let c2 = cpu.clone();
    dir();
    let (fans, cpus) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(0)));
    let (f2, n2) = (fans.clone(), cpus.clone());
    let mut w = Worker::start(|| Ok(None), move |_| Hub::new(Box::new(hh.clone()), 0xA102).map(|h| Some(Box::new(h) as Box<dyn FanHub>)),
        move || Reading { temp: *c2.lock().unwrap(), detail: "test".into(), power: None }, crate::gpu::Monitor::new(|| None),
        move |e| match e { Event::Fans(duty, _) => f2.lock().unwrap().push(duty), Event::Cpu(..) => *n2.lock().unwrap() += 1, _ => {} });
    w.use_hub("LianLi");
    w.set_speed(Channel::Fan, Plan { chip: Some((TempSource::Cpu, vec![c(20, 20), c(100, 100)])), liquid: vec![c(20, 33), c(59, 100)] });
    w.set_lights(Light::default(), Light { mode: Mode::Rainbow, ..Default::default() });
    sleep(3000);
    assert_eq!(h.state.lock().unwrap().speed, [50; 4], "follows the CPU");
    assert_eq!(h.state.lock().unwrap().port_mode, [5; 8], "and has its lighting");
    let count = h.state.lock().unwrap().sent.len();
    sleep(3000);
    assert_eq!(h.state.lock().unwrap().sent.len(), count, "nothing is sent again and again while the cooler is looked for");
    assert!(fans.lock().unwrap().is_empty() && *cpus.lock().unwrap() == 0, "no readings while nobody looks");
    w.watch(true);
    sleep(1500);
    assert!(fans.lock().unwrap().contains(&50) && *cpus.lock().unwrap() > 0, "the window gets the fans and the CPU without a cooler");
    w.stop();
    assert_eq!(h.state.lock().unwrap().speed, [60; 4], "left at a safe speed, as no liquid can say how fast");
}

#[test]
fn a_pc_without_a_cooler_shows_its_cpu() {
    let n = Arc::new(Mutex::new((0, 0)));
    let (n2, n3) = (n.clone(), n.clone());
    dir();
    let mut w = Worker::start(|| Ok(None), |_| Ok(None), move || { n2.lock().unwrap().0 += 1; Reading { temp: Some(44.0), detail: "test".into(), power: None } },
        crate::gpu::Monitor::new(|| None), move |e| if let Event::Cpu(Some(_), _) = e { n3.lock().unwrap().1 += 1; });
    sleep(1500);
    assert_eq!(*n.lock().unwrap(), (0, 0), "nothing is read while nobody looks");
    w.watch(true);
    sleep(2500);
    let (read, told) = *n.lock().unwrap();
    assert!((2..=4).contains(&read) && told == read, "about once a second: {read} {told}");
    w.watch(false);
    sleep(300);
    let read = n.lock().unwrap().0;
    sleep(1800);
    assert_eq!(n.lock().unwrap().0, read, "and not after the window closes");
    w.stop();
}

/// A cooler of no maker in particular: a pump and fans, no screen and no lights.
struct Plain(Arc<Mutex<Vec<(usize, i32)>>>);
impl Cooler for Plain {
    fn about(&self) -> About { About { name: "Some Plain Cooler", screen: None, pump: true, fans: true, keeps: true, trust: crate::devices::Trust::Untested } }
    fn detail(&self) -> String { "Firmware 7".into() }
    fn status(&mut self) -> Result<Status, String> { Ok(Status { liquid: 31.0, pump_rpm: 2000, ..Default::default() }) }
    fn set_curve(&mut self, ch: Channel, p: &[crate::curve::Point]) -> Result<(), String> { self.0.lock().unwrap().push((ch as usize, p[0].duty as i32)); Ok(()) }
}

#[test]
fn a_cooler_without_screen_and_lights() {
    let sent = Arc::new(Mutex::new(vec![]));
    let news = Arc::new(Mutex::new(vec![]));
    let (s, n) = (sent.clone(), news.clone());
    dir();
    let mut w = Worker::start(move || Ok(Some(Box::new(Plain(s.clone())) as Box<dyn Cooler>)), |_| Ok(None),
        || Reading { temp: Some(40.0), detail: "test".into(), power: None }, crate::gpu::Monitor::new(|| None),
        move |e| n.lock().unwrap().push(match e { Event::Cooler(a) => a.name.to_string(), Event::Link(l, d) => format!("{l:?} {d}"), Event::ScreenDone(p) => format!("screen {p:?}"), Event::Status(s) => format!("liquid {}", s.liquid), _ => return }));
    w.watch(true);
    w.set_speed(Channel::Pump, Plan { chip: None, liquid: vec![c(20, 70)] });
    w.set_speed(Channel::Fan, Plan { chip: None, liquid: vec![c(20, 40)] });
    w.set_lights(solid(0xFF0000), solid(0xFF0000));
    w.show(LcdKind::Temperature);
    sleep(2500);
    w.stop();
    let news = news.lock().unwrap().clone();
    assert_eq!(news[..2], ["Some Plain Cooler".to_string(), "Connected Firmware 7".into()]);
    assert!(news.iter().any(|n| n.contains("no screen")) && news.iter().any(|n| n == "liquid 31"), "{news:?}");
    assert!(!news.iter().any(|n| n.starts_with("Failed")), "a missing screen does not stop the pump: {news:?}");
    let sent = sent.lock().unwrap();
    assert!(sent.contains(&(0, 70)) && sent.contains(&(1, 40)), "{sent:?}");
}

// ---- OpenRGB's drivers ---------------------------------------------------------

#[test]
fn devices_name_themselves() {
    use crate::hid::{tidy, with_maker};
    // What real ones say.
    assert_eq!(tidy("LianLi-SL-infinity-v1.4"), "LianLi SL infinity");
    for n in ["NZXT Kraken Elite V2", "Keychron V1 Max", "Razer Barracuda X", "Wi-Fi", "Pad v2", "G-Pro X", ""] { assert_eq!(tidy(n), n); }
    assert_eq!(tidy("  Acme   Pad  V1.20 "), "Acme Pad");
    assert_eq!(with_maker("Logitech", "USB Receiver"), "Logitech USB Receiver");
    assert_eq!(with_maker("Razer Inc.", "Razer Orb"), "Razer Orb");
    assert_eq!(with_maker("Some Chip Maker", "LianLi-SL-infinity-v1.4"), "LianLi-SL-infinity-v1.4");
    for (maker, name) in [("", "Pad"), ("0000", "Pad"), ("Acme", "")] { assert_eq!(with_maker(maker, name), name); }
    // Every device here gives a name or none, and none of it is an error.
    for (v, p) in crate::usb::plugged() { if let Some(n) = crate::usb::described(v, p) { println!("{v:04x}:{p:04x} {n}"); } }
    for f in crate::hid::all() { println!("{:04x}:{:04x} {:?} {:?}", f.vendor, f.product, f.name, f.called()); }
    println!("{:?}", crate::gpu::cards().into_iter().map(crate::gpu::card_name).collect::<Vec<_>>());
    println!("{:?}", crate::rgb::ram::installed().iter().map(|(m, p, k)| crate::rgb::ram::label(m, p, k)).collect::<Vec<_>>());
}

#[test]
fn openrgb_knows_its_devices() {
    use crate::rgb::{for_openrgb, openrgb, Group, Maker};
    let lines = include_str!("rgb/openrgb.txt").lines().filter(|l| !l.starts_with('#')).count();
    assert!(lines > 1200 && openrgb::models().len() == lines, "every line can be read");
    let f = |vendor: u32, product: u32, mi: u32, usage, name: &str| crate::hid::Found { path: format!(r"\\?\hid#vid_{vendor:04x}&pid_{product:04x}&mi_{mi:02x}#7"), vendor, product, usage, name: name.into() };
    let one = |f| for_openrgb(&[f], &[]).pop().map(|d| (d.id.clone(), d.name.clone(), d.group()));
    // A driver for one product, one for all of a maker's, and one that wants another interface.
    assert_eq!(one(f(0x046D, 0xC092, 1, (0xFF00, 2), "G102")).unwrap().0, "046d:c092");
    assert_eq!(one(f(0x046D, 0xC539, 2, (0xFF00, 1), "USB Receiver")).unwrap().1, "Logitech Lightspeed Receiver", "OpenRGB's name comes first");
    assert_eq!(crate::hid::reported(0x0CF2, 0xA102).unwrap(), "Lian Li Uni Hub - SL Infinity");
    assert!(openrgb::listed(0x3434, 0x0913).is_none() && openrgb::listed(0x1E71, 0x3012).is_none(), "a name for all of a maker's is not one");
    assert_eq!(one(f(0x046D, 0xC123, 1, (0xFF00, 2), "Some New Mouse")).unwrap(), ("046d:c123".into(), "Some New Mouse".into(), Group::Desk));
    assert_eq!(one(f(0x046D, 0xC123, 0, (1, 2), "Some New Mouse")), None);
    // Not with these drivers: ASUS motherboards, whose headers the app runs itself, the Kraken Elite V2, and the hubs this app runs itself.
    for m in openrgb::models().iter().filter(|m| m.vendor == 0x0B05) { assert!(!m.name.contains("Motherboard") && !m.name.contains("Addressable"), "{}", m.name); }
    for (v, p) in [(0x1E71, 0x3012), (0x0CF2, 0xA102), (0x0CF2, 0x7750)] {
        for mi in 0..3 { for usage in [(0xFF72, 0xA1), (0xFF00, 1), (1, 6)] { assert_eq!(one(f(v, p, mi, usage, "")), None); } }
        assert!(for_openrgb(&[], &[(v, p)]).is_empty());
    }
    // Two interfaces of one device are one, and serial devices count too.
    let hub = openrgb::models().iter().find(|m| m.name == "Corsair iCUE Link System Hub").unwrap();
    assert!(hub.inside() && hub.rival() == "Corsair iCUE");
    let v = for_openrgb(&[f(0x046D, 0xC123, 1, (0xFF00, 2), "A"), f(0x046D, 0xC123, 1, (0xFF00, 2), "A")], &[(0x1209, 0x2201), (0x1209, 0x2201), (1, 1)]);
    assert_eq!(v.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["046d:c123", "1209:2201"]);
    assert!(v.iter().all(|d| matches!(d.maker, Maker::OpenRgb(_)) && d.trust() == crate::devices::Trust::Untested));
}

#[test]
fn openrgb_driver_runs() {
    use crate::rgb::{openrgb::Driver, Leds};
    dir();
    let exe = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("openrgb").join(crate::rgb::openrgb::EXE);
    let there = Arc::new(Mutex::new(true));
    let t = there.clone();
    let mut d = Driver::start(&exe, 0, 0, &[4], Box::new(move || *t.lock().unwrap())).unwrap();
    assert_eq!(d.names(), ["Simulated Keyboard"]);
    let row = |n| (String::new(), n);
    assert_eq!(d.strips(), [row(6), row(5), row(4), ("Edge".into(), 4)], "the rows of its keys, and a strip with as many LEDs as were set");
    assert_eq!(d.counted().iter().map(|c| (c.name.as_str(), c.strip, c.most)).collect::<Vec<_>>(), [("Edge", 3, 60)]);
    assert!(!d.stores());
    let colors: Vec<u32> = (0..19).map(|i| 0x010203 * i).collect();
    d.send(&colors).unwrap();
    let shown = colors.iter().map(|c| format!("{c:06x}")).collect::<Vec<_>>().join(" ");
    let mut said = String::new();
    for _ in 0..40 { sleep(50); said = d.about(); if said.contains(&shown) { break; } }
    assert!(said.contains(&shown), "every color reaches its LED: {said}");
    for _ in 0..8 { d.alive().unwrap(); sleep(100); }
    *there.lock().unwrap() = false;
    assert!(d.alive().unwrap_err().contains("not connected"));
    let start = std::time::Instant::now();
    drop(d);
    assert!(start.elapsed().as_millis() < 2000, "it ends by itself");
    // Vendor and product of nothing that is there.
    let e = Driver::start(&exe, 0x1B1C, 0xFFFF, &[], Box::new(|| true)).err().unwrap();
    assert!(e.contains("did not answer"), "{e}");
}

#[test]
fn a_device_that_stores_each_change() {
    use crate::rgb::{openrgb, Device, Drawn, Leds, Maker};
    struct Wears(Arc<Mutex<usize>>);
    impl Leds for Wears {
        fn strips(&self) -> Vec<(String, usize)> { vec![("Logo".into(), 3)] }
        fn send(&mut self, _: &[u32]) -> Result<(), String> { *self.0.lock().unwrap() += 1; Ok(()) }
        fn alive(&mut self) -> Result<(), String> { Ok(()) }
        fn about(&mut self) -> String { String::new() }
        fn stores(&self) -> bool { true }
    }
    dir();
    let n = Arc::new(Mutex::new(0));
    let d = Device { id: "0000:0001".into(), name: "Wears".into(), maker: Maker::OpenRgb(&openrgb::SIMULATED) };
    let mut l = Drawn::boxed(&d, Box::new(Wears(n.clone())));
    let moving = Light { mode: Mode::Rainbow, ..Default::default() };
    assert!(l.info().still && !l.moves(&moving));
    for i in 0..50 { l.show(&moving, i as f64, None, false).unwrap(); }
    let warm = Light { mode: Mode::Temperature, ..Default::default() };
    for i in 0..50 { l.show(&warm, 0.0, Some(30.0 + i as f64), false).unwrap(); }
    assert_eq!(*n.lock().unwrap(), 2, "once for each choice the user makes");
}

#[test]
fn backdrop_shows_through() {
    use crate::paint::through;
    let a = |p: u32| through(p) >> 24;
    assert_eq!(a(0xFF000000), 255, "a picture is solid, black too");
    assert_eq!(through(0xFF123456), 0xFF123456);
    assert!(a(crate::ui::BACK) < 110 && a(crate::ui::CARD) > a(crate::ui::BACK) && a(crate::ui::TEXT) > 225 && a(0xFFFFFF) == 255);
    // Windows wants colors that are already multiplied by the opacity.
    for p in (0..0x1000000u32).step_by(4099) { let q = through(p); for s in [0, 8, 16] { assert!(q >> s & 255 <= q >> 24, "{p:06x} {q:08x}"); } }
}

/// Stands in for the light controller of an ASUS motherboard: the one of a ROG Crosshair X870E Dark Hero with its panel, or an older one.
#[derive(Clone, Default)]
struct SimAura(Arc<Mutex<AuraState>>);
#[derive(Default)]
struct AuraState { panel: bool, sent: Vec<Vec<u8>>, answers: std::collections::VecDeque<Vec<u8>>, channel: u8 }
impl crate::hid::Reports for SimAura {
    fn write(&mut self, r: &[u8]) -> Result<(), String> {
        assert!(r.len() == 65 && r[0] == 0xEC);
        let mut s = self.0.lock().unwrap();
        s.sent.push(r.to_vec());
        let mut a = vec![0u8; 65];
        a[0] = 0xEC;
        match r[1] {
            0x82 => { a[1] = 0x02; a[2..17].copy_from_slice(b"AULA3-AR32-0304"); }
            0xB0 if s.panel => {
                a[1] = 0x30;
                a[4..7].copy_from_slice(&[0x10, 0x1F, 5]);
                for (i, h) in [[1, 0, 0, 0x78], [1, 0, 0, 0x78], [1, 0, 0, 0x78], [1, 0x83, 10, 15], [1, 5, 0, 0x30]].iter().enumerate() { a[7 + 6 * i..11 + 6 * i].copy_from_slice(h); }
            }
            0xB0 => { a[1] = 0x30; a[6] = 3; a[4 + 0x1B] = 7; }
            0x31 => { s.channel = r[2]; return Ok(()); }
            0xB1 => {
                let kinds: &[u8] = if s.panel { &[0x20, 0x21, 0x22, 0x24, 0x23] } else { &[0x10, 0x11, 0x12, 0x20, 0x21, 0x22] };
                (a[1], a[2], a[3]) = (0x31, s.channel, kinds.get(s.channel as usize).copied().unwrap_or(0));
            }
            _ => return Ok(()),
        }
        s.answers.push_back(a);
        Ok(())
    }
    fn read(&mut self, _: u32) -> Result<Option<Vec<u8>>, String> { Ok(self.0.lock().unwrap().answers.pop_front()) }
    fn flush(&mut self) { self.0.lock().unwrap().answers.clear(); }
}

#[test]
fn asus_boards_are_listed_and_only_their_headers_run() {
    use crate::hid::Found;
    use crate::rgb::{aura, start, Device, Maker};
    let f = |vendor, product, usage| Found { path: String::new(), vendor, product, usage, name: "AURA LED Controller".into() };
    assert!(aura::takes(&f(0x0B05, 0x1BED, (0xFF72, 0xA1))) && aura::takes(&f(0x0B05, 0x19AF, (0xFF72, 0xA1))));
    assert!(!aura::takes(&f(0x0B05, 0x19AF, (0x59, 1))) && !aura::takes(&f(0x0B05, 0x1B7C, (12, 1))) && !aura::takes(&f(0x1532, 0x1BED, (0xFF72, 0xA1))));
    let d = Device { id: "0b05:1bed".into(), name: "AURA LED Controller".into(), maker: Maker::Aura };
    assert!(d.trust() == crate::devices::Trust::Untested && d.group() == crate::rgb::Group::Inside && d.advice(false).contains("Polymo") && d.advice(true).contains("Polymo"));
    let lights = |v: &[Vec<u8>]| v.iter().filter(|r| [0x35, 0x40, 0x52].contains(&r[1])).cloned().collect::<Vec<_>>();
    let solid = |c| Light { mode: Mode::Solid, colors: vec![c], ..Default::default() };

    // Without a number of LEDs, nothing on the board is changed.
    let sim = SimAura::default();
    sim.0.lock().unwrap().panel = true;
    let mut l = start(&d, Box::new(sim.clone()), &[]).unwrap();
    assert_eq!(l.info().counted.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Header 1", "Header 2", "Header 3"]);
    l.show(&solid(0xFF), 0.0, None, false).unwrap();
    l.show(&solid(0xFF), 0.0, None, true).unwrap();
    assert!(lights(&sim.0.lock().unwrap().sent).is_empty());

    // Of the channels, only that of the counted header is taken, never the panel's (3 and 4).
    let mut l = start(&d, Box::new(sim.clone()), &[0, 25, 0]).unwrap();
    l.show(&solid(0x102030), 0.0, None, false).unwrap();
    let v = lights(&std::mem::take(&mut sim.0.lock().unwrap().sent));
    assert_eq!(v[0][..6], [0xEC, 0x35, 1, 0, 0, 0xFF]);
    assert!(v[1..].iter().all(|r| r[1] == 0x40 && r[2] & 0x0F == 1), "colors for header 2 only");
    assert_eq!((v.len(), v[1][3..8].to_vec(), v[6][2], v[2][5 + 3 * 5]), (7, vec![0, 20, 0x10, 0x20, 0x30], 0x81, 0), "dark beyond the end");
    l.show(&solid(0x102030), 1.0, None, false).unwrap();
    assert!(lights(&sim.0.lock().unwrap().sent).is_empty(), "the same picture is not sent twice");
    l.show(&solid(0xFF), 1.0, None, false).unwrap();
    assert_eq!(lights(&sim.0.lock().unwrap().sent).iter().map(|r| r[2..5].to_vec()).collect::<Vec<_>>(), [vec![1, 0, 20], vec![0x81, 20, 5]]);

    // An older board needs a switch first, and its own lights have the first channels.
    let sim = SimAura::default();
    let mut l = start(&d, Box::new(sim.clone()), &[10, 0, 10]).unwrap();
    l.show(&solid(0xFF), 0.0, None, false).unwrap();
    let v = lights(&sim.0.lock().unwrap().sent);
    assert_eq!(v.iter().filter(|r| r[1] != 0x40).map(|r| r[1..3].to_vec()).collect::<Vec<_>>(), [[0x52, 0x53], [0x35, 3], [0x35, 5]]);
}

#[test]
fn standard_lights_of_any_maker() {
    use crate::hid::Found;
    use crate::rgb::{for_windows, lamparray::*, Device, Maker, SimLamp};
    dir();
    let f = |vendor, product, usage, name: &str| Found { path: String::new(), vendor, product, usage, name: name.into() };
    let known = [Device { id: "1532:0221".into(), name: "Razer".into(), maker: Maker::LampArray }];
    let list = for_windows(&[
        f(0x1234, 1, USAGE, "Acme  Glow Pad"), f(0x1234, 1, USAGE, "Acme Glow Pad"), f(0x1234, 2, (1, 6), "Acme Keyboard"), f(0x1234, 3, USAGE, "Glow"),
        f(0x1532, 0x221, USAGE, "Razer BlackWidow"), f(0x0B05, 0x19AF, USAGE, "AURA LED Controller"), f(0x1E71, 0x3012, USAGE, "NZXT Kraken"),
    ], &known);
    assert_eq!(list.iter().map(|d| (d.id.as_str(), d.name.as_str())).collect::<Vec<_>>(), [("1234:0001", "Acme Glow Pad"), ("1234:0003", "Glow Lights"), ("0b05:19af", "AURA LED Controller")]);

    let sim = SimLamps::default();
    let mut l = SimLamp::Lamps(sim.clone()).open(&list[0], &[]).unwrap();
    assert_eq!(l.info().strips.iter().map(|s| s.1).collect::<Vec<_>>(), [6, 6, 6], "rows as they lie, not as they are numbered");
    assert!(sim.state.lock().unwrap().hosted);
    l.show(&Light { mode: Mode::Solid, ..Default::default() }, 0.0, None, true).unwrap();
    assert_eq!(sim.state.lock().unwrap().shown, [0xFFFFFF; 18]);
    let mut a = LampArray::new(Box::new(sim.clone())).unwrap();
    crate::rgb::Leds::send(&mut a, &(0..18).map(|i| i * 0x010101).collect::<Vec<u32>>()).unwrap();
    let s = sim.state.lock().unwrap();
    assert_eq!((s.shown[0], s.shown[1], s.shown[3], s.updates), (0, 6 * 0x010101, 0x010101, 2), "all at once");
    drop(s);
    drop(a);
    assert!(!sim.state.lock().unwrap().hosted, "the device has its own lighting back");
    sim.state.lock().unwrap().gone = true;
    assert!(l.alive().is_err());
}

#[test]
fn coolers_that_are_turned_on() {
    let o = crate::devices::offers(&[(0x1E71, 0x3012), (0x1B1C, 0x0C1C), (0x1E71, 0x2007), (0x1E71, 0x2007), (0x1E71, 0x170E), (0x1B1C, 0x0C2A), (0x1234, 0x2007)]);
    assert_eq!(o.iter().map(|o| (o.id.as_str(), o.rival)).collect::<Vec<_>>(), [("1b1c:0c1c", "Corsair iCUE"), ("1e71:2007", "NZXT CAM"), ("1e71:170e", "NZXT CAM")]);
    assert!(o.iter().all(|o| o.about.pump && o.about.trust == crate::devices::Trust::Untested));
    let s = Settings { cooler: "1e71:2007".into(), ..Default::default() };
    assert_eq!(Settings::parse(&s.text()).unwrap(), s);
}

#[test]
fn older_krakens() {
    dir();
    for (product, header, fans) in [(0x2007, [0x72, 1, 0, 0], false), (0x3008, [0x72, 2, 0, 0], true), (0x300E, [0x72, 2, 1, 1], true)] {
        let p = SimPipe::default();
        { let mut s = p.sim.lock().unwrap(); (s.keep, s.fixed_temp, s.talks) = (true, Some(30.0), !fans); }
        let mut d = Device::of(Box::new(p.clone()), crate::device::model(product).unwrap()).unwrap();
        Cooler::set_curve(&mut d, Channel::Pump, &[c(20, 5)]).unwrap();
        Cooler::set_curve(&mut d, Channel::Fan, &[c(20, 40)]).unwrap();
        let sent = p.sim.lock().unwrap().sent.clone();
        let last = sent.last().unwrap();
        assert_eq!(last[..4], header);
        assert_eq!((last.len(), last[43]), (64, 100), "full speed at 59 degrees");
        assert!(sent.iter().any(|c| c[..2] == [0x72, 1] && c[4] == 20), "the pump never stops");
        assert!(!sent.iter().any(|c| c[0] == 0x30 || c[0] == 0x20), "its screen and lights are left alone");
        let s = Cooler::status(&mut d).unwrap();
        assert_eq!((s.liquid, s.fan_duty), (30.0, if fans { 40 } else { 0 }));
        assert!(matches!(Cooler::show_temperature(&mut d), Err(Error::Screen(_))));
    }
}

#[test]
fn kraken_x2() {
    use crate::kraken_x2::Kraken;
    struct Sim(Arc<Mutex<Vec<Vec<u8>>>>, u8);
    impl crate::hid::Reports for Sim {
        fn write(&mut self, r: &[u8]) -> Result<(), String> { self.0.lock().unwrap().push(r.to_vec()); Ok(()) }
        fn read(&mut self, _: u32) -> Result<Option<Vec<u8>>, String> { let mut r = vec![0; 64]; r[..7].copy_from_slice(&[4, 31, 4, 3, 0x84, 8, 0x98]); r[0xB..0xF].copy_from_slice(&[self.1, 0, 1, 8]); Ok(Some(r)) }
        fn flush(&mut self) {}
    }
    dir();
    let sent = Arc::new(Mutex::new(vec![]));
    assert!(Kraken::new(Box::new(Sim(sent.clone(), 2))).err().unwrap().contains("too old"));
    let mut k = Kraken::new(Box::new(Sim(sent.clone(), 6))).unwrap();
    k.set_curve(Channel::Pump, &[c(20, 30), c(40, 80)]).unwrap();
    k.set_curve(Channel::Fan, &[c(20, 35)]).unwrap();
    let s = k.status().unwrap();
    assert_eq!((s.liquid, s.fan_rpm, s.pump_rpm, s.pump_duty, s.fan_duty), (31.4, 900, 2200, 58, 35));
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 72);
    assert_eq!((sent[0].clone(), sent[35].clone()), (vec![2, 0x4D, 0xC0, 20, 50], vec![2, 0x4D, 0xE3, 60, 100]));
    assert_eq!((sent[36].clone(), sent[70].clone()), (vec![2, 0x4D, 0x80, 20, 35], vec![2, 0x4D, 0xA2, 58, 35]));
}

#[test]
fn commander_core() {
    use crate::commander::*;
    dir();
    let sim = SimCore::default();
    let mut d = Core::new(Box::new(sim.clone()), cooler(0x0C1C).unwrap()).unwrap();
    assert_eq!(d.detail(), "Firmware 2.10.219");
    d.set_curve(Channel::Pump, &[c(20, 20)]).unwrap();
    assert_eq!(sim.state.lock().unwrap().duties, [50, 100, 100, 100, 100, 100, 100], "no curve yet means full speed, and the pump has a least one");
    d.set_curve(Channel::Fan, &[c(20, 30), c(40, 50)]).unwrap();
    let s = d.status().unwrap();
    assert_eq!((s.liquid, s.pump_rpm, s.pump_duty, s.fan_rpm, s.fan_duty), (31.5, 1400, 50, 756, 42));
    // The driver for the lights gave the device its own curves back.
    { let mut s = sim.state.lock().unwrap(); s.software = false; s.liquid = Some(59.0); }
    assert_eq!(d.status().unwrap().pump_duty, 100);
    assert!(sim.state.lock().unwrap().software);
    // Without a temperature everything runs at full speed, and stays there.
    d.set_curve(Channel::Fan, &[c(20, 30)]).unwrap();
    { let mut s = sim.state.lock().unwrap(); s.liquid = None; s.duties = [1; 7]; }
    assert!(d.status().unwrap_err().contains("full speed"));
    drop(d);
    { let mut s = sim.state.lock().unwrap(); assert!(s.software && s.duties == [100; 7]); s.liquid = Some(30.0); }
    // Let go of, it runs its own curves.
    drop(Core::new(Box::new(sim.clone()), cooler(0x0C32).unwrap()).unwrap());
    assert!(!sim.state.lock().unwrap().software);

    let mut f = Fans::new(Box::new(sim.clone())).unwrap();
    f.set_duty(33).unwrap();
    assert_eq!((sim.state.lock().unwrap().duties, f.duty()), ([33; 7], Some(33)));
    f.release().unwrap();
    assert!(!sim.state.lock().unwrap().software);
    sim.state.lock().unwrap().gone = true;
    assert!(f.set_duty(40).is_err());
}

#[test]
fn worker_changes_coolers() {
    use crate::commander::*;
    dir();
    let sim = SimCore::default();
    let kraken = SimPipe::default();
    let other = Arc::new(Mutex::new(false));
    let (s, k, o) = (sim.clone(), kraken.clone(), other.clone());
    let mut w = Worker::start(move || if *o.lock().unwrap() { Core::new(Box::new(s.clone()), cooler(0x0C1C).unwrap()).map(|d| Some(Box::new(d) as Box<dyn Cooler>)) } else { Device::new(Box::new(k.clone())).map(|d| Some(Box::new(d) as Box<dyn Cooler>)) },
        |_| Ok(None), || Reading { temp: Some(40.0), detail: "test".into(), power: None }, crate::gpu::Monitor::new(|| None), |_| {});
    let cpu = Plan { chip: Some((TempSource::Cpu, vec![c(20, 66)])), liquid: vec![c(20, 77)] };
    w.set_speed(Channel::Pump, cpu.clone());
    w.set_speed(Channel::Fan, cpu);
    sleep(700);
    *other.lock().unwrap() = true;
    w.change_cooler();
    sleep(2500);
    assert_eq!(sim.state.lock().unwrap().duties, [66; 7]);
    kraken.sim.lock().unwrap().fixed_temp = Some(30.0);
    assert_eq!(Device::new(Box::new(kraken.clone())).unwrap().status().unwrap().pump_duty, 77, "the one before follows its liquid now");
    *other.lock().unwrap() = false;
    w.change_cooler();
    sleep(700);
    assert!(!sim.state.lock().unwrap().software);
    w.stop();
}
