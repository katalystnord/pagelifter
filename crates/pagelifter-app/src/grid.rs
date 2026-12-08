//! All pages: the grid of shots, selecting, dragging to move.

use super::*;

/// Images side by side at one height, fitted together into `rect`,
/// centred.
pub(crate) fn draw_side_by_side(painter: &egui::Painter, rect: Rect, texs: &[TextureHandle]) {
    const GAP: f32 = 6.0;
    let aspects: Vec<f32> = texs
        .iter()
        .map(|t| {
            let s = t.resolution_vec2();
            s.x / s.y.max(1.0)
        })
        .collect();
    let gaps = GAP * texs.len().saturating_sub(1) as f32;
    let h = rect
        .height()
        .min((rect.width() - gaps).max(1.0) / aspects.iter().sum::<f32>().max(0.01));
    let full_w = aspects.iter().map(|a| a * h).sum::<f32>() + gaps;
    let mut x = rect.center().x - full_w / 2.0;
    for (t, a) in texs.iter().zip(&aspects) {
        let r = Rect::from_min_size(Pos2::new(x, rect.center().y - h / 2.0), Vec2::new(a * h, h));
        painter.image(t.id(), r, uv_full(), Color32::WHITE);
        x += a * h + GAP;
    }
}

impl PageLifterApp {
    /// Reorder: the selected pages one place earlier / later, or to a
    /// page number.
    pub(crate) fn move_ui(&mut self, ui: &mut egui::Ui, k: usize) {
        let ids = self.page_ids();
        let sel: Vec<usize> = ids
            .iter()
            .enumerate()
            .filter(|(_, id)| self.grid_sel.contains(id))
            .map(|(i, _)| i)
            .collect();
        let (Some(&first), Some(&last)) = (sel.first(), sel.last()) else {
            return;
        };
        let them = if k == 1 {
            "the page"
        } else {
            "the selected pages"
        };
        if ui
            .add_enabled(first > 0, egui::Button::new("‹ Move earlier"))
            .on_hover_text(format!("Move {them} one place towards the start"))
            .clicked()
        {
            self.move_selected(first - 1);
        }
        if ui
            .add_enabled(last + 1 < ids.len(), egui::Button::new("Move later ›"))
            .on_hover_text(format!("Move {them} one place towards the end"))
            .clicked()
        {
            self.move_selected(first + 1);
        }
        ui.label("to");
        let mut to = self.move_target.unwrap_or(first + 1).clamp(1, ids.len());
        ui.add(
            egui::DragValue::new(&mut to)
                .range(1..=ids.len())
                .prefix("page "),
        )
        .on_hover_text("The place to move to, counting from 1");
        self.move_target = Some(to);
        if ui
            .add_enabled(to != first + 1, egui::Button::new("Move"))
            .on_hover_text(format!(
                "Move {them} so the first of them becomes page {to}"
            ))
            .clicked()
        {
            self.move_selected(to - 1);
            self.move_target = None;
        }
    }

    /// Where All pages drew shot `i` (counting from 0) last frame.
    pub fn grid_cell_rect(&self, i: usize) -> Option<Rect> {
        self.grid_rects
            .iter()
            .find(|(k, _)| *k == i)
            .map(|(_, r)| *r)
    }

