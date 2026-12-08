//! Prints how many striped finger cots are found on each photo.
//!
//! cargo run --release -p pagelifter-ai --example cots -- SHOT.jpg...
fn main() -> anyhow::Result<()> {
    for p in std::env::args().skip(1) {
        let img = image::open(&p)?.to_rgb8();
        let cots = pagelifter_ai::fingers::find_cots(&img);
        let at: Vec<String> = cots
            .iter()
            .map(|c| format!("({:.0},{:.0}) {:.2}", c.point[0], c.point[1], c.score))
            .collect();
        println!("{p}: {} {}", cots.len(), at.join(" "));
    }
    Ok(())
}
