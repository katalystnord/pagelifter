//! Background JPEG decoding so the UI thread never blocks: the live preview
//! (the ScanMax's 1600×1200 @ 20 fps; a webcam's full frame) and
//! full-resolution stills (6528×4896).

use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender, TrySendError};
use egui::ColorImage;
use image::imageops::FilterType;
use pagelifter_capture::Frame;

pub struct DecodedPreview {
    pub image: ColorImage,
    /// Laplacian variance on the central area of the luma — higher is sharper.
    pub sharpness: f32,
    /// A small grey copy, for auto page turn (`autoturn::THUMB`).
    pub thumb: Vec<u8>,
}

/// Decode previews as they arrive; only the newest decoded frame is kept.
pub fn spawn_preview_decoder(
    frames: Receiver<Frame>,
    ctx: egui::Context,
) -> Receiver<DecodedPreview> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::Builder::new()
        .name("preview-decode".into())
        .spawn(move || {
            while let Ok(mut f) = frames.recv() {
                while let Ok(newer) = frames.try_recv() {
                    f = newer; // skip to the newest frame
                }
                let Ok(img) =
                    image::load_from_memory_with_format(&f.jpeg, image::ImageFormat::Jpeg)
                else {
                    continue;
                };
                let rgb = img.to_rgb8();
                // Sharpness on the full-size centre (as large as the
                // ScanMax's whole preview at most), so focusing stays exact.
                let sharpness = laplacian_variance(&centre_luma(&rgb, 1600, 1200));
                // A large webcam frame is shown at most LIVE_MAX across:
                // decoded once, it is cheap to shrink, and a texture of the
                // full frame could exceed the graphics card's limit.
                let rgb = shrink_to(rgb, LIVE_MAX);
                let luma = image::DynamicImage::ImageRgb8(rgb.clone()).to_luma8();
                let (tw, th) = crate::autoturn::THUMB;
                let thumb =
                    image::imageops::resize(&luma, tw, th, image::imageops::FilterType::Triangle)
                        .into_raw();
                let image = ColorImage::from_rgb(
                    [rgb.width() as usize, rgb.height() as usize],
                    rgb.as_raw(),
                );
                match tx.try_send(DecodedPreview {
                    image,
                    sharpness,
                    thumb,
                }) {
                    Ok(()) => ctx.request_repaint(),
                    Err(TrySendError::Full(_)) => {}
                    Err(TrySendError::Disconnected(_)) => return,
                }
            }
        })
        .expect("spawn preview decoder");
    rx
}

/// The live view's largest width on screen (the smallest common texture
/// limit).
pub const LIVE_MAX: u32 = 2048;

/// `img` shrunk by a whole factor (averaging blocks) until it is at most
/// `max` wide and tall; unchanged when it already is.
pub fn shrink_to(img: image::RgbImage, max: u32) -> image::RgbImage {
    let (w, h) = img.dimensions();
    let f = w.div_ceil(max).max(h.div_ceil(max));
    if f <= 1 {
        return img;
    }
    let (ow, oh) = (w / f, h / f);
    let n = f * f;
    image::RgbImage::from_fn(ow, oh, |x, y| {
        let mut acc = [0u32; 3];
        for yy in y * f..(y + 1) * f {
            for xx in x * f..(x + 1) * f {
                let p = img.get_pixel(xx, yy);
                for c in 0..3 {
                    acc[c] += p[c] as u32;
                }
            }
        }
        image::Rgb([(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8])
    })
}

/// Grey copy of the centre of `img`: the middle `w` × `h` px, or all of it
/// when it is smaller.
pub fn centre_luma(img: &image::RgbImage, w: u32, h: u32) -> image::GrayImage {
    let (iw, ih) = img.dimensions();
    let (cw, ch) = (w.min(iw), h.min(ih));
    let c = image::imageops::crop_imm(img, (iw - cw) / 2, (ih - ch) / 2, cw, ch).to_image();
    image::DynamicImage::ImageRgb8(c).to_luma8()
}

/// Laplacian variance over the central half of the image, every 2nd pixel.
pub fn laplacian_variance(g: &image::GrayImage) -> f32 {
    let (w, h) = (g.width() as i64, g.height() as i64);
    let (x0, x1, y0, y1) = (w / 4, 3 * w / 4, h / 4, 3 * h / 4);
    let px = |x: i64, y: i64| g.get_pixel(x as u32, y as u32)[0] as f64;
    let (mut s, mut s2, mut n) = (0.0, 0.0, 0.0);
    let mut y = y0.max(2);
    while y < y1.min(h - 2) {
        let mut x = x0.max(2);
        while x < x1.min(w - 2) {
            let l = px(x - 2, y) + px(x + 2, y) + px(x, y - 2) + px(x, y + 2) - 4.0 * px(x, y);
            s += l;
            s2 += l * l;
            n += 1.0;
            x += 2;
        }
        y += 2;
    }
    if n == 0.0 {
        0.0
    } else {
        ((s2 / n) - (s / n).powi(2)) as f32
    }
}

pub struct StillJob {
    pub id: u64,
    pub jpeg: Arc<Vec<u8>>,
}

pub struct DecodedStill {
    pub id: u64,
    /// For the centre / right panel (max 2048 px — the smallest common GPU texture limit).
    pub display: ColorImage,
    /// For the page strip.
    pub thumb: ColorImage,
}

pub fn spawn_still_decoder(ctx: egui::Context) -> (Sender<StillJob>, Receiver<DecodedStill>) {
    let (jtx, jrx) = crossbeam_channel::unbounded::<StillJob>();
    let (dtx, drx) = crossbeam_channel::unbounded();
    std::thread::Builder::new()
        .name("still-decode".into())
        .spawn(move || {
            for job in jrx {
                let Ok(img) =
                    image::load_from_memory_with_format(&job.jpeg, image::ImageFormat::Jpeg)
                else {
                    continue;
                };
                let display = img.resize(2048, 2048, FilterType::Triangle).to_rgb8();
                let thumb = image::imageops::thumbnail(&display, 240, 180);
                let ci = |i: &image::RgbImage| {
                    ColorImage::from_rgb([i.width() as usize, i.height() as usize], i.as_raw())
                };
                if dtx
                    .send(DecodedStill {
                        id: job.id,
                        display: ci(&display),
                        thumb: ci(&thumb),
                    })
                    .is_err()
                {
                    return;
                }
                ctx.request_repaint();
            }
        })
        .expect("spawn still decoder");
    (jtx, drx)
}

/// A request for full-resolution detail of one page: the region (in camera
/// pixels) currently on screen, scaled to `scale` output px per camera px.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailJob {
    /// Identifies the exact file version (a reshoot reuses the path).
    pub key: String,
    pub path: std::path::PathBuf,
    /// x0, y0, x1, y1 in camera pixels.
    pub region: [u32; 4],
    pub scale: f32,
}

