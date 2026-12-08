//! `cargo run --release -p pagelifter-ocr --example read -- IMAGE [out.json]`
use pagelifter_ocr::Reader;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let img = image::open(&args[1])?.to_rgb8();
    let t = std::time::Instant::now();
    let mut r = Reader::load(&Reader::default_dir())?;
    if std::env::var_os("PL_ENGLISH").is_some() {
        r.set_language(pagelifter_ocr::Language::English)?;
    }
    if std::env::var_os("PL_ANY").is_some() {
        r.set_language(pagelifter_ocr::Language::Any)?;
    }
    eprintln!("load {:.2?}", t.elapsed());
    let t = std::time::Instant::now();
    let page = r.read(&img)?;
    eprintln!(
        "read {}x{} in {:.2?}: {} lines",
        img.width(),
        img.height(),
        t.elapsed(),
        page.lines.len()
    );
    println!("{}", page.text());
    if let Some(out) = args.get(2) {
        std::fs::write(out, serde_json::to_string_pretty(&page)?)?;
    }
    Ok(())
}
