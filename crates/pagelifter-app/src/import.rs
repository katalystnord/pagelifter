//! Photos taken elsewhere (a phone, a camera, another program) added to
//! the project as shots, read on a thread.
//!
//! A JPEG that is already upright is kept byte for byte. One the camera
//! marked as turned (EXIF orientation, as phones do) is turned upright
//! and saved again; other formats are saved as JPEG.

use std::path::{Path, PathBuf};

use crossbeam_channel::Receiver;
use egui::RichText;
use image::ImageDecoder;
use pagelifter_core::{NewShot, Trigger};

use crate::PageLifterApp;

/// The kinds of file that can be added (lower case extensions).
pub const EXTENSIONS: &[&str] = &["jpg", "jpeg", "png"];

pub enum ImportMsg {
    Photo {
        name: String,
        jpeg: Vec<u8>,
        width: u32,
        height: u32,
    },
    Failed {
        name: String,
        error: String,
    },
    Done,
}

/// The photos among `paths` (a folder adds the photos in it), in name
/// order with numbers counted (IMG_9 before IMG_10).
pub fn photos(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            if let Ok(rd) = std::fs::read_dir(p) {
                out.extend(
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.path())
                        .filter(|f| is_photo(f)),
                );
            }
        } else if is_photo(p) {
            out.push(p.clone());
        }
    }
    out.sort_by(|a, b| natural(&a.to_string_lossy(), &b.to_string_lossy()));
    out.dedup();
    out
}

/// How many HEIC/HEIF photos are among `paths` (in folders too).
fn heic_count(paths: &[PathBuf]) -> usize {
    let is = |p: &Path| {
        p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "heic" | "heif"))
    };
    paths
        .iter()
        .map(|p| {
            if p.is_dir() {
                std::fs::read_dir(p).map_or(0, |rd| {
                    rd.filter_map(|e| e.ok()).filter(|e| is(&e.path())).count()
                })
            } else {
                is(p) as usize
            }
        })
        .sum()
}

fn is_photo(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Compares names with runs of digits taken as numbers.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let num = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (na, nb) = (num(&mut a), num(&mut b));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                let o = x.to_lowercase().cmp(y.to_lowercase());
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// Reads one photo: (JPEG, width, height), upright.
pub fn read_photo(path: &Path) -> anyhow::Result<(Vec<u8>, u32, u32)> {
    let bytes = std::fs::read(path)?;
    let is_jpeg = bytes.starts_with(&[0xFF, 0xD8]);
    let mut dec = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = dec.orientation()?;
    let upright = orientation == image::metadata::Orientation::NoTransforms;
    if is_jpeg && upright {
        let (w, h) = dec.dimensions();
        drop(dec);
        return Ok((bytes, w, h));
    }
    let mut img = image::DynamicImage::from_decoder(dec)?;
    img.apply_orientation(orientation);
    let rgb = img.to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95).encode_image(&rgb)?;
    Ok((out, rgb.width(), rgb.height()))
}

