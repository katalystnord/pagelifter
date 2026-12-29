# PageLifter — Roadmap

Ordered by what unblocks what. Each item says how we'll know it's done.
Findings go to [RESEARCH.md](RESEARCH.md); the active plan lives in
[CLAUDE.md](CLAUDE.md).

## 0. Groundwork — investigations (need the ScanMax attached)

- [x] **Firmware v131 → v133 first** (done 2026-12-03 via the Windows app; verified on Linux) (2026-11-12: autofocus, edge sharpness,
      colour bleed, over-exposure). Needs the vendor app on Windows or macOS.
      Do this *before* the image-quality baselines below, or they'll be
      measured on firmware we're about to replace. *Done when:* device
      reports v133 and still enumerates as 3590:0410.

- [x] **Scan button — identify** (2026-12-03): HID keyboard interface sends
      `KEY_SPACE`; uvcvideo button device silent. See RESEARCH §2.
- [x] **Scan button — non-root exclusive read** (2026-12-03, verified on the laptop): install
      `packaging/udev/70-pagelifter-scanmax.rules`, read + `EVIOCGRAB` the HID
      node as the normal user. *Done when:* presses reach PageLifter in the
      background and no longer type spaces elsewhere. Fallback with no rule:
      treat Space in the focused window as capture (shown on screen).
- [x] **UVC still-image capture (method 2)** — prototype works on Linux
      (2026-12-03, `tools/uvc-still/`): 6528×4896 in 0.84 s; Q≈38 vs Q≈56 for
      video, but cleaner text thanks to exposure. Remaining: OCR comparison
      on the evaluation set, then pick the default. Original item: — the higher-quality snapshot
      path (request sequence in RESEARCH §3); Linux `uvcvideo` doesn't expose it.
      Prototype via libuvc/libusb (detach uvcvideo), trigger a still, and
      compare against a full-res video frame: JPEG size/quantisation tables,
      noise, sharpness, exposure. *Done when:* we know whether stills are
      better, and by how much — and decide: use it, upstream a kernel patch,
      or ignore it.
- [x] **Focus behaviour** (2026-12-03): lens resets on every stream start;
      AF fails at full res but works at 1080p; manual `focus_absolute` works
      only when set during streaming (~220 at default height). See RESEARCH
      §2 *Focus*. Feeds step 2 (rig calibration stores focus per height).
- [x] **Resolution ladder, in focus** (2026-12-03): 6528 ≈ 5104 in real
      detail; largest sizes compressed hardest (Q≈56). RESEARCH §2.
- [x] **True resolution at default height** (2026-12-03): ≈ 260–269 ppi on
      an A4 page at 6528×4896 (≈ 346 ppi with the arm lower); 1–2 % keystone; shallow depth of field.
      RESEARCH §2. Still open: A3/A2 heights, slanted-edge MTF.
- [x] **Depth of field vs. book curvature** (2026-12-03: one focus value —
      210 — covers a 3 cm hardcover spread; no bracketing needed. RESEARCH §2) — focus units per mm and how much
      of a curved spread one focus value covers. *Done when:* we know whether
      a book needs focus bracketing.
- [ ] **True resolution (remaining)** — shoot a resolution target / slanted-edge chart at
      A3 and A2 heights; find out if 6528×4896 is native or interpolated, and
      the real ppi on the page at each height. *Done when:* we have measured
      ppi per height and the best capture size to use.
- [x] **How full-size stills are taken** (2026-12-03: UVC stills at 6528×4896
      over a 1600×1200 AF preview, no extension-unit traffic needed.
      RESEARCH §3)
- [x] **Extension unit** (2026-12-04: read-only survey — a command
      mailbox, no image controls; never SET. RESEARCH §3)
      Original item: `{46394292-…-3133f9eaaa3b}` — enumerate the 13
      controls (lengths, GET_CUR/MIN/MAX/INFO), see if any map to LED,
      JPEG quality or ISP. *Done when:* each control is documented or marked
      unknown-and-harmless.
- [ ] **Controls sweep** — focus (absolute/auto), exposure, white balance,
      sharpness, power-line frequency: find stable settings for paper under
      the built-in LED. *Done when:* a default profile gives repeatable shots.
- [x] **Capture latency** (2026-12-04): 0.81 s from trigger to a saved
      6528×4896 still, measured in the PageLifter app on the ScanMax.

## 1. Decisions (after groundwork)

- [x] Stack: **Rust + egui** (2026-12-03). See CLAUDE.md → Plan.
- [x] Camera access layer (2026-12-04): our own libusb UVC path
      (`pagelifter-capture`) — live MJPEG 1600×1200 @ 20 fps + in-band still.
- [x] Project page (2026-12-08): `docs/index.html`, for GitHub Pages once
      public. Millimetre-grid look, light and dark; spreads from an
      out-of-copyright carpentry manual shot on the ScanMax; app screenshots
      from `site_screenshots` (PAGELIFTER_SITE_SHOT). Template and build in
      prototypes/site/.
- [x] Public (2026-12-09): repo public, site live on GitHub Pages
      (main, docs/) at katalystnord.github.io/pagelifter.
- [~] Release CI (2026-12-08): `.github/workflows/release.yml` builds
      Linux (AppImage, .deb), macOS (.dmg, Apple silicon, unsigned) and
      Windows (.zip) on each tag v*, or by hand for a test run; packaging
      in `packaging/{linux,macos,windows}`. 2026-12-09: all three build
      (run 48346658636; Ubuntu 24.04 for glibc 2.38, no build cache). Each
      job then runs `packaging/smoke-test.sh`: the packaged program, with
      the source tree's models moved aside, makes the pages of the synthetic
      spread with AI flattening and text reading on. Not yet: a run on a
      real Mac and Windows PC; code signing.
- [x] Command line (2026-12-09): `pagelifter --pages OUT_DIR PHOTO...`
      [--ai] [--text LANGUAGE] [--one-page], `--help`, `--version`; pages
      as the app makes them, without the window (cli.rs; the batch example
      uses it). Windows joins the console it was started from.
- [x] Licence (2026-12-08): GPL-3.0-or-later. LICENSE, THIRD-PARTY.md
      (`tools/third-party.py`), About and licence in the manual (Help),
      licence line under the Help title.
- [ ] Dewarp engine — proposal in docs/processing-stack.md: classical
      page-surface model fed by edges + AADD (UVDoc-based, ONNX) + text
      lines; confirm on the evaluation set.
- [ ] Still vs. video frames as the capture source — decide by OCR on the
      evaluation set (stills: better exposure, harder compression).

## 2. M1 — Book to searchable PDF (first milestone)

- [x] **Step 1 skeleton** (2026-12-04): Cargo workspace, egui window in the
      ui-review layout, light/dark/system theme, live view + sharpness,
      focus Auto/Manual always visible, still capture by button / Space /
      scan button / timer, insert-after and reshoot (old shot kept),
      project folder with JSON sidecars, kittest screenshots in both themes
      (synthetic camera) and an opt-in real-ScanMax test.
- [x] **OCR + searchable PDF, first cut** (2026-12-04): every capture is read
      in the background (PP-OCRv6, Swedish exact on the fixture), its text
      shown in the right panel with an outline overlay on the page, and
      *Export PDF* writes `output/<title>.pdf` (original JPEGs + invisible
      text layer). Page size uses the uncalibrated ≈ 265 ppi.
