//! The left rail and its cards, and the right panel.

use super::*;

/// The cards on the canvas's left rail: what goes in (how each capture is
/// read). What comes out is in the right panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailCard {
    Calibration,
    Mat,
    Pages,
    Crop,
    Text,
    Capture,
}

impl RailCard {
    pub const ALL: [RailCard; 6] = [
        RailCard::Calibration,
        RailCard::Mat,
        RailCard::Pages,
        RailCard::Crop,
        RailCard::Text,
        RailCard::Capture,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RailCard::Calibration => "Calibration",
            RailCard::Mat => "Mat",
            RailCard::Pages => "Pages",
            RailCard::Crop => "Crop",
            RailCard::Text => "Text",
            RailCard::Capture => "Capture",
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            RailCard::Calibration => {
                "The camera's scale and tilt: one calibration per camera height, measured \
                 with the printed sheet; and the one this page is made with"
            }
            RailCard::Mat => "The empty mat and the page holders, so they are told from the pages",
            RailCard::Pages => {
                "How many pages each shot holds, and how they were found: outline, spine, turning, AI flattening"
            }
            RailCard::Crop => "Page size, crop and the reference page",
            RailCard::Text => "Reading the text (OCR), and its language",
            RailCard::Capture => "The photo itself: when and how it was taken; reshoot it",
        }
    }

    pub(crate) fn key(self) -> egui::Key {
        match self {
            RailCard::Calibration => egui::Key::Num1,
            RailCard::Mat => egui::Key::Num2,
            RailCard::Pages => egui::Key::Num3,
            RailCard::Crop => egui::Key::Num4,
            RailCard::Text => egui::Key::Num5,
            RailCard::Capture => egui::Key::Num6,
        }
    }
}

/// Which part of the page report to show: what shapes the pages (left
/// rail) or what came of them (right panel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Input,
    Result,
}

/// The width the rail takes at the page area's left (its margin, buttons
/// and gap): the page and the thumbnails start right of it.
pub(crate) const RAIL_W: f32 = 104.0;

/// A rail card's icon, drawn (the font has no symbols), centred on `c`.
pub(crate) fn rail_icon(p: &egui::Painter, card: RailCard, c: Pos2, col: Color32) {
    let st = Stroke::new(1.5, col);
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(c + Vec2::new(x0, y0), c + Vec2::new(x1, y1))
    };
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([c + Vec2::new(a.0, a.1), c + Vec2::new(b.0, b.1)], st);
    };
    match card {
        RailCard::Calibration => {
            // A ruler.
            p.rect_stroke(r(-11.0, -5.0, 11.0, 5.0), 1.5, st, egui::StrokeKind::Middle);
            for (i, x) in [-7.0, -3.5, 0.0, 3.5, 7.0].into_iter().enumerate() {
                line((x, -5.0), (x, if i % 2 == 0 { 0.0 } else { -2.0 }));
            }
        }
        RailCard::Mat => {
            // The mat, with a holder on it.
            p.rect_stroke(r(-11.0, -8.0, 11.0, 8.0), 2.0, st, egui::StrokeKind::Middle);
            p.rect_filled(r(-3.0, -2.0, 3.0, 8.0), 2.0, col);
        }
        RailCard::Pages => {
            // An open book.
            let left = [
                c + Vec2::new(0.0, -6.0),
                c + Vec2::new(-11.0, -8.0),
                c + Vec2::new(-11.0, 7.0),
                c + Vec2::new(0.0, 9.0),
            ];
            let right = [
                c + Vec2::new(0.0, -6.0),
                c + Vec2::new(11.0, -8.0),
                c + Vec2::new(11.0, 7.0),
                c + Vec2::new(0.0, 9.0),
            ];
            p.add(egui::Shape::closed_line(left.to_vec(), st));
            p.add(egui::Shape::closed_line(right.to_vec(), st));
        }
        RailCard::Crop => {
            line((-7.0, -11.0), (-7.0, 7.0));
            line((-7.0, 7.0), (11.0, 7.0));
            line((-11.0, -7.0), (7.0, -7.0));
            line((7.0, -7.0), (7.0, 11.0));
        }
        RailCard::Text => {
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                "Aa",
                egui::FontId::proportional(17.0),
                col,
            );
        }
        RailCard::Capture => {
            // A camera.
            p.rect_stroke(r(-11.0, -5.0, 11.0, 8.0), 2.0, st, egui::StrokeKind::Middle);
            p.rect_stroke(r(-4.0, -8.0, 4.0, -5.0), 1.0, st, egui::StrokeKind::Middle);
            p.circle_stroke(c + Vec2::new(0.0, 1.5), 4.0, st);
        }
    }
}

