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
//!
//! With the text read and Line up the text on, a page is then moved by its
//! print instead: a book whose print sits a little differently on each
//! sheet (trimmed or printed unevenly) gets its text in one place on every
//! page: its left edge where that side's pages usually have it, its top
//! (or, for a chapter opening, its foot) where all of them do.
//! The move is small (at most [`MAX_MOVE_MM`]); what it uncovers is paper,
//! and it never takes the print out of the page.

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
    /// Its text block [x0, y0, x1, y1] in px on the page, when read and
    /// the pages are to be lined up by it.
    pub text: Option<[f32; 4]>,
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
    /// Pages placed by their text rather than their outer edge.
    pub lined_up: usize,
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

/// A page is moved by its text at most this far (mm) in either direction:
/// print sits unevenly by a few mm; more is a misread block (a caption, a
/// picture) or a wrong outline, left by its outer edge.
pub const MAX_MOVE_MM: f32 = 8.0;
/// Text blocks to agree on before any page is moved by its own.
const MIN_TEXT_PAGES: usize = 3;
/// The print kept at least this far (mm) inside the book's page.
const KEEP_IN_MM: f32 = 3.0;
/// A block wider or narrower than the book's usual one by more than this
/// share (short lines, a caption; side notes or a picture out in the
/// margin) is another layout, not the same print set unevenly: it is not
/// moved across. One shorter than SHORT is placed by its nearer end down the
/// page (chapter openings and endings).
const OTHER_WIDTH: f32 = 0.15;
const SHORT: f32 = 0.9;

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
            lined_up: 0,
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
    let mut frames: Vec<Option<Frame>> = pages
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
    let lined_up = line_up(pages, &mut frames);
    Book {
        size_mm: Some([w, h]),
        frames,
        counted: n,
        outliers,
        lined_up,
    }
}

