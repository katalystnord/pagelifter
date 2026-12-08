//! `cargo run -p pagelifter-export --example grid_sheet -- OUT.pdf`
fn main() -> anyhow::Result<()> {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "page-shape-sheet.pdf".into());
    std::fs::write(
        &out,
        pagelifter_export::grid_sheet(&pagelifter_core::calib::GRID_A4),
    )?;
    println!("{out}");
    Ok(())
}
