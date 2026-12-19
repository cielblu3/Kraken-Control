//! Blurs and colour filters on pictures in memory, for glows, shadows and blurred backgrounds.

use tiny_skia::{IntRect, Pixmap};

/// Three box blurs that together come close to a Gaussian blur of this standard deviation.
fn boxes(sigma: f32) -> [usize; 3] {
    let n = 3.0;
    let w = ((12.0 * sigma * sigma / n) + 1.0).sqrt().floor();
    let wl = if (w as i64) % 2 == 0 { w - 1.0 } else { w };
    let wu = wl + 2.0;
    let m = ((12.0 * sigma * sigma - n * wl * wl - 4.0 * n * wl - 3.0 * n) / (-4.0 * wl - 4.0)).round();
    let r = |i: f32| (if i < m { wl } else { wu }).max(1.0) as usize / 2;
    [r(0.0), r(1.0), r(2.0)]
}

/// One pass of a box blur of radius r along rows (or down columns) of `ch` channels, edges either empty or repeated.
/// Both directions walk memory in order, which keeps them fast.
fn pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, ch: usize, r: usize, vertical: bool, repeat: bool) {
    let div = (2 * r + 1) as u64;
    // Dividing by multiplying: much faster than a division for every value.
    let mul = ((1u64 << 32) + div - 1) / div;
    let q = |a: u32| ((a as u64 * mul) >> 32) as u8;
    let ri = r as isize;
    if !vertical {
        let row_len = w * ch;
        let mut acc = vec![0u32; ch];
        for y in 0..h {
            let row = &src[y * row_len..(y + 1) * row_len];
            let out = &mut dst[y * row_len..(y + 1) * row_len];
            let get = |i: isize, c: usize| -> u32 {
                if i < 0 { if repeat { row[c] as u32 } else { 0 } } else if i as usize >= w { if repeat { row[(w - 1) * ch + c] as u32 } else { 0 } } else { row[i as usize * ch + c] as u32 }
            };
            for c in 0..ch { acc[c] = (-ri..=ri).map(|i| get(i, c)).sum(); }
            for x in 0..w {
                let xi = x as isize;
                for c in 0..ch {
                    out[x * ch + c] = q(acc[c]);
                    acc[c] = acc[c] + get(xi + ri + 1, c) - get(xi - ri, c);
                }
            }
        }
    } else {
        let row_len = w * ch;
        let row = |i: isize| -> Option<&[u8]> {
            let j = if i < 0 { if repeat { 0 } else { return None } } else if i as usize >= h { if repeat { h - 1 } else { return None } } else { i as usize };
            Some(&src[j * row_len..(j + 1) * row_len])
        };
        let mut acc = vec![0u32; row_len];
        for i in -ri..=ri { if let Some(rw) = row(i) { for (a, &v) in acc.iter_mut().zip(rw) { *a += v as u32; } } }
        for y in 0..h {
            let out = &mut dst[y * row_len..(y + 1) * row_len];
            for (o, &a) in out.iter_mut().zip(&acc) { *o = q(a); }
            let yi = y as isize;
            if let Some(add) = row(yi + ri + 1) { for (a, &v) in acc.iter_mut().zip(add) { *a += v as u32; } }
            if let Some(sub) = row(yi - ri) { for (a, &v) in acc.iter_mut().zip(sub) { *a -= v as u32; } }
        }
    }
}

