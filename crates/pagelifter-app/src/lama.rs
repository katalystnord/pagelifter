//! Downloading models: LaMa, the better filler for where the finger cots
//! were, and the text recognisers for other scripts. Each from where its
//! makers publish it, the revision tested, checked against its SHA-256
//! before it is used.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use pagelifter_ai::fingers::{LAMA_BYTES, LAMA_SHA256, LAMA_URL, lama_download_path};
use sha2::{Digest, Sha256};

/// What to download, and where it goes.
#[derive(Clone)]
pub struct Spec {
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
    pub dest: Option<std::path::PathBuf>,
}

impl Spec {
    pub fn lama() -> Spec {
        Spec {
            url: LAMA_URL,
            sha256: LAMA_SHA256,
            bytes: LAMA_BYTES,
            dest: lama_download_path(),
        }
    }

    pub fn script(s: &pagelifter_ocr::Script) -> Spec {
        Spec {
            url: s.url,
            sha256: s.sha256,
            bytes: s.bytes,
            dest: s.path(),
        }
    }
}

/// A download under way (or ended).
pub struct Download {
    pub spec: Spec,
    /// Bytes so far.
    pub got: AtomicU64,
    /// Stop asked for.
    pub cancel: AtomicBool,
    /// How it ended (None while running).
    pub ended: Mutex<Option<Result<(), String>>>,
}

impl Download {
    /// 0..1.
    pub fn fraction(&self) -> f32 {
        (self.got.load(Ordering::Relaxed) as f64 / self.spec.bytes as f64).min(1.0) as f32
    }

    pub fn ended(&self) -> Option<Result<(), String>> {
        self.ended.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Starts downloading LaMa on a thread.
pub fn start(ctx: egui::Context) -> Arc<Download> {
    start_spec(Spec::lama(), ctx)
}

/// Starts downloading `spec` on a thread.
pub fn start_spec(spec: Spec, ctx: egui::Context) -> Arc<Download> {
    let d = Arc::new(Download {
        spec,
        got: AtomicU64::new(0),
        cancel: AtomicBool::new(false),
        ended: Mutex::new(None),
    });
    let d2 = d.clone();
    std::thread::spawn(move || {
        let r = run(&d2, &ctx);
        *d2.ended.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        ctx.request_repaint();
    });
    d
}

fn run(d: &Download, ctx: &egui::Context) -> Result<(), String> {
    let dest = d
        .spec
        .dest
        .clone()
        .ok_or("no folder for downloaded models")?;
    let dir = dest.parent().ok_or("no folder for downloaded models")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let part = dest.with_extension("onnx.part");
    let r = fetch(d, ctx, &part);
    if r.is_err() {
        let _ = std::fs::remove_file(&part);
        return r;
    }
    std::fs::rename(&part, &dest).map_err(|e| format!("{}: {e}", dest.display()))
}

fn fetch(d: &Download, ctx: &egui::Context, part: &std::path::Path) -> Result<(), String> {
    let (url, bytes) = (d.spec.url, d.spec.bytes);
    let resp = ureq::get(url)
        .call()
        .map_err(|e| format!("could not download: {e}"))?;
    let mut body = resp
        .into_body()
        .into_with_config()
        .limit(bytes * 2)
        .reader();
    let mut f = std::fs::File::create(part).map_err(|e| format!("{}: {e}", part.display()))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut shown = 0;
    loop {
        if d.cancel.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        let n = body
            .read(&mut buf)
            .map_err(|e| format!("the download broke off: {e}"))?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n])
            .map_err(|e| format!("{}: {e}", part.display()))?;
        hash.update(&buf[..n]);
        let got = d.got.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
        if got * 200 / bytes != shown {
            shown = got * 200 / bytes;
            ctx.request_repaint();
        }
    }
    f.flush().map_err(|e| e.to_string())?;
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if sum != d.spec.sha256 {
        return Err(
            "the file downloaded is not the one tested (its checksum differs); \
                    it was not used"
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Downloads the real file (208 MB) into $XDG_DATA_HOME: run by hand,
    /// `cargo test -p pagelifter-app --lib lama -- --ignored`.
    #[test]
    #[ignore]
    fn downloads_and_checks_lama() {
        let d = start(egui::Context::default());
        let r = wait(&d);
        assert_eq!(r, Ok(()));
        assert!(lama_download_path().unwrap().exists());
    }

    fn wait(d: &Download) -> Result<(), String> {
        loop {
            if let Some(r) = d.ended() {
                return r;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }

    /// Downloads the Cyrillic, Greek and Korean text recognisers (8 + 8 + 13
    /// MB): run
    /// by hand, `cargo test -p pagelifter-app --lib lama -- --ignored`.
    #[test]
    #[ignore]
    fn downloads_and_checks_the_text_recognisers() {
        for s in [
            &pagelifter_ocr::CYRILLIC,
            &pagelifter_ocr::GREEK,
            &pagelifter_ocr::KOREAN,
        ] {
            let d = start_spec(Spec::script(s), egui::Context::default());
            assert_eq!(wait(&d), Ok(()), "{}", s.name);
            assert!(s.downloaded());
        }
    }
}
