//! `cargo run --release -p pagelifter-pages --example edges -- OUT_DIR PX_PER_MM PAGE.jpg...`
//! Clean edges on finished pages, saved side by side (before | after).
fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let dir = std::path::PathBuf::from(args.next().expect("OUT_DIR"));
    let ppmm: f32 = args.next().expect("PX_PER_MM").parse()?;
    for (k, p) in args.enumerate() {
        let img = image::open(&p)?.to_rgb8();
        let t = std::time::Instant::now();
        let (out, n) = pagelifter_pages::look::clean_edges(&img, ppmm);
        println!("{p}: {n} lines cleaned ({:.0?})", t.elapsed());
        if std::env::var("EDGES_FULL").is_ok() {
            out.save(dir.join(format!("full-{k}.png")))?;
        }
        let mut both = image::RgbImage::new(img.width() * 2 + 20, img.height());
        image::imageops::replace(&mut both, &img, 0, 0);
        image::imageops::replace(&mut both, &out, img.width() as i64 + 20, 0);
        let small = image::imageops::resize(
            &both,
            both.width() / 4,
            both.height() / 4,
            image::imageops::FilterType::Triangle,
        );
        small.save(dir.join(format!("edges-{k}.jpg")))?;
    }
    Ok(())
}
