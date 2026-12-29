//! Supports: the fingers (bare or in finger cots) that hold a book open.
//!
//! ## Why this works without calibration or a model
//!
//! A finger holding a page always **crosses the page edge**: part of it lies
//! outside the paper, on the black mat, where nothing else is. So:
//!
//! 1. An *opening* of the not-mat mask (erode, then dilate, with a square
//!    wider than a finger) keeps the paper and cuts off everything thinner
//!    that sticks out of it. What was cut off and is big enough is a
//!    support candidate.
//! 2. That outside part is pure hand/cot: it **teaches the colour** of this
//!    support (mean and spread in YCbCr). A second model is learned from
//!    the bright paper.
//! 3. The support is grown from the crossing **into the page**, through
//!    pixels that look more like the support than like paper, up to a
//!    finger's length.
//!
//! A hand *printed* on the page never crosses the edge, so it is never
//! taken for a support (2026-12-04 magazine: a photo of fingers holding
//! flowers sits right at the spine). Finger cots of any colour and bare
//! fingers work alike.

use image::RgbImage;
use serde::{Deserialize, Serialize};

/// Half-width, in detection pixels, of the opening square. Its full side
/// (81 px ≈ 31 mm on the table at SHRINK 4) is wider than a finger or a
/// thumb in a finger cot (≈ 16–22 mm), so a finger sticking out of the
/// paper is cut off, while the page itself is far wider and stays.
const OPEN_R: usize = 40;
/// A cut-off piece smaller than this is a shaved paper corner, not a hand.
const MIN_AREA: usize = OPEN_R * OPEN_R;
/// How far a support is followed into the page (≈ 75 mm).
const MAX_REACH: u32 = OPEN_R as u32 * 5;

/// One finger or hand over the page edge.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Support {
    /// Outline, full-resolution capture pixels (unrotated).
    pub outline: Vec<[f32; 2]>,
    /// The paper colour around it, painted over it in the flattened page.
    pub fill: [u8; 3],
    /// How much of it lies over the paper, full-resolution px².
    pub on_page_area: f32,
}

pub(crate) struct Found {
    /// 0/1 per detection pixel: support (dilated slightly over its blend).
    pub mask: Vec<u8>,
    /// Outlines in detection pixels, with fill and on-page area (det px).
    pub supports: Vec<(Vec<[f32; 2]>, [u8; 3], usize)>,
}

/// A taught holder (finger cot, weight, clip): its colours and size,
/// learned on the empty mat (see [`teach`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Holder {
    /// Colour clusters, YCbCr mean and spread.
    pub colours: Vec<([f32; 3], [f32; 3])>,
    /// Its area on the mat, mm².
    pub area_mm2: f32,
    /// Its longest side on the mat (of the box round it), mm; 0: not
    /// learned (taught before 2026-12-07).
    #[serde(default)]
    pub length_mm: f32,
}

impl Holder {
    /// The longest it may be seen: as learned, or for a holder taught
    /// before lengths were, three times the side of a square of its area.
    fn reach_mm(&self) -> f32 {
        if self.length_mm > 0.0 {
            self.length_mm
        } else {
            3.0 * self.area_mm2.sqrt()
        }
    }
    /// How much of a patch (its pixels) has the holder's most vivid color.
    ///
    /// ⚑ A holder's shaded side is a color of its own to it, and an orange
    /// one's is plain brown: photos of wood in a book had that color and a
    /// holder's size, and were painted out (2026-12-29, in 0.8.0 and 0.9.0).
    /// A real holder shows its bright side as well.
    fn shows(&self, px: impl Iterator<Item = [f32; 3]>) -> f32 {
        let chroma = |m: &Model| (m.mean[1] - 128.0).hypot(m.mean[2] - 128.0);
        let Some(best) = self.models().max_by(|a, b| chroma(a).total_cmp(&chroma(b))) else {
            return 0.0;
        };
        let (mut n, mut of) = (0f32, 0f32);
        for p in px {
            of += 1.0;
            // By its hue and strength; how bright it is depends on the lamp.
            let z = (1..3).map(|k| ((p[k] - best.mean[k]) / best.sd[k]).powi(2));
            n += (z.sum::<f32>() < 9.0) as u8 as f32;
        }
        n / of.max(1.0)
    }

