//! Finger removal with AI: the striped finger cots are found by their
//! stripes, SAM 2.1 tiny (Apache-2.0) outlines each cot and the hand
//! behind it, and MI-GAN (MIT) paints over what they covered on the page
//! from what is around it. Models in `models/fingers` (see its NOTICE).
//!
//! ⚑ Measured 2026-12-05 on 11 captures (8 book spreads, 3 magazine; two
//! cots each, hands from all sides), against the colour-based finger
//! finding in pagelifter-pages:
//! - cots found by their stripes: 22 of 22, no false finds (the book's
//!   yellow cloth cover is the same yellow but has no stripes: stripe
//!   score 0.37–0.45 against 0.55–1.16 for the cots; the cut is 0.5);
//! - the colour-based finding took the magazine's red heather photo for a
//!   hand and painted half of it out; with these masks the photo is whole;
//! - paper-colour painting left flat patches (and painted the page-stack
//!   edge over); MI-GAN continues text margins, the page-stack lines and
//!   the photo's grass;
//! - the masks of the hand matter for the outline: without them a hand
//!   over the page's corner bent the outline (spreads 0007, 0010).
//! - ≈ 7 s a spread on the CPU (cots 1 s, SAM encoder 2.5–3.5 s, prompts
//!   0.5 s, MI-GAN 3 s); the PyTorch SAM gave the same masks (IoU 0.998).
//!
//! The cots are what makes this reliable: bare fingers are left to the
//! colour-based finding ([`Fingers::remove`] returns None without cots).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use image::{GrayImage, Luma, RgbImage};
use ort::session::Session;
use ort::value::Tensor;

/// Identifies the finger removal in processing stamps (change when its
/// output changes).
pub const FINGERS_ID: &str = "cots-sam2.1t-migan/4";

/// [`FINGERS_ID`] when LaMa fills (see [`Fingers::load`]).
pub const FINGERS_LAMA_ID: &str = "cots-sam2.1t-lama/3";

/// The optional, better fill model (big-lama, Apache-2.0; 208 MB, so not in
/// the repository): used instead of MI-GAN when this file is in the
/// models folder.
pub const LAMA_FILE: &str = "lama.onnx";

/// Where LaMa is published (Apache-2.0; see models/fingers/NOTICE): the
/// revision tested, and its file's SHA-256.
pub const LAMA_URL: &str = "https://huggingface.co/Carve/LaMa-ONNX/resolve/\
c3c0c9e468934d62e79c329e35d82dd09ff8c444/lama_fp32.onnx";
pub const LAMA_SHA256: &str = "1faef5301d78db7dda502fe59966957ec4b79dd64e16f03ed96913c7a4eb68d6";
/// Its size, for the download's progress (bytes).
pub const LAMA_BYTES: u64 = 208_044_816;

/// Where a downloaded LaMa goes: the user's data folder (the program's own
/// folder may not be writable).
pub fn lama_download_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "PageLifter")
        .map(|d| d.data_dir().join("models").join(LAMA_FILE))
}

/// LaMa, when present: in the models folder `dir`, else downloaded.
pub fn lama_path(dir: &Path) -> Option<PathBuf> {
    let here = dir.join(LAMA_FILE);
    if here.exists() {
        return Some(here);
    }
    lama_download_path().filter(|p| p.exists())
}

/// LaMa's fixed input size.
const LAMA_IN: u32 = 512;

/// The finger removal's id for the models in `dir` (LaMa or MI-GAN).
pub fn fingers_id(dir: &Path) -> &'static str {
    // Asked for every page on every frame: look on disk at most once a
    // second.
    static SEEN: std::sync::Mutex<Option<(PathBuf, std::time::Instant, bool)>> =
        std::sync::Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let lama = match &*seen {
        Some((d, t, has)) if d == dir && t.elapsed().as_secs_f32() < 1.0 => *has,
        _ => {
            let has = lama_path(dir).is_some();
            *seen = Some((dir.to_path_buf(), std::time::Instant::now(), has));
            has
        }
    };
    if lama { FINGERS_LAMA_ID } else { FINGERS_ID }
}

/// The mask's scale: a quarter of the capture.
const S: u32 = 4;
const SAM_IN: u32 = 1024;
const SAM_LOW: usize = 256;
/// SAM's own score for a book to be believed (right ones on real shots:
/// 0.87 to 0.98).
const BOOK_SURE: f32 = 0.7;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

/// A striped cot found on the capture (capture pixels).
#[derive(Clone, Debug, PartialEq)]
pub struct Cot {
    /// x0, y0, x1, y1 around the cot's body.
    pub bbox: [f32; 4],
    /// The middle of its stripes.
    pub point: [f32; 2],
    /// How striped (yellow/black changes per pixel, ≥ 0.5).
    pub score: f32,
}

/// What [`Fingers::remove`] made.
pub struct Removed {
    /// White where the cots and hands were, a quarter of the capture's size.
    pub mask: GrayImage,
    /// The capture with them painted out where they lay over the book.
    pub image: RgbImage,
    pub cots: Vec<Cot>,
}

pub struct Fingers {
    _env: ort::environment::Environment,
    enc: Session,
    dec: Session,
    migan: Session,
    /// LaMa, when its file is there: fills instead of MI-GAN.
    lama: Option<Session>,
}

