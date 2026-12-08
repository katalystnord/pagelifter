//! Camera access for PageLifter: any camera looking down at a book.
//!
//! - Linux: every camera through Video4Linux2 ([`Source::Webcam`]). A
//!   document camera with a UVC still mode (the ScanMax 320 on the desk
//!   here) is also driven from user space over libusb (see RESEARCH.md,
//!   "Full-size stills on Linux"): its live view and full-size stills
//!   without restarting the stream, so the lens stays where autofocus put
//!   it. Its scan button is read through evdev.
//! - macOS and Windows: every camera through the system's own camera API
//!   (AVFoundation, Media Foundation). A scan button that types Space
//!   works there as the Space key does.
//!
//! A synthetic backend ([`Camera::open_fake`]) produces the same events
//! without hardware, for UI tests and screenshots.

#[cfg(target_os = "linux")]
mod button;
mod fake;
#[cfg(target_os = "linux")]
mod scanmax;
#[cfg(target_os = "linux")]
mod webcam;
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[path = "webcam_os.rs"]
mod webcam;

use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};

#[cfg(target_os = "linux")]
pub use button::{ButtonEvent, ScanButton};
pub use fake::synthetic_spread;
#[cfg(not(target_os = "linux"))]
pub use no_button::{ButtonEvent, ScanButton};

/// A camera found on the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    /// What the camera calls itself.
    pub name: String,
    /// How to open it: the device node on Linux (/dev/video2), the
    /// system's index or id for it elsewhere.
    pub path: std::path::PathBuf,
    /// Where it is plugged in (stable across reboots for the same port),
    /// or the system's own description of it.
    pub bus: String,
    /// Its largest frame ((0, 0): learnt when it is opened).
    pub max: (u32, u32),
    /// USB vendor and product id, when known.
    pub usb: Option<(u16, u16)>,
}

/// Where the scan button is read only on Linux: elsewhere it types Space,
/// which PageLifter takes as Capture while it has the focus.
#[cfg(not(target_os = "linux"))]
mod no_button {
    use crossbeam_channel::Receiver;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum ButtonEvent {
        Pressed,
        Ready,
        Unavailable(String),
    }

    pub struct ScanButton {
        events: Receiver<ButtonEvent>,
    }

    impl ScanButton {
        pub fn spawn() -> ScanButton {
            let (tx, rx) = crossbeam_channel::unbounded();
            let _ = tx.send(ButtonEvent::Unavailable(
                "a scan button that types Space captures while PageLifter is in front".into(),
            ));
            ScanButton { events: rx }
        }

        pub fn events(&self) -> &Receiver<ButtonEvent> {
            &self.events
        }
    }
}

/// Commands sent to a camera thread.
#[derive(Debug, Clone)]
pub enum Command {
    /// Take one still at full resolution.
    TriggerStill,
    /// Change the focus mode on the running stream.
    SetFocus(FocusMode),
    /// Stop streaming and release the camera.
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusMode {
    /// Continuous autofocus (works on the preview stream).
    Auto,
    /// Fixed lens position, 0–1023 on the ScanMax.
    Manual(u16),
}

/// A JPEG frame from the camera, untouched.
#[derive(Clone)]
pub struct Frame {
    pub jpeg: std::sync::Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
}

/// A full-resolution still.
#[derive(Clone)]
pub struct Still {
    pub frame: Frame,
    /// Time from trigger to the complete still.
    pub latency: Duration,
    /// Focus state when the still was taken.
    pub focus: FocusReport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FocusReport {
    pub auto: bool,
    /// Lens position as the camera reports it (the AF result when AF is on).
    pub position: Option<u16>,
}

/// What a camera's focus can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FocusCaps {
    /// It can focus by itself.
    pub auto: bool,
    /// It can be set to a lens position in this range.
    pub manual: Option<(u16, u16)>,
}

impl FocusCaps {
    /// The ScanMax (and the synthetic camera that stands in for it).
    pub const SCANMAX: FocusCaps = FocusCaps {
        auto: true,
        manual: Some((0, 1023)),
    };
}

#[derive(Debug, Clone, PartialEq)]
pub enum CameraStatus {
    Connecting,
    Streaming {
        width: u32,
        height: u32,
        fps: f32,
        /// What the camera's focus can do.
        focus: FocusCaps,
        /// The size of a shot (larger than the live view for the ScanMax,
        /// and for a webcam whose largest size is too big to stream live).
        still: (u32, u32),
    },
    Failed(String),
    Stopped,
}

/// Events from a camera thread (previews arrive separately, see [`Camera::previews`]).
#[derive(Clone)]
pub enum Event {
    Status(CameraStatus),
    Still(Still),
    /// A trigger was not answered with a still.
    StillFailed(String),
    Focus(FocusReport),
    Log(String),
}

/// Which camera a [`Camera`] is talking to — shown in the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameraKind {
    ScanMax,
    /// Any other camera, by the name it gives itself.
    Webcam(String),
    Fake,
}