- [x] **Page detection + flattening + crop, first cut** (2026-12-04,
      `crates/pagelifter-pages`): paper vs. mat, spread split at the spine,
      rotation removed, curved pages flattened as a generalised cylinder
      from their top/bottom edges, each page cropped and saved to
      `captures/NNNN.pages/`. The app shows Flattened / Original (outline,
      generators and spine drawn on the capture); OCR and PDF use the
      flattened pages. Magazine spread: line-angle spread on the bent left
      page 1.10° → 0.22°; 0.5 s detect + 0.1 s per page. Known gaps: camera
      height uncalibrated (H ≈ 450 mm assumed), the page-stack strip at a
      page's outer edge is kept, no live outline yet.
- [x] **Fingers / supports, first cut** (2026-12-04,
      `pagelifter-pages/src/supports.rs`): a finger is found where it
      *crosses the page edge* (an opening cuts it off the paper; its colour
      is learned from the part on the mat and followed into the page), so a
      hand printed in the page is never taken. Edges under a finger are
      bridged; the finger is painted out with the paper colour around it
      (*Paint out fingers*, Pages section, on by default) and outlined in
      Original. Verified on synthetic shots and on the real magazine with
      no hands (0 found); **real hands / finger cots still to be shot**.
- [x] **Parity test against Joyusing Scanner Pro** (2026-12-06): their
      raw shots (Original mode) through PageLifter (`examples/batch`), side
      by side with their Book-mode pages. Found and fixed: whole bare
      hands, wider than the finger opening, stayed as paper and tilted the
      spread 12° (now found by skin that runs off the photo,
      `supports::hands`); cots washed out by the lamp were missed (cot
      saturation bar 100 → 60). Theirs left cots on 4 of 6 cot shots, cut
      letters at the spine and bent text near fingers; ours cleaned all cot
      shots. The 1354 magazine cover in Auto came out as a wide strip: fixed
      2026-12-07 (see *A picture printed to the edge*).
- [x] **Cloth cover over a page's edge** (2026-12-06): where a book's
      cloth cover lay over part of the page's top edge, the edge stepped
      down there and the header text bent ("KITCHEN CRAFTS", p. 227). The
      edge now runs on without the step and the crop is taken in by it
      (≈ 2 mm of top margin on such pages), so no cloth shows. Checked on
      the parity shots and our own, with and without AI flattening.
- [x] **A page edge is one smooth curve** (2026-12-06): the traced edge
      wobbled by ≈ 1 mm along a cloth cover's ragged seam (2117/0025,
      pp. 242–243), and the outline and the text with it. Each page's top
      and bottom is now a robust cubic B-spline (5 pieces, closer toward
      the spine; 3 for a single page), corners kept as traced, set inside
      80 % of the trace. Kept as traced where it misses by > 3 px (two
      pages taken for one). Open: within ≈ 5 cm of the spine a wave the
      size of the gutter's dip is still followed.
- [x] **Outline corners always on show** (2026-12-07): the four corner
      handles were hidden behind Edit outline (David did not find them);
      now always shown in Original, the first one labelled, as the spine
      is. Edit outline adds the edge-middle handles.
