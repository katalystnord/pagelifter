//! PageLifter's AI models, run on the computer with ONNX Runtime.
//!
//! **AI flattening** ([`Dewarp`]): AADD (MIT, code and weights) refines a
//! page that PageLifter's own edge-based flattening has already made. The
//! classical flattening keeps the page's true size and outline; AADD then
//! straightens what is left of the curve *inside* the page (the text lines).
//!
//! How it is used — ⚑ measured 2026-12-05 on a real curved book (ScanMax,
//! High arm), straightness of OCR lines (ink centroids, 6 per line):
//! - The page is put on a dark border (4 % of its long side, like the mat),
//!   so AADD sees the page's edges. Fed edge-to-edge, it takes the *text
//!   block* for the document and stretches it over the margins.
//! - The grid is sampled out to the page's own size, so the true size made
//!   by the calibration is kept (the page corners land within ≈ 1 % of the
//!   page's corners).
//! - Result: max line tilt 1.35° → 0.91° and 1.01° → 0.89°, line bend
//!   5.2 → 3.8 % and 2.7 → 2.5 % of line height, OCR confidence equal or
//!   better. A wider border (8 %) helped less.

pub mod fingers;
pub mod orient;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use image::{Rgb, RgbImage};
use ort::session::Session;
use ort::value::Tensor;

/// The model's input size (W × H) and output grid (columns × rows).
const IN_W: u32 = 488;
const IN_H: u32 = 712;
const GRID_W: usize = 31;
const GRID_H: usize = 45;
/// The dark border around the page, as a share of its long side.
const BORDER: f32 = 0.04;
const MAT: Rgb<u8> = Rgb([25, 25, 25]);

/// Identifies the AI flattening in processing stamps (change when its
/// output changes).
pub const DEWARP_ID: &str = "aadd-full/border4";

pub struct Dewarp {
    _env: ort::environment::Environment,
    session: Session,
}

