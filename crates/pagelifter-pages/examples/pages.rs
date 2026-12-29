//! `cargo run --release -p pagelifter-pages --example pages -- CAPTURE.jpg OUTDIR [single|two]`
//! (default: automatic, one or two pages by the paper found)
//! Writes the flattened pages and an overlay of what was found.
//! `PL_CALIB=calibration.json`: camera calibration. `PL_FINGERS=mask.png`:
//! the fingers already known (and removed from CAPTURE), as from
//! pagelifter-ai's finger removal; nothing is painted out then.
//! `PL_HOLDERS=holders.json`: the taught holders, as the app keeps them.
//! `PL_TEXT=lines.jsonl`: the text lines, from pagelifter-ocr's `lines`.
//! `PL_BOOK=mask.png`: where the book is, used when in doubt, as from
//! pagelifter-ai's example `find_book`.
use pagelifter_pages::{Layout, detect_full, flatten};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let img = image::open(&a[1])?.to_rgb8();
    let out = std::path::Path::new(&a[2]);
    std::fs::create_dir_all(out)?;
    let layout = match a.get(3).map(String::as_str) {
        Some("single") => Layout::Single,
        Some("two") => Layout::Spread,
        Some("facing") => Layout::Facing,
        _ => Layout::Auto,
    };
    let t = std::time::Instant::now();
    // Optional camera calibration: PL_CALIB=calibration.json
    let cal: Option<pagelifter_pages::Calibration> = std::env::var("PL_CALIB")
        .ok()
        .map(|f| serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap());
    let fingers = match std::env::var("PL_FINGERS") {
        Ok(f) => Some(image::open(f)?.to_luma8()),
        Err(_) => None,
    };
    let rect = cal.as_ref().map(|c| &c.rectify);
    let holders: Vec<pagelifter_pages::Holder> = match std::env::var("PL_HOLDERS") {
        Ok(f) => {
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(f)?)?;
            let list = v["list"].as_array().cloned().unwrap_or_default();
            list.iter()
                .map(|h| serde_json::from_value(h["holder"].clone()))
                .collect::<Result<_, _>>()?
        }
        Err(_) => Vec::new(),
    };
    // The photo's line in the output of pagelifter-ocr's example `lines`.
    let text: Vec<Vec<[f32; 2]>> = match std::env::var("PL_TEXT") {
        Ok(f) => std::fs::read_to_string(f)?
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find(|v| v["file"].as_str().is_some_and(|f| f.ends_with(&a[1])))
            .map(|v| serde_json::from_value(v["lines"].clone()))
            .transpose()?
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    let mut locate = || Some(image::open(std::env::var("PL_BOOK").ok()?).ok()?.to_luma8());
    let s = detect_full(
        &img,
        layout,
        rect,
        &holders,
        None,
        None,
        fingers.as_ref(),
        &text,
        Some(&mut locate),
    )?;
    eprintln!("{} text lines, outside {:.2}", text.len(), s.text_outside);
    eprintln!(
        "detect {:.2?}: angle {:.2}°, {} pages",
        t.elapsed(),
        s.angle_deg,
        s.pages.len()
    );
    let mut ov = image::imageops::resize(
        &img,
        img.width() / 4,
        img.height() / 4,
        image::imageops::FilterType::Triangle,
    );
    for (i, p) in s.pages.iter().enumerate() {
        let t = std::time::Instant::now();
        let paint: &[pagelifter_pages::Support] = if fingers.is_some() { &[] } else { &s.supports };
        let f = flatten(&img, p, paint, s.rectify.as_ref());
        let mut st: Vec<f32> = p.arc.windows(2).map(|w| w[1] - w[0]).collect();
        st.sort_by(f32::total_cmp);
        let q = |f: f32| st[((st.len() - 1) as f32 * f) as usize] / st[st.len() / 2];
        eprintln!(
            "  stretch vs median: 1st pct {:.3}, 99th pct {:.3}, max {:.3}",
            q(0.01),
            q(0.99),
            q(1.0)
        );
        eprintln!(
            "page {}: {}×{} px, max lift {:.0} px, {:.2?}",
            i + 1,
            p.width,
            p.height,
            p.max_lift,
            t.elapsed()
        );
        f.save(out.join(format!("page{}.jpg", i + 1)))?;
        for (k, (t, b)) in p.top.iter().zip(&p.bottom).enumerate() {
            for q in [t, b] {
                let q = s.to_raw(*q);
                let (x, y) = ((q[0] / 4.0) as i64, (q[1] / 4.0) as i64);
                for d in -1..=1 {
                    if let Some(px) =
                        ov.get_pixel_mut_checked((x + d).max(0) as u32, y.max(0) as u32)
                    {
                        *px = image::Rgb([255, 0, 0]);
                    }
                }
            }
            if k % 40 == 0 {
                for v in 0..=100 {
                    let f = v as f32 / 100.0;
                    let q = s.to_raw([t[0] + (b[0] - t[0]) * f, t[1] + (b[1] - t[1]) * f]);
                    let (x, y) = (q[0] / 4.0, q[1] / 4.0);
                    if let Some(px) = ov.get_pixel_mut_checked(x as u32, y as u32) {
                        *px = image::Rgb([0, 200, 255]);
                    }
                }
            }
        }
    }
    if let Some([t, b]) = s.spine {
        for v in 0..=200 {
            let f = v as f32 / 200.0;
            let q = s.to_raw([t[0] + (b[0] - t[0]) * f, t[1] + (b[1] - t[1]) * f]);
            let (x, y) = (q[0] / 4.0, q[1] / 4.0);
            for d in -1..=1 {
                if let Some(px) = ov.get_pixel_mut_checked((x as i64 + d).max(0) as u32, y as u32) {
                    *px = image::Rgb([0, 255, 0]);
                }
            }
        }
    }
    for (i, sp) in s.supports.iter().enumerate() {
        eprintln!(
            "support {}: {} outline pts, {:.0} px² on the page, fill {:?}",
            i + 1,
            sp.outline.len(),
            sp.on_page_area,
            sp.fill
        );
        for (a, b) in sp.outline.iter().zip(sp.outline.iter().cycle().skip(1)) {
            for v in 0..=10 {
                let f = v as f32 / 10.0;
                let q = s.to_raw([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]);
                let (x, y) = (q[0] / 4.0, q[1] / 4.0);
                if let Some(px) = ov.get_pixel_mut_checked(x as u32, y as u32) {
                    *px = image::Rgb([255, 0, 255]);
                }
            }
        }
    }
    ov.save(out.join("overlay.jpg"))?;
    Ok(())
}
