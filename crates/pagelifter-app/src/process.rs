//! Background processing of each capture, so the UI never blocks:
//! find the page(s) → flatten and crop them → read their text.
//!
//! One worker owns the PP-OCRv6 reader and the AI flattening model (each
//! loaded when first needed) and handles
//! captures one at a time. Everything it makes goes into the capture's
//! derived folder (`captures/NNNN.pages/`: `p1.jpg`, `p2.jpg`,
//! `result.json`), tagged with the exact shot, layout and language, so a
//! reshoot or a changed setting is never described by stale results.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender};
use egui::ColorImage;
use image::{DynamicImage, RgbImage};
use pagelifter_ai::Dewarp;
use pagelifter_ai::fingers::Fingers;
use pagelifter_ai::orient::{self, Orientation};
use pagelifter_ocr::{Language, PageText, Reader};
use pagelifter_pages::look::Look;
use pagelifter_pages::{Layout, Spread};
use serde::{Deserialize, Serialize};

/// Identifies one processing of a page: the shot (a reshoot gets a new
/// stamp), the layout, the language, whether fingers are painted out and
/// which camera calibration is used, and whether AI flattening is on.
pub fn stamp(
    c: &pagelifter_core::Capture,
    layout: Layout,
    lang: Language,
    paint_out: bool,
    calibration: &str,
    ai_flatten: bool,
    holders: &str,
) -> String {
    // The AI part only when on, so results made without it stay valid.
    let ai = if ai_flatten {
        format!("#ai={}", pagelifter_ai::DEWARP_ID)
    } else {
        String::new()
    };
    // Likewise the taught holders.
    let held = if holders.is_empty() {
        String::new()
    } else {
        format!("#holders={holders}")
    };
    format!(
        "{}#{}#{layout:?}#{lang:?}#paint={paint_out}#cal={calibration}{ai}{held}#v3",
        c.taken_at.to_rfc3339(),
        c.bytes
    )
}

/// The stamp of a capture with pages turned by hand ("#turn=1:90,2:0").
pub fn with_turns(stamp: String, turns: &[Option<u32>]) -> String {
    let set: Vec<String> = turns
        .iter()
        .enumerate()
        .filter_map(|(k, t)| t.map(|d| format!("{}:{d}", k + 1)))
        .collect();
    if set.is_empty() {
        stamp
    } else {
        format!("{stamp}#turn={}", set.join(","))
    }
}

/// The stamp of a capture whose outline was corrected by hand.
pub fn with_outline(stamp: String, outline: Option<&pagelifter_core::OutlineEdit>) -> String {
    match outline {
        Some(o) => format!("{stamp}#outline={}", o.key()),
        None => stamp,
    }
}

/// The stamp of a capture whose spine was put by hand.
pub fn with_spine(stamp: String, spine: Option<pagelifter_core::SpineEdit>) -> String {
    match spine {
        Some(f) => format!("{stamp}#spine={}", f.key()),
        None => stamp,
    }
}

/// The stamp of a capture whose finger cots are removed with AI (only
/// when fingers are painted out at all).
pub fn with_ai_fingers(stamp: String, on: bool) -> String {
    if on {
        format!(
            "{stamp}#fingers={}",
            pagelifter_ai::fingers::fingers_id(&pagelifter_ai::fingers::Fingers::default_dir())
        )
    } else {
        stamp
    }
}

/// The stamp of a capture whose pages are levelled by their text lines.
pub fn with_level(stamp: String, on: bool) -> String {
    if on {
        format!("{stamp}#level=v2")
    } else {
        stamp
    }
}

/// The stamp of a capture whose text is not read.
pub fn with_text(stamp: String, read_text: bool) -> String {
    if read_text {
        stamp
    } else {
        format!("{stamp}#notext")
    }
}

/// The stamp of a capture whose pages are also kept lossless.
pub fn with_lossless(stamp: String, lossless: bool) -> String {
    if lossless {
        format!("{stamp}#png")
    } else {
        stamp
    }
}

/// What a capture becomes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Output {
    /// Each page found, flattened, cut out and kept on its own.
    #[default]
    Separate,
    /// A book spread flattened and cut out, but kept as one image.
    Spread,
    /// The photo as shot: nothing found, flattened or cut out.
    AsShot,
}

impl Output {
    pub const ALL: [Output; 3] = [Output::Separate, Output::Spread, Output::AsShot];

    pub fn label(self) -> &'static str {
        match self {
            Output::Separate => "Separate pages",
            Output::Spread => "Whole spread",
            Output::AsShot => "As shot",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Output::Separate => {
                "Each page found, flattened and cut out, and kept on its own: a book \
                 spread becomes two pages."
            }
            Output::Spread => {
                "A book spread flattened and cut out like separate pages, but kept \
                 together as one image, left and right side by side."
            }
            Output::AsShot => {
                "The photo exactly as shot: nothing is found, flattened, cut out or \
                 turned. Text is still read, and the page look still applies."
            }
        }
    }
}

/// The stamp with the output added (nothing for the usual separate pages,
/// so results made before stay valid).
pub fn with_output(stamp: String, output: Output) -> String {
    match output {
        Output::Separate => stamp,
        Output::Spread => format!("{stamp}#out=spread"),
        Output::AsShot => format!("{stamp}#out=shot"),
    }
}

/// The two flattened pages of a spread side by side, the shorter one
/// centred and filled out with its own paper colour. Returns the image and
/// where the right page begins.
fn join(left: &RgbImage, right: &RgbImage) -> (RgbImage, u32) {
    let h = left.height().max(right.height());
    let paper = |p: &RgbImage| {
        let (mut t, mut n) = ([0u64; 3], 0u64);
        for y in (0..3.min(p.height())).chain(p.height().saturating_sub(3)..p.height()) {
            for x in 0..p.width() {
                let q = p.get_pixel(x, y);
                for c in 0..3 {
                    t[c] += q[c] as u64;
                }
                n += 1;
            }
        }
        image::Rgb(t.map(|v| (v / n.max(1)) as u8))
    };
    let mut out = RgbImage::from_pixel(left.width() + right.width(), h, paper(left));
    for x in left.width()..out.width() {
        let c = paper(right);
        for y in 0..h {
            out.put_pixel(x, y, c);
        }
    }
    image::imageops::replace(&mut out, left, 0, ((h - left.height()) / 2) as i64);
    image::imageops::replace(
        &mut out,
        right,
        left.width() as i64,
        ((h - right.height()) / 2) as i64,
    );
    (out, left.width())
}

/// The stamp with the pages' look added, last: a stamp differing only
/// there is remade from the master pages, without reading the text again
/// (see `base`).
pub fn with_look(stamp: String, look: Look) -> String {
    if look.is_plain() {
        stamp
    } else {
        format!("{stamp}{LOOK}{}", look.key())
    }
}

