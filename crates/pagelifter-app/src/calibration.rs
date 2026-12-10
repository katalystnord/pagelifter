//! Calibration: the sheet, the empty mat, and the scale each page is made with.

use super::*;

/// Pixels per mm on the table for a capture `width` wide, with calibration
/// `k`, or the old ≈ 265 ppi estimate without one.
pub(crate) fn px_per_mm_with(k: Option<&StoredCalibration>, width: u32) -> f32 {
    match k {
        Some(k) => {
            k.calibration.px_per_mm as f32 * width as f32 / k.calibration.width.max(1) as f32
        }
        None => UNCALIBRATED_PX_PER_MM_FULL * width as f32 / FULL_WIDTH,
    }
}

/// A saved calibration checked against the sheet: (id, name, result).
pub(crate) type CheckRow = (String, String, pagelifter_pages::calib::SheetCheck);

/// One camera calibration, for one camera height.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct StoredCalibration {
    /// The user's name for it (e.g. the arm height); editable in Settings.
    #[serde(default)]
    pub name: String,
    pub created: String,
    pub calibration: pagelifter_pages::Calibration,
    /// The camera it was measured with (`Source::key`); None: made before
    /// cameras were recorded, offered for every camera.
    #[serde(default)]
    pub camera: Option<String>,
    /// That camera's name, to show while it is unplugged.
    #[serde(default)]
    pub camera_name: Option<String>,
}

impl StoredCalibration {
    /// Whether it may be used with camera `key` (None: the synthetic one).
    pub(crate) fn fits(&self, key: Option<&str>) -> bool {
        self.camera.is_none() || self.camera.as_deref() == key
    }

    /// Identifies it (in the store and in processing stamps).
    pub(crate) fn id(&self) -> &str {
        &self.created
    }

    pub(crate) fn when(&self) -> String {
        chrono::DateTime::parse_from_rfc3339(&self.created)
            .map(|d| {
                d.with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|_| self.created.clone())
    }
}

/// Every saved calibration (one per camera height) and the one in use,
/// saved next to the projects.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct CalibrationStore {
    /// Id of the calibration in use (None: uncalibrated).
    pub active: Option<String>,
    pub list: Vec<StoredCalibration>,
    /// The one last in use with each camera (`Source::key` → id, None:
    /// uncalibrated), picked again when that camera is chosen.
    #[serde(default)]
    pub per_camera: std::collections::BTreeMap<String, Option<String>>,
}

impl CalibrationStore {
    pub(crate) fn path(config_dir: &std::path::Path) -> PathBuf {
        config_dir.join("calibrations.json")
    }

