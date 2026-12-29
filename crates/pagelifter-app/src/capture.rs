//! The camera, the ways to take a shot (button, voice, auto turn, timer), and the status pill.

use super::*;

/// The camera state when none is found.
pub(crate) const NO_CAMERA: &str = "no camera found";

impl PageLifterApp {
    pub(crate) fn open_camera(&mut self, ctx: &egui::Context) {
        self.camera = None; // drop (and release) the old one first
        self.live = None;
        self.camera_status = CameraStatus::Connecting;
        let initial = if self.focus_manual {
            FocusMode::Manual(self.focus_value)
        } else {
            FocusMode::Auto
        };
        let still = self.config.fake_still.as_ref().and_then(|p| {
            let jpeg = std::fs::read(p).ok()?;
            let (w, h) = image::ImageReader::new(std::io::Cursor::new(&jpeg))
                .with_guessed_format()
                .ok()?
                .into_dimensions()
                .ok()?;
            Some((jpeg, w, h))
        });
        let cam = if let (true, Some((jpeg, w, h))) = (self.config.fake_camera, still) {
            Camera::open_fake_with_still(jpeg, w, h)
        } else if self.config.fake_camera {
            Camera::open_fake()
        } else {
            self.sources = pagelifter_capture::sources();
            let Some(src) = self
                .camera_key
                .as_ref()
                .and_then(|k| self.sources.iter().find(|s| &s.key() == k))
                .or(self.sources.first())
                .cloned()
            else {
                // No camera: photos can still be added (the live area says so).
                self.source = None;
                self.previews = None;
                self.camera_status = CameraStatus::Failed(NO_CAMERA.into());
                return;
            };
            let cam = Camera::open(&src, initial);
            let from = self.source.as_ref().map(Source::key);
            let to = src.key();
            self.source = Some(src);
            // Each camera keeps its own calibration.
            if self.calibrations.switch_camera(from.as_deref(), Some(&to)) {
                self.save_calibrations();
                self.requeue_all();
            }
            cam
        };
        self.previews = Some(decode::spawn_preview_decoder(
            cam.previews().clone(),
            ctx.clone(),
        ));
        self.camera = Some(cam);
    }

    /// How wide a shot from the open camera is, as the camera says (a
    /// webcam's largest size); the synthetic camera stands in for the
    /// ScanMax.
    pub(crate) fn still_width(&self) -> f32 {
        match (self.camera.as_ref().map(|c| &c.kind), &self.camera_status) {
            (Some(CameraKind::Webcam(_)), CameraStatus::Streaming { still, .. }) => still.0 as f32,
            _ => FULL_WIDTH,
        }
    }

    pub(crate) fn streaming(&self) -> bool {
        matches!(self.camera_status, CameraStatus::Streaming { .. })
    }

    /// The one Capture action — every trigger lands here.
    pub fn trigger(&mut self, trigger: Trigger) {
        if self.pending.is_some() || self.moving_project() {
            return; // debounce: one still at a time
        }
        if !self.streaming() {
            self.flash = Some((Flash::Failed("camera not ready".into()), Instant::now()));
            return;
        }
        let insert_after = self.insert_point();
        self.start_capture(trigger, None, insert_after);
    }

    /// New captures go after the selected page, unless it is the last one or
    /// the user chose "Add at end instead" for it.
    pub(crate) fn insert_point(&self) -> Option<u64> {
        self.selected
            .filter(|id| !self.is_last(*id) && self.append_while_viewing != Some(*id))
    }

    /// A word heard by voice capture ("scan" captures).
    pub fn heard(&mut self, word: &str) {
        if self.voice_on && word == pagelifter_voice::KEYWORD {
            self.trigger(Trigger::Voice);
        }
    }

    /// Starts or stops listening to match the setting (and the chosen
    /// microphone).
    pub(crate) fn sync_voice(&mut self) {
        if !self.voice_on {
            self.voice = None;
            self.voice_status = VoiceStatus::Off;
            self.voice_level = 0.0;
            return;
        }
        if self.voice.is_some() {
            return;
        }
        // The synthetic camera has no microphone: listen to silence.
        let source = if self.config.fake_camera {
            pagelifter_voice::Source::Samples {
                samples: Vec::new(),
                rate: 16000,
            }
        } else {
            pagelifter_voice::Source::Microphone(self.voice_mic.clone())
        };
        self.voice = Some(pagelifter_voice::Listener::start(
            source,
            pagelifter_voice::default_dir(),
        ));
        self.voice_status = VoiceStatus::Starting;
    }