- [x] **Level text lines** (2026-12-07, David's idea: "very seldom is
      text not printed in straight lines"): after the flattening (and AI
      flattening), PP-OCRv6's detector finds each long line's centre (the
      probability-weighted middle of each column); one smooth vertical
      shift (a cubic B-spline surface, each line free in height, Huber
      weights, lines that miss by > 4 px dropped) makes them level, faded
      out above the first and below the last line so the crop edges stay.
      On the 24 parity pages (no AI) the lines' RMS distance from level,
      measured again on the result: 1.2–3.1 px → 0.6–0.9 px; ≈ 0.8 s per
      page on CPU. On by default; *Level text lines* in the Pages card.
      Then (same day) per page: TURNED to the text block first when its
      lines agree on an angle (0.1–4°; text sits up to 0.9° turned against
      the paper on our shots), corners filled with the paper colour; and a
      SIDEWAYS shift that makes text column sides upright (line starts /
      justified ends on a near-upright line, ≥ 6 lines within 3 px) —
      ScanTailor's column-sides idea. Column lean on the parity pages
      0.6–2.4° → ≤ 0.3° (p. 221's caption column 1.4–2.4° → 0.1°); on our
      own shots mostly ≤ 0.2°. Studied page-dewarp (MIT) and ScanTailor
      (GPL, ideas only): prototypes/dewarp-study/NOTES.md.
- [ ] **Camera calibration** (in progress). Measured 2026-12-04 on a flat
      magazine cover: the camera is tilted ≈ 2–3° (−2.4 % apparent height
      across the cover), which the flattening misread as page lift. Plan,
      one visible screen: (1) empty mat → background model, moved-rig
      check, mat removal for any object; (2) flat sheet → tilt
      homography (+ flat-field if plain white); (3) printed grid → lens
      distortion, true mm, camera height (sheet on a known thickness).
      - [x] Printable A4 dot-grid sheet (`pagelifter_core::calib::A4`, drawn
            by `pagelifter_export::calibration_sheet`, 100 mm check bars),
            saved from the always-visible *Camera calibration* section.
      - [x] Tilt + true scale from the sheet (`pagelifter_pages::calib`):
            dots found and numbered from the L markers, one homography
            fitted jointly over any number of shots (sheet moved between
            them), *Measure sheet* → *Use this calibration* in the app,
            stored in `camera-calibration.json` beside the projects.
            Detection and flattening work in the rectified frame and read
            the raw capture through it in one pass; page ppi becomes the
            measured one. Real rig 2026-12-04: 347 ppi, scale −6.4 %
            across / −1.5 % down, fit 0.36 mm rms over 3 shots.
      - [x] One calibration per camera height (the arm stops anywhere):
            named, listed and picked in *Settings* (gear, top right; the
            *Calibration: …* button in the bottom bar opens it too),
            stored in `~/.config/pagelifter/calibrations.json` (earlier files
            beside the projects are taken over on first start).
      - [x] Settings card (folds down from the gear): theme, text language,
            calibrations; everything remembered between runs in
            `~/.config/pagelifter/settings.json` (theme, profile, language,
            paint-out, trigger, timer, focus).
      - [x] Each page keeps the calibration it was taken with (changeable
            per page, "also the pages after it"); switching calibration
            only affects new captures.
      - [x] Warnings that a calibration is off: *Check with the sheet*
            (Settings) measures the sheet with every saved calibration and
            says which fits the camera now (real rig: the wrong height is
            23–31 % off, the right one < 0.5 %); and while scanning, a page
            > 6 % taller or shorter than the pages before it is flagged on
            the page and in the bottom bar. (Autofocus position cannot tell
            the heights apart: 240 at both.)
      - [x] Page-shape sheet (2026-12-07): an A4 millimetre grid,
            bold centimetre lines, every square labelled "col,row"
            (`pagelifter_core::calib::GRID_A4`, `pagelifter_export::grid_sheet`,
            *Save page-shape sheet (PDF)* in the Calibration card). Laid into a
            book as a page, it is the ground truth for the 3D page model:
            squeeze near the spine, column lean and bend after flattening.
      - [x] Read the page-shape sheet (`pagelifter_pages::read_grid`,
            `examples/gridcheck`): finds the bold centimetre lines on a
            flattened page (strips 5 mm tall, linked; text rows rejected by
            strength and spacing) and reports lean, bend and every 1 cm gap
            in mm. Rendered sheet: all 49 lines, gaps 10.0 ± 0.1 mm.
      - [x] Show the sheet's reading in the app (2026-12-08): *Read the
            page-shape sheet* in the Pages card reads every flattened page
            of the shot (lines both ways needed: text rows alone gave 6
            false level lines) and says lines found, lean, bend, gaps and
            off-square. grid-02: 19 + 25 lines, off square 0.7°, as
            measured by hand.
      - [x] Empty-mat reference: notice a moved camera without the sheet
            (2026-12-10, `pagelifter_pages::moved`, app `matwatch`). Every
            10 s a live frame is compared with the empty mat: detail = the
            gradient of ln(brightness + 16) less its broad blur (light's slow
            fall and near-black noise left out); scale 0.85–1.15 and shift
            ±10 % searched coarse (128 px) then fine (256 px) by gradient
            correlation; > 3 % of the view off by > 25 % after aligning = not
            empty (skipped). Moved: > 1.5 % scale or > 2 % shift; a notice
            once, the Mat card's line meanwhile. Needs fixed detail both
            ways (structure tensor λmin/λmax ≥ 0.1 over ≥ 0.5 % of the view).
            Synthetic desk: same view in 80 % light = same; 5 % closer read
            as 1.05 (±0.006); pushed 72/−40 px read within 0.4 %; a book on
            it = not empty. The ScanMax's real empty mat (examined
            2026-12-08: fills the frame, edges at noise level, only the
            lamp's pool, which moves with the head) has no fixed detail: the
            card says a move cannot be seen there and points to *Check with
            the sheet*; the page-height warning (> 6 %) stays. ⚑ Not yet
            tried on a real webcam over a desk.
      - [ ] Empty mat (background, moved-rig check, mat removal), white
            sheet flat-field, lens distortion (sheet under glass), camera
            height (sheet on a known thickness).
- [ ] **Evaluation set** — 10–20 real spreads (Swedish + English, matte and
      glossy, curved gutters) with ground-truth text; metrics per
      docs/processing-stack.md §6.

Live preview → capture (button / auto page-turn) → page detect + spread
split → flatten → crop/deskew → page queue → OCR → searchable PDF.
*Done when:* a real book goes to one clean, searchable PDF as fast as pages
can be turned, with seconds-per-spread and OCR accuracy measured.

- [x] **Page tools** (2026-12-04): *Crop* in Page view (drag edges,
      corners or the whole crop; size shown in mm; the live inset steps
      aside), crops kept per flattened page as fractions and applied at
      export (image and text layer cut together, nothing re-processed);
      *Set as reference* / *Crop to reference* / *Crop every page to the
      reference* in the Pages section; the reference size drawn as a
      dashed outline on the other pages (*Reference outline*).

- [x] **Ruler overlay** (2026-12-04): a mm grid on the mat seen through the
      camera calibration (perspective-correct, 0 at the view's top-left),
      rulers along the top and left with the cursor marked, the cursor's
      position in mm, and *Measure* (drag to measure, next to the zoom
      controls). Live view and Original; on/off in Settings (needs a
      calibration). Exact at mat level only — a page on a book reads larger.

- [x] **AI flattening** (2026-12-05): AADD (MIT code + weights, official
      ONNX, `models/aadd`) refines each page after the edge-based
      flattening — the page set on a 4 % dark border so the model sees its
      edges, the grid sampled out to the page's own size so the true size
      is kept (`crates/pagelifter-ai`). On a real curved book: max line tilt
      1.35° → 0.88° / 1.01° → 0.67°, line bend 5.2 → 3.8 % / 2.7 → 2.4 %
      of line height, OCR confidence unchanged; ≈ 0.5 s per page on CPU. Fed edge-to-edge, AADD
      stretched the text block over the margins; on the raw crop it lost
      the true size. Off by default; *AI flattening* in Settings and in
      each page's Pages section.

- [x] **Projects: open and crash recovery** (2026-12-05): *Open…* lists
      the projects (title, pages, last change); the last project opens
      again at start; a running marker in the config folder tells an
      unexpected stop, said in a notice that stays until closed; shots on
      disk but missing from project.json (a stop between the two writes)
      are put back; project.json is flushed to disk before its atomic
      rename.

- [x] **Empty mat and taught holders** (2026-12-05): Settings → Mat and
      holders. *Measure empty mat* keeps the bare mat at detection size,
      per calibration (`config/mats/<id>.png`); *Teach holders* finds
      whatever differs from it and learns each piece's YCbCr colour
      clusters and area (`holders.json`). In processing, taught chromatic
      colours join each finger's learned ones, and taught holders lying
      wholly on the page are found by colour (z² < 9, closer than paper)
      and size (0.15–3× taught, ≥ 6×6 mm), then painted out like fingers.
      ⚑ The empty mat showed the mat is NOT lit like paper (mat falls ≈ 4×
      to the right edge, paper on it only ≈ 10 %): a mat-based flat-field
      would over-brighten pages, so none is applied.
- [ ] **Any camera** (David 2026-12-07: "agnostic to which camera it is
      using, including just a regular webcam pointed downwards").
      - [x] Webcams and document cameras through Video4Linux2
            (`pagelifter-capture` webcam.rs, `v4l` crate, MIT; building
            needs libclang): largest Motion-JPEG size, else YUYV encoded
            to JPEG; a shot is the next whole frame after the press.
            Focus through the standard V4L2 controls when present
            (queried by id: `query_controls` panics on unknown types).
            Laptop camera: 1280 × 720 at 18 fps, still in 0.5 s.
      - [x] Camera menu in the top bar (every camera found, its size; the
            choice remembered in settings.json); Focus shows only what the
            camera has (Auto / Manual with its own range / "fixed").
      - [x] Pipeline at any size: detection shrink from the width (largest
            of 1–4 leaving ≥ 800 px: the ScanMax keeps 4), uncalibrated
            scale from a ≈ 62 cm view, camera height as 0.72 × the view's
            width (the ScanMax's, and a ≈ 70° webcam's). A ScanMax shot
            shrunk to 1280 and 1920 px: pages, spine, hand found, flat.
      - [x] High-resolution cameras: the live view is shrunk by a whole
            factor to ≤ 2048 px for the screen (a full 8K texture could
            exceed the graphics card's limit; sharpness still measured on
            the full-size centre), and detection's shrink grows past 4
            above 6528 px (8K → 5, 12000 px → 8), so it always works at
            800–1632 px across. (zune-jpeg 0.5.15 ignores the reduced-
            size decode option, so frames are decoded in full.)
      - [x] Tried: Elgato Facecam MK.2, 1920 × 1080 max, fixed focus,
            mounted above the book: spread found, turned, split and
            flattened; ≈ 2.5 px/mm on the page (76 cm view), text barely
            readable — resolution, not the method, is the limit.
      - [x] Shots at full size for any camera: up to 4K it streams at its
            largest size (shot instant); above that the live view runs at
            the largest same-shaped size ≤ 3840 px and a shot switches to
            the full size for one frame, waiting for the exposure to settle
            (two frames within 3 % brightness; the first frames after the
            switch come out dark: 9 vs 100). Laptop camera forced to switch
            (640 × 360 live, 1280 × 720 shot): 1.7 s per shot, brightness
            right. (A UVC still mode LARGER than the video sizes needs the
            libusb path, as the ScanMax's — none at hand to test.)
      - [x] Calibrations and the empty-mat reference per camera
            (2026-12-08): each calibration records its camera; choosing a
            camera picks the one last used with it (or none), the others
            are listed under *Measured with other cameras*; the empty mat
            follows the calibration (uncalibrated: one per camera, the
            ScanMax keeps `none.png`). Older calibrations, without a
            camera, are offered for every camera.
      - [ ] Try David's second camera; a camera-height field for cameras
            with a much wider or narrower view.
      - [~] Windows and macOS cameras (2026-12-08): `webcam_os.rs`, through
            nokhwa (Apache-2.0) on AVFoundation / Media Foundation, the
            largest size, MJPEG passed on as it comes; focus control when
            the camera has one (back to Auto opens it afresh). Linux keeps
            Video4Linux2, evdev and the USB still driver, now built only
            there. Compiles for Windows here; not yet run on either system.

## 3. M2 — Quality

Finger removal (finger cots), blank-page drop, black-border / background
cleanup, colour / B&W / grey modes, per-page re-shoot and reorder, manual
correction of every automatic step (visible, not hidden).

- [x] **Same size for every page** (2026-12-08). Five spreads of one book
      came out 2203–2412 px wide and 3236–3291 tall: the open book lifts
      its pages by its thickness, which changes through the book, and the
      width unrolled from the curl varies. Outline and spine were right on
      all five (checked at full size). `book_size`: the book's height is
      the median page height; each page is scaled by its height to it and
      set into the widest page's width by its outer edge (nothing cut; a
      narrower page gets gutter margin in its own paper's level, tint and
      grain, its shadowed edge band lifted). A page > 8 % off is left as
      made and counted. Page view and export alike; Crop card switch, on
      by default. All ten pages now 2397 × 3262.
- [x] **Spine in a book lying flat** (2026-12-08): with no dip at the fold
      the spine went to the first column of text (synthetic spread: pages
      1116 / 944 px). The fold's darkness is now the paper's (a column's
      light quarter, print not counted), and without a dip it alone places
      the spine (now 1020 / 1040). A/B on 21 real shots: spines within
      4–16 px, all on the fold.
- [x] **Same size: Line up the text** (2026-12-10; Crop card, under Same
      size, on by default). With the text read, each framed page is moved
      so its block's top meets the book's median top (a block < 90 % of the
      usual height by its nearer end: chapter openings keep their foot) and
      its left edge meets the median left edge of its side's pages (left
      edges: lines start there however short they end); a block more than
      15 % wider or narrower than usual is moved up/down only. At most 8 mm,
      print kept 3 mm inside, ≥ 3 pages with text. Measured with
      `examples/book` (print position in the book's page, by outer edge →
      by text): carpentry book, 10 pages: outer margin range 11.3 → 1.6 mm,
      top 4.0 → 0.0; Kitchen Crafts (side notes, pictures), 24 pages: outer
      median deviation 1.19 → 0.17 mm, top range 4.6 → 1.6 (four pages of
      another layout, > 8 mm off, left alone). Lining up block *centres*
      was tried first: it moved p. 220 (a narrower picture column) 5.9 mm
      the wrong way.
- [x] **Add photos** (2026-12-08): photos from any camera or phone (JPEG,
      PNG), or a folder of them, by **Add photos…** in the top bar (the
      system's file dialog, rfd) or dropped on the window; name order with
      numbers counted; EXIF orientation applied (an upright JPEG kept byte
      for byte); each a shot (trigger Photo, uncalibrated), made like any.
- [x] **A book on a table** (2026-12-08): when the frame's border is light
      (median ≥ 80), paper = the largest region of colours rare around the
      border (16³ RGB histogram, spread ±1 bin), or brighter/darker than
      nearly all of it (0.5/99.5 percentiles ± 10, so a side-lit ramp is
      covered); the surface's own colours are never a hand (light wood is
      skin-coloured). The dark-mat path is unchanged (22 shots identical).
      Synthetic: wood, mid-grey ramp, blue cloth found as on the mat.
- [x] **The text as a second witness** (2026-12-29, David's idea): text lines
      are found on the whole capture, knowing nothing of the paper. More than
      10 % of them outside the paper found is a doubt: the model is asked, and
      where it and the colors disagree the text can veto the model. Still
      outside: said on the Pages card. 28 shots: pages unchanged and no false
      alarm; with the model switched off it catches 3 of the 6 glare shots
      (43 to 61 % outside), the other 3 hold all the text and some table too.
      About 1.6 s a shot. Not yet: the gap between text blocks for the spine.
- [x] **Pages without text** (2026-12-29): drawings, photos, blank pages. No
      text is no opinion (fewer than 3 lines are ignored; the wood tables
      gave none), so color and the model carry it alone. Checked by blanking
      the print from 11 real shots: 3 of the 6 with lamp glare still had
      table along the top edge, because the model was only heard below 85 %
      overlap. It is now also heard when a solid piece over 6 % of the book
      lies where it sees none. All 11 found; the 28 printed shots unchanged.
      Still wanted: real shots of a book of drawings. ⚑ The spine from the
      gap in the text must stay a hint beside the shadow, never the only way.
- [x] **Photos in a book painted out as taught holders** (2026-12-29, in 0.8.0
      and 0.9.0): a taught holder's shaded side is a color of its own to the
      finder, and an orange one's is brown, so wood in 4 photos of 11 shots
      had holes. A patch wholly on the page now needs 5 % of the holder's
      most vivid color too (wood: 0.00 on every shot). Also: a dark table of
      its own color is known as such, so the page's blurred edge is no longer
      taken for fingers.
- [x] **The book pointed out by a model when in doubt** (2026-12-29, David's
      idea): a lamp's reflection on a wooden table, white like paper and
      touching the book, was taken for the page in 6 of 6 shots (0.8.0 and
      0.9.0): one page of two, table in it, wood as "fingers". SAM 2.1, already
      shipped for the finger cots, is asked for the thing round the middle of
      the picture (4 points; one point alone often gave one page). Its mask
      is rough (≈ 5 px at detection scale), so it only says where; the edge
      is still traced by hue, at most 2 px beyond it. Asked only when the
      first look is no page's shape (≈ 3 s), and it overrules only where the
      two overlap by less than 85 %: hands also leave a doubt, and SAM leaves
      them out. All 6 shots right, a cover's cast shadow no longer included,
      17 older shots (dark mat, hands, cots) unchanged to the pixel.
      PlotTracer's own models find figures and markers, not books.
- [x] **Shaded paper on pale wood** (2026-12-29, "Nordiska träslag" on pale
      laminate, 5 real shots): the gutter's shadow and a table's gray bars
      were as bright as the wood, counted as table, and cut the spread in
      two; only one page was kept (3 of 3 spreads wrong). The first look now
      only teaches what paper looks like; pixels are judged by hue (R against
      B, G against both, as shares of brightness; 48 × 48 × 8 histogram,
      3 rounds, `paper.rs`), kept only when the result is nearly convex.
      Lamp streaks under ≈ 16 mm are cut off. All 3 spreads right, the one on
      bamboo unchanged (within 7 px). When the first look finds next to
      nothing (a dark cover), the middle of the picture is the lesson and the
      book a rectangle.
- [x] **The outline corrected as a draft** (2026-12-29): moves are drawn at
      once, pages made on **Make the pages**; corners not put are looked for
      again from those that are (`refind`: the shape whose corners lie within
      3.5 % of the view of those put).
- [x] **Where a project is saved** (2026-12-29): the Save menu shows the
      folder; rename, move, copy, and a folder of choice for new projects.
      A move across disks removes the original only after every file is
      copied in full.
- [x] **A stalled camera starts again** (2026-12-29): with the computer busy
      every USB transfer could be dropped, and the live view stood still
      without a word. No frame for 3 s: the stream is opened again, up to 5
      times. ⚑ Not yet seen to recover on the real camera.
- [x] **Paper the table's own colour** (2026-12-10; white on white, grey
      on grey). When the paper between the print is a colour common round
      the frame's border and inside its brightness band, the colour test
      has found only the print; the page is then found by its edge
      (`by_edges`): gradient above twice the border's own 95th percentile
      is a wall, walls widened 2 px to bridge gaps, the surface flooded in
      from the border, the rest (largest piece, holes filled) eroded 2 px
      back to the edge. Synthetic spread (paper 236/234/229 on a 237/236/232
      table, ±3 grain, 14 px shadow on two sides, 4 px cut line on the
      others, the fold): pages within 8 px of the same spread on the mat
      (were 4 px tall); light-grey table alike. Dark mat, wood and grey
      ramp unchanged. ⚑ Synthetic only: check on real photos, lit from
      straight above too (no shadow, only the cut line).
- [x] **HEIC photos** (2026-12-10; an iPhone's default, some other phones
      too): read in pure Rust, no libheif. **zune-heic** (MIT/Apache/Zlib)
      decodes them, Apple's hardware decoder off so every system gives the
      same pixels; **heifer** (MIT/Apache) only for what zune refuses
      (10-bit HEVC, rotation by an `iden` item). Saved as JPEG q95 like a
      PNG; the file's own turn/mirror/crop applied (not EXIF). Chosen by
      measurement against libheif 1.23.7 on 4 iPhone-style 512-tile grids
      and the Nokia conformance set: see RESEARCH.md. The command line
      reads them too, and now turns marked JPEGs upright as the app does
      (it used to open them as stored); its p1.txt… only with --text.
      HEIF image *sequences* (bursts) are not read.
- [x] **No camera** (2026-12-08): with none found, nothing is opened (it
      used to try the ScanMax and show its USB error); the live area says
      No camera found with an Add photos… button, the top bar's dot is grey,
      the status pill and the empty-strip hint point to Add photos.
- [x] **Faster finger removal** (2026-12-08): a piece of the mask wholly
      inside a larger piece's LaMa window is filled in the same pass (each
      pass 2–3.5 s whatever the hole's size); 0020: 3 passes → 2, 22 → 19 s.
      PAGELIFTER_TIMING=1 prints each step's time. Measured per spread (CPU):
      levelling by the lines 2.3 s, find + flatten 1.4, AI flattening 1.1,
      SAM encoder 2.9, LaMa 3.5 a pass.
      Tried and left (2026-12-08): the text-line detector for levelling at
      2000 or 2600 px instead of full size saves ≈ 0.8 s a spread, but the
      lines come out ±0.1 px more or less level by page (oldbook-04 p1 tilt
      0.87 → 1.01): not worth it. The rest is model time (SAM, LaMa).
      Threads (2026-12-09, i7-9750H laptop, a dpkg run alongside): ONNX
      Runtime's default ≈ 12 threads ≈ 6; 3 threads came out 7 % faster (the
      laptop throttles when hot). Machine-specific: left at the default.

## 3b. Book intelligence and voice

Page-number reading with skip/duplicate warnings during scanning,
book-wide consistent size and margins.

- [x] **Voice capture** (2026-12-05): say "scan" and it captures
      (`crates/pagelifter-voice`). The ScanMax's own microphone ("Usb
      Camera", untouched by our UVC layer, which claims only the video
      interfaces) or one chosen in Settings; sherpa-onnx keyword spotting
      on the computer with its 3.3 M English KWS model (`models/kws-en`,
      Apache-2.0; GigaSpeech training audio is research-only — noted in
      its NOTICE). *Voice* toggle in the bottom bar with a sound-level
      bar, "Say “scan”" and the hint on the Capture button; captures are
      recorded as Voice. A general LibriSpeech streaming recogniser used
      as a spotter found 3 of 8 phrases vs 3 of 3, so the KWS model.
      ⚑ sherpa-onnx is linked as a shared library: its static build puts
      ONNX Runtime 1.28 into the binary, replacing the 1.31 `ort` needs.

