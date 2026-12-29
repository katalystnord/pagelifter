//! User-space UVC driver for the Joyusing ScanMax 320 (3590:0410).
//!
//! Request sequence in RESEARCH.md, "Full-size stills on Linux"; first
//! prototyped in tools/uvc-still/uvc-still.c.

use std::ffi::c_void;
use std::ptr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TrySendError};
use rusb::ffi;
use rusb::{Context, DeviceHandle, UsbContext};

use crate::{CameraStatus, Command, Event, FocusMode, FocusReport, Frame, Still};

pub(crate) const VID: u16 = 0x3590;
pub(crate) const PID: u16 = 0x0410;
const IF_VC: u8 = 0;
const IF_VS: u8 = 1;
const EP_VIDEO: u8 = 0x82;
const ALT_VIDEO: u8 = 11; // 3 × 1024 bytes per microframe (the preview's own alt setting)
const CT_ID: u16 = 1; // camera terminal entity

const SET_CUR: u8 = 0x01;
const GET_CUR: u8 = 0x81;
const VS_PROBE: u16 = 1;
const VS_COMMIT: u16 = 2;
const VS_STILL_PROBE: u16 = 3;
const VS_STILL_COMMIT: u16 = 4;
const VS_STILL_TRIGGER: u16 = 5;
const CT_FOCUS_ABS: u16 = 6;
const CT_FOCUS_AUTO: u16 = 8;

/// MJPEG frame index 11 = 1600×1200 at 20 fps (autofocus works here).
const PREVIEW_FRAME: u8 = 11;
const PREVIEW_SIZE: (u32, u32) = (1600, 1200);
/// Still frame index 1 = 6528×4896.
const STILL_FRAME: u8 = 1;
const STILL_SIZE: (u32, u32) = (6528, 4896);

const NXFER: usize = 8;
const NPKT: usize = 32;
const FRAME_MAX: usize = 34 << 20; // still max frame size is 31.85 MB
const TIMEOUT: Duration = Duration::from_secs(2);
const STILL_TIMEOUT: Duration = Duration::from_secs(6);
/// No live frame for this long (and no still under way): the stream has
/// stalled and is started again.
const STALL: Duration = Duration::from_secs(3);
/// Restarts in a row without a single frame before giving up.
const MAX_RESTARTS: u32 = 5;

/// The stream stopped delivering frames though the camera is still there.
#[derive(Debug)]
struct Stalled;

impl std::fmt::Display for Stalled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the camera stopped sending pictures")
    }
}

impl std::error::Error for Stalled {}

/// Whether the live view has stalled: every transfer is gone, or no frame
/// has come for [`STALL`]. While a still is under way the camera may pause
/// the live view.
fn stalled(in_flight: usize, since_frame: Duration, still_pending: bool) -> bool {
    !still_pending && (in_flight == 0 || since_frame > STALL)
}

/// Whether a ScanMax is on the USB bus.
pub(crate) fn present() -> bool {
    rusb::devices().is_ok_and(|l| {
        l.iter().any(|d| {
            d.device_descriptor()
                .is_ok_and(|dd| dd.vendor_id() == VID && dd.product_id() == PID)
        })
    })
}

