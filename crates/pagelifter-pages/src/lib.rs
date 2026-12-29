//! Page geometry for an overhead capture on the dark mat: find the spread,
//! straighten it, find the spine, trace each page's top and bottom edges,
//! and flatten + crop every page.
//!
//! ## Flattening model (classical, no neural network)
//!
//! A bound page bends only across its width: it is a *generalised cylinder*
//! whose generators run parallel to the spine. With the camera looking
//! straight down from height `H`, a generator lifted to height `z` appears
//! magnified by `H / (H − z)` about the optical centre, so:
//!
//! - its top and bottom edge points share the same image column (after the
//!   spread is rotated so the spine is vertical), and points between them lie
//!   on the straight image segment joining them, evenly spaced;
//! - the *apparent* page height `d(x)` grows where the page lifts:
//!   `z(x) = H · (1 − d₀ / d(x))`, `d₀` = height where the page lies on the
//!   table;
//! - the true width along the paper is the arc length of `(X(x), z(x))`,
//!   `X = cx + (x − cx)(H − z)/H`, so text near the spine is not squeezed.
//!
//! The output is each page cropped to its edges at the scale of the table
//! plane (≈ the uncalibrated 265 ppi).
//!
//! `H` is not calibrated yet ([`CAMERA_HEIGHT_PX`]); an error in it scales
//! `z` and slightly changes the width correction, not the straightening.

use anyhow::{Context, Result, bail};
use image::{GrayImage, RgbImage};
use serde::{Deserialize, Serialize};

pub mod calib;
pub mod check;
mod grid;
mod lines;
pub mod look;
pub mod moved;
mod paper;
mod supports;
pub use calib::{Calibration, Rectify};
pub use grid::{GridFamily, GridLine, GridReport, read_grid};
pub use lines::{LineFix, straighten_text};
pub use moved::MatCheck;
pub use supports::{Holder, Support, teach};

/// Camera height above the mat, as a share of the frame's width on the
/// table: the lens's focal length over the frame width. 0.72 is the
/// ScanMax's (≈ 450 mm over a 625 mm wide view, 4700 of 6528 px) and also
/// a typical webcam's (≈ 70° across). ⚠️ UNCALIBRATED estimate.
pub const CAMERA_HEIGHT_PER_WIDTH: f32 = 4700.0 / 6528.0;
/// The width of the table the camera sees without a calibration, mm (the
/// ScanMax's ≈ 265 ppi over 6528 px).
const UNCALIBRATED_VIEW_MM: f32 = 6528.0 / 265.0 * 25.4;

/// Detection runs on the capture shrunk by this factor, so that it works
/// at about the same size whatever the camera: at least 800 px across, at
/// most ≈ 1632 (the ScanMax's 6528 px shrunk by 4). A 1280 px webcam frame
/// is not shrunk, a 1920 px one by 2, a ScanMax still or a 4K frame by 4,
/// an 8K frame by 5. Detection's sizes are in detection px, tuned at
/// ≈ 2.6 px/mm: what a ≈ 600 mm wide view gives at that size.
pub fn shrink(fw: u32) -> u32 {
    if fw >= 3200 {
        fw.div_ceil(1632).max(4)
    } else {
        (1..=4).rev().find(|s| fw / s >= 800).unwrap_or(1)
    }
}

#[cfg(test)]
#[test]
fn detection_works_at_about_the_same_size_for_any_camera() {
    for (fw, s) in [
        (640, 1),
        (1280, 1),
        (1920, 2),
        (3264, 4),
        (3840, 4),
        (6528, 4),
        (7680, 5),
        (12000, 8),
    ] {
        assert_eq!(shrink(fw), s, "{fw} px");
        if fw >= 800 {
            assert!((800..=1632).contains(&(fw / s)), "{fw} px → {}", fw / s);
        }
    }
}

/// The table scale assumed without a calibration, pixels per inch.
pub fn uncalibrated_ppi(fw: u32) -> f32 {
    fw as f32 / UNCALIBRATED_VIEW_MM * 25.4
}

/// The detection-size copy of a capture (1/[`shrink`]): what the empty-mat
/// reference and holder teaching compare.
pub fn detection_size(img: &RgbImage) -> RgbImage {
    let (w, h) = img.dimensions();
    let k = shrink(w);
    image::imageops::resize(img, w / k, h / k, image::imageops::FilterType::Triangle)
}

/// One page's geometry, in full-resolution capture pixels.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PageGeom {
    /// Top and bottom edge points of the page, paired by generator, from
    /// the outer edge to the spine (left page) or spine to outer edge.
    pub top: Vec<[f32; 2]>,
    pub bottom: Vec<[f32; 2]>,
    /// Cumulative true width along the paper at each pair (full px).
    pub arc: Vec<f32>,
    /// Flattened size in full px.
    pub width: u32,
    pub height: u32,
    /// Largest lift above the table, in full px (diagnostic).
    pub max_lift: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Spread {
    /// Rotation of the spread in the capture, degrees (clockwise positive).
    pub angle_deg: f32,
    /// The spine as a segment (top, bottom), full px; None for one page.
    pub spine: Option<[[f32; 2]; 2]>,
    /// Pages in reading order.
    pub pages: Vec<PageGeom>,
    /// Fingers / hands found over the page edges (see [`supports`]).
    #[serde(default)]
    pub supports: Vec<Support>,
    /// The camera correction the geometry is expressed in: every point
    /// above is in the *rectified* frame; `to_raw` gives the capture pixel.
    /// None: raw capture pixels.
    #[serde(default)]
    pub rectify: Option<Rectify>,
    /// [`Layout::Facing`]: the page found but left out, turned away from
    /// the camera (drawn on the capture, never made).
    #[serde(default)]
    pub left_out: Vec<PageGeom>,
    /// Share of the text on the capture lying outside the paper found,
    /// when too much of it does (see [`TEXT_INSIDE`]); else 0.
    #[serde(default)]
    pub text_outside: f32,
}

impl Spread {
    /// A point of this geometry in raw capture pixels (for drawing on the
    /// capture as shot).
    pub fn to_raw(&self, p: [f32; 2]) -> [f32; 2] {
        self.rectify.as_ref().map_or(p, |r| r.to_raw(p))
    }

    /// A move on the capture (from `a` to `b`, raw px) as an
    /// [`OutlineEdit`] move: across and down the spread, in its frame.
    pub fn work_delta(&self, a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
        let (pa, pb) = match &self.rectify {
            Some(r) => (r.from_raw(a), r.from_raw(b)),
            None => (a, b),
        };
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let (s, c) = self.angle_deg.to_radians().sin_cos();
        [c * dx + s * dy, -s * dx + c * dy]
    }

    /// Where a raw capture point lies across the spread: 0 at the left
    /// page's outer edge, 1 at the right page's (the measure of
    /// [`detect_at`]'s `spine_at`). None for one page.
    pub fn spine_fraction(&self, raw: [f32; 2]) -> Option<f32> {
        let (first, last) = (self.pages.first()?, self.pages.last()?);
        if self.pages.len() < 2 {
            return None;
        }
        let p = self.rectify.as_ref().map_or(raw, |r| r.from_raw(raw));
        let mid = |a: &[f32; 2], b: &[f32; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let l = mid(first.top.first()?, first.bottom.first()?);
        let r = mid(last.top.last()?, last.bottom.last()?);
        let (s, c) = self.angle_deg.to_radians().sin_cos();
        let along = |q: [f32; 2]| (q[0] - l[0]) * c + (q[1] - l[1]) * s;
        let span = along(r);
        (span > 1.0).then(|| along(p) / span)
    }
}

pub use pagelifter_core::{OutlineEdit, SpineEdit};

/// How the capture is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// An open book or magazine: two pages, split at the spine.
    Spread,
    /// A single sheet or page.
    Single,
    /// An open book held or tilted so that one page faces the camera: found
    /// as a spread, and only that page kept (the other, turned away, is
    /// seen at a slant and comes out stretched).
    Facing,
    /// Decided by the paper found: two pages when it is clearly wider than
    /// tall (an open book or magazine is ≈ 1.4 : 1, a page ≈ 0.7 : 1),
    /// otherwise one.
    Auto,
}

/// [`Layout::Auto`]: paper wider than this share of its height is a spread.
pub const AUTO_SPREAD_ASPECT: f32 = 1.05;

/// [`Layout::Auto`]: paper wider than this share of its median height is
/// a spread too (one page held up toward the camera looks tall).
pub const AUTO_SPREAD_USUAL: f32 = 1.2;

/// Finds the pages in a full-resolution capture.
///
/// With a camera calibration (`rect`), the work happens in the rectified
/// frame — the table seen straight down at one scale — and the result is
/// expressed in it (see [`Spread::rectify`]).
pub fn detect(img: &RgbImage, layout: Layout, rect: Option<&Rectify>) -> Result<Spread> {
    detect_with(img, layout, rect, &[])
}

/// [`detect`], also finding the taught `holders` (see [`supports::teach`]).
pub fn detect_with(
    img: &RgbImage,
    layout: Layout,
    rect: Option<&Rectify>,
    holders: &[Holder],
) -> Result<Spread> {
    detect_at(img, layout, rect, holders, None)
}

fn w_det(fw: u32) -> u32 {
    fw / shrink(fw)
}

fn h_det(fw: u32, fh: u32) -> u32 {
    fh / shrink(fw)
}

/// Of two pages, the one turned away from the camera: seen at a slant, its
/// top and bottom edges run together, which the cylinder model takes for a
/// steep lift. (Measured on hand-held shots: the page facing the camera
/// lifts 2–5 % of its height, the one turned away 50 % or more.)
fn turned_away(pages: &[PageGeom]) -> usize {
    let tilt = |p: &PageGeom| p.max_lift / p.height.max(1) as f32;
    usize::from(tilt(&pages[1]) > tilt(&pages[0]))
}

/// The spine may be put anywhere from this share of the spread to 1 − it.
pub const SPINE_LIMIT: f32 = 0.1;

/// [`detect_with`], with the spine put by hand (`spine_at`) instead of
/// found.
pub fn detect_at(
    img: &RgbImage,
    layout: Layout,
    rect: Option<&Rectify>,
    holders: &[Holder],
    spine_at: Option<SpineEdit>,
) -> Result<Spread> {
    detect_corrected(img, layout, rect, holders, spine_at, None)
}

/// [`detect_at`], with the page outline also corrected by hand (`outline`:
/// its corners put, see [`OutlineEdit`]).
pub fn detect_corrected(
    img: &RgbImage,
    layout: Layout,
    rect: Option<&Rectify>,
    holders: &[Holder],
    spine_at: Option<SpineEdit>,
    outline: Option<&OutlineEdit>,
) -> Result<Spread> {
    detect_full(
        img,
        layout,
        rect,
        holders,
        spine_at,
        outline,
        None,
        &[],
        None,
    )
}

/// The capture at detection size, rectified by `rect`, and which of its
/// pixels lie outside the camera's view.
fn detection_image(img: &RgbImage, rect: Option<&Rectify>) -> (RgbImage, Vec<u8>) {
    let (fw, fh) = img.dimensions();
    let sh = shrink(fw);
    let raw_small =
        image::imageops::resize(img, fw / sh, fh / sh, image::imageops::FilterType::Triangle);
    // Detection pixels outside the camera's view (rectified only): a hand
    // running off the photo reaches them, not the image's own border.
    let (dw, dh) = (fw / sh, fh / sh);
    let outside: Vec<u8> = match rect {
        None => vec![0; (dw * dh) as usize],
        Some(r) => {
            let k = sh as f32;
            (0..dh)
                .flat_map(|y| (0..dw).map(move |x| (x, y)))
                .map(|(x, y)| {
                    let q = r.to_raw([(x as f32 + 0.5) * k, (y as f32 + 0.5) * k]);
                    let (sx, sy) = (q[0] / k, q[1] / k);
                    (sx < 0.0 || sy < 0.0 || sx >= dw as f32 || sy >= dh as f32) as u8
                })
                .collect()
        }
    };
    let rgb = match rect {
        None => raw_small,
        Some(r) => {
            let k = sh as f32;
            RgbImage::from_fn(dw, dh, |x, y| {
                let q = r.to_raw([(x as f32 + 0.5) * k, (y as f32 + 0.5) * k]);
                let (sx, sy) = (q[0] / k, q[1] / k);
                if sx < 0.0 || sy < 0.0 || sx >= dw as f32 || sy >= dh as f32 {
                    image::Rgb([0, 0, 0]) // outside the camera's view: like the mat
                } else {
                    image::Rgb(bilinear(&raw_small, sx, sy))
                }
            })
        }
    };
    (rgb, outside)
}

/// What [`refind`] finds, in capture pixels as shot.
#[derive(Debug, Clone, PartialEq)]
pub struct Refound {
    /// Top left, top right, bottom right, bottom left.
    pub corners: [[f32; 2]; 4],
    pub spine: Option<[[f32; 2]; 2]>,
}

/// How near a corner put by hand the book found must have its own, as a
/// share of the frame's width (≈ 2 cm of a 60 cm view).
const REFIND_NEAR: f32 = 0.035;

