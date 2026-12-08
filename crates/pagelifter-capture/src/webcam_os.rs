//! Cameras on macOS and Windows, through the system's own camera API
//! (AVFoundation, Media Foundation) by way of `nokhwa`.
//!
//! It streams at the camera's largest size, Motion-JPEG when the camera
//! sends it (passed on untouched), anything else decoded and encoded to
//! JPEG here. A still is the next whole frame after the trigger, as for a
//! webcam on Linux. Focus is driven through the camera's focus control
//! when it has one.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{
    ApiBackend, CameraIndex, ControlValueDescription, ControlValueSetter, FrameFormat,
    KnownCameraControl, KnownCameraControlFlag, RequestedFormat, RequestedFormatType,
};

use crate::{
    CameraInfo, CameraStatus, Command, Event, FocusCaps, FocusMode, FocusReport, Frame, Still,
};

/// The cameras the system offers. The largest size is learnt when one is
/// opened (asking every camera for its sizes would open each in turn).
pub fn list() -> Vec<CameraInfo> {
    #[cfg(target_os = "macos")]
    if !nokhwa::nokhwa_check() {
        // macOS asks the user once; until then no camera is listed.
        nokhwa::nokhwa_initialize(|_| {});
    }
    let Ok(cams) = nokhwa::query(ApiBackend::Auto) else {
        return Vec::new();
    };
    cams.into_iter()
        .map(|c| CameraInfo {
            name: c.human_name(),
            path: index_of(c.index()).into(),
            bus: c.misc(),
            max: (0, 0),
            usb: None,
        })
        .collect()
}

fn index_of(i: &CameraIndex) -> String {
    match i {
        CameraIndex::Index(n) => n.to_string(),
        CameraIndex::String(s) => s.clone(),
    }
}

pub fn run(
    path: std::path::PathBuf,
    commands: Receiver<Command>,
    events: Sender<Event>,
    previews: Sender<Frame>,
    initial_focus: FocusMode,
) {
    let _ = events.send(Event::Status(CameraStatus::Connecting));
    let id = path.to_string_lossy().to_string();
    let index = id
        .parse::<u32>()
        .map_or(CameraIndex::String(id.clone()), CameraIndex::Index);
    let mut focus = initial_focus;
    loop {
        match stream(index.clone(), &commands, &events, &previews, focus) {
            // Back to autofocus: the camera opened afresh focuses itself.
            Ok(true) => focus = FocusMode::Auto,
            Ok(false) => {
                let _ = events.send(Event::Status(CameraStatus::Stopped));
                return;
            }
            Err(e) => {
                let _ = events.send(Event::Status(CameraStatus::Failed(format!("{e:#}"))));
                return;
            }
        }
    }
}

