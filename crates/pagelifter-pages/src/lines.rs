//! Straightening a flattened page by its text lines.
//!
//! The geometry flattens a page from its edges and spine alone, so whatever
//! the paper does between them — a page that bends more in its middle than
//! along its edges, a wave the edge traces never saw — is left in. Printed
//! text runs in straight, level lines, so the text itself is a guide: every
//! line's centre (from the text detector) is measured, and one smooth
//! vertical shift over the whole page is found that makes all of them level.
//!
//! ⚑ First the page is TURNED to its text: on some books the printed block
//! sits turned on the paper (−1.8° against the page's own edges, measured
//! on two facing right pages, 2026-12-07; its columns leaned as much as its
//! lines tilted). Levelling such lines by shifting columns up and down left
//! the columns leaning; a turn levels both. Corners turned in from beyond
//! the page are filled with the paper's colour.
//!
//! The shift is a cubic B-spline surface. Each line may sit at any height
//! (its level is solved with the surface), the surface is kept smooth and
//! flat where there is no text to tell, and lines that disagree with the rest
//! (a tilted caption, text in a picture) lose their weight.

use image::RgbImage;

/// What straightening did to a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineFix {
    /// Text lines that guided it.
    pub lines: usize,
    /// How far the lines were from level before, RMS px.
    pub before: f32,
    /// … and how far the fitted shift leaves them, RMS px.
    pub after: f32,
    /// The largest shift anywhere on the page, px.
    pub most: f32,
    /// The page was turned by this much to its text, degrees.
    pub turned: f32,
    /// Text column sides that guided the sideways shift…
    pub columns: usize,
    /// … and the largest sideways shift, px.
    pub most_x: f32,
}

/// Lines needed before the text is trusted to guide the page.
const MIN_LINES: usize = 4;
/// One sample per this many pixels along a line.
const STEP: usize = 6;
/// Lines whose points stray further than this from the fit (median) are
/// not text running across the page: dropped.
const STRAY: f32 = 4.0;

/// The page with its text lines made level, or `None` when the text can't
/// guide it (too few lines) or there is nothing worth correcting.
pub fn straighten_text(img: &RgbImage, curves: &[Vec<[f32; 2]>]) -> Option<(RgbImage, LineFix)> {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let c = [w / 2.0, h / 2.0];
    let before = spread(curves);
    let turn = text_angle(curves).unwrap_or(0.0);
    // The lines as they lie once the page is turned.
    let turned: Vec<Vec<[f32; 2]>> = curves
        .iter()
        .map(|l| l.iter().map(|&p| rotate(p, -turn, c)).collect())
        .collect();
    // Samples along each line: (x, y, y).
    let rows: Vec<Vec<[f64; 3]>> = turned
        .iter()
        .map(|c| {
            c.iter()
                .step_by(STEP)
                .map(|p| [p[0] as f64, p[1] as f64, p[1] as f64])
                .collect::<Vec<_>>()
        })
        .filter(|c| c.len() >= 6)
        .collect();
    let (mut shift, mut fix) = Field::fit(w, h, &rows, MIN_LINES, true)?;
    fix.before = before;
    fix.turned = turn.to_degrees();
    let shift_worth = fix.most >= 1.0 && fix.most <= 0.03 * h;
    if !shift_worth || fix.before - fix.after < 0.4 {
        shift.v.iter_mut().for_each(|v| *v = 0.0);
        fix.most = 0.0;
    }
    // The text columns' sides, made upright by a sideways shift.
    let cols = column_sides(&turned);
    let side = Field::fit(w, h, &cols, 1, false)
        .filter(|(_, f)| f.most >= 1.0 && f.most <= 0.03 * w && f.before - f.after >= 0.4);
    if let Some((_, f)) = &side {
        fix.columns = f.lines;
        fix.most_x = f.most;
    }
    if turn == 0.0 && fix.most == 0.0 && side.is_none() {
        return None;
    }
    let side = side.map(|s| s.0);
    Some((warp(img, &shift, side.as_ref(), turn, c), fix))
}

