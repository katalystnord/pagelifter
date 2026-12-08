//! Straightens flattened pages by their text lines and measures it:
//! `cargo run --release --example lines -- in.jpg out.jpg [in2 out2 …]`.
//! The lines are found again on the result; "bend" is each line's RMS
//! distance from its own straight fit, "tilt" from its own level.

use pagelifter_ocr::Reader;

fn measure(curves: &[Vec<[f32; 2]>]) -> (f32, f32, usize) {
    let (mut bend, mut tilt, mut n) = (0.0f64, 0.0f64, 0.0f64);
    for c in curves {
        let m = c.len() as f64;
        let (mx, my) = c.iter().fold((0.0, 0.0), |a, p| {
            (a.0 + p[0] as f64 / m, a.1 + p[1] as f64 / m)
        });
        let (mut sxy, mut sxx) = (0.0, 0.0);
        for p in c {
            sxy += (p[0] as f64 - mx) * (p[1] as f64 - my);
            sxx += (p[0] as f64 - mx).powi(2);
        }
        let k = sxy / sxx.max(1e-9);
        for p in c {
            let (dx, dy) = (p[0] as f64 - mx, p[1] as f64 - my);
            bend += (dy - k * dx).powi(2).min(100.0);
            tilt += dy.powi(2).min(400.0);
            n += 1.0;
        }
    }
    (
        (bend / n).sqrt() as f32,
        (tilt / n).sqrt() as f32,
        curves.len(),
    )
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut r = Reader::load(&Reader::default_dir())?;
    for pair in args.chunks(2) {
        let img = image::open(&pair[0])?.to_rgb8();
        let t = std::time::Instant::now();
        let curves = r.text_curves(&img)?;
        let dt = t.elapsed();
        let (b0, t0, n0) = measure(&curves);
        if let Ok(d) = std::env::var("LINES_DUMP") {
            let js: Vec<String> = curves
                .iter()
                .map(|c| format!("{:?}", c.iter().step_by(10).collect::<Vec<_>>()))
                .collect();
            std::fs::write(d, format!("[{}]", js.join(",")))?;
        }
        match pagelifter_pages::straighten_text(&img, &curves) {
            Some((out, fix)) => {
                let (b1, t1, n1) = measure(&r.text_curves(&out)?);
                println!(
                    "{}: {n0} lines bend {b0:.2} tilt {t0:.2} → {n1} lines bend {b1:.2} tilt {t1:.2}  {fix:?} det {dt:.2?}",
                    pair[0]
                );
                out.save(&pair[1])?;
            }
            None => println!(
                "{}: {n0} lines bend {b0:.2} tilt {t0:.2}, left as it is",
                pair[0]
            ),
        }
    }
    Ok(())
}