- [x] **Page numbers and upside-down pages** (2026-12-05). The printed
      page number is read from each page's text (digits alone in the top or
      bottom 12 %, standing alone first, then at a running header's end).
      It is believed only when a page within 3 agrees in sequence, so header
      years and misreads give no false alarms. Gaps ("page 23 seems to be
      missing") and repeats ("page 15 appears twice") show in the bottom bar
      as "Page numbers: N to check". Each entry opens its page; the Pages
      section shows each page's number (`app/src/pagenum.rs`).
      Orientation uses PP-LCNet_x1_0_doc_ori (Apache-2.0, 6.8 MB,
      `models/doc-ori`). Pages it is ≥ 0.85 sure are upside down are turned.
      Sideways pages are only reported, since books print wide tables that
      way. ENGINE gained "doc-ori", so existing pages are processed again.
      Kittest `page_numbers_and_upside_down_pages` (pages 21, 22 shot upside
      down, 24, 25).
- [x] **Glare, blurred-text and blank-page checks** (2026-12-05,
      `pagelifter-pages/src/check.rs`). Every page is checked after reading.
      Problems join the page-number ones in one bottom-bar list, **Pages to
      check: N**, each entry opening its page.
      - Glare: steps 1–3 of the glare study's band detector, plus "a veil
        over dark content": inside < 100, with a darker side. It finds 4 of 4
        real glossy pages and 0 of 4 plain ones (a printed scale bar beside
        the mat was the false hit it removes), ≈ 0.3 s per page.
        ⚑ Fitted on 8 pages; widen the set.
      - Blur: edge steepness over ink contrast in word boxes. Real pages read
        0.40–0.42; σ 1.5 / 3 / 5 blurs read 0.30 / 0.17 / 0.10; the warning
        is below 0.25. OCR confidence was no use: still 0.97 at σ 3.
      - Blank: no words and < 0.2 % ink. Settings → PDF → "Leave blank
        pages out" (off by default).

- [x] **Page look** (2026-12-05, `pagelifter-pages/src/look.rs`).
      - *Whiter paper* divides out the paper, measured from the paper
        between the print: a local maximum at 1/8 size, smoothed.
        Where the local maximum is under 0.7 of the page's paper level (a
        picture), the paper around it is used instead (normalised
        convolution), so pictures get only the white point and are never
        brightened on their own.
      - *Colour / Grey / Black and white*; black and white is Sauvola
        (k 0.2, window ≈ 1/45 of the short side).
      - Text is read from the colour master. The look is made after it,
        and `pN.master.jpg` is kept when a look is set.
      - The stamp ends in `#look=…`. A cached result differing only there
        is remade from the masters, without OCR (≈ 0.3 s per page).
      - Grey pages stay one channel into the PDF (DeviceGray).
        `write_with_encoder`, not `encode_image`, which went through RGBA.
      - Kittest `page_look_black_and_white`.

