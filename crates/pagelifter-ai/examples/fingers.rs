//! `cargo run --release -p pagelifter-ai --example fingers -- CAPTURE.jpg OUTDIR`
//! Removes the striped cots and the hands wearing them: writes
//! OUTDIR/NAME.jpg (painted out) and OUTDIR/NAME.png (the mask, ¼ size).
use pagelifter_ai::fingers::Fingers;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let out = std::path::Path::new(&a[2]);
    std::fs::create_dir_all(out)?;
    let t = std::time::Instant::now();
    let mut f = Fingers::load(&Fingers::default_dir())?;
    eprintln!("load {:.2?}", t.elapsed());
    for p in &a[1..2] {
        let img = image::open(p)?.to_rgb8();
        let name = std::path::Path::new(p)
            .file_stem()
            .unwrap()
            .to_string_lossy();
        let t = std::time::Instant::now();
        let cots = pagelifter_ai::fingers::find_cots(&img);
        let tc = t.elapsed();
        match f.remove(&img)? {
            Some(r) => {
                r.image.save(out.join(format!("{name}.jpg")))?;
                r.mask.save(out.join(format!("{name}.png")))?;
                eprintln!(
                    "{name}: {} cots (find {tc:.2?}), all {:.2?}",
                    cots.len(),
                    t.elapsed()
                );
            }
            None => eprintln!("{name}: no cots ({:.2?})", t.elapsed()),
        }
    }
    Ok(())
}
