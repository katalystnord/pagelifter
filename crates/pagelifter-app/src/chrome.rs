//! The window: top bar, bottom bar, window buttons and edges, fonts.

use super::*;

/// The window's own buttons at the right of the header bar, GNOME style
/// (round, drawn: the UI font has no ✕): close, maximise / restore,
/// minimise — laid out right to left.
pub(crate) fn window_buttons(ui: &mut egui::Ui, pal: &Palette) {
    let ctx = ui.ctx().clone();
    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    #[derive(Clone, Copy)]
    enum B {
        Close,
        Max,
        Min,
    }
    for b in [B::Close, B::Max, B::Min] {
        let (label, cmd) = match b {
            B::Close => ("Close", egui::ViewportCommand::Close),
            B::Max if max => ("Restore", egui::ViewportCommand::Maximized(false)),
            B::Max => ("Maximise", egui::ViewportCommand::Maximized(true)),
            B::Min => ("Minimise", egui::ViewportCommand::Minimized(true)),
        };
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let v = ui.visuals();
        let bg = if resp.is_pointer_button_down_on() {
            v.widgets.active.weak_bg_fill
        } else if resp.hovered() {
            v.widgets.hovered.weak_bg_fill
        } else {
            v.widgets.inactive.weak_bg_fill
        };
        let p = ui.painter();
        let c = rect.center();
        p.circle_filled(c, 11.0, bg);
        let stroke = Stroke::new(1.4, v.text_color());
        let r = 4.0;
        match b {
            B::Close => {
                p.line_segment([c + Vec2::new(-r, -r), c + Vec2::new(r, r)], stroke);
                p.line_segment([c + Vec2::new(-r, r), c + Vec2::new(r, -r)], stroke);
            }
            B::Max if max => {
                let back = Rect::from_center_size(c + Vec2::new(1.5, -1.5), Vec2::splat(6.5));
                let front = Rect::from_center_size(c + Vec2::new(-1.5, 1.5), Vec2::splat(6.5));
                p.rect_stroke(back, 1.0, stroke, egui::StrokeKind::Middle);
                p.rect_filled(front, 1.0, bg);
                p.rect_stroke(front, 1.0, stroke, egui::StrokeKind::Middle);
            }
            B::Max => {
                p.rect_stroke(
                    Rect::from_center_size(c, Vec2::splat(8.0)),
                    1.0,
                    stroke,
                    egui::StrokeKind::Middle,
                );
            }
            B::Min => {
                p.line_segment([c + Vec2::new(-r, 3.0), c + Vec2::new(r, 3.0)], stroke);
            }
        }
        let _ = pal;
        if resp.on_hover_text(label).clicked() {
            ctx.send_viewport_cmd(cmd);
        }
    }
}

/// Without the system's frame, the window is resized from its own edges
/// (not when maximised): a few pixels along each side and corner.
pub(crate) fn resize_edges(ctx: &egui::Context) {
    use egui::viewport::ResizeDirection as D;
    let (max, full) = ctx.input(|i| {
        (
            i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false),
            i.content_rect(),
        )
    });
    if max {
        return;
    }
    let e = 5.0;
    let c = 14.0;
    let (l, r, t, b) = (full.left(), full.right(), full.top(), full.bottom());
    let x = |a: f32, b: f32| egui::Rangef::new(a, b);
    let edges = [
        (
            D::NorthWest,
            Rect::from_x_y_ranges(x(l, l + c), x(t, t + c)),
            egui::CursorIcon::ResizeNorthWest,
        ),
        (
            D::NorthEast,
            Rect::from_x_y_ranges(x(r - c, r), x(t, t + c)),
            egui::CursorIcon::ResizeNorthEast,
        ),
        (
            D::SouthWest,
            Rect::from_x_y_ranges(x(l, l + c), x(b - c, b)),
            egui::CursorIcon::ResizeSouthWest,
        ),
        (
            D::SouthEast,
            Rect::from_x_y_ranges(x(r - c, r), x(b - c, b)),
            egui::CursorIcon::ResizeSouthEast,
        ),
        (
            D::North,
            Rect::from_x_y_ranges(x(l, r), x(t, t + e)),
            egui::CursorIcon::ResizeNorth,
        ),
        (
            D::South,
            Rect::from_x_y_ranges(x(l, r), x(b - e, b)),
            egui::CursorIcon::ResizeSouth,
        ),
        (
            D::West,
            Rect::from_x_y_ranges(x(l, l + e), x(t, b)),
            egui::CursorIcon::ResizeWest,
        ),
        (
            D::East,
            Rect::from_x_y_ranges(x(r - e, r), x(t, b)),
            egui::CursorIcon::ResizeEast,
        ),
    ];
    egui::Area::new(egui::Id::unique("resize-edges"))
        .order(egui::Order::Foreground)
        .fixed_pos(full.min)
        .interactable(true)
        .show(ctx, |ui| {
            for (i, (dir, rect, cursor)) in edges.into_iter().enumerate() {
                let resp = ui.interact(rect, egui::Id::unique("resize").with(i), Sense::drag());
                if resp.hovered() || resp.dragged() {
                    ctx.set_cursor_icon(cursor);
                }
                if resp.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
                }
            }
        });
}

