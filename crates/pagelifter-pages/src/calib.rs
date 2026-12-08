//! Camera calibration from the printed sheet (`pagelifter_core::calib`).
//!
//! 1. [`find_sheet`]: the sheet's dots in one capture, each numbered by its
//!    grid position (the three large dots fix orientation and mirroring).
//! 2. [`fit`]: **one** homography from the table plane (mm) to the capture,
//!    fitted jointly over every sheet shot, with each shot's own placement
//!    of the (rigid) sheet on the table. This is the camera's tilt.
//! 3. [`Rectify`]: the rectified frame — the table seen straight down at one
//!    scale everywhere (the scale at the frame centre). Page finding and
//!    flattening work in it and read the raw capture through it, in the same
//!    resampling pass.
//!
//! Lens distortion is not modelled yet: on the 2026-12-04 shots a lens model
//! could not be separated from the paper's own unevenness (plain 80 g
//! paper); the homography alone fits to ≈ 0.4 mm over the frame. A sheet
//! pressed flat under glass is needed for that step.

use anyhow::{Result, bail};
use image::{GrayImage, RgbImage};
use pagelifter_core::calib::Sheet;
use serde::{Deserialize, Serialize};

use crate::supports::components;

/// Rectified pixel → raw capture pixel.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Rectify {
    pub m: [f64; 9],
    /// Pixels per inch of the rectified frame (on the table).
    pub ppi: f32,
}

impl Rectify {
    pub fn to_raw(&self, p: [f32; 2]) -> [f32; 2] {
        let q = apply(&self.m, [p[0] as f64, p[1] as f64]);
        [q[0] as f32, q[1] as f32]
    }

    /// A raw capture pixel in the rectified frame (inverse of [`to_raw`]).
    pub fn from_raw(&self, p: [f32; 2]) -> [f32; 2] {
        let Some(inv) = invert(&self.m) else { return p };
        let q = apply(&inv, [p[0] as f64, p[1] as f64]);
        [q[0] as f32, q[1] as f32]
    }
}

/// The result of a calibration, stored by the app.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Calibration {
    /// Table plane (mm, the first sheet's frame) → raw capture pixel.
    pub table_to_raw: [f64; 9],
    pub rectify: Rectify,
    pub px_per_mm: f64,
    /// Fit residuals over every dot of every shot.
    pub rms_px: f64,
    pub max_px: f64,
    pub shots: usize,
    pub points: usize,
    /// How much the scale changes across the whole frame, % (left → right,
    /// top → bottom): the tilt that is corrected.
    pub scale_change_x: f64,
    pub scale_change_y: f64,
    pub width: u32,
    pub height: u32,
}

/// The sheet's dots found in one capture: (sheet mm, raw px).
#[derive(Clone, Debug)]
pub struct SheetShot {
    pub points: Vec<([f64; 2], [f64; 2])>,
    pub width: u32,
    pub height: u32,
}

