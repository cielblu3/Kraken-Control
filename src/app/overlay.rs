//! CPU and GPU temperatures drawn over the GIF or image, by this program and without a browser.
//! While it is on, the picture is sent to the screen live, a few times a second, like a web page.
//! Nothing of this runs or stays in memory while it is off.

use halcyon::area::Area;
use halcyon::device::LCD_SIZE;
use halcyon::gpu::{self, Monitor};
use halcyon::media::MediaFile;
use halcyon::paint::{rc, Align, Canvas, Font};
use halcyon::util::{degrees, log};
use halcyon::worker::Frames;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What is shown: a picture with the readings over it, or with no path the readings alone. Kept so the same request does not start over.
#[derive(Clone, PartialEq)]
struct Job { path: String, area: Option<[u64; 3]>, fill: bool, turns: i32 }

struct Running { job: Job, stop: Arc<AtomicBool>, gpu: Monitor }

#[derive(Default, Clone, Copy)]
struct Values { cpu: Option<f64>, liquid: Option<f64>, gpu: Option<f64> }

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
static VALUES: Mutex<Values> = Mutex::new(Values { cpu: None, liquid: None, gpu: None });
static PAUSED: AtomicBool = AtomicBool::new(false);

/// At most this many pictures a second, below the 10 the web page path keeps to by default.
const MOST_PER_SECOND: u64 = 10;
/// Frames are kept as 16-bit colors, up to this much memory.
const MOST_MEMORY: usize = 24 << 20;

/// Starts drawing over the picture, or keeps going when it already does.
/// Without an area chosen by hand, the picture fills the screen or fits in it whole.
pub fn start(path: &str, area: Option<Area>, fill: bool, turns: i32, frames: Frames, gpu: Monitor) {
    let job = Job { path: path.to_string(), area: area.map(|a| [a.x.to_bits(), a.y.to_bits(), a.size.to_bits()]), fill, turns };
    let mut r = RUNNING.lock().unwrap();
    if r.as_ref().is_some_and(|r| r.job == job) { return; }
    if let Some(old) = r.take() { old.stop.store(true, Ordering::Relaxed); }
    let stop = Arc::new(AtomicBool::new(false));
    *r = Some(Running { job, stop: stop.clone(), gpu: gpu.clone() });
    let path = path.to_string();
    let spawned = std::thread::Builder::new().name("Overlay".into()).stack_size(512 * 1024).spawn(move || {
        if let Err(e) = run(&path, area, fill, turns, &frames, &stop, &gpu) { log(&format!("Overlay: {e}")); }
    });
    if spawned.is_err() { *r = None; }
}

/// Stops it. True when it was running.
pub fn stop() -> bool {
    let Some(old) = RUNNING.lock().unwrap().take() else { return false };
    old.stop.store(true, Ordering::Relaxed);
    old.gpu.want(gpu::FOR_SCREEN, false);
    true
}

/// While the screen is off nothing is drawn.
pub fn pause(on: bool) { PAUSED.store(on, Ordering::Relaxed); }

/// The newest readings, from the cooler's worker.
pub fn cpu(t: Option<f64>) { VALUES.lock().unwrap().cpu = t; }
pub fn liquid(t: f64) { VALUES.lock().unwrap().liquid = Some(t); }