/// Where text columns begin and end: the lines' first and last points
/// grouped by a straight, near-upright line through them (at least 6
/// lines, within 3 px). Each side is (x, y, x) points. Indented first
/// lines and ragged ends fall outside and are left out.
fn column_sides(curves: &[Vec<[f32; 2]>]) -> Vec<Vec<[f64; 3]>> {
    let mut ends: Vec<[f64; 2]> = Vec::new();
    for l in curves.iter().filter(|l| l.len() >= 6 * STEP) {
        let y = l.iter().map(|p| p[1] as f64).sum::<f64>() / l.len() as f64;
        ends.push([l[0][0] as f64, y]);
        ends.push([l[l.len() - 1][0] as f64, y]);
    }
    let mut used = vec![false; ends.len()];
    let mut order: Vec<usize> = (0..ends.len()).collect();
    order.sort_by(|&a, &b| ends[a][0].total_cmp(&ends[b][0]));
    let mut sides = Vec::new();
    for &i in &order {
        if used[i] {
            continue;
        }
        // Candidates: within 30 px sideways of this end.
        let mut pick: Vec<usize> = (0..ends.len())
            .filter(|&j| !used[j] && (ends[j][0] - ends[i][0]).abs() <= 30.0)
            .collect();
        let mut line = None;
        for _ in 0..3 {
            if pick.len() < 6 {
                break;
            }
            // x = a + b·y, least squares, then keep those within 3 px.
            let n = pick.len() as f64;
            let (my, mx) = pick.iter().fold((0.0, 0.0), |s, &j| {
                (s.0 + ends[j][1] / n, s.1 + ends[j][0] / n)
            });
            let (mut syx, mut syy) = (0.0, 0.0);
            for &j in &pick {
                syx += (ends[j][1] - my) * (ends[j][0] - mx);
                syy += (ends[j][1] - my).powi(2);
            }
            let b = if syy > 0.0 { syx / syy } else { 0.0 };
            let a = mx - b * my;
            pick.retain(|&j| (ends[j][0] - (a + b * ends[j][1])).abs() <= 3.0);
            line = Some(b);
        }
        match line {
            Some(b) if pick.len() >= 6 && b.abs() < 4f64.to_radians().tan() => {
                pick.iter().for_each(|&j| used[j] = true);
                sides.push(
                    pick.iter()
                        .map(|&j| [ends[j][0], ends[j][1], ends[j][0]])
                        .collect(),
                );
            }
            _ => used[i] = true,
        }
    }
    sides
}

/// RMS distance of the lines' points from each line's own mean height.
fn spread(curves: &[Vec<[f32; 2]>]) -> f32 {
    let (mut s, mut n) = (0.0f64, 0.0f64);
    for l in curves.iter().filter(|l| l.len() >= 6 * STEP) {
        let m = l.iter().map(|p| p[1] as f64).sum::<f64>() / l.len() as f64;
        for p in l {
            s += (p[1] as f64 - m).powi(2).min(100.0);
            n += 1.0;
        }
    }
    if n == 0.0 { 0.0 } else { (s / n).sqrt() as f32 }
}

/// `p` turned by `a` (radians, clockwise in image coordinates) about `c`.
fn rotate(p: [f32; 2], a: f32, c: [f32; 2]) -> [f32; 2] {
    let (s, co) = a.sin_cos();
    let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
    [c[0] + co * dx - s * dy, c[1] + s * dx + co * dy]
}

/// The angle the text block is turned by (radians), from its lines' slopes:
/// the length-weighted median, when the lines agree (half of the weight
/// within ±0.5° of it) and it is over 0.1° and under 4°.
fn text_angle(curves: &[Vec<[f32; 2]>]) -> Option<f32> {
    let mut sl: Vec<(f32, f32)> = curves
        .iter()
        .filter(|l| l.len() >= 6 * STEP)
        .filter_map(|l| {
            let n = l.len() as f32;
            let (mx, my) = l
                .iter()
                .fold((0.0, 0.0), |a, p| (a.0 + p[0] / n, a.1 + p[1] / n));
            let (mut sxy, mut sxx) = (0.0, 0.0);
            for p in l {
                sxy += (p[0] - mx) * (p[1] - my);
                sxx += (p[0] - mx).powi(2);
            }
            let len = l[l.len() - 1][0] - l[0][0];
            (sxx > 0.0 && len > 0.0).then(|| ((sxy / sxx).atan(), len))
        })
        .collect();
    if sl.len() < MIN_LINES {
        return None;
    }
    sl.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f32 = sl.iter().map(|s| s.1).sum();
    let at = |q: f32| {
        let mut acc = 0.0;
        for s in &sl {
            acc += s.1;
            if acc >= q * total {
                return s.0;
            }
        }
        sl[sl.len() - 1].0
    };
    let mid = at(0.5);
    let near: f32 = sl
        .iter()
        .filter(|s| (s.0 - mid).abs() <= 0.5f32.to_radians())
        .map(|s| s.1)
        .sum();
    let deg = mid.to_degrees().abs();
    (near >= 0.5 * total && deg > 0.1 && deg < 4.0).then_some(mid)
}

