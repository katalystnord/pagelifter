//! One size for every page of a book.
//!
//! The pages of a normal book are all cut to one size, but each comes out
//! of the camera a little different: the open book lifts its pages above
//! the table by its own thickness (the left half thickens and the right
//! thins through the book), which makes them look larger or smaller, and
//! the width unrolled from the curl varies with how much the page curls.
//!
//! The book's page height is the median of the pages made so far, so a
//! bad page cannot pull it. Every page is scaled by its height — its top
//! and bottom edges are long, clean and not curled — to that height. The
//! book's width is then the widest page's, so no page loses anything:
//! each is set into it by its outer edge, which is always clean, and a
//! narrower one gets more margin on the gutter side, where a page dips
//! out of sight anyway. A page that differs too much from the others (its
//! outline was probably not found right) is left as made and counted, not
//! forced to fit, and does not count towards the width.

/// Each page's frame, by (capture id, page in it).
pub type Frames = std::collections::HashMap<(u64, usize), Frame>;

/// Which side of the book a page lies on: where its outer edge is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The left page of a spread: outer edge on the left.
    Left,
    /// The right page of a spread: outer edge on the right.
    Right,
    /// A page shot on its own: centred.
    Single,
}

/// A page as made: its size (px) and resolution.
#[derive(Clone, Copy, Debug)]
pub struct Made {
    pub px: [u32; 2],
    pub ppi: f32,
    pub side: Side,
}

/// Where a page goes in the book's page size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The page's pixels are scaled by this.
    pub scale: f32,
    /// The book's page size at this page's resolution (px).
    pub size: [u32; 2],
    /// Where the scaled page's top-left corner goes in it (px; may be
    /// negative where the page is wider than the book's).
    pub at: [f32; 2],
}

/// The book's page size (mm) and each page's frame (None: left as made).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub size_mm: Option<[f32; 2]>,
    pub frames: Vec<Option<Frame>>,
    /// Pages made so far that count towards the size.
    pub counted: usize,
    /// Pages left as made because they differ too much from the book.
    pub outliers: usize,
}

/// Pages further than this (share) from the book's height, or wider than
/// its width by more, are left as made.
const TOO_FAR: f32 = 0.08;
/// A page may be narrower than the book by this much and still be framed
/// (padded at the spine): the fold of a thick book hides part of a page's
/// gutter margin, never its print. 2026-12-09, carpentry book p. 132,
/// once the fanned pages were cut off: 8.5 % narrower, its print 1862 px
/// wide like every left page's (1839–1867), its gutter margin 77 px
/// against 115–188.
const TOO_NARROW: f32 = 0.15;

fn median(mut v: Vec<f32>) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f32::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

