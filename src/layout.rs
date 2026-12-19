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

/// Fonts that come with the app, for layouts: the file, and the resource of the program that holds it.
pub const FONTS: [(&str, usize); 1] = [("YujiSyuku-Regular.ttf", 101)];
const FONT_LICENSE: &str = include_str!("../assets/fonts/OFL.txt");

/// Puts the page, and the fonts that come with the app, in the folder, if they are not there as they are in this version.
pub fn prepare() -> std::io::Result<PathBuf> {
    let d = dir();
    std::fs::create_dir_all(d.join("media"))?;
    let page = d.join("index.html");
    if std::fs::read_to_string(&page).ok().as_deref() != Some(PAGE) { std::fs::write(&page, PAGE)?; }
    let fonts = d.join("fonts");
    for (name, id) in FONTS {
        let data = crate::util::resource(id);
        let path = fonts.join(name);
        if data.is_empty() || std::fs::metadata(&path).is_ok_and(|m| m.len() == data.len() as u64) { continue; }
        std::fs::create_dir_all(&fonts)?;
        std::fs::write(&path, data)?;
        std::fs::write(fonts.join("OFL.txt"), FONT_LICENSE)?;
    }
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

/// Layouts kept by name, for the gallery.
pub fn kept_dir() -> PathBuf { dir().join("layouts") }

#[derive(Clone, Debug, PartialEq)]
pub struct Kept { pub name: String, pub path: PathBuf }

/// A layout's name as the gallery shows it.
pub fn shown_name(text: &str) -> String { let n = name_of(text); let n = n.trim(); if n.is_empty() { "Layout".into() } else { n.to_string() } }

/// Keeps a layout under its name, replacing one of the same name.
pub fn keep(text: &str) -> Result<(), String> {
    check(text)?;
    let name = shown_name(text);
    // Names in other scripts lose their letters in the file name, so a number made from the name tells them apart.
    let number = name.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | ' ') { c } else { '_' }).take(40).collect();
    let path = kept_dir().join(format!("{} {number:08x}.json", clean.trim()));
    let tmp = path.with_extension("tmp");
    std::fs::create_dir_all(kept_dir()).and_then(|_| std::fs::write(&tmp, text)).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| format!("The layout could not be kept: {e}"))
}

/// The layouts kept, by name. The first time, the one layout older versions had is taken in.
pub fn kept() -> Vec<Kept> {
    if !kept_dir().is_dir() { if let Ok(t) = std::fs::read_to_string(layout_path()) { let _ = keep(&t); } }
    let Ok(files) = std::fs::read_dir(kept_dir()) else { return vec![] };
    let mut v: Vec<Kept> = files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|path| Some(Kept { name: shown_name(&std::fs::read_to_string(&path).ok()?), path })).collect();
    v.sort_by_key(|k| k.name.to_lowercase());
    v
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

// ---- layouts with their pictures, as one .zip file ----------------------------------------------
// The zip is written "stored" (not packed): pictures and videos are packed already, and that
// needs no code beyond this. Such zips are read back; packed ones get a clear message.

/// The largest bundle read, all files together.
pub const MAX_BUNDLE: usize = 768 << 20;

fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, v) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 { c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }; }
            *v = c;
        }
        t
    });
    !data.iter().fold(!0u32, |c, &b| t[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8))
}

/// A zip file holding these files, unpacked.
pub fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut dir) = (vec![], vec![]);
    let le16 = |v: &mut Vec<u8>, n: u16| v.extend_from_slice(&n.to_le_bytes());
    let le32 = |v: &mut Vec<u8>, n: u32| v.extend_from_slice(&n.to_le_bytes());
    for (name, data) in files {
        let (crc, size, at) = (crc32(data), data.len() as u32, out.len() as u32);
        // Local header: signature, version, UTF-8 names, stored, time and date (1 Jan 2025), crc, sizes, name.
        le32(&mut out, 0x0403_4b50); le16(&mut out, 20); le16(&mut out, 0x0800); le16(&mut out, 0); le16(&mut out, 0); le16(&mut out, 0x5A21);
        le32(&mut out, crc); le32(&mut out, size); le32(&mut out, size); le16(&mut out, name.len() as u16); le16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        le32(&mut dir, 0x0201_4b50); le16(&mut dir, 20); le16(&mut dir, 20); le16(&mut dir, 0x0800); le16(&mut dir, 0); le16(&mut dir, 0); le16(&mut dir, 0x5A21);
        le32(&mut dir, crc); le32(&mut dir, size); le32(&mut dir, size); le16(&mut dir, name.len() as u16);
        le16(&mut dir, 0); le16(&mut dir, 0); le16(&mut dir, 0); le16(&mut dir, 0); le32(&mut dir, 0); le32(&mut dir, at);
        dir.extend_from_slice(name.as_bytes());
    }
    let (start, len) = (out.len() as u32, dir.len() as u32);
    out.extend_from_slice(&dir);
    le32(&mut out, 0x0605_4b50); le16(&mut out, 0); le16(&mut out, 0);
    le16(&mut out, files.len() as u16); le16(&mut out, files.len() as u16); le32(&mut out, len); le32(&mut out, start); le16(&mut out, 0);
    out
}

