//! Measures what flattening left in a page's shape, from its text:
//! `cargo run --release --example shape -- page.jpg [spine=left|right] …`
//!
//! - squeeze: the width per letter of words across the page (5 bands from
//!   the spine side out), each word against its line's median, in %.
//!   A page flattened right has 100 everywhere; letters squeezed near the
//!   spine read under 100 there.
//! - lean: the slope of each text column's left edge (where lines start),
//!   in degrees; upright text has 0.

use pagelifter_ocr::Reader;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut r = Reader::load(&Reader::default_dir())?;
    for a in &args {
        // p1 = left page (spine on its right), p2 = right page.
        let spine_left = a.ends_with("p2.jpg") || a.ends_with("p2.png");
        let img = image::open(a)?.to_rgb8();
        let w = img.width() as f32;
        let t = r.read(&img)?;
        let mut bands = [(0.0f64, 0usize); 5];
        let mut starts: Vec<(f32, f32)> = Vec::new();
        for l in &t.lines {
            let per: Vec<(f32, f32)> = l
                .words
                .iter()
                .filter(|wd| wd.confidence > 0.9 && wd.text.chars().count() >= 4)
                .map(|wd| {
                    let q = wd.quad.0;
                    let cx = q.iter().map(|p| p[0]).sum::<f32>() / 4.0;
                    let width = ((q[1][0] - q[0][0]).powi(2) + (q[1][1] - q[0][1]).powi(2)).sqrt();
                    (cx, width / wd.text.chars().count() as f32)
                })
                .collect();
            if per.len() >= 3 {
                let mut m: Vec<f32> = per.iter().map(|p| p.1).collect();
                m.sort_by(f32::total_cmp);
                let med = m[m.len() / 2];
                for (cx, pw) in per {
                    let f = if spine_left { cx / w } else { 1.0 - cx / w };
                    let b = ((f * 5.0) as usize).min(4);
                    bands[b].0 += (pw / med) as f64;
                    bands[b].1 += 1;
                }
            }
            let q = l.quad.0;
            starts.push((q[0][0], (q[0][1] + q[3][1]) / 2.0));
        }
        // Column left edges: line starts within 6 px of a common x.
        let mut leans = Vec::new();
        let mut xs: Vec<f32> = starts.iter().map(|s| s.0).collect();
        xs.sort_by(f32::total_cmp);
        let mut used = vec![false; starts.len()];
        for &x in &xs {
            let near: Vec<usize> = (0..starts.len())
                .filter(|&i| !used[i] && (starts[i].0 - x).abs() < 8.0)
                .collect();
            if near.len() < 8 {
                continue;
            }
            let pts: Vec<(f32, f32)> = near.iter().map(|&i| starts[i]).collect();
            let n = pts.len() as f32;
            let (my, mx) = (
                pts.iter().map(|p| p.1).sum::<f32>() / n,
                pts.iter().map(|p| p.0).sum::<f32>() / n,
            );
            let k = pts.iter().map(|p| (p.1 - my) * (p.0 - mx)).sum::<f32>()
                / pts.iter().map(|p| (p.1 - my).powi(2)).sum::<f32>().max(1.0);
            leans.push(format!(
                "x{:.0}:{:+.2}°({})",
                mx,
                k.atan().to_degrees(),
                near.len()
            ));
            near.iter().for_each(|&i| used[i] = true);
        }
        let b: Vec<String> = bands
            .iter()
            .map(|(s, n)| {
                if *n > 0 {
                    format!("{:5.1}", s / *n as f64 * 100.0)
                } else {
                    "   - ".into()
                }
            })
            .collect();
        println!(
            "{a}: squeeze spine→out [{}]  lean {}",
            b.join(" "),
            leans.join(" ")
        );
    }
    Ok(())
}
