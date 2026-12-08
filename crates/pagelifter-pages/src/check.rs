//! Checks on a finished page, so a bad shot is caught while the book is
//! still open: glare, a blank page, blurred text.
//!
//! ⚑ Measured 2026-12-05 on the real ScanMax pages and blurred copies:
//! - Glare: the LED's reflection on glossy paper is a tall neutral veil
//!   lifting dark content. Found on all four glossy magazine pages
//!   (2–6 % of the page); none on the plain pages, once bands hugging the
//!   left/right edge (mat left in the cut) are ignored.
//! - Sharpness (edge steepness / ink contrast in word boxes): 0.40–0.42 on
//!   every real page; 0.30 / 0.17 / 0.10 after a σ 1.5 / 3 / 5 px blur.
//!   OCR confidence hardly moves until σ 5 (0.99 → 0.97 at σ 3), so it
//!   is no blur test.

use image::{GrayImage, RgbImage};

/// Below this, text is called blurred.
pub const SOFT: f32 = 0.25;
/// A glare band covering this share of the page is reported.
pub const GLARE: f32 = 0.01;

/// Share of the page covered by glare bands (0 = none).
pub fn glare(page: &RgbImage) -> f32 {
    let (w, h, m) = glare_bands(page);
    m.iter().filter(|&&x| x == 1).count() as f32 / (w * h).max(1) as f32
}

/// The glare bands, as a 0/1 mask at quarter size (width, height, mask).
pub fn glare_bands(page: &RgbImage) -> (usize, usize, Vec<u8>) {
    // Steps 1–3 of the glare study's band detector, at quarter size.
    let (w, h) = (
        (page.width() / 4).max(1) as usize,
        (page.height() / 4).max(1) as usize,
    );
    if w < 40 || h < 40 {
        return (w, h, vec![0; w * h]);
    }
    let sm = image::imageops::resize(
        page,
        w as u32,
        h as u32,
        image::imageops::FilterType::Triangle,
    );
    let plane = |c: usize| -> Vec<f32> { sm.pixels().map(|p| p[c] as f32).collect() };
    let chans: Vec<Vec<f32>> = (0..3).map(plane).collect();
    // Dark channel per colour, and its horizontal opening (the dark
    // level of the surroundings, 81 px wide).
    let dc: Vec<Vec<f32>> = chans.iter().map(|c| filter(c, w, h, 4, 4, false)).collect();
    let base: Vec<Vec<f32>> = dc
        .iter()
        .map(|c| filter(&filter(c, w, h, 40, 0, false), w, h, 40, 0, true))
        .collect();
    let maxc: Vec<f32> = (0..w * h)
        .map(|i| chans.iter().map(|c| c[i]).fold(0.0, f32::max))
        .collect();
    let bright = filter(&maxc, w, h, 4, 4, true);
    let darkest: Vec<f32> = (0..w * h)
        .map(|i| (0..3).map(|c| dc[c][i]).fold(f32::MAX, f32::min))
        .collect();
    let mut v = vec![0f32; w * h];
    for i in 0..w * h {
        let lift = [0, 1, 2].map(|c| (dc[c][i] - base[c][i]).max(0.0));
        let lo = lift.iter().copied().fold(f32::MAX, f32::min);
        let hi = lift.iter().copied().fold(0.0, f32::max);
        let neutral = lo / (hi + 1e-3);
        let surround = (0..3).map(|c| base[c][i]).fold(0.0, f32::max);
        let contrast = bright[i] - darkest[i];
        if surround < 110.0 && neutral > 0.65 && contrast > 40.0 {
            v[i] = (lo - 6.0).max(0.0);
        }
    }
    let v = median(&v, w, h, 10, 1);
    // Tall bands of lifted veil.
    let m: Vec<f32> = v.iter().map(|&x| (x > 12.0) as u8 as f32).collect();
    let m = filter(&filter(&m, w, h, 2, 15, true), w, h, 2, 15, false);
    let m: Vec<u8> = m.iter().map(|&x| (x > 0.5) as u8).collect();
    let (lab, sizes) = crate::supports::components(&m, w, h);
    let mut bbox = vec![(usize::MAX, usize::MAX, 0usize, 0usize, 0usize); sizes.len()];
    for (i, &l) in lab.iter().enumerate() {
        if l > 0 {
            let b = &mut bbox[l as usize];
            let (x, y) = (i % w, i / w);
            *b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y), b.4 + x);
        }
    }
    let mut keep = vec![false; sizes.len()];
    for (l, &(x0, y0, x1, y1, xs)) in bbox.iter().enumerate().skip(1) {
        let (bw, bh, a) = (x1 + 1 - x0, y1 + 1 - y0, sizes[l]);
        let cx = xs as f32 / a as f32 / w as f32;
        // A veil lifts dark content: it stays well below paper white, and
        // beside it the page is darker. (A printed grey scale bar next to
        // mat left in the cut is paper-bright: 103–139 vs 66–88 for the
        // real bands. Fitted on 8 real pages only — widen the set.)
        let mean = |xa: usize, xb: usize| {
            let (mut t, mut n) = (0.0, 0usize);
            for y in y0..=y1 {
                for x in xa..xb.min(w) {
                    t += darkest[y * w + x];
                    n += 1;
                }
            }
            if n == 0 { f32::MAX } else { t / n as f32 }
        };
        let inside = mean(x0, x1 + 1);
        let veiled = inside < 100.0
            && (mean(x0.saturating_sub(bw), x0) < inside - 6.0
                || mean(x1 + 1, x1 + 1 + bw) < inside - 6.0);
        if bh as f32 >= 0.15 * h as f32
            && a as f32 >= 0.005 * (w * h) as f32
            && bh as f32 >= 1.5 * bw as f32
            && (0.06..=0.94).contains(&cx)
            && veiled
        {
            keep[l] = true;
        }
    }
    (w, h, lab.iter().map(|&l| keep[l as usize] as u8).collect())
}

