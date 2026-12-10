//! Making the pages: stamps, the queue, and what is made of each shot.

use super::*;

impl PageLifterApp {
    /// The flattened pages' sizes, mm (None until they are made, or when no
    /// page outline was found).
    pub(crate) fn page_mm(&self, c: &Capture) -> Option<Vec<[f32; 2]>> {
        let pr = self.proc_of(c)?.pages()?;
        let g = pr.geometry.as_ref()?;
        let ppi = g
            .rectify
            .as_ref()
            .map_or(self.px_per_mm_of(c) * 25.4, |r| r.ppi);
        Some(
            pr.pages
                .iter()
                .map(|p| [p.width as f32 / ppi * 25.4, p.height as f32 / ppi * 25.4])
                .collect(),
        )
    }

    /// The book's page size and where each page made so far goes in it
    /// (see [`book_size`]), by (capture, page). None when Same size is off,
    /// for loose documents, or before two pages are made.
    pub(crate) fn book_frames(&self) -> Option<(book_size::Book, book_size::Frames)> {
        if !self.same_size || self.profile == Profile::LooseDocuments {
            return None;
        }
        let p = self.project.as_ref()?;
        let mut keys = Vec::new();
        let mut made = Vec::new();
        for c in &p.file.pages {
            let Some(pr) = self.proc_of(c).and_then(|s| s.pages()) else {
                continue;
            };
            let Some(g) = pr.geometry.as_ref() else {
                continue; // no outline found: the whole shot, not a page
            };
            let ppi = g
                .rectify
                .as_ref()
                .map_or(self.px_per_mm_of(c) * 25.4, |r| r.ppi);
            let n = pr.pages.len();
            for (i, fp) in pr.pages.iter().enumerate() {
                // A spread kept whole, or a page read sideways, is not
                // one page of the book's shape.
                if fp.seam.is_some() || fp.sideways.is_some() {
                    continue;
                }
                let side = match (n, i) {
                    (2, 0) => book_size::Side::Left,
                    (2, _) => book_size::Side::Right,
                    _ => book_size::Side::Single,
                };
                keys.push((c.id, i));
                // The text block, mm on the page → px.
                let text = self
                    .same_size_text
                    .then(|| self.text_block_of(c, i))
                    .flatten()
                    .map(|b| b.map(|v| v * ppi / 25.4));
                made.push(book_size::Made {
                    px: [fp.width, fp.height],
                    ppi,
                    side,
                    text,
                });
            }
        }
        let b = book_size::book(&made);
        b.size_mm?;
        let frames = keys
            .into_iter()
            .zip(&b.frames)
            .filter_map(|(k, f)| f.map(|f| (k, f)))
            .collect();
        Some((b, frames))
    }

    /// When this capture's pages are a clearly different height from the
    /// pages before it in the book (> 6 %): the camera has probably moved
    /// since the calibration. (this page's height, the pages before, mm).
    pub fn size_jump(&self, c: &Capture) -> Option<(f32, f32)> {
        if self.profile == Profile::LooseDocuments {
            return None;
        }
        let proj = self.project.as_ref()?;
        let i = proj.index_of(c.id)?;
        let this = self.page_mm(c)?;
        let mut before: Vec<f32> = proj.file.pages[..i]
            .iter()
            .rev()
            .filter_map(|p| self.page_mm(p))
            .take(6)
            .flatten()
            .map(|s| s[1])
            .collect();
        if before.len() < 2 || this.is_empty() {
            return None;
        }
        before.sort_by(f32::total_cmp);
        let med = before[before.len() / 2];
        let h = this.iter().map(|s| s[1]).sum::<f32>() / this.len() as f32;
        ((h / med - 1.0).abs() > 0.06).then_some((h, med))
    }

    /// The newest page whose size jumped (see `size_jump`).
    pub(crate) fn latest_size_jump(&self) -> Option<(usize, f32, f32)> {
        let proj = self.project.as_ref()?;
        let (i, c) = proj.file.pages.iter().enumerate().next_back()?;
        let (h, med) = self.size_jump(c)?;
        Some((i + 1, h, med))
    }

    /// How a capture is laid out, from its split.
    pub(crate) fn layout_of(c: &Capture) -> pagelifter_pages::Layout {
        match c.split {
            Split::Auto => pagelifter_pages::Layout::Auto,
            Split::Two => pagelifter_pages::Layout::Spread,
            Split::Facing => pagelifter_pages::Layout::Facing,
            Split::One | Split::AsShot => pagelifter_pages::Layout::Single,
        }
    }

    /// What a capture becomes: as shot, or the output chosen for all.
    pub(crate) fn output_of(&self, c: &Capture) -> Output {
        match c.split {
            Split::AsShot => Output::AsShot,
            _ => self.output,
        }
    }

