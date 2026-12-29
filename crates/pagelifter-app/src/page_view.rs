//! Page view: the page in view, moving between pages, zoom, and the mode bar.

use super::*;

/// The live picture's width in the corner of Page view.
pub(crate) const INSET_W: f32 = 260.0;

/// Zoom and pan of the centre view. Shared by live and captured pages (same
/// framing), so a region can be compared between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// 1.0 = whole image fits the view.
    pub zoom: f32,
    /// Image point (0..1 in both axes) shown at the centre of the view.
    pub center: Pos2,
}

impl Default for View {
    fn default() -> Self {
        View {
            zoom: 1.0,
            center: Pos2::new(0.5, 0.5),
        }
    }
}

impl View {
    /// Where the image lands on screen for this view.
    pub(crate) fn image_rect(&self, area: Rect, img_size: Vec2) -> Rect {
        let size = fit_rect(area, img_size).size() * self.zoom;
        let min = area.center() - Vec2::new(self.center.x * size.x, self.center.y * size.y);
        Rect::from_min_size(min, size)
    }

    /// Zoom by `factor`, keeping the image point under `anchor` still.
    pub(crate) fn zoom_about(
        &mut self,
        area: Rect,
        img_size: Vec2,
        anchor: Pos2,
        factor: f32,
        max: f32,
    ) {
        let r = self.image_rect(area, img_size);
        let u = (anchor - r.min) / r.size();
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, max.max(1.0));
        let size = fit_rect(area, img_size).size() * self.zoom;
        let min = anchor - u * size;
        self.center = ((area.center() - min) / size).to_pos2();
        self.clamp(area, img_size);
    }

    pub(crate) fn pan(&mut self, area: Rect, img_size: Vec2, delta: Vec2) {
        let size = self.image_rect(area, img_size).size();
        self.center -= delta / size;
        self.clamp(area, img_size);
    }

    /// Free panning, but never so far that the image leaves the view: an
    /// image edge can come at most to the view's centre.
    pub(crate) fn clamp(&mut self, _area: Rect, _img_size: Vec2) {
        self.center = Pos2::new(self.center.x.clamp(0.0, 1.0), self.center.y.clamp(0.0, 1.0));
    }

    pub(crate) fn is_fit(&self) -> bool {
        (self.zoom - 1.0).abs() < 1e-3
            && (self.center.x - 0.5).abs() < 1e-3
            && (self.center.y - 0.5).abs() < 1e-3
    }
}

/// Smallest zoom: the image at a fifth of the fitted size.
pub(crate) const MIN_ZOOM: f32 = 0.2;

/// Per page: its tiles with their rectangles in page pixels.
pub(crate) type FlatTiles = Vec<Vec<(egui::ColorImage, Rect)>>;

/// One capture's flattened pages at full resolution, as ≤ 2048-px tiles
/// (each with its rectangle in page pixels).
pub(crate) struct FlatDetail {
    pub(crate) id: u64,
    pub(crate) stamp: String,
    pub(crate) pages: Vec<Vec<(TextureHandle, Rect)>>,
}

/// Loads the flattened page files and cuts them into GPU-sized tiles.
pub(crate) fn load_flat_tiles(ctx: egui::Context, files: Vec<PathBuf>) -> Receiver<FlatTiles> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::Builder::new()
        .name("flat-detail".into())
        .spawn(move || {
            const T: u32 = 2048;
            let pages = files
                .iter()
                .map(|f| {
                    let Ok(img) = image::open(f) else {
                        return Vec::new();
                    };
                    let img = img.to_rgb8();
                    let (w, h) = img.dimensions();
                    let mut tiles = Vec::new();
                    for y in (0..h).step_by(T as usize) {
                        for x in (0..w).step_by(T as usize) {
                            let (tw, th) = (T.min(w - x), T.min(h - y));
                            let sub = image::imageops::crop_imm(&img, x, y, tw, th).to_image();
                            tiles.push((
                                egui::ColorImage::from_rgb(
                                    [tw as usize, th as usize],
                                    sub.as_raw(),
                                ),
                                Rect::from_min_size(
                                    Pos2::new(x as f32, y as f32),
                                    Vec2::new(tw as f32, th as f32),
                                ),
                            ));
                        }
                    }
                    tiles
                })
                .collect();
            let _ = tx.send(pages);
            ctx.request_repaint();
        })
        .expect("spawn flat-detail loader");
    rx
}

/// A short label on the picture, centred at `at`, on the pill background.
pub(crate) fn pill(painter: &egui::Painter, at: Pos2, text: &str, size: f32, pal: &Palette) {
    let g = painter.layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(size),
        pal.pill_text,
    );
    let r = Rect::from_center_size(at, g.size());
    painter.rect_filled(r.expand2(Vec2::new(7.0, 3.0)), 5.0, pal.pill_bg);
    painter.galley(r.min, g, pal.pill_text);
}

pub(crate) fn uv_full() -> Rect {
    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
}

/// Largest rect with the aspect of `size` centred in `area`.
pub(crate) fn fit_rect(area: Rect, size: Vec2) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return area;
    }
    let s = (area.width() / size.x).min(area.height() / size.y);
    Rect::from_center_size(area.center(), size * s)
}

