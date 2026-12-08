//! Any other camera: a webcam or document camera through Video4Linux2.
//!
//! It streams at its largest size (Motion-JPEG when it offers it, else
//! YUYV, which is encoded to JPEG here). A still is the next whole frame
//! after the trigger, at that size: most webcams have no separate still
//! mode. Focus is driven through the standard V4L2 focus controls when the
//! camera has them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use v4l::buffer::Type;
use v4l::control::{Control, Value};
use v4l::framesize::FrameSizeEnum;
use v4l::io::traits::CaptureStream;
use v4l::prelude::*;
use v4l::video::Capture;
use v4l::{Format, FourCC};

use crate::{CameraStatus, Command, Event, FocusMode, FocusReport, Frame, Still};

/// V4L2_CID_FOCUS_AUTO and V4L2_CID_FOCUS_ABSOLUTE.
const CID_FOCUS_AUTO: u32 = 0x009a_090c;
const CID_FOCUS_ABSOLUTE: u32 = 0x009a_090a;

/// A camera found on the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    /// What the camera calls itself.
    pub name: String,
    /// The device node, e.g. /dev/video2.
    pub path: PathBuf,
    /// Where it is plugged in (stable across reboots for the same port).
    pub bus: String,
    /// Its largest frame.
    pub max: (u32, u32),
    /// USB vendor and product id, when it is a USB camera.
    pub usb: Option<(u16, u16)>,
}

/// Video4Linux2 cameras that can capture frames (metadata and output nodes
/// are left out), largest first within a camera's nodes.
pub fn list() -> Vec<CameraInfo> {
    let mut out: Vec<CameraInfo> = Vec::new();
    let mut nodes = v4l::context::enum_devices();
    nodes.sort_by_key(|n| n.index());
    for n in nodes {
        let Ok(dev) = Device::with_path(n.path()) else {
            continue;
        };
        let Ok(caps) = dev.query_caps() else { continue };
        let Some((_, w, h)) = best_format(&dev) else {
            continue;
        };
        if out.iter().any(|c| c.bus == caps.bus) {
            continue; // a second node of the same camera
        }
        out.push(CameraInfo {
            name: caps.card.trim().to_string(),
            path: n.path().to_path_buf(),
            bus: caps.bus,
            max: (w, h),
            usb: usb_id(n.path()),
        });
    }
    out
}

/// USB vendor and product id of a video node, from sysfs.
fn usb_id(node: &Path) -> Option<(u16, u16)> {
    let name = node.file_name()?;
    let dev = Path::new("/sys/class/video4linux")
        .join(name)
        .join("device");
    // The node's device is the USB interface; its parent is the device.
    let usb = std::fs::canonicalize(dev).ok()?.parent()?.to_path_buf();
    let hex = |f: &str| {
        let s = std::fs::read_to_string(usb.join(f)).ok()?;
        u16::from_str_radix(s.trim(), 16).ok()
    };
    Some((hex("idVendor")?, hex("idProduct")?))
}

/// A frame format and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mode {
    fourcc: FourCC,
    w: u32,
    h: u32,
}

/// Every size the camera offers in its best format (Motion-JPEG when it
/// has it, else YUYV), smallest first.
fn modes(dev: &Device) -> Vec<Mode> {
    let formats = dev.enum_formats().unwrap_or_default();
    for want in [FourCC::new(b"MJPG"), FourCC::new(b"YUYV")] {
        if !formats.iter().any(|f| f.fourcc == want) {
            continue;
        }
        let mut out: Vec<Mode> = dev
            .enum_framesizes(want)
            .unwrap_or_default()
            .into_iter()
            .map(|s| match s.size {
                FrameSizeEnum::Discrete(d) => (d.width, d.height),
                FrameSizeEnum::Stepwise(s) => (s.max_width, s.max_height),
            })
            .map(|(w, h)| Mode { fourcc: want, w, h })
            .collect();
        if !out.is_empty() {
            out.sort_by_key(|m| m.w as u64 * m.h as u64);
            return out;
        }
    }
    Vec::new()
}

/// The largest size, the one shots are taken at.
fn best_format(dev: &Device) -> Option<(FourCC, u32, u32)> {
    modes(dev).last().map(|m| (m.fourcc, m.w, m.h))
}

