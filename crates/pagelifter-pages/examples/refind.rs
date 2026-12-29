//! `cargo run --release -p pagelifter-pages --example refind -- CAPTURE.jpg WHICH X Y`
//! The outline found again from one corner put by hand (WHICH: 0 top left,
//! 1 top right, 2 bottom right, 3 bottom left; X Y: capture pixels), the
//! other three starting out as a small square in the middle of the picture.
//! `PL_CALIB=calibration.json`: camera calibration.
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let t = std::time::Instant::now();
    let img = image::open(&a[1])?.to_rgb8();
    println!("photo read in {:.2?}", t.elapsed());
    let cal: Option<pagelifter_pages::Calibration> = match std::env::var("PL_CALIB") {
        Ok(f) => Some(serde_json::from_slice(&std::fs::read(f)?)?),
        Err(_) => None,
    };
    let (w, h) = (img.width() as f32, img.height() as f32);
    let mut q = [[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]].map(|p| [p[0] * w, p[1] * h]);
    let i: usize = a[2].parse()?;
    q[i] = [a[3].parse()?, a[4].parse()?];
    let put = std::array::from_fn(|k| k == i);
    let t = std::time::Instant::now();
    let layout = pagelifter_pages::Layout::Spread;
    let r = pagelifter_pages::refind(&img, layout, cal.as_ref().map(|c| &c.rectify), q, put, None);
    println!("{:.2?}: {r:?}", t.elapsed());
    Ok(())
}
