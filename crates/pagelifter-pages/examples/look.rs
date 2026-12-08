//! `cargo run --release -p pagelifter-pages --example look -- PAGE.jpg OUT_PREFIX`
//! Writes the page whiter, grey+whiter and black and white.
use pagelifter_pages::look::{Colours, Look, apply};
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let img = image::open(&a[1])?.to_rgb8();
    for (name, look) in [
        (
            "whiter",
            Look {
                whiter: true,
                colours: Colours::Colour,
                ..Default::default()
            },
        ),
        (
            "bw",
            Look {
                whiter: false,
                colours: Colours::BlackWhite,
                ..Default::default()
            },
        ),
    ] {
        let t = std::time::Instant::now();
        let out = apply(&img, look, 10.4);
        eprintln!("{name}: {:.0?}", t.elapsed());
        out.save(format!("{}-{name}.png", a[2]))?;
    }
    Ok(())
}
