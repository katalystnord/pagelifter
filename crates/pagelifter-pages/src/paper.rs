//! The paper on a light table told by its hue, learned from the picture.
//!
//! The first look (`not_surface`) asks which colors are rare around the
//! frame's border. ⚑ On pale laminate (2026-12-29, "Nordiska träslag") the
//! shadow in the gutter and the gray bars of a printed table were as bright
//! as the wood and counted as table: the spread fell in two along the spine
//! and only one page was kept. But shaded paper keeps its hue (neutral) and
//! so does shaded wood (warm). So what the first look found only teaches
//! what paper looks like here; every pixel is then judged by hue, with
//! brightness as a minor hint, and the lesson is repeated on the result.

use image::RgbImage;

use crate::{erode, fill_holes, largest_component};

/// Hue bins each way, and brightness bins.
const HUE: usize = 48;
const LUM: usize = 8;
/// The hue axes reach ± this (a share of the pixel's brightness).
const REACH: f32 = 0.35;
/// A first look smaller than this share of the frame teaches nothing.
const SEED_LEAST: f32 = 0.03;

/// Grows `first` (the first look's mask) to the whole paper. None when what
/// comes out is not the shape of a book or a sheet.
pub(crate) fn by_hue(rgb: &RgbImage, outside: &[u8], first: &[u8]) -> Option<Vec<u8>> {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let found = first.iter().filter(|&&v| v != 0).count();
    if (found as f32) < SEED_LEAST * (w * h) as f32 {
        return None;
    }
    let m = grow(rgb, outside, None, first.to_vec())?;
    page_shaped(&m, w, h).then_some(m)
}

/// The same without a first look: whatever lies in the middle of the
/// picture is taken for the book (a dark cover on wood). A closed book is
/// a stiff rectangle: that is what comes out, so that a cover's pattern
/// and labels leave no ragged edge.
pub(crate) fn from_middle(rgb: &RgbImage, outside: &[u8]) -> Option<Vec<u8>> {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let mid = |v: usize, n: usize| v * 100 >= n * 35 && v * 100 < n * 65;
    let seed = (0..w * h)
        .map(|i| (mid(i % w, w) && mid(i / w, h)) as u8)
        .collect();
    rectangle(
        &shaped(grow(rgb, outside, None, seed)?, outside, w, h)?,
        w,
        h,
    )
}

/// The same, learned from inside the outline `q` (detection px) put by
/// hand: its corners, in order round it.
pub(crate) fn from_outline(rgb: &RgbImage, outside: &[u8], q: &[[f32; 2]; 4]) -> Option<Vec<u8>> {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let c = [0, 1].map(|k| q.iter().map(|p| p[k]).sum::<f32>() / 4.0);
    // Well inside it, as its corners may not all be right yet.
    let q = q.map(|p| [0, 1].map(|k| c[k] + (p[k] - c[k]) * 0.85));
    let inside = |x: f32, y: f32| {
        let side = |i: usize| {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
        };
        (0..4).all(|i| side(i) >= 0.0) || (0..4).all(|i| side(i) <= 0.0)
    };
    let seed = (0..w * h)
        .map(|i| inside((i % w) as f32, (i / w) as f32) as u8)
        .collect();
    shaped(grow(rgb, outside, None, seed)?, outside, w, h)
}