/// Finds the calibration sheet and numbers its dots.
pub fn find_sheet(img: &RgbImage, sheet: &Sheet) -> Result<SheetShot> {
    let (fw, fh) = img.dimensions();
    // Half resolution: dots are still ≈ 20 px across at ≈ 345 ppi.
    let (w, h) = ((fw / 2).max(1) as usize, (fh / 2).max(1) as usize);
    let g = image::imageops::resize(
        &image::DynamicImage::ImageRgb8(img.clone()).to_luma8(),
        w as u32,
        h as u32,
        image::imageops::FilterType::Triangle,
    );
    let bg = box_mean(&g, 37);
    let px: Vec<f32> = g.pixels().map(|p| p[0] as f32).collect();
    // Dark on bright paper, relative to the local paper level.
    let dark: Vec<u8> = (0..w * h)
        .map(|i| (bg[i] > 110.0 && px[i] < 0.55 * bg[i]) as u8)
        .collect();
    let (lab, sizes) = components(&dark, w, h);
    let n = sizes.len();
    let mut bbox = vec![[usize::MAX, usize::MAX, 0, 0]; n];
    let mut acc = vec![[0f64; 3]; n];
    for (i, &l) in lab.iter().enumerate() {
        if l == 0 {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let b = &mut bbox[l as usize];
        b[0] = b[0].min(x);
        b[1] = b[1].min(y);
        b[2] = b[2].max(x);
        b[3] = b[3].max(y);
        let wt = (bg[i] - px[i]).max(0.0) as f64;
        let a = &mut acc[l as usize];
        a[0] += wt * (x as f64 + 0.5);
        a[1] += wt * (y as f64 + 0.5);
        a[2] += wt;
    }
    // Round blobs: (raw centre, area).
    let mut blobs: Vec<([f64; 2], usize)> = Vec::new();
    for l in 1..n {
        let b = bbox[l];
        let (bw, bh) = (b[2] - b[0] + 1, b[3] - b[1] + 1);
        let fill = sizes[l] as f32 / (bw * bh) as f32;
        let aspect = bw as f32 / bh as f32;
        if sizes[l] < 12 || bw > 200 || bh > 200 || fill < 0.6 || !(0.7..1.43).contains(&aspect) {
            continue;
        }
        let a = acc[l];
        if a[2] <= 0.0 {
            continue;
        }
        blobs.push(([a[0] / a[2] * 2.0, a[1] / a[2] * 2.0], sizes[l]));
    }
    if blobs.len() < 20 {
        bail!("no calibration sheet found ({} dots seen)", blobs.len());
    }
    let mut areas: Vec<usize> = blobs.iter().map(|b| b.1).collect();
    areas.sort_unstable();
    let med = areas[areas.len() / 2] as f64;
    let dots: Vec<[f64; 2]> = blobs
        .iter()
        .filter(|b| (0.5 * med..2.0 * med).contains(&(b.1 as f64)))
        .map(|b| b.0)
        .collect();
    let marks: Vec<[f64; 2]> = blobs
        .iter()
        .filter(|b| b.1 as f64 > 2.8 * med)
        .map(|b| b.0)
        .collect();
    if marks.len() != 3 {
        bail!(
            "the sheet's three large dots were not found ({} seen) — is the whole sheet in view and \
             uncovered?",
            marks.len()
        );
    }
    // The corner marker: its distances to the other two are 2 and 1 pitch.
    let dist = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut best: Option<(f64, usize, usize, usize)> = None;
    for i in 0..3 {
        let o: Vec<usize> = (0..3).filter(|&j| j != i).collect();
        let (mut far, mut near) = (o[0], o[1]);
        if dist(marks[i], marks[far]) < dist(marks[i], marks[near]) {
            std::mem::swap(&mut far, &mut near);
        }
        let score = (dist(marks[i], marks[far]) / dist(marks[i], marks[near]) - 2.0).abs();
        if best.is_none_or(|b| score < b.0) {
            best = Some((score, i, far, near));
        }
    }
    let (_, i, far, near) = best.unwrap();
    let [m0, m1, m2] = sheet.markers;
    // Grid → raw, first as an affine map from the markers.
    let dc = (m1[0] as f64 - m0[0] as f64).max(1.0);
    let dr = (m2[1] as f64 - m0[1] as f64).max(1.0);
    let ex = [
        (marks[far][0] - marks[i][0]) / dc,
        (marks[far][1] - marks[i][1]) / dc,
    ];
    let ey = [
        (marks[near][0] - marks[i][0]) / dr,
        (marks[near][1] - marks[i][1]) / dr,
    ];
    let org = [
        marks[i][0] - ex[0] * m0[0] as f64 - ey[0] * m0[1] as f64,
        marks[i][1] - ex[1] * m0[0] as f64 - ey[1] * m0[1] as f64,
    ];
    let mut hm = [ex[0], ey[0], org[0], ex[1], ey[1], org[1], 0.0, 0.0, 1.0];
    let all: Vec<[f64; 2]> = dots.iter().chain(&marks).copied().collect();
    let mut pairs: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for _ in 0..8 {
        let Some(inv) = invert(&hm) else {
            bail!("the sheet's dots could not be numbered");
        };
        pairs.clear();
        let mut seen = std::collections::HashSet::new();
        for &p in &all {
            let gp = apply(&inv, p);
            let (c, r) = (gp[0].round(), gp[1].round());
            if (gp[0] - c).abs().max((gp[1] - r).abs()) < 0.25
                && c >= 0.0
                && r >= 0.0
                && (c as u32) < sheet.cols
                && (r as u32) < sheet.rows
                && seen.insert((c as u32, r as u32))
            {
                pairs.push(([c, r], p));
            }
        }
        match fit_homography(&pairs) {
            Some(m) => hm = m,
            None => bail!("the sheet's dots could not be numbered"),
        }
    }
    let total = (sheet.cols * sheet.rows) as usize;
    if pairs.len() * 10 < total * 6 {
        bail!(
            "only {} of the sheet's {total} dots could be used — is it flat and fully in view?",
            pairs.len()
        );
    }
    let points = pairs
        .iter()
        .map(|&(g, p)| {
            let mm = sheet.dot(g[0] as u32, g[1] as u32);
            ([mm[0] as f64, mm[1] as f64], p)
        })
        .collect();
    Ok(SheetShot {
        points,
        width: fw,
        height: fh,
    })
}

/// One homography (table mm → raw px) over all shots, each shot with its
/// own rigid placement of the sheet (the first defines the table frame).
pub fn fit(shots: &[SheetShot]) -> Result<Calibration> {
    let Some(first) = shots.first() else {
        bail!("no sheet shots");
    };
    let (w, h) = (first.width, first.height);
    if shots.iter().any(|s| (s.width, s.height) != (w, h)) {
        bail!("the shots have different sizes");
    }
    let h0 = fit_homography(&first.points).ok_or_else(|| anyhow::anyhow!("degenerate sheet"))?;
    let inv0 = invert(&h0).unwrap();
    let mut p: Vec<f64> = h0[..8].to_vec();
    for s in &shots[1..] {
        // Initial placement: the sheet's own homography seen through h0.
        let hk = fit_homography(&s.points).ok_or_else(|| anyhow::anyhow!("degenerate sheet"))?;
        let m = mul(&inv0, &hk);
        let m = m.map(|v| v / m[8]);
        p.extend([m[3].atan2(m[0]), m[2], m[5]]);
    }
    let mut use_pt: Vec<Vec<bool>> = shots.iter().map(|s| vec![true; s.points.len()]).collect();
    let residuals = |p: &[f64], use_pt: &[Vec<bool>]| -> Vec<f64> {
        let hm = [p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7], 1.0];
        let mut r = Vec::new();
        for (k, s) in shots.iter().enumerate() {
            let (th, tx, ty) = if k == 0 {
                (0.0, 0.0, 0.0)
            } else {
                let o = 8 + 3 * (k - 1);
                (p[o], p[o + 1], p[o + 2])
            };
            let (sn, cs) = th.sin_cos();
            for (j, &(g, x)) in s.points.iter().enumerate() {
                if !use_pt[k][j] {
                    continue;
                }
                let t = [cs * g[0] - sn * g[1] + tx, sn * g[0] + cs * g[1] + ty];
                let q = apply(&hm, t);
                r.push(q[0] - x[0]);
                r.push(q[1] - x[1]);
            }
        }
        r
    };
    for round in 0..2 {
        p = levenberg_marquardt(p, |q| residuals(q, &use_pt), 60);
        if round == 0 {
            // Drop gross outliers (a speck, a covered dot) and refit.
            let r = residuals(&p, &use_pt);
            let mut e: Vec<f64> = r.chunks(2).map(|c| c[0].hypot(c[1])).collect();
            let mut sorted = e.clone();
            sorted.sort_by(f64::total_cmp);
            let cut = (sorted[sorted.len() / 2] * 5.0).max(3.0);
            let mut it = e.drain(..);
            for u in use_pt.iter_mut() {
                for v in u.iter_mut().filter(|v| **v) {
                    *v = it.next().unwrap() <= cut;
                }
            }
        }
    }
    let r = residuals(&p, &use_pt);
    let e: Vec<f64> = r.chunks(2).map(|c| c[0].hypot(c[1])).collect();
    let rms = (e.iter().map(|v| v * v).sum::<f64>() / e.len() as f64).sqrt();
    let max = e.iter().copied().fold(0.0, f64::max);
    let hm = [p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7], 1.0];
    let inv = invert(&hm).ok_or_else(|| anyhow::anyhow!("degenerate fit"))?;

    // Local scale (px per table mm) at a raw point.
    let scale_at = |x: f64, y: f64| {
        let t = apply(&inv, [x, y]);
        let a = apply(&hm, t);
        let bx = apply(&hm, [t[0] + 1.0, t[1]]);
        let by = apply(&hm, [t[0], t[1] + 1.0]);
        (
            (bx[0] - a[0]).hypot(bx[1] - a[1]),
            (by[0] - a[0]).hypot(by[1] - a[1]),
            [bx[0] - a[0], bx[1] - a[1]],
        )
    };
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let (sx, sy, dir) = scale_at(cx, cy);
    let s = (sx * sy).sqrt();
    let change = |a: f64, b: f64| (b / a - 1.0) * 100.0;
    let scale_change_x = change(
        scale_at(0.05 * w as f64, cy).0,
        scale_at(0.95 * w as f64, cy).0,
    );
    let scale_change_y = change(
        scale_at(cx, 0.05 * h as f64).1,
        scale_at(cx, 0.95 * h as f64).1,
    );

    // Rectified frame: R = c + s·Rot(φ)·(T − T0), φ = the table x-axis's
    // direction in the image at the centre, so the result stays upright
    // and centred where the raw frame is.
    let t0 = apply(&inv, [cx, cy]);
    let phi = dir[1].atan2(dir[0]);
    let (sn, cs) = phi.sin_cos();
    // T = T0 + Rot(−φ)·(R − c)/s
    let back = [
        cs / s,
        sn / s,
        t0[0] - (cs * cx + sn * cy) / s,
        -sn / s,
        cs / s,
        t0[1] - (-sn * cx + cs * cy) / s,
        0.0,
        0.0,
        1.0,
    ];
    let m = mul(&hm, &back);
    let m = m.map(|v| v / m[8]);
    Ok(Calibration {
        table_to_raw: hm,
        rectify: Rectify {
            m,
            ppi: (s * 25.4) as f32,
        },
        px_per_mm: s,
        rms_px: rms,
        max_px: max,
        shots: shots.len(),
        points: e.len(),
        scale_change_x,
        scale_change_y,
        width: w,
        height: h,
    })
}

