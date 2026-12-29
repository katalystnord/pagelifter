//! Correcting a shot's outline and spine by hand: every move only changes a
//! draft drawn on the photo, at once; the pages are made again when the
//! draft is right (**Make the pages**).
//!
//! ⚑ Before (2026-12-29, David) each move made the pages again straight
//! away, from an outline still wrong at its other corners, and he waited for
//! every one. Now a corner put by hand is also used as a clue: the corners
//! not yet put are looked for again from it, in the background.

use super::*;
use pagelifter_core::{OutlineEdit, SpineEdit};

/// A corner not put by hand follows what is found again only when that lies
/// this far from where it was (share of the photo's width): the outline as
/// first found is finer, when it is right.
const REFOUND_FAR: f32 = 0.03;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shape {
    /// Capture pixels as shot, from top left, clockwise.
    pub(crate) corners: [[f32; 2]; 4],
    /// Put by hand (never moved by the program).
    pub(crate) put: [bool; 4],
    /// Found again from the corners put.
    pub(crate) refound: [bool; 4],
    /// Top and bottom.
    pub(crate) spine: Option<[[f32; 2]; 2]>,
    pub(crate) spine_put: bool,
}

pub(crate) struct Draft {
    pub(crate) shape: Shape,
    /// The shape before each move, for Undo.
    undo: Vec<Shape>,
    /// Looking for the other corners.
    looking: Option<Receiver<Option<pagelifter_pages::Refound>>>,
    /// The last look found nothing that fits the corners put.
    lost: bool,
}

impl Shape {
    /// Takes over what was found again, where it says something new.
    fn follow(&mut self, f: &pagelifter_pages::Refound, width: f32) {
        let far = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) > REFOUND_FAR * width;
        for i in 0..4 {
            if !self.put[i] && far(self.corners[i], f.corners[i]) {
                self.corners[i] = f.corners[i];
                self.refound[i] = true;
            }
        }
        if !self.spine_put
            && self.refound.contains(&true)
            && let (Some(s), Some(new)) = (self.spine.as_mut(), f.spine)
        {
            *s = new;
        }
    }

    /// As kept with the shot: the corners put or found again; None when
    /// there are none.
    fn outline(&self) -> Option<OutlineEdit> {
        let e = OutlineEdit {
            corners: std::array::from_fn(|i| {
                (self.put[i] || self.refound[i]).then_some(self.corners[i])
            }),
        };
        (!e.is_none()).then_some(e)
    }

    fn spine_edit(&self) -> Option<SpineEdit> {
        self.spine
            .filter(|_| self.spine_put)
            .map(|[top, bottom]| SpineEdit::Ends { top, bottom })
    }
}

impl PageLifterApp {
    /// Changes capture `id`'s draft (begun from `now`, the outline on show,
    /// when there is none). `corners`: a corner was moved, so the others are
    /// looked for again.
    pub(crate) fn change_draft(
        &mut self,
        id: u64,
        now: Shape,
        corners: bool,
        change: impl FnOnce(&mut Shape),
    ) {
        let d = self.drafts.entry(id).or_insert_with(|| Draft {
            shape: now,
            undo: Vec::new(),
            looking: None,
            lost: false,
        });
        d.undo.push(d.shape);
        change(&mut d.shape);
        if corners {
            self.look_for_others(id);
        }
    }

