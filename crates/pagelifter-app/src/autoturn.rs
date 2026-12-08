//! Auto page turn: capture when a turned page has settled.
//!
//! Watches small grey copies of the live view. Something moving over the
//! book (a page turning, a hand) starts a turn; once the view has stayed
//! still for a moment it is captured, if a page was turned. A turning page
//! sweeps over much of the view. A smaller movement (a hand adjusting the
//! book) captures only if the view changed, so a hand that comes and goes
//! captures nothing.
//!
//! ⚑ The new page is not required to look different from the last one: at
//! this size neighbouring pages of plain text can look the same, and a
//! missed page is worse than a repeated one (the page-number check finds
//! repeats).

use std::time::{Duration, Instant};

/// Thumbnail size the live view is compared at.
pub const THUMB: (u32, u32) = (160, 120);
/// A pixel has changed when it differs by more than this (grey levels).
const PIXEL: u8 = 18;
/// Share of changed pixels that means something moves.
const MOVING: f32 = 0.03;
/// Under this share, consecutive frames count as still.
const STILL: f32 = 0.004;
/// Share of changed pixels, against the last capture, that means a new page.
const NEW_PAGE: f32 = 0.01;
/// A movement this large (share of the view) is a page turning.
const SWEEP: f32 = 0.2;
/// How long the view must stay still before capturing.
pub const SETTLE: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Waiting for the page to be turned.
    Waiting,
    /// Something is moving over the book.
    Turning,
    /// Still: captures when this reaches 1.
    Settling(f32),
}

#[derive(Default)]
pub struct AutoTurn {
    /// The view at the last capture (None: take the next frame).
    reference: Option<Vec<u8>>,
    prev: Option<Vec<u8>>,
    turning: bool,
    /// The most of the view that differed from the last capture, this turn.
    peak: f32,
    still_since: Option<Instant>,
}

/// Paper in view: at least a tenth of it bright (the mat is dark), so
/// lifting the book away is not captured.
fn has_page(thumb: &[u8]) -> bool {
    thumb.iter().filter(|&&v| v > 90).count() * 10 >= thumb.len()
}

/// Share of pixels that differ.
fn changed(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    a.iter()
        .zip(b)
        .filter(|(x, y)| x.abs_diff(**y) > PIXEL)
        .count() as f32
        / a.len() as f32
}

impl AutoTurn {
    /// A new live frame; true means: capture now.
    pub fn feed(&mut self, thumb: &[u8], now: Instant) -> bool {
        let Some(reference) = &self.reference else {
            self.reference = Some(thumb.to_vec());
            self.prev = Some(thumb.to_vec());
            return false;
        };
        let since_prev = self.prev.as_deref().map_or(1.0, |p| changed(thumb, p));
        let since_capture = changed(thumb, reference);
        self.prev = Some(thumb.to_vec());
        if !self.turning {
            if since_capture > MOVING {
                self.turning = true;
                self.peak = since_capture;
                self.still_since = None;
            }
            return false;
        }
        self.peak = self.peak.max(since_capture);
        if since_prev >= STILL {
            self.still_since = None;
            return false;
        }
        let since = *self.still_since.get_or_insert(now);
        if now.duration_since(since) < SETTLE || !has_page(thumb) {
            return false;
        }
        self.turning = false;
        self.still_since = None;
        if self.peak >= SWEEP || since_capture > NEW_PAGE {
            // The next frame is the new reference: the page just captured.
            self.reference = None;
            true
        } else {
            false
        }
    }

    /// After a capture by other means (button, Space, voice): the view
    /// now is what was captured.
    pub fn captured(&mut self) {
        self.reference = None;
        self.turning = false;
        self.still_since = None;
    }

    pub fn phase(&self, now: Instant) -> Phase {
        match (self.turning, self.still_since) {
            (false, _) => Phase::Waiting,
            (true, None) => Phase::Turning,
            (true, Some(t)) => Phase::Settling(
                (now.duration_since(t).as_secs_f32() / SETTLE.as_secs_f32()).min(1.0),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(v: u8) -> Vec<u8> {
        vec![v; (THUMB.0 * THUMB.1) as usize]
    }

    /// A page (`page`) with a hand over part of it (`hand` share covered).
    fn view(page: u8, hand: f32) -> Vec<u8> {
        let mut f = frame(page);
        let n = (f.len() as f32 * hand) as usize;
        f[..n].fill(200);
        f
    }

    fn run(at: &mut Instant, a: &mut AutoTurn, f: &[u8], frames: usize) -> usize {
        let mut fired = 0;
        for _ in 0..frames {
            *at += Duration::from_millis(100);
            fired += a.feed(f, *at) as usize;
        }
        fired
    }

    #[test]
    fn a_turned_page_is_captured_once_when_it_settles() {
        let (mut t, mut a) = (Instant::now(), AutoTurn::default());
        assert_eq!(run(&mut t, &mut a, &view(100, 0.0), 10), 0, "nothing moves");
        // The page turns: the view keeps changing.
        for k in 0..6u8 {
            assert_eq!(run(&mut t, &mut a, &view(40 + k * 25, 0.3), 1), 0);
        }
        assert_eq!(a.phase(t), Phase::Turning);
        // The new page lies still: captured after the settle time, once.
        assert_eq!(run(&mut t, &mut a, &view(160, 0.0), 5), 0);
        assert!(matches!(a.phase(t), Phase::Settling(_)));
        assert_eq!(run(&mut t, &mut a, &view(160, 0.0), 20), 1);
        assert_eq!(a.phase(t), Phase::Waiting);
    }

    #[test]
    fn a_hand_that_comes_and_goes_captures_nothing() {
        let (mut t, mut a) = (Instant::now(), AutoTurn::default());
        run(&mut t, &mut a, &view(100, 0.0), 5);
        for k in 1..5 {
            run(&mut t, &mut a, &view(100, k as f32 * 0.04), 1);
        }
        assert_eq!(run(&mut t, &mut a, &view(100, 0.0), 30), 0);
        assert_eq!(a.phase(t), Phase::Waiting);
    }

    #[test]
    fn a_turned_page_that_looks_like_the_last_is_still_captured() {
        let (mut t, mut a) = (Instant::now(), AutoTurn::default());
        run(&mut t, &mut a, &view(100, 0.0), 5);
        for k in 1..6u8 {
            run(&mut t, &mut a, &view(100, k as f32 * 0.15), 1);
        }
        assert_eq!(run(&mut t, &mut a, &view(100, 0.0), 20), 1);
    }

    #[test]
    fn the_empty_mat_is_not_captured() {
        let (mut t, mut a) = (Instant::now(), AutoTurn::default());
        run(&mut t, &mut a, &view(100, 0.0), 5);
        run(&mut t, &mut a, &view(30, 0.5), 1);
        assert_eq!(run(&mut t, &mut a, &frame(30), 30), 0, "book lifted away");
        assert_eq!(run(&mut t, &mut a, &view(150, 0.0), 20), 1, "and put back");
    }

    #[test]
    fn a_hand_held_still_does_not_wait_forever() {
        // A page held flat by hand (finger cots): still, different → captured.
        let (mut t, mut a) = (Instant::now(), AutoTurn::default());
        run(&mut t, &mut a, &view(100, 0.0), 5);
        run(&mut t, &mut a, &view(140, 0.2), 1);
        assert_eq!(run(&mut t, &mut a, &view(140, 0.1), 20), 1);
    }
}
