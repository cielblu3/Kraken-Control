//! For looking at layouts without the app.
//!   render dump W H DIR            writes every starter layout as DIR/<key>.json
//!   render draw W H OUTDIR FILE... draws each layout file to OUTDIR/<name>.png-ready .ppm, with fixed readings
use kraken_lcd::*;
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
    fonts.load_system();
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
    }
}
