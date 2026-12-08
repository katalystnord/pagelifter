//! Printed page numbers: read from each page's text, then checked across
//! the book so a skipped page or one shot twice is pointed out.
//!
//! A number is only believed when a nearby page agrees with it in sequence
//! (page 12 two pages after page 10), so a year in a running header or a
//! misread digit does not raise false alarms. Pages without a number
//! (chapter openings, plates) are simply passed over.

use pagelifter_ocr::PageText;

/// Header / footer band, as a share of the page height.
const BAND: f32 = 0.12;
/// How far away (in pages) a page may be and still confirm a number.
const REACH: usize = 3;

/// Numbers that could be this page's printed number, best first: digits
/// alone in the header or footer band, preferring a number standing alone
/// on its line, then one at either end of a running header.
pub fn candidates(t: &PageText) -> Vec<u32> {
    candidates_in(t, 0, u32::MAX)
}

/// [`candidates`] among the words whose centre lies in x0..x1: one half
/// of a whole spread kept as one image.
pub fn candidates_in(t: &PageText, x0: u32, x1: u32) -> Vec<u32> {
    let h = t.height.max(1) as f32;
    let mut found: Vec<(u8, u32)> = Vec::new();
    for line in &t.lines {
        let cy = (line.bbox.y0 + line.bbox.y1) as f32 / 2.0 / h;
        if cy > BAND && cy < 1.0 - BAND {
            continue;
        }
        let words: Vec<&str> = line
            .words
            .iter()
            .filter(|w| (x0..x1).contains(&((w.bbox.x0 + w.bbox.x1) / 2)))
            .map(|w| w.text.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|w| !w.is_empty())
            .collect();
        let n = words.len();
        for (i, w) in words.iter().enumerate() {
            if w.len() > 4 || !w.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let Ok(v) = w.parse::<u32>() else { continue };
            if v == 0 {
                continue;
            }
            let rank = if n == 1 {
                0
            } else if i == 0 || i == n - 1 {
                1
            } else {
                2
            };
            if !found.iter().any(|&(_, x)| x == v) {
                found.push((rank, v));
            }
        }
    }
    found.sort_by_key(|&(r, _)| r);
    found.into_iter().map(|(_, v)| v).collect()
}

/// Which page: the capture and the page within it (0 left, 1 right).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub capture: u64,
    pub page: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    /// Numbers jump: `missing` pages between `from` and `to` were not shot.
    Gap {
        after: At,
        before: At,
        from: u32,
        to: u32,
        missing: u32,
    },
    /// `number` comes again (or goes back) at `again`, after `first`:
    /// a page shot twice or out of order.
    Repeat {
        first: At,
        again: At,
        number: u32,
        after: u32,
    },
    /// Two neighbouring pages in the wrong order: `first` (printed
    /// `number` + 1) comes before `second` (printed `number`).
    Swapped { first: At, second: At, number: u32 },
}

impl Issue {
    pub fn text(&self) -> String {
        match self {
            Issue::Gap {
                from, to, missing, ..
            } if *missing == 1 => {
                format!(
                    "Page {} seems to be missing (numbers jump from {from} to {to}).",
                    from + 1
                )
            }
            Issue::Gap {
                from, to, missing, ..
            } => format!(
                "Pages {}–{} seem to be missing ({missing} pages; numbers jump from {from} to {to}).",
                from + 1,
                to - 1
            ),
            Issue::Repeat { number, after, .. } if number == after => {
                format!("Page {number} appears twice — shot again?")
            }
            Issue::Repeat { number, after, .. } => {
                format!("Page {number} comes after page {after} — out of order or shot twice?")
            }
            Issue::Swapped { number, .. } => format!(
                "Pages {number} and {} are swapped — put them in order with Move earlier / later in All pages.",
                number + 1
            ),
        }
    }

    /// The page to show for this issue (the later one).
    pub fn at(&self) -> At {
        match self {
            Issue::Gap { before, .. } => *before,
            Issue::Repeat { again, .. } => *again,
            Issue::Swapped { first, .. } => *first,
        }
    }
}

