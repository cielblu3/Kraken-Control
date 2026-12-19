//! Fonts: found by name among the computer's fonts (and the ones that come with the app), turned
//! into outlines and laid out on a line. Letters a font lacks come from other fonts.

use std::collections::HashMap;
use std::sync::Arc;
use tiny_skia::{Path, PathBuilder, Transform};
use ttf_parser::{Face, GlyphId, Tag};

type Data = Arc<dyn AsRef<[u8]> + Send + Sync>;

/// A font picked for a name, weight and slant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    slot: usize,
    /// Settings of a variable font's weight and width axes, when it has them.
    wght: Option<f32>,
    wdth: Option<f32>,
    pub synth_bold: bool,
    pub synth_italic: bool,
}

struct Slot { id: fontdb::ID, data: Data, index: u32, upem: f32, ascent: f32, descent: f32, wght_axis: Option<(f32, f32)>, wdth_axis: Option<(f32, f32)> }

#[derive(Clone)]
struct Glyph { advance: f32, path: Option<Path> }

/// One letter placed on a line: the font, the glyph, and where it starts.
#[derive(Clone, Copy, Debug)]
pub struct Placed { pub pick: Pick, pub glyph: u16, pub x: f32 }

/// A line of text laid out at a size, in pixels.
#[derive(Clone, Debug, Default)]
pub struct Shaped { pub glyphs: Vec<Placed>, pub width: f32, pub size: f32 }

pub struct Fonts {
    db: fontdb::Database,
    slots: Vec<Slot>,
    by_id: HashMap<fontdb::ID, usize>,
    picks: HashMap<(String, u16, bool), Pick>,
    glyphs: HashMap<(usize, u16, u16, u16), Glyph>,
    fallbacks: Option<Vec<Pick>>,
}

/// Fonts tried, in order, for letters the chosen font lacks.
const FALLBACKS: [&str; 16] = ["Segoe UI", "Segoe UI Symbol", "Yu Gothic UI", "Microsoft YaHei UI", "Malgun Gothic", "Nirmala UI", "Leelawadee UI",
    "Ebrima", "Gadugi", "Segoe UI Historic", "Segoe UI Emoji", "DejaVu Sans", "Noto Sans", "Noto Sans CJK JP", "Liberation Sans", "Arial"];

/// Weights and widths that end some font names, such as "Segoe UI Semibold" or "Bahnschrift Condensed".
const WEIGHT_WORDS: [(&str, f32); 17] = [("thin", 100.0), ("hairline", 100.0), ("extralight", 200.0), ("ultralight", 200.0), ("light", 300.0), ("semilight", 350.0),
    ("regular", 400.0), ("normal", 400.0), ("book", 400.0), ("medium", 500.0), ("semibold", 600.0), ("demibold", 600.0), ("bold", 700.0),
    ("extrabold", 800.0), ("ultrabold", 800.0), ("black", 900.0), ("heavy", 900.0)];
const WIDTH_WORDS: [(&str, f32); 8] = [("condensed", 75.0), ("cond", 75.0), ("narrow", 75.0), ("semicondensed", 87.5), ("semiconden", 87.5), ("semicond", 87.5),
    ("extracondensed", 62.5), ("expanded", 125.0)];

impl Default for Fonts { fn default() -> Self { Self::new() } }

impl Fonts {
    /// An empty set; add fonts with `load_system` and `load_file`.
    pub fn new() -> Fonts {
        Fonts { db: fontdb::Database::new(), slots: vec![], by_id: HashMap::new(), picks: HashMap::new(), glyphs: HashMap::new(), fallbacks: None }
    }

    /// The computer's own fonts.
    pub fn load_system(&mut self) { self.db.load_system_fonts(); self.changed(); }
    pub fn load_file(&mut self, path: &std::path::Path) { let _ = self.db.load_font_file(path); self.changed(); }
    pub fn load_data(&mut self, data: Vec<u8>) { self.db.load_font_data(data); self.changed(); }
    fn changed(&mut self) { self.picks.clear(); self.fallbacks = None; }

