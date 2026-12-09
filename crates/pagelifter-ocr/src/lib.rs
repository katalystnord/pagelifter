//! PP-OCRv6 text reader for whole pages: pixels in, lines and words out.
//!
//! ⚑⚑ PORTED FROM PLOTTRACER (`ui/electron-ocr-paddle.cjs`, v2.7), NOT REDESIGNED.
//! Every number below (the 64 px detection floor, 4000 px ceiling, the
//! 0.3 / 0.6 / 1.5 box thresholds, the 48 px recognition height, mid-grey
//! padding, the OpenCV-exact bilinear resize) is PaddleX 3.x's default as
//! PlotTracer measured it. Changing one is a new measurement, not a tidy-up.
//!
//! Departures from PlotTracer, because PageLifter reads pages, not chart labels:
//! no white pad and no "one row = one line" merge (those exist for tight label
//! crops); detector boxes are read one by one.
//!
//! ⚑ Swedish å ä ö are a hard requirement; the dictionary contains them and
//! `tests/swedish.rs` checks they come back.

use std::path::Path;

use anyhow::{Context, Result, bail};
use image::RgbImage;
use ort::session::Session;
use ort::value::Tensor;
use serde::{Deserialize, Serialize};

const DET_LIMIT_SIDE: usize = 64;
const DET_MAX_SIDE: usize = 4000;
const DET_THRESH: f32 = 0.3;
const DET_BOX_THRESH: f32 = 0.6;
const DET_UNCLIP: f32 = 1.5;
const DET_MIN_SIZE: i64 = 3;
const DET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const DET_STD: [f32; 3] = [0.229, 0.224, 0.225];
const REC_HEIGHT: usize = 48;
const REC_MIN_WIDTH: usize = 320;
const REC_MAX_WIDTH: usize = 3200;
/// ⚑ Lines read with less mean confidence are dropped: they are illustration
/// texture read as text. Measured 2026-12-04 on a book page (small rec): all
/// 7 junk lines 0.19–0.58 (`芝`, `RRUATN?`, `NXNXAN`), every real line ≥ 0.755.
const MIN_LINE_CONFIDENCE: f32 = 0.6;

/// Axis-aligned box in image pixels, `x1`/`y1` exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BBox {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

/// A rotated rectangle in image pixels: top-left, top-right, bottom-right,
/// bottom-left. The top edge runs along the text, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quad(pub [[f32; 2]; 4]);