/// Reads `files` on a thread, one message each, then [`ImportMsg::Done`].
pub fn spawn(files: Vec<PathBuf>, ctx: egui::Context) -> Receiver<ImportMsg> {
    let (tx, rx) = crossbeam_channel::unbounded();
    std::thread::Builder::new()
        .name("import".into())
        .spawn(move || {
            for f in files {
                let name = f
                    .file_name()
                    .map_or_else(|| f.display().to_string(), |n| n.to_string_lossy().into());
                let msg = match read_photo(&f) {
                    Ok((jpeg, width, height)) => ImportMsg::Photo {
                        name,
                        jpeg,
                        width,
                        height,
                    },
                    Err(e) => ImportMsg::Failed {
                        name,
                        error: format!("{e:#}"),
                    },
                };
                if tx.send(msg).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            let _ = tx.send(ImportMsg::Done);
            ctx.request_repaint();
        })
        .expect("spawn import");
    rx
}

impl PageLifterApp {
    /// Top bar: Add photos… (and, while they are read, how far it is).
    pub(crate) fn add_photos_button(&mut self, ui: &mut egui::Ui) {
        if self.import_rx.is_some() {
            let (done, all) = self.import_count;
            ui.add(egui::Spinner::new());
            ui.label(RichText::new(format!("Adding photos {done} of {all}…")).small());
            return;
        }
        if ui
            .button("Add photos…")
            .on_hover_text(
                "Add photos taken with any camera or phone (JPEG or PNG), or a folder of \
                 them, as shots of this project, in name order. You can also drop photos \
                 or a folder on the window.",
            )
            .clicked()
        {
            self.pick_photos();
        }
    }

    /// The system's file dialog for photos; the chosen ones are added.
    pub(crate) fn pick_photos(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .set_title("Add photos")
            .add_filter("Photos", EXTENSIONS)
            .pick_files()
        {
            self.start_import(&files);
        }
    }

    /// Photos or folders dropped on the window, and the hint while they
    /// are held over it.
    pub(crate) fn dropped_photos(&mut self, ctx: &egui::Context) {
        let (hovering, dropped): (bool, Vec<std::path::PathBuf>) = ctx.input(|i| {
            (
                !i.raw.hovered_files.is_empty(),
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .filter(|p| !p.as_os_str().is_empty())
                    .collect(),
            )
        });
        if hovering {
            let screen = ctx.content_rect();
            let p = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop-photos"),
            ));
            p.rect_filled(screen, 0.0, egui::Color32::from_black_alpha(160));
            p.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                "Drop to add the photos to this project",
                egui::FontId::proportional(22.0),
                egui::Color32::WHITE,
            );
        }
        if !dropped.is_empty() {
            self.start_import(&dropped);
        }
    }

    /// Starts reading the photos among `paths`.
    pub fn start_import(&mut self, paths: &[std::path::PathBuf]) {
        let files = photos(paths);
        let heic = heic_count(paths);
        // HEIC (an iPhone's own format) is not read: say how to get JPEGs.
        let heic_note = (heic > 0).then(|| {
            format!(
                "{heic} HEIC photo{} (an iPhone's own format) can't be read yet: export \
                 them as JPEG, or set the iPhone to Settings → Camera → Formats → Most \
                 Compatible.",
                if heic == 1 { "" } else { "s" }
            )
        });
        if files.is_empty() {
            self.notice = Some(heic_note.unwrap_or_else(|| {
                format!(
                    "No photos there to add: PageLifter takes {} files.",
                    EXTENSIONS.join(", ")
                )
            }));
            return;
        }
        self.import_heic = heic_note;
        if self.import_rx.is_some() {
            self.notice = Some("Photos are still being added; add these when it is done.".into());
            return;
        }
        self.import_count = (0, files.len());
        self.import_failed.clear();
        self.import_rx = Some(spawn(files, self.ctx.clone()));
    }

    /// Each photo read becomes a shot at the end of the project.
    pub(crate) fn poll_import(&mut self, _ctx: &egui::Context) {
        let Some(rx) = self.import_rx.clone() else {
            return;
        };
        while let Ok(m) = rx.try_recv() {
            match m {
                ImportMsg::Photo {
                    name,
                    jpeg,
                    width,
                    height,
                } => {
                    self.import_count.0 += 1;
                    let shot = NewShot {
                        jpeg: &jpeg,
                        width,
                        height,
                        trigger: Trigger::Photo,
                        latency_ms: 0,
                        focus_auto: false,
                        focus_position: None,
                        camera: format!("photo: {name}"),
                        calibration: Some(pagelifter_core::UNCALIBRATED.to_string()),
                    };
                    match self.ensure_project().and_then(|p| p.add(&shot, None)) {
                        Ok(c) => {
                            self.queue_processing(&c);
                            let _ = self.still_jobs.send(crate::decode::StillJob {
                                id: c.id,
                                jpeg: std::sync::Arc::new(jpeg),
                            });
                        }
                        Err(e) => self.import_failed.push(format!("{name}: {e:#}")),
                    }
                }
                ImportMsg::Failed { name, error } => {
                    self.import_count.0 += 1;
                    self.import_failed.push(format!("{name}: {error}"));
                }
                ImportMsg::Done => {
                    self.import_rx = None;
                    let added = self.import_count.0 - self.import_failed.len();
                    let heic = self
                        .import_heic
                        .take()
                        .map_or(String::new(), |h| format!(" {h}"));
                    self.notice = Some(if self.import_failed.is_empty() {
                        format!(
                            "Added {added} photo{}.{heic}",
                            if added == 1 { "" } else { "s" }
                        )
                    } else {
                        format!(
                            "Added {added} photo{}; {} could not be read: {}.{heic}",
                            if added == 1 { "" } else { "s" },
                            self.import_failed.len(),
                            self.import_failed.join("; ")
                        )
                    });
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_come_in_name_order_with_numbers_counted() {
        let d = tempfile::tempdir().unwrap();
        for n in [
            "IMG_10.jpg",
            "IMG_9.JPG",
            "IMG_100.png",
            "notes.txt",
            "IMG_2.jpeg",
        ] {
            std::fs::write(d.path().join(n), b"x").unwrap();
        }
        let got: Vec<String> = photos(&[d.path().to_path_buf()])
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into())
            .collect();
        assert_eq!(
            got,
            ["IMG_2.jpeg", "IMG_9.JPG", "IMG_10.jpg", "IMG_100.png"]
        );
    }

    #[test]
    fn an_upright_jpeg_is_kept_as_it_is_and_a_png_becomes_a_jpeg() {
        let d = tempfile::tempdir().unwrap();
        let img = image::RgbImage::from_pixel(40, 30, image::Rgb([200, 190, 180]));
        let jpg = d.path().join("a.jpg");
        img.save(&jpg).unwrap();
        let (j, w, h) = read_photo(&jpg).unwrap();
        assert_eq!(j, std::fs::read(&jpg).unwrap());
        assert_eq!((w, h), (40, 30));
        let png = d.path().join("b.png");
        img.save(&png).unwrap();
        let (j, w, h) = read_photo(&png).unwrap();
        assert!(j.starts_with(&[0xFF, 0xD8]));
        assert_eq!((w, h), (40, 30));
    }

    /// A phone photo marked "turn 90° to view" comes in upright.
    #[test]
    fn a_photo_marked_as_turned_comes_in_upright() {
        let d = tempfile::tempdir().unwrap();
        let img = image::RgbImage::from_pixel(40, 30, image::Rgb([200, 190, 180]));
        let mut plain = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut plain, 90)
            .encode_image(&img)
            .unwrap();
        // An APP1 Exif segment, little-endian TIFF, one IFD entry:
        // Orientation (0x0112) = 6, "rotate 90° clockwise to view".
        let tiff: Vec<u8> = [
            &b"II*\0"[..],
            &8u32.to_le_bytes(),
            &1u16.to_le_bytes(),
            &0x0112u16.to_le_bytes(),
            &3u16.to_le_bytes(),
            &1u32.to_le_bytes(),
            &6u16.to_le_bytes(),
            &[0, 0],
            &0u32.to_le_bytes(),
        ]
        .concat();
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend(&tiff);
        let len = (app1.len() + 2) as u16;
        let mut marked = vec![0xFF, 0xD8, 0xFF, 0xE1];
        marked.extend(len.to_be_bytes());
        marked.extend(&app1);
        marked.extend(&plain[2..]);
        let f = d.path().join("turned.jpg");
        std::fs::write(&f, &marked).unwrap();
        let (_, w, h) = read_photo(&f).unwrap();
        assert_eq!((w, h), (30, 40), "turned upright");
    }
}
