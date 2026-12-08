//! Page orientation: PP-LCNet_x1_0_doc_ori (Apache-2.0, `models/doc-ori`)
//! tells whether a page is upright, upside down or on its side.
//!
//! ⚑ Measured 2026-12-05 (research run): 16 of 16 right on magazine
//! pages, a cover and a raw spread at 0 / 90 / 180 / 270°, p ≈ 0.90–0.93,
//! ≈ 4 ms.

use std::path::{Path, PathBuf};

use anyhow::Result;
use image::RgbImage;
use ort::session::Session;
use ort::value::Tensor;

pub struct Orientation {
    _env: ort::environment::Environment,
    session: Session,
}

/// How far the page must be turned, counter-clockwise, to be upright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub degrees: u32,
    pub confidence: f32,
}

impl Orientation {
    pub fn default_dir() -> PathBuf {
        if let Ok(d) = std::env::var("PAGELIFTER_ORI_MODELS") {
            return d.into();
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(d) = exe.parent().map(|p| p.join("models/doc-ori"))
            && d.join("doc-ori.onnx").exists()
        {
            return d;
        }
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/doc-ori")
    }

    pub fn load(dir: &Path) -> Result<Self> {
        let env = pagelifter_ocr::environment()?;
        let p = dir.join("doc-ori.onnx");
        let session = pagelifter_ocr::session(&env, &p)?;
        Ok(Self { _env: env, session })
    }

    /// PaddleX's preprocessing: short side to 256, centre 224 × 224,
    /// ImageNet mean / spread.
    pub fn classify(&mut self, img: &RgbImage) -> Result<Turn> {
        let (w, h) = img.dimensions();
        let s = 256.0 / w.min(h) as f32;
        let (rw, rh) = (
            ((w as f32 * s).round() as u32).max(224),
            ((h as f32 * s).round() as u32).max(224),
        );
        let r = image::imageops::resize(img, rw, rh, image::imageops::FilterType::Triangle);
        let (x0, y0) = ((rw - 224) / 2, (rh - 224) / 2);
        const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
        const SD: [f32; 3] = [0.229, 0.224, 0.225];
        let n = 224 * 224;
        let mut t = vec![0f32; 3 * n];
        for y in 0..224 {
            for x in 0..224 {
                let p = r.get_pixel(x0 + x, y0 + y);
                for c in 0..3 {
                    t[c * n + (y * 224 + x) as usize] = (p[c] as f32 / 255.0 - MEAN[c]) / SD[c];
                }
            }
        }
        let input = Tensor::from_array(([1usize, 3, 224, 224], t))?;
        let out = self.session.run(ort::inputs![input])?;
        let (_, p) = out[0].try_extract_tensor::<f32>()?;
        let (k, &best) = p
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .ok_or_else(|| anyhow::anyhow!("no orientation"))?;
        Ok(Turn {
            degrees: [0, 90, 180, 270][k.min(3)],
            confidence: best,
        })
    }
}

/// Turns `img` counter-clockwise by `degrees` (0, 90, 180, 270).
pub fn turn(img: &RgbImage, degrees: u32) -> RgbImage {
    match degrees {
        90 => image::imageops::rotate270(img),
        180 => image::imageops::rotate180(img),
        270 => image::imageops::rotate90(img),
        _ => img.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text page (rendered Swedish fixture), and the same page upside
    /// down and on its sides: each is told, and turning it back makes it
    /// upright.
    #[test]
    fn upside_down_and_sideways_pages_are_told() {
        let page = image::open(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../pagelifter-ocr/tests/fixtures/swedish.png"),
        )
        .unwrap()
        .to_rgb8();
        let mut o = Orientation::load(&Orientation::default_dir()).unwrap();
        assert_eq!(o.classify(&page).unwrap().degrees, 0);
        for d in [90, 180, 270] {
            // Content turned clockwise by d needs d counter-clockwise back.
            let shown = turn(&page, 360 - d);
            let t = o.classify(&shown).unwrap();
            assert_eq!(t.degrees, d, "{t:?}");
            assert_eq!(o.classify(&turn(&shown, t.degrees)).unwrap().degrees, 0);
        }
    }
}