impl Quad {
    fn bounds(pts: &[[f32; 2]], w: u32, h: u32) -> BBox {
        let f = |v: f32, m: u32| v.round().clamp(0.0, m as f32) as u32;
        let min = |i: usize| pts.iter().map(|p| p[i]).fold(f32::MAX, f32::min);
        let max = |i: usize| pts.iter().map(|p| p[i]).fold(f32::MIN, f32::max);
        BBox {
            x0: f(min(0), w),
            y0: f(min(1), h),
            x1: f(max(0), w),
            y1: f(max(1), h),
        }
    }
    fn bbox(&self, w: u32, h: u32) -> BBox {
        Self::bounds(&self.0, w, h)
    }
    /// Baseline angle in degrees, clockwise in image coordinates.
    pub fn angle_deg(&self) -> f32 {
        let [tl, tr, ..] = self.0;
        (tr[1] - tl[1]).atan2(tr[0] - tl[0]).to_degrees()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    /// Mean character probability, 0..1.
    pub confidence: f32,
    pub bbox: BBox,
    pub quad: Quad,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Line {
    pub text: String,
    pub confidence: f32,
    pub bbox: BBox,
    pub quad: Quad,
    pub words: Vec<Word>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PageText {
    pub width: u32,
    pub height: u32,
    pub lines: Vec<Line>,
}

impl PageText {
    /// The text of the part (x, y, w, h) of the page, in that part's pixels:
    /// words whose centre lies inside are kept (and their lines).
    pub fn cropped(&self, x: u32, y: u32, w: u32, h: u32) -> PageText {
        let (fx, fy) = (x as f32, y as f32);
        let inside = |q: &Quad| {
            let cx = q.0.iter().map(|p| p[0]).sum::<f32>() / 4.0 - fx;
            let cy = q.0.iter().map(|p| p[1]).sum::<f32>() / 4.0 - fy;
            cx >= 0.0 && cy >= 0.0 && cx < w as f32 && cy < h as f32
        };
        let shift = |q: &Quad| Quad(q.0.map(|p| [p[0] - fx, p[1] - fy]));
        let lines = self
            .lines
            .iter()
            .filter_map(|l| {
                let words: Vec<Word> = l
                    .words
                    .iter()
                    .filter(|wd| inside(&wd.quad))
                    .map(|wd| {
                        let quad = shift(&wd.quad);
                        Word {
                            text: wd.text.clone(),
                            confidence: wd.confidence,
                            bbox: quad.bbox(w, h),
                            quad,
                        }
                    })
                    .collect();
                if words.is_empty() {
                    return None;
                }
                let quad = if words.len() == l.words.len() {
                    shift(&l.quad)
                } else {
                    // Part of the line: its words' extent.
                    let (a, b) = (words[0].quad.0, words[words.len() - 1].quad.0);
                    Quad([a[0], b[1], b[2], a[3]])
                };
                Some(Line {
                    text: words
                        .iter()
                        .map(|w| w.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                    confidence: l.confidence,
                    bbox: quad.bbox(w, h),
                    quad,
                    words,
                })
            })
            .collect();
        PageText {
            width: w,
            height: h,
            lines,
        }
    }

    /// The text of the page scaled by `scale` and put at `at` in a page of
    /// `w` × `h`: words whose centre falls outside it are dropped.
    pub fn placed(&self, scale: f32, at: [f32; 2], w: u32, h: u32) -> PageText {
        let move_q = |q: &Quad| Quad(q.0.map(|p| [p[0] * scale + at[0], p[1] * scale + at[1]]));
        let moved = PageText {
            width: w,
            height: h,
            lines: self
                .lines
                .iter()
                .map(|l| Line {
                    quad: move_q(&l.quad),
                    words: l
                        .words
                        .iter()
                        .map(|wd| Word {
                            quad: move_q(&wd.quad),
                            ..wd.clone()
                        })
                        .collect(),
                    ..l.clone()
                })
                .collect(),
        };
        moved.cropped(0, 0, w, h)
    }

    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// ⚑ ONE ONNX Runtime environment per process: ORT refuses a second one
/// ("only one environment is allowed per process"), so every `Reader` shares
/// this. Found by the app test that opens two windows in one process.
pub fn environment() -> Result<ort::environment::Environment> {
    static ENV: std::sync::OnceLock<Result<ort::environment::Environment, String>> =
        std::sync::OnceLock::new();
    ENV.get_or_init(|| ort::init().build().map_err(|e| format!("onnxruntime: {e}")))
        .clone()
        .map_err(anyhow::Error::msg)
}

/// Run the models on the graphics card (WebGPU: Vulkan, Direct3D 12 or
/// Metal) where one is found; the CPU otherwise. Read when a model loads.
static GPU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Sets whether models loaded from now on use the graphics card.
pub fn set_gpu(on: bool) {
    GPU.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn gpu() -> bool {
    GPU.load(std::sync::atomic::Ordering::Relaxed) || std::env::var_os("PL_GPU").is_some()
}

/// Why the graphics card could not be used, when it was asked for and not
/// found (the models then run on the CPU).
static GPU_FAILED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn gpu_failed() -> Option<String> {
    GPU_FAILED.lock().ok()?.clone()
}

/// Loads a model for `env`: on the graphics card when [`gpu`] is on and
/// one is found, else on the CPU (and [`gpu_failed`] says why).
pub fn session(env: &ort::environment::Environment, p: &Path) -> Result<Session> {
    let cpu = || -> Result<Session> {
        Session::builder(env)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .commit_from_file(p)
            .map_err(|e| anyhow::anyhow!("{}: {e}", p.display()))
    };
    if !gpu() {
        return cpu();
    }
    let on_gpu = Session::builder(env)
        .map_err(|e| anyhow::anyhow!("{e}"))
        .and_then(|b| {
            b.with_execution_providers([ort::ep::WebGPU::default().build().error_on_failure()])
                .map_err(|e| anyhow::anyhow!("{e}"))
        })
        .and_then(|mut b| b.commit_from_file(p).map_err(|e| anyhow::anyhow!("{e}")));
    match on_gpu {
        Ok(s) => {
            if let Ok(mut f) = GPU_FAILED.lock() {
                *f = None;
            }
            Ok(s)
        }
        Err(e) => {
            log::warn!("graphics card not used for {}: {e:#}", p.display());
            if let Ok(mut f) = GPU_FAILED.lock() {
                *f = Some(format!("{e:#}"));
            }
            cpu()
        }
    }
}

pub struct Reader {
    _env: ort::environment::Environment,
    det: Session,
    rec: Session,
    /// Output class → character; index 0 is the CTC blank.
    chars: Vec<String>,
    /// The recogniser for another script, while its language is chosen:
    /// its name, model and dictionary (used in place of `rec`/`chars`).
    other: Option<(&'static str, Session, Vec<String>)>,
    /// Classes the decoder may choose (blank always allowed).
    allowed: Vec<bool>,
    language: Language,
}

/// The language of the text. The user sets one per reading; each language
/// is the set of characters its text may contain. The recogniser's dictionary
/// spans many scripts, and on a Swedish page its near-misses are look-alikes
/// from other languages (â ā ă for å/ä, õ ō for ö); choosing only among the
/// language's characters picks the best *plausible* one at each step.
///
/// ⚑ Measured 2026-12-04 on a glossy Swedish magazine spread (ScanMax, default
/// height): 16 look-alike errors unconstrained (ā×5 õ×3 â×2 ă×2 ō ô í à);
/// with Swedish 15 fixed, none worse.
///
/// To add a language: a variant, its label, its extra letters below. Every
/// letter must be in the recogniser's dictionary (a test checks). Scripts it
/// does not have (Cyrillic, Arabic, Korean; Greek only in part) need another
/// recogniser.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    Swedish,
    English,
    Danish,
    Norwegian,
    Finnish,
    Icelandic,
    German,
    Dutch,
    French,
    Spanish,
    Italian,
    Portuguese,
    Polish,
    Czech,
    Chinese,
    Japanese,
    Russian,
    Ukrainian,
    Belarusian,
    Bulgarian,
    Serbian,
    Greek,
    Korean,
    /// No limit: every character the recogniser knows.
    Any,
}

/// A recogniser for a script the main one lacks, downloaded when a language
/// needs it (PP-OCRv5, Apache-2.0; see models/pp-ocrv6/NOTICE).
pub struct Script {
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
    file: &'static str,
    /// Its dictionary, as code points (index 0 = CTC blank).
    chars: &'static str,
}

/// Russian, Ukrainian, Belarusian, Bulgarian, Serbian and the other Cyrillic
/// languages (measured 2026-12-08: Ukrainian ї read right, where the East
/// Slavic model read й).
pub const CYRILLIC: Script = Script {
    name: "Cyrillic",
    url: "https://huggingface.co/PaddlePaddle/cyrillic_PP-OCRv5_mobile_rec_onnx/resolve/\
          2cef88145434beb8afa9dd82d77d799eb1ad7b29/inference.onnx",
    sha256: "5371ee1ddaa7983cc62d0818d99e982b6804638c85e4f960d59a574094e172e5",
    bytes: 8_048_799,
    file: "cyrillic_PP-OCRv5_mobile_rec.onnx",
    chars: include_str!("../../../models/pp-ocrv6/cyrillic-chars.json"),
};

pub const KOREAN: Script = Script {
    name: "Korean",
    url: "https://huggingface.co/PaddlePaddle/korean_PP-OCRv5_mobile_rec_onnx/resolve/\
          5c6f574b8e2230adf4287b33e736d71b9fabd28e/inference.onnx",
    sha256: "92f0b7785e64fc9090106a241cf4c1eb97472824558272751b88a2a4476d3a08",
    bytes: 13_418_787,
    file: "korean_PP-OCRv5_mobile_rec.onnx",
    chars: include_str!("../../../models/pp-ocrv6/korean-chars.json"),
};

pub const GREEK: Script = Script {
    name: "Greek",
    url: "https://huggingface.co/PaddlePaddle/el_PP-OCRv5_mobile_rec_onnx/resolve/\
          8152b89d2ee0e1d4c92decab75fe75e5e3d836b6/inference.onnx",
    sha256: "2acf17fcaea2bc81b878e311e6263b8885f48bb03796f75f9f30ed3242bbaa6d",
    bytes: 7_808_735,
    file: "el_PP-OCRv5_mobile_rec.onnx",
    chars: include_str!("../../../models/pp-ocrv6/greek-chars.json"),
};

impl Script {
    /// Where it is kept once downloaded (the user's data folder).
    pub fn path(&self) -> Option<std::path::PathBuf> {
        directories::ProjectDirs::from("", "", "PageLifter")
            .map(|d| d.data_dir().join("models").join(self.file))
    }

    pub fn downloaded(&self) -> bool {
        self.path().is_some_and(|p| p.exists())
    }
}

impl Language {
    pub const ALL: [Language; 24] = [
        Language::Swedish,
        Language::English,
        Language::Danish,
        Language::Norwegian,
        Language::Finnish,
        Language::Icelandic,
        Language::German,
        Language::Dutch,
        Language::French,
        Language::Spanish,
        Language::Italian,
        Language::Portuguese,
        Language::Polish,
        Language::Czech,
        Language::Chinese,
        Language::Japanese,
        Language::Russian,
        Language::Ukrainian,
        Language::Belarusian,
        Language::Bulgarian,
        Language::Serbian,
        Language::Greek,
        Language::Korean,
        Language::Any,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Language::Swedish => "Swedish",
            Language::English => "English",
            Language::Danish => "Danish",
            Language::Norwegian => "Norwegian",
            Language::Finnish => "Finnish",
            Language::Icelandic => "Icelandic",
            Language::German => "German",
            Language::Dutch => "Dutch",
            Language::French => "French",
            Language::Spanish => "Spanish",
            Language::Italian => "Italian",
            Language::Portuguese => "Portuguese",
            Language::Polish => "Polish",
            Language::Czech => "Czech",
            Language::Chinese => "Chinese",
            Language::Japanese => "Japanese",
            Language::Russian => "Russian",
            Language::Ukrainian => "Ukrainian",
            Language::Belarusian => "Belarusian",
            Language::Bulgarian => "Bulgarian",
            Language::Serbian => "Serbian (Cyrillic)",
            Language::Greek => "Greek",
            Language::Korean => "Korean",
            Language::Any => "Any (no limit)",
        }
    }

    /// Letters beyond ASCII. Swedish includes Sámi á (place names) and the
    /// loan letters é ü; most others take é for loan words.
    fn extra_letters(self) -> &'static str {
        match self {
            Language::Swedish => "åäöÅÄÖéÉüÜáÁ",
            Language::English => "éÉ",
            Language::Danish | Language::Norwegian => "æøåÆØÅéÉóÓôÔüÜ",
            Language::Finnish => "äöåÄÖÅšžŠŽéÉ",
            Language::Icelandic => "áéíóúýþæöðÁÉÍÓÚÝÞÆÖÐ",
            Language::German => "äöüßÄÖÜéÉ",
            Language::Dutch => "éëïóöüèêáÉËÏÓÖÜÈÊÁ",
            Language::French => "àâæçéèêëîïôœùûüÿÀÂÆÇÉÈÊËÎÏÔŒÙÛÜŸ",
            Language::Spanish => "áéíóúüñÁÉÍÓÚÜÑ¿",
            Language::Italian => "àèéìíîòóùúÀÈÉÌÍÎÒÓÙÚ",
            Language::Portuguese => "áâãàçéêíóôõúüÁÂÃÀÇÉÊÍÓÔÕÚÜ",
            Language::Polish => "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ",
            Language::Czech => "áčďéěíňóřšťúůýžÁČĎÉĚÍŇÓŘŠŤÚŮÝŽ",
            Language::Chinese
            | Language::Japanese
            | Language::Russian
            | Language::Ukrainian
            | Language::Belarusian
            | Language::Bulgarian
            | Language::Serbian
            | Language::Greek
            | Language::Korean
            | Language::Any => "",
        }
    }

    pub fn allows(self, c: char) -> bool {
        let cjk = |c: char| {
            matches!(c, '\u{3000}'..='\u{303F}' // CJK punctuation
                | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' // ideographs
                | '\u{FF00}'..='\u{FFEF}') // full-width forms
        };
        let kana = |c: char| matches!(c, '\u{3040}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}');
        c.is_ascii_graphic()
            || c == ' '
            || "–—«»‘’“”•·°§½¼¾×÷±€£©®™…′″".contains(c)
            || self.extra_letters().contains(c)
            || match self {
                Language::Any => true,
                Language::Chinese => cjk(c),
                Language::Japanese => cjk(c) || kana(c),
                Language::Russian
                | Language::Ukrainian
                | Language::Belarusian
                | Language::Bulgarian
                | Language::Serbian => matches!(c, '\u{0400}'..='\u{04FF}' | '№'),
                Language::Greek => matches!(c, '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}'),
                Language::Korean => matches!(c,
                    '\u{AC00}'..='\u{D7AF}' | '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}'
                    | '\u{3000}'..='\u{303F}'),
                _ => false,
            }
    }

    /// The recogniser this language needs beyond the main one.
    pub fn script(self) -> Option<&'static Script> {
        match self {
            Language::Russian
            | Language::Ukrainian
            | Language::Belarusian
            | Language::Bulgarian
            | Language::Serbian => Some(&CYRILLIC),
            Language::Greek => Some(&GREEK),
            Language::Korean => Some(&KOREAN),
            _ => None,
        }
    }

    /// Every character the language names outright (for the dictionary test).
    #[cfg(test)]
    fn named(self) -> String {
        format!("{}–—«»‘’“”•·°§½¼¾×÷±€£©®™…′″", self.extra_letters())
    }
}

impl Reader {
    /// Loads `det.onnx`, `rec.onnx` and `rec-chars.json` from `dir`.
    pub fn load(dir: &Path) -> Result<Self> {
        let env = environment()?;
        let session = |name: &str| -> Result<Session> {
            let p = dir.join(name);
            session(&env, &p)
        };
        let chars =
            Self::chars_of(&std::fs::read(dir.join("rec-chars.json")).context("rec-chars.json")?)?;
        let language = Language::Swedish;
        let allowed = Self::mask(&chars, language);
        Ok(Self {
            allowed,
            language,
            det: session("det.onnx")?,
            rec: session("rec.onnx")?,
            _env: env,
            chars,
            other: None,
        })
    }

    /// A dictionary file (code points) as output class → character.
    fn chars_of(json: &[u8]) -> Result<Vec<String>> {
        let cps: Vec<u32> = serde_json::from_slice(json)?;
        Ok(cps
            .iter()
            .map(|&c| match c {
                0 => String::new(),
                // One-character unit signs spelled out (PlotTracer): ℃ ℉ K Å.
                0x2103 => "°C".into(),
                0x2109 => "°F".into(),
                0x212A => "K".into(),
                0x212B => "Å".into(),
                c => char::from_u32(c).map(String::from).unwrap_or_default(),
            })
            .collect())
    }

    fn mask(chars: &[String], a: Language) -> Vec<bool> {
        chars
            .iter()
            .enumerate()
            .map(|(i, s)| i == 0 || (!s.is_empty() && s.chars().all(|c| a.allows(c))))
            .collect()
    }

    pub fn language(&self) -> Language {
        self.language
    }

    /// The language to read (default Swedish): limits the characters output.
    /// A language of another script reads with its own recogniser, which
    /// must have been downloaded ([`Script::path`]).
    pub fn set_language(&mut self, a: Language) -> Result<()> {
        match a.script() {
            None => self.other = None,
            Some(s) if self.other.as_ref().is_some_and(|o| o.0 == s.name) => {}
            Some(s) => {
                let p = s.path().filter(|p| p.exists()).with_context(|| {
                    format!(
                        "{} needs the {} text recogniser: download it in the Text card",
                        a.label(),
                        s.name
                    )
                })?;
                let sess = session(&self._env, &p)?;
                self.other = Some((s.name, sess, Self::chars_of(s.chars.as_bytes())?));
            }
        }
        self.language = a;
        let chars = self.other.as_ref().map_or(&self.chars, |o| &o.2);
        self.allowed = Self::mask(chars, a);
        Ok(())
    }

    /// The models shipped in the repository (`models/pp-ocrv6`), or the
    /// directory named by `PAGELIFTER_OCR_MODELS`.
    pub fn default_dir() -> std::path::PathBuf {
        if let Ok(d) = std::env::var("PAGELIFTER_OCR_MODELS") {
            return d.into();
        }
        // Next to the executable first (installed), then the source tree.
        if let Ok(exe) = std::env::current_exe()
            && let Some(d) = exe.parent().map(|p| p.join("models/pp-ocrv6"))
            && d.join("det.onnx").exists()
        {
            return d;
        }
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/pp-ocrv6")
    }

    /// Reads a whole page.
    pub fn read(&mut self, img: &RgbImage) -> Result<PageText> {
        let (w, h) = (img.width() as usize, img.height() as usize);
        if w == 0 || h == 0 {
            bail!("empty image");
        }
        let bgr: Vec<u8> = img.pixels().flat_map(|p| [p[2], p[1], p[0]]).collect();
        let boxes = self.detect(&bgr, w, h)?;
        let mut lines = Vec::new();
        for band in boxes {
            let (lw, lh, crop) = straighten(&bgr, w, h, &band);
            let (picked, to_x) = self.recognise(&crop, lw, lh)?;
            let picked = restore_spaces(picked, &crop, lw, lh, &to_x);
            let text: String = picked.iter().map(|c| c.ch.as_str()).collect();
            let text = text.trim().to_string();
            if text.is_empty() {
                continue;
            }
            let (iw, ih) = (w as u32, h as u32);
            let mut words = Vec::new();
            let mut run: Vec<&Picked> = Vec::new();
            let flush = |run: &mut Vec<&Picked>, words: &mut Vec<Word>| {
                if run.is_empty() {
                    return;
                }
                let t: String = run.iter().map(|c| c.ch.as_str()).collect();
                let conf = run.iter().map(|c| c.p).sum::<f32>() / run.len() as f32;
                let a = to_x(run[0].t);
                let b = to_x(run[run.len() - 1].t + 1).max(a + 1.0);
                let quad = band.quad(a, b);
                words.push(Word {
                    text: t,
                    confidence: conf,
                    bbox: quad.bbox(iw, ih),
                    quad,
                });
                run.clear();
            };
            for c in &picked {
                // Words end at spaces only. PlotTracer also split on long
                // time gaps (for chart axes); on pages that cut letter-spaced
                // capitals apart (`W ORKSHOP`), and `restore_spaces` already
                // puts real word gaps back.
                if c.ch.trim().is_empty() {
                    flush(&mut run, &mut words);
                } else {
                    run.push(c);
                }
            }
            flush(&mut run, &mut words);
            let confidence =
                words.iter().map(|w| w.confidence).sum::<f32>() / words.len().max(1) as f32;
            if confidence < MIN_LINE_CONFIDENCE {
                continue;
            }
            lines.push(Line {
                text,
                confidence,
                bbox: band.bbox(iw, ih),
                quad: band.quad(0.0, band.len()),
                words,
            });
        }
        Ok(PageText {
            width: w as u32,
            height: h as u32,
            lines: reading_order(lines),
        })
    }

    /// Runs the detector: its text probability map and the map's size.
    fn det_map(&mut self, bgr: &[u8], w: usize, h: usize) -> Result<(Vec<f32>, usize, usize)> {
        let mut ratio = if w.min(h) < DET_LIMIT_SIDE {
            DET_LIMIT_SIDE as f64 / w.min(h) as f64
        } else {
            1.0
        };
        let mut rh = (h as f64 * ratio) as usize;
        let mut rw = (w as f64 * ratio) as usize;
        if rh.max(rw) > DET_MAX_SIDE {
            ratio = DET_MAX_SIDE as f64 / rh.max(rw) as f64;
            rh = (rh as f64 * ratio) as usize;
            rw = (rw as f64 * ratio) as usize;
        }
        let r32 = |v: usize| (((v as f64 / 32.0).round() as usize) * 32).max(32);
        let (rh, rw) = (r32(rh), r32(rw));
        let resized = if (rw, rh) == (w, h) {
            bgr.to_vec()
        } else {
            resize_u8(bgr, w, h, rw, rh)
        };
        let plane = rw * rh;
        let mut t = vec![0f32; 3 * plane];
        for p in 0..plane {
            for c in 0..3 {
                t[c * plane + p] = (resized[p * 3 + c] as f32 / 255.0 - DET_MEAN[c]) / DET_STD[c];
            }
        }
        let input = Tensor::from_array(([1usize, 3, rh, rw], t))?;
        let out = self.det.run(ort::inputs![input])?;
        let (_, pred) = out[0].try_extract_tensor::<f32>()?;
        Ok((pred.to_vec(), rw, rh))
    }

    /// The centre lines of the page's straight-running text lines, in image
    /// pixels, as one point per detector column (left to right). For
    /// straightening a flattened page: each should be a level line.
    ///
    /// Only long lines (≥ 8 × their height, within 20° of level) are kept;
    /// each point is the probability-weighted middle of the line's column.
    pub fn text_curves(&mut self, img: &RgbImage) -> Result<Vec<Vec<[f32; 2]>>> {
        let (w, h) = (img.width() as usize, img.height() as usize);
        if w == 0 || h == 0 {
            bail!("empty image");
        }
        let bgr: Vec<u8> = img.pixels().flat_map(|p| [p[2], p[1], p[0]]).collect();
        let (pred, rw, rh) = self.det_map(&bgr, w, h)?;
        let (sx, sy) = (w as f32 / rw as f32, h as f32 / rh as f32);
        let mut seen = vec![false; rw * rh];
        let (mut stack, mut pts) = (Vec::new(), Vec::new());
        let mut curves = Vec::new();
        for start in 0..rw * rh {
            if seen[start] || pred[start] <= DET_THRESH {
                continue;
            }
            pts.clear();
            seen[start] = true;
            stack.push(start);
            while let Some(p) = stack.pop() {
                let (px, py) = ((p % rw) as i64, (p / rw) as i64);
                pts.push((px, py));
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (px + dx, py + dy);
                    if nx < 0 || ny < 0 || nx >= rw as i64 || ny >= rh as i64 {
                        continue;
                    }
                    let q = ny as usize * rw + nx as usize;
                    if !seen[q] && pred[q] > DET_THRESH {
                        seen[q] = true;
                        stack.push(q);
                    }
                }
            }
            if pts.len() < 20 {
                continue;
            }
            let r = min_area_rect(&convex_hull(&pts));
            if r.len < 8.0 * r.hgt.max(1.0) || r.u[1].abs() > 0.34 {
                continue;
            }
            let x0 = pts.iter().map(|p| p.0).min().unwrap();
            let x1 = pts.iter().map(|p| p.0).max().unwrap();
            let n = (x1 - x0 + 1) as usize;
            let mut acc = vec![(0f32, 0f32, 0u32); n];
            for &(x, y) in &pts {
                let wgt = pred[y as usize * rw + x as usize] - DET_THRESH;
                let a = &mut acc[(x - x0) as usize];
                a.0 += wgt * y as f32;
                a.1 += wgt;
                a.2 += 1;
            }
            let c: Vec<[f32; 2]> = acc
                .iter()
                .enumerate()
                .filter(|(_, a)| a.2 >= 2 && a.1 > 0.0)
                .map(|(i, a)| [(x0 as f32 + i as f32 + 0.5) * sx, (a.0 / a.1 + 0.5) * sy])
                .collect();
            if c.len() >= 8 {
                curves.push(c);
            }
        }
        Ok(curves)
    }

    fn detect(&mut self, bgr: &[u8], w: usize, h: usize) -> Result<Vec<Band>> {
        let (pred, rw, rh) = self.det_map(bgr, w, h)?;
        let plane = rw * rh;
        let mut seen = vec![false; plane];
        let mut boxes: Vec<Band> = Vec::new();
        let mut stack = Vec::new();
        let mut pts: Vec<(i64, i64)> = Vec::new();
        let (sx, sy) = (w as f32 / rw as f32, h as f32 / rh as f32);
        for start in 0..plane {
            if seen[start] || pred[start] <= DET_THRESH {
                continue;
            }
            pts.clear();
            seen[start] = true;
            stack.push(start);
            while let Some(p) = stack.pop() {
                let (px, py) = ((p % rw) as i64, (p / rw) as i64);
                pts.push((px, py));
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let (nx, ny) = (px + dx, py + dy);
                        if nx < 0 || ny < 0 || nx >= rw as i64 || ny >= rh as i64 {
                            continue;
                        }
                        let q = ny as usize * rw + nx as usize;
                        if !seen[q] && pred[q] > DET_THRESH {
                            seen[q] = true;
                            stack.push(q);
                        }
                    }
                }
            }
            // PaddleX: the minimum-area rectangle round the component, scored
            // by the mean probability inside it, then grown by the unclip.
            let r = min_area_rect(&convex_hull(&pts));
            if r.len.min(r.hgt) < DET_MIN_SIZE as f32 {
                continue;
            }
            // ⚑ A CURVED BAND where PaddleX uses the rectangle: on a raw book
            // spread the lines near the gutter bend, the rectangle round them is
            // mostly paper, scores under 0.6, and whole paragraphs vanished
            // (2026-12-04). A straight line fits with zero curvature and is
            // exactly PaddleX's rectangle.
            let f = fit_band(&r, &pts);
            if f.len().min(f.thick) < DET_MIN_SIZE as f32 {
                continue;
            }
            if f.mean_inside(&r, &pred, rw, rh) < DET_BOX_THRESH {
                continue;
            }
            let d = f.len() * f.thick * DET_UNCLIP / (2.0 * (f.len() + f.thick));
            if f.len().min(f.thick) + 2.0 * d < (DET_MIN_SIZE + 2) as f32 {
                continue;
            }
            let band = f.to_image(&r, d, sx, sy, w as f32, h as f32);
            if band.len() >= 1.0 && band.half >= 0.5 {
                boxes.push(band);
            }
        }
        // PaddleX reading order: top to bottom, left to right within 10 px of a row.
        let key = |b: &Band| {
            let tl = b.quad(0.0, 0.0).0[0];
            (tl[1] as i64, tl[0] as i64)
        };
        boxes.sort_by_key(key);
        for i in 0..boxes.len().saturating_sub(1) {
            let mut j = i as i64;
            while j >= 0 {
                let (a, b) = (key(&boxes[j as usize]), key(&boxes[j as usize + 1]));
                if (b.0 - a.0).abs() < 10 && b.1 < a.1 {
                    boxes.swap(j as usize, j as usize + 1);
                    j -= 1;
                } else {
                    break;
                }
            }
        }
        Ok(boxes)
    }