/// Minimises the sum of squared residuals (numeric Jacobian, Marquardt
/// scaling).
fn levenberg_marquardt(mut p: Vec<f64>, f: impl Fn(&[f64]) -> Vec<f64>, iters: usize) -> Vec<f64> {
    let n = p.len();
    let mut r = f(&p);
    let mut cost: f64 = r.iter().map(|v| v * v).sum();
    let mut lambda = 1e-3;
    for _ in 0..iters {
        let mut jac = vec![vec![0f64; r.len()]; n];
        for k in 0..n {
            let eps = 1e-7 * p[k].abs().max(1e-6);
            let mut q = p.clone();
            q[k] += eps;
            let rq = f(&q);
            for (i, v) in rq.iter().enumerate() {
                jac[k][i] = (v - r[i]) / eps;
            }
        }
        let mut a = vec![vec![0f64; n]; n];
        let mut g = vec![0f64; n];
        for i in 0..n {
            for j in i..n {
                let s: f64 = jac[i].iter().zip(&jac[j]).map(|(x, y)| x * y).sum();
                a[i][j] = s;
                a[j][i] = s;
            }
            g[i] = -jac[i].iter().zip(&r).map(|(x, y)| x * y).sum::<f64>();
        }
        let mut improved = false;
        for _ in 0..10 {
            let mut d = a.clone();
            for (i, row) in d.iter_mut().enumerate() {
                row[i] += lambda * a[i][i].max(1e-12);
            }
            let Some(step) = crate::solve(d, g.clone()) else {
                lambda *= 10.0;
                continue;
            };
            let q: Vec<f64> = p.iter().zip(&step).map(|(a, b)| a + b).collect();
            let rq = f(&q);
            let c: f64 = rq.iter().map(|v| v * v).sum();
            if c < cost {
                let done = (cost - c) < 1e-12 * cost.max(1.0);
                p = q;
                r = rq;
                cost = c;
                lambda = (lambda / 10.0).max(1e-12);
                improved = !done;
                break;
            }
            lambda *= 10.0;
        }
        if !improved {
            break;
        }
    }
    p
}

