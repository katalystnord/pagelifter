//! Hardware check: stream the ScanMax preview with AF, take one still, save it.
//!     cargo run -p pagelifter-capture --example still -- [out.jpg] [wait_secs] [focus|auto]
use std::time::{Duration, Instant};

use pagelifter_capture::{Camera, CameraStatus, Command, Event, FocusMode};

fn main() -> anyhow::Result<()> {
    env_logger_init();
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "still.jpg".into());
    let wait: f64 = args.next().map(|s| s.parse().unwrap()).unwrap_or(6.0);
    let focus = match args.next().as_deref() {
        None | Some("auto") => FocusMode::Auto,
        Some(v) => FocusMode::Manual(v.parse()?),
    };
    let cam = Camera::open_scanmax(focus);
    let start = Instant::now();
    let mut previews = 0u32;
    let mut triggered = false;
    loop {
        while cam.previews().try_recv().is_ok() {
            previews += 1;
        }
        match cam.events().recv_timeout(Duration::from_millis(50)) {
            Ok(Event::Status(s)) => {
                println!("[{:5.2}] status {s:?}", start.elapsed().as_secs_f64());
                if let CameraStatus::Failed(_) = s {
                    anyhow::bail!("camera failed");
                }
            }
            Ok(Event::Focus(f)) => println!("[{:5.2}] focus {f:?}", start.elapsed().as_secs_f64()),
            Ok(Event::Log(m)) => println!("[{:5.2}] {m}", start.elapsed().as_secs_f64()),
            Ok(Event::StillFailed(m)) => anyhow::bail!("still failed: {m}"),
            Ok(Event::Still(s)) => {
                std::fs::write(&out, s.frame.jpeg.as_slice())?;
                println!(
                    "[{:5.2}] still {}x{} {} bytes, latency {:.3} s, focus {:?}; {previews} previews -> {out}",
                    start.elapsed().as_secs_f64(),
                    s.frame.width,
                    s.frame.height,
                    s.frame.jpeg.len(),
                    s.latency.as_secs_f64(),
                    s.focus
                );
                return Ok(());
            }
            Err(_) => {}
        }
        if !triggered && start.elapsed().as_secs_f64() > wait {
            triggered = true;
            cam.send(Command::TriggerStill);
        }
    }
}

fn env_logger_init() {}