/// Blender-style top-down grid, in millimetres on the page plane: minor
/// lines every 1 cm, major every 5 cm, anchored at the image origin.
pub(crate) fn draw_grid(
    painter: &egui::Painter,
    area: Rect,
    origin: Pos2,
    px_per_mm: f32,
    pal: &Palette,
) {
    let minor = 10.0 * px_per_mm;
    if minor < 4.0 {
        return;
    }
    let start_i = ((area.left() - origin.x) / minor).floor() as i32;
    let end_i = ((area.right() - origin.x) / minor).ceil() as i32;
    for i in start_i..=end_i {
        let x = origin.x + i as f32 * minor;
        let c = if i % 5 == 0 {
            pal.grid_major
        } else {
            pal.grid_minor
        };
        painter.line_segment(
            [Pos2::new(x, area.top()), Pos2::new(x, area.bottom())],
            Stroke::new(1.0, c),
        );
    }
    let start_j = ((area.top() - origin.y) / minor).floor() as i32;
    let end_j = ((area.bottom() - origin.y) / minor).ceil() as i32;
    for j in start_j..=end_j {
        let y = origin.y + j as f32 * minor;
        let c = if j % 5 == 0 {
            pal.grid_major
        } else {
            pal.grid_minor
        };
        painter.line_segment(
            [Pos2::new(area.left(), y), Pos2::new(area.right(), y)],
            Stroke::new(1.0, c),
        );
    }
}

impl PageLifterApp {
    pub(crate) fn centre(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let full = ui.max_rect();
        self.canvas_rect = full;
        let painter = ui.painter_at(full);
        painter.rect_filled(full, CornerRadius::ZERO, pal.surround);
        if self.mode != CentreMode::Live && self.page_count() == 0 {
            self.set_mode(CentreMode::Live);
        }
        self.centre_keys(ui);

        if self.mode == CentreMode::Grid {
            let px_per_mm = self.px_per_mm_full(self.still_width() as u32) * 0.25;
            draw_grid(&painter, full, full.min, px_per_mm, pal);
            self.grid_view(ui, full, pal);
        } else {
            self.image_view(ui, full, &painter, pal);
        }
        // In Page view only (All pages has the room for the shots), and not
        // while cropping nor in Original: it would cover the page's corner
        // handles, which are always there to drag. (The strip shows the
        // live camera as well.)
        let handles = self.crop_edit
            || !self.view_flat
            || self
                .page_in_view()
                .is_some_and(|id| self.flat_pages(id).is_none());
        if self.mode == CentreMode::Page && !handles {
            self.live_inset(&painter, full, pal);
        }
        self.mode_bar(ui, full, pal);

        // Status pill: what the capture system is doing right now.
        let (color, mut text) = self.status_text(pal);
        let has_error = self.error.as_ref().is_some_and(|e| *e == text);
        if has_error {
            text.push_str("  · Click to close");
        }
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(16.0), pal.pill_text);
        let pill = Rect::from_min_size(
            Pos2::new(
                full.left() + 16.0,
                full.bottom() - 16.0 - galley.size().y - 16.0,
            ),
            galley.size() + Vec2::new(40.0, 16.0),
        );
        // On the canvas itself: menus open over it, never under it.
        painter.rect_filled(pill, CornerRadius::same(12), pal.pill_bg);
        painter.circle_filled(pill.left_center() + Vec2::new(16.0, 0.0), 6.0, color);
        painter.galley(pill.min + Vec2::new(30.0, 8.0), galley, pal.pill_text);
        // An error stays until it is read and closed.
        if has_error
            && ui
                .interact(pill, ui.scope_id().with("error-pill"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            self.error = None;
        }
    }

    /// Page shown in Page view: the selected one, else the newest.
    pub(crate) fn page_in_view(&self) -> Option<u64> {
        let p = self.project.as_ref()?;
        self.selected
            .filter(|id| p.index_of(*id).is_some())
            .or_else(|| p.file.pages.last().map(|c| c.id))
    }

    pub fn page_ids(&self) -> Vec<u64> {
        self.project
            .as_ref()
            .map(|p| p.file.pages.iter().map(|c| c.id).collect())
            .unwrap_or_default()
    }

    /// Switch the centre view. Changing view starts at Fit (whole image);
    /// stepping between pages inside Page view keeps the zoom.
    pub(crate) fn set_mode(&mut self, mode: CentreMode) {
        if self.mode != mode {
            self.mode = mode;
            self.view = View::default();
        }
    }

    /// Show page `id` in Page view (pauses Follow newest, as the UI says).
    pub(crate) fn open_page(&mut self, id: u64) {
        self.selected = Some(id);
        self.follow_newest = false;
        self.set_mode(CentreMode::Page);
    }

    pub(crate) fn step_page(&mut self, delta: isize) {
        let ids = self.page_ids();
        let Some(cur) = self.page_in_view() else {
            return;
        };
        let Some(i) = ids.iter().position(|x| *x == cur) else {
            return;
        };
        let j = (i as isize + delta).clamp(0, ids.len() as isize - 1) as usize;
        self.open_page(ids[j]);
    }

    pub(crate) fn back_to_live(&mut self) {
        self.set_mode(CentreMode::Live);
        self.selected = None;
        self.follow_newest = true;
    }