/// Direct linear fit of a homography src → dst (h₃₃ = 1), with Hartley
/// normalisation.
pub(crate) fn fit_homography(pairs: &[([f64; 2], [f64; 2])]) -> Option<[f64; 9]> {
    if pairs.len() < 4 {
        return None;
    }
    let norm = |pts: &mut dyn Iterator<Item = [f64; 2]>| {
        let v: Vec<[f64; 2]> = pts.collect();
        let n = v.len() as f64;
        let (mx, my) = v
            .iter()
            .fold((0.0, 0.0), |a, p| (a.0 + p[0] / n, a.1 + p[1] / n));
        let d = v.iter().map(|p| (p[0] - mx).hypot(p[1] - my)).sum::<f64>() / n;
        let k = std::f64::consts::SQRT_2 / d.max(1e-12);
        [k, 0.0, -k * mx, 0.0, k, -k * my, 0.0, 0.0, 1.0]
    };
    let ts = norm(&mut pairs.iter().map(|p| p.0));
    let td = norm(&mut pairs.iter().map(|p| p.1));
    let mut a = vec![vec![0f64; 8]; 8];
    let mut b = vec![0f64; 8];
    for &(s, d) in pairs {
        let s = apply(&ts, s);
        let d = apply(&td, d);
        let rows = [
            (
                [s[0], s[1], 1.0, 0.0, 0.0, 0.0, -d[0] * s[0], -d[0] * s[1]],
                d[0],
            ),
            (
                [0.0, 0.0, 0.0, s[0], s[1], 1.0, -d[1] * s[0], -d[1] * s[1]],
                d[1],
            ),
        ];
        for (row, rhs) in rows {
            for i in 0..8 {
                b[i] += row[i] * rhs;
                for j in 0..8 {
                    a[i][j] += row[i] * row[j];
                }
            }
        }
    }
    let x = crate::solve(a, b)?;
    let hn = [x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7], 1.0];
    let h = mul(&invert(&td)?, &mul(&hn, &ts));
    Some(h.map(|v| v / h[8]))
}