/// Paints `src` over `dst` with its top left at (x, y), both premultiplied, at an opacity.
pub fn over(dst: &mut tiny_skia::Pixmap, src: &tiny_skia::Pixmap, x: i32, y: i32, opacity: f32) {
    let (dw, dh, sw, sh) = (dst.width() as i32, dst.height() as i32, src.width() as i32, src.height() as i32);
    let (x0, y0, x1, y1) = (x.max(0), y.max(0), (x + sw).min(dw), (y + sh).min(dh));
    if x1 <= x0 || y1 <= y0 { return; }
    let k = (opacity.clamp(0.0, 1.0) * 256.0) as u32;
    let s = src.data();
    let d = dst.data_mut();
    for yy in y0..y1 {
        let srow = ((yy - y) * sw + (x0 - x)) as usize * 4;
        let drow = (yy * dw + x0) as usize * 4;
        let n = (x1 - x0) as usize * 4;
        let (sp, dp) = (&s[srow..srow + n], &mut d[drow..drow + n]);
        for (sv, dv) in sp.chunks_exact(4).zip(dp.chunks_exact_mut(4)) {
            let a = if k >= 256 { sv[3] as u32 } else { (sv[3] as u32 * k) >> 8 };
            if a == 0 { continue; }
            if a == 255 { dv.copy_from_slice(sv); continue; }
            let inv = 255 - a;
            for c in 0..4 {
                let sc = if k >= 256 { sv[c] as u32 } else { (sv[c] as u32 * k) >> 8 };
                dv[c] = (sc + (dv[c] as u32 * inv + 127) / 255).min(255) as u8;
            }
        }
    }
}

