//! `cargo run -p pagelifter-export --example calib_sheet -- OUT.pdf`
fn main() -> anyhow::Result<()> {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "calibration-sheet.pdf".into());
    std::fs::write(
        &out,
        pagelifter_export::calibration_sheet(&pagelifter_core::calib::A4),
    )?;
    println!("{out}");
    Ok(())
}
