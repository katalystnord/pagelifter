//! The ScanMax scan button: a HID keyboard interface that sends KEY_SPACE
//! (RESEARCH.md, "Scan button"). We grab it exclusively so presses reach
//! PageLifter even in the background and never type spaces elsewhere.

use std::path::PathBuf;

use crossbeam_channel::{Receiver, Sender};
use evdev::{Device, EventSummary, KeyCode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ButtonEvent {
    /// The physical scan button was pressed.
    Pressed,
    /// Listening on the button (exclusively grabbed).
    Ready,
    /// Button not usable; the message says why (shown in the UI).
    Unavailable(String),
}

pub struct ScanButton {
    events: Receiver<ButtonEvent>,
}

impl ScanButton {
    /// Find the scanner's HID keyboard node(s), grab them and listen.
    pub fn spawn() -> ScanButton {
        let (tx, rx) = crossbeam_channel::unbounded();
        std::thread::Builder::new()
            .name("scan-button".into())
            .spawn(move || listen(tx))
            .expect("spawn scan-button thread");
        ScanButton { events: rx }
    }

    pub fn events(&self) -> &Receiver<ButtonEvent> {
        &self.events
    }
}

fn by_id_nodes() -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir("/dev/input/by-id") else {
        return vec![];
    };
    rd.filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            n.contains("Usb_Camera") && n.ends_with("-event-kbd")
        })
        .collect()
}

fn listen(tx: Sender<ButtonEvent>) {
    let nodes = by_id_nodes();
    if nodes.is_empty() {
        let _ = tx.send(ButtonEvent::Unavailable(
            "scan button not found (scanner not connected?)".into(),
        ));
        return;
    }
    let mut devices = Vec::new();
    for path in &nodes {
        match Device::open(path) {
            Ok(mut d) => {
                let has_space = d
                    .supported_keys()
                    .is_some_and(|k| k.contains(KeyCode::KEY_SPACE));
                if !has_space {
                    continue;
                }
                if let Err(e) = d.grab() {
                    let _ = tx.send(ButtonEvent::Unavailable(format!(
                        "cannot grab scan button: {e}"
                    )));
                    return;
                }
                devices.push(d);
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                let _ = tx.send(ButtonEvent::Unavailable(
                    "no access to the scan button — install packaging/udev/70-pagelifter-scanmax.rules".into(),
                ));
                return;
            }
            Err(e) => {
                let _ = tx.send(ButtonEvent::Unavailable(format!("scan button: {e}")));
                return;
            }
        }
    }
    if devices.is_empty() {
        let _ = tx.send(ButtonEvent::Unavailable("scan button not found".into()));
        return;
    }
    let _ = tx.send(ButtonEvent::Ready);
    // One blocking reader per node (normally exactly one).
    let mut handles = Vec::new();
    for mut d in devices {
        let tx = tx.clone();
        handles.push(std::thread::spawn(move || {
            loop {
                match d.fetch_events() {
                    Ok(evs) => {
                        for ev in evs {
                            if let EventSummary::Key(_, KeyCode::KEY_SPACE, 1) = ev.destructure()
                                && tx.send(ButtonEvent::Pressed).is_err()
                            {
                                return;
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(ButtonEvent::Unavailable(format!("scan button lost: {e}")));
                        return;
                    }
                }
            }
        }));
    }
    for h in handles {
        let _ = h.join();
    }
}