/// The book's mask when a model has said roughly where it is (`at`): its
/// edge is traced by hue, but only there. `first`: the first look's mask;
/// `cover`: a closed book. None when `at` is not the shape of a book.
pub(crate) fn located(
    rgb: &RgbImage,
    outside: &[u8],
    first: &[u8],
    at: &[u8],
    cover: bool,
) -> Option<Vec<u8>> {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let at: Vec<u8> = at.iter().zip(outside).map(|(a, o)| a & (1 - o)).collect();
    if !page_shaped(&at, w, h) {
        return None;
    }
    if cover {
        return rectangle(&at, w, h);
    }
    // The model's mask may have a bite out of it: closed first. Hardly any
    // further than its edge, or a reflection there bends the page's.
    let near = dilate(&erode(&dilate(&at, w, h, 25), w, h, 25), w, h, 2);
    let mut m = grow(rgb, outside, Some(&near), at.clone())
        .filter(|m| page_shaped(m, w, h) && overlap(m, &at) > 0.85)
        .unwrap_or(at.clone());
    // What the first look found and the model sees too belongs to it: print
    // at the edge. (Not all inside the hull: a page's edge curves in, and a
    // reflection fills the bay.)
    for i in 0..w * h {
        m[i] |= first[i] & at[i];
    }
    fill_holes(&mut m, w, h);
    Some(m)
}

/// The solid part of `mask` that lies outside `at`, as a share of `at`:
/// a piece of table taken for paper, not a fringe along the edge.
pub(crate) fn beyond(mask: &[u8], at: &[u8], w: usize, h: usize) -> f32 {
    let near = dilate(at, w, h, 6);
    let out: Vec<u8> = mask.iter().zip(&near).map(|(m, a)| m & (1 - a)).collect();
    let solid = erode(&out, w, h, 6).iter().filter(|&&v| v != 0).count();
    solid as f32 / at.iter().filter(|&&v| v != 0).count().max(1) as f32
}

/// The area two masks share, of the area they cover together.
pub(crate) fn overlap(a: &[u8], b: &[u8]) -> f32 {
    let n = |f: fn(u8, u8) -> bool| a.iter().zip(b).filter(|(a, b)| f(**a, **b)).count() as f32;
    n(|a, b| a & b != 0) / n(|a, b| a | b != 0).max(1.0)
}

/// `within`: the paper is looked for only there (the table is still learned
/// from all of the rest).
fn grow(rgb: &RgbImage, outside: &[u8], within: Option<&[u8]>, mut m: Vec<u8>) -> Option<Vec<u8>> {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let bins = bins(rgb);
    let (bx, by) = ((w * 3 / 100).max(1), (h * 3 / 100).max(1));
    let ring = |i: usize| {
        let (x, y) = (i % w, i / w);
        x < bx || y < by || x >= w - bx || y >= h - by
    };
    for _ in 0..3 {
        let inner = erode(&m, w, h, 2);
        let near = dilate(&m, w, h, 20);
        let paper = histogram(&bins, |i| inner[i] != 0 && outside[i] == 0)?;
        let table = histogram(&bins, |i| outside[i] == 0 && (ring(i) || near[i] == 0))?;
        let odds: Vec<f32> = paper
            .iter()
            .zip(&table)
            .map(|(p, t)| (p / t).ln().clamp(-4.0, 4.0))
            .collect();
        let score: Vec<f32> = bins.iter().map(|&b| odds[b as usize]).collect();
        let score = box_mean(&score, w, h, 2);
        let fg: Vec<u8> = score
            .iter()
            .zip(outside)
            .enumerate()
            .map(|(i, (&s, &o))| (s > 0.0 && o == 0 && within.is_none_or(|v| v[i] != 0)) as u8)
            .collect();
        m = largest(&open(&fg, w, h, 2), w, h);
        fill_holes(&mut m, w, h);
    }
    // A streak of lamp light on the table, white like paper, runs into the
    // page's edge: anything narrower than ≈ 16 mm is cut off, and the
    // page's own corners given back.
    let body = dilate(&open(&m, w, h, 20), w, h, 4);
    let m: Vec<u8> = m.iter().zip(&body).map(|(a, b)| a & b).collect();
    let m = largest(&m, w, h);
    Some(m)
}

/// `m`, if it is the shape of a book; else with its bays closed (a label or
/// a picture at a cover's side, unlike the rest of it), if it is then.
fn shaped(m: Vec<u8>, outside: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    if page_shaped(&m, w, h) {
        return Some(m);
    }
    let mut shut = erode(&dilate(&m, w, h, 25), w, h, 25);
    for (v, o) in shut.iter_mut().zip(outside) {
        *v &= 1 - o;
    }
    fill_holes(&mut shut, w, h);
    page_shaped(&shut, w, h).then_some(shut)
}

