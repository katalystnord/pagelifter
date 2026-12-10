//! Watching for a moved camera: a live frame, at most every [`EVERY`], is
//! compared with the empty mat measured for the calibration in use
//! (`pagelifter_pages::moved`). Only empty frames tell anything; a mat with
//! no fixed detail in view cannot tell at all, and the Mat card says so.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use crossbeam_channel::Receiver;
use image::RgbImage;
use pagelifter_pages::MatCheck;

/// How often a live frame is compared.
pub const EVERY: Duration = Duration::from_secs(10);

/// What the Mat card shows about the camera's position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Watch {
    /// No empty mat measured for this calibration.
    NoMat,
    /// The mat is being read.
    Loading,
    /// The mat has no fixed detail: a move cannot be seen.
    CannotTell,
    /// Watching; nothing empty seen yet.
    Waiting,
    /// The last empty frame, and when it was seen.
    Seen(MatCheck, chrono::DateTime<chrono::Local>),
}

#[derive(Default)]
pub struct MatWatch {
    file: Option<(PathBuf, Option<SystemTime>)>,
    mat: Option<Arc<RgbImage>>,
    detail: Option<bool>,
    loading: Option<Receiver<Option<(RgbImage, bool)>>>,
    comparing: Option<Receiver<MatCheck>>,
    last: Option<(MatCheck, chrono::DateTime<chrono::Local>)>,
    next: Option<Instant>,
}

impl MatWatch {
    /// The state to show.
    pub fn watch(&self) -> Watch {
        match (&self.file, self.detail, self.last) {
            (None, ..) => Watch::NoMat,
            (_, None, _) => Watch::Loading,
            (_, Some(false), _) => Watch::CannotTell,
            (_, Some(true), None) => Watch::Waiting,
            (_, Some(true), Some((c, t))) => Watch::Seen(c, t),
        }
    }

    /// Follows the empty mat for the calibration in use: `file`, when it
    /// has been measured.
    pub fn set_mat(&mut self, file: Option<PathBuf>) {
        let key = file.map(|f| {
            let t = std::fs::metadata(&f).and_then(|m| m.modified()).ok();
            (f, t)
        });
        if key == self.file {
            return;
        }
        *self = MatWatch {
            file: key.clone(),
            ..Default::default()
        };
        let Some((f, _)) = key else { return };
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let r = crate::mat::load_mat(&f).map(|m| {
                let d = pagelifter_pages::moved::has_fixed_detail(&m);
                (m, d)
            });
            let _ = tx.send(r);
        });
        self.loading = Some(rx);
    }

    /// A live frame: compared when it is time and none is being compared.
    /// `frame` is only called then.
    pub fn feed(&mut self, frame: impl FnOnce() -> RgbImage) {
        let (Some(mat), Some(true), None) = (&self.mat, self.detail, &self.comparing) else {
            return;
        };
        let now = Instant::now();
        if self.next.is_some_and(|t| now < t) {
            return;
        }
        self.next = Some(now + EVERY);
        let (mat, frame) = (mat.clone(), frame());
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send(pagelifter_pages::moved::compare(&mat, &frame));
        });
        self.comparing = Some(rx);
    }

    /// Takes in finished work; returns a move first seen now.
    pub fn poll(&mut self) -> Option<MatCheck> {
        if let Some(rx) = &self.loading
            && let Ok(r) = rx.try_recv()
        {
            self.loading = None;
            match r {
                Some((m, d)) => {
                    self.mat = Some(Arc::new(m));
                    self.detail = Some(d);
                }
                None => self.file = None,
            }
        }
        let rx = self.comparing.as_ref()?;
        let c = rx.try_recv().ok()?;
        self.comparing = None;
        if c == MatCheck::NotEmpty {
            return None; // tells nothing; the last empty frame stands
        }
        let was_moved = matches!(self.last, Some((MatCheck::Moved { .. }, _)));
        self.last = Some((c, chrono::Local::now()));
        (matches!(c, MatCheck::Moved { .. }) && !was_moved).then_some(c)
    }

    pub fn busy(&self) -> bool {
        self.loading.is_some() || self.comparing.is_some()
    }
}

/// The move in words: "the mat looks 4 % larger (the camera is lower),
/// shifted 3 % of the view".
pub fn describe(scale: f32, shift: [f32; 2]) -> String {
    let mut parts = Vec::new();
    let pct = (scale - 1.0) * 100.0;
    if pct.abs() >= 1.5 {
        parts.push(if pct > 0.0 {
            format!("the mat looks {pct:.0} % larger (the camera is lower)")
        } else {
            format!("the mat looks {:.0} % smaller (the camera is higher)", -pct)
        });
    }
    let s = shift[0].hypot(shift[1]) * 100.0;
    if s >= 2.0 {
        parts.push(format!("shifted {s:.0} % of the view"));
    }
    if parts.is_empty() {
        "it has moved slightly".to_string()
    } else {
        parts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(w: &mut MatWatch) -> Option<MatCheck> {
        let t = Instant::now();
        loop {
            let r = w.poll();
            if r.is_some() || !w.busy() || t.elapsed() > Duration::from_secs(30) {
                return r;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A plain mat cannot tell; one with detail watches, and a frame of it
    /// seen larger is a move, said once.
    #[test]
    fn a_mat_with_detail_is_watched_a_plain_one_cannot_tell() {
        let d = tempfile::tempdir().unwrap();
        let plain = d.path().join("plain.png");
        RgbImage::from_pixel(800, 600, image::Rgb([30, 30, 30]))
            .save(&plain)
            .unwrap();
        let mut w = MatWatch::default();
        w.set_mat(Some(plain));
        assert_eq!(w.watch(), Watch::Loading);
        wait(&mut w);
        assert_eq!(w.watch(), Watch::CannotTell);

        // A checkerboard with a frame round it: detail both ways.
        let scene = |scale: f32| {
            RgbImage::from_fn(800, 600, |x, y| {
                let (u, v) = (
                    (x as f32 - 400.0) / scale + 400.0,
                    (y as f32 - 300.0) / scale + 300.0,
                );
                let on = ((u / 37.0) as i32 + (v / 29.0) as i32) % 2 == 0;
                image::Rgb(if on { [180, 150, 110] } else { [120, 95, 70] })
            })
        };
        let detailed = d.path().join("desk.png");
        scene(1.0).save(&detailed).unwrap();
        w.set_mat(Some(detailed));
        wait(&mut w);
        assert_eq!(w.watch(), Watch::Waiting);
        w.feed(|| scene(1.0));
        assert_eq!(wait(&mut w), None);
        assert!(
            matches!(w.watch(), Watch::Seen(MatCheck::Same, _)),
            "{:?}",
            w.watch()
        );
        w.next = None;
        w.feed(|| scene(1.06));
        assert!(matches!(wait(&mut w), Some(MatCheck::Moved { .. })));
        // Said once, while it stays moved.
        w.next = None;
        w.feed(|| scene(1.06));
        assert_eq!(wait(&mut w), None);
    }

    #[test]
    fn a_move_is_put_in_words() {
        assert_eq!(
            describe(1.04, [0.0, 0.0]),
            "the mat looks 4 % larger (the camera is lower)"
        );
        assert_eq!(
            describe(0.97, [0.03, 0.0]),
            "the mat looks 3 % smaller (the camera is higher), shifted 3 % of the view"
        );
    }
}