    fn look_for_others(&mut self, id: u64) {
        let Some((p, c)) = self
            .project
            .as_ref()
            .and_then(|p| Some((p, p.file.capture(id)?)))
        else {
            return;
        };
        let file = p.dir.join(&c.file);
        let layout = Self::layout_of(c);
        let rect = self
            .cal_of(c)
            .filter(|k| (k.calibration.width, k.calibration.height) == (c.width, c.height))
            .map(|k| k.calibration.rectify.clone());
        let Some(d) = self.drafts.get_mut(&id) else {
            return;
        };
        d.lost = false;
        // (A look still under way is for the shape before: dropped.)
        d.looking = None;
        let (corners, put) = (d.shape.corners, d.shape.put);
        if put == [true; 4] {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        d.looking = Some(rx);
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("outline".into())
            .spawn(move || {
                let found = image::open(&file).ok().and_then(|img| {
                    let img = img.to_rgb8();
                    let mut locate = || {
                        use pagelifter_ai::fingers::Fingers;
                        let mut f =
                            Fingers::load(&Fingers::default_dir()).map_err(|e| format!("{e:#}"));
                        process::find_book(f.as_mut().map_err(|e| e.clone()), &img)
                    };
                    pagelifter_pages::refind(
                        &img,
                        layout,
                        rect.as_ref(),
                        corners,
                        put,
                        Some(&mut locate),
                    )
                });
                let _ = tx.send(found);
                ctx.request_repaint();
            })
            .expect("spawn outline");
    }

    pub(crate) fn poll_drafts(&mut self) {
        let project = &self.project;
        for (id, d) in &mut self.drafts {
            let Some(r) = d.looking.as_ref().map(|rx| rx.try_recv()) else {
                continue;
            };
            match r {
                Err(crossbeam_channel::TryRecvError::Empty) => continue,
                Ok(Some(f)) => {
                    let width = project
                        .as_ref()
                        .and_then(|p| p.file.capture(*id))
                        .map_or(0.0, |c| c.width as f32);
                    d.shape.follow(&f, width);
                }
                _ => d.lost = true,
            }
            d.looking = None;
        }
    }

    /// Takes back the last move in the draft of `id`; the draft ends with
    /// its first.
    pub(crate) fn undo_draft(&mut self, id: u64) {
        let Some(d) = self.drafts.get_mut(&id) else {
            return;
        };
        d.looking = None;
        d.lost = false;
        if let Some(s) = d.undo.pop() {
            d.shape = s;
        }
        if d.undo.is_empty() {
            self.drafts.remove(&id);
        }
    }

    /// Keeps the draft of `id` with the shot and makes its pages from it.
    pub fn apply_draft(&mut self, id: u64) {
        let Some(d) = self.drafts.remove(&id) else {
            return;
        };
        self.shape_shown = Some(overlays::ShapeShown {
            id,
            corners: d.shape.corners,
            spine: d.shape.spine,
        });
        self.put_shape(id, d.shape.outline(), d.shape.spine_edit());
    }

    /// Tests: whether `id` has a draft, and whether it is still looking for
    /// the other corners.
    #[doc(hidden)]
    pub fn draft_of(&self, id: u64) -> Option<bool> {
        self.drafts.get(&id).map(|d| d.looking.is_some())
    }

    /// The draft of `id`: where it stands, and what to do with it. In the
    /// view bar, in the place of the photo's steps, where it covers no corner
    /// of the page and nothing moves when it comes.
    pub(crate) fn draft_row(&mut self, ui: &mut egui::Ui, id: u64, pal: &Palette) {
        let Some(d) = self.drafts.get(&id) else {
            return;
        };
        let refound = d.shape.refound.iter().filter(|v| **v).count();
        let (color, text) = if d.looking.is_some() {
            (pal.busy, "Looking for the other corners…".to_string())
        } else if d.lost {
            (
                pal.busy,
                "The other corners stay. Move any that are wrong, then make the pages".to_string(),
            )
        } else if refound > 0 {
            (
                pal.ok,
                format!(
                    "{refound} other corner{} found from yours. Right? Then make the pages",
                    if refound == 1 { "" } else { "s" }
                ),
            )
        } else {
            (
                pal.ok,
                "Move what else is wrong, then make the pages".to_string(),
            )
        };
        let (mut make, mut undo, mut drop) = (false, false, false);
        ui.horizontal(|ui| {
            make = ui
                .add(
                    egui::Button::new(RichText::new("Make the pages").strong())
                        .fill(ui.visuals().selection.bg_fill),
                )
                .on_hover_text(
                    "Make this shot's pages again from the outline and spine as drawn now",
                )
                .clicked();
            undo = ui
                .button("Undo move")
                .on_hover_text("Take back the last corner, edge or spine you moved")
                .clicked();
            drop = ui
                .button("Discard")
                .on_hover_text("Forget these moves: the outline and pages stay as they were")
                .clicked();
            ui.label(RichText::new("●").color(color));
            ui.label(RichText::new(text).color(pal.pill_text));
        });
        if make {
            self.apply_draft(id);
        } else if undo {
            self.undo_draft(id);
        } else if drop {
            self.drafts.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_put_stay_and_the_others_follow() {
        let mut s = Shape {
            corners: [
                [100.0, 100.0],
                [900.0, 100.0],
                [500.0, 700.0],
                [100.0, 700.0],
            ],
            put: [false, true, false, false],
            refound: [false; 4],
            spine: Some([[300.0, 100.0], [300.0, 700.0]]),
            spine_put: false,
        };
        let f = pagelifter_pages::Refound {
            corners: [
                [104.0, 101.0],
                [905.0, 105.0],
                [900.0, 702.0],
                [101.0, 699.0],
            ],
            spine: Some([[500.0, 100.0], [500.0, 700.0]]),
        };
        s.follow(&f, 1000.0);
        // The one far off follows; the one put and those already right stay.
        assert_eq!(s.corners[2], [900.0, 702.0]);
        assert_eq!(s.corners[0], [100.0, 100.0]);
        assert_eq!(s.corners[1], [900.0, 100.0]);
        assert_eq!(s.spine, f.spine);
        let e = s.outline().unwrap();
        assert!(e.corners[0].is_none() && e.corners[3].is_none());
        assert!(e.corners[1].is_some() && e.corners[2].is_some());
        assert_eq!(
            s.spine_edit(),
            None,
            "a spine only found is not kept as put"
        );
    }
}
