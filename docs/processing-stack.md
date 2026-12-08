# Image-processing stack — recommendation (2026-12-04)

Scope: everything between a captured frame and the searchable PDF, plus the
live preview. This checks and replaces the first-pass "Components to
incorporate" table in [CLAUDE.md](../CLAUDE.md). Licences were checked on
2026-12-04 against GitHub (`gh api`, LICENSE files), Hugging Face model
cards/tags and crates.io. Anything not confirmed at the source is marked
**UNVERIFIED**. Speeds marked *measured* were run on the test laptop (i7-9750H,
12 threads, GTX 1650 Max-Q 4 GB, driver 595, Ubuntu 26.04) with the machine
partly loaded by other jobs, so read them as upper bounds.

Licence rule: code **and** weights must be MIT/Apache/BSD. Weights whose
only licence is the repo's code licence, with research-only training data
underneath, are marked "provenance unclear".

---

## 0. The short version

> **Update 2026-12-04 (David):** OCR is decided — **PP-OCRv6**, not
> Tesseract. Swedish å ä ö are required, and PlotTracer v2.7 already measured
> PP-OCRv6 tiny against Tesseract (89.6 % vs 79.8 % exact, 887 real charts)
> and ships it as ONNX with å ä ö in its dictionary. PageLifter reuses
> PlotTracer's ONNX conversion and its PaddleX-faithful pre/post-processing
> (ported to Rust). The desktop holds tiny/small/medium det+rec under PaddleX as the
> reference implementation; the size for book pages is picked on the
> evaluation set. Where this document says "Tesseract baseline", read
> "comparison only".

- **The geometry is fixed** (calibrated camera, black mat, known ppi), and
  that does most of the work. Page outline, split line, deskew, crop,
  flat-field and binarisation are **classical, pure Rust, our own code**.
  They are fast enough for the 20 fps preview, and every result is a
  shape the user can drag.
- **Neural models only where classical methods are weak:**
  - dewarp: **AADD**, which is UVDoc's network fine-tuned, MIT code and
    weights, with an official ONNX;
  - OCR: **PP-OCRv6**, Apache, Swedish included;
  - hands: **MediaPipe palm/landmarks** (Apache), plus **EfficientViT-SAM
    L0 or MobileSAM** (Apache) for finger masks.
  - All of them run through `ort`.
- **One canonical page-surface model:** a spine-parallel *generalised
  cylinder* defined by the page's top and bottom edge curves. The outline,
  text lines, the neural grid and (optionally) depth all feed it. The user
  edits it by dragging curve handles. A neural 45×31 grid is a *source*
  for this model, never the thing shown to and edited by the user.
- **Tesseract stays as the baseline OCR engine** (via `tesseract-rs`).
  PP-OCRv6 has to beat it on our own Swedish/English evaluation set before
  it becomes the default.
- **PDF:** `pdf-writer` directly. `krilla` 0.8.2 has no invisible text mode
  and no CCITT/JBIG2; I verified both in its source.
- **OpenCV:** not a shipped dependency. It can be an optional,
  Linux-only feature for prototyping and as a reference to compare against.

---

## 1. Corrections to the CLAUDE.md first pass