/// Looks for the book again after some of its corners were put by hand
/// (`put`; `corners`: all four as they stand, capture pixels as shot): of
/// the shapes that could be the book, the one whose corners lie on those
/// put. The corners put stay where they are. None when no shape does.
pub fn refind(
    img: &RgbImage,
    layout: Layout,
    rect: Option<&Rectify>,
    corners: [[f32; 2]; 4],
    put: [bool; 4],
    locate: Option<Locate>,
) -> Option<Refound> {
    let k = shrink(img.width()) as f32;
    let (rgb, outside) = detection_image(img, rect);
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let det = |p: [f32; 2]| rect.map_or(p, |r| r.from_raw(p)).map(|v| v / k);
    let raw = |p: [f32; 2]| {
        let q = p.map(|v| v * k);
        rect.map_or(q, |r| r.to_raw(q))
    };
    let now = corners.map(det);
    let small = image::DynamicImage::ImageRgb8(rgb.clone()).to_luma8();
    let first = first_look(&rgb, &small, &outside);
    let model = (!paper::page_shaped(&first.book, w, h))
        .then(|| locate.and_then(|l| l()))
        .flatten()
        .and_then(|m| {
            let at = on_detection(&m, img.width(), img.height(), rect);
            located(&first, &first.book, &rgb, &outside, &at)
        });
    let shapes = [
        Some(first.book),
        model.map(|f| f.book),
        paper::from_outline(&rgb, &outside, &now),
    ];
    let (miss, best, book) = shapes
        .into_iter()
        .flatten()
        .filter(|m| paper::page_shaped(m, w, h))
        .filter_map(|m| {
            let q = corners_of(&m, w as u32, h as u32)?;
            let miss = (0..4)
                .filter(|&i| put[i])
                .map(|i| (q[i][0] - now[i][0]).hypot(q[i][1] - now[i][1]))
                .fold(0.0, f32::max);
            Some((miss, q, m))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    if miss > REFIND_NEAR * w as f32 {
        return None;
    }
    let corners = std::array::from_fn(|i| if put[i] { corners[i] } else { raw(best[i]) });
    let spine = (layout != Layout::Single)
        .then(|| spine_of(&rgb, &book, w as u32, h as u32))
        .flatten()
        .map(|s| s.map(raw));
    Some(Refound { corners, spine })
}

/// The spine of a spread's mask, top and bottom (detection px).
fn spine_of(rgb: &RgbImage, m: &[u8], w: u32, h: u32) -> Option<[[f32; 2]; 2]> {
    let angle = spread_angle(m, &vec![0; m.len()], w, h)?;
    let c = [w as f32 / 2.0, h as f32 / 2.0];
    let grey = image::DynamicImage::ImageRgb8(rgb.clone()).to_luma8();
    let work = rotate_gray(&grey, -angle, c);
    let (top, bot) = column_extents(&rotate_mask(m, w, h, -angle, c), w, h);
    let tall: Vec<f32> = top.iter().zip(&bot).map(|(t, b)| b - t).collect();
    let most = tall.iter().copied().fold(0.0, f32::max);
    let l = tall.iter().position(|&t| t > 0.5 * most)?;
    let r = tall.iter().rposition(|&t| t > 0.5 * most)?;
    if r < l + 40 {
        return None;
    }
    let (top, bot) = (smooth(&top, l, r), smooth(&bot, l, r));
    let s = find_spine(&work, &top, &bot, l, r);
    let at = |v: &[f32]| rotate_pt([s as f32, v[s]], angle, c);
    Some([at(&top), at(&bot)])
}

/// The four corners of a book's mask: top left, top right, bottom right,
/// bottom left.
fn corners_of(m: &[u8], w: u32, h: u32) -> Option<[[f32; 2]; 4]> {
    let a = spread_angle(m, &vec![0; m.len()], w, h)?;
    let c = [w as f32 / 2.0, h as f32 / 2.0];
    let (s, co) = a.sin_cos();
    let mut best = [(f32::MIN, [0.0; 2]); 4];
    for (i, _) in m.iter().enumerate().filter(|(_, v)| **v != 0) {
        let p = [(i % w as usize) as f32, (i / w as usize) as f32];
        // Along the book and down it.
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let (u, v) = (dx * co + dy * s, dy * co - dx * s);
        for (b, far) in best.iter_mut().zip([-u - v, u - v, u + v, v - u]) {
            if far > b.0 {
                *b = (far, p);
            }
        }
    }
    Some(best.map(|b| b.1))
}

/// At least this much of the text on the capture lies on the paper, or the
/// paper found is in doubt (2026-12-29, 28 shots: right outlines hold 0.98
/// or more, wrong ones 0.56 or less).
pub const TEXT_INSIDE: f32 = 0.9;

fn agrees(inside: f32) -> bool {
    inside >= TEXT_INSIDE
}

/// Share of the text (by length) on the paper `mask` or under the fingers
/// `found`; `to_det` takes a capture point to detection px. Too few lines
/// say nothing: 1.
fn text_inside(
    text: &[Vec<[f32; 2]>],
    found: &[u8],
    mask: &[u8],
    w: usize,
    h: usize,
    to_det: impl Fn([f32; 2]) -> [f32; 2],
) -> f32 {
    if text.len() < 3 {
        return 1.0;
    }
    // Dark photos leave holes in the paper; print on them is on the page.
    let mut on: Vec<u8> = mask.iter().zip(found).map(|(&m, &f)| m | f).collect();
    fill_holes(&mut on, w, h);
    let (mut n, mut of) = (0u32, 0u32);
    for p in text.iter().flatten() {
        let [x, y] = to_det(*p);
        of += 1;
        let at = x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h;
        n += (at && on[y as usize * w + x as usize] != 0) as u32;
    }
    n as f32 / of.max(1) as f32
}

/// Where the book is, asked for only when color and brightness leave it in
/// doubt (it costs seconds): a mask (white = book) over the capture, at any
/// scale of it, e.g. from pagelifter-ai's `find_book`. It need not be exact:
/// the page's edge is still traced here.
pub type Locate<'a> = &'a mut dyn FnMut() -> Option<GrayImage>;

/// A mask over the capture (any scale of it) on the detection image.
fn on_detection(m: &GrayImage, fw: u32, fh: u32, rect: Option<&Rectify>) -> Vec<u8> {
    let (mw, mh) = (m.width() as f32, m.height() as f32);
    let k = shrink(fw) as f32;
    let (sx, sy) = (mw / fw as f32, mh / fh as f32);
    (0..h_det(fw, fh))
        .flat_map(|y| (0..w_det(fw)).map(move |x| (x, y)))
        .map(|(x, y)| {
            let full = [(x as f32 + 0.5) * k, (y as f32 + 0.5) * k];
            let q = rect.map_or(full, |r| r.to_raw(full));
            let (px, py) = ((q[0] * sx) as i64, (q[1] * sy) as i64);
            (px >= 0
                && py >= 0
                && (px as f32) < mw
                && (py as f32) < mh
                && m.get_pixel(px as u32, py as u32)[0] > 127) as u8
        })
        .collect()
}

/// [`detect_corrected`], with the fingers already known: `fingers` is a
/// mask (white = finger or hand) over the capture, at any scale of it,
/// e.g. from pagelifter-ai's finger removal. It replaces the fingers this
/// crate would find by their colour; the edges are bridged under it.
/// `text`: the text lines found on the whole capture (raw pixels), by a
/// reader that knows nothing of the paper: a second witness. Text outside
/// the paper found is a doubt (`locate` is asked), and settles which of the
/// two is right when they disagree.
/// `locate`: see [`Locate`].
#[allow(clippy::too_many_arguments)]
pub fn detect_full(
    img: &RgbImage,
    layout: Layout,
    rect: Option<&Rectify>,
    holders: &[Holder],
    spine_at: Option<SpineEdit>,
    outline: Option<&OutlineEdit>,
    fingers: Option<&GrayImage>,
    text: &[Vec<[f32; 2]>],
    locate: Option<Locate>,
) -> Result<Spread> {
    if layout == Layout::Facing {
        let mut s = detect_full(
            img,
            Layout::Spread,
            rect,
            holders,
            spine_at,
            outline,
            fingers,
            text,
            locate,
        )?;
        if s.pages.len() == 2 {
            let k = turned_away(&s.pages);
            s.left_out.push(s.pages.remove(k));
        }
        return Ok(s);
    }
    let outline = outline.filter(|e| !e.is_none());
    let (fw, fh) = img.dimensions();
    let sh = shrink(fw);
    let (rgb, outside) = detection_image(img, rect);
    let small = image::DynamicImage::ImageRgb8(rgb.clone()).to_luma8();
    let (w, h) = small.dimensions();
    // ⚑ Paper = clearly brighter than the MAT, not Otsu's paper/ink split:
    // dark photos printed to the page edge (2026-12-04 magazine: grass along
    // the right page's top) fell under Otsu's threshold and the edge was
    // traced at the start of the text instead.
    let first = first_look(&rgb, &small, &outside);
    // An outline put whole says where the book is: what is paper is learned
    // from inside it, should the first look have missed part of the book.
    let mut first = first;
    if let Some(q) =
        outline.and_then(|e| Some([e.corners[0]?, e.corners[1]?, e.corners[2]?, e.corners[3]?]))
        && let Some(m) = paper::from_outline(
            &rgb,
            &outside,
            &q.map(|p| rect.map_or(p, |r| r.from_raw(p)).map(|v| v / sh as f32)),
        )
    {
        for (a, b) in first.book.iter_mut().zip(&m) {
            *a |= b;
        }
        first.sure = true;
    }
    // Fingers holding the book: found first, so that no edge is traced
    // along a finger.
    // Detection pixels per mm on the table.
    let det_px_per_mm = rect.map_or(uncalibrated_ppi(fw), |r| r.ppi) / 25.4 / sh as f32;
    // Fingers found by a model (pagelifter-ai's finger removal), in
    // capture pixels at any scale: they replace the fingers found here.
    let known: Option<Vec<u8>> = fingers.map(|m| on_detection(m, fw, fh, rect));
    let none = vec![0; (w * h) as usize];
    let paper_of = |f: &OnSurface| {
        let found = supports::find(
            &rgb,
            &f.book,
            &outside,
            holders,
            det_px_per_mm,
            known.as_deref().or(f.cover.then_some(&none[..])),
            f.surface.as_deref(),
        );
        let rest: Vec<u8> = f
            .book
            .iter()
            .zip(&found.mask)
            .map(|(&m, &s)| m & (1 - s))
            .collect();
        // The paper is what is left: its largest piece, not any fringe.
        let (lab, sizes) = supports::components(&rest, w as usize, h as usize);
        let big = (1..sizes.len()).max_by_key(|&i| sizes[i]).unwrap_or(0) as u32;
        let mask: Vec<u8> = lab.iter().map(|&l| (l == big && big != 0) as u8).collect();
        (found, mask)
    };
    let (mut found, mut mask) = paper_of(&first);
    // In doubt, a model is asked where the book is, and overrules this only
    // where the two disagree: hands holding the book also leave a doubt, and
    // they are dealt with above.
    // Text outside the paper is such a doubt too, however sure the colors.
    let inside_of = |found: &[u8], mask: &[u8]| {
        if outline.is_some() {
            return 1.0; // put by hand: not questioned
        }
        text_inside(text, found, mask, w as usize, h as usize, |p| {
            rect.map_or(p, |r| r.from_raw(p)).map(|v| v / sh as f32)
        })
    };
    let mut inside = inside_of(&found.mask, &mask);
    if (!first.sure || !agrees(inside))
        && let Some(m) = locate.and_then(|l| l())
        && let Some(f) = located(
            &first,
            &mask,
            &rgb,
            &outside,
            &on_detection(&m, fw, fh, rect),
        )
    {
        let (found2, mask2) = paper_of(&f);
        let inside2 = inside_of(&found2.mask, &mask2);
        // The text decides, when it is clearly for the first.
        if inside2 >= inside || agrees(inside2) {
            (found, mask, inside) = (found2, mask2, inside2);
            first = f;
        }
    }
    let cover = first.cover;
    // A cloth cover showing beyond the pages is bright like paper but
    // strongly coloured: peeled off, or the edge would be traced along it
    // and the text sheared where it steps out (2026-12-06, yellow cover).
    // (The angle is still measured from the outline with the cover: the
    // cover is square to the pages, and the peel leaves hands ragged.)
    let peeled = if cover {
        mask.clone()
    } else {
        peel_cloth(&rgb, &mask, w as usize, h as usize)
    };
    if let Ok(dir) = std::env::var("PAGELIFTER_DEBUG_SUPPORTS") {
        let img = GrayImage::from_fn(w, h, |x, y| {
            image::Luma([peeled[(y * w + x) as usize] * 255])
        });
        let _ = img.save(std::path::Path::new(&dir).join("page_mask.png"));
    }
    let angle = spread_angle(&mask, &found.mask, w, h).context("no paper found on the mat")?;
    let c = [w as f32 / 2.0, h as f32 / 2.0];
    // Work image: rotated so the spine is vertical.
    let work = rotate_gray(&small, -angle, c);
    let wmask = rotate_mask(&peeled, w, h, -angle, c);
    let wsup = rotate_mask(&found.mask, w, h, -angle, c);
    let (mut top, mut bot) = column_extents(&wmask, w, h);
    let traced = (top.clone(), bot.clone());
    // How far inside the edge the crop is taken (detection px).
    let (mut in_top, mut in_bot) = (1.0, 1.0);
    // Where the cover was peeled off above (or below) the page, the edge
    // left lies a few pixels inside the edge beside it (the cloth lies
    // over the page's edge), and that step bent the text (2026-12-06,
    // 0023: "CRAFTS" stepped up where the cover began).
    {
        let unpeeled = rotate_mask(&mask, w, h, -angle, c);
        let (top0, bot0) = column_extents(&unpeeled, w, h);
        let peeled_top: Vec<bool> = (0..w as usize)
            .map(|x| bot[x] > top[x] && top[x] - top0[x] > 2.0)
            .collect();
        let peeled_bot: Vec<bool> = (0..w as usize)
            .map(|x| bot[x] > top[x] && bot0[x] - bot[x] > 2.0)
            .collect();
        // The cloth lies over the page's edge there, so the joined edge
        // runs under it and the cover showed along the crop. The whole edge
        // goes in by the step instead, which keeps its shape (stopping
        // short at the cloth alone made the step again), and a pixel more
        // for the cloth's shadow along the seam.
        let more = |d: f32| if d > 0.0 { d + 1.0 } else { 0.0 };
        in_top += more(join_steps(&mut top, &peeled_top, &bot));
        in_bot += more(join_steps(&mut bot, &peeled_bot, &top));
    }
    // Where a finger covers an edge, the edge is bridged from its
    // neighbours instead of following the finger.
    let (wu, hu) = (w as usize, h as usize);
    let covered = |x: usize, rows: std::ops::Range<usize>| {
        rows.into_iter().any(|y| y < hu && wsup[y * wu + x] == 1)
    };
    // Only columns with paper in them: a hand beside the page has none.
    // A real amount of it: the thin rim left beside a hand taken out of
    // the paper counted, and the edges were bridged across the hand
    // (2026-12-06, img0016: the crop reached into the mat).
    let least = (0..wu).map(|x| bot[x] - top[x]).fold(0.0, f32::max) * 0.1;
    let paper = |x: usize| bot[x] - top[x] > least;
    let bad_top: Vec<bool> = (0..wu)
        .map(|x| paper(x) && covered(x, 0..top[x] as usize + 3))
        .collect();
    let bad_bot: Vec<bool> = (0..wu)
        .map(|x| paper(x) && covered(x, (bot[x] as usize).saturating_sub(3)..hu))
        .collect();
    let anchor: Vec<bool> = (0..wu).map(paper).collect();
    bridge(&mut top, &bad_top, &anchor);
    bridge(&mut bot, &bad_bot, &anchor);
    // ⚑ Where print as dark as the mat runs to the paper's edge, the edge
    // is traced into the page and out again: a notch (2026-12-07, b1354
    // 0002: the cover's dark grass took 300 px off its bottom edge, and
    // the page came out a strip). A paper edge never does that; bridged.
    let reach = (0..wu).map(|x| bot[x] - top[x]).fold(0.0, f32::max);
    let notch_top = notches(&top, &anchor, 1.0, reach);
    let notch_bot = notches(&bot, &anchor, -1.0, reach);
    bridge(&mut top, &notch_top, &anchor);
    bridge(&mut bot, &notch_bot, &anchor);
    let tall: Vec<f32> = (0..w as usize)
        .map(|x| (bot[x] - top[x]).max(0.0))
        .collect();
    let maxh = tall.iter().copied().fold(0.0, f32::max);
    if maxh < h as f32 * 0.2 {
        bail!("paper too small to be a page");
    }
    let x_l = tall.iter().position(|&t| t > 0.5 * maxh).unwrap();
    let x_r = tall.iter().rposition(|&t| t > 0.5 * maxh).unwrap();
    // Trim the rounded corners / page-stack slopes at the outer edges.
    let inset = ((x_r - x_l) as f32 * 0.004).ceil() as usize + 1;
    if x_r < x_l + 2 * inset + 10 {
        bail!("page too narrow");
    }
    let (x_l, x_r) = (x_l + inset, x_r - inset);
    // One detection pixel inside the edge: the outermost row is a blend of
    // paper and mat and showed as a dark line along the crop.
    let mut top_s: Vec<f32> = smooth(&top, x_l, x_r).iter().map(|v| v + in_top).collect();
    let mut bot_s: Vec<f32> = smooth(&bot, x_l, x_r).iter().map(|v| v - in_bot).collect();
    // Automatic: from the paper as found, so that an outline corrected by
    // hand does not change how many pages there are.
    let two = match layout {
        Layout::Single => false,
        Layout::Spread | Layout::Facing => true,
        Layout::Auto => {
            // Also against the paper's usual height: a page held up to the
            // camera looks far taller than the one on the table, and the
            // tallest made a spread look like one page (2026-12-07, b2117
            // 0012–0014: 0.85–1.05 by the tallest, 1.34–1.53 by the median).
            let mut t: Vec<f32> = tall[x_l..=x_r].to_vec();
            t.sort_by(f32::total_cmp);
            let usual = t[t.len() / 2];
            let span = (x_r - x_l) as f32;
            span > AUTO_SPREAD_ASPECT * maxh || span > AUTO_SPREAD_USUAL * usual
        }
    };
    let k = sh as f32;
    let to_full = |p: [f32; 2]| {
        let q = rotate_pt(p, angle, c);
        [q[0] * k, q[1] * k]
    };
    // A point of the capture as shot, in the work image.
    let to_work = |raw: [f32; 2]| {
        let q = rect.map_or(raw, |r| r.from_raw(raw));
        rotate_pt([q[0] / k, q[1] / k], -angle, c)
    };
    // Each outer side's column where it meets the top edge and where it
    // meets the bottom edge: the same when found, apart when its corners
    // were put by hand.
    let (side_t, side_b) = match outline {
        Some(e) => correct_outline(e, &to_work, &mut top_s, &mut bot_s, x_l, x_r, h)?,
        None => ([x_l, x_r], [x_l, x_r]),
    };

    // The spine likewise: its column at the top edge and at the bottom.
    let spine: Option<[usize; 2]> = match two {
        false => None,
        true => Some(match spine_at {
            Some(SpineEdit::Share(f)) => {
                let f = f.clamp(SPINE_LIMIT, 1.0 - SPINE_LIMIT);
                let at = |s: [usize; 2]| s[0] + ((s[1] - s[0]) as f32 * f).round() as usize;
                [at(side_t), at(side_b)]
            }
            Some(SpineEdit::Ends { top: t, bottom: b }) => {
                let within = |x: f32, s: [usize; 2]| {
                    let m = (s[1] - s[0]) as f32 * SPINE_LIMIT;
                    x.clamp(s[0] as f32 + m, s[1] as f32 - m).round() as usize
                };
                [within(to_work(t)[0], side_t), within(to_work(b)[0], side_b)]
            }
            None => {
                let s = find_spine(
                    &work,
                    &top_s,
                    &bot_s,
                    side_t[0].max(side_b[0]),
                    side_t[1].min(side_b[1]),
                );
                [s, s]
            }
        }),
    };
    let split = |side: [usize; 2], s: Option<usize>| match s {
        Some(s) => vec![(side[0], s), (s, side[1])],
        None => vec![(side[0], side[1])],
    };
    // Each page's columns along the top edge and along the bottom edge.
    let mut ranges_t = split(side_t, spine.map(|s| s[0]));
    let mut ranges_b = split(side_b, spine.map(|s| s[1]));
    // Each page's top and bottom edge: what sticks out beyond the page
    // itself (the pages under it, a cover) only ever lies outside it, so
    // the edge is the inner side of one smooth curve (2026-12-06: the
    // pages beneath showing above the top page made a step, and the text
    // was sheared there).
    // An outline corrected by hand is taken as drawn.
    if outline.is_none() {
        for &(a, b) in &ranges_t {
            inner_edge(&mut top_s, &top, a, b, 1.0);
        }
        for &(a, b) in &ranges_b {
            inner_edge(&mut bot_s, &bot, a, b, -1.0);
        }
    }
    // The page stack showing at a page's outer side: trimmed off, from
    // the capture at full size (its edges are a few pixels apart).
    if outline.is_none() {
        let luma = |p: [f32; 2]| {
            let q = to_full(p);
            let q = rect.map_or(q, |r| r.to_raw(q));
            let [r, g, b] = bilinear(img, q[0], q[1]);
            0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32
        };
        let last = ranges_t.len() - 1;
        let (a, b) = (ranges_t[0].0, ranges_t[last].1);
        let span = (b - a) as f32 / ranges_t.len() as f32;
        let at = |x: f32| (top_s[x as usize], bot_s[x as usize]);
        let mut cut_l = stack_strip(&luma, &at, a as f32, 1.0, span, k);
        let mut cut_r = stack_strip(&luma, &at, b as f32, -1.0, span, k);
        // ⚑ Checked against the book itself: the two outer margins of a
        // spread are printed alike. A pile of pages fanned out wider than
        // the stack trim reaches (a few faint edges, 100–300 px apart, at
        // the back of a thick book) left one page's outer margin up to 3.5
        // times the other's (2026-12-09, carpentry book pp. 132–133: 459 vs
        // 131 px). The wider side is then cut at the straight edge in it
        // that brings its margin nearest the other's.
        if last == 1 {
            let l = outer_side(&luma, &at, (a + cut_l) as f32, 1.0, span, k);
            let r = outer_side(&luma, &at, (b - cut_r) as f32, -1.0, span, k);
            if let (Some(l), Some(r)) = (l, r) {
                cut_l += l.trim_to(r.margin, k);
                cut_r += r.trim_to(l.margin, k);
            }
        }
        for r in [&mut ranges_t, &mut ranges_b] {
            r[0].0 += cut_l;
            r[last].1 -= cut_r;
        }
    }
    // A page's edge is one smooth curve, sharp only at its corners and at
    // the spine: what the tracing adds on top (the ragged seam of a cloth
    // cover, the paper's fibres) wobbled the outline by a millimetre and
    // the text with it (2026-12-06, 0025).
    if outline.is_none() {
        let spine_end = |i: usize, n: usize| match (n, i) {
            (1, _) => None,
            (_, 0) => Some(true),
            _ => Some(false),
        };
        for (v, inward, ranges) in [(&mut top_s, 1.0, &ranges_t), (&mut bot_s, -1.0, &ranges_b)] {
            let mut ends = Vec::new();
            for (i, &(a, b)) in ranges.iter().enumerate() {
                let f = fair_edge(v, a, b, spine_end(i, ranges.len()), inward);
                ends.push((a, b, f));
            }
            for (a, _, f) in &ends {
                v[*a..*a + f.len()].copy_from_slice(f);
            }
            // Both pages meet at the spine.
            if let [(_, s, l), (_, _, r)] = &ends[..] {
                v[*s] = (l[l.len() - 1] + r[0]) / 2.0;
            }
        }
    }
    // The edges at each step, in the work image (rotated, detection px):
    // as traced, joined and bridged, and as used.
    // The text lines found on the capture, in the work image.
    let text_w: Vec<Vec<[f32; 2]>> = text
        .iter()
        .map(|l| {
            l.iter()
                .map(|&p| {
                    let q = rect.map_or(p, |r| r.from_raw(p));
                    rotate_pt([q[0] / k, q[1] / k], -angle, c)
                })
                .collect()
        })
        .collect();
    if let Ok(f) = std::env::var("PAGELIFTER_DEBUG_EDGES") {
        let dump = format!(
            "{{\"angle\":{angle},\"c\":{c:?},\"ranges\":{ranges_t:?},\"ranges_bottom\":{ranges_b:?},\"traced\":[{:?},{:?}],\"joined\":[{top:?},{bot:?}],\"used\":[{top_s:?},{bot_s:?}],\"text\":{text_w:?}}}",
            traced.0, traced.1
        )
        .replace('(', "[")
        .replace(')', "]");
        let _ = std::fs::write(f, dump);
    }
    // ⚑ Both pages of a spread are the same physical height, but one may
    // never touch the table (2026-12-04 magazine: the arched left page came
    // out 3 % taller, 2975 vs 2892 px — ≈ 13 mm of lift at H ≈ 450 mm). So
    // the flattest page's on-the-table height is the reference for both;
    // the other page is then correctly seen as lifted everywhere.
    for &(a, b) in ranges_t.iter().chain(&ranges_b) {
        if b <= a + 10 {
            bail!("page too narrow");
        }
    }
    let gens: Vec<Vec<Generator>> = ranges_t
        .iter()
        .zip(&ranges_b)
        .map(|(&t, &b)| generators(&top_s, &bot_s, t, b))
        .collect();
    let d0 = gens
        .iter()
        .map(|g| table_height(g))
        .fold(f32::MAX, f32::min);
    let pages = gens
        .iter()
        .map(|g| page_geom(g, c[0], d0, &to_full, fw))
        .collect::<Result<Vec<_>>>()?;
    let kk = k * k;
    Ok(Spread {
        angle_deg: angle.to_degrees(),
        spine: spine.map(|[st, sb]| {
            [
                to_full([st as f32, top_s[st]]),
                to_full([sb as f32, bot_s[sb]]),
            ]
        }),
        pages,
        supports: found
            .supports
            .into_iter()
            .map(|(outline, fill, on_page)| Support {
                outline: outline.iter().map(|p| [p[0] * k, p[1] * k]).collect(),
                fill,
                on_page_area: on_page as f32 * kk,
            })
            .collect(),
        rectify: rect.cloned(),
        left_out: Vec::new(),
        text_outside: if agrees(inside) { 0.0 } else { 1.0 - inside },
    })
}

/// Applies the outline corrected by hand to the edges found (detection
/// px, work image): beyond the outline found its edges are held level, and
/// each edge is moved, by amounts going from its left to its right end, so
/// that it runs through its corners. A corner not put stays where it was
/// found. Returns each outer side's column at the top edge and at the
/// bottom edge.
fn correct_outline(
    e: &OutlineEdit,
    to_work: &dyn Fn([f32; 2]) -> [f32; 2],
    top: &mut [f32],
    bot: &mut [f32],
    x_l: usize,
    x_r: usize,
    h: u32,
) -> Result<([usize; 2], [usize; 2])> {
    let w = top.len();
    let col = |v: f32| (v.round().max(0.0) as usize).min(w - 1);
    let (tl, bl, tr, br) = (top[x_l], bot[x_l], top[x_r], bot[x_r]);
    for x in 0..w {
        if x < x_l {
            (top[x], bot[x]) = (tl, bl);
        } else if x > x_r {
            (top[x], bot[x]) = (tr, br);
        }
    }
    let found = [
        [x_l as f32, tl],
        [x_r as f32, tr],
        [x_r as f32, br],
        [x_l as f32, bl],
    ];
    let p: Vec<[f32; 2]> = (0..4)
        .map(|i| e.corners[i].map_or(found[i], to_work))
        .collect();
    let (st, sb) = ([col(p[0][0]), col(p[1][0])], [col(p[3][0]), col(p[2][0])]);
    if st[1] < st[0] + 20 || sb[1] < sb[0] + 20 {
        bail!("the outline put by hand is too narrow");
    }
    let through = |v: &mut [f32], [a, b]: [usize; 2], ya: f32, yb: f32| {
        let (da, db) = (ya - v[a], yb - v[b]);
        let span = (b - a) as f32;
        for (x, y) in v.iter_mut().enumerate() {
            let u = ((x as f32 - a as f32) / span).clamp(0.0, 1.0);
            *y = (*y + da + (db - da) * u).clamp(0.0, h as f32 - 1.0);
        }
    };
    through(top, st, p[0][1], p[1][1]);
    through(bot, sb, p[3][1], p[2][1]);
    let (a, b) = (st[0].min(sb[0]), st[1].max(sb[1]));
    if (a..=b).any(|x| bot[x] < top[x] + 20.0) {
        bail!("the outline put by hand has its top below its bottom");
    }
    Ok((st, sb))
}

/// A straight line across the paper from its top edge to its bottom edge
/// (work image, detection px): the page is flat along it.
type Generator = ([f32; 2], [f32; 2]);

/// A page's generators, one per column: from its one side to its other,
/// along the top edge over `t` (columns) and along the bottom edge over
/// `b`. Upright when the page's sides and spine are; at a slant where a
/// side or the spine was put at one (by hand).
fn generators(top: &[f32], bot: &[f32], t: (usize, usize), b: (usize, usize)) -> Vec<Generator> {
    let n = (t.1 - t.0).max(b.1 - b.0).max(1);
    let at = |v: &[f32], x: f32| {
        let i = (x.floor().max(0.0) as usize).min(v.len() - 2);
        let f = (x - i as f32).clamp(0.0, 1.0);
        v[i] + (v[i + 1] - v[i]) * f
    };
    let lerp = |r: (usize, usize), s: f32| r.0 as f32 + (r.1 - r.0) as f32 * s;
    (0..=n)
        .map(|i| {
            let s = i as f32 / n as f32;
            let (xt, xb) = (lerp(t, s), lerp(b, s));
            ([xt, at(top, xt)], [xb, at(bot, xb)])
        })
        .collect()
}

/// The apparent length of a generator: how tall the page looks there.
fn apparent(g: &Generator) -> f32 {
    let (dx, dy) = (g.1[0] - g.0[0], g.1[1] - g.0[1]);
    (dx * dx + dy * dy).sqrt().max(1.0)
}

/// d₀: the apparent height where the page lies on the table — a low
/// percentile of its apparent height, ignoring the last few % at each end
/// (corners, gutter notch).
fn table_height(g: &[Generator]) -> f32 {
    let d: Vec<f32> = g.iter().map(apparent).collect();
    let n = d.len();
    let mut core: Vec<f32> = d[n * 3 / 100..n - n * 3 / 100].to_vec();
    core.sort_by(f32::total_cmp);
    core[core.len() / 20]
}

fn page_geom(
    g: &[Generator],
    cx: f32,
    d0: f32,
    to_full: &dyn Fn([f32; 2]) -> [f32; 2],
    fw: u32,
) -> Result<PageGeom> {
    let k = shrink(fw) as f32;
    let hs = CAMERA_HEIGHT_PER_WIDTH * fw as f32 / k;
    let d: Vec<f32> = g.iter().map(apparent).collect();
    // ⚑ The apparent height moves in whole detection pixels, and one pixel
    // of it is ≈ 1.6 px of lift: summed into the arc length, each step
    // stretched its column up to 2× — bands of wide, "bold" letters down
    // the page (2026-12-04 magazine). The paper surface is smooth: smooth
    // the height well (≈ Gaussian, σ ≈ 8 det px) before lift and width.
    // Even smoothed, a step in a traced edge (13 px where the top edge
    // crosses the white gap between two photos) left a band of 10 %
    // stretch. A bound page's lift is a smooth curve: a robust low-order
    // polynomial is fitted instead, so steps and dents can't bend it.
    let d = robust_poly(&d, 4);
    let z: Vec<f32> = d
        .iter()
        .map(|&di| (hs * (1.0 - d0 / di)).max(0.0))
        .collect();
    let mut arc = vec![0f32];
    let mut prev = None;
    for (i, gi) in g.iter().enumerate() {
        let x = (gi.0[0] + gi.1[0]) / 2.0;
        let xt = cx + (x - cx) * (hs - z[i]) / hs;
        if let Some((px, pz)) = prev {
            let (dx, dz): (f32, f32) = (xt - px, z[i] - pz);
            let last = *arc.last().unwrap();
            arc.push(last + (dx * dx + dz * dz).sqrt());
        }
        prev = Some((xt, z[i]));
    }
    Ok(PageGeom {
        top: g.iter().map(|p| to_full(p.0)).collect(),
        bottom: g.iter().map(|p| to_full(p.1)).collect(),
        width: (arc.last().unwrap() * k).round() as u32,
        height: (d0 * k).round() as u32,
        arc: arc.iter().map(|s| s * k).collect(),
        max_lift: z.iter().copied().fold(0.0, f32::max) * k,
    })
}

/// Renders one flattened, cropped page from the full-resolution capture,
/// with the given supports painted out in their paper colour. `rect` must
/// be the frame the geometry is in ([`Spread::rectify`]); the capture is
/// read through it in this same pass.
pub fn flatten(
    img: &RgbImage,
    g: &PageGeom,
    paint_out: &[Support],
    rect: Option<&Rectify>,
) -> RgbImage {
    let (ow, oh) = (g.width.max(1), g.height.max(1));
    // Support lookup at detection resolution: 0 = none, else index + 1.
    let sh = shrink(img.width());
    let (gw, gh) = (
        (img.width() / sh).max(1) as usize,
        (img.height() / sh).max(1) as usize,
    );
    let mut grid = vec![0u8; if paint_out.is_empty() { 0 } else { gw * gh }];
    for (i, s) in paint_out.iter().take(254).enumerate() {
        let poly: Vec<[f32; 2]> = s
            .outline
            .iter()
            .map(|p| [p[0] / sh as f32, p[1] / sh as f32])
            .collect();
        supports::raster(&poly, &mut grid, gw, gh, i as u8 + 1);
    }
    let paint = |x: f32, y: f32| -> Option<[u8; 3]> {
        if grid.is_empty() || x < 0.0 || y < 0.0 {
            return None;
        }
        let (gx, gy) = ((x / sh as f32) as usize, (y / sh as f32) as usize);
        if gx >= gw || gy >= gh {
            return None;
        }
        match grid[gy * gw + gx] {
            0 => None,
            v => Some(paint_out[v as usize - 1].fill),
        }
    };
    let mut out = RgbImage::new(ow, oh);
    let total = *g.arc.last().unwrap();
    // For each output column: the generator (top and bottom point).
    let cols: Vec<([f32; 2], [f32; 2])> = (0..ow)
        .map(|i| {
            let s = (i as f32 + 0.5) / ow as f32 * total;
            let k = g.arc.partition_point(|&v| v < s).clamp(1, g.arc.len() - 1);
            let seg = (g.arc[k] - g.arc[k - 1]).max(1e-6);
            let f = ((s - g.arc[k - 1]) / seg).clamp(0.0, 1.0);
            let l = |p: &[[f32; 2]]| {
                [
                    p[k - 1][0] + (p[k][0] - p[k - 1][0]) * f,
                    p[k - 1][1] + (p[k][1] - p[k - 1][1]) * f,
                ]
            };
            (l(&g.top), l(&g.bottom))
        })
        .collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let rows_per = (oh as usize).div_ceil(threads);
    let stride = ow as usize * 3;
    let buf: &mut [u8] = &mut out;
    std::thread::scope(|sc| {
        for (ci, chunk) in buf.chunks_mut(rows_per * stride).enumerate() {
            let cols = &cols;
            let paint = &paint;
            sc.spawn(move || {
                for (r, row) in chunk.chunks_mut(stride).enumerate() {
                    let j = ci * rows_per + r;
                    let v = (j as f32 + 0.5) / oh as f32;
                    for (i, (t, b)) in cols.iter().enumerate() {
                        let x = t[0] + (b[0] - t[0]) * v;
                        let y = t[1] + (b[1] - t[1]) * v;
                        let v = paint(x, y).unwrap_or_else(|| match rect {
                            None => bilinear(img, x, y),
                            Some(r) => {
                                let q = r.to_raw([x, y]);
                                bilinear(img, q[0], q[1])
                            }
                        });
                        row[i * 3..i * 3 + 3].copy_from_slice(&v);
                    }
                }
            });
        }
    });
    out
}

fn bilinear(img: &RgbImage, x: f32, y: f32) -> [u8; 3] {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let (x, y) = (x - 0.5, y - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let px = |xx: i64, yy: i64| {
        img.get_pixel(xx.clamp(0, w - 1) as u32, yy.clamp(0, h - 1) as u32)
            .0
    };
    let (a, b, c, d) = (
        px(x0, y0),
        px(x0 + 1, y0),
        px(x0, y0 + 1),
        px(x0 + 1, y0 + 1),
    );
    let mut o = [0u8; 3];
    for k in 0..3 {
        let v = a[k] as f32 * (1.0 - fx) * (1.0 - fy)
            + b[k] as f32 * fx * (1.0 - fy)
            + c[k] as f32 * (1.0 - fx) * fy
            + d[k] as f32 * fx * fy;
        o[k] = v.round().clamp(0.0, 255.0) as u8;
    }
    o
}

/// A grey level just above the mat: the median of the frame's outer 3 %
/// border (the mat surrounds the paper), plus a margin for its noise,
/// capped at Otsu's level in case the paper fills the frame.
fn mat_threshold(g: &GrayImage) -> u8 {
    let (w, h) = g.dimensions();
    let (bx, by) = ((w * 3 / 100).max(1), (h * 3 / 100).max(1));
    let mut ring: Vec<u8> = g
        .enumerate_pixels()
        .filter(|(x, y, _)| *x < bx || *y < by || *x >= w - bx || *y >= h - by)
        .map(|(_, _, p)| p[0])
        .collect();
    ring.sort_unstable();
    let mat = ring[ring.len() / 2];
    // Noise as the median absolute deviation: an arm reaching in from the
    // frame edge must not raise the level (a high percentile did).
    let mut dev: Vec<u8> = ring.iter().map(|&v| v.abs_diff(mat)).collect();
    dev.sort_unstable();
    let mad = dev[dev.len() / 2] as u16;
    let thr = mat.saturating_add((mad * 6).clamp(14, 60) as u8);
    thr.min(otsu(g))
}

/// A book found on the table or mat.
struct OnSurface {
    book: Vec<u8>,
    /// The surface's own pixels (None: a dark mat, darker than any paper).
    surface: Option<Vec<u8>>,
    /// A closed book or the like, not white paper: of any color, so what
    /// is skin-colored or strongly colored on it is no hand and no cloth.
    cover: bool,
    /// Told apart from the surface beyond doubt; else [`Locate`] is asked.
    sure: bool,
}

/// Median brightness of the frame's border above which the book lies on
/// a light surface (a table, a sheet), not a dark mat (≈ 20–40).
const LIGHT_SURFACE: u8 = 80;

/// On a light or patterned surface, the paper as the largest region of
/// colours not seen around the frame's border (`None` on a dark mat, where
/// paper is simply brighter). The border's colours are counted in a
/// coarse RGB histogram, spread to neighbouring bins so the surface's
/// grain and shading are covered; a pixel whose colour is rare there is
/// the book. Holes (print, pictures) are filled. Also the surface's own
/// pixels (colours common around the border).
fn not_surface(rgb: &RgbImage, outside: &[u8]) -> Option<OnSurface> {
    const B: usize = 16; // bins per channel
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let (bx, by) = ((w * 3 / 100).max(1), (h * 3 / 100).max(1));
    let in_ring = |x: usize, y: usize| x < bx || y < by || x >= w - bx || y >= h - by;
    let bin = |p: &image::Rgb<u8>| {
        let q = |v: u8| v as usize * B / 256;
        (q(p[0]) * B + q(p[1])) * B + q(p[2])
    };
    let mut lum: Vec<u8> = Vec::new();
    let mut hist = vec![0f32; B * B * B];
    let mut n = 0f32;
    for (x, y, p) in rgb.enumerate_pixels() {
        let (x, y) = (x as usize, y as usize);
        if in_ring(x, y) && outside[y * w + x] == 0 {
            lum.push(((p[0] as u16 * 3 + p[1] as u16 * 6 + p[2] as u16) / 10) as u8);
            hist[bin(p)] += 1.0;
            n += 1.0;
        }
    }
    if lum.is_empty() {
        return None;
    }
    lum.sort_unstable();
    let level = lum[lum.len() / 2];
    if level < LIGHT_SURFACE {
        return None;
    }
    // Paper of a colour like the surface's differs in brightness: brighter
    // than nearly all of it (white on a grey table) or darker (cream on a
    // white one). Percentiles, not a spread about the median: a table lit
    // from one side is a ramp, and paper sits inside a median ± k·MAD band.
    let pct = |q: usize| lum[(lum.len() - 1) * q / 1000];
    let (dark, bright) = (pct(5).saturating_sub(10), pct(995).saturating_add(10));
    // Spread each bin over its 3×3×3 neighbours.
    let mut seen = vec![0f32; B * B * B];
    for r in 0..B {
        for g in 0..B {
            for b in 0..B {
                let v = hist[(r * B + g) * B + b];
                if v == 0.0 {
                    continue;
                }
                for dr in r.saturating_sub(1)..=(r + 1).min(B - 1) {
                    for dg in g.saturating_sub(1)..=(g + 1).min(B - 1) {
                        for db in b.saturating_sub(1)..=(b + 1).min(B - 1) {
                            seen[(dr * B + dg) * B + db] += v;
                        }
                    }
                }
            }
        }
    }
    // A colour making up under 0.2 % of the border is not the surface.
    let rare = n * 0.002;
    let fg: Vec<u8> = rgb
        .pixels()
        .zip(outside)
        .map(|(p, &o)| {
            let y = ((p[0] as u16 * 3 + p[1] as u16 * 6 + p[2] as u16) / 10) as u8;
            (o == 0 && (seen[bin(p)] < rare || y > bright || y < dark)) as u8 * 255
        })
        .collect();
    let surface: Vec<u8> = fg.iter().map(|&v| (v == 0) as u8).collect();
    let g = GrayImage::from_raw(w as u32, h as u32, fg)?;
    let mut m = largest_component(&g, 127);
    fill_holes(&mut m, w, h);
    // Paper the table's own colour (white on white): what was found is the
    // print alone. Then the page is found by its edge instead.
    if paper_like_surface(rgb, &m, &seen, rare, (dark, bright), bin)
        && let Some(e) = by_edges(rgb, outside, &in_ring)
    {
        // Edges in the table's own pattern can make a shape of their own.
        if !paper::page_shaped(&e, w, h)
            && let Some(p) = paper::from_middle(rgb, outside)
        {
            return Some(OnSurface {
                surface: Some(not_in(&surface, &p)),
                book: p,
                cover: true,
                sure: false,
            });
        }
        let surface = e.iter().map(|&v| 1 - v).collect();
        return Some(OnSurface {
            book: e,
            surface: Some(surface),
            cover: false,
            sure: false,
        });
    }
    // What was found is part of the book, not always all of it. (It is kept:
    // it also holds the hands, which are looked for next.)
    let whole = paper::by_hue(rgb, outside, &m);
    if whole.is_none()
        && small(&m)
        && let Some(p) = paper::from_middle(rgb, outside)
    {
        return Some(OnSurface {
            surface: Some(not_in(&surface, &p)),
            book: p,
            cover: true,
            sure: false,
        });
    }
    let sure = whole.is_some();
    if let Some(p) = whole {
        for (a, b) in m.iter_mut().zip(&p) {
            *a |= b;
        }
    }
    let surface = not_in(&surface, &m);
    Some(OnSurface {
        book: m,
        surface: Some(surface),
        cover: false,
        sure,
    })
}

/// Two masks of the book agree from this overlap (shared ÷ joined area).
const MODEL_AGREES: f32 = 0.85;

/// Nor does it agree when a solid piece this large (of the book's area) was
/// taken for paper where the model sees no book. 2026-12-29, blank pages
/// beside a lamp's reflection: 0.11 or more with 86 % overlap; right ones,
/// hands and all, 0.04 or less.
const MODEL_BEYOND: f32 = 0.06;

/// The book as color and brightness tell it.
fn first_look(rgb: &RgbImage, small: &GrayImage, outside: &[u8]) -> OnSurface {
    if let Some(f) = not_surface(rgb, outside) {
        return f;
    }
    // On a dark surface paper is what is brighter. In doubt when that does
    // not have the shape of a page: a reflection beside it, or a hand.
    let book = largest_component(small, mat_threshold(small));
    OnSurface {
        sure: paper::page_shaped(&book, rgb.width() as usize, rgb.height() as usize),
        surface: colored(rgb, outside).then(|| {
            let not = book.iter().zip(outside);
            not.map(|(&b, &o)| (b == 0 && o == 0) as u8).collect()
        }),
        book,
        cover: false,
    }
}

/// Whether a dark surface has a color of its own (wood, cloth), not black
/// or gray like a mat. ⚑ Known to be the surface's, or the page's blurred
/// edge, half paper and half wood, is taken for fingers all round the book
/// (2026-12-29: "12 fingers" and, on a synthetic picture, no page at all).
fn colored(rgb: &RgbImage, outside: &[u8]) -> bool {
    let (w, h) = rgb.dimensions();
    let (bx, by) = ((w * 3 / 100).max(1), (h * 3 / 100).max(1));
    let mut c: Vec<u8> = rgb
        .enumerate_pixels()
        .zip(outside)
        .filter(|((x, y, _), o)| **o == 0 && (*x < bx || *y < by || *x >= w - bx || *y >= h - by))
        .map(|((_, _, p), _)| p.0.iter().max().unwrap() - p.0.iter().min().unwrap())
        .collect();
    c.sort_unstable();
    c.get(c.len() / 2).is_some_and(|&v| v > 20)
}

/// The first look `f`, which ended with the paper `mask`, put right by where
/// a model sees the book (`at`). None when there is nothing to put right:
/// they agree, or the model's answer is no book.
///
/// ⚑ 2026-12-29: a lamp's reflection on a wooden table, white like paper and
/// touching the book, was taken for the page (6 of 6 shots).
fn located(
    f: &OnSurface,
    mask: &[u8],
    rgb: &RgbImage,
    outside: &[u8],
    at: &[u8],
) -> Option<OnSurface> {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let (same, beyond) = (paper::overlap(mask, at), paper::beyond(mask, at, w, h));
    if std::env::var_os("PAGELIFTER_DEBUG_SUPPORTS").is_some() {
        eprintln!("model overlap {same:.3}, solid beyond {beyond:.4}");
    }
    if !f.cover && same > MODEL_AGREES && beyond < MODEL_BEYOND {
        return None;
    }
    let book = paper::located(rgb, outside, &f.book, at, f.cover)?;
    // What lies outside the book now is the surface, whatever its color.
    let surface = (0..book.len())
        .map(|i| {
            let own = f.surface.as_ref().is_some_and(|s| s[i] != 0);
            (book[i] == 0 && outside[i] == 0 && (own || at[i] == 0)) as u8
        })
        .collect();
    Some(OnSurface {
        book,
        surface: Some(surface),
        cover: f.cover,
        sure: true,
    })
}

/// The surface's pixels that are not in the book `m`.
fn not_in(surface: &[u8], m: &[u8]) -> Vec<u8> {
    surface.iter().zip(m).map(|(&s, &p)| s & (1 - p)).collect()
}

/// Too little of the frame to be the book.
fn small(m: &[u8]) -> bool {
    m.iter().filter(|&&v| v != 0).count() * 20 < m.len()
}

/// Whether the paper inside `m`'s bounds is of a colour common around the
/// border and inside its brightness band: the colour test then found only
/// the print, not the paper.
fn paper_like_surface(
    rgb: &RgbImage,
    m: &[u8],
    seen: &[f32],
    rare: f32,
    band: (u8, u8),
    bin: impl Fn(&image::Rgb<u8>) -> usize,
) -> bool {
    let w = rgb.width() as usize;
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for (i, _) in m.iter().enumerate().filter(|(_, v)| **v != 0) {
        let (x, y) = (i % w, i / w);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    if x0 > x1 {
        return true; // nothing found at all
    }
    // The paper between the print: the light quarter of the found box.
    let mut px: Vec<(u8, image::Rgb<u8>)> = (y0..=y1)
        .step_by(2)
        .flat_map(|y| (x0..=x1).step_by(2).map(move |x| (x, y)))
        .map(|(x, y)| {
            let p = *rgb.get_pixel(x as u32, y as u32);
            (
                ((p[0] as u16 * 3 + p[1] as u16 * 6 + p[2] as u16) / 10) as u8,
                p,
            )
        })
        .collect();
    if px.is_empty() {
        return true;
    }
    px.sort_unstable_by_key(|(l, _)| *l);
    let (l, p) = px[px.len() * 3 / 4];
    seen[bin(&p)] >= rare && (band.0..=band.1).contains(&l)
}

/// The book on a surface of its own colour, by the page's edge: pixels where
/// the brightness steps (the shadow a sheet casts, the line of its cut
/// edge, the fold) wall off the book; the surface is what is reached from
/// the frame's border without crossing one, and the book what is left (its
/// largest piece, holes filled). Small gaps in an edge are bridged.
fn by_edges(
    rgb: &RgbImage,
    outside: &[u8],
    in_ring: &dyn Fn(usize, usize) -> bool,
) -> Option<Vec<u8>> {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let lum: Vec<f32> = rgb
        .pixels()
        .map(|p| (p[0] as f32 * 3.0 + p[1] as f32 * 6.0 + p[2] as f32) / 10.0)
        .collect();
    // 3 × 3 mean, then the gradient's size (central differences).
    let at = |v: &[f32], x: usize, y: usize| v[y.min(h - 1) * w + x.min(w - 1)];
    let smooth: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let mut s = 0.0;
            for dy in 0..3 {
                for dx in 0..3 {
                    s += at(&lum, (x + dx).saturating_sub(1), (y + dy).saturating_sub(1));
                }
            }
            s / 9.0
        })
        .collect();
    let grad: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let gx = at(&smooth, x + 1, y) - at(&smooth, x.saturating_sub(1), y);
            let gy = at(&smooth, x, y + 1) - at(&smooth, x, y.saturating_sub(1));
            (gx * gx + gy * gy).sqrt() / 2.0
        })
        .collect();
    // The surface's own texture: the gradient round the border.
    let mut ring: Vec<f32> = (0..w * h)
        .filter(|&i| in_ring(i % w, i / w) && outside[i] == 0)
        .map(|i| grad[i])
        .collect();
    if ring.is_empty() {
        return None;
    }
    ring.sort_by(f32::total_cmp);
    let p95 = ring[ring.len() * 95 / 100];
    let thr = (p95 * 2.0).clamp(1.5, 12.0);
    let wall: Vec<bool> = grad.iter().map(|&g| g > thr).collect();
    // Bridge gaps of a few pixels: walls widened by R.
    const R: usize = 2;
    let mut thick = vec![false; w * h];
    for (i, _) in wall.iter().enumerate().filter(|(_, b)| **b) {
        let (x, y) = (i % w, i / w);
        for yy in y.saturating_sub(R)..=(y + R).min(h - 1) {
            for xx in x.saturating_sub(R)..=(x + R).min(w - 1) {
                thick[yy * w + xx] = true;
            }
        }
    }
    // The surface: reached from the border without crossing a wall.
    let mut reached = vec![false; w * h];
    let mut stack: Vec<usize> = (0..w * h)
        .filter(|&i| {
            let (x, y) = (i % w, i / w);
            (x == 0 || y == 0 || x == w - 1 || y == h - 1) && !thick[i]
        })
        .collect();
    for &i in &stack {
        reached[i] = true;
    }
    while let Some(p) = stack.pop() {
        let (x, y) = (p % w, p / w);
        for (ok, q) in [
            (x > 0, p.wrapping_sub(1)),
            (x + 1 < w, p + 1),
            (y > 0, p.wrapping_sub(w)),
            (y + 1 < h, p + w),
        ] {
            if ok && !thick[q] && !reached[q] {
                reached[q] = true;
                stack.push(q);
            }
        }
    }
    // The widened wall on the surface's side is surface too: give the
    // surface back the R pixels the widening took from it.
    let mut surf = reached.clone();
    for (i, _) in reached.iter().enumerate().filter(|(_, r)| **r) {
        let (x, y) = (i % w, i / w);
        for yy in y.saturating_sub(R)..=(y + R).min(h - 1) {
            for xx in x.saturating_sub(R)..=(x + R).min(w - 1) {
                let q = yy * w + xx;
                if thick[q] && !wall[q] {
                    surf[q] = true;
                }
            }
        }
    }
    let g = GrayImage::from_fn(w as u32, h as u32, |x, y| {
        let i = y as usize * w + x as usize;
        image::Luma([(!surf[i] && outside[i] == 0) as u8 * 255])
    });
    let mut m = largest_component(&g, 127);
    fill_holes(&mut m, w, h);
    // The smoothing and the gradient spread a step over SPREAD pixels on
    // either side of it: the edge itself lies that far inside the walls.
    const SPREAD: usize = 2;
    m = erode(&m, w, h, SPREAD);
    // Too little to be a page: no closed edge was found.
    (m.iter().filter(|&&v| v != 0).count() > w * h / 50).then_some(m)
}

