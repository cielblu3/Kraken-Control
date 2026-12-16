//! The LCD designer's files. The designer is one web page built into the program (designer.html).
//! WebView2 shows it from a folder next to the settings under a made-up address, so it works
//! without internet: the page, the saved layout and the pictures it uses all live in that folder.

use crate::util::folder;
use std::path::{Path, PathBuf};

/// The page, as built into the program.
pub const PAGE: &str = include_str!("designer.html");
/// The address WebView2 maps to the folder. ".example" names are reserved and never on the internet.
pub const HOST: &str = "kraken-designer.example";
/// Shown on the screen in place of a web page's address when the designer's layout is chosen.
pub const URL: &str = "https://kraken-designer.example/index.html";
/// Layouts bigger than this are refused, as no real one comes near it.
pub const MAX_LAYOUT: usize = 1 << 20;

pub fn is_designer(url: &str) -> bool { url == URL }

/// The designer's folder.
pub fn dir() -> PathBuf { folder().join("Designer") }
pub fn layout_path() -> PathBuf { dir().join("layout.json") }

/// Puts the page in the folder, if it is not there as it is in this version.
pub fn prepare() -> std::io::Result<PathBuf> {
    let d = dir();
    std::fs::create_dir_all(d.join("media"))?;
    let page = d.join("index.html");
    if std::fs::read_to_string(&page).ok().as_deref() != Some(PAGE) { std::fs::write(&page, PAGE)?; }
    Ok(d)
}

/// The editor's address for a screen of this size and shape.
pub fn editor_url(w: u32, h: u32, round: bool) -> String { format!("{URL}?w={w}&h={h}&shape={}", if round { "round" } else { "rect" }) }

/// Checks that text looks like a layout before it is kept. The page itself cleans up what is in it.
pub fn check(text: &str) -> Result<(), String> {
    let t = text.trim();
    if t.is_empty() { return Err("The layout is empty.".into()); }
    if t.len() > MAX_LAYOUT { return Err("The layout is too big.".into()); }
    if !t.starts_with('{') || !t.ends_with('}') { return Err("That is not a layout.".into()); }
    Ok(())
}

/// Keeps the layout, replacing the one before.
pub fn save(text: &str) -> Result<(), String> {
    check(text)?;
    prepare().map_err(|e| e.to_string())?;
    let tmp = dir().join("layout.json.tmp");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, layout_path())).map_err(|e| format!("The layout could not be saved: {e}"))
}

/// A file name the page may use: letters, digits, dot, dash, underscore and space only.
pub fn media_name(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let clean = |s: &str, n: usize| s.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' ') { c } else { '_' }).take(n).collect::<String>();
    let stem = clean(stem.trim(), 80);
    let stem = if stem.trim().is_empty() { "picture".to_string() } else { stem.trim().to_string() };
    let ext = clean(&ext, 8);
    if ext.is_empty() { stem } else { format!("{stem}.{ext}") }
}

/// Copies a picture, GIF or video into the designer's folder and returns its name for the page,
/// such as "media/cat.gif". The same file chosen again is not copied twice.
pub fn copy_media(from: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(from).map_err(|e| format!("The file could not be read: {e}"))?;
    if !meta.is_file() { return Err("That is not a file.".into()); }
    if meta.len() > 512 << 20 { return Err("The file is bigger than 512 MB.".into()); }
    let media = prepare().map_err(|e| e.to_string())?.join("media");
    let name = media_name(from);
    let (stem, ext) = name.rsplit_once('.').map_or((name.as_str(), ""), |(a, b)| (a, b));
    for n in 0..1000 {
        let candidate = if n == 0 { name.clone() } else if ext.is_empty() { format!("{stem} {n}") } else { format!("{stem} {n}.{ext}") };
        let to = media.join(&candidate);
        match std::fs::metadata(&to) {
            Ok(m) if m.len() == meta.len() && same_bytes(from, &to) => return Ok(format!("media/{candidate}")),
            Ok(_) => continue,
            Err(_) => {
                std::fs::copy(from, &to).map_err(|e| format!("The file could not be copied: {e}"))?;
                return Ok(format!("media/{candidate}"));
            }
        }
    }
    Err("Too many files of that name.".into())
}

fn same_bytes(a: &Path, b: &Path) -> bool {
    match (std::fs::read(a), std::fs::read(b)) { (Ok(x), Ok(y)) => x == y, _ => false }
}

/// Readings for pages, flat and in plain units. None is unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Readings {
    pub cpu_temp: Option<f64>,
    /// Percent.
    pub cpu_load: Option<f64>,
    /// MHz.
    pub cpu_clock: Option<f64>,
    pub cpu_power: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub gpu_load: Option<f64>,
    pub gpu_clock: Option<f64>,
    pub gpu_power: Option<f64>,
    pub gpu_fan: Option<f64>,
    pub liquid: Option<f64>,
    pub pump: Option<f64>,
    pub fan: Option<f64>,
    /// GB.
    pub ram_used: Option<f64>,
    pub ram_total: Option<f64>,
}

/// The readings as `window.krakenControl.data`:
/// {"cpu":{temp,load,clock,power},"gpu":{temp,load,clock,power,fan},"liquid","pump","fan","ram":{used,total,load}}.
pub fn json(r: &Readings) -> String {
    let n = |v: Option<f64>| v.filter(|v| v.is_finite()).map_or("null".to_string(), |v| format!("{:.2}", v).trim_end_matches('0').trim_end_matches('.').to_string());
    let ram_load = match (r.ram_used, r.ram_total) { (Some(u), Some(t)) if t > 0.0 => Some(u / t * 100.0), _ => None };
    format!(
        concat!("{{\"cpu\":{{\"temp\":{},\"load\":{},\"clock\":{},\"power\":{}}},\"gpu\":{{\"temp\":{},\"load\":{},\"clock\":{},\"power\":{},\"fan\":{}}},",
            "\"liquid\":{},\"pump\":{},\"fan\":{},\"ram\":{{\"used\":{},\"total\":{},\"load\":{}}}}}"),
        n(r.cpu_temp), n(r.cpu_load), n(r.cpu_clock), n(r.cpu_power), n(r.gpu_temp), n(r.gpu_load), n(r.gpu_clock), n(r.gpu_power), n(r.gpu_fan),
        n(r.liquid), n(r.pump), n(r.fan), n(r.ram_used), n(r.ram_total), n(ram_load)
    )
}

/// Text for the page's message channel: a name, a line break, then what goes with it.
pub fn split(message: &str) -> (&str, &str) { message.split_once('\n').unwrap_or((message, "")) }