/// True when the page has next to no ink: under 0.2 % of it is markedly
/// darker than the paper around it (a 3 % margin is ignored: mat left in
/// the cut).
pub fn blank(page: &RgbImage) -> bool {
    ink_share(page) < 0.002
}

fn ink_share(page: &RgbImage) -> f32 {
    let (w, h) = (
        (page.width() / 4).max(1) as usize,
        (page.height() / 4).max(1) as usize,
    );
    let g: GrayImage = image::imageops::resize(
        &image::imageops::grayscale(page),
        w as u32,
        h as u32,
        image::imageops::FilterType::Triangle,
    );
    let g: Vec<f32> = g.pixels().map(|p| p[0] as f32).collect();
    let paper = filter(&g, w, h, 7, 7, true);
    let (mx, my) = (w * 3 / 100, h * 3 / 100);
    let (mut ink, mut n) = (0usize, 0usize);
    for y in my..h - my {
        for x in mx..w - mx {
            let i = y * w + x;
            n += 1;
            ink += (paper[i] - g[i] > 40.0) as usize;
        }
    }
    ink as f32 / n.max(1) as f32
}

/// Sharpness of the text: in each word box (x0, y0, x1, y1) the steepest
/// edges (98th percentile of the gradient) over the ink contrast; the
/// median over the words. None when there are no usable words.
pub fn sharpness(page: &RgbImage, words: &[[u32; 4]]) -> Option<f32> {
    let g = image::imageops::grayscale(page);
    let (w, h) = g.dimensions();
    let at = |x: u32, y: u32| g.get_pixel(x.min(w - 1), y.min(h - 1))[0] as f32;
    let mut vals = Vec::new();
    for &[x0, y0, x1, y1] in words {
        let (x1, y1) = (x1.min(w), y1.min(h));
        if x1 < x0 + 8 || y1 < y0 + 8 {
            continue;
        }
        let mut grey = Vec::with_capacity(((x1 - x0) * (y1 - y0)) as usize);
        let mut grad = Vec::with_capacity(grey.capacity());
        for y in y0..y1 {
            for x in x0..x1 {
                grey.push(at(x, y));
                let (xl, xr) = (x.saturating_sub(1), x + 1);
                let (yu, yd) = (y.saturating_sub(1), y + 1);
                // Sobel, normalised to grey levels per pixel.
                let gx = (at(xr, yu) + 2.0 * at(xr, y) + at(xr, yd)
                    - at(xl, yu)
                    - 2.0 * at(xl, y)
                    - at(xl, yd))
                    / 8.0;
                let gy = (at(xl, yd) + 2.0 * at(x, yd) + at(xr, yd)
                    - at(xl, yu)
                    - 2.0 * at(x, yu)
                    - at(xr, yu))
                    / 8.0;
                grad.push(gx.hypot(gy));
            }
        }
        let pct = |v: &mut Vec<f32>, q: f32| {
            let k = ((v.len() - 1) as f32 * q) as usize;
            *v.select_nth_unstable_by(k, f32::total_cmp).1
        };
        let contrast = pct(&mut grey, 0.95) - pct(&mut grey, 0.05);
        if contrast < 40.0 {
            continue;
        }
        vals.push(pct(&mut grad, 0.98) / contrast);
    }
    if vals.is_empty() {
        return None;
    }
    let k = vals.len() / 2;
    Some(*vals.select_nth_unstable_by(k, f32::total_cmp).1)
}