/// A gear icon (8 teeth) centred on `c`, outer radius `r`.
pub(crate) fn gear(p: &egui::Painter, c: egui::Pos2, r: f32, color: Color32) {
    let n = 8;
    let pts: Vec<egui::Pos2> = (0..n * 4)
        .map(|i| {
            let a = i as f32 / (n * 4) as f32 * std::f32::consts::TAU;
            let rr = if (i / 2) % 2 == 0 { r } else { r * 0.72 };
            c + Vec2::angled(a) * rr
        })
        .collect();
    p.add(egui::Shape::closed_line(pts, (1.4, color)));
    p.circle_stroke(c, r * 0.32, (1.4, color));
}

/// The proportional UI font (Ubuntu) lacks the symbols we use (● ◉ ◌ → ↻);
/// Hack, also bundled with egui, has them — use it as the fallback.
pub(crate) fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if fonts.font_data.contains_key("Hack") {
        let prop = fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default();
        if !prop.iter().any(|f| f == "Hack") {
            prop.push("Hack".into());
        }
    }
    ctx.set_fonts(fonts);
}

impl PageLifterApp {
    pub(crate) fn top_bar(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        // The left part wraps within what the right part (Help, Settings,
        // window buttons; measured last frame) leaves free.
        let right_w = self.header_right_w;
        ui.horizontal(|ui| {
            let left_w = (ui.available_width() - right_w - 12.0).max(200.0);
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, 0.0),
                Layout::left_to_right(Align::Center).with_main_wrap(true),
                |ui| {
                    ui.label(RichText::new("PageLifter").strong().size(16.0));
                    ui.separator();
                    ui.label("Project");
                    if self.project.is_none() {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.title)
                                .hint_text("Project title")
                                .background_color(pal.field_bg)
                                .desired_width(180.0),
                        )
                        .on_hover_text("The project folder is created at the first capture");
                    } else {
                        let p = self.project.as_ref().unwrap();
                        ui.label(RichText::new(&p.file.title).strong())
                            .on_hover_text(p.dir.display().to_string());
                        if ui
                            .button("New project")
                            .on_hover_text("Start a new, empty project")
                            .clicked()
                        {
                            self.close_project();
                        }
                    }
                    ui.separator();
                    self.open_menu(ui);
                    self.add_photos_button(ui);
                    ui.separator();

                    // Camera: which one (a menu of every camera found) and its state.
                    // The synthetic camera given a real document-camera photo
                    // (the site's screenshots) shows as that camera would.
                    let fake = matches!(self.camera.as_ref().map(|c| &c.kind), Some(CameraKind::Fake))
                        && self.config.fake_still.is_none();
                    let name = match (self.camera.as_ref().map(|c| &c.kind), &self.source) {
                        _ if fake => "Synthetic camera (test)".to_string(),
                        (Some(CameraKind::Fake), _) => "Document camera".to_string(),
                        (_, Some(Source::ScanMax)) => "Document camera".to_string(),
                        (_, Some(src)) => src.name(),
                        _ => "Camera".to_string(),
                    };
                    let (dot, state) = match &self.camera_status {
                        CameraStatus::Streaming { fps, .. } => {
                            let c = if fake {
                                pal.busy
                            } else {
                                pal.ok
                            };
                            (c, format!("live {fps:.0} fps"))
                        }
                        CameraStatus::Connecting => (pal.busy, "connecting…".into()),
                        CameraStatus::Stopped => (pal.error, "stopped".into()),
                        // Not an error: photos can be added instead.
                        CameraStatus::Failed(m) if m == crate::capture::NO_CAMERA => {
                            (ui.visuals().weak_text_color(), m.clone())
                        }
                        CameraStatus::Failed(m) => (pal.error, m.clone()),
                    };
                    ui.label(RichText::new("●").color(dot));
                    let mut pick: Option<Source> = None;
                    let mut look_again = false;
                    ui.menu_button(format!("{name} · {state}"), |ui| {
                        ui.label(RichText::new("Camera").strong());
                        if self.config.fake_camera {
                            ui.label("The synthetic test camera (started with --fake-camera).");
                        } else if self.sources.is_empty() {
                            ui.label(
                                "No camera found. Plug one in and look again, or use Add \
                                 photos… for photos taken with a phone or any camera.",
                            );
                        }
                        for src in &self.sources {
                            let on = self.source.as_ref() == Some(src);
                            if ui
                                .radio(on, format!("{} — {}", src.name(), src.size()))
                                .on_hover_text(match src {
                                    Source::ScanMax => {
                                        "Driven directly: autofocus, and full-size stills \
                                         without stopping the live view."
                                    }
                                    Source::Webcam(_) => {
                                        "A webcam or document camera, at its largest size. A \
                                         shot is one frame of its live view. Point it straight \
                                         down at the mat and calibrate it (Calibration on the \
                                         rail) for true page sizes."
                                    }
                                })
                                .clicked()
                                && !on
                            {
                                pick = Some(src.clone());
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui
                            .button("Look for cameras again")
                            .on_hover_text("For a camera plugged in after PageLifter started")
                            .clicked()
                        {
                            look_again = true;
                        }
                    })
                    .response
                    .on_hover_text("The camera in use. Click to choose another.");
                    if let Some(src) = pick {
                        self.camera_key = Some(src.key());
                        let ctx = ui.ctx().clone();
                        self.open_camera(&ctx);
                    } else if look_again && !self.config.fake_camera {
                        self.sources = pagelifter_capture::sources();
                    }
                    if !self.streaming() && ui.button("Retry").clicked() {
                        let ctx = ui.ctx().clone();
                        self.open_camera(&ctx);
                    }
                    ui.separator();

                    // Focus: what this camera can do, shown whenever one is
                    // open (none: nothing to focus).
                    if self.camera.is_some() {
                        let caps = self.focus_caps;
                        ui.label("Focus");
                        if !caps.auto && caps.manual.is_none() {
                            ui.label("fixed").on_hover_text(
                                "This camera has no focus control: it is fixed-focus, or focuses \
                                 by itself without saying so.",
                            );
                        } else {
                            let mut manual = self.focus_manual && caps.manual.is_some();
                            if caps.auto {
                                ui.selectable_value(&mut manual, false, "Auto")
                                    .on_hover_text("Continuous autofocus on the live view");
                            }
                            if let Some((lo, hi)) = caps.manual {
                                ui.selectable_value(&mut manual, true, "Manual")
                                    .on_hover_text(format!("Fixed lens position ({lo}–{hi})"));
                            }
                            if manual != (self.focus_manual && caps.manual.is_some()) {
                                self.focus_manual = manual;
                                self.send_focus();
                            }
                            if let (true, Some((lo, hi))) = (manual, caps.manual) {
                                let r = ui.add(
                                    egui::Slider::new(&mut self.focus_value, lo..=hi).show_value(true),
                                );
                                if r.changed() {
                                    self.send_focus();
                                }
                            } else {
                                let pos = self
                                    .focus
                                    .position
                                    .map_or("—".to_string(), |p| p.to_string());
                                ui.label(format!("AF at {pos}")).on_hover_text(
                                    "Lens position chosen by autofocus, as the camera reports it",
                                );
                            }
                        }
                        let frac = (self.sharpness / self.sharpness_peak).clamp(0.0, 1.0);
                        ui.label("Sharpness");
                        ui.add(
                    egui::ProgressBar::new(frac)
                        .desired_width(80.0)
                        .text(format!("{:.0} %", frac * 100.0)),
                )
                .on_hover_text(format!(
                    "Sharpness of the centre of the live view, as a share of the best seen recently \
                         (Laplacian variance {:.0}). Watch it peak while adjusting manual focus.",
                    self.sharpness
                ));
                        ui.separator();
                        ui.label("Exposure: auto");
                        ui.separator();
                    }

                    // Scan button state.
                    match &self.button_status {
                        Some(ButtonEvent::Ready) => {
                            ui.label(RichText::new("●").color(pal.ok));
                            ui.label("Scan button");
                        }
                        Some(ButtonEvent::Unavailable(m)) => {
                            ui.label(RichText::new("●").color(pal.busy));
                            ui.label("Scan button: Space only")
                                .on_hover_text(m.as_str());
                        }
                        _ => {}
                    }
                },
            );
            let right = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                window_buttons(ui, pal);
                ui.separator();
                // The UI font has no ⚙: draw the gear in the button's gap.
                let r = ui
                    .add(egui::Button::selectable(
                        self.settings_open,
                        "      Settings",
                    ))
                    .on_hover_text("Settings: theme, ruler, AI and the graphics card, voice");
                gear(
                    ui.painter(),
                    egui::pos2(r.rect.left() + 13.0, r.rect.center().y),
                    6.5,
                    ui.style()
                        .interact_selectable(&r, self.settings_open)
                        .text_color(),
                );
                self.settings_anchor = r.rect;
                if r.clicked() {
                    self.settings_open = !self.settings_open;
                    self.settings_toggled = true;
                    self.help_open = false;
                }
                let h = ui
                    .add(egui::Button::selectable(self.help_open, "Help"))
                    .on_hover_text("The manual: how PageLifter works and every control");
                self.help_anchor = h.rect;
                if h.clicked() {
                    self.help_open = !self.help_open;
                    self.help_toggled = true;
                    self.settings_open = false;
                }
                ui.min_rect().width()
            });
            self.header_right_w = right.inner;
        });
    }

    pub(crate) fn send_focus(&self) {
        if let Some(c) = &self.camera {
            c.send(Command::SetFocus(if self.focus_manual {
                FocusMode::Manual(self.focus_value)
            } else {
                FocusMode::Auto
            }));
        }
    }

    pub(crate) fn bottom_bar(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let busy = self.pending.is_some();
            let label = if busy { "◌  Capturing…" } else { "◉  Capture" };
            let mut job = egui::text::LayoutJob::default();
            let strong = ui.visuals().strong_text_color();
            let weak = ui.visuals().weak_text_color();
            job.append(label, 0.0, egui::TextFormat::simple(egui::FontId::proportional(18.0), strong));
            let hint = if self.voice_on {
                "    Space · scan button · \u{201c}scan\u{201d}"
            } else {
                "    Space · scan button"
            };
            job.append(hint, 0.0, egui::TextFormat::simple(egui::FontId::proportional(13.0), weak));
            job.wrap.max_rows = 1;
            let btn = egui::Button::new(job)
                .min_size(Vec2::new(330.0, 44.0));
            let r = ui.add_enabled(self.streaming() && !busy, btn);
            if r.clicked() {
                self.trigger(Trigger::OnScreenButton);
            }
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("Trigger").small());
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.trigger_mode, TriggerMode::Manual, "Manual")
                        .on_hover_text("Capture on the button, Space or the scan button");
                    ui.selectable_value(&mut self.trigger_mode, TriggerMode::Timer, "Timer")
                        .on_hover_text("Capture every few seconds");
                    let before = self.trigger_mode;
                    ui.selectable_value(&mut self.trigger_mode, TriggerMode::AutoPageTurn, "Auto page turn")
                        .on_hover_text(
                            "Capture by itself: turn the page, and once the new page lies \
                             still for a moment it is captured. A hand that comes and goes \
                             without turning a page captures nothing.",
                        );
                    if self.trigger_mode != before {
                        self.auto_turn.captured();
                    }
                    ui.separator();
                    self.voice_ui(ui);
                    if self.trigger_mode != TriggerMode::Timer {
                        self.timer_running = false;
                    }
                    if self.trigger_mode == TriggerMode::Timer {
                        ui.add(egui::DragValue::new(&mut self.timer_secs).range(1.0..=30.0).speed(0.1).suffix(" s"));
                        let txt = if self.timer_running { "Stop timer" } else { "Start timer" };
                        if ui.button(txt).clicked() {
                            self.timer_running = !self.timer_running;
                            self.timer_next = None;
                        }
                    }
                });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let n = self.page_count();
                let read = self.pages_finished();
                let exporting = self.export.is_some();
                let ready = n > 0 && read == n && !exporting;
                let label = if exporting { "◌  Exporting…" } else { "Export PDF" };
                let r = ui
                    .add_enabled(ready, egui::Button::new(label).min_size(Vec2::new(120.0, 32.0)))
                    .on_hover_text("One searchable PDF of all pages, in order: each page image as captured, with the recognised text laid invisibly over it (search, select, copy). Saved in the project's output folder.")
                    .on_disabled_hover_text(if n == 0 {
                        "Capture pages first.".to_string()
                    } else if exporting {
                        "Writing the PDF…".to_string()
                    } else {
                        format!("Waiting for text recognition: {read} of {n} pages read.")
                    });
                if r.clicked() {
                    let ctx = ui.ctx().clone();
                    self.start_export(&ctx, false);
                }
                let r = ui
                    .add_enabled(ready, egui::Button::new("Export images").min_size(Vec2::new(110.0, 32.0)))
                    .on_hover_text(
                        "Every page as its own image, in book order (0001.jpg, …), with its \
                         real resolution, into the project's output folder — to finish the pages \
                         in another program such as ScanTailor. Choose what the pages are with \
                         Output, in the panel on the right: As shot lets the other program do everything; \
                         Lossless copies there makes them PNG, without JPEG loss.",
                    )
                    .on_disabled_hover_text(if n == 0 {
                        "Capture pages first.".to_string()
                    } else if exporting {
                        "Exporting…".to_string()
                    } else {
                        format!("Waiting for the pages: {read} of {n} done.")
                    });
                if r.clicked() {
                    let ctx = ui.ctx().clone();
                    self.start_export(&ctx, true);
                }
                if n > 0 && read < n {
                    ui.label(RichText::new(format!("Reading text {read}/{n}…")).color(pal.busy));
                }
                let reshoots = self.project.as_ref().map_or(0, |p| p.reshoot_count());
                let s = |k: usize| if k == 1 { "" } else { "s" };
                ui.label(format!("{n} page{} · {reshoots} reshoot{}", s(n), s(reshoots)));
                self.pages_to_check_ui(ui);
                ui.separator();
                let cal = match self.calibrations.active() {
                    Some(k) => format!(
                        "Calibration: {} ({:.0} ppi)",
                        k.name, k.calibration.rectify.ppi
                    ),
                    None => "Calibration: none".into(),
                };
                let jump = self.latest_size_jump();
                let cal = match jump {
                    Some(_) => RichText::new(format!("{cal} — page size changed, check")).color(ui.visuals().warn_fg_color),
                    None => RichText::new(cal),
                };
                let r = ui
                    .button(cal)
                    .on_hover_text(
                        "The camera calibration in use — pick another for this camera height, \
                         or measure a new one (Calibration, on the left of the page area).",
                    );
                self.calibration_button = r.rect;
                if r.clicked() {
                    self.rail = Some(RailCard::Calibration);
                }
            });
        });
        let mut dismiss = false;
        if let Some(r) = &self.export_result {
            ui.horizontal(|ui| match r {
                Ok(path) if path.is_dir() => {
                    ui.label(RichText::new("●").color(pal.ok));
                    ui.label(format!("Images saved in {}", path.display()));
                    if ui.button("Open folder").clicked() {
                        open_path(path);
                    }
                    dismiss = ui.button("Dismiss").clicked();
                }
                Ok(path) => {
                    ui.label(RichText::new("●").color(pal.ok));
                    ui.label(format!("PDF saved: {}", path.display()));
                    if ui.button("Open PDF").clicked() {
                        open_path(path);
                    }
                    if ui.button("Show in folder").clicked()
                        && let Some(d) = path.parent()
                    {
                        open_path(d);
                    }
                    dismiss = ui.button("Dismiss").clicked();
                }
                Err(e) => {
                    ui.label(RichText::new("●").color(pal.error));
                    ui.label(format!("Export failed: {e}"));
                    dismiss = ui.button("Dismiss").clicked();
                }
            });
        }
        if dismiss {
            self.export_result = None;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.checkbox(&mut self.follow_newest, "Follow newest")
                    .on_hover_text("Show each new capture as it arrives. Selecting an older page turns this off.");
                if self.follow_newest && self.selected.is_some() {
                    self.selected = None;
                }
                self.made_progress(ui, pal);
            });
            ui.separator();
            let pages: Vec<Capture> = self.project.as_ref().map(|p| p.file.pages.clone()).unwrap_or_default();
            if pages.is_empty() {
                let hint = if self.streaming() {
                    "No pages yet — press Capture, Space or the scan button, or add photos."
                } else {
                    "No pages yet — add photos (top bar), or connect a camera."
                };
                ui.label(RichText::new(hint).weak());
                ui.add_space(96.0);
                return;
            }
            egui::ScrollArea::horizontal().stick_to_right(self.follow_newest).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let current = self.selected.or_else(|| pages.last().map(|c| c.id));
                    for (i, c) in pages.iter().enumerate() {
                        ui.vertical(|ui| {
                            let size = Vec2::new(128.0, 96.0);
                            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                            match self.pages_tex.get(&c.id) {
                                Some(t) => {
                                    let r = fit_rect(rect, t.thumb.resolution_vec2());
                                    ui.painter().image(t.thumb.id(), r, uv_full(), Color32::WHITE);
                                }
                                None => {
                                    ui.painter().rect_filled(rect, CornerRadius::same(2), pal.surround);
                                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "…", egui::FontId::proportional(18.0), pal.grid_label);
                                }
                            }
                            if current == Some(c.id) {
                                ui.painter().rect_stroke(rect.expand(2.0), CornerRadius::same(3), Stroke::new(2.5, pal.selection), egui::StrokeKind::Outside);
                            }
                            self.made_dot(ui.painter(), rect, c, pal);
                            let no = i + 1;
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Shot {no}")));
                            let resp = resp.on_hover_text("Click: open · Right-click: reshoot, pages in the shot, remove…");
                            resp.context_menu(|ui| self.shot_menu(ui, c, &[]));
                            if resp.clicked() {
                                if self.is_last(c.id) && self.selected.is_none() {
                                    // already showing it
                                } else {
                                    self.open_page(c.id);
                                }
                            }
                            ui.label(self.made_tag(c, i + 1, pal));
                        });
                    }
                    // The camera now, after the shots: where the next one
                    // lands. Outlined and labelled so it is never taken for
                    // a shot.
                    if let Some(live) = self.live.clone() {
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            let size = Vec2::new(128.0, 96.0);
                            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                            ui.painter().rect_filled(rect, CornerRadius::same(2), pal.surround);
                            let r = fit_rect(rect, live.resolution_vec2());
                            ui.painter().image(live.id(), r, uv_full(), Color32::WHITE);
                            let live_mode = self.mode == CentreMode::Live;
                            ui.painter().rect_stroke(
                                rect.expand(2.0),
                                CornerRadius::same(3),
                                Stroke::new(if live_mode { 3.0 } else { 2.0 }, pal.ok),
                                egui::StrokeKind::Outside,
                            );
                            let tag = rect.left_top() + Vec2::new(4.0, 4.0);
                            let galley = ui.painter().layout_no_wrap(
                                "● LIVE".into(),
                                egui::FontId::proportional(11.0),
                                Color32::WHITE,
                            );
                            ui.painter().rect_filled(
                                Rect::from_min_size(tag, galley.size() + Vec2::new(8.0, 2.0)),
                                CornerRadius::same(3),
                                Color32::from_rgb(0, 120, 60),
                            );
                            ui.painter().galley(tag + Vec2::new(4.0, 1.0), galley, Color32::WHITE);
                            let next = match self.insert_point().and_then(|id| self.project.as_ref()?.index_of(id)) {
                                Some(k) => format!("Live · next goes after {}", k + 1),
                                None => "Live · the next shot".to_string(),
                            };
                            ui.label(RichText::new(next).small().color(pal.ok));
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Button, true, "Live camera")
                            });
                            if resp
                                .on_hover_text("The camera now, not a shot: click for the live view, full size")
                                .clicked()
                            {
                                self.back_to_live();
                            }
                        });
                    }
                });
            });
        });
    }

    /// The book-wide list of pages to check, each entry a link to its page.
    pub(crate) fn pages_to_check_ui(&mut self, ui: &mut egui::Ui) {
        let n = self.to_check.len();
        if n == 0 {
            return;
        }
        let warn = ui.visuals().warn_fg_color;
        let mut open = None;
        ui.menu_button(
            RichText::new(format!("Pages to check: {n}")).color(warn),
            |ui| {
                ui.set_min_width(460.0);
                ui.label(
                    RichText::new(
                        "Found while reading the pages. Click one to see the page; \
                     reshoot or delete pages until this list is empty.",
                    )
                    .weak(),
                );
                egui::ScrollArea::vertical()
                    .max_height(400.0)
                    .show(ui, |ui| {
                        for (at, why) in &self.to_check {
                            if ui.button(why).clicked() {
                                open = Some(at.capture);
                                ui.close();
                            }
                        }
                    });
            },
        )
        .response
        .on_hover_text(
            "Pages that may need a reshoot: a missing or repeated page number, \
             glare, or blurred text.",
        );
        if let Some(id) = open {
            self.open_page(id);
        }
    }
}
