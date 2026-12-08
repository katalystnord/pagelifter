//! The camera calibration sheet: one definition, used both to draw the
//! printable PDF (`pagelifter-export`) and to find it in a capture.
//!
//! An A4 page with a regular grid of round dots. Three dots are larger and
//! form an L with unequal arms (at grid (1,1), (3,1) and (1,2)), so the
//! sheet's orientation — and whether it is mirrored — is never ambiguous.
//! Two 100 mm check bars let the user confirm it printed at actual size.
//!
//! All lengths in millimetres, from the page's top-left corner, y down.

/// The sheet.
#[derive(Clone, Copy, Debug)]
pub struct Sheet {
    pub page_w: f32,
    pub page_h: f32,
    /// Centre of dot (0, 0).
    pub origin: [f32; 2],
    /// Centre-to-centre spacing.
    pub pitch: f32,
    pub cols: u32,
    pub rows: u32,
    pub dot_d: f32,
    pub marker_d: f32,
    /// Grid positions of the larger orientation dots.
    pub markers: [[u32; 2]; 3],
    /// Revision, printed on the sheet; bump if any number here changes.
    pub version: u32,
}

/// The A4 sheet.
pub const A4: Sheet = Sheet {
    page_w: 210.0,
    page_h: 297.0,
    origin: [15.0, 30.0],
    pitch: 10.0,
    cols: 19,
    rows: 24,
    dot_d: 3.0,
    marker_d: 6.0,
    markers: [[1, 1], [3, 1], [1, 2]],
    version: 1,
};

impl Sheet {
    /// Centre of grid dot (col, row), mm.
    pub fn dot(&self, col: u32, row: u32) -> [f32; 2] {
        [
            self.origin[0] + col as f32 * self.pitch,
            self.origin[1] + row as f32 * self.pitch,
        ]
    }

    pub fn is_marker(&self, col: u32, row: u32) -> bool {
        self.markers.contains(&[col, row])
    }

    /// Every dot: (col, row, centre mm, diameter mm).
    pub fn dots(&self) -> impl Iterator<Item = (u32, u32, [f32; 2], f32)> + '_ {
        (0..self.rows).flat_map(move |r| {
            (0..self.cols).map(move |c| {
                let d = if self.is_marker(c, r) {
                    self.marker_d
                } else {
                    self.dot_d
                };
                (c, r, self.dot(c, r), d)
            })
        })
    }

    /// Bottom edge of the dot grid, mm.
    pub fn grid_bottom(&self) -> f32 {
        self.origin[1] + (self.rows - 1) as f32 * self.pitch + self.marker_d / 2.0
    }
}

/// The page-shape sheet: a millimetre grid laid into a book as one of its
/// pages, so a curved page of known geometry can be shot. Bold lines every
/// centimetre, and every centimetre square carries its "column,row" label
/// (in cm from the grid's top-left), so a trimmed or partly hidden sheet
/// still says which square is which. Flattened, the bold lines must come
/// out straight, upright and exactly 10 mm apart.
#[derive(Clone, Copy, Debug)]
pub struct GridSheet {
    pub page_w: f32,
    pub page_h: f32,
    /// Top-left corner of the grid, mm.
    pub origin: [f32; 2],
    /// Grid size in whole centimetres.
    pub cols: u32,
    pub rows: u32,
    /// Where a square's label starts inside it, from its top-left: the
    /// white patch behind the text is `label_box` mm.
    pub label_at: [f32; 2],
    pub label_box: [f32; 2],
    /// Revision, printed on the sheet; bump if any number here changes.
    pub version: u32,
}

/// The A4 page-shape sheet: a 20 × 27 cm grid.
pub const GRID_A4: GridSheet = GridSheet {
    page_w: 210.0,
    page_h: 297.0,
    origin: [5.0, 15.0],
    cols: 20,
    rows: 27,
    label_at: [0.7, 0.6],
    label_box: [5.6, 2.6],
    version: 1,
};

impl GridSheet {
    /// The grid's bottom-right corner, mm.
    pub fn end(&self) -> [f32; 2] {
        [
            self.origin[0] + self.cols as f32 * 10.0,
            self.origin[1] + self.rows as f32 * 10.0,
        ]
    }

    /// Top-left corner of centimetre square (col, row), mm.
    pub fn square(&self, col: u32, row: u32) -> [f32; 2] {
        [
            self.origin[0] + col as f32 * 10.0,
            self.origin[1] + row as f32 * 10.0,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a4_grid_fits_with_margins() {
        let s = A4;
        let last = s.dot(s.cols - 1, s.rows - 1);
        assert!(s.origin[0] - s.dot_d >= 10.0);
        assert!(last[0] + s.dot_d <= s.page_w - 10.0);
        assert!(s.grid_bottom() <= s.page_h - 25.0, "room for the check bar");
        assert_eq!(s.dots().count(), (s.cols * s.rows) as usize);
        assert_eq!(s.dots().filter(|d| d.3 == s.marker_d).count(), 3);
    }
}