/// The live view's widest size: up to 4K a camera streams at its full size
/// (decoded fast enough for a smooth live view, and a shot is instant);
/// a larger camera streams smaller and switches to the full size for a
/// shot, which costs ≈ 1.5 s while its exposure settles again.
/// `PAGELIFTER_WEBCAM_LIVE_MAX` lowers it (to try the switch with a small
/// camera).
fn live_max() -> u32 {
    std::env::var("PAGELIFTER_WEBCAM_LIVE_MAX")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3840)
}

/// (live view, shot): the shot at the largest size; the live view at the
/// largest size no wider than `max` with the same proportions (within
/// 3 %), else the shot's own.
fn plan(modes: &[Mode], max: u32) -> Option<(Mode, Mode)> {
    let shot = *modes.last()?;
    if shot.w <= max {
        return Some((shot, shot));
    }
    let aspect = shot.w as f64 / shot.h as f64;
    let live = modes
        .iter()
        .rev()
        .find(|m| m.w <= max && ((m.w as f64 / m.h as f64) / aspect - 1.0).abs() < 0.03)
        .copied()
        .unwrap_or(shot);
    Some((live, shot))
}

pub(crate) fn run(
    path: PathBuf,
    commands: Receiver<Command>,
    events: Sender<Event>,
    previews: Sender<Frame>,
    initial_focus: FocusMode,
) {
    let _ = events.send(Event::Status(CameraStatus::Connecting));
    match stream(&path, &commands, &events, &previews, initial_focus) {
        Ok(()) => {
            let _ = events.send(Event::Status(CameraStatus::Stopped));
        }
        Err(e) => {
            let _ = events.send(Event::Status(CameraStatus::Failed(format!(
                "{}: {e:#}",
                path.display()
            ))));
        }
    }
}

fn stream(
    path: &Path,
    commands: &Receiver<Command>,
    events: &Sender<Event>,
    previews: &Sender<Frame>,
    initial_focus: FocusMode,
) -> anyhow::Result<()> {
    let dev = Device::with_path(path)?;
    let (live, shot) = plan(&modes(&dev), live_max())
        .ok_or_else(|| anyhow::anyhow!("no Motion-JPEG or YUYV frames"))?;
    let focus = Focus::new(&dev);
    focus.apply(&dev, initial_focus, events);
    let live = start(&dev, live)?;
    let mut s = open_stream(&dev)?;
    let streaming = |fps: f32| {
        Event::Status(CameraStatus::Streaming {
            focus: focus.caps(),
            width: live.w,
            height: live.h,
            fps,
            still: (shot.w, shot.h),
        })
    };

    // Frames already queued when a still is asked for may be older than
    // the press: skip as many as there are buffers.
    let mut still_at: Option<(Instant, u32)> = None;
    let (mut frames, mut since, mut fps) = (0u32, Instant::now(), 0.0f32);
    let mut announced = false;
    loop {
        loop {
            match commands.try_recv() {
                Ok(Command::Shutdown) | Err(TryRecvError::Disconnected) => return Ok(()),
                Ok(Command::TriggerStill) if shot.w != live.w => {
                    // Switch to the full size for one frame, then back.
                    let t0 = Instant::now();
                    drop(s);
                    let r = grab(&dev, shot);
                    start(&dev, live)?;
                    s = open_stream(&dev)?;
                    let _ = events.send(match r {
                        Ok(frame) => Event::Still(Still {
                            frame,
                            latency: t0.elapsed(),
                            focus: focus.read(&dev),
                        }),
                        Err(e) => Event::StillFailed(format!("full-size frame: {e:#}")),
                    });
                }
                Ok(Command::TriggerStill) => {
                    if still_at.is_none() {
                        still_at = Some((Instant::now(), 4));
                    } else {
                        let _ = events.send(Event::Log("still already in progress".into()));
                    }
                }
                Ok(Command::SetFocus(m)) => {
                    focus.apply(&dev, m, events);
                    let _ = events.send(Event::Focus(focus.read(&dev)));
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        let (buf, meta) = match s.next() {
            Ok(v) => v,
            Err(e) => {
                if let Some((t0, _)) = still_at.take() {
                    let _ = events.send(Event::StillFailed(format!(
                        "no frame after {:.1} s: {e}",
                        t0.elapsed().as_secs_f32()
                    )));
                }
                return Err(e.into());
            }
        };
        let Some(frame) = to_frame(buf, meta.bytesused, live) else {
            continue;
        };

        frames += 1;
        let dt = since.elapsed().as_secs_f32();
        if dt >= 1.0 {
            fps = frames as f32 / dt;
            frames = 0;
            since = Instant::now();
            let _ = events.send(streaming(fps));
            let _ = events.send(Event::Focus(focus.read(&dev)));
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
                    focus: focus.read(&dev),
                }));
            }
        }
        let _ = previews.try_send(frame);
    }
}