/// Whether a mask could be a book or a sheet: a fair share of the frame,
/// not running along the frame's border, and filled out (an open book's
/// outline is nearly convex; a patch of table is ragged).
pub(crate) fn page_shaped(m: &[u8], w: usize, h: usize) -> bool {
    let area = m.iter().filter(|&&v| v != 0).count() as f32;
    let all = (w * h) as f32;
    if area < all * 0.05 || area > all * 0.95 {
        return false;
    }
    let edge = (0..w)
        .flat_map(|x| [x, (h - 1) * w + x])
        .chain((0..h).flat_map(|y| [y * w, y * w + w - 1]))
        .filter(|&i| m[i] != 0)
        .count();
    edge * 10 < 2 * (w + h) && area > 0.9 * hull_area(m, w, h)
}

/// The smallest rectangle round a mask, turned at most 45°, filled. None
/// when the mask leaves much of it empty.
fn rectangle(m: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    let hull = hull(m, w, h);
    let span = |deg: f32| {
        let (s, c) = deg.to_radians().sin_cos();
        let mut b = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
        for p in &hull {
            let (u, v) = (p[0] * c + p[1] * s, p[1] * c - p[0] * s);
            b = [b[0].min(u), b[1].max(u), b[2].min(v), b[3].max(v)];
        }
        (b, (b[1] - b[0]) * (b[3] - b[2]))
    };
    let deg = (-180..180)
        .map(|i| i as f32 / 4.0)
        .min_by(|a, b| span(*a).1.total_cmp(&span(*b).1))?;
    let (b, area) = span(deg);
    let (s, c) = deg.to_radians().sin_cos();
    let filled = m.iter().filter(|&&v| v != 0).count() as f32;
    (filled > 0.85 * area).then(|| {
        (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
                let (u, v) = (x * c + y * s, y * c - x * s);
                (u >= b[0] && u <= b[1] && v >= b[2] && v <= b[3]) as u8
            })
            .collect()
    })
}

/// The area of the convex hull of a mask.
fn hull_area(m: &[u8], w: usize, h: usize) -> f32 {
    let hull = hull(m, w, h);
    let n = hull.len();
    (0..n)
        .map(|i| {
            let (a, b) = (hull[i], hull[(i + 1) % n]);
            a[0] * b[1] - a[1] * b[0]
        })
        .sum::<f32>()
        .abs()
        / 2.0
}

/// The convex hull of a mask, in order round it.
fn hull(m: &[u8], w: usize, h: usize) -> Vec<[f32; 2]> {
    // Each row's first and last pixel, in order of y then x.
    let mut pts: Vec<[f32; 2]> = Vec::new();
    for y in 0..h {
        let row = &m[y * w..(y + 1) * w];
        if let (Some(a), Some(b)) = (
            row.iter().position(|&v| v != 0),
            row.iter().rposition(|&v| v != 0),
        ) {
            pts.push([a as f32, y as f32]);
            pts.push([b as f32 + 1.0, y as f32]);
        }
    }
    let turn = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let half = |it: &mut dyn Iterator<Item = [f32; 2]>| {
        let mut s: Vec<[f32; 2]> = Vec::new();
        for p in it {
            while s.len() > 1 && turn(s[s.len() - 2], s[s.len() - 1], p) <= 0.0 {
                s.pop();
            }
            s.push(p);
        }
        s.pop();
        s
    };
    let mut hull = half(&mut pts.iter().copied());
    hull.extend(half(&mut pts.iter().rev().copied()));
    hull
}