impl Dewarp {
    /// Where the model is: `PAGELIFTER_AI_MODELS`, next to the executable
    /// (installed), else the source tree.
    pub fn default_dir() -> PathBuf {
        if let Ok(d) = std::env::var("PAGELIFTER_AI_MODELS") {
            return d.into();
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(d) = exe.parent().map(|p| p.join("models/aadd"))
            && d.join("aadd_full.onnx").exists()
        {
            return d;
        }
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/aadd")
    }

    /// Loads `aadd_full.onnx` from `dir`.
    pub fn load(dir: &Path) -> Result<Self> {
        let env = pagelifter_ocr::environment()?;
        let p = dir.join("aadd_full.onnx");
        let session = pagelifter_ocr::session(&env, &p)?;
        Ok(Self { _env: env, session })
    }

    /// The model's backward grid for `img`: for each of 31 × 45 output
    /// points, where to sample `img`, in -1..1 (x, y).
    fn grid(&mut self, img: &RgbImage) -> Result<Vec<[f32; 2]>> {
        let small = image::imageops::resize(img, IN_W, IN_H, image::imageops::FilterType::Triangle);
        let n = (IN_W * IN_H) as usize;
        let mut t = vec![0f32; 3 * n];
        for (i, p) in small.pixels().enumerate() {
            for c in 0..3 {
                t[c * n + i] = p[c] as f32 / 255.0;
            }
        }
        let input = Tensor::from_array(([1usize, 3, IN_H as usize, IN_W as usize], t))?;
        let out = self.session.run(ort::inputs![input])?;
        let (shape, g) = out[0].try_extract_tensor::<f32>()?;
        anyhow::ensure!(
            shape.iter().map(|&d| d as usize).collect::<Vec<_>>() == [1, 2, GRID_H, GRID_W],
            "unexpected grid shape {shape:?}"
        );
        let m = GRID_W * GRID_H;
        Ok((0..m).map(|i| [g[i], g[m + i]]).collect())
    }

    /// The page, with the curve left inside it straightened; same size.
    pub fn refine(&mut self, page: &RgbImage) -> Result<RgbImage> {
        let (w, h) = page.dimensions();
        anyhow::ensure!(w >= 16 && h >= 16, "page too small");
        let b = (BORDER * w.max(h) as f32).round() as u32;
        let mut pad = RgbImage::from_pixel(w + 2 * b, h + 2 * b, MAT);
        image::imageops::replace(&mut pad, page, b as i64, b as i64);
        let g = self.grid(&pad).context("AI flattening")?;
        Ok(remap(&pad, &g, w, h))
    }
}

/// Samples `src` through the backward grid, out to `w` × `h`: the grid is
/// interpolated bilinearly with its corners on the output's corner pixels
/// (align_corners), then `src` bilinearly, edges repeated.
fn remap(src: &RgbImage, g: &[[f32; 2]], w: u32, h: u32) -> RgbImage {
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let raw = src.as_raw();
    let fx = (GRID_W - 1) as f32 / (w - 1).max(1) as f32;
    let fy = (GRID_H - 1) as f32 / (h - 1).max(1) as f32;
    let lerp =
        |a: [f32; 2], b: [f32; 2], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let mut out = vec![0u8; w as usize * h as usize * 3];
    for (y, row) in out.chunks_exact_mut(w as usize * 3).enumerate() {
        let gy = y as f32 * fy;
        let r0 = (gy as usize).min(GRID_H - 2);
        let ty = gy - r0 as f32;
        // This row of the grid, interpolated between two grid rows.
        let line: Vec<[f32; 2]> = (0..GRID_W)
            .map(|c| lerp(g[r0 * GRID_W + c], g[(r0 + 1) * GRID_W + c], ty))
            .collect();
        for (x, px) in row.chunks_exact_mut(3).enumerate() {
            let gx = x as f32 * fx;
            let c0 = (gx as usize).min(GRID_W - 2);
            let p = lerp(line[c0], line[c0 + 1], gx - c0 as f32);
            let sx = ((p[0] + 1.0) / 2.0 * (sw - 1) as f32).clamp(0.0, (sw - 1) as f32);
            let sy = ((p[1] + 1.0) / 2.0 * (sh - 1) as f32).clamp(0.0, (sh - 1) as f32);
            let (x0, y0) = (sx as usize, sy as usize);
            let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
            let (tx, ty) = (sx - x0 as f32, sy - y0 as f32);
            let at = |x: usize, y: usize, k: usize| raw[(y * sw + x) * 3 + k] as f32;
            for (k, v) in px.iter_mut().enumerate() {
                let top = at(x0, y0, k) + (at(x1, y0, k) - at(x0, y0, k)) * tx;
                let bot = at(x0, y1, k) + (at(x1, y1, k) - at(x0, y1, k)) * tx;
                *v = (top + (bot - top) * ty).round() as u8;
            }
        }
    }
    RgbImage::from_raw(w, h, out).expect("buffer size")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An identity grid maps the source's corners onto the output's.
    #[test]
    fn an_identity_grid_copies_the_image() {
        let g: Vec<[f32; 2]> = (0..GRID_H)
            .flat_map(|r| {
                (0..GRID_W).map(move |c| {
                    [
                        c as f32 / (GRID_W - 1) as f32 * 2.0 - 1.0,
                        r as f32 / (GRID_H - 1) as f32 * 2.0 - 1.0,
                    ]
                })
            })
            .collect();
        let src = RgbImage::from_fn(61, 89, |x, y| Rgb([(x * 4) as u8, (y * 2) as u8, 7]));
        let out = remap(&src, &g, 61, 89);
        for (a, b) in src.pixels().zip(out.pixels()) {
            for k in 0..3 {
                assert!((a[k] as i32 - b[k] as i32).abs() <= 1, "{a:?} vs {b:?}");
            }
        }
    }

    /// The real model on a synthetic page: the size is kept, and a page
    /// with straight lines stays (nearly) as it was.
    #[test]
    fn a_flat_page_stays_flat() {
        let mut page = RgbImage::from_pixel(600, 850, Rgb([235, 232, 225]));
        for k in 0..30 {
            let y = 80 + k * 23;
            for x in 70..530 {
                for t in 0..5 {
                    page.put_pixel(x, y + t, Rgb([30, 30, 30]));
                }
            }
        }
        let mut d = Dewarp::load(&Dewarp::default_dir()).expect("model");
        let out = d.refine(&page).unwrap();
        assert_eq!(out.dimensions(), page.dimensions());
        // Each text line's row of darkest ink stays within a few px.
        let dark =
            |img: &RgbImage, y: u32| (70..530).filter(|&x| img.get_pixel(x, y)[0] < 128).count();
        let mut moved = 0;
        for k in 0..30 {
            let y = 80 + k * 23 + 2;
            if dark(&out, y) < 300 {
                moved += 1;
            }
        }
        assert!(moved <= 3, "{moved} of 30 lines moved");
    }
}
