//! Reads the page-shape sheet (`pagelifter_core::calib::GRID_A4`) on a
//! flattened page: finds its bold centimetre lines and says how far they
//! are from straight, upright and evenly spaced. This measures what the
//! flattening got wrong: bend, lean and squeeze, per centimetre.
//!
//! The page need not show the whole sheet: any part of it with a few bold
//! lines is enough. Lines are found in strips 5 mm tall (or wide), linked
//! strip to strip, and kept when they run at least 3 cm.

use image::RgbImage;

/// One bold line, as found: points (along, across) in px. For an upright
/// line "along" is y and "across" is x; for a level line the other way
/// round.
#[derive(Clone, Debug)]
pub struct GridLine {
    pub pts: Vec<[f64; 2]>,
    /// Lean from upright (or level), degrees: + means "across" grows
    /// along the line (an upright line leans right going down; a level
    /// line falls going right).
    pub lean: f64,
    /// Largest distance from the straight line through it, mm.
    pub bend: f64,
    /// Mean "across" position, px.
    pub at: f64,
    /// How strong the line is (median profile height along it).
    pub ink: f32,
}

/// One family of lines (upright or level), in order of position.
#[derive(Clone, Debug, Default)]
pub struct GridFamily {
    pub lines: Vec<GridLine>,
    /// Gap from each line to the next, mm (by `px_per_mm`); one fewer
    /// than lines. A gap where a line was missed is left out (shows as
    /// a gap near 20 mm or more in `raw_gaps`).
    pub gaps: Vec<f64>,
    /// Median gap, px: 10 mm on the page.
    pub period: f64,
}

/// The sheet as read.
#[derive(Clone, Debug, Default)]
pub struct GridReport {
    /// Upright lines, left to right.
    pub upright: GridFamily,
    /// Level lines, top to bottom.
    pub level: GridFamily,
    /// The scale the mm figures use: from the page's ppi when given, else
    /// from the grid itself (then the median gap is 10 mm by definition).
    pub px_per_mm: f64,
}

impl GridReport {
    /// How many lines were found, both ways.
    pub fn found(&self) -> usize {
        self.upright.lines.len() + self.level.lines.len()
    }
}

/// Reads the sheet on `img`. `ppi`: the page's resolution, when it is
/// calibrated (the gaps are then true mm).
pub fn read_grid(img: &RgbImage, ppi: Option<f64>) -> Option<GridReport> {
    // Halfway between grey and black first: the mm lines drop out. On a
    // small or soft picture (a webcam's) the cm lines are a blurred pixel
    // and fall under that too; then a lower cut, keeping the better read.
    let strict = read_at(img, ppi, 0.55);
    if strict.as_ref().is_some_and(|r| r.found() >= 12) {
        return strict;
    }
    let soft = read_at(img, ppi, 0.3);
    match (strict, soft) {
        (Some(a), Some(b)) => Some(if b.found() > a.found() { b } else { a }),
        (a, b) => a.or(b),
    }
}

fn read_at(img: &RgbImage, ppi: Option<f64>, cut: f32) -> Option<GridReport> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 64 || h < 64 {
        return None;
    }
    let dk = darkness(img, cut);
    let mut tr = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            tr[x * h + y] = dk[y * w + x];
        }
    }
    // Upright lines: profiles along x, strips down y; level ones from the
    // transposed image. Found at the strongest repeat, which may be 5 mm.
    let p_up = period(&dk, w, h)?;
    let p_lv = period(&tr, h, w)?;
    let up = find(&dk, w, h, p_up);
    let lv = find(&tr, h, w, p_lv);
    let (up, cm_up) = centimetre(up, p_up);
    let (lv, cm_lv) = centimetre(lv, p_lv);
    // The squares are square: when one way plainly found 5 mm lines and
    // the other's spacing is the same, the other's are 5 mm lines too.
    let (up, cm_up) = if cm_lv > 1.5 * p_lv && cm_up < 1.5 * p_up && (p_up / p_lv - 1.0).abs() < 0.3
    {
        centimetre_by_phase(up, p_up)
    } else {
        (up, cm_up)
    };
    let (lv, cm_lv) = if cm_up > 1.5 * p_up && cm_lv < 1.5 * p_lv && (p_up / p_lv - 1.0).abs() < 0.3
    {
        centimetre_by_phase(lv, p_lv)
    } else {
        (lv, cm_lv)
    };
    let pm = (cm_up + cm_lv) / 2.0;
    let px_per_mm = ppi.map_or(pm / 10.0, |p| p / 25.4);
    let upright = gaps(up, cm_up, px_per_mm);
    let level = gaps(lv, cm_lv, px_per_mm);
    if upright.lines.len() + level.lines.len() < 3 {
        return None;
    }
    Some(GridReport {
        upright,
        level,
        px_per_mm,
    })
}