fn blur(data: &mut [u8], w: usize, h: usize, ch: usize, sigma: f32, repeat: bool) {
    if sigma < 0.3 || w == 0 || h == 0 { return; }
    // A wide blur is done on a picture half the size, which looks the same and is four times faster.
    if sigma > 5.0 && w >= 4 && h >= 4 {
        let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
        let mut small = vec![0u8; hw * hh * ch];
        for y in 0..hh {
            let (ra, rb) = (2 * y, (2 * y + 1).min(h - 1));
            for x in 0..hw {
                let (xa, xb) = (2 * x, (2 * x + 1).min(w - 1));
                for c in 0..ch {
                    let sum = data[(ra * w + xa) * ch + c] as u32 + data[(ra * w + xb) * ch + c] as u32 + data[(rb * w + xa) * ch + c] as u32 + data[(rb * w + xb) * ch + c] as u32;
                    small[(y * hw + x) * ch + c] = ((sum + 2) >> 2) as u8;
                }
            }
        }
        blur(&mut small, hw, hh, ch, sigma / 2.0, repeat);
        // Back to full size, bilinear, in whole numbers.
        let xs: Vec<(usize, usize, u32)> = (0..w).map(|x| {
            let fx = ((x as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (hw - 1) as f32);
            let x0 = fx.floor() as usize;
            (x0 * ch, (x0 + 1).min(hw - 1) * ch, (fx.fract() * 256.0) as u32)
        }).collect();
        for y in 0..h {
            let fy = ((y as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (hh - 1) as f32);
            let y0 = fy.floor() as usize;
            let (r0, r1) = (&small[y0 * hw * ch..(y0 + 1) * hw * ch], &small[(y0 + 1).min(hh - 1) * hw * ch..((y0 + 1).min(hh - 1) + 1) * hw * ch]);
            let ty = (fy.fract() * 256.0) as u32;
            let out = &mut data[y * w * ch..(y + 1) * w * ch];
            for (x, &(a, b, tx)) in xs.iter().enumerate() {
                for c in 0..ch {
                    let top = r0[a + c] as u32 * (256 - tx) + r0[b + c] as u32 * tx;
                    let bot = r1[a + c] as u32 * (256 - tx) + r1[b + c] as u32 * tx;
                    out[x * ch + c] = ((top * (256 - ty) + bot * ty + 32768) >> 16) as u8;
                }
            }
        }
        return;
    }
    let mut tmp = vec![0u8; data.len()];
    for r in boxes(sigma) {
        pass(data, &mut tmp, w, h, ch, r, false, repeat);
        pass(&tmp, data, w, h, ch, r, true, repeat);
    }
}

/// Blurs a picture in place; `repeat` repeats the edge pixels outwards instead of fading to nothing.
pub fn blur_pixmap(p: &mut Pixmap, sigma: f32, repeat: bool) {
    let (w, h) = (p.width() as usize, p.height() as usize);
    blur(p.data_mut(), w, h, 4, sigma, repeat);
}

/// The picture's coverage, blurred and painted in one colour (premultiplied rgba, alpha 0..1), shifted by (dx, dy):
/// a glow or a drop shadow, as a picture of its own the same size.
pub fn shadow_of(p: &Pixmap, sigma: f32, dx: i32, dy: i32, rgba: [f32; 4]) -> Option<Pixmap> {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let mut a = vec![0u8; w * h];
    let src = p.data();
    for y in 0..h {
        let sy = y as i32 - dy;
        if sy < 0 || sy >= h as i32 { continue; }
        for x in 0..w {
            let sx = x as i32 - dx;
            if sx < 0 || sx >= w as i32 { continue; }
            a[y * w + x] = src[(sy as usize * w + sx as usize) * 4 + 3];
        }
    }
    blur(&mut a, w, h, 1, sigma, false);
    let mut out = Pixmap::new(w as u32, h as u32)?;
    let d = out.data_mut();
    let k = [rgba[0] * rgba[3], rgba[1] * rgba[3], rgba[2] * rgba[3], rgba[3]].map(|v| (v * 256.0) as u32);
    for (px, &v) in d.chunks_exact_mut(4).zip(&a) {
        if v == 0 { continue; }
        let v = v as u32;
        px[0] = ((v * k[0]) >> 8) as u8; px[1] = ((v * k[1]) >> 8) as u8; px[2] = ((v * k[2]) >> 8) as u8; px[3] = ((v * k[3]) >> 8).min(255) as u8;
    }
    Some(out)
}

/// Blurs part of a picture in place, the rest untouched.
pub fn blur_region(p: &mut Pixmap, r: IntRect, sigma: f32) {
    let Some(mut part) = p.clone_rect(r) else { return };
    blur_pixmap(&mut part, sigma, true);
    p.draw_pixmap(r.x(), r.y(), part.as_ref(), &tiny_skia::PixmapPaint { blend_mode: tiny_skia::BlendMode::Source, ..Default::default() }, tiny_skia::Transform::identity(), None);
}

/// CSS saturate() and brightness(), on premultiplied pixels.
pub fn saturate_brightness(p: &mut Pixmap, sat: f32, bright: f32) {
    if (sat - 1.0).abs() < 1e-3 && (bright - 1.0).abs() < 1e-3 { return; }
    let s = sat;
    // The matrix of the filter spec for saturate.
    let m = [
        0.213 + 0.787 * s, 0.715 - 0.715 * s, 0.072 - 0.072 * s,
        0.213 - 0.213 * s, 0.715 + 0.285 * s, 0.072 - 0.072 * s,
        0.213 - 0.213 * s, 0.715 - 0.715 * s, 0.072 + 0.928 * s,
    ];
    for px in p.data_mut().chunks_exact_mut(4) {
        let a = px[3] as f32;
        if a == 0.0 { continue; }
        let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
        let nr = (m[0] * r + m[1] * g + m[2] * b) * bright;
        let ng = (m[3] * r + m[4] * g + m[5] * b) * bright;
        let nb = (m[6] * r + m[7] * g + m[8] * b) * bright;
        px[0] = nr.clamp(0.0, a) as u8;
        px[1] = ng.clamp(0.0, a) as u8;
        px[2] = nb.clamp(0.0, a) as u8;
    }
}

#[cfg(test)]
mod bench {
    #[test]
    fn speed() {
        let mut p = tiny_skia::Pixmap::new(610, 380).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 128));
        let t = std::time::Instant::now();
        for _ in 0..10 { let _ = super::shadow_of(&p, 16.0, 0, 0, [1.0, 0.0, 1.0, 1.0]); }
        eprintln!("shadow_of {:?}", t.elapsed() / 10);
        let t = std::time::Instant::now();
        let mut a = vec![0u8; 610 * 380];
        for _ in 0..10 { super::blur(&mut a, 610, 380, 1, 4.0, false); }
        eprintln!("blur4 {:?}", t.elapsed() / 10);
        let mut q = tiny_skia::Pixmap::new(610, 380).unwrap();
        let t = std::time::Instant::now();
        for _ in 0..10 { q.draw_pixmap(0, 0, p.as_ref(), &Default::default(), tiny_skia::Transform::identity(), None); }
        eprintln!("draw_pixmap {:?}", t.elapsed() / 10);
    }
}
