//! `cargo run --release -p pagelifter-export --example pdf -- OUT.pdf PPI IMAGE.jpg...`
//! OCRs each JPEG and writes one searchable PDF.
use pagelifter_export::{Page, searchable_pdf};
use pagelifter_ocr::Reader;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let ppi: f32 = a[2].parse()?;
    let mut r = Reader::load(&Reader::default_dir())?;
    let mut data = Vec::new();
    for p in &a[3..] {
        let jpeg = std::fs::read(p)?;
        let text = r.read(&image::load_from_memory(&jpeg)?.to_rgb8())?;
        data.push((jpeg, text));
    }
    let pages: Vec<Page> = data
        .iter()
        .map(|(j, t)| Page {
            jpeg: j,
            ppi,
            text: Some(t),
        })
        .collect();
    std::fs::write(&a[1], searchable_pdf("PageLifter test", &pages)?)?;
    Ok(())
}
