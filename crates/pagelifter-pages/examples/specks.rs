//! `cargo run --release -p pagelifter-pages --example specks -- PX_PER_MM OUT_DIR PAGE.jpg...`
//! How many specks speck removal takes from each page; writes each page
//! with what it took ringed in red.
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let px: f32 = a[1].parse()?;
    for p in &a[3..] {
        let img = image::open(p)?.to_rgb8();
        let (out, n) = pagelifter_pages::look::despeckle(&img, px);
        println!("{p}: {n} specks");
        let mut marked = img.clone();
        for (x, y, q) in out.enumerate_pixels() {
            if q != img.get_pixel(x, y) {
                for (dx, dy) in [(-6i32, 0i32), (6, 0), (0, -6), (0, 6)] {
                    let (mx, my) = (x as i32 + dx, y as i32 + dy);
                    if mx >= 0 && my >= 0 && (mx as u32) < img.width() && (my as u32) < img.height()
                    {
                        marked.put_pixel(mx as u32, my as u32, image::Rgb([255, 0, 0]));
                    }
                }
            }
        }
        let name = p.replace('/', "_");
        marked.save(
            std::path::Path::new(&a[2])
                .join(format!("{}.png", &name[name.len().saturating_sub(30)..])),
        )?;
    }
    Ok(())
}
