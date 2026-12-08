//! Light/dark themes (CLAUDE.md → Rules). Every custom colour is defined
//! for both themes here — nothing else in the app hard-codes a colour.

use egui::Color32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ThemePref {
    System,
    Light,
    Dark,
}

impl ThemePref {
    pub fn egui(self) -> egui::ThemePreference {
        match self {
            ThemePref::System => egui::ThemePreference::System,
            ThemePref::Light => egui::ThemePreference::Light,
            ThemePref::Dark => egui::ThemePreference::Dark,
        }
    }
}

/// Colours that depend on the active theme.
pub struct Palette {
    /// Neutral grey around the image (judge paper colour the same in both themes).
    pub surround: Color32,
    pub grid_minor: Color32,
    pub grid_major: Color32,
    pub grid_label: Color32,
    pub pill_bg: Color32,
    pub pill_text: Color32,
    pub ok: Color32,
    pub busy: Color32,
    pub error: Color32,
    pub accent: Color32,
    pub selection: Color32,
    /// Overlay stroke on the image + its halo, readable on white paper and dark covers.
    pub overlay: Color32,
    pub overlay_halo: Color32,
    /// Background of editable text fields, so they read as fields in both themes.
    pub field_bg: Color32,
    /// The book's page round a page set into it (Same size): paper-like,
    /// the same in both themes, as the pages are.
    pub book_page: Color32,
}

impl Palette {
    pub fn for_dark_mode(dark: bool) -> Palette {
        if dark {
            Palette {
                surround: Color32::from_gray(58),
                grid_minor: Color32::from_gray(66),
                grid_major: Color32::from_gray(80),
                grid_label: Color32::from_gray(150),
                pill_bg: Color32::from_rgba_unmultiplied(20, 20, 22, 220),
                pill_text: Color32::from_gray(235),
                ok: Color32::from_rgb(96, 206, 128),
                busy: Color32::from_rgb(240, 180, 70),
                error: Color32::from_rgb(240, 96, 90),
                accent: Color32::from_rgb(90, 160, 255),
                selection: Color32::from_rgb(90, 160, 255),
                overlay: Color32::from_rgb(255, 170, 40),
                overlay_halo: Color32::from_rgba_unmultiplied(0, 0, 0, 160),
                field_bg: Color32::from_gray(24),
                book_page: Color32::from_rgb(226, 224, 217),
            }
        } else {
            Palette {
                surround: Color32::from_gray(150),
                grid_minor: Color32::from_gray(160),
                grid_major: Color32::from_gray(176),
                grid_label: Color32::from_gray(60),
                pill_bg: Color32::from_rgba_unmultiplied(250, 250, 250, 230),
                pill_text: Color32::from_gray(20),
                ok: Color32::from_rgb(22, 128, 60),
                busy: Color32::from_rgb(176, 110, 0),
                error: Color32::from_rgb(190, 30, 30),
                accent: Color32::from_rgb(20, 100, 210),
                selection: Color32::from_rgb(20, 100, 210),
                overlay: Color32::from_rgb(230, 120, 0),
                overlay_halo: Color32::from_rgba_unmultiplied(0, 0, 0, 140),
                field_bg: Color32::from_gray(228),
                book_page: Color32::from_rgb(226, 224, 217),
            }
        }
    }
}
