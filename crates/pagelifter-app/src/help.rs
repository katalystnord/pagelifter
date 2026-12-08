//! The Help screen: the manual (docs/MANUAL.md, built in), with a list of
//! its sections. The manual uses a small Markdown subset: `#`/`##`
//! headings, paragraphs (one per line), `- ` bullets, `1. ` steps and
//! `**bold**`.

use egui::text::LayoutJob;
use egui::{FontId, RichText, TextFormat};

pub const MANUAL: &str = include_str!("../../../docs/MANUAL.md");

/// The manual's sections: (heading, lines). The first is the introduction
/// (heading: the title).
pub fn sections() -> Vec<(String, Vec<&'static str>)> {
    let mut out: Vec<(String, Vec<&'static str>)> = Vec::new();
    for line in MANUAL.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            out.push((h.trim().to_string(), Vec::new()));
        } else if let Some(t) = line.strip_prefix("# ") {
            out.push((t.trim().to_string(), Vec::new()));
        } else if let Some(s) = out.last_mut() {
            s.1.push(line);
        }
    }
    out
}

/// One line of text with **bold** parts.
fn rich(ui: &egui::Ui, text: &str, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let normal = ui.visuals().text_color();
    let strong = ui.visuals().strong_text_color();
    for (i, part) in text.split("**").enumerate() {
        let bold = i % 2 == 1;
        let mut f = TextFormat::simple(
            FontId::proportional(size),
            if bold { strong } else { normal },
        );
        if bold {
            f.font_id = FontId::proportional(size);
        }
        job.append(part, 0.0, f);
    }
    job.wrap.max_width = ui.available_width();
    job
}

/// A bullet or numbered step: the mark, then the text wrapped beside it.
fn item(ui: &mut egui::Ui, mark: &str, text: &str) {
    ui.horizontal_top(|ui| {
        ui.add_sized([18.0, 16.0], egui::Label::new(RichText::new(mark).strong()));
        ui.vertical(|ui| {
            let job = rich(ui, text, 14.0);
            ui.label(job);
        });
    });
}

/// Draws a section's body.
pub fn body(ui: &mut egui::Ui, lines: &[&str]) {
    for line in lines {
        let l = line.trim_end();
        if l.is_empty() {
            ui.add_space(6.0);
        } else if let Some(t) = l.strip_prefix("- ") {
            item(ui, "•", t);
        } else if let Some((n, t)) = l.split_once(". ").filter(|(n, _)| n.parse::<u32>().is_ok()) {
            item(ui, &format!("{n}."), t);
        } else {
            let job = rich(ui, l, 14.0);
            ui.label(job);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manual_has_its_sections() {
        let s = sections();
        let names: Vec<&str> = s.iter().map(|x| x.0.as_str()).collect();
        for want in [
            "Camera calibration",
            "Ruler and Measure",
            "Crop and reference page",
        ] {
            assert!(names.contains(&want), "{names:?}");
        }
        let ruler = &s.iter().find(|x| x.0 == "Ruler and Measure").unwrap().1;
        assert!(ruler.iter().any(|l| l.contains("exact at mat level")));
    }
}
