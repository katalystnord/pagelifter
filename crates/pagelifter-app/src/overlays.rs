//! What is drawn over a page: ruler, crop, outline and spine handles.

use super::*;

/// What a crop drag moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CropHandle {
    Move,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl CropHandle {
    pub(crate) const ALL: [CropHandle; 9] = [
        CropHandle::Move,
        CropHandle::Left,
        CropHandle::Right,
        CropHandle::Top,
        CropHandle::Bottom,
        CropHandle::TopLeft,
        CropHandle::TopRight,
        CropHandle::BottomLeft,
        CropHandle::BottomRight,
    ];

    /// Which edges it moves: (left, top, right, bottom).
    pub(crate) fn edges(self) -> [bool; 4] {
        use CropHandle::*;
        match self {
            Move => [true; 4],
            Left => [true, false, false, false],
            Right => [false, false, true, false],
            Top => [false, true, false, false],
            Bottom => [false, false, false, true],
            TopLeft => [true, true, false, false],
            TopRight => [false, true, true, false],
            BottomLeft => [true, false, false, true],
            BottomRight => [false, false, true, true],
        }
    }

    /// Its grab area on the crop rectangle `r` (screen).
    pub(crate) fn area(self, r: Rect) -> Rect {
        use CropHandle::*;
        let g = 9.0;
        let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
        let span = |a: f32, z: f32| (a + g, z - g);
        let (x0, x1) = span(l, rt);
        let (y0, y1) = span(t, b);
        let rr =
            |a: f32, b: f32, c: f32, d: f32| Rect::from_min_max(Pos2::new(a, b), Pos2::new(c, d));
        match self {
            Move => rr(x0, y0, x1, y1),
            Left => rr(l - g, y0, l + g, y1),
            Right => rr(rt - g, y0, rt + g, y1),
            Top => rr(x0, t - g, x1, t + g),
            Bottom => rr(x0, b - g, x1, b + g),
            TopLeft => Rect::from_center_size(r.left_top(), Vec2::splat(2.0 * g)),
            TopRight => Rect::from_center_size(r.right_top(), Vec2::splat(2.0 * g)),
            BottomLeft => Rect::from_center_size(r.left_bottom(), Vec2::splat(2.0 * g)),
            BottomRight => Rect::from_center_size(r.right_bottom(), Vec2::splat(2.0 * g)),
        }
    }

    pub(crate) fn cursor(self) -> egui::CursorIcon {
        use CropHandle::*;
        use egui::CursorIcon as C;
        match self {
            Move => C::Move,
            Left | Right => C::ResizeHorizontal,
            Top | Bottom => C::ResizeVertical,
            TopLeft | BottomRight => C::ResizeNwSe,
            TopRight | BottomLeft => C::ResizeNeSw,
        }
    }
}

/// `c` dragged by `d` (page fractions) with handle `h`: kept inside the page
/// and at least 5 % in each direction.
pub(crate) fn drag_crop(c: pagelifter_core::Crop, h: CropHandle, d: Vec2) -> pagelifter_core::Crop {
    let [ml, mt, mr, mb] = h.edges();
    let mut n = c;
    if h == CropHandle::Move {
        let dx = d.x.clamp(-c[0], 1.0 - c[2]);
        let dy = d.y.clamp(-c[1], 1.0 - c[3]);
        return [c[0] + dx, c[1] + dy, c[2] + dx, c[3] + dy];
    }
    let min = 0.05;
    if ml {
        n[0] = (c[0] + d.x).clamp(0.0, c[2] - min);
    }
    if mr {
        n[2] = (c[2] + d.x).clamp(c[0] + min, 1.0);
    }
    if mt {
        n[1] = (c[1] + d.y).clamp(0.0, c[3] - min);
    }
    if mb {
        n[3] = (c[3] + d.y).clamp(c[1] + min, 1.0);
    }
    n
}

/// A crop of size `size` (fractions) centred on `centre`, moved to lie
/// inside the page (and no bigger than it).
pub(crate) fn crop_centred(centre: [f32; 2], size: [f32; 2]) -> pagelifter_core::Crop {
    let (w, h) = (size[0].min(1.0), size[1].min(1.0));
    let x0 = (centre[0] - w / 2.0).clamp(0.0, 1.0 - w);
    let y0 = (centre[1] - h / 2.0).clamp(0.0, 1.0 - h);
    [x0, y0, x0 + w, y0 + h]
}

/// A handle on the page outline (Edit outline, in Original).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutlineHandle {
    TopLeft,
    TopRight,
    BottomRight,
    BottomLeft,
    Left,
    Right,
    Top,
    Bottom,
}

impl OutlineHandle {
    pub(crate) const ALL: [OutlineHandle; 8] = [
        OutlineHandle::Left,
        OutlineHandle::Right,
        OutlineHandle::Top,
        OutlineHandle::Bottom,
        OutlineHandle::TopLeft,
        OutlineHandle::TopRight,
        OutlineHandle::BottomRight,
        OutlineHandle::BottomLeft,
    ];

