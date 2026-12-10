//! Same size for every page, on pages made by the `batch` example: reads
//! each OUT_DIR/<shot>/result.json, works out the book's page size from all
//! of them as the app does, and writes every page set into it as
//! <shot>/book-pN.jpg.
//!
//! Pages whose text was read (batch with BATCH_TEXT) are lined up by it, as
//! the app's Line up the text; BOOK_NO_TEXT=1 places them by their outer
//! edge only. Prints how far the print wanders from page to page.
//!
//! cargo run --release -p pagelifter-app --example book -- OUT_DIR/shot1 OUT_DIR/shot2...
use std::path::PathBuf;

use pagelifter_app::book_size::{Book, Made, Side, book};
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
            let px = [
                p["width"].as_u64().unwrap_or(1) as u32,
                p["height"].as_u64().unwrap_or(1) as u32,
            ];
            let mm = [px[0] as f32 / ppi * 25.4, px[1] as f32 / ppi * 25.4];
            let text = serde_json::from_value::<pagelifter_ocr::PageText>(r["texts"][i].clone())
                .ok()
                .and_then(|t| pagelifter_app::margins::text_block(&t, mm))
                .map(|b| b.map(|v| v * ppi / 25.4));
            made.push(Made {
                px,
                ppi,
                side,
                text,
            });
            files.push((
                d.join(p["file"].as_str().unwrap_or("")),
                d.join(format!("book-p{}.jpg", i + 1)),
            ));
        }
    }
    let by_edge: Vec<Made> = made.iter().map(|m| Made { text: None, ..*m }).collect();
    let edge = book(&by_edge);
    let b = if std::env::var_os("BOOK_NO_TEXT").is_some() {
        edge.clone()
    } else {
        book(&made)
    };
    println!(
        "book page {:?} mm, {} outliers, {} of {} pages with text lined up",
        b.size_mm,
        b.outliers,
        b.lined_up,
        made.iter().filter(|m| m.text.is_some()).count()
    );
    println!("print in the book's page (mm): outer side and top, by edge → by text");
    wander(&made, &edge, &b);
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

/// Each page's print position in the book's page (outer margin, top
/// margin, mm), placed by edge and as placed, and their spread.
fn wander(made: &[Made], edge: &Book, b: &Book) {
    let at = |m: &Made, f: &pagelifter_app::book_size::Frame| {
        let t = m.text?;
        let k = 25.4 / m.ppi;
        let w = f.size[0] as f32 * k;
        let x0 = (f.at[0] + t[0] * f.scale) * k;
        let x1 = (f.at[0] + t[2] * f.scale) * k;
        let outer = if m.side == Side::Right { w - x1 } else { x0 };
        Some([outer, (f.at[1] + t[1] * f.scale) * k])
    };
    let (mut e, mut n) = (Vec::new(), Vec::new());
    for (i, m) in made.iter().enumerate() {
        let (Some(fe), Some(fb)) = (edge.frames[i], b.frames[i]) else {
            continue;
        };
        if let (Some(a), Some(c)) = (at(m, &fe), at(m, &fb)) {
            println!(
                "  page {:2} {:?}: {:5.1} {:5.1} → {:5.1} {:5.1}",
                i + 1,
                m.side,
                a[0],
                a[1],
                c[0],
                c[1]
            );
            e.push(a);
            n.push(c);
        }
    }
    let spread = |v: &[[f32; 2]], k: usize| {
        let mut s: Vec<f32> = v.iter().map(|a| a[k]).collect();
        s.sort_by(f32::total_cmp);
        let mid = s.get(s.len() / 2).copied().unwrap_or(0.0);
        let mad = {
            let mut d: Vec<f32> = s.iter().map(|x| (x - mid).abs()).collect();
            d.sort_by(f32::total_cmp);
            d.get(d.len() / 2).copied().unwrap_or(0.0)
        };
        (
            s.last().copied().unwrap_or(0.0) - s.first().copied().unwrap_or(0.0),
            mad,
        )
    };
    for (name, k) in [("outer margin", 0), ("top margin", 1)] {
        let (r0, m0) = spread(&e, k);
        let (r1, m1) = spread(&n, k);
        println!("{name}: range {r0:.1} → {r1:.1} mm, median deviation {m0:.2} → {m1:.2} mm");
    }
}