impl PageLifterApp {
    /// Output: a shot of two pages kept as separate pages or as one whole
    /// spread (as shot is chosen per shot, under Pages). A change processes
    /// every page again.
    pub(crate) fn output_ui(&mut self, ui: &mut egui::Ui) {
        let before = self.output;
        let was = self.lossless;
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Two pages in a shot:");
                for o in [Output::Separate, Output::Spread] {
                    if ui
                        .add(egui::Button::selectable(self.output == o, o.label()))
                        .on_hover_text(o.hint())
                        .clicked()
                    {
                        self.output = o;
                    }
                }
            });
            ui.checkbox(
                &mut self.lossless,
                "Lossless copies (PNG) for Export images",
            )
            .on_hover_text(
                "Also keep every page as a PNG, straight from flattening and before the \
                 Look: Export images then writes PNG files with no JPEG loss, for other \
                 programs, for example ScanTailor. About 5× the disk space of the JPEG pages (4–7 MB a page); \
                 every page is made again.",
            );
            ui.checkbox(&mut self.skip_blank, "Leave blank pages out of the PDF")
                .on_hover_text(
                    "Blank pages (no text, next to no ink) are found as pages are read and \
                     marked under the page above.",
                );
        });
        if self.output != before || self.lossless != was {
            self.requeue_all();
        }
    }

    /// Page look: whiter paper, and colour / grey / black and white. Any
    /// change remakes the pages from their colour masters (quick: the text
    /// is not read again).
    pub(crate) fn look_ui(&mut self, ui: &mut egui::Ui) {
        let before = self.look;
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.look.whiter, "Whiter paper")
                    .on_hover_text(
                        "Make the paper white and even: its own colour (yellowed paper, the \
                 lamp's tint) and shading are taken out; the print is left as it is.",
                    );
                ui.checkbox(&mut self.look.clean, "Remove specks")
                    .on_hover_text(
                        "Take out specks: tiny dark marks (under 0.8 mm) on plain paper with no \
                 print within 2.5 mm — dust, dirt, flecks. Dots on å ä ö, full stops \
                 and pictures are left alone.",
                    );
                ui.checkbox(&mut self.look.edges, "Clean edges")
                    .on_hover_text(
                        "Fill dark strips along the page's edges (mat left in the cut-out, the \
                 shadow beside the page) with the paper colour. Only grey strips that hold \
                 their width along the edge and end in a sharp step to the page: a picture \
                 running off the page is left alone.",
                    );
            });
            ui.horizontal_wrapped(|ui| {
                for c in Colours::ALL {
                    ui.selectable_value(&mut self.look.colours, c, c.label())
                        .on_hover_text(match c {
                            Colours::Colour => "The pages in colour.",
                            Colours::Grey => "The pages in shades of grey (smaller files).",
                            Colours::BlackWhite => {
                                "Print black, paper white: crisp text, smallest files. \
                             Pictures become black-and-white dots."
                            }
                        });
                }
            });
        });
        if self.look != before {
            self.look_draft = Look {
                adjust: self.look_draft.adjust,
                ..self.look
            };
            self.requeue_all();
        }
    }

    /// The text language: changing it reads every page again.
    pub(crate) fn language_picker(&mut self, ui: &mut egui::Ui, salt: &str) {
        let label = ui.label("Language");
        let before = self.language;
        egui::ComboBox::from_id_salt(salt)
            .selected_text(self.language.label())
            .show_ui(ui, |ui| {
                for l in pagelifter_ocr::Language::ALL {
                    let name = match l.script() {
                        Some(s) if !s.downloaded() => {
                            format!("{} (downloads {:.0} MB)", l.label(), s.bytes as f32 / 1e6)
                        }
                        _ => l.label().to_string(),
                    };
                    ui.selectable_value(&mut self.language, l, name);
                }
            })
            .response
            .labelled_by(label.id)
            .on_hover_text(
                "The language of the text. Only its letters are read, so look-alikes from \
                 other languages (â, ā or õ instead of å, ä, ö) cannot appear. Changing it \
                 reads every page again.",
            );
        if self.language != before {
            self.requeue_all();
        }
    }

    /// A language whose script needs its own recogniser: until it is
    /// downloaded, what is missing and the button to get it, then the
    /// download's progress.
    pub(crate) fn script_download_ui(&mut self, ui: &mut egui::Ui) {
        let Some(script) = self.language.script() else {
            return;
        };
        if script.downloaded() {
            return;
        }
        let pal = Palette::for_dark_mode(ui.visuals().dark_mode);
        let mb = script.bytes as f32 / 1e6;
        match self.script_dl.as_ref().map(|d| (d.clone(), d.ended())) {
            Some((d, None)) => {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::ProgressBar::new(d.fraction())
                            .desired_width(160.0)
                            .show_percentage(),
                    );
                    ui.label(format!("Downloading the {} reader…", script.name));
                    if ui.button("Stop").clicked() {
                        d.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                });
            }
            ended => {
                ui.label(
                    RichText::new(format!(
                        "{} text needs the {} reader, which is not downloaded yet. \
                         Until then the pages are made without their text.",
                        self.language.label(),
                        script.name
                    ))
                    .color(pal.busy),
                );
                if let Some((_, Some(Err(e)))) = &ended {
                    ui.label(RichText::new(e).color(pal.error).small());
                }
                if ui
                    .button(format!("Download the {} reader ({mb:.0} MB)", script.name))
                    .on_hover_text(format!(
                        "PaddleOCR's {} text recogniser (PP-OCRv5, Apache-2.0) from Hugging \
                         Face, the version tested, checked before use, and kept in your data \
                         folder. Then every page's text is read with it.",
                        script.name
                    ))
                    .clicked()
                {
                    self.script_dl = Some(crate::lama::start_spec(
                        crate::lama::Spec::script(script),
                        ui.ctx().clone(),
                    ));
                }
            }
        }
    }

    /// The "Level text lines" checkbox (the Pages card).
    pub(crate) fn level_lines_toggle(&mut self, ui: &mut egui::Ui) {
        if ui
            .checkbox(&mut self.level_lines, "Level text lines")
            .on_hover_text(
                "After the flattening, finds the page's lines of text and makes them run \
                 level: the page is turned to its text block if that sits turned, then \
                 shifted up and down, smoothly, for bends the edges don't show, and \
                 sideways so the sides of its text columns stand upright. Pages with \
                 fewer than four lines of text are left as they are. Every page is made \
                 again when this changes.",
            )
            .changed()
        {
            self.requeue_all();
        }
    }

    /// The AI flattening checkbox (the Pages card).
    pub(crate) fn ai_flatten_toggle(&mut self, ui: &mut egui::Ui) {
        if ui
            .checkbox(&mut self.ai_flatten, "AI flattening")
            .on_hover_text(
                "Straightens the text lines further after the edge-based flattening, with \
                 the AADD model on this computer. The page keeps its true size. Every \
                 page is made again when this changes.",
            )
            .changed()
        {
            self.requeue_all();
        }
    }

    /// The capture the rail's cards and the right panel are about: the one
    /// picked alone in All pages, else the one in Page view, else the last.
    /// (The capture, its index, the number of captures, picked — not last.)
    pub(crate) fn shown_capture(&self) -> Option<(Capture, usize, usize, bool)> {
        let proj = self.project.as_ref()?;
        let grid_one = (self.mode == CentreMode::Grid && self.grid_sel.len() == 1)
            .then(|| *self.grid_sel.iter().next().unwrap());
        let picked = grid_one.is_some() || self.selected.is_some();
        let id = grid_one
            .or(self.selected)
            .or_else(|| proj.file.pages.last().map(|c| c.id))?;
        let idx = proj.index_of(id)?;
        Some((
            proj.file.pages[idx].clone(),
            idx,
            proj.file.pages.len(),
            picked,
        ))
    }

    pub(crate) fn shown_title(idx: usize, n: usize, picked: bool) -> String {
        if picked {
            format!("Page {} of {n}", idx + 1)
        } else {
            format!("Last capture · page {} of {n}", idx + 1)
        }
    }

    /// The right panel: what comes out — the finished pages (live while the
    /// image is being corrected), how they are cleaned up, saved and
    /// corrected, and the text read from them.
    pub(crate) fn output_panel(&mut self, ui: &mut egui::Ui) {
        let shown = self.shown_capture();
        match &shown {
            Some((c, idx, n, picked)) => {
                ui.heading(Self::shown_title(*idx, *n, *picked));
                ui.add_space(4.0);
                self.result_preview(ui, c);
                ui.add_space(6.0);
                self.pages_found(ui, c, Part::Result);
            }
            None => {
                ui.heading("Result");
                ui.label(RichText::new("Nothing captured yet.").weak());
                ui.add_space(4.0);
                ui.label(
                    "What comes out of each capture shows here: the finished pages, how \
                     they are cleaned up and saved, and the text read from them. How the \
                     pages are found is on the left of the page area.",
                );
            }
        }
        // Each section folds away (click its title), so what is not needed
        // takes no room; the choice is remembered.
        let section = |ui: &mut egui::Ui, title: &str| {
            ui.add_space(6.0);
            ui.separator();
            egui::CollapsingHeader::new(RichText::new(title).strong())
                .id_salt(("right-section", title.to_string()))
                .default_open(true)
        };
        // A step clicked in the steps row: its section opens and comes into view.
        let want = self.open_section.take();
        let opened = |ui: &mut egui::Ui, title: &'static str| {
            let h = section(ui, title);
            if want == Some(title) {
                h.open(Some(true))
            } else {
                h
            }
        };
        let scroll = |r: &egui::Response, title: &'static str| {
            if want == Some(title) {
                r.scroll_to_me(Some(egui::Align::TOP));
            }
        };
        let r =
            opened(ui, "Clean-up").show(ui, |ui| self.fingers_ui(ui, shown.as_ref().map(|s| &s.0)));
        scroll(&r.header_response, "Clean-up");
        let r = opened(ui, "Output").show(ui, |ui| self.output_ui(ui));
        scroll(&r.header_response, "Output");
        let r = opened(ui, "Image").show(ui, |ui| self.image_section(ui));
        scroll(&r.header_response, "Image");
        if let Some((c, ..)) = &shown {
            section(ui, "Text").show(ui, |ui| self.text_section(ui, c));
        }
    }

    /// The finished pages of `c`, as large as the panel allows; the capture
    /// itself until they are made.
    pub(crate) fn result_preview(&mut self, ui: &mut egui::Ui, c: &Capture) {
        let w = ui.available_width();
        if let Some((pages, previewing)) = self.result_textures(c) {
            let frames = self.result_frames(c);
            let size = pages
                .iter()
                .map(|(_, r)| *r)
                .chain(frames.iter().flatten().copied())
                .fold(Vec2::ZERO, |a, r| {
                    Vec2::new(a.x.max(r.max.x), a.y.max(r.max.y))
                });
            let scale = (w / size.x).min(420.0 / size.y);
            let (rect, _) = ui.allocate_exact_size(size * scale, Sense::hover());
            let painter = ui.painter_at(rect);
            let pal = Palette::for_dark_mode(ui.ctx().theme() == egui::Theme::Dark);
            for (i, (t, r)) in pages.iter().enumerate() {
                let r = Rect::from_min_size(rect.min + r.min.to_vec2() * scale, r.size() * scale);
                let painter = match frames.get(i).copied().flatten() {
                    Some(f) => {
                        let f = Rect::from_min_size(
                            rect.min + f.min.to_vec2() * scale,
                            f.size() * scale,
                        );
                        painter.rect_filled(f, 0.0, pal.book_page);
                        painter.with_clip_rect(f.intersect(rect))
                    }
                    None => painter.clone(),
                };
                painter.image(
                    t.id(),
                    r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            if previewing {
                ui.label(
                    RichText::new("Preview of the image corrections")
                        .weak()
                        .small(),
                );
            }
        } else if let Some(t) = self.pages_tex.get(&c.id) {
            let s = t.display.resolution_vec2();
            ui.image(egui::load::SizedTexture::new(
                t.display.id(),
                Vec2::new(w, w * s.y / s.x),
            ));
            ui.label(
                RichText::new("The capture — its pages are not made yet")
                    .weak()
                    .small(),
            );
        } else {
            ui.label(RichText::new("decoding…").weak());
        }
    }

    /// Rail card: the photo itself — its facts, reshoot, its folder.
    pub(crate) fn capture_card(&mut self, ui: &mut egui::Ui, c: &Capture) {
        let Some(dir) = self.project.as_ref().map(|p| p.dir.clone()) else {
            return;
        };
        let id = c.id;
        if let Some(t) = self.pages_tex.get(&id) {
            let w = ui.available_width();
            let s = t.display.resolution_vec2();
            ui.image(egui::load::SizedTexture::new(
                t.display.id(),
                Vec2::new(w, w * s.y / s.x),
            ));
        }
        ui.add_space(6.0);
        egui::Grid::new("capture-facts")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label("Size");
                ui.label(format!(
                    "{} × {} · {:.1} MB",
                    c.width,
                    c.height,
                    c.bytes as f32 / 1e6
                ));
                ui.end_row();
                ui.label("Taken");
                ui.label(if c.trigger == Trigger::Photo {
                    format!("added {}", c.taken_at.format("%Y-%m-%d %H:%M"))
                } else {
                    format!(
                        "{} · {:.2} s after trigger",
                        c.taken_at.format("%H:%M:%S"),
                        c.latency_ms as f32 / 1000.0
                    )
                });
                ui.end_row();
                ui.label("Trigger");
                ui.label(match c.trigger {
                    Trigger::OnScreenButton => "Capture button",
                    Trigger::SpaceKey => "Space key",
                    Trigger::ScanButton => "Scan button",
                    Trigger::Timer => "Timer",
                    Trigger::Voice => "Voice (\u{201c}scan\u{201d})",
                    Trigger::AutoTurn => "Auto page turn",
                    Trigger::Photo => "Added from a photo",
                });
                ui.end_row();
                ui.label("Focus");
                ui.label(format!(
                    "{} {}",
                    if c.focus_auto { "Auto," } else { "Manual," },
                    c.focus_position.map_or("—".into(), |p| p.to_string())
                ));
                ui.end_row();
                ui.label("File");
                ui.label(&c.file);
                ui.end_row();
                if !c.replaced.is_empty() {
                    ui.label("Reshot");
                    ui.label(format!("{}× (earlier shots kept)", c.replaced.len()));
                    ui.end_row();
                }
            });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.pending.is_none() && self.streaming(),
                    egui::Button::new("↻ Reshoot this page"),
                )
                .on_hover_text("Take this page again; the earlier shot is kept on disk")
                .clicked()
            {
                self.reshoot(id);
            }
            if ui
                .button("Open folder")
                .on_hover_text(dir.display().to_string())
                .clicked()
            {
                open_path(&dir);
            }
        });
    }

    /// The page's recognised text: status, the text itself (selectable), and
    /// the switch that draws what was read onto the page.
    pub(crate) fn text_section(&mut self, ui: &mut egui::Ui, c: &Capture) {
        if !self.read_text {
            ui.label(RichText::new("Text reading is off: turn it on in Text, on the left.").weak());
            return;
        }
        ui.label(
            RichText::new(format!(
                "Read in {} — change it in Text, on the left",
                self.language.label()
            ))
            .weak(),
        );
        match self.proc_of(c) {
            None => {
                ui.label(RichText::new("Not processed yet.").weak());
            }
            Some(ProcState::Queued { .. } | ProcState::Working { .. }) => {
                ui.label(RichText::new("◌ Reading text…").weak());
            }
            Some(ProcState::Failed { .. }) => {
                ui.label(RichText::new("No text: processing failed (see Pages).").weak());
            }
            Some(ProcState::Done { texts, secs, .. }) => {
                let texts = texts.clone();
                let lines: usize = texts.iter().map(|t| t.lines.len()).sum();
                let words: usize = texts
                    .iter()
                    .flat_map(|t| &t.lines)
                    .map(|l| l.words.len())
                    .sum();
                let when = secs.map_or(String::new(), |s| format!(" · processed in {s:.1} s"));
                ui.label(
                    RichText::new(format!("{lines} lines · {words} words{when} · PP-OCRv6")).weak(),
                );
                let all = if texts.len() == 1 {
                    texts[0].text()
                } else {
                    texts
                        .iter()
                        .enumerate()
                        .map(|(k, t)| format!("— page {} —\n{}", k + 1, t.text()))
                        .collect::<Vec<_>>()
                        .join("\n\n")
                };
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.show_text_boxes, "Show text boxes on the page")
                        .on_hover_text(
                            "Outline every word that was read, on the flattened pages in Page view",
                        );
                    if ui
                        .add_enabled(!all.is_empty(), egui::Button::new("Copy text"))
                        .clicked()
                    {
                        ui.ctx().copy_text(all.clone());
                    }
                });
                if lines == 0 {
                    ui.label(RichText::new("No text found on this page.").weak());
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("page-text")
                        .max_height(220.0)
                        .show(ui, |ui| {
                            let mut view = all.as_str();
                            ui.add(
                                egui::TextEdit::multiline(&mut view)
                                    .desired_width(f32::INFINITY)
                                    .font(egui::TextStyle::Monospace),
                            );
                        });
                }
            }
        }
    }

    /// What became of the capture: on the rail (`Part::Input`) how its
    /// pages were found and what can be corrected; in the right panel
    /// (`Part::Result`) the pages made, their numbers and warnings.
    pub(crate) fn pages_found(&mut self, ui: &mut egui::Ui, c: &Capture, part: Part) {
        let input = part == Part::Input;
        let px_per_mm = self.px_per_mm_of(c);
        if input {
            self.page_calibration_ui(ui, c);
        }
        match self.proc_of(c) {
            None => {
                ui.label(RichText::new("Not processed yet.").weak());
                if input && ui.button("Process").clicked() {
                    self.queue_processing(c);
                }
            }
            Some(ProcState::Queued { .. }) => {
                ui.label(RichText::new("◌ Waiting…").weak());
            }
            Some(ProcState::Working {
                stage: Stage::Pages,
                ..
            }) => {
                ui.label(RichText::new("◌ Finding, flattening and cropping the pages…").weak());
            }
            Some(ProcState::Failed { msg, .. }) => {
                ui.label(RichText::new(format!("Processing failed: {msg}")).weak());
                if input && ui.button("Try again").clicked() {
                    self.queue_processing(c);
                }
            }
            Some(s) => {
                let Some(pr) = s.pages().cloned() else { return };
                let read = matches!(s, ProcState::Done { .. });
                self.found_geometry_ui(ui, c, &pr, input, px_per_mm);
                self.made_pages_ui(ui, c, &pr, input, read);
                let hint = if self.output_of(c) == Output::AsShot {
                    "Page view shows the result (Result) or the capture with what was found \
                     drawn on it (Original)."
                } else if self.cal_of(c).is_none() {
                    "Page view shows the result (Flattened) or the capture with what was \
                     found drawn on it (Original). Flattening assumes the uncalibrated \
                     camera height (≈ 450 mm)."
                } else {
                    "Page view shows the result (Flattened) or the capture with what was \
                     found drawn on it (Original)."
                };
                if input {
                    ui.label(RichText::new(hint).weak().small());
                }
            }
        }
    }

    /// The pages found on the shot, with the outline and spine controls.
    fn found_geometry_ui(
        &mut self,
        ui: &mut egui::Ui,
        c: &Capture,
        pr: &Processed,
        input: bool,
        px_per_mm: f32,
    ) {
        match (&pr.geometry, &pr.note) {
            (Some(g), note) if input => {
                if let Some(n) = note {
                    ui.label(RichText::new(n).color(ui.visuals().warn_fg_color));
                }
                if g.text_outside > 0.0 {
                    ui.label(
                        RichText::new(format!(
                            "About {:.0} % of the text in this shot lies outside the page \
                             outline. Check the outline, and drag its corners if it is wrong.",
                            g.text_outside * 100.0
                        ))
                        .color(ui.visuals().warn_fg_color),
                    );
                }
                let n = g.pages.len();
                let lift = g.pages.iter().map(|p| p.max_lift).fold(0.0, f32::max) / px_per_mm;
                let joined = pr.pages.iter().any(|p| p.seam.is_some());
                ui.label(format!(
                    "{n} page{} found{} · flattened{} and cut out{}",
                    if n == 1 { "" } else { "s" },
                    if !g.left_out.is_empty() {
                        ": the one facing the camera (the other, turned away, is left out)"
                    } else if g.spine.is_some() && !joined {
                        ", split at the spine"
                    } else {
                        ""
                    },
                    if self.ai_flatten && note.is_none() {
                        " (edges + AI)"
                    } else {
                        ""
                    },
                    if joined {
                        ", kept together as one spread (Output)"
                    } else {
                        ""
                    },
                ));
                if self.level_lines && note.is_none() {
                    ui.label(if pr.levelled > 0 {
                        let mut t = format!("Levelled by {} lines of text", pr.levelled);
                        if pr.level_turned != 0.0 {
                            t += &format!(", turned {:+.1}° to the text", pr.level_turned);
                        }
                        if pr.level_columns > 0 {
                            t += &format!(", set upright by {} column sides", pr.level_columns);
                        }
                        t
                    } else {
                        "Text lines: already level, or too few to go by".to_string()
                    });
                }
                ui.label(
                    RichText::new(format!(
                        "Turned {:+.1}° · page lifts up to {lift:.0} mm · {}",
                        g.angle_deg,
                        if joined {
                            pr.pages
                                .iter()
                                .map(|p| format!("{}×{} px", p.width, p.height))
                                .collect::<Vec<_>>()
                                .join(", ")
                        } else {
                            self.page_mm(c)
                                .unwrap_or_default()
                                .iter()
                                .zip(&pr.pages)
                                .map(|(m, p)| {
                                    format!(
                                        "{:.0}×{:.0} mm ({}×{} px)",
                                        m[0], m[1], p.width, p.height
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(", ")
                        }
                    ))
                    .weak(),
                );
                if g.spine.is_some() && !joined {
                    let mut reset = false;
                    ui.horizontal_wrapped(|ui| {
                        if c.spine.is_some() {
                            ui.label(
                                "Spine: put by hand (in Original, drag an end or the line \
                                 to move it)",
                            );
                            reset = ui
                                .small_button("Automatic")
                                .on_hover_text("Find the spine again")
                                .clicked();
                        } else {
                            ui.label(
                                RichText::new(
                                    "Spine: found — if it is wrong, drag the green \
                                     line, or one of its ends, in Original",
                                )
                                .weak(),
                            );
                        }
                    });
                    if reset {
                        self.put_spine(c.id, None);
                    }
                }
                let mut reset_outline = false;
                ui.horizontal_wrapped(|ui| {
                    if c.outline.is_some() {
                        ui.label("Outline: corrected by hand (its corners, in Original)");
                        reset_outline = ui
                            .small_button("Automatic")
                            .on_hover_text("Use the outline as found again")
                            .clicked();
                    } else {
                        ui.label(
                            RichText::new(
                                "Outline: found — if it is wrong, drag its corners in \
                                 Original (Edit outline: whole edges too)",
                            )
                            .weak(),
                        );
                    }
                });
                if reset_outline {
                    self.put_outline(c.id, None);
                }
            }
            (Some(_), _) => {
                // The result: each page's size.
                let sizes = self.page_mm(c).unwrap_or_default();
                let joined = pr.pages.iter().any(|p| p.seam.is_some());
                let text = pr
                    .pages
                    .iter()
                    .enumerate()
                    .map(|(k, p)| match sizes.get(k) {
                        Some(m) if !joined => format!(
                            "{:.0} × {:.0} mm ({} × {} px)",
                            m[0], m[1], p.width, p.height
                        ),
                        _ => format!("{} × {} px", p.width, p.height),
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                ui.label(RichText::new(text).weak());
            }
            (None, _) if !input => {
                ui.label(RichText::new("The whole capture, as one page.").weak());
            }
            (None, _) if self.output_of(c) == Output::AsShot => {
                ui.label(
                    "As shot: the whole photo, not flattened, cut out or turned \
                     (Output, right panel).",
                );
            }
            (None, note) => {
                ui.label(format!(
                    "No page outline found{} — the whole capture is used as one page.",
                    note.as_ref().map_or(String::new(), |n| format!(" ({n})"))
                ));
                // A correction by hand that cannot be used must be undoable here.
                if c.outline.is_some() || c.spine.is_some() {
                    let mut reset = false;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("The outline or spine you put could not be used.")
                                .color(ui.visuals().warn_fg_color),
                        );
                        reset = ui
                            .small_button("Automatic")
                            .on_hover_text("Find the outline and spine again")
                            .clicked();
                    });
                    if reset {
                        self.put_outline(c.id, None);
                        self.put_spine(c.id, None);
                    }
                }
            }
        }
    }

    /// Each page made: its number, warnings and the button to view it.
    fn made_pages_ui(
        &mut self,
        ui: &mut egui::Ui,
        c: &Capture,
        pr: &Processed,
        input: bool,
        read: bool,
    ) {
        let many = pr.pages.len() > 1;
        let mut turn_to: Option<(usize, Option<u32>)> = None;
        for (k, fp) in pr.pages.iter().enumerate() {
            let which = if many {
                format!("Page {} ({})", k + 1, if k == 0 { "left" } else { "right" })
            } else {
                "The page".into()
            };
            // A whole spread in one image: its halves are the pages.
            let halves: Vec<(String, usize)> = if fp.seam.is_some() {
                vec![("Left page".into(), 0), ("Right page".into(), 1)]
            } else {
                vec![(which.clone(), k)]
            };
            for (name, key) in halves.iter().filter(|_| !input) {
                match self.numbers.get(&(c.id, *key)) {
                    Some(n) => {
                        ui.label(format!("{name}: printed page number {n}"));
                    }
                    None if read => match self.number_guess.get(&(c.id, *key)) {
                        Some(g) => {
                            ui.label(RichText::new(format!(
                                "{name}: page number {g}? — not yet confirmed by the pages around it"
                            ))
                            .weak());
                        }
                        None => {
                            ui.label(RichText::new(format!("{name}: no page number read")).weak());
                        }
                    },
                    None => {}
                }
                if fp.seam.is_some() {
                    let here = pagenum::At {
                        capture: c.id,
                        page: *key,
                    };
                    for issue in self.number_issues.iter().filter(|i| i.at() == here) {
                        ui.label(
                            RichText::new(format!("{name}: {}", issue.text()))
                                .color(ui.visuals().warn_fg_color),
                        );
                    }
                }
            }
            if input && fp.turned == 180 && c.turns.get(k).copied().flatten().is_none() {
                ui.label(format!(
                    "↻ {which} was upside down — turned the right way up."
                ));
            }
            if !input
                && let Some(ProcState::Done { checks, .. }) = self.proc_of(c)
                && let Some(ch) = checks.get(k)
            {
                let warn = ui.visuals().warn_fg_color;
                for why in page_warnings(ch) {
                    ui.label(RichText::new(format!("{which}: {why}.")).color(warn));
                }
                if ch.blank {
                    ui.label(if self.skip_blank {
                        format!("{which} is blank — left out of the PDF (Output, below).")
                    } else {
                        format!("{which} is blank — kept in the PDF (Output, below).")
                    });
                }
            }
            let here = pagenum::At {
                capture: c.id,
                page: k,
            };
            for issue in self
                .number_issues
                .iter()
                .filter(|i| !input && fp.seam.is_none() && i.at() == here)
            {
                ui.label(RichText::new(issue.text()).color(ui.visuals().warn_fg_color));
            }
            if input && let Some(d) = fp.sideways {
                ui.label(
                    RichText::new(format!(
                        "{which} reads sideways (needs a {d}° turn) — left as shot, \
                         as books print wide tables that way. Turn it below if you \
                         want it upright."
                    ))
                    .color(ui.visuals().warn_fg_color),
                );
            }
            if input && self.output_of(c) != Output::AsShot {
                let by_hand = c.turns.get(k).copied().flatten();
                ui.horizontal_wrapped(|ui| {
                    ui.label(match by_hand {
                        Some(0) => format!("{which}: not turned (by hand)"),
                        Some(d) => format!("{which}: turned {d}° by hand"),
                        None => format!("Turn {}:", which.to_lowercase()),
                    });
                    for (label, by, hint) in [
                        ("Turn left", 90, "A quarter turn anticlockwise"),
                        ("Turn round", 180, "Upside down"),
                        ("Turn right", 270, "A quarter turn clockwise"),
                    ] {
                        if ui.small_button(label).on_hover_text(hint).clicked() {
                            turn_to = Some((k, Some((fp.turned + by) % 360)));
                        }
                    }
                    if by_hand.is_some()
                        && ui
                            .small_button("Automatic")
                            .on_hover_text(
                                "Let PageLifter decide again (it turns pages it is \
                                 sure are upside down)",
                            )
                            .clicked()
                    {
                        turn_to = Some((k, None));
                    }
                });
            }
        }
        if let Some((k, t)) = turn_to {
            self.turn_page(c.id, k, t);
        }
    }

    /// Clean-up (right panel): fingers and holders over the pages, painted
    /// out with the paper colour.
    pub(crate) fn fingers_ui(&mut self, ui: &mut egui::Ui, c: Option<&Capture>) {
        let pr = c.and_then(|c| self.proc_of(c)).and_then(|s| s.pages());
        let found = pr
            .and_then(|pr| pr.geometry.as_ref())
            .map(|g| g.supports.len());
        let ai = pr.and_then(|pr| pr.ai_cots);
        let s = |n: usize| if n == 1 { "" } else { "s" };
        match (ai, found) {
            (Some(n), _) => {
                ui.label(format!(
                    "{n} finger cot{} and the hand{} wearing {} removed with AI — \
                     outlined in Original",
                    s(n),
                    s(n),
                    if n == 1 { "it" } else { "them" }
                ));
            }
            (None, Some(0)) => {
                ui.label(RichText::new("No fingers over the pages.").weak());
            }
            (None, Some(n)) => {
                ui.label(format!(
                    "{n} finger{} or holder{} over the page{} — outlined in Original{}",
                    s(n),
                    s(n),
                    s(n),
                    if self.paint_out_fingers {
                        "; painted out with the paper colour"
                    } else {
                        ""
                    }
                ));
            }
            (None, None) => {}
        }
        if ui
            .checkbox(&mut self.paint_out_fingers, "Paint out fingers")
            .on_hover_text(
                "Fingers holding the book are found where they cross the page edge and \
                 filled with the paper colour around them. A finger over text hides that \
                 text — reshoot the page.",
            )
            .changed()
        {
            self.requeue_all();
        }
        let on = self.paint_out_fingers;
        ui.add_enabled_ui(on, |ui| {
            ui.indent("ai-fingers", |ui| {
                if ui
                    .checkbox(&mut self.ai_fingers, "Remove finger cots with AI")
                    .changed()
                {
                    self.requeue_all();
                }
                let lama = pagelifter_ai::fingers::fingers_id(
                    &pagelifter_ai::fingers::Fingers::default_dir(),
                ) == pagelifter_ai::fingers::FINGERS_LAMA_ID;
                let fill = if lama {
                    "Filled with LaMa."
                } else {
                    "Filled with MI-GAN."
                };
                ui.label(
                    RichText::new(format!(
                        "Finds the yellow striped finger cots, outlines them and the hand \
                         wearing them, and fills in what they covered from the page around \
                         it. About 10 s a spread (less with the graphics card, in Settings). \
                         {fill} Bare fingers are painted with the paper colour as before."
                    ))
                    .weak()
                    .small(),
                );
                if !lama {
                    self.lama_download_ui(ui);
                }
            });
        });
    }

    /// Getting LaMa, the better filler: a button, then the download's
    /// progress, or why it failed.
    pub(crate) fn lama_download_ui(&mut self, ui: &mut egui::Ui) {
        let pal = Palette::for_dark_mode(ui.visuals().dark_mode);
        match self.lama_dl.as_ref().map(|d| (d.clone(), d.ended())) {
            Some((d, None)) => {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::ProgressBar::new(d.fraction())
                            .desired_width(160.0)
                            .show_percentage(),
                    );
                    ui.label("Downloading LaMa…");
                    if ui.button("Stop").clicked() {
                        d.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                });
            }
            ended => {
                if let Some((_, Some(Err(e)))) = &ended {
                    ui.label(RichText::new(format!("LaMa: {e}")).color(pal.error).small());
                }
                let again = ended.is_some();
                if ui
                    .button(if again {
                        "Download LaMa again (208 MB)"
                    } else {
                        "Download LaMa (208 MB)"
                    })
                    .on_hover_text(
                        "LaMa fills where the cots were better than MI-GAN: no grey or white \
                         patches on the page edges. It comes from Hugging Face (Carve/LaMa-ONNX, \
                         Apache-2.0), the version tested, checked before use, and is kept in \
                         your data folder. Then the pages are made again with it.",
                    )
                    .clicked()
                {
                    self.lama_dl = Some(crate::lama::start(ui.ctx().clone()));
                }
            }
        }
    }

    /// Per flattened page: its crop, the reference page, and cropping to it.
    /// Same size for every page (Crop card): the switch, the book's page
    /// size, and the pages left as made.
    pub(crate) fn same_size_ui(&mut self, ui: &mut egui::Ui) {
        let pal = Palette::for_dark_mode(ui.ctx().theme() == egui::Theme::Dark);
        ui.checkbox(&mut self.same_size, "Same size for every page")
            .on_hover_text(
                "The pages of a book are all one size, but each comes out of the camera a \
                 little different (the open book lifts them by its thickness). On: every \
                 page is scaled by its height to the book's page size and set into its \
                 width by its outer edge, as shown on the page and as it goes out. A page \
                 you crop yourself keeps your crop.",
            );
        if !self.same_size {
            return;
        }
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.checkbox(&mut self.same_size_text, "Line up the text")
                .on_hover_text(format!(
                    "Once a page's text is read, it is moved (at most {:.0} mm) so its print \
                     sits where the print of the other pages does: its top level with theirs, \
                     its left edge where the other pages on its side have it. For books \
                     printed or trimmed a little unevenly. A chapter opening keeps its foot. \
                     Needs Read the text, and at least three pages with text. Off: every page \
                     by its outer edge.",
                    book_size::MAX_MOVE_MM
                ));
        });
        if self.profile == Profile::LooseDocuments {
            ui.label(
                RichText::new("Not for loose documents: each keeps its own size.")
                    .weak()
                    .small(),
            );
            return;
        }
        match self.book_frames() {
            Some((b, _)) => {
                let [w, h] = b.size_mm.unwrap_or_default();
                ui.label(
                    RichText::new(format!(
                        "Book page {w:.0} × {h:.0} mm, from {} pages",
                        b.counted
                    ))
                    .small(),
                );
                if self.same_size_text && b.lined_up > 0 {
                    ui.label(
                        RichText::new(format!(
                            "{} page{} moved to line up {} text",
                            b.lined_up,
                            if b.lined_up == 1 { "" } else { "s" },
                            if b.lined_up == 1 { "its" } else { "their" },
                        ))
                        .small(),
                    );
                }
                if b.outliers > 0 {
                    ui.label(
                        RichText::new(format!(
                            "{} page{} more than 8 % off that size {} left as made: \
                             check {} outline.",
                            b.outliers,
                            if b.outliers == 1 { "" } else { "s" },
                            if b.outliers == 1 { "is" } else { "are" },
                            if b.outliers == 1 { "its" } else { "their" },
                        ))
                        .small()
                        .color(pal.busy),
                    );
                }
            }
            None => {
                ui.label(
                    RichText::new("The book's page size is set once two pages are made.")
                        .weak()
                        .small(),
                );
            }
        }
    }

    pub(crate) fn crop_ui(&mut self, ui: &mut egui::Ui, c: &Capture) {
        let Some(mm) = self.page_mm(c) else { return };
        let reference = self.project.as_ref().and_then(|p| p.file.reference);
        let book = self.book_frames();
        let n = mm.len();
        for (i, m) in mm.iter().enumerate() {
            let crop = c.crops.get(i).copied().flatten();
            let framed = book
                .as_ref()
                .filter(|(_, f)| crop.is_none() && f.contains_key(&(c.id, i)))
                .and_then(|(b, _)| b.size_mm);
            let size = framed.unwrap_or_else(|| {
                crop.map_or(*m, |k| [(k[2] - k[0]) * m[0], (k[3] - k[1]) * m[1]])
            });
            let is_ref = reference.is_some_and(|r| r.capture == c.id && r.page == i);
            ui.horizontal_wrapped(|ui| {
                let spread = self
                    .proc_of(c)
                    .and_then(|s| s.pages())
                    .and_then(|p| p.pages.get(i))
                    .is_some_and(|p| p.seam.is_some());
                let name = match (n, i) {
                    (1, _) if spread => "Spread".to_string(),
                    (1, _) => "Page".to_string(),
                    (_, 0) => "Left page".to_string(),
                    _ => "Right page".to_string(),
                };
                ui.label(match crop {
                    Some(_) => format!(
                        "{name}: cropped to {:.0} × {:.0} mm (of {:.0} × {:.0})",
                        size[0], size[1], m[0], m[1]
                    ),
                    None => format!("{name}: {:.0} × {:.0} mm, not cropped", m[0], m[1]),
                });
                if is_ref {
                    ui.label(RichText::new("reference").color(ui.visuals().warn_fg_color))
                        .on_hover_text("The page the others are measured against");
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add_space(12.0);
                if crop.is_some() && ui.small_button("Remove crop").clicked() {
                    self.set_crop(c.id, i, None);
                }
                if !is_ref
                    && ui
                        .small_button("Set as reference")
                        .on_hover_text(
                            "Its size (as cropped) becomes the size the other pages are shown \
                             against and can be cropped to",
                        )
                        .clicked()
                {
                    self.set_reference(Some(pagelifter_core::Reference {
                        capture: c.id,
                        page: i,
                        size_mm: size,
                    }));
                }
                if let Some(r) = reference
                    && !is_ref
                    && ui
                        .small_button("Crop to reference")
                        .on_hover_text(format!(
                            "Crop this page to {:.0} × {:.0} mm, centred where its crop is now \
                             (adjust it in Crop)",
                            r.size_mm[0], r.size_mm[1]
                        ))
                        .clicked()
                {
                    let f = self.crop_to_reference(c, i, *m, r);
                    self.set_crop(c.id, i, Some(f));
                }
                if is_ref && ui.small_button("Clear reference").clicked() {
                    self.set_reference(None);
                }
            });
        }
        if reference.is_some() {
            let pages = self.page_count();
            if ui
                .button(format!(
                    "Crop every page to the reference ({pages} capture{})",
                    if pages == 1 { "" } else { "s" }
                ))
                .on_hover_text(
                    "Every page of the book (except the reference) gets the reference's size, \
                     centred where its crop is now. Adjust any page afterwards in Crop.",
                )
                .clicked()
            {
                self.crop_all_to_reference();
            }
            ui.checkbox(&mut self.align_text, "Line up the text with the reference")
                .on_hover_text(
                    "Cropping to the reference places each page so its text has the \
                     reference's margins (mirrored on facing pages; a chapter opening keeps \
                     its foot). Off, or on pages without read text: centred where the crop \
                     is now.",
                );
        }
    }

    /// Image corrections (right panel): brightness, contrast, saturation,
    /// sharpness and the page look, for every page. The page in view (and
    /// the preview above) follows the sliders at once, from a reduced copy;
    /// every page is remade when a slider is let go.
    pub(crate) fn image_section(&mut self, ui: &mut egui::Ui) {
        let mut commit = false;
        ui.label(
            RichText::new(
                "For every page. This page follows the sliders; the others are \
                             remade when you let go.",
            )
            .weak()
            .small(),
        );
        ui.add_space(4.0);
        let colour = self.look_draft.colours == Colours::Colour;
        egui::Grid::new("adjust-grid")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                let a = &mut self.look_draft.adjust;
                let rows: [(&str, &mut i8, i8, bool, &str); 4] = [
                    (
                        "Brightness",
                        &mut a.brightness,
                        -100,
                        true,
                        "Lighter or darker",
                    ),
                    (
                        "Contrast",
                        &mut a.contrast,
                        -100,
                        true,
                        "More or less difference between light and dark",
                    ),
                    (
                        "Saturation",
                        &mut a.saturation,
                        -100,
                        colour,
                        "Stronger or weaker colours (Colour only)",
                    ),
                    (
                        "Sharpness",
                        &mut a.sharpness,
                        0,
                        true,
                        "Crisper edges of letters and lines",
                    ),
                ];
                for (label, v, lo, on, hint) in rows {
                    let l = ui.label(label);
                    // Its own id: the lines above it come and go.
                    let r = ui
                        .push_id(label, |ui| {
                            ui.add_enabled(on, egui::Slider::new(v, lo..=100).step_by(1.0))
                        })
                        .inner
                        .on_hover_text(hint)
                        .on_disabled_hover_text("Only for Colour pages")
                        .labelled_by(l.id);
                    if r.drag_stopped() {
                        commit = true;
                    } else if r.changed() && !r.dragged() {
                        // Keys or typing: taken after a pause, so
                        // a run of key presses remakes once.
                        self.adjust_changed_at = Some(Instant::now());
                    }
                    ui.end_row();
                }
            });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.look_draft.adjust.is_none(),
                    egui::Button::new("Reset"),
                )
                .on_hover_text("Brightness, contrast, saturation and sharpness back to 0")
                .clicked()
            {
                self.look_draft.adjust = Default::default();
                commit = true;
            }
            if self.look_draft != self.look || self.adjust_rx.is_some() {
                ui.label(RichText::new("updating…").weak().small());
            }
        });
        ui.add_space(4.0);
        self.look_ui(ui);
        if let Some(t) = self.adjust_changed_at {
            if t.elapsed() >= Duration::from_millis(700) {
                self.adjust_changed_at = None;
                commit = true;
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
        }
        if commit && self.look_draft != self.look {
            self.look = self.look_draft;
            self.requeue_all();
        }
    }

    /// Keeps the Image card's preview of the page in view up to date: its
    /// masters loaded reduced, then the draft look made from them, each on
    /// a thread (the newest wins).
    pub(crate) fn adjust_feed(&mut self, ctx: &egui::Context) {
        let Some(id) = self.page_in_view() else {
            return;
        };
        let Some(p) = &self.project else { return };
        let Some(c) = p.file.capture(id).cloned() else {
            return;
        };
        // Arrivals.
        if let Some((bkey, rx)) = &self.adjust_base_rx
            && let Ok(got) = rx.try_recv()
        {
            if let Some((imgs, sizes, k)) = got {
                self.adjust_base = Some((bkey.clone(), Arc::new(imgs), sizes, k));
            }
            self.adjust_base_rx = None;
            self.adjust_preview = None;
        }
        if let Some(rx) = &self.adjust_rx
            && let Ok((pkey, look, imgs)) = rx.try_recv()
        {
            let texs = imgs
                .into_iter()
                .enumerate()
                .map(|(i, im)| {
                    ctx.load_texture(
                        format!("adjust-{}-{i}", pkey.0),
                        im,
                        egui::TextureOptions::LINEAR,
                    )
                })
                .collect();
            self.adjust_preview = Some((pkey, look, texs));
            self.adjust_rx = None;
        }
        // The masters of the page in view, as made now (a turn, a new
        // outline or a reshoot makes new ones).
        let key = self.adjust_key(&c);
        let have = self.adjust_base.as_ref().is_some_and(|b| b.0 == key);
        let loading = self.adjust_base_rx.as_ref().is_some_and(|b| b.0 == key);
        if !have && !loading {
            let Some(pr) = self.proc_of(&c).and_then(|s| s.pages()) else {
                return;
            };
            let dir = p.derived_dir(&c);
            let files: Vec<PathBuf> = pr
                .pages
                .iter()
                .map(|fp| {
                    let m = dir.join(fp.file.with_extension("master.jpg"));
                    if m.exists() { m } else { dir.join(&fp.file) }
                })
                .collect();
            let (tx, rx) = crossbeam_channel::bounded(1);
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let load = || -> Option<AdjustBase> {
                    let full: Vec<image::RgbImage> = files
                        .iter()
                        .map(|f| image::open(f).ok().map(|i| i.to_rgb8()))
                        .collect::<Option<_>>()?;
                    let sizes: Vec<[u32; 2]> =
                        full.iter().map(|i| [i.width(), i.height()]).collect();
                    let longest = sizes.iter().map(|s| s[0].max(s[1])).max()?.max(1);
                    let k = (1400.0 / longest as f32).min(1.0);
                    let small = full
                        .iter()
                        .map(|i| {
                            image::imageops::resize(
                                i,
                                ((i.width() as f32 * k) as u32).max(1),
                                ((i.height() as f32 * k) as u32).max(1),
                                image::imageops::FilterType::Triangle,
                            )
                        })
                        .collect();
                    Some((small, sizes, k))
                };
                let _ = tx.send(load());
                ctx2.request_repaint();
            });
            self.adjust_base_rx = Some((key, rx));
            return;
        }
        // The draft look made from them, unless already shown or on its way.
        let Some((bkey, base, _, k)) = self.adjust_base.clone() else {
            return;
        };
        if bkey != key || self.adjust_rx.is_some() {
            return;
        }
        let shown = self
            .adjust_preview
            .as_ref()
            .is_some_and(|(pkey, l, _)| *pkey == key && *l == self.look_draft);
        if shown {
            return;
        }
        let look = self.look_draft;
        let ppmm = self.px_per_mm_of(&c) * k;
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let imgs = base
                .iter()
                .map(|b| {
                    let rgb = pagelifter_pages::look::apply(b, look, ppmm).to_rgb8();
                    egui::ColorImage::from_rgb(
                        [rgb.width() as usize, rgb.height() as usize],
                        rgb.as_raw(),
                    )
                })
                .collect();
            let _ = tx.send((key, look, imgs));
            ctx2.request_repaint();
        });
        self.adjust_rx = Some(rx);
    }

    /// A split's name for capture `c`, Automatic with what it found
    /// ("Automatic: 2 pages").
    pub(crate) fn split_label(&self, c: &Capture, split: Split) -> String {
        let found = (split == Split::Auto && c.split == Split::Auto)
            .then(|| self.proc_of(c).and_then(|s| s.pages()))
            .flatten()
            .and_then(|pr| pr.geometry.as_ref().map(|g| g.pages.len()));
        match found {
            Some(1) => "Automatic: one page".into(),
            Some(2) => "Automatic: two pages".into(),
            _ => split.label().into(),
        }
    }

    /// Before the first shot: how the shots will be split (each can be
    /// changed after).
    pub(crate) fn new_split_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Pages in new shots").strong());
        let now = self
            .project
            .as_ref()
            .map_or(self.new_split, |p| p.file.split);
        let mut pick = now;
        ui.horizontal_wrapped(|ui| {
            for s in Split::ALL {
                ui.selectable_value(&mut pick, s, s.label())
                    .on_hover_text(s.hint());
            }
        });
        ui.label(
            RichText::new("Each shot can be changed after it is taken, here or above the page.")
                .weak(),
        );
        if pick != now {
            match self.project.as_mut() {
                Some(p) => {
                    p.file.split = pick;
                    if let Err(e) = p.save() {
                        self.error = Some(format!("Could not save the split: {e:#}"));
                    }
                }
                None => self.new_split = pick,
            }
        }
    }

    /// How many pages capture `c` holds: its own choice, and the same for
    /// the shots after it or for every shot.
    pub(crate) fn split_ui(&mut self, ui: &mut egui::Ui, c: &Capture) {
        ui.label(RichText::new("Pages in this shot").strong());
        let mut pick = c.split;
        ui.horizontal_wrapped(|ui| {
            for s in Split::ALL {
                if ui
                    .add(egui::Button::selectable(
                        c.split == s,
                        self.split_label(c, s),
                    ))
                    .on_hover_text(s.hint())
                    .clicked()
                {
                    pick = s;
                }
            }
        });
        if pick != c.split {
            self.put_split(&[c.id], pick, false);
            return;
        }
        let Some(p) = self.project.as_ref() else {
            return;
        };
        let i = p.index_of(c.id).unwrap_or(0);
        let differ = |cs: &[Capture]| cs.iter().filter(|o| o.split != c.split).count();
        let after = differ(&p.file.pages[i + 1..]);
        let all = differ(&p.file.pages);
        let new_differ = p.file.split != c.split;
        let new_shots = p.file.split;
        let (mut later, mut every) = (false, false);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("Use “{}” also for", c.split.label())).weak());
            later = ui
                .add_enabled(after > 0 || new_differ, egui::Button::new("later shots"))
                .on_hover_text(format!(
                    "The shots after this one ({after} of them differ now) and every shot \
                     taken from now on"
                ))
                .on_disabled_hover_text("They already are")
                .clicked();
            every = ui
                .add_enabled(all > 0 || new_differ, egui::Button::new("every shot"))
                .on_hover_text(format!(
                    "Every shot in the project ({all} of them differ now) and every shot \
                     taken from now on"
                ))
                .on_disabled_hover_text("They already are")
                .clicked();
        });
        ui.label(
            RichText::new(format!(
                "New shots: {}. Shots that change are made again.",
                new_shots.label()
            ))
            .weak(),
        );
        if later || every {
            let ids: Vec<u64> = p.file.pages[if every { 0 } else { i }..]
                .iter()
                .map(|o| o.id)
                .collect();
            self.put_split(&ids, c.split, true);
        }
    }

    /// Whether a rail card has something to look at: a dot on its icon.
    pub(crate) fn rail_alert(&self, card: RailCard, c: Option<&Capture>) -> bool {
        match card {
            RailCard::Calibration => {
                self.calibrations.active().is_none()
                    || c.is_some_and(|c| self.size_jump(c).is_some())
            }
            RailCard::Pages => c.is_some_and(|c| {
                self.proc_of(c).is_some_and(|s| match s {
                    ProcState::Failed { .. } => true,
                    s => s.pages().is_some_and(|pr| {
                        pr.note.is_some()
                            || pr.geometry.as_ref().is_some_and(|g| g.text_outside > 0.0)
                            || (pr.geometry.is_none() && self.output_of(c) != Output::AsShot)
                            || pr.pages.iter().any(|p| p.sideways.is_some())
                    }),
                })
            }),
            _ => false,
        }
    }

    /// The rail on the canvas's left edge: a button per card (its icon and
    /// name; a dot when it has something to look at), and the open card
    /// folded out beside it. Keys 1–6 open them too.
    pub(crate) fn rail_ui(&mut self, ctx: &egui::Context, pal: &Palette) {
        let canvas = self.canvas_rect;
        if !canvas.is_positive() {
            return;
        }
        let shown = self.shown_capture();
        if !ctx.egui_wants_keyboard_input() {
            for card in RailCard::ALL {
                if ctx.input(|i| i.modifiers.is_none() && i.key_pressed(card.key())) {
                    self.rail = (self.rail != Some(card)).then_some(card);
                }
            }
        }
        let top = self.mode_bar_bottom.max(canvas.top() + 52.0) + 12.0;
        let at = egui::pos2(canvas.left() + 12.0, top);
        let mut clicked = None;
        let rail = egui::Area::new(egui::Id::unique("rail"))
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(4.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (k, card) in RailCard::ALL.into_iter().enumerate() {
                            let open = self.rail == Some(card);
                            let alert = self.rail_alert(card, shown.as_ref().map(|s| &s.0));
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(70.0, 54.0), Sense::click());
                            resp.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::Button,
                                    true,
                                    open,
                                    card.label(),
                                )
                            });
                            let v = ui.visuals();
                            let bg = if open {
                                v.selection.bg_fill
                            } else if resp.hovered() {
                                v.widgets.hovered.weak_bg_fill
                            } else {
                                Color32::TRANSPARENT
                            };
                            let fg = if open {
                                v.selection.stroke.color
                            } else {
                                v.text_color()
                            };
                            let p = ui.painter();
                            p.rect_filled(rect, 6.0, bg);
                            rail_icon(p, card, rect.center_top() + Vec2::new(0.0, 19.0), fg);
                            p.text(
                                rect.center_bottom() - Vec2::new(0.0, 4.0),
                                egui::Align2::CENTER_BOTTOM,
                                card.label(),
                                egui::FontId::proportional(11.5),
                                fg,
                            );
                            p.text(
                                rect.left_top() + Vec2::new(5.0, 3.0),
                                egui::Align2::LEFT_TOP,
                                format!("{}", k + 1),
                                egui::FontId::proportional(9.5),
                                fg.gamma_multiply(0.6),
                            );
                            if alert {
                                p.circle_filled(
                                    rect.right_top() + Vec2::new(-9.0, 9.0),
                                    4.0,
                                    pal.busy,
                                );
                            }
                            if resp
                                .on_hover_text(format!(
                                    "{} (key {}){}",
                                    card.hint(),
                                    k + 1,
                                    if alert {
                                        " — has something to look at"
                                    } else {
                                        ""
                                    }
                                ))
                                .clicked()
                            {
                                clicked = Some(card);
                            }
                        }
                    });
            });
        if let Some(card) = clicked {
            self.rail = (self.rail != Some(card)).then_some(card);
        }
        // The Crop card is the crop tool: its handles show while it is open.
        self.crop_edit = self.rail == Some(RailCard::Crop);
        let Some(card) = self.rail else { return };
        let left = rail.response.rect.right() + 8.0;
        let width = 380.0_f32.min(canvas.right() - left - 16.0).max(240.0);
        // Ends above the status pill at the canvas's bottom left.
        let max_h = (canvas.bottom() - top - 76.0).max(160.0);
        let mut close = false;
        egui::Area::new(egui::Id::unique("rail-card").with(card.label()))
            .order(egui::Order::Middle)
            .fixed_pos(egui::pos2(left, top))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(card.label()).strong().size(15.0));
                        if let Some((_, idx, n, picked)) = &shown
                            && matches!(card, RailCard::Pages | RailCard::Crop | RailCard::Capture)
                        {
                            ui.label(RichText::new(Self::shown_title(*idx, *n, *picked)).weak());
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            close = ui
                                .button(RichText::new("×").size(17.0))
                                .on_hover_text(format!(
                                    "Fold the card away (Esc, or click {} on the left)",
                                    card.label()
                                ))
                                .clicked();
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt(("rail-card-scroll", card.label()))
                        .max_height(max_h)
                        .min_scrolled_height(max_h)
                        .show(ui, |ui| {
                            self.rail_card(ui, card, shown.as_ref().map(|s| &s.0))
                        });
                });
            });
        if close {
            self.rail = None;
        }
    }

    pub(crate) fn rail_card(&mut self, ui: &mut egui::Ui, card: RailCard, c: Option<&Capture>) {
        let nothing = |ui: &mut egui::Ui| {
            ui.label(RichText::new("Nothing captured yet.").weak());
        };
        match card {
            RailCard::Calibration => {
                if let Some(c) = c {
                    ui.label(RichText::new("This page").strong());
                    self.page_calibration_ui(ui, c);
                    ui.add_space(8.0);
                    ui.separator();
                }
                self.calibration_section(ui);
            }
            RailCard::Mat => self.mat_section(ui),
            RailCard::Pages => {
                match c {
                    Some(c) => {
                        self.split_ui(ui, c);
                        ui.add_space(6.0);
                        ui.separator();
                        self.pages_found(ui, c, Part::Input);
                        ui.add_space(6.0);
                        ui.separator();
                        self.sheet_read_ui(ui, c);
                    }
                    None => {
                        nothing(ui);
                        self.new_split_ui(ui);
                    }
                }
                ui.add_space(6.0);
                ui.separator();
                ui.label(RichText::new("Every page").strong());
                self.level_lines_toggle(ui);
                self.ai_flatten_toggle(ui);
            }
            RailCard::Crop => match c {
                Some(c) => {
                    self.same_size_ui(ui);
                    ui.separator();
                    if self.page_mm(c).is_none() || self.flat_pages(c.id).is_none() {
                        ui.label(
                            RichText::new(
                                "The pages are being made (again). Crop them when they are \
                                 done: their size may change.",
                            )
                            .weak(),
                        );
                    } else if self.mode == CentreMode::Page && self.view_flat {
                        ui.label(
                            RichText::new(
                                "While this card is open: drag an edge or corner of a page to \
                                 crop it, or drag inside to move the crop. The PDF uses the \
                                 crop; the page itself is kept whole.",
                            )
                            .weak(),
                        );
                    } else if ui
                        .button("Show the flattened page to crop it")
                        .on_hover_text("Page view, Flattened: the crop is set on the page there")
                        .clicked()
                    {
                        self.open_page(c.id);
                        self.view_flat = true;
                    }
                    if self.output_of(c) == Output::Spread
                        && self.flat_pages(c.id) == Some(1)
                        && self
                            .proc_of(c)
                            .and_then(|s| s.pages())
                            .is_some_and(|p| p.pages.first().is_some_and(|f| f.seam.is_some()))
                    {
                        ui.label(
                            RichText::new(
                                "Whole spread: one crop round both pages (the dashed line is \
                                 the spine). To crop each page on its own, choose Separate \
                                 pages under Output, on the right.",
                            )
                            .weak(),
                        );
                    }
                    self.crop_ui(ui, c);
                    let has_ref = self
                        .project
                        .as_ref()
                        .is_some_and(|p| p.file.reference.is_some());
                    ui.add_enabled(
                        has_ref,
                        egui::Checkbox::new(&mut self.show_reference, "Show the reference outline"),
                    )
                    .on_hover_text(
                        "Draw the reference page's size on this page, centred on its crop",
                    )
                    .on_disabled_hover_text("Set a reference page first: Set as reference, above");
                }
                None => nothing(ui),
            },
            RailCard::Text => {
                let was = self.read_text;
                ui.checkbox(&mut self.read_text, "Read the text (OCR)")
                    .on_hover_text(
                        "Reads every page's words, for a searchable PDF and the text in the \
                         right panel. Off: pages are made faster, and the PDF has the page \
                         images only. Every page is made again when this changes.",
                    );
                if self.read_text != was {
                    self.requeue_all();
                }
                ui.add_enabled_ui(self.read_text, |ui| {
                    ui.horizontal(|ui| {
                        self.language_picker(ui, "language");
                    });
                    self.script_download_ui(ui);
                });
                ui.label(
                    RichText::new(if self.read_text {
                        "Every page's text is read in this language (what was read is in the \
                         right panel, under Text). Any (no limit) reads every script the \
                         reader knows, with more look-alike mistakes."
                    } else {
                        "The text is not read: the PDF will not be searchable."
                    })
                    .weak(),
                );
            }
            RailCard::Capture => match c {
                Some(c) => self.capture_card(ui, c),
                None => nothing(ui),
            },
        }
    }
}
