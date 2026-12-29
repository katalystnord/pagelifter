//! What the tests (and the screenshots) ask the app.

use super::*;

impl PageLifterApp {
    /// As if no camera were connected.
    pub fn no_camera(&mut self) {
        self.camera = None;
        self.source = None;
        self.live = None;
        self.previews = None;
        self.camera_status = CameraStatus::Failed(crate::capture::NO_CAMERA.into());
    }

    pub fn page_count(&self) -> usize {
        self.project.as_ref().map_or(0, |p| p.file.pages.len())
    }

    pub fn has_live_image(&self) -> bool {
        self.live.is_some()
    }

    pub fn grid_selection(&self) -> Vec<u64> {
        self.grid_sel.iter().copied().collect()
    }

    /// Full-resolution detail is on screen (deep zoom on a captured page).
    pub fn has_detail(&self) -> bool {
        self.detail.is_some()
    }

    pub fn decoded_pages(&self) -> usize {
        self.pages_tex.len()
    }

    pub fn calibrations(&self) -> &CalibrationStore {
        &self.calibrations
    }

    pub fn calibration_shots(&self) -> usize {
        self.calib_shots.len()
    }

    pub fn calibration_busy(&self) -> bool {
        self.calib_busy.is_some() || self.pending.as_ref().is_some_and(|p| p.for_calibration)
    }

    pub fn calibration_sheet_saved(&self) -> Option<Result<PathBuf, String>> {
        self.calib_sheet.clone()
    }

    pub fn shape_sheet_saved(&self) -> Option<Result<PathBuf, String>> {
        self.shape_sheet.clone()
    }

    pub fn export_outcome(&self) -> Option<Result<PathBuf, String>> {
        self.export_result.clone()
    }

    /// Captures whose processing has finished (done or failed).
    pub fn pages_finished(&self) -> usize {
        self.project.as_ref().map_or(0, |p| {
            p.file
                .pages
                .iter()
                .filter(|c| {
                    matches!(
                        self.proc_of(c),
                        Some(ProcState::Done { .. } | ProcState::Failed { .. })
                    )
                })
                .count()
        })
    }

    #[doc(hidden)]
    pub fn first_page_id(&self) -> Option<u64> {
        self.project.as_ref()?.file.pages.first().map(|c| c.id)
    }

    /// The user's crop of flattened page `page` of capture `id`.
    pub fn crop_of(&self, id: u64, page: usize) -> Option<pagelifter_core::Crop> {
        let p = self.project.as_ref()?;
        p.file.pages[p.index_of(id)?]
            .crops
            .get(page)
            .copied()
            .flatten()
    }

    /// Tests: the titles Open… lists.
    #[doc(hidden)]
    pub fn known_titles(&self) -> Vec<String> {
        self.known_projects().into_iter().map(|e| e.title).collect()
    }

    /// Tests: the outline corrected by hand on capture `id`.
    #[doc(hidden)]
    pub fn outline_of(&self, id: u64) -> Option<pagelifter_core::OutlineEdit> {
        let p = self.project.as_ref()?;
        p.file.pages[p.index_of(id)?].outline
    }

    /// Tests: the spine put by hand on capture `id`.
    #[doc(hidden)]
    pub fn spine_of(&self, id: u64) -> Option<pagelifter_core::SpineEdit> {
        let p = self.project.as_ref()?;
        p.file.pages[p.index_of(id)?].spine
    }

    /// Tests: the margins (left, top, right, bottom, mm) around page
    /// `page`'s text block inside its crop.
    #[doc(hidden)]
    pub fn text_margins(&self, id: u64, page: usize) -> Option<[f32; 4]> {
        let p = self.project.as_ref()?;
        let c = &p.file.pages[p.index_of(id)?];
        let m = *self.page_mm(c)?.get(page)?;
        let b = self.text_block_of(c, page)?;
        let k = self.crop_of(id, page).unwrap_or([0.0, 0.0, 1.0, 1.0]);
        Some([
            b[0] - k[0] * m[0],
            b[1] - k[1] * m[1],
            k[2] * m[0] - b[2],
            k[3] * m[1] - b[3],
        ])
    }

    #[doc(hidden)]
    pub fn set_page_crop(&mut self, id: u64, page: usize, crop: Option<pagelifter_core::Crop>) {
        self.set_crop(id, page, crop);
    }

    pub fn last_page_id(&self) -> Option<u64> {
        self.project.as_ref()?.file.pages.last().map(|c| c.id)
    }

    /// Finger cots removed with AI from a capture's pages (None: none).
    pub fn ai_cots(&self, id: u64) -> Option<usize> {
        let c = self.project.as_ref()?.file.capture(id)?;
        self.proc_of(c)?.pages()?.ai_cots
    }