fn stream(
    index: CameraIndex,
    commands: &Receiver<Command>,
    events: &Sender<Event>,
    previews: &Sender<Frame>,
    initial_focus: FocusMode,
) -> anyhow::Result<bool> {
    let want = RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestResolution);
    let mut cam = nokhwa::Camera::new(index, want)?;
    cam.open_stream()?;
    let res = cam.resolution();
    let (w, h) = (res.width(), res.height());
    let caps = focus_caps(&cam);
    set_focus(&mut cam, initial_focus, events);
    let mut manual = matches!(initial_focus, FocusMode::Manual(_));
    let streaming = |fps: f32| {
        Event::Status(CameraStatus::Streaming {
            width: w,
            height: h,
            fps,
            focus: caps,
            still: (w, h),
        })
    };
    let mut still_at: Option<(Instant, u32)> = None;
    let (mut frames, mut since, mut fps) = (0u32, Instant::now(), 0.0f32);
    let mut announced = false;
    loop {
        loop {
            match commands.try_recv() {
                Ok(Command::Shutdown) | Err(TryRecvError::Disconnected) => {
                    let _ = cam.stop_stream();
                    return Ok(false);
                }
                Ok(Command::TriggerStill) => {
                    if still_at.is_none() {
                        // Frames already on their way may be older than
                        // the press.
                        still_at = Some((Instant::now(), 2));
                    }
                }
                Ok(Command::SetFocus(FocusMode::Auto)) if manual => {
                    let _ = cam.stop_stream();
                    return Ok(true);
                }
                Ok(Command::SetFocus(m)) => {
                    manual = matches!(m, FocusMode::Manual(_));
                    set_focus(&mut cam, m, events);
                    let _ = events.send(Event::Focus(focus_now(&cam)));
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        let buf = match cam.frame() {
            Ok(b) => b,
            Err(e) => {
                if let Some((t0, _)) = still_at.take() {
                    let _ = events.send(Event::StillFailed(format!(
                        "no frame after {:.1} s: {e}",
                        t0.elapsed().as_secs_f32()
                    )));
                }
                return Err(anyhow::anyhow!("{e}"));
            }
        };
        let r = buf.resolution();
        let jpeg = if buf.source_frame_format() == FrameFormat::MJPEG {
            buf.buffer().to_vec()
        } else {
            let mut rgb = vec![0u8; (r.width() * r.height() * 3) as usize];
            if buf.decode_image_to_buffer::<RgbFormat>(&mut rgb).is_err() {
                continue;
            }
            let mut out = Vec::new();
            if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92)
                .encode(&rgb, r.width(), r.height(), image::ExtendedColorType::Rgb8)
                .is_err()
            {
                continue;
            }
            out
        };
        let frame = Frame {
            jpeg: Arc::new(jpeg),
            width: r.width(),
            height: r.height(),
        };
        frames += 1;
        let dt = since.elapsed().as_secs_f32();
        if dt >= 1.0 {
            fps = frames as f32 / dt;
            frames = 0;
            since = Instant::now();
            let _ = events.send(streaming(fps));
            announced = true;
        } else if !announced {
            let _ = events.send(streaming(fps));
            announced = true;
        }
        if let Some((t0, skip)) = still_at {
            if skip > 0 {
                still_at = Some((t0, skip - 1));
            } else {
                still_at = None;
                let _ = events.send(Event::Still(Still {
                    frame: frame.clone(),
                    latency: t0.elapsed(),
                    focus: focus_now(&cam),
                }));
            }
        }
        let _ = previews.try_send(frame);
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn focus_caps(cam: &nokhwa::Camera) -> FocusCaps {
    let Ok(c) = cam.camera_control(KnownCameraControl::Focus) else {
        return FocusCaps::default();
    };
    let auto = c.flag().iter().any(|f| {
        matches!(
            f,
            KnownCameraControlFlag::Automatic | KnownCameraControlFlag::Continuous
        )
    });
    let manual = match c.description() {
        ControlValueDescription::IntegerRange { min, max, .. } => Some((
            (*min).clamp(0, u16::MAX as i64) as u16,
            (*max).clamp(0, u16::MAX as i64) as u16,
        )),
        _ => None,
    };
    FocusCaps { auto, manual }
}

fn focus_now(cam: &nokhwa::Camera) -> FocusReport {
    let Ok(c) = cam.camera_control(KnownCameraControl::Focus) else {
        return FocusReport::default();
    };
    let auto = c.flag().iter().any(|f| {
        matches!(
            f,
            KnownCameraControlFlag::Automatic | KnownCameraControlFlag::Continuous
        )
    });
    let position = match c.value() {
        ControlValueSetter::Integer(v) => Some(v.clamp(0, u16::MAX as i64) as u16),
        _ => None,
    };
    FocusReport { auto, position }
}

/// Manual focus sets the lens. Auto is what these cameras do when opened;
/// the system APIs give no portable way back to it once set by hand, so
/// [`stream`] opens the camera again for that.
fn set_focus(cam: &mut nokhwa::Camera, m: FocusMode, events: &Sender<Event>) {
    match m {
        FocusMode::Manual(v) => {
            if let Err(e) = cam.set_camera_control(
                KnownCameraControl::Focus,
                ControlValueSetter::Integer(v as i64),
            ) {
                let _ = events.send(Event::Log(format!("focus: {e}")));
            }
        }
        FocusMode::Auto => {}
    }
}
