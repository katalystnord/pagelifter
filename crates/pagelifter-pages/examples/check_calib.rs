//! Checks every saved calibration against one shot of the sheet.
//!     cargo run --release -p pagelifter-pages --example check_calib -- calibrations.json SHOT.jpg
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let store: serde_json::Value = serde_json::from_slice(&std::fs::read(&a[0])?)?;
    let img = image::open(&a[1])?.to_rgb8();
    let shot = pagelifter_pages::calib::find_sheet(&img, &pagelifter_core::calib::A4)?;
    println!("{} dots", shot.points.len());
    for k in store["list"].as_array().unwrap() {
        let c: pagelifter_pages::Calibration = serde_json::from_value(k["calibration"].clone())?;
        let r = pagelifter_pages::calib::check(&c, &shot)?;
        println!(
            "{:>16}: size {:+.1} %, rms {:.2} mm, max {:.2} mm, matches {}",
            k["name"].as_str().unwrap_or("?"),
            r.scale_error,
            r.rms_mm,
            r.max_mm,
            r.matches()
        );
    }
    Ok(())
}