impl Fingers {
    /// Where the models are: `PAGELIFTER_AI_MODELS/fingers`, next to the
    /// executable (installed), else the source tree.
    pub fn default_dir() -> PathBuf {
        if let Ok(d) = std::env::var("PAGELIFTER_AI_MODELS") {
            return Path::new(&d).join("fingers");
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(d) = exe.parent().map(|p| p.join("models/fingers"))
            && d.join("sam_encoder.onnx").exists()
        {
            return d;
        }
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/fingers")
    }

    pub fn load(dir: &Path) -> Result<Self> {
        let env = pagelifter_ocr::environment()?;
        let open = |f: &str| -> Result<Session> {
            let p = dir.join(f);
            pagelifter_ocr::session(&env, &p)
        };
        Ok(Self {
            enc: open("sam_encoder.onnx")?,
            dec: open("sam_decoder.onnx")?,
            migan: open("migan.onnx")?,
            lama: match lama_path(dir) {
                Some(p) => Some(pagelifter_ocr::session(&env, &p)?),
                None => None,
            },
            _env: env,
        })
    }

    /// Where the book (or sheet, or cover) in the middle of the capture is:
    /// white on a mask of the capture, at a quarter of its size. None when
    /// nothing there has the shape of one.
    ///
    /// ⚑ 2026-12-29: 11 of 11 real shots on two wooden tables, 6 of them
    /// with the lamp's reflection running into the page, right with the
    /// four points round the middle; one point alone often gave one page.
    pub fn find_book(&mut self, img: &RgbImage) -> Result<Option<GrayImage>> {
        let (w, h) = img.dimensions();
        let emb = self.encode(img)?;
        let at = |x: f32, y: f32| [w as f32 * x, h as f32 * y];
        let round = [at(0.35, 0.5), at(0.65, 0.5), at(0.5, 0.35), at(0.5, 0.65)];
        // One point for a sheet too small for the four.
        for points in [&round[..], &[at(0.5, 0.5)]] {
            let ones = vec![1; points.len()];
            let props = self.scored(&emb, w, h, points, &ones, None)?;
            let sure = props.iter().filter(|(score, _)| *score > BOOK_SURE);
            if let Some(m) = sure.filter_map(|(_, m)| one_piece(m)).next() {
                let m: Vec<f32> = m.iter().map(|&v| if v { 1.0 } else { -1.0 }).collect();
                let (mw, mh) = (w / S, h / S);
                let m = upscale(&m, mw as usize, mh as usize);
                return Ok(Some(GrayImage::from_fn(mw, mh, |x, y| {
                    Luma([m[(y * mw + x) as usize] as u8 * 255])
                })));
            }
        }
        Ok(None)
    }

    /// Finds the cots and the hands wearing them and paints them out over
    /// the book. None when there are no striped cots on the capture.
    pub fn remove(&mut self, img: &RgbImage) -> Result<Option<Removed>> {
        let cots = find_cots(img);
        if cots.is_empty() {
            return Ok(None);
        }
        self.remove_cots(img, cots).map(Some)
    }

    /// [`Fingers::remove`] with the cots already found ([`find_cots`];
    /// finding them needs no model).
    pub fn remove_cots(&mut self, img: &RgbImage, cots: Vec<Cot>) -> Result<Removed> {
        let t = std::time::Instant::now();
        let mask = self.mask(img, &cots).context("finger outlines")?;
        let t_mask = t.elapsed().as_secs_f32();
        let image = self.inpaint(img, &mask).context("painting out")?;
        if std::env::var_os("PAGELIFTER_TIMING").is_some() {
            eprintln!(
                "    outlines {t_mask:.2} s, filling {:.2} s",
                t.elapsed().as_secs_f32() - t_mask
            );
        }
        Ok(Removed { mask, image, cots })
    }

    /// The cots and the hands behind them, at a quarter of the capture.
    fn mask(&mut self, img: &RgbImage, cots: &[Cot]) -> Result<GrayImage> {
        let (w, h) = img.dimensions();
        let (mw, mh) = ((w / S) as usize, (h / S) as usize);
        let t = std::time::Instant::now();
        let emb = self.encode(img)?;
        if std::env::var_os("PAGELIFTER_TIMING").is_some() {
            eprintln!("    SAM encoder {:.2} s", t.elapsed().as_secs_f32());
        }
        // The book's middle: the hand is on the far side of the cot.
        let centre = bright_centre(img);
        let mut out = vec![false; mw * mh];
        let q = |p: [f32; 2]| -> usize {
            let x = ((p[0] / S as f32) as isize).clamp(0, mw as isize - 1) as usize;
            let y = ((p[1] / S as f32) as isize).clamp(0, mh as isize - 1) as usize;
            y * mw + x
        };
        for c in cots {
            let [x0, y0, x1, y1] = c.bbox;
            let (dx, dy) = ((x1 - x0) * 0.35, (y1 - y0) * 0.35);
            let bb = [x0 - dx, y0 - dy, x1 + dx, y1 + dy];
            let barea = (bb[2] - bb[0]) * (bb[3] - bb[1]) / (S * S) as f32;
            // The cot: its box and the middle of its stripes.
            let props = self.decode(&emb, w, h, &[c.point], &[1], Some(bb))?;
            let Some(cot) = props.into_iter().find_map(|m| {
                let m = upscale(&m, mw, mh);
                let a = m.iter().filter(|&&v| v).count() as f32;
                (a > 0.0 && a < 0.9 * barea).then_some(m)
            }) else {
                continue;
            };
            // Only its piece under the point (or its largest).
            let (lab, sizes) = components(&cot, mw, mh);
            let k = match lab[q(c.point)] {
                0 => (1..sizes.len()).max_by_key(|&i| sizes[i]).unwrap_or(0) as u32,
                k => k,
            };
            let cot: Vec<bool> = lab.iter().map(|&l| l == k && k != 0).collect();
            // Its axis, from its shape; the hand is beyond its base.
            let Some((ax, len)) = axis(&cot, mw) else {
                continue;
            };
            let p = c.point;
            let ax = if (centre[0] - p[0]) * ax[0] + (centre[1] - p[1]) * ax[1] > 0.0 {
                [-ax[0], -ax[1]]
            } else {
                ax
            };
            let hand_pt = [p[0] + ax[0] * len * 1.1, p[1] + ax[1] * len * 1.1];
            let page_pt = [p[0] - ax[0] * len, p[1] - ax[1] * len];
            let props = self.decode(&emb, w, h, &[p, hand_pt, page_pt], &[1, 1, 0], None)?;
            let limit = 25.0 * (x1 - x0) * (y1 - y0) / (S * S) as f32;
            let hand = props.into_iter().find_map(|m| {
                let m = upscale(&m, mw, mh);
                let a = m.iter().filter(|&&v| v).count() as f32;
                (m[q(p)] && !m[q(page_pt)] && a < limit).then_some(m)
            });
            // The cot and the hand pieces touching it.
            let both: Vec<bool> = match &hand {
                Some(hm) => cot.iter().zip(hm).map(|(&a, &b)| a | b).collect(),
                None => cot.clone(),
            };
            let (lab, sizes) = components(&both, mw, mh);
            let mut keep = vec![false; sizes.len()];
            for (i, &c) in cot.iter().enumerate() {
                if c {
                    keep[lab[i] as usize] = true;
                }
            }
            for (o, &l) in out.iter_mut().zip(&lab) {
                *o |= l != 0 && keep[l as usize];
            }
        }
        let sam = out.clone();
        let out = with_glow(img, &out, mw, mh);
        // PAGELIFTER_DEBUG_FINGERS=file.png: SAM's mask grey, the glow
        // added white.
        if let Some(f) = std::env::var_os("PAGELIFTER_DEBUG_FINGERS") {
            let _ = GrayImage::from_fn(mw as u32, mh as u32, |x, y| {
                let i = y as usize * mw + x as usize;
                Luma([if sam[i] {
                    128
                } else if out[i] {
                    255
                } else {
                    0
                }])
            })
            .save(f);
        }
        Ok(GrayImage::from_fn(mw as u32, mh as u32, |x, y| {
            Luma([if out[y as usize * mw + x as usize] {
                255
            } else {
                0
            }])
        }))
    }

    /// SAM's image embeddings (three levels), each with its shape.
    fn encode(&mut self, img: &RgbImage) -> Result<Vec<(Vec<i64>, Vec<f32>)>> {
        let small =
            image::imageops::resize(img, SAM_IN, SAM_IN, image::imageops::FilterType::Triangle);
        let n = (SAM_IN * SAM_IN) as usize;
        let mut t = vec![0f32; 3 * n];
        for (i, p) in small.pixels().enumerate() {
            for c in 0..3 {
                t[c * n + i] = (p[c] as f32 / 255.0 - MEAN[c]) / STD[c];
            }
        }
        let input = Tensor::from_array(([1usize, 3, SAM_IN as usize, SAM_IN as usize], t))?;
        let out = self.enc.run(ort::inputs!["pixel_values" => input])?;
        (0..3)
            .map(|k| {
                let (shape, v) = out[k].try_extract_tensor::<f32>()?;
                Ok((shape.iter().copied().collect(), v.to_vec()))
            })
            .collect()
    }

    /// SAM's three proposals for the prompt, best first: logits on its
    /// 256 × 256 grid over the whole capture.
    fn decode(
        &mut self,
        emb: &[(Vec<i64>, Vec<f32>)],
        w: u32,
        h: u32,
        points: &[[f32; 2]],
        labels: &[i64],
        bbox: Option<[f32; 4]>,
    ) -> Result<Vec<Vec<f32>>> {
        let v = self.scored(emb, w, h, points, labels, bbox)?;
        Ok(v.into_iter().map(|(_, m)| m).collect())
    }

    /// [`Fingers::decode`], each with how good SAM thinks it is (0 to 1).
    fn scored(
        &mut self,
        emb: &[(Vec<i64>, Vec<f32>)],
        w: u32,
        h: u32,
        points: &[[f32; 2]],
        labels: &[i64],
        bbox: Option<[f32; 4]>,
    ) -> Result<Vec<(f32, Vec<f32>)>> {
        let (sx, sy) = (SAM_IN as f32 / w as f32, SAM_IN as f32 / h as f32);
        let pts: Vec<f32> = points.iter().flat_map(|p| [p[0] * sx, p[1] * sy]).collect();
        let boxes: Vec<f32> = bbox
            .map(|b| vec![b[0] * sx, b[1] * sy, b[2] * sx, b[3] * sy])
            .unwrap_or_default();
        let nb = boxes.len() / 4;
        let e = |k: usize| -> Result<Tensor<f32>> {
            let (s, v) = &emb[k];
            Ok(Tensor::from_array((
                s.iter().map(|&d| d as usize).collect::<Vec<_>>(),
                v.clone(),
            ))?)
        };
        let out = self.dec.run(ort::inputs![
            "input_points" => Tensor::from_array(([1usize, 1, points.len(), 2], pts))?,
            "input_labels" => Tensor::from_array(([1usize, 1, labels.len()], labels.to_vec()))?,
            "input_boxes" => Tensor::from_array(([1usize, nb, 4], boxes))?,
            "image_embeddings.0" => e(0)?,
            "image_embeddings.1" => e(1)?,
            "image_embeddings.2" => e(2)?,
        ])?;
        let (_, iou) = out["iou_scores"].try_extract_tensor::<f32>()?;
        let (shape, m) = out["pred_masks"].try_extract_tensor::<f32>()?;
        let side = SAM_LOW * SAM_LOW;
        anyhow::ensure!(
            shape.len() == 5 && shape[3] as usize == SAM_LOW && shape[4] as usize == SAM_LOW,
            "unexpected mask shape {shape:?}"
        );
        let n = shape[2] as usize;
        let mut order: Vec<usize> = (0..n.min(iou.len())).collect();
        order.sort_by(|&a, &b| iou[b].total_cmp(&iou[a]));
        Ok(order
            .into_iter()
            .map(|k| (iou[k], m[k * side..(k + 1) * side].to_vec()))
            .collect())
    }

    /// The capture with the masked parts filled by MI-GAN, a window around
    /// each piece (≈ 2.2 times its size, so it sees the page around it).
    fn inpaint(&mut self, img: &RgbImage, mask: &GrayImage) -> Result<RgbImage> {
        let (w, h) = img.dimensions();
        let (mw, mh) = (mask.width() as usize, mask.height() as usize);
        // A little over the hand's blurred rim and shadow (32 capture px).
        let m: Vec<bool> = mask.pixels().map(|p| p[0] > 127).collect();
        let m = dilate(&m, mw, mh, 8);
        let (lab, sizes) = components(&m, mw, mh);
        let mut out = img.clone();
        // Each piece's box, in one pass.
        let mut boxes = vec![(usize::MAX, usize::MAX, 0usize, 0usize); sizes.len()];
        for (i, &l) in lab.iter().enumerate() {
            if l != 0 {
                let (x, y) = (i % mw, i / mw);
                let b = &mut boxes[l as usize];
                *b = (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1));
            }
        }
        // Largest first: a small piece inside a larger one's window is
        // filled with it (each LaMa pass costs 2–3.5 s whatever the hole's
        // size; 2026-12-08, 0020: a 403 px window of its own).
        let mut order: Vec<u32> = (1..sizes.len() as u32).collect();
        order.sort_by_key(|&id| std::cmp::Reverse(sizes[id as usize]));
        let mut done = vec![false; sizes.len()];
        for id in order {
            if done[id as usize] {
                continue;
            }
            let (bx0, by0, bx1, by1) = boxes[id as usize];
            let s = S as usize;
            let (x0, y0, x1, y1) = (bx0 * s, by0 * s, bx1 * s, by1 * s);
            // LaMa sees the window at 512 px: less round the hole keeps
            // more of its detail (measured on 0018, 0019, 0021).
            let room = if self.lama.is_some() { 1.4 } else { 2.2 };
            let side = ((x1 - x0).max(y1 - y0) as f32 * room) as usize;
            let (cx, cy) = ((x0 + x1) / 2, (y0 + y1) / 2);
            let wx0 = cx.saturating_sub(side / 2);
            let wy0 = cy.saturating_sub(side / 2);
            let wx1 = (wx0 + side).min(w as usize);
            let wy1 = (wy0 + side).min(h as usize);
            let (ww, wh) = (wx1 - wx0, wy1 - wy0);
            if ww < 8 || wh < 8 {
                continue;
            }
            if let Some(lama) = self.lama.as_mut() {
                // This piece, and every other wholly inside its window.
                let mut fill = vec![false; sizes.len()];
                for (k, b) in boxes.iter().enumerate().skip(1) {
                    let inside =
                        b.0 * s >= wx0 && b.1 * s >= wy0 && b.2 * s <= wx1 && b.3 * s <= wy1;
                    if k == id as usize || (inside && !done[k]) {
                        fill[k] = true;
                        done[k] = true;
                    }
                }
                let hole = |gx: usize, gy: usize| {
                    let (qx, qy) = (gx / s, gy / s);
                    qx < mw && qy < mh && fill[lab[qy * mw + qx] as usize]
                };
                let win =
                    image::imageops::crop_imm(&out, wx0 as u32, wy0 as u32, ww as u32, wh as u32)
                        .to_image();
                let tw = std::time::Instant::now();
                let filled = lama_fill(lama, &win, |x, y| hole(wx0 + x, wy0 + y))?;
                if std::env::var_os("PAGELIFTER_TIMING").is_some() {
                    eprintln!(
                        "      LaMa window {ww}×{wh}: {:.2} s",
                        tw.elapsed().as_secs_f32()
                    );
                }
                for y in 0..wh {
                    for x in 0..ww {
                        if hole(wx0 + x, wy0 + y) {
                            out.put_pixel(
                                (wx0 + x) as u32,
                                (wy0 + y) as u32,
                                *filled.get_pixel(x as u32, y as u32),
                            );
                        }
                    }
                }
                continue;
            }
            let n = ww * wh;
            let mut im = vec![0u8; 3 * n];
            let mut mk = vec![255u8; n];
            for y in 0..wh {
                for x in 0..ww {
                    let (gx, gy) = (wx0 + x, wy0 + y);
                    let p = out.get_pixel(gx as u32, gy as u32);
                    for c in 0..3 {
                        im[c * n + y * ww + x] = p[c];
                    }
                    let (qx, qy) = (gx / s, gy / s);
                    if qx < mw && qy < mh && lab[qy * mw + qx] == id {
                        mk[y * ww + x] = 0; // to fill
                    }
                }
            }
            let res = self.migan.run(ort::inputs![
                "image" => Tensor::from_array(([1usize, 3, wh, ww], im))?,
                "mask" => Tensor::from_array(([1usize, 1, wh, ww], mk))?,
            ])?;
            let (shape, r) = res["result"].try_extract_tensor::<u8>()?;
            anyhow::ensure!(
                shape.len() == 4 && shape[2] as usize == wh && shape[3] as usize == ww,
                "unexpected inpainting shape {shape:?}"
            );
            for y in 0..wh {
                for x in 0..ww {
                    let i = y * ww + x;
                    out.put_pixel(
                        (wx0 + x) as u32,
                        (wy0 + y) as u32,
                        image::Rgb([r[i], r[n + i], r[2 * n + i]]),
                    );
                }
            }
        }
        Ok(out)
    }
}