/// Min (or max) over a (2rx+1)×(2ry+1) box; the window is clipped at the
/// border, so outside never counts.
pub(crate) fn filter(v: &[f32], w: usize, h: usize, rx: usize, ry: usize, max: bool) -> Vec<f32> {
    let pass = |line: &[f32], r: usize| -> Vec<f32> {
        if r == 0 {
            return line.to_vec();
        }
        let n = line.len();
        let better = |a: f32, b: f32| if max { a >= b } else { a <= b };
        let mut out = vec![0f32; n];
        let mut q: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
        let mut next = 0;
        for (i, o) in out.iter_mut().enumerate() {
            let hi = (i + r).min(n - 1);
            while next <= hi {
                while q.back().is_some_and(|&b| better(line[next], line[b])) {
                    q.pop_back();
                }
                q.push_back(next);
                next += 1;
            }
            while q.front().is_some_and(|&f| f + r < i) {
                q.pop_front();
            }
            *o = line[q[0]];
        }
        out
    };
    let mut a = vec![0f32; w * h];
    for y in 0..h {
        a[y * w..(y + 1) * w].copy_from_slice(&pass(&v[y * w..(y + 1) * w], rx));
    }
    if ry == 0 {
        return a;
    }
    let mut col = vec![0f32; h];
    for x in 0..w {
        for y in 0..h {
            col[y] = a[y * w + x];
        }
        for (y, val) in pass(&col, ry).into_iter().enumerate() {
            a[y * w + x] = val;
        }
    }
    a
}

/// Median over a (2rx+1)×(2ry+1) box, clipped at the border.
fn median(v: &[f32], w: usize, h: usize, ry: usize, rx: usize) -> Vec<f32> {
    let mut out = vec![0f32; w * h];
    let mut win = Vec::with_capacity((2 * rx + 1) * (2 * ry + 1));
    for y in 0..h {
        for x in 0..w {
            win.clear();
            for yy in y.saturating_sub(ry)..(y + ry + 1).min(h) {
                win.extend_from_slice(
                    &v[yy * w + x.saturating_sub(rx)..yy * w + (x + rx + 1).min(w)],
                );
            }
            let k = win.len() / 2;
            out[y * w + x] = *win.select_nth_unstable_by(k, f32::total_cmp).1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper(w: u32, h: u32) -> RgbImage {
        RgbImage::from_pixel(w, h, image::Rgb([235, 232, 224]))
    }

    fn text(img: &mut RgbImage) -> Vec<[u32; 4]> {
        // Rows of "words": dark bars 6 px high with gaps.
        let mut words = Vec::new();
        for row in 0..20 {
            let y = 100 + row * 40;
            for k in 0..6 {
                let x = 80 + k * 110;
                for yy in y..y + 6 {
                    for xx in x..x + 80 {
                        img.put_pixel(xx, yy, image::Rgb([25, 25, 25]));
                    }
                }
                words.push([x - 6, y - 8, x + 86, y + 14]);
            }
        }
        words
    }

    #[test]
    fn an_empty_page_is_blank_and_a_printed_one_is_not() {
        let mut p = paper(800, 1100);
        assert!(blank(&p));
        text(&mut p);
        assert!(!blank(&p));
    }

    #[test]
    fn blurred_text_is_soft() {
        let mut p = paper(800, 1100);
        let words = text(&mut p);
        let sharp = sharpness(&p, &words).unwrap();
        let soft = sharpness(&image::imageops::blur(&p, 3.0), &words).unwrap();
        assert!(sharp > 0.35 && soft < SOFT, "{sharp} {soft}");
    }

    /// A dark photo with a tall, neutral bright veil down its middle (the
    /// lamp's reflection) is glare; the same photo without it is not.
    #[test]
    fn a_reflection_band_over_a_dark_picture_is_glare() {
        let mut p = paper(1200, 1600);
        for y in 100..1100 {
            for x in 100..1100 {
                let t = ((x * 7 + y * 3) % 50) as u8;
                p.put_pixel(x, y, image::Rgb([30 + t, 60 + t / 2, 40]));
            }
        }
        assert!(glare(&p) < GLARE, "{}", glare(&p));
        for y in 150..1050 {
            for x in 560..680 {
                let d = (x as f32 - 620.0).abs() / 60.0;
                let lift = (70.0 * (1.0 - d * d)).max(0.0) as u8;
                let q = p.get_pixel_mut(x, y);
                for c in q.0.iter_mut() {
                    *c = c.saturating_add(lift);
                }
            }
        }
        assert!(glare(&p) > GLARE, "{}", glare(&p));
    }
}
