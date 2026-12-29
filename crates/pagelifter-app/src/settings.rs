//! The user's settings, kept between runs in the config folder
//! (`~/.config/pagelifter/settings.json` on Linux): theme, profile, text
//! language, finger painting, AI flattening, voice capture, trigger, focus. Saved whenever one changes.
//!
//! Camera calibrations live beside it (`calibrations.json`): they describe
//! this machine's camera, not any book.

use std::path::{Path, PathBuf};

use pagelifter_core::Profile;
use pagelifter_ocr::Language;
use serde::{Deserialize, Serialize};

use crate::TriggerMode;
use crate::theme::ThemePref;

/// The default config folder (`$XDG_CONFIG_HOME/pagelifter`, i.e.
/// `~/.config/pagelifter`).
/// The former name's folder (`~/.config/pagelift`) is moved here the first
/// time.
pub fn default_dir() -> PathBuf {
    let dir = directories::ProjectDirs::from("", "", "PageLifter")
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".pagelifter"));
    if let Some(old) =
        directories::ProjectDirs::from("", "", "PageLift").map(|d| d.config_dir().to_path_buf())
    {
        pagelifter_core::adopt_former(&dir, &old);
    }
    dir
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemePref,
    pub profile: Profile,
    pub language: Language,
    /// Read the text (OCR) for the searchable PDF and the Text panel.
    pub read_text: bool,
    /// Run the AI models on the graphics card (WebGPU) when one is found.
    pub gpu: bool,
    pub paint_out_fingers: bool,
    /// Striped finger cots (and the hands wearing them) removed with AI.
    pub ai_fingers: bool,
    /// Cropping to the reference places each page by its text block.
    pub align_text: bool,
    /// Every page of the book made one size (see `book_size`).
    pub same_size: bool,
    /// With Same size, each page placed by its read text.
    pub same_size_text: bool,
    /// Keep each page lossless as well (PNG), for Export images.
    pub lossless: bool,
    pub trigger_mode: TriggerMode,
    pub timer_secs: f32,
    pub focus_manual: bool,
    pub focus_value: u16,
    /// The camera chosen last (`Source::key`); None: the ScanMax when it is
    /// there, else the first camera found.
    pub camera: Option<String>,
    /// The ruler overlay (needs a camera calibration).
    pub ruler_overlay: bool,
    /// AI flattening (AADD) after the edge-based flattening.
    pub ai_flatten: bool,
    /// Level each page by its text lines after the flattening.
    pub level_lines: bool,
    /// Say "scan" to capture.
    pub voice: bool,
    /// The microphone for it (None: the scanner's own, else the default).
    pub voice_mic: Option<String>,
    /// The project open last, reopened at start.
    pub last_project: Option<PathBuf>,
    /// The folder for new projects (None: the usual one).
    pub projects_folder: Option<PathBuf>,
    /// Projects kept in other folders, for Open….
    pub other_projects: Vec<PathBuf>,
    /// Leave blank pages out of the PDF.
    pub skip_blank: bool,
    /// How the finished pages look.
    pub look: pagelifter_pages::look::Look,
    /// Separate pages, a whole spread, or the photo as shot.
    pub output: crate::process::Output,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemePref::System,
            profile: Profile::BookSpread,
            language: Language::Swedish,
            read_text: true,
            gpu: false,
            paint_out_fingers: true,
            ai_fingers: true,
            align_text: true,
            same_size: true,
            same_size_text: true,
            lossless: false,
            trigger_mode: TriggerMode::Manual,
            timer_secs: 4.0,
            focus_manual: false,
            focus_value: 220,
            camera: None,
            ruler_overlay: true,
            ai_flatten: false,
            level_lines: true,
            voice: false,
            voice_mic: None,
            last_project: None,
            projects_folder: None,
            other_projects: Vec::new(),
            skip_blank: false,
            look: Default::default(),
            output: Default::default(),
        }
    }
}

impl Settings {
    pub fn path(dir: &Path) -> PathBuf {
        dir.join("settings.json")
    }

    /// The saved settings; any missing or unreadable one is its default.
    pub fn load(dir: &Path) -> Settings {
        std::fs::read(Self::path(dir))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        write_atomic(
            &Self::path(dir),
            &serde_json::to_vec_pretty(self).unwrap_or_default(),
        )
    }
}

/// Writes via a temporary file and a rename, so a crash never leaves half
/// a file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_defaults_for_missing_fields() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(d.path()), Settings::default());
        let s = Settings {
            theme: ThemePref::Dark,
            language: Language::English,
            timer_secs: 6.5,
            ..Settings::default()
        };
        s.save(d.path()).unwrap();
        assert_eq!(Settings::load(d.path()), s);
        std::fs::write(Settings::path(d.path()), br#"{"theme":"Light"}"#).unwrap();
        let t = Settings::load(d.path());
        assert_eq!(t.theme, ThemePref::Light);
        assert_eq!(t.language, Language::Swedish);
    }
}