    /// Keyboard fast paths. Every one of them is also a visible button.
    pub(crate) fn centre_keys(&mut self, ui: &egui::Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let (left, right, enter, esc, del, all) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Delete),
                i.modifiers.command && i.key_pressed(egui::Key::A),
            )
        });
        if esc && self.rail.is_some() {
            self.rail = None;
            return;
        }
        match self.mode {
            CentreMode::Page => {
                if left {
                    self.step_page(-1);
                }
                if right {
                    self.step_page(1);
                }
                if esc {
                    self.set_mode(CentreMode::Grid);
                }
            }
            CentreMode::Grid => {
                if all {
                    self.grid_sel = self.page_ids().into_iter().collect();
                }
                if esc {
                    self.grid_sel.clear();
                }
                if del && !self.grid_sel.is_empty() {
                    self.remove_selected();
                }
                if enter && let Some(id) = self.grid_anchor {
                    self.open_page(id);
                }
            }
            CentreMode::Live => {}
        }
    }

    /// Live / Page / All pages, plus what the current view needs: page
    /// navigation, the insert point, undo of a removal.
    pub(crate) fn mode_bar(&mut self, ui: &mut egui::Ui, full: Rect, pal: &Palette) {
        let n = self.page_count();
        let viewing = self.page_in_view();
        let insert_after = self.insert_point();
        let bar = egui::Area::new(ui.scope_id().with("mode-bar"))
            // Below Foreground, where egui opens menus.
            .order(egui::Order::Middle)
            .fixed_pos(full.min + Vec2::new(16.0, 12.0))
            .constrain_to(full)
            .show(ui.ctx(), |ui| {
                egui::Frame::new().fill(pal.pill_bg).corner_radius(6).inner_margin(6).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(self.mode == CentreMode::Live, "Live")
                            .on_hover_text("The camera, full size")
                            .clicked()
                        {
                            self.back_to_live();
                        }
                        let page = ui
                            .add_enabled(n > 0, egui::Button::selectable(self.mode == CentreMode::Page, "Page"))
                            .on_hover_text("One captured page, large — zoom with the mouse wheel")
                            .on_disabled_hover_text("Nothing captured yet");
                        if page.clicked() {
                            self.set_mode(CentreMode::Page);
                        }
                        let grid = ui
                            .add_enabled(
                                n > 0,
                                egui::Button::selectable(self.mode == CentreMode::Grid, format!("All pages ({n})")),
                            )
                            .on_hover_text("Every captured page in a grid: select, open, reshoot, remove")
                            .on_disabled_hover_text("Nothing captured yet");
                        if grid.clicked() {
                            self.set_mode(CentreMode::Grid);
                        }
                        if self.mode == CentreMode::Page
                            && let Some(id) = viewing
                        {
                            let ids = self.page_ids();
                            let i = ids.iter().position(|x| *x == id).unwrap_or(0);
                            ui.separator();
                            if ui.add_enabled(i > 0, egui::Button::new("‹ Previous")).on_hover_text("Previous page (←)").clicked() {
                                self.step_page(-1);
                            }
                            ui.label(RichText::new(format!("Page {} of {}", i + 1, ids.len())).strong().color(pal.pill_text));
                            if ui
                                .add_enabled(i + 1 < ids.len(), egui::Button::new("Next ›"))
                                .on_hover_text("Next page (→)")
                                .clicked()
                            {
                                self.step_page(1);
                            }
                            ui.separator();
                            let flat_ready = self.flat_pages(id).is_some();
                            let as_shot = self.project.as_ref()
                                .and_then(|p| p.file.capture(id))
                                .is_some_and(|c| c.split == Split::AsShot);
                            if ui
                                .add_enabled(
                                    flat_ready,
                                    egui::Button::selectable(
                                        self.view_flat && flat_ready,
                                        if as_shot { "Result" } else { "Flattened" },
                                    ),
                                )
                                .on_hover_text("The pages as PageLifter made them: found, split, flattened and cut out (with your crops shown)")
                                .on_disabled_hover_text("The pages are still being made")
                                .clicked()
                            {
                                self.view_flat = true;
                                self.view = View::default();
                            }
                            if ui
                                .add(egui::Button::selectable(!self.view_flat || !flat_ready, "Original"))
                                .on_hover_text("The capture as shot, with the page outline, spine and flattening lines drawn on it")
                                .clicked()
                            {
                                self.view_flat = false;
                                self.view = View::default();
                            }
                            let cur = self.project.as_ref()
                                .and_then(|p| p.file.capture(id))
                                .cloned();
                            if let Some(c) = cur {
                                ui.separator();
                                let mut pick = c.split;
                                let label = ui.label("Pages");
                                egui::ComboBox::from_id_salt("split")
                                    .selected_text(self.split_label(&c, c.split))
                                    .show_ui(ui, |ui| {
                                        for s in Split::ALL {
                                            ui.selectable_value(&mut pick, s, self.split_label(&c, s))
                                                .on_hover_text(s.hint());
                                        }
                                    })
                                    .response
                                    .labelled_by(label.id)
                                    .on_hover_text("How many pages this shot holds, and so how it is cut. The same for later shots or every shot: the Pages card, on the left.");
                                if pick != c.split {
                                    self.put_split(&[id], pick, false);
                                }
                            }
                            let outline_found = self.project.as_ref()
                                .and_then(|p| p.file.capture(id))
                                .and_then(|c| self.proc_of(c))
                                .and_then(|s| s.pages())
                                .is_some_and(|p| p.geometry.is_some());
                            // Editing ends with the page, or where it cannot be done.
                            if self.outline_edit
                                && (self.outline_edit_of != Some(id) || (self.view_flat && flat_ready) || as_shot)
                            {
                                self.outline_edit = false;
                            }
                            if (!self.view_flat || !flat_ready) && !as_shot {
                                ui.separator();
                                if ui
                                    .add_enabled(outline_found, egui::Button::selectable(self.outline_edit, "Edit outline"))
                                    .on_hover_text("The corners can always be dragged; this adds a handle in the middle of each edge too, to move a whole edge. Nothing is made until you press Make the pages. Undo correction takes back the last one; Automatic (the Pages card, on the left) finds it all again.")
                                    .on_disabled_hover_text("No page outline found on this capture (or not yet)")
                                    .clicked()
                                {
                                    self.outline_edit = !self.outline_edit;
                                    self.outline_edit_of = Some(id);
                                }
                                if ui
                                    .add_enabled(self.can_undo_hand(id), egui::Button::new("Undo correction"))
                                    .on_hover_text("Put the outline and spine back as they were before your last correction of this shot (a corner, an end of the spine, or Automatic), and make its pages again")
                                    .on_disabled_hover_text("Nothing corrected by hand on this shot yet")
                                    .clicked()
                                {
                                    self.undo_hand(id);
                                }
                            }
                        }
                        if let Some(id) = insert_after {
                            let no = self.project.as_ref().and_then(|p| p.index_of(id)).map_or(0, |i| i + 1);
                            ui.separator();
                            ui.label(RichText::new(format!("New captures go after page {no}")).color(pal.busy).strong());
                            if ui
                                .button("Add at end instead")
                                .on_hover_text("Keep looking at this page, but add new captures after the last page")
                                .clicked()
                            {
                                self.append_while_viewing = Some(id);
                            }
                        }
                        if let Some(r) = &self.last_removed {
                            let k = r.len();
                            ui.separator();
                            if ui
                                .button(format!("Undo remove ({k})"))
                                .on_hover_text("Put the removed pages back where they were")
                                .clicked()
                            {
                                self.undo_remove();
                            }
                        }
                    });
                    if self.mode == CentreMode::Page
                        && let Some(id) = viewing
                    {
                        self.steps_row(ui, id, pal);
                    }
                });
            });
        self.mode_bar_bottom = bar.response.rect.bottom();
    }

    /// From photo to page, in order: every step that makes the page, what it
    /// did to this one, and a click to its controls (a card on the left, or a
    /// section on the right).
    pub(crate) fn steps_row(&mut self, ui: &mut egui::Ui, id: u64, pal: &Palette) {
        let Some(c) = self
            .project
            .as_ref()
            .and_then(|p| p.file.capture(id))
            .cloned()
        else {
            return;
        };
        let state = self.proc_of(&c);
        let made = match state {
            Some(ProcState::Done { pages, .. }) => Some(pages.pages.len()),
            Some(ProcState::Working {
                pages: Some(pages), ..
            }) => Some(pages.pages.len()),
            _ => None,
        };
        let failed = matches!(state, Some(ProcState::Failed { .. }));
        let words = match state {
            Some(ProcState::Done { texts, .. }) => Some(
                texts
                    .iter()
                    .flat_map(|t| &t.lines)
                    .map(|l| l.words.len())
                    .sum::<usize>(),
            ),
            _ => None,
        };
        let pages = match (made, failed) {
            (_, true) => "failed".to_string(),
            (Some(1), _) => "1 made".to_string(),
            (Some(n), _) => format!("{n} made"),
            (None, _) => "being made".to_string(),
        };
        let cal = self.cal_of(&c).map_or("none".to_string(), |k| {
            if k.name.is_empty() {
                "in use".to_string()
            } else {
                k.name.clone()
            }
        });
        let clean = match (self.paint_out_fingers, self.ai_fingers) {
            (false, _) => "off",
            (true, false) => "fingers",
            (true, true) => "fingers, cots",
        };
        let crop = if c.crops.iter().any(Option::is_some) {
            "by hand"
        } else {
            "automatic"
        };
        let image = if self.look == Look::default() {
            "as made"
        } else {
            "adjusted"
        };
        let text = match (self.read_text, words) {
            (false, _) => "off".to_string(),
            (true, Some(w)) => format!("{w} words"),
            (true, None) => "to be read".to_string(),
        };
        enum Goes {
            Card(RailCard),
            Section(&'static str),
        }
        let steps = [
            ("Calibration", cal, Goes::Card(RailCard::Calibration)),
            ("Pages", pages, Goes::Card(RailCard::Pages)),
            ("Clean-up", clean.to_string(), Goes::Section("Clean-up")),
            ("Crop", crop.to_string(), Goes::Card(RailCard::Crop)),
            ("Image", image.to_string(), Goes::Section("Image")),
            ("Text", text, Goes::Card(RailCard::Text)),
            (
                "Output",
                self.output_of(&c).label().to_string(),
                Goes::Section("Output"),
            ),
        ];
        if self.drafts.contains_key(&c.id) && !self.view_flat {
            self.draft_row(ui, c.id, pal);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Photo to page:").color(pal.pill_text))
                .on_hover_text(
                    "Every step that makes the page from the photo, in order, and what it \
                     did to this one. Click a step for its controls.",
                );
            for (k, (name, now, goes)) in steps.into_iter().enumerate() {
                if k > 0 {
                    ui.label(RichText::new("›").weak());
                }
                let open = match goes {
                    Goes::Card(card) => self.rail == Some(card),
                    Goes::Section(_) => false,
                };
                let where_ = match goes {
                    Goes::Card(_) => "its card, on the left",
                    Goes::Section(_) => "its section, on the right",
                };
                let b = ui
                    .add(egui::Button::selectable(open, format!("{name}: {now}")))
                    .on_hover_text(format!("{name}: open {where_}"));
                if b.clicked() {
                    match goes {
                        Goes::Card(card) => {
                            self.rail = (self.rail != Some(card)).then_some(card);
                        }
                        Goes::Section(t) => self.open_section = Some(t),
                    }
                }
            }
        });
    }

    pub(crate) fn live_inset(&self, painter: &egui::Painter, full: Rect, pal: &Palette) {
        let Some(live) = &self.live else { return };
        let w = INSET_W;
        let s = live.resolution_vec2();
        let inset = Rect::from_min_size(
            Pos2::new(full.right() - w - 16.0, full.top() + 56.0),
            Vec2::new(w, w * s.y / s.x),
        );
        painter.rect_filled(inset.expand(3.0), CornerRadius::same(4), pal.pill_bg);
        painter.image(live.id(), inset, uv_full(), Color32::WHITE);
        painter.text(
            inset.left_bottom() + Vec2::new(6.0, -6.0),
            egui::Align2::LEFT_BOTTOM,
            "LIVE",
            egui::FontId::proportional(12.0),
            pal.ok,
        );
    }

    pub(crate) fn image_view(
        &mut self,
        ui: &mut egui::Ui,
        full: Rect,
        painter: &egui::Painter,
        pal: &Palette,
    ) {
        // What to show: a captured page (Page view), or live.
        let viewing = if self.mode == CentreMode::Page {
            self.page_in_view()
                .and_then(|id| self.pages_tex.get(&id).map(|t| (id, t.display.clone())))
        } else {
            None
        };
        let capture = viewing.as_ref().and_then(|(id, _)| {
            let p = self.project.as_ref()?;
            Some((p.dir.clone(), p.file.pages[p.index_of(*id)?].clone()))
        });
        let tex = match &viewing {
            Some((_, t)) => Some(t.clone()),
            None => self.live.clone(),
        };
        // Flattened view: the capture's pages side by side, laid out in
        // capture pixels (they keep the capture's scale).
        let (flat, previewing) = capture
            .as_ref()
            .filter(|_| self.view_flat)
            .and_then(|(_, c)| self.result_textures(c))
            .map_or((None, false), |(v, p)| (Some(v), p));
        // Same size: the book's page round each page.
        let frames: Vec<Option<Rect>> = match (&flat, &capture) {
            (Some(_), Some((_, c))) => self.result_frames(c),
            _ => Vec::new(),
        };
        let flat_size = flat.as_ref().map(|v| {
            v.iter()
                .map(|(_, r)| *r)
                .chain(frames.iter().flatten().copied())
                .fold(Vec2::ZERO, |a, r| {
                    Vec2::new(a.x.max(r.max.x), a.y.max(r.max.y))
                })
        });
        let img_size = flat_size
            .or(tex.as_ref().map(|t| t.resolution_vec2()))
            .unwrap_or(self.live_size);
        // Camera pixels across the image: the capture's own size, or a full
        // still for live (the preview has the same framing).
        let src_w = flat_size.map(|s| s.x).unwrap_or_else(|| {
            capture
                .as_ref()
                .map_or(self.still_width(), |(_, c)| c.width as f32)
        });
        let cap_scale = capture
            .as_ref()
            .map_or(1.0, |(_, c)| c.width as f32 / self.still_width());
        // Clear of the rail on the left.
        let mut area = full.shrink(16.0);
        area.min.x = full.min.x + RAIL_W;
        // Below the mode bar, so that at Fit the page's top is not under it.
        if self.mode_bar_bottom > area.min.y && self.mode_bar_bottom < area.max.y - 100.0 {
            area.min.y = self.mode_bar_bottom + 8.0;
        }
        let ppp = ui.ctx().pixels_per_point();
        let fit_w = fit_rect(area, img_size).width();
        let zoom_100 = src_w / (fit_w * ppp).max(1.0);
        let max_zoom = (8.0 * zoom_100).max(1.0);

        // The ruler: the calibration this image was taken with (live: the
        // one in use), on the image as shot — not on flattened pages.
        let ruler = if !self.show_ruler || flat.is_some() {
            None
        } else {
            match &capture {
                Some((_, c)) => self
                    .cal_of(c)
                    .filter(|k| (k.calibration.width, k.calibration.height) == (c.width, c.height)),
                None => self.calibrations.active(),
            }
            .and_then(|k| ruler::MatMap::new(&k.calibration))
        };
        self.ruler_here = ruler.is_some();
        let measuring = self.measure_mode && ruler.is_some();

        // Zoom (wheel / pinch, about the cursor), pan (drag), double-click.
        let resp = ui.interact(full, ui.scope_id().with("canvas"), Sense::click_and_drag());
        if resp.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = pinch * (scroll / 250.0).exp();
            if (factor - 1.0).abs() > 1e-4
                && let Some(p) = resp.hover_pos()
            {
                self.view.zoom_about(area, img_size, p, factor, max_zoom);
            }
        }
        if resp.dragged() && !measuring {
            self.view.pan(area, img_size, resp.drag_delta());
        }
        if resp.double_clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            if !self.view.is_fit() {
                self.view = View::default();
            } else {
                self.view.zoom_about(area, img_size, p, zoom_100, max_zoom);
            }
        }
        self.view.clamp(area, img_size);
        if measuring && (resp.hovered() || resp.dragged()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        } else if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(if resp.dragged() {
                egui::CursorIcon::Grabbing
            } else if resp.hovered() {
                egui::CursorIcon::Grab
            } else {
                egui::CursorIcon::Default
            });
        }
        let img_rect = self.view.image_rect(area, img_size);
        let cam_px_per_screen_px = src_w / (img_rect.width() * ppp);

        // Grid in millimetres, moving with the image: with the calibration
        // this image was taken with (live: the one in use).
        let cal = match &capture {
            Some((_, c)) => self.cal_of(c),
            None => self.calibrations.active(),
        };
        let cal_name = cal.map(|k| (k.name.clone(), k.calibration.rectify.ppi));
        let px_per_mm =
            px_per_mm_with(cal, self.still_width() as u32) * cap_scale * (img_rect.width() / src_w);
        draw_grid(painter, full, img_rect.min, px_per_mm, pal);

        match (&flat, &tex) {
            (Some(pages), _) => {
                let k = img_rect.width() / src_w;
                let texts = capture.as_ref().and_then(|(_, c)| self.page_texts(c.id));
                let clip = painter.with_clip_rect(full);
                // Past the previews' sharpness: full-resolution tiles.
                let detail = capture.as_ref().and_then(|(dir, c)| {
                    let preview_px = pages
                        .first()
                        .map(|(t, r)| t.resolution_vec2().x / r.width())?;
                    if k * ppp <= preview_px * 1.1 {
                        return None;
                    }
                    let stamp = self.proc_of(c)?.stamp().to_string();
                    if self
                        .flat_detail
                        .as_ref()
                        .is_some_and(|d| d.id == c.id && d.stamp == stamp)
                    {
                        return self.flat_detail.as_ref().map(|d| &d.pages);
                    }
                    let pending = self
                        .flat_detail_rx
                        .as_ref()
                        .is_some_and(|(i, s, _)| *i == c.id && *s == stamp);
                    if !pending {
                        let pr = self.proc_of(c)?.pages()?;
                        let base = self.project.as_ref()?.derived_dir(c);
                        let _ = dir;
                        let files = pr.pages.iter().map(|p| base.join(&p.file)).collect();
                        self.flat_detail_rx =
                            Some((c.id, stamp, load_flat_tiles(ui.ctx().clone(), files)));
                    }
                    None
                });
                let detail = detail.cloned().filter(|_| !previewing);
                for (i, (t, r)) in pages.iter().enumerate() {
                    let on = Rect::from_min_size(img_rect.min + r.min.to_vec2() * k, r.size() * k);
                    // In the book's page: its paper round it, and only what
                    // falls inside it shown (as it goes out).
                    let page_clip = match frames.get(i).copied().flatten() {
                        Some(fr) => {
                            let fr = Rect::from_min_size(
                                img_rect.min + fr.min.to_vec2() * k,
                                fr.size() * k,
                            );
                            clip.rect_filled(fr, 0.0, pal.book_page);
                            clip.with_clip_rect(fr.intersect(full))
                        }
                        None => clip.clone(),
                    };
                    // Screen px per page px (the page may be scaled to the
                    // book's page).
                    let kt = capture
                        .as_ref()
                        .and_then(|(_, c)| self.proc_of(c)?.pages()?.pages.get(i).map(|p| p.width))
                        .map_or(k, |w| on.width() / w.max(1) as f32);
                    match detail
                        .as_ref()
                        .and_then(|d| d.get(i))
                        .filter(|v| !v.is_empty())
                    {
                        Some(tiles) => {
                            for (tt, tr) in tiles {
                                let at = Rect::from_min_size(
                                    on.min + tr.min.to_vec2() * kt,
                                    tr.size() * kt,
                                );
                                page_clip.image(tt.id(), at, uv_full(), Color32::WHITE);
                            }
                        }
                        None => {
                            page_clip.image(t.id(), on, uv_full(), Color32::WHITE);
                        }
                    }
                    if let Some((_, c)) = &capture {
                        self.crop_overlay(ui, &clip, c, i, on, pal);
                    }
                    if self.show_text_boxes
                        && let Some(text) = texts.as_ref().and_then(|v| v.get(i))
                    {
                        let s = on.size() / Vec2::new(text.width as f32, text.height as f32);
                        for w in text.lines.iter().flat_map(|l| &l.words) {
                            let q: Vec<Pos2> = w
                                .quad
                                .0
                                .iter()
                                .map(|p| on.min + Vec2::new(p[0], p[1]) * s)
                                .collect();
                            clip.add(egui::Shape::closed_line(q, Stroke::new(1.2, pal.selection)));
                        }
                    }
                }
            }
            (None, Some(t)) => {
                painter.image(t.id(), img_rect, uv_full(), Color32::WHITE);
                if let Some((dir, cap)) = &capture {
                    self.draw_detail(
                        painter,
                        full,
                        img_rect,
                        dir,
                        cap,
                        t.resolution_vec2().x,
                        ppp,
                    );
                    if !self.drafts.contains_key(&cap.id) {
                        self.draw_outline(painter, full, img_rect, cap, pal);
                    }
                    self.while_remade(ui, painter, full, img_rect, cap, pal);
                    self.drag_point = None;
                    self.spine_handle(ui, painter, full, img_rect, cap, pal);
                    self.outline_handles(ui, painter, full, img_rect, cap, pal);
                    if let Some(p) = self.drag_point {
                        self.loupe(painter, full, img_rect, t.id(), p, pal);
                    }
                }
            }
            (None, None) if matches!(&self.camera_status, CameraStatus::Failed(m) if m == crate::capture::NO_CAMERA) =>
            {
                // No camera: say what can be done, with the way to do it.
                let line = |dy: f32, h: f32| {
                    Rect::from_center_size(full.center() + Vec2::new(0.0, dy), Vec2::new(520.0, h))
                };
                ui.put(
                    line(-50.0, 30.0),
                    egui::Label::new(
                        RichText::new("No camera found")
                            .size(20.0)
                            .color(pal.pill_text),
                    ),
                );
                ui.put(
                    line(-14.0, 40.0),
                    egui::Label::new(
                        RichText::new(
                            "Connect a camera looking down at the book and choose it in \
                             the top bar, or add photos taken with a phone or any camera.",
                        )
                        .size(14.0)
                        .color(pal.pill_text),
                    )
                    .halign(egui::Align::Center),
                );
                let r = Rect::from_center_size(
                    full.center() + Vec2::new(0.0, 26.0),
                    Vec2::new(160.0, 34.0),
                );
                if ui
                    .put(r, egui::Button::new(RichText::new("Add photos…").size(15.0)))
                    .on_hover_text("JPEG, PNG or HEIC photos, or a folder of them. You can also drop them on the window.")
                    .clicked()
                {
                    self.pick_photos();
                }
            }
            (None, None) => {
                let msg = match &self.camera_status {
                    CameraStatus::Failed(m) => format!("Camera not available\n{m}"),
                    CameraStatus::Stopped => "Camera stopped".into(),
                    _ => "Waiting for the camera…".into(),
                };
                painter.text(
                    full.center(),
                    egui::Align2::CENTER_CENTER,
                    msg,
                    egui::FontId::proportional(18.0),
                    pal.pill_text,
                );
            }
        }
        if let Some(map) = &ruler {
            self.draw_ruler(ui, painter, full, img_rect, map, &resp, measuring, pal);
        }
        let galley = painter.layout_no_wrap(
            match (cal_name, &ruler) {
                (Some((name, ppi)), Some(_)) => {
                    format!("Ruler: mm on the mat · calibration: {name} ({ppi:.0} ppi)")
                }
                (Some((name, ppi)), None) => {
                    format!("Grid 1 cm · calibration: {name} ({ppi:.0} ppi)")
                }
                (None, _) => "Grid 1 cm · uncalibrated (≈ 265 ppi)".into(),
            },
            egui::FontId::proportional(11.0),
            pal.pill_text,
        );
        let at = full.right_bottom() + Vec2::new(-10.0, -8.0) - galley.size();
        painter.rect_filled(
            egui::Rect::from_min_size(at, galley.size()).expand2(Vec2::new(6.0, 2.0)),
            4.0,
            pal.pill_bg,
        );
        painter.galley(at, galley, pal.pill_text);

        self.zoom_controls(
            ui,
            full,
            area,
            img_size,
            zoom_100,
            max_zoom,
            cam_px_per_screen_px,
            capture.is_none(),
            pal,
        );
    }

    /// When zoomed past what the 2048-px page texture holds, overlay the
    /// visible region cropped from the full-resolution capture.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_detail(
        &mut self,
        painter: &egui::Painter,
        full: Rect,
        img_rect: Rect,
        dir: &std::path::Path,
        cap: &Capture,
        tex_w: f32,
        ppp: f32,
    ) {
        let (w, h) = (cap.width as f32, cap.height as f32);
        let screen_px_per_cam_px = img_rect.width() * ppp / w;
        let tex_px_per_cam_px = tex_w / w;
        let key = format!("{}#{}", cap.file, cap.taken_at.timestamp_millis());
        if screen_px_per_cam_px <= tex_px_per_cam_px * 1.1 {
            return; // the display texture already has enough detail
        }
        // Visible part of the image, in camera pixels.
        let vis = full.intersect(img_rect);
        let to_cam = |p: Pos2| ((p - img_rect.min) / img_rect.size()) * Vec2::new(w, h);
        let (a, b) = (to_cam(vis.min), to_cam(vis.max));
        let scale = screen_px_per_cam_px.min(1.0);
        let have = self.detail.as_ref().filter(|(j, _)| {
            j.key == key
                && j.region[0] as f32 <= a.x + 1.0
                && j.region[1] as f32 <= a.y + 1.0
                && j.region[2] as f32 >= b.x.min(w) - 1.0
                && j.region[3] as f32 >= b.y.min(h) - 1.0
                && j.scale >= scale * 0.8
        });
        if have.is_none() {
            // Ask for the visible area plus a margin (so small pans are free),
            // snapped to a 256-px grid so jitter doesn't cause new requests.
            let margin = (b - a) * 0.5;
            let snap = |v: f32, up: bool, max: f32| {
                let q = if up {
                    (v / 256.0).ceil()
                } else {
                    (v / 256.0).floor()
                } * 256.0;
                q.clamp(0.0, max) as u32
            };
            let mut job = DetailJob {
                key: key.clone(),
                path: dir.join(&cap.file),
                region: [
                    snap(a.x - margin.x, false, w),
                    snap(a.y - margin.y, false, h),
                    snap(b.x + margin.x, true, w),
                    snap(b.y + margin.y, true, h),
                ],
                scale,
            };
            // Stay within the GPU texture limit.
            let rw = (job.region[2] - job.region[0]) as f32 * scale;
            let rh = (job.region[3] - job.region[1]) as f32 * scale;
            let over = (rw.max(rh) / 2048.0).max(1.0);
            job.scale = scale / over;
            if self.detail_sent.as_ref() != Some(&job) {
                let _ = self.detail_jobs.send(job.clone());
                self.detail_sent = Some(job);
            }
        }
        // Draw the best tile we have for this page (even while a better one loads).
        if let Some((j, t)) = &self.detail
            && j.key == key
        {
            let to_screen = |x: u32, y: u32| {
                img_rect.min + Vec2::new(x as f32 / w, y as f32 / h) * img_rect.size()
            };
            let r = Rect::from_min_max(
                to_screen(j.region[0], j.region[1]),
                to_screen(j.region[2], j.region[3]),
            );
            painter.image(t.id(), r, uv_full(), Color32::WHITE);
        }
    }

    /// Visible zoom controls (bottom right of the canvas), with the mouse
    /// gestures spelled out — nothing is gesture-only.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn zoom_controls(
        &mut self,
        ui: &mut egui::Ui,
        full: Rect,
        area: Rect,
        img_size: Vec2,
        zoom_100: f32,
        max_zoom: f32,
        cam_px_per_screen_px: f32,
        live: bool,
        pal: &Palette,
    ) {
        egui::Area::new(ui.scope_id().with("zoom-controls"))
            // Below Foreground, where egui opens menus.
            .order(egui::Order::Middle)
            .fixed_pos(full.right_bottom() - Vec2::new(16.0, 34.0))
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .constrain_to(full)
            .show(
            ui.ctx(),
            |ui| {
                egui::Frame::new()
                    .fill(pal.pill_bg)
                    .corner_radius(6)
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let c = area.center();
                                if ui.button(" − ").on_hover_text("Zoom out").clicked() {
                                    self.view.zoom_about(area, img_size, c, 1.0 / 1.5, max_zoom);
                                }
                                let pct = 100.0 / cam_px_per_screen_px;
                                ui.label(RichText::new(format!("{pct:.0} %")).monospace().color(pal.pill_text))
                                    .on_hover_text("100 % = one camera pixel per screen pixel");
                                if ui.button(" + ").on_hover_text("Zoom in").clicked() {
                                    self.view.zoom_about(area, img_size, c, 1.5, max_zoom);
                                }
                                ui.separator();
                                if ui
                                    .selectable_label(self.view.is_fit(), "Fit")
                                    .on_hover_text("Show the whole image")
                                    .clicked()
                                {
                                    self.view = View::default();
                                }
                                ui.separator();
                                let r = ui
                                    .add_enabled(self.ruler_here, egui::Button::selectable(self.measure_mode, "Measure"))
                                    .on_hover_text("Drag on the image to measure a distance on the mat, in mm (dragging then measures instead of panning; press Measure again to stop)")
                                    .on_disabled_hover_text("Needs the ruler: a camera calibration, Ruler overlay on in Settings, and the image as shot (Live or Original)");
                                if r.clicked() {
                                    self.measure_mode = !self.measure_mode;
                                    self.measure = None;
                                }
                                ui.separator();
                                let at_100 = (self.view.zoom - zoom_100).abs() < 0.01 * zoom_100;
                                if ui
                                    .selectable_label(at_100, "100 %")
                                    .on_hover_text("One camera pixel per screen pixel (zooms on the centre)")
                                    .clicked()
                                {
                                    let f = zoom_100 / self.view.zoom;
                                    self.view.zoom_about(area, img_size, area.center(), f, max_zoom);
                                }
                            });
                            let hint = if live
                                && self.still_width() > self.live_size.x * 1.5
                                && cam_px_per_screen_px < self.still_width() / self.live_size.x
                            {
                                format!(
                                    "Scroll: zoom · Drag: pan · Double-click: Fit / 100 %\nLive view is \
                                     {:.0} px wide; shots hold {:.0}× the detail",
                                    self.live_size.x,
                                    self.still_width() / self.live_size.x
                                )
                            } else {
                                "Scroll: zoom · Drag: pan · Double-click: Fit / 100 %".to_string()
                            };
                            ui.label(RichText::new(hint).small().color(pal.pill_text));
                        });
                    });
            },
        );
    }
}