    /// The store from the config folder — or, the first time, what an
    /// earlier version kept beside the projects (`camera-calibrations.json`,
    /// or the single `camera-calibration.json`), which is left in place.
    pub(crate) fn load(
        config_dir: &std::path::Path,
        projects_root: &std::path::Path,
    ) -> CalibrationStore {
        let read = |p: PathBuf| -> Option<CalibrationStore> {
            serde_json::from_slice(&std::fs::read(p).ok()?).ok()
        };
        if let Some(s) = read(Self::path(config_dir))
            .or_else(|| read(projects_root.join("camera-calibrations.json")))
        {
            return s;
        }
        let old: Option<StoredCalibration> =
            std::fs::read(projects_root.join("camera-calibration.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok());
        match old {
            Some(mut k) => {
                if k.name.is_empty() {
                    k.name = "Camera height 1".into();
                }
                CalibrationStore {
                    active: Some(k.created.clone()),
                    list: vec![k],
                    per_camera: Default::default(),
                }
            }
            None => CalibrationStore::default(),
        }
    }

    pub(crate) fn save(&self, config_dir: &std::path::Path) -> std::io::Result<()> {
        settings::write_atomic(
            &Self::path(config_dir),
            &serde_json::to_vec_pretty(self).unwrap_or_default(),
        )
    }

    pub fn active(&self) -> Option<&StoredCalibration> {
        let id = self.active.as_deref()?;
        self.list.iter().find(|k| k.id() == id)
    }

    /// The camera in use changes from `from` to `to`: remembers what was in
    /// use with `from`, and picks what was last used with `to` — or keeps
    /// the one in use if it fits `to`, else none. True if it changed.
    pub(crate) fn switch_camera(&mut self, from: Option<&str>, to: Option<&str>) -> bool {
        if from == to {
            return false;
        }
        if let Some(f) = from {
            self.per_camera.insert(f.to_string(), self.active.clone());
        }
        let remembered = to.and_then(|t| self.per_camera.get(t)).cloned();
        let next = match remembered {
            Some(id)
                if id
                    .as_deref()
                    .is_none_or(|i| self.list.iter().any(|k| k.id() == i)) =>
            {
                id
            }
            _ => self
                .active()
                .filter(|k| k.fits(to))
                .map(|k| k.id().to_string()),
        };
        let changed = next != self.active;
        self.active = next;
        changed
    }

    /// A name not yet used: "Camera height N".
    pub(crate) fn next_name(&self) -> String {
        (1..)
            .map(|n| format!("Camera height {n}"))
            .find(|n| !self.list.iter().any(|k| &k.name == n))
            .unwrap_or_default()
    }
}

impl PageLifterApp {
    /// Pixels per mm on the table for a capture this wide: calibrated, or
    /// the old ≈ 265 ppi estimate.
    pub(crate) fn px_per_mm_full(&self, width: u32) -> f32 {
        px_per_mm_with(self.calibrations.active(), width)
    }

    /// The calibration page `c` is made with: its own, or (not recorded, or
    /// since deleted) the one in use.
    pub(crate) fn cal_of(&self, c: &Capture) -> Option<&StoredCalibration> {
        match c.calibration.as_deref() {
            Some(pagelifter_core::UNCALIBRATED) => None,
            Some(id) => self
                .calibrations
                .list
                .iter()
                .find(|k| k.id() == id)
                .or_else(|| self.calibrations.active()),
            None => self.calibrations.active(),
        }
    }

    /// Pixels per mm on the table for capture `c` (with its calibration).
    pub(crate) fn px_per_mm_of(&self, c: &Capture) -> f32 {
        px_per_mm_with(self.cal_of(c), c.width)
    }

    pub fn calibration_in_use(&self) -> Option<&pagelifter_pages::Calibration> {
        self.calibrations.active().map(|k| &k.calibration)
    }

    /// Takes a still for the calibration (not added to the book).
    pub(crate) fn start_calibration_shot(&mut self, check: bool) {
        if let Some(cam) = &self.camera {
            self.calib_checking = check;
            if check {
                self.calib_check = None;
            }
            cam.send(Command::TriggerStill);
            self.calib_msg = None;
            self.pending = Some(Pending {
                for_calibration: true,
                mat: None,
                trigger: Trigger::OnScreenButton,
                replace: None,
                insert_after: None,
                since: Instant::now(),
            });
        }
    }

    /// Saves the sheet shot and finds the sheet in it, on a thread.
    pub(crate) fn measure_sheet(&mut self, still: pagelifter_capture::Still) {
        let now = chrono::Local::now().format("%Y-%m-%d %H%M%S").to_string();
        let (dir, name) = if self.calib_checking {
            (
                self.config.projects_root.join("calibration").join("checks"),
                format!("check {now}.jpg"),
            )
        } else {
            let d = self
                .calib_dir
                .get_or_insert_with(|| self.config.projects_root.join("calibration").join(&now))
                .clone();
            (d, format!("sheet-{}.jpg", self.calib_shots.len() + 1))
        };
        let jpeg = still.frame.jpeg.clone();
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("calibration".into())
            .spawn(move || {
                let r = (|| -> anyhow::Result<pagelifter_pages::calib::SheetShot> {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(dir.join(name), &*jpeg);
                    let img = image::load_from_memory(&jpeg)?.to_rgb8();
                    pagelifter_pages::calib::find_sheet(&img, &pagelifter_core::calib::A4)
                })();
                let _ = tx.send(r.map_err(|e| format!("{e:#}")));
                ctx.request_repaint();
            })
            .expect("spawn calibration");
        self.calib_busy = Some(rx);
    }

    /// The camera in use (`Source::key`; None: the synthetic one).
    pub(crate) fn camera_now(&self) -> Option<String> {
        self.source.as_ref().map(Source::key)
    }

    /// The calibration id the empty mat goes with now; uncalibrated,
    /// "none" for the ScanMax and "none-<camera>" for any other camera.
    pub(crate) fn mat_id(&self) -> String {
        match (self.calibrations.active(), self.camera_now()) {
            (Some(k), _) => k.id().to_string(),
            (None, Some(c)) if c != "scanmax" => format!("{}-{c}", pagelifter_core::UNCALIBRATED),
            (None, _) => pagelifter_core::UNCALIBRATED.to_string(),
        }
    }

    pub(crate) fn mat_file(&self) -> PathBuf {
        mat::mat_path(&self.config.config_dir, &self.mat_id())
    }

    /// Takes a still of the mat (not added to the book).
    pub(crate) fn start_mat_shot(&mut self, step: mat::MatStep) {
        if let Some(cam) = &self.camera {
            cam.send(Command::TriggerStill);
            self.mat_msg = None;
            self.pending = Some(Pending {
                for_calibration: false,
                mat: Some(step),
                trigger: Trigger::OnScreenButton,
                replace: None,
                insert_after: None,
                since: Instant::now(),
            });
        }
    }

    pub(crate) fn mat_shot(&mut self, step: mat::MatStep, still: pagelifter_capture::Still) {
        let jpeg = still.frame.jpeg.clone();
        let file = self.mat_file();
        let det = self.px_per_mm_full(still.frame.width)
            / pagelifter_pages::shrink(still.frame.width) as f32;
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("mat".into())
            .spawn(move || {
                let r = mat::work(step, &jpeg, &file, det).map_err(|e| format!("{e:#}"));
                let _ = tx.send(r);
                ctx.request_repaint();
            })
            .expect("spawn mat");
        self.mat_busy = Some(rx);
    }

    pub(crate) fn poll_mat(&mut self) {
        let Some(rx) = &self.mat_busy else { return };
        let Ok(r) = rx.try_recv() else { return };
        self.mat_busy = None;
        match r {
            Ok(mat::MatResult::Mat) => {
                self.mat_msg = Some("Empty mat measured.".into());
            }
            Ok(mat::MatResult::Holders(found)) if found.is_empty() => {
                self.mat_msg = Some(
                    "Nothing was found on the mat. Lay the holders on it (not on a book) and \
                     try again; very dark holders look too much like the mat."
                        .into(),
                );
            }
            Ok(mat::MatResult::Holders(found)) => {
                let n = found.len();
                for h in found {
                    let name = self.holders.next_name();
                    self.holders.list.push(mat::StoredHolder {
                        name,
                        created: chrono::Local::now(),
                        holder: h,
                    });
                }
                self.save_holders();
                self.mat_msg = Some(format!(
                    "{n} holder{} learned.",
                    if n == 1 { "" } else { "s" }
                ));
            }
            Err(e) => self.mat_msg = Some(format!("Not measured: {e}")),
        }
    }

    pub(crate) fn save_holders(&mut self) {
        if let Err(e) = self.holders.save(&self.config.config_dir) {
            self.mat_msg = Some(format!("Holders could not be saved: {e:#}"));
        }
        self.requeue_all();
    }

    /// The empty mat watched for a moved camera: what it shows.
    fn mat_watch_ui(&self, ui: &mut egui::Ui, pal: &Palette) {
        use crate::matwatch::Watch;
        use pagelifter_pages::MatCheck;
        let small = |t: String| RichText::new(t).small();
        let line = match self.mat_watch.watch() {
            Watch::NoMat => small(
                "Measured, the empty mat also shows when the camera has moved since: \
                 it is compared with the live view whenever the mat is clear."
                    .into(),
            )
            .weak(),
            Watch::Loading => small("Reading the empty mat…".into()).weak(),
            Watch::CannotTell => small(
                "A moved camera cannot be seen on this mat: nothing in view stays fixed \
                 (a plain mat filling the view). After moving the camera, use Check with the \
                 sheet (Calibration card)."
                    .into(),
            )
            .weak(),
            Watch::Waiting => {
                small("Camera position: watched, every 10 s, whenever the mat is clear.".into())
                    .weak()
            }
            Watch::Seen(MatCheck::Moved { scale, shift }, t) => small(format!(
                "The camera seems to have moved since the mat was measured ({}; seen {}). \
                 Calibrate again, then measure the empty mat again.",
                crate::matwatch::describe(scale, shift),
                t.format("%H:%M")
            ))
            .color(pal.busy),
            Watch::Seen(_, t) => small(format!(
                "Camera position: as when the mat was measured (seen {}, the mat clear).",
                t.format("%H:%M")
            ))
            .weak(),
        };
        ui.label(line);
    }

    /// Settings: the empty mat and the taught holders.
    pub(crate) fn mat_section(&mut self, ui: &mut egui::Ui) {
        let pal = Palette::for_dark_mode(ui.ctx().theme() == egui::Theme::Dark);
        ui.label(RichText::new("Mat and holders").strong());
        ui.label(
            "Teach PageLifter the things you hold pages down with (finger cots, weights, \
             clips): they are then found and painted out with the paper colour, also where \
             they lie wholly on the page.",
        );
        let busy =
            self.mat_busy.is_some() || self.pending.as_ref().is_some_and(|p| p.mat.is_some());
        let ready = self.streaming() && !busy && self.pending.is_none();
        let has_mat = self.mat_file().exists();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("1.");
            let r = ui
                .add_enabled(
                    ready,
                    egui::Button::new(if has_mat {
                        "Measure empty mat again"
                    } else {
                        "Measure empty mat"
                    }),
                )
                .on_hover_text(
                    "Clear the mat completely, then press: PageLifter learns the bare mat",
                )
                .on_disabled_hover_text(if busy {
                    "Measuring…"
                } else {
                    "The camera is not ready"
                });
            if r.clicked() {
                self.start_mat_shot(mat::MatStep::EmptyMat);
            }
            let cal = self
                .calibrations
                .active()
                .map_or("uncalibrated".to_string(), |k| k.name.clone());
            ui.label(
                RichText::new(if has_mat {
                    format!("Measured for {cal}")
                } else {
                    format!("Not measured for {cal}")
                })
                .small()
                .weak(),
            );
        });
        self.mat_watch_ui(ui, &pal);
        ui.horizontal(|ui| {
            ui.label("2.");
            let r = ui
                .add_enabled(ready && has_mat, egui::Button::new("Teach holders"))
                .on_hover_text(
                    "Lay the holders you use on the empty mat — only them, apart from each \
                     other — and press: each one is learned",
                )
                .on_disabled_hover_text(if !has_mat {
                    "Measure the empty mat first (1.)"
                } else if busy {
                    "Measuring…"
                } else {
                    "The camera is not ready"
                });
            if r.clicked() {
                self.start_mat_shot(mat::MatStep::Holders);
            }
            if busy {
                ui.label(RichText::new("Measuring…").color(pal.busy));
            }
        });
        if let Some(m) = &self.mat_msg {
            ui.label(RichText::new(m).small());
        }
        if self.holders.list.is_empty() {
            ui.label(
                RichText::new(
                    "No holders taught: fingers are still found where they cross the page edge.",
                )
                .small()
                .weak(),
            );
        }
        let mut delete = None;
        for (i, h) in self.holders.list.iter().enumerate() {
            ui.horizontal(|ui| {
                let [r, g, b] = h.swatch();
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 3.0, Color32::from_rgb(r, g, b));
                ui.label(format!(
                    "{} · about {:.0} cm²",
                    h.name,
                    h.holder.area_mm2 / 100.0
                ))
                .on_hover_text(format!(
                    "Learned {} · {} colour{}",
                    h.created.format("%Y-%m-%d %H:%M"),
                    h.holder.colours.len(),
                    if h.holder.colours.len() == 1 { "" } else { "s" }
                ));
                if ui.small_button("Forget").clicked() {
                    delete = Some(i);
                }
            });
        }
        if let Some(i) = delete {
            self.holders.list.remove(i);
            self.save_holders();
        }
    }

    pub(crate) fn poll_calibration(&mut self) {
        let Some(rx) = &self.calib_busy else { return };
        let Ok(r) = rx.try_recv() else { return };
        self.calib_busy = None;
        if std::mem::take(&mut self.calib_checking) {
            self.calib_check = Some(r.map(|shot| {
                self.calibrations
                    .list
                    .iter()
                    .filter(|k| k.fits(self.source.as_ref().map(Source::key).as_deref()))
                    .filter_map(|k| {
                        let c = pagelifter_pages::calib::check(&k.calibration, &shot).ok()?;
                        Some((k.created.clone(), k.name.clone(), c))
                    })
                    .collect()
            }));
            return;
        }
        match r {
            Ok(shot) => {
                self.calib_msg = Some(format!(
                    "Sheet shot {}: {} of {} dots found.",
                    self.calib_shots.len() + 1,
                    shot.points.len(),
                    pagelifter_core::calib::A4.cols * pagelifter_core::calib::A4.rows
                ));
                self.calib_shots.push(shot);
                self.calib_fit = Some(
                    pagelifter_pages::calib::fit(&self.calib_shots).map_err(|e| format!("{e:#}")),
                );
            }
            Err(e) => self.calib_msg = Some(format!("Sheet not measured: {e}")),
        }
    }

    /// Makes calibration `id` (None: none) the one in use, saves the choice
    /// and re-processes the pages with it.
    pub(crate) fn use_calibration(&mut self, id: Option<String>) {
        if self.calibrations.active == id {
            return;
        }
        if let Some(c) = self.camera_now() {
            self.calibrations.per_camera.insert(c, id.clone());
        }
        self.calibrations.active = id;
        self.save_calibrations();
        self.requeue_all();
    }

    pub(crate) fn save_calibrations(&mut self) {
        if let Err(e) = self.calibrations.save(&self.config.config_dir) {
            self.calib_msg = Some(format!("Could not save the calibrations: {e}"));
        }
    }

    /// "Check with the sheet": which saved calibration fits the camera now.
    pub(crate) fn check_ui(&mut self, ui: &mut egui::Ui, choose: &mut Option<Option<String>>) {
        let busy = self.calibration_busy();
        ui.horizontal_wrapped(|ui| {
            let label = if busy && self.calib_checking {
                "◌ Checking…"
            } else {
                "Check with the sheet"
            };
            if ui
                .add_enabled(!busy && self.camera.is_some(), egui::Button::new(label))
                .on_hover_text(
                    "Lay the calibration sheet anywhere on the mat and press this: PageLifter \
                     measures it with every saved calibration and tells you which one fits \
                     the camera now. Nothing is changed until you choose.",
                )
                .clicked()
            {
                self.start_calibration_shot(true);
            }
            ui.label(
                RichText::new("Not sure which one fits where the arm is now?")
                    .small()
                    .weak(),
            );
        });
        let warn = ui.visuals().warn_fg_color;
        let Some(r) = &self.calib_check else { return };
        let results = match r {
            Ok(v) => v.clone(),
            Err(e) => {
                ui.label(format!("Sheet not measured: {e}"));
                return;
            }
        };
        let active = self.calibrations.active.clone();
        // The one in use, if it fits; else the best fitting one.
        let best = results
            .iter()
            .find(|r| r.2.matches() && active.as_deref() == Some(r.0.as_str()))
            .or_else(|| {
                results
                    .iter()
                    .filter(|r| r.2.matches())
                    .min_by(|a, b| a.2.rms_mm.total_cmp(&b.2.rms_mm))
            });
        let size = |c: &pagelifter_pages::calib::SheetCheck| {
            format!(
                "sizes {:+.0} % off, positions {:.1} mm off",
                c.scale_error, c.rms_mm
            )
        };
        match best {
            Some((id, name, c)) if active.as_deref() == Some(id.as_str()) => {
                ui.label(format!(
                    "\u{201c}{name}\u{201d} (in use) fits the camera now: sheet within \
                     {:.1} % in size, dots within {:.1} mm.",
                    c.scale_error.abs(),
                    c.rms_mm
                ));
            }
            Some((id, name, c)) => {
                let now = self.calibrations.active().map(|k| k.name.clone());
                ui.label(
                    RichText::new(match &now {
                        Some(n) => format!(
                            "The camera now fits \u{201c}{name}\u{201d}, not \u{201c}{n}\u{201d} \
                         (in use: {}).",
                            results
                                .iter()
                                .find(|r| Some(&r.0) == active.as_ref())
                                .map_or(String::new(), |r| size(&r.2))
                        ),
                        None => format!(
                            "The camera now fits \u{201c}{name}\u{201d} (sheet within {:.1} %, \
                         {:.1} mm) — no calibration is in use.",
                            c.scale_error.abs(),
                            c.rms_mm
                        ),
                    })
                    .color(warn),
                );
                if ui.button(format!("Use \u{201c}{name}\u{201d}")).clicked() {
                    *choose = Some(Some(id.clone()));
                    self.calib_check = None;
                }
            }
            None => {
                let closest = results
                    .iter()
                    .min_by(|a, b| a.2.rms_mm.total_cmp(&b.2.rms_mm));
                ui.label(
                    RichText::new(format!(
                        "No saved calibration fits the camera now{} — the arm is probably at a \
                         new height. Measure a new calibration below.",
                        closest.map_or(String::new(), |(_, n, c)| format!(
                            " (closest: \u{201c}{n}\u{201d}, {})",
                            size(c)
                        ))
                    ))
                    .color(warn),
                );
            }
        }
    }

    /// Camera calibration: the saved ones (one per camera height), which is
    /// in use, and the steps to measure a new one with the printed sheet.
    pub(crate) fn calibration_section(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Camera calibration").strong());
        ui.label(
            "The camera's scale and tilt change whenever the arm is raised or lowered, so \
             keep one calibration per camera height. Pick the one for where the arm is now, \
             or measure a new one below. Each camera has its own: choosing another camera \
             picks the one last used with it. The pages you capture are made with the one picked; \
             pages already taken keep theirs (This page, above, changes it for one).",
        );
        ui.add_space(4.0);
        let mut choose: Option<Option<String>> = None;
        let mut delete: Option<String> = None;
        let mut renamed = false;
        let active = self.calibrations.active.clone();
        if ui
            .radio(
                active.is_none(),
                "None — uncalibrated (≈ 265 ppi, camera assumed straight down)",
            )
            .clicked()
        {
            choose = Some(None);
        }
        let here = self.camera_now();
        let mut others: Vec<(String, String, String)> = Vec::new();
        for k in &mut self.calibrations.list {
            let id = k.created.clone();
            if !k.fits(here.as_deref()) {
                let cam = k
                    .camera_name
                    .clone()
                    .or_else(|| k.camera.clone())
                    .unwrap_or_default();
                others.push((id, k.name.clone(), cam));
                continue;
            }
            ui.horizontal(|ui| {
                if ui
                    .radio(active.as_deref() == Some(id.as_str()), "")
                    .on_hover_text("Use this calibration for the pages you capture from now on")
                    .clicked()
                {
                    choose = Some(Some(id.clone()));
                }
                renamed |= ui
                    .add(egui::TextEdit::singleline(&mut k.name).desired_width(200.0))
                    .on_hover_text("Its name — e.g. where the camera arm is")
                    .changed();
                if self.calib_delete.as_deref() == Some(id.as_str()) {
                    if ui.button("Delete it").clicked() {
                        delete = Some(id.clone());
                    }
                    if ui.button("Keep").clicked() {
                        self.calib_delete = None;
                    }
                } else if ui.button("Delete…").clicked() {
                    self.calib_delete = Some(id.clone());
                }
            });
            let c = &k.calibration;
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.label(
                    RichText::new(format!(
                        "{:.0} ppi · fit {:.2} mm · {} shot{} · {}",
                        c.rectify.ppi,
                        c.rms_px / c.px_per_mm,
                        c.shots,
                        if c.shots == 1 { "" } else { "s" },
                        k.when()
                    ))
                    .small()
                    .weak(),
                );
            });
            if k.camera.is_none() && here.is_some() {
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    ui.label(
                        RichText::new(
                            "Measured before calibrations were kept per camera: offered for \
                             every camera.",
                        )
                        .small()
                        .weak(),
                    );
                });
            }
        }
        if !others.is_empty() {
            egui::CollapsingHeader::new(format!("Measured with other cameras ({})", others.len()))
                .id_salt("calib-other-cameras")
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(
                            "A calibration only fits the camera it was measured with. Choose \
                             that camera (top bar) to use one of these.",
                        )
                        .small()
                        .weak(),
                    );
                    for (id, name, cam) in &others {
                        ui.horizontal(|ui| {
                            ui.label(format!("{name} — {cam}"));
                            if self.calib_delete.as_deref() == Some(id.as_str()) {
                                if ui.button("Delete it").clicked() {
                                    delete = Some(id.clone());
                                }
                                if ui.button("Keep").clicked() {
                                    self.calib_delete = None;
                                }
                            } else if ui.button("Delete…").clicked() {
                                self.calib_delete = Some(id.clone());
                            }
                        });
                    }
                });
        }
        if let Some(k) = self.calibrations.active() {
            let c = &k.calibration;
            ui.label(
                RichText::new(format!(
                    "In use: {} — camera tilt corrected (scale changes {:+.1} % across and \
                     {:+.1} % down the frame), fit {:.2} mm over {} dots.",
                    k.name,
                    c.scale_change_x,
                    c.scale_change_y,
                    c.rms_px / c.px_per_mm,
                    c.points,
                ))
                .small(),
            );
        }
        if !self.calibrations.list.is_empty() {
            self.check_ui(ui, &mut choose);
        }
        if renamed {
            self.save_calibrations();
        }
        if let Some(id) = delete {
            self.calibrations.list.retain(|k| k.created != id);
            self.calib_delete = None;
            if self.calibrations.active.as_deref() == Some(id.as_str()) {
                self.calibrations.active = None;
            }
            // Shots measured with it now use the active one: remake them.
            self.requeue_all();
            self.save_calibrations();
        }
        if let Some(id) = choose {
            self.use_calibration(id);
        }

        ui.add_space(10.0);
        ui.separator();
        ui.label(RichText::new("New calibration").strong());
        ui.label(
            "1. Save the calibration sheet and print it at 100 % (both check bars must \
             measure 100 mm).\n\
             2. Lay it flat on the mat (under glass, or hold its margins down; keep the dots \
             clear) and press Measure sheet.\n\
             3. Move it and measure again — left, middle and right of the frame. The shots \
             are combined.\n\
             4. Name it and press Save as new calibration.",
        );
        let busy = self.calibration_busy();
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Save calibration sheet (PDF)")
                .on_hover_text(
                    "An A4 dot grid to print at 100 % (actual size) and lay flat on the mat. \
                     It is saved next to your projects and opened for printing.",
                )
                .clicked()
            {
                self.calib_sheet = Some(self.save_sheet(
                    "PageLifter calibration sheet A4.pdf",
                    pagelifter_export::calibration_sheet(&pagelifter_core::calib::A4),
                ));
            }
            let n = self.calib_shots.len();
            let label = if busy {
                "◌ Measuring…".to_string()
            } else if n == 0 {
                "Measure sheet".to_string()
            } else {
                format!("Measure sheet again (shot {})", n + 1)
            };
            if ui
                .add_enabled(!busy && self.camera.is_some(), egui::Button::new(label))
                .on_hover_text(
                    "Takes a shot of the sheet (not added to the book) and finds its dots. \
                     Every shot is combined into one calibration until you save it or press \
                     Start over.",
                )
                .clicked()
            {
                self.start_calibration_shot(false);
            }
        });
        sheet_saved_ui(ui, &self.calib_sheet);
        if let Some(m) = &self.calib_msg {
            ui.label(m.as_str());
        }
        if !self.calib_shots.is_empty() {
            match &self.calib_fit {
                Some(Ok(c)) => {
                    let c = c.clone();
                    ui.label(format!(
                        "From {} shot{}: {:.0} ppi, scale changes {:+.1} % across and {:+.1} % \
                         down the frame, fit {:.2} mm (max {:.2} mm).",
                        c.shots,
                        if c.shots == 1 { "" } else { "s" },
                        c.rectify.ppi,
                        c.scale_change_x,
                        c.scale_change_y,
                        c.rms_px / c.px_per_mm,
                        c.max_px / c.px_per_mm,
                    ));
                    if self.calib_name.is_empty() {
                        self.calib_name = self.calibrations.next_name();
                    }
                    ui.horizontal(|ui| {
                        let l = ui.label("Name");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.calib_name).desired_width(180.0),
                        )
                        .labelled_by(l.id)
                        .on_hover_text("e.g. where the camera arm is: Low, High, Arm at 3");
                    });
                    ui.horizontal(|ui| {
                        if ui
                            .button("Save as new calibration")
                            .on_hover_text(
                                "Adds it to the list and uses it for the pages you capture from now on.",
                            )
                            .clicked()
                        {
                            let name = if self.calib_name.trim().is_empty() {
                                self.calibrations.next_name()
                            } else {
                                self.calib_name.trim().to_string()
                            };
                            let k = StoredCalibration {
                                name: name.clone(),
                                created: chrono::Local::now().to_rfc3339(),
                                calibration: c,
                                camera: self.camera_now(),
                                camera_name: self.source.as_ref().map(Source::name),
                            };
                            let id = k.created.clone();
                            self.calibrations.list.push(k);
                            self.calib_shots.clear();
                            self.calib_fit = None;
                            self.calib_name.clear();
                            self.calib_dir = None;
                            self.calib_msg =
                                Some(format!("Saved \u{201c}{name}\u{201d}; it is in use."));
                            if self.calibrations.active.as_deref() == Some(id.as_str()) {
                                self.save_calibrations();
                            } else {
                                self.use_calibration(Some(id));
                            }
                        }
                        if ui.button("Start over").clicked() {
                            self.calib_shots.clear();
                            self.calib_fit = None;
                            self.calib_dir = None;
                            self.calib_msg = None;
                        }
                    });
                }
                Some(Err(e)) => {
                    ui.label(format!("No calibration from these shots: {e}"));
                }
                None => {}
            }
        }

        ui.add_space(10.0);
        ui.separator();
        ui.label(RichText::new("Page-shape sheet").strong());
        ui.label(
            "A millimetre grid of known size, to test how true the flattening is on a \
             curved page. Print it at 100 %, lay it into an open book as one of its pages \
             (trim it to the page size if needed: every centimetre square is labelled) and \
             shoot the spread as usual. On the flattened page the bold lines should come out \
             straight, upright and 10 mm apart.",
        );
        if ui
            .button("Save page-shape sheet (PDF)")
            .on_hover_text(
                "An A4 millimetre grid with bold centimetre lines, each centimetre square \
                 labelled column,row. It is saved next to your projects and opened for printing.",
            )
            .clicked()
        {
            self.shape_sheet = Some(self.save_sheet(
                "PageLifter page-shape sheet A4.pdf",
                pagelifter_export::grid_sheet(&pagelifter_core::calib::GRID_A4),
            ));
        }
        sheet_saved_ui(ui, &self.shape_sheet);
    }

    /// Writes a printable sheet next to the projects and opens it.
    fn save_sheet(&self, name: &str, pdf: Vec<u8>) -> Result<PathBuf, String> {
        let out = self.config.projects_root.join(name);
        let r = std::fs::create_dir_all(&self.config.projects_root)
            .and_then(|_| std::fs::write(&out, pdf))
            .map(|_| out.clone())
            .map_err(|e| e.to_string());
        if r.is_ok() && !self.config.fake_camera {
            open_path(&out);
        }
        r
    }

    /// Which calibration this page is made with — changeable, for it alone
    /// or with the pages after it — and a warning when its size jumped.
    pub(crate) fn page_calibration_ui(&mut self, ui: &mut egui::Ui, c: &Capture) {
        let warn = ui.visuals().warn_fg_color;
        if let Some((h, before)) = self.size_jump(c) {
            ui.label(
                RichText::new(format!(
                    "This page is {:.0} mm tall but the pages before it are {:.0} mm ({:+.0} %). \
                     If the camera arm was moved, this page needs the calibration for the new \
                     height: pick it below, or find it with Check with the sheet further down.",
                    h,
                    before,
                    (h / before - 1.0) * 100.0
                ))
                .color(warn),
            );
        }
        let Some(proj) = &self.project else { return };
        let Some(i) = proj.index_of(c.id) else { return };
        let from_here: Vec<u64> = proj.file.pages[i..].iter().map(|p| p.id).collect();
        let later = from_here.len() - 1;
        let current = self.cal_of(c).map(|k| k.id().to_string());
        let label_of = |k: Option<&StoredCalibration>| match k {
            Some(k) => format!("{} ({:.0} ppi)", k.name, k.calibration.rectify.ppi),
            None => "None — uncalibrated".to_string(),
        };
        let mut pick: Option<Option<String>> = None;
        ui.horizontal_wrapped(|ui| {
            let l = ui.label("Calibration");
            egui::ComboBox::from_id_salt(("page-cal", c.id))
                .selected_text(label_of(self.cal_of(c)))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(current.is_none(), label_of(None))
                        .clicked()
                    {
                        pick = Some(None);
                    }
                    for k in &self.calibrations.list {
                        if ui
                            .selectable_label(current.as_deref() == Some(k.id()), label_of(Some(k)))
                            .clicked()
                        {
                            pick = Some(Some(k.id().to_string()));
                        }
                    }
                })
                .response
                .labelled_by(l.id)
                .on_hover_text(
                    "The camera calibration this page is made with — the one in use when it \
                     was taken. Change it if the arm was at another height.",
                );
            if later > 0 {
                ui.checkbox(
                    &mut self.cal_apply_after,
                    format!(
                        "also the {later} page{} after it",
                        if later == 1 { "" } else { "s" }
                    ),
                )
                .on_hover_text("Change the pages taken after this one too (the arm stayed there)");
            }
        });
        if let Some(new) = pick
            && new != current
        {
            let ids: Vec<u64> = if self.cal_apply_after {
                from_here
            } else {
                vec![c.id]
            };
            let id = new.unwrap_or_else(|| pagelifter_core::UNCALIBRATED.to_string());
            if let Some(p) = self.project.as_mut()
                && let Err(e) = p.set_calibration(&ids, &id)
            {
                self.error = Some(format!("Could not change the calibration: {e:#}"));
            }
            self.requeue_all();
        }
    }
}