- [x] **Auto page turn** (2026-12-05, `app/src/autoturn.rs`): the live
      view at 160×120 grey. Movement (> 3 % of pixels changed since the last
      capture) starts a turn. Frames under 0.4 % change for 0.7 s settle it.
      It captures if the movement swept ≥ 20 % of the view or the view
      changed > 1 %, and paper is in view (≥ 10 % bright).
      ⚑ It does not require the new page to look different: plain-text
      neighbours look the same at this size; repeats are caught by the
      page-number check. The synthetic camera's live view now shows the
      test's still, so swapping it is a page turn. Kittest
      `auto_page_turn_captures_a_turned_page`; 5 unit tests.
      ⚑ Thresholds are from synthetic views only: tune on the ScanMax.

- [x] **Reorder pages** (2026-12-05): `Project::move_to(ids, to)` moves a
      block and saves it. In All pages: ‹ Move earlier / Move later › /
      "to page N" + Move, with a status flash. The page-number check now
      also finds two swapped neighbours (…p, p+2, p+1, p+3…), which
      exact-sequence voting could not believe.
- [x] **Remove specks** (2026-12-05, a page-look option): a dark mark
      (> 60 below local paper) of ≤ 0.8 mm, with no other ink within 2.5 mm,
      on plain paper (≥ 0.8 × paper level, spread ≤ 15 grey levels), not
      at the page edge, is filled with the paper colour. On the real pages
      it first took 34 dots of photo grain; with the plain-paper test, none.
      Kittest `reorder_pages_and_remove_specks`.

