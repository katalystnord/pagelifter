//! Writes the synthetic camera's spread (two pages with text lines on a dark
//! mat) as a JPEG: a test photo for the release smoke test, no scan needed.
//!
//! cargo run --release -p pagelifter-capture --example synthetic -- OUT.jpg
fn main() -> anyhow::Result<()> {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "synthetic.jpg".into());
    pagelifter_capture::synthetic_spread(3264, 2448).save(&out)?;
    println!("{out}");
    Ok(())
}