const LOOK: &str = "#look=";

/// The stamp without its look.
pub fn base(stamp: &str) -> &str {
    stamp.split(LOOK).next().unwrap_or(stamp)
}

/// The colour page that the look is made from, when a look is set.
fn master(file: &std::path::Path) -> PathBuf {
    file.with_extension("master.jpg")
}

fn encode(img: &DynamicImage) -> Result<Vec<u8>, String> {
    // `write_with_encoder` keeps one-channel pages one channel
    // (`encode_image` would go through RGBA).
    let mut out = Vec::new();
    img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
        &mut out, 92,
    ))
    .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Writes page `file` (in `dir`) in `look`: the master beside it when the
/// look changes it. Returns the page as written.
fn write_page(
    dir: &std::path::Path,
    file: &std::path::Path,
    img: &RgbImage,
    look: Look,
    px_per_mm: f32,
) -> Result<DynamicImage, String> {
    let w =
        |f: &std::path::Path, b: Vec<u8>| std::fs::write(dir.join(f), b).map_err(|e| e.to_string());
    if look.is_plain() {
        let _ = std::fs::remove_file(dir.join(master(file)));
        let out = DynamicImage::ImageRgb8(img.clone());
        w(file, encode(&out)?)?;
        Ok(out)
    } else {
        w(
            &master(file),
            encode(&DynamicImage::ImageRgb8(img.clone()))?,
        )?;
        let out = pagelifter_pages::look::apply(img, look, px_per_mm);
        w(file, encode(&out)?)?;
        Ok(out)
    }
}

pub struct ProcJob {
    pub id: u64,
    pub stamp: String,
    pub jpeg: PathBuf,
    pub dir: PathBuf,
    pub layout: Layout,
    pub language: Language,
    /// Read the text (off: every page has none, the PDF no text layer).
    pub read_text: bool,
    /// Paint the fingers found over the pages out with the paper colour.
    pub paint_out: bool,
    /// With `paint_out`: remove striped finger cots, and the hands wearing
    /// them, with AI (pagelifter-ai's fingers) instead.
    pub ai_fingers: bool,
    /// The camera calibration (None: uncalibrated).
    pub rectify: Option<pagelifter_pages::Rectify>,
    /// Refine each flattened page with the AI model (AADD).
    pub ai_flatten: bool,
    /// Level each flattened page by its text lines (the text detector).
    pub level_lines: bool,
    /// Taught holders to find (see `mat`).
    pub holders: Vec<pagelifter_pages::Holder>,
    /// How the finished pages look (made after the text is read from the
    /// colour master).
    pub look: Look,
    /// The flattened pages' scale (for what counts as a speck).
    pub px_per_mm: f32,
    /// Separate pages, a whole spread, or the photo as shot.
    pub output: Output,
    /// Per page: the user's turn in place of the automatic one.
    pub turns: Vec<Option<u32>>,
    /// The spine put by hand (share of the spread), in place of the one found.
    pub spine: Option<pagelifter_core::SpineEdit>,
    /// The page outline corrected by hand.
    pub outline: Option<pagelifter_core::OutlineEdit>,
    /// Also keep each page lossless (`pN.png`, before the look), for
    /// Export images.
    pub lossless: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FlatPage {
    /// File name inside the derived folder.
    pub file: PathBuf,
    pub width: u32,
    pub height: u32,
    /// Degrees the page was turned (counter-clockwise) because it was
    /// shot upside down: 0 or 180.
    #[serde(default)]
    pub turned: u32,
    /// The page reads sideways (90 or 270 to be upright). Not turned:
    /// in a book that is usually a landscape table printed that way.
    #[serde(default)]
    pub sideways: Option<u32>,
    /// A whole spread in one image: where the right page begins (px).
    #[serde(default)]
    pub seam: Option<u32>,
}

/// The pages made from one capture.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Processed {
    pub pages: Vec<FlatPage>,
    /// What was found (None: no outline — the whole capture is one page).
    pub geometry: Option<Spread>,
    /// Why the capture could not be split/flattened, if it could not.
    pub note: Option<String>,
    /// Finger cots removed with AI (with the hands wearing them).
    #[serde(default)]
    pub ai_cots: Option<usize>,
    /// Text lines the pages were levelled by (0: not levelled).
    #[serde(default)]
    pub levelled: usize,
    /// The most a page was turned to its text, degrees.
    #[serde(default)]
    pub level_turned: f32,
    /// Text column sides that set the pages upright.
    #[serde(default)]
    pub level_columns: usize,
}

/// What the checks on a finished page found (see `pagelifter_pages::check`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PageCheck {
    /// Share of the page under glare bands.
    pub glare: f32,
    /// No text read and next to no ink.
    pub blank: bool,
    /// Text sharpness (≈ 0.4 sharp); None with too few words to tell.
    pub sharpness: Option<f32>,
}

impl PageCheck {
    pub fn glare(&self) -> bool {
        self.glare >= pagelifter_pages::check::GLARE
    }
    pub fn soft(&self) -> bool {
        self.sharpness
            .is_some_and(|s| s < pagelifter_pages::check::SOFT)
    }
}

/// Fewest words for a sharpness verdict.
const SHARP_WORDS: usize = 10;

