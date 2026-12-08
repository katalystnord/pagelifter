//! `cargo run --release -p pagelifter-pages --example check -- PAGE.jpg...`
//! Glare share and blank verdict of finished pages.
fn main() -> anyhow::Result<()> {
    for p in std::env::args().skip(1) {
        let img = image::open(&p)?.to_rgb8();
        let t = std::time::Instant::now();
        let g = pagelifter_pages::check::glare(&img);
        let b = pagelifter_pages::check::blank(&img);
        println!("{p}: glare {g:.3} blank {b} ({:.0?})", t.elapsed());
        if let Ok(dir) = std::env::var("CHECK_OUT") {
            let (w, h, m) = pagelifter_pages::check::glare_bands(&img);
            let mut o = image::imageops::resize(
                &img,
                w as u32,
                h as u32,
                image::imageops::FilterType::Triangle,
            );
            for (i, px) in o.pixels_mut().enumerate() {
                if m[i] == 1 {
                    px[0] = 255;
                }
            }
            let name = p.replace('/', "_");
            o.save(
                std::path::Path::new(&dir)
                    .join(format!("{}.jpg", &name[name.len().saturating_sub(40)..])),
            )?;
        }
    }
    Ok(())
}