    pub(crate) fn proc_of(&self, c: &Capture) -> Option<&ProcState> {
        let want = self.stamp_of(c);
        self.procs.get(&c.id).filter(|s| s.stamp() == want)
    }

    /// What the Image card's preview of capture `c` is made from: the
    /// capture and its stamp without the look.
    pub(crate) fn adjust_key(&self, c: &Capture) -> AdjustKey {
        (c.id, process::base(&self.stamp_of(c)).to_string())
    }

    /// The stamp a capture's processing has with the current settings.
    pub(crate) fn stamp_of(&self, c: &Capture) -> String {
        let stamp = process::stamp(
            c,
            Self::layout_of(c),
            self.language,
            self.paint_out_fingers,
            self.cal_of(c).map_or("none", |k| k.id()),
            self.ai_flatten,
            &self.holders.key(),
        );
        let stamp = process::with_spine(process::with_turns(stamp, &c.turns), c.spine);
        let stamp = process::with_lossless(stamp, self.lossless);
        let stamp = process::with_text(stamp, self.read_text);
        let stamp = process::with_level(stamp, self.level_lines);
        let stamp = process::with_ai_fingers(stamp, self.paint_out_fingers && self.ai_fingers);
        let stamp = process::with_outline(stamp, c.outline.as_ref());
        process::with_look(process::with_output(stamp, self.output_of(c)), self.look)
    }

    /// After a setting that changes the result: process every page whose
    /// result does not match the current settings (cached ones load fast).
    pub(crate) fn requeue_all(&mut self) {
        let pages = self
            .project
            .as_ref()
            .map(|p| p.file.pages.clone())
            .unwrap_or_default();
        for p in &pages {
            if self.proc_of(p).is_none() {
                self.queue_processing(p);
            }
        }
    }

    pub(crate) fn queue_processing(&mut self, c: &Capture) {
        let Some(p) = &self.project else { return };
        let stamp = self.stamp_of(c);
        let _ = self.proc_jobs.send(ProcJob {
            id: c.id,
            stamp: stamp.clone(),
            jpeg: p.dir.join(&c.file),
            dir: p.derived_dir(c),
            layout: Self::layout_of(c),
            language: self.language,
            read_text: self.read_text,
            paint_out: self.paint_out_fingers,
            ai_fingers: self.ai_fingers,
            rectify: self
                .cal_of(c)
                .filter(|k| (k.calibration.width, k.calibration.height) == (c.width, c.height))
                .map(|k| k.calibration.rectify.clone()),
            ai_flatten: self.ai_flatten,
            level_lines: self.level_lines,
            look: self.look,
            px_per_mm: self.px_per_mm_of(c),
            output: self.output_of(c),
            turns: c.turns.clone(),
            spine: c.spine,
            outline: c.outline,
            lossless: self.lossless,
            holders: self.holders.holders(),
        });
        self.procs.insert(c.id, ProcState::Queued { stamp });
    }

    /// Checks the book as read so far: printed page numbers across it, and
    /// each page's own checks (glare, blurred text), gathered into one list.
    pub(crate) fn check_book(&mut self) {
        let Some(p) = &self.project else {
            self.numbers.clear();
            self.number_issues.clear();
            self.to_check.clear();
            return;
        };
        let mut book = Vec::new();
        let mut own = Vec::new();
        let mut names = HashMap::new();
        for (i, c) in p.file.pages.iter().enumerate() {
            if let Some(ProcState::Done {
                texts,
                checks,
                pages,
                ..
            }) = self.proc_of(c)
            {
                for (k, t) in texts.iter().enumerate() {
                    let at = pagenum::At {
                        capture: c.id,
                        page: k,
                    };
                    // A whole spread in one image: its halves are the pages.
                    if let Some(seam) = pages.pages.get(k).and_then(|f| f.seam) {
                        for (half, x0, x1) in [(0, 0, seam), (1, seam, u32::MAX)] {
                            let at = pagenum::At {
                                capture: c.id,
                                page: half,
                            };
                            book.push((at, pagenum::candidates_in(t, x0, x1)));
                            names.insert((c.id, half), page_name(i, half, 2));
                        }
                    } else {
                        book.push((at, pagenum::candidates(t)));
                    }
                    let name = page_name(i, k, texts.len());
                    if let Some(ch) = checks.get(k) {
                        for why in page_warnings(ch) {
                            own.push((at, format!("{name}: {why}")));
                        }
                    }
                    names.entry((c.id, k)).or_insert(name);
                }
            }
        }
        self.number_guess = book
            .iter()
            .filter_map(|(at, c)| Some(((at.capture, at.page), *c.first()?)))
            .collect();
        let (numbers, issues) = pagenum::check(&book);
        self.numbers = book
            .iter()
            .zip(numbers)
            .filter_map(|((at, _), n)| Some(((at.capture, at.page), n?)))
            .collect();
        // In book order: each page's own, then the numbering ones there.
        let order: HashMap<(u64, usize), usize> = book
            .iter()
            .enumerate()
            .map(|(n, (at, _))| ((at.capture, at.page), n))
            .collect();
        let mut all: Vec<(pagenum::At, String)> = own;
        for i in &issues {
            let at = i.at();
            let name = names
                .get(&(at.capture, at.page))
                .cloned()
                .unwrap_or_default();
            all.push((at, format!("{name}: {}", i.text())));
        }
        all.sort_by_key(|(at, _)| order.get(&(at.capture, at.page)).copied().unwrap_or(0));
        self.number_issues = issues;
        self.to_check = all;
    }