/// The files in a zip made by `zip` or another program that stores files unpacked.
pub fn unzip(z: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let bad = || "That file is not a layout bundle.".to_string();
    let u16at = |i: usize| z.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or_else(bad);
    let u32at = |i: usize| z.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(bad);
    if z.len() < 22 { return Err(bad()); }
    let end = (z.len().saturating_sub(22 + 65535)..=z.len() - 22).rev().find(|&i| z[i..i + 4] == [0x50, 0x4b, 5, 6]).ok_or_else(bad)?;
    let (count, mut at) = (u16at(end + 10)?, u32at(end + 16)?);
    let (mut files, mut total) = (vec![], 0usize);
    for _ in 0..count {
        if u32at(at)? != 0x0201_4b50 { return Err(bad()); }
        let (method, crc, size, nlen, xlen, clen, local) = (u16at(at + 10)?, u32at(at + 16)?, u32at(at + 24)?, u16at(at + 28)?, u16at(at + 30)?, u16at(at + 32)?, u32at(at + 42)?);
        let name = String::from_utf8_lossy(z.get(at + 46..at + 46 + nlen).ok_or_else(bad)?).replace('\\', "/");
        at += 46 + nlen + xlen + clen;
        if name.ends_with('/') { continue; }
        if method != 0 { return Err("This zip is packed. Use Export ▸ Layout With Its Pictures in Kraken Control to make one it can open.".into()); }
        total += size;
        if total > MAX_BUNDLE { return Err("The bundle is too big.".into()); }
        if u32at(local)? != 0x0403_4b50 { return Err(bad()); }
        let data_at = local + 30 + u16at(local + 26)? + u16at(local + 28)?;
        let data = z.get(data_at..data_at + size).ok_or_else(bad)?;
        if crc32(data) as usize != crc { return Err("The bundle is damaged.".into()); }
        files.push((name, data.to_vec()));
    }
    Ok(files)
}

/// The pictures a layout uses, such as "media/cat.gif", each once.
pub fn media_refs(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for (i, _) in text.match_indices("\"media/") {
        let rest = &text[i + 1..];
        let Some(end) = rest.find('"') else { continue };
        let r = &rest[..end];
        let name = &r[6..];
        let ok = (1..=120).contains(&name.len()) && !name.contains("..") && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' '));
        if ok && !out.iter().any(|o| o == r) { out.push(r.to_string()); }
    }
    out
}

/// The layout and the pictures it uses, as a zip file.
pub fn bundle(text: &str) -> Result<Vec<u8>, String> {
    check(text)?;
    let mut files = vec![("layout.json".to_string(), text.as_bytes().to_vec())];
    let mut total = text.len();
    for r in media_refs(text) {
        let Ok(data) = std::fs::read(dir().join(&r)) else { continue };
        total += data.len();
        if total > MAX_BUNDLE { return Err("The pictures are too big to bundle together.".into()); }
        files.push((r, data));
    }
    Ok(zip(&files))
}

/// Takes in a bundle: its pictures go into the designer's folder (renamed if a different one has
/// the name already) and the layout's text, pointing at them, is returned.
pub fn unbundle(z: &[u8]) -> Result<String, String> {
    let files = unzip(z)?;
    let (_, layout) = files.iter().find(|(n, _)| n == "layout.json" || n.ends_with("/layout.json")).ok_or("The bundle has no layout.json in it.")?;
    let mut text = String::from_utf8(layout.clone()).map_err(|_| "The bundle's layout is not text.".to_string())?.trim_start_matches('\u{feff}').to_string();
    check(&text)?;
    for r in media_refs(&text) {
        let Some((_, data)) = files.iter().find(|(n, _)| *n == r || n.ends_with(&format!("/{r}"))) else { continue };
        let now = place_media(&r[6..], data)?;
        if now != r { text = text.replace(&format!("\"{r}\""), &format!("\"{now}\"")); }
    }
    Ok(text)
}

/// Puts a picture in the designer's folder under this name, or the next free one, unless the same
/// picture is there already. Returns its name for the page.
fn place_media(name: &str, data: &[u8]) -> Result<String, String> {
    let media = prepare().map_err(|e| e.to_string())?.join("media");
    let name = media_name(Path::new(name));
    let (stem, ext) = name.rsplit_once('.').map_or((name.as_str(), ""), |(a, b)| (a, b));
    for n in 0..1000 {
        let candidate = if n == 0 { name.clone() } else if ext.is_empty() { format!("{stem} {n}") } else { format!("{stem} {n}.{ext}") };
        let to = media.join(&candidate);
        match std::fs::read(&to) {
            Ok(old) if old == data => return Ok(format!("media/{candidate}")),
            Ok(_) => continue,
            Err(_) => { std::fs::write(&to, data).map_err(|e| format!("A picture could not be saved: {e}"))?; return Ok(format!("media/{candidate}")); }
        }
    }
    Err("Too many files of that name.".into())
}

/// The layout's name, from its text, for a file name. Empty if it has none.
pub fn name_of(text: &str) -> String {
    let Some(i) = text.find("\"name\"") else { return String::new() };
    let rest = text[i + 6..].trim_start().strip_prefix(':').unwrap_or("").trim_start();
    let Some(rest) = rest.strip_prefix('"') else { return String::new() };
    rest.split('"').next().unwrap_or("").chars().filter(|c| !c.is_control() && *c != '\\').take(60).collect()
}