/// `m` shrunk by `r` pixels: a pixel stays where every pixel within `r`
/// (a square) is set.
fn erode(m: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    // Along a line: how long the run of set pixels up to here is.
    let line = |src: &[u8], out: &mut [u8], start: usize, step: usize, n: usize| {
        let mut run = 0;
        for i in 0..n + r {
            // Beyond the image counts as set.
            run = if i >= n || src[start + i * step] != 0 {
                run + 1
            } else {
                0
            };
            if i >= r {
                let at = i - r;
                out[start + at * step] = (run > r + at.min(r)) as u8;
            }
        }
    };
    let mut rows = vec![0u8; w * h];
    for y in 0..h {
        line(m, &mut rows, y * w, 1, w);
    }
    let mut out = vec![0u8; w * h];
    for x in 0..w {
        line(&rows, &mut out, x, w, h);
    }
    out
}

/// Sets to 1 every 0 not connected to the image border through 0s.
fn fill_holes(m: &mut [u8], w: usize, h: usize) {
    let mut outer = vec![false; w * h];
    let mut stack: Vec<usize> = (0..w * h)
        .filter(|&i| {
            let (x, y) = (i % w, i / w);
            (x == 0 || y == 0 || x == w - 1 || y == h - 1) && m[i] == 0
        })
        .collect();
    for &i in &stack {
        outer[i] = true;
    }
    while let Some(p) = stack.pop() {
        let (x, y) = (p % w, p / w);
        for (ok, q) in [
            (x > 0, p.wrapping_sub(1)),
            (x + 1 < w, p + 1),
            (y > 0, p.wrapping_sub(w)),
            (y + 1 < h, p + w),
        ] {
            if ok && m[q] == 0 && !outer[q] {
                outer[q] = true;
                stack.push(q);
            }
        }
    }
    for (v, o) in m.iter_mut().zip(outer) {
        if !o {
            *v = 1;
        }
    }
}