| CLAUDE.md said | Verified 2026-12-04 |
|---|---|
| `ort` 2.0 | Still a **release candidate**: `2.0.0-rc.15` (2026-10-19), binding ONNX Runtime 1.31. No stable 2.0. rc.14 changed the API (`ort::init().build()`). Pin the exact version. |
| ROCm/MIGraphX on the desktop | **The ROCm execution provider was removed from ONNX Runtime in 1.23** ([ORT docs](https://onnxruntime.ai/docs/execution-providers/ROCm-ExecutionProvider.html)). Only **MIGraphX** remains. `ort`'s `rocm` feature can't work with current binaries. |
| UVDoc (MIT) | Confirmed: MIT code, weights in the repo. Better: **[AADD](https://github.com/chaoyunwang/AADD)**, AAAI 2026, the same network fine-tuned. MIT code and [weights](https://huggingface.co/Chao-Yun/AADD), official `aadd_full.onnx`. |
| DocRes (MIT) | Code is MIT, but the weights on OneDrive carry no licence of their own, and the training mix includes research-only sets. **Provenance unclear**: optional, not default. Its dewarp runs at only 256×256. |
| Depth Anything V2 Small, Apache-2 | Confirmed. Base and Large are **CC-BY-NC**. **Depth Anything 3** SMALL, BASE, MONO-LARGE and METRIC-LARGE are Apache; DA3-LARGE and GIANT are NC. |
| MediaPipe + SAM 2 | Both Apache (SAM 2 code **and** checkpoints). SAM 2 is heavier than needed. **EdgeSAM is non-commercial; SAM 3 has a custom licence.** |
| OCR candidates incl. `ocrs` | **Drop `ocrs`**: weights are CC BY-SA 4.0 and the alphabet is ASCII-only (no å ä ö). **PP-OCRv6** (PaddleOCR 3.7, 2026-06) is new, Apache, and covers Swedish. |
| `tesseract-rs` | The maintained crate is [cafercangundogdu/tesseract-rs](https://github.com/cafercangundogdu/tesseract-rs) 0.6.1 (MIT, 2026-12-03). It can build Tesseract 5.5.5 from source. `leptess` is stale (2023). |
| `krilla` / `lopdf` for the text layer | **krilla can't write invisible text** (render mode 3) or embed CCITT/JBIG2. Use **`pdf-writer`**. |
| Surya: Apache code, own weights | Code is now Apache-2.0. Weights are a modified OpenRAIL-M with a revenue cap, and older ones are CC-BY-NC-SA. Still excluded. |
| Flat-field from a **blank-mat** shot | A black mat carries no illumination information. The flat-field needs a **white reference** (matte white card or sheet) at page height. |
| `kornia-rs` | The umbrella `kornia` crate is stale (0.1.9, 2025-07). Only the sub-crates are current (`kornia-imgproc` 0.2.0). Young and churning: take ideas, not a dependency. |

DocTr/DocTr++/DocGeoNet/DocScanner are non-commercial, as CLAUDE.md said
(custom licence by Hao Feng). DocLayout-YOLO is AGPL, also as it said.

---

## 2. Per task

Each task lists the candidates (licence of code / weights, size, speed,
ONNX status, maintenance) and where it runs. There are three rates:
**P** = preview (20 fps, ≤ ~20 ms/frame), **C** = per capture (in the
background while the next page is turned; target ≤ 2 s per spread on CPU),
**B** = batch (at Finish, or when idle).

### (a) Page/spread detection and live outline — P

1. **Classical (default).**
   - Decode the preview, then threshold against an empty-mat background
     model taken at calibration (Lab distance from the mat colour, not
     plain Otsu).
   - Morphological close, largest component, then contour →
     `approximate_polygon_dp` / `min_area_rect` (all in `imageproc` 0.27,
     MIT).
   - Run at 400×300; then smooth the corners over time (exponential
     moving average or a constant-position Kalman filter), so the overlay
     doesn't jitter. Microsoft Lens users call a jittery frame
     "disruptive" — see the [UI review](ui-review.md).
   - Cost: ~1–3 ms per frame (estimate).
   - The same pass gives the **settle signal** for auto-capture: mean
     absolute frame difference inside the outline, plus outline stability.
2. **[DocAligner](https://github.com/DocsaidLab/DocAligner)** LCNet050 or
   LCNet100 as a fallback when contrast fails (dark cloth covers on the
   black mat).
   - Apache code. Weights ship as ONNX release assets (1.7 / 4.9 MB, 256
     input), v1.1.1 (2026-01).
   - The weights have no licence of their own. Avoid the FastViT variants:
     Apple backbone, licence UNVERIFIED.
   - Run it only when the classical confidence is low.

The live outline is a polygon with four corners plus the two **spine
notches** (where the top and bottom edges dip towards the gutter). Those
notches seed (b).

### (b) Gutter/split detection — P (coarse), C (refined)

Classical, our own code, combining four cues inside the page mask:

- the outline notches top and bottom;
- the column-brightness valley (gutter shadow);
- a column with no text (low local gradient energy);
- symmetry of the two text blocks.

Fit one straight line, which may be tilted, by weighted RANSAC. Report a
**confidence**; when the cues disagree, show "Split uncertain" on the page
strip. At full resolution, refine within ±2 % of the width. No neural
model is needed. DocAligner and the dewarp nets don't model spreads; the
one spread-specific model, [BookNet](https://github.com/Liu-Shaokai/BookNet),
has MIT code but no weights, and its Book3D data is non-commercial.

### (c) Flattening/dewarping — C

**Recommended architecture.** The canonical surface is a **generalised
cylinder per page**: the page bends only along the axis perpendicular to
the spine, which holds for bound books. It is parameterised by:

- the top and bottom edge curves (splines in calibrated page-plane mm);
- the spine line;
- an optional height profile.

With the rig calibration (intrinsics + mat homography) this gives a mesh,
the true arc length (so the flattened page width is right — classic
book-scanner failure: compressed text near the gutter), and draggable
handles for the UI. Sources that feed it, in the order to build them:

1. **Outline curves** (top and bottom page edges, from (a) at full
   resolution) — classical.
   - Works on pages with no text.
   - Fails where fingers cover an edge; fit robustly and mask the fingers
     out using (e).
2. **[AADD](https://github.com/chaoyunwang/AADD)** — the neural default.
   - MIT code and weights (verified: GitHub `MIT`, HF tag `license:mit`).
   - The UVDoc network fine-tuned with an axis-alignment loss, so text
     lines come out straight.
   - Official ONNX, 31.6 MB, ~8 M params, input 488×712, output a 45×31
     2D grid. Active (last push 2026-12-01).
   - DocUNet: MS-SSIM 0.543, LD 6.25, CER 0.150. UVDoc scores 0.545, 6.83
     and 0.193 (both from the AADD paper's table).
   - *Measured:* I exported UVDoc (same graph) to ONNX here. ORT 1.23 CPU
     with 6 threads took **124–220 ms**. PyTorch export was clean (opset
     17, no custom ops), because `grid_sample` sits only in
     post-processing.
   - We upsample the grid and **remap the full-resolution page in Rust**:
     own bilinear/bicubic remap with rayon, or a wgpu shader; ~0.1–0.3 s
     per 12 MP page (estimate).
   - Run it **per page, after the split**: training was on single pages
     (Doc3D, UVDoc data — both MIT repos; Doc3D texture provenance
     UNVERIFIED).
   - Fit its grid into the cylinder model, and keep the residual as a
     diagnostic.
3. **[UVDoc](https://github.com/tanguymagne/UVDoc)** (MIT/MIT, last push
   2024-07) — drop-in fallback with an identical interface.
4. **Text-line model** — our own implementation of the cubic-sheet /
   text-line idea from [page-dewarp](https://github.com/lmmx/page-dewarp)
   (MIT, active).
   - Ideas only; the code is Python anyway. Leptonica's `dewarp.c` (BSD-2)
     is the other reference.
   - Best precision on dense text, and it produces the text-line overlay
     ("these are the lines I straightened").
   - Use it as a refinement pass on top of 1+2.
5. **Depth prior** — batch or experimental only.
   - [Depth Anything V2 Small](https://huggingface.co/depth-anything/Depth-Anything-V2-Small):
     Apache, 24.8 M params, 518 input, ONNX at
     [fabio-sim/Depth-Anything-ONNX](https://github.com/fabio-sim/Depth-Anything-ONNX).
     Or DA3-SMALL/BASE (Apache).
   - Monocular relative depth on a nearly flat white page is unlikely to
     resolve the few millimetres of curl that matter. Treat it as a gutter
     and curl *prior*, and measure before investing.
   - Never use DA V2 Base/Large or DA3-LARGE/GIANT (NC), or Apple Depth Pro
     (research-only weights).

Also considered:

- **[ArbDR](https://github.com/chaoyunwang/ArbDR)** (TMM 2026, same author
  as AADD): Apache code (licence file is Apache, GitHub shows
  NOASSERTION) and Apache HF weights. Three cascaded grid nets, 24 M
  params, 90 MB ONNX. Worth one benchmark run on deep gutters.
- **Excluded:**
  - **Non-commercial:** DocTr, DocTr++, DocGeoNet, DocScanner;
    D2Dewarp (CC BY-NC-ND).
  - **AGPL:** DvD.
  - **Weak or not applicable:** DewarpNet (MIT, but superseded,
    DocUNet MS-SSIM 0.474); PaperEdge (MIT, 2 × 140 MB, no export);
    DocMatcher and Inv3D (need a flat template).
  - **No code or weights:** DocReal, ForCenNet, LA-DocFlatten (dataset
    only), RDGR, Polar-Doc (no repo found, UNVERIFIED).

### (d) Illumination, shadow, gutter shadow, whitening — C

1. **Flat-field from calibration** (default).
   - Per arm height, capture a matte white card filling the field, at the
     LED setting used.
   - Store a smooth gain map (heavily low-passed) and divide every capture
     by it. This removes the LED fall-off and most of the hotspot shape.
2. **Per-page background normalisation** (default). This handles gutter
   shadow, paper tone and residual unevenness.
   - On the dewarped page, estimate the paper surface: downsample, take a
     max or closing filter over text-sized structure, mask out figures,
     fit a smooth surface.
   - Divide, then map paper to white (a "whiten paper" slider).
   - Our own code, ~100 ms (estimate).
3. **Clipped highlights cannot be restored** by any method. The LED
   specular hotspot measured in RESEARCH.md must be handled by exposure
   control (ours, per the still-vs-video finding) and flagged when
   clipped.
4. **Learned option** — batch only:
   - **[DocRes](https://github.com/ZZZHANG-jx/DocRes)** deshadow/appearance
     tasks (MIT code; weights provenance unclear; ~15 M params Restormer at
     1024; community ONNX PINTO `498_DocRes`).
   - **[DocShadow-SD7K](https://github.com/CXH-Research/DocShadow-SD7K)**
     (MIT, archived; ONNX via
     [fabio-sim/DocShadow-ONNX-TensorRT](https://github.com/fabio-sim/DocShadow-ONNX-TensorRT)).
   - Only if 1+2 leave visible defects on the evaluation set. My
     expectation is that they won't, because our lighting is fixed and
     calibrated, unlike the phone photos these models are trained on.

### (e) Finger/hand detection and removal — P (presence), C (masks)

1. **Finger-cot colour key** (default).
   - The ScanMax ships **coloured finger cots**. Calibrate their hue once,
     and an HSV/Lab chroma key gives near-perfect masks at preview rate
     for about 1 ms.
   - This is the cheapest, most robust path. The UI should say "wear the
     finger cots for best results" — visibly, not as tribal knowledge.
2. **Hand presence and bare fingers.**
   - [MediaPipe Hand Landmarker](https://developers.google.com/edge/mediapipe/solutions/vision/hand_landmarker):
     Apache code and weights (model card). Palm detector plus 21 landmarks.
     Input 192/224 — which size belongs to which model is UNVERIFIED.
   - Apache ONNX in the [OpenCV Zoo](https://huggingface.co/opencv/palm_detection_mediapipe)
     (fp32/int8).
   - Run the palm detector on the preview at 5–10 Hz. It drives the "Hands
     in frame" capture state.
3. **Finger masks** from landmark points/boxes as prompts:
   - [EfficientViT-SAM L0](https://github.com/mit-han-lab/efficientvit):
     Apache code and weights, 512 input, official ONNX export.
   - Or [MobileSAM](https://github.com/ChaoningZhang/MobileSAM): Apache,
     ~5 M-param encoder, ONNX export script.
   - SAM 2.1 hiera-tiny (Apache code and checkpoints, 1024 input) only if
     quality demands it.
   - No permissive dedicated hand-*segmentation* model exists. EgoHOS
     weights rest on egocentric datasets with restrictive terms.
     Ultralytics models are AGPL.
4. **Removal.**
   - On blank margin, fill from the background model in (d). That is
     exact, not hallucinated.
   - Over text or images, **don't fabricate content**: mark the region,
     show the finger outline on the page, and offer *Reshoot*.
   - Where a learned fill is acceptable (illustrations, page edges):
     - [MI-GAN](https://github.com/Picsart-AI-Research/MI-GAN): MIT code
       **and** `LICENSE-WEIGHTS` MIT; official ONNX pipeline; tiny; use
       the Places2 model, not the NC CelebA one.
     - Or [LaMa](https://github.com/advimman/lama) through
       [Carve/LaMa-ONNX](https://huggingface.co/Carve/LaMa-ONNX): Apache,
       512 fixed; Places365 training-data caveat; repo unmaintained.
   - Finger outlines also feed (c) so that page-edge fitting ignores them.

### (f) Deskew, crop, margins — C, book-level in B

All classical, our own code:

- **Residual deskew** from the text-line angles we already have from (c)
  and (h): median of fitted line angles, or a projection-profile search
  over ±3°.
- **Crop** = the content bounding box (connected components minus noise,
  minus page-edge artefacts), intersected with the page outline.
- **Margins:** book-level consistency in batch. Take the median content
  size over all pages, place odd and even pages with mirrored margins,
  and flag outliers (plates, foldouts).
- Everything lives in calibrated mm, so the grid background works as a
  ruler.

### (g) Binarisation and colour modes — C (preview of choice), B (final)

- **Colour:** flat-fielded and white-balanced from the calibration card.
  JPEG at a chosen quality.
- **Greyscale:** the same, as luma.
- **B&W:**
  - **Sauvola or Wolf on the background-normalised grey image**, through
    integral images.
  - `imageproc` 0.27 has only mean-adaptive, Otsu and Kapur thresholds,
    plus integral images. Sauvola is ~40 lines of our own code.
  - Optionally upsample to 600 ppi before thresholding for smoother glyph
    edges.
  - After (d), even global Otsu is often fine; measure it.
- **Mixed** (B&W text, colour figures, via layout regions) later.
- **Excluded:** DocEnTr (CC BY-NC); DocBinFormer and T2T-BinFormer (no
  licence).

### (h) OCR and layout — B (full pages), C (page-number bands only)

| Engine | Code / weights | Swedish | Word boxes | Rust path |
|---|---|---|---|---|
| **Tesseract 5.5.5** + `tessdata_best` `swe+eng` | Apache / Apache | yes (13 MB `swe`) | native (ResultIterator, hOCR, ALTO) | **[`tesseract-rs`](https://crates.io/crates/tesseract-rs) 0.6.1** (MIT). Builds 5.5.5 + Leptonica 1.87 statically or links the system install; OpenMP redistribution caveat on MSVC |
| **[PP-OCRv6](https://huggingface.co/PaddlePaddle/PP-OCRv6_medium_rec_onnx)** tiny / small / medium | Apache / Apache (verified HF tags) | yes (`sv`; dictionaries contain åäö) | line detection; word boxes from the CTC alignment | **[`oar-ocr`](https://github.com/GreatV/oar-ocr) 0.11.2** (Apache; pins `ort =2.0.0-rc.15`) or our own glue on `ort` |
| **docTR / [OnnxTR](https://github.com/felixdittrich92/OnnxTR)** | Apache / Apache | multilingual PARSeq | word-level detection | own glue on `ort` |

- PP-OCRv6 recogniser ONNX sizes: 4.3 / 20 / 73 MiB; detection: 1.7 / 9.4
  / 59 MiB.
- The vendor's printed-English accuracy claims for v6 are 94.1 (medium)
  vs 85.1 (v5 server). These are vendor numbers.
- **There is no independent benchmark on printed book pages.** CPU speed
  per page is **UNVERIFIED** for all three; expect seconds per page for
  Tesseract on 300 ppi pages. That makes full OCR **batch work**, run in
  the background queue.
- **Layout:** PP-DocLayout(-plus, V2–V4) is Apache code and weights and
  is supported by oar-ocr. Use it for columns, figures and reading order,
  later (step 7).
- **Excluded:**
  - `ocrs`: CC BY-SA weights, ASCII only.
  - Surya and Marker: restricted weights.
  - MinerU: AGPL weights.
  - DocLayout-YOLO: AGPL code.
  - LayoutLMv3: NC weights.
- Vision-language OCR (dots.ocr, PaddleOCR-VL, Granite-Docling,
  DeepSeek-OCR, olmOCR) won't fit a 4 GB GPU at speed and is overkill
  for printed books.
- **Laptop setup:** only `eng` tessdata is installed and
  `libtesseract-dev` is missing. `tesseract-rs`'s build-from-source path
  avoids both.

### (i) Page-number reading for skip detection — C

- Run on the flattened page right after capture: crop the header and
  footer bands (and the outer corners), detect text lines there, and
  recognise them with a **digits + roman-numeral whitelist**.
- Engine: Tesseract with a single-line page-segmentation mode, or the
  PP-OCRv6 *tiny* recogniser (4 MB). That is well under 1 s per spread
  (estimate).
- **Sequence model over the whole book:** fit `page = 2·spread + offset`
  (plus parity: left even / right odd, configurable). Flag pages that
  break the fit, and tolerate unnumbered pages (chapter openers, plates).
- Show "p. 44 missing? (43 → 45)" live, as in the UI mock.
- **Duplicate detection is independent of OCR:** a perceptual hash plus a
  small-scale image difference of consecutive captures catches an
  unturned page even with no page number.

### (j) PDF with text layer — B

- **[`pdf-writer`](https://crates.io/crates/pdf-writer) 0.15** (MIT/Apache,
  the Typst ecosystem's low-level writer, which krilla builds on) is the
  default. It supports:
  - JPEG passthrough (`DctDecode`);
  - `TextRenderingMode::Invisible`;
  - `CcittFaxDecode` and `Jbig2Decode` for B&W pages.
- Text layer: from our own engine-neutral word boxes (Tesseract or PP-OCR),
  in a **glyphless font**, the same trick as Tesseract's GlyphLessFont.
  Tesseract's `pdf.ttf` is Apache and we may ship it, or we generate an
  equivalent, with a ToUnicode CMap and horizontal scaling per word so
  that selection matches the image.
- Target PDF/A-2b; write the metadata ourselves. `krilla` 0.8.2 has PDF/A
  validators, but I checked its `content.rs` and it emits only the
  Fill/Stroke/FillStroke text modes, and it has no CCITT/JBIG2 image
  constructor. Contributing an invisible mode upstream is an option.
- **Other crates:**
  - `printpdf` 0.13.1 has invisible text but re-encodes images.
  - `lopdf` 0.48 is fine for post-processing and merging.
- **B&W compression:** CCITT G4 (lossless, our own encoder or a crate) or
  JBIG2 *generic/lossless* via [jbig2enc](https://github.com/agl/jbig2enc)
  (Apache; needs Leptonica). **Never lossy JBIG2 symbol mode** — it can
  swap characters.
- Also export hOCR/ALTO and lossless TIFF/PNG with true DPI, for the
  ScanTailor option.

---

## 3. What runs where

| Rate | Work | Budget |
|---|---|---|
| **Preview, 20 fps** | MJPEG decode (1600×1200, or DCT ½-scale); mat segmentation and outline; coarse split; settle and motion metric; sharpness meter; cot chroma key. Palm detector at 5–10 Hz on a worker thread. | ≤ 20 ms/frame on 1–2 cores |
| **Per capture** | Full decode; lens undistort and homography; full-res outline and split; AADD per page plus remap; flat-field and background normalisation; finger masks; deskew and crop; page-number bands; duplicate check; thumbnails with overlays. | ≤ 2 s per spread on CPU (the operator turns a page in ~3–5 s) |
| **Batch** | Full OCR and layout; B&W/colour final renders; book-level margins; PDF; optional heavy models (SAM, MI-GAN/LaMa, DocRes, depth); multi-frame stacking. | Background queue, visible in the status bar |

Every C and B step writes its intermediate result to the page sidecar —
outline polygon, split line with confidence, surface model and mesh,
finger masks, text lines, crop box — so the UI can draw and edit it and
re-run downstream steps only.

---

## 4. Rust plumbing

### Inference: `ort` 2.0.0-rc.15

[pykeio/ort](https://github.com/pykeio/ort), MIT/Apache, binds ONNX
Runtime 1.31.

- **Pin `=2.0.0-rc.15`.** oar-ocr pins the same version, and the rc
  series still breaks APIs.
- **laptop (GTX 1650, sm_75):**
  - Since rc.13, ort ships **only CUDA 13 prebuilt binaries**.
  - CUDA 13 still supports Turing (compute capability 7.5 is the floor)
    and needs driver ≥ 580. The laptop has driver 595 and the CUDA 13.5
    toolkit, so the prebuilt `cuda` feature should work (UNVERIFIED until
    run).
  - 4 GB of VRAM is plenty for these CNNs.
  - OpenVINO EP is an option for the UHD 630.
- **the desktop (AMD):**
  - Use the **MIGraphX EP**. rc.14 notes list x64 Linux prebuilt
    MIGraphX binaries — UNVERIFIED in practice.
  - Fallbacks: the WebGPU EP, or CPU.
  - oar-ocr has no `migraphx` feature, but we register execution
    providers ourselves when we own the session.
- **Design CPU-first:**
  - every model above is ≤ ~0.3 s on CPU;
  - the GPU is acceleration, never a requirement;
  - we must keep running wherever the execution-provider zoo breaks.
- **Pure-Rust fallbacks:**
  - `tract-onnx` 0.23 (MIT/Apache, CPU, good CNN coverage);
  - `rten` 0.28 (MIT/Apache, CPU).
  - Keep the model interface engine-neutral (a tensor in, a tensor out)
    so either can stand in if `ort` packaging hurts on some platform.

### Image I/O and pixel ops (pure Rust)

**JPEG decode, measured on the laptop** (synthetic 6528×4896, Q56, 2.7 MB —
comparable to a video frame):

| Decoder | Full | ½ | ¼ | ⅛ |
|---|---|---|---|---|
| libjpeg-turbo 2.1.5 (via PIL) | **115 ms** | 69 ms | 46 ms | 35 ms |
| OpenCV | 144 ms | 62 ms | 49 ms | — |
| `zune-jpeg` 0.5.15 | **143 ms** | | | |
| `image` 0.25.10 (zune inside) | 147 ms | | | |

- zune-jpeg is within ~25 % of turbo, pure Rust, and is what `image`
  already uses.
- zune-jpeg now has scaled IDCT decoding (`decode_scaled_into`, n/8)
  according to its docs; I haven't benchmarked that.
- The `turbojpeg` crate 1.5.1 needs libturbojpeg **≥ 3.0** through
  pkg-config, but Ubuntu 26.04 ships 2.1.5. It then builds from source,
  which needs CMake **and NASM** — the build failed here without NASM.
- **Recommendation:** `zune-jpeg`, and add turbojpeg only if profiling
  demands it. **Test real UVC MJPEG frames**: they often omit Huffman
  tables (DHT), and whether zune-jpeg supplies the default tables is
  UNVERIFIED.

Other crates:

- **Resize:** [`fast_image_resize`](https://crates.io/crates/fast_image_resize)
  6.2 (SIMD, MIT/Apache).
- **Geometry and filters:** [`imageproc`](https://docs.rs/imageproc/0.27.0)
  0.27 (MIT; rayon). It has Canny, Hough, contours, `min_area_rect`,
  `approximate_polygon_dp`, distance transform, projective `warp`,
  median/bilateral filters, morphology and integral images.
- **Linear algebra and fitting:** `nalgebra` plus our own
  Levenberg–Marquardt for calibration, splines and cylinder fits.
- **GPU pixel ops:** `wgpu` 30 compute shaders on the textures egui
  already holds. Remap, flat-field divide, resize and threshold run
  cross-vendor (Intel, NVIDIA, AMD) without CUDA or ROCm. Do this only
  after the CPU versions are measured to be the bottleneck.

### OpenCV — worth it?

**Not as a shipped dependency.**

- **On the laptop it costs almost nothing.** `libopencv-dev` 4.10 pulls in
  `libopencv-contrib-dev` (ximgproc, xphoto, aruco present). The
  [`opencv`](https://github.com/twistedfall/opencv-rust) crate 0.102 (MIT)
  generates bindings with libclang at build time. Select modules with
  `default-features = false` (`imgproc`, `calib3d`, `photo`, `ximgproc`).
  Build time is UNVERIFIED, reportedly minutes. `libclang-dev` is not
  installed.
- **On Windows and macOS it is the single worst packaging item:**
  vcpkg/brew builds, libclang, ~20 DLLs or dylibs, library-path
  breakage.
- **What it would actually give us:**
  - `remap` and Sauvola (each a few dozen lines to write);
  - `inpaint` (not needed with background fill and MI-GAN);
  - mature contours (`imageproc` has them);
  - **`calib3d` camera calibration and ArUco/ChArUco detection** — the
    only real gap.
- **Plan:**
  - Put OpenCV behind an optional `opencv-ref` Cargo feature, used to
    cross-check our implementations on the laptop.
  - Write lens calibration ourselves: a checkerboard or our own printed
    target, a homography plus radial k1/k2/p1/p2 by Levenberg–Marquardt,
    ~300–500 lines. Distortion is small (keystone 1–2 %), and the target
    is ours.
  - If that slips, ship calibration as a separate tool that may use
    OpenCV.
- **Python + OpenCV + onnxruntime stays fine for `tools/`** and the
  evaluation harness. It's only the product that must be pure Rust plus
  `ort`.

---

## 5. Recommended default stack

| Step | Default | Alternative / later |
|---|---|---|
| Decode | `zune-jpeg` (via `image`) | `turbojpeg` behind a feature |
| Preview outline, split, settle | own classical code on `imageproc` + `fast_image_resize` | DocAligner LCNet ONNX when the classical result has low confidence |
| Calibration | own: lens model, mat homography, white-card flat-field, ppi | OpenCV `calib3d` in a side tool |
| Dewarp | generalised-cylinder model ← outline curves + **AADD** ONNX grid; own full-res remap | UVDoc; text-line refinement; ArbDR; DA V2-S / DA3-S depth prior |
| Illumination | flat-field + background normalisation | DocRes / DocShadow (batch, provenance flagged) |
| Fingers | cot chroma key; MediaPipe palm (OpenCV Zoo ONNX) | EfficientViT-SAM L0 / MobileSAM masks; MI-GAN fill outside text |
| Deskew, crop, margins | own | — |
| B&W | own Sauvola/Wolf on normalised grey | Otsu after normalisation |
| OCR | **Tesseract 5.5.5** (`tesseract-rs`, `swe+eng` best) until beaten | **PP-OCRv6 small/medium** via `oar-ocr` / `ort`; OnnxTR |
| Layout | none at M1 | PP-DocLayout (Apache) |
| Page numbers | band crop + whitelist recognition + book sequence fit | — |
| PDF | `pdf-writer`: JPEG passthrough, invisible glyphless text, CCITT G4 | JBIG2 generic via jbig2enc; krilla if it gains mode 3 |
| Inference | `ort =2.0.0-rc.15`: CPU; CUDA 13 on the laptop; MIGraphX on the desktop | `tract` / `rten` CPU |

Keep a `models/MODELS.toml` manifest listing, for every model: source URL,
code licence, weights licence, training-data note, sha256, input size.
Fetch only from the original publisher, never from mislabelled mirrors.
One example: an `onnx-community` DA3-large repo is tagged Apache although
upstream DA3-LARGE is NC (UNVERIFIED which weights it holds).

---

## 6. Evaluation plan

**Data — build first.**

- **Books:** about 10 books × 10 spreads, chosen to stress the pipeline:
  - a thick hardcover with a deep gutter;
  - a paperback that won't lie flat;
  - glossy art paper (hotspot);
  - yellowed old paper;
  - two-column textbook;
  - dark cloth cover on the black mat;
  - full-bleed images;
  - small type (≤ 8 pt);
  - mostly Swedish, some English.
- **Capture conditions:** each spread at both arm heights (≈ 265 and ≈ 346
  ppi), as a still *and* as a full-res video frame, and with and without
  finger cots.
- **Ground truth:**
  - text from a digital source where possible — [Project
    Runeberg](https://runeberg.org/) has proofread Swedish public-domain
    books; otherwise hand-corrected;
  - hand-annotated outline corners, split line and finger masks for a
    subset;
  - for geometry, the same page pressed flat under glass as the flat
    reference.
- **Public sanity check:** DocUNet, DIR300 and the UVDoc benchmark, to
  confirm our Rust port of AADD/UVDoc reproduces the published numbers
  before we trust it on our data.

**Metrics.**

- **OCR:** CER and WER, per engine and per dewarp method.
- **Text-line straightness:** RMS deviation of word baselines from fitted
  lines, in mm. This is our main geometry metric — it needs no flat
  reference.
- **Local distortion and MS-SSIM** against the flat-under-glass reference.
- **Gutter-width ratio:** the flattened page width divided by the true
  page width.
- **Outline and split:** corner and split-line error in mm, outline IoU,
  and preview jitter (corner standard deviation over a still scene).
- **Fingers:** mask IoU, and the count of text pixels wrongly altered —
  must be 0.
- **Page numbers:** reading accuracy, plus the skip/duplicate detection
  rate and false alarms.
- **Speed:** milliseconds per stage on the laptop CPU, the laptop CUDA and the desktop
  MIGraphX, plus pages per hour end-to-end.

**Order.**

1. **OCR engines on mildly curved pages, dewarp off:** Tesseract `swe+eng`
   vs PP-OCRv6 small/medium vs OnnxTR — CER and seconds per page. This is
   cheap, and it decides the OCR default and how much geometry precision
   matters.
2. **Still vs video frame, and exposure,** by CER. This settles the open
   question in RESEARCH.md.
3. **Dewarp:** none vs outline-cylinder vs AADD vs UVDoc vs AADD +
   text-line refinement (+ ArbDR), by CER and line straightness on the
   gutter-heavy spreads.
4. **Flat-field and normalisation:** on vs off, effect on B&W
   binarisation and CER.
5. **Preview pipeline:** latency and jitter at 20 fps, and whether the
   palm detector keeps up.

Run the harness in Python first (`tools/`, onnxruntime + OpenCV are already
on the laptop), then as a Rust bench binary on the same files, so every
quality claim is tracked from one fixed dataset.

---

## 7. Top 5 risks

1. **Neural dewarp may not generalise to overhead spreads.**
   - AADD and UVDoc learned from mostly synthetic single-page Doc3D, run
     at 488×712, and output an uneditable grid. Deep gutters near the
     spine are exactly where they are weakest.
   - *Mitigation:* the parametric cylinder model is canonical and
     editable; neural output is one input; measure line straightness
     against the flat references.
2. **Weights provenance and licence drift.**
   - DocRes weights have no licence of their own; LaMa's training data is
     Places365; DocAligner's FastViT variants have an unclear licence;
     some HF ONNX mirrors are mislabelled; oar-ocr also loads
     non-permissive models.
   - *Mitigation:* the MODELS manifest with sha256, original publishers
     only, a licence review per model in RESEARCH.md.
3. **`ort` and GPU fragility.**
   - It is a pre-release with API breaks.
   - Prebuilt binaries are CUDA 13 only.
   - ROCm is gone from ONNX Runtime, and MIGraphX packaging is
     unproven.
   - The GTX 1650 has 4 GB.
   - *Mitigation:* CPU-first budgets, an exact version pin, an
     engine-neutral model trait, wgpu for pixel work, tract/rten as
     escape hatches.
4. **A camera image-quality ceiling no algorithm fixes.**
   - Stills are compressed at Q≈38.
   - The LED specular hotspot can clip.
   - ~265 ppi at the default height is marginal for small type and for
     clean B&W.
   - *Mitigation:* our own exposure control, clipping warnings, the lower
     arm (~346 ppi), multi-frame stacking from the video path, all
     measured by CER.
5. **Gutter plus fingers break the simple assumptions.**
   - Fingers cover the page edges the outline model needs.
   - Text in the gutter is foreshortened or hidden.
   - Any inpainting over text fabricates content.
   - *Mitigation:* robust fitting with finger masks, cot chroma key
     first, never inpaint over text (flag and offer Reshoot), and visible
     confidence plus draggable correction for every split and surface.
