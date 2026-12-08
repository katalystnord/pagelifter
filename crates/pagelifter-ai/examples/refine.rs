//! AI-flattens one page image: `refine IN.jpg OUT.jpg` (prints the time of
//! a first and a second run).
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let img = image::open(&a[1])?.to_rgb8();
    let mut d = pagelifter_ai::Dewarp::load(&pagelifter_ai::Dewarp::default_dir())?;
    let mut out = None;
    for run in ["first", "second"] {
        let t = std::time::Instant::now();
        out = Some(d.refine(&img)?);
        eprintln!("{run}: {} ms", t.elapsed().as_millis());
    }
    out.unwrap().save(&a[2])?;
    Ok(())
}
