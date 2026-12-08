//! Reading the page-shape sheet on a page (Pages card): how straight,
//! square and evenly spaced its centimetre lines came out after the
//! flattening.

use super::*;

/// The reading of one capture's pages: per page, its lines in words (or
/// why none).
pub(crate) type SheetReading = (u64, Vec<Result<Vec<String>, String>>);

/// The reading of one page in words: lines found, lean, bend, gaps, and
/// how far off square. `calibrated`: the gaps are true mm.
pub(crate) fn describe(r: &pagelifter_pages::GridReport, calibrated: bool) -> Vec<String> {
    let mut out = vec![format!(
        "{} upright and {} level centimetre lines found{}.",
        r.upright.lines.len(),
        r.level.lines.len(),
        if calibrated {
            ""
        } else {
            " (uncalibrated: the gaps are measured against the grid's own median, \
             taken as 10 mm)"
        }
    )];
    let median = |mut v: Vec<f64>| -> Option<f64> {
        if v.is_empty() {
            return None;
        }
        v.sort_by(f64::total_cmp);
        Some(v[v.len() / 2])
    };
    let mut leans = [None, None];
    for (i, (name, f, gap_name)) in [
        ("Upright", &r.upright, "left to right"),
        ("Level", &r.level, "top to bottom"),
    ]
    .into_iter()
    .enumerate()
    {
        if f.lines.is_empty() {
            continue;
        }
        let lean = median(f.lines.iter().map(|l| l.lean).collect());
        leans[i] = lean;
        let (lo, hi) = f.lines.iter().fold((f64::MAX, f64::MIN), |(a, b), l| {
            (a.min(l.lean), b.max(l.lean))
        });
        let bend = f.lines.iter().fold(0.0f64, |m, l| m.max(l.bend));
        let mut s = format!(
            "{name} lines: lean {lo:+.1}° to {hi:+.1}° (median {:+.1}°), bend at most {bend:.1} mm",
            lean.unwrap_or(0.0)
        );
        if !f.gaps.is_empty() {
            let (gl, gh) = f
                .gaps
                .iter()
                .fold((f64::MAX, f64::MIN), |(a, b), &g| (a.min(g), b.max(g)));
            s += &format!("; 1 cm gaps {gap_name} {gl:.1}–{gh:.1} mm");
        }
        out.push(s.replace('-', "\u{2212}") + ".");
    }
    if let [Some(u), Some(l)] = leans {
        // Upright leaning right going down (+) and level falling going
        // right (+) both turn the grid the same way: their sum is shear.
        let shear = u + l;
        out.push(format!(
            "Off square by {:.1}° (upright and level lines turned {}).",
            shear.abs(),
            if shear.abs() < 0.2 {
                "alike: the page is only turned, not sheared"
            } else {
                "differently: the page is sheared"
            }
        ));
    }
    out
}

impl PageLifterApp {
    /// "Read the page-shape sheet": a button for the shown capture, and
    /// what was read when it is this one.
    pub(crate) fn sheet_read_ui(&mut self, ui: &mut egui::Ui, c: &Capture) {
        let files: Vec<PathBuf> = match (&self.project, self.proc_of(c).and_then(|s| s.pages())) {
            (Some(p), Some(pr)) => pr
                .pages
                .iter()
                .map(|f| p.derived_dir(c).join(&f.file))
                .collect(),
            _ => Vec::new(),
        };
        let busy = self.sheet_busy.is_some();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !busy && !files.is_empty(),
                    egui::Button::new(if busy {
                        "◌ Reading the sheet…"
                    } else {
                        "Read the page-shape sheet"
                    }),
                )
                .on_hover_text(
                    "For a shot of the page-shape sheet (Calibration card: Save page-shape \
                     sheet) laid in the book as a page: finds its bold centimetre lines on \
                     the flattened pages and says how straight, square and evenly spaced \
                     they came out. Nothing is changed.",
                )
                .on_disabled_hover_text("Wait until this shot's pages are made")
                .clicked()
            {
                self.start_sheet_read(c, files);
            }
        });
        let Some((id, pages)) = &self.sheet_reading else {
            return;
        };
        if *id != c.id {
            return;
        }
        let many = pages.len() > 1;
        for (i, p) in pages.iter().enumerate() {
            if many {
                ui.label(RichText::new(format!("Page {}", i + 1)).strong());
            }
            match p {
                Ok(lines) => {
                    for l in lines {
                        ui.label(l.as_str());
                    }
                }
                Err(e) => {
                    ui.label(RichText::new(e.as_str()).weak());
                }
            }
        }
    }

    fn start_sheet_read(&mut self, c: &Capture, files: Vec<PathBuf>) {
        let calibrated = self.cal_of(c).is_some();
        let ppi = self
            .proc_of(c)
            .and_then(|s| s.pages())
            .and_then(|pr| pr.geometry.as_ref())
            .and_then(|g| g.rectify.as_ref())
            .map(|r| r.ppi as f64)
            .filter(|_| calibrated);
        let id = c.id;
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = self.ctx.clone();
        self.sheet_reading = None;
        std::thread::Builder::new()
            .name("sheet-read".into())
            .spawn(move || {
                let pages = files
                    .iter()
                    .map(|f| {
                        let img = image::open(f)
                            .map_err(|e| format!("Could not open the page: {e}"))?
                            .to_rgb8();
                        // The sheet always shows lines both ways; text rows
                        // alone can pass for a few level lines.
                        pagelifter_pages::read_grid(&img, ppi)
                            .filter(|r| r.upright.lines.len() >= 3 && r.level.lines.len() >= 3)
                            .map(|r| describe(&r, ppi.is_some()))
                            .ok_or_else(|| "No page-shape sheet found on this page.".to_string())
                    })
                    .collect();
                let _ = tx.send((id, pages));
                ctx.request_repaint();
            })
            .expect("spawn sheet-read");
        self.sheet_busy = Some(rx);
    }

    pub(crate) fn poll_sheet_read(&mut self) {
        let Some(rx) = &self.sheet_busy else { return };
        let Ok(r) = rx.try_recv() else { return };
        self.sheet_busy = None;
        self.sheet_reading = Some(r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pagelifter_pages::{GridFamily, GridLine, GridReport};

    fn line(lean: f64, bend: f64) -> GridLine {
        GridLine {
            pts: Vec::new(),
            lean,
            bend,
            at: 0.0,
            ink: 1.0,
        }
    }

    #[test]
    fn a_reading_in_words() {
        let r = GridReport {
            upright: GridFamily {
                lines: vec![line(0.9, 0.2), line(1.1, 0.4), line(1.0, 0.3)],
                gaps: vec![9.6, 10.2],
                period: 40.0,
            },
            level: GridFamily {
                lines: vec![line(-0.3, 0.1), line(-0.3, 0.5)],
                gaps: vec![10.0],
                period: 40.0,
            },
            px_per_mm: 4.0,
        };
        let d = describe(&r, true);
        assert_eq!(d[0], "3 upright and 2 level centimetre lines found.");
        assert!(d[2].contains("\u{2212}0.3°"), "{}", d[2]);
        assert!(
            d[1].contains("median +1.0°") && d[1].contains("9.6–10.2 mm"),
            "{}",
            d[1]
        );
        assert!(d[2].contains("bend at most 0.5 mm"), "{}", d[2]);
        assert!(
            d[3].starts_with("Off square by 0.7°") && d[3].contains("sheared"),
            "{}",
            d[3]
        );
        assert!(describe(&r, false)[0].contains("uncalibrated"));
    }
}