    pub(crate) fn hint(self) -> &'static str {
        match self {
            OutlineHandle::Left | OutlineHandle::Right => {
                "Drag sideways to move this outer edge of the page"
            }
            OutlineHandle::Top | OutlineHandle::Bottom => {
                "Drag up or down to move this whole edge (its curve is kept)"
            }
            _ => {
                "Drag to put this corner where the page's corner is: it moves on its own, \
                 the other corners stay"
            }
        }
    }

    pub(crate) fn cursor(self) -> egui::CursorIcon {
        use egui::CursorIcon as C;
        match self {
            OutlineHandle::Left | OutlineHandle::Right => C::ResizeHorizontal,
            OutlineHandle::Top | OutlineHandle::Bottom => C::ResizeVertical,
            OutlineHandle::TopLeft | OutlineHandle::BottomRight => C::ResizeNwSe,
            OutlineHandle::TopRight | OutlineHandle::BottomLeft => C::ResizeNeSw,
        }
    }
}

/// How far (screen px) the spine line runs past the pages' edges, to its
/// grips.
pub(crate) const SPINE_GRIP: f32 = 16.0;

/// The outline (corners from top left, clockwise) and spine (top, bottom)
/// last drawn on a capture, in capture pixels as shot.
#[derive(Clone, Debug)]
pub(crate) struct ShapeShown {
    pub(crate) id: u64,
    pub(crate) corners: [[f32; 2]; 4],
    pub(crate) spine: Option<[[f32; 2]; 2]>,
}

/// A draft's first shape: the outline as it stands, with what of it was
/// put by hand before.
fn draft_from(
    c: &Capture,
    corners: [[f32; 2]; 4],
    g: &pagelifter_pages::Spread,
) -> crate::outline_draft::Shape {
    crate::outline_draft::Shape {
        corners,
        put: std::array::from_fn(|i| c.outline.is_some_and(|o| o.corners[i].is_some())),
        refound: [false; 4],
        spine: g.spine.map(|s| s.map(|p| g.to_raw(p))),
        spine_put: c.spine.is_some(),
    }
}

/// What of the spine is dragged: one of its ends (by its grip), or the
/// whole line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpinePart {
    Top,
    Bottom,
    Line,
}

impl SpinePart {
    fn hint(self) -> &'static str {
        match self {
            SpinePart::Top | SpinePart::Bottom => {
                "Drag sideways to move this end of the spine on its own: the pages are \
                 split along the line between its ends"
            }
            SpinePart::Line => {
                "The spine: where the spread is split into its two pages. Drag it \
                 sideways to move it whole, or drag a grip to move one end"
            }
        }
    }
}

