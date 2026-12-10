//! The command line: pages from photos without the window.
//!
//!   pagelifter --pages OUT_DIR PHOTO...   [--ai] [--text LANGUAGE] [--one-page]
//!
//! Each photo's pages go to OUT_DIR/<photo name>/ (p1.jpg, p2.jpg, and
//! p1.txt… with --text), made as the app makes them: its default settings,
//! the active camera calibration when one matches the photo's size, and the
//! taught page holders.
use std::path::{Path, PathBuf};
use std::time::Instant;

use pagelifter_ocr::Language;
use pagelifter_pages::Layout;

use crate::CalibrationStore;
use crate::process::{Output, ProcEvent, ProcJob, spawn_worker};

pub const USAGE: &str = "\
PageLifter — photos of books into beautiful pages.

Usage:
  pagelifter                          open the app
  pagelifter --pages OUT_DIR PHOTO... make the pages of each photo, without the window

Options for --pages:
  --ai              flatten with AI as well (slower; the app's \"AI flattening\")
  --text LANGUAGE   read the text too, into p1.txt, p2.txt… (e.g. --text English)
  --one-page        each photo is a single page, not an open book

Photos are JPEG, PNG or HEIC. Each photo's pages go to OUT_DIR/<photo name>/:
p1.jpg, p2.jpg, result.json.
The exit status is 0 when every photo gave pages, 1 when one did not.

Other:
  --help            this text
  --version         the version
";

/// How the pages are made.
#[derive(Clone, Debug)]
pub struct PageOptions {
    pub ai_flatten: bool,
    pub text: Option<Language>,
    pub layout: Layout,
    /// Level the page by its text lines (the app always does).
    pub level_lines: bool,
}

impl Default for PageOptions {
    fn default() -> Self {
        Self {
            ai_flatten: false,
            text: None,
            layout: Layout::Auto,
            level_lines: true,
        }
    }
}

/// What came of one photo.
#[derive(Clone, Debug)]
pub struct PhotoResult {
    pub photo: PathBuf,
    pub dir: PathBuf,
    /// Pages written, or why none were.
    pub outcome: Result<usize, String>,
    pub secs: f32,
}

/// What the command line asked for.
#[derive(Debug, PartialEq)]
enum Command {
    App,
    Help,
    Version,
    Pages {
        out: PathBuf,
        photos: Vec<PathBuf>,
        ai: bool,
        text: Option<String>,
        one_page: bool,
    },
}

fn parse(args: &[String]) -> Result<Command, String> {
    // macOS used to pass -psn_… to an app opened from the Finder.
    let args: Vec<&String> = args.iter().filter(|a| !a.starts_with("-psn_")).collect();
    if args.is_empty() {
        return Ok(Command::App);
    }
    let (mut ai, mut text, mut one_page, mut pages) = (false, None, false, false);
    let mut free = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--pages" => pages = true,
            "--ai" => ai = true,
            "--one-page" => one_page = true,
            "--text" => {
                text = Some(
                    it.next()
                        .ok_or("--text needs a language, e.g. --text English")?
                        .clone(),
                )
            }
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            s => free.push(PathBuf::from(s)),
        }
    }
    if !pages {
        return Err("photos are given with --pages OUT_DIR PHOTO...".into());
    }
    if free.len() < 2 {
        return Err("--pages needs an output folder and at least one photo".into());
    }
    let out = free.remove(0);
    Ok(Command::Pages {
        out,
        photos: free,
        ai,
        text,
        one_page,
    })
}

/// A language by its name in English, any case ("swedish", "English").
pub fn language(name: &str) -> Option<Language> {
    Language::ALL
        .into_iter()
        .find(|l| l.label().eq_ignore_ascii_case(name.trim()))
}

/// Runs the command line. None: no command, open the app.
pub fn run(args: &[String]) -> Option<i32> {
    let cmd = match parse(args) {
        Ok(Command::App) => return None,
        Ok(c) => c,
        Err(e) => {
            attach_console();
            eprintln!("pagelifter: {e}\n\n{USAGE}");
            return Some(2);
        }
    };
    attach_console();
    match cmd {
        Command::App => None,
        Command::Help => {
            print!("{USAGE}");
            Some(0)
        }
        Command::Version => {
            println!("PageLifter {}", env!("CARGO_PKG_VERSION"));
            Some(0)
        }
        Command::Pages {
            out,
            photos,
            ai,
            text,
            one_page,
        } => {
            let text = match text.as_deref().map(|t| (t, language(t))) {
                Some((t, None)) => {
                    let names: Vec<_> = Language::ALL.iter().map(|l| l.label()).collect();
                    eprintln!(
                        "pagelifter: no language {t:?}; one of: {}",
                        names.join(", ")
                    );
                    return Some(2);
                }
                Some((_, l)) => l,
                None => None,
            };
            let o = PageOptions {
                ai_flatten: ai,
                text,
                layout: if one_page {
                    Layout::Single
                } else {
                    Layout::Auto
                },
                ..Default::default()
            };
            match make_pages(&out, &photos, &o, |r| match &r.outcome {
                Ok(n) => println!(
                    "{}: {n} page{} in {:.1} s → {}",
                    r.photo.display(),
                    if *n == 1 { "" } else { "s" },
                    r.secs,
                    r.dir.display()
                ),
                Err(e) => println!("{}: no pages: {e}", r.photo.display()),
            }) {
                Ok(rs) => Some(if rs.iter().all(|r| matches!(r.outcome, Ok(n) if n > 0)) {
                    0
                } else {
                    1
                }),
                Err(e) => {
                    eprintln!("pagelifter: {e:#}");
                    Some(1)
                }
            }
        }
    }
}