pub struct DecodedDetail {
    pub job: DetailJob,
    pub image: ColorImage,
}

/// Crops full-resolution detail out of a capture for deep zoom. Keeps the
/// last decoded full image (≈ 96 MB at 6528×4896) so panning is quick; only
/// the newest request is served.
pub fn spawn_detail_decoder(ctx: egui::Context) -> (Sender<DetailJob>, Receiver<DecodedDetail>) {
    let (jtx, jrx) = crossbeam_channel::unbounded::<DetailJob>();
    let (dtx, drx) = crossbeam_channel::unbounded();
    std::thread::Builder::new()
        .name("detail-decode".into())
        .spawn(move || {
            let mut cache: Option<(String, image::RgbImage)> = None;
            while let Ok(mut job) = jrx.recv() {
                while let Ok(newer) = jrx.try_recv() {
                    job = newer;
                }
                if cache.as_ref().is_none_or(|(k, _)| *k != job.key) {
                    cache = None; // free the old one before decoding the next
                    let img = std::fs::read(&job.path)
                        .map_err(|e| e.to_string())
                        .and_then(|b| {
                            image::load_from_memory_with_format(&b, image::ImageFormat::Jpeg)
                                .map_err(|e| e.to_string())
                        });
                    match img {
                        Ok(i) => cache = Some((job.key.clone(), i.to_rgb8())),
                        Err(e) => {
                            log::warn!("detail: {}: {e}", job.path.display());
                            continue;
                        }
                    }
                }
                let Some((_, full)) = &cache else { continue };
                let [x0, y0, x1, y1] = job.region;
                let (x1, y1) = (x1.min(full.width()), y1.min(full.height()));
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                let crop = image::imageops::crop_imm(full, x0, y0, x1 - x0, y1 - y0).to_image();
                let (w, h) = (
                    ((crop.width() as f32 * job.scale).round() as u32).max(1),
                    ((crop.height() as f32 * job.scale).round() as u32).max(1),
                );
                let out = if (w, h) == crop.dimensions() {
                    crop
                } else {
                    image::imageops::resize(&crop, w, h, FilterType::Triangle)
                };
                let image = ColorImage::from_rgb(
                    [out.width() as usize, out.height() as usize],
                    out.as_raw(),
                );
                let job = DetailJob {
                    region: [x0, y0, x1, y1],
                    ..job
                };
                if dtx.send(DecodedDetail { job, image }).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        })
        .expect("spawn detail decoder");
    (jtx, drx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_live_frame_is_shrunk_for_the_screen() {
        // The ScanMax's preview is shown as it is.
        let small = image::RgbImage::from_pixel(1600, 1200, image::Rgb([10, 20, 30]));
        assert_eq!(shrink_to(small, LIVE_MAX).dimensions(), (1600, 1200));
        // An 8000 px frame: by 4, blocks averaged.
        let mut big = image::RgbImage::from_pixel(8000, 6000, image::Rgb([0, 0, 0]));
        for y in 0..6000 {
            for x in (0..8000).step_by(2) {
                big.put_pixel(x, y, image::Rgb([200, 100, 50]));
            }
        }
        let s = shrink_to(big.clone(), LIVE_MAX);
        assert_eq!(s.dimensions(), (2000, 1500));
        assert_eq!(s.get_pixel(10, 10).0, [100, 50, 25]);
        // Sharpness is taken from the full-size centre.
        assert_eq!(centre_luma(&big, 1600, 1200).dimensions(), (1600, 1200));
        assert_eq!(centre_luma(&s, 1600, 1200).dimensions(), (1600, 1200));
    }
}
