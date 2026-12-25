//! For looking at layouts without the app.
//!   render dump W H DIR            writes every starter layout as DIR/<key>.json
//!   render draw W H OUTDIR FILE... draws each layout file to OUTDIR/<name>.png-ready .ppm, with fixed readings
use halcyon_lcd::*;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (w, h): (u32, u32) = (a[1].parse().unwrap(), a[2].parse().unwrap());
    let dir = &a[3];
    std::fs::create_dir_all(dir).unwrap();
    if a[0] == "dump" {
        for (k, _) in model::STARTERS { std::fs::write(format!("{dir}/{k}.json"), model::starter(k, w as f64, h as f64).to_json().write()).unwrap(); }
        return;
    }
    let mut fonts = Fonts::new();
    let t = std::time::Instant::now();
    fonts.load_system();
    let fam = fonts.families();
    eprintln!("{} font families in {:?}; Bahnschrift there: {}, Segoe UI there: {}", fam.len(), t.elapsed(), fam.iter().any(|f| f == "Bahnschrift"), fam.iter().any(|f| f == "Segoe UI"));
    for f in ["Bahnschrift", "Segoe UI", "Bahnschrift Condensed", "Nope"] {
        let p = fonts.pick(f, 700.0, false);
        let s = fonts.shape("62°", p, 100.0, 0.0);
        eprintln!("{f}: {:?} width {} glyphs {:?} outline {}", p, s.width, s.glyphs.iter().map(|g| g.glyph).collect::<Vec<_>>(), fonts.outline(&s, 0.0, 100.0).is_some());
    }
    let mut r = Renderer::new(fonts);
    r.set_time(Some(200_000.0));
    if std::env::var("DEMO").is_ok() { r.demo_readings(); }
    r.readings(&[Some(62.4), Some(37.0), Some(4800.0), Some(88.0), Some(55.0), Some(71.0), Some(2400.0), Some(210.0), Some(1200.0), Some(31.6), Some(2100.0), Some(900.0), Some(45.0), Some(14.3)]);
    let clock = Clock { year: 2026, month: 12, day: 19, weekday: 6, hour: 14, minute: 5, second: 9 };
    for f in &a[4..] {
        let l = Layout::parse(&std::fs::read_to_string(f).unwrap()).unwrap();
        let name = std::path::Path::new(f).file_stem().unwrap().to_string_lossy().to_string();
        let mut px = Pixmap::new(w, h).unwrap();
        r.draw(&l, &mut px, &mut NoMedia, clock);
        let t = std::time::Instant::now();
        for _ in 0..5 { r.draw(&l, &mut px, &mut NoMedia, clock); }
        eprintln!("{name}: {:?} a picture", t.elapsed() / 5);
        let mut out = format!("P6 {w} {h} 255\n").into_bytes();
        for p in px.data().chunks_exact(4) { out.extend_from_slice(&p[..3]); }
        std::fs::write(format!("{dir}/{name}.ppm"), out).unwrap();
        std::fs::write(format!("{dir}/{name}.bmp"), bmp(&px)).unwrap();
    }
}

/// A 24-bit BMP file of the picture, which every Windows tool opens.
fn bmp(px: &Pixmap) -> Vec<u8> {
    let (w, h) = (px.width() as usize, px.height() as usize);
    let row = (w * 3 + 3) & !3;
    let size = 54 + row * h;
    let mut b = vec![0u8; size];
    b[0] = b'B'; b[1] = b'M';
    b[2..6].copy_from_slice(&(size as u32).to_le_bytes());
    b[10] = 54; b[14] = 40;
    b[18..22].copy_from_slice(&(w as i32).to_le_bytes());
    b[22..26].copy_from_slice(&(h as i32).to_le_bytes());
    b[26] = 1; b[28] = 24;
    let d = px.data();
    for y in 0..h {
        let o = 54 + (h - 1 - y) * row;
        for x in 0..w { let i = (y * w + x) * 4; b[o + x * 3] = d[i + 2]; b[o + x * 3 + 1] = d[i + 1]; b[o + x * 3 + 2] = d[i]; }
    }
    b
}
