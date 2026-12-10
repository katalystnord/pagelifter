//! Has the camera moved since the empty mat was measured?
//!
//! The empty mat is kept per calibration (Mat and holders). A later frame
//! of the same empty surface, compared with it, shows whether the camera
//! has been raised, lowered or pushed since: the surface's fixed detail
//! (a table's grain, a mat's edge, a mark) then appears larger, smaller or
//! shifted. Only the detail is compared (the gradient of the log
//! brightness, less its slow fall across the view), so a change of light
//! is not taken for a move.
//!
//! A surface with no fixed detail (a plain mat filling the whole view, as
//! on a document camera) cannot tell: that is said, not guessed. Nor can a
//! frame with something on the mat; it is skipped.

use image::RgbImage;

/// What a frame says about the camera, compared with the empty mat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MatCheck {
    /// The empty mat has too little fixed detail to tell a move by.
    CannotTell,
    /// Something lies on the mat (a book, a hand): not an empty frame.
    NotEmpty,
    /// As when the mat was measured.
    Same,
    /// Moved: the mat appears `scale` times as large (above 1: the camera
    /// is lower) and its centre shifted by `shift` (share of the frame's
    /// width and height).
    Moved { scale: f32, shift: [f32; 2] },
}

/// A move smaller than these is no move: scale (1.5 % changes a page's
/// size by as much) and shift (share of the frame).
const SCALE_TOL: f32 = 0.015;
const SHIFT_TOL: f32 = 0.02;
/// The widths the two are compared at (coarse search, then fine).
const COARSE: u32 = 128;
const FINE: u32 = 256;
/// Searched: scale 0.85–1.15, shift up to this share of the width.
const MAX_SCALE: f32 = 0.15;
const MAX_SHIFT: f32 = 0.1;

/// A grey image's log brightness and the size of its gradient.
struct Detail {
    w: usize,
    h: usize,
    log: Vec<f32>,
    grad: Vec<f32>,
    gx: Vec<f32>,
    gy: Vec<f32>,
}

impl Detail {
    fn of(img: &RgbImage, width: u32) -> Detail {
        let h = (img.height() as u64 * width as u64 / img.width().max(1) as u64).max(1) as u32;
        let small = image::imageops::resize(img, width, h, image::imageops::FilterType::Triangle);
        let (w, h) = (width as usize, h as usize);
        let log: Vec<f32> = small
            .pixels()
            // + 16: in near-black, sensor noise is a large share of the
            // brightness and would pass for detail.
            .map(|p| (16.0 + (p[0] as f32 * 3.0 + p[1] as f32 * 6.0 + p[2] as f32) / 10.0).ln())
            .collect();
        // Detail only: the log brightness less its broad blur, so the slow
        // fall of the light (a lamp's pool) is not detail.
        let broad = box_blur(&log, w, h, (w / 32).max(2));
        let fine: Vec<f32> = log.iter().zip(&broad).map(|(a, b)| a - b).collect();
        let at = |x: usize, y: usize| fine[y.min(h - 1) * w + x.min(w - 1)];
        let mut gx = vec![0.0; w * h];
        let mut gy = vec![0.0; w * h];
        for y in 0..h {
            for x in 0..w {
                gx[y * w + x] = (at(x + 1, y) - at(x.saturating_sub(1), y)) / 2.0;
                gy[y * w + x] = (at(x, y + 1) - at(x, y.saturating_sub(1))) / 2.0;
            }
        }
        let grad = gx
            .iter()
            .zip(&gy)
            .map(|(a, b)| (a * a + b * b).sqrt())
            .collect();
        Detail {
            w,
            h,
            log,
            grad,
            gx,
            gy,
        }
    }

    fn sample(v: &[f32], w: usize, h: usize, x: f32, y: f32) -> Option<f32> {
        if x < 0.0 || y < 0.0 || x > (w - 1) as f32 || y > (h - 1) as f32 {
            return None;
        }
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let a = v[y0 * w + x0] * (1.0 - fx) + v[y0 * w + x1] * fx;
        let b = v[y1 * w + x0] * (1.0 - fx) + v[y1 * w + x1] * fx;
        Some(a * (1.0 - fy) + b * fy)
    }
}