fn check_page(img: &RgbImage, text: &PageText) -> PageCheck {
    let words: Vec<[u32; 4]> = text
        .lines
        .iter()
        .flat_map(|l| &l.words)
        .filter(|w| w.text.chars().filter(|c| c.is_alphanumeric()).count() >= 2)
        .map(|w| [w.bbox.x0, w.bbox.y0, w.bbox.x1, w.bbox.y1])
        .collect();
    PageCheck {
        glare: pagelifter_pages::check::glare(img),
        blank: words.is_empty() && pagelifter_pages::check::blank(img),
        sharpness: if words.len() >= SHARP_WORDS {
            pagelifter_pages::check::sharpness(img, &words)
        } else {
            None
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Pages,
    Text,
}

pub enum ProcEvent {
    Stage {
        id: u64,
        stamp: String,
        stage: Stage,
    },
    /// Pages are ready (text still to come), with ≤ 2048-px previews.
    Pages {
        id: u64,
        stamp: String,
        pages: Arc<Processed>,
        previews: Vec<ColorImage>,
    },
    Done {
        id: u64,
        stamp: String,
        texts: Vec<Arc<PageText>>,
        checks: Vec<PageCheck>,
        /// None when it came from the cache.
        secs: Option<f32>,
    },
    Failed {
        id: u64,
        stamp: String,
        msg: String,
    },
}

#[derive(Serialize, Deserialize)]
struct Cached {
    stamp: String,
    engine: String,
    pages: Processed,
    texts: Vec<PageText>,
    #[serde(default)]
    checks: Vec<PageCheck>,
}

const ENGINE: &str = "pagelift-pages cylinder v7 + supports v4 + cloth step v1 + edge curve v1 + doc-ori + PP-OCRv6 tiny det/small rec + checks v1";

/// Turn a page only when the classifier is this sure (measured ≈ 0.90–0.93
/// on real pages; text-free pages fall well below).
const TURN_SURE: f32 = 0.85;

/// A display copy no larger than 2048 px (the smallest common GPU limit).
fn preview(img: &RgbImage) -> ColorImage {
    let (w, h) = img.dimensions();
    let k = (2048.0 / w.max(h) as f32).min(1.0);
    let s = image::imageops::resize(
        img,
        ((w as f32 * k) as u32).max(1),
        ((h as f32 * k) as u32).max(1),
        image::imageops::FilterType::Triangle,
    );
    ColorImage::from_rgb([s.width() as usize, s.height() as usize], s.as_raw())
}

/// Where the model sees the book on a capture; None (and a line in the log)
/// when it cannot say.
pub(crate) fn find_book(
    model: Result<&mut Fingers, String>,
    img: &RgbImage,
) -> Option<image::GrayImage> {
    match model.and_then(|f| f.find_book(img).map_err(|e| format!("{e:#}"))) {
        Ok(m) => m,
        Err(e) => {
            log::warn!("the book could not be looked for with AI: {e}");
            None
        }
    }
}

/// Making pages takes every core for seconds: this thread, and those it
/// starts, give way to the window, the camera and the microphone. (Linux
/// only: there a priority is a thread's own; elsewhere the system decides.)
pub(crate) fn in_the_background() {
    #[cfg(target_os = "linux")]
    // SAFETY: a plain system call; 0 is the calling thread.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
}

pub fn spawn_worker(ctx: egui::Context) -> (Sender<ProcJob>, Receiver<ProcEvent>) {
    let (jtx, jrx) = crossbeam_channel::unbounded::<ProcJob>();
    let (etx, erx) = crossbeam_channel::unbounded();
    std::thread::Builder::new()
        .name("process".into())
        .spawn(move || {
            in_the_background();
            let mut reader: Option<Result<Reader, String>> = None;
            let mut dewarp: Option<Result<Dewarp, String>> = None;
            let mut fingers: Option<Result<Fingers, String>> = None;
            let mut orientation: Option<Result<Orientation, String>> = None;
            let mut on_gpu = pagelifter_ocr::gpu();
            let fingers_now = || {
                pagelifter_ai::fingers::fingers_id(&pagelifter_ai::fingers::Fingers::default_dir())
            };
            let mut fingers_was = fingers_now();
            // Waiting jobs, one per capture: a newer job for a capture
            // replaces the waiting one in its place in the queue.
            let mut waiting: std::collections::VecDeque<ProcJob> = Default::default();
            loop {
                if waiting.is_empty() {
                    let Ok(job) = jrx.recv() else { return };
                    waiting.push_back(job);
                }
                for job in jrx.try_iter() {
                    match waiting.iter_mut().find(|w| w.id == job.id) {
                        Some(w) => *w = job,
                        None => waiting.push_back(job),
                    }
                }
                let Some(job) = waiting.pop_front() else {
                    continue;
                };
                // LaMa came (or went): the finger models load again.
                if fingers_now() != fingers_was {
                    fingers_was = fingers_now();
                    fingers = None;
                }
                // The graphics card switched on or off: the models load again.
                if pagelifter_ocr::gpu() != on_gpu {
                    on_gpu = pagelifter_ocr::gpu();
                    reader = None;
                    dewarp = None;
                    fingers = None;
                    orientation = None;
                }
                let send = |e: ProcEvent| {
                    let ok = etx.send(e).is_ok();
                    ctx.request_repaint();
                    ok
                };
                if let Some(ok) = from_cache(&job, &send) {
                    if !ok {
                        return;
                    }
                    continue;
                }
                let t0 = Instant::now();
                let models = Models {
                    reader: &mut reader,
                    dewarp: &mut dewarp,
                    fingers: &mut fingers,
                    orientation: &mut orientation,
                };
                // A panic fails this page, not every page after it.
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run(&job, models, &send, t0)
                }))
                .unwrap_or_else(|e| {
                    let what = e
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| e.downcast_ref::<String>().cloned())
                        .unwrap_or_default();
                    // The models may be half way through: load them again.
                    reader = None;
                    dewarp = None;
                    fingers = None;
                    orientation = None;
                    Err(format!("Processing this page crashed ({what})"))
                });
                if let Err(msg) = r
                    && !send(ProcEvent::Failed {
                        id: job.id,
                        stamp: job.stamp,
                        msg,
                    })
                {
                    return;
                }
            }
        })
        .expect("spawn processing worker");
    (jtx, erx)
}