- [x] **Book-wide consistent margins** (2026-12-05, `app/src/margins.rs`):
      *Line up the text with the reference* (Pages section, on by default).
      Cropping to the reference places each page by its text block (lines
      read with ≥ 0.6 confidence): block centre matched across (mirrored
      on facing pages, by book order), top matched down — or the foot,
      when the block is < 90 % of the reference's height and its foot is
      nearer (chapter openings). Clamped to the page. ⚑ Tested on
      synthetic pages only: check on a real book.

- [x] **Clean edges** (2026-12-05, a page-look option,
      `look::clean_edges`): per row/column from each edge, a run of dark
      (< 0.6 paper) grey (RGB spread ≤ 40) pixels, under 15 mm / a tenth of
      the page, ending in a step up of ≥ 0.25 paper within 3 mm (page-stack
      lines may come first). Kept where the width holds (±1 mm of the 5 mm
      median on ≥ 60 % of lines over 20 mm), filled with the page's paper
      colour; twice round, for corners. On the real pages: mat strips gone,
      the photos, a sky vignette and another page's red print untouched.

- [x] **Turn by hand** (2026-12-05): Turn left / Turn round / Turn
      right per page in the Pages section, and Automatic to hand back.
      Stored per page in project.json (`Capture::turns`), part of the stamp
      (`#turn=1:90`), applied in place of the doc-ori turn; the page's crop
      is dropped. First of the M2 "manual correction of every automatic
      step" items.

