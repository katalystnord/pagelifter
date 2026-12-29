//! `cargo run --release -p pagelifter-ocr --example lines -- PHOTO...`
//! Prints the long text lines found on each photo, one JSON line a photo:
//! {"file": …, "lines": [[[x, y], …], …]} in the photo's pixels.
fn main() -> anyhow::Result<()> {
    let mut r = pagelifter_ocr::Reader::load(&pagelifter_ocr::Reader::default_dir())?;
    for p in std::env::args().skip(1) {
        let img = image::open(&p)?.to_rgb8();
        let t = std::time::Instant::now();
        let lines = r.text_curves(&img)?;
        eprintln!("{p}: {} lines in {:.2?}", lines.len(), t.elapsed());
        println!("{{\"file\": {p:?}, \"lines\": {lines:?}}}");
    }
    Ok(())
}