/// Sets the camera to `m`; returns what it took.
fn start(dev: &Device, m: Mode) -> anyhow::Result<Mode> {
    let got = dev.set_format(&Format::new(m.w, m.h, m.fourcc))?;
    Ok(Mode {
        fourcc: got.fourcc,
        w: got.width,
        h: got.height,
    })
}

fn open_stream(dev: &Device) -> anyhow::Result<MmapStream<'static>> {
    let mut s = MmapStream::with_buffers(dev, Type::VideoCapture, 4)?;
    s.set_timeout(Duration::from_secs(3));
    Ok(s)
}

/// One frame at `m`: the stream started afresh, and frames skipped until
/// the camera's exposure has settled after the switch (it starts over, and
/// the first frames come out dark): two in a row within 3 % brightness,
/// after at least 3, for at most 2.5 s.
fn grab(dev: &Device, m: Mode) -> anyhow::Result<Frame> {
    let m = start(dev, m)?;
    let mut s = open_stream(dev)?;
    let t0 = Instant::now();
    let (mut n, mut last) = (0, None::<f32>);
    loop {
        let (buf, meta) = s.next()?;
        n += 1;
        let Some(f) = to_frame(buf, meta.bytesused, m) else {
            continue;
        };
        let b = brightness(&f.jpeg);
        let settled = matches!((last, b), (Some(a), Some(b)) if (b - a).abs() <= 0.03 * a.max(8.0));
        if (n >= 3 && settled) || t0.elapsed() > Duration::from_millis(2500) {
            return Ok(f);
        }
        last = b;
        if n > 90 {
            anyhow::bail!("exposure did not settle in {n} frames");
        }
    }
}

/// Mean brightness of a JPEG, from every 16th pixel.
fn brightness(jpeg: &[u8]) -> Option<f32> {
    let img = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).ok()?;
    let g = img.to_luma8();
    let (mut sum, mut n) = (0u64, 0u64);
    for p in g.as_raw().iter().step_by(16) {
        sum += *p as u64;
        n += 1;
    }
    (n > 0).then(|| sum as f32 / n as f32)
}

/// A frame as the camera sent it, as JPEG (YUYV is encoded here); None for
/// a broken one, which some cameras send now and then.
fn to_frame(buf: &[u8], bytesused: u32, m: Mode) -> Option<Frame> {
    let used = (bytesused as usize).min(buf.len());
    let data = &buf[..if used > 0 { used } else { buf.len() }];
    let jpeg = if m.fourcc == FourCC::new(b"MJPG") {
        if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
            return None;
        }
        data.to_vec()
    } else {
        yuyv_to_jpeg(data, m.w, m.h)?
    };
    Some(Frame {
        jpeg: Arc::new(jpeg),
        width: m.w,
        height: m.h,
    })
}

/// YUYV 4:2:2 → RGB → JPEG.
fn yuyv_to_jpeg(data: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let n = (w * h) as usize;
    if data.len() < n * 2 {
        return None;
    }
    let mut rgb = vec![0u8; n * 3];
    for (i, px) in data[..n * 2].chunks_exact(4).enumerate() {
        let (y0, u, y1, v) = (
            px[0] as f32,
            px[1] as f32 - 128.0,
            px[2] as f32,
            px[3] as f32 - 128.0,
        );
        for (k, y) in [y0, y1].into_iter().enumerate() {
            let o = (i * 2 + k) * 3;
            rgb[o] = (y + 1.402 * v).clamp(0.0, 255.0) as u8;
            rgb[o + 1] = (y - 0.344 * u - 0.714 * v).clamp(0.0, 255.0) as u8;
            rgb[o + 2] = (y + 1.772 * u).clamp(0.0, 255.0) as u8;
        }
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92)
        .encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some(out)
}