/// Moves the framed pages that have text so it sits where the book's
/// usually does; returns how many were moved.
fn line_up(pages: &[Made], frames: &mut [Option<Frame>]) -> usize {
    // Each page's block in the book's page, mm: [left, top, bottom, width].
    // Across, its left edge: lines start there however short they end (a
    // chapter's last lines, a narrower picture column). Compared among the
    // pages of its own side, as facing pages are set mirrored.
    let placed = |p: &Made, f: &Frame| {
        let t = p.text?;
        let k = 25.4 / p.ppi.max(1.0);
        let x = |v: f32| (f.at[0] + v * f.scale) * k;
        let y = |v: f32| (f.at[1] + v * f.scale) * k;
        Some([x(t[0]), y(t[1]), y(t[3]), x(t[2]) - x(t[0])])
    };
    let blocks: Vec<Option<[f32; 4]>> = pages
        .iter()
        .zip(frames.iter())
        .map(|(p, f)| f.as_ref().and_then(|f| placed(p, f)))
        .collect();
    let have = blocks.iter().flatten().count();
    if have < MIN_TEXT_PAGES {
        return 0;
    }
    let med = |k: usize| median(blocks.iter().flatten().map(|b| b[k]).collect()).unwrap_or(0.0);
    let (top, bottom, width) = (med(1), med(2), med(3));
    let height = bottom - top;
    // The usual left edge on each side (two pages of it at least).
    let left_of = |side: Side| {
        let v: Vec<f32> = pages
            .iter()
            .zip(&blocks)
            .filter(|(p, _)| p.side == side)
            .filter_map(|(_, b)| *b)
            .map(|b| b[0])
            .collect();
        (v.len() >= 2).then(|| median(v)).flatten()
    };
    let lefts = [Side::Left, Side::Right, Side::Single].map(|s| (s, left_of(s)));
    let mut moved = 0;
    for ((p, f), b) in pages.iter().zip(frames.iter_mut()).zip(&blocks) {
        let (Some(f), Some(b)) = (f.as_mut(), b) else {
            continue;
        };
        let usual = lefts
            .iter()
            .find(|(s, _)| *s == p.side)
            .and_then(|(_, l)| *l);
        let dx = match usual {
            Some(l) if (b[3] / width.max(1e-3) - 1.0).abs() <= OTHER_WIDTH => l - b[0],
            _ => 0.0,
        };
        let dy = if b[2] - b[1] >= SHORT * height || (b[1] - top).abs() <= (b[2] - bottom).abs() {
            top - b[1]
        } else {
            bottom - b[2]
        };
        if dx.abs() > MAX_MOVE_MM || dy.abs() > MAX_MOVE_MM || (dx.abs() < 0.05 && dy.abs() < 0.05)
        {
            continue;
        }
        // The print stays inside the book's page with room to spare.
        let t = p.text.unwrap_or_default();
        let k = 25.4 / p.ppi.max(1.0);
        let px = |mm: f32| mm / k;
        let (x0, x1) = (
            f.at[0] + t[0] * f.scale + px(dx),
            f.at[0] + t[2] * f.scale + px(dx),
        );
        let (y0, y1) = (
            f.at[1] + t[1] * f.scale + px(dy),
            f.at[1] + t[3] * f.scale + px(dy),
        );
        let keep = px(KEEP_IN_MM);
        if x0 < keep || y0 < keep || x1 > f.size[0] as f32 - keep || y1 > f.size[1] as f32 - keep {
            continue;
        }
        f.at[0] += px(dx);
        f.at[1] += px(dy);
        moved += 1;
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(w: u32, h: u32, side: Side) -> Made {
        Made {
            px: [w, h],
            ppi: 254.0, // 10 px per mm
            side,
            text: None,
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

    /// The carpentry book with its print 160 × 260 mm, 25 mm from the outer
    /// edge and 30 from the top, as cut evenly.
    fn with_text(mut pages: Vec<Made>) -> Vec<Made> {
        let b = book(&pages);
        for (p, f) in pages.iter_mut().zip(&b.frames) {
            let f = f.unwrap();
            // Book mm → this page's px.
            let to_px = |x_mm: f32, y_mm: f32| {
                [
                    (x_mm * 10.0 - f.at[0]) / f.scale,
                    (y_mm * 10.0 - f.at[1]) / f.scale,
                ]
            };
            let w = f.size[0] as f32 / 10.0;
            let (x0, x1) = match p.side {
                Side::Right => (w - 25.0 - 160.0, w - 25.0),
                _ => (25.0, 185.0),
            };
            let (a, b) = (to_px(x0, 30.0), to_px(x1, 290.0));
            p.text = Some([a[0], a[1], b[0], b[1]]);
        }
        pages
    }

    /// Where page `i`'s text ends up in the book's page, mm: [x0, y0].
    fn text_at(pages: &[Made], b: &Book, i: usize) -> [f32; 2] {
        let (t, f) = (pages[i].text.unwrap(), b.frames[i].unwrap());
        [
            (f.at[0] + t[0] * f.scale) / 10.0,
            (f.at[1] + t[1] * f.scale) / 10.0,
        ]
    }

    #[test]
    fn print_set_evenly_moves_nothing() {
        let pages = with_text(carpentry());
        let b = book(&pages);
        assert_eq!(b.lined_up, 0);
        assert_eq!(b.frames, book(&carpentry()).frames);
    }

    /// Print 4 mm lower and 3 mm further in on one sheet: that page is moved
    /// so its print sits where every other page's does.
    #[test]
    fn print_set_unevenly_is_lined_up() {
        let mut pages = with_text(carpentry());
        let t = pages[3].text.as_mut().unwrap(); // a right page
        // Book px (10 per mm) → this page's px.
        let s = 1.0 / book(&carpentry()).frames[3].unwrap().scale;
        for (k, d) in [(0, -30.0), (2, -30.0), (1, 40.0), (3, 40.0)] {
            t[k] += d * s;
        }
        let b = book(&pages);
        assert_eq!(b.lined_up, 1);
        let want = text_at(&pages, &b, 1); // another right page
        let got = text_at(&pages, &b, 3);
        assert!(
            (got[0] - want[0]).abs() < 0.1 && (got[1] - want[1]).abs() < 0.1,
            "{got:?} vs {want:?}"
        );
    }

    /// A block far from the others (a picture's caption read as the page's
    /// text) is not followed; nor with fewer than three pages of text.
    #[test]
    fn a_far_block_or_too_few_pages_move_nothing() {
        let mut pages = with_text(carpentry());
        let t = pages[4].text.as_mut().unwrap();
        t[1] += 600.0;
        t[3] += 600.0;
        assert_eq!(book(&pages).lined_up, 0);
        let mut few = carpentry();
        let with = with_text(carpentry());
        few[0].text = with[0].text;
        few[1].text = with[1].text.map(|mut t| {
            t[1] += 30.0;
            t[3] += 30.0;
            t
        });
        assert_eq!(book(&few).lined_up, 0);
    }

    /// A chapter opening (print starting lower, ending where the others
    /// end) is placed by its foot, so it is not moved up.
    #[test]
    fn a_chapter_opening_keeps_its_foot() {
        let mut pages = with_text(carpentry());
        let t = pages[2].text.as_mut().unwrap();
        t[1] += 800.0;
        let b = book(&pages);
        assert_eq!(b.lined_up, 0);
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