/// Otsu's threshold on a grey image.
fn otsu(g: &GrayImage) -> u8 {
    let mut hist = [0u64; 256];
    for p in g.pixels() {
        hist[p[0] as usize] += 1;
    }
    let total: u64 = hist.iter().sum();
    let sum: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, &n)| i as f64 * n as f64)
        .sum();
    let (mut wb, mut sb, mut best, mut thr) = (0u64, 0f64, 0f64, 0u8);
    for (t, &n) in hist.iter().enumerate() {
        wb += n;
        if wb == 0 || wb == total {
            continue;
        }
        sb += t as f64 * n as f64;
        let wf = total - wb;
        let (mb, mf) = (sb / wb as f64, (sum - sb) / wf as f64);
        let between = wb as f64 * wf as f64 * (mb - mf).powi(2);
        if between > best {
            best = between;
            thr = t as u8;
        }
    }
    thr
}

/// The largest 4-connected region brighter than `thr`, as a 0/1 mask.
/// Saturation above which a bright pixel is not paper: paper (white, cream,
/// yellowed) stays under ≈ 0.25; a cloth or coloured board cover is ≈ 0.5+.
const CLOTH_SAT: f32 = 0.35;

/// `mask` (1 = paper) without the strongly coloured pixels reached from
/// outside it through strongly coloured pixels: a cover around the pages.
/// Colour inside a page (pictures) is enclosed by paper and is kept.
fn peel_cloth(rgb: &RgbImage, mask: &[u8], w: usize, h: usize) -> Vec<u8> {
    let sat = |i: usize| {
        let p = rgb.as_raw();
        let (r, g, b) = (p[3 * i] as f32, p[3 * i + 1] as f32, p[3 * i + 2] as f32);
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        if mx < 1.0 { 0.0 } else { (mx - mn) / mx }
    };
    let cloth: Vec<bool> = (0..w * h)
        .map(|i| mask[i] == 1 && sat(i) > CLOTH_SAT)
        .collect();
    let mut gone = vec![false; w * h];
    let mut stack = Vec::new();
    // Seeds: coloured pixels on the paper's outer boundary.
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !cloth[i] {
                continue;
            }
            let outside = x == 0
                || y == 0
                || x + 1 == w
                || y + 1 == h
                || mask[i - 1] == 0
                || mask[i + 1] == 0
                || mask[i - w] == 0
                || mask[i + w] == 0;
            if outside {
                gone[i] = true;
                stack.push(i);
            }
        }
    }
    while let Some(i) = stack.pop() {
        let (x, y) = (i % w, i / w);
        let mut go = |j: usize| {
            if cloth[j] && !gone[j] {
                gone[j] = true;
                stack.push(j);
            }
        };
        if x > 0 {
            go(i - 1);
        }
        if x + 1 < w {
            go(i + 1);
        }
        if y > 0 {
            go(i - w);
        }
        if y + 1 < h {
            go(i + w);
        }
    }
    // ⚑ A cover shows as a band along the outline. A coloured picture
    // printed to the paper's edge is a broad region reaching far in, and is
    // kept (2026-12-07, b1354-0002/03: a magazine's grass and tent peeled
    // off, 16–26 % of the cover, the page came out a strip). Bands seen:
    // ≤ 5 % of the paper, median depth ≤ 2.2 % of its size; pictures: 16 %+,
    // 5 %+.
    let g: Vec<u8> = gone.iter().map(|&b| b as u8).collect();
    let (lab, sizes) = supports::components(&g, w, h);
    let area = mask.iter().filter(|&&m| m == 1).count().max(1);
    let size = (area as f32).sqrt();
    if sizes
        .iter()
        .skip(1)
        .any(|&n| n as f32 > PEEL_MOST * area as f32)
    {
        let depth = depth_in(mask, w, h);
        for (c, &n) in sizes.iter().enumerate().skip(1) {
            if (n as f32) <= PEEL_MOST * area as f32 {
                continue;
            }
            let mut d: Vec<u32> = (0..w * h)
                .filter(|&i| lab[i] == c as u32)
                .map(|i| depth[i])
                .collect();
            let mid = d.len() / 2;
            let median = *d.select_nth_unstable(mid).1;
            if median as f32 > PEEL_DEEP * size {
                for (i, l) in lab.iter().enumerate() {
                    if *l == c as u32 {
                        gone[i] = false;
                    }
                }
            }
        }
    }
    let peeled: Vec<u8> = (0..w * h)
        .map(|i| (mask[i] == 1 && !gone[i]) as u8)
        .collect();
    // Keep the largest piece: the cover's peel may leave crumbs.
    let (lab, sizes) = supports::components(&peeled, w, h);
    let big = (1..sizes.len()).max_by_key(|&i| sizes[i]).unwrap_or(0) as u32;
    lab.iter().map(|&l| (l == big && big != 0) as u8).collect()
}

/// [`peel_cloth`]: a coloured region over this share of the paper, and
/// reaching in more than [`PEEL_DEEP`] of its size, is print, not a cover.
const PEEL_MOST: f32 = 0.08;
const PEEL_DEEP: f32 = 0.04;

/// Each pixel's distance (4-connected steps) from outside `mask`.
fn depth_in(mask: &[u8], w: usize, h: usize) -> Vec<u32> {
    let mut d = vec![u32::MAX; w * h];
    let mut q = std::collections::VecDeque::new();
    for (i, &m) in mask.iter().enumerate() {
        if m == 0 {
            d[i] = 0;
            q.push_back(i);
        }
    }
    while let Some(i) = q.pop_front() {
        let (x, y) = (i % w, i / w);
        let next = [
            (x > 0).then(|| i - 1),
            (x + 1 < w).then(|| i + 1),
            (y > 0).then(|| i - w),
            (y + 1 < h).then(|| i + w),
        ];
        for j in next.into_iter().flatten() {
            if d[j] == u32::MAX {
                d[j] = d[i] + 1;
                q.push_back(j);
            }
        }
    }
    d
}

fn largest_component(g: &GrayImage, thr: u8) -> Vec<u8> {
    let (w, h) = (g.width() as usize, g.height() as usize);
    let bright: Vec<bool> = g.pixels().map(|p| p[0] > thr).collect();
    let mut label = vec![0u32; w * h];
    let (mut best, mut best_n, mut next) = (0u32, 0usize, 0u32);
    let mut stack = Vec::new();
    for s in 0..w * h {
        if !bright[s] || label[s] != 0 {
            continue;
        }
        next += 1;
        let mut n = 0;
        label[s] = next;
        stack.push(s);
        while let Some(p) = stack.pop() {
            n += 1;
            let (x, y) = (p % w, p / w);
            let mut visit = |q: usize| {
                if bright[q] && label[q] == 0 {
                    label[q] = next;
                    stack.push(q);
                }
            };
            if x > 0 {
                visit(p - 1);
            }
            if x + 1 < w {
                visit(p + 1);
            }
            if y > 0 {
                visit(p - w);
            }
            if y + 1 < h {
                visit(p + w);
            }
        }
        if n > best_n {
            best_n = n;
            best = next;
        }
    }
    label
        .iter()
        .map(|&l| (l == best && best != 0) as u8)
        .collect()
}

/// Rotation of the paper: from straight lines fitted to its left and right
/// outer edges (each row's first and last paper pixel, middle 60 % of rows).
/// Rows where a support touches that side's edge are skipped.
fn spread_angle(mask: &[u8], sup: &[u8], w: u32, h: u32) -> Option<f32> {
    let (w, h) = (w as usize, h as usize);
    let rows: Vec<usize> = (0..h)
        .filter(|&y| mask[y * w..(y + 1) * w].contains(&1))
        .collect();
    if rows.len() < 20 {
        return None;
    }
    let (r0, r1) = (rows[0], *rows.last().unwrap());
    let span = r1 - r0;
    let mut slopes: Vec<(f32, usize)> = Vec::new();
    for side in [false, true] {
        let pts: Vec<(f32, f32)> = (r0 + span / 5..r1 - span / 5)
            .filter_map(|y| {
                let row = &mask[y * w..(y + 1) * w];
                let x = if side {
                    row.iter().rposition(|&m| m == 1)
                } else {
                    row.iter().position(|&m| m == 1)
                }?;
                let srow = &sup[y * w..(y + 1) * w];
                let beside = if side {
                    &srow[x..(x + 4).min(w)]
                } else {
                    &srow[x.saturating_sub(3)..=x]
                };
                if beside.contains(&1) {
                    return None;
                }
                Some((y as f32, x as f32))
            })
            .collect();
        if let Some(s) = robust_slope(&pts) {
            slopes.push((s, pts.len()));
        }
    }
    if slopes.is_empty() {
        // ⚑ Both sides held by hands their whole middle height (2026-12-07,
        // b2117-0022: "no paper found on the mat"): the top and bottom
        // edges give the angle instead, over the middle of the paper.
        return level_angle(mask, sup, w, h);
    }
    // Both sides agree on a square-cut book or sheet. Where they do not,
    // one side is not the paper's edge along most of its length — a cover
    // or holder beside it took most of its rows away (2026-12-07: an orange
    // cover taken for a holder left 81 rows on the right at 11°, against
    // 472 on the left at 2°, and the spread was turned 6.7°): the side
    // with more of its edge seen is taken.
    let agree = slopes
        .windows(2)
        .all(|p| (p[0].0.atan() - p[1].0.atan()).abs() < 1.5f32.to_radians());
    let a = if agree {
        let n: usize = slopes.iter().map(|s| s.1).sum();
        slopes.iter().map(|s| s.0 * s.1 as f32).sum::<f32>() / n as f32
    } else {
        slopes.iter().max_by_key(|s| s.1).unwrap().0
    };
    // A vertical line in the work frame maps to direction (−sinθ, cosθ):
    // dx/dy = −tanθ.
    Some(-a.atan())
}

/// The paper's angle from its top and bottom edges (columns in its middle
/// three fifths, none beside a support): the slope of a level edge, dy/dx,
/// is tan θ. The two edges' slopes weighted by their columns.
fn level_angle(mask: &[u8], sup: &[u8], w: usize, h: usize) -> Option<f32> {
    let cols: Vec<usize> = (0..w)
        .filter(|&x| (0..h).any(|y| mask[y * w + x] == 1))
        .collect();
    if cols.len() < 20 {
        return None;
    }
    let (c0, c1) = (cols[0], *cols.last().unwrap());
    let span = c1 - c0;
    let mut sum = (0.0f32, 0usize);
    for bottom in [false, true] {
        let pts: Vec<(f32, f32)> = (c0 + span / 5..c1 - span / 5)
            .filter_map(|x| {
                let col = |y: usize| mask[y * w + x] == 1;
                let y = if bottom {
                    (0..h).rposition(col)
                } else {
                    (0..h).position(col)
                }?;
                let (lo, hi) = if bottom {
                    (y, (y + 4).min(h))
                } else {
                    (y.saturating_sub(3), y + 1)
                };
                if (lo..hi).any(|yy| sup[yy * w + x] == 1) {
                    return None;
                }
                // (x, y) as robust_slope's (along, across): dy/dx.
                Some((x as f32, y as f32))
            })
            .collect();
        if let Some(s) = robust_slope(&pts) {
            sum.0 += s * pts.len() as f32;
            sum.1 += pts.len();
        }
    }
    (sum.1 > 0).then(|| (sum.0 / sum.1 as f32).atan())
}

/// Least-squares slope dx/dy with one round of outlier rejection.
fn robust_slope(pts: &[(f32, f32)]) -> Option<f32> {
    let fit = |p: &[(f32, f32)]| -> Option<(f32, f32)> {
        let n = p.len() as f32;
        if n < 10.0 {
            return None;
        }
        let (sy, sx) = p.iter().fold((0.0, 0.0), |a, q| (a.0 + q.0, a.1 + q.1));
        let (my, mx) = (sy / n, sx / n);
        let (mut num, mut den) = (0.0, 0.0);
        for q in p {
            num += (q.0 - my) * (q.1 - mx);
            den += (q.0 - my).powi(2);
        }
        (den > 0.0).then(|| (num / den, mx - num / den * my))
    };
    let (a, b) = fit(pts)?;
    let mut res: Vec<f32> = pts.iter().map(|q| (q.1 - (a * q.0 + b)).abs()).collect();
    res.sort_by(f32::total_cmp);
    let cut = (res[res.len() / 2] * 3.0).max(2.0);
    let kept: Vec<(f32, f32)> = pts
        .iter()
        .copied()
        .filter(|q| (q.1 - (a * q.0 + b)).abs() <= cut)
        .collect();
    fit(&kept).map(|f| f.0)
}

fn rotate_pt(p: [f32; 2], a: f32, c: [f32; 2]) -> [f32; 2] {
    let (s, co) = a.sin_cos();
    let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
    [c[0] + co * dx - s * dy, c[1] + s * dx + co * dy]
}

/// Rotates the image by `a` (radians) about `c`: out(p) = in(R(−a)·…), so a
/// point at `rotate_pt(q, a)` in the input lands at `q`... expressed directly:
/// `out(q) = in(rotate_pt(q, -a))`.
fn rotate_gray(g: &GrayImage, a: f32, c: [f32; 2]) -> GrayImage {
    let (w, h) = g.dimensions();
    GrayImage::from_fn(w, h, |x, y| {
        let p = rotate_pt([x as f32, y as f32], -a, c);
        let (xi, yi) = (p[0].round() as i64, p[1].round() as i64);
        if xi < 0 || yi < 0 || xi >= w as i64 || yi >= h as i64 {
            image::Luma([0])
        } else {
            *g.get_pixel(xi as u32, yi as u32)
        }
    })
}

/// A robust polynomial fit of degree `deg` to `v` (x scaled to −1…1;
/// iteratively reweighted least squares, Tukey biweight on the MAD),
/// evaluated at every sample.
fn robust_poly(v: &[f32], deg: usize) -> Vec<f32> {
    let n = v.len();
    if n < 3 * (deg + 1) {
        return v.to_vec();
    }
    let xs: Vec<f64> = (0..n)
        .map(|i| 2.0 * i as f64 / (n - 1) as f64 - 1.0)
        .collect();
    let eval = |c: &[f64], x: f64| c.iter().rev().fold(0.0, |a, &k| a * x + k);
    let m = deg + 1;
    let mut w = vec![1.0f64; n];
    let mut coef = vec![0.0f64; m];
    for _ in 0..6 {
        // Normal equations A c = b.
        let mut a = vec![vec![0.0f64; m]; m];
        let mut b = vec![0.0f64; m];
        for i in 0..n {
            let mut p = vec![1.0f64; m];
            for k in 1..m {
                p[k] = p[k - 1] * xs[i];
            }
            for r in 0..m {
                b[r] += w[i] * p[r] * v[i] as f64;
                for c in 0..m {
                    a[r][c] += w[i] * p[r] * p[c];
                }
            }
        }
        let Some(c) = solve(a, b) else {
            return v.to_vec();
        };
        coef = c;
        let res: Vec<f64> = (0..n).map(|i| v[i] as f64 - eval(&coef, xs[i])).collect();
        let mut abs: Vec<f64> = res.iter().map(|r| r.abs()).collect();
        abs.sort_by(f64::total_cmp);
        let scale = (abs[n / 2] * 1.4826).max(0.5) * 4.685;
        for i in 0..n {
            let u = res[i] / scale;
            w[i] = if u.abs() < 1.0 {
                (1.0 - u * u).powi(2)
            } else {
                0.0
            };
        }
    }
    xs.iter().map(|&x| eval(&coef, x) as f32).collect()
}

/// Gaussian elimination with partial pivoting.
#[allow(clippy::needless_range_loop)]
pub(crate) fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let piv = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[piv][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for r in col + 1..n {
            let f = a[r][col] / a[col][col];
            for c in col..n {
                a[r][c] -= f * a[col][c];
            }
            b[r] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        let s: f64 = (r + 1..n).map(|c| a[r][c] * x[c]).sum();
        x[r] = (b[r] - s) / a[r][r];
    }
    Some(x)
}

/// A 0/1 mask rotated like [`rotate_gray`].
fn rotate_mask(m: &[u8], w: u32, h: u32, a: f32, c: [f32; 2]) -> Vec<u8> {
    let g = GrayImage::from_fn(w, h, |x, y| image::Luma([m[(y * w + x) as usize] * 255]));
    rotate_gray(&g, a, c)
        .pixels()
        .map(|p| (p[0] > 127) as u8)
        .collect()
}

