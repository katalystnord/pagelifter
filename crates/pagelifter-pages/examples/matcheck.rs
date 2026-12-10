//! Has the camera moved? Compares frames with an empty mat, as the app's
//! Mat card does.
//!
//! cargo run --release -p pagelifter-pages --example matcheck -- MAT.png [FRAME...]
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(!a.is_empty(), "usage: matcheck MAT.png [FRAME...]");
    let mat = image::open(&a[0])?.to_rgb8();
    println!(
        "{}: fixed detail to go by: {}",
        a[0],
        pagelifter_pages::moved::has_fixed_detail(&mat)
    );
    for f in &a[1..] {
        let now = image::open(f)?.to_rgb8();
        let t = std::time::Instant::now();
        let r = pagelifter_pages::moved::compare(&mat, &now);
        println!("{f}: {r:?} ({:.2} s)", t.elapsed().as_secs_f32());
    }
    Ok(())
}
