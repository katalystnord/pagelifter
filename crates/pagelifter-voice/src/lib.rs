//! Voice capture: say **"scan"** and PageLifter takes a shot.
//!
//! Listens on a microphone (the ScanMax's own, when it is there) with an
//! on-device keyword spotter: sherpa-onnx with its 3.3 M-parameter English
//! Zipformer KWS model (Apache-2.0, `models/kws-en`). Nothing leaves the
//! computer, and nothing is recorded: the audio is only fed to the spotter.
//!
//! ⚑ Measured 2026-12-05: on its LibriSpeech test utterances it found the
//! three keywords spoken and never "scan" in 23 s of other speech, ≈ 50×
//! faster than real time on one thread. A general LibriSpeech streaming
//! recogniser (20 M, cleaner training data) used as a spotter found only
//! 3 of 8 phrases, so the purpose-built spotter is used.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender};

/// The word that captures.
pub const KEYWORD: &str = "scan";
/// Its BPE tokens in the model's vocabulary (`▁S C AN`), and the name the
/// spotter reports.
const KEYWORDS: &str = "▁S C AN @scan";
/// A second "scan" within this time is the same one.
const REPEAT: Duration = Duration::from_millis(1500);

/// Where the audio comes from.
#[derive(Clone, Debug)]
pub enum Source {
    /// A microphone by id (see [`microphones`]); None: the scanner's own
    /// if connected, else the system default.
    Microphone(Option<String>),
    /// Fixed audio (tests): fed once in real time, then silence.
    Samples { samples: Vec<f32>, rate: u32 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum VoiceEvent {
    /// Listening, on this microphone.
    Listening {
        mic: String,
    },
    /// The keyword was heard.
    Heard(String),
    /// The sound level, 0..1 (about ten times a second).
    Level(f32),
    Failed(String),
}

/// A microphone that can be chosen.
#[derive(Clone, Debug, PartialEq)]
pub struct Mic {
    pub id: String,
    pub name: String,
}

/// The microphones, one entry per device (the plain ALSA "plughw" one,
/// which converts formats, where there is a choice).
pub fn microphones() -> Vec<Mic> {
    let host = cpal::default_host();
    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };
    let mut out: Vec<Mic> = Vec::new();
    for d in devices {
        let (Ok(desc), Ok(id)) = (d.description(), d.id()) else {
            continue;
        };
        let (id, name) = (id.to_string(), desc.name().to_string());
        if id.contains("null") {
            continue;
        }
        match out.iter_mut().find(|m| m.name == name) {
            Some(m) if id.contains("plughw:CARD=") && !m.id.contains("plughw:CARD=") => m.id = id,
            Some(_) => {}
            None => out.push(Mic { id, name }),
        }
    }
    out
}

/// Is this the ScanMax's microphone? It reports itself as "Usb Camera".
pub fn is_scanner_mic(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("usb camera") || n.contains("scanmax")
}

pub fn default_dir() -> PathBuf {
    if let Ok(d) = std::env::var("PAGELIFTER_VOICE_MODELS") {
        return d.into();
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(d) = exe.parent().map(|p| p.join("models/kws-en"))
        && d.join("tokens.txt").exists()
    {
        return d;
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/kws-en")
}

/// Listens until dropped.
pub struct Listener {
    events: Receiver<VoiceEvent>,
    stop: Arc<AtomicBool>,
}

impl Listener {
    pub fn start(source: Source, model_dir: PathBuf) -> Listener {
        Self::start_with(source, model_dir, KEYWORDS)
    }

    fn start_with(source: Source, model_dir: PathBuf, keywords: &'static str) -> Listener {
        let (etx, erx) = crossbeam_channel::unbounded();
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let spawned = std::thread::Builder::new()
            .name("voice".into())
            .spawn(move || {
                if let Err(e) = listen(source, &model_dir, keywords, &etx, &s) {
                    let _ = etx.send(VoiceEvent::Failed(format!("{e:#}")));
                }
            });
        if let Err(e) = spawned {
            log::error!("voice thread: {e}");
        }
        Listener { events: erx, stop }
    }

    pub fn events(&self) -> &Receiver<VoiceEvent> {
        &self.events
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn spotter(dir: &Path, keywords: &str) -> Result<sherpa_onnx::KeywordSpotter> {
    let f = |n: &str| -> Result<Option<String>> {
        let p = dir.join(n);
        anyhow::ensure!(p.exists(), "{} missing", p.display());
        Ok(Some(p.to_string_lossy().into_owned()))
    };
    let mut c = sherpa_onnx::KeywordSpotterConfig::default();
    c.model_config.transducer.encoder = f("encoder.int8.onnx")?;
    c.model_config.transducer.decoder = f("decoder.onnx")?;
    c.model_config.transducer.joiner = f("joiner.int8.onnx")?;
    c.model_config.tokens = f("tokens.txt")?;
    c.model_config.num_threads = 1;
    c.keywords_buf = Some(keywords.replace(';', "\n"));
    sherpa_onnx::KeywordSpotter::create(&c).context("keyword spotter could not be loaded")
}

/// Mono samples and their rate, from wherever they come.
type Chunk = (Vec<f32>, u32);

fn listen(
    source: Source,
    dir: &Path,
    keywords: &str,
    events: &Sender<VoiceEvent>,
    stop: &AtomicBool,
) -> Result<()> {
    let kws = spotter(dir, keywords)?;
    let stream = kws.create_stream();
    let (atx, arx) = crossbeam_channel::bounded::<Chunk>(64);
    // Keep the audio stream alive on this thread.
    let _mic = match source {
        Source::Microphone(id) => {
            let (s, name) = open_mic(id.as_deref(), atx)?;
            let _ = events.send(VoiceEvent::Listening { mic: name });
            Some(s)
        }
        Source::Samples { samples, rate } => {
            let _ = events.send(VoiceEvent::Listening {
                mic: "test audio".into(),
            });
            std::thread::spawn(move || {
                let n = rate as usize / 10;
                for c in samples.chunks(n) {
                    if atx.send((c.to_vec(), rate)).is_err() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                // Silence after, so the spotter finishes the last word.
                for _ in 0..20 {
                    if atx.send((vec![0.0; n], rate)).is_err() {
                        return;
                    }
                }
            });
            None
        }
    };
    let mut last_hit: Option<Instant> = None;
    let mut level_at = Instant::now();
    let mut peak = 0f32;
    while !stop.load(Ordering::Relaxed) {
        let (samples, rate) = match arx.recv_timeout(Duration::from_millis(200)) {
            Ok(c) => c,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
            // The audio ended (test audio) or the microphone went away.
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
        };
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32).sqrt();
        peak = peak.max(rms);
        if level_at.elapsed() > Duration::from_millis(100) {
            // ≈ dB scale: −60 dB → 0, 0 dB → 1.
            let db = 20.0 * peak.max(1e-6).log10();
            let _ = events.send(VoiceEvent::Level(((db + 60.0) / 60.0).clamp(0.0, 1.0)));
            peak = 0.0;
            level_at = Instant::now();
        }
        stream.accept_waveform(rate as i32, &samples);
        while kws.is_ready(&stream) {
            kws.decode(&stream);
            if let Some(r) = kws.get_result(&stream)
                && !r.keyword.is_empty()
            {
                kws.reset(&stream);
                if last_hit.is_none_or(|t| t.elapsed() > REPEAT) {
                    last_hit = Some(Instant::now());
                    if events.send(VoiceEvent::Heard(r.keyword)).is_err() {
                        return Ok(());
                    }
                }
            }
        }
    }
    Ok(())
}

/// Opens the chosen microphone (or the scanner's, or the default) and sends
/// its audio, downmixed to mono.
fn open_mic(id: Option<&str>, tx: Sender<Chunk>) -> Result<(cpal::Stream, String)> {
    let host = cpal::default_host();
    let want = match id {
        Some(id) => Some(id.to_string()),
        None => microphones()
            .into_iter()
            .find(|m| is_scanner_mic(&m.name))
            .map(|m| m.id),
    };
    let device = want
        .and_then(|w| {
            host.input_devices()
                .ok()?
                .find(|d| d.id().is_ok_and(|i| i.to_string() == w))
        })
        .or_else(|| host.default_input_device())
        .context("no microphone found")?;
    let name = device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| "microphone".into());
    let config = device
        .default_input_config()
        .context("microphone settings")?;
    let rate = config.sample_rate();
    let ch = config.channels() as usize;
    let err = |e| log::warn!("microphone: {e}");
    let mono = move |data: &[f32]| -> Vec<f32> {
        data.chunks(ch)
            .map(|f| f.iter().sum::<f32>() / ch as f32)
            .collect()
    };
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config.into(),
            move |d: &[f32], _: &_| {
                let _ = tx.try_send((mono(d), rate));
            },
            err,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            config.into(),
            move |d: &[i16], _: &_| {
                let f: Vec<f32> = d.iter().map(|&s| s as f32 / 32768.0).collect();
                let _ = tx.try_send((mono(&f), rate));
            },
            err,
            None,
        ),
        cpal::SampleFormat::I32 => device.build_input_stream(
            config.into(),
            move |d: &[i32], _: &_| {
                let f: Vec<f32> = d.iter().map(|&s| s as f32 / 2_147_483_648.0).collect();
                let _ = tx.try_send((mono(&f), rate));
            },
            err,
            None,
        ),
        f => anyhow::bail!("unsupported microphone sample format {f:?}"),
    }
    .context("microphone could not be opened")?;
    stream.play().context("microphone could not start")?;
    Ok((stream, name))
}

/// Reads a 16-bit PCM mono WAV (tests).
pub fn read_wav(path: &Path) -> Result<(Vec<f32>, u32)> {
    let w = sherpa_onnx::Wave::read(&path.to_string_lossy())
        .with_context(|| format!("{} could not be read", path.display()))?;
    Ok((w.samples().to_vec(), w.sample_rate() as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Vec<f32>, u32) {
        read_wav(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/librispeech-light-up.wav"),
        )
        .unwrap()
    }

    /// Everything heard from `samples` with these keywords.
    fn heard(keywords: &'static str) -> Vec<String> {
        let (samples, rate) = fixture();
        let l = Listener::start_with(Source::Samples { samples, rate }, default_dir(), keywords);
        let mut out = Vec::new();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(20) {
            match l.events().recv_timeout(Duration::from_secs(5)) {
                Ok(VoiceEvent::Heard(k)) => out.push(k),
                Ok(VoiceEvent::Failed(e)) => panic!("{e}"),
                Ok(_) => {}
                Err(_) => break, // the audio is over
            }
        }
        out
    }

    /// The pipeline (audio in chunks → spotter → event) finds a phrase
    /// that is spoken, and only that.
    #[test]
    fn a_spoken_phrase_is_heard() {
        assert_eq!(
            heard("▁ L IGHT ▁UP @light_up;▁FOR E VER @forever"),
            ["light_up"]
        );
    }

    /// Ordinary speech does not capture.
    #[test]
    fn other_speech_is_not_scan() {
        assert!(heard(KEYWORDS).is_empty());
    }
}