/// Mean over a (2r+1)² square, by a summed-area table.
fn box_blur(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut sat = vec![0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        for x in 0..w {
            sat[(y + 1) * (w + 1) + x + 1] =
                v[y * w + x] as f64 + sat[y * (w + 1) + x + 1] + sat[(y + 1) * (w + 1) + x]
                    - sat[y * (w + 1) + x];
        }
    }
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (x0, y0) = (x.saturating_sub(r), y.saturating_sub(r));
            let (x1, y1) = ((x + r + 1).min(w), (y + r + 1).min(h));
            let s = sat[y1 * (w + 1) + x1] - sat[y0 * (w + 1) + x1] - sat[y1 * (w + 1) + x0]
                + sat[y0 * (w + 1) + x0];
            (s / ((x1 - x0) * (y1 - y0)) as f64) as f32
        })
        .collect()
}

/// The strong-gradient pixels of the mat: its fixed detail.
fn features(d: &Detail) -> Vec<usize> {
    let mut sorted = d.grad.clone();
    sorted.sort_by(f32::total_cmp);
    let noise = sorted[sorted.len() / 2];
    // 8 % contrast at least, and well above the sensor's noise.
    let strong = (5.0 * noise).max(0.04);
    (0..d.grad.len()).filter(|&i| d.grad[i] > strong).collect()
}

/// Whether the empty mat has fixed detail enough, across both directions,
/// to tell a moved camera by.
pub fn has_fixed_detail(mat: &RgbImage) -> bool {
    let d = Detail::of(mat, FINE);
    let f = features(&d);
    if f.len() < d.w * d.h / 200 {
        return false;
    }
    // Detail running one way only (a single straight edge) fixes the
    // camera across it but not along it.
    let (mut sxx, mut syy, mut sxy) = (0.0f64, 0.0f64, 0.0f64);
    for &i in &f {
        let (a, b) = (d.gx[i] as f64, d.gy[i] as f64);
        sxx += a * a;
        syy += b * b;
        sxy += a * b;
    }
    let tr = sxx + syy;
    let det = sxx * syy - sxy * sxy;
    let disc = (tr * tr / 4.0 - det).max(0.0).sqrt();
    let (lo, hi) = (tr / 2.0 - disc, tr / 2.0 + disc);
    hi > 0.0 && lo / hi >= 0.1
}

/// How well `now`, read at scale `s` and shift (dx, dy) px about the
/// centre, matches the mat's detail: correlation of the gradients.
fn score(m: &Detail, n: &Detail, s: f32, dx: f32, dy: f32, step: usize) -> f32 {
    let (cx, cy) = (m.w as f32 / 2.0, m.h as f32 / 2.0);
    let (mut sa, mut sb, mut saa, mut sbb, mut sab, mut k) = (0.0f64, 0.0, 0.0, 0.0, 0.0, 0.0);
    for y in (0..m.h).step_by(step) {
        for x in (0..m.w).step_by(step) {
            let (nx, ny) = (cx + s * (x as f32 - cx) + dx, cy + s * (y as f32 - cy) + dy);
            let Some(b) = Detail::sample(&n.grad, n.w, n.h, nx, ny) else {
                continue;
            };
            let a = m.grad[y * m.w + x] as f64;
            let b = b as f64;
            sa += a;
            sb += b;
            saa += a * a;
            sbb += b * b;
            sab += a * b;
            k += 1.0;
        }
    }
    if k < 100.0 {
        return -1.0;
    }
    let cov = sab / k - sa / k * sb / k;
    let va = saa / k - (sa / k).powi(2);
    let vb = sbb / k - (sb / k).powi(2);
    (cov / (va * vb).sqrt().max(1e-12)) as f32
}

