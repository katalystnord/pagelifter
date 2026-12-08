//! Same size for every page, on pages made by the `batch` example: reads
//! each OUT_DIR/<shot>/result.json, works out the book's page size from all
//! of them as the app does, and writes every page set into it as
//! <shot>/book-pN.jpg.
//!
//! cargo run --release -p pagelifter-app --example book -- OUT_DIR/shot1 OUT_DIR/shot2...
use std::path::PathBuf;

use pagelifter_app::book_size::{Made, Side, book};
use pagelifter_app::process::framed;

fn main() -> anyhow::Result<()> {
    let dirs: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    anyhow::ensure!(!dirs.is_empty(), "usage: book SHOT_DIR...");
    let mut made = Vec::new();
    let mut files = Vec::new();
    for d in &dirs {
        let r: serde_json::Value = serde_json::from_slice(&std::fs::read(d.join("result.json"))?)?;
        let pages = &r["pages"];
        let ppi = pages["geometry"]["rectify"]["ppi"]
            .as_f64()
            .unwrap_or(265.0) as f32;
        let list = pages["pages"].as_array().cloned().unwrap_or_default();
        let n = list.len();
        for (i, p) in list.iter().enumerate() {
            let side = match (n, i) {
                (2, 0) => Side::Left,
                (2, _) => Side::Right,
                _ => Side::Single,
            };
            made.push(Made {
                px: [
                    p["width"].as_u64().unwrap_or(1) as u32,
                    p["height"].as_u64().unwrap_or(1) as u32,
                ],
                ppi,
                side,
            });
            files.push((
                d.join(p["file"].as_str().unwrap_or("")),
                d.join(format!("book-p{}.jpg", i + 1)),
            ));
        }
    }
    let b = book(&made);
    println!("book page {:?} mm, {} outliers", b.size_mm, b.outliers);
    for ((src, dst), f) in files.iter().zip(&b.frames) {
        let img = image::open(src)?;
        let out = match f {
            Some(f) => framed(&img, *f),
            None => img,
        };
        out.to_rgb8().save(dst)?;
        println!(
            "{} → {}×{}{}",
            dst.display(),
            out.width(),
            out.height(),
            f.map_or(" (as made)".to_string(), |f| format!(
                " scale {:.4} at {:.0}",
                f.scale, f.at[0]
            ))
        );
    }
    Ok(())
}