    /// Reads one line image (BGR). Returns the characters with their CTC time
    /// steps and a step → line-x mapping.
    fn recognise(&mut self, bgr: &[u8], w: usize, h: usize) -> Result<(Vec<Picked>, StepToX)> {
        let ratio = w as f64 / h as f64;
        let mut big_w =
            (REC_HEIGHT as f64 * (REC_MIN_WIDTH as f64 / REC_HEIGHT as f64).max(ratio)) as usize;
        let rw = if big_w > REC_MAX_WIDTH {
            big_w = REC_MAX_WIDTH;
            REC_MAX_WIDTH
        } else {
            big_w
                .min((REC_HEIGHT as f64 * ratio).ceil() as usize)
                .max(1)
        };
        let resized = resize_u8(bgr, w, h, rw, REC_HEIGHT);
        let plane = big_w * REC_HEIGHT;
        // Zero after normalising is mid-grey, which is what PaddleX pads with.
        let mut t = vec![0f32; 3 * plane];
        for y in 0..REC_HEIGHT {
            for x in 0..rw {
                for c in 0..3 {
                    t[c * plane + y * big_w + x] =
                        (resized[(y * rw + x) * 3 + c] as f32 / 255.0 - 0.5) / 0.5;
                }
            }
        }
        let input = Tensor::from_array(([1usize, 3, REC_HEIGHT, big_w], t))?;
        let (rec, chars) = match self.other.as_mut() {
            Some((_, r, c)) => (r, &*c),
            None => (&mut self.rec, &self.chars),
        };
        let out = rec.run(ort::inputs![input])?;
        let (shape, probs) = out[0].try_extract_tensor::<f32>()?;
        let (steps, classes) = (shape[1] as usize, shape[2] as usize);
        let mut picked = Vec::new();
        let mut prev = usize::MAX;
        for i in 0..steps {
            let row = &probs[i * classes..(i + 1) * classes];
            let (best, &bv) = row
                .iter()
                .enumerate()
                .filter(|(k, _)| self.allowed.get(*k).copied().unwrap_or(false))
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap();
            if best != prev && best != 0 {
                picked.push(Picked {
                    ch: chars.get(best).cloned().unwrap_or_default(),
                    p: bv,
                    t: i,
                });
            }
            prev = best;
        }
        let (bw, wf) = (big_w as f32, w as f32);
        let scale = wf / rw as f32;
        let to_x =
            Box::new(move |step: usize| ((step as f32 * bw / steps as f32) * scale).clamp(0.0, wf));
        Ok((picked, to_x))
    }
}