/// How much darker than the paper each pixel is, 0..1, with thin and grey
/// lines (mm, 5 mm) pushed to 0: only near-black ink is left.
fn darkness(img: &RgbImage, cut: f32) -> Vec<f32> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let g: Vec<f32> = img
        .pixels()
        .map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32)
        .collect();
    // The paper around each pixel: the brightest within a few px, wider
    // than a line. Against it, the gutter's shadow does not count as ink.
    let r = (w.max(h) / 400).max(4);
    let paper = max_filter(&max_filter(&g, w, h, r, true), w, h, r, false);
    let mut s = g.clone();
    s.sort_by(|a, b| a.total_cmp(b));
    let (bright, ink) = (s[s.len() * 9 / 10].max(1.0), s[s.len() / 200]);
    // How much of the light black ink takes away; `cut` of that is the
    // least that counts.
    let full = (1.0 - ink / bright).max(0.05);
    let cut = cut * full;
    g.iter()
        .zip(&paper)
        .map(|(&v, &p)| ((1.0 - v / p.max(1.0) - cut) / (full - cut)).clamp(0.0, 1.0))
        .collect()
}

/// The largest value within `r` px, along rows (or columns).
fn max_filter(g: &[f32], w: usize, h: usize, r: usize, rows: bool) -> Vec<f32> {
    let mut out = vec![0.0f32; g.len()];
    let (n, m) = if rows { (h, w) } else { (w, h) };
    let at = |i: usize, j: usize| if rows { i * w + j } else { j * w + i };
    for i in 0..n {
        for j in 0..m {
            let (lo, hi) = (j.saturating_sub(r), (j + r).min(m - 1));
            out[at(i, j)] = (lo..=hi).map(|k| g[at(i, k)]).fold(0.0, f32::max);
        }
    }
    out
}

/// Column sums of `d` (w × h), lightly smoothed.
fn profile(d: &[f32], w: usize, y0: usize, y1: usize) -> Vec<f32> {
    let mut p = vec![0.0f32; w];
    for y in y0..y1 {
        for (x, v) in d[y * w..(y + 1) * w].iter().enumerate() {
            p[x] += v;
        }
    }
    let mut s = p.clone();
    for x in 1..w - 1 {
        s[x] = 0.25 * p[x - 1] + 0.5 * p[x] + 0.25 * p[x + 1];
    }
    s
}

