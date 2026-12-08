//! `cargo run --release -p pagelifter-pages --example calibrate -- OUT.json SHOT.jpg...`
//! Finds the calibration sheet in each shot and fits the camera's tilt.
use pagelifter_pages::calib::{find_sheet, fit};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let mut shots = Vec::new();
    for f in &a[2..] {
        let t = std::time::Instant::now();
        let img = image::open(f)?.to_rgb8();
        let s = find_sheet(&img, &pagelifter_core::calib::A4)?;
        eprintln!("{f}: {} dots in {:.2?}", s.points.len(), t.elapsed());
        shots.push(s);
    }
    let t = std::time::Instant::now();
    let c = fit(&shots)?;
    eprintln!(
        "fit {:.2?}: {:.3} px/mm ({:.1} ppi), rms {:.2} px ({:.2} mm), max {:.2} px, scale change \
         {:+.2} % across, {:+.2} % down, {} points",
        t.elapsed(),
        c.px_per_mm,
        c.rectify.ppi,
        c.rms_px,
        c.rms_px / c.px_per_mm,
        c.max_px,
        c.scale_change_x,
        c.scale_change_y,
        c.points
    );
    std::fs::write(&a[1], serde_json::to_vec_pretty(&c)?)?;
    Ok(())
}