    fn models(&self) -> impl Iterator<Item = Model> + '_ {
        self.colours.iter().map(|&(mean, sd)| Model { mean, sd })
    }
}

/// A patch on the page is a taught holder when at least this much of it has
/// the holder's most vivid color.
const VIVID_LEAST: f32 = 0.05;

/// A colour clearly not grey: skin, coloured cots, coloured clips. Only
/// these are looked for on the page — grey and black look like ink.
fn chromatic(m: &Model) -> bool {
    (m.mean[1] - 128.0).hypot(m.mean[2] - 128.0) >= 10.0
}

/// Learns the holders lying on the empty mat: everything that differs
/// from the empty-mat reference `mat` (same size as `shot`, both at
/// detection size) by more than the mat's own noise. `px_per_mm` is in
/// detection pixels.
pub fn teach(shot: &RgbImage, mat: &RgbImage, px_per_mm: f32) -> Vec<Holder> {
    let (w, h) = (shot.width() as usize, shot.height() as usize);
    if mat.dimensions() != shot.dimensions() {
        return Vec::new();
    }
    let (a, b) = (shot.as_raw(), mat.as_raw());
    let diff: Vec<u8> = (0..w * h)
        .map(|i| {
            let d = (0..3)
                .map(|k| (a[i * 3 + k] as i32 - b[i * 3 + k] as i32).unsigned_abs())
                .max()
                .unwrap_or(0);
            (d > 30) as u8
        })
        .collect();
    // Specks and noise out, then the pieces.
    let m = morph(&morph(&diff, w, h, 2, true), w, h, 2, false);
    let (lab, sizes) = components(&m, w, h);
    let min_px = (8.0 * px_per_mm).powi(2) as usize; // ≥ 8 × 8 mm
    let mut out = Vec::new();
    for (id, &size) in sizes.iter().enumerate().skip(1) {
        if size < min_px {
            continue;
        }
        let comp: Vec<u8> = lab.iter().map(|&l| (l == id as u32) as u8).collect();
        let inner = morph(&comp, w, h, 2, true);
        let px: Vec<[f32; 3]> = (0..w * h)
            .filter(|&i| inner[i] == 1)
            .map(|i| ycc(a[i * 3..i * 3 + 3].try_into().unwrap()))
            .collect();
        if px.len() < 50 {
            continue;
        }
        let colours: Vec<([f32; 3], [f32; 3])> = clusters(&px, 3)
            .into_iter()
            .map(|m| (m.mean, m.sd))
            .collect();
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for (i, &c) in comp.iter().enumerate() {
            if c == 1 {
                let (x, y) = (i % w, i / w);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
        out.push(Holder {
            colours,
            area_mm2: size as f32 / (px_per_mm * px_per_mm),
            length_mm: (x1 - x0).max(y1 - y0) as f32 / px_per_mm,
        });
    }
    out
}

#[derive(Clone, Copy)]
struct Model {
    mean: [f32; 3],
    sd: [f32; 3],
}

impl Model {
    fn fit(px: &[[f32; 3]], floor: [f32; 3]) -> Option<Model> {
        if px.is_empty() {
            return None;
        }
        let n = px.len() as f32;
        let mut mean = [0f32; 3];
        for p in px {
            for k in 0..3 {
                mean[k] += p[k] / n;
            }
        }
        let mut sd = [0f32; 3];
        for p in px {
            for k in 0..3 {
                sd[k] += (p[k] - mean[k]).powi(2) / n;
            }
        }
        for k in 0..3 {
            sd[k] = sd[k].sqrt().max(floor[k]);
        }
        Some(Model { mean, sd })
    }

    fn z2(&self, p: [f32; 3]) -> f32 {
        (0..3)
            .map(|k| ((p[k] - self.mean[k]) / self.sd[k]).powi(2))
            .sum()
    }
}

/// k-means in YCbCr (deterministic start: spread over luminance), each
/// cluster with ≥ 2 % of the pixels kept as a model.
fn clusters(px: &[[f32; 3]], k: usize) -> Vec<Model> {
    let mut by_y: Vec<[f32; 3]> = px.to_vec();
    by_y.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut cent: Vec<[f32; 3]> = (0..k)
        .map(|j| by_y[(by_y.len() * (2 * j + 1)) / (2 * k)])
        .collect();
    let mut assign = vec![0usize; px.len()];
    let d2 = |a: &[f32; 3], b: &[f32; 3]| {
        // Chroma weighs more: it separates cot, skin and paper.
        (a[0] - b[0]).powi(2) + 4.0 * ((a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2))
    };
    for _ in 0..10 {
        for (i, p) in px.iter().enumerate() {
            assign[i] = (0..k)
                .min_by(|&a, &b| d2(p, &cent[a]).total_cmp(&d2(p, &cent[b])))
                .unwrap();
        }
        for (j, c) in cent.iter_mut().enumerate() {
            let mut s = [0f32; 4];
            for (p, _) in px.iter().zip(&assign).filter(|(_, a)| **a == j) {
                s[0] += p[0];
                s[1] += p[1];
                s[2] += p[2];
                s[3] += 1.0;
            }
            if s[3] > 0.0 {
                *c = [s[0] / s[3], s[1] / s[3], s[2] / s[3]];
            }
        }
    }
    (0..k)
        .filter_map(|j| {
            let m: Vec<[f32; 3]> = px
                .iter()
                .zip(&assign)
                .filter(|(_, a)| **a == j)
                .map(|(p, _)| *p)
                .collect();
            (m.len() * 50 >= px.len()).then(|| Model::fit(&m, [12.0, 4.0, 4.0]))?
        })
        .collect()
}

/// Skin-coloured regions that run off the photo (its border, or the part
/// outside the camera's view): hands and arms. A hand printed on the page
/// never reaches the edge of the photo. 0/1 per detection pixel.
pub(crate) fn hands(rgb: &RgbImage, outside: &[u8], surface: Option<&[u8]>) -> Vec<u8> {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let raw = rgb.as_raw();
    let col = |i: usize| ycc(raw[i * 3..i * 3 + 3].try_into().unwrap());
    // Skin: redder than paper, not yellow (cots, cloth covers) and not
    // black (the mat); shaded skin too (Y down to 20).
    let skin: Vec<u8> = (0..w * h)
        .map(|i| {
            let [y, cb, cr] = col(i);
            // Not the surface the book lies on (a light wood table is
            // skin-coloured, and runs off the photo all round).
            (cr > 136.0
                && cb > 80.0
                && cb < 130.0
                && y > 20.0
                && cr - 128.0 > (128.0 - cb) * 0.6
                && surface.is_none_or(|s| s[i] == 0)) as u8
        })
        .collect();
    // Specks out, then the pieces of a shaded hand joined.
    let skin = morph(&morph(&skin, w, h, 1, true), w, h, 1, false);
    let skin = morph(&morph(&skin, w, h, HAND_JOIN, false), w, h, HAND_JOIN, true);
    // The closing erodes from the image border: touching = within a band.
    let band = HAND_JOIN * 2;
    let edge = morph(outside, w, h, band, false);
    let at_edge = |i: usize| {
        let (x, y) = (i % w, i / w);
        x < band || y < band || x + band >= w || y + band >= h || edge.get(i) == Some(&1)
    };
    let (lab, sizes) = components(&skin, w, h);
    // Measured (2026-12-06, 34 shots): a hand's median Cr is 139–153,
    // the same as pinkish print (136–147), so the colour alone can't tell
    // them apart; running off the photo does.
    let mut keep = vec![false; sizes.len()];
    for (i, &l) in lab.iter().enumerate() {
        let l = l as usize;
        if l != 0 && sizes[l] >= HAND_MIN && at_edge(i) {
            keep[l] = true;
        }
    }
    let found: Vec<u8> = lab.iter().map(|&l| keep[l as usize] as u8).collect();
    // The blended rim with it.
    morph(&found, w, h, 2, false)
}

/// Half-width (detection px) of the closing that joins a shaded hand's
/// pieces.
const HAND_JOIN: usize = 4;
/// Least size of a hand (detection px; ≈ 16 cm² on the table).
const HAND_MIN: usize = 2000;

fn ycc(p: [u8; 3]) -> [f32; 3] {
    let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
    [
        0.299 * r + 0.587 * g + 0.114 * b,
        128.0 - 0.1687 * r - 0.3313 * g + 0.5 * b,
        128.0 + 0.5 * r - 0.4187 * g - 0.0813 * b,
    ]
}

/// Finds supports in the detection-size colour image, given the not-mat
/// mask of the paper (largest bright component, 0/1).
pub(crate) fn find(
    rgb: &RgbImage,
    mask: &[u8],
    outside: &[u8],
    holders: &[Holder],
    px_per_mm: f32,
    known: Option<&[u8]>,
    surface: Option<&[u8]>,
) -> Found {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let empty = Found {
        mask: vec![0; w * h],
        supports: Vec::new(),
    };
    // Whole hands coming in from the edge of the photo: wider than the
    // opening below, they would otherwise stay as paper and the page's
    // edges and tilt would follow the arm (2026-12-06 parity test, bare
    // hands both sides: the spread came out tilted 12°).
    let hands: Vec<u8> = hands(rgb, outside, surface)
        .iter()
        .zip(mask)
        .map(|(&a, &m)| a & m)
        .collect();
    let without: Vec<u8> = mask
        .iter()
        .zip(&hands)
        .map(|(&m, &k)| m & (1 - k))
        .collect();
    // Dark photos leave holes in the paper; the opening would eat out from
    // them. Holes = background not connected to the frame border.
    let mask = &fill_holes(&without, w, h);
    let opened = morph(&morph(mask, w, h, OPEN_R, true), w, h, OPEN_R, false);
    let opened: Vec<u8> = opened.iter().zip(mask).map(|(&o, &m)| o & m).collect();
    let (lab, sizes) = components(&opened, w, h);
    let Some(page) = (1..sizes.len()).max_by_key(|&i| sizes[i]) else {
        return empty;
    };
    let core: Vec<u8> = lab.iter().map(|&l| (l == page as u32) as u8).collect();
    let col = |i: usize| ycc(rgb.as_raw()[i * 3..i * 3 + 3].try_into().unwrap());

    // Paper model: the brightest 30 % of the page.
    let mut ys: Vec<(f32, usize)> = (0..w * h)
        .step_by(3)
        .filter(|&i| core[i] == 1)
        .map(|i| (col(i)[0], i))
        .collect();
    if ys.len() < 100 {
        return empty;
    }
    ys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let paper_px: Vec<[f32; 3]> = ys[ys.len() * 7 / 10..]
        .iter()
        .map(|&(_, i)| col(i))
        .collect();
    let Some(paper) = Model::fit(&paper_px, [6.0, 2.0, 2.0]) else {
        return empty;
    };

    // What the opening cut off.
    let cut: Vec<u8> = mask.iter().zip(&core).map(|(&m, &c)| m & (1 - c)).collect();
    let (clab, csizes) = components(&cut, w, h);
    let mut sup = vec![0u8; w * h];
    // Close to the page, a cut-off piece may also hold page-stack or cover
    // edge (2026-12-04: a grey strip along the whole left edge rode in with
    // the hand); there only support-coloured pixels count.
    let near = morph(&core, w, h, 8, false);
    let by_hand = morph(&hands, w, h, 3, false);
    let n4 = |i: usize| {
        let (x, y) = (i % w, i / w);
        let mut v = [usize::MAX; 4];
        if x > 0 {
            v[0] = i - 1;
        }
        if x + 1 < w {
            v[1] = i + 1;
        }
        if y > 0 {
            v[2] = i - w;
        }
        if y + 1 < h {
            v[3] = i + w;
        }
        v
    };
    for (id, &size) in csizes.iter().enumerate().skip(1) {
        if size < MIN_AREA {
            continue;
        }
        let px: Vec<usize> = (0..w * h).filter(|&i| clab[i] == id as u32).collect();
        // Touching a hand found by its skin: the rest of that arm (shade,
        // a sleeve), whatever its colour (2026-12-06, img0016: left as
        // paper, the page's edges ran down the arm).
        if px.iter().any(|&i| by_hand[i] == 1) {
            for &i in &px {
                sup[i] = 1;
            }
            continue;
        }
        // Colours are learned off the page and inside the hand's rim (the
        // rim is a hand/mat blend that looks like blurred ink).
        let comp: Vec<u8> = clab.iter().map(|&l| (l == id as u32) as u8).collect();
        let inner = morph(&comp, w, h, 2, true);
        let far: Vec<[f32; 3]> = px
            .iter()
            .filter(|&&i| near[i] == 0 && inner[i] == 1)
            .map(|&i| col(i))
            .collect();
        if far.len() < MIN_AREA / 2 {
            continue; // hugs the page: a strip of page edges, not a hand
        }
        // A hand in a striped cot is several colours (skin, yellow, black
        // stripes): one model per colour cluster. Paper-coloured clusters
        // are dropped (a shaved page corner, a lifted page's hump).
        // Neutral clusters (black stripes, shadow) are dropped too: they
        // look like ink and would eat the text next to a finger. Skin and
        // coloured cots are clearly chromatic.
        // Taught holder colours join in (the part on the mat may be too
        // small or too shaded to learn them well).
        let finger: Vec<Model> = clusters(&far, 4)
            .into_iter()
            .chain(holders.iter().flat_map(|hd| hd.models()))
            .filter(|m| paper.z2(m.mean) >= 9.0)
            .filter(chromatic)
            .collect();
        if finger.is_empty() {
            continue;
        }
        let like = |c: [f32; 3]| {
            let zf = finger.iter().map(|m| m.z2(c)).fold(f32::MAX, f32::min);
            zf < 16.0 && zf < paper.z2(c)
        };
        let keep: Vec<usize> = px
            .iter()
            .copied()
            .filter(|&i| near[i] == 0 || like(col(i)))
            .collect();
        // Must touch the page.
        let seeds: Vec<usize> = keep
            .iter()
            .copied()
            .filter(|&i| n4(i).iter().any(|&q| q != usize::MAX && core[q] == 1))
            .collect();
        if seeds.is_empty() {
            continue;
        }
        for &i in &keep {
            sup[i] = 1;
        }
        // Grow into the page.
        let mut frontier = seeds;
        let mut d = 0;
        let mut seen = vec![false; w * h];
        while !frontier.is_empty() && d < MAX_REACH {
            let mut next = Vec::new();
            for p in frontier {
                for q in n4(p) {
                    if q == usize::MAX || core[q] == 0 || sup[q] == 1 || seen[q] {
                        continue;
                    }
                    seen[q] = true;
                    if like(col(q)) {
                        sup[q] = 1;
                        next.push(q);
                    }
                }
            }
            frontier = next;
            d += 1;
        }
    }
    // Taught holders lying wholly on the page (a clip, a weight in the
    // middle): their colour, and about their size. Chromatic colours only.
    let taught: Vec<Model> = holders
        .iter()
        .flat_map(|hd| hd.models())
        .filter(chromatic)
        .filter(|m| paper.z2(m.mean) >= 9.0)
        .collect();
    if !taught.is_empty() {
        let smallest = holders
            .iter()
            .map(|hd| hd.area_mm2)
            .fold(f32::MAX, f32::min);
        let largest = holders.iter().map(|hd| hd.area_mm2).fold(0.0, f32::max);
        let mm2 = px_per_mm * px_per_mm;
        let (lo, hi) = (
            (0.15 * smallest).max(36.0) * mm2, // at least 6 × 6 mm
            3.0 * largest * mm2,
        );
        let hit: Vec<u8> = (0..w * h)
            .map(|i| {
                if core[i] == 0 || sup[i] == 1 {
                    return 0;
                }
                let c = col(i);
                let z = taught.iter().map(|m| m.z2(c)).fold(f32::MAX, f32::min);
                (z < 9.0 && z < paper.z2(c)) as u8
            })
            .collect();
        let hit = morph(&morph(&hit, w, h, 2, false), w, h, 2, true);
        let (hlab, hsizes) = components(&hit, w, h);
        // ⚑ Not much longer than any holder taught: a book's orange cover
        // showing as a 13 × 188 mm strip along the page's side had a cot's
        // colour and less than three cots' area, and was taken for one
        // (2026-12-07); it turned the spread and was painted out.
        let reach = holders.iter().map(Holder::reach_mm).fold(0.0, f32::max) * 1.5;
        let mut boxes = vec![[usize::MAX, usize::MAX, 0, 0]; hsizes.len()];
        for (i, &l) in hlab.iter().enumerate() {
            if l != 0 {
                let (x, y, b) = (i % w, i / w, &mut boxes[l as usize]);
                *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            }
        }
        for (id, &n) in hsizes.iter().enumerate().skip(1) {
            let b = boxes[id];
            let long_mm = (b[2] - b[0]).max(b[3] - b[1]) as f32 / px_per_mm;
            let fits = (n as f32) >= lo && (n as f32) <= hi && long_mm <= reach;
            let px = || (0..w * h).filter(|&i| hlab[i] == id as u32).map(col);
            let is = fits.then(|| holders.iter().map(|hd| hd.shows(px())).fold(0.0, f32::max));
            if let Some(v) = is
                && std::env::var_os("PAGELIFTER_DEBUG_SUPPORTS").is_some()
            {
                eprintln!("taught colors at {},{}: {n} px, vivid {v:.2}", b[0], b[1]);
            }
            if is.is_some_and(|v| v >= VIVID_LEAST) {
                for (i, &l) in hlab.iter().enumerate() {
                    if l == id as u32 {
                        sup[i] = 1;
                    }
                }
            }
        }
    }
    if let Ok(dir) = std::env::var("PAGELIFTER_DEBUG_SUPPORTS") {
        let dump = |name: &str, m: &[u8]| {
            let img = image::GrayImage::from_fn(w as u32, h as u32, |x, y| {
                image::Luma([m[y as usize * w + x as usize] * 255])
            });
            let _ = img.save(std::path::Path::new(&dir).join(name));
        };
        dump("mask.png", mask);
        dump("core.png", &core);
        dump("cut.png", &cut);
        dump("sup.png", &sup);
        eprintln!("paper model {:?} {:?}", paper.mean, paper.sd);
    }
    // Fingers known from outside (a segmentation model) replace those
    // found by colour (which can take in a photo of the same colour).
    let sup: Vec<u8> = match known {
        Some(k) => k.to_vec(),
        None => sup,
    }
    .iter()
    .zip(&hands)
    .map(|(&a, &b)| a | b)
    .collect();
    if !sup.contains(&1) {
        return empty;
    }
    // Close small gaps (nail, crease shadow), then cover the blended rim.
    // (OR-ed with the raw mask: the erosion would trim a hand where it
    // runs off the frame, leaving a sliver that looked like paper.)
    let closed = morph(&morph(&sup, w, h, 4, false), w, h, 4, true);
    let closed: Vec<u8> = closed.iter().zip(&sup).map(|(&a, &b)| a | b).collect();
    let sup = morph(&closed, w, h, 2, false);

    let (slab, ssizes) = components(&sup, w, h);
    // The page with the hands' fingertips on it: the hands were taken out
    // of it, so the hollows they left are closed again.
    let page_area = morph(&morph(&core, w, h, OPEN_R, false), w, h, OPEN_R, true);
    let page_area: Vec<u8> = page_area.iter().zip(&core).map(|(&a, &c)| a | c).collect();
    let mut supports = Vec::new();
    for (id, _) in ssizes.iter().enumerate().skip(1) {
        let id = id as u32;
        let on_page = (0..w * h)
            .filter(|&i| slab[i] == id && page_area[i] == 1)
            .count();
        if std::env::var("PAGELIFTER_DEBUG_SUPPORTS").is_ok() {
            eprintln!(
                "support {id}: size {} on page {on_page}",
                ssizes[id as usize]
            );
        }
        if on_page == 0 {
            continue;
        }
        let outline = trace(&slab, w, h, id);
        if outline.len() < 3 {
            continue;
        }
        supports.push((outline, fill_colour(rgb, &slab, &core, id), on_page));
    }
    Found {
        mask: sup,
        supports,
    }
}

/// The paper colour around a support: the brighter part of the page
/// pixels in the expanded bounding box of its on-page part, per-channel
/// median.
fn fill_colour(rgb: &RgbImage, lab: &[u32], core: &[u8], id: u32) -> [u8; 3] {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (i, _) in lab
        .iter()
        .enumerate()
        .filter(|(i, l)| **l == id && core[*i] == 1)
    {
        let (x, y) = (i % w, i / w);
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    let m = 16;
    let (x0, y0) = (x0.saturating_sub(m), y0.saturating_sub(m));
    let (x1, y1) = ((x1 + m).min(w - 1), (y1 + m).min(h - 1));
    let mut px: Vec<[u8; 3]> = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            let i = y * w + x;
            if core[i] == 1 && lab[i] == 0 {
                px.push(rgb.get_pixel(x as u32, y as u32).0);
            }
        }
    }
    if px.is_empty() {
        return [235, 235, 230];
    }
    px.sort_by_key(|p| p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114);
    let bright = &px[px.len() * 6 / 10..];
    let mut out = [0u8; 3];
    for (k, o) in out.iter_mut().enumerate() {
        let mut v: Vec<u8> = bright.iter().map(|p| p[k]).collect();
        v.sort_unstable();
        *o = v[v.len() / 2];
    }
    out
}

/// The mask with every background region that does not reach the frame
/// border filled in.
fn fill_holes(m: &[u8], w: usize, h: usize) -> Vec<u8> {
    let bg: Vec<u8> = m.iter().map(|&v| 1 - v).collect();
    let (lab, _) = components(&bg, w, h);
    let mut outer = std::collections::HashSet::new();
    for x in 0..w {
        outer.insert(lab[x]);
        outer.insert(lab[(h - 1) * w + x]);
    }
    for y in 0..h {
        outer.insert(lab[y * w]);
        outer.insert(lab[y * w + w - 1]);
    }
    m.iter()
        .zip(&lab)
        .map(|(&v, l)| (v == 1 || !outer.contains(l)) as u8)
        .collect()
}

/// Square binary erosion (`all`) or dilation, half-width `r`, separable.
/// Outside the image counts as 0.
pub(crate) fn morph(m: &[u8], w: usize, h: usize, r: usize, all: bool) -> Vec<u8> {
    let line = |v: &[u8]| -> Vec<u8> {
        let n = v.len();
        let mut pre = vec![0u32; n + 1];
        for i in 0..n {
            pre[i + 1] = pre[i] + v[i] as u32;
        }
        (0..n)
            .map(|i| {
                let s = pre[(i + r + 1).min(n)] - pre[i.saturating_sub(r)];
                if all {
                    (s as usize == 2 * r + 1) as u8
                } else {
                    (s > 0) as u8
                }
            })
            .collect()
    };
    let mut a = vec![0u8; w * h];
    for y in 0..h {
        a[y * w..(y + 1) * w].copy_from_slice(&line(&m[y * w..(y + 1) * w]));
    }
    let mut b = vec![0u8; w * h];
    let mut col = vec![0u8; h];
    for x in 0..w {
        for y in 0..h {
            col[y] = a[y * w + x];
        }
        for (y, v) in line(&col).into_iter().enumerate() {
            b[y * w + x] = v;
        }
    }
    b
}

/// 4-connected components of a 0/1 mask: labels (0 = background) and
/// sizes (index 0 unused).
pub(crate) fn components(m: &[u8], w: usize, h: usize) -> (Vec<u32>, Vec<usize>) {
    let mut lab = vec![0u32; w * h];
    let mut sizes = vec![0usize];
    let mut stack = Vec::new();
    for s in 0..w * h {
        if m[s] == 0 || lab[s] != 0 {
            continue;
        }
        let id = sizes.len() as u32;
        let mut n = 0;
        lab[s] = id;
        stack.push(s);
        while let Some(p) = stack.pop() {
            n += 1;
            let (x, y) = (p % w, p / w);
            for (ok, q) in [
                (x > 0, p.wrapping_sub(1)),
                (x + 1 < w, p + 1),
                (y > 0, p.wrapping_sub(w)),
                (y + 1 < h, p + w),
            ] {
                if ok && m[q] == 1 && lab[q] == 0 {
                    lab[q] = id;
                    stack.push(q);
                }
            }
        }
        sizes.push(n);
    }
    (lab, sizes)
}

/// Outer boundary of component `id` (Moore-neighbour tracing), as pixel
/// centres, thinned to every 3rd point.
fn trace(lab: &[u32], w: usize, h: usize, id: u32) -> Vec<[f32; 2]> {
    let Some(start) = lab.iter().position(|&l| l == id) else {
        return Vec::new();
    };
    const D: [(i64, i64); 8] = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    let inside = |x: i64, y: i64| {
        x >= 0
            && y >= 0
            && (x as usize) < w
            && (y as usize) < h
            && lab[y as usize * w + x as usize] == id
    };
    let s = ((start % w) as i64, (start / w) as i64);
    let mut cur = s;
    // The start is the first pixel in raster order: its west/north are out.
    let mut dir = 6usize;
    let mut pts = vec![cur];
    let cap = 4 * (w + h) * 8;
    loop {
        let mut moved = false;
        for k in 0..8 {
            let d = (dir + 6 + k) % 8;
            let (nx, ny) = (cur.0 + D[d].0, cur.1 + D[d].1);
            if inside(nx, ny) {
                dir = d;
                cur = (nx, ny);
                moved = true;
                break;
            }
        }
        if !moved || cur == s || pts.len() > cap {
            break;
        }
        pts.push(cur);
    }
    pts.iter()
        .step_by(3)
        .map(|&(x, y)| [x as f32 + 0.5, y as f32 + 0.5])
        .collect()
}

/// Fills polygons into a grid (scanline, even-odd), marking `val`.
pub(crate) fn raster(poly: &[[f32; 2]], grid: &mut [u8], w: usize, h: usize, val: u8) {
    if poly.len() < 3 {
        return;
    }
    let (y0, y1) = poly
        .iter()
        .fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
    let ya = (y0.floor().max(0.0)) as usize;
    let yb = (y1.ceil() as usize).min(h);
    let mut xs = Vec::new();
    for y in ya..yb {
        let yc = y as f32 + 0.5;
        xs.clear();
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            if (a[1] <= yc) != (b[1] <= yc) {
                xs.push(a[0] + (yc - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
            }
        }
        xs.sort_by(f32::total_cmp);
        for pair in xs.chunks(2) {
            if let [l, r] = pair {
                let xa = (l - 0.5).ceil().max(0.0) as usize;
                let xb = ((r - 0.5).floor() as i64).min(w as i64 - 1);
                for x in xa as i64..=xb {
                    grid[y * w + x as usize] = val;
                }
            }
        }
    }
}