/// The line spacing, px: the strongest repeat of the column profile.
/// Taken from strips (the lines are near upright but not quite), and the
/// strips' autocorrelations summed.
fn period(d: &[f32], w: usize, h: usize) -> Option<f64> {
    let max_lag = (w / 3).min(400);
    if max_lag < 12 {
        return None;
    }
    let mut ac = vec![0.0f64; max_lag + 1];
    let strip = (h / 12).max(8);
    let mut y0 = 0;
    while y0 + strip <= h {
        let p = profile(d, w, y0, y0 + strip);
        let m = p.iter().sum::<f32>() / w as f32;
        let q: Vec<f64> = p.iter().map(|v| (v - m) as f64).collect();
        for (lag, a) in ac.iter_mut().enumerate().skip(6) {
            *a += q[..w - lag]
                .iter()
                .zip(&q[lag..])
                .map(|(a, b)| a * b)
                .sum::<f64>();
        }
        y0 += strip;
    }
    // The first lag that is a local maximum and clearly positive; refine
    // to sub-pixel by a parabola.
    let top = ac.iter().skip(6).cloned().fold(f64::MIN, f64::max);
    if top <= 0.0 {
        return None;
    }
    let lag =
        (7..max_lag).find(|&l| ac[l] >= ac[l - 1] && ac[l] >= ac[l + 1] && ac[l] > 0.5 * top)?;
    let (a, b, c) = (ac[lag - 1], ac[lag], ac[lag + 1]);
    let den = a - 2.0 * b + c;
    let off = if den.abs() > 1e-12 {
        0.5 * (a - c) / den
    } else {
        0.0
    };
    Some(lag as f64 + off.clamp(-0.5, 0.5))
}

/// The centimetre lines among `lines` (found at spacing `p`) and their
/// spacing. A printer may make the 5 mm lines nearly as dark as the bold
/// ones, and then `p` is 5 mm: the lines alternate strong and weak, and
/// the strong ones are the centimetre lines, twice as far apart.
fn centimetre(lines: Vec<GridLine>, p: f64) -> (Vec<GridLine>, f64) {
    let (even, odd) = phases(&lines, p);
    if even.len() < 2 || odd.len() < 2 {
        return (lines, p);
    }
    let (a, b) = (median(even), median(odd));
    if a.max(b) < 1.12 * a.min(b) {
        return (lines, p);
    }
    // Each line against its neighbours a spacing away: the bold one is the
    // stronger (by position, not by count, so a squeeze or a missed line
    // does not swap them).
    let max_len = lines.iter().map(|l| l.pts.len()).max().unwrap_or(0);
    let keep: Vec<bool> = (0..lines.len())
        .map(|i| {
            let nb: Vec<f32> = lines
                .iter()
                .filter(|o| {
                    let d = (o.at - lines[i].at).abs();
                    // A fragment (a label, a shadow's edge) is no neighbour.
                    d > 0.6 * p && d < 1.4 * p && o.pts.len() * 2 >= lines[i].pts.len()
                })
                .map(|o| o.ink)
                .collect();
            if nb.is_empty() {
                // No 5 mm line beside it: either its own 5 mm neighbours
                // were not found (a centimetre line among centimetre
                // lines) or it is one of them, which is weaker.
                lines[i].ink > 0.5 * (a + b) || lines[i].pts.len() * 2 >= max_len
            } else {
                nb.iter().all(|&v| lines[i].ink > v)
            }
        })
        .collect();
    let mut i = 0;
    let mut lines = lines;
    lines.retain(|_| {
        i += 1;
        keep[i - 1]
    });
    (lines, 2.0 * p)
}

/// Like [`centimetre`], for lines known to be at 5 mm: of the two phases
/// the stronger one is kept even when the difference is slight.
fn centimetre_by_phase(lines: Vec<GridLine>, p: f64) -> (Vec<GridLine>, f64) {
    let Some(first) = lines.first().map(|l| l.at) else {
        return (lines, 2.0 * p);
    };
    let (even, odd) = phases(&lines, p);
    let even_wins = median(even) >= median(odd);
    let lines = lines
        .into_iter()
        .filter(|l| (((l.at - first) / p).round() as i64 % 2 == 0) == even_wins)
        .collect();
    (lines, 2.0 * p)
}

/// The lines' strengths split by every other spacing from the first.
fn phases(lines: &[GridLine], p: f64) -> (Vec<f32>, Vec<f32>) {
    let (mut even, mut odd) = (Vec::new(), Vec::new());
    if let Some(first) = lines.first().map(|l| l.at) {
        for l in lines {
            let k = ((l.at - first) / p).round() as i64;
            if k % 2 == 0 { &mut even } else { &mut odd }.push(l.ink);
        }
    }
    (even, odd)
}