/// Each pixel's bin: its hue (red against blue, green against both, as
/// shares of its brightness) and coarse brightness, over a 5 × 5 mean.
fn bins(rgb: &RgbImage) -> Vec<u16> {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let ch = |c: usize| {
        let v: Vec<f32> = rgb.pixels().map(|p| p[c] as f32).collect();
        box_mean(&v, w, h, 2)
    };
    let (r, g, b) = (ch(0), ch(1), ch(2));
    let bin = |v: f32| (((v + REACH) / (2.0 * REACH) * HUE as f32).max(0.0) as usize).min(HUE - 1);
    (0..w * h)
        .map(|i| {
            let (r, g, b) = (r[i], g[i], b[i]);
            // (+ 15: near black, noise is not a hue.)
            let s = r + g + b + 15.0;
            let l = ((r * 3.0 + g * 6.0 + b) / 10.0) as usize * LUM / 256;
            ((bin((r - b) / s) * HUE + bin((2.0 * g - r - b) / s)) * LUM + l.min(LUM - 1)) as u16
        })
        .collect()
}

/// How common each bin is among the pixels `of`, smoothed over neighbouring
/// hues and, more loosely, brightnesses. None when there are none.
fn histogram(bins: &[u16], of: impl Fn(usize) -> bool) -> Option<Vec<f32>> {
    let mut v = vec![0f32; HUE * HUE * LUM];
    let mut n = 0f32;
    for (i, &b) in bins.iter().enumerate() {
        if of(i) {
            v[b as usize] += 1.0;
            n += 1.0;
        }
    }
    if n == 0.0 {
        return None;
    }
    const K: [f32; 7] = [0.0044, 0.054, 0.242, 0.3992, 0.242, 0.054, 0.0044];
    for step in [HUE * LUM, LUM] {
        let src = v.clone();
        for (i, o) in v.iter_mut().enumerate() {
            let at = (i / step % HUE) as isize;
            *o = K
                .iter()
                .enumerate()
                .map(|(j, k)| {
                    let q = (at + j as isize - 3).clamp(0, HUE as isize - 1);
                    k * src[(i as isize + (q - at) * step as isize) as usize]
                })
                .sum();
        }
    }
    for hue in v.chunks_mut(LUM) {
        let src: Vec<f32> = hue.to_vec();
        let any = 0.3 * src.iter().sum::<f32>() / LUM as f32;
        for (l, o) in hue.iter_mut().enumerate() {
            let (a, b) = (src[l.saturating_sub(1)], src[(l + 1).min(LUM - 1)]);
            *o = 0.5 * src[l] + 0.25 * (a + b) + any;
        }
    }
    let sum: f32 = v.iter().sum();
    Some(v.iter().map(|x| x / sum + 1e-7).collect())
}

/// The mean over a square of 2 `r` + 1 pixels (smaller at the border).
fn box_mean(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let line = |src: &[f32], out: &mut [f32], start: usize, step: usize, n: usize| {
        let mut sum = 0f64;
        let (mut a, mut b) = (0, 0); // the window is a..b
        for i in 0..n {
            while b < (i + r + 1).min(n) {
                sum += src[start + b * step] as f64;
                b += 1;
            }
            while a + r < i {
                sum -= src[start + a * step] as f64;
                a += 1;
            }
            out[start + i * step] = (sum / (b - a) as f64) as f32;
        }
    };
    let mut across = vec![0f32; w * h];
    for y in 0..h {
        line(v, &mut across, y * w, 1, w);
    }
    let mut out = vec![0f32; w * h];
    for x in 0..w {
        line(&across, &mut out, x, w, h);
    }
    out
}

fn dilate(m: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let not: Vec<u8> = m.iter().map(|&v| (v == 0) as u8).collect();
    erode(&not, w, h, r).iter().map(|&v| 1 - v).collect()
}

fn open(m: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    dilate(&erode(m, w, h, r), w, h, r)
}

fn largest(m: &[u8], w: usize, h: usize) -> Vec<u8> {
    let g = image::GrayImage::from_fn(w as u32, h as u32, |x, y| {
        image::Luma([m[y as usize * w + x as usize] * 255])
    });
    largest_component(&g, 127)
}