pub(crate) fn run(
    commands: Receiver<Command>,
    events: Sender<Event>,
    previews: Sender<Frame>,
    initial_focus: FocusMode,
) {
    let mut focus = initial_focus;
    let mut restarts = 0;
    loop {
        let _ = events.send(Event::Status(CameraStatus::Connecting));
        let end = match Session::open(events.clone(), previews.clone()) {
            Ok(mut s) => {
                let r = s.stream(&commands, &mut focus);
                if s.asm.preview_count > 0 {
                    restarts = 0; // it worked for a while: a new stall
                }
                s.close();
                r
            }
            Err(e) => Err(e),
        };
        let e = match end {
            Ok(()) => {
                let _ = events.send(Event::Status(CameraStatus::Stopped));
                return;
            }
            Err(e) => e,
        };
        // ⚑ A stalled stream (2026-12-29: on a busy computer every USB
        // transfer was dropped, and the live view stood still for good with
        // no word of it) is opened again; other failures are reported, also
        // when they come while opening it again.
        if !e.is::<Stalled>() || restarts >= MAX_RESTARTS {
            let _ = events.send(Event::Status(CameraStatus::Failed(e.to_string())));
            return;
        }
        restarts += 1;
        log::warn!("{e}; starting the stream again ({restarts})");
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Frame assembly state, touched only from libusb callbacks — which run on
/// the camera thread inside `handle_events`, so no locking is needed.
struct Assembly {
    cur: Vec<u8>,
    cur_fid: Option<u8>,
    cur_sti: bool,
    cur_err: bool,
    pkt_size: usize,
    in_flight: usize,
    stopping: bool,
    device_gone: bool,
    previews: Sender<Frame>,
    preview_count: u64,
    /// Completed still waiting to be picked up by the session loop.
    still: Option<Vec<u8>>,
}

impl Assembly {
    fn finish_frame(&mut self) {
        if !self.cur.is_empty() {
            let is_jpeg = self.cur.len() > 4 && self.cur[0] == 0xFF && self.cur[1] == 0xD8;
            if self.cur_sti {
                self.still = Some(std::mem::take(&mut self.cur));
            } else if is_jpeg && !self.cur_err {
                let frame = Frame {
                    jpeg: Arc::new(self.cur.clone()),
                    width: PREVIEW_SIZE.0,
                    height: PREVIEW_SIZE.1,
                };
                self.preview_count += 1;
                match self.previews.try_send(frame) {
                    Ok(()) | Err(TrySendError::Full(_)) => {}
                    Err(TrySendError::Disconnected(_)) => self.stopping = true,
                }
            }
        }
        self.cur.clear();
        self.cur_sti = false;
        self.cur_err = false;
    }

    /// One iso packet: UVC payload header + data.
    fn packet(&mut self, p: &[u8]) {
        if p.len() < 2 {
            return;
        }
        let (hl, info) = (p[0] as usize, p[1]);
        if hl < 2 || hl > p.len() {
            return;
        }
        let fid = info & 0x01;
        let eof = info & 0x02 != 0;
        if self.cur_fid.is_some_and(|f| f != fid) {
            self.finish_frame();
        }
        self.cur_fid = Some(fid);
        self.cur_sti |= info & 0x20 != 0;
        self.cur_err |= info & 0x40 != 0;
        let data = &p[hl..];
        if self.cur.len() + data.len() <= FRAME_MAX {
            self.cur.extend_from_slice(data);
        }
        if eof {
            self.finish_frame();
            self.cur_fid = None;
        }
    }
}

extern "system" fn on_iso(xfer: *mut ffi::libusb_transfer) {
    // SAFETY: user_data points at the session's boxed Assembly, which
    // outlives every transfer (transfers are cancelled and drained before
    // the box is dropped); callbacks run on the camera thread only.
    unsafe {
        let st = &mut *((*xfer).user_data as *mut Assembly);
        let status = (*xfer).status;
        if status == ffi::constants::LIBUSB_TRANSFER_CANCELLED {
            st.in_flight -= 1;
            return;
        }
        if status == ffi::constants::LIBUSB_TRANSFER_NO_DEVICE {
            st.device_gone = true;
            st.in_flight -= 1;
            return;
        }
        if status == ffi::constants::LIBUSB_TRANSFER_COMPLETED {
            let descs = ptr::addr_of_mut!((*xfer).iso_packet_desc)
                as *mut ffi::libusb_iso_packet_descriptor;
            for i in 0..(*xfer).num_iso_packets as usize {
                let d = &*descs.add(i);
                if d.status != 0 || d.actual_length < 2 {
                    continue;
                }
                let p = std::slice::from_raw_parts(
                    (*xfer).buffer.add(i * st.pkt_size),
                    d.actual_length as usize,
                );
                st.packet(p);
            }
        }
        if st.stopping || ffi::libusb_submit_transfer(xfer) != 0 {
            st.in_flight -= 1;
        }
    }
}

struct Session {
    ctx: Context,
    h: DeviceHandle<Context>,
    events: Sender<Event>,
    asm: Box<Assembly>,
    transfers: Vec<(*mut ffi::libusb_transfer, Vec<u8>)>,
    still_probe: [u8; 11],
    claimed: bool,
}

impl Session {
    fn open(events: Sender<Event>, previews: Sender<Frame>) -> anyhow::Result<Session> {
        let ctx = Context::new()?;
        let h = match ctx.open_device_with_vid_pid(VID, PID) {
            Some(h) => h,
            None => {
                let present = ctx.devices()?.iter().any(|d| {
                    d.device_descriptor()
                        .is_ok_and(|dd| dd.vendor_id() == VID && dd.product_id() == PID)
                });
                anyhow::bail!(if present {
                    "document camera found but not accessible — install packaging/udev/70-pagelifter-scanmax.rules"
                } else {
                    "no USB document camera connected"
                });
            }
        };
        h.set_auto_detach_kernel_driver(true)?;
        h.claim_interface(IF_VC)
            .and_then(|_| h.claim_interface(IF_VS))
            .map_err(|e| {
                anyhow::anyhow!("cannot claim the camera ({e}) — is another program using it?")
            })?;
        let asm = Box::new(Assembly {
            cur: Vec::with_capacity(4 << 20),
            cur_fid: None,
            cur_sti: false,
            cur_err: false,
            pkt_size: 0,
            in_flight: 0,
            stopping: false,
            device_gone: false,
            previews,
            preview_count: 0,
            still: None,
        });
        Ok(Session {
            ctx,
            h,
            events,
            asm,
            transfers: Vec::new(),
            still_probe: [0; 11],
            claimed: true,
        })
    }

    fn set(&self, iface: u8, entity: u16, sel: u16, data: &[u8]) -> rusb::Result<usize> {
        self.h.write_control(
            0x21,
            SET_CUR,
            sel << 8,
            (entity << 8) | iface as u16,
            data,
            TIMEOUT,
        )
    }

    fn get(&self, iface: u8, entity: u16, sel: u16, buf: &mut [u8]) -> rusb::Result<usize> {
        self.h.read_control(
            0xA1,
            GET_CUR,
            sel << 8,
            (entity << 8) | iface as u16,
            buf,
            TIMEOUT,
        )
    }

    fn alt_packet_size(&self, alt: u8) -> anyhow::Result<usize> {
        let cfg = self.h.device().active_config_descriptor()?;
        for itf in cfg.interfaces().filter(|i| i.number() == IF_VS) {
            for d in itf.descriptors().filter(|d| d.setting_number() == alt) {
                if let Some(ep) = d.endpoint_descriptors().find(|e| e.address() == EP_VIDEO) {
                    let w = ep.max_packet_size() as usize;
                    return Ok((w & 0x7FF) * (1 + ((w >> 11) & 3)));
                }
            }
        }
        anyhow::bail!("alt setting {alt} has no video endpoint")
    }

    fn stream(
        &mut self,
        commands: &Receiver<Command>,
        focus_mode: &mut FocusMode,
    ) -> anyhow::Result<()> {
        // Video probe/commit (UVC 1.0, 26 bytes).
        let mut probe = [0u8; 26];
        probe[0] = 1; // bmHint: frame interval
        probe[2] = 1; // MJPEG
        probe[3] = PREVIEW_FRAME;
        probe[4..8].copy_from_slice(&500_000u32.to_le_bytes()); // 50 ms
        self.set(IF_VS, 0, VS_PROBE, &probe)?;
        self.get(IF_VS, 0, VS_PROBE, &mut probe)?;
        self.set(IF_VS, 0, VS_COMMIT, &probe)?;
        let interval = u32::from_le_bytes(probe[4..8].try_into().unwrap());

        // Still probe/commit.
        let mut still = [0u8; 11];
        still[0] = 1;
        still[1] = STILL_FRAME;
        self.set(IF_VS, 0, VS_STILL_PROBE, &still)?;
        self.get(IF_VS, 0, VS_STILL_PROBE, &mut still)?;
        self.set(IF_VS, 0, VS_STILL_COMMIT, &still)?;
        self.still_probe = still;

        // Isochronous streaming.
        self.asm.pkt_size = self.alt_packet_size(ALT_VIDEO)?;
        self.h.set_alternate_setting(IF_VS, ALT_VIDEO)?;
        self.submit_transfers()?;
        log::info!(
            "streaming 1600x1200, interval {:.1} ms, packet {}",
            interval as f64 / 1e4,
            self.asm.pkt_size
        );

        self.apply_focus(*focus_mode);
        let mut focus = self.read_focus();
        let _ = self.events.send(Event::Focus(focus));

        let mut fps_t = Instant::now();
        let mut fps_n = self.asm.preview_count;
        let mut last_focus_poll = Instant::now();
        let mut still_pending: Option<Instant> = None;
        let mut reported_streaming = false;
        let mut last_frame = (self.asm.preview_count, Instant::now());

        loop {
            self.ctx.handle_events(Some(Duration::from_millis(20)))?;
            if self.asm.device_gone {
                anyhow::bail!("document camera disconnected");
            }
            if self.asm.stopping && self.asm.in_flight == 0 {
                anyhow::bail!("video stream stopped");
            }

            if self.asm.preview_count != last_frame.0 || still_pending.is_some() {
                last_frame = (self.asm.preview_count, Instant::now());
            }
            if stalled(
                self.asm.in_flight,
                last_frame.1.elapsed(),
                still_pending.is_some(),
            ) {
                return Err(Stalled.into());
            }

            // Still arrived?
            if let Some(jpeg) = self.asm.still.take()
                && let Some(t) = still_pending.take()
            {
                let _ = self.events.send(Event::Still(Still {
                    frame: Frame {
                        jpeg: Arc::new(jpeg),
                        width: STILL_SIZE.0,
                        height: STILL_SIZE.1,
                    },
                    latency: t.elapsed(),
                    focus,
                }));
            }
            if still_pending.is_some_and(|t| t.elapsed() > STILL_TIMEOUT) {
                still_pending = None;
                let _ = self.events.send(Event::StillFailed(
                    "no still from the camera within 6 s".into(),
                ));
            }

            // Commands.
            while let Ok(cmd) = commands.try_recv() {
                match cmd {
                    Command::Shutdown => return Ok(()),
                    Command::TriggerStill => {
                        if still_pending.is_some() {
                            let _ = self
                                .events
                                .send(Event::Log("still already in progress".into()));
                            continue;
                        }
                        let p = self.still_probe;
                        self.set(IF_VS, 0, VS_STILL_PROBE, &p)?;
                        self.set(IF_VS, 0, VS_STILL_COMMIT, &p)?;
                        self.set(IF_VS, 0, VS_STILL_TRIGGER, &[1])?;
                        still_pending = Some(Instant::now());
                    }
                    Command::SetFocus(m) => {
                        *focus_mode = m; // kept when the stream is restarted
                        self.apply_focus(m);
                        focus = self.read_focus();
                        let _ = self.events.send(Event::Focus(focus));
                    }
                }
            }

            // Status: fps once a second, focus readback.
            if fps_t.elapsed() >= Duration::from_secs(1) {
                let n = self.asm.preview_count;
                let fps = (n - fps_n) as f32 / fps_t.elapsed().as_secs_f32();
                fps_t = Instant::now();
                fps_n = n;
                if fps > 0.0 || reported_streaming {
                    reported_streaming = true;
                    let _ = self.events.send(Event::Status(CameraStatus::Streaming {
                        focus: crate::FocusCaps::SCANMAX,
                        still: STILL_SIZE,
                        width: PREVIEW_SIZE.0,
                        height: PREVIEW_SIZE.1,
                        fps,
                    }));
                }
            }
            if last_focus_poll.elapsed() >= Duration::from_millis(1000) && still_pending.is_none() {
                last_focus_poll = Instant::now();
                let f = self.read_focus();
                if f != focus {
                    focus = f;
                    let _ = self.events.send(Event::Focus(focus));
                }
            }
        }
    }

    fn apply_focus(&self, m: FocusMode) {
        let r = match m {
            FocusMode::Auto => self.set(IF_VC, CT_ID, CT_FOCUS_AUTO, &[1]).map(|_| ()),
            FocusMode::Manual(v) => {
                // The lens only obeys while streaming; setting the same value
                // twice may be a no-op, so step through v+1 first.
                let v = v.min(1023);
                self.set(IF_VC, CT_ID, CT_FOCUS_AUTO, &[0])
                    .and_then(|_| {
                        self.set(
                            IF_VC,
                            CT_ID,
                            CT_FOCUS_ABS,
                            &(v.saturating_add(1).min(1023)).to_le_bytes(),
                        )
                    })
                    .and_then(|_| self.set(IF_VC, CT_ID, CT_FOCUS_ABS, &v.to_le_bytes()))
                    .map(|_| ())
            }
        };
        if let Err(e) = r {
            let _ = self
                .events
                .send(Event::Log(format!("focus change failed: {e}")));
        }
    }

    fn read_focus(&self) -> FocusReport {
        let mut a = [0u8; 1];
        let mut p = [0u8; 2];
        FocusReport {
            auto: self
                .get(IF_VC, CT_ID, CT_FOCUS_AUTO, &mut a)
                .is_ok_and(|_| a[0] != 0),
            position: self
                .get(IF_VC, CT_ID, CT_FOCUS_ABS, &mut p)
                .ok()
                .map(|_| u16::from_le_bytes(p)),
        }
    }

    fn submit_transfers(&mut self) -> anyhow::Result<()> {
        let pkt = self.asm.pkt_size;
        let user = &mut *self.asm as *mut Assembly as *mut c_void;
        for _ in 0..NXFER {
            let mut buf = vec![0u8; pkt * NPKT];
            // SAFETY: plain libusb transfer setup (what the libusb_fill_iso_transfer
            // inline helper does); buffer and user_data outlive the transfer.
            unsafe {
                let x = ffi::libusb_alloc_transfer(NPKT as i32);
                if x.is_null() {
                    anyhow::bail!("libusb_alloc_transfer failed");
                }
                (*x).dev_handle = self.h.as_raw();
                (*x).endpoint = EP_VIDEO;
                (*x).transfer_type = ffi::constants::LIBUSB_TRANSFER_TYPE_ISOCHRONOUS;
                (*x).timeout = 1000;
                (*x).buffer = buf.as_mut_ptr();
                (*x).length = (pkt * NPKT) as i32;
                (*x).num_iso_packets = NPKT as i32;
                (*x).callback = on_iso;
                (*x).user_data = user;
                let descs = ptr::addr_of_mut!((*x).iso_packet_desc)
                    as *mut ffi::libusb_iso_packet_descriptor;
                for i in 0..NPKT {
                    (*descs.add(i)).length = pkt as u32;
                }
                let r = ffi::libusb_submit_transfer(x);
                if r != 0 {
                    ffi::libusb_free_transfer(x);
                    anyhow::bail!("submit iso transfer failed ({r})");
                }
                self.asm.in_flight += 1;
                self.transfers.push((x, buf));
            }
        }
        Ok(())
    }

    fn close(&mut self) {
        self.asm.stopping = true;
        for (x, _) in &self.transfers {
            // SAFETY: transfers are live until their callback reports cancellation.
            unsafe { ffi::libusb_cancel_transfer(*x) };
        }
        let t = Instant::now();
        while self.asm.in_flight > 0 && t.elapsed() < Duration::from_secs(2) {
            let _ = self.ctx.handle_events(Some(Duration::from_millis(50)));
        }
        if self.asm.in_flight == 0 {
            for (x, _) in self.transfers.drain(..) {
                unsafe { ffi::libusb_free_transfer(x) };
            }
        } else {
            // Never free a transfer libusb may still touch; leak instead.
            log::warn!(
                "{} iso transfers did not drain; leaking them",
                self.asm.in_flight
            );
            std::mem::forget(std::mem::take(&mut self.transfers));
        }
        if self.claimed {
            let _ = self.h.set_alternate_setting(IF_VS, 0);
            let _ = self.h.release_interface(IF_VS);
            let _ = self.h.release_interface(IF_VC);
            self.claimed = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stalled_stream_is_noticed() {
        let ms = Duration::from_millis;
        assert!(!stalled(NXFER, ms(50), false), "running");
        assert!(stalled(0, ms(50), false), "every transfer dropped");
        assert!(stalled(NXFER, ms(3500), false), "transfers, but no frames");
        assert!(!stalled(NXFER, ms(3500), true), "a still pauses the view");
    }
}
