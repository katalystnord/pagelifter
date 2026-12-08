//! Lists the cameras; with an index, takes one still from that camera.
//!
//! `cargo run -p pagelifter-capture --example cameras -- [INDEX OUT.jpg]`
use std::time::Duration;

use pagelifter_capture::{Camera, CameraStatus, Command, Event, FocusMode, sources};

fn main() -> anyhow::Result<()> {
    let list = sources();
    for (i, s) in list.iter().enumerate() {
        println!("{i}: {} ({}) [{}]", s.name(), s.size(), s.key());
    }
    let mut a = std::env::args().skip(1);
    let Some(i) = a.next() else { return Ok(()) };
    let out = a.next().unwrap_or_else(|| "still.jpg".into());
    let src = &list[i.parse::<usize>()?];
    let cam = Camera::open(src, FocusMode::Auto);
    let mut asked = false;
    loop {
        match cam.events().recv_timeout(Duration::from_secs(10))? {
            Event::Status(CameraStatus::Streaming {
                width,
                height,
                fps,
                focus,
                still,
            }) => {
                println!(
                    "streaming {width}×{height} at {fps:.1} fps, shots {}×{}, focus {focus:?}",
                    still.0, still.1
                );
                if !asked && fps > 0.0 {
                    cam.send(Command::TriggerStill);
                    asked = true;
                }
            }
            Event::Status(CameraStatus::Failed(e)) => anyhow::bail!(e),
            Event::Still(s) => {
                std::fs::write(&out, s.frame.jpeg.as_slice())?;
                println!(
                    "{out}: {}×{} in {} ms, focus {:?}",
                    s.frame.width,
                    s.frame.height,
                    s.latency.as_millis(),
                    s.focus
                );
                return Ok(());
            }
            Event::StillFailed(e) => anyhow::bail!(e),
            Event::Log(l) => println!("log: {l}"),
            _ => {}
        }
        while cam.previews().try_recv().is_ok() {}
    }
}