/// Fills the holes of `win` (where `hole(x, y)`) with LaMa: the window is
/// seen at 512 × 512 and the fill brought back to its size.
fn lama_fill(
    lama: &mut Session,
    win: &RgbImage,
    hole: impl Fn(usize, usize) -> bool,
) -> Result<RgbImage> {
    let (ww, wh) = win.dimensions();
    let k = LAMA_IN as usize;
    let small = image::imageops::resize(
        win,
        LAMA_IN,
        LAMA_IN,
        image::imageops::FilterType::CatmullRom,
    );
    let n = k * k;
    let mut im = vec![0f32; 3 * n];
    for (i, p) in small.pixels().enumerate() {
        for c in 0..3 {
            im[c * n + i] = p[c] as f32 / 255.0;
        }
    }
    // A 512 pixel is to fill when any of the window under it is.
    let mut mk = vec![0f32; n];
    let (fx, fy) = (ww as f32 / LAMA_IN as f32, wh as f32 / LAMA_IN as f32);
    for y in 0..wh as usize {
        for x in 0..ww as usize {
            if hole(x, y) {
                let (sx, sy) = (
                    ((x as f32 / fx) as usize).min(k - 1),
                    ((y as f32 / fy) as usize).min(k - 1),
                );
                mk[sy * k + sx] = 1.0;
            }
        }
    }
    let res = lama.run(ort::inputs![
        "image" => Tensor::from_array(([1usize, 3, k, k], im))?,
        "mask" => Tensor::from_array(([1usize, 1, k, k], mk))?,
    ])?;
    let (shape, r) = res["output"].try_extract_tensor::<f32>()?;
    anyhow::ensure!(
        shape.len() == 4 && shape[2] as usize == k && shape[3] as usize == k,
        "unexpected LaMa shape {shape:?}"
    );
    let px = |v: f32| v.clamp(0.0, 255.0).round() as u8;
    let out = RgbImage::from_fn(LAMA_IN, LAMA_IN, |x, y| {
        let i = (y * LAMA_IN + x) as usize;
        image::Rgb([px(r[i]), px(r[n + i]), px(r[2 * n + i])])
    });
    Ok(image::imageops::resize(
        &out,
        ww,
        wh,
        image::imageops::FilterType::CatmullRom,
    ))
}

