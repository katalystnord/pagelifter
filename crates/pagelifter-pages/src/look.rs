//! The look of the finished pages: whiter paper, and colour / grey /
//! black and white.
//!
//! The processed colour page stays the master (text is read from it); the
//! look is made from it, so changing the look is quick and loses nothing.

use image::{DynamicImage, GrayImage, RgbImage};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Colours {
    #[default]
    Colour,
    Grey,
    BlackWhite,
}

impl Colours {
    pub const ALL: [Colours; 3] = [Colours::Colour, Colours::Grey, Colours::BlackWhite];

    pub fn label(self) -> &'static str {
        match self {
            Colours::Colour => "Colour",
            Colours::Grey => "Grey",
            Colours::BlackWhite => "Black and white",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// Even, white paper: the paper's own colour and shading divided out.
    pub whiter: bool,
    pub colours: Colours,
    /// Remove specks: tiny dark marks with no print near them.
    pub clean: bool,
    /// Clean edges: dark strips along the page's edges (mat, shadow)
    /// filled with the paper next to them.
    pub edges: bool,
    /// Brightness, contrast, saturation, sharpness.
    pub adjust: Adjust,
}

/// Picture adjustments, each 0 when unchanged: brightness, contrast and
/// saturation −100..100, sharpness 0..100.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjust {
    pub brightness: i8,
    pub contrast: i8,
    pub saturation: i8,
    pub sharpness: i8,
}

impl Adjust {
    pub fn is_none(&self) -> bool {
        *self == Adjust::default()
    }
}

