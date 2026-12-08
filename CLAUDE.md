# PageLifter — CLAUDE.md

**The goal:** software that takes photos of books and turns them into
beautiful pages. That is all. As universal and as free to tinker with as
possible: any camera looking down (webcam, document camera, phone or camera on
a stand, a folder of photos), on Linux, macOS and Windows; GPL-3.0-or-later.

⚑ The ScanMax 320 on the desk is only the test rig. Never scope features,
fixes, docs, the project page or packaging to it or to this machine. No brand
names in the UI or on the page, and no defensive disclaimers. Device-specific
code (the UVC full-size still, the scan button, the udev rule) is an optional
adapter, never the centre.

Shared principles:
[kn-development-principles](https://github.com/katalystnord/kn-development-principles)
— especially the **Parallel Universe David** keystone: every capability must be
visible on screen; no hidden modes, no invisible preconditions, no
shortcut-only paths.

## Where things live

- [RESEARCH.md](RESEARCH.md) — findings: hardware, prior art.
  Add dated entries; mark anything unverified as such.
- [ROADMAP.md](ROADMAP.md) — ordered work items with done-criteria.
- [docs/ui-review.md](docs/ui-review.md) — review of other scanner UIs and
  the chosen layout + workflow for PageLifter.
- This file — working rules and **the current plan** (below).

## Machines

Started on the test laptop (scanner first attached there, 2026-12-03). Most
development expected on **the desktop**. The scanner's video node differs per
machine — match by name / VID:PID.

## Scope

Desktop only. Android deferred. Board-game use parked.

## Decisions

**Made**
- 2026-12-03 — Name **PageLifter**; repo `katalystnord/pagelifter`.
- 2026-12-03 — Desktop first; Android deferred.
- 2026-12-03 — Standard UVC/V4L2; no vendor SDK or reverse engineering needed
  for the ScanMax.

- 2026-12-03 — **Rust + egui.**
- 2026-12-03 — Voice-triggered capture is in scope (hands-free).
- 2026-12-03 — **Vendor software: never copy its code or logic into
  PageLifter.** The camera is driven through standard UVC only.

**Licence:** GPL-3.0-or-later (David, 2026-12-08: an end-of-line app, so that a vendor cannot take it closed). Dependencies and models must stay GPL-3.0-compatible; `tools/third-party.py` regenerates THIRD-PARTY.md.

**Open** — camera layer details, dewarp engine (measure).

## Plan (2026-12-03)

### Ambition
Be the front-runner in overhead scanning: a complete program from live
camera to finished document, with the "magic" done by PageLifter itself.

Our edge comes from owning the **live camera, a fixed calibrated rig, and
time** — a 5–15 fps stream, many frames per page, the scene before and
after each shot — plus modern vision models on top.

### Stack
Rust + egui (eframe). Cargo workspace:
- `pagelifter-capture` — camera behind a command/event thread. Linux: our own
  libusb UVC path (live MJPEG + in-band full-res still, raw focus control),
  scan-button HID grab, and a synthetic camera for tests. Later macOS/Windows.
- `pagelifter-core` — non-destructive project model: raw captures are never
  modified; every processing step stores its parameters and can be re-run
  or overridden per page.
- `pagelifter-vision` — classical CV in pure Rust (`image`, `imageproc`, our own
  code; no shipped OpenCV) + neural models through **`ort`** (ONNX Runtime;
  CPU first, MIGraphX on the desktop). All models are ONNX so the engine stays
  swappable. One editable **page-surface model** (two edge curves) that
  outline, text lines and the neural grid all feed.
- `pagelifter-ai` — the optional AI models (ONNX via `ort`, sharing the OCR
  crate's one ORT environment): AADD AI flattening, PP-LCNet page
  orientation (upside-down pages are turned); `models/<name>/` holds
  each model with its LICENSE and NOTICE.
- `pagelifter-voice` — voice capture: microphone (`cpal`) → sherpa-onnx
  keyword spotter → "scan" captures.
- `pagelifter-ocr` — engine trait; **PP-OCRv6** (ONNX via `ort`) is the
  engine. **Swedish å ä ö are a hard requirement.**
- `pagelifter-export` — PDF with invisible text layer (`pdf-writer`),
  lossless images with true DPI, hOCR/ALTO.
- `pagelifter-voice` — mic via `cpal` (the ScanMax has a mic), on-device keyword
  spotting via `sherpa-onnx`.
- `pagelifter-app` — egui UI. UI tests and screenshots via `egui_kittest`, so
  Claude can see the app itself.

### Components to incorporate (re-verified 2026-12-04)
Full reasoning, speeds measured on the laptop and the evaluation plan:
[docs/processing-stack.md](docs/processing-stack.md).

| Need | Choice | Licence (code / weights) |
|---|---|---|
| Inference | `ort` pinned `=2.0.0-rc.15` (ONNX Runtime 1.31; no stable 2.0 yet) | Apache-2 / MIT |
| Outline, split, deskew, crop, flat-field, binarise | own pure-Rust code | — |
| Neural dewarp | **AADD** (UVDoc fine-tuned, official ONNX). **Built 2026-12-05** (`crates/pagelifter-ai`, opt-in "AI flattening"): refines our flattened page set on a 4 % dark border, sampled back to the page's own size — see ROADMAP for the measurements | MIT / MIT |
| | DocRes — optional only (weights have no licence) | MIT / unclear |
| Page-surface prior | Depth Anything V2 *Small* or DA3 Small/Base | Apache-2 (other sizes NC) |
| Classical dewarp | own generalised-cylinder model from the page's top/bottom edges (**built 2026-12-04**, `crates/pagelifter-pages`); text-line refinement next | ideas only |
| Hands / fingers | **built 2026-12-04, classical**: edge-crossing + learned colour (`pagelifter-pages/src/supports.rs`) — no calibration, any cot colour or bare skin, printed hands ignored. If real shots need more: MediaPipe hands → EfficientViT-SAM L0 / MobileSAM | Apache-2 |
| OCR (⚑ scope: a simple first take, one feature among several — PageLifter's main job is capture, flatten, crop; the user sets ONE language per reading; more languages added later; other tools will complement it. Don't gold-plate) | **PP-OCRv6** det + rec as ONNX — already proven in PlotTracer v2.7 (tiny: 89.6 % vs Tesseract 79.8 % exact on 12,751 labels; reads å ä ö, which Tesseract eng can't). Reuse PlotTracer's ONNX conversion (`plottracer/tools/ocr-model/build.sh`) and its port of the PaddleX pre/post-processing (`ui/electron-ocr-paddle.cjs`) — our own code. Beast has tiny/small/medium in `~/.paddlex/official_models` (PaddleX reference). **Built 2026-12-04** (`crates/pagelifter-ocr`): tiny det + **small rec** (tiny rec misread capital Å; medium no better on the fixture, ~30× slower), rotated + curved line bands, XY-cut reading order, dropped spaces restored from ink gaps; ~4 s per 2828×3386 page on CPU. Re-check the size on the evaluation set; Tesseract only as a comparison | Apache-2 |
| PDF | `pdf-writer` (krilla can't do invisible text or CCITT/JBIG2). **Built 2026-12-04** (`crates/pagelifter-export`): JPEG embedded byte for byte + invisible word-level text in a generated glyph-less font | MIT / Apache-2 |
| Voice | **Built 2026-12-05** (`crates/pagelifter-voice`): sherpa-onnx (Apache-2, **shared** build — the static one clashes with `ort`'s ONNX Runtime) + its 3.3 M English KWS model, keyword "scan"; `cpal` for the microphone. The programs find `libsherpa-onnx-c-api.so` + `libonnxruntime.so` next to themselves (rpath `$ORIGIN`): ship them beside the binary | Apache-2 (training audio research-only, see models/kws-en/NOTICE) |

**Avoid:** DocLayout-YOLO (AGPL); DocTr/DocTr++/DocGeoNet/DocScanner
(non-commercial); EdgeSAM (non-commercial); SAM 3 (custom licence); `ocrs`
(CC BY-SA weights, no å ä ö); Surya (weights revenue-capped); the ROCm
execution provider (removed from ONNX Runtime 1.23; use MIGraphX). **Verify
weights separately from code.** Write our own code; don't copy from GPL
projects.

### Steps
1. **Skeleton.** Workspace, egui window in the layout from
   [docs/ui-review.md](docs/ui-review.md) §4 (one workspace: top status bar,
   live view centre, last capture right, capture bar + page strip bottom),
   **light and dark theme from the start**. Live preview (1600×1200, AF) and
   UVC still capture via our libusb path (V4L2 fallback), triggered by
   on-screen button / Space / scan button (grabbed HID), raw + JSON sidecar
   saved to a project folder. Kittest screenshot harness in both themes.
2. **Rig calibration (once per arm height).** Lens distortion from a printed
   target; mat → page-plane homography from the positioning marker;
   **flat-field** from a white card at page height (a black mat carries no
   illumination information; fixes LED fall-off); true ppi.
   Cheap, and it lifts every later step.
3. **Live page understanding.** Page/spread detection at preview rate,
   **auto-capture when the page settles** (motion stops, no hands in
   frame). Overlays on the live view show exactly what PageLifter sees.
4. **Page processing + correction UI.** Spread split, deskew, dewarp
   (classical first, then UVDoc), crop and margins, illumination and
   background cleanup, colour / grey / B&W output. Per-page thumbnails with
   overlays (page outline, split line, curvature grid, crop); every
   automatic result adjustable and re-runnable.
5. **M1 — book → excellent searchable PDF.** OCR + text layer, export.
   Build an **evaluation set** of real books (fixed captures + ground truth;
   metrics: OCR character error rate, text-line straightness, seconds per
   spread) and track every change against it.
6. **Book-level intelligence + voice.** Read page numbers → warn "you
   skipped p. 47" / "p. 48 twice" *while scanning*; consistent page size and
   margins across the book; finger removal (finger cots + hand model); voice
   trigger ("scan" / "nästa") with a visible mic indicator.
7. **Beyond.** Fuse geometry sources (text lines + UVDoc + depth prior) into
   one surface estimate; **multi-frame stacking** for noise and sharpness;
   layout-aware output (columns,
   figures, footnotes); shadow removal (DocRes-style).

### Optional complement: ScanTailor
PageLifter stands on its own; nothing in the steps above depends on
ScanTailor. For users who want it, ScanTailor is an **optional,
complementary** next tool. **Output → As shot / Whole spread / Separate
pages** plus **Export images** (book-ordered JPEGs with true DPI) are built
(2026-12-05), as are lossless PNG copies for it. Later: perhaps a generated project file. Interoperate only — no code
copied from it.

### Rules
- **Light and dark mode from the first commit** (decided 2026-12-04): follow
  the system theme by default, with a visible toggle (not a hidden
  shortcut). Every custom colour — overlays, page outlines, focus/sharpness
  meters, warnings — is defined per theme and checked in both; kittest
  screenshots are taken in both themes.
- **Image background = a calibrated grid** (decided 2026-12-04): like a
  top-down orthographic view in Blender, but the grid is in true mm/cm on
  the page plane (from rig calibration), so it doubles as a ruler (size,
  skew, A4 vs A5). Neutral grey with low-contrast lines (a few % luminance)
  in both themes, so paper colour can still be judged.
- Every automatic decision is visible on screen and correctable — never
  hidden (Parallel Universe David).
- Every quality claim is measured on the evaluation set.
- Offline by default; no cloud calls.

## Manual

`docs/MANUAL.md` is the user manual and is built into the app (**Help**,
`crates/pagelifter-app/src/help.rs`, a small Markdown subset). Update it in
the same change as any user-visible feature.