fn median(mut v: Vec<f32>) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

/// Finds the lines of one family on `d` (w × h, the lines running down y).
/// Positions and bends are in px here; [`gaps`] turns them into mm.
fn find(d: &[f32], w: usize, h: usize, period: f64) -> Vec<GridLine> {
    let strip = ((period / 2.0).round() as usize).max(3);
    let reach = (period / 3.0).max(2.0);
    struct Track {
        pts: Vec<[f64; 2]>,
        /// Profile height at each point, over the strip's length: about
        /// the line's width in px for a bold line, much less for text.
        ink: Vec<f32>,
    }
    let mut tracks: Vec<Track> = Vec::new();
    let mut y0 = 0;
    while y0 + strip <= h {
        let p = profile(d, w, y0, y0 + strip);
        // A full-strength line: the strip's height in fully dark pixels
        // over the line's width; take a third of the strongest as the bar.
        let best = p.iter().cloned().fold(0.0f32, f32::max);
        let bar = (best / 3.0).max(strip as f32 * 0.5);
        let r = reach as usize;
        let yc = (y0 + strip / 2) as f64;
        for x in 1..w - 1 {
            if p[x] < bar || p[x] < p[x - 1] || p[x] < p[x + 1] {
                continue;
            }
            let lo = x.saturating_sub(r);
            let hi = (x + r).min(w - 1);
            if p[lo..=hi].iter().any(|&v| v > p[x]) {
                continue;
            }
            // Centre of mass over the line's core.
            let (mut sw, mut sx) = (0.0f64, 0.0f64);
            let k = (period / 8.0).ceil() as usize;
            for (i, &v) in p
                .iter()
                .enumerate()
                .take((x + k).min(w - 1) + 1)
                .skip(x.saturating_sub(k))
            {
                let v = (v - bar * 0.5).max(0.0) as f64;
                sw += v;
                sx += v * i as f64;
            }
            let xc = if sw > 0.0 { sx / sw } else { x as f64 };
            // Join the track that ended nearest, in the strip above.
            let near = tracks
                .iter_mut()
                .filter(|t| {
                    let l = t.pts.last().unwrap();
                    yc - l[0] <= 2.5 * strip as f64 && (l[1] - xc).abs() < reach
                })
                .min_by(|a, b| {
                    let da = (a.pts.last().unwrap()[1] - xc).abs();
                    let db = (b.pts.last().unwrap()[1] - xc).abs();
                    da.total_cmp(&db)
                });
            match near {
                Some(t) if t.pts.last().unwrap()[0] < yc => {
                    t.pts.push([yc, xc]);
                    t.ink.push(p[x]);
                }
                _ => tracks.push(Track {
                    pts: vec![[yc, xc]],
                    ink: vec![p[x]],
                }),
            }
        }
        y0 += strip;
    }
    // At least 3 spacings long.
    let min_pts = ((3.0 * period) / strip as f64).ceil().max(4.0) as usize;
    let med = |v: &mut Vec<f32>| median(std::mem::take(v));
    let tracks: Vec<(Track, f32)> = tracks
        .into_iter()
        .filter(|t| t.pts.len() >= min_pts)
        .map(|t| {
            let m = med(&mut t.ink.clone());
            (t, m)
        })
        .collect();
    // Text rows (the sheet's header, a book's own print) are long too, but
    // far fainter than the bold lines: keep lines at least half as strong
    // as the typical one.
    let typical = med(&mut tracks.iter().map(|t| t.1).collect());
    let mut lines: Vec<GridLine> = tracks
        .into_iter()
        .filter(|(_, m)| *m >= 0.5 * typical)
        .map(|(t, m)| line(steady(t.pts, period / 10.0), m))
        .filter(|l| l.pts.len() >= min_pts)
        .collect();
    lines.sort_by(|a, b| a.at.total_cmp(&b.at));
    lines
}

