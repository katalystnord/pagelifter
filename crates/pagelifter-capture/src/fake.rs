//! Synthetic camera: a book spread on a dark mat, for UI tests and
//! screenshots without hardware. Emits the same events as the ScanMax.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use image::{ImageBuffer, Rgb, RgbImage};

use crate::{CameraStatus, Command, Event, FocusMode, FocusReport, Frame, Still};

const PREVIEW: (u32, u32) = (1600, 1200);
const STILL: (u32, u32) = (3264, 2448);

/// Draw a spread: two cream pages with "text lines" on a near-black mat.
pub fn synthetic_spread(w: u32, h: u32) -> RgbImage {
    let mut img: RgbImage = ImageBuffer::from_pixel(w, h, Rgb([18, 18, 20]));
    let (bx0, by0, bx1, by1) = (w * 18 / 100, h * 14 / 100, w * 82 / 100, h * 86 / 100);
    let gutter = (bx0 + bx1) / 2;
    for y in by0..by1 {
        for x in bx0..bx1 {
            // slight darkening toward the gutter
            let d = (x as i32 - gutter as i32).unsigned_abs() as f32 / ((bx1 - bx0) as f32 / 2.0);
            let shade = (0.80 + 0.20 * d.min(1.0)).min(1.0);
            img.put_pixel(
                x,
                y,
                Rgb([
                    (244.0 * shade) as u8,
                    (238.0 * shade) as u8,
                    (222.0 * shade) as u8,
                ]),
            );
        }
    }
    let line_h = (h / 60).max(4);
    let margin = w / 40;
    for (px0, px1) in [
        (bx0 + margin, gutter - margin),
        (gutter + margin, bx1 - margin),
    ] {
        let mut y = by0 + h / 12;
        let mut k = 0u32;
        while y + line_h < by1 - h / 14 {
            let len = if k % 7 == 6 {
                (px1 - px0) * 3 / 5
            } else {
                px1 - px0
            };
            for yy in y..y + line_h * 6 / 10 {
                let mut x = px0;
                let mut word = 0u32;
                while x < px0 + len {
                    let wl = (w / 90) + ((k * 31 + word * 17) % 5) * (w / 400);
                    for xx in x..(x + wl).min(px0 + len) {
                        img.put_pixel(xx, yy, Rgb([40, 38, 36]));
                    }
                    x += wl + w / 300 + 1;
                    word += 1;
                }
            }
            y += line_h * 2;
            k += 1;
        }
    }
    img
}

fn encode(img: &RgbImage, q: u8) -> Arc<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q);
    enc.encode_image(img).expect("encode synthetic jpeg");
    Arc::new(out)
}

/// `still`: a fixed JPEG (bytes, width, height) to return for every still
/// instead of the drawn spread — lets tests capture real text.
pub(crate) fn run(
    commands: Receiver<Command>,
    events: Sender<Event>,
    previews: Sender<Frame>,
    still: Option<(Arc<Vec<u8>>, u32, u32)>,
) {
    let _ = events.send(Event::Status(CameraStatus::Connecting));
    // The live view shows what a still would get: the test's own page
    // when it gave one (so swapping it looks like a page turn), else the
    // drawn spread.
    let preview = still
        .as_ref()
        .and_then(|(j, _, _)| image::load_from_memory(j).ok())
        .map(|i| {
            encode(
                &image::imageops::resize(
                    &i.to_rgb8(),
                    PREVIEW.0,
                    PREVIEW.1,
                    image::imageops::FilterType::Triangle,
                ),
                85,
            )
        })
        .unwrap_or_else(|| encode(&synthetic_spread(PREVIEW.0, PREVIEW.1), 85));
    let mut focus = FocusReport {
        auto: true,
        position: Some(224),
    };
    let _ = events.send(Event::Focus(focus));
    let _ = events.send(Event::Status(CameraStatus::Streaming {
        focus: crate::FocusCaps::SCANMAX,
        still: STILL,
        width: PREVIEW.0,
        height: PREVIEW.1,
        fps: 10.0,
    }));
    let (mut still_jpeg, still_w, still_h) = match still {
        Some((j, w, h)) => (Some(j), w, h),
        None => (None, STILL.0, STILL.1),
    };
    loop {
        let t = Instant::now();
        let _ = previews.try_send(Frame {
            jpeg: preview.clone(),
            width: PREVIEW.0,
            height: PREVIEW.1,
        });
        while let Ok(cmd) = commands.try_recv() {
            match cmd {
                Command::Shutdown => {
                    let _ = events.send(Event::Status(CameraStatus::Stopped));
                    return;
                }
                Command::TriggerStill => {
                    let jpeg = still_jpeg
                        .get_or_insert_with(|| encode(&synthetic_spread(STILL.0, STILL.1), 70))
                        .clone();
                    let _ = events.send(Event::Still(Still {
                        frame: Frame {
                            jpeg,
                            width: still_w,
                            height: still_h,
                        },
                        latency: t.elapsed() + Duration::from_millis(5),
                        focus,
                    }));
                }
                Command::SetFocus(m) => {
                    focus = match m {
                        FocusMode::Auto => FocusReport {
                            auto: true,
                            position: Some(224),
                        },
                        FocusMode::Manual(v) => FocusReport {
                            auto: false,
                            position: Some(v),
                        },
                    };
                    let _ = events.send(Event::Focus(focus));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100).saturating_sub(t.elapsed()));
    }
}