/// One control's range, when the camera has it (and it is not disabled).
/// Asked for by id: `Device::query_controls` panics on control types it
/// does not know, which ordinary laptop cameras have.
fn query(dev: &Device, id: u32) -> Option<(i64, i64)> {
    use v4l::v4l_sys::v4l2_queryctrl;
    // SAFETY: a zeroed v4l2_queryctrl is valid input; the ioctl fills it.
    unsafe {
        let mut q: v4l2_queryctrl = std::mem::zeroed();
        q.id = id;
        v4l::v4l2::ioctl(
            dev.handle().fd(),
            v4l::v4l2::vidioc::VIDIOC_QUERYCTRL,
            &mut q as *mut _ as *mut std::os::raw::c_void,
        )
        .ok()?;
        // V4L2_CTRL_FLAG_DISABLED
        if q.flags & 0x0001 != 0 {
            return None;
        }
        Some((q.minimum as i64, q.maximum as i64))
    }
}

/// The camera's focus controls, when it has them.
struct Focus {
    auto: bool,
    absolute: Option<(i64, i64)>,
}

impl Focus {
    fn new(dev: &Device) -> Focus {
        Focus {
            auto: query(dev, CID_FOCUS_AUTO).is_some(),
            absolute: query(dev, CID_FOCUS_ABSOLUTE),
        }
    }

    fn caps(&self) -> crate::FocusCaps {
        crate::FocusCaps {
            auto: self.auto,
            manual: self.absolute.map(|(lo, hi)| {
                (
                    lo.clamp(0, u16::MAX as i64) as u16,
                    hi.clamp(0, u16::MAX as i64) as u16,
                )
            }),
        }
    }

    fn apply(&self, dev: &Device, m: FocusMode, events: &Sender<Event>) {
        let r = match m {
            FocusMode::Auto if self.auto => dev.set_control(Control {
                id: CID_FOCUS_AUTO,
                value: Value::Boolean(true),
            }),
            FocusMode::Manual(p) => {
                let mut r = Ok(());
                if self.auto {
                    r = dev.set_control(Control {
                        id: CID_FOCUS_AUTO,
                        value: Value::Boolean(false),
                    });
                }
                if let (Ok(()), Some((lo, hi))) = (&r, self.absolute) {
                    r = dev.set_control(Control {
                        id: CID_FOCUS_ABSOLUTE,
                        value: Value::Integer((p as i64).clamp(lo, hi)),
                    });
                }
                r
            }
            FocusMode::Auto => Ok(()),
        };
        if let Err(e) = r {
            let _ = events.send(Event::Log(format!("focus change failed: {e}")));
        }
    }

    fn read(&self, dev: &Device) -> FocusReport {
        let auto = self.auto
            && matches!(
                dev.control(CID_FOCUS_AUTO).map(|c| c.value),
                Ok(Value::Boolean(true)) | Ok(Value::Integer(1))
            );
        let position = self
            .absolute
            .and_then(|_| match dev.control(CID_FOCUS_ABSOLUTE) {
                Ok(Control {
                    value: Value::Integer(v),
                    ..
                }) => u16::try_from(v).ok(),
                _ => None,
            });
        FocusReport { auto, position }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(w: u32, h: u32) -> Mode {
        Mode {
            fourcc: FourCC::new(b"MJPG"),
            w,
            h,
        }
    }

    #[test]
    fn a_camera_too_large_to_stream_live_switches_for_shots() {
        // Up to 4K: live at full size, the shot from the live view.
        let k4 = [m(1280, 720), m(1920, 1080), m(3840, 2160)];
        assert_eq!(plan(&k4, 3840), Some((m(3840, 2160), m(3840, 2160))));
        // 8K: live at the largest same-shaped size up to 4K, shots at 8K;
        // a size of other proportions is not taken for the live view.
        let k8 = [m(1920, 1080), m(2560, 1920), m(3840, 2160), m(7680, 4320)];
        assert_eq!(plan(&k8, 3840), Some((m(3840, 2160), m(7680, 4320))));
        // Nothing of the same shape small enough: live at the full size.
        assert_eq!(
            plan(&[m(640, 480), m(8000, 4500)], 3840).unwrap().0,
            m(8000, 4500)
        );
        assert_eq!(plan(&[], 3840), None);
    }
}