/// Where a printable sheet was saved, with Open PDF and Show in folder.
fn sheet_saved_ui(ui: &mut egui::Ui, saved: &Option<Result<PathBuf, String>>) {
    if let Some(Ok(p)) = saved {
        let p = p.clone();
        ui.label(format!(
            "Sheet saved: {}. Print it at 100 %; its 100 mm marks must measure exactly \
                 100 mm.",
            p.display()
        ));
        ui.horizontal(|ui| {
            if ui.button("Open PDF").clicked() {
                open_path(&p);
            }
            if ui.button("Show in folder").clicked()
                && let Some(d) = p.parent()
            {
                open_path(d);
            }
        });
    } else if let Some(Err(e)) = saved {
        ui.label(format!("Could not save the sheet: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cal(id: &str, camera: Option<&str>) -> StoredCalibration {
        StoredCalibration {
            name: id.into(),
            created: id.into(),
            calibration: pagelifter_pages::Calibration {
                table_to_raw: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                rectify: pagelifter_pages::calib::Rectify {
                    m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                    ppi: 300.0,
                },
                px_per_mm: 12.0,
                rms_px: 1.0,
                max_px: 2.0,
                shots: 1,
                points: 100,
                scale_change_x: 0.0,
                scale_change_y: 0.0,
                width: 6528,
                height: 4896,
            },
            camera: camera.map(String::from),
            camera_name: None,
        }
    }

    #[test]
    fn each_camera_keeps_its_own_calibration() {
        let mut s = CalibrationStore {
            active: Some("high".into()),
            list: vec![
                cal("high", Some("scanmax")),
                cal("cam", Some("v4l:Cam:usb-1")),
                cal("old", None),
            ],
            per_camera: Default::default(),
        };
        // Same camera: nothing changes.
        assert!(!s.switch_camera(Some("scanmax"), Some("scanmax")));
        // A webcam never used: the ScanMax's does not fit it.
        assert!(s.switch_camera(Some("scanmax"), Some("v4l:Other:usb-2")));
        assert_eq!(s.active, None);
        // Back to the ScanMax: its own again.
        assert!(s.switch_camera(Some("v4l:Other:usb-2"), Some("scanmax")));
        assert_eq!(s.active.as_deref(), Some("high"));
        // One made before cameras were recorded fits every camera.
        s.active = Some("old".into());
        assert!(!s.switch_camera(Some("scanmax"), Some("v4l:Cam:usb-1")));
        assert_eq!(s.active.as_deref(), Some("old"));
        // A remembered one that was deleted is not picked.
        s.active = Some("cam".into());
        s.switch_camera(Some("v4l:Cam:usb-1"), Some("scanmax"));
        s.list.retain(|k| k.id() != "cam");
        s.switch_camera(Some("scanmax"), Some("v4l:Cam:usb-1"));
        assert_eq!(s.active.as_deref(), Some("old"));
        // The choice per camera survives saving.
        let back: CalibrationStore =
            serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(back.per_camera.get("scanmax"), Some(&Some("old".into())));
        assert!(back.list[0].fits(Some("scanmax")) && !back.list[0].fits(Some("x")));
    }
}