/// How well a saved calibration describes the camera now, from one shot of
/// the sheet (anywhere on the mat).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetCheck {
    /// Size the calibration gives the sheet ÷ its true size, − 1, in %: far
    /// from 0 when the camera height has changed.
    pub scale_error: f64,
    /// Dot positions after placing the true sheet on the calibrated table
    /// (best rotation + shift, true size), mm.
    pub rms_mm: f64,
    pub max_mm: f64,
}

impl SheetCheck {
    /// Close enough to keep using it: < 1 % in size and < 1 mm rms.
    pub fn matches(&self) -> bool {
        self.scale_error.abs() < 1.0 && self.rms_mm < 1.0
    }
}

/// Measures `shot` through calibration `c`.
pub fn check(c: &Calibration, shot: &SheetShot) -> Result<SheetCheck> {
    if (shot.width, shot.height) != (c.width, c.height) {
        bail!(
            "the shot is {}×{} but the calibration is for {}×{}",
            shot.width,
            shot.height,
            c.width,
            c.height
        );
    }
    if shot.points.len() < 10 {
        bail!("too few dots");
    }
    let inv = invert(&c.table_to_raw).ok_or_else(|| anyhow::anyhow!("bad calibration"))?;
    let pts: Vec<([f64; 2], [f64; 2])> = shot
        .points
        .iter()
        .map(|&(g, x)| (g, apply(&inv, x)))
        .collect();
    let n = pts.len() as f64;
    let n2 = |a: [f64; 2]| [a[0] / n, a[1] / n];
    let add = |a: [f64; 2], b: [f64; 2]| [a[0] + b[0], a[1] + b[1]];
    let gm = n2(pts.iter().map(|p| p.0).fold([0.0, 0.0], add));
    let tm = n2(pts.iter().map(|p| p.1).fold([0.0, 0.0], add));
    // 2-D Procrustes: rotation and scale from the centred point sets.
    let (mut a, mut b, mut gg) = (0.0, 0.0, 0.0);
    for (g, t) in &pts {
        let (gx, gy) = (g[0] - gm[0], g[1] - gm[1]);
        let (tx, ty) = (t[0] - tm[0], t[1] - tm[1]);
        a += gx * tx + gy * ty;
        b += gx * ty - gy * tx;
        gg += gx * gx + gy * gy;
    }
    let scale = a.hypot(b) / gg;
    let (sn, cs) = (b.atan2(a)).sin_cos();
    let d: Vec<f64> = pts
        .iter()
        .map(|(g, t)| {
            let (gx, gy) = (g[0] - gm[0], g[1] - gm[1]);
            let q = [cs * gx - sn * gy + tm[0], sn * gx + cs * gy + tm[1]];
            (q[0] - t[0]).hypot(q[1] - t[1])
        })
        .collect();
    Ok(SheetCheck {
        scale_error: (scale - 1.0) * 100.0,
        rms_mm: (d.iter().map(|v| v * v).sum::<f64>() / n).sqrt(),
        max_mm: d.iter().cloned().fold(0.0, f64::max),
    })
}