/// The mask grown into the orange light the cot throws on the page beside
/// it (2026-12-06: left outside the mask, it was smeared into the fill and
/// came out as a brown blot once the paper was made white). Orange, not
/// the cot's or a cover's yellow; connected to the mask; at most
/// [`GLOW_REACH`] mask pixels from it. Strong orange counts anywhere; the
/// faint outer glow (saturation 30–60, like cream paper) only where it is
/// 6 % redder than the paper round the cots (2026-12-06, 0018/0019/0021:
/// it was left as an orange cast beside the fill).
fn with_glow(img: &RgbImage, mask: &[bool], mw: usize, mh: usize) -> Vec<bool> {
    let small = image::imageops::resize(
        img,
        mw as u32,
        mh as u32,
        image::imageops::FilterType::Triangle,
    );
    let rb = |i: usize| {
        let p = small.get_pixel((i % mw) as u32, (i / mw) as u32).0;
        p[0] as f32 / (p[2] as f32).max(1.0)
    };
    // The paper's own colour, round the cots and out of their light (50 to
    // 100 mask px away): the faint outer glow is only orange against it.
    let near = distances(mask, mw, mh, 100);
    let mut paper: Vec<f32> = (0..mw * mh)
        .filter(|&i| (51..=100).contains(&near[i]))
        .filter(|&i| {
            let (_, sat, val) = hsv(small.get_pixel((i % mw) as u32, (i / mw) as u32).0);
            sat < 90 && val > 120
        })
        .map(rb)
        .collect();
    let paper_rb = (paper.len() >= 200).then(|| {
        paper.sort_by(f32::total_cmp);
        paper[paper.len() / 2]
    });
    let glow = |i: usize| {
        let (hue, sat, val) = hsv(small.get_pixel((i % mw) as u32, (i / mw) as u32).0);
        let warmer = paper_rb.is_some_and(|r| rb(i) / r > 1.06);
        (4..=32).contains(&hue) && val > 50 && (sat > 60 || warmer)
    };
    // Orange patches within reach. A patch next to the mask counts unless
    // it is faint and textured like print; one further out (the light the
    // cot throws through itself lands up to 100 capture px beyond it, past
    // white paper: 0019) only when smooth, as light is and print is not.
    // Measured texture (mean |v − its 3×3 mean|): glow 1–5, print 8–50.
    let val: Vec<f32> = small.pixels().map(|p| hsv(p.0).2 as f32).collect();
    let tex = |i: usize| {
        let (x, y) = (i % mw, i / mw);
        let (x0, x1, y0, y1) = (
            x.saturating_sub(1),
            (x + 1).min(mw - 1),
            y.saturating_sub(1),
            (y + 1).min(mh - 1),
        );
        let mut sum = 0.0;
        let mut n = 0.0;
        for yy in y0..=y1 {
            for xx in x0..=x1 {
                sum += val[yy * mw + xx];
                n += 1.0;
            }
        }
        (val[i] - sum / n).abs()
    };
    let near = distances(mask, mw, mh, GLOW_REACH);
    let cand: Vec<bool> = (0..mw * mh)
        .map(|i| near[i] > 0 && near[i] <= GLOW_REACH && glow(i))
        .collect();
    let mut out = mask.to_vec();
    let mut seen = vec![false; mw * mh];
    for start in 0..mw * mh {
        if !cand[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut patch = vec![start];
        let mut k = 0;
        while k < patch.len() {
            let i = patch[k];
            k += 1;
            let (x, y) = (i % mw, i / mw);
            let nb = [
                (x > 0).then(|| i - 1),
                (x + 1 < mw).then(|| i + 1),
                (y > 0).then(|| i - mw),
                (y + 1 < mh).then(|| i + mw),
            ];
            for j in nb.into_iter().flatten() {
                if cand[j] && !seen[j] {
                    seen[j] = true;
                    patch.push(j);
                }
            }
        }
        let mind = patch.iter().map(|&i| near[i]).min().unwrap_or(u32::MAX);
        let texture = patch.iter().map(|&i| tex(i)).sum::<f32>() / patch.len() as f32;
        let mut sats: Vec<i32> = patch
            .iter()
            .map(|&i| hsv(small.get_pixel((i % mw) as u32, (i / mw) as u32).0).1)
            .collect();
        sats.sort_unstable();
        let strong = sats[sats.len() / 2] > 60;
        let keep =
            (mind <= GLOW_GAP && (strong || texture < 8.0)) || (mind <= GLOW_FAR && texture < 6.0);
        if keep {
            for i in patch {
                out[i] = true;
            }
        }
    }
    out
}

/// Each pixel's 4-connected distance from the mask, up to `reach` (beyond:
/// u32::MAX).
fn distances(mask: &[bool], mw: usize, mh: usize, reach: u32) -> Vec<u32> {
    let mut dist: Vec<u32> = mask.iter().map(|&m| if m { 0 } else { u32::MAX }).collect();
    let mut queue: std::collections::VecDeque<usize> = (0..mw * mh).filter(|&i| mask[i]).collect();
    while let Some(i) = queue.pop_front() {
        let d = dist[i];
        if d >= reach {
            continue;
        }
        let (x, y) = (i % mw, i / mw);
        let near = [
            (x > 0).then(|| i - 1),
            (x + 1 < mw).then(|| i + 1),
            (y > 0).then(|| i - mw),
            (y + 1 < mh).then(|| i + mw),
        ];
        for j in near.into_iter().flatten() {
            if dist[j] == u32::MAX {
                dist[j] = d + 1;
                queue.push_back(j);
            }
        }
    }
    dist
}

/// How far (mask pixels, a quarter of the capture's) the cot's glow is
/// followed out from it: 240 capture px.
const GLOW_REACH: u32 = 60;

/// How near (mask pixels) an orange patch must come to the mask to be the
/// cot's light: 24 capture px, past the page-stack's lines.
const GLOW_GAP: u32 = 6;

/// How near a smooth orange patch may be: 128 capture px.
const GLOW_FAR: u32 = 32;

/// Least saturation (0..255) of a cot's yellow. The lamp and the camera's
/// exposure wash it out: median 88 on a Joyusing Original-mode shot
/// (2026-12-06, img0008), 94–187 on others. The stripes, not the
/// saturation, tell a cot from a cover or cream paper.
const COT_SAT: i32 = 60;

/// The striped cots on a capture: yellow next to near-black, changing
/// every few pixels both ways — the cloth cover of a book borders the dark
/// mat once, the cot's stripes many times.
pub fn find_cots(img: &RgbImage) -> Vec<Cot> {
    let (w, h) = ((img.width() / S) as usize, (img.height() / S) as usize);
    if w < 32 || h < 32 {
        return Vec::new();
    }
    let small = image::imageops::resize(
        img,
        w as u32,
        h as u32,
        image::imageops::FilterType::Triangle,
    );
    let mut yel = vec![false; w * h];
    let mut dark = vec![false; w * h];
    for (i, p) in small.pixels().enumerate() {
        let (hue, sat, val) = hsv(p.0);
        yel[i] = (25..=50).contains(&hue) && sat > COT_SAT && val > 70;
        dark[i] = val < 45;
    }
    // Yellow-to-dark changes within 2 and 3 px, along both axes.
    let mut t = vec![0f32; w * h];
    for d in [2usize, 3] {
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if x >= d {
                    let j = i - d;
                    t[i] += ((yel[i] && dark[j]) || (dark[i] && yel[j])) as u8 as f32;
                }
                if y >= d {
                    let j = i - d * w;
                    t[i] += ((yel[i] && dark[j]) || (dark[i] && yel[j])) as u8 as f32;
                }
            }
        }
    }
    let as_f = |v: &[bool]| v.iter().map(|&b| b as u8 as f32).collect::<Vec<_>>();
    let dens = box_mean(&t, w, h, 10);
    let yd = box_mean(&as_f(&yel), w, h, 10);
    let dd = box_mean(&as_f(&dark), w, h, 10);
    let seed: Vec<bool> = (0..w * h)
        .map(|i| dens[i] > 0.35 && yd[i] > 0.25 && dd[i] > 0.15)
        .collect();
    let (lab, sizes) = components(&seed, w, h);
    let yd_or: Vec<bool> = yel.iter().zip(&dark).map(|(&a, &b)| a | b).collect();
    let body_all = erode(&dilate(&yd_or, w, h, 2), w, h, 2);
    let mut cots = Vec::new();
    for id in 1..sizes.len() as u32 {
        if sizes[id as usize] < 150 {
            continue;
        }
        let r: Vec<bool> = lab.iter().map(|&l| l == id).collect();
        let n = sizes[id as usize] as f32;
        let score = (0..w * h).filter(|&i| r[i]).map(|i| dens[i]).sum::<f32>() / n;
        if score < 0.5 {
            continue;
        }
        // Grown over the cot's plain yellow body (≤ 30 px, ≈ 12 mm).
        let near = dilate(&r, w, h, 30);
        let body: Vec<bool> = (0..w * h).map(|i| body_all[i] && near[i]).collect();
        let (bl, bs) = components(&body, w, h);
        let mut keep = vec![false; bs.len()];
        for i in 0..w * h {
            if r[i] && body[i] {
                keep[bl[i] as usize] = true;
            }
        }
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        let (mut sx, mut sy) = (0f32, 0f32);
        for i in 0..w * h {
            let (x, y) = (i % w, i / w);
            if r[i] {
                sx += x as f32;
                sy += y as f32;
            }
            if r[i] || (bl[i] != 0 && keep[bl[i] as usize] && yel[i]) {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
        let k = S as f32;
        cots.push(Cot {
            bbox: [x0 as f32 * k, y0 as f32 * k, x1 as f32 * k, y1 as f32 * k],
            point: [sx / n * k, sy / n * k],
            score,
        });
    }
    cots
}

/// Hue 0..255 (as PIL), saturation 0..255, value 0..255.
fn hsv(p: [u8; 3]) -> (i32, i32, i32) {
    let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let v = mx;
    let s = if mx > 0.0 {
        (mx - mn) / mx * 255.0
    } else {
        0.0
    };
    let d = mx - mn;
    let hd = if d == 0.0 {
        0.0
    } else if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    ((hd / 6.0 * 255.0) as i32, s as i32, v as i32)
}

/// Mean over a (2r+1)² box, edges clamped.
fn box_mean(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let pass = |src: &[f32], horiz: bool| -> Vec<f32> {
        let mut out = vec![0f32; w * h];
        let (n, m) = if horiz { (h, w) } else { (w, h) };
        for a in 0..n {
            let at = |b: isize| -> f32 {
                let b = b.clamp(0, m as isize - 1) as usize;
                if horiz {
                    src[a * w + b]
                } else {
                    src[b * w + a]
                }
            };
            let mut s: f32 = (-(r as isize)..=r as isize).map(at).sum();
            for b in 0..m {
                let o = if horiz { a * w + b } else { b * w + a };
                out[o] = s / (2 * r + 1) as f32;
                s += at(b as isize + r as isize + 1) - at(b as isize - r as isize);
            }
        }
        out
    };
    pass(&pass(v, true), false)
}

/// 4-connected components: labels (0 = none) and their sizes.
fn components(m: &[bool], w: usize, h: usize) -> (Vec<u32>, Vec<u32>) {
    let mut lab = vec![0u32; w * h];
    let mut sizes = vec![0u32];
    let mut stack = Vec::new();
    for s in 0..w * h {
        if !m[s] || lab[s] != 0 {
            continue;
        }
        let id = sizes.len() as u32;
        sizes.push(0);
        lab[s] = id;
        stack.push(s);
        while let Some(i) = stack.pop() {
            sizes[id as usize] += 1;
            let (x, y) = (i % w, i / w);
            let mut go = |j: usize| {
                if m[j] && lab[j] == 0 {
                    lab[j] = id;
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
    }
    (lab, sizes)
}

/// City-block distance to the nearest set pixel (two passes).
fn distance(m: &[bool], w: usize, h: usize) -> Vec<u32> {
    let big = (w + h) as u32;
    let mut d: Vec<u32> = m.iter().map(|&b| if b { 0 } else { big }).collect();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if x > 0 {
                d[i] = d[i].min(d[i - 1] + 1);
            }
            if y > 0 {
                d[i] = d[i].min(d[i - w] + 1);
            }
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            if x + 1 < w {
                d[i] = d[i].min(d[i + 1] + 1);
            }
            if y + 1 < h {
                d[i] = d[i].min(d[i + w] + 1);
            }
        }
    }
    d
}

fn dilate(m: &[bool], w: usize, h: usize, r: u32) -> Vec<bool> {
    distance(m, w, h).into_iter().map(|d| d <= r).collect()
}

fn erode(m: &[bool], w: usize, h: usize, r: u32) -> Vec<bool> {
    let inv: Vec<bool> = m.iter().map(|&b| !b).collect();
    distance(&inv, w, h).into_iter().map(|d| d > r).collect()
}

/// The long axis of a shape (unit vector) and its length, capture px.
fn axis(m: &[bool], w: usize) -> Option<([f32; 2], f32)> {
    let pts: Vec<[f32; 2]> = m
        .iter()
        .enumerate()
        .filter(|(_, b)| **b)
        .map(|(i, _)| [(i % w) as f32 * S as f32, (i / w) as f32 * S as f32])
        .collect();
    if pts.len() < 10 {
        return None;
    }
    let n = pts.len() as f32;
    let (mx, my) = (
        pts.iter().map(|p| p[0]).sum::<f32>() / n,
        pts.iter().map(|p| p[1]).sum::<f32>() / n,
    );
    let (mut a, mut b, mut c) = (0f32, 0f32, 0f32);
    for p in &pts {
        let (dx, dy) = (p[0] - mx, p[1] - my);
        a += dx * dx;
        b += dx * dy;
        c += dy * dy;
    }
    // Largest eigenvector of [[a, b], [b, c]].
    let th = 0.5 * (2.0 * b).atan2(a - c);
    let ax = [th.cos(), th.sin()];
    let proj = pts
        .iter()
        .map(|p| (p[0] - mx) * ax[0] + (p[1] - my) * ax[1]);
    let (lo, hi) = proj.fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
    Some((ax, hi - lo))
}

/// The middle of the bright (paper) pixels, capture px.
fn bright_centre(img: &RgbImage) -> [f32; 2] {
    let g = image::imageops::resize(
        &image::DynamicImage::ImageRgb8(img.clone()).to_luma8(),
        (img.width() / 16).max(1),
        (img.height() / 16).max(1),
        image::imageops::FilterType::Triangle,
    );
    let (mut sx, mut sy, mut n) = (0f32, 0f32, 0f32);
    for (x, y, p) in g.enumerate_pixels() {
        if p[0] > 120 {
            sx += x as f32;
            sy += y as f32;
            n += 1.0;
        }
    }
    if n == 0.0 {
        return [img.width() as f32 / 2.0, img.height() as f32 / 2.0];
    }
    [sx / n * 16.0, sy / n * 16.0]
}

/// The largest piece of SAM's 256² logits with its holes filled, if it
/// could be a book: a fair share of the picture, and not the table round it.
fn one_piece(logit: &[f32]) -> Option<Vec<bool>> {
    let n = SAM_LOW;
    let m: Vec<bool> = logit.iter().map(|&v| v > 0.0).collect();
    let m = erode(&dilate(&m, n, n, 2), n, n, 2);
    let (lab, sizes) = components(&m, n, n);
    let k = (1..sizes.len()).max_by_key(|&i| sizes[i])? as u32;
    // Holes: what is not reached from the border.
    let not: Vec<bool> = lab.iter().map(|&l| l != k).collect();
    let (out, _) = components(&not, n, n);
    let border = |i: usize| i < n || i >= n * (n - 1) || i.is_multiple_of(n) || i % n == n - 1;
    let open: std::collections::HashSet<u32> = (0..n * n)
        .filter(|&i| border(i) && not[i])
        .map(|i| out[i])
        .collect();
    let m: Vec<bool> = (0..n * n)
        .map(|i| !not[i] || !open.contains(&out[i]))
        .collect();
    let area = m.iter().filter(|&&v| v).count();
    let edge = (0..n * n).filter(|&i| border(i) && m[i]).count();
    (area * 20 > n * n && area * 20 < n * n * 19 && edge * 10 < 4 * n).then_some(m)
}

/// SAM's 256² logits over the whole capture, sampled up to `mw` × `mh`
/// (bilinear), true where positive.
fn upscale(logit: &[f32], mw: usize, mh: usize) -> Vec<bool> {
    let n = SAM_LOW as f32;
    let mut out = vec![false; mw * mh];
    for y in 0..mh {
        let sy = ((y as f32 + 0.5) * n / mh as f32 - 0.5).clamp(0.0, n - 1.0);
        let y0 = sy as usize;
        let y1 = (y0 + 1).min(SAM_LOW - 1);
        let ty = sy - y0 as f32;
        for x in 0..mw {
            let sx = ((x as f32 + 0.5) * n / mw as f32 - 0.5).clamp(0.0, n - 1.0);
            let x0 = sx as usize;
            let x1 = (x0 + 1).min(SAM_LOW - 1);
            let tx = sx - x0 as f32;
            let at = |x: usize, y: usize| logit[y * SAM_LOW + x];
            let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * tx;
            let bot = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * tx;
            out[y * mw + x] = top + (bot - top) * ty > 0.0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The orange light beside the cot joins the mask; the cot's or a
    /// cover's yellow next to it, and plain paper, do not.
    #[test]
    fn the_cots_glow_joins_the_mask() {
        let (mw, mh) = (60usize, 40usize);
        let img = RgbImage::from_fn(mw as u32 * S, mh as u32 * S, |x, y| {
            let (x, y) = (x / S, y / S);
            if (20..30).contains(&x) && y < 20 {
                image::Rgb([200, 110, 30]) // orange glow
            } else if (20..30).contains(&x) && y >= 20 {
                image::Rgb([230, 200, 40]) // a yellow cover
            } else {
                image::Rgb([225, 222, 215]) // paper
            }
        });
        let mask: Vec<bool> = (0..mw * mh).map(|i| i % mw < 20).collect();
        let grown = with_glow(&img, &mask, mw, mh);
        assert!(grown[5 * mw + 25], "glow");
        assert!(!grown[30 * mw + 25], "cover");
        assert!(!grown[5 * mw + 40], "paper");
    }

    /// A page on the mat with a striped yellow cot over its edge, and a
    /// strip of the same yellow without stripes (a book's cloth cover).
    fn scene() -> RgbImage {
        let mut img = RgbImage::from_pixel(1600, 1200, image::Rgb([20, 20, 22]));
        for y in 200..1000 {
            for x in 300..1300 {
                img.put_pixel(x, y, image::Rgb([235, 232, 225]));
            }
        }
        let yellow = image::Rgb([215, 200, 40]);
        for y in 180..1020 {
            for x in 1300..1330 {
                img.put_pixel(x, y, yellow); // cover strip, no stripes
            }
        }
        for y in 500..620 {
            for x in 200..440 {
                let stripe = (x - 200) % 24 < 10 && x < 400;
                img.put_pixel(
                    x,
                    y,
                    if stripe {
                        image::Rgb([15, 15, 15])
                    } else {
                        yellow
                    },
                );
            }
        }
        img
    }

    #[test]
    fn a_striped_cot_is_found_and_a_plain_yellow_cover_is_not() {
        let cots = find_cots(&scene());
        assert_eq!(cots.len(), 1, "{cots:?}");
        let c = &cots[0];
        assert!(c.bbox[0] <= 220.0 && c.bbox[2] >= 420.0, "{c:?}");
        assert!(c.point[1] > 500.0 && c.point[1] < 620.0, "{c:?}");
    }

    #[test]
    fn no_cot_on_a_plain_page() {
        let mut img = scene();
        for y in 500..620 {
            for x in 200..440 {
                img.put_pixel(x, y, image::Rgb([20, 20, 22]));
            }
        }
        assert!(find_cots(&img).is_empty());
    }

    #[test]
    fn the_book_in_the_middle_is_pointed_out() {
        let mut f = Fingers::load(&Fingers::default_dir()).unwrap();
        let m = f.find_book(&scene()).unwrap().expect("the page is found");
        let on = |x: u32, y: u32| m.get_pixel(x / S, y / S)[0] > 127;
        for (x, y) in [(330, 230), (1270, 230), (1270, 970), (330, 970), (800, 600)] {
            assert!(on(x, y), "({x}, {y}) is page");
        }
        for (x, y) in [(150, 800), (1450, 600), (800, 100), (800, 1100)] {
            assert!(!on(x, y), "({x}, {y}) is table");
        }
        // An empty table has none.
        let bare = RgbImage::from_pixel(1600, 1200, image::Rgb([20, 20, 22]));
        assert!(f.find_book(&bare).unwrap().is_none());
    }

    #[test]
    fn a_cot_over_the_page_edge_is_painted_out() {
        let img = scene();
        let mut f = Fingers::load(&Fingers::default_dir()).unwrap();
        let r = f.remove(&img).unwrap().expect("the cot is found");
        assert_eq!(r.cots.len(), 1);
        // The mask covers the cot (¼ scale)…
        let on = |x: u32, y: u32| r.mask.get_pixel(x / S, y / S)[0] > 127;
        assert!(on(300, 560) && on(380, 540), "cot not in the mask");
        // …and not the cover strip or the page beyond the cot.
        assert!(!on(1315, 600) && !on(800, 600));
        // Where the cot lay on the page, no yellow or stripe is left.
        for (x, y) in [(330, 530), (360, 590), (420, 560)] {
            let (_, s, v) = hsv(r.image.get_pixel(x, y).0);
            assert!(
                s < 80 && v > 150,
                "({x}, {y}) still {:?}",
                r.image.get_pixel(x, y)
            );
        }
        // The page away from it is untouched.
        assert_eq!(r.image.get_pixel(900, 800), img.get_pixel(900, 800));
    }
}
