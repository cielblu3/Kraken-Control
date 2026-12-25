//! Small pictures for the Screen page's gallery. Each is made once and kept in a file of a few
//! kilobytes, so opening the window does not read whole GIFs again.

use crate::{Msg, Tell};
use halcyon::area::Area;
use halcyon::media::MediaFile;
use halcyon::paint::small_colors;
use halcyon::util::folder;
use std::path::{Path, PathBuf};

/// Across a tile's picture, in window units.
pub const SIZE: f32 = 82.0;

pub fn page_key(url: &str) -> String { format!("page:{url}") }
pub fn layout_key(name: &str) -> String { format!("layout:{name}") }

fn dir() -> PathBuf { folder().join("Thumbnails") }

/// The file for a thumbnail. One for a picture also goes by when the picture was last changed.
fn file(key: &str, px: usize) -> PathBuf {
    let changed = std::fs::metadata(key).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let number = format!("{}|{changed}", key.to_lowercase()).bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    dir().join(format!("{number:016x}-{px}.bin"))
}

fn load(key: &str, px: usize) -> Option<Vec<u16>> {
    let b = std::fs::read(file(key, px)).ok().filter(|b| b.len() == px * px * 2)?;
    Some(b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect())
}

/// Makes a thumbnail, keeps it and hands it to the window.
pub fn make(m: &MediaFile, key: &str, px: usize, tell: &Tell) {
    if px == 0 { return; }
    let mut out = vec![];
    // A video often starts black.
    let frame = if m.frames() > 1 && halcyon::video::is_video(Path::new(key)) { m.frames() / 5 } else { 0 };
    m.render(frame, px, Area::FILLED, 0, &mut out);
    let small = small_colors(&out, px);
    let bytes: Vec<u8> = small.iter().flat_map(|v| v.to_le_bytes()).collect();
    let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(file(key, px), bytes));
    tell.send(Msg::Thumb(key.to_string(), small));
}

/// Finds or makes the thumbnails of everything in the gallery, on a thread of its own, and removes those of nothing in it.
/// Videos get theirs when they are shown, as reading one takes long.
pub fn fill(pictures: Vec<String>, others: Vec<String>, px: usize, tell: Tell) {
    let _ = std::thread::Builder::new().name("Thumbnails".into()).spawn(move || {
        let mut gone = vec![];
        let mut keep = vec![];
        for key in &others {
            keep.push(file(key, px));
            if let Some(t) = load(key, px) { tell.send(Msg::Thumb(key.clone(), t)); }
        }
        for key in &pictures {
            if !Path::new(key).is_file() { gone.push(key.clone()); continue; }
            keep.push(file(key, px));
            if let Some(t) = load(key, px) { tell.send(Msg::Thumb(key.clone(), t)); continue; }
            if halcyon::video::is_video(Path::new(key)) { continue; }
            if let Ok(m) = MediaFile::open(Path::new(key)) { make(&m, key, px, &tell); }
        }
        if !gone.is_empty() { tell.send(Msg::Gone(gone)); }
        for f in std::fs::read_dir(dir()).into_iter().flatten().flatten() { if !keep.contains(&f.path()) { let _ = std::fs::remove_file(f.path()); } }
    });
}