/// The two readings shown: the CPU, and the GPU or, without one, the liquid.
pub fn shown() -> [(&'static str, Option<f64>); 2] {
    let v = *VALUES.lock().unwrap();
    [("CPU", v.cpu), if v.gpu.is_some() || v.liquid.is_none() { ("GPU", v.gpu) } else { ("Liquid", v.liquid) }]
}

/// Draws the readings over a round picture of `size` units at x, y: a dark band in its lower part.
pub fn draw(c: &mut Canvas, x: f32, y: f32, size: f32) {
    let k = size / 270.0;
    let band = rc(x + size / 2.0 - 100.0 * k, y + 172.0 * k, 200.0 * k, 64.0 * k);
    c.round(band, 32.0 * k, 0x000000, 0.58);
    for (i, (name, value)) in shown().into_iter().enumerate() {
        let col = rc(band.x + 14.0 * k + i as f32 * 86.0 * k, band.y, 86.0 * k, band.h);
        let text = value.map_or("--".to_string(), |t| format!("{:.0}°", degrees(t)));
        c.text(rc(col.x, col.y + 7.0 * k, col.w, 16.0 * k), name, Font::Small, 0xB4BBC3, Align::Center, false);
        c.text(rc(col.x, col.y + 24.0 * k, col.w, 34.0 * k), &text, Font::Title, 0xFFFFFF, Align::Center, false);
    }
}

/// Draws the CPU, GPU and liquid temperatures on their own, on a round screen of `size` units at x, y.
pub fn draw_stats(c: &mut Canvas, x: f32, y: f32, size: f32) {
    let k = size / 270.0;
    let v = *VALUES.lock().unwrap();
    let show = |t: Option<f64>| t.map_or("--".to_string(), |t| format!("{:.0}°", degrees(t)));
    let mut line = |top: f32, h: f32, t: &str, f, color| c.text(rc(x, y + top * k, size, h * k), t, f, color, Align::Center, false);
    line(48.0, 20.0, "CPU", Font::Heading, 0xA3ABB4);
    line(70.0, 76.0, &show(v.cpu), Font::Huge, 0xFFFFFF);
    line(160.0, 30.0, &format!("GPU {}", show(v.gpu)), Font::Title, 0x3EC6E0);
    if v.liquid.is_some() { line(194.0, 24.0, &format!("Liquid {}", show(v.liquid)), Font::Heading, 0xA3ABB4); }
}

/// The graphics card's temperature, as the window got it.
pub fn gpu(t: Option<f64>) { VALUES.lock().unwrap().gpu = t; }

fn run(path: &str, area: Option<Area>, fill: bool, turns: i32, frames: &Frames, stop: &AtomicBool, gpu: &Monitor) -> Result<(), String> {
    // The picture's frames at the screen's size, kept as 16-bit colors.
    let alone = path.is_empty();
    let (pictures, delays) = if alone { (vec![vec![0u16; LCD_SIZE * LCD_SIZE]], vec![Duration::from_secs(1)]) } else {
        let m = MediaFile::open(std::path::Path::new(path))?;
        let area = area.unwrap_or(if fill { Area::FILLED } else { m.whole() });
        let one = LCD_SIZE * LCD_SIZE * 2;
        let step = m.frames().div_ceil((MOST_MEMORY / one).max(1)).max(1);
        let (mut pictures, mut delays, mut px) = (vec![], vec![], vec![]);
        for (i, d) in m.delays.chunks(step).enumerate() {
            if stop.load(Ordering::Relaxed) { return Ok(()); }
            m.render(i * step, LCD_SIZE, area, 0, &mut px);
            // Not dithered: the live format packs runs of the same color, and dots would make each picture too big.
            pictures.push(px.iter().map(|p| (p >> 8 & 0xF800 | p >> 5 & 0x7E0 | p >> 3 & 0x1F) as u16).collect::<Vec<u16>>());
            delays.push(Duration::from_millis(d.iter().sum::<u32>().max(2) as u64 * 10));
        }
        (pictures, delays)
    }; // the file is let go here
    let total: Duration = delays.iter().sum();
    if alone { log("Screen: CPU and GPU temperatures"); } else { log(&format!("Overlay: {} frames over {path:?}", pictures.len())); }
    // Fonts at the screen's size: the band is laid out for 270 units across.
    let mut c = Canvas::new(LCD_SIZE as f32 / 270.0);
    c.resize(LCD_SIZE as i32, LCD_SIZE as i32);
    let (start, mut next_gpu, mut last) = (Instant::now(), Instant::now(), None);
    let gap = Duration::from_millis(if alone { 500 } else { 1000 / MOST_PER_SECOND });
    let mut out = vec![0u32; LCD_SIZE * LCD_SIZE];
    while !stop.load(Ordering::Relaxed) {
        if PAUSED.load(Ordering::Relaxed) { std::thread::sleep(Duration::from_millis(500)); last = None; continue; }
        if Instant::now() >= next_gpu {
            next_gpu = Instant::now() + Duration::from_secs(1);
            gpu.want(gpu::FOR_SCREEN, true);
            VALUES.lock().unwrap().gpu = gpu.latest().and_then(|g| g.temperature);
        }
        // The frame for this moment of the animation.
        let mut at = if total.is_zero() { Duration::ZERO } else { Duration::from_nanos((start.elapsed().as_nanos() % total.as_nanos()) as u64) };
        let mut frame = 0;
        while frame + 1 < delays.len() && at >= delays[frame] { at -= delays[frame]; frame += 1; }
        let v = *VALUES.lock().unwrap();
        let key = (frame, [v.cpu, v.gpu, v.liquid].map(|t| t.map(|t| degrees(t).round() as i32)));
        if last.as_ref() != Some(&key) && frames.wanted() {
            for (o, &p) in out.iter_mut().zip(&pictures[frame]) { *o = wide_color(p); }
            c.put_all(&out);
            if alone { draw_stats(&mut c, 0.0, 0.0, 270.0) } else { draw(&mut c, 0.0, 0.0, 270.0) }
            frames.send_pixels(turn(c.pixels(), turns));
            last = Some(key);
        }
        std::thread::sleep(gap);
    }
    // Stopped in the middle of a turn above: nothing else is there to let go of the card.
    if RUNNING.lock().unwrap().is_none() { gpu.want(gpu::FOR_SCREEN, false); }
    Ok(())
}

fn wide_color(v: u16) -> u32 { let v = v as u32; (v & 0xF800) << 8 | (v & 0xE000) << 3 | (v & 0x7E0) << 5 | (v & 0x600) >> 1 | (v & 0x1F) << 3 | (v & 0x1C) >> 2 }

/// Turns a square picture clockwise by quarter turns, as the screen is mounted.
fn turn(px: Vec<u32>, turns: i32) -> Vec<u32> {
    if turns & 3 == 0 { return px; }
    let (s, n) = (LCD_SIZE, LCD_SIZE - 1);
    let mut out = vec![0; s * s];
    for y in 0..s {
        for x in 0..s {
            out[y * s + x] = match turns & 3 { 1 => px[(n - x) * s + y], 2 => px[(n - y) * s + n - x], _ => px[x * s + n - y] };
        }
    }
    out
}
