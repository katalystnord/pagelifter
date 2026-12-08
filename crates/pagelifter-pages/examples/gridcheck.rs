//! Reads the page-shape sheet on a flattened page and prints bend, lean
//! and squeeze per centimetre line.
//!
//! `cargo run --release -p pagelifter-pages --example gridcheck -- PAGE.png [PPI]`
fn main() -> anyhow::Result<()> {
    let mut a = std::env::args().skip(1);
    let path = a.next().expect("PAGE image");
    let ppi: Option<f64> = a.next().map(|v| v.parse()).transpose()?;
    let img = image::open(&path)?.to_rgb8();
    let Some(r) = pagelifter_pages::read_grid(&img, ppi) else {
        println!("{path}: no grid found");
        return Ok(());
    };
    println!(
        "{path}: {:.2} px/mm{}; {} upright, {} level lines",
        r.px_per_mm,
        if ppi.is_some() {
            " (from ppi)"
        } else {
            " (from the grid)"
        },
        r.upright.lines.len(),
        r.level.lines.len()
    );
    for (name, f) in [("upright", &r.upright), ("level", &r.level)] {
        let (mut lean, mut bend) = (0.0f64, 0.0f64);
        for l in &f.lines {
            lean = lean.max(l.lean.abs());
            bend = bend.max(l.bend);
        }
        println!(
            "  {name}: worst lean {lean:.2} deg, worst bend {bend:.2} mm, median gap {:.2} mm",
            f.period / r.px_per_mm
        );
        println!(
            "    per line (at px: lean deg / bend mm): {}",
            f.lines
                .iter()
                .map(|l| format!("{:.0}: {:+.2}/{:.2} ink {:.0}", l.at, l.lean, l.bend, l.ink))
                .collect::<Vec<_>>()
                .join("  ")
        );
        println!(
            "    gaps mm: {}",
            f.gaps
                .iter()
                .map(|g| format!("{g:.2}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    Ok(())
}