/// Replaces the `bad` entries by linear interpolation between the nearest
/// good anchors (constant beyond the ends).
/// The columns of an edge (`v`) traced into the paper and out again: a
/// jump inward of over 8 % of the paper's height (`reach`) within 12
/// columns, back to within 3 % of where it left before half the paper's
/// width. `inward`: +1 for a top edge, −1 for a bottom edge.
fn notches(v: &[f32], anchor: &[bool], inward: f32, reach: f32) -> Vec<bool> {
    let n = v.len();
    let mut out = vec![false; n];
    let xs: Vec<usize> = (0..n).filter(|&x| anchor[x]).collect();
    if xs.len() < 40 {
        return out;
    }
    let (jump, back, near) = (0.08 * reach, 0.03 * reach, 12);
    let longest = xs.len() / 2;
    let mut i = 0;
    while i + 1 < xs.len() {
        let level = v[xs[i]];
        let into = (i + 1..(i + 1 + near).min(xs.len()))
            .find(|&j| (v[xs[j]] - level) * inward > jump && xs[j] - xs[i] <= near);
        let Some(j) = into else {
            i += 1;
            continue;
        };
        // Where it leaves: the last column still at the level.
        let s = (i..j)
            .rev()
            .find(|&s| (v[xs[s]] - level).abs() <= back)
            .unwrap_or(i);
        let out_at =
            (j + 1..(s + longest).min(xs.len())).find(|&e| (v[xs[e]] - level).abs() <= back);
        match out_at {
            Some(e) => {
                for &x in &xs[s + 1..e] {
                    out[x] = true;
                }
                i = e;
            }
            None => i += 1,
        }
    }
    out
}

fn bridge(v: &mut [f32], bad: &[bool], anchor: &[bool]) {
    let good: Vec<usize> = (0..v.len()).filter(|&i| !bad[i] && anchor[i]).collect();
    if good.is_empty() || !bad.contains(&true) {
        return;
    }
    for i in 0..v.len() {
        if !bad[i] {
            continue;
        }
        let k = good.partition_point(|&g| g < i);
        v[i] = match (k.checked_sub(1).map(|j| good[j]), good.get(k).copied()) {
            (Some(a), Some(b)) => v[a] + (v[b] - v[a]) * (i - a) as f32 / (b - a) as f32,
            (Some(a), None) => v[a],
            (None, Some(b)) => v[b],
            (None, None) => v[i],
        };
    }
}

/// Moves each run of `flagged` columns of an edge (`v`) by the step
/// between it and the unflagged edge beside it, so the edge runs on
/// without a step and the run keeps its own curve. With unflagged edge on
/// both sides the shift goes from the one step to the other. `other` is
/// the opposite edge (a column without paper has both at 0). Returns the
/// largest step joined (0 when none).
fn join_steps(v: &mut [f32], flagged: &[bool], other: &[f32]) -> f32 {
    // Measured over NEAR columns each side, GAP columns apart: the step
    // ramps over a few columns where the cloth begins.
    const NEAR: usize = 10;
    const GAP: usize = 10;
    const MOST: f32 = 15.0;
    // The edge beside the run must be clean for this long (detection px,
    // ≈ 15 mm): a few clean columns at a corner or the spine gave false
    // steps, and the whole edge along a cover moved (cover in the corners).
    const ANCHOR: usize = 40;
    let n = v.len();
    let orig = v.to_vec();
    let paper = |x: usize| (orig[x] - other[x]).abs() > 0.0;
    // Gaps of a few columns inside a flagged stretch belong to it.
    let mut flagged = flagged.to_vec();
    let mut last: Option<usize> = None;
    for x in 0..n {
        if flagged[x] {
            if let Some(l) = last
                && x - l <= 4
            {
                flagged[l..x].fill(true);
            }
            last = Some(x);
        }
    }
    let median = |a: usize, b: usize| -> Option<f32> {
        let mut xs: Vec<f32> = (a..b).filter(|&i| paper(i)).map(|i| orig[i]).collect();
        xs.sort_by(f32::total_cmp);
        (xs.len() * 2 > b - a).then(|| xs[xs.len() / 2])
    };
    let clean = |a: usize, b: usize| (a..b).all(|i| !flagged[i]);
    let mut most = 0f32;
    let mut x = 0;
    while x < n {
        if !flagged[x] {
            x += 1;
            continue;
        }
        let s = x;
        while x < n && flagged[x] {
            x += 1;
        }
        let e = x; // run s..e
        // Only a long stretch along a cover: short runs are a page's
        // rounded outer corners, where the edge does bend away.
        if e - s < 3 * ANCHOR {
            continue;
        }
        let left = (s >= ANCHOR && clean(s - ANCHOR, s) && (s - ANCHOR..s).all(paper))
            .then(|| Some(median(s + GAP, s + GAP + NEAR)? - median(s - NEAR, s)?))
            .flatten();
        let right = (e + ANCHOR <= n && clean(e, e + ANCHOR) && (e..e + ANCHOR).all(paper))
            .then(|| Some(median(e - GAP - NEAR, e - GAP)? - median(e, e + NEAR)?))
            .flatten();
        let ok = |d: Option<f32>| d.filter(|d| d.abs() <= MOST);
        let (l, r) = match (ok(left), ok(right)) {
            (None, None) => continue,
            (Some(l), None) => (l, l),
            (None, Some(r)) => (r, r),
            (Some(l), Some(r)) => (l, r),
        };
        for (k, item) in v.iter_mut().enumerate().take(e).skip(s) {
            // The ramp at the run's ends is moved part of the way.
            let ramp = ((k - s + 1) as f32 / GAP as f32)
                .min((e - k) as f32 / GAP as f32)
                .min(1.0);
            let ramp = if right.is_none() {
                ((k - s + 1) as f32 / GAP as f32).min(1.0)
            } else if left.is_none() {
                ((e - k) as f32 / GAP as f32).min(1.0)
            } else {
                ramp
            };
            let t = (k - s) as f32 / (e - s - 1).max(1) as f32;
            *item -= (l + (r - l) * t) * ramp;
        }
        most = most.max(l.abs()).max(r.abs());
    }
    most
}

/// One page's edge (`v[a..=b]`, detection px) as one smooth curve: a
/// cubic B-spline, fitted robustly (Huber, 1 px), with its knots closer
/// together toward the spine, where the edge dips into the gutter.
/// `spine_at_b`: Some(true) for a left page, Some(false) for a right page,
/// None for a single page. The corners at the outer ends are kept as
/// traced: as far as the edge runs steeply there, and then as far as it
/// stays off the curve (a rounded corner bends away gently). `inward`: +1
/// for a top edge, −1 for a bottom edge.
fn fair_edge(v: &[f32], a: usize, b: usize, spine_at_b: Option<bool>, inward: f32) -> Vec<f32> {
    let mut out: Vec<f32> = v[a..=b].to_vec();
    if b < a + 100 {
        return out;
    }
    let (outer_a, outer_b) = (spine_at_b != Some(false), spine_at_b != Some(true));
    let steep = |x: usize, fwd: bool| {
        let (lo, hi) = if fwd { (x, x + 5) } else { (x - 5, x) };
        (lo..hi).map(|i| (v[i + 1] - v[i]).abs()).sum::<f32>() / 5.0 > 0.6
    };
    let (mut s, mut e) = (a, b);
    if outer_a {
        while s + 40 < e && steep(s, true) {
            s += 1;
        }
    }
    if outer_b {
        while e > s + 40 && steep(e, false) {
            e -= 1;
        }
    }
    for _ in 0..2 {
        let Some(f) = spline_fit(&v[s..=e], spine_at_b) else {
            return out;
        };
        let r: Vec<bool> = (0..f.len())
            .map(|k| (v[s + k] - f[k]).abs() > 1.5)
            .collect();
        let n = r.len();
        let ka = if outer_a {
            (0..n.saturating_sub(40)).take_while(|&k| r[k]).count()
        } else {
            0
        };
        let kb = if outer_b {
            (0..n.saturating_sub(40))
                .take_while(|&k| r[n - 1 - k])
                .count()
        } else {
            0
        };
        if ka + kb + 40 > n {
            break;
        }
        s += ka;
        e -= kb;
    }
    // Only an edge the curve describes: one that misses it by more is not
    // one page's edge (two pages taken for one, with the gutter between).
    if let Some(f) = spline_fit(&v[s..=e], spine_at_b)
        && f.iter().zip(&v[s..=e]).all(|(f, v)| (f - v).abs() <= 3.0)
    {
        // The curve runs through the middle of the ragged trace, so half of
        // it lay a pixel outside the paper: a thin dark line along the crop.
        // Moved in (keeping its shape) to inside 80 % of the trace.
        let mut r: Vec<f32> = f
            .iter()
            .zip(&v[s..=e])
            .map(|(f, v)| (v - f) * inward)
            .collect();
        r.sort_by(f32::total_cmp);
        let q = r[r.len() * 4 / 5].max(0.0);
        for (o, f) in out[s - a..=e - a].iter_mut().zip(&f) {
            *o = f + q * inward;
        }
    }
    out
}

/// The robust cubic B-spline through `y` (see `fair_edge`).
fn spline_fit(y: &[f32], spine_at_end: Option<bool>) -> Option<Vec<f32>> {
    // Few pieces, so that a wave of a few cm cannot be followed: the first
    // about a third of the page wide, the last at the spine ~1 cm (the
    // gutter's dip). A single page: three alike.
    const DEG: usize = 3;
    let pieces: usize = if spine_at_end.is_some() { 5 } else { 3 };
    let n = y.len();
    if n < 8 * pieces {
        return None;
    }
    // Interior knots on 0..1, closer together toward the spine.
    let mut knots: Vec<f64> = (1..pieces)
        .map(|k| {
            let u = k as f64 / pieces as f64;
            match spine_at_end {
                None => u,
                Some(true) => 1.0 - (1.0 - u).powi(2),
                Some(false) => u.powi(2),
            }
        })
        .collect();
    knots.sort_by(f64::total_cmp);
    let mut kv = vec![0.0; DEG + 1];
    kv.extend(&knots);
    kv.extend(vec![1.0; DEG + 1]);
    let nb = kv.len() - DEG - 1;
    // Cox–de Boor at each column.
    let basis = |t: f64| -> Vec<f64> {
        let mut nv: Vec<f64> = (0..kv.len() - 1)
            .map(|i| f64::from(u8::from(t >= kv[i] && t < kv[i + 1])))
            .collect();
        if t >= 1.0 {
            nv[kv.len() - DEG - 2] = 1.0;
        }
        for d in 1..=DEG {
            nv = (0..kv.len() - 1 - d)
                .map(|i| {
                    let (l, r) = (kv[i + d] - kv[i], kv[i + d + 1] - kv[i + 1]);
                    let a = if l > 0.0 {
                        (t - kv[i]) / l * nv[i]
                    } else {
                        0.0
                    };
                    let b = if r > 0.0 {
                        (kv[i + d + 1] - t) / r * nv[i + 1]
                    } else {
                        0.0
                    };
                    a + b
                })
                .collect();
        }
        nv
    };
    let rows: Vec<Vec<f64>> = (0..n).map(|i| basis(i as f64 / (n - 1) as f64)).collect();
    let mut w = vec![1.0f64; n];
    let mut fit = vec![0.0f64; n];
    for _ in 0..6 {
        let mut m = vec![vec![0.0f64; nb]; nb];
        let mut rhs = vec![0.0f64; nb];
        for (i, row) in rows.iter().enumerate() {
            for r in (0..nb).filter(|&r| row[r] != 0.0) {
                for c in 0..nb {
                    m[r][c] += w[i] * row[r] * row[c];
                }
                rhs[r] += w[i] * row[r] * y[i] as f64;
            }
        }
        for (r, mr) in m.iter_mut().enumerate() {
            mr[r] += 1e-6;
        }
        let c = solve(m, rhs)?;
        for (i, row) in rows.iter().enumerate() {
            fit[i] = row.iter().zip(&c).map(|(p, q)| p * q).sum();
            let r = (y[i] as f64 - fit[i]).abs();
            w[i] = if r <= 1.0 { 1.0 } else { 1.0 / r };
        }
    }
    Some(fit.iter().map(|&f| f as f32).collect())
}

/// First and last paper row in each column (NaN-free: empty columns → 0, 0).
fn column_extents(mask: &[u8], w: u32, h: u32) -> (Vec<f32>, Vec<f32>) {
    let (w, h) = (w as usize, h as usize);
    let mut top = vec![0f32; w];
    let mut bot = vec![0f32; w];
    for x in 0..w {
        let mut first = None;
        let mut last = None;
        for y in 0..h {
            if mask[y * w + x] == 1 {
                first.get_or_insert(y);
                last = Some(y);
            }
        }
        if let (Some(f), Some(l)) = (first, last) {
            top[x] = f as f32;
            bot[x] = l as f32 + 1.0;
        }
    }
    (top, bot)
}

/// Edge curve smoothing between `a` and `b`: a running median (rejects
/// fingers, notches of a few columns) then a running mean.
fn smooth(v: &[f32], a: usize, b: usize) -> Vec<f32> {
    let med = |i: usize, r: usize| {
        let lo = i.saturating_sub(r).max(a);
        let hi = (i + r).min(b);
        let mut w: Vec<f32> = v[lo..=hi].to_vec();
        w.sort_by(f32::total_cmp);
        w[w.len() / 2]
    };
    let m: Vec<f32> = (0..v.len())
        .map(|i| if i < a || i > b { v[i] } else { med(i, 7) })
        .collect();
    (0..v.len())
        .map(|i| {
            if i < a || i > b {
                return m[i];
            }
            let lo = i.saturating_sub(4).max(a);
            let hi = (i + 4).min(b);
            m[lo..=hi].iter().sum::<f32>() / (hi - lo + 1) as f32
        })
        .collect()
}

/// Moves the stretches of an edge (`v[a..=b]`, detection px; `raw` as
/// measured) that stick out beyond the page onto it. `inward`: +1 for a
/// top edge (the page is at larger y), −1 for a bottom edge. Found against
/// one cubic across the page, weighted to its inner points (outer points
/// count 1/50), so that a stretch of anything else sticking out — even over
/// half the width — is outvoted; only a stretch that meets the page's edge
/// in a step moves, by the step's height. Points on the inner side keep
/// their place.
fn inner_edge(v: &mut [f32], raw: &[f32], a: usize, b: usize, inward: f32) {
    let n = b.saturating_sub(a) + 1;
    if n < 16 {
        return;
    }
    let xs: Vec<f64> = (0..n)
        .map(|i| 2.0 * i as f64 / (n - 1) as f64 - 1.0)
        .collect();
    let ys: Vec<f64> = (a..=b).map(|x| v[x] as f64).collect();
    let inward = inward as f64;
    let mut w = vec![1.0f64; n];
    let mut fit = vec![0.0f64; n];
    for _ in 0..12 {
        // Weighted least squares, cubic: normal equations 4×4.
        let mut m = [[0.0f64; 5]; 4];
        for i in 0..n {
            let p = [1.0, xs[i], xs[i] * xs[i], xs[i] * xs[i] * xs[i]];
            for r in 0..4 {
                for c in 0..4 {
                    m[r][c] += w[i] * p[r] * p[c];
                }
                m[r][4] += w[i] * p[r] * ys[i];
            }
        }
        let Some(c) = solve4(m) else { return };
        for i in 0..n {
            fit[i] = c[0] + xs[i] * (c[1] + xs[i] * (c[2] + xs[i] * c[3]));
            let out = (fit[i] - ys[i]) * inward > 0.5;
            w[i] = if out { 0.02 } else { 1.0 };
        }
    }
    // Only stretches well outside (1.5 px) that end in a step of the edge
    // as measured move: something else showing beyond the page meets it in
    // a step, whereas a page bending outwards does so smoothly and is real
    // (2026-12-06: replacing every outer stretch made the text wavy where
    // the page's own edge sloped).
    let out: Vec<bool> = (0..n).map(|i| (fit[i] - ys[i]) * inward > 1.5).collect();
    let steps = raw_steps(raw, a, b, inward as f32);
    // The highest step near column `i` with the outer side as asked:
    // (its column, (height, inner level)).
    let step = |i: usize, outer_right: bool| {
        steps
            .iter()
            .filter(|s| {
                s.0.1 == outer_right && (s.0.0 as isize - (a + i) as isize).abs() <= STEP_NEAR
            })
            .map(|s| (s.0.0, s.1))
            .reduce(|p, q| if q.1.0 > p.1.0 { q } else { p })
    };
    let mut moved: Vec<f32> = raw[a..=b].to_vec();
    let mut i = 0;
    while i < n {
        if !out[i] {
            i += 1;
            continue;
        }
        let (mut s0, mut s1) = (i, i);
        while s1 + 1 < n && out[s1 + 1] {
            s1 += 1;
        }
        i = s1 + 1;
        let (left, right) = (step(s0, true), step(s1 + 1, false));
        let Some((_, (size, level))) = [left, right]
            .into_iter()
            .flatten()
            .reduce(|p, q| if q.1.0 > p.1.0 { q } else { p })
        else {
            continue;
        };
        // The stretch reaches as far as the edge stays out beyond the
        // page's level at the step by more than half the step (the curve,
        // pulled out by the stretch, may have cut it short).
        let beyond = |j: usize| (level as f64 - ys[j]) * inward > size as f64 / 2.0;
        while s0 > 0 && beyond(s0 - 1) {
            s0 -= 1;
        }
        while s1 + 1 < n && beyond(s1 + 1) {
            s1 += 1;
        }
        // A stepped end is where the step is as measured: the smoothed
        // edge blends both sides of it over several columns.
        if let Some((x, _)) = left {
            s0 = x.clamp(a, b) - a;
        }
        if let Some((x, _)) = right {
            s1 = (x.clamp(a + 1, b) - a - 1).max(s0);
        }
        i = i.max(s1 + 1);
        // Over nearly all the width it is the page itself (2026-12-06: the
        // rounded corner at a page's end, taken for a step, moved it all;
        // the pages beneath showed over half a page's width elsewhere).
        if 4 * (s1 - s0 + 1) > 3 * n {
            continue;
        }
        // Moved in by the step's height: what shows beyond the page runs
        // along its edge. Toward an end without a step, where the stretch
        // meets the edge again (at the gutter, all pages meet), the move
        // fades to nothing; at the page's end it stays whole.
        let end = |stepped: Option<(usize, (f32, f32))>, at_end: bool| match stepped {
            Some((_, (h, _))) => h as f64,
            None if at_end => size as f64,
            None => 0.0,
        };
        let (h0, h1) = (end(left, s0 == 0), end(right, s1 + 1 == n));
        let len = (s1 - s0).max(1) as f64;
        for (k, m) in moved[s0..=s1].iter_mut().enumerate() {
            let t = k as f64 / len;
            *m += ((h0 + (h1 - h0) * t) * inward) as f32;
        }
    }
    // Moved as measured, then smoothed again: the curve changes by as much
    // as the smoothed measurement did.
    if moved[..] != raw[a..=b] {
        let n0 = smooth(&raw[a..=b], 0, n - 1);
        let n1 = smooth(&moved, 0, n - 1);
        for j in 0..n {
            v[a + j] += n1[j] - n0[j];
        }
    }
}

/// Columns within an edge's search window of a step.
const STEP_NEAR: isize = 8;

/// Sharp steps in a measured edge `raw[a..=b]`: where the edge jumps by
/// 4 detection px or more within a few columns, and on its inner side
/// runs on, within 4 px, for 16 columns (a page's edge does; the rounded corner
/// at a page's end keeps falling away). Each as (the first column after
/// the step, whether the outer side is to its right) and (its height,
/// the edge's level on its inner side).
fn raw_steps(raw: &[f32], a: usize, b: usize, inward: f32) -> Vec<((usize, bool), (f32, f32))> {
    let med = |lo: usize, hi: usize| {
        let mut w: Vec<f32> = raw[lo..hi].to_vec();
        w.sort_by(f32::total_cmp);
        w[w.len() / 2]
    };
    let mut out: Vec<((usize, bool), (f32, f32))> = Vec::new();
    let mut x = a + 20;
    while x + 20 <= b {
        let (l, r) = (med(x - 4, x), med(x, x + 4));
        let jump = (r - l) * inward;
        if jump.abs() >= 4.0 {
            // jump > 0: the edge moves inwards going right, so the outer
            // side is the left one and the inner side the right one.
            let level = if jump > 0.0 {
                (med(x + 4, x + 20) - r).abs() <= 4.0
            } else {
                (med(x - 20, x - 4) - l).abs() <= 4.0
            };
            if level {
                let inner = if jump > 0.0 { r } else { l };
                out.push(((x, jump < 0.0), (jump.abs(), inner)));
                x += 6;
                continue;
            }
        }
        x += 1;
    }
    out
}