/// Puts lines into reading order for multi-column pages (recursive XY-cut).
///
/// At each level a VERTICAL cut (a column gutter no line crosses, at least
/// `GUTTER` line heights wide — book gutters measured 0.54) is preferred; otherwise the lines are cut
/// horizontally at every row gap. A full-width heading crosses the gutter, so
/// it is cut off horizontally first and the columns below it split next.
pub fn reading_order(mut lines: Vec<Line>) -> Vec<Line> {
    const GUTTER: f32 = 0.3;
    if lines.len() < 2 {
        return lines;
    }
    let mut hs: Vec<u32> = lines.iter().map(|l| l.bbox.y1 - l.bbox.y0).collect();
    hs.sort_unstable();
    let line_h = hs[hs.len() / 2] as f32;
    let mut out = Vec::with_capacity(lines.len());
    let idx: Vec<usize> = (0..lines.len()).collect();
    xy_cut(&lines, idx, (GUTTER * line_h) as u32, &mut out);
    let mut slots: Vec<Option<Line>> = lines.drain(..).map(Some).collect();
    out.into_iter().filter_map(|i| slots[i].take()).collect()
}

/// Gaps along one axis: sorted (start, end) intervals → cut positions between
/// covered runs separated by at least `min_gap`.
fn gaps(mut iv: Vec<(u32, u32)>, min_gap: u32) -> Vec<u32> {
    iv.sort_unstable();
    let mut cuts = Vec::new();
    let mut end = iv[0].1;
    for &(a, b) in &iv[1..] {
        if a > end && a - end >= min_gap {
            cuts.push((a + end) / 2);
        }
        end = end.max(b);
    }
    cuts
}