pub(crate) fn apply(m: &[f64; 9], p: [f64; 2]) -> [f64; 2] {
    let w = m[6] * p[0] + m[7] * p[1] + m[8];
    [
        (m[0] * p[0] + m[1] * p[1] + m[2]) / w,
        (m[3] * p[0] + m[4] * p[1] + m[5]) / w,
    ]
}

fn mul(a: &[f64; 9], b: &[f64; 9]) -> [f64; 9] {
    let mut c = [0f64; 9];
    for i in 0..3 {
        for j in 0..3 {
            c[i * 3 + j] = (0..3).map(|k| a[i * 3 + k] * b[k * 3 + j]).sum();
        }
    }
    c
}

pub(crate) fn invert(m: &[f64; 9]) -> Option<[f64; 9]> {
    let [a, b, c, d, e, f, g, h, i] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-18 {
        return None;
    }
    let inv = [
        e * i - f * h,
        c * h - b * i,
        b * f - c * e,
        f * g - d * i,
        a * i - c * g,
        c * d - a * f,
        d * h - e * g,
        b * g - a * h,
        a * e - b * d,
    ];
    Some(inv.map(|v| v / det))
}

/// The sheet as the camera would see it through `table_to_raw` (for
/// tests): white paper with soft-edged dots on a dark mat.
#[doc(hidden)]
pub fn synthetic_sheet(sheet: &Sheet, table_to_raw: &[f64; 9], w: u32, h: u32) -> RgbImage {
    let inv = invert(table_to_raw).expect("invertible");
    RgbImage::from_fn(w, h, |x, y| {
        let mut ink = 0.0;
        for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            let t = apply(&inv, [x as f64 + dx, y as f64 + dy]);
            let on_paper = t[0] >= 0.0
                && t[1] >= 0.0
                && t[0] <= sheet.page_w as f64
                && t[1] <= sheet.page_h as f64;
            if !on_paper {
                ink += 1.0; // the dark mat
                continue;
            }
            let c = ((t[0] - sheet.origin[0] as f64) / sheet.pitch as f64).round();
            let r = ((t[1] - sheet.origin[1] as f64) / sheet.pitch as f64).round();
            if c >= 0.0 && r >= 0.0 && (c as u32) < sheet.cols && (r as u32) < sheet.rows {
                let d = sheet.dot(c as u32, r as u32);
                let dia = if sheet.is_marker(c as u32, r as u32) {
                    sheet.marker_d
                } else {
                    sheet.dot_d
                } as f64;
                if (t[0] - d[0] as f64).hypot(t[1] - d[1] as f64) < dia / 2.0 {
                    ink += 1.0;
                }
            }
        }
        let v = (235.0 - ink / 4.0 * 220.0) as u8;
        image::Rgb([v, v, v])
    })
}