/// How many detection columns of page stack show at a page's outer side,
/// `edge` (detection px), the page lying toward `dir` (+1: right). The
/// stack is many thin edges a few full pixels apart, straight down the
/// page: each full-size column's median brightness (over a band of the
/// page's height) swings from column to column there, and runs smooth on
/// the margin. Three bands; two must agree, so that a finger in one, or a
/// picture printed to the edge, does not decide it.
fn stack_strip(
    luma: &dyn Fn([f32; 2]) -> f32,
    at: &dyn Fn(f32) -> (f32, f32),
    edge: f32,
    dir: f32,
    page_w: f32,
    k: f32,
) -> usize {
    // Full-size columns looked at: up to 520, at most a fifth of the page.
    // (A thick book's stack, and the pages beneath fanned out past it, ran
    // 37 mm in from the outline: 2026-12-07, 0026.)
    let m = (520.0f32).min(page_w * k * 0.20) as usize;
    if m < 60 {
        return 0;
    }
    let mut found: Vec<usize> = Vec::new();
    for (f0, f1) in [(0.15, 0.40), (0.40, 0.60), (0.60, 0.85)] {
        let col: Vec<f32> = (0..m)
            .map(|u| {
                let x = edge + dir * u as f32 / k;
                let (t, b) = at(x);
                let (y0, y1) = (t + (b - t) * f0, t + (b - t) * f1);
                let n = ((y1 - y0) * k) as usize;
                let mut v: Vec<f32> = (0..n).map(|i| luma([x, y0 + i as f32 / k])).collect();
                if v.is_empty() {
                    return 0.0;
                }
                let mid = v.len() / 2;
                *v.select_nth_unstable_by(mid, f32::total_cmp).1
            })
            .collect();
        let e: Vec<f32> = (0..m)
            .map(|u| (col[(u + 1).min(m - 1)] - col[u.saturating_sub(1)]).abs())
            .collect();
        // Mean over 16 columns.
        let en: Vec<f32> = (0..m)
            .map(|u| {
                let (lo, hi) = (u.saturating_sub(8), (u + 8).min(m));
                e[lo..hi].iter().sum::<f32>() / (hi - lo) as f32
            })
            .collect();
        // Where the stack starts (past any cover at the very edge), then
        // where 24 smooth columns follow.
        let Some(s0) = (0..m * 3 / 5).find(|&u| en[u] >= STACK_SWING) else {
            found.push(0);
            continue;
        };
        let end =
            (s0..m.saturating_sub(24)).find(|&u| en[u..u + 24].iter().all(|&v| v < STACK_SWING));
        found.push(end.unwrap_or(m + 1000));
    }
    found.sort_unstable();
    let pick = if found[1].abs_diff(found[0]) <= 20 {
        (found[0] + found[1]) / 2
    } else if found[2].abs_diff(found[1]) <= 20 {
        (found[1] + found[2]) / 2
    } else {
        return 0;
    };
    if pick > m {
        return 0;
    }
    // In detection columns, rounded up: the outermost one may still hold
    // a stack edge.
    (pick as f32 / k).ceil() as usize
}

/// The column-to-column swing (8-bit levels, mean over 16 columns) of the
/// page stack's edges; a plain margin stays well below it.
const STACK_SWING: f32 = 1.0;

/// A page's outer side, looked at in from its edge (full-size columns):
/// where the print starts, and the straight edges in the margin before it.
struct OuterSide {
    /// Columns from the edge to the print.
    margin: usize,
    /// Columns from the edge to each straight full-height edge, outermost
    /// first: the outer column of the three bands' (the edge may lean).
    edges: Vec<usize>,
}

impl OuterSide {
    /// Detection columns to cut so that this margin comes nearest `other`,
    /// when it is much the wider: 0 when it is not, or no edge helps.
    fn trim_to(&self, other: usize, k: f32) -> usize {
        let (m, o) = (self.margin as f32, other as f32);
        if m < o * MARGIN_RATIO + 40.0 {
            return 0;
        }
        let best = self
            .edges
            .iter()
            .map(|&e| (e, self.margin.saturating_sub(e) as f32))
            .filter(|&(_, left)| left >= o * 0.6)
            .min_by(|x, y| (x.1 - o).abs().total_cmp(&(y.1 - o).abs()));
        match best {
            Some((e, left)) if (left - o).abs() < (m - o).abs() * 0.6 => {
                ((e + 3) as f32 / k).ceil() as usize
            }
            _ => 0,
        }
    }
}

/// One outer margin may be this many times the other before its edge is
/// looked for again (a book's two outer margins are printed alike; the
/// pages' own curl and the camera's angle make up to ≈ 1.25 here).
const MARGIN_RATIO: f32 = 1.4;
/// The narrowest outer margin compared, as a part of the page's width (a
/// book's outer margin is rarely under 5 %; this carpentry book's 8 %).
const MARGIN_LEAST: f32 = 0.03;
/// The least step in paper brightness (8-bit levels, 12 columns each side)
/// that counts as a page's edge lying on the page beneath.
const EDGE_STEP: f32 = 1.2;

/// See [`OuterSide`]; `edge`, `dir`, `page_w` and `k` as for
/// [`stack_strip`]. None when no print is found within a third of the page.
fn outer_side(
    luma: &dyn Fn([f32; 2]) -> f32,
    at: &dyn Fn(f32) -> (f32, f32),
    edge: f32,
    dir: f32,
    page_w: f32,
    k: f32,
) -> Option<OuterSide> {
    let m = (page_w * k * 0.34) as usize;
    if m < 80 {
        return None;
    }
    let bands = [(0.15, 0.40), (0.40, 0.60), (0.60, 0.85)];
    let mut ink = Vec::new();
    let mut steps: Vec<Vec<(usize, f32)>> = Vec::new();
    for (f0, f1) in bands {
        // Per column: the paper (median) and the darkest 2 % (print).
        let (paper, dark): (Vec<f32>, Vec<f32>) = (0..m)
            .map(|u| {
                let x = edge + dir * u as f32 / k;
                let (t, b) = at(x);
                let (y0, y1) = (t + (b - t) * f0, t + (b - t) * f1);
                let n = (((y1 - y0) * k) as usize / 2).max(1);
                let mut v: Vec<f32> = (0..n).map(|i| luma([x, y0 + 2.0 * i as f32 / k])).collect();
                v.sort_by(f32::total_cmp);
                (v[v.len() / 2], v[v.len() / 50])
            })
            .unzip();
        let mut sorted = paper.clone();
        sorted.sort_by(f32::total_cmp);
        let p = sorted[sorted.len() * 3 / 4];
        ink.push((0..m).find(|&u| dark[u] < p - 50.0).unwrap_or(m));
        let mean =
            |r: std::ops::Range<usize>| r.clone().map(|u| paper[u]).sum::<f32>() / r.len() as f32;
        let s: Vec<f32> = (0..m)
            .map(|u| {
                if u < 15 || u + 15 > m {
                    0.0
                } else {
                    mean(u + 3..u + 15) - mean(u - 15..u - 3)
                }
            })
            .collect();
        let peaks = (16..m.saturating_sub(16))
            .filter(|&u| {
                s[u].abs() >= EDGE_STEP && (u - 6..=u + 6).all(|v| s[v].abs() <= s[u].abs())
            })
            .map(|u| (u, s[u]))
            .collect();
        steps.push(peaks);
    }
    ink.sort_unstable();
    let margin = ink[1];
    // Only a real margin is compared: plain paper, then print starting in
    // one straight line down the page, in two bands of the three at least
    // (the third may hold a picture or a page number). A picture printed
    // to the edge, or print starting at different places down the page (a
    // magazine's photos and columns), says nothing about the margin
    // (2026-12-04 magazine: a full-bleed photo on one page cut the other).
    let least = (page_w * k * MARGIN_LEAST) as usize;
    let tol = (margin / 4).max(40);
    if margin >= m || margin < least || (ink[1] - ink[0] > tol && ink[2] - ink[1] > tol) {
        return None;
    }
    // An edge: one step in each band, the same way, in a straight line.
    let mut edges = Vec::new();
    for &(u1, s1) in &steps[1] {
        let near = |b: &Vec<(usize, f32)>| {
            b.iter()
                .filter(|&&(u, s)| u.abs_diff(u1) <= 40 && s.signum() == s1.signum())
                .copied()
                .collect::<Vec<_>>()
        };
        let line = near(&steps[0]).into_iter().find_map(|(u0, _)| {
            near(&steps[2])
                .into_iter()
                .find(|&(u2, _)| ((u0 + u2) as f32 / 2.0 - u1 as f32).abs() <= 10.0)
                .map(|(u2, _)| u0.max(u1).max(u2))
        });
        if let Some(e) = line
            && e + 30 < margin
            && !edges.contains(&e)
        {
            edges.push(e);
        }
    }
    edges.sort_unstable();
    Some(OuterSide { margin, edges })
}

/// Solves a 4×4 system given as an augmented matrix (Gaussian elimination
/// with partial pivoting).
fn solve4(mut m: [[f64; 5]; 4]) -> Option<[f64; 4]> {
    for col in 0..4 {
        let piv = (col..4).max_by(|&i, &j| m[i][col].abs().total_cmp(&m[j][col].abs()))?;
        if m[piv][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, piv);
        let pivot = m[col];
        for (r, row) in m.iter_mut().enumerate() {
            if r != col {
                let f = row[col] / pivot[col];
                for (x, p) in row.iter_mut().zip(pivot).skip(col) {
                    *x -= f * p;
                }
            }
        }
    }
    Some([
        m[0][4] / m[0][0],
        m[1][4] / m[1][1],
        m[2][4] / m[2][2],
        m[3][4] / m[3][3],
    ])
}

/// The spine column: within the middle 30 % of the spread, where the page
/// is lowest (smallest apparent height — the gutter lies on the table) and
/// darkest (gutter shadow). Each cue as a z-score; the sum is minimised.
fn find_spine(work: &GrayImage, top: &[f32], bot: &[f32], x_l: usize, x_r: usize) -> usize {
    let span = x_r - x_l;
    let (a, b) = (x_l + span * 35 / 100, x_l + span * 65 / 100);
    let d: Vec<f32> = (a..=b).map(|x| bot[x] - top[x]).collect();
    // ⚑ How dark the *paper* is down each column (its light quarter), not
    // the column's mean: a column of print is darker on average than the
    // shadow in the fold, and drew the spine to the edge of the text when
    // the book lay flat (2026-12-08, a spread pressed flat: the spine at
    // the right page's first column of text, its pages 1116 and 944 px).
    let lum: Vec<f32> = (a..=b)
        .map(|x| {
            let (y0, y1) = (top[x] as u32, bot[x] as u32);
            let (y0, y1) = (y0 + (y1 - y0) / 10, y1 - (y1 - y0) / 10);
            let mut v: Vec<u8> = (y0..y1.max(y0 + 1))
                .map(|y| work.get_pixel(x as u32, y)[0])
                .collect();
            v.sort_unstable();
            v[v.len() * 3 / 4] as f32
        })
        .collect();
    let z = |v: &[f32]| {
        let m = v.iter().sum::<f32>() / v.len() as f32;
        let sd = (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32)
            .sqrt()
            .max(1e-3);
        v.iter().map(|x| (x - m) / sd).collect::<Vec<_>>()
    };
    let (dz, lz) = (z(&d), z(&lum));
    // ⚑ Where the edges dip clearly toward each other (a bound book: the
    // gutter lies lowest), that dip is the spine; the darkness only places
    // it within a few columns. Over the whole middle, a dark picture beside
    // the gutter outweighed the dip (2026-12-06: the spine 36 detection px
    // into the right page, its first column on the left page).
    let mut lo_i = (0..d.len()).min_by(|&i, &j| d[i].total_cmp(&d[j])).unwrap();
    // ⚑ One page held up toward the camera: the page height only climbs
    // from the gutter on, so its lowest is the end of the window, not the
    // gutter (2026-12-07, b2117-0013: split 0.35 into the spread, inside
    // the flat page). The gutter is then the corner where it turns up.
    let r = (span / 100).max(2);
    if lo_i < r || lo_i + r >= d.len() {
        let sm: Vec<f32> = (0..d.len())
            .map(|i| {
                let (lo, hi) = (i.saturating_sub(4), (i + 5).min(d.len()));
                d[lo..hi].iter().sum::<f32>() / (hi - lo) as f32
            })
            .collect();
        if let Some(k) = (8..sm.len().saturating_sub(8)).max_by(|&i, &j| {
            let c = |x: usize| sm[x - 8] + sm[x + 8] - 2.0 * sm[x];
            c(i).total_cmp(&c(j))
        }) {
            lo_i = k;
        }
    }
    let mut sorted = d.clone();
    sorted.sort_by(f32::total_cmp);
    let depth = sorted[sorted.len() / 2] - d[lo_i];
    let i = if depth >= SPINE_DIP {
        let (s0, s1) = (lo_i.saturating_sub(r), (lo_i + r).min(d.len() - 1));
        (s0..=s1)
            .min_by(|&i, &j| (dz[i] + lz[i]).total_cmp(&(dz[j] + lz[j])))
            .unwrap()
    } else {
        // No dip (a book lying flat): the page height is the same all the
        // way across, and z-scored it is only noise. The fold's shadow
        // alone places the spine.
        (0..d.len())
            .min_by(|&i, &j| lz[i].total_cmp(&lz[j]))
            .unwrap()
    };
    a + i
}