    /// All pages in a grid. Click selects, Ctrl-click adds, Shift-click
    /// selects a range, double-click opens; checkboxes do the same visibly.
    pub(crate) fn grid_view(&mut self, ui: &mut egui::Ui, full: Rect, pal: &Palette) {
        let right = 16.0;
        let top = self
            .notice_bottom
            .map_or(full.min.y + 56.0, |b| b + 8.0)
            .max(full.min.y + 56.0);
        let area = Rect::from_min_max(
            Pos2::new(full.min.x + RAIL_W, top),
            full.max - Vec2::new(right, 64.0),
        );
        let pages: Vec<Capture> = self
            .project
            .as_ref()
            .map(|p| p.file.pages.clone())
            .unwrap_or_default();
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            egui::Frame::new().fill(pal.pill_bg).corner_radius(6).inner_margin(6).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Size");
                    ui.add(egui::Slider::new(&mut self.grid_size, 120.0..=520.0).show_value(false))
                        .on_hover_text("Thumbnail size");
                    ui.separator();
                    ui.label("Show");
                    if ui
                        .add(egui::Button::selectable(!self.grid_photos, "Pages made"))
                        .on_hover_text("What each shot became: its pages flattened and cut out (the photo until they are made)")
                        .clicked()
                    {
                        self.grid_photos = false;
                    }
                    if ui
                        .add(egui::Button::selectable(self.grid_photos, "Photos"))
                        .on_hover_text("Each shot as taken: to judge the shot itself (glare, hands, framing)")
                        .clicked()
                    {
                        self.grid_photos = true;
                    }
                    ui.separator();
                    if ui.button("Select all").on_hover_text("Ctrl+A").clicked() {
                        self.grid_sel = pages.iter().map(|c| c.id).collect();
                    }
                    if ui.add_enabled(!self.grid_sel.is_empty(), egui::Button::new("Select none")).on_hover_text("Esc").clicked() {
                        self.grid_sel.clear();
                    }
                    ui.separator();
                    let k = self.grid_sel.len();
                    if k == 0 {
                        ui.label(
                            RichText::new("Click: select · Ctrl-click: add · Shift-click: range · Double-click: open · Drag: move")
                                .weak(),
                        );
                    } else {
                        ui.label(RichText::new(format!("{k} selected")).strong());
                        let one = (k == 1).then(|| *self.grid_sel.iter().next().unwrap());
                        if ui.add_enabled(one.is_some(), egui::Button::new("Open")).on_hover_text("Show it large (Enter)").clicked() {
                            self.open_page(one.unwrap());
                        }
                        if ui
                            .add_enabled(
                                one.is_some() && self.pending.is_none() && self.streaming(),
                                egui::Button::new("↻ Reshoot"),
                            )
                            .on_hover_text("Take this page again; the earlier shot is kept")
                            .on_disabled_hover_text("Select exactly one page, with the camera ready")
                            .clicked()
                        {
                            self.reshoot(one.unwrap());
                        }
                        if ui
                            .button(if k == 1 { "Remove page".to_string() } else { format!("Remove {k} pages") })
                            .on_hover_text("Take out of the book (Delete). Files move to captures/removed/ — undo at the top.")
                            .clicked()
                        {
                            self.remove_selected();
                        }
                        ui.separator();
                        self.move_ui(ui, k);
                    }
                });
            });
            ui.add_space(8.0);
            let cell_w = self.grid_size;
            let mods = ui.input(|i| i.modifiers);
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .stick_to_bottom(self.follow_newest)
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    ui.with_layout(Layout::left_to_right(Align::Min).with_main_wrap(true), |ui| {
                        ui.add_space(4.0);
                        ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
                        self.grid_rects.clear();
                        self.grid_ranges = self.page_ranges(&pages);
                        for (i, c) in pages.iter().enumerate() {
                            self.grid_cell(ui, i, c, cell_w, mods, &pages, pal);
                        }
                    });
                });
        });
        self.grid_drop(ui, &pages, pal);
    }

    /// A drag in All pages: where it would land is marked; letting go there
    /// moves the shots (as one block, in order).
    pub(crate) fn grid_drop(&mut self, ui: &mut egui::Ui, pages: &[Capture], pal: &Palette) {
        let Some(ids) = self.grid_drag.clone() else {
            return;
        };
        let (pos, down) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down()));
        // The slot: before the cell under the pointer, or after it when the
        // pointer is on its right half; the nearest cell otherwise.
        let slot = pos.and_then(|p| {
            self.grid_rects
                .iter()
                .min_by(|a, b| a.1.distance_to_pos(p).total_cmp(&b.1.distance_to_pos(p)))
                .map(|&(i, r)| (if p.x > r.center().x { i + 1 } else { i }, r, p))
        });
        if let Some((slot, r, p)) = slot {
            let x = if p.x > r.center().x {
                r.right() + 7.0
            } else {
                r.left() - 7.0
            };
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("grid-drop"),
            ));
            painter.line_segment(
                [Pos2::new(x, r.top()), Pos2::new(x, r.bottom())],
                Stroke::new(4.0, pal.selection),
            );
            let n = ids.len();
            let what = if n == 1 {
                "Move this shot here".to_string()
            } else {
                format!("Move {n} shots here")
            };
            pill(&painter, p + Vec2::new(0.0, -22.0), &what, 13.0, pal);
            if !down {
                // Where the first of them ends up: the slot, less those of
                // them that were before it.
                let before = pages
                    .iter()
                    .take(slot)
                    .filter(|c| ids.contains(&c.id))
                    .count();
                self.grid_drag = None;
                self.move_shots(&ids, slot - before);
            }
        } else if !down {
            self.grid_drag = None;
        }
        ui.ctx().request_repaint();
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn grid_cell(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        c: &Capture,
        w: f32,
        mods: egui::Modifiers,
        pages: &[Capture],
        pal: &Palette,
    ) {
        ui.allocate_ui(Vec2::new(w, w * 0.75 + 30.0), |ui| {
            ui.vertical(|ui| {
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(w, w * 0.75), Sense::click_and_drag());
                self.grid_rects.push((i, rect));
                if resp.drag_started() {
                    // Dragging a selected shot takes the whole selection.
                    if !self.grid_sel.contains(&c.id) {
                        self.grid_sel = [c.id].into();
                        self.grid_anchor = Some(c.id);
                    }
                    let order: Vec<u64> = pages
                        .iter()
                        .map(|p| p.id)
                        .filter(|id| self.grid_sel.contains(id))
                        .collect();
                    self.grid_drag = Some(order);
                }
                let sel = self.grid_sel.contains(&c.id);
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(3), Color32::from_gray(16));
                let made = if self.grid_photos {
                    None
                } else {
                    self.made_textures(c)
                };
                match (made, self.pages_tex.get(&c.id)) {
                    (Some(texs), _) => draw_side_by_side(ui.painter(), rect.shrink(4.0), &texs),
                    (None, Some(t)) => {
                        let tex = if w > 260.0 { &t.display } else { &t.thumb };
                        let r = fit_rect(rect, tex.resolution_vec2());
                        ui.painter().image(tex.id(), r, uv_full(), Color32::WHITE);
                    }
                    (None, None) => {
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "…",
                            egui::FontId::proportional(18.0),
                            pal.grid_label,
                        );
                    }
                }
                self.made_dot(ui.painter(), rect, c, pal);
                if sel {
                    ui.painter().rect_stroke(
                        rect.expand(3.0),
                        CornerRadius::same(4),
                        Stroke::new(3.0, pal.selection),
                        egui::StrokeKind::Outside,
                    );
                } else if resp.hovered() {
                    ui.painter().rect_stroke(
                        rect.expand(2.0),
                        CornerRadius::same(4),
                        Stroke::new(1.5, pal.grid_label),
                        egui::StrokeKind::Outside,
                    );
                }
                if resp.double_clicked() {
                    self.open_page(c.id);
                } else if resp.clicked() {
                    if mods.shift
                        && let Some(a) = self.grid_anchor
                        && let Some(ai) = pages.iter().position(|p| p.id == a)
                    {
                        let (lo, hi) = (ai.min(i), ai.max(i));
                        self.grid_sel.extend(pages[lo..=hi].iter().map(|p| p.id));
                    } else if mods.command {
                        if !self.grid_sel.remove(&c.id) {
                            self.grid_sel.insert(c.id);
                        }
                        self.grid_anchor = Some(c.id);
                    } else {
                        self.grid_sel = [c.id].into();
                        self.grid_anchor = Some(c.id);
                    }
                }
                let group: Vec<u64> = self.grid_sel.iter().copied().collect();
                resp.on_hover_text(
                    "Double-click to open · Drag to move it (with the others selected) · \
                     Right-click: reshoot, pages in the shot, remove…",
                )
                .context_menu(|ui| self.shot_menu(ui, c, &group));
                egui::Frame::new()
                    .fill(pal.pill_bg)
                    .corner_radius(4)
                    .inner_margin(egui::Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let mut checked = sel;
                            if ui
                                .checkbox(&mut checked, format!("Shot {}", i + 1))
                                .changed()
                            {
                                if checked {
                                    self.grid_sel.insert(c.id);
                                } else {
                                    self.grid_sel.remove(&c.id);
                                }
                                self.grid_anchor = Some(c.id);
                            }
                            if let Some((a, b)) = self.grid_ranges.get(i).copied().flatten() {
                                ui.label(
                                    RichText::new(if a == b {
                                        format!("page {a}")
                                    } else {
                                        format!("pages {a}–{b}")
                                    })
                                    .small()
                                    .color(pal.pill_text),
                                )
                                .on_hover_text(
                                    "Where this shot's pages fall in the book (and the PDF)",
                                );
                            }
                            if !c.replaced.is_empty() {
                                ui.label(
                                    RichText::new(format!("↻ reshot {}×", c.replaced.len()))
                                        .small()
                                        .color(pal.busy),
                                );
                            }
                            match self.made_of(c) {
                                Made::Done => {}
                                Made::Making => {
                                    ui.label(RichText::new("making…").small().color(pal.busy));
                                }
                                Made::Waiting => {
                                    ui.label(
                                        RichText::new("waiting").small().color(pal.grid_label),
                                    );
                                }
                                Made::Failed => {
                                    ui.label(RichText::new("failed").small().color(pal.error));
                                }
                            }
                            if self.insert_point() == Some(c.id) {
                                ui.label(RichText::new("insert point").small().color(pal.busy));
                            }
                        })
                    });
            });
        });
    }

    /// The right-click menu of a shot's thumbnail (strip and All pages):
    /// the shot's own actions. `group`: the selected shots it belongs to in
    /// All pages (Remove takes them all), else just this one.
    pub(crate) fn shot_menu(&mut self, ui: &mut egui::Ui, c: &Capture, group: &[u64]) {
        let no = self
            .project
            .as_ref()
            .and_then(|p| p.index_of(c.id))
            .map_or(0, |i| i + 1);
        ui.label(RichText::new(format!("Shot {no}")).strong());
        if ui
            .button("Open")
            .on_hover_text("Show it large; new shots then go after it")
            .clicked()
        {
            self.open_page(c.id);
            ui.close();
        }
        if ui
            .add_enabled(
                self.pending.is_none() && self.streaming(),
                egui::Button::new("↻ Reshoot"),
            )
            .on_hover_text("Take this shot again; the earlier photo is kept")
            .on_disabled_hover_text("The camera is not ready")
            .clicked()
        {
            self.reshoot(c.id);
            ui.close();
        }
        // Moving: this shot, or the selected shots it is one of.
        let block: Vec<u64> = if group.len() > 1 && group.contains(&c.id) {
            group.to_vec()
        } else {
            vec![c.id]
        };
        let all = self.page_ids();
        let places: Vec<usize> = all
            .iter()
            .enumerate()
            .filter(|(_, id)| block.contains(id))
            .map(|(i, _)| i)
            .collect();
        let (first, last) = (places[0], *places.last().unwrap());
        let them = if block.len() == 1 {
            "this shot"
        } else {
            "the selected shots"
        };
        if ui
            .add_enabled(first > 0, egui::Button::new("‹ Move earlier"))
            .on_hover_text(format!(
                "Move {them} one place towards the start (more moves: All pages, select, Move … to)"
            ))
            .clicked()
        {
            self.move_shots(&block, first - 1);
            ui.close();
        }
        if ui
            .add_enabled(last + 1 < all.len(), egui::Button::new("Move later ›"))
            .on_hover_text(format!("Move {them} one place towards the end"))
            .clicked()
        {
            self.move_shots(&block, first + 1);
            ui.close();
        }
        ui.menu_button("Pages in this shot", |ui| {
            for s in Split::ALL {
                if ui
                    .add(egui::Button::selectable(
                        c.split == s,
                        self.split_label(c, s),
                    ))
                    .on_hover_text(s.hint())
                    .clicked()
                {
                    self.put_split(&[c.id], s, false);
                    ui.close();
                }
            }
        });
        if ui
            .button("Show in folder")
            .on_hover_text("The project's captures folder, with this shot's photo")
            .clicked()
        {
            if let Some(p) = &self.project {
                open_path(p.dir.join("captures"));
            }
            ui.close();
        }
        ui.separator();
        let ids: Vec<u64> = if group.len() > 1 && group.contains(&c.id) {
            group.to_vec()
        } else {
            vec![c.id]
        };
        let label = if ids.len() == 1 {
            "Remove shot".to_string()
        } else {
            format!("Remove {} selected shots", ids.len())
        };
        if ui
            .button(label)
            .on_hover_text("Take out of the book. Files move to captures/removed/ — Undo remove is at the top.")
            .clicked()
        {
            self.remove_shots(&ids);
            ui.close();
        }
    }
}