    /// The font a pick ended up with, for the log: its name and file.
    pub fn describe(&self, p: &Pick) -> String {
        let Some(s) = self.slots.get(p.slot) else { return "no font at all".into() };
        let Some(f) = self.db.face(s.id) else { return "?".into() };
        let file = match &f.source { fontdb::Source::File(p) | fontdb::Source::SharedFile(p, _) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), _ => "memory".into() };
        format!("{} {} ({file}){}{}{}", f.families.first().map_or("?", |n| n.0.as_str()), p.wght.map_or(f.weight.0 as f32, |w| w), if p.synth_bold { ", made bolder" } else { "" }, if p.synth_italic { ", slanted" } else { "" },
            p.wdth.map_or(String::new(), |w| format!(", width {w}")))
    }

    /// How many font faces were found.
    pub fn count(&self) -> usize { self.db.len() }

    /// The names of the font families there are, sorted.
    pub fn families(&self) -> Vec<String> {
        let mut v: Vec<String> = self.db.faces().filter_map(|f| f.families.first().map(|n| n.0.clone())).collect();
        v.sort_by_key(|s| s.to_lowercase());
        v.dedup();
        v
    }

    fn slot(&mut self, id: fontdb::ID) -> Option<usize> {
        if let Some(&s) = self.by_id.get(&id) { return Some(s); }
        // Safety: font files are mapped; they are not expected to change while the app runs.
        let (data, index) = unsafe { self.db.make_shared_face_data(id)? };
        let face = Face::parse((*data).as_ref(), index).ok()?;
        let axis = |tag: &[u8; 4]| face.variation_axes().into_iter().find(|a| a.tag == Tag::from_bytes(tag)).map(|a| (a.min_value, a.max_value));
        let (wght_axis, wdth_axis) = (axis(b"wght"), axis(b"wdth"));
        let upem = face.units_per_em() as f32;
        // Browsers on Windows space lines by the font's Windows metrics when it has them.
        let (ascent, descent) = match face.tables().os2 {
            Some(os2) if os2.windows_ascender() > 0 => (os2.windows_ascender() as f32, os2.windows_descender().unsigned_abs() as f32),
            _ => (face.ascender() as f32, (face.descender() as f32).abs()),
        };
        drop(face);
        self.slots.push(Slot { id, data, index, upem, ascent, descent, wght_axis, wdth_axis });
        self.by_id.insert(id, self.slots.len() - 1);
        Some(self.slots.len() - 1)
    }

    fn query(&mut self, family: &str, weight: f32, width: f32, italic: bool) -> Option<Pick> {
        let stretch = match width { w if w <= 62.5 => fontdb::Stretch::ExtraCondensed, w if w <= 75.0 => fontdb::Stretch::Condensed, w if w < 100.0 => fontdb::Stretch::SemiCondensed,
            w if w > 100.0 => fontdb::Stretch::Expanded, _ => fontdb::Stretch::Normal };
        let q = fontdb::Query { families: &[fontdb::Family::Name(family)], weight: fontdb::Weight(weight.round() as u16), stretch, style: if italic { fontdb::Style::Italic } else { fontdb::Style::Normal } };
        let id = self.db.query(&q)?;
        let info = self.db.face(id)?;
        let (face_weight, face_italic) = (info.weight.0 as f32, info.style != fontdb::Style::Normal);
        let slot = self.slot(id)?;
        let s = &self.slots[slot];
        let wght = s.wght_axis.map(|(lo, hi)| weight.clamp(lo, hi));
        let wdth = s.wdth_axis.filter(|_| width != 100.0).map(|(lo, hi)| width.clamp(lo, hi));
        Some(Pick { slot, wght, wdth, synth_bold: wght.is_none() && weight >= 600.0 && face_weight <= 500.0, synth_italic: italic && !face_italic })
    }

    /// The font for a family name as the designer gives it, a weight, and italic or not.
    pub fn pick(&mut self, family: &str, weight: f32, italic: bool) -> Pick {
        let key = (family.to_string(), weight as u16, italic);
        if let Some(p) = self.picks.get(&key) { return *p; }
        let p = self.find(family, weight, italic);
        self.picks.insert(key, p);
        p
    }

    fn find(&mut self, family: &str, weight: f32, italic: bool) -> Pick {
        if let Some(p) = self.query(family, weight, 100.0, italic) { return p; }
        // "Segoe UI Semibold" is Segoe UI at 600; the weight in a name wins over the one asked for.
        let mut words: Vec<&str> = family.split_whitespace().collect();
        let (mut w, mut wd, mut it) = (None, None, italic);
        while words.len() > 1 {
            let last = words[words.len() - 1].to_lowercase();
            if let Some(&(_, v)) = WEIGHT_WORDS.iter().find(|(k, _)| *k == last) { w = w.or(Some(v)); }
            else if let Some(&(_, v)) = WIDTH_WORDS.iter().find(|(k, _)| *k == last) { wd = wd.or(Some(v)); }
            else if last == "italic" || last == "oblique" { it = true; }
            else { break; }
            words.pop();
            let base = words.join(" ");
            if let Some(p) = self.query(&base, w.unwrap_or(weight), wd.unwrap_or(100.0), it) { return p; }
        }
        for f in ["Segoe UI", "Arial", "DejaVu Sans", "Noto Sans", "Liberation Sans"] {
            if let Some(p) = self.query(f, weight, 100.0, italic) { return p; }
        }
        let any = self.db.faces().next().map(|f| f.id);
        let slot = any.and_then(|id| self.slot(id));
        Pick { slot: slot.unwrap_or(usize::MAX), wght: None, wdth: None, synth_bold: weight >= 600.0, synth_italic: italic }
    }

    fn fallbacks(&mut self, weight: f32, italic: bool) -> Vec<Pick> {
        if self.fallbacks.is_none() {
            let v = FALLBACKS.iter().filter_map(|f| self.query(f, 400.0, 100.0, false)).collect();
            self.fallbacks = Some(v);
        }
        let mut v = self.fallbacks.clone().unwrap_or_default();
        for p in &mut v {
            let s = &self.slots[p.slot];
            p.wght = s.wght_axis.map(|(lo, hi)| weight.clamp(lo, hi));
            p.synth_bold = p.wght.is_none() && weight >= 600.0;
            p.synth_italic = italic;
        }
        v
    }

    /// Runs `f` with the font's face, its variations set.
    fn with_face<R>(&self, p: &Pick, f: impl FnOnce(&Face) -> R) -> Option<R> {
        let s = self.slots.get(p.slot)?;
        let mut face = Face::parse((*s.data).as_ref(), s.index).ok()?;
        if let Some(w) = p.wght { face.set_variation(Tag::from_bytes(b"wght"), w); }
        if let Some(w) = p.wdth { face.set_variation(Tag::from_bytes(b"wdth"), w); }
        Some(f(&face))
    }

    /// The font's ascent and descent, as fractions of its size.
    pub fn metrics(&self, p: &Pick) -> (f32, f32) {
        self.slots.get(p.slot).map_or((0.9, 0.22), |s| (s.ascent / s.upem, s.descent / s.upem))
    }

    fn glyph(&mut self, p: &Pick, gid: u16) -> Glyph {
        let key = (p.slot, gid, p.wght.map_or(0, |w| w as u16), p.wdth.map_or(0, |w| (w * 10.0) as u16));
        if let Some(g) = self.glyphs.get(&key) { return g.clone(); }
        let g = self.with_face(p, |face| {
            let advance = face.glyph_hor_advance(GlyphId(gid)).unwrap_or(0) as f32;
            let mut b = Outline(PathBuilder::new());
            face.outline_glyph(GlyphId(gid), &mut b);
            Glyph { advance, path: b.0.finish() }
        }).unwrap_or(Glyph { advance: 0.0, path: None });
        if self.glyphs.len() > 20000 { self.glyphs.clear(); }
        self.glyphs.insert(key, g.clone());
        g
    }

    /// Lays out one line of text at `size` pixels, with `spacing` pixels after every letter, as browsers do.
    pub fn shape(&mut self, text: &str, pick: Pick, size: f32, spacing: f32) -> Shaped {
        let mut out = Shaped { glyphs: vec![], width: 0.0, size };
        let mut fallbacks: Option<Vec<Pick>> = None;
        let mut prev: Option<(Pick, u16)> = None;
        let mut x = 0.0;
        for c in text.chars() {
            if c == '\n' || c == '\r' { continue; }
            let mut found = self.with_face(&pick, |f| f.glyph_index(c).map(|g| g.0)).flatten().map(|g| (pick, g));
            // A font that lists a letter but has no outline for it (bitmap or colour-only fonts) counts as lacking it.
            if let Some((p, g)) = found { if !c.is_whitespace() && self.glyph(&p, g).path.is_none() { found = None; } }
            if found.is_none() && !c.is_whitespace() && !c.is_control() {
                let fb = fallbacks.get_or_insert_with(|| self.fallbacks(pick.wght.unwrap_or(if pick.synth_bold { 700.0 } else { 400.0 }), pick.synth_italic));
                found = fb.iter().find_map(|p| self.with_face(p, |f| f.glyph_index(c).map(|g| (*p, g.0))).flatten());
            }
            let (p, gid) = found.unwrap_or((pick, 0));
            let Some(s) = self.slots.get(p.slot) else { continue };
            let k = size / s.upem;
            // Kerning between letters of the same font.
            if let Some((pp, pg)) = prev {
                if pp.slot == p.slot {
                    let kern = self.with_face(&p, |f| f.tables().kern.and_then(|t| t.subtables.into_iter().filter(|s| s.horizontal && !s.variable)
                        .find_map(|s| s.glyphs_kerning(GlyphId(pg), GlyphId(gid))))).flatten();
                    if let Some(kv) = kern { x += kv as f32 * k; }
                }
            }
            let g = self.glyph(&p, gid);
            out.glyphs.push(Placed { pick: p, glyph: gid, x });
            x += g.advance * k + spacing;
            prev = Some((p, gid));
        }
        out.width = x.max(0.0);
        out
    }

    /// The outline of a shaped line, starting at `x` with its baseline at `y`.
    pub fn outline(&mut self, s: &Shaped, x: f32, y: f32) -> Option<Path> {
        let mut pb = PathBuilder::new();
        for g in &s.glyphs {
            let Some(slot) = self.slots.get(g.pick.slot) else { continue };
            let k = s.size / slot.upem;
            let glyph = self.glyph(&g.pick, g.glyph);
            let Some(path) = glyph.path else { continue };
            // Font units have y going up; a slanted letter leans right as it rises.
            let lean = if g.pick.synth_italic { 0.2 * k } else { 0.0 };
            let t = Transform::from_row(k, 0.0, lean, -k, x + g.x, y);
            if let Some(p) = path.transform(t) { pb.push_path(&p); }
        }
        pb.finish()
    }

    /// Whether any letter of the line is drawn bolder than its font.
    pub fn synth_bold(s: &Shaped) -> bool { s.glyphs.iter().any(|g| g.pick.synth_bold) }
}

struct Outline(PathBuilder);
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) { self.0.move_to(x, y); }
    fn line_to(&mut self, x: f32, y: f32) { self.0.line_to(x, y); }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) { self.0.quad_to(x1, y1, x, y); }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) { self.0.cubic_to(x1, y1, x2, y2, x, y); }
    fn close(&mut self) { self.0.close(); }
}