/// How far (detection px) the apparent page height must dip at its lowest
/// for that dip to be taken as the spine.
const SPINE_DIP: f32 = 4.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_round_trip() {
        let c = [100.0, 50.0];
        let p = rotate_pt(rotate_pt([130.0, 20.0], 0.1, c), -0.1, c);
        assert!((p[0] - 130.0).abs() < 1e-3 && (p[1] - 20.0).abs() < 1e-3);
    }

    #[test]
    fn flat_sheet_keeps_its_size() {
        // A flat white 2000×1400 sheet on black, unrotated.
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        for y in 800..2200 {
            for x in 1000..3000 {
                img.put_pixel(x, y, image::Rgb([230, 230, 225]));
            }
        }
        let s = detect(&img, Layout::Single, None).unwrap();
        let p = &s.pages[0];
        assert!(s.angle_deg.abs() < 0.3, "{}", s.angle_deg);
        assert!((p.width as i32 - 2000).abs() < 40, "{}", p.width);
        assert!((p.height as i32 - 1400).abs() < 20, "{}", p.height);
        assert!(p.max_lift < 10.0);
        assert!(s.supports.is_empty());
    }

    /// Automatic: paper clearly wider than tall is two pages, a portrait
    /// page is one.
    #[test]
    fn automatic_finds_one_or_two_pages_by_the_paper() {
        let paper = |w: u32, h: u32| {
            let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
            for y in 1500 - h / 2..1500 + h / 2 {
                for x in 2000 - w / 2..2000 + w / 2 {
                    img.put_pixel(x, y, image::Rgb([230, 230, 225]));
                }
            }
            img
        };
        let spread = detect(&paper(2400, 1700), Layout::Auto, None).unwrap();
        assert_eq!(spread.pages.len(), 2);
        assert!(spread.spine.is_some());
        let page = detect(&paper(1200, 1700), Layout::Auto, None).unwrap();
        assert_eq!(page.pages.len(), 1);
        assert!(page.spine.is_none());
    }

    /// A book on a light, patterned table (light wood: skin-coloured and
    /// streaked) or on a mid-grey one lit from the side: the paper is
    /// found, the table is not taken for a hand, and both pages come out.
    #[test]
    fn a_book_on_a_table_is_found() {
        let wood = |x: u32, y: u32| {
            let g = 12.0 * (x as f32 / 37.0 + 3.0 * (y as f32 / 400.0).sin()).sin();
            image::Rgb([
                (196.0 + g) as u8,
                (160.0 + g * 0.8) as u8,
                (118.0 + g * 0.6) as u8,
            ])
        };
        let ramp = |x: u32, _y: u32| {
            let v = (120.0 + 40.0 * x as f32 / 4000.0) as u8;
            image::Rgb([v, v, v])
        };
        type Table<'a> = &'a dyn Fn(u32, u32) -> image::Rgb<u8>;
        let tables: [(&str, Table); 3] = [
            ("mat", &|_, _| image::Rgb([15, 15, 15])),
            ("wood", &wood),
            ("grey", &ramp),
        ];
        let mut on_mat: Option<Vec<(u32, u32)>> = None;
        for (name, table) in tables {
            let mut img = RgbImage::from_fn(4000, 3000, table);
            for y in 650..2350 {
                for x in 800..3200 {
                    img.put_pixel(x, y, image::Rgb([228, 226, 218]));
                }
            }
            for k in 0..24 {
                let y = 760 + k * 60;
                for x in (900..1900).chain(2100..3100) {
                    for dy in 0..18 {
                        img.put_pixel(x, y + dy, image::Rgb([40, 40, 40]));
                    }
                }
            }
            let s = detect(&img, Layout::Auto, None).unwrap();
            assert_eq!(s.pages.len(), 2, "{name}");
            assert!(s.angle_deg.abs() < 0.5, "{name}: tilted {}", s.angle_deg);
            assert!(s.supports.is_empty(), "{name}: table taken for a hand");
            let size: Vec<(u32, u32)> = s.pages.iter().map(|p| (p.width, p.height)).collect();
            // The same pages as on the dark mat.
            let mat = on_mat.get_or_insert(size.clone());
            for (a, b) in size.iter().zip(mat.iter()) {
                assert!(
                    a.0.abs_diff(b.0) < 12 && a.1.abs_diff(b.1) < 12,
                    "{name}: {size:?}, on the mat {mat:?}"
                );
            }
        }
    }

    /// On pale wood, streaked with lamp light as white as paper, the gutter's
    /// shadow and the gray bars of a printed table are as bright as the wood
    /// (2026-12-29: only one page of the spread was kept). Both pages are
    /// found, and the streak is no part of them.
    #[test]
    fn shaded_paper_on_pale_wood_is_not_table() {
        let img = RgbImage::from_fn(4000, 3000, |x, y| {
            let (xf, yf) = (x as f32, y as f32);
            if (800..3200).contains(&x) && (650..2350).contains(&y) {
                let gutter = 110.0 * (1.0 - (xf - 2000.0).abs() / 160.0).max(0.0);
                let bar = if y / 60 % 2 == 0 && x > 900 {
                    45.0
                } else {
                    0.0
                };
                let side = 20.0 * (xf / 4000.0);
                let v = (205.0 - gutter - bar - side) as u8;
                return image::Rgb([v, v, v]);
            }
            if (900..950).contains(&x) && y < 650 {
                return image::Rgb([200, 199, 192]);
            }
            let g = 22.0 * (xf / 90.0 + 2.0 * (yf / 500.0).sin()).sin();
            image::Rgb([(140.0 + g) as u8, (124.0 + g) as u8, (98.0 + g) as u8])
        });
        let s = detect(&img, Layout::Auto, None).unwrap();
        assert_eq!(s.pages.len(), 2);
        assert!(s.supports.is_empty(), "taken for a hand");
        let (l, r) = (&s.pages[0], &s.pages[1]);
        for (got, want) in [
            (l.top[0], [800.0, 650.0]),
            (l.bottom[0], [800.0, 2350.0]),
            (*r.top.last().unwrap(), [3200.0, 650.0]),
            (*r.bottom.last().unwrap(), [3200.0, 2350.0]),
        ] {
            let d = (got[0] - want[0]).hypot(got[1] - want[1]);
            assert!(d < 45.0, "corner {got:?}, should be {want:?}");
        }
    }

    /// ⚑ 2026-12-29: a lamp's reflection on dark wood, white like paper and
    /// touching the book, was taken for the page. A model's rough mask of
    /// the book puts it right; it is asked only when in doubt.
    #[test]
    fn a_reflection_beside_the_book_is_not_paper() {
        let shot = |glare: bool| {
            RgbImage::from_fn(4000, 3000, |x, y| {
                let (xf, yf) = (x as f32, y as f32);
                if (1000..3000).contains(&x) && (900..2300).contains(&y) {
                    let v = 205.0 - 60.0 * (1.0 - (xf - 2000.0).abs() / 100.0).max(0.0);
                    return image::Rgb([v as u8; 3]);
                }
                let g = 12.0 * (xf / 90.0 + 2.0 * (yf / 500.0).sin()).sin();
                let far = ((xf - 1100.0) / 900.0).hypot((yf - 300.0) / 900.0);
                let l = if glare {
                    130.0 * (1.6 - far).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                image::Rgb(
                    [85.0 + g + l * 0.93, 62.0 + g + l * 1.07, 38.0 + g + l * 1.2].map(|v| v as u8),
                )
            })
        };
        // As rough as a model's: a quarter of the size, 12 px out.
        let mask = GrayImage::from_fn(1000, 750, |x, y| {
            image::Luma([((253..747).contains(&x) && (228..572).contains(&y)) as u8 * 255])
        });
        let find = |img: &RgbImage, asked: &mut u32| {
            let mut locate = || {
                *asked += 1;
                Some(mask.clone())
            };
            let l = Some(&mut locate as Locate);
            detect_full(img, Layout::Auto, None, &[], None, None, None, &[], l).unwrap()
        };
        let right = |s: &Spread| {
            s.pages.len() == 2
                && s.supports.is_empty()
                && [
                    (s.pages[0].top[0], [1000.0, 900.0]),
                    (s.pages[0].bottom[0], [1000.0, 2300.0]),
                    (*s.pages[1].top.last().unwrap(), [3000.0, 900.0]),
                    (*s.pages[1].bottom.last().unwrap(), [3000.0, 2300.0]),
                ]
                .iter()
                .all(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 45.0)
        };
        let mut asked = 0;
        let lit = shot(true);
        assert!(
            !detect(&lit, Layout::Auto, None).is_ok_and(|s| right(&s)),
            "no doubt to test"
        );
        assert!(right(&find(&lit, &mut asked)));
        assert_eq!(asked, 1);
        // A clear case costs nothing.
        assert!(right(&find(&shot(false), &mut asked)));
        assert_eq!(asked, 1);
    }

    /// Books of pictures have no text to help: blank pages with a bright
    /// patch of table a tenth of their size along the top (it overlaps the
    /// model's mask by more than [`MODEL_AGREES`]).
    #[test]
    fn a_small_reflection_beside_blank_pages_is_not_paper() {
        let img = RgbImage::from_fn(4000, 3000, |x, y| {
            let (xf, yf) = (x as f32, y as f32);
            if (800..3560).contains(&x) && (570..1970).contains(&y) {
                let v = 205.0 - 60.0 * (1.0 - (xf - 2180.0).abs() / 100.0).max(0.0);
                return image::Rgb([v as u8; 3]);
            }
            if (540..1300).contains(&x) && y < 570 {
                return image::Rgb([200, 198, 190]);
            }
            let g = 12.0 * (xf / 90.0 + 2.0 * (yf / 500.0).sin()).sin();
            image::Rgb([85.0 + g, 62.0 + g, 38.0 + g].map(|v| v as u8))
        });
        let mut locate = || {
            Some(GrayImage::from_fn(1000, 750, |x, y| {
                image::Luma([((200..890).contains(&x) && (143..492).contains(&y)) as u8 * 255])
            }))
        };
        let l = Some(&mut locate as Locate);
        let s = detect_full(&img, Layout::Auto, None, &[], None, None, None, &[], l).unwrap();
        assert_eq!((s.pages.len(), s.supports.len()), (2, 0));
        assert_eq!(s.text_outside, 0.0, "no text is no doubt");
        for p in &s.pages {
            let top = p.top.iter().map(|t| t[1]).fold(f32::MAX, f32::min);
            assert!(
                (top - 570.0).abs() < 40.0,
                "top edge at {top}, should be 570"
            );
        }
    }

    /// 2026-12-29: text read on the whole capture is a second witness. A
    /// page beside a dark one is all the paper the colors see, and they are
    /// sure of it; the text on the other says there is more.
    #[test]
    fn text_outside_the_paper_is_a_doubt() {
        let img = RgbImage::from_fn(4000, 3000, |x, y| {
            let page = (700..2300).contains(&y);
            image::Rgb(match x {
                2000..3000 if page => [215, 213, 208],
                1000..2000 if page => [31, 31, 33],
                _ => [28, 28, 30],
            })
        });
        let line = |x: f32, y: f32| {
            (0..60)
                .map(|i| [x + i as f32 * 12.0, y])
                .collect::<Vec<_>>()
        };
        let rows = |x: f32| (0..10).map(move |k| line(x, 900.0 + 120.0 * k as f32));
        let right: Vec<_> = rows(2140.0).collect();
        let both: Vec<_> = rows(1140.0).chain(rows(2140.0)).collect();
        let find = |text: &[Vec<[f32; 2]>], mask: Option<GrayImage>| {
            let mut asked = 0;
            let mut locate = || {
                asked += 1;
                mask.clone()
            };
            let l = Some(&mut locate as Locate);
            let s = detect_full(&img, Layout::Auto, None, &[], None, None, None, text, l).unwrap();
            (s.text_outside, asked)
        };
        // All text on the paper, or too little to go by: nothing is asked.
        assert_eq!(find(&right, None), (0.0, 0));
        assert_eq!(find(&both[..2], None), (0.0, 0));
        // Text beside it: asked, and told when nothing better is found.
        let (out, asked) = find(&both, None);
        assert!((out - 0.5).abs() < 0.05 && asked == 1, "{out} {asked}");
        // A model pointing at a place with less text does not win.
        let off = GrayImage::from_fn(1000, 750, |x, y| {
            image::Luma([((500..750).contains(&x) && (175..300).contains(&y)) as u8 * 255])
        });
        let (out, asked) = find(&both, Some(off));
        assert!((out - 0.5).abs() < 0.05 && asked == 1, "{out} {asked}");
    }

    /// One corner put by hand on the book: the other three are found from
    /// it. Put where no book has a corner: nothing is made up.
    #[test]
    fn the_other_corners_are_found_from_one() {
        let img = RgbImage::from_fn(4000, 3000, |x, y| {
            if (800..3200).contains(&x) && (650..2350).contains(&y) {
                let v = (210.0 - 90.0 * (1.0 - (x as f32 - 2000.0).abs() / 160.0).max(0.0)) as u8;
                return image::Rgb([v, v, v]);
            }
            let g = 15.0 * (x as f32 / 90.0).sin();
            image::Rgb([140.0, 122.0, 96.0].map(|c: f32| (c + g) as u8))
        });
        let want = [
            [800.0, 650.0],
            [3200.0, 650.0],
            [3200.0, 2350.0],
            [800.0, 2350.0],
        ];
        // As on 2026-12-29: only the left page found, the top right corner
        // then dragged to where it belongs.
        let mut now = [want[0], want[1], [1900.0, 2350.0], want[3]];
        let put = [false, true, false, false];
        let f = refind(&img, Layout::Spread, None, now, put, None).expect("the book");
        assert_eq!(f.corners[1], want[1], "the corner put stays");
        for (g, w) in f.corners.iter().zip(want) {
            assert!((g[0] - w[0]).hypot(g[1] - w[1]) < 45.0, "{:?}", f.corners);
        }
        let spine = f.spine.expect("the spine");
        assert!((spine[0][0] - 2000.0).abs() < 60.0, "{spine:?}");
        now[1] = [2600.0, 1100.0];
        assert_eq!(refind(&img, Layout::Spread, None, now, put, None), None);
    }

    #[test]
    fn shrinking_a_mask() {
        let mut m = vec![0u8; 12 * 9];
        for y in 2..9 {
            for x in 3..10 {
                m[y * 12 + x] = 1;
            }
        }
        let e = erode(&m, 12, 9, 2);
        for y in 0..9 {
            for x in 0..12 {
                // The lower side lies on the image's border and stays.
                let want = (4..9).contains(&y) && (5..8).contains(&x);
                assert_eq!(e[y * 12 + x] != 0, want, "{x}, {y}");
            }
        }
    }

    /// White paper on a white table: no colour tells them apart, only the
    /// page's edge does (the thin shadow a sheet casts on the side away from
    /// the light, a faint line where it is cut, the fold's shade). Both
    /// pages come out the size they have on the dark mat.
    #[test]
    fn white_paper_on_a_white_table_is_found() {
        let spread = |table: [f32; 3], edges: bool| {
            // Repeatable grain, ±3 levels.
            let grain = |x: u32, y: u32| {
                let v =
                    ((x as u64 * 0x9E37_79B9) ^ (y as u64 * 0xC2B2_AE3D)).wrapping_mul(0xBF58_476D);
                ((v >> 20) % 7) as f32 - 3.0
            };
            let (x0, x1, y0, y1) = (800i32, 3200i32, 650i32, 2350i32);
            RgbImage::from_fn(4000, 3000, |x, y| {
                let (xi, yi) = (x as i32, y as i32);
                let inside = (x0..x1).contains(&xi) && (y0..y1).contains(&yi);
                let mut v = if inside { [236.0, 234.0, 229.0] } else { table };
                if edges {
                    // Shadow below and right of the sheet, fading over 14 px.
                    let below = yi - y1;
                    let right = xi - x1;
                    let near_x = (x0 - 4..x1 + 14).contains(&xi);
                    let near_y = (y0 - 4..y1 + 14).contains(&yi);
                    let mut d = 0.0f32;
                    if (0..14).contains(&below) && near_x {
                        d = d.max(28.0 * (1.0 - below as f32 / 14.0));
                    }
                    if (0..14).contains(&right) && near_y {
                        d = d.max(28.0 * (1.0 - right as f32 / 14.0));
                    }
                    // The cut edge on the lit sides: a faint 4 px line.
                    if ((y0 - 4..y0).contains(&yi) && near_x)
                        || ((x0 - 4..x0).contains(&xi) && near_y)
                    {
                        d = d.max(14.0);
                    }
                    for c in &mut v {
                        *c -= d;
                    }
                }
                // The fold's shade at the spine (on the mat too).
                if inside {
                    let f = (xi - 2000).abs() as f32;
                    let d = 40.0 * (1.0 - f / 70.0).max(0.0);
                    for c in &mut v {
                        *c -= d;
                    }
                }
                let g = grain(x, y);
                image::Rgb(v.map(|c| (c + g).clamp(0.0, 255.0) as u8))
            })
        };
        let print = |img: &mut RgbImage| {
            for k in 0..24 {
                let y = 760 + k * 60;
                for x in (900..1900).chain(2100..3100) {
                    for dy in 0..18 {
                        img.put_pixel(x, y + dy, image::Rgb([40, 40, 40]));
                    }
                }
            }
        };
        let mut mat = spread([15.0, 15.0, 15.0], false);
        print(&mut mat);
        let want: Vec<(u32, u32)> = detect(&mat, Layout::Auto, None)
            .unwrap()
            .pages
            .iter()
            .map(|p| (p.width, p.height))
            .collect();
        for (name, table) in [
            ("white", [237.0, 236.0, 232.0]),
            ("light grey", [226.0, 226.0, 224.0]),
        ] {
            let mut img = spread(table, true);
            print(&mut img);
            let s = detect(&img, Layout::Auto, None).unwrap();
            let got: Vec<(u32, u32)> = s.pages.iter().map(|p| (p.width, p.height)).collect();
            assert_eq!(got.len(), 2, "{name}: {got:?}");
            for (a, b) in got.iter().zip(&want) {
                assert!(
                    a.0.abs_diff(b.0) < 12 && a.1.abs_diff(b.1) < 12,
                    "{name}: {got:?}, on the mat {want:?}"
                );
            }
            assert!(s.supports.is_empty(), "{name}: table taken for a hand");
        }
    }

    /// Automatic: a spread with one page held up toward the camera (far
    /// taller than the other) is still two pages.
    #[test]
    fn automatic_finds_a_spread_with_a_page_held_up() {
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        for x in 1000..3000 {
            let h = if x < 1700 { 1350 } else { 800 };
            for y in 1500 - h..1500 + h {
                img.put_pixel(x, y, image::Rgb([230, 230, 225]));
            }
        }
        let s = detect(&img, Layout::Auto, None).unwrap();
        assert_eq!(s.pages.len(), 2);
    }

    /// An edge traced into the paper and out again (dark print at the
    /// edge) is a notch; a step that stays is not.
    #[test]
    fn notches_in_an_edge_are_found() {
        let anchor = vec![true; 400];
        let mut bot = vec![900.0f32; 400];
        for v in &mut bot[150..230] {
            *v = 600.0;
        }
        let n = notches(&bot, &anchor, -1.0, 700.0);
        assert!(n[150..230].iter().all(|&b| b));
        assert!(!n[..149].iter().any(|&b| b) && !n[231..].iter().any(|&b| b));
        let mut step = vec![900.0f32; 400];
        for v in &mut step[200..] {
            *v = 600.0;
        }
        assert!(!notches(&step, &anchor, -1.0, 700.0).contains(&true));
        // A top edge's notch goes down (inward is +1).
        let mut top = vec![200.0f32; 400];
        for v in &mut top[100..140] {
            *v = 400.0;
        }
        assert!(
            notches(&top, &anchor, 1.0, 700.0)[100..140]
                .iter()
                .all(|&b| b)
        );
    }

    /// A spread with a dark gutter: the spine is found there, its place
    /// across the spread is told back from the capture, and a spine put by
    /// hand elsewhere is used instead.
    #[test]
    fn the_spine_can_be_put_by_hand() {
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        for y in 700..2300 {
            for x in 800..3200 {
                // Gutter shadow at 45 % across.
                let d = (x as f32 - 1880.0).abs();
                let v = if d < 40.0 { 150 } else { 232 };
                img.put_pixel(x, y, image::Rgb([v, v, v - 5]));
            }
        }
        let s = detect(&img, Layout::Spread, None).unwrap();
        let [t, b] = s.spine.unwrap();
        let found = s
            .spine_fraction([(t[0] + b[0]) / 2.0, (t[1] + b[1]) / 2.0])
            .unwrap();
        assert!((found - 0.45).abs() < 0.02, "{found}");
        let by_hand =
            detect_at(&img, Layout::Spread, None, &[], Some(SpineEdit::Share(0.6))).unwrap();
        let [t, b] = by_hand.spine.unwrap();
        let f = by_hand
            .spine_fraction([(t[0] + b[0]) / 2.0, (t[1] + b[1]) / 2.0])
            .unwrap();
        assert!((f - 0.6).abs() < 0.01, "{f}");
        assert!(by_hand.pages[0].width > by_hand.pages[1].width);
        // Never at the very edge.
        let edge = detect_at(&img, Layout::Spread, None, &[], Some(SpineEdit::Share(0.0))).unwrap();
        let [t, _] = edge.spine.unwrap();
        assert!(edge.spine_fraction(t).unwrap() >= SPINE_LIMIT - 0.01);
        // Each end put on its own: the spine at a slant, the pages split
        // along it (the left page wider at the top than at the bottom).
        let ends = SpineEdit::Ends {
            top: [2200.0, 700.0],
            bottom: [1900.0, 2300.0],
        };
        let s = detect_at(&img, Layout::Spread, None, &[], Some(ends)).unwrap();
        let [t, b] = s.spine.unwrap();
        assert!(
            (t[0] - 2200.0).abs() < 8.0 && (b[0] - 1900.0).abs() < 8.0,
            "{t:?} {b:?}"
        );
        let left = &s.pages[0];
        let (tt, bb) = (left.top.last().unwrap(), left.bottom.last().unwrap());
        assert!((tt[0] - 2200.0).abs() < 8.0 && (bb[0] - 1900.0).abs() < 8.0);
        assert!(
            (left.top[0][0] - left.bottom[0][0]).abs() < 8.0,
            "the outer side stays upright"
        );
    }

    /// The pages beneath showing above the top page over part of its width
    /// meet its edge in a step: that stretch goes onto the page's edge. A
    /// page's edge bending outwards smoothly stays as measured.
    #[test]
    fn what_shows_beyond_the_page_is_left_out() {
        let n = 400;
        let mut raw: Vec<f32> = (0..n).map(|x| if x < 150 { 92.0 } else { 100.0 }).collect();
        let mut v = smooth(&raw, 0, n - 1);
        inner_edge(&mut v, &raw, 0, n - 1, 1.0);
        let worst = v[..140]
            .iter()
            .map(|y| (y - 100.0).abs())
            .fold(0.0, f32::max);
        assert!(worst < 1.0, "{worst}");
        // Bottom edge, the same upside down.
        let bot: Vec<f32> = raw.iter().map(|y| 1100.0 - y).collect();
        let mut vb = smooth(&bot, 0, n - 1);
        inner_edge(&mut vb, &bot, 0, n - 1, -1.0);
        let worst = vb[..140]
            .iter()
            .map(|y| (y - 1000.0).abs())
            .fold(0.0, f32::max);
        assert!(worst < 1.0, "{worst}");
        // A smooth bulge outwards of 6 px is the page itself.
        raw = (0..n)
            .map(|x| 100.0 - 6.0 * (std::f32::consts::PI * x as f32 / n as f32).sin().powi(4))
            .collect();
        let s = smooth(&raw, 0, n - 1);
        let mut v = s.clone();
        inner_edge(&mut v, &raw, 0, n - 1, 1.0);
        assert_eq!(v, s);
    }

    /// A bound book's gutter lies lowest: where the edges dip toward each
    /// other is the spine, even with a dark picture beside it.
    #[test]
    fn the_spine_is_where_the_pages_dip() {
        let (w, h) = (1000u32, 600u32);
        let mut work = GrayImage::from_pixel(w, h, image::Luma([230]));
        for y in 100..500 {
            for x in 380..470 {
                work.put_pixel(x, y, image::Luma([60]));
            }
        }
        let dip = |x: usize| 10.0 * (1.0 - (x as f32 - 520.0).abs() / 40.0).max(0.0);
        let top: Vec<f32> = (0..w as usize).map(|x| 100.0 + dip(x)).collect();
        let bot: Vec<f32> = (0..w as usize).map(|x| 500.0 - dip(x) / 2.0).collect();
        let s = find_spine(&work, &top, &bot, 100, 900);
        assert!((s as i32 - 520).abs() <= 3, "{s}");
    }

    /// The page stack at the outer side — thin edges 4 px apart over the
    /// first 120 full px — is trimmed to its end; a plain edge, or a
    /// picture printed to the edge (no two bands alike), is not.
    #[test]
    fn the_page_turned_away_is_the_one_left_out() {
        // As measured on hand-held shots (0013): 49 px and 1727 px of lift
        // on pages about 3030 px tall.
        let g = |max_lift: f32| PageGeom {
            top: vec![[0.0, 0.0]; 2],
            bottom: vec![[0.0, 1.0]; 2],
            arc: vec![0.0, 1.0],
            width: 2000,
            height: 3030,
            max_lift,
        };
        assert_eq!(turned_away(&[g(49.0), g(1727.0)]), 1);
        assert_eq!(turned_away(&[g(1720.0), g(99.0)]), 0);
    }

    #[test]
    fn the_page_stack_at_the_side_is_trimmed() {
        let at = |_x: f32| (100.0f32, 700.0f32);
        // Detection px → full px across, from the edge at 50 (detection).
        let stack = |p: [f32; 2]| {
            let u = ((p[0] - 50.0) * 4.0).round() as i32;
            if u < 120 && u % 4 == 0 { 150.0 } else { 220.0 }
        };
        let cut = stack_strip(&stack, &at, 50.0, 1.0, 600.0, 4.0);
        assert!((29..=34).contains(&cut), "{cut}");
        let plain = |_p: [f32; 2]| 220.0;
        assert_eq!(stack_strip(&plain, &at, 50.0, 1.0, 600.0, 4.0), 0);
        // A picture: dark and light patches changing down the page.
        let picture = |p: [f32; 2]| {
            let (u, y) = ((p[0] * 4.0) as i32, (p[1] / 37.0) as i32);
            if (u / 3 + y * 7) % 5 < 2 { 60.0 } else { 200.0 }
        };
        let cut = stack_strip(&picture, &at, 50.0, 1.0, 600.0, 4.0);
        assert!(cut < 5, "{cut}");
    }

    /// Pages fanned out beside the top page, one faint edge 160 full px
    /// in and print from 400: with the other outer margin 200, the page is
    /// cut at that edge; with the margins alike, or no edge, it is not.
    #[test]
    fn an_outer_margin_far_wider_than_the_other_is_cut_at_its_edge() {
        let at = |_x: f32| (100.0f32, 700.0f32);
        let page = |edge: bool| {
            move |p: [f32; 2]| {
                let u = ((p[0] - 50.0) * 4.0).round() as i32;
                if u >= 400 && (p[1] * 4.0) as i32 % 40 < 6 {
                    40.0
                } else if edge && u < 160 {
                    205.0
                } else {
                    200.0
                }
            }
        };
        let side = outer_side(&page(true), &at, 50.0, 1.0, 600.0, 4.0).unwrap();
        assert!((398..=402).contains(&side.margin), "{}", side.margin);
        let cut = side.trim_to(200, 4.0);
        assert!((40..=42).contains(&cut), "{cut} {:?}", side.edges);
        assert_eq!(side.trim_to(380, 4.0), 0);
        let plain = outer_side(&page(false), &at, 50.0, 1.0, 600.0, 4.0).unwrap();
        assert_eq!(plain.trim_to(200, 4.0), 0, "{:?}", plain.edges);
    }

    /// A cover in a colour round the paper is not page.
    #[test]
    fn a_coloured_cover_is_left_out() {
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        for y in 700..2300 {
            for x in 1300..2700 {
                img.put_pixel(x, y, image::Rgb([200, 180, 40]));
            }
        }
        for y in 760..2240 {
            for x in 1360..2640 {
                img.put_pixel(x, y, image::Rgb([232, 232, 226]));
            }
        }
        let s = detect(&img, Layout::Single, None).unwrap();
        let p = &s.pages[0];
        assert!((p.width as i32 - 1280).abs() < 40, "{}", p.width);
        assert!((p.height as i32 - 1480).abs() < 30, "{}", p.height);
    }

    /// The angle from the top and bottom edges agrees with the one from
    /// the sides (used when hands hold both sides).
    #[test]
    fn level_edges_give_the_same_angle() {
        let (w, h) = (800usize, 600usize);
        let t = 3f32.to_radians();
        let (cx, cy) = (400.0f32, 300.0f32);
        let mask: Vec<u8> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32 - cx, (i / w) as f32 - cy);
                // Into the sheet's own frame (turned back by t).
                let (u, v) = (x * t.cos() + y * t.sin(), -x * t.sin() + y * t.cos());
                (u.abs() < 250.0 && v.abs() < 180.0) as u8
            })
            .collect();
        let sup = vec![0u8; w * h];
        let sides = spread_angle(&mask, &sup, w as u32, h as u32).unwrap();
        let level = level_angle(&mask, &sup, w, h).unwrap();
        assert!(
            (sides - level).abs() < 0.2f32.to_radians(),
            "{sides} {level}"
        );
        assert!((sides - t).abs() < 0.3f32.to_radians(), "{sides}");
    }

    /// A coloured picture printed to the paper's edge is page, not a cover
    /// (2026-12-07, a magazine cover's grass and tent).
    #[test]
    fn a_picture_to_the_edge_is_kept() {
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        for y in 700..2300 {
            for x in 1500..2600 {
                let c = if y > 1500 {
                    [70, 120, 40]
                } else {
                    [232, 232, 226]
                };
                img.put_pixel(x, y, image::Rgb(c));
            }
        }
        let s = detect(&img, Layout::Single, None).unwrap();
        let p = &s.pages[0];
        assert!((p.height as i32 - 1600).abs() < 40, "{}", p.height);
        assert!((p.width as i32 - 1100).abs() < 40, "{}", p.width);
    }

    /// A page edge traced with a gentle wobble (a ragged cloth seam, ±8 px
    /// over 480 px) is taken as the one smooth line a page's edge is
    /// (2026-12-06, 0025: the outline wobbled by a millimetre, and the
    /// text with it).
    #[test]
    fn a_wobbly_traced_edge_becomes_one_smooth_curve() {
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        for x in 1000..3000u32 {
            let wob = 8.0 * (x as f32 * std::f32::consts::TAU / 480.0).sin();
            for y in (800.0 + wob) as u32..2200 {
                img.put_pixel(x, y, image::Rgb([230, 230, 225]));
            }
        }
        let single = detect(&img, Layout::Single, None).unwrap();
        let spread = detect(&img, Layout::Spread, None).unwrap();
        // Away from the corners, and from the spine of a spread by 5 cm:
        // there the curve may bend sharply (the gutter's dip), so a wave
        // of this size is still followed (not yet told from a dip).
        let away = |lo: f32, hi: f32, top: &[[f32; 2]]| -> Vec<[f32; 2]> {
            top.iter()
                .copied()
                .filter(|p| p[0] > lo && p[0] < hi)
                .collect()
        };
        let mid = spread.pages[0].top.last().unwrap()[0];
        for inner in [
            away(1150.0, 2850.0, &single.pages[0].top),
            away(1150.0, mid - 500.0, &spread.pages[0].top),
            away(mid + 500.0, 2850.0, &spread.pages[1].top),
        ] {
            smooth_line(&inner);
        }
    }

    /// Asserts that an edge (points) is one smooth line, close to straight.
    fn smooth_line(inner: &[[f32; 2]]) {
        let n = inner.len() as f32;
        let (mx, my) = inner
            .iter()
            .fold((0.0, 0.0), |(a, b), p| (a + p[0] / n, b + p[1] / n));
        let k = inner.iter().map(|p| (p[0] - mx) * (p[1] - my)).sum::<f32>()
            / inner.iter().map(|p| (p[0] - mx).powi(2)).sum::<f32>();
        let worst = inner
            .iter()
            .map(|p| (p[1] - my - k * (p[0] - mx)).abs())
            .fold(0.0, f32::max);
        // One smooth line: it may bend, but not back and forth like the
        // trace (≈ 8 turns over this stretch). Turns counted past 1 px.
        let mut turns = 0;
        let (mut lo, mut hi, mut up) = (inner[0][1], inner[0][1], None);
        for p in inner {
            let y = p[1];
            if up != Some(false) && y < hi - 1.0 {
                turns += usize::from(up.is_some());
                (up, lo) = (Some(false), y);
            } else if up != Some(true) && y > lo + 1.0 {
                turns += usize::from(up.is_some());
                (up, hi) = (Some(true), y);
            }
            (lo, hi) = (lo.min(y), hi.max(y));
        }
        assert!(turns <= 3, "the edge turns {turns} times");
        assert!(worst < 6.0, "the edge strays {worst} px from straight");
    }

    /// A cover's cloth lying over the right part of the page's top edge:
    /// the edge runs on without a step where the cloth begins (the step
    /// bent the text, 2026-12-06), and no cloth shows along the crop.
    #[test]
    fn cloth_over_part_of_the_top_edge_makes_no_step() {
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        for y in 800..2200 {
            for x in 1000..3000 {
                img.put_pixel(x, y, image::Rgb([230, 230, 225]));
            }
        }
        // The cloth: from above the page down over its edge by 32 px,
        // its edge coming in over 40 px (a sharp step was already taken
        // out as something beyond the page).
        for x in 2000..3000 {
            for y in 680..800 + (x - 2000).min(40) * 32 / 40 {
                img.put_pixel(x, y, image::Rgb([200, 180, 40]));
            }
        }
        let s = detect(&img, Layout::Single, None).unwrap();
        let p = &s.pages[0];
        let top_at = |x: f32| {
            p.top
                .iter()
                .min_by(|a, b| (a[0] - x).abs().total_cmp(&(b[0] - x).abs()))
                .unwrap()[1]
        };
        let (bare, under) = (top_at(1500.0), top_at(2500.0));
        assert!((bare - under).abs() < 10.0, "step: {bare} vs {under}");
        assert!(bare >= 830.0 && under >= 830.0, "{bare} {under}");
        let f = flatten(&img, p, &[], None);
        for x in (0..f.width()).step_by(7) {
            for y in 0..4 {
                let [r, _, b] = f.get_pixel(x, y).0;
                assert!(r as i32 - b as i32 <= 40, "cloth at ({x}, {y})");
            }
        }
    }

    /// The outline corrected by hand, a corner at a time: each corner put
    /// moves on its own; the others stay where they were found.
    #[test]
    fn the_outline_can_be_corrected_by_hand() {
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        for y in 800..2200 {
            for x in 1000..3000 {
                img.put_pixel(x, y, image::Rgb([230, 230, 225]));
            }
        }
        let found = detect(&img, Layout::Single, None).unwrap();
        let a = &found.pages[0];
        let (tr, br) = (*a.top.last().unwrap(), *a.bottom.last().unwrap());
        // The top right corner pulled in by 400 px: that corner alone moves
        // (the bottom right stays), so the right side runs at a slant.
        let mut e = OutlineEdit::default();
        e.corners[1] = Some([tr[0] - 400.0, tr[1]]);
        let s = detect_corrected(&img, Layout::Single, None, &[], None, Some(&e)).unwrap();
        let b = &s.pages[0];
        let (tr2, br2) = (b.top.last().unwrap(), b.bottom.last().unwrap());
        assert!((tr2[0] - (tr[0] - 400.0)).abs() < 8.0, "{tr:?} {tr2:?}");
        assert!((br2[0] - br[0]).abs() < 8.0, "{br:?} {br2:?}");
        assert!(
            b.width < a.width && b.width + 400 > a.width,
            "{} {}",
            a.width,
            b.width
        );
        // The top left corner lowered by 200 px: the top runs through it,
        // and its right end stays.
        let mut e = OutlineEdit::default();
        let tl = a.top[0];
        e.corners[0] = Some([tl[0], tl[1] + 200.0]);
        let s = detect_corrected(&img, Layout::Single, None, &[], None, Some(&e)).unwrap();
        let b = &s.pages[0];
        assert!((b.top[0][1] - tl[1] - 200.0).abs() < 8.0);
        assert!(
            (b.top.last().unwrap()[1] - tr[1]).abs() < 8.0,
            "the right end of the top stays"
        );
        // Put again where it was found, a corner changes nothing.
        let mut e = OutlineEdit::default();
        e.corners[2] = Some(br);
        let s = detect_corrected(&img, Layout::Single, None, &[], None, Some(&e)).unwrap();
        assert!((s.pages[0].width as i32 - a.width as i32).abs() < 10);
        // A move on the capture comes back as the same move (no rotation).
        let d = s.work_delta([100.0, 100.0], [130.0, 90.0]);
        assert!(
            (d[0] - 30.0).abs() < 0.5 && (d[1] + 10.0).abs() < 0.5,
            "{d:?}"
        );
        // Nonsense is refused: a left corner beyond the right side.
        let mut bad = OutlineEdit::default();
        bad.corners[0] = Some([tr[0] + 500.0, tl[1]]);
        assert!(detect_corrected(&img, Layout::Single, None, &[], None, Some(&bad)).is_err());
    }

    /// A thumb (with its hand on the mat) over the left edge is found and
    /// painted out; the same colour *printed* inside the page is not.
    #[test]
    fn thumb_over_the_edge_is_painted_out() {
        let paper = image::Rgb([230, 230, 225]);
        let skin = image::Rgb([200, 150, 120]);
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        let fill = |img: &mut RgbImage, x0, x1, y0, y1, c| {
            for y in y0..y1 {
                for x in x0..x1 {
                    img.put_pixel(x, y, c);
                }
            }
        };
        fill(&mut img, 1000, 3000, 800, 2200, paper);
        for k in 0..20 {
            let y = 900 + k * 60;
            fill(&mut img, 1100, 2900, y, y + 20, image::Rgb([40, 40, 40]));
        }
        fill(&mut img, 2200, 2500, 1000, 1300, skin); // printed
        fill(&mut img, 300, 760, 1250, 1900, skin); // palm on the mat
        fill(&mut img, 700, 1250, 1400, 1600, skin); // thumb over the edge
        let s = detect(&img, Layout::Single, None).unwrap();
        assert_eq!(s.supports.len(), 1, "{:?}", s.supports.len());
        let sp = &s.supports[0];
        // On the page: 250 × 200 px of thumb (+ the dilated rim).
        assert!(
            (40_000.0..90_000.0).contains(&sp.on_page_area),
            "{}",
            sp.on_page_area
        );
        let p = &s.pages[0];
        assert!((p.width as i32 - 2000).abs() < 40, "{}", p.width);
        assert!((p.height as i32 - 1400).abs() < 20, "{}", p.height);
        let f = flatten(&img, p, &s.supports, None);
        let near = |a: image::Rgb<u8>, b: image::Rgb<u8>| {
            (0..3).all(|k| (a[k] as i32 - b[k] as i32).abs() < 12)
        };
        let thumb = *f.get_pixel(120, 700);
        assert!(near(thumb, paper), "thumb not painted out: {thumb:?}");
        let printed = *f.get_pixel(1350, 350);
        assert!(near(printed, skin), "printed hand touched: {printed:?}");
        // Without painting, the thumb is still there.
        let raw = flatten(&img, p, &[], None);
        assert!(near(*raw.get_pixel(120, 700), skin));
    }

    /// A whole bare hand coming in from the edge of the photo, far wider
    /// than the opening that cuts off fingers, with a shaded grey part of
    /// the arm beside it: the page keeps its own edges and is not tilted, and the
    /// same skin colour printed on the page is left alone (2026-12-06
    /// parity test: the spread came out tilted 12°).
    #[test]
    fn whole_hand_from_the_frame_edge_is_not_paper() {
        let paper = image::Rgb([230, 230, 225]);
        let skin = image::Rgb([200, 150, 120]);
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        let fill = |img: &mut RgbImage, x0, x1, y0, y1, c| {
            for y in y0..y1 {
                for x in x0..x1 {
                    img.put_pixel(x, y, c);
                }
            }
        };
        fill(&mut img, 1000, 3000, 800, 2200, paper);
        for k in 0..20 {
            let y = 900 + k * 60;
            fill(&mut img, 1100, 2900, y, y + 20, image::Rgb([40, 40, 40]));
        }
        fill(&mut img, 2200, 2500, 1000, 1300, skin); // printed
        fill(&mut img, 0, 1300, 1300, 2000, skin); // hand, over the edge
        fill(&mut img, 0, 900, 2000, 2600, image::Rgb([110, 110, 110])); // shade
        let s = detect(&img, Layout::Single, None).unwrap();
        assert!(s.angle_deg.abs() < 0.5, "tilted {}", s.angle_deg);
        let p = &s.pages[0];
        assert!((p.width as i32 - 2000).abs() < 40, "{}", p.width);
        assert!((p.height as i32 - 1400).abs() < 20, "{}", p.height);
        let near = |a: image::Rgb<u8>, b: image::Rgb<u8>| {
            (0..3).all(|k| (a[k] as i32 - b[k] as i32).abs() < 12)
        };
        let f = flatten(&img, p, &s.supports, None);
        let printed = *f.get_pixel(1350, 350);
        assert!(near(printed, skin), "printed hand touched: {printed:?}");
        let under = *f.get_pixel(150, 1000);
        assert!(near(under, paper), "hand not painted out: {under:?}");
    }

    /// A finger over the bottom edge (cot-blue, hand below the page) does
    /// not pull the traced edge down or up.
    #[test]
    fn finger_over_the_bottom_edge_keeps_the_edge() {
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        let fill = |img: &mut RgbImage, x0, x1, y0, y1, c| {
            for y in y0..y1 {
                for x in x0..x1 {
                    img.put_pixel(x, y, c);
                }
            }
        };
        fill(&mut img, 1000, 3000, 800, 2200, image::Rgb([230, 230, 225]));
        let cot = image::Rgb([60, 110, 200]);
        fill(&mut img, 1700, 2500, 2500, 3000, cot); // hand, off the frame
        fill(&mut img, 2000, 2200, 1950, 2500, cot); // finger up over the edge
        let s = detect(&img, Layout::Single, None).unwrap();
        assert_eq!(s.supports.len(), 1);
        let p = &s.pages[0];
        assert!((p.height as i32 - 1400).abs() < 20, "{}", p.height);
        assert!(p.max_lift < 10.0, "{}", p.max_lift);
        for (t, b) in p.top.iter().zip(&p.bottom) {
            assert!((b[1] - 2200.0).abs() < 12.0, "bottom edge at {b:?}");
            assert!((t[1] - 800.0).abs() < 12.0, "top edge at {t:?}");
        }
    }

    #[test]
    fn fingers_known_from_a_model_replace_those_found_by_colour() {
        let mut img = RgbImage::from_pixel(4000, 3000, image::Rgb([15, 15, 15]));
        let fill = |img: &mut RgbImage, x0, x1, y0, y1, c| {
            for y in y0..y1 {
                for x in x0..x1 {
                    img.put_pixel(x, y, c);
                }
            }
        };
        fill(&mut img, 1000, 3000, 800, 2200, image::Rgb([230, 230, 225]));
        let cot = image::Rgb([60, 110, 200]);
        fill(&mut img, 1700, 2500, 2500, 3000, cot); // hand, off the frame
        fill(&mut img, 2000, 2200, 1950, 2500, cot); // finger up over the edge
        // The model's mask, at a quarter of the capture: hand and finger.
        let mut known = GrayImage::new(1000, 750);
        for (x, y, p) in known.enumerate_pixels_mut() {
            let (x, y) = (x * 4, y * 4);
            let hand = (1700..2500).contains(&x) && y >= 2500;
            let finger = (2000..2200).contains(&x) && (1950..2500).contains(&y);
            p[0] = if hand || finger { 255 } else { 0 };
        }
        let s = detect_full(
            &img,
            Layout::Single,
            None,
            &[],
            None,
            None,
            Some(&known),
            &[],
            None,
        )
        .unwrap();
        assert_eq!(s.supports.len(), 1);
        for (t, b) in s.pages[0].top.iter().zip(&s.pages[0].bottom) {
            assert!((b[1] - 2200.0).abs() < 12.0, "bottom edge at {b:?}");
            assert!((t[1] - 800.0).abs() < 12.0, "top edge at {t:?}");
        }
        // A mask without fingers: none, whatever the colours say.
        let none = GrayImage::new(1000, 750);
        let s = detect_full(
            &img,
            Layout::Single,
            None,
            &[],
            None,
            None,
            Some(&none),
            &[],
            None,
        )
        .unwrap();
        assert!(s.supports.is_empty());
    }
}

