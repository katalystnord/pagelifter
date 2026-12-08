//! The empty mat and the taught holders, kept in the config folder.
//!
//! - `mats/<calibration id>.png`: the empty mat at detection size, one per
//!   calibration (the arm height changes what the camera sees of it).
//! - `holders.json`: the taught holders (finger cots, weights, clips) —
//!   their colours and size, the same at every height.

use std::path::{Path, PathBuf};

use image::RgbImage;
use pagelifter_pages::Holder;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredHolder {
    pub name: String,
    pub created: chrono::DateTime<chrono::Local>,
    pub holder: Holder,
}

impl StoredHolder {
    /// The first colour as RGB, for a swatch.
    pub fn swatch(&self) -> [u8; 3] {
        let Some(&([y, cb, cr], _)) = self.holder.colours.first() else {
            return [128; 3];
        };
        let (cb, cr) = (cb - 128.0, cr - 128.0);
        let c = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        [
            c(y + 1.402 * cr),
            c(y - 0.344_136 * cb - 0.714_136 * cr),
            c(y + 1.772 * cb),
        ]
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HolderStore {
    pub list: Vec<StoredHolder>,
}

impl HolderStore {
    pub fn path(dir: &Path) -> PathBuf {
        dir.join("holders.json")
    }

    pub fn load(dir: &Path) -> HolderStore {
        std::fs::read(Self::path(dir))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> anyhow::Result<()> {
        std::fs::create_dir_all(dir)?;
        Ok(crate::settings::write_atomic(
            &Self::path(dir),
            &serde_json::to_vec_pretty(self)?,
        )?)
    }

    pub fn holders(&self) -> Vec<Holder> {
        self.list.iter().map(|h| h.holder.clone()).collect()
    }

    /// Identifies the taught holders in processing stamps ("" for none).
    pub fn key(&self) -> String {
        if self.list.is_empty() {
            return String::new();
        }
        let s = serde_json::to_string(&self.holders()).unwrap_or_default();
        let h = s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
        });
        format!("{}-{h:016x}", self.list.len())
    }

    pub fn next_name(&self) -> String {
        let n = (1..)
            .find(|n| !self.list.iter().any(|h| h.name == format!("Holder {n}")))
            .unwrap();
        format!("Holder {n}")
    }
}

/// Where the empty mat for a calibration (its id, or "none") is kept.
pub fn mat_path(dir: &Path, calibration: &str) -> PathBuf {
    let safe: String = calibration
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    dir.join("mats").join(format!("{safe}.png"))
}

pub fn load_mat(path: &Path) -> Option<RgbImage> {
    image::open(path).ok().map(|i| i.to_rgb8())
}

/// What a mat shot is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatStep {
    EmptyMat,
    Holders,
}

pub enum MatResult {
    Mat,
    Holders(Vec<Holder>),
}

/// Works on a mat shot (on a thread): saves the empty mat, or teaches the
/// holders against it.
pub fn work(
    step: MatStep,
    jpeg: &[u8],
    mat_file: &Path,
    px_per_mm_det: f32,
) -> anyhow::Result<MatResult> {
    let img = image::load_from_memory(jpeg)?.to_rgb8();
    let small = pagelifter_pages::detection_size(&img);
    match step {
        MatStep::EmptyMat => {
            if let Some(d) = mat_file.parent() {
                std::fs::create_dir_all(d)?;
            }
            small.save(mat_file)?;
            Ok(MatResult::Mat)
        }
        MatStep::Holders => {
            let mat =
                load_mat(mat_file).ok_or_else(|| anyhow::anyhow!("measure the empty mat first"))?;
            Ok(MatResult::Holders(pagelifter_pages::teach(
                &small,
                &mat,
                px_per_mm_det,
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holders_are_kept() {
        let t = tempfile::tempdir().unwrap();
        let mut s = HolderStore::default();
        assert_eq!(s.key(), "");
        s.list.push(StoredHolder {
            name: s.next_name(),
            created: chrono::Local::now(),
            holder: Holder {
                colours: vec![([170.0, 60.0, 150.0], [5.0, 3.0, 3.0])],
                area_mm2: 500.0,
                length_mm: 0.0,
            },
        });
        s.save(t.path()).unwrap();
        let l = HolderStore::load(t.path());
        assert_eq!(l.list, s.list);
        assert_eq!(l.next_name(), "Holder 2");
        assert!(l.key().starts_with("1-"));
        let [r, g, b] = l.list[0].swatch();
        assert!(r > 150 && g > 150 && b < 100, "yellow: {r} {g} {b}");
    }
}