/// The book read in order: each page's believed number (None: none found
/// or not confirmed by its neighbours), and the problems found.
pub fn check(pages: &[(At, Vec<u32>)]) -> (Vec<Option<u32>>, Vec<Issue>) {
    let n = pages.len();
    let mut number = vec![None; n];
    for i in 0..n {
        // The candidate most neighbours agree with.
        let mut best = (0, None);
        for &c in &pages[i].1 {
            let votes = (i.saturating_sub(REACH)..(i + REACH + 1).min(n))
                .filter(|&j| j != i)
                .filter(|&j| {
                    let want = c as i64 + j as i64 - i as i64;
                    pages[j].1.iter().any(|&d| d as i64 == want)
                })
                .count();
            if votes > best.0 {
                best = (votes, Some(c));
            }
        }
        number[i] = best.1;
    }
    let mut issues = Vec::new();
    // Two neighbours shot in the wrong order (…, p, p+2, p+1, p+3, …):
    // neither agrees with its neighbours, so neither was believed above.
    let mut swapped = vec![false; n];
    for i in 1..n.saturating_sub(2) {
        if let (Some(p), None, None, Some(q)) =
            (number[i - 1], number[i], number[i + 1], number[i + 2])
            && q == p + 3
            && pages[i].1.contains(&(p + 2))
            && pages[i + 1].1.contains(&(p + 1))
        {
            issues.push(Issue::Swapped {
                first: pages[i].0,
                second: pages[i + 1].0,
                number: p + 1,
            });
            number[i] = Some(p + 2);
            number[i + 1] = Some(p + 1);
            swapped[i] = true;
            swapped[i + 1] = true;
        }
    }
    let mut last: Option<(usize, u32)> = None;
    for (j, nj) in number.iter().enumerate() {
        let Some(nj) = *nj else { continue };
        if swapped[j] {
            continue; // reported above
        }
        if let Some((i, ni)) = last {
            let steps = (j - i) as u32;
            if nj > ni + steps {
                issues.push(Issue::Gap {
                    after: pages[i].0,
                    before: pages[j].0,
                    from: ni,
                    to: nj,
                    missing: nj - ni - steps,
                });
            } else if nj <= ni {
                issues.push(Issue::Repeat {
                    first: pages[i].0,
                    again: pages[j].0,
                    number: nj,
                    after: ni,
                });
            }
        }
        last = Some((j, nj));
    }
    (number, issues)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pagelifter_ocr::{BBox, Line, Word};

    fn line(text: &str, y: u32) -> Line {
        let bbox = BBox {
            x0: 100,
            y0: y,
            x1: 400,
            y1: y + 20,
        };
        Line {
            text: text.into(),
            confidence: 0.99,
            bbox,
            quad: pagelifter_ocr::Quad([[0.0; 2]; 4]),
            words: text
                .split(' ')
                .map(|w| Word {
                    text: w.into(),
                    confidence: 0.99,
                    bbox,
                    quad: pagelifter_ocr::Quad([[0.0; 2]; 4]),
                })
                .collect(),
        }
    }

    fn page(lines: Vec<Line>) -> PageText {
        PageText {
            width: 1000,
            height: 1400,
            lines,
        }
    }

    #[test]
    fn a_footer_number_beats_a_header_year_and_body_digits() {
        let t = page(vec![
            line("1984 THE CHAPTER TITLE", 40),
            line("In 1066 there were 12 ships", 600),
            line("— 37 —", 1340),
        ]);
        assert_eq!(candidates(&t), vec![37, 1984]);
    }

    fn at(k: usize) -> At {
        At {
            capture: k as u64 / 2,
            page: k % 2,
        }
    }

    fn book(nums: &[&[u32]]) -> Vec<(At, Vec<u32>)> {
        nums.iter()
            .enumerate()
            .map(|(k, v)| (at(k), v.to_vec()))
            .collect()
    }

    #[test]
    fn a_clean_book_has_no_issues_even_with_unnumbered_and_stray_pages() {
        let (n, issues) = check(&book(&[
            &[],
            &[10],
            &[11, 1984],
            &[],
            &[13],
            &[14],
            &[2023],
        ]));
        assert_eq!(
            n,
            vec![None, Some(10), Some(11), None, Some(13), Some(14), None]
        );
        assert!(issues.is_empty(), "{issues:?}");
    }

    #[test]
    fn two_swapped_pages_are_found() {
        let (n, issues) = check(&book(&[&[1], &[2], &[4], &[3], &[5], &[6]]));
        assert_eq!(
            issues,
            vec![Issue::Swapped {
                first: at(2),
                second: at(3),
                number: 3
            }]
        );
        assert_eq!(
            n,
            vec![Some(1), Some(2), Some(4), Some(3), Some(5), Some(6)]
        );
    }

    #[test]
    fn skipped_and_repeated_pages_are_found() {
        let (_, issues) = check(&book(&[&[10], &[11], &[14], &[15], &[15], &[16]]));
        assert_eq!(
            issues,
            vec![
                Issue::Gap {
                    after: at(1),
                    before: at(2),
                    from: 11,
                    to: 14,
                    missing: 2
                },
                Issue::Repeat {
                    first: at(3),
                    again: at(4),
                    number: 15,
                    after: 15
                },
            ]
        );
        assert_eq!(
            issues[0].text(),
            "Pages 12–13 seem to be missing (2 pages; numbers jump from 11 to 14)."
        );
        assert_eq!(issues[1].text(), "Page 15 appears twice — shot again?");
    }
}