/// Makes the pages of each photo into `out/<photo name>/`, as the app makes
/// them, calling `each` as each photo is done.
pub fn make_pages(
    out: &Path,
    photos: &[PathBuf],
    o: &PageOptions,
    mut each: impl FnMut(&PhotoResult),
) -> anyhow::Result<Vec<PhotoResult>> {
    // The app's own calibration and taught holders, so a photo is made as
    // the app makes it.
    let config = crate::settings::default_dir();
    let store: CalibrationStore = std::fs::read(config.join("calibrations.json"))
        .or_else(|_| {
            std::fs::read(pagelifter_core::default_root().join("camera-calibrations.json"))
        })
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let cal = store.active().cloned();
    let holders = crate::mat::HolderStore::load(&config).holders();
    let (jobs, events) = spawn_worker(egui::Context::default());
    let mut results = Vec::new();
    for (id, photo) in photos.iter().enumerate() {
        let name = photo.file_stem().unwrap_or_default().to_string_lossy();
        let dir = out.join(name.as_ref());
        let t0 = Instant::now();
        let mut done = |outcome| {
            let r = PhotoResult {
                photo: photo.clone(),
                dir: dir.clone(),
                outcome,
                secs: t0.elapsed().as_secs_f32(),
            };
            each(&r);
            results.push(r);
        };
        // Read as Add photos reads it: HEIC too, and a photo the camera
        // marked as turned comes in upright. An upright JPEG is used as it
        // is; any other is made into one beside the pages while they are made.
        let (jpeg, w, h) = match crate::import::read_photo(photo) {
            Ok(d) => d,
            Err(e) => {
                done(Err(format!("{e:#}")));
                continue;
            }
        };
        std::fs::create_dir_all(&dir)?;
        let kept = std::fs::read(photo).is_ok_and(|b| b == jpeg);
        let source = if kept {
            photo.clone()
        } else {
            let upright = dir.join(".photo-upright.jpg");
            std::fs::write(&upright, &jpeg)?;
            upright
        };
        drop(jpeg);
        let cal = cal
            .as_ref()
            .filter(|k| (k.calibration.width, k.calibration.height) == (w, h));
        let px_per_mm = match cal {
            Some(k) => k.calibration.px_per_mm as f32 * w as f32 / k.calibration.width as f32,
            None => 6.0 * w as f32 / 6528.0,
        };
        jobs.send(ProcJob {
            id: id as u64,
            stamp: format!("cli#{}#{}", photo.display(), t0.elapsed().as_nanos()),
            jpeg: source.clone(),
            dir: dir.clone(),
            layout: o.layout,
            language: o.text.unwrap_or(Language::English),
            read_text: o.text.is_some(),
            paint_out: true,
            ai_fingers: true,
            rectify: cal.map(|k| k.calibration.rectify.clone()),
            ai_flatten: o.ai_flatten,
            level_lines: o.level_lines,
            look: Default::default(),
            px_per_mm,
            output: Output::Separate,
            turns: Vec::new(),
            spine: None,
            outline: None,
            lossless: false,
            holders: holders.clone(),
        })?;
        let mut pages = 0;
        let tidy = || {
            if !kept {
                let _ = std::fs::remove_file(&source);
            }
        };
        loop {
            match events.recv()? {
                ProcEvent::Pages { pages: p, .. } => pages = p.pages.len(),
                ProcEvent::Done { texts, .. } => {
                    tidy();
                    // p1.txt… only when the text was asked for.
                    for (i, t) in texts.iter().enumerate().filter(|_| o.text.is_some()) {
                        std::fs::write(dir.join(format!("p{}.txt", i + 1)), t.text())?;
                    }
                    done(Ok(pages));
                    break;
                }
                ProcEvent::Failed { msg, .. } => {
                    tidy();
                    done(Err(msg));
                    break;
                }
                _ => {}
            }
        }
    }
    Ok(results)
}

/// Windows: the app is a windowed program, so its text goes nowhere unless
/// it joins the console it was started from.
fn attach_console() {
    #[cfg(windows)]
    // SAFETY: AttachConsole has no preconditions; it fails harmlessly when
    // there is no parent console or one is attached already.
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn the_command_line_is_read() {
        assert_eq!(parse(&[]), Ok(Command::App));
        assert_eq!(parse(&args("-psn_0_12345")), Ok(Command::App));
        assert_eq!(parse(&args("--help")), Ok(Command::Help));
        assert_eq!(
            parse(&args("--pages out a.jpg b.jpg --ai --text swedish")),
            Ok(Command::Pages {
                out: "out".into(),
                photos: vec!["a.jpg".into(), "b.jpg".into()],
                ai: true,
                text: Some("swedish".into()),
                one_page: false,
            })
        );
        assert!(parse(&args("--pages out")).is_err());
        assert!(parse(&args("a.jpg")).is_err());
        assert!(parse(&args("--pages out a.jpg --text")).is_err());
        assert!(parse(&args("--pages out a.jpg --fast")).is_err());
        assert_eq!(language("Swedish"), Some(Language::Swedish));
        assert_eq!(language("SWEDISH"), Some(Language::Swedish));
        assert_eq!(language("Klingon"), None);
    }
}