fn xy_cut(lines: &[Line], idx: Vec<usize>, gutter: u32, out: &mut Vec<usize>) {
    if idx.len() < 2 {
        out.extend(idx);
        return;
    }
    let b = |i: &usize| lines[*i].bbox;
    let xs = gaps(idx.iter().map(|i| (b(i).x0, b(i).x1)).collect(), gutter);
    let (cuts, by_x) = if !xs.is_empty() {
        (xs, true)
    } else {
        (
            gaps(idx.iter().map(|i| (b(i).y0, b(i).y1)).collect(), 1),
            false,
        )
    };
    if cuts.is_empty() {
        // One block: top to bottom, left to right within a row.
        let mut idx = idx;
        idx.sort_by_key(|i| (b(i).y0 + b(i).y1, b(i).x0));
        let mut rows: Vec<Vec<usize>> = Vec::new();
        for i in idx {
            let bb = b(&i);
            match rows.last_mut() {
                Some(r)
                    if {
                        let l = b(&r[0]);
                        bb.y0.max(l.y0) < bb.y1.min(l.y1)
                            && (bb.y1.min(l.y1) - bb.y0.max(l.y0)) * 2
                                > (bb.y1 - bb.y0).min(l.y1 - l.y0)
                    } =>
                {
                    r.push(i)
                }
                _ => rows.push(vec![i]),
            }
        }
        for mut r in rows {
            r.sort_by_key(|i| b(i).x0);
            out.extend(r);
        }
        return;
    }
    let mut parts: Vec<Vec<usize>> = vec![Vec::new(); cuts.len() + 1];
    for i in idx {
        let c = if by_x {
            (b(&i).x0 + b(&i).x1) / 2
        } else {
            (b(&i).y0 + b(&i).y1) / 2
        };
        parts[cuts.partition_point(|&k| k < c)].push(i);
    }
    for p in parts {
        xy_cut(lines, p, gutter, out);
    }
}

/// CTC time step → x (arc length) in the straightened line image.
type StepToX = Box<dyn Fn(usize) -> f32>;

struct Picked {
    ch: String,
    p: f32,
    t: usize,
}

/// A rotated rectangle: centre, unit direction along its long side, sizes.
#[derive(Clone, Copy, Debug)]
struct Rect {
    c: [f32; 2],
    u: [f32; 2],
    len: f32,
    hgt: f32,
}

impl Rect {
    /// tl, tr, br, bl with `u` pointing right (x ≥ 0) and the normal down.
    fn corners(&self) -> [[f32; 2]; 4] {
        let u = self.u;
        let v = [-u[1], u[0]]; // u rotated +90° in image coordinates (y down)
        let (a, b) = (self.len / 2.0, self.hgt / 2.0);
        let at = |s: f32, t: f32| {
            [
                self.c[0] + u[0] * s + v[0] * t,
                self.c[1] + u[1] * s + v[1] * t,
            ]
        };
        [at(-a, -b), at(a, -b), at(a, b), at(-a, b)]
    }
}