/// The vertical shift sampled on a coarse grid (every `GRID` px).
struct Shift {
    gw: usize,
    gh: usize,
    v: Vec<f32>,
}

const GRID: usize = 8;

impl Shift {
    fn at(&self, x: f32, y: f32) -> f32 {
        let (gx, gy) = (x / GRID as f32, y / GRID as f32);
        let (x0, y0) = (
            (gx.floor() as usize).min(self.gw - 1),
            (gy.floor() as usize).min(self.gh - 1),
        );
        let (x1, y1) = ((x0 + 1).min(self.gw - 1), (y0 + 1).min(self.gh - 1));
        let (fx, fy) = (
            (gx - x0 as f32).clamp(0.0, 1.0),
            (gy - y0 as f32).clamp(0.0, 1.0),
        );
        let g = |x: usize, y: usize| self.v[y * self.gw + x];
        let top = g(x0, y0) * (1.0 - fx) + g(x1, y0) * fx;
        let bot = g(x0, y1) * (1.0 - fx) + g(x1, y1) * fx;
        top * (1.0 - fy) + bot * fy
    }
}

/// Uniform cubic B-spline weights at fraction `t` of a piece.
fn bweights(t: f64) -> [f64; 4] {
    let s = 1.0 - t;
    [
        s * s * s / 6.0,
        (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0,
        (-3.0 * t * t * t + 3.0 * t * t + 3.0 * t + 1.0) / 6.0,
        t * t * t / 6.0,
    ]
}

/// A cubic B-spline surface over `w × h` in `nx × ny` pieces.
struct Surface {
    nx: usize,
    ny: usize,
    w: f64,
    h: f64,
}

impl Surface {
    fn coeffs(&self) -> usize {
        (self.nx + 3) * (self.ny + 3)
    }
    /// The 16 (coefficient index, weight) pairs at (x, y).
    fn basis(&self, x: f64, y: f64) -> [(usize, f64); 16] {
        let piece = |v: f64, len: f64, n: usize| {
            let u = (v / len * n as f64).clamp(0.0, n as f64 - 1e-9);
            (u.floor() as usize, u - u.floor())
        };
        let (i, tx) = piece(x, self.w, self.nx);
        let (j, ty) = piece(y, self.h, self.ny);
        let (bx, by) = (bweights(tx), bweights(ty));
        let mut out = [(0, 0.0); 16];
        for b in 0..4 {
            for a in 0..4 {
                out[b * 4 + a] = ((j + b) * (self.nx + 3) + i + a, bx[a] * by[b]);
            }
        }
        out
    }
    fn eval(&self, c: &[f64], x: f64, y: f64) -> f64 {
        self.basis(x, y).iter().map(|&(k, b)| c[k] * b).sum()
    }
}

struct Field;

impl Field {
    /// The shift along one axis that brings every guide's points (x, y,
    /// value) to one common value per guide: `along_y`, rows (text lines
    /// made level); else columns (text columns made upright).
    fn fit(
        w: f32,
        h: f32,
        lines: &[Vec<[f64; 3]>],
        min: usize,
        along_y: bool,
    ) -> Option<(Shift, LineFix)> {
        if lines.len() < min {
            return None;
        }
        let surf = Surface {
            nx: ((w / 250.0).round() as usize).clamp(3, 12),
            ny: ((h / 250.0).round() as usize).clamp(3, 16),
            w: w as f64,
            h: h as f64,
        };
        let nc = surf.coeffs();
        let nl = lines.len();
        let n = nc + nl;
        let mut wt: Vec<Vec<f64>> = lines.iter().map(|l| vec![1.0; l.len()]).collect();
        let mut keep = vec![true; nl];
        let mut sol = vec![0.0; n];
        for round in 0..6 {
            let mut a = vec![vec![0.0; n]; n];
            let mut b = vec![0.0; n];
            let mut total = 0.0;
            for (l, pts) in lines.iter().enumerate() {
                if !keep[l] {
                    continue;
                }
                for (p, &wi) in pts.iter().zip(&wt[l]) {
                    let bs = surf.basis(p[0], p[1]);
                    let row = bs.iter().map(|&(k, v)| (k, v)).chain([(nc + l, 1.0)]);
                    let row: Vec<(usize, f64)> = row.collect();
                    for &(i, vi) in &row {
                        b[i] += wi * vi * p[2];
                        for &(j, vj) in &row {
                            a[i][j] += wi * vi * vj;
                        }
                    }
                    total += wi;
                }
            }
            // Smoothness, scaled to the data's weight per coefficient: bending
            // (second differences) costs most, slope less, size a little —
            // where no text guides, the shift flattens out.
            let dens = total / nc as f64;
            let (l2, l1, l0) = (0.2 * dens, 0.002 * dens, 0.0002 * dens);
            let (cw, ch) = (surf.nx + 3, surf.ny + 3);
            let idx = |i: usize, j: usize| j * cw + i;
            let mut add = |terms: &[(usize, f64)], lam: f64| {
                for &(i, vi) in terms {
                    for &(j, vj) in terms {
                        a[i][j] += lam * vi * vj;
                    }
                }
            };
            for j in 0..ch {
                for i in 0..cw {
                    add(&[(idx(i, j), 1.0)], l0);
                    if i + 1 < cw {
                        add(&[(idx(i, j), -1.0), (idx(i + 1, j), 1.0)], l1);
                    }
                    if j + 1 < ch {
                        add(&[(idx(i, j), -1.0), (idx(i, j + 1), 1.0)], l1);
                    }
                    if i + 2 < cw {
                        add(
                            &[
                                (idx(i, j), 1.0),
                                (idx(i + 1, j), -2.0),
                                (idx(i + 2, j), 1.0),
                            ],
                            l2,
                        );
                    }
                    if j + 2 < ch {
                        add(
                            &[
                                (idx(i, j), 1.0),
                                (idx(i, j + 1), -2.0),
                                (idx(i, j + 2), 1.0),
                            ],
                            l2,
                        );
                    }
                    if i + 1 < cw && j + 1 < ch {
                        add(
                            &[
                                (idx(i, j), 1.0),
                                (idx(i + 1, j), -1.0),
                                (idx(i, j + 1), -1.0),
                                (idx(i + 1, j + 1), 1.0),
                            ],
                            2.0 * l2,
                        );
                    }
                }
            }
            for (l, k) in keep.iter().enumerate() {
                if !k {
                    a[nc + l][nc + l] = 1.0; // unused: pinned
                }
            }
            sol = crate::solve(a, b)?;
            if round == 5 {
                break;
            }
            // Huber weights per point; a line that misses as a whole is out.
            for (l, pts) in lines.iter().enumerate() {
                if !keep[l] {
                    continue;
                }
                let mut res: Vec<f64> = pts
                    .iter()
                    .map(|p| (p[2] - surf.eval(&sol, p[0], p[1]) - sol[nc + l]).abs())
                    .collect();
                for (wi, r) in wt[l].iter_mut().zip(&res) {
                    *wi = if *r <= 1.0 { 1.0 } else { 1.0 / r };
                }
                res.sort_by(f64::total_cmp);
                if round >= 1 && res[res.len() / 2] > STRAY as f64 {
                    keep[l] = false;
                }
            }
            if keep.iter().filter(|&&k| k).count() < min {
                return None;
            }
        }
        // Before: each line's spread about its own mean height.
        let (mut before, mut after, mut cnt) = (0.0, 0.0, 0.0);
        for (l, pts) in lines.iter().enumerate() {
            if !keep[l] {
                continue;
            }
            let m = pts.iter().map(|p| p[2]).sum::<f64>() / pts.len() as f64;
            for p in pts {
                before += (p[2] - m).powi(2);
                let r = p[2] - surf.eval(&sol, p[0], p[1]) - sol[nc + l];
                after += r.min(STRAY as f64).powi(2);
                cnt += 1.0;
            }
        }
        // The shift is the surface less its level: the output keeps the page
        // where it is on average.
        let (gw, gh) = (w as usize / GRID + 2, h as usize / GRID + 2);
        let mut v: Vec<f32> = (0..gw * gh)
            .map(|k| surf.eval(&sol, ((k % gw) * GRID) as f64, ((k / gw) * GRID) as f64) as f32)
            .collect();
        let mut sorted = v.clone();
        sorted.sort_by(f32::total_cmp);
        let mid = sorted[sorted.len() / 2];
        v.iter_mut().for_each(|s| *s -= mid);
        // ⚑ Faded out between the outermost text and the top and bottom
        // edges: a shift there reads beyond the crop and smeared the edge
        // rows over the margin (2026-12-07, img0008 p. 221). The crop's
        // edges stay where the geometry put them.
        // (Likewise sideways, for columns.)
        let ax = if along_y { 1 } else { 0 };
        let h = if along_y { h } else { w };
        let ys = lines
            .iter()
            .zip(&keep)
            .filter(|(_, k)| **k)
            .flat_map(|(l, _)| l.iter().map(|p| p[ax] as f32));
        let (lo, hi) = ys.fold((h, 0f32), |(a, b), y| (a.min(y), b.max(y)));
        for (k, s) in v.iter_mut().enumerate() {
            let y = (if along_y { k / gw } else { k % gw } * GRID) as f32;
            let r = if y < lo {
                y / lo.max(1.0)
            } else if y > hi {
                (h - y) / (h - hi).max(1.0)
            } else {
                1.0
            };
            let r = r.clamp(0.0, 1.0);
            *s *= r * r * (3.0 - 2.0 * r);
        }
        let most = v.iter().fold(0f32, |m, s| m.max(s.abs()));
        let fix = LineFix {
            turned: 0.0,
            columns: 0,
            most_x: 0.0,
            lines: keep.iter().filter(|&&k| k).count(),
            before: (before / cnt).sqrt() as f32,
            after: (after / cnt).sqrt() as f32,
            most,
        };
        Some((Shift { gw, gh, v }, fix))
    }
}

/// The paper's colour: the median of a band just inside the page's edges.
fn paper(img: &RgbImage) -> [u8; 3] {
    let (w, h) = img.dimensions();
    let band = (w.min(h) / 40).max(4);
    let mut ch: [Vec<u8>; 3] = Default::default();
    for y in (0..h).step_by(4) {
        for x in (0..w).step_by(4) {
            let edge = x.min(y).min(w - 1 - x).min(h - 1 - y);
            if (4..band).contains(&edge) {
                let p = img.get_pixel(x, y).0;
                (0..3).for_each(|k| ch[k].push(p[k]));
            }
        }
    }
    let mut out = [255u8; 3];
    for k in 0..3 {
        if !ch[k].is_empty() {
            ch[k].sort_unstable();
            out[k] = ch[k][ch[k].len() / 2];
        }
    }
    out
}

/// out(x, y) = in(R(turn) · ((x + sideways(x, y), y + shift(x, y)) − c) + c); beyond the
/// page, the paper's colour.
fn warp(img: &RgbImage, s: &Shift, sx: Option<&Shift>, turn: f32, c: [f32; 2]) -> RgbImage {
    let (w, h) = img.dimensions();
    let fill = paper(img);
    let (wf, hf) = (w as f32, h as f32);
    let mut out = RgbImage::new(w, h);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let rows_per = (h as usize).div_ceil(threads);
    let stride = w as usize * 3;
    let buf: &mut [u8] = &mut out;
    std::thread::scope(|sc| {
        for (ci, chunk) in buf.chunks_mut(rows_per * stride).enumerate() {
            sc.spawn(move || {
                for (r, row) in chunk.chunks_mut(stride).enumerate() {
                    let y = (ci * rows_per + r) as f32 + 0.5;
                    for x in 0..w as usize {
                        let xf = x as f32 + 0.5;
                        let dx = sx.map_or(0.0, |sx| sx.at(xf, y));
                        let q = rotate([xf + dx, y + s.at(xf, y)], turn, c);
                        let v = if q[0] < 0.0 || q[1] < 0.0 || q[0] > wf || q[1] > hf {
                            fill
                        } else {
                            crate::bilinear(img, q[0], q[1])
                        };
                        row[x * 3..x * 3 + 3].copy_from_slice(&v);
                    }
                }
            });
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines bent by a known smooth wave come back level.
    #[test]
    fn bent_lines_are_made_level() {
        let (w, h) = (1600u32, 2000u32);
        let bend = |x: f32, y: f32| 12.0 * (x / w as f32 * 3.0).sin() * (0.5 + y / h as f32);
        let mut img = RgbImage::from_pixel(w, h, image::Rgb([240, 240, 235]));
        let mut curves = Vec::new();
        for k in 0..20 {
            let y0 = 200.0 + k as f32 * 80.0;
            let mut c = Vec::new();
            for x in 100..1500 {
                let y = y0 + bend(x as f32, y0);
                for d in -6..=6 {
                    let yy = (y + d as f32) as u32;
                    img.put_pixel(x, yy, image::Rgb([20, 20, 20]));
                }
                c.push([x as f32 + 0.5, y]);
            }
            curves.push(c);
        }
        let (out, fix) = straighten_text(&img, &curves).expect("straightened");
        assert_eq!(fix.lines, 20);
        assert!(fix.before > 2.0 && fix.after < 1.0, "{fix:?}");
        // Each line's middle row is now dark all the way along.
        for k in [2, 10, 17] {
            let y0 = 200.0 + k as f32 * 80.0;
            let ys: Vec<f32> = [150u32, 700, 1350]
                .iter()
                .map(|&x| {
                    let col: Vec<u32> = (0..h)
                        .filter(|&y| out.get_pixel(x, y)[0] < 128)
                        .filter(|&y| (y as f32 - y0).abs() < 40.0)
                        .collect();
                    (col[0] + col[col.len() - 1]) as f32 / 2.0
                })
                .collect();
            let spread = ys.iter().fold(f32::MIN, |m, &v| m.max(v))
                - ys.iter().fold(f32::MAX, |m, &v| m.min(v));
            assert!(spread < 2.0, "line {k}: {ys:?}");
        }
    }

    /// A text block turned 1.5° on the page is turned back: its lines come
    /// out level and its left edge upright (a shift alone left it leaning).
    #[test]
    fn a_turned_text_block_is_turned_back() {
        let (w, h) = (1600u32, 2000u32);
        let a = 1.5f32.to_radians();
        let c = [w as f32 / 2.0, h as f32 / 2.0];
        let mut img = RgbImage::from_pixel(w, h, image::Rgb([240, 240, 235]));
        let mut curves = Vec::new();
        for k in 0..20 {
            let y0 = 200.0 + k as f32 * 80.0;
            let mut cv = Vec::new();
            for x in 200..1400 {
                let p = rotate([x as f32, y0], a, c);
                for d in -6..=6 {
                    let q = rotate([x as f32, y0 + d as f32], a, c);
                    img.put_pixel(q[0] as u32, q[1] as u32, image::Rgb([20, 20, 20]));
                }
                cv.push(p);
            }
            curves.push(cv);
        }
        let (out, fix) = straighten_text(&img, &curves).expect("turned");
        assert!((fix.turned - 1.5).abs() < 0.1, "{fix:?}");
        // The block's left edge: the first dark column in rows top and bottom.
        let first = |y: u32| (0..w).find(|&x| out.get_pixel(x, y)[0] < 128).unwrap();
        let (a0, a1) = (first(200 + 2 * 80), first(200 + 17 * 80));
        assert!(a0.abs_diff(a1) <= 3, "left edge {a0} → {a1}");
        // No dark mat turned in at the corners.
        assert!(out.get_pixel(2, 2)[0] > 200 && out.get_pixel(w - 3, h - 3)[0] > 200);
    }

    /// Three lines are too few to trust.
    #[test]
    fn too_few_lines_leave_the_page() {
        let img = RgbImage::new(800, 800);
        let c: Vec<[f32; 2]> = (0..600)
            .map(|x| [x as f32, 100.0 + x as f32 * 0.02])
            .collect();
        assert!(straighten_text(&img, &[c.clone(), c.clone(), c]).is_none());
    }
}
