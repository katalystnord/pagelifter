//! The ruler overlay: millimetres on the mat, through the camera
//! calibration. The calibration's rectified frame is aligned with the image
//! and has a known ppi, so "mm on the mat" = rectified px ÷ (ppi / 25.4);
//! its homography takes them to capture pixels, where straight lines stay
//! straight — a grid line needs only its two ends.

use pagelifter_pages::Calibration;

/// Mat millimetres ↔ capture pixels (of the calibration's resolution).
pub struct MatMap {
    /// Rectified px → raw px, and back.
    m: [f64; 9],
    inv: [f64; 9],
    /// Rectified px per mm.
    px_per_mm: f64,
    /// Where 0 mm is, in the rectified frame (mm): the view's top-left
    /// corner on the mat, so the rulers start at 0.
    origin: [f64; 2],
    /// Capture size the calibration is for.
    pub width: f64,
    pub height: f64,
}

fn apply(m: &[f64; 9], p: [f64; 2]) -> [f64; 2] {
    let w = m[6] * p[0] + m[7] * p[1] + m[8];
    [
        (m[0] * p[0] + m[1] * p[1] + m[2]) / w,
        (m[3] * p[0] + m[4] * p[1] + m[5]) / w,
    ]
}

fn invert(m: &[f64; 9]) -> Option<[f64; 9]> {
    let [a, b, c, d, e, f, g, h, i] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-18 {
        return None;
    }
    Some(
        [
            e * i - f * h,
            c * h - b * i,
            b * f - c * e,
            f * g - d * i,
            a * i - c * g,
            c * d - a * f,
            d * h - e * g,
            b * g - a * h,
            a * e - b * d,
        ]
        .map(|v| v / det),
    )
}

impl MatMap {
    pub fn new(c: &Calibration) -> Option<MatMap> {
        let m = c.rectify.m;
        let mut map = MatMap {
            m,
            inv: invert(&m)?,
            px_per_mm: c.rectify.ppi as f64 / 25.4,
            origin: [0.0, 0.0],
            width: c.width as f64,
            height: c.height as f64,
        };
        map.origin = map.to_mm([0.0, 0.0]);
        Some(map)
    }

    /// Mat mm → capture px.
    pub fn to_px(&self, mm: [f64; 2]) -> [f64; 2] {
        let mm = [mm[0] + self.origin[0], mm[1] + self.origin[1]];
        apply(&self.m, [mm[0] * self.px_per_mm, mm[1] * self.px_per_mm])
    }

    /// Capture px → mat mm.
    pub fn to_mm(&self, px: [f64; 2]) -> [f64; 2] {
        let r = apply(&self.inv, px);
        [
            r[0] / self.px_per_mm - self.origin[0],
            r[1] / self.px_per_mm - self.origin[1],
        ]
    }

    /// The mm range the whole capture covers: (min, max).
    pub fn extent(&self) -> ([f64; 2], [f64; 2]) {
        let c = [
            self.to_mm([0.0, 0.0]),
            self.to_mm([self.width, 0.0]),
            self.to_mm([0.0, self.height]),
            self.to_mm([self.width, self.height]),
        ];
        let f = |i: usize, g: fn(f64, f64) -> f64, s: f64| c.iter().map(|p| p[i]).fold(s, g);
        (
            [f(0, f64::min, f64::MAX), f(1, f64::min, f64::MAX)],
            [f(0, f64::max, f64::MIN), f(1, f64::max, f64::MIN)],
        )
    }
}

/// Where line a→b crosses the horizontal y = `y` (as x), if it does.
pub fn cross_y(a: [f32; 2], b: [f32; 2], y: f32) -> Option<f32> {
    let dy = b[1] - a[1];
    if dy.abs() < 1e-6 {
        return None;
    }
    let t = (y - a[1]) / dy;
    (-0.01..=1.01)
        .contains(&t)
        .then(|| a[0] + t * (b[0] - a[0]))
}

/// Where line a→b crosses the vertical x = `x` (as y), if it does.
pub fn cross_x(a: [f32; 2], b: [f32; 2], x: f32) -> Option<f32> {
    cross_y([a[1], a[0]], [b[1], b[0]], x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mm_round_trip_and_true_lengths() {
        // A tilted camera: 10 px per mm, perspective along x.
        let ppi = 254.0;
        let c: Calibration = serde_json::from_value(serde_json::json!({
            "table_to_raw": [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            "rectify": {"m": [1.0, 0.02, 5.0, 0.0, 1.0, 3.0, 2e-5, 0.0, 1.0], "ppi": ppi},
            "px_per_mm": 10.0, "rms_px": 1.0, "max_px": 2.0, "shots": 1, "points": 400,
            "scale_change_x": -5.0, "scale_change_y": 0.0, "width": 4000, "height": 3000
        }))
        .unwrap();
        let m = MatMap::new(&c).unwrap();
        let p = [123.4, 56.7];
        let q = m.to_mm(m.to_px(p));
        assert!((q[0] - p[0]).abs() < 1e-9 && (q[1] - p[1]).abs() < 1e-9);
        let (lo, hi) = m.extent();
        assert!(
            lo[0] > -10.0 && lo[0] <= 0.0 && hi[0] > 300.0,
            "{lo:?} {hi:?}"
        );
        let o = m.to_mm([0.0, 0.0]);
        assert!(
            o[0].abs() < 1e-9 && o[1].abs() < 1e-9,
            "0 mm at the top-left"
        );
        assert_eq!(cross_y([0.0, 0.0], [10.0, 10.0], 5.0), Some(5.0));
        assert_eq!(cross_x([0.0, 0.0], [10.0, 20.0], 5.0), Some(10.0));
        assert_eq!(cross_y([0.0, 0.0], [10.0, 0.0], 5.0), None);
    }
}