/// Convex hull (Andrew's monotone chain) of pixel centres, counter-clockwise.
fn convex_hull(pts: &[(i64, i64)]) -> Vec<(i64, i64)> {
    // Only each row's extremes can be on the hull.
    let mut ext: std::collections::BTreeMap<i64, (i64, i64)> = Default::default();
    for &(x, y) in pts {
        let e = ext.entry(y).or_insert((x, x));
        e.0 = e.0.min(x);
        e.1 = e.1.max(x);
    }
    let mut p: Vec<(i64, i64)> = ext
        .iter()
        .flat_map(|(&y, &(a, b))| [(a, y), (b, y)])
        .collect();
    p.sort_unstable();
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let cross = |o: (i64, i64), a: (i64, i64), b: (i64, i64)| {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let mut hull: Vec<(i64, i64)> = Vec::with_capacity(2 * p.len());
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &(i64, i64)>> = if pass == 0 {
            Box::new(p.iter())
        } else {
            Box::new(p.iter().rev())
        };
        for &q in iter {
            while hull.len() >= start + 2
                && cross(hull[hull.len() - 2], hull[hull.len() - 1], q) <= 0
            {
                hull.pop();
            }
            hull.push(q);
        }
        hull.pop();
    }
    hull
}

/// Minimum-area enclosing rectangle of a convex polygon (rotating calipers),
/// with `u` along the long side, normalised so the text reads left to right.
fn min_area_rect(hull: &[(i64, i64)]) -> Rect {
    let f: Vec<[f32; 2]> = hull.iter().map(|&(x, y)| [x as f32, y as f32]).collect();
    let mut best: Option<(f32, Rect)> = None;
    let n = f.len();
    let dirs: Vec<[f32; 2]> = if n < 2 {
        vec![[1.0, 0.0]]
    } else {
        (0..n)
            .filter_map(|i| {
                let (a, b) = (f[i], f[(i + 1) % n]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let l = (dx * dx + dy * dy).sqrt();
                (l > 0.0).then(|| [dx / l, dy / l])
            })
            .chain(std::iter::once([1.0, 0.0]))
            .collect()
    };
    for u in dirs {
        let v = [-u[1], u[0]];
        let (mut a0, mut a1, mut b0, mut b1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in &f {
            let (s, t) = (p[0] * u[0] + p[1] * u[1], p[0] * v[0] + p[1] * v[1]);
            a0 = a0.min(s);
            a1 = a1.max(s);
            b0 = b0.min(t);
            b1 = b1.max(t);
        }
        let area = (a1 - a0) * (b1 - b0);
        if best.as_ref().is_none_or(|(ba, _)| area < *ba - 1e-3) {
            let (sm, tm) = ((a0 + a1) / 2.0, (b0 + b1) / 2.0);
            let c = [u[0] * sm + v[0] * tm, u[1] * sm + v[1] * tm];
            best = Some((
                area,
                Rect {
                    c,
                    u,
                    len: a1 - a0,
                    hgt: b1 - b0,
                },
            ));
        }
    }
    let mut r = best.unwrap().1;
    // Long side along u; then point u rightwards (or down for a vertical line).
    if r.hgt > r.len {
        r = Rect {
            u: [-r.u[1], r.u[0]],
            len: r.hgt,
            hgt: r.len,
            ..r
        };
    }
    if r.u[0] < 0.0 || (r.u[0] == 0.0 && r.u[1] < 0.0) {
        r.u = [-r.u[0], -r.u[1]];
    }
    r
}

/// A text line in image pixels: a centre curve (polyline, two points when
/// straight) and a constant half-height across it.
#[derive(Clone, Debug)]
struct Band {
    c: Vec<[f32; 2]>,
    /// Arc length at each point of `c`.
    cum: Vec<f32>,
    half: f32,
}

impl Band {
    fn new(c: Vec<[f32; 2]>, half: f32) -> Self {
        let mut cum = vec![0.0];
        for k in 1..c.len() {
            let d = ((c[k][0] - c[k - 1][0]).powi(2) + (c[k][1] - c[k - 1][1]).powi(2)).sqrt();
            cum.push(cum[k - 1] + d);
        }
        Self { c, cum, half }
    }
    fn len(&self) -> f32 {
        *self.cum.last().unwrap()
    }
    /// Point and unit tangent at arc length `s` (clamped to the ends).
    fn at(&self, s: f32) -> ([f32; 2], [f32; 2]) {
        let s = s.clamp(0.0, self.len());
        let k = self
            .cum
            .partition_point(|&c| c <= s)
            .clamp(1, self.c.len() - 1);
        let (a, b) = (self.c[k - 1], self.c[k]);
        let seg = (self.cum[k] - self.cum[k - 1]).max(1e-6);
        let f = (s - self.cum[k - 1]) / seg;
        let u = [(b[0] - a[0]) / seg, (b[1] - a[1]) / seg];
        ([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f], u)
    }
    /// The band between arc lengths `a` and `b` as a quad.
    fn quad(&self, a: f32, b: f32) -> Quad {
        let edge = |s: f32| {
            let (p, u) = self.at(s);
            let n = [-u[1] * self.half, u[0] * self.half]; // downwards
            ([p[0] - n[0], p[1] - n[1]], [p[0] + n[0], p[1] + n[1]])
        };
        let ((tl, bl), (tr, br)) = (edge(a), edge(b));
        Quad([tl, tr, br, bl])
    }
    fn bbox(&self, w: u32, h: u32) -> BBox {
        let n = self.c.len();
        let mut pts = Vec::with_capacity(2 * n);
        for k in 0..n {
            let q = self.quad(self.cum[k], self.cum[k]);
            pts.extend([q.0[0], q.0[3]]);
        }
        Quad::bounds(&pts, w, h)
    }
}

/// A fitted band in detector-map coordinates, in the frame of `Rect` r:
/// centre t = a + b·x + c·x² with x = s / (r.len / 2), from s0 to s1.
struct Fit {
    k: [f32; 3],
    s0: f32,
    s1: f32,
    thick: f32,
}

impl Fit {
    fn len(&self) -> f32 {
        self.s1 - self.s0
    }
    fn centre(&self, r: &Rect, s: f32) -> f32 {
        let x = s / (r.len / 2.0).max(1.0);
        self.k[0] + self.k[1] * x + self.k[2] * x * x
    }
    /// Mean of `pred` over pixel centres inside the band (edges included).
    fn mean_inside(&self, r: &Rect, pred: &[f32], w: usize, h: usize) -> f32 {
        let cs = r.corners();
        let lo = |i: usize| {
            cs.iter()
                .map(|p| p[i])
                .fold(f32::MAX, f32::min)
                .floor()
                .max(0.0) as usize
        };
        let hi = |i: usize, m: usize| {
            (cs.iter().map(|p| p[i]).fold(f32::MIN, f32::max).ceil() as usize).min(m - 1)
        };
        let v = [-r.u[1], r.u[0]];
        let (mut sum, mut n) = (0f64, 0u32);
        for y in lo(1)..=hi(1, h) {
            for x in lo(0)..=hi(0, w) {
                let (dx, dy) = (x as f32 - r.c[0], y as f32 - r.c[1]);
                let s = dx * r.u[0] + dy * r.u[1];
                if s < self.s0 - 0.5 || s > self.s1 + 0.5 {
                    continue;
                }
                let t = dx * v[0] + dy * v[1];
                if (t - self.centre(r, s)).abs() <= self.thick / 2.0 + 0.5 {
                    sum += pred[y * w + x] as f64;
                    n += 1;
                }
            }
        }
        if n == 0 { 0.0 } else { (sum / n as f64) as f32 }
    }
    /// The band grown by `d` on every side, as a polyline in image pixels.
    fn to_image(&self, r: &Rect, d: f32, sx: f32, sy: f32, w: f32, h: f32) -> Band {
        let v = [-r.u[1], r.u[0]];
        let (a, b) = (self.s0 - d, self.s1 + d);
        let curved = self.k[2] != 0.0;
        let n = if curved {
            ((b - a) / (2.0 * self.thick.max(4.0)))
                .ceil()
                .clamp(1.0, 64.0) as usize
        } else {
            1
        };
        let pts = (0..=n)
            .map(|i| {
                let s = a + (b - a) * i as f32 / n as f32;
                let t = self.centre(r, s);
                let p = [
                    r.c[0] + r.u[0] * s + v[0] * t,
                    r.c[1] + r.u[1] * s + v[1] * t,
                ];
                [(p[0] * sx).clamp(0.0, w), (p[1] * sy).clamp(0.0, h)]
            })
            .collect();
        Band::new(pts, (self.thick / 2.0 + d) * (sx + sy) / 2.0)
    }
}

/// Fits the component's centre line as a parabola in the rectangle's frame.
/// Kept straight (the PaddleX rectangle) unless the curve is long enough to
/// trust and bends by at least a pixel.
fn fit_band(r: &Rect, pts: &[(i64, i64)]) -> Fit {
    let v = [-r.u[1], r.u[0]];
    let half = (r.len / 2.0).max(1.0);
    let st: Vec<(f32, f32)> = pts
        .iter()
        .map(|&(x, y)| {
            let (dx, dy) = (x as f32 - r.c[0], y as f32 - r.c[1]);
            (dx * r.u[0] + dy * r.u[1], dx * v[0] + dy * v[1])
        })
        .collect();
    let s0 = st.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    let s1 = st.iter().map(|p| p.0).fold(f32::MIN, f32::max);
    let straight = Fit {
        k: [0.0; 3],
        s0,
        s1,
        thick: r.hgt,
    };
    if r.len < 6.0 * r.hgt.max(1.0) {
        return straight;
    }
    // Least squares t = k0 + k1 x + k2 x², x = s / half.
    let mut m = [[0f64; 4]; 3];
    for &(s, t) in &st {
        let x = (s / half) as f64;
        let row = [1.0, x, x * x];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] * row[j];
            }
            m[i][3] += row[i] * t as f64;
        }
    }
    let Some(k) = solve3(m) else { return straight };
    let k = [k[0] as f32, k[1] as f32, k[2] as f32];
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for &(s, t) in &st {
        let x = s / half;
        let res = t - (k[0] + k[1] * x + k[2] * x * x);
        lo = lo.min(res);
        hi = hi.max(res);
    }
    let thick = hi - lo;
    // Worth it only if the band is clearly thinner than the rectangle.
    if k[2].abs() < 1.0 || thick > 0.85 * r.hgt {
        return straight;
    }
    Fit {
        k: [k[0] + (lo + hi) / 2.0, k[1], k[2]],
        s0,
        s1,
        thick,
    }
}