    /// The pages made from capture `c` with the settings now, as
    /// textures (None: not made yet).
    pub(crate) fn made_textures(&self, c: &Capture) -> Option<Vec<TextureHandle>> {
        let st = self.proc_of(c)?;
        let pr = st.pages()?;
        let (stamp, texs) = self.flat_tex.get(&c.id)?;
        (stamp == st.stamp() && texs.len() == pr.pages.len() && !texs.is_empty())
            .then(|| texs.clone())
    }

    /// The book's page numbers of each shot (first, last), counting the
    /// pages made from the shots before it; None while one of them (or it)
    /// is not made.
    pub(crate) fn page_ranges(&self, pages: &[Capture]) -> Vec<Option<(usize, usize)>> {
        let mut first = Some(1);
        pages
            .iter()
            .map(|c| {
                let n = self
                    .proc_of(c)
                    .and_then(|s| s.pages())
                    .map(|p| p.pages.len());
                let range = first
                    .zip(n)
                    .filter(|&(_, n)| n > 0)
                    .map(|(a, n)| (a, a + n - 1));
                first = first.zip(n).map(|(a, n)| a + n);
                range
            })
            .collect()
    }

    /// Where the pages of capture `c` (of these sizes, px) are drawn side
    /// by side, and with Same size the book's page around each: (page,
    /// book page). A page with a crop of its own keeps its size.
    pub(crate) fn page_layout(&self, c: &Capture, sizes: &[[u32; 2]]) -> Vec<(Rect, Option<Rect>)> {
        const PAGE_GAP: f32 = 60.0;
        let frames = self.book_frames().map(|(_, f)| f);
        let mut x = 0.0;
        sizes
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let f = frames
                    .as_ref()
                    .and_then(|m| m.get(&(c.id, i)).copied())
                    .filter(|_| c.crops.get(i).copied().flatten().is_none());
                let size = Vec2::new(s[0] as f32, s[1] as f32);
                match f {
                    Some(f) => {
                        let book = Rect::from_min_size(
                            Pos2::new(x, 0.0),
                            Vec2::new(f.size[0] as f32, f.size[1] as f32),
                        );
                        let page =
                            Rect::from_min_size(Pos2::new(x + f.at[0], f.at[1]), size * f.scale);
                        x += book.width() + PAGE_GAP;
                        (page, Some(book))
                    }
                    None => {
                        let page = Rect::from_min_size(Pos2::new(x, 0.0), size);
                        x += size.x + PAGE_GAP;
                        (page, None)
                    }
                }
            })
            .collect()
    }

    /// The book's page around each page of `c` in [`Self::result_textures`]'
    /// layout (None: Same size is off or not for this page).
    pub(crate) fn result_frames(&self, c: &Capture) -> Vec<Option<Rect>> {
        let Some(pr) = self.proc_of(c).and_then(|s| s.pages()) else {
            return Vec::new();
        };
        let sizes: Vec<[u32; 2]> = pr.pages.iter().map(|p| [p.width, p.height]).collect();
        self.page_layout(c, &sizes)
            .into_iter()
            .map(|(_, f)| f)
            .collect()
    }

    /// The finished pages of capture `c` as textures laid out side by side
    /// in their own pixels — or, while the image corrections are being set
    /// (or the pages remade in them), the preview of them; true then.
    pub(crate) fn result_textures(
        &self,
        c: &Capture,
    ) -> Option<(Vec<(TextureHandle, Rect)>, bool)> {
        // The Image card's preview of this page, while its look is being
        // set or the pages are being remade in it.
        let preview: Option<Vec<(TextureHandle, Rect)>> = Some(c).and_then(|c| {
            let (pkey, look, texs) = self.adjust_preview.as_ref()?;
            let (bkey, _, sizes, _) = self.adjust_base.as_ref()?;
            let key = self.adjust_key(c);
            let made = self
                .proc_of(c)
                .is_some_and(|s| matches!(s, ProcState::Done { .. }))
                && self
                    .flat_tex
                    .get(&c.id)
                    .is_some_and(|(st, _)| *st == self.stamp_of(c));
            (*pkey == key && *bkey == key && *look == self.look_draft).then_some(())?;
            (self.look_draft != self.look || !made).then_some(())?;
            let sizes: Vec<[u32; 2]> = sizes.iter().map(|s| [s[0], s[1]]).collect();
            Some(
                texs.iter()
                    .zip(self.page_layout(c, &sizes))
                    .map(|(t, (r, _))| (t.clone(), r))
                    .collect(),
            )
        });
        let previewing = preview.is_some();
        let flat: Option<Vec<(TextureHandle, Rect)>> = preview.or_else(|| {
            Some(c).and_then(|c| {
                let st = self.proc_of(c)?;
                let pr = st.pages()?;
                let (stamp, texs) = self.flat_tex.get(&c.id)?;
                (stamp == st.stamp() && texs.len() == pr.pages.len()).then_some(())?;
                let sizes: Vec<[u32; 2]> = pr.pages.iter().map(|p| [p.width, p.height]).collect();
                Some(
                    texs.iter()
                        .zip(self.page_layout(c, &sizes))
                        .map(|(t, (r, _))| (t.clone(), r))
                        .collect(),
                )
            })
        });
        flat.filter(|v| !v.is_empty()).map(|v| (v, previewing))
    }

    /// Where capture `c`'s pages are: made with the settings now, being
    /// made, waiting to be, or failed.
    pub fn made_of(&self, c: &Capture) -> Made {
        match self.proc_of(c) {
            Some(ProcState::Done { .. }) => Made::Done,
            Some(ProcState::Working { .. }) => Made::Making,
            Some(ProcState::Failed { .. }) => Made::Failed,
            Some(ProcState::Queued { .. }) | None => Made::Waiting,
        }
    }

    /// The mark under a thumbnail: its number and, unless its pages are
    /// made, where they are.
    pub(crate) fn made_tag(&self, c: &Capture, n: usize, pal: &Palette) -> RichText {
        let reshot = if c.replaced.is_empty() { "" } else { " ↻" };
        match self.made_of(c) {
            Made::Done => RichText::new(format!("{n}{reshot}")).small(),
            Made::Making => RichText::new(format!("{n}{reshot} · making…"))
                .small()
                .color(pal.busy),
            Made::Waiting => RichText::new(format!("{n}{reshot} · waiting"))
                .small()
                .color(pal.grid_label),
            Made::Failed => RichText::new(format!("{n}{reshot} · failed"))
                .small()
                .color(pal.error),
        }
    }

    /// A dot in a thumbnail's corner while its pages are not made.
    pub(crate) fn made_dot(&self, painter: &egui::Painter, rect: Rect, c: &Capture, pal: &Palette) {
        let col = match self.made_of(c) {
            Made::Done => return,
            Made::Making => pal.busy,
            Made::Waiting => pal.grid_label,
            Made::Failed => pal.error,
        };
        let at = rect.left_top() + Vec2::new(9.0, 9.0);
        painter.circle_filled(at, 6.0, Color32::from_black_alpha(160));
        painter.circle_filled(at, 4.0, col);
    }

    /// The line under Follow newest while pages are being made: how many
    /// of all are made, and why.
    pub(crate) fn made_progress(&self, ui: &mut egui::Ui, pal: &Palette) {
        let (done, making, waiting, failed) = self.made_counts();
        let all = done + making + waiting + failed;
        if all == 0 || done + failed == all {
            if failed > 0 {
                ui.label(
                    RichText::new(format!("{failed} shot{} failed", plural(failed)))
                        .small()
                        .color(pal.error),
                )
                .on_hover_text("Marked “failed” under the shot; the Pages card says why");
            }
            return;
        }
        ui.label(
            RichText::new(format!("Making pages: {done} of {all} done"))
                .small()
                .color(pal.busy),
        )
        .on_hover_text(
            "Shots are made, in the background, when taken and again whenever a setting \
             that changes their pages is changed (or PageLifter makes them better than it \
             did). Each shot's mark below shows where it is: “making…”, “waiting”, or \
             nothing when done. You can go on working meanwhile.",
        );
        let mut rest = vec![];
        if making + waiting > 0 {
            rest.push(format!("{} to go", making + waiting));
        }
        if failed > 0 {
            rest.push(format!("{failed} failed"));
        }
        ui.label(
            RichText::new(rest.join(" · "))
                .small()
                .color(pal.grid_label),
        );
    }

    /// How far the pages are: (made, being made, waiting, failed).
    pub fn made_counts(&self) -> (usize, usize, usize, usize) {
        let mut n = (0, 0, 0, 0);
        for c in self.project.iter().flat_map(|p| &p.file.pages) {
            match self.made_of(c) {
                Made::Done => n.0 += 1,
                Made::Making => n.1 += 1,
                Made::Waiting => n.2 += 1,
                Made::Failed => n.3 += 1,
            }
        }
        n
    }
}