/// Some(still connected) when the cached result for this exact stamp was used.
fn from_cache(job: &ProcJob, send: &dyn Fn(ProcEvent) -> bool) -> Option<bool> {
    let mut c = std::fs::read(job.dir.join("result.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Cached>(&b).ok())
        .filter(|c| base(&c.stamp) == base(&job.stamp) && c.engine == ENGINE)?;
    if c.stamp != job.stamp {
        // Only the look differs: remake the pages from their masters.
        for p in &c.pages.pages {
            let m = job.dir.join(master(&p.file));
            let from = if m.exists() { m } else { job.dir.join(&p.file) };
            let img = image::open(&from).ok()?.to_rgb8();
            write_page(&job.dir, &p.file, &img, job.look, job.px_per_mm).ok()?;
        }
        c.stamp = job.stamp.clone();
        if let Ok(b) = serde_json::to_vec(&c) {
            let _ = std::fs::write(job.dir.join("result.json"), b);
        }
    }
    let previews: Vec<ColorImage> = c
        .pages
        .pages
        .iter()
        .filter_map(|p| image::open(job.dir.join(&p.file)).ok())
        .map(|i| preview(&i.to_rgb8()))
        .collect();
    if previews.len() != c.pages.pages.len() {
        return None;
    }
    Some(
        send(ProcEvent::Pages {
            id: job.id,
            stamp: job.stamp.clone(),
            pages: Arc::new(c.pages),
            previews,
        }) && send(ProcEvent::Done {
            id: job.id,
            stamp: job.stamp.clone(),
            texts: c.texts.into_iter().map(Arc::new).collect(),
            checks: c.checks,
            secs: None,
        }),
    )
}

/// The worker's models, each loaded when first needed.
struct Models<'a> {
    reader: &'a mut Option<Result<Reader, String>>,
    dewarp: &'a mut Option<Result<Dewarp, String>>,
    fingers: &'a mut Option<Result<Fingers, String>>,
    orientation: &'a mut Option<Result<Orientation, String>>,
}

fn run(
    job: &ProcJob,
    models: Models,
    send: &dyn Fn(ProcEvent) -> bool,
    t0: Instant,
) -> Result<(), String> {
    let Models {
        reader,
        dewarp,
        fingers,
        orientation,
    } = models;
    let stage = |stage| {
        send(ProcEvent::Stage {
            id: job.id,
            stamp: job.stamp.clone(),
            stage,
        })
    };
    stage(Stage::Pages);
    // PAGELIFTER_TIMING=1: each step's time on stderr.
    let timing = std::env::var_os("PAGELIFTER_TIMING").is_some();
    let mut lap = Instant::now();
    let mut mark = |what: &str| {
        if timing {
            eprintln!("  {what}: {:.2} s", lap.elapsed().as_secs_f32());
        }
        lap = Instant::now();
    };
    let img = image::open(&job.jpeg).map_err(|e| e.to_string())?.to_rgb8();
    mark("decode");
    let _ = std::fs::remove_dir_all(&job.dir);
    std::fs::create_dir_all(&job.dir).map_err(|e| e.to_string())?;
    // The pages, flattened and cropped — or the whole capture as one page.
    let as_shot = job.output == Output::AsShot;
    // Striped finger cots: removed with AI first, with the hands wearing
    // them; the pages are then found and cut from the cleaned capture.
    let mut ai_note = None;
    // Finding the cots needs no model; the models load only for a capture
    // that has some.
    let cots = if !as_shot && job.paint_out && job.ai_fingers {
        pagelifter_ai::fingers::find_cots(&img)
    } else {
        Vec::new()
    };
    let removed = if !cots.is_empty() {
        match fingers.get_or_insert_with(|| {
            Fingers::load(&Fingers::default_dir()).map_err(|e| format!("{e:#}"))
        }) {
            Ok(f) => match f.remove_cots(&img, cots) {
                Ok(r) => Some(r),
                Err(e) => {
                    ai_note = Some(format!("AI finger removal failed: {e:#}"));
                    None
                }
            },
            Err(e) => {
                ai_note = Some(format!("AI finger removal not available: {e}"));
                None
            }
        }
    } else {
        None
    };
    mark("finger cots");
    let ai_cots = removed.as_ref().map(|r| r.cots.len());
    let (img, finger_mask) = match removed {
        Some(r) => (r.image, Some(r.mask)),
        None => (img, None),
    };
    // The text lines on the capture, for the page model (in the making:
    // only with PAGELIFTER_DEBUG_EDGES set, where they are dumped).
    let text =
        if !as_shot && job.level_lines && std::env::var_os("PAGELIFTER_DEBUG_EDGES").is_some() {
            match reader
                .get_or_insert_with(|| {
                    Reader::load(&Reader::default_dir()).map_err(|e| format!("{e:#}"))
                })
                .as_mut()
            {
                Ok(r) => r.text_curves(&img).unwrap_or_else(|e| {
                    log::warn!("text lines on the capture: {e:#}");
                    Vec::new()
                }),
                Err(_) => Vec::new(),
            }
        } else {
            Vec::new()
        };
    let (images, geometry, note) = if as_shot {
        (vec![img], None, None)
    } else {
        // The book pointed out by the same model as the fingers', should
        // color and brightness leave it in doubt (it takes seconds).
        let mut locate = || {
            let f = fingers.get_or_insert_with(|| {
                Fingers::load(&Fingers::default_dir()).map_err(|e| format!("{e:#}"))
            });
            find_book(f.as_mut().map_err(|e| e.clone()), &img)
        };
        match pagelifter_pages::detect_full(
            &img,
            job.layout,
            job.rectify.as_ref(),
            &job.holders,
            job.spine,
            job.outline.as_ref(),
            finger_mask.as_ref(),
            &text,
            Some(&mut locate),
        ) {
            Ok(s) => {
                // Removed with AI: nothing left to paint over.
                let paint: &[pagelifter_pages::Support] = if job.paint_out && finger_mask.is_none()
                {
                    &s.supports
                } else {
                    &[]
                };
                let pages: Vec<RgbImage> = s
                    .pages
                    .iter()
                    .map(|g| pagelifter_pages::flatten(&img, g, paint, s.rectify.as_ref()))
                    .collect();
                (pages, Some(s), None)
            }
            Err(e) => (vec![img], None, Some(format!("{e:#}"))),
        }
    };
    mark("find and flatten");
    let note = note.or(ai_note);
    // AI flattening refines pages that were flattened (not a whole capture).
    let (images, note) = if job.ai_flatten && geometry.is_some() {
        match dewarp.get_or_insert_with(|| {
            Dewarp::load(&Dewarp::default_dir()).map_err(|e| format!("{e:#}"))
        }) {
            Ok(d) => {
                let mut out = Vec::with_capacity(images.len());
                let mut failed = None;
                for p in images {
                    match d.refine(&p) {
                        Ok(r) => out.push(r),
                        Err(e) => {
                            failed = Some(format!("AI flattening failed: {e:#}"));
                            out.push(p);
                        }
                    }
                }
                (out, failed.or(note))
            }
            Err(e) => (images, Some(format!("AI flattening not available: {e}"))),
        }
    } else {
        (images, note)
    };
    mark("AI flattening");
    // Levelled by the text lines: each page shifted up and down, smoothly,
    // until its lines run level (pagelifter_pages::straighten_text).
    let (mut levelled, mut level_turned, mut level_columns) = (0, 0f32, 0);
    let images = if job.level_lines && geometry.is_some() {
        match reader
            .get_or_insert_with(|| {
                Reader::load(&Reader::default_dir()).map_err(|e| format!("{e:#}"))
            })
            .as_mut()
        {
            Ok(r) => images
                .into_iter()
                .map(|p| match r.text_curves(&p) {
                    Ok(c) => match pagelifter_pages::straighten_text(&p, &c) {
                        Some((out, fix)) => {
                            levelled += fix.lines;
                            if fix.turned.abs() > level_turned.abs() {
                                level_turned = fix.turned;
                            }
                            level_columns += fix.columns;
                            out
                        }
                        None => p,
                    },
                    Err(e) => {
                        log::warn!("text lines: {e:#}");
                        p
                    }
                })
                .collect(),
            Err(e) => {
                log::warn!("text lines: reader not available: {e}");
                images
            }
        }
    } else {
        images
    };
    mark("levelling by the lines");
    // A whole spread: the two pages side by side again. As shot, a book
    // spread's halves are told apart at the middle (for page numbers).
    let (images, seams) = match (&images[..], job.output) {
        ([l, r], Output::Spread) => {
            let (img, seam) = join(l, r);
            (vec![img], vec![Some(seam)])
        }
        ([one], Output::AsShot) if job.layout == Layout::Spread => {
            let seam = one.width() / 2;
            (images, vec![Some(seam)])
        }
        _ => {
            let n = images.len();
            (images, vec![None; n])
        }
    };
    // Upside-down pages are turned; sideways ones only reported. Not as shot.
    let mut turns = vec![(0, None); images.len()];
    let mut images = images;
    if !as_shot
        && let Ok(o) = orientation.get_or_insert_with(|| {
            Orientation::load(&Orientation::default_dir()).map_err(|e| format!("{e:#}"))
        })
    {
        for (k, (img, t)) in images.iter_mut().zip(&mut turns).enumerate() {
            if job.turns.get(k).copied().flatten().is_some() {
                continue; // turned by hand, below
            }
            match o.classify(img) {
                Ok(c) if c.confidence >= TURN_SURE && c.degrees == 180 => {
                    *img = orient::turn(img, 180);
                    t.0 = 180;
                }
                Ok(c) if c.confidence >= TURN_SURE && c.degrees != 0 => t.1 = Some(c.degrees),
                Ok(_) => {}
                Err(e) => log::warn!("page orientation: {e:#}"),
            }
        }
    }
    mark("orientation");
    // Turned by hand: in place of the automatic turn.
    for (k, (img, t)) in images.iter_mut().zip(&mut turns).enumerate() {
        if let Some(d) = job.turns.get(k).copied().flatten() {
            *img = orient::turn(img, d);
            *t = (d, None);
        }
    }
    let mut pages = Vec::new();
    let mut shown = Vec::new();
    for (k, p) in images.iter().enumerate() {
        let file = PathBuf::from(format!("p{}.jpg", k + 1));
        let png = job.dir.join(file.with_extension("png"));
        if job.lossless {
            std::fs::write(&png, encode_png(&DynamicImage::ImageRgb8(p.clone()))?)
                .map_err(|e| e.to_string())?;
        } else {
            let _ = std::fs::remove_file(&png);
        }
        shown.push(preview(
            &write_page(&job.dir, &file, p, job.look, job.px_per_mm)?.to_rgb8(),
        ));
        pages.push(FlatPage {
            file,
            width: p.width(),
            height: p.height(),
            turned: turns[k].0,
            sideways: turns[k].1,
            // Turned round, the right page begins where the left one ended.
            seam: match turns[k].0 {
                0 => seams[k],
                180 => seams[k].map(|s| p.width() - s),
                _ => None, // on its side: no left and right halves
            },
        });
    }
    mark("write pages");
    let processed = Processed {
        pages,
        geometry,
        note,
        ai_cots,
        levelled,
        level_turned,
        level_columns,
    };
    send(ProcEvent::Pages {
        id: job.id,
        stamp: job.stamp.clone(),
        pages: Arc::new(processed.clone()),
        previews: shown,
    });
    // A language whose recogniser is not downloaded yet: the pages are
    // made, the text is read once it is (the Text card offers it).
    let read = job.read_text
        && job
            .language
            .script()
            .is_none_or(pagelifter_ocr::Script::downloaded);
    if !read {
        let texts: Vec<PageText> = images
            .iter()
            .map(|p| PageText {
                width: p.width(),
                height: p.height(),
                lines: Vec::new(),
            })
            .collect();
        return finish(job, processed, texts, &images, t0, send);
    }
    stage(Stage::Text);
    let r = reader
        .get_or_insert_with(|| Reader::load(&Reader::default_dir()).map_err(|e| format!("{e:#}")))
        .as_mut()
        .map_err(|e| format!("text reader not available: {e}"))?;
    r.set_language(job.language).map_err(|e| format!("{e:#}"))?;
    let texts = images
        .iter()
        .map(|p| r.read(p).map_err(|e| format!("{e:#}")))
        .collect::<Result<Vec<_>, _>>()?;
    finish(job, processed, texts, &images, t0, send)
}

/// Checks the pages, keeps the result and says it is done.
fn finish(
    job: &ProcJob,
    processed: Processed,
    texts: Vec<PageText>,
    images: &[RgbImage],
    t0: Instant,
    send: &dyn Fn(ProcEvent) -> bool,
) -> Result<(), String> {
    let checks = images
        .iter()
        .zip(&texts)
        .map(|(p, t)| check_page(p, t))
        .collect();
    let cached = Cached {
        stamp: job.stamp.clone(),
        engine: ENGINE.into(),
        pages: processed,
        texts,
        checks,
    };
    if let Ok(b) = serde_json::to_vec(&cached) {
        let _ = std::fs::write(job.dir.join("result.json"), b);
    }
    send(ProcEvent::Done {
        id: job.id,
        stamp: job.stamp.clone(),
        texts: cached.texts.into_iter().map(Arc::new).collect(),
        checks: cached.checks,
        secs: Some(t0.elapsed().as_secs_f32()),
    });
    Ok(())
}

pub struct ExportPage {
    pub jpeg: PathBuf,
    pub ppi: f32,
    pub text: Option<Arc<PageText>>,
    /// The user's crop of this page (fractions), applied here.
    pub crop: Option<pagelifter_core::Crop>,
    /// Where the page goes in the book's page size (Same size), applied
    /// here when it has no crop of its own.
    pub frame: Option<crate::book_size::Frame>,
}

/// The page scaled and set into the book's page size. What it leaves
/// uncovered continues the paper beside it, row by row, so no seam shows.
pub fn framed(img: &DynamicImage, f: crate::book_size::Frame) -> DynamicImage {
    match img {
        DynamicImage::ImageLuma8(g) => DynamicImage::ImageLuma8(framed_buf(g, f)),
        _ => DynamicImage::ImageRgb8(framed_buf(&img.to_rgb8(), f)),
    }
}

fn framed_buf<P: image::Pixel<Subpixel = u8> + 'static>(
    src: &image::ImageBuffer<P, Vec<u8>>,
    f: crate::book_size::Frame,
) -> image::ImageBuffer<P, Vec<u8>> {
    let (w, h) = (
        ((src.width() as f32 * f.scale).round() as u32).max(1),
        ((src.height() as f32 * f.scale).round() as u32).max(1),
    );
    let scaled = image::imageops::resize(src, w, h, image::imageops::FilterType::CatmullRom);
    let (x0, y0) = (f.at[0].round() as i64, f.at[1].round() as i64);
    let mut out = image::ImageBuffer::<P, Vec<u8>>::new(f.size[0], f.size[1]);
    image::imageops::overlay(&mut out, &scaled, x0, y0);
    let n = P::CHANNEL_COUNT as usize;
    let pad_left = x0 > 0;
    let pad_right = x0 + (w as i64) < f.size[0] as i64;
    if !(pad_left || pad_right || y0 > 0 || y0 + (h as i64) < f.size[1] as i64) {
        return out;
    }
    // Paper level, per channel, of columns `xs` round each row: the light
    // quarter (paper, not print), smoothed down the page.
    const R: i64 = 48;
    let level = |xs: std::ops::Range<u32>| -> Vec<Vec<f32>> {
        let xs = xs.start.min(w - 1)..xs.end.clamp(xs.start.min(w - 1) + 1, w);
        let raw: Vec<Vec<f32>> = (0..h)
            .map(|y| {
                (0..n)
                    .map(|k| {
                        let mut v: Vec<u8> = xs
                            .clone()
                            .map(|x| scaled.get_pixel(x, y).channels()[k])
                            .collect();
                        v.sort_unstable();
                        v[v.len() * 3 / 4] as f32
                    })
                    .collect()
            })
            .collect();
        (0..h as i64)
            .map(|y| {
                let (lo, hi) = ((y - R).max(0) as usize, (y + R).min(h as i64 - 1) as usize);
                (0..n)
                    .map(|k| raw[lo..=hi].iter().map(|r| r[k]).sum::<f32>() / (hi - lo + 1) as f32)
                    .collect()
            })
            .collect()
    };
    // The paper a little way in from each side: past the shadow a page has
    // at its edge (the fold, the cut), before most print.
    const IN: (u32, u32) = (40, 120);
    // Full lift over the outer FULL px of the band, fading out by BAND.
    const BAND: u32 = 56;
    const FULL: u32 = 32;
    let left = level(IN.0..IN.1);
    let right = level(w.saturating_sub(IN.1)..w.saturating_sub(IN.0));
    // The paper's grain beside each side: pixels 8 px apart (past the
    // grain's reach) differ by √2 σ; their median absolute difference,
    // print left out, gives σ without the paper's slower unevenness.
    let grain_of = |xs: std::ops::Range<u32>, lv: &Vec<Vec<f32>>| -> f32 {
        let mut d: Vec<f32> = Vec::new();
        for y in (0..h).step_by(5) {
            let l = lv[y as usize][0];
            for x in xs.clone() {
                let (p, q) = (
                    scaled.get_pixel(x.min(w - 1), y).channels()[0] as f32,
                    scaled.get_pixel((x + 8).min(w - 1), y).channels()[0] as f32,
                );
                if (p - l).abs() < 15.0 && (q - l).abs() < 15.0 {
                    d.push((p - q).abs());
                }
            }
        }
        d.sort_by(f32::total_cmp);
        d.get(d.len() / 2)
            .map_or(0.0, |m| m / 0.6745 / std::f32::consts::SQRT_2)
    };
    let grain_l = grain_of(IN.0..IN.1.min(w), &left);
    let grain_r = grain_of(w.saturating_sub(IN.1)..w.saturating_sub(IN.0), &right);
    // Repeatable noise, σ = 1 (the same page always comes out the same).
    let noise = |x: u32, y: u32| -> f32 {
        let mut v = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
        let mut sum = 0.0;
        for _ in 0..3 {
            v ^= v >> 29;
            v = v.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            v ^= v >> 32;
            sum += (v & 0xFFFF) as f32 / 65535.0 - 0.5;
        }
        sum * 2.0
    };
    // The page's own edge band on a side that gets margin: lifted to the
    // paper's level, more towards the edge, so the shadow there does not
    // become a stripe across the margin. Print keeps its contrast.
    // Its grain is made up too where the page's edge was painted plain.
    for (pad, lv, grain, band) in [
        (pad_left, &left, grain_l, 0..BAND.min(w)),
        (pad_right, &right, grain_r, w.saturating_sub(BAND)..w),
    ] {
        if !pad {
            continue;
        }
        for x in band.clone() {
            let col = level(x..x + 1);
            // This column's own grain, down it, as for the sides.
            let own = {
                let mut d: Vec<f32> = (0..h.saturating_sub(8))
                    .step_by(3)
                    .filter_map(|y| {
                        let l = col[y as usize][0];
                        let p = scaled.get_pixel(x, y).channels()[0] as f32;
                        let q = scaled.get_pixel(x, y + 8).channels()[0] as f32;
                        ((p - l).abs() < 15.0 && (q - l).abs() < 15.0).then_some((p - q).abs())
                    })
                    .collect();
                d.sort_by(f32::total_cmp);
                d.get(d.len() / 2)
                    .map_or(0.0, |m| m / 0.6745 / std::f32::consts::SQRT_2)
            };
            let missing = (grain * grain - own * own).max(0.0).sqrt();
            let from_edge = if band.start == 0 { x } else { w - 1 - x };
            let t = ((BAND - from_edge) as f32 / (BAND - FULL) as f32).min(1.0);
            let (ox, ok) = (
                x as i64 + x0,
                (0..f.size[0] as i64).contains(&(x as i64 + x0)),
            );
            if !ok {
                continue;
            }
            for y in 0..h {
                let oy = y as i64 + y0;
                if !(0..f.size[1] as i64).contains(&oy) {
                    continue;
                }
                let g = missing
                    * t
                    * (0..4)
                        .flat_map(|i| (0..4).map(move |j| (i, j)))
                        .map(|(i, j)| noise(ox as u32 + i, oy as u32 + j))
                        .sum::<f32>()
                    / 4.0;
                let px = out.get_pixel_mut(ox as u32, oy as u32);
                for (k, c) in px.channels_mut().iter_mut().enumerate().take(n) {
                    // Both levels are light quarters: compare middles.
                    let paper = lv[y as usize][k] - 0.674 * grain;
                    let here = col[y as usize][k] - 0.674 * own;
                    let lift = (paper - here).max(0.0) * t;
                    *c = (*c as f32 + lift + g).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    for oy in 0..f.size[1] {
        let sy = (oy as i64 - y0).clamp(0, h as i64 - 1) as usize;
        let inside_y = (oy as i64) >= y0 && (oy as i64) < y0 + h as i64;
        for ox in 0..f.size[0] {
            let sx = ox as i64 - x0;
            let on_left = if sx < 0 {
                true
            } else if sx >= w as i64 {
                false
            } else if !inside_y {
                sx < w as i64 / 2
            } else {
                continue;
            };
            let (fill, grain) = if on_left {
                (&left[sy], grain_l)
            } else {
                (&right[sy], grain_r)
            };
            // The level is the paper's light quarter: its middle lies
            // 0.674 σ below (σ: its grain).
            let mid = 0.674 * grain;
            // Over 4 × 4 pixels, as the paper's grain is (σ stays 1).
            let g = grain
                * (0..4)
                    .flat_map(|i| (0..4).map(move |j| (i, j)))
                    .map(|(i, j)| noise(ox + i, oy + j))
                    .sum::<f32>()
                / 4.0;
            let px = out.get_pixel_mut(ox, oy);
            for (k, c) in px.channels_mut().iter_mut().enumerate().take(n) {
                *c = (fill[k] - mid + g).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// The page as it goes out: cropped by the user, else set into the book's
/// page size, else as made; with its text moved to match.
fn shaped(
    jpeg: &[u8],
    text: Option<&PageText>,
    crop: Option<pagelifter_core::Crop>,
    frame: Option<crate::book_size::Frame>,
) -> anyhow::Result<(Vec<u8>, Option<PageText>)> {
    match (crop, frame) {
        (Some(c), _) => apply_crop(jpeg, text, c),
        (None, Some(f)) => {
            let img = framed(&image::load_from_memory(jpeg)?, f);
            let mut out = Vec::new();
            img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
                &mut out, 92,
            ))?;
            Ok((
                out,
                text.map(|t| t.placed(f.scale, f.at, f.size[0], f.size[1])),
            ))
        }
        (None, None) => Ok((jpeg.to_vec(), text.cloned())),
    }
}

/// The cropped page: its JPEG and its text in the crop's pixels.
fn apply_crop(
    jpeg: &[u8],
    text: Option<&PageText>,
    c: pagelifter_core::Crop,
) -> anyhow::Result<(Vec<u8>, Option<PageText>)> {
    // Grey and black-and-white pages stay one channel.
    let img = image::load_from_memory(jpeg)?;
    let (w, h) = (img.width(), img.height());
    let px = |f: f32, m: u32| ((f.clamp(0.0, 1.0) * m as f32).round() as u32).min(m);
    let (x0, y0, x1, y1) = (px(c[0], w), px(c[1], h), px(c[2], w), px(c[3], h));
    let (cw, ch) = (x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1));
    let part = img.crop_imm(x0, y0, cw, ch);
    let mut out = Vec::new();
    part.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
        &mut out, 92,
    ))?;
    Ok((out, text.map(|t| t.cropped(x0, y0, cw, ch))))
}

/// The JPEG with its resolution set to `ppi` (JFIF density): programs
/// that take images, such as ScanTailor, then know the page's real size.
/// The image data is untouched.
pub fn with_dpi(jpeg: &[u8], ppi: f32) -> Vec<u8> {
    let d = (ppi.round() as u16).max(1).to_be_bytes();
    let mut out = jpeg.to_vec();
    if out.len() > 18 && out[2..4] == [0xFF, 0xE0] && &out[6..11] == b"JFIF\0" {
        out[13] = 1; // dots per inch
        out[14..16].copy_from_slice(&d);
        out[16..18].copy_from_slice(&d);
    } else if out.len() > 2 {
        let app0 = [
            0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0, 1, 2, 1, d[0], d[1], d[0], d[1], 0,
            0,
        ];
        out.splice(2..2, app0);
    }
    out
}

/// A PNG, quickly compressed (pages are large; the time matters more than
/// the last few per cent).
fn encode_png(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    img.write_with_encoder(image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    ))
    .map_err(|e| e.to_string())?;
    Ok(out)
}

/// CRC-32 (ISO-HDLC), as PNG chunks carry.
fn crc32(parts: &[&[u8]]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for b in parts.iter().flat_map(|p| p.iter()) {
        c ^= *b as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// The PNG with its resolution set to `ppi` (a pHYs chunk after the
/// header). The image data is untouched.
pub fn png_with_dpi(png: &[u8], ppi: f32) -> Vec<u8> {
    // Signature (8) + IHDR chunk (4 + 4 + 13 + 4).
    const AFTER_IHDR: usize = 33;
    if png.len() < AFTER_IHDR || &png[12..16] != b"IHDR" {
        return png.to_vec();
    }
    let per_m = ((ppi / 0.0254).round() as u32).to_be_bytes();
    let mut data = Vec::with_capacity(9);
    data.extend_from_slice(&per_m);
    data.extend_from_slice(&per_m);
    data.push(1); // the unit is the metre
    let mut chunk = Vec::with_capacity(21);
    chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
    chunk.extend_from_slice(b"pHYs");
    chunk.extend_from_slice(&data);
    chunk.extend_from_slice(&crc32(&[b"pHYs", &data]).to_be_bytes());
    let mut out = png[..AFTER_IHDR].to_vec();
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&png[AFTER_IHDR..]);
    out
}

/// Writes every page as its own image, in book order (`0001.jpg`, …) with
/// its real resolution, into `dir` (emptied first), for other tools to
/// take over (ScanTailor and the like). With `lossless`, pages kept as PNG
/// go out as PNG (`0001.png`), the colour page as made, before the look.
pub fn spawn_export_images(
    ctx: egui::Context,
    pages: Vec<ExportPage>,
    dir: PathBuf,
    lossless: bool,
) -> Receiver<Result<PathBuf, String>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::Builder::new()
        .name("export-images".into())
        .spawn(move || {
            let run = || -> anyhow::Result<PathBuf> {
                if dir.exists() {
                    std::fs::remove_dir_all(&dir)?;
                }
                std::fs::create_dir_all(&dir)?;
                for (i, p) in pages.iter().enumerate() {
                    let png = p.jpeg.with_extension("png");
                    if lossless && png.exists() {
                        let mut img = image::open(&png)?;
                        if let (None, Some(f)) = (p.crop, p.frame) {
                            img = framed(&img, f);
                        }
                        if let Some(c) = p.crop {
                            let (w, h) = (img.width(), img.height());
                            let px = |f: f32, m: u32| {
                                ((f.clamp(0.0, 1.0) * m as f32).round() as u32).min(m)
                            };
                            let (x0, y0) = (px(c[0], w), px(c[1], h));
                            let (x1, y1) = (px(c[2], w), px(c[3], h));
                            img = img.crop_imm(
                                x0,
                                y0,
                                x1.saturating_sub(x0).max(1),
                                y1.saturating_sub(y0).max(1),
                            );
                        }
                        let bytes = encode_png(&img).map_err(anyhow::Error::msg)?;
                        std::fs::write(
                            dir.join(format!("{:04}.png", i + 1)),
                            png_with_dpi(&bytes, p.ppi),
                        )?;
                        continue;
                    }
                    let j = std::fs::read(&p.jpeg)?;
                    let j = shaped(&j, None, p.crop, p.frame)?.0;
                    std::fs::write(dir.join(format!("{:04}.jpg", i + 1)), with_dpi(&j, p.ppi))?;
                }
                Ok(dir.clone())
            };
            let _ = tx.send(run().map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        })
        .expect("spawn image export");
    rx
}

/// Writes the searchable PDF on a thread; the result arrives on the channel.
pub fn spawn_export(
    ctx: egui::Context,
    title: String,
    pages: Vec<ExportPage>,
    out: PathBuf,
) -> Receiver<Result<PathBuf, String>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::Builder::new()
        .name("export".into())
        .spawn(move || {
            let run = || -> anyhow::Result<PathBuf> {
                let mut made: Vec<(Vec<u8>, Option<PageText>)> = Vec::new();
                for p in &pages {
                    let j = std::fs::read(&p.jpeg)?;
                    made.push(shaped(&j, p.text.as_deref(), p.crop, p.frame)?);
                }
                let doc: Vec<pagelifter_export::Page> = pages
                    .iter()
                    .zip(&made)
                    .map(|(p, (j, t))| pagelifter_export::Page {
                        jpeg: j,
                        ppi: p.ppi,
                        text: t.as_ref(),
                    })
                    .collect();
                let bytes = pagelifter_export::searchable_pdf(&title, &doc)?;
                if let Some(d) = out.parent() {
                    std::fs::create_dir_all(d)?;
                }
                let tmp = out.with_extension("pdf.tmp");
                std::fs::write(&tmp, bytes)?;
                std::fs::rename(&tmp, &out)?;
                Ok(out.clone())
            };
            let _ = tx.send(run().map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        })
        .expect("spawn export");
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page set into a wider book page: the margin continues its paper
    /// (level and grain), and its print is all there.
    #[test]
    fn a_page_set_into_the_book_page_keeps_its_print_and_paper() {
        let mut v = 12345u32;
        let mut img = RgbImage::from_fn(400, 600, |_, _| {
            v = v.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let g = 220 + ((v >> 16) % 7) as u8 - 3; // paper with grain
            image::Rgb([g, g, g - 6])
        });
        for y in 100..500 {
            for x in 150..380 {
                if (y / 6) % 2 == 0 {
                    img.put_pixel(x, y, image::Rgb([30, 30, 30])); // lines of print
                }
            }
        }
        let f = crate::book_size::Frame {
            scale: 1.0,
            size: [480, 600],
            at: [80.0, 0.0], // a right page: outer edge right, margin left
        };
        let out = framed(&DynamicImage::ImageRgb8(img.clone()), f).to_rgb8();
        assert_eq!(out.dimensions(), (480, 600));
        // The print is where it was, moved by the margin.
        for y in (100..500).step_by(12) {
            assert!(out.get_pixel(150 + 80, y)[0] < 60);
        }
        // The margin: the paper's level and grain, no line where it meets.
        let col = |x: u32| -> (f32, f32) {
            let v: Vec<f32> = (0..600).map(|y| out.get_pixel(x, y)[0] as f32).collect();
            let m = v.iter().sum::<f32>() / v.len() as f32;
            let sd = (v.iter().map(|a| (a - m) * (a - m)).sum::<f32>() / v.len() as f32).sqrt();
            (m, sd)
        };
        for x in [10, 40, 78, 80, 84, 100, 120] {
            let (m, sd) = col(x);
            assert!((m - 220.0).abs() < 2.0, "column {x}: {m}");
            assert!(sd > 0.8 && sd < 4.0, "column {x}: grain {sd}");
        }
        assert!(
            out.get_pixel(20, 300)[2] < out.get_pixel(20, 300)[0],
            "keeps its tint"
        );
    }

    #[test]
    fn a_crop_cuts_the_image() {
        let img = RgbImage::from_pixel(200, 100, image::Rgb([255, 255, 255]));
        let mut j = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut j, 90)
            .encode_image(&img)
            .unwrap();
        let (out, t) = apply_crop(&j, None, [0.25, 0.1, 0.75, 0.9]).unwrap();
        let o = image::load_from_memory(&out).unwrap();
        assert_eq!((o.width(), o.height()), (100, 80));
        assert!(t.is_none());
    }

    #[test]
    fn a_png_gets_its_resolution_and_stays_readable() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(40, 30, |x, y| {
            image::Rgb([x as u8 * 6, y as u8 * 8, 100])
        }));
        let png = png_with_dpi(&encode_png(&img).unwrap(), 347.0);
        assert_eq!(&png[37..41], b"pHYs");
        let per_m = u32::from_be_bytes(png[41..45].try_into().unwrap());
        assert_eq!(per_m, (347.0f32 / 0.0254).round() as u32);
        assert_eq!(png[49], 1);
        // Every chunk's CRC checks: the decoder accepts it, pixels unchanged.
        let back = image::load_from_memory(&png).unwrap();
        assert_eq!(back.to_rgb8(), img.to_rgb8());
        assert_eq!(crc32(&[b"IEND"]), 0xAE42_6082);
    }

    #[test]
    fn the_resolution_is_written_and_the_image_kept() {
        let img = RgbImage::from_pixel(40, 30, image::Rgb([200, 100, 50]));
        let mut j = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut j, 90)
            .encode_image(&img)
            .unwrap();
        // With a JFIF header, and (as some cameras write) without one.
        let mut bare = j.clone();
        if bare[2..4] == [0xFF, 0xE0] {
            let len = u16::from_be_bytes([bare[4], bare[5]]) as usize;
            bare.drain(2..4 + len);
        }
        for src in [j, bare] {
            let out = with_dpi(&src, 265.4);
            assert_eq!(&out[6..11], b"JFIF\0");
            assert_eq!(out[13], 1, "dots per inch");
            assert_eq!(u16::from_be_bytes([out[14], out[15]]), 265);
            assert_eq!(u16::from_be_bytes([out[16], out[17]]), 265);
            assert_eq!(
                image::load_from_memory(&out)
                    .unwrap()
                    .to_rgb8()
                    .dimensions(),
                (40, 30)
            );
        }
    }

    #[test]
    fn a_whole_spread_is_both_pages_side_by_side() {
        let l = RgbImage::from_pixel(100, 140, image::Rgb([230, 225, 215]));
        let r = RgbImage::from_pixel(90, 150, image::Rgb([240, 235, 225]));
        let (s, seam) = join(&l, &r);
        assert_eq!((s.width(), s.height(), seam), (190, 150, 100));
        assert_eq!(
            s.get_pixel(50, 2).0,
            [230, 225, 215],
            "short page filled with its paper"
        );
        assert_eq!(s.get_pixel(150, 75).0, [240, 235, 225]);
    }
}
