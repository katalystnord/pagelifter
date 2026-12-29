//! `cargo run --release -p pagelifter-ai --example find_book -- OUTDIR CAPTURE.jpg...`
//! Where the model sees the book on each capture: OUTDIR/CAPTURE.png, white
//! on a quarter-size mask.
use pagelifter_ai::fingers::Fingers;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let mut f = Fingers::load(&Fingers::default_dir())?;
    for p in a[2..].iter().map(std::path::Path::new) {
        let img = image::open(p)?.to_rgb8();
        let t = std::time::Instant::now();
        let m = f.find_book(&img)?;
        println!("{}: {:.2?}, {}", p.display(), t.elapsed(), m.is_some());
        if let (Some(m), Some(name)) = (m, p.file_stem()) {
            let to = std::path::Path::new(&a[1]).join(name).with_extension("png");
            m.save(to)?;
        }
    }
    Ok(())
}
