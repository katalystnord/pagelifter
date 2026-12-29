//! The Settings and Help windows.

use super::*;

impl PageLifterApp {
    /// Voice capture in Settings: on/off and the microphone.
    pub(crate) fn voice_settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Voice").strong());
            ui.add_space(8.0);
            if ui
                .checkbox(&mut self.voice_on, "Say \u{201c}scan\u{201d} to capture")
                .changed()
            {
                self.sync_voice();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Microphone");
            if self.mics.is_empty() && !self.config.fake_camera {
                self.mics = pagelifter_voice::microphones();
            }
            let name = |id: &Option<String>, mics: &[pagelifter_voice::Mic]| match id {
                None => "Automatic (the camera's own)".to_string(),
                Some(id) => mics
                    .iter()
                    .find(|m| &m.id == id)
                    .map_or(id.clone(), |m| m.name.clone()),
            };
            let before = self.voice_mic.clone();
            egui::ComboBox::from_id_salt("voice-mic")
                .selected_text(name(&self.voice_mic, &self.mics))
                .width(260.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.voice_mic, None, name(&None, &self.mics));
                    for m in self.mics.clone() {
                        ui.selectable_value(&mut self.voice_mic, Some(m.id.clone()), m.name);
                    }
                });
            if self.voice_mic != before {
                self.voice = None; // listen again, on the new one
                self.sync_voice();
            }
        });
        let status = match &self.voice_status {
            VoiceStatus::Off => "Off. On, PageLifter listens for the word \u{201c}scan\u{201d} \
                                 and captures, on this computer only; nothing is recorded."
                .to_string(),
            VoiceStatus::Starting => "Starting…".into(),
            VoiceStatus::Listening(m) => format!("Listening on {m}."),
            VoiceStatus::Failed(e) => format!("Microphone not available: {e}"),
        };
        ui.label(RichText::new(status).small().weak());
    }

    /// The settings now, as kept in the config file.
    pub(crate) fn settings_now(&self) -> settings::Settings {
        settings::Settings {
            theme: self.theme,
            profile: self.profile,
            language: self.language,
            read_text: self.read_text,
            gpu: self.gpu,
            paint_out_fingers: self.paint_out_fingers,
            ai_fingers: self.ai_fingers,
            align_text: self.align_text,
            same_size: self.same_size,
            same_size_text: self.same_size_text,
            lossless: self.lossless,
            trigger_mode: self.trigger_mode,
            timer_secs: self.timer_secs,
            focus_manual: self.focus_manual,
            focus_value: self.focus_value,
            camera: self.camera_key.clone(),
            ruler_overlay: self.show_ruler,
            ai_flatten: self.ai_flatten,
            level_lines: self.level_lines,
            skip_blank: self.skip_blank,
            look: self.look,
            output: self.output,
            voice: self.voice_on,
            voice_mic: self.voice_mic.clone(),
            last_project: self.project.as_ref().map(|p| p.dir.clone()),
            projects_folder: self.places.folder.clone(),
            other_projects: self.places.elsewhere.clone(),
        }
    }

    pub(crate) fn save_settings_if_changed(&mut self) {
        let now = self.settings_now();
        if now != self.saved_settings {
            self.settings_error = now
                .save(&self.config.config_dir)
                .err()
                .map(|e| format!("Settings could not be saved: {e}"));
            self.saved_settings = now;
        }
    }

    /// The Help card: the manual, with its sections listed on the left.
    pub(crate) fn help_window(&mut self, ctx: &egui::Context) {
        let t = ctx.animate_bool_with_time(egui::Id::unique("help-card"), self.help_open, 0.12);
        if t == 0.0 {
            self.help_toggled = false;
            return;
        }
        let screen = ctx.content_rect();
        let anchor = if self.help_anchor.is_positive() {
            self.help_anchor
        } else {
            Rect::from_min_size(
                screen.right_top() - Vec2::new(200.0, 0.0),
                Vec2::new(60.0, 28.0),
            )
        };
        let width = 900.0_f32.min(screen.width() - 16.0);
        let top = anchor.bottom() + 6.0 - (1.0 - t) * 12.0;
        let left = (anchor.right() - width).max(screen.left() + 8.0);
        let height = (screen.bottom() - top - 24.0).max(200.0);
        let sections = help::sections();
        let card = egui::Area::new(egui::Id::unique("help-card-area"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(left, top))
            .show(ctx, |ui| {
                ui.set_opacity(t);
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width - 16.0);
                    card_title(ui, "Help — PageLifter manual", &mut self.help_open);
                    ui.label(
                        RichText::new(concat!(
                            "PageLifter ",
                            env!("CARGO_PKG_VERSION"),
                            " · free software under the GNU GPL, version 3 or later · \
                             see About and licence"
                        ))
                        .small()
                        .weak(),
                    );
                    ui.separator();
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(200.0);
                            ui.label(RichText::new("Contents").weak());
                            for (k, (h, _)) in sections.iter().enumerate().skip(1) {
                                if ui.link(h).clicked() {
                                    self.help_jump = Some(k);
                                }
                            }
                        });
                        ui.separator();
                        egui::ScrollArea::vertical()
                            .id_salt("help-text")
                            .max_height(height - 70.0)
                            .min_scrolled_height(height - 70.0)
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(width - 270.0);
                                    for (k, (h, lines)) in sections.iter().enumerate() {
                                        let r = if k == 0 {
                                            ui.heading(h)
                                        } else {
                                            ui.add_space(10.0);
                                            ui.label(RichText::new(h).strong().size(17.0))
                                        };
                                        if self.help_jump == Some(k) {
                                            r.scroll_to_me(Some(Align::TOP));
                                            self.help_jump = None;
                                        }
                                        help::body(ui, lines);
                                    }
                                })
                            });
                    });
                });
            });
        let rect = card.response.rect;
        let (esc, clicked_at) = esc_or_click(ctx);
        let outside =
            clicked_at.is_some_and(|p| !rect.contains(p) && !self.help_anchor.contains(p));
        if self.help_open && !self.help_toggled && (esc || outside) {
            self.help_open = false;
        }
        self.help_toggled = false;
    }

    /// The Settings window (gear button, top right).
    pub(crate) fn settings_window(&mut self, ctx: &egui::Context) {
        let t =
            ctx.animate_bool_with_time(egui::Id::unique("settings-card"), self.settings_open, 0.12);
        if t == 0.0 {
            self.settings_toggled = false;
            return;
        }
        let screen = ctx.content_rect();
        let anchor = if self.settings_anchor.is_positive() {
            self.settings_anchor
        } else {
            Rect::from_min_size(
                screen.right_top() - Vec2::new(110.0, 0.0),
                Vec2::new(100.0, 28.0),
            )
        };
        let width = 470.0_f32.min(screen.width() - 16.0);
        // Folds down from just under the button, right edges aligned.
        let top = anchor.bottom() + 6.0 - (1.0 - t) * 12.0;
        let left = (anchor.right() - width).max(screen.left() + 8.0);
        let card = egui::Area::new(egui::Id::unique("settings-card-area"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(left, top))
            .show(ctx, |ui| {
                ui.set_opacity(t);
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width - 16.0);
                    card_title(ui, "Settings", &mut self.settings_open);
                    ui.separator();
                    let max_h = (screen.bottom() - top - 60.0).max(120.0);
                    egui::ScrollArea::vertical()
                        .max_height(max_h)
                        .min_scrolled_height(max_h)
                        .show(ui, |ui| {
                            self.general_settings(ui);
                            ui.add_space(8.0);
                            ui.separator();
                            self.settings_footer(ui);
                        });
                });
            });
        let rect = card.response.rect;
        let (esc, clicked_at) = esc_or_click(ctx);
        let outside = clicked_at.is_some_and(|p| {
            !rect.contains(p)
                && !self.settings_anchor.contains(p)
                && !self.calibration_button.contains(p)
        });
        if self.settings_open
            && !self.settings_toggled
            && (esc || (outside && !self.calibration_busy()))
        {
            self.settings_open = false;
        }
        self.settings_toggled = false;
    }

    pub(crate) fn general_settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Theme").strong());
            ui.add_space(8.0);
            ui.selectable_value(&mut self.theme, ThemePref::System, "System")
                .on_hover_text("Follow the desktop's light or dark setting");
            ui.selectable_value(&mut self.theme, ThemePref::Light, "Light");
            ui.selectable_value(&mut self.theme, ThemePref::Dark, "Dark");
        });
        ui.add_space(6.0);
        let calibrated = self.calibrations.active().is_some();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Ruler").strong());
            ui.add_space(8.0);
            let mut on = self.show_ruler && calibrated;
            if ui
                .add_enabled(calibrated, egui::Checkbox::new(&mut on, "Ruler overlay"))
                .on_hover_text(
                    "A millimetre grid and rulers on the live view and on captures as shot, \
                     true on the mat through the camera calibration, and the Measure tool",
                )
                .on_disabled_hover_text("Needs a camera calibration: measure one below")
                .changed()
            {
                self.show_ruler = on;
                if !on {
                    self.measure_mode = false;
                }
            }
        });
        ui.label(
            RichText::new(if calibrated {
                "Exact at mat level. A page on top of a book is closer to the camera and \
                 reads larger (a 3 cm book: about 7 % at the low arm position); flattened \
                 pages are corrected for that."
            } else {
                "Needs a camera calibration (below)."
            })
            .small()
            .weak(),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("AI").strong());
            ui.add_space(8.0);
            if ui
                .checkbox(&mut self.gpu, "Use the graphics card")
                .on_hover_text(
                    "Runs the AI models (finger removal, text reading, page turning, AI \
                     flattening) on the graphics card through WebGPU (Vulkan, Direct3D 12 \
                     or Metal), on the CPU otherwise. The pages come out the same. Takes \
                     effect from the next page made.",
                )
                .changed()
            {
                pagelifter_ocr::set_gpu(self.gpu);
            }
        });
        let gpu_note = match (self.gpu, pagelifter_ocr::gpu_failed()) {
            (true, Some(why)) => format!("No graphics card could be used, so the CPU is: {why}"),
            (true, None) => "Measured on a GeForce GTX 1650: finger removal about 1.4× and \
                 text reading up to 1.9× faster."
                .to_string(),
            (false, _) => "The AI models run on the CPU.".to_string(),
        };
        ui.label(RichText::new(gpu_note).small().weak());
        ui.add_space(6.0);
        self.voice_settings(ui);
    }

    /// Where all this is kept.
    pub(crate) fn settings_footer(&mut self, ui: &mut egui::Ui) {
        let dir = self.config.config_dir.clone();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "Settings and calibrations are kept in {} and remembered between runs.",
                    dir.display()
                ))
                .small()
                .weak(),
            );
            if ui.small_button("Open folder").clicked() {
                let _ = std::fs::create_dir_all(&dir);
                open_path(&dir);
            }
        });
        if let Some(e) = &self.settings_error {
            ui.label(RichText::new(e.as_str()).color(ui.visuals().error_fg_color));
        }
    }
}

/// A card's title row with its close button on the right.
fn card_title(ui: &mut egui::Ui, title: &str, open: &mut bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong().size(15.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button(RichText::new("×").size(17.0))
                .on_hover_text("Close (Esc, or click outside)")
                .clicked()
            {
                *open = false;
            }
        });
    });
}

/// Whether Esc was pressed this frame, and where a click began, if one did.
fn esc_or_click(ctx: &egui::Context) -> (bool, Option<egui::Pos2>) {
    ctx.input(|i| {
        (
            i.key_pressed(egui::Key::Escape),
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten(),
        )
    })
}
