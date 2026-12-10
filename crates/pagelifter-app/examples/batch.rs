//! Runs the app's own processing on photos, without the window: for
//! comparing PageLifter with other software on the same shots.
//!
//! cargo run --release -p pagelifter-app --example batch -- OUT_DIR SHOT.jpg...
//!
//! The same as `pagelifter --pages OUT_DIR SHOT.jpg... --ai`, with switches
//! for experiments: BATCH_NO_AI=1 leaves AI flattening off (the app's own
//! default), to see the page geometry alone; BATCH_NO_LEVEL=1 skips
//! levelling by the text lines; BATCH_TEXT=English (or another language)
//! reads the text too, for the `book` example's Line up the text.
use std::path::PathBuf;

use pagelifter_app::cli::{PageOptions, make_pages};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(a.len() >= 2, "usage: batch OUT_DIR SHOT.jpg...");
    let shots: Vec<PathBuf> = a[1..].iter().map(PathBuf::from).collect();
    let o = PageOptions {
        ai_flatten: std::env::var_os("BATCH_NO_AI").is_none(),
        level_lines: std::env::var_os("BATCH_NO_LEVEL").is_none(),
        text: std::env::var("BATCH_TEXT")
            .ok()
            .map(|l| pagelifter_app::cli::language(&l).expect("BATCH_TEXT: a language")),
        ..Default::default()
    };
    make_pages(PathBuf::from(&a[0]).as_path(), &shots, &o, |r| {
        let name = r.photo.file_stem().unwrap_or_default().to_string_lossy();
        match &r.outcome {
            Ok(_) => println!("{name}: {:.1} s", r.secs),
            Err(e) => println!("{name}: failed: {e}"),
        }
    })?;
    Ok(())
}