/// Applies `a` to the page. `px_per_mm`: the page's scale, so sharpening
/// works at the same size on the paper at any resolution.
pub fn adjust(page: &RgbImage, a: Adjust, px_per_mm: f32) -> RgbImage {
    if a.is_none() {
        return page.clone();
    }
    let mut out = if a.sharpness > 0 {
        // Unsharp mask, radius ≈ 0.1 mm on the paper.
        let sigma = (0.1 * px_per_mm).max(0.6);
        let soft = image::imageops::blur(page, sigma);
        let k = a.sharpness as f32 / 100.0 * 1.5;
        let mut o = page.clone();
        for (p, s) in o.pixels_mut().zip(soft.pixels()) {
            for c in 0..3 {
                let v = p[c] as f32 + k * (p[c] as f32 - s[c] as f32);
                p[c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
        o
    } else {
        page.clone()
    };
    // Brightness and contrast as one table: contrast about mid-grey
    // (×0 … ×3), then brightness (±128).
    let c = a.contrast as f32 / 100.0;
    let f = if c >= 0.0 { 1.0 + 2.0 * c } else { 1.0 + c };
    let b = a.brightness as f32 / 100.0 * 128.0;
    let lut: Vec<u8> = (0..256)
        .map(|v| {
            ((v as f32 - 128.0) * f + 128.0 + b)
                .round()
                .clamp(0.0, 255.0) as u8
        })
        .collect();
    let sat = 1.0 + a.saturation as f32 / 100.0;
    for p in out.pixels_mut() {
        if a.saturation != 0 {
            let y = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            for c in 0..3 {
                p[c] = (y + (p[c] as f32 - y) * sat).round().clamp(0.0, 255.0) as u8;
            }
        }
        for c in 0..3 {
            p[c] = lut[p[c] as usize];
        }
    }
    out
}

impl Look {
    /// As shot: no change.
    pub fn is_plain(&self) -> bool {
        *self == Look::default()
    }

    /// Short and stable, for stamps.
    pub fn key(&self) -> String {
        format!(
            "{}{}{}{}{}",
            match self.colours {
                Colours::Colour => "colour",
                Colours::Grey => "grey",
                Colours::BlackWhite => "bw",
            },
            if self.whiter { "+white" } else { "" },
            if self.clean { "+clean" } else { "" },
            if self.edges { "+edges" } else { "" },
            if self.adjust.is_none() {
                String::new()
            } else {
                let a = self.adjust;
                format!(
                    "+adj{},{},{},{}",
                    a.brightness, a.contrast, a.saturation, a.sharpness
                )
            }
        )
    }
}

/// The page in this look (grey and black-and-white pages are one channel).
/// `px_per_mm`: the page's scale, for what counts as a speck.
pub fn apply(page: &RgbImage, look: Look, px_per_mm: f32) -> DynamicImage {
    let page = if look.edges {
        clean_edges(page, px_per_mm).0
    } else {
        page.clone()
    };
    let page = if look.clean {
        despeckle(&page, px_per_mm).0
    } else {
        page
    };
    let page = if look.whiter { whiten(&page) } else { page };
    let page = adjust(&page, look.adjust, px_per_mm);
    match look.colours {
        Colours::Colour => DynamicImage::ImageRgb8(page),
        Colours::Grey => DynamicImage::ImageLuma8(image::imageops::grayscale(&page)),
        Colours::BlackWhite => {
            DynamicImage::ImageLuma8(sauvola(&image::imageops::grayscale(&page)))
        }
    }
}

/// Divides out the paper: its colour (yellowed, the lamp's tint) and its
/// shading, measured from the paper between the print. Pictures and dark
/// areas are only lifted as much as the paper around them, never more.
pub fn whiten(page: &RgbImage) -> RgbImage {
    let (w, h) = page.dimensions();
    let (sw, sh) = ((w / 8).max(1) as usize, (h / 8).max(1) as usize);
    let small = image::imageops::resize(
        page,
        sw as u32,
        sh as u32,
        image::imageops::FilterType::Triangle,
    );
    // Brightest nearby (paper between lines and letters), then smoothed.
    let r = (sw.min(sh) / 40).max(3);
    let mut paper: Vec<Vec<f32>> = Vec::new();
    for c in 0..3 {
        let v: Vec<f32> = small.pixels().map(|p| p[c] as f32).collect();
        let m = crate::check::filter(&v, sw, sh, r, r, true);
        let m = box_mean(&box_mean(&m, sw, sh, r), sw, sh, r);
        // Where the brightest nearby is well below the page's paper level
        // (a picture, a dark band), take the paper around it instead, so a
        // picture is only white-balanced, never brightened.
        let mut sorted = m.clone();
        let k = sorted.len() * 3 / 4;
        let level = *sorted.select_nth_unstable_by(k, f32::total_cmp).1;
        let is_paper: Vec<f32> = m.iter().map(|&x| (x >= 0.7 * level) as u8 as f32).collect();
        let big = (sw.min(sh) / 6).max(r);
        let held: Vec<f32> = m.iter().zip(&is_paper).map(|(a, b)| a * b).collect();
        let num = box_mean(&box_mean(&held, sw, sh, big), sw, sh, big);
        let den = box_mean(&box_mean(&is_paper, sw, sh, big), sw, sh, big);
        let filled: Vec<f32> = (0..sw * sh)
            .map(|i| {
                if is_paper[i] > 0.0 {
                    m[i]
                } else if den[i] > 1e-3 {
                    num[i] / den[i]
                } else {
                    level
                }
            })
            .collect();
        let smooth = box_mean(&filled, sw, sh, r);
        paper.push(smooth.into_iter().map(|x| x.max(1.0)).collect());
    }
    let mut out = RgbImage::new(w, h);
    let (fx, fy) = (sw as f32 / w as f32, sh as f32 / h as f32);
    for (x, y, px) in out.enumerate_pixels_mut() {
        // Bilinear in the small map.
        let gx = ((x as f32 + 0.5) * fx - 0.5).clamp(0.0, (sw - 1) as f32);
        let gy = ((y as f32 + 0.5) * fy - 0.5).clamp(0.0, (sh - 1) as f32);
        let (x0, y0) = (gx as usize, gy as usize);
        let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
        let (tx, ty) = (gx - x0 as f32, gy - y0 as f32);
        let src = page.get_pixel(x, y);
        for c in 0..3 {
            let m = &paper[c];
            let a = m[y0 * sw + x0] * (1.0 - tx) + m[y0 * sw + x1] * tx;
            let b = m[y1 * sw + x0] * (1.0 - tx) + m[y1 * sw + x1] * tx;
            let bg = a * (1.0 - ty) + b * ty;
            px[c] = (src[c] as f32 * 250.0 / bg).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// Sauvola thresholding: ink black, paper white, even under uneven light.
pub fn sauvola(g: &GrayImage) -> GrayImage {
    let (w, h) = (g.width() as usize, g.height() as usize);
    let r = (w.min(h) / 90).max(7);
    // Integral images of the grey level and its square.
    let mut s1 = vec![0f64; (w + 1) * (h + 1)];
    let mut s2 = vec![0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        let (mut a, mut b) = (0f64, 0f64);
        for x in 0..w {
            let v = g.get_pixel(x as u32, y as u32)[0] as f64;
            a += v;
            b += v * v;
            s1[(y + 1) * (w + 1) + x + 1] = s1[y * (w + 1) + x + 1] + a;
            s2[(y + 1) * (w + 1) + x + 1] = s2[y * (w + 1) + x + 1] + b;
        }
    }
    let sum = |s: &[f64], x0: usize, y0: usize, x1: usize, y1: usize| {
        s[y1 * (w + 1) + x1] - s[y0 * (w + 1) + x1] - s[y1 * (w + 1) + x0] + s[y0 * (w + 1) + x0]
    };
    let mut out = GrayImage::new(w as u32, h as u32);
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(r), (y + r + 1).min(h));
        for x in 0..w {
            let (x0, x1) = (x.saturating_sub(r), (x + r + 1).min(w));
            let n = ((x1 - x0) * (y1 - y0)) as f64;
            let m = sum(&s1, x0, y0, x1, y1) / n;
            let sd = (sum(&s2, x0, y0, x1, y1) / n - m * m).max(0.0).sqrt();
            let t = m * (1.0 + 0.2 * (sd / 128.0 - 1.0));
            let v = g.get_pixel(x as u32, y as u32)[0] as f64;
            out.put_pixel(
                x as u32,
                y as u32,
                image::Luma([if v > t { 255 } else { 0 }]),
            );
        }
    }
    out
}

/// Largest speck, in mm (either side).
const SPECK_MM: f32 = 0.8;
/// No other print this close (mm): dots of å ä ö, full stops and decimal
/// points always sit by letters, and are kept.
const ALONE_MM: f32 = 2.5;

/// Removes specks — tiny dark marks with no print near them (dust, dirt,
/// printing flecks) — filling them with the paper around them. Returns
/// the page and how many were removed.
pub fn despeckle(page: &RgbImage, px_per_mm: f32) -> (RgbImage, usize) {
    let (w, h) = (page.width() as usize, page.height() as usize);
    let r = ((0.8 * px_per_mm) as usize).max(2);
    let grey: Vec<f32> = image::imageops::grayscale(page)
        .pixels()
        .map(|p| p[0] as f32)
        .collect();
    let paper_grey = crate::check::filter(&grey, w, h, r, r, true);
    let ink: Vec<u8> = grey
        .iter()
        .zip(&paper_grey)
        .map(|(g, p)| (p - g > 60.0) as u8)
        .collect();
    // Integral images: the ink ("any other ink near it?"), and the grey
    // level and its square (is it plain paper around it?).
    let integral = |v: &dyn Fn(usize) -> f64| {
        let mut sum = vec![0f64; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut row = 0f64;
            for x in 0..w {
                row += v(y * w + x);
                sum[(y + 1) * (w + 1) + x + 1] = sum[y * (w + 1) + x + 1] + row;
            }
        }
        sum
    };
    let s_ink = integral(&|i| ink[i] as f64);
    let s_g = integral(&|i| grey[i] as f64);
    let s_g2 = integral(&|i| (grey[i] * grey[i]) as f64);
    let rect = |s: &[f64], x0: usize, y0: usize, x1: usize, y1: usize| {
        s[y1 * (w + 1) + x1] + s[y0 * (w + 1) + x0] - s[y0 * (w + 1) + x1] - s[y1 * (w + 1) + x0]
    };
    // The page's paper level.
    let mut sorted = grey.clone();
    let k = sorted.len() * 9 / 10;
    let paper_level = *sorted.select_nth_unstable_by(k, f32::total_cmp).1 as f64;
    let (lab, sizes) = crate::supports::components(&ink, w, h);
    let mut bbox = vec![(usize::MAX, usize::MAX, 0usize, 0usize); sizes.len()];
    // Each mark's own grey sum and square sum, left out of "around it".
    let mut own = vec![(0f64, 0f64); sizes.len()];
    for (i, &l) in lab.iter().enumerate() {
        if l > 0 {
            let b = &mut bbox[l as usize];
            let (x, y) = (i % w, i / w);
            *b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
            let g = grey[i] as f64;
            own[l as usize].0 += g;
            own[l as usize].1 += g * g;
        }
    }
    let side = (SPECK_MM * px_per_mm).max(2.0) as usize;
    let reach = (ALONE_MM * px_per_mm) as usize;
    let speck: Vec<bool> = bbox
        .iter()
        .enumerate()
        .map(|(l, &(x0, y0, x1, y1))| {
            if l == 0 || x1 + 1 - x0 > side || y1 + 1 - y0 > side {
                return false;
            }
            // Not at the page's edge (where the mat begins).
            let edge = px_per_mm as usize;
            if x0 < edge || y0 < edge || x1 + edge >= w || y1 + edge >= h {
                return false;
            }
            let (ax, ay) = (x0.saturating_sub(reach), y0.saturating_sub(reach));
            let (bx, by) = ((x1 + reach + 1).min(w), (y1 + reach + 1).min(h));
            if rect(&s_ink, ax, ay, bx, by).round() as usize != sizes[l] {
                return false; // other print near it
            }
            // Plain paper around it, not a picture: bright and smooth.
            let n = ((bx - ax) * (by - ay) - sizes[l]) as f64;
            let mean = (rect(&s_g, ax, ay, bx, by) - own[l].0) / n;
            let sd = ((rect(&s_g2, ax, ay, bx, by) - own[l].1) / n - mean * mean)
                .max(0.0)
                .sqrt();
            mean >= 0.8 * paper_level && sd <= 15.0
        })
        .collect();
    let n = speck.iter().filter(|&&s| s).count();
    if n == 0 {
        return (page.clone(), 0);
    }
    // Fill each speck and a 1-px rim (its soft edge) with the paper colour.
    let paper: Vec<Vec<f32>> = (0..3)
        .map(|c| {
            let v: Vec<f32> = page.pixels().map(|p| p[c] as f32).collect();
            crate::check::filter(&v, w, h, r, r, true)
        })
        .collect();
    let mut out = page.clone();
    for (i, &l) in lab.iter().enumerate() {
        if l == 0 || !speck[l as usize] {
            continue;
        }
        let (x, y) = (i % w, i / w);
        for yy in y.saturating_sub(1)..(y + 2).min(h) {
            for xx in x.saturating_sub(1)..(x + 2).min(w) {
                let j = yy * w + xx;
                let px = out.get_pixel_mut(xx as u32, yy as u32);
                for c in 0..3 {
                    px[c] = paper[c][j] as u8;
                }
            }
        }
    }
    (out, n)
}

/// Darker than this share of the paper level counts as border, not page.
const EDGE_DARK: f32 = 0.6;
/// A dark run from the edge this deep (mm), or a tenth of the page, is a
/// picture running off the page, not a border: left alone.
const EDGE_MAX_MM: f32 = 15.0;
/// Border widths are smoothed along the edge over this length (mm), so a
/// letter cut by a tight crop is not taken for border.
const EDGE_ALONG_MM: f32 = 5.0;
/// Over this length along the edge (mm), a border's width must hold.
const EDGE_STEADY_MM: f32 = 20.0;
/// Border pixels are grey: RGB spread at most this.
const EDGE_CHROMA: u8 = 40;
/// The page beyond a border is at least this share of the paper level
/// brighter than the border's last millimetre.
const EDGE_STEP: f32 = 0.25;

/// Fills dark strips along the page's edges — mat left in the cut-out,
/// the shadow of the page beside it — with the paper just inside them.
/// Returns the page and how many lines (rows or columns) were cleaned.
pub fn clean_edges(page: &RgbImage, px_per_mm: f32) -> (RgbImage, usize) {
    let (w, h) = (page.width() as usize, page.height() as usize);
    let mut grey: Vec<f32> = image::imageops::grayscale(page)
        .pixels()
        .map(|p| p[0] as f32)
        .collect();
    let mut sorted = grey.clone();
    let k = sorted.len() * 9 / 10;
    let level = *sorted.select_nth_unstable_by(k, f32::total_cmp).1;
    let dark = EDGE_DARK * level;
    // The page's paper colour: the mean of its paper-bright pixels.
    let paper = {
        let (mut sum, mut n) = ([0f64; 3], 0f64);
        for (p, g) in page.pixels().zip(&grey) {
            if *g >= 0.95 * level {
                for c in 0..3 {
                    sum[c] += p[c] as f64;
                }
                n += 1.0;
            }
        }
        image::Rgb(sum.map(|v| (v / n.max(1.0)).round() as u8))
    };
    let mut out = page.clone();
    let mut cleaned = 0;
    // Each edge: lines across it, and the pixel `d` deep on line `i`.
    type At = Box<dyn Fn(usize, usize) -> (usize, usize)>;
    let edges: [(usize, usize, At); 4] = [
        (h, w, Box::new(|i, d| (d, i))),
        (h, w, Box::new(move |i, d| (w - 1 - d, i))),
        (w, h, Box::new(|i, d| (i, d))),
        (w, h, Box::new(move |i, d| (i, h - 1 - d))),
    ];
    let soft = (0.3 * px_per_mm).ceil() as usize + 1;
    let band = (px_per_mm as usize).max(2);
    let r = ((EDGE_ALONG_MM * px_per_mm) as usize / 2).max(1);
    // Twice round: a corner where two strips meet runs on past the limit
    // from both sides until one of them is clean.
    for _ in 0..2 {
        for (lines, depth, at) in &edges {
            let (lines, depth) = (*lines, *depth);
            let max = ((EDGE_MAX_MM * px_per_mm) as usize).min(depth / 10).max(1);
            let raw: Vec<f32> = (0..lines)
                .map(|i| {
                    let g = |d: usize| {
                        let (x, y) = at(i, d);
                        grey[y * w + x]
                    };
                    // Dark and grey (mat, shadow) — not a coloured picture.
                    let run = (0..max)
                        .take_while(|&d| {
                            let (x, y) = at(i, d);
                            let p = out.get_pixel(x as u32, y as u32);
                            let chroma = p.0.iter().max().unwrap() - p.0.iter().min().unwrap();
                            grey[y * w + x] < dark && chroma <= EDGE_CHROMA
                        })
                        .count();
                    let reach = 3 * band;
                    if run == 0 || run >= max || run + soft + reach + band > depth {
                        return 0.0;
                    }
                    // Ending in a sharp step up to the page, not fading out
                    // (the brightest millimetre within 3: the page-stack
                    // lines may come first).
                    let mean = |a: usize, b: usize| (a..b).map(g).sum::<f32>() / (b - a) as f32;
                    let inside = mean(run.saturating_sub(band), run);
                    let next = (0..=reach)
                        .step_by((band / 2).max(1))
                        .map(|o| mean(run + soft + o, run + soft + o + band))
                        .fold(0.0, f32::max);
                    if next - inside >= EDGE_STEP * level {
                        run as f32
                    } else {
                        0.0
                    }
                })
                .collect();
            // A border keeps its width along the edge; a dark part of a
            // picture does not. Kept where most lines within EDGE_STEADY_MM
            // are within a millimetre of their median.
            let med = running_median(&raw, r);
            let steady_r = ((EDGE_STEADY_MM * px_per_mm) as usize / 2).max(1);
            let close: Vec<f32> = raw
                .iter()
                .zip(&med)
                .map(|(a, m)| ((a - m).abs() <= px_per_mm && *m >= 1.0) as u8 as f32)
                .collect();
            let share = box_mean(&close, lines, 1, steady_r);
            let raw: Vec<f32> = raw
                .iter()
                .zip(&share)
                .map(|(&a, &s)| if s >= 0.6 { a } else { 0.0 })
                .collect();
            let width = running_median(&raw, r);
            for (i, &wd) in width.iter().enumerate() {
                if wd < 1.0 {
                    continue;
                }
                cleaned += 1;
                for d in 0..(wd as usize + soft).min(depth) {
                    let (x, y) = at(i, d);
                    let px = out.get_pixel_mut(x as u32, y as u32);
                    *px = paper;
                    grey[y * w + x] = level;
                }
            }
        }
    }
    (out, cleaned)
}

/// Median over a window of 2r+1, clipped at the ends.
fn running_median(v: &[f32], r: usize) -> Vec<f32> {
    let n = v.len();
    (0..n)
        .map(|i| {
            let mut win: Vec<f32> = v[i.saturating_sub(r)..(i + r + 1).min(n)].to_vec();
            let k = win.len() / 2;
            *win.select_nth_unstable_by(k, f32::total_cmp).1
        })
        .collect()
}

/// Mean over a (2r+1)² box, clipped at the border.
fn box_mean(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let pass = |line: &[f32]| -> Vec<f32> {
        let n = line.len();
        let mut pre = vec![0f32; n + 1];
        for i in 0..n {
            pre[i + 1] = pre[i] + line[i];
        }
        (0..n)
            .map(|i| {
                let (a, b) = (i.saturating_sub(r), (i + r + 1).min(n));
                (pre[b] - pre[a]) / (b - a) as f32
            })
            .collect()
    };
    let mut a = vec![0f32; w * h];
    for y in 0..h {
        a[y * w..(y + 1) * w].copy_from_slice(&pass(&v[y * w..(y + 1) * w]));
    }
    let mut col = vec![0f32; h];
    for x in 0..w {
        for y in 0..h {
            col[y] = a[y * w + x];
        }
        for (y, val) in pass(&col).into_iter().enumerate() {
            a[y * w + x] = val;
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Yellowed paper, darker towards one side, with lines of print.
    fn yellowed() -> RgbImage {
        let (w, h) = (900, 1200);
        let mut p = RgbImage::from_fn(w, h, |x, _| {
            let shade = 1.0 - 0.2 * x as f32 / w as f32;
            image::Rgb([
                (225.0 * shade) as u8,
                (210.0 * shade) as u8,
                (170.0 * shade) as u8,
            ])
        });
        for row in 0..25 {
            for y in 100 + row * 40..106 + row * 40 {
                for x in 80..820 {
                    p.put_pixel(x, y, image::Rgb([30, 28, 25]));
                }
            }
        }
        p
    }

    #[test]
    fn whiter_paper_is_white_and_even_and_print_stays_dark() {
        let out = whiten(&yellowed());
        for x in [60, 450, 860] {
            let p = out.get_pixel(x, 120);
            assert!(p.0.iter().all(|&c| c >= 240), "paper at {x}: {p:?}");
            let spread = p.0.iter().max().unwrap() - p.0.iter().min().unwrap();
            assert!(spread <= 8, "not neutral at {x}: {p:?}");
        }
        let ink = out.get_pixel(450, 103);
        assert!(ink.0.iter().all(|&c| c < 80), "{ink:?}");
    }

    #[test]
    fn black_and_white_keeps_the_print_under_uneven_light() {
        let page = yellowed();
        let bw = match apply(
            &page,
            Look {
                whiter: false,
                colours: Colours::BlackWhite,
                clean: false,
                edges: false,
                adjust: Adjust::default(),
            },
            10.0,
        ) {
            DynamicImage::ImageLuma8(g) => g,
            _ => panic!("one channel"),
        };
        for x in [100, 450, 800] {
            assert_eq!(bw.get_pixel(x, 103)[0], 0, "ink at {x}");
            assert_eq!(bw.get_pixel(x, 125)[0], 255, "paper at {x}");
        }
    }

    /// Specks in the margin and between paragraphs go; a dot beside a
    /// letter (å, ä, ö, a full stop) and the print itself stay.
    #[test]
    fn lone_specks_go_and_dots_by_letters_stay() {
        let px = 10.0; // px per mm
        let mut p = RgbImage::from_pixel(600, 800, image::Rgb([235, 230, 220]));
        let ink = image::Rgb([30, 30, 30]);
        let dot = |p: &mut RgbImage, x: u32, y: u32, s: u32| {
            for yy in y..y + s {
                for xx in x..x + s {
                    p.put_pixel(xx, yy, ink);
                }
            }
        };
        // A "letter" 2 mm tall with its umlaut dot 0.5 mm above.
        for yy in 300..320 {
            for xx in 200..212 {
                p.put_pixel(xx, yy, ink);
            }
        }
        dot(&mut p, 203, 292, 4);
        // Specks: margin, and well clear of the letter.
        dot(&mut p, 40, 60, 3);
        dot(&mut p, 450, 600, 5);
        let (out, n) = despeckle(&p, px);
        assert_eq!(n, 2);
        assert_eq!(out.get_pixel(41, 61).0, [235, 230, 220], "margin speck");
        assert_eq!(out.get_pixel(452, 602).0, [235, 230, 220], "speck");
        assert_eq!(out.get_pixel(204, 293).0, [30, 30, 30], "umlaut dot");
        assert_eq!(out.get_pixel(205, 310).0, [30, 30, 30], "letter");
    }

    #[test]
    fn a_mat_strip_goes_and_text_and_a_picture_off_the_edge_stay() {
        let px = 10.0;
        let paper = image::Rgb([235, 230, 220]);
        let mut p = RgbImage::from_pixel(600, 800, paper);
        // Mat left in the cut-out: 4 mm, dark grey, slightly uneven.
        for y in 0..800 {
            for x in 0..(38 + y % 5) {
                p.put_pixel(x, y, image::Rgb([40, 42, 45]));
            }
        }
        // Text 2 mm from it.
        for line in 0..20 {
            for y in 100 + line * 30..112 + line * 30 {
                for x in 60..300 {
                    if x % 9 < 6 {
                        p.put_pixel(x, y, image::Rgb([30, 30, 30]));
                    }
                }
            }
        }
        // A picture running off the right edge, dark and ragged at the edge.
        for y in 100..400u32 {
            let dark = 10 + (y * 7) % 60;
            for x in 450..600 {
                let c = if x >= 600 - dark {
                    [25, 25, 25]
                } else {
                    [100, 140, 200]
                };
                p.put_pixel(x, y, image::Rgb(c));
            }
        }
        let (out, n) = clean_edges(&p, px);
        assert!(n > 700, "{n} lines");
        let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3);
        assert!(near(out.get_pixel(20, 400).0, paper.0), "mat strip");
        assert!(
            near(out.get_pixel(20, 5).0, paper.0),
            "mat strip at the corner"
        );
        assert_eq!(out.get_pixel(63, 101).0, [30, 30, 30], "text");
        assert_eq!(out.get_pixel(598, 200).0, [25, 25, 25], "picture");
        assert_eq!(out.get_pixel(500, 200).0, [100, 140, 200], "picture");
    }

    #[test]
    fn adjustments_do_what_they_say() {
        let page = RgbImage::from_fn(60, 40, |x, _| {
            if x < 30 {
                image::Rgb([200, 120, 80])
            } else {
                image::Rgb([100, 100, 100])
            }
        });
        let at = |img: &RgbImage| img.get_pixel(10, 20).0;
        let with = |a: Adjust| adjust(&page, a, 10.0);
        assert_eq!(with(Adjust::default()), page);
        let brighter = with(Adjust {
            brightness: 50,
            ..Default::default()
        });
        assert!(at(&brighter)[1] > 120 + 50);
        let flat = with(Adjust {
            contrast: -100,
            ..Default::default()
        });
        assert!(at(&flat).iter().all(|&v| v == 128), "{:?}", at(&flat));
        let grey = with(Adjust {
            saturation: -100,
            ..Default::default()
        });
        let g = at(&grey);
        assert!(g[0] == g[1] && g[1] == g[2], "{g:?}");
        // Sharpening steepens the step between the halves, leaves flat areas.
        let sharp = with(Adjust {
            sharpness: 100,
            ..Default::default()
        });
        assert!(sharp.get_pixel(29, 20)[0] > 200 && sharp.get_pixel(30, 20)[0] < 100);
        assert_eq!(sharp.get_pixel(5, 20).0, [200, 120, 80]);
        // Part of the look's key only when used.
        assert_eq!(Look::default().key(), "colour");
        let mut l = Look::default();
        l.adjust.contrast = 20;
        assert_eq!(l.key(), "colour+adj0,20,0,0");
    }

    #[test]
    fn plain_is_as_shot() {
        let page = yellowed();
        assert!(Look::default().is_plain());
        assert_eq!(apply(&page, Look::default(), 10.0).to_rgb8(), page);
    }
}