/// Gaussian elimination on a 3×4 augmented matrix.
fn solve3(mut m: [[f64; 4]; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let p = (col..3).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))?;
        if m[p][col].abs() < 1e-9 {
            return None;
        }
        m.swap(col, p);
        for row in 0..3 {
            if row != col {
                let f = m[row][col] / m[col][col];
                let pivot = m[col];
                for (x, p) in m[row].iter_mut().zip(pivot).skip(col) {
                    *x -= f * p;
                }
            }
        }
    }
    Some([m[0][3] / m[0][0], m[1][3] / m[1][1], m[2][3] / m[2][2]])
}

/// Cuts the line out of the page and straightens it along its band
/// (bilinear, edge pixels repeated), like PaddleX's rotate-crop but following
/// a curve. Returns width, height, BGR pixels; x in the result = arc length.
fn straighten(bgr: &[u8], w: usize, h: usize, band: &Band) -> (usize, usize, Vec<u8>) {
    let (lw, lh) = (
        band.len().round().max(1.0) as usize,
        (2.0 * band.half).round().max(1.0) as usize,
    );
    let mut out = vec![0u8; lw * lh * 3];
    let px = |x: i64, y: i64, c: usize| {
        let (x, y) = (
            x.clamp(0, w as i64 - 1) as usize,
            y.clamp(0, h as i64 - 1) as usize,
        );
        bgr[(y * w + x) * 3 + c] as f32
    };
    for i in 0..lw {
        let (p, u) = band.at(i as f32 + 0.5);
        let n = [-u[1], u[0]];
        for j in 0..lh {
            let t = j as f32 + 0.5 - band.half;
            let x = p[0] + n[0] * t - 0.5;
            let y = p[1] + n[1] * t - 0.5;
            let (x0, y0) = (x.floor(), y.floor());
            let (fx, fy) = (x - x0, y - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            for c in 0..3 {
                let val = px(x0, y0, c) * (1.0 - fx) * (1.0 - fy)
                    + px(x0 + 1, y0, c) * fx * (1.0 - fy)
                    + px(x0, y0 + 1, c) * (1.0 - fx) * fy
                    + px(x0 + 1, y0 + 1, c) * fx * fy;
                out[(j * lw + i) * 3 + c] = val.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    (lw, lh, out)
}

/// ⚑ Spaces the recogniser dropped, put back from the IMAGE. In justified
/// lines with wide spacing PP-OCRv6 small sometimes writes no space at all
/// (`popularandwidespreadthroughout`). Time-step gaps cannot tell those apart
/// from wide letters (`lip|work` and `comm|on` both 1.00 line heights), but
/// ink-free columns can. Measured 2026-12-04 on a book page (2382 letter
/// boundaries): missing spaces 0.42–1.38 line heights blank, letters ≤ 0.35;
/// letter-spaced capitals 0.39–0.47 but UNIFORM, hence the second condition
/// (relative to the line's median), which keeps `WORKSHOP CRAFTS` two words.
const SPACE_MIN_BLANK: f32 = 0.38;
const SPACE_VS_MEDIAN: f32 = 2.5;
/// The least blank after . , ; : ! ? before a letter.
const SPACE_AFTER_STOP: f32 = 0.22;

fn restore_spaces(
    picked: Vec<Picked>,
    crop: &[u8],
    lw: usize,
    lh: usize,
    to_x: &dyn Fn(usize) -> f32,
) -> Vec<Picked> {
    if picked.len() < 2 {
        return picked;
    }
    let ink = ink_columns(crop, lw, lh);
    let blanks: Vec<Option<f32>> = (1..picked.len())
        .map(|i| {
            let (a, b) = (&picked[i - 1], &picked[i]);
            (!a.ch.trim().is_empty() && !b.ch.trim().is_empty())
                .then(|| blank_run(&ink, to_x(a.t), to_x(b.t)) as f32 / lh as f32)
        })
        .collect();
    let mut sorted: Vec<f32> = blanks.iter().flatten().copied().collect();
    if sorted.is_empty() {
        return picked;
    }
    sorted.sort_by(f32::total_cmp);
    let median = sorted[sorted.len() / 2];
    let mut out = Vec::with_capacity(picked.len() + 4);
    let mut it = picked.into_iter();
    out.push(it.next().unwrap());
    for (b, c) in blanks.into_iter().zip(it) {
        // After punctuation a narrower gap is a space too (fonts set it
        // tight there: Korean `이다.수도` 0.31 line heights).
        let after_stop = out.last().is_some_and(|p| {
            p.ch.chars().all(|c| ".,;:!?".contains(c)) && c.ch.chars().all(char::is_alphabetic)
        });
        let least = if after_stop {
            SPACE_AFTER_STOP
        } else {
            SPACE_MIN_BLANK
        };
        if let Some(b) = b
            && b >= least
            && b >= SPACE_VS_MEDIAN * median
        {
            let prev = out.last().unwrap();
            out.push(Picked {
                ch: " ".into(),
                p: prev.p.min(c.p),
                t: (prev.t + c.t) / 2,
            });
        }
        out.push(c);
    }
    out
}

/// Per column of a straightened line: does the middle band hold ink?
/// Ink = darker than halfway between the line's paper (p95) and ink (p5).
fn ink_columns(bgr: &[u8], w: usize, h: usize) -> Vec<bool> {
    let luma = |i: usize| {
        (bgr[i * 3] as u32 * 29 + bgr[i * 3 + 1] as u32 * 150 + bgr[i * 3 + 2] as u32 * 77) >> 8
    };
    let mut hist = [0u32; 256];
    for i in 0..w * h {
        hist[luma(i) as usize] += 1;
    }
    let pct = |p: f32| {
        let target = (p * (w * h) as f32) as u32;
        let mut acc = 0;
        for (v, &n) in hist.iter().enumerate() {
            acc += n;
            if acc > target {
                return v as u32;
            }
        }
        255
    };
    let thr = (pct(0.05) + pct(0.95)) / 2;
    let (y0, y1) = (h / 5, (h * 4 / 5).max(h / 5 + 1));
    (0..w)
        .map(|x| (y0..y1).any(|y| luma(y * w + x) < thr))
        .collect()
}

/// Longest run of ink-free columns between `a` and `b` (line pixels).
fn blank_run(ink: &[bool], a: f32, b: f32) -> usize {
    let (a, b) = (a.max(0.0) as usize, (b.max(0.0) as usize).min(ink.len()));
    let (mut best, mut run) = (0, 0);
    for &i in ink.get(a..b).unwrap_or(&[]) {
        run = if i { 0 } else { run + 1 };
        best = best.max(run);
    }
    best
}

/// OpenCV's source index and 11-bit weights for one output coordinate.
fn linear_tap(d: usize, scale: f64, size: usize) -> (usize, usize, i32, i32) {
    let mut f = (d as f64 + 0.5) * scale - 0.5;
    let mut s = f.floor() as i64;
    f -= s as f64;
    if s < 0 {
        f = 0.0;
        s = 0;
    }
    if s as usize + 1 >= size {
        f = 0.0;
        s = size as i64 - 1;
    }
    let s = s as usize;
    (
        s,
        (s + 1).min(size - 1),
        ((1.0 - f) * 2048.0).round() as i32,
        (f * 2048.0).round() as i32,
    )
}

/// Bilinear resize of 3-channel u8, reproducing `cv2.resize(INTER_LINEAR)` on
/// uint8 to the unit (PlotTracer: a float resize changed detector boxes).
fn resize_u8(src: &[u8], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u8> {
    let xt: Vec<_> = (0..nw)
        .map(|x| linear_tap(x, w as f64 / nw as f64, w))
        .collect();
    let row = |y: usize| -> Vec<i32> {
        let mut r = vec![0i32; nw * 3];
        for (x, &(s, s1, a0, a1)) in xt.iter().enumerate() {
            for c in 0..3 {
                r[x * 3 + c] =
                    src[(y * w + s) * 3 + c] as i32 * a0 + src[(y * w + s1) * 3 + c] as i32 * a1;
            }
        }
        r
    };
    let mut out = vec![0u8; nw * nh * 3];
    let mut cache: Option<(usize, Vec<i32>)> = None;
    for y in 0..nh {
        let (s, s1, b0, b1) = linear_tap(y, h as f64 / nh as f64, h);
        let r0 = match cache.take() {
            Some((cy, r)) if cy == s => r,
            _ => row(s),
        };
        let r1 = if s1 == s { r0.clone() } else { row(s1) };
        for i in 0..nw * 3 {
            let v = (((b0 * (r0[i] >> 4)) >> 16) + ((b1 * (r1[i] >> 4)) >> 16) + 2) >> 2;
            out[y * nw * 3 + i] = v.clamp(0, 255) as u8;
        }
        cache = Some((s1, r1));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_rect_of_tilted_line() {
        // A 200×10 bar tilted by ~5°: the rectangle follows the tilt.
        let mut pts = Vec::new();
        for i in 0..200i64 {
            for j in 0..10i64 {
                let (x, y) = (i as f32, j as f32 + i as f32 * 0.0875);
                pts.push((x.round() as i64 + 5, y.round() as i64 + 5));
            }
        }
        let r = min_area_rect(&convex_hull(&pts));
        let ang = r.u[1].atan2(r.u[0]).to_degrees();
        assert!((ang - 5.0).abs() < 0.5, "angle {ang}");
        assert!((r.len - 200.0).abs() < 3.0 && r.hgt < 13.0, "{r:?}");
    }

    #[test]
    fn swedish_blocks_lookalikes() {
        let a = Language::Swedish;
        for c in "åäöÅÄÖ éüá Hello, 1974 – «x»".chars() {
            assert!(a.allows(c), "{c}");
        }
        for c in "âāăãōõôíà芝".chars() {
            assert!(!a.allows(c), "{c}");
        }
        assert!(!Language::English.allows('å'));
    }

    #[test]
    fn every_language_letter_is_in_the_dictionary() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/pp-ocrv6/rec-chars.json");
        let Ok(b) = std::fs::read(&p) else {
            eprintln!("no {}, skipped", p.display());
            return;
        };
        let cps: Vec<u32> = serde_json::from_slice(&b).unwrap();
        let have: std::collections::HashSet<char> =
            cps.iter().filter_map(|&c| char::from_u32(c)).collect();
        for l in Language::ALL {
            for c in l.named().chars() {
                assert!(
                    have.contains(&c),
                    "{}: {c} not in the dictionary",
                    l.label()
                );
            }
        }
        assert!(Language::Japanese.allows('ひ') && Language::Japanese.allows('漢'));
        assert!(Language::Chinese.allows('漢') && !Language::Chinese.allows('ひ'));
        assert!(!Language::German.allows('漢') && Language::Any.allows('ж'));
        assert!(Language::Polish.allows('ł') && !Language::Czech.allows('ł'));
    }

    #[test]
    fn resize_identity_and_flat() {
        let src = vec![200u8; 10 * 7 * 3];
        assert_eq!(resize_u8(&src, 10, 7, 23, 5), vec![200u8; 23 * 5 * 3]);
    }
}

#[cfg(test)]
mod crop_tests {
    use super::*;

    fn word(t: &str, x: f32, y: f32) -> Word {
        let quad = Quad([[x, y], [x + 40.0, y], [x + 40.0, y + 10.0], [x, y + 10.0]]);
        Word {
            text: t.into(),
            confidence: 0.9,
            bbox: quad.bbox(1000, 1000),
            quad,
        }
    }

    #[test]
    fn cropping_keeps_the_words_inside_in_the_new_pixels() {
        let words = vec![word("ett", 10.0, 100.0), word("två", 200.0, 100.0)];
        let quad = Quad([[10.0, 100.0], [240.0, 100.0], [240.0, 110.0], [10.0, 110.0]]);
        let t = PageText {
            width: 1000,
            height: 1000,
            lines: vec![
                Line {
                    text: "ett två".into(),
                    confidence: 0.9,
                    bbox: quad.bbox(1000, 1000),
                    quad,
                    words,
                },
                Line {
                    text: "sidfot".into(),
                    confidence: 0.9,
                    bbox: quad.bbox(1000, 1000),
                    quad,
                    words: vec![word("sidfot", 300.0, 950.0)],
                },
            ],
        };
        let c = t.cropped(100, 50, 400, 600);
        assert_eq!(c.text(), "två");
        assert_eq!((c.width, c.height), (400, 600));
        assert_eq!(c.lines[0].words[0].quad.0[0], [100.0, 50.0]);
    }
}