/// Box mean of a grey image, half-width `r` (separable running sums).
fn box_mean(g: &GrayImage, r: usize) -> Vec<f32> {
    let (w, h) = (g.width() as usize, g.height() as usize);
    let src: Vec<f32> = g.pixels().map(|p| p[0] as f32).collect();
    let pass = |v: &[f32], n: usize, stride: usize, count: usize, out: &mut [f32]| {
        for line in 0..count {
            let at = |i: usize| line * if stride == 1 { n } else { 1 } + i * stride;
            let mut pre = vec![0f64; n + 1];
            for i in 0..n {
                pre[i + 1] = pre[i] + v[at(i)] as f64;
            }
            for i in 0..n {
                let (lo, hi) = (i.saturating_sub(r), (i + r + 1).min(n));
                out[at(i)] = ((pre[hi] - pre[lo]) / (hi - lo) as f64) as f32;
            }
        }
    };
    let mut a = vec![0f32; w * h];
    pass(&src, w, 1, h, &mut a);
    let mut b = vec![0f32; w * h];
    pass(&a, h, w, w, &mut b);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use pagelifter_core::calib::A4;

    /// The sheet drawn through a known, tilted homography is found, every
    /// dot numbered, and the homography recovered to a fraction of a pixel.
    #[test]
    fn recovers_a_known_tilt() {
        // Table mm → raw px: ≈ 6 px/mm, rotated 3°, with perspective.
        let (sn, cs) = 3f64.to_radians().sin_cos();
        let k = 6.0;
        let truth = [
            k * cs,
            -k * sn,
            500.0,
            k * sn,
            k * cs,
            150.0,
            4e-5,
            -2e-5,
            1.0,
        ];
        let inv = invert(&truth).unwrap();
        let (w, h) = (2400u32, 2000u32);
        let img = synthetic_sheet(&A4, &truth, w, h);
        let shot = find_sheet(&img, &A4).unwrap();
        assert_eq!(shot.points.len(), 456);
        let cal = fit(std::slice::from_ref(&shot)).unwrap();
        assert!(cal.rms_px < 0.3, "rms {}", cal.rms_px);
        for &(g, _) in &shot.points {
            let a = apply(&truth, g);
            let b = apply(&cal.table_to_raw, g);
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.5, "{g:?}");
        }
        // The rectified frame: one scale everywhere, centred.
        let r = &cal.rectify;
        let p = |x: f32, y: f32| {
            apply(&inv, {
                let q = r.to_raw([x, y]);
                [q[0] as f64, q[1] as f64]
            })
        };
        let s = cal.px_per_mm as f32;
        for (x, y) in [
            (300.0, 300.0),
            (2100.0, 300.0),
            (300.0, 1700.0),
            (2100.0, 1700.0),
        ] {
            let a = p(x, y);
            let b = p(x + s * 10.0, y);
            let d = (a[0] - b[0]).hypot(a[1] - b[1]);
            assert!((d - 10.0).abs() < 0.05, "10 mm came out {d}");
        }
    }
}

#[cfg(test)]
mod check_tests {
    use super::*;
    use pagelifter_core::calib::A4;

    fn shot(m: &[f64; 9]) -> SheetShot {
        find_sheet(&synthetic_sheet(&A4, m, 2400, 2000), &A4).unwrap()
    }

    #[test]
    fn a_moved_camera_is_caught() {
        let (sn, cs) = 3f64.to_radians().sin_cos();
        let k = 6.0;
        let low = [
            k * cs,
            -k * sn,
            500.0,
            k * sn,
            k * cs,
            150.0,
            4e-5,
            -2e-5,
            1.0,
        ];
        let c = fit(&[shot(&low)]).unwrap();
        // Same camera, sheet moved and turned: matches.
        let (s2, c2) = 10f64.to_radians().sin_cos();
        let moved = mul(&low, &[c2, -s2, 20.0, s2, c2, -15.0, 0.0, 0.0, 1.0]);
        let ok = check(&c, &shot(&moved)).unwrap();
        assert!(ok.matches(), "{ok:?}");
        // Camera raised: everything 15 % smaller.
        let k2 = 0.85;
        let high = mul(&[k2, 0.0, 300.0, 0.0, k2, 200.0, 0.0, 0.0, 1.0], &low);
        let bad = check(&c, &shot(&high)).unwrap();
        assert!(!bad.matches(), "{bad:?}");
        assert!((bad.scale_error + 15.0).abs() < 2.0, "{bad:?}");
    }
}