/// The book's page size from `pages`, and where each of them goes in it.
/// Two pages are enough (one spread); fewer leave every page as made.
pub fn book(pages: &[Made]) -> Book {
    let mm = |p: &Made, k: usize| p.px[k] as f32 / p.ppi.max(1.0) * 25.4;
    let n = pages.len();
    let h = median(pages.iter().map(|p| mm(p, 1)).collect());
    let Some(h) = h.filter(|_| n >= 2) else {
        return Book {
            size_mm: None,
            frames: vec![None; n],
            counted: n,
            outliers: 0,
        };
    };
    // Widths once each page is scaled to the book's height.
    let scaled_w = |p: &Made| mm(p, 0) * h / mm(p, 1).max(1.0);
    let near_h = |p: &Made| (mm(p, 1) / h - 1.0).abs() <= TOO_FAR;
    let mid_w = median(pages.iter().filter(|p| near_h(p)).map(scaled_w).collect())
        .unwrap_or_else(|| mm(&pages[0], 0));
    let fits = |p: &Made| {
        let r = scaled_w(p) / mid_w - 1.0;
        near_h(p) && (-TOO_NARROW..=TOO_FAR).contains(&r)
    };
    let w = pages
        .iter()
        .filter(|p| fits(p))
        .map(scaled_w)
        .fold(mid_w, f32::max);
    let mut outliers = 0;
    let frames = pages
        .iter()
        .map(|p| {
            if !fits(p) {
                outliers += 1;
                return None;
            }
            let px_mm = p.ppi / 25.4;
            let scale = h / mm(p, 1);
            let size = [(w * px_mm).round() as u32, (h * px_mm).round() as u32];
            let pw = p.px[0] as f32 * scale;
            let x = match p.side {
                Side::Left => 0.0,
                Side::Right => size[0] as f32 - pw,
                Side::Single => (size[0] as f32 - pw) / 2.0,
            };
            Some(Frame {
                scale,
                size,
                at: [x, 0.0],
            })
        })
        .collect();
    Book {
        size_mm: Some([w, h]),
        frames,
        counted: n,
        outliers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(w: u32, h: u32, side: Side) -> Made {
        Made {
            px: [w, h],
            ppi: 254.0, // 10 px per mm
            side,
        }
    }

    /// The five spreads of the carpentry book (2026-12-08), as made.
    fn carpentry() -> Vec<Made> {
        [
            (2384, 2297, 3244),
            (2329, 2292, 3268),
            (2347, 2325, 3262),
            (2412, 2307, 3291),
            (2203, 2276, 3236),
        ]
        .iter()
        .flat_map(|&(l, r, h)| [page(l, h, Side::Left), page(r, h, Side::Right)])
        .collect()
    }

    #[test]
    fn every_page_of_a_book_gets_one_size() {
        let b = book(&carpentry());
        assert_eq!(b.outliers, 0);
        let sizes: Vec<[u32; 2]> = b.frames.iter().map(|f| f.unwrap().size).collect();
        assert!(sizes.iter().all(|s| *s == sizes[0]), "{sizes:?}");
        let [w, h] = b.size_mm.unwrap();
        assert!((h - 326.2).abs() < 0.5, "{h}");
        // The widest page's width: spread 1's left page, scaled.
        assert!((w - 239.7).abs() < 0.5, "{w}");
    }

    #[test]
    fn no_page_loses_anything() {
        let b = book(&carpentry());
        for (p, f) in carpentry().iter().zip(&b.frames) {
            let f = f.unwrap();
            let right = f.at[0] + p.px[0] as f32 * f.scale;
            assert!(f.at[0] >= -0.5 && right <= f.size[0] as f32 + 0.5, "{f:?}");
        }
    }

    #[test]
    fn a_page_is_scaled_by_its_height_and_kept_at_its_outer_edge() {
        let b = book(&carpentry());
        // The tall spread 4 is scaled down to the book's height...
        let l = b.frames[6].unwrap();
        assert!(l.scale < 1.0);
        assert!((3291.0 * l.scale - l.size[1] as f32).abs() < 1.0);
        // ...its left page against the left edge, its right page the right.
        assert_eq!(l.at, [0.0, 0.0]);
        let r = b.frames[7].unwrap();
        assert!((r.at[0] + 2307.0 * r.scale - r.size[0] as f32).abs() < 1.0);
    }

    #[test]
    fn a_page_far_off_the_book_is_left_as_made() {
        let mut pages = carpentry();
        pages.push(page(1500, 3260, Side::Single)); // half a page found
        let b = book(&pages);
        assert_eq!(b.outliers, 1);
        assert_eq!(b.frames.last(), Some(&None));
        assert_eq!(b.frames.iter().filter(|f| f.is_some()).count(), 10);
    }

    /// A page whose gutter the fold hides is padded at the spine; one
    /// wider than the book by as much (a strip of stack) is not framed.
    #[test]
    fn a_page_narrowed_by_the_fold_is_framed_a_wide_one_is_not() {
        let mut pages = carpentry();
        pages[6] = page(2121, 3302, Side::Left); // p. 132 after 2026-12-09
        let b = book(&pages);
        assert_eq!(b.outliers, 0);
        let f = b.frames[6].unwrap();
        assert_eq!(f.at, [0.0, 0.0]);
        assert!(2121.0 * f.scale < f.size[0] as f32 - 150.0, "{f:?}");
        pages[6] = page(2700, 3291, Side::Left);
        assert_eq!(book(&pages).outliers, 1);
    }

    #[test]
    fn one_page_alone_is_left_as_made() {
        let b = book(&[page(2300, 3260, Side::Single)]);
        assert_eq!(b.size_mm, None);
        assert_eq!(b.frames, vec![None]);
    }

    #[test]
    fn a_single_page_is_centred() {
        let b = book(&[
            page(2300, 3260, Side::Single),
            page(2200, 3260, Side::Single),
        ]);
        let f = b.frames[1].unwrap();
        assert!((f.at[0] - 50.0).abs() < 1.0, "{:?}", f.at);
    }
}