    /// Fingers found over the pages of a capture (None until processed).
    pub fn fingers_found(&self, id: u64) -> Option<usize> {
        let c = self.project.as_ref()?.file.capture(id)?;
        let g = self.proc_of(c)?.pages()?.geometry.as_ref()?;
        Some(g.supports.len())
    }

    /// How many pages (flattened) a capture became, once known.
    pub fn flat_pages(&self, id: u64) -> Option<usize> {
        let p = self.project.as_ref()?;
        Some(
            self.proc_of(&p.file.pages[p.index_of(id)?])?
                .pages()?
                .pages
                .len(),
        )
    }

    /// The recognised text of each flattened page of a capture, when ready.
    pub fn page_texts(&self, id: u64) -> Option<Vec<Arc<PageText>>> {
        let p = self.project.as_ref()?;
        match self.proc_of(&p.file.pages[p.index_of(id)?])? {
            ProcState::Done { texts, .. } => Some(texts.clone()),
            _ => None,
        }
    }

    /// Tests: the synthetic camera returns this JPEG for stills from now on.
    pub fn set_fake_still(&mut self, jpeg: PathBuf) {
        self.config.fake_still = Some(jpeg);
        let ctx = self.ctx.clone();
        self.open_camera(&ctx);
    }

    /// Tests: how far each page of capture `id` was turned (0 or 180).
    pub fn pages_turned(&self, id: u64) -> Vec<u32> {
        let c = self.project.as_ref().and_then(|p| p.file.capture(id));
        c.and_then(|c| self.proc_of(c))
            .and_then(|s| s.pages())
            .map_or(Vec::new(), |p| p.pages.iter().map(|f| f.turned).collect())
    }

    /// Tests: the printed page number believed for page `k` of capture `id`.
    pub fn printed_number(&self, id: u64, k: usize) -> Option<u32> {
        self.numbers.get(&(id, k)).copied()
    }

    /// Tests: captures with a page found blank.
    pub fn blank_pages(&self) -> Vec<u64> {
        let Some(p) = &self.project else {
            return Vec::new();
        };
        p.file
            .pages
            .iter()
            .filter(|c| {
                matches!(self.proc_of(c), Some(ProcState::Done { checks, .. })
                    if checks.iter().any(|k| k.blank))
            })
            .map(|c| c.id)
            .collect()
    }

    /// Tests: the finished page files of capture `id`.
    /// The page-shape sheet's reading, once read: per page, its lines in
    /// words (or why none).
    pub fn sheet_reading(&self) -> Option<Vec<Result<Vec<String>, String>>> {
        self.sheet_reading.as_ref().map(|r| r.1.clone())
    }

    pub fn page_files(&self, id: u64) -> Vec<PathBuf> {
        let Some(p) = &self.project else {
            return Vec::new();
        };
        let Some(c) = p.file.capture(id) else {
            return Vec::new();
        };
        self.proc_of(c)
            .and_then(|s| s.pages())
            .map_or(Vec::new(), |pr| {
                pr.pages
                    .iter()
                    .map(|f| p.derived_dir(c).join(&f.file))
                    .collect()
            })
    }

    /// Tests: seconds the processing of capture `id` took (None: from the
    /// cache, or not done).
    pub fn processing_secs(&self, id: u64) -> Option<f32> {
        let p = self.project.as_ref()?;
        let c = p.file.capture(id)?;
        match self.proc_of(c)? {
            ProcState::Done { secs, .. } => *secs,
            _ => None,
        }
    }

    /// Tests: what triggered each capture, in book order.
    pub fn triggers(&self) -> Vec<Trigger> {
        self.project.as_ref().map_or(Vec::new(), |p| {
            p.file.pages.iter().map(|c| c.trigger).collect()
        })
    }

    /// Tests: the status line's text.
    pub fn status_for_test(&self) -> String {
        format!(
            "{} | pending {} | streaming {} | wants keyboard {} | focus {:?}",
            self.status_text(&Palette::for_dark_mode(true)).1,
            self.pending.is_some(),
            self.streaming(),
            self.ctx.egui_wants_keyboard_input(),
            self.ctx.memory(|m| m.focused())
        )
    }

    pub fn holders_taught(&self) -> usize {
        self.holders.list.len()
    }

    /// The open project's folder.
    pub fn project_dir(&self) -> Option<PathBuf> {
        self.project.as_ref().map(|p| p.dir.clone())
    }

    /// How shot `id` is split.
    pub fn split_of(&self, id: u64) -> Option<Split> {
        let p = self.project.as_ref()?;
        Some(p.file.pages[p.index_of(id)?].split)
    }
}