#[cfg(test)]
mod holder_tests {
    use super::*;
    use image::Rgb;

    const MAT: Rgb<u8> = Rgb([33, 34, 34]);
    const COT: Rgb<u8> = Rgb([225, 190, 40]);
    /// Full-resolution pixels per mm when uncalibrated (265 ppi).
    const PX_MM: f32 = 265.0 / 25.4;

    fn rect(img: &mut RgbImage, x: f32, y: f32, w: f32, h: f32, c: Rgb<u8>) {
        let (x0, y0) = ((x * PX_MM) as u32, (y * PX_MM) as u32);
        for yy in y0..y0 + (h * PX_MM) as u32 {
            for xx in x0..x0 + (w * PX_MM) as u32 {
                img.put_pixel(xx, yy, c);
            }
        }
    }

    /// A page (150 × 210 mm) with text lines on the mat.
    fn page() -> RgbImage {
        let mut img = RgbImage::from_pixel(2600, 2600, MAT);
        rect(&mut img, 20.0, 20.0, 150.0, 210.0, Rgb([232, 228, 218]));
        for k in 0..30 {
            rect(
                &mut img,
                35.0,
                35.0 + k as f32 * 6.0,
                120.0,
                2.0,
                Rgb([30, 30, 30]),
            );
        }
        img
    }

    /// ⚑ 2026-12-29: photos of wood in a book were painted out, being the
    /// brown of a taught orange holder's shaded side.
    #[test]
    fn a_brown_photo_is_no_orange_holder() {
        let mat = image::Rgb([28, 28, 30]);
        let (orange, shade) = (image::Rgb([235, 120, 20]), image::Rgb([92, 48, 18]));
        // A holder of 200 x 160 px, a quarter of it lit.
        let holder =
            |x: u32, y: u32| (x < 200 && y < 160).then_some(if x < 50 { orange } else { shade });
        let empty = RgbImage::from_pixel(3200, 2400, mat);
        let shot = RgbImage::from_fn(3200, 2400, |x, y| {
            let at = x.checked_sub(400).zip(y.checked_sub(400));
            at.and_then(|(x, y)| holder(x, y)).unwrap_or(mat)
        });
        let det = uncalibrated_ppi(3200) / 25.4 / shrink(3200) as f32;
        let holders = teach(&detection_size(&shot), &detection_size(&empty), det);
        assert_eq!(holders.len(), 1);
        let page = |photo: bool| {
            RgbImage::from_fn(3200, 2400, |x, y| {
                if !(600..2600).contains(&x) || !(300..2100).contains(&y) {
                    return mat;
                }
                let at = x.checked_sub(1500).zip(y.checked_sub(1100));
                match at.and_then(|(x, y)| holder(x, y)) {
                    Some(_) if photo => shade,
                    Some(c) => c,
                    None => image::Rgb([228, 226, 220]),
                }
            })
        };
        let found = |photo| {
            let s = detect_with(&page(photo), Layout::Single, None, &holders).unwrap();
            s.supports.len()
        };
        assert_eq!(found(false), 1, "the holder");
        assert_eq!(found(true), 0, "a photo");
    }

    /// A yellow finger cot taught on the empty mat is found lying wholly
    /// on the page; untaught it is not; a small yellow print stays, and so
    /// does a long strip of its colour.
    #[test]
    fn a_taught_holder_on_the_page_is_found() {
        let empty = RgbImage::from_pixel(2600, 2600, MAT);
        let mut shot = empty.clone();
        rect(&mut shot, 100.0, 100.0, 20.0, 30.0, COT);
        // A 25 cm crop at 265 ppi, not a whole camera frame: its scale is
        // given, as a calibration would.
        let det = 265.0 / 25.4 / shrink(2600) as f32;
        let at_265 = Rectify {
            m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            ppi: 265.0,
        };
        let holders = teach(&detection_size(&shot), &detection_size(&empty), det);
        assert_eq!(holders.len(), 1);
        assert!(
            (holders[0].area_mm2 - 600.0).abs() < 120.0,
            "{}",
            holders[0].area_mm2
        );

        let mut book = page();
        rect(&mut book, 90.0, 120.0, 18.0, 28.0, COT); // the cot, on the page
        rect(&mut book, 40.0, 214.0, 3.0, 3.0, COT); // a small yellow print
        let with = detect_with(&book, Layout::Single, Some(&at_265), &holders).unwrap();
        assert_eq!(with.supports.len(), 1, "the cot");
        let s = &with.supports[0];
        let cx = s.outline.iter().map(|p| p[0]).sum::<f32>() / s.outline.len() as f32 / PX_MM;
        assert!((cx - 99.0).abs() < 6.0, "found at x {cx} mm");
        let without = detect(&book, Layout::Single, None).unwrap();
        assert!(without.supports.is_empty());
        // Its length is learned (30 mm); a strip of the same colour along
        // the page's side, six times as long (a book's cover showing), is
        // not a cot.
        assert!(
            (holders[0].length_mm - 30.0).abs() < 4.0,
            "{}",
            holders[0].length_mm
        );
        let mut book = page();
        rect(&mut book, 158.0, 30.0, 8.0, 180.0, COT);
        let s = detect_with(&book, Layout::Single, Some(&at_265), &holders).unwrap();
        assert!(s.supports.is_empty(), "{} found", s.supports.len());
    }
}