- [x] **Spine by hand** (2026-12-05): drag the green spine line in
      Original (sideways only, across the spread); the share across the
      spread is stored (`Capture::spine`, stamp `#spine=…`) and
      `pagelifter_pages::detect_at` splits there (kept 10–90 %);
      `Spread::spine_fraction` maps a capture point back (through the
      calibration's new `Rectify::from_raw`). Automatic in the Pages section.
- [x] **Outline by hand** (2026-12-05): *Edit outline* (Page view bar,
      Original) shows 8 handles; a drag becomes an `OutlineEdit` (outer
      edges sideways; top / bottom edge moved at each end, linear between,
      in capture px in the spread's frame via `Spread::work_delta`), stored
      per capture and applied by `detect_corrected` to the traced edges
      (kept curves; held level past the old outer edges). Automatic in the
      Pages section, also when a correction makes detection fail. With
      this, every automatic step (outline, spine, turn, fingers, blank
      pages) can be corrected on screen.
- [x] **Layout: what goes in on the left, what comes out on the right**
      (2026-12-05, David). A rail at the page area's left (Calibration,
      Mat, Pages, Crop, Text, Capture; keys 1–6; a dot when a card has
      something to look at) folds out a card per step of reading a capture
      — the automatic result and the corrections by hand in the same card.
      The Crop card *is* the crop tool (handles while it is open). The right
      panel is the output: the finished pages at the top (live while the
      image is corrected), page numbers and warnings, Clean-up (fingers;
      where the AI model choice will go), Output, Image (brightness,
      contrast, saturation, sharpness and the look) and the text read.
      Settings keeps only the program (theme, ruler, voice). (The project
      Profile has since given way to a split per shot, below.) Next: walk
      it with David's hands; then the workflow lessons from other scanner
      software (scope "this / following / all pages", a check-before-you-
      close-the-book gate, manual corrections never overwritten).
- [x] **Splitting decided per shot, remaking visible** (2026-12-06, David:
      the workflow "relies on you knowing what to start with, making all the
      right choices from the first try, and not really changing your
      mind"). The project Profile (top bar) is gone. Each shot has its own
      split — Automatic (default) / Two pages / One page / As shot — in the
      Pages card and the Page view bar; Automatic decides by the paper's
      aspect as found (> 1.05 : 1 ⇒ two pages), before any outline
      correction, so dragging the outline never changes the page count. On
      all 19 of David's real captures it was right, including the magazine
      covers (one page) and a calibration-sheet project that the Book
      spread profile had cut in two. Scope: this shot / later shots / every shot, with
      "New shots: …" always shown; a changed split drops the shot's crops
      and hand turns. Output keeps Separate pages / Whole spread (for
      two-page shots). Remaking stays automatic but is visible: a dot and
      "making… / waiting / failed" on each thumbnail, and "Making pages:
      N of M done" under Follow newest.
- [x] **All pages shows the pages made; right-click on shots; live tile**
      (2026-12-06, David's review of the redesign). All pages tiles show
      what each shot became (flattened pages side by side, mipmapped
      previews), "Shot N · pages a–b", with Show: Pages made / Photos; no
      live inset there any more. Right-click on a strip or grid shot: Open,
      Reshoot, Move earlier / later, Pages in this shot, Show in folder,
      Remove (the selection in All pages). The strip ends with the live
      camera, outlined green and marked LIVE. The open-project notice no
      longer covers the mode bar (it sits below it; the grid moves down).
      Still open: drag-and-drop reordering.
- [x] **Corners and spine ends put one at a time** (2026-12-07). The
      outline's corners and the spine's two ends each move on their own and
      are kept where they were let go (capture px as shot: `OutlineEdit`
      corners, `SpineEdit::Ends`), not as moves of what was found — the old
      moves were added to an edge found elsewhere, and a corner dropped on
      the page's corner landed far below it. Sides and spine may lie at a
      slant: each page is split along the top edge and the bottom edge
      separately, and flattened along slanted generators. Outlines kept the
      old way are found again; a spine put the old way is kept.
- [x] **The spread's angle from its better side** (2026-12-07). When the
      left and right sides disagree by > 1.5°, the side with more of its
      edge seen is taken (an orange cover taken for a holder left 81 rows
      at 11° against 472 at 2°: the spread was turned 6.7°, the spine and
      corners drawn at that slant). Batch example uses the app's
      calibration and taught holders.
- [x] **Correcting by hand, smoother** (2026-12-07): a ×4 magnifier over
      the corner or spine end being dragged; the outline and spine let go
      stay on show (dashed, "Making the pages again…") while the pages are
      remade, with the busy pointer (CursorIcon::Progress) over the photo;
      **Undo correction** in the Page view bar takes corrections back one
      at a time (kept for the session).
- [x] **A cover strip is not a taught holder** (2026-12-07): holders learn
      their length; a piece in a holder's colour more than 1.5 × its length
      (or 4.5 × √area for holders taught before) is left alone. On 28 shots
      it dropped 7 finds, all 5–13 mm × 190–225 mm strips along a page's
      side (orange cover, page-stack edge); every cot is still found.
- [x] **A thick book's page stack** (2026-12-07): the stack search looks
      up to 520 full px (a fifth of the page) in from the outline, not 260:
      on 0026–0028 the stack, the later pages fanned out past it and the
      cover ran 37 mm in, and stayed on the right page. Over 28 shots only
      those 3 and a calibration sheet (now 206 mm wide, was 229) change by
      more than 1 %.
- [x] **A page held up toward the camera** (2026-12-07): b2117-0012/13/14
      came out as one page in Auto. The near page, held up, looks 1.5×
      taller than the flat one, so the paper was 0.85–1.05 × its tallest
      height wide. Auto now also takes paper over 1.2 × its median height
      as a spread (spreads 1.34–1.57, single covers 0.95–1.00). Where the
      page height only climbs from the gutter (0013), its lowest point is
      the end of the search window; the spine is then put at the corner
      where the height turns up (`find_spine`).
- [x] **A picture printed to the edge** (2026-12-07): the 1354 magazine
      cover came out a 3563 × 1168 strip. Not the paper mask: the cover
      peel (`peel_cloth`) took the grass and tent photo for a coloured
      cover (16–26 % of the paper). A coloured region over 8 % of the paper
      reaching in over 4 % of its size is kept; cover bands seen on 34 shots
      are ≤ 5 % and ≤ 2.2 %. The three covers now come out 2140–2205 ×
      2956–2963. Also: an edge traced into the paper and out again (a
      notch: ≥ 8 % of the paper's height within 12 columns, back within
      3 %) is bridged (`notches`).
- [x] **Both sides held by hands** (2026-12-07): b2117-0022 came out as
      shot, "no paper found on the mat": hands with cots covered both
      sides over the middle three fifths, so the side edges gave no angle.
      The top and bottom edges give it then (`level_angle`); now two pages,
      2446 and 2401 × 3098.
- [x] **The outer 3 cm on the page-shape sheet, re-examined** (2026-12-07):
      grid-02's "outer 3 cm squeezed" was the measurement. The page range
      still held the pages beneath and the stack (the sheet's lines start
      right at the stack, so the stack trim found no end); trimmed by hand,
      the outer columns read 0.92–1.00. On grid-01 the sheet hangs over
      the fore-edge. A robust P-spline for the page height evened grid-02
      but worsened grid-01's spine side: not changed. Notes in
      prototypes/shape-sheet/NOTES.md.
      - [ ] Reshoot the sheet ≥ 15 mm in from the fore-edge, not
            overhanging, pressed into the gutter; then judge the outer edge
            and the band 3–5 cm from the spine.
      - [x] Fanned pages wider than the stack trim reaches (2026-12-09,
            David on the site's pp. 132–133: "the margin on the left is
            enormous"): the two outer margins are checked against each other
            (printed alike); past 1.4 times, the wider side is cut at the
            straight full-height edge (a step in paper brightness in all three
            bands) that brings it nearest. Carpentry book, left pages' outer
            margin vs the right's: 459→182 (132), 336→235 (88), 376→158 (120)
            px; 100 and 218 unchanged.
            Same size: a page up to 15 % narrower than the book is framed
            (padded at the spine; p. 132 came out 8.5 % narrower, its gutter
            hidden in the fold, print as wide as every left page's); wider
            stays limited to 8 %.
      - [x] Tried and rejected (2026-12-09): moving the spine so both pages
            come out equally wide (equal print width + mirrored outer
            margins ⇒ the rest is gutter, split at the spine). On pp. 132–133
            it asked for 75 px to the right, but the found spine lies on the
            visible fold at full resolution; p. 132's gutter is partly hidden
            in the fold. Uneven gutters are real: pad, don't move the spine.
            The curl-corrected width can't place the outer edge either
            (predicted cuts 105/14/48 px vs the right 291/215/143).
      - [ ] Stack trim when print runs right up to the stack (full-bleed
            pictures): a depth cue (low flat height over the stack, a knee
            where the top page starts).
- [x] **Page only: no cover, no stack, spine at the dip** (2026-12-06,
      David: "Crop to the page, without stack or cover. This also removes
      the step artifact"). The traced top edge followed a coloured cloth
      cover, or the lower pages sticking out above the top page; the step
      in the edge sheared the text. `peel_cloth`: saturated paper reached
      from the outline is not page (edges only; the angle still comes from
      the whole paper). `inner_edge`: a stretch of edge outside an
      inner-weighted cubic that meets the page's edge in a sharp step of
      the measured edge is moved in by the step's height (fading to nothing
      where it meets the edge again, e.g. at the gutter), then smoothed
      again; smooth outward bends stay as measured, a hand-corrected
      outline is taken as drawn. `find_spine`: with a clear dip (≥ 4
      detection px) the spine is searched only within 1 % of it — a dark
      picture beside the gutter had put it 36 detection px into the right
      page. Engine stamp cylinder v4. Original shows the split as
      ScanTailor does: page areas tinted and named, the spine a heavy line
      past the pages with grips and a label. Outer side (`stack_strip`, cylinder v5): the stack's
      edges are found at full size — each column's median over a band of
      the page swings column to column there, runs smooth on the margin;
      three bands, two must agree (a cot in one band, or a picture to the
      edge, holds it back). Measured on the 2117 spreads: 120–200 px of
      stack off most outer sides, margins kept.
- [x] **Crop on a whole spread made sense of** (2026-12-06, David: "this crop
      tool does not make any sense for a two page spread"). Whole spread:
      the spine dashed in the crop view, the card says "Spread" and how to
      crop each page (Separate pages). A result being remade is not
      cropped (its size changes; the card says so). Flattened no longer
      shows as selected while it cannot be shown. At Fit, the page sits
      below the mode bar instead of under it.
- [x] **Reading text: on/off, and more languages** (2026-12-06). Text has
      "Read the text (OCR)" (off: faster, a PDF without a text layer) and
      15 more languages from the same recogniser, nothing to download:
      Danish, Norwegian, Finnish, Icelandic, German, Dutch, French,
      Spanish, Italian, Portuguese, Polish, Czech, Chinese, Japanese and
      Any (no limit). A test checks every letter is in its dictionary.
- [x] **Photo to page, in the Page view** (2026-12-06, David: "where are the
      tools for controlling the processing from image to final page?").
      Under the Page view bar, one row of the steps in order, each with
      what it did to this page and a click to its controls (rail card or
      right-panel section, opened and scrolled to).
- [x] **Facing page: a book one page at a time** (2026-12-06, David: hand-held
      shots fail; "one page at a time" with the book tilted). A split per
      shot: found as a spread, the page turned away (steep apparent lift,
      ≥ 50 % of its height vs 2–5 %) left out and shown shaded in
      Original. Checked on the hand-held shots 0012–0014: the facing page
      comes out clean.
- [x] **Rocking book cradle + page clamps** (3D-printable, `hardware/cradle/`)
      for Facing page without hands: two brackets hold two boards at 120°
      and rock between two flat feet (one page level each way); clamps
      clip on the board edge, fingers bolt to them and press the margin.
      OpenSCAD source, the same parts in Python (manifold3d), STLs. Not
      printed yet: check the fit of the clamp on real boards first.
- [x] **AI models on the graphics card** (2026-12-06, David: "WebGPU/GPU for
      larger models"). ONNX Runtime's WebGPU provider (Dawn: Vulkan,
      Direct3D 12, Metal; no CUDA to install), opt-in in Settings, the CPU
      when no card can be used (and Settings says why). GTX 1650 Max-Q:
      SAM encoder 3.8 s → 0.86 s, finger removal 14.1 → 9.8 s a spread,
      OCR 2.9 → 1.5–2.3 s a page, AADD the same; outputs equal (OCR text
      identical, images within a shade). Ships libwebgpu_dawn beside the
      program. Next: the big MI-GAN windows (up to 3776×4742) are most of
      what is left; LaMa (big-lama, Apache-2.0) for the grey patches now
      fits the GPU budget.
- [x] **LaMa fills the cots' place** (2026-12-06, David: "more capable AI
      models"). big-lama (Apache-2.0, Carve's ONNX, 512 × 512) instead of
      MI-GAN when models/fingers/lama.onnx is there: the grey/white blocks
      MI-GAN left on the page-stack edge (0018, 0019, 0021) are gone, and
      it is faster (a spread 14.1 → 11.5 s CPU, 8.7 s GPU; 10 s to load).
      Not in the repository (208 MB > GitHub's 100 MB): **decide where it
      is hosted** (release asset or a download on first use).
- [x] **LaMa downloaded in the app** (2026-12-06, David chose this over a
      release asset; the repo is private). Clean-up's Download LaMa (208 MB)
      button fetches the tested revision from Hugging Face, checks its
      SHA-256, keeps it in the data folder, and remakes the pages.
- [x] **The cot's faint glow joins the mask** (2026-12-06). Orange patches
      are measured against the paper round the cots (6 % redder counts, so
      the faint outer glow is caught, not only saturation > 60); patches
      up to 128 capture px away count when smooth (light: texture 1–5;
      print: 8–50). The brown streaks on the page-stack edge of 0018 and
      0021 are gone; print beside the cots of 0005, 0007, 0020 untouched.
- [-] **The light thrown through the cot** (0019, 0020; dropped 2026-12-08:
      a one-off of that session's light, never seen again): a soft orange
      blob 100–250 px past the cot, beyond white paper. It is now in the
      mask, but LaMa paints it orange again from the faintly orange paper
      round it. Tried: a local flat-field (brightened the yellow cover:
      dropped). Next: grow the far patch out to where the paper is no
      warmer than round the cots before filling, or relight it instead.
- [x] **Drag and drop in All pages** (2026-12-06, David's backlog). Drag a
      shot (or the selection, as one block) to its place; a bar marks the
      drop and a label says what moves. The hint line says "Drag: move".
- [x] **Cyrillic and Korean** (2026-12-08): PaddlePaddle's own PP-OCRv5
      mobile recognisers (Apache-2.0, HF PaddlePaddle/*_rec_onnx, revisions
      pinned, SHA-256 checked), downloaded on choosing Russian, Ukrainian,
      Belarusian, Bulgarian, Serbian or Korean (8 / 13 MB, data folder);
      dictionaries in models/pp-ocrv6/*-chars.json. Same input as ours (48 px
      high, BGR). The wider Cyrillic model, not the East Slavic one: that read
      Ukrainian ї as й. Rendered-text tests: exact for ru/uk/bg/sr/ko (Korean's
      space after . and , came back with a lower blank threshold after
      punctuation, 0.22 line heights; 11 English pages: one change, `wj. inch`).
- [ ] Arabic (and Persian, Urdu): PP-OCRv5 arabic reads the words right but
      in visual order (reversed: needs right-to-left handling, digits kept
      left to right), and its numbers are unreliable on rendered lines
      (2026-12-09): "467" read in one line, dropped in another; ٤٦٧ → ٤٧;
      both years of "في عام 2024 وعام 1974" lost. Not offered until the
      numbers are right (check PaddleOCR's own pipeline on the same lines,
      then real print).
- [x] Greek (2026-12-08): PP-OCRv5 el recogniser, same route (8 MB); a
      rendered Greek text with accents and diaeresis read exactly.
- [x] **Cot glow painted out too** (2026-12-06, David: orange smears after
      cot removal on 0018/0021). Cause: the yellow cot throws orange light
      on the page beside it, outside SAM's mask; MI-GAN carried it into its
      fill and the page look turned it into a brown blot. `with_glow` grows
      the mask into connected orange (hue 6–45°, not the cot's or a cover's
      yellow) up to 240 capture px. FINGERS_ID …/2. A faint grey patch can
      remain where MI-GAN fills the page stack; a stronger inpainting model
      (LaMa class) is the next step there.
- [x] **Finger cots removed with AI** (night of 2026-12-05, David: "this is
      the core of the technology … I WANT to be able to use it"). Measured
      on 11 of David's captures (8 book spreads, 3 magazine): the striped
      cots are found by their stripes (22 of 22, none false; the yellow
      cloth cover has no stripes), SAM 2.1 tiny (Apache-2.0) outlines cot
      and hand from points (cot, beyond its base, not-the-page beyond its
      tip), MI-GAN (MIT) fills what they covered; the mask replaces the
      colour-based finger finding, which took the magazine's red photo for
      a hand. ≈ 7 s a spread on the CPU. Tried and dropped: Qwen3.6-vision
      grounding (cots in 7 of 11 shots, 144 s a shot), SAM prompted with
      the classical outlines (bled into the photo), colour-only hints (took
      the cover), paper-colour fill after SAM (flat patches, page-stack
      painted over), SAM small and large (same masks on the books, IoU
      0.96–0.99; large a little cleaner at the magazine's edge, 7× slower),
      the int8 encoder (drifts; fp16 is identical, 67 MB). Clean-up →
      Remove finger cots with AI. Next: text under a cot is invented, not
      recovered; bare fingers stay with the colour method; an edge model
      (a yellow cover above the page bends the top edge — spread 0009 —
      and a hand at a page corner bends the corner — 0006).

## 4. Later

- **3D views** (idea 2026-12-04): (1) per-page 3D view of the estimated page
  surface (the dewarp mesh) — makes the flattening decision visible and
  checkable; (2) the whole book in 3D with page-turning, built from the page
  surfaces and textures (egui custom GPU painting).

- **Desk mode — live document camera** (idea 2026-12-04, David): the
  ScanMax as an overhead camera next to a face camera in calls. Publish a
  cleaned stream as a virtual webcam (v4l2loopback): page found, keystone
  corrected, background flattened, hand optionally hidden by keeping the
  last clean pixels. At the same time digitise what is written: ink layer
  that settles stroke by stroke (PNG/PDF, later SVG), text via OCR in a side
  panel (Swedish handwriting must be tested before promising), and each
  finished sheet saved into the project automatically.

- Optional ScanTailor export (complementary, not part of the core path).
  **Built 2026-12-05:** Output (Separate pages / Whole spread; As shot is
  now a per-shot split)
  and Export images (book-ordered JPEGs, JFIF density = the page's real
  ppi). **Lossless** (2026-12-05): *Lossless copies (PNG)* under Output
  keeps `pN.png` (fast PNG, before the look; ≈ 4.5–5× the JPEG, 4–7 MB a
  real page) and Export images writes PNG with a pHYs chunk. Still open:
  maybe a generated ScanTailor project file.

Loose documents and multi-target mode, large A2 originals, more export
formats, OCR engine comparison against ABBYY output, other document cameras.

## Parked

- Android app.
- Board-game rig on the same camera (shared camera + mat calibration +
  change detection library).