/// The best (scale, dx, dy) in `now` for the mat, searched about `around`.
fn search(
    m: &Detail,
    n: &Detail,
    around: (f32, f32, f32),
    scales: (f32, f32),
    shifts: (i32, f32),
    step: usize,
) -> (f32, f32, f32, f32) {
    let mut best = (f32::MIN, around.0, around.1, around.2);
    let ns = (scales.0 / scales.1).round() as i32;
    for i in -ns..=ns {
        let s = around.0 + i as f32 * scales.1;
        for j in -shifts.0..=shifts.0 {
            for k in -shifts.0..=shifts.0 {
                let (dx, dy) = (
                    around.1 + j as f32 * shifts.1,
                    around.2 + k as f32 * shifts.1,
                );
                let c = score(m, n, s, dx, dy, step);
                if c > best.0 {
                    best = (c, s, dx, dy);
                }
            }
        }
    }
    best
}

/// Compares a frame `now` with the empty `mat` (any sizes of the same
/// camera view).
pub fn compare(mat: &RgbImage, now: &RgbImage) -> MatCheck {
    if !has_fixed_detail(mat) {
        return MatCheck::CannotTell;
    }
    let (mc, nc) = (Detail::of(mat, COARSE), Detail::of(now, COARSE));
    let reach = (MAX_SHIFT * COARSE as f32).round() as i32;
    let (_, s, dx, dy) = search(
        &mc,
        &nc,
        (1.0, 0.0, 0.0),
        (MAX_SCALE, 0.01),
        (reach, 1.0),
        2,
    );
    let (mf, nf) = (Detail::of(mat, FINE), Detail::of(now, FINE));
    let k = FINE as f32 / COARSE as f32;
    let (c, s, dx, dy) = search(&mf, &nf, (s, dx * k, dy * k), (0.01, 0.0025), (3, 0.5), 1);
    // Something on the mat: much of it differs even where it lines up.
    let (cx, cy) = (mf.w as f32 / 2.0, mf.h as f32 / 2.0);
    let mut diffs: Vec<f32> = Vec::new();
    for y in (0..mf.h).step_by(2) {
        for x in (0..mf.w).step_by(2) {
            let (nx, ny) = (cx + s * (x as f32 - cx) + dx, cy + s * (y as f32 - cy) + dy);
            if let Some(v) = Detail::sample(&nf.log, nf.w, nf.h, nx, ny) {
                diffs.push(v - mf.log[y * mf.w + x]);
            }
        }
    }
    if diffs.is_empty() {
        return MatCheck::NotEmpty;
    }
    // The light may differ overall: its median difference is taken away.
    let mut sorted = diffs.clone();
    sorted.sort_by(f32::total_cmp);
    let mid = sorted[sorted.len() / 2];
    let off = diffs.iter().filter(|d| (*d - mid).abs() > 0.25).count();
    if off * 100 > diffs.len() * 3 || c < 0.3 {
        return MatCheck::NotEmpty;
    }
    // Where the mat's centre is seen in `now`, as a share of the frame.
    let shift = [dx / mf.w as f32, dy / mf.h as f32];
    if (s - 1.0).abs() <= SCALE_TOL && shift[0].abs() <= SHIFT_TOL && shift[1].abs() <= SHIFT_TOL {
        MatCheck::Same
    } else {
        MatCheck::Moved { scale: s, shift }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A desk seen from above, in world units: wood grain, a mat with a
    /// border and a mark; `light` brightens it all.
    fn desk(x: f32, y: f32, light: f32) -> [u8; 3] {
        let grain =
            14.0 * (x / 9.0 + 2.5 * (y / 160.0).sin()).sin() + 8.0 * (x / 23.0 + y / 61.0).sin();
        let mut v = [150.0 + grain, 115.0 + grain * 0.8, 80.0 + grain * 0.6];
        // A dark mat with a light border, off-centre.
        if (300.0..1300.0).contains(&x) && (180.0..900.0).contains(&y) {
            let border = !(312.0..1288.0).contains(&x) || !(192.0..888.0).contains(&y);
            v = if border {
                [210.0; 3]
            } else {
                [35.0, 38.0, 40.0]
            };
            // A cross marked on it.
            if ((x - 520.0).abs() < 4.0 && (y - 400.0).abs() < 60.0)
                || ((y - 400.0).abs() < 4.0 && (x - 520.0).abs() < 60.0)
            {
                v = [220.0; 3];
            }
        }
        v.map(|c| (c * light).clamp(0.0, 255.0) as u8)
    }

    /// The camera's 1600 × 1200 view of `scene`: `scale` times as large
    /// (closer), its centre moved by `shift` px; repeatable noise ±4.
    fn view(
        scene: &dyn Fn(f32, f32) -> [u8; 3],
        scale: f32,
        shift: [f32; 2],
        seed: u64,
    ) -> RgbImage {
        let (cx, cy) = (800.0, 600.0);
        RgbImage::from_fn(1600, 1200, |x, y| {
            let wx = cx + (x as f32 - cx - shift[0]) / scale;
            let wy = cy + (y as f32 - cy - shift[1]) / scale;
            let n = (((x as u64 * 0x9E37_79B9) ^ (y as u64 * 0xC2B2_AE3D) ^ seed)
                .wrapping_mul(0xBF58_476D)
                >> 20)
                % 9;
            image::Rgb(scene(wx, wy).map(|c| (c as i32 + n as i32 - 4).clamp(0, 255) as u8))
        })
    }

    fn desk_lit(light: f32) -> impl Fn(f32, f32) -> [u8; 3] {
        move |x, y| desk(x, y, light)
    }

    #[test]
    fn the_same_view_in_other_light_is_the_same() {
        let mat = view(&desk_lit(1.0), 1.0, [0.0, 0.0], 1);
        assert!(has_fixed_detail(&mat));
        let now = view(&desk_lit(0.8), 1.0, [0.0, 0.0], 2);
        assert_eq!(compare(&mat, &now), MatCheck::Same);
    }

    #[test]
    fn a_lowered_or_pushed_camera_is_seen() {
        let mat = view(&desk_lit(1.0), 1.0, [0.0, 0.0], 1);
        match compare(&mat, &view(&desk_lit(1.0), 1.05, [0.0, 0.0], 3)) {
            MatCheck::Moved { scale, .. } => assert!((scale - 1.05).abs() < 0.006, "{scale}"),
            other => panic!("5 % closer: {other:?}"),
        }
        match compare(&mat, &view(&desk_lit(1.0), 1.0, [72.0, -40.0], 4)) {
            MatCheck::Moved { scale, shift } => {
                assert!((scale - 1.0).abs() < 0.006, "{scale}");
                assert!(
                    (shift[0] - 0.045).abs() < 0.004 && (shift[1] + 0.033).abs() < 0.004,
                    "{shift:?}"
                );
            }
            other => panic!("pushed: {other:?}"),
        }
    }

    /// A plain mat filling the view, lit by a pool of light that moves with
    /// the camera: nothing fixed to go by.
    #[test]
    fn a_plain_mat_cannot_tell() {
        let pool = |x: f32, y: f32| {
            let d = ((x - 800.0).powi(2) + (y - 600.0).powi(2)).sqrt() / 900.0;
            [(45.0 * (1.0 - d * d).max(0.2)) as u8; 3]
        };
        let mat = view(&pool, 1.0, [0.0, 0.0], 1);
        assert!(!has_fixed_detail(&mat));
        assert_eq!(
            compare(&mat, &view(&pool, 1.05, [0.0, 0.0], 2)),
            MatCheck::CannotTell
        );
    }

    #[test]
    fn a_book_on_the_mat_is_not_an_empty_frame() {
        let mat = view(&desk_lit(1.0), 1.0, [0.0, 0.0], 1);
        let book = |x: f32, y: f32| {
            if (450.0..1150.0).contains(&x) && (250.0..800.0).contains(&y) {
                [232, 230, 222]
            } else {
                desk(x, y, 1.0)
            }
        };
        assert_eq!(
            compare(&mat, &view(&book, 1.0, [0.0, 0.0], 5)),
            MatCheck::NotEmpty
        );
    }
}