impl PageLifterApp {
    /// The ruler overlay on the image as shot: a mm grid on the mat seen
    /// through the calibration, rulers along the top and left, the cursor's
    /// position, and the measuring line.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_ruler(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        full: Rect,
        img_rect: Rect,
        map: &ruler::MatMap,
        resp: &egui::Response,
        measuring: bool,
        pal: &Palette,
    ) {
        let k = img_rect.width() as f64 / map.width;
        let scr = |mm: [f64; 2]| {
            let p = map.to_px(mm);
            Pos2::new(
                img_rect.min.x + (p[0] * k) as f32,
                img_rect.min.y + (p[1] * k) as f32,
            )
        };
        let mm_of = |p: Pos2| {
            map.to_mm([
                (p.x - img_rect.min.x) as f64 / k,
                (p.y - img_rect.min.y) as f64 / k,
            ])
        };
        let vis = img_rect.intersect(full.shrink(2.0));
        if !vis.is_positive() {
            return;
        }
        let clip = painter.with_clip_rect(vis);
        let (lo, hi) = map.extent();
        // Screen px per mm (at the centre) → which ticks are legible.
        let c = mm_of(vis.center());
        let px_mm = (scr([c[0] + 10.0, c[1]]) - scr(c)).length() / 10.0;
        let step = if px_mm >= 6.0 {
            1
        } else if px_mm >= 1.5 {
            5
        } else {
            10
        };
        let col = pal.selection;
        let alpha = |a: u8| Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), a);
        let weight = |v: i64| {
            if v % 100 == 0 {
                (1.6, alpha(200))
            } else if v % 50 == 0 {
                (1.2, alpha(150))
            } else if v % 10 == 0 {
                (1.0, alpha(110))
            } else if v % 5 == 0 {
                (0.8, alpha(60))
            } else {
                (0.6, alpha(40))
            }
        };
        let grid_step = step.max(if px_mm >= 6.0 { 1 } else { 10 });
        let (x0, x1) = (lo[0].floor() as i64, hi[0].ceil() as i64);
        let (y0, y1) = (lo[1].floor() as i64, hi[1].ceil() as i64);
        let first = |a: i64, s: i64| a.div_euclid(s) * s;
        let mut v = first(x0, grid_step);
        while v <= x1 {
            let (w, cl) = weight(v);
            clip.line_segment(
                [scr([v as f64, lo[1]]), scr([v as f64, hi[1]])],
                Stroke::new(w, cl),
            );
            v += grid_step;
        }
        let mut v = first(y0, grid_step);
        while v <= y1 {
            let (w, cl) = weight(v);
            clip.line_segment(
                [scr([lo[0], v as f64]), scr([hi[0], v as f64])],
                Stroke::new(w, cl),
            );
            v += grid_step;
        }

        // Rulers: where the grid lines cross the visible image's top and
        // left edges.
        const BAND: f32 = 20.0;
        let top = Rect::from_min_size(vis.min, Vec2::new(vis.width(), BAND));
        let left = Rect::from_min_size(
            vis.min + Vec2::new(0.0, BAND),
            Vec2::new(BAND + 8.0, vis.height() - BAND),
        );
        painter.rect_filled(top, 0.0, pal.pill_bg);
        painter.rect_filled(left, 0.0, pal.pill_bg);
        let text = pal.pill_text;
        let font = egui::FontId::proportional(10.0);
        let label_every = if px_mm * 10.0 >= 28.0 {
            10
        } else if px_mm * 50.0 >= 28.0 {
            50
        } else {
            100
        };
        let tick = |v: i64| {
            if v % 10 == 0 {
                9.0
            } else if v % 5 == 0 {
                6.0
            } else {
                3.5
            }
        };
        let to = |p: Pos2| [p.x, p.y];
        let mut v = first(x0, step);
        while v <= x1 {
            let (a, b) = (to(scr([v as f64, lo[1]])), to(scr([v as f64, hi[1]])));
            if let Some(x) = ruler::cross_y(a, b, top.bottom())
                && x > top.left() + BAND + 8.0
                && x < top.right()
            {
                painter.line_segment(
                    [
                        Pos2::new(x, top.bottom()),
                        Pos2::new(x, top.bottom() - tick(v)),
                    ],
                    Stroke::new(1.0, text),
                );
                if v % label_every == 0 {
                    painter.text(
                        Pos2::new(x + 2.0, top.top() + 1.0),
                        egui::Align2::LEFT_TOP,
                        format!("{}", v / 10),
                        font.clone(),
                        text,
                    );
                }
            }
            v += step;
        }
        let mut v = first(y0, step);
        while v <= y1 {
            let (a, b) = (to(scr([lo[0], v as f64])), to(scr([hi[0], v as f64])));
            if let Some(y) = ruler::cross_x(a, b, left.right())
                && y > left.top()
                && y < left.bottom()
            {
                painter.line_segment(
                    [
                        Pos2::new(left.right(), y),
                        Pos2::new(left.right() - tick(v), y),
                    ],
                    Stroke::new(1.0, text),
                );
                if v % label_every == 0 {
                    painter.text(
                        Pos2::new(left.left() + 2.0, y + 1.0),
                        egui::Align2::LEFT_TOP,
                        format!("{}", v / 10),
                        font.clone(),
                        text,
                    );
                }
            }
            v += step;
        }
        painter.text(
            top.left_center() + Vec2::new(3.0, 0.0),
            egui::Align2::LEFT_CENTER,
            "cm",
            font.clone(),
            text,
        );

        // Measuring: a drag draws the line (kept in mat mm).
        if measuring {
            if resp.drag_started()
                && let Some(p) = resp.interact_pointer_pos()
            {
                let a = mm_of(p);
                self.measure = Some((a, a));
            }
            if resp.dragged()
                && let (Some(p), Some((a, _))) = (resp.interact_pointer_pos(), self.measure)
            {
                self.measure = Some((a, mm_of(p)));
            }
        }
        if let Some((a, b)) = self.measure
            && self.measure_mode
        {
            let (pa, pb) = (scr(a), scr(b));
            let line = Stroke::new(2.0, pal.busy);
            clip.line_segment([pa, pb], line);
            for p in [pa, pb] {
                clip.circle_filled(p, 3.5, pal.busy);
            }
            let d = (b[0] - a[0]).hypot(b[1] - a[1]);
            if d > 0.5 {
                let g = painter.layout_no_wrap(
                    format!("{d:.1} mm"),
                    egui::FontId::proportional(14.0),
                    pal.pill_text,
                );
                let at = pa.lerp(pb, 0.5) + Vec2::new(8.0, -g.size().y - 6.0);
                painter.rect_filled(
                    Rect::from_min_size(at, g.size()).expand2(Vec2::new(6.0, 3.0)),
                    4.0,
                    pal.pill_bg,
                );
                painter.galley(at, g, pal.pill_text);
            }
        }

        // The cursor: markers on the rulers and its position on the mat.
        if let Some(p) = resp.hover_pos().filter(|p| vis.contains(*p)) {
            painter.line_segment(
                [Pos2::new(p.x, top.top()), Pos2::new(p.x, top.bottom())],
                Stroke::new(1.5, pal.busy),
            );
            painter.line_segment(
                [Pos2::new(left.left(), p.y), Pos2::new(left.right(), p.y)],
                Stroke::new(1.5, pal.busy),
            );
            let m = mm_of(p);
            let g = painter.layout_no_wrap(
                format!("{:.0}, {:.0} mm on the mat", m[0], m[1]),
                egui::FontId::proportional(12.0),
                pal.pill_text,
            );
            let at = p + Vec2::new(16.0, 16.0);
            painter.rect_filled(
                Rect::from_min_size(at, g.size()).expand2(Vec2::new(5.0, 2.0)),
                4.0,
                pal.pill_bg,
            );
            painter.galley(at, g, pal.pill_text);
        }
        let _ = ui;
    }

    /// On flattened page `i` of `c` (drawn at `on`): its crop (dimmed
    /// outside), the reference page's outline, and in Crop mode the handles.
    pub(crate) fn crop_overlay(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        c: &Capture,
        i: usize,
        on: Rect,
        pal: &Palette,
    ) {
        let saved = c.crops.get(i).copied().flatten();
        let live = match self.crop_drag {
            Some((id, k, cr, _)) if id == c.id && k == i => Some(cr),
            _ => saved,
        };
        let to_screen = |f: pagelifter_core::Crop| {
            Rect::from_min_max(
                on.min + Vec2::new(f[0] * on.width(), f[1] * on.height()),
                on.min + Vec2::new(f[2] * on.width(), f[3] * on.height()),
            )
        };
        let mm = self.page_mm(c).and_then(|v| v.get(i).copied());
        // Shown while the shot is made again (the previous result): not to
        // be cropped, as its size is about to change.
        let stale = self.flat_pages(c.id).is_none();
        // A whole spread: the spine marked, so one box round both pages
        // reads as such.
        if let Some(f) = self
            .proc_of(c)
            .and_then(|s| s.pages())
            .and_then(|p| p.pages.get(i))
            .and_then(|p| p.seam.map(|x| x as f32 / p.width.max(1) as f32))
        {
            let x = on.min.x + f * on.width();
            painter.extend(egui::Shape::dashed_line(
                &[Pos2::new(x, on.top()), Pos2::new(x, on.bottom())],
                Stroke::new(1.5, pal.ok),
                8.0,
                6.0,
            ));
            if self.crop_edit {
                pill(
                    painter,
                    Pos2::new(x, on.bottom() - 16.0),
                    "Spine",
                    12.0,
                    pal,
                );
            }
        }
        let dim = Color32::from_black_alpha(if self.crop_edit { 150 } else { 110 });
        let shade = |r: Rect| {
            for part in [
                Rect::from_min_max(on.min, Pos2::new(on.right(), r.top())),
                Rect::from_min_max(Pos2::new(on.left(), r.bottom()), on.max),
                Rect::from_min_max(
                    Pos2::new(on.left(), r.top()),
                    Pos2::new(r.left(), r.bottom()),
                ),
                Rect::from_min_max(
                    Pos2::new(r.right(), r.top()),
                    Pos2::new(on.right(), r.bottom()),
                ),
            ] {
                if part.is_positive() {
                    painter.rect_filled(part, 0.0, dim);
                }
            }
        };
        let crop = live.unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let r = to_screen(crop);
        if live.is_some() {
            shade(r);
        }
        // The reference page's size, centred on this page's crop.
        if self.show_reference
            && let Some(rf) = self.project.as_ref().and_then(|p| p.file.reference)
            && !(rf.capture == c.id && rf.page == i)
            && let Some(m) = mm
        {
            let size = [rf.size_mm[0] / m[0], rf.size_mm[1] / m[1]];
            let centre = [(crop[0] + crop[2]) / 2.0, (crop[1] + crop[3]) / 2.0];
            let f = [
                centre[0] - size[0] / 2.0,
                centre[1] - size[1] / 2.0,
                centre[0] + size[0] / 2.0,
                centre[1] + size[1] / 2.0,
            ];
            let rr = to_screen(f);
            let pts = [
                rr.left_top(),
                rr.right_top(),
                rr.right_bottom(),
                rr.left_bottom(),
                rr.left_top(),
            ];
            for w in pts.windows(2) {
                painter.extend(egui::Shape::dashed_line(
                    &[w[0], w[1]],
                    Stroke::new(1.6, pal.busy),
                    8.0,
                    5.0,
                ));
            }
            painter.text(
                rr.left_bottom() + Vec2::new(4.0, -4.0),
                egui::Align2::LEFT_BOTTOM,
                format!("Reference {:.0} × {:.0} mm", rf.size_mm[0], rf.size_mm[1]),
                egui::FontId::proportional(12.0),
                pal.busy,
            );
        }
        if !self.crop_edit || stale {
            if live.is_some() {
                painter.rect_stroke(
                    r,
                    0.0,
                    Stroke::new(1.0, pal.selection),
                    egui::StrokeKind::Middle,
                );
            }
            return;
        }
        painter.rect_stroke(
            r,
            0.0,
            Stroke::new(2.0, pal.selection),
            egui::StrokeKind::Middle,
        );
        for h in CropHandle::ALL.iter().skip(5) {
            painter.rect_filled(
                Rect::from_center_size(h.area(r).center(), Vec2::splat(9.0)),
                1.0,
                pal.selection,
            );
        }
        if let Some(m) = mm {
            let label = format!(
                "{:.0} × {:.0} mm",
                (crop[2] - crop[0]) * m[0],
                (crop[3] - crop[1]) * m[1]
            );
            let g = painter.layout_no_wrap(label, egui::FontId::proportional(13.0), pal.pill_text);
            let at = r.center_top() + Vec2::new(-g.size().x / 2.0, 6.0);
            painter.rect_filled(
                Rect::from_min_size(at, g.size()).expand2(Vec2::new(6.0, 2.0)),
                4.0,
                pal.pill_bg,
            );
            painter.galley(at, g, pal.pill_text);
        }
        // Corners first: they win where they overlap the edges.
        for h in CropHandle::ALL.iter().rev() {
            let resp = ui.interact(
                h.area(r),
                ui.scope_id().with(("crop", c.id, i, *h as u8)),
                Sense::drag(),
            );
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(h.cursor());
            }
            if resp.drag_started() {
                self.crop_drag = Some((c.id, i, crop, *h));
            }
            if resp.dragged()
                && let Some((id, k, cr, hh)) = self.crop_drag
                && id == c.id
                && k == i
                && hh == *h
            {
                let d = resp.drag_delta() / on.size();
                self.crop_drag = Some((id, k, drag_crop(cr, hh, d), hh));
            }
            if resp.drag_stopped()
                && let Some((id, k, cr, _)) = self.crop_drag.take()
            {
                let full = cr[0] <= 0.001 && cr[1] <= 0.001 && cr[2] >= 0.999 && cr[3] >= 0.999;
                self.set_crop(id, k, (!full).then_some(cr));
            }
        }
    }

    /// In Original: handles on the outline's four corners, always (they
    /// are what the outline is corrected by, so they are on show); with
    /// Edit outline also in the middle of each edge. Where one is let go
    /// corrects the outline.
    pub(crate) fn outline_handles(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        full: Rect,
        img_rect: Rect,
        c: &Capture,
        pal: &Palette,
    ) {
        let all = self.outline_edit;
        let Some(g) = self
            .proc_of(c)
            .and_then(|s| s.pages())
            .and_then(|p| p.geometry.clone())
        else {
            return;
        };
        let (Some(first), Some(last)) = (g.pages.first(), g.pages.last()) else {
            return;
        };
        if g.pages
            .iter()
            .any(|p| p.top.is_empty() || p.bottom.is_empty())
        {
            return;
        }
        let k = img_rect.width() / c.width as f32;
        let at = |p: &[f32; 2]| {
            let q = g.to_raw(*p);
            img_rect.min + Vec2::new(q[0], q[1]) * k
        };
        let ends = |v: &Vec<[f32; 2]>| (at(&v[0]), at(&v[v.len() - 1]));
        let (tl, _) = ends(&first.top);
        let (bl, _) = ends(&first.bottom);
        let (_, tr) = ends(&last.top);
        let (_, br) = ends(&last.bottom);
        // A draft being drawn stands in for what was found.
        let draft = self.drafts.get(&c.id).map(|d| d.shape);
        let on = |p: [f32; 2]| img_rect.min + Vec2::new(p[0], p[1]) * k;
        let [tl, tr, br, bl] = draft.map_or([tl, tr, br, bl], |s| s.corners.map(on));
        let mid_of = |v: &Vec<[f32; 2]>| at(&v[v.len() / 2]);
        let (tm, bm) = match (&g.spine, g.pages.len()) {
            (Some([t, b]), 2) => (at(t), at(b)),
            _ => (mid_of(&first.top), mid_of(&first.bottom)),
        };
        let (tm, bm) = match draft {
            Some(_) => (tl + (tr - tl) / 2.0, bl + (br - bl) / 2.0),
            None => (tm, bm),
        };
        let corners = [tl, tr, br, bl];
        let raw = |p: Pos2| {
            let v = (p - img_rect.min) / k;
            [v.x, v.y]
        };
        // Kept on show while the pages are made again.
        let spine_shown = self
            .shape_shown
            .as_ref()
            .filter(|s| s.id == c.id)
            .and_then(|s| s.spine);
        self.shape_shown = Some(ShapeShown {
            id: c.id,
            corners: corners.map(raw),
            spine: spine_shown,
        });
        self.outline_on_screen = vec![
            tl + (bl - tl) / 2.0,
            tr + (br - tr) / 2.0,
            tm,
            bm,
            tl,
            tr,
            br,
            bl,
        ];
        let place = |h: OutlineHandle| match h {
            OutlineHandle::TopLeft => tl,
            OutlineHandle::TopRight => tr,
            OutlineHandle::BottomRight => br,
            OutlineHandle::BottomLeft => bl,
            OutlineHandle::Left => tl + (bl - tl) / 2.0,
            OutlineHandle::Right => tr + (br - tr) / 2.0,
            OutlineHandle::Top => tm,
            OutlineHandle::Bottom => bm,
        };
        // Across the spread on screen, and down it.
        let (s, co) = g.angle_deg.to_radians().sin_cos();
        let (across, down) = (Vec2::new(co, s), Vec2::new(-s, co));
        let live = match self.outline_drag {
            Some((id, h, d)) if id == c.id => Some((h, d)),
            _ => None,
        };
        // Which corners a handle moves, and by how much (a corner on its
        // own; an edge's middle moves its two corners, square to it).
        let moves = |h: OutlineHandle, d: Vec2| -> Vec<(usize, Vec2)> {
            let (dx, dy) = (across * d.dot(across), down * d.dot(down));
            match h {
                OutlineHandle::TopLeft => vec![(0, d)],
                OutlineHandle::TopRight => vec![(1, d)],
                OutlineHandle::BottomRight => vec![(2, d)],
                OutlineHandle::BottomLeft => vec![(3, d)],
                OutlineHandle::Left => vec![(0, dx), (3, dx)],
                OutlineHandle::Right => vec![(1, dx), (2, dx)],
                OutlineHandle::Top => vec![(0, dy), (1, dy)],
                OutlineHandle::Bottom => vec![(2, dy), (3, dy)],
            }
        };
        // The outline as it will be: corners moved by the handle held.
        if let Some((h, d)) = live {
            self.drag_point = Some(place(h) + d);
            let mut q = corners;
            for (i, m) in moves(h, d) {
                q[i] += m;
            }
            let clip = painter.with_clip_rect(full);
            for i in 0..4 {
                clip.extend(egui::Shape::dashed_line(
                    &[q[i], q[(i + 1) % 4]],
                    Stroke::new(2.0, pal.busy),
                    8.0,
                    5.0,
                ));
            }
        }
        // The draft as it stands: straight from corner to corner.
        if draft.is_some() && live.is_none() {
            painter.with_clip_rect(full).add(egui::Shape::closed_line(
                corners.to_vec(),
                Stroke::new(2.0, pal.selection),
            ));
        }
        // Named once, at the first corner, as the spine is.
        if !all && draft.is_none() && live.is_none() && full.contains(tl) {
            pill(
                &painter.with_clip_rect(full),
                tl - down * 24.0 + across * 40.0,
                "Corner · drag to correct the outline",
                13.0,
                pal,
            );
        }
        let corner = |h: OutlineHandle| {
            matches!(
                h,
                OutlineHandle::TopLeft
                    | OutlineHandle::TopRight
                    | OutlineHandle::BottomRight
                    | OutlineHandle::BottomLeft
            )
        };
        for h in OutlineHandle::ALL.into_iter().filter(|&h| all || corner(h)) {
            let moved = match live {
                Some((hh, d)) if hh == h => d,
                _ => Vec2::ZERO,
            };
            let p = place(h) + moved;
            let r = Rect::from_center_size(p, Vec2::splat(18.0));
            if !full.intersects(r) {
                continue;
            }
            painter.rect_filled(
                Rect::from_center_size(p, Vec2::splat(11.0)),
                2.0,
                pal.selection,
            );
            painter.rect_stroke(
                Rect::from_center_size(p, Vec2::splat(11.0)),
                2.0,
                Stroke::new(1.5, Color32::WHITE),
                egui::StrokeKind::Outside,
            );
            let resp = ui
                .interact(
                    r,
                    ui.scope_id().with(("outline", c.id, h as u8)),
                    Sense::drag(),
                )
                .on_hover_text(h.hint());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(h.cursor());
            }
            if resp.drag_started() {
                self.outline_drag = Some((c.id, h, Vec2::ZERO));
            }
            if resp.dragged()
                && let Some((id, hh, d)) = self.outline_drag
                && id == c.id
                && hh == h
            {
                self.outline_drag = Some((id, hh, d + resp.drag_delta()));
            }
            if resp.drag_stopped()
                && let Some((id, hh, d)) = self.outline_drag.take()
                && id == c.id
                && hh == h
                && d.length() > 2.0
            {
                // Each corner moved is put where it was let go, in capture
                // pixels as shot; the pages are made when the draft is done.
                let moved: Vec<(usize, [f32; 2])> = moves(h, d)
                    .into_iter()
                    .map(|(i, m)| (i, raw(corners[i] + m)))
                    .collect();
                let now = draft_from(c, corners.map(raw), &g);
                self.change_draft(c.id, now, true, |s| {
                    for (i, p) in moved {
                        s.corners[i] = p;
                        s.put[i] = true;
                        s.refound[i] = false;
                    }
                });
            }
        }
    }

    /// In Original: the spine's two ends can each be dragged sideways on
    /// their own by their grips, or the whole line at once; where they are
    /// let go becomes the spine (put by hand).
    pub(crate) fn spine_handle(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        full: Rect,
        img_rect: Rect,
        c: &Capture,
        pal: &Palette,
    ) {
        let Some(g) = self
            .proc_of(c)
            .and_then(|s| s.pages())
            .and_then(|p| p.geometry.clone())
        else {
            return;
        };
        let Some([t, b]) = g.spine else { return };
        let k = img_rect.width() / c.width as f32;
        let at = |p: &[f32; 2]| {
            let q = g.to_raw(*p);
            img_rect.min + Vec2::new(q[0], q[1]) * k
        };
        let on = |p: [f32; 2]| img_rect.min + Vec2::new(p[0], p[1]) * k;
        let draft = self.drafts.get(&c.id).and_then(|d| d.shape.spine);
        let (top, bot) = draft.map_or((at(&t), at(&b)), |[t, b]| (on(t), on(b)));
        let down = (bot - top).normalized();
        let grips = [top - down * SPINE_GRIP, bot + down * SPINE_GRIP];
        self.spine_on_screen = Some(top + (bot - top) / 2.0);
        self.spine_grips_on_screen = Some(grips);
        let raw = |q: Pos2| {
            let v = (q - img_rect.min) / k;
            [v.x, v.y]
        };
        if let Some(s) = self.shape_shown.as_mut().filter(|s| s.id == c.id) {
            s.spine = Some([raw(top), raw(bot)]);
        }
        // How far each end is dragged (top, bottom).
        let moved = match self.spine_drag {
            Some((id, part, d)) if id == c.id => match part {
                SpinePart::Top => [d, Vec2::ZERO],
                SpinePart::Bottom => [Vec2::ZERO, d],
                SpinePart::Line => [d, d],
            },
            _ => [Vec2::ZERO; 2],
        };
        // Sideways only: across the spread.
        let (s, co) = g.angle_deg.to_radians().sin_cos();
        let across = Vec2::new(co, s);
        // The line first: what is registered later wins where they overlap,
        // and the grips sit on the line.
        let areas = [
            (
                SpinePart::Line,
                Rect::from_two_pos(grips[0] + moved[0], grips[1] + moved[1])
                    .expand2(Vec2::new(8.0, 0.0)),
            ),
            (
                SpinePart::Top,
                Rect::from_center_size(grips[0] + moved[0], Vec2::splat(22.0)),
            ),
            (
                SpinePart::Bottom,
                Rect::from_center_size(grips[1] + moved[1], Vec2::splat(22.0)),
            ),
        ];
        for (part, area) in areas {
            let resp = ui.interact(
                area.intersect(full),
                ui.scope_id().with(("spine", c.id, part as u8)),
                Sense::drag(),
            );
            let resp = resp.on_hover_text(part.hint());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.drag_started() {
                self.spine_drag = Some((c.id, part, Vec2::ZERO));
            }
            if resp.dragged()
                && let Some((id, p, d)) = self.spine_drag
                && id == c.id
                && p == part
            {
                let step = resp.drag_delta().dot(across);
                self.spine_drag = Some((id, p, d + across * step));
            }
            if resp.drag_stopped()
                && let Some((id, p, d)) = self.spine_drag.take()
                && id == c.id
                && p == part
                && d.length() > 2.0
            {
                let (dt, db) = match part {
                    SpinePart::Top => (d, Vec2::ZERO),
                    SpinePart::Bottom => (Vec2::ZERO, d),
                    SpinePart::Line => (d, d),
                };
                let put = [raw(top + dt), raw(bot + db)];
                let ends = |v: &Vec<[f32; 2]>, last: bool| {
                    let p = if last { v.last() } else { v.first() };
                    p.map_or([0.0; 2], |p| g.to_raw(*p))
                };
                let (l, r) = (&g.pages[0], &g.pages[g.pages.len() - 1]);
                let corners = [
                    ends(&l.top, false),
                    ends(&r.top, true),
                    ends(&r.bottom, true),
                    ends(&l.bottom, false),
                ];
                self.change_draft(c.id, draft_from(c, corners, &g), false, |s| {
                    s.spine = Some(put);
                    s.spine_put = true;
                });
            }
        }
        // The draft's own line, where draw_outline draws the one found.
        if draft.is_some() && moved == [Vec2::ZERO; 2] {
            let clip = painter.with_clip_rect(full);
            clip.line_segment(grips, Stroke::new(3.0, pal.ok));
            for p in grips {
                clip.circle(p, 7.0, pal.ok, Stroke::new(1.5, Color32::WHITE));
            }
        }
        if moved != [Vec2::ZERO; 2] {
            // The magnifier goes over the end being moved (the middle for
            // the whole line).
            self.drag_point = Some(match self.spine_drag.map(|d| d.1) {
                Some(SpinePart::Top) => top + moved[0],
                Some(SpinePart::Bottom) => bot + moved[1],
                _ => top + (bot - top) / 2.0 + moved[0],
            });
            let clip = painter.with_clip_rect(full);
            let (a, z) = (grips[0] + moved[0], grips[1] + moved[1]);
            clip.line_segment([a, z], Stroke::new(3.0, pal.busy));
            for p in [a, z] {
                clip.circle(p, 7.0, pal.busy, Stroke::new(1.5, Color32::WHITE));
            }
        }
    }

    /// While a capture's pages are made again (after a correction by hand
    /// or a change of settings): the outline and spine last drawn on it,
    /// dashed, with what is happening, and the pointer busy over the image
    /// — instead of nothing at all for those seconds.
    pub(crate) fn while_remade(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        full: Rect,
        img_rect: Rect,
        c: &Capture,
        pal: &Palette,
    ) {
        let state = self.proc_of(c);
        let made = state
            .and_then(|s| s.pages())
            .is_some_and(|p| p.geometry.is_some());
        if made
            || matches!(
                state,
                Some(ProcState::Failed { .. } | ProcState::Done { .. })
            )
        {
            return;
        }
        if ui.rect_contains_pointer(img_rect.intersect(full)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Progress);
        }
        let Some(s) = self.shape_shown.as_ref().filter(|s| s.id == c.id) else {
            return;
        };
        let k = img_rect.width() / c.width as f32;
        let at = |p: [f32; 2]| img_rect.min + Vec2::new(p[0], p[1]) * k;
        let clip = painter.with_clip_rect(full);
        let q = s.corners.map(at);
        let line = Stroke::new(2.0, pal.busy);
        for i in 0..4 {
            clip.extend(egui::Shape::dashed_line(
                &[q[i], q[(i + 1) % 4]],
                line,
                8.0,
                5.0,
            ));
        }
        if let Some([t, b]) = s.spine {
            clip.extend(egui::Shape::dashed_line(&[at(t), at(b)], line, 8.0, 5.0));
        }
        let down = (q[3] - q[0]).normalized();
        pill(
            &clip,
            q[0] - down * 24.0 + Vec2::new(90.0, 0.0),
            "Making the pages again…",
            13.0,
            pal,
        );
    }

    /// Over the corner or spine end being dragged: the capture around it,
    /// four times larger, with a cross on the very point — to put it on
    /// the page's corner exactly at any zoom.
    pub(crate) fn loupe(
        &self,
        painter: &egui::Painter,
        full: Rect,
        img_rect: Rect,
        tex: egui::TextureId,
        at: Pos2,
        pal: &Palette,
    ) {
        const SIZE: f32 = 170.0;
        const ZOOM: f32 = 4.0;
        // Above and to the left of the point, so the hand does not cover
        // it; to the other side near the view's edge.
        let off = SIZE * 0.75;
        let mut centre = at - Vec2::splat(off);
        if centre.x - SIZE / 2.0 < full.min.x {
            centre.x = at.x + off;
        }
        if centre.y - SIZE / 2.0 < full.min.y {
            centre.y = at.y + off;
        }
        let r = Rect::from_center_size(centre, Vec2::splat(SIZE));
        let uv_of = |p: Pos2| {
            Pos2::new(
                (p.x - img_rect.min.x) / img_rect.width(),
                (p.y - img_rect.min.y) / img_rect.height(),
            )
        };
        let half = Vec2::splat(SIZE / ZOOM / 2.0);
        let uv = Rect::from_two_pos(uv_of(at - half), uv_of(at + half));
        let clip = painter.with_clip_rect(full);
        clip.rect_filled(r.expand(3.0), 4.0, pal.pill_bg);
        clip.image(tex, r, uv, Color32::WHITE);
        let cross = Stroke::new(1.5, pal.busy);
        clip.line_segment([r.center_top(), r.center_bottom()], cross);
        clip.line_segment([r.left_center(), r.right_center()], cross);
        clip.rect_stroke(
            r,
            2.0,
            Stroke::new(2.0, Color32::WHITE),
            egui::StrokeKind::Outside,
        );
        pill(
            &clip,
            r.center_bottom() + Vec2::new(0.0, 14.0),
            "×4",
            12.0,
            pal,
        );
    }

    /// On the capture as shot: what page processing found — each page's top
    /// and bottom edge, the spine, and a dozen of its flattening lines.
    pub(crate) fn draw_outline(
        &self,
        painter: &egui::Painter,
        full: Rect,
        img_rect: Rect,
        c: &Capture,
        pal: &Palette,
    ) {
        let Some(g) = self
            .proc_of(c)
            .and_then(|s| s.pages())
            .and_then(|p| p.geometry.clone())
        else {
            return;
        };
        let k = img_rect.width() / c.width as f32;
        // The geometry may be in the calibrated (rectified) frame.
        let at = |p: &[f32; 2]| {
            let q = g.to_raw(*p);
            img_rect.min + Vec2::new(q[0], q[1]) * k
        };
        let clip = painter.with_clip_rect(full);
        let edge = Stroke::new(2.0, pal.selection);
        // Each page's area tinted and named, as it will be cut out: on a
        // spread, what goes to which page is seen at a glance.
        let two = g.pages.len() == 2;
        for (i, p) in g.pages.iter().enumerate() {
            let mut mesh = egui::epaint::Mesh::default();
            let tint = pal
                .selection
                .gamma_multiply(if i % 2 == 0 { 0.10 } else { 0.18 });
            for (t, b) in p.top.iter().zip(&p.bottom) {
                mesh.colored_vertex(at(t), tint);
                mesh.colored_vertex(at(b), tint);
            }
            for j in 0..p.top.len().saturating_sub(1) as u32 {
                let v = 2 * j;
                mesh.add_triangle(v, v + 1, v + 2);
                mesh.add_triangle(v + 1, v + 3, v + 2);
            }
            clip.add(egui::Shape::mesh(mesh));
            if two {
                let m = p.top.len() / 2;
                let centre = at(&p.top[m]) + (at(&p.bottom[m]) - at(&p.top[m])) / 2.0;
                pill(&clip, centre, &format!("Page {}", i + 1), 18.0, pal);
            }
        }
        // Facing page: the other page was found but is left out (turned
        // away from the camera); shaded and named so it is not missed.
        for p in &g.left_out {
            let mut mesh = egui::epaint::Mesh::default();
            let tint = pal.error.gamma_multiply(0.22);
            for (t, b) in p.top.iter().zip(&p.bottom) {
                mesh.colored_vertex(at(t), tint);
                mesh.colored_vertex(at(b), tint);
            }
            for j in 0..p.top.len().saturating_sub(1) as u32 {
                let v = 2 * j;
                mesh.add_triangle(v, v + 1, v + 2);
                mesh.add_triangle(v + 1, v + 3, v + 2);
            }
            clip.add(egui::Shape::mesh(mesh));
            let m = p.top.len() / 2;
            let centre = at(&p.top[m]) + (at(&p.bottom[m]) - at(&p.top[m])) / 2.0;
            pill(&clip, centre, "Left out: turned away", 15.0, pal);
        }
        for p in &g.pages {
            clip.add(egui::Shape::line(p.top.iter().map(at).collect(), edge));
            clip.add(egui::Shape::line(p.bottom.iter().map(at).collect(), edge));
            for side in [0, p.top.len() - 1] {
                clip.line_segment([at(&p.top[side]), at(&p.bottom[side])], edge);
            }
            let step = (p.top.len() / 12).max(1);
            for (t, b) in p.top.iter().zip(&p.bottom).step_by(step) {
                clip.line_segment(
                    [at(t), at(b)],
                    Stroke::new(1.0, pal.selection.gamma_multiply(0.6)),
                );
            }
        }
        if let Some([t, b]) = &g.spine {
            // The divider: a heavy line past both ends of the pages, with a
            // grip at each end and its name — it is what splits the
            // spread, and it can be dragged.
            let (top, bot) = (at(t), at(b));
            let down = (bot - top).normalized();
            let (a, z) = (top - down * SPINE_GRIP, bot + down * SPINE_GRIP);
            clip.line_segment([a, z], Stroke::new(6.0, pal.pill_bg.gamma_multiply(0.6)));
            clip.line_segment([a, z], Stroke::new(3.0, pal.ok));
            for p in [a, z] {
                clip.circle(p, 7.0, pal.ok, Stroke::new(1.5, Color32::WHITE));
            }
            let by_hand = self.spine_of(c.id).is_some();
            let name = if by_hand {
                "Spine, put by hand · drag an end, or the line"
            } else {
                "Spine · drag an end, or the line"
            };
            pill(&clip, a - down * 20.0, name, 13.0, pal);
        }
        for s in &g.supports {
            clip.add(egui::Shape::closed_line(
                s.outline.iter().map(at).collect(),
                Stroke::new(2.0, pal.busy),
            ));
        }
    }
}
