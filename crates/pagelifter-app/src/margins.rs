//! Same margins on every page: a page cropped to the reference size is
//! placed by its text block, so the text sits where the reference's does.
//!
//! Facing pages are mirrored (a left page's inner margin is on its right).
//! Horizontally the block's centre is matched, so a page of short lines
//! still sits like the others. Vertically the top is matched, unless the
//! block is clearly shorter than the reference's: then whichever end lies
//! nearer the reference's (a chapter opening starts lower but ends at the
//! same place; a chapter's last page starts at the same place).

use pagelifter_ocr::PageText;

/// [x0, y0, x1, y1] in mm on the page (not cropped).
pub type Block = [f32; 4];

/// Lines read with less confidence than this do not count: the page-stack
/// strip or a picture can give stray "text".
const MIN_CONFIDENCE: f32 = 0.6;

/// The page's text block in mm, from its confidently read lines.
pub fn text_block(t: &PageText, page_mm: [f32; 2]) -> Option<Block> {
    let (sx, sy) = (
        page_mm[0] / t.width.max(1) as f32,
        page_mm[1] / t.height.max(1) as f32,
    );
    let mut b: Option<Block> = None;
    for l in &t.lines {
        if l.confidence < MIN_CONFIDENCE || !l.text.chars().any(char::is_alphanumeric) {
            continue;
        }
        let r = [
            l.bbox.x0 as f32 * sx,
            l.bbox.y0 as f32 * sy,
            l.bbox.x1 as f32 * sx,
            l.bbox.y1 as f32 * sy,
        ];
        b = Some(match b {
            None => r,
            Some(a) => [
                a[0].min(r[0]),
                a[1].min(r[1]),
                a[2].max(r[2]),
                a[3].max(r[3]),
            ],
        });
    }
    b
}

/// The reference: its text block (mm on its page) and its crop (mm on its page).
#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub block: Block,
    pub crop: Block,
}

/// A block shorter than this share of the reference's is placed by its
/// nearer end, not its top.
const SHORT: f32 = 0.9;

/// The crop (fractions of the page) of the reference's size that puts this
/// page's `block` where the reference's sits. `mirror`: a facing page.
pub fn place(model: Model, block: Block, page_mm: [f32; 2], mirror: bool) -> pagelifter_core::Crop {
    let (m, c) = (model.block, model.crop);
    let (w, h) = (c[2] - c[0], c[3] - c[1]);
    // Where the reference's block centre sits across its crop.
    let mut across = (m[0] + m[2]) / 2.0 - c[0];
    if mirror {
        across = w - across;
    }
    let x0 = (block[0] + block[2]) / 2.0 - across;
    let y0 = if block[3] - block[1] >= SHORT * (m[3] - m[1])
        || (block[1] - m[1]).abs() <= (block[3] - m[3]).abs()
    {
        block[1] - (m[1] - c[1])
    } else {
        block[3] - (m[3] - c[1])
    };
    let fit = |start: f32, size: f32, page: f32| {
        let s = (size / page).min(1.0);
        let a = (start / page).clamp(0.0, 1.0 - s);
        (a, a + s)
    };
    let (fx0, fx1) = fit(x0, w, page_mm[0]);
    let (fy0, fy1) = fit(y0, h, page_mm[1]);
    [fx0, fy0, fx1, fy1]
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: [f32; 2] = [150.0, 220.0];

    /// The reference: a 100 × 160 mm block on a 150 × 220 page, cropped
    /// to 130 × 200 with a 10 mm inner (left) margin around the block.
    fn model() -> Model {
        Model {
            block: [20.0, 30.0, 120.0, 190.0],
            crop: [10.0, 15.0, 140.0, 215.0],
        }
    }

    fn mm(c: pagelifter_core::Crop) -> Block {
        [
            c[0] * PAGE[0],
            c[1] * PAGE[1],
            c[2] * PAGE[0],
            c[3] * PAGE[1],
        ]
    }

    fn near(a: Block, b: Block) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01)
    }

    #[test]
    fn a_shifted_page_gets_the_same_margins() {
        // The same block, 6 mm right and 4 mm lower on its page.
        let c = mm(place(model(), [26.0, 34.0, 126.0, 194.0], PAGE, false));
        assert!(near(c, [16.0, 19.0, 146.0, 219.0]), "{c:?}");
    }

    #[test]
    fn a_facing_page_is_mirrored() {
        // Reference: 10 mm to the left of the block, 20 to the right. The
        // facing page keeps its 10 mm on the right (its inner side).
        let c = mm(place(model(), [30.0, 30.0, 130.0, 190.0], PAGE, true));
        assert!(near(c, [10.0, 15.0, 140.0, 215.0]), "{c:?}");
        assert!((c[2] - 130.0 - 10.0).abs() < 0.01 && (30.0 - c[0] - 20.0).abs() < 0.01);
    }

    #[test]
    fn chapter_openings_and_endings_keep_the_other_end() {
        // A chapter opening: starts 60 mm lower, ends where the others do.
        let c = mm(place(model(), [20.0, 90.0, 120.0, 190.0], PAGE, false));
        assert!(near(c, [10.0, 15.0, 140.0, 215.0]), "{c:?}");
        // A chapter's last page: starts at the top, ends halfway.
        let c = mm(place(model(), [20.0, 30.0, 120.0, 100.0], PAGE, false));
        assert!(near(c, [10.0, 15.0, 140.0, 215.0]), "{c:?}");
    }

    #[test]
    fn the_crop_stays_on_the_page() {
        let c = place(model(), [40.0, 50.0, 140.0, 210.0], PAGE, false);
        assert!(c[2] <= 1.0 && c[3] <= 1.0 && c[0] >= 0.0, "{c:?}");
        assert!(((c[2] - c[0]) * PAGE[0] - 130.0).abs() < 0.01);
    }
}