/// The family from its centimetre lines: text tracks dropped, gaps
/// measured, bends turned into mm.
fn gaps(mut lines: Vec<GridLine>, period: f64, px_per_mm: f64) -> GridFamily {
    // A bold line has a neighbour about a period away and none much
    // closer: tracks of text (two rows of a title, a word near a line)
    // fail one or the other.
    let ats: Vec<f64> = lines.iter().map(|l| l.at).collect();
    let mut i = 0;
    lines.retain(|_| {
        let a = ats[i];
        i += 1;
        let near = ats
            .iter()
            .filter(|&&b| b != a)
            .map(|b| (b - a).abs())
            .fold(f64::MAX, f64::min);
        near > 0.5 * period && near < 1.25 * period
    });
    // Gaps between neighbours, measured where both run.
    let mut gaps = Vec::new();
    let mut raw = Vec::new();
    for pair in lines.windows(2) {
        let mut g: Vec<f64> = Vec::new();
        for p in &pair[0].pts {
            if let Some(q) = pair[1].pts.iter().find(|q| (q[0] - p[0]).abs() < 0.5) {
                g.push(q[1] - p[1]);
            }
        }
        if g.len() < 3 {
            continue;
        }
        g.sort_by(|a, b| a.total_cmp(b));
        raw.push(g[g.len() / 2]);
    }
    let mut s = raw.clone();
    s.sort_by(|a, b| a.total_cmp(b));
    let med = s.get(s.len() / 2).copied().unwrap_or(period);
    for g in raw {
        // A missed line leaves a double gap; neither it nor a split one
        // says anything about spacing.
        if (g / med - 1.0).abs() < 0.4 {
            gaps.push(g / px_per_mm);
        }
    }
    for l in &mut lines {
        l.bend /= px_per_mm;
    }
    GridFamily {
        lines,
        gaps,
        period: med,
    }
}

/// Drops points more than half a (nominal) millimetre off the median of
/// their neighbours
/// (a label or a crossing text stroke pulled them aside).
fn steady(pts: Vec<[f64; 2]>, px_per_mm: f64) -> Vec<[f64; 2]> {
    let n = pts.len();
    (0..n)
        .filter(|&i| {
            let lo = i.saturating_sub(3);
            let hi = (i + 4).min(n);
            let mut v: Vec<f64> = pts[lo..hi].iter().map(|p| p[1]).collect();
            v.sort_by(|a, b| a.total_cmp(b));
            (pts[i][1] - v[v.len() / 2]).abs() <= 0.5 * px_per_mm
        })
        .map(|i| pts[i])
        .collect()
}