/// A camera that can be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The Joyusing ScanMax 320, driven directly for its full-size stills.
    ScanMax,
    /// Any other camera.
    Webcam(CameraInfo),
}

impl Source {
    /// The name to show.
    pub fn name(&self) -> String {
        match self {
            Source::ScanMax => "Document camera (full-size stills)".into(),
            Source::Webcam(c) => c.name.clone(),
        }
    }

    /// What it shoots at, in words: "6528 × 4896 stills" (empty until
    /// known).
    pub fn size(&self) -> String {
        match self {
            Source::ScanMax => "6528 × 4896 stills".into(),
            Source::Webcam(c) if c.max.0 == 0 => String::new(),
            Source::Webcam(c) => format!("{} × {}", c.max.0, c.max.1),
        }
    }

    /// A key to remember the choice by: the same camera on the same port
    /// keeps it.
    pub fn key(&self) -> String {
        match self {
            Source::ScanMax => "scanmax".into(),
            Source::Webcam(c) => format!("v4l:{}:{}", c.name, c.bus),
        }
    }
}

/// The cameras plugged in now: the ScanMax first when it is there, then
/// every other camera. (While PageLifter holds the ScanMax its video nodes
/// are gone; it is found on the USB bus instead.)
pub fn sources() -> Vec<Source> {
    let mut out = Vec::new();
    #[cfg(target_os = "linux")]
    if scanmax::present() {
        out.push(Source::ScanMax);
    }
    #[cfg(target_os = "linux")]
    let others = webcam::list()
        .into_iter()
        .filter(|c| c.usb != Some((scanmax::VID, scanmax::PID)));
    #[cfg(not(target_os = "linux"))]
    let others = webcam::list().into_iter();
    out.extend(others.map(Source::Webcam));
    out
}

/// Handle to a camera running on its own thread.
pub struct Camera {
    pub kind: CameraKind,
    commands: Sender<Command>,
    events: Receiver<Event>,
    previews: Receiver<Frame>,
    thread: Option<JoinHandle<()>>,
}

impl Camera {
    /// Open the ScanMax 320 through libusb. Failures arrive as
    /// `Event::Status(CameraStatus::Failed(..))`, never as a panic.
    pub fn open_scanmax(initial_focus: FocusMode) -> Camera {
        Self::spawn(CameraKind::ScanMax, move |cmd, ev, pv| {
            #[cfg(target_os = "linux")]
            scanmax::run(cmd, ev, pv, initial_focus);
            #[cfg(not(target_os = "linux"))]
            {
                let _ = (cmd, pv, initial_focus);
                let _ = ev.send(Event::Status(CameraStatus::Failed(
                    "full-size stills over USB are for Linux; choose the camera from the list"
                        .into(),
                )));
            }
        })
    }

    /// Open `source`.
    pub fn open(source: &Source, initial_focus: FocusMode) -> Camera {
        match source {
            Source::ScanMax => Self::open_scanmax(initial_focus),
            Source::Webcam(c) => {
                let path = c.path.clone();
                Self::spawn(CameraKind::Webcam(c.name.clone()), move |cmd, ev, pv| {
                    webcam::run(path, cmd, ev, pv, initial_focus)
                })
            }
        }
    }

    /// A synthetic camera: a book spread on a dark mat.
    pub fn open_fake() -> Camera {
        Self::spawn(CameraKind::Fake, |c, e, p| fake::run(c, e, p, None))
    }

    /// The synthetic camera, returning `jpeg` (width × height) for every still.
    pub fn open_fake_with_still(jpeg: Vec<u8>, width: u32, height: u32) -> Camera {
        let still = Some((std::sync::Arc::new(jpeg), width, height));
        Self::spawn(CameraKind::Fake, move |c, e, p| fake::run(c, e, p, still))
    }

    fn spawn(
        kind: CameraKind,
        body: impl FnOnce(Receiver<Command>, Sender<Event>, Sender<Frame>) + Send + 'static,
    ) -> Camera {
        let (ctx, crx) = crossbeam_channel::unbounded();
        let (etx, erx) = crossbeam_channel::unbounded();
        // Previews: keep at most two; the camera thread drops frames the UI
        // hasn't taken yet rather than queueing stale ones.
        let (ptx, prx) = crossbeam_channel::bounded(2);
        let thread = std::thread::Builder::new()
            .name(format!("camera-{kind:?}"))
            .spawn(move || body(crx, etx, ptx))
            .expect("spawn camera thread");
        Camera {
            kind,
            commands: ctx,
            events: erx,
            previews: prx,
            thread: Some(thread),
        }
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.commands.send(cmd);
    }

    pub fn events(&self) -> &Receiver<Event> {
        &self.events
    }

    pub fn previews(&self) -> &Receiver<Frame> {
        &self.previews
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