    pub fn voice_listening(&self) -> bool {
        matches!(self.voice_status, VoiceStatus::Listening(_))
    }

    /// The Voice toggle and its state (bottom bar).
    pub(crate) fn voice_ui(&mut self, ui: &mut egui::Ui) {
        let pal = Palette::for_dark_mode(ui.ctx().theme() == egui::Theme::Dark);
        let r = ui.selectable_label(self.voice_on, "Voice").on_hover_text(
            "Say \u{201c}scan\u{201d} to capture. Listens on the camera's microphone \
                 (choose another in Settings), on this computer only; nothing is recorded.",
        );
        if r.clicked() {
            self.voice_on = !self.voice_on;
            self.sync_voice();
        }
        if !self.voice_on {
            return;
        }
        match &self.voice_status {
            VoiceStatus::Listening(mic) => {
                // The sound level, so it is clear the microphone hears.
                let (rect, _) = ui.allocate_exact_size(Vec2::new(44.0, 10.0), egui::Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
                p.rect_stroke(
                    rect,
                    3.0,
                    ui.visuals().widgets.noninteractive.bg_stroke,
                    egui::StrokeKind::Inside,
                );
                let mut lvl = rect;
                lvl.set_width(rect.width() * self.voice_level);
                p.rect_filled(lvl, 3.0, pal.ok);
                ui.label("Say \u{201c}scan\u{201d}").on_hover_text(format!(
                    "Listening on {mic}. The bar is the sound it hears."
                ));
            }
            VoiceStatus::Starting => {
                ui.label(RichText::new("Starting…").small().weak());
            }
            VoiceStatus::Failed(m) => {
                ui.label(RichText::new("Microphone not available").color(pal.error))
                    .on_hover_text(m.clone());
            }
            VoiceStatus::Off => {}
        }
    }

    pub(crate) fn reshoot(&mut self, id: u64) {
        if self.pending.is_none() && self.streaming() {
            self.start_capture(Trigger::OnScreenButton, Some(id), None);
        }
    }

    pub(crate) fn start_capture(
        &mut self,
        trigger: Trigger,
        replace: Option<u64>,
        insert_after: Option<u64>,
    ) {
        self.auto_turn.captured();
        if let Some(cam) = &self.camera {
            cam.send(Command::TriggerStill);
            self.pending = Some(Pending {
                for_calibration: false,
                mat: None,
                trigger,
                replace,
                insert_after,
                since: Instant::now(),
            });
        }
    }

    pub(crate) fn is_last(&self, id: u64) -> bool {
        self.project
            .as_ref()
            .and_then(|p| p.file.pages.last())
            .is_some_and(|c| c.id == id)
    }

    pub(crate) fn ensure_project(&mut self) -> anyhow::Result<&mut Project> {
        if self.project.is_none() {
            let mut p = Project::create(&self.projects_folder(), &self.title, self.profile)?;
            if self.new_split != Split::Auto {
                p.file.split = self.new_split;
                p.save()?;
            }
            self.project = Some(p);
        }
        Ok(self.project.as_mut().unwrap())
    }

    pub(crate) fn on_still(&mut self, still: pagelifter_capture::Still) {
        let Some(p) = self.pending.take() else { return };
        if p.for_calibration {
            self.measure_sheet(still);
            return;
        }
        if let Some(step) = p.mat {
            self.mat_shot(step, still);
            return;
        }
        let camera = match self.camera.as_ref().map(|c| c.kind.clone()) {
            Some(CameraKind::Fake) => "synthetic".to_string(),
            Some(CameraKind::Webcam(name)) => format!("{name} (video frame)"),
            _ => "Document camera (UVC still)".to_string(),
        };
        let shot = NewShot {
            jpeg: &still.frame.jpeg,
            width: still.frame.width,
            height: still.frame.height,
            trigger: p.trigger,
            latency_ms: still.latency.as_millis() as u32,
            focus_auto: still.focus.auto,
            focus_position: still.focus.position,
            camera,
            calibration: Some(
                self.calibrations
                    .active()
                    .map_or(pagelifter_core::UNCALIBRATED.to_string(), |k| {
                        k.id().to_string()
                    }),
            ),
        };
        let result = self.ensure_project().and_then(|proj| match p.replace {
            Some(id) => proj.replace(id, &shot),
            None => proj.add(&shot, p.insert_after),
        });
        match result {
            Ok(c) => {
                self.queue_processing(&c);
                let _ = self.still_jobs.send(StillJob {
                    id: c.id,
                    jpeg: still.frame.jpeg.clone(),
                });
                let page_no = self
                    .project
                    .as_ref()
                    .and_then(|pr| pr.index_of(c.id))
                    .map_or(0, |i| i + 1);
                self.flash = Some((
                    Flash::Captured {
                        page_no,
                        latency: still.latency,
                        replaced: p.replace.is_some(),
                    },
                    Instant::now(),
                ));
                if p.insert_after.is_some() {
                    self.selected = Some(c.id); // keep inserting after the new page
                } else if self.follow_newest {
                    self.selected = None;
                }
            }
            Err(e) => self.error = Some(format!("could not save capture: {e:#}")),
        }
    }

    pub(crate) fn status_text(&self, pal: &Palette) -> (Color32, String) {
        if let Some(p) = &self.pending {
            let what = if p.replace.is_some() {
                "Reshooting"
            } else {
                "Capturing"
            };
            return (
                pal.busy,
                format!(
                    "{what}… hold still ({:.1} s)",
                    p.since.elapsed().as_secs_f32()
                ),
            );
        }
        if let Some((f, t)) = &self.flash
            && t.elapsed() < Duration::from_secs(3)
        {
            return match f {
                Flash::Captured {
                    page_no,
                    latency,
                    replaced,
                } => (
                    pal.ok,
                    format!(
                        "{} page {page_no} ({:.2} s)",
                        if *replaced { "Reshot" } else { "Captured" },
                        latency.as_secs_f32()
                    ),
                ),
                Flash::Failed(m) => (pal.error, format!("Capture failed: {m}")),
                Flash::Removed(k) => (
                    pal.accent,
                    format!(
                        "Removed {k} page{} — “Undo remove” is at the top",
                        if *k == 1 { "" } else { "s" }
                    ),
                ),
                Flash::Moved(k, to) => (
                    pal.accent,
                    if *k == 1 {
                        format!("Moved the page to page {to}")
                    } else {
                        format!("Moved {k} pages to pages {to}–{}", to + k - 1)
                    },
                ),
            };
        }
        if let Some(e) = &self.error {
            return (pal.error, e.clone());
        }
        if matches!(&self.camera_status, CameraStatus::Failed(m) if m == NO_CAMERA) {
            return (pal.busy, "No camera: add photos, or connect one".into());
        }
        if !self.streaming() {
            return (pal.error, "Camera not ready".into());
        }
        if self.trigger_mode == TriggerMode::AutoPageTurn {
            return match self.auto_turn.phase(Instant::now()) {
                autoturn::Phase::Waiting => (
                    pal.accent,
                    "Auto page turn: turn the page — it is captured when it lies still".into(),
                ),
                autoturn::Phase::Turning => (pal.busy, "Auto page turn: page moving…".into()),
                autoturn::Phase::Settling(f) => (
                    pal.busy,
                    format!("Auto page turn: hold still… {:.0} %", f * 100.0),
                ),
            };
        }
        if self.trigger_mode == TriggerMode::Timer && self.timer_running {
            let left = self.timer_next.map_or(0.0, |t| {
                t.saturating_duration_since(Instant::now()).as_secs_f32()
            });
            return (
                pal.accent,
                format!("Timer: next capture in {left:.1} s — turn the page"),
            );
        }
        (
            pal.ok,
            if self.voice_on {
                "Ready — press Capture, Space or the scan button, or say \u{201c}scan\u{201d}"
                    .into()
            } else {
                "Ready — press Capture, Space or the scan button".into()
            },
        )
    }
}
