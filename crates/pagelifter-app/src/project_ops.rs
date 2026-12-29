//! Opening, closing and exporting a project, and the edits made to its shots.

use super::*;

impl PageLifterApp {
    /// Export the whole book as a searchable PDF into the project's
    /// `output/` folder (runs in the background).
    /// `images`: every page as its own image file (for other tools, such as
    /// ScanTailor) instead of the PDF.
    pub(crate) fn start_export(&mut self, ctx: &egui::Context, images: bool) {
        let Some(p) = &self.project else { return };
        let frames = self.book_frames().map(|(_, f)| f);
        let pages = p
            .file
            .pages
            .iter()
            .flat_map(|c| {
                // Flattened pages keep the scale of the frame they were made
                // in: the calibrated one, or the capture's (≈ uncalibrated).
                let ppi = self.px_per_mm_of(c) * 25.4;
                match self.proc_of(c) {
                    Some(ProcState::Done {
                        pages,
                        texts,
                        checks,
                        ..
                    }) => pages
                        .pages
                        .iter()
                        .enumerate()
                        .filter(|(k, _)| {
                            !(self.skip_blank && checks.get(*k).is_some_and(|c| c.blank))
                        })
                        .map(|(k, fp)| process::ExportPage {
                            jpeg: p.derived_dir(c).join(&fp.file),
                            ppi: pages
                                .geometry
                                .as_ref()
                                .and_then(|g| g.rectify.as_ref())
                                .map_or(ppi, |r| r.ppi),
                            text: texts.get(k).cloned(),
                            crop: c.crops.get(k).copied().flatten(),
                            frame: frames.as_ref().and_then(|f| f.get(&(c.id, k)).copied()),
                        })
                        .collect::<Vec<_>>(),
                    _ => vec![process::ExportPage {
                        jpeg: p.dir.join(&c.file),
                        ppi,
                        text: None,
                        crop: None,
                        frame: None,
                    }],
                }
            })
            .collect();
        let name: String = p
            .file
            .title
            .chars()
            .map(|ch| {
                if ch.is_alphanumeric() || " -_".contains(ch) {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        let name = if name.trim().is_empty() {
            "PageLifter".into()
        } else {
            name.trim().to_string()
        };
        self.export_result = None;
        self.export = Some(if images {
            let dir = p.dir.join("output").join(format!("{name} images"));
            process::spawn_export_images(ctx.clone(), pages, dir, self.lossless)
        } else {
            let out = p.dir.join("output").join(format!("{name}.pdf"));
            process::spawn_export(ctx.clone(), p.file.title.clone(), pages, out)
        });
    }

    /// Back to no project (the next capture starts a new one).
    pub(crate) fn close_project(&mut self) {
        self.project = None;
        self.pages_tex.clear();
        self.procs.clear();
        self.flat_tex.clear();
        self.export_result = None;
        self.set_mode(CentreMode::Live);
        self.grid_sel.clear();
        self.last_removed = None;
        self.selected = None;
        self.follow_newest = true;
        self.title = "Untitled".into();
        self.notice = None;
        self.error = None;
        self.outline_edit = false;
        self.drafts.clear();
        self.adjust_base = None;
        self.adjust_base_rx = None;
        self.adjust_preview = None;
        self.adjust_rx = None;
    }

    /// Opens a project: its pages are shown and made (from the cache when
    /// already made), new captures go at its end. `crashed`: say so.
    pub fn open_project(&mut self, dir: &std::path::Path, crashed: bool) {
        let mut p = match Project::open(dir) {
            Ok(p) => p,
            Err(e) => {
                self.notice = Some(format!("Could not open {}: {e:#}", dir.display()));
                return;
            }
        };
        let recovered = p.recover().unwrap_or(0);
        self.close_project();
        self.title = p.file.title.clone();
        self.profile = p.file.profile;
        for c in &p.file.pages {
            if let Ok(b) = std::fs::read(p.dir.join(&c.file)) {
                let _ = self.still_jobs.send(StillJob {
                    id: c.id,
                    jpeg: Arc::new(b),
                });
            }
        }
        let n = p.file.pages.len();
        let title = p.file.title.clone();
        self.selected = p.file.pages.last().map(|c| c.id);
        self.remember_place(&p.dir.clone());
        self.project = Some(p);
        self.requeue_all();
        let pages = format!("{n} page{}", if n == 1 { "" } else { "s" });
        let extra = if recovered > 0 {
            format!(
                " {recovered} capture{} taken just before the stop {} put back at the end.",
                if recovered == 1 { "" } else { "s" },
                if recovered == 1 { "was" } else { "were" }
            )
        } else {
            String::new()
        };
        self.notice = Some(if crashed {
            format!(
                "PageLifter stopped unexpectedly last time. \u{201c}{title}\u{201d} is open again \
                 with all {pages}; new captures go at its end.{extra}"
            )
        } else {
            format!(
                "\u{201c}{title}\u{201d} is open ({pages}); new captures go at its end. \
                 New project starts another.{extra}"
            )
        });
    }

    /// The Open… menu: the projects in the projects folder.
    pub(crate) fn open_menu(&mut self, ui: &mut egui::Ui) {
        let r = ui.menu_button("Open…", |ui| {
            if self.project_list.is_empty() {
                ui.label(RichText::new("No projects yet.").weak());
            }
            ui.set_min_width(380.0);
            let current = self.project.as_ref().map(|p| p.dir.clone());
            let mut chosen = None;
            egui::ScrollArea::vertical()
                .max_height(420.0)
                .show(ui, |ui| {
                    for e in &self.project_list {
                        let when = chrono::DateTime::<chrono::Local>::from(e.changed)
                            .format("%Y-%m-%d %H:%M");
                        let label = format!(
                            "{}  ·  {} page{}  ·  {when}",
                            e.title,
                            e.pages,
                            if e.pages == 1 { "" } else { "s" }
                        );
                        let open = current.as_ref() == Some(&e.dir);
                        if ui
                            .add_enabled(
                                !open,
                                egui::Button::new(label).wrap_mode(egui::TextWrapMode::Extend),
                            )
                            .on_hover_text(e.dir.display().to_string())
                            .on_disabled_hover_text("Open now")
                            .clicked()
                        {
                            chosen = Some(e.dir.clone());
                            ui.close();
                        }
                    }
                });
            ui.separator();
            if ui
                .button("Open from another folder…")
                .on_hover_text("Choose a project's folder (the one with project.json in it)")
                .clicked()
            {
                ui.close();
                chosen = rfd::FileDialog::new()
                    .set_title("Open a project's folder")
                    .pick_folder();
            }
            if let Some(d) = chosen {
                self.open_project(&d, false);
            }
        });
        let r = r
            .response
            .on_hover_text("Open an earlier project to look at it or go on scanning it");
        if r.clicked() {
            self.project_list = self.known_projects();
        }
    }

    /// The notice (top centre) until it is closed.
    pub(crate) fn notice_ui(&mut self, ctx: &egui::Context) {
        let Some(text) = self.notice.clone() else {
            self.notice_bottom = None;
            return;
        };
        // Under the mode bar, beside the rail, clear of the live inset.
        let canvas = self.canvas_rect;
        let x = canvas.left() + RAIL_W;
        let y = self.mode_bar_bottom.max(canvas.top() + 48.0) + 6.0;
        let right = if self.live.is_some() && self.mode == CentreMode::Page {
            canvas.right() - INSET_W - 40.0
        } else {
            canvas.right() - 16.0
        };
        let width = (right - x - 24.0).clamp(240.0, 620.0);
        let shown = egui::Area::new(egui::Id::unique("notice"))
            .fixed_pos(egui::pos2(x, y))
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.set_max_width(width);
                        ui.add(egui::Label::new(text).wrap());
                        if ui.button("×").on_hover_text("Close this message").clicked() {
                            self.notice = None;
                        }
                    });
                });
            });
        let bottom = Some(shown.response.rect.bottom());
        if self.notice_bottom != bottom {
            self.notice_bottom = bottom;
            ctx.request_repaint();
        }
    }

    /// Moves the selected pages (as one block, in order) to place `to`.
    pub(crate) fn move_selected(&mut self, to: usize) {
        let ids: Vec<u64> = self.grid_sel.iter().copied().collect();
        self.move_shots(&ids, to);
    }

    /// Moves the shots `ids` (as one block, in order) to place `to`.
    pub fn move_shots(&mut self, ids: &[u64], to: usize) {
        let ids = ids.to_vec();
        let Some(p) = &mut self.project else { return };
        match p.move_to(&ids, to) {
            Ok(true) => {
                self.flash = Some((Flash::Moved(ids.len(), to + 1), Instant::now()));
            }
            Ok(false) => {}
            Err(e) => self.error = Some(format!("Could not move: {e:#}")),
        }
    }

    pub(crate) fn remove_selected(&mut self) {
        let ids: Vec<u64> = self.grid_sel.iter().copied().collect();
        self.remove_shots(&ids);
    }

    /// Takes the shots `ids` out of the book (Undo remove puts them back).
    pub fn remove_shots(&mut self, ids: &[u64]) {
        let ids = ids.to_vec();
        let Some(p) = self.project.as_mut() else {
            return;
        };
        match p.remove(&ids) {
            Ok(r) => {
                let k = r.len();
                self.last_removed = Some(r);
                self.grid_sel.retain(|s| !ids.contains(s));
                if self.selected.is_some_and(|s| ids.contains(&s)) {
                    self.selected = None;
                }
                self.flash = Some((Flash::Removed(k), Instant::now()));
            }
            Err(e) => self.error = Some(format!("could not remove pages: {e:#}")),
        }
    }

    pub(crate) fn undo_remove(&mut self) {
        let Some(r) = self.last_removed.take() else {
            return;
        };
        if matches!(self.flash, Some((Flash::Removed(_), _))) {
            self.flash = None; // the removal message would now be wrong
        }
        let Some(p) = self.project.as_mut() else {
            return;
        };
        if let Err(e) = p.restore(&r) {
            self.error = Some(format!("could not restore pages: {e:#}"));
        }
        self.grid_sel = r.iter().map(|(_, c)| c.id).collect();
    }

    pub(crate) fn set_reference(&mut self, r: Option<pagelifter_core::Reference>) {
        if let Some(p) = self.project.as_mut()
            && let Err(e) = p.set_reference(r)
        {
            self.error = Some(format!("Could not save the reference page: {e:#}"));
        }
        if r.is_some() {
            self.show_reference = true;
        }
    }

    /// Crops every page (but the reference) to the reference size.
    pub fn crop_all_to_reference(&mut self) {
        let Some(p) = &self.project else { return };
        let Some(r) = p.file.reference else { return };
        let mut todo = Vec::new();
        for c in &p.file.pages {
            let Some(mm) = self.page_mm(c) else { continue };
            for (i, m) in mm.iter().enumerate() {
                if r.capture == c.id && r.page == i {
                    continue;
                }
                todo.push((c.id, i, self.crop_to_reference(c, i, *m, r)));
            }
        }
        for (id, i, f) in todo {
            self.set_crop(id, i, Some(f));
        }
    }

    /// Page `i` of `c` (`m` mm) cropped to the reference's size: by its
    /// text (Line up the text) when both it and the reference have text,
    /// else centred where its crop is now.
    pub(crate) fn crop_to_reference(
        &self,
        c: &Capture,
        i: usize,
        m: [f32; 2],
        r: pagelifter_core::Reference,
    ) -> pagelifter_core::Crop {
        if self.align_text
            && let Some((model, at)) = self.margin_model(r)
            && let Some(block) = self.text_block_of(c, i)
            && let Some(k) = self.book_index(c.id, i)
        {
            return margins::place(model, block, m, k % 2 != at % 2);
        }
        let k = c
            .crops
            .get(i)
            .copied()
            .flatten()
            .unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let centre = [(k[0] + k[2]) / 2.0, (k[1] + k[3]) / 2.0];
        crop_centred(centre, [r.size_mm[0] / m[0], r.size_mm[1] / m[1]])
    }

    /// The reference page's text block and crop (mm), and its place in the book.
    pub(crate) fn margin_model(
        &self,
        r: pagelifter_core::Reference,
    ) -> Option<(margins::Model, usize)> {
        let p = self.project.as_ref()?;
        let c = &p.file.pages[p.index_of(r.capture)?];
        let m = *self.page_mm(c)?.get(r.page)?;
        let k = c
            .crops
            .get(r.page)
            .copied()
            .flatten()
            .unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let crop = [k[0] * m[0], k[1] * m[1], k[2] * m[0], k[3] * m[1]];
        let block = self.text_block_of(c, r.page)?;
        Some((
            margins::Model { block, crop },
            self.book_index(r.capture, r.page)?,
        ))
    }

    /// Page `i` of `c`: its text block in mm, once read.
    pub(crate) fn text_block_of(&self, c: &Capture, i: usize) -> Option<margins::Block> {
        let Some(ProcState::Done { texts, .. }) = self.proc_of(c) else {
            return None;
        };
        margins::text_block(texts.get(i)?, *self.page_mm(c)?.get(i)?)
    }

    /// Where page `page` of capture `id` comes in the book (0-based),
    /// counting the pages made from every capture before it.
    pub(crate) fn book_index(&self, id: u64, page: usize) -> Option<usize> {
        let p = self.project.as_ref()?;
        let mut k = 0;
        for c in &p.file.pages {
            if c.id == id {
                return Some(k + page);
            }
            // The book's pages in it: a spread kept whole is still two;
            // a shot not made yet, as its split says.
            k += match self.proc_of(c).and_then(|s| s.pages()) {
                Some(pr) => pr
                    .geometry
                    .as_ref()
                    .map_or(pr.pages.len(), |g| g.pages.len()),
                None => match c.split {
                    Split::Auto | Split::Two => 2,
                    Split::One | Split::Facing | Split::AsShot => 1,
                },
            };
        }
        None
    }

    /// Puts the spine of capture `id` by hand (None: found again) and
    /// makes its pages again.
    pub fn put_spine(&mut self, id: u64, spine: Option<pagelifter_core::SpineEdit>) {
        self.drafts.remove(&id);
        self.remember_hand(id);
        let Some(p) = self.project.as_mut() else {
            return;
        };
        if let Err(e) = p.set_spine(id, spine) {
            self.error = Some(format!("Could not save the spine: {e:#}"));
            return;
        }
        if let Some(c) = p.file.capture(id).cloned() {
            self.queue_processing(&c);
        }
    }

    /// Keeps capture `id`'s outline and spine as they are, for Undo
    /// correction.
    fn remember_hand(&mut self, id: u64) {
        if let Some(c) = self.project.as_ref().and_then(|p| p.file.capture(id)) {
            self.hand_undo.push((id, c.outline, c.spine));
        }
    }

    /// Whether capture `id` has a correction by hand to undo.
    pub fn can_undo_hand(&self, id: u64) -> bool {
        self.hand_undo.iter().any(|h| h.0 == id)
    }

    /// Undoes the last correction by hand of capture `id` (outline or
    /// spine, or Automatic) and makes its pages again.
    pub fn undo_hand(&mut self, id: u64) {
        self.drafts.remove(&id);
        let Some(i) = self.hand_undo.iter().rposition(|h| h.0 == id) else {
            return;
        };
        let (_, outline, spine) = self.hand_undo.remove(i);
        let Some(p) = self.project.as_mut() else {
            return;
        };
        if let Err(e) = p
            .set_outline(id, outline)
            .and_then(|_| p.set_spine(id, spine))
        {
            self.error = Some(format!("Could not undo the correction: {e:#}"));
            return;
        }
        if let Some(c) = p.file.capture(id).cloned() {
            self.queue_processing(&c);
        }
    }

    /// Sets how the shots `ids` are split (`new_shots`: also the shots
    /// taken from now on) and makes those that changed again.
    pub fn put_split(&mut self, ids: &[u64], split: Split, new_shots: bool) {
        let Some(p) = self.project.as_mut() else {
            return;
        };
        match p.set_split(ids, split, new_shots) {
            Ok(changed) => {
                for c in &changed {
                    self.queue_processing(c);
                }
            }
            Err(e) => self.error = Some(format!("Could not save the split: {e:#}")),
        }
    }

    /// Puts capture `id`'s outline and spine by hand, both at once (one step
    /// for Undo correction), and makes its pages again.
    pub(crate) fn put_shape(
        &mut self,
        id: u64,
        outline: Option<pagelifter_core::OutlineEdit>,
        spine: Option<pagelifter_core::SpineEdit>,
    ) {
        self.remember_hand(id);
        let Some(p) = self.project.as_mut() else {
            return;
        };
        if let Err(e) = p
            .set_outline(id, outline)
            .and_then(|_| p.set_spine(id, spine))
        {
            self.error = Some(format!("Could not save the correction: {e:#}"));
            return;
        }
        if let Some(c) = p.file.capture(id).cloned() {
            self.queue_processing(&c);
        }
    }

    /// Corrects the outline of capture `id` by hand (None: as found) and
    /// makes its pages again.
    pub fn put_outline(&mut self, id: u64, outline: Option<pagelifter_core::OutlineEdit>) {
        self.drafts.remove(&id);
        self.remember_hand(id);
        let Some(p) = self.project.as_mut() else {
            return;
        };
        if let Err(e) = p.set_outline(id, outline) {
            self.error = Some(format!("Could not save the outline: {e:#}"));
            return;
        }
        if let Some(c) = p.file.capture(id).cloned() {
            self.queue_processing(&c);
        }
    }

    /// Turns page `page` of capture `id` by hand (None: automatic again)
    /// and makes its pages again.
    pub fn turn_page(&mut self, id: u64, page: usize, turn: Option<u32>) {
        let Some(p) = self.project.as_mut() else {
            return;
        };
        if let Err(e) = p.set_turn(id, page, turn) {
            self.error = Some(format!("Could not save the turn: {e:#}"));
            return;
        }
        if let Some(c) = p.file.capture(id).cloned() {
            self.queue_processing(&c);
        }
    }

    pub(crate) fn set_crop(&mut self, id: u64, page: usize, crop: Option<pagelifter_core::Crop>) {
        if let Some(p) = self.project.as_mut()
            && let Err(e) = p.set_crop(id, page, crop)
        {
            self.error = Some(format!("Could not save the crop: {e:#}"));
        }
    }
}