/// Bend in px (turned into mm by [`gaps`]).
fn line(pts: Vec<[f64; 2]>, ink: f32) -> GridLine {
    let n = pts.len() as f64;
    let (ma, mc) = (
        pts.iter().map(|p| p[0]).sum::<f64>() / n,
        pts.iter().map(|p| p[1]).sum::<f64>() / n,
    );
    let (mut saa, mut sac) = (0.0, 0.0);
    for p in &pts {
        saa += (p[0] - ma) * (p[0] - ma);
        sac += (p[0] - ma) * (p[1] - mc);
    }
    let b = if saa > 0.0 { sac / saa } else { 0.0 };
    let bend = pts
        .iter()
        .map(|p| (p[1] - (mc + b * (p[0] - ma))).abs())
        .fold(0.0, f64::max);
    GridLine {
        lean: b.atan().to_degrees(),
        bend,
        at: mc,
        ink,
        pts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sheet drawn at `k` px/mm (bold, 5 mm and mm lines, a dark
    /// patch of "label" strokes in each square), seen through `src`: out
    /// pixel (x, y) shows the sheet at src(x, y) px.
    fn sheet(w: u32, h: u32, k: f64, src: impl Fn(f64, f64) -> (f64, f64)) -> RgbImage {
        let mut img = RgbImage::new(w, h);
        for (x, y, p) in img.enumerate_pixels_mut() {
            // 2 × 2 supersampling.
            let mut acc = 0.0;
            for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let (sx, sy) = src(x as f64 + dx, y as f64 + dy);
                let (mx, my) = (sx / k, sy / k);
                let near = |v: f64, step: f64| {
                    let r = v.rem_euclid(step);
                    r.min(step - r)
                };
                let (fx, fy) = (mx.rem_euclid(10.0), my.rem_euclid(10.0));
                let v = if near(mx, 10.0) < 0.15 || near(my, 10.0) < 0.15 {
                    20.0
                } else if (0.7..5.0).contains(&fx)
                    && (1.0..3.0).contains(&fy)
                    && near(mx, 0.8) < 0.08
                {
                    30.0 // label strokes
                } else if (0.7..6.3).contains(&fx) && (0.6..3.2).contains(&fy) {
                    235.0 // label patch
                } else if near(mx, 5.0) < 0.07 || near(my, 5.0) < 0.07 {
                    110.0
                } else if near(mx, 1.0) < 0.05 || near(my, 1.0) < 0.05 {
                    170.0
                } else {
                    235.0
                };
                acc += v;
            }
            let v = (acc / 4.0) as u8;
            *p = image::Rgb([v, v, v.saturating_sub(8)]);
        }
        img
    }

    #[test]
    fn a_true_grid_reads_true() {
        let k = 8.0;
        let img = sheet(1200, 1600, k, |x, y| (x + 13.0, y + 7.0));
        let r = read_grid(&img, None).expect("grid found");
        assert!(r.upright.lines.len() >= 13, "{}", r.upright.lines.len());
        assert!(r.level.lines.len() >= 18, "{}", r.level.lines.len());
        assert!((r.px_per_mm - k).abs() < 0.05, "{}", r.px_per_mm);
        for l in r.upright.lines.iter().chain(&r.level.lines) {
            assert!(l.lean.abs() < 0.05, "lean {}", l.lean);
            assert!(l.bend < 0.15, "bend {}", l.bend);
        }
        for g in r.upright.gaps.iter().chain(&r.level.gaps) {
            assert!((g - 10.0).abs() < 0.1, "gap {g}");
        }
    }

    #[test]
    fn squeeze_lean_and_bend_are_measured() {
        let k = 8.0;
        // Squeezed toward the left edge (10 % at the edge, fading out over
        // 4 cm), upright lines leaning 0.5°, level lines sagging 1 mm in
        // a bow across the page.
        let (a, l) = (0.1 * 320.0, 320.0);
        let t = 0.5f64.to_radians().tan();
        let w = 1200.0;
        let img = sheet(1200, 1600, k, |x, y| {
            let sx = x + a * (1.0 - (-x / l).exp()) - t * y;
            let u = x / w;
            let sy = y + 8.0 * 4.0 * u * (1.0 - u);
            (sx + 13.0, sy + 7.0)
        });
        let r = read_grid(&img, Some(k * 25.4)).expect("grid found");
        // Lean: an upright line on the sheet appears at x = (sheet x + t y),
        // so it leans right going down.
        let leans: Vec<f64> = r.upright.lines.iter().map(|l| l.lean).collect();
        for v in &leans {
            assert!((v - 0.5).abs() < 0.1, "leans {leans:?}");
        }
        // Level lines bow by ~1 mm.
        let mid = &r.level.lines[r.level.lines.len() / 2];
        assert!((mid.bend - 0.67).abs() < 0.25, "bend {}", mid.bend);
        // Gaps: about 9.1 mm at the left edge, 10 mm on the right.
        let g = &r.upright.gaps;
        assert!(g[0] < 9.5, "{g:?}");
        assert!((g[g.len() - 1] - 10.0).abs() < 0.1, "{g:?}");
    }
}
