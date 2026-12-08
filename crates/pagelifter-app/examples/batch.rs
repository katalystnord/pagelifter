//! Runs the app's own processing on photos, without the window: for
//! comparing PageLifter with other software on the same shots.
//!
//! cargo run --release -p pagelifter-app --example batch -- OUT_DIR SHOT.jpg...
//!
//! Each shot's pages go to OUT_DIR/<shot name>/. The settings are the app's
//! defaults (two pages, AI finger removal on, text not read), with AI
//! flattening and the active camera calibration when one matches the shot.
//! BATCH_NO_AI=1 leaves AI flattening off (the app's own default), to see
//! the page geometry alone.
use std::path::PathBuf;
use std::time::Instant;

use pagelifter_app::CalibrationStore;
use pagelifter_app::process::{Output, ProcEvent, ProcJob, spawn_worker};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(a.len() >= 2, "usage: batch OUT_DIR SHOT.jpg...");
    let out = PathBuf::from(&a[0]);
    // The app's own calibration and taught holders, so a shot is made as
    // the app makes it.
    let config = pagelifter_app::settings::default_dir();
    let store: CalibrationStore = std::fs::read(config.join("calibrations.json"))
        .or_else(|_| {
            std::fs::read(pagelifter_core::default_root().join("camera-calibrations.json"))
        })
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let cal = store.active().cloned();
    let (jobs, events) = spawn_worker(egui::Context::default());
    for (id, shot) in a[1..].iter().enumerate() {
        let shot = PathBuf::from(shot);
        let (w, h) = image::image_dimensions(&shot)?;
        let name = shot.file_stem().unwrap_or_default().to_string_lossy();
        let dir = out.join(name.as_ref());
        std::fs::create_dir_all(&dir)?;
        let cal = cal
            .as_ref()
            .filter(|k| (k.calibration.width, k.calibration.height) == (w, h));
        let px_per_mm = match cal {
            Some(k) => k.calibration.px_per_mm as f32 * w as f32 / k.calibration.width as f32,
            None => 6.0 * w as f32 / 6528.0,
        };
        let t0 = Instant::now();
        jobs.send(ProcJob {
            id: id as u64,
            stamp: format!("batch#{}#{}", shot.display(), t0.elapsed().as_nanos()),
            jpeg: shot.clone(),
            dir,
            layout: pagelifter_pages::Layout::Auto,
            language: pagelifter_ocr::Language::English,
            read_text: false,
            paint_out: true,
            ai_fingers: true,
            rectify: cal.map(|k| k.calibration.rectify.clone()),
            ai_flatten: std::env::var_os("BATCH_NO_AI").is_none(),
            // BATCH_NO_LEVEL=1: without levelling by the text lines.
            level_lines: std::env::var_os("BATCH_NO_LEVEL").is_none(),
            look: Default::default(),
            px_per_mm,
            output: Output::Separate,
            turns: Vec::new(),
            spine: None,
            outline: None,
            lossless: false,
            holders: pagelifter_app::mat::HolderStore::load(&config).holders(),
        })?;
        loop {
            match events.recv()? {
                ProcEvent::Done { .. } => {
                    println!("{name}: {:.1} s", t0.elapsed().as_secs_f32());
                    break;
                }
                ProcEvent::Failed { msg, .. } => {
                    println!("{name}: failed: {msg}");
                    break;
                }
                _ => {}
            }
        }
    }
    Ok(())
}
