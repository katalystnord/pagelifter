# PageLifter — Research findings

What we know, how we know it, and what is still unverified. Dated entries;
add to it, don't rewrite history.

---

## 1. Vendor Linux support (2026-12-03)

- The Kickstarter (Aug 18 – Oct 2 2026) and scanmax320.joyusing.com reportedly
  list "selected Linux systems" (CentOS, Ubuntu, Debian .deb) — *seen only in
  search summaries; Kickstarter returned 403 and the product subdomain failed
  TLS, so wording unverified.*
- Every Joyusing download page (bookscanner, softwares, ScanMax 320 support,
  FAQ, scanner/document-camera archives) offers **only Windows (.exe) and
  macOS (App Store)**. No .deb, AppImage, SANE, TWAIN-for-Linux or SDK.
- The bundled Software Instruction PDF covers Windows and Mac only.

## 2. Hardware — ScanMax 320 (measured on the laptop, 2026-12-03)

### USB identity and interfaces
- `3590:0410` "Image+ Usb Camera", serial `JY0CD…` (per device).
- Interfaces: UVC control (with interrupt EP 0x81 for status/button), UVC
  streaming (EP 0x82), USB audio (mic), HID keyboard (interface 4).
- Linux: `uvcvideo` binds natively. Video node on the laptop `/dev/video4` named
  "Usb Camera: Scanner" — match by name / VID:PID, never by node number.
- Input devices: "Usb Camera: Scanner" (uvcvideo button) and "Image+ Usb
  Camera" (HID keyboard). Both `root:input 0660`; the user is not in `input`
  → needs a udev `uaccess` rule.

### Formats and frame rates (from `lsusb -v`)
| Format | Sizes | Frame rate |
|---|---|---|
| MJPEG | 6528×4896 | **5 fps** |
| MJPEG | 5104×3828 … 2560×1440, 3264×2448 | 7 fps |
| MJPEG | 3840×2160, 1920×1080, 1280×720 | 15 fps |
| MJPEG | 1600×1200, 1024×768, 640×480 | 20 fps |
| YUYV | 640×480 … 1920×1080 | ≤ 10 fps |

- `dwMaxVideoFrameBufferSize` at 6528×4896 = 31.9 MB.
- Colour: BT.709 primaries/transfer, BT.601 matrix.
- **Unverified:** whether 6528×4896 is native sensor resolution or upscaled.
  Must measure with a resolution target (see roadmap).

### Still-image capture (the "higher-quality snapshot path")
- Streaming header: **`bStillCaptureMethod 2`**, `bTriggerSupport 1`,
  `bTriggerUsage 1`.
- A `STILL_IMAGE_FRAME` descriptor lists **17 still sizes, identical to the
  video sizes** (6528×4896 … 640×480), no separate still endpoint (method 2
  reuses the video endpoint: host commits still-probe settings and sets
  `VS_STILL_IMAGE_TRIGGER_CONTROL`; the device sends one still frame in-band,
  flagged with the STI bit in the payload header).
- `bTriggerUsage 1` = the hardware button is reported as a **general-purpose
  button event**, not "initiate still capture" — the host decides what the
  button does. That is the "Usb Camera: Scanner" input device.
- Per-frame `bmCapabilities 0x00 "Still image unsupported"` on the MJPEG frame
  descriptors (that bit is about method 1); the still path is the separate
  descriptor above.
- Windows exposes it to applications as a DirectShow still pin.
- **Linux `uvcvideo` does not expose still-image capture** (methods 2/3) to
  user space — it only forwards the button as an input event. Getting stills
  on Linux means either a userspace UVC stack (libuvc / libusb, detaching
  uvcvideo) or a kernel patch. *Open question: are stills actually better
  than a full-res video frame (less MJPEG compression, different ISP tuning,
  better exposure)? Unknown until measured.*

### Controls
- Camera terminal `bmControls 0x00222a6a`: auto-exposure mode, exposure
  (absolute), **focus (absolute + relative + auto)**, zoom (absolute),
  pan/tilt (absolute), roll (absolute), region of interest.
- Processing unit `bmControls 0x177f`: brightness, contrast, hue, saturation,
  sharpness, gamma, white-balance temperature (+ auto), backlight
  compensation, gain, power-line frequency.
- **Vendor extension unit** GUID `{46394292-0cd0-4ae3-8783-3133f9eaaa3b}`,
  **13 controls**, undocumented. Could hold LED, compression quality, ISP
  tuning, or nothing useful. Unexplored.

### Scan button (measured 2026-12-03, `tools/button-probe.py`)
- The external scan button plugs into the scanner (no new USB device appears).
- Each press = **`KEY_SPACE` press + release** on the scanner's **HID
  keyboard** interface ("Image+ Usb Camera", `event17` on the laptop). Reliable,
  one event pair per press, no repeats.
- The uvcvideo button device ("Usb Camera: Scanner", `event16`) stayed
  **silent** — the UVC general-purpose button path is unused by the external
  button (unknown whether anything else fires it).
- Consequences: (a) zero-setup — a focused PageLifter sees a normal Space key;
  (b) unfocused, the button types spaces into whatever has focus, and Space
  from the real keyboard is indistinguishable. Reading `event17` directly with
  `EVIOCGRAB` fixes both (exclusive, works in background) but needs access to
  the node → `packaging/udev/70-pagelifter-scanmax.rules` (uaccess).
- Verified on the laptop (2026-12-03): with the rule installed the HID node gets a
  seat ACL (`user:<you>:rw-`); `tools/button-probe.py --grab` as a normal user
  read 22 presses with `EVIOCGRAB` held on both nodes. Confirmed: no spaces leaked
  into the focused window while grabbed — exclusive background capture works.

### Firmware (2026-12-03)
- Shipped with `bcdDevice 1.31`. **Updated to v133 on 2026-12-03** (from
  Windows); afterwards `bcdDevice 1.33` — so **bcdDevice = firmware
  version** (confirmed). After the update: still 3590:0410, same serial,
  same extension unit GUID / 13 controls, still-capture method 2, full-res
  6528×4896 MJPEG capture works on Linux. The video node changed
  (`/dev/video4` → `/dev/video0`) — match by name, never by number. The udev
  rule still applies (stable by-id names:
  `usb-Image+_Usb_Camera_<serial>-if04-event-kbd` = scan button).
- Firmware updates come only through Joyusing's Windows and macOS app —
  **no Linux flasher**. A failed flash is a real risk.

### Focus (measured 2026-12-03, firmware v133, `tools/focus-sweep.py`)
The single biggest image-quality factor so far, and it is a Linux trap:
- **The lens resets to far out of focus on every stream start.** Values set
  with `v4l2-ctl` *before* streaming are ignored (readback lies: it shows
  the stored value, not the lens position). Five fresh 6528 grabs with AF off
  and `focus_absolute` preset: Laplacian variance on body text ≈ 3.3, against
  ≈ 1500 in focus.
- **Continuous AF fails at full resolution.** 20 s streaming at 6528×4896 with
  AF on: sharpness fell from 8.5 to 2.6 and stayed there. The earlier
  "first capture" and the first resolution ladder were therefore shot out of
  focus — the double/ghost edges seen on text were plain defocus.
- **AF works at 1920×1080**: it locked in ~5–6 s (sharpness 12 → ~2000).
- **Manual focus works while streaming.** Set `focus_automatic_continuous=0`,
  start the stream, then set `focus_absolute` ~0.8 s in: frames are sharp
  from the 3rd frame (< 1 s at 5 fps). Set the value twice (N+1, then N) —
  setting the same value again may be a no-op.
- Best focus at the default arm height, page on the mat: **`focus_absolute`
  ≈ 220** (broad peak 180–240; range 0–1023; default 200). `focus_absolute`
  readback does **not** report what AF chose, so we can't copy AF's result.
- Consequence for PageLifter: own the focus. Per arm height, find focus by a
  sweep on the live stream (or 1080p AF + our own sweep to confirm), store it
  in the rig calibration, and re-apply it after every stream start. Show the
  focus value and a sharpness meter on screen.

### Resolution ladder (2026-12-03, in focus, `tools/capture-ladder.py`)
Same page (magazine body text, matte-ish cover), focus 220, every 4:3 MJPEG
size, text block resampled to the 6528 scale and compared:

| Size | JPEG bytes | est. JPEG Q | Laplacian var | high-freq vs 6528 |
|---|---|---|---|---|
| 6528×4896 | 1 522 155 | 56 | 1436 | 1.00 |
| 5104×3828 | 1 067 107 | 56 | 1167 | 1.07 |
| 4608×3456 | 899 383 | 56 | 1117 | 1.05 |
| 4000×3000 | 864 415 | 70 | 926 | 0.93 |
| 3264×2448 | 701 824 | 77 | 829 | 0.88 |
| 2592×1944 | 471 075 | 77 | 682 | 0.73 |
| 1600×1200 | 241 368 | 85 | 291 | 0.43 |

- 6528 and 5104 carry about the same fine detail; 6528 looks marginally
  crisper by eye. 6528 may be partly interpolated (unverified; needs a
  slanted-edge target).
- The camera compresses hardest at the largest sizes (Q≈56, ~0.4 bit/pixel)
  — one reason to try the UVC still-image path.
- 1920×1080 is a 16:9 crop of the sensor, not the full field.
- Body text (~9 pt) is cleanly legible at every size ≥ 3264 at the default
  height. A matte printer page with a ruler is still needed for true ppi.

### True resolution at default height (2026-12-03)
Target: an A4 PaperTrail colour page (771×1054 modules of 254 µm) plus a
30 cm folding ruler on the mat, 6528×4896, focus fixed while streaming.
- **≈ 260–269 ppi on the page** (ruler mm ticks by FFT: 263.5 ppi on the
  upper half, 260.0 on the lower half; page outline assuming A4: 267 × 269).
  An A4 page covers ~2170 × 3100 px ≈ 6.7 MP of the 32 MP frame.
- **Keystone ≈ 1–2 %**: the page measures 2166 px wide at the top and
  2124 px at the bottom, and the ruler scale changes the same way — the
  camera is slightly tilted (or the arm/mat isn't square). The rig
  calibration homography must correct this.
- **Shallow depth of field**: on this flat page focus 200–220 was sharp
  (Laplacian 2700–3200) while 180 and 240 were blurry (~500). A curved book
  spread spans more depth than that — measure focus-units-per-mm and check
  whether one focus covers a book, or whether we need focus bracketing.
- 254 µm modules (≈ 2.7 px each) are **not resolved** — aliasing moiré. ~6 pt
  footer text is cleanly legible.
- A **specular hotspot** from the LED shows on the page's dense ink area,
  left of centre — glare handling belongs in the flat-field/illumination
  step.
- **Lower arm position** (same day, same page): ruler **≈ 346 ppi** (347.8
  upper / 345.3 lower half → keystone ≈ 0.7 %); page width 2865 px ≈ A4 at
  347 ppi. Best focus was *still* ≈ 220 (top of page 200–220, bottom
  220–240), although the camera is ~23 % closer — the focus scale is coarse
  or non-linear; verify with more heights. At 3.4 px/module the 254 µm
  modules are partly visible (timing pattern shows) but colours smear — still
  not reliably decodable.
- The streaming focus sweep can misread a single step (one step read 55
  between two steps of ~5000); confirm the peak with a second pass.

### Depth of field on a book spread (2026-12-03)
Hardcover, ~3 cm thick, open flat-ish at pp. 172–173, lower arm position
(~346 ppi), 6528×4896, focus 120–300 swept while streaming; spread split
into a 12×8 tile grid, Laplacian variance per tile.
- Best focus per tile ranges **200 → 230**: ~200–210 along the top edge,
  220–230 at the bottom and near the gutter (tilt + curvature together).
- **One focus value covers the whole spread**: at 210, 100 % of the detailed
  tiles reach ≥ 50 % of their own peak sharpness and 88 % reach ≥ 70 %
  (220: 97 % / 85 %). By eye, body text next to the gutter is crisp at 210
  and only marginally crisper at 230.
- Nothing is usable at ≤ 180 or ≥ 260 — the window is ~40 focus units wide.
- So: **no focus bracketing needed** for a normal book at this height. Pick
  the focus that maximises the *minimum* tile sharpness over the detected
  page area (not the centre). Thicker books / steeper gutters: re-test.

### Physical (quick-start guide)
Telescopic arm (A2 / A3 heights), LED with on-device touch control, black
non-slip mat with L-shaped positioning marker, coloured finger cots, separate
scan button, USB cable + adapter. No laser. Guide warns against USB hubs.

### First capture
Magazine on the mat at default height filled ~1/3 of the frame → effective
page resolution is well below 32 MP. (This capture was out of focus — see
*Focus* above.) Full-res MJPEG grab via ffmpeg ≈ 3 s
(skip ~10 frames for auto-exposure):
```sh
ffmpeg -f v4l2 -input_format mjpeg -video_size 6528x4896 -i /dev/video4 \
       -vf "select=gte(n\,10)" -frames:v 1 out.jpg
```

## 3. Full-size stills on Linux (2026-12-03)

The ScanMax delivers its full-size stills through the **UVC still-image
path, method 2**, on the running preview stream:
1. Preview stream: MJPEG **frame 11 = 1600×1200 at 20 fps** (interval
   50 ms; alt setting 11, 3072-byte iso packets).
2. Once, at camera open: `VS_STILL_PROBE` SET `01 01 00` (format 1, still
   frame 1, compression 0) → GET returns max frame size 0x01E60000
   (31.85 MB), max payload 3072.
3. Per photo: `STILL_PROBE` → `STILL_COMMIT` (`01 01 00 | 00 00 e6 01 |
   00 0c 00 00`) → `VS_STILL_TRIGGER = 1`.
4. ~0.75 s later the still arrives **in-band on the same iso endpoint**,
   payload headers with the **STI bit** (`bmHeaderInfo 0x2c`): **≈ 1.94 MB
   for 6528×4896**, complete ~0.83 s after the trigger. The preview pauses
   ~1.2 s, then resumes. **No stream restart**, so the lens stays where
   autofocus put it on the preview.
- Still frame descriptor (endpoint 0 = method 2): 16 sizes, the same list as
  the MJPEG video frames; still index 1 = 6528×4896.
- **Focus:** continuous AF (`FOCUS_AUTO=1`, `AE_MODE=8`) works on the
  1600×1200 preview. Manual focus is `FOCUS_AUTO=0` plus `FOCUS_ABS`, set
  live on the running stream. Restarting the stream at full resolution
  resets the lens, and AF fails at full resolution — which is why the
  earlier V4L2 route was unreliable.
- `uvcvideo` never sends `STILL_*` requests, and usbfs won't let another
  process send interface-recipient requests while uvcvideo owns the
  interface. Stills therefore need the camera driven from user space
  (detach uvcvideo, UVC + isochronous streaming via libusb).

### UVC stills on Linux — working (2026-12-03, `tools/uvc-still/`)
User-space prototype in C on libusb: detaches uvcvideo (auto re-attached on
exit), commits a 1600×1200 / 20 fps MJPEG preview on alt setting 11
(3072-byte iso packets — read from the alt-11 endpoint descriptor;
`libusb_get_max_iso_packet_size` returns alt 1's 192 bytes and nothing
arrives), commits still frame 1, sends `STILL_TRIGGER`, and keeps the
frame whose payload headers carry the STI bit. Needs the USB-node udev rule
(`packaging/udev/70-pagelifter-scanmax.rules`).
- **Result: 6528×4896 JPEG, 1.93 MB, 0.835 s after the trigger**, preview at
  20 fps (~415 KB/frame) before and after.
- **The AF position is readable**: a raw `GET_CUR CT FOCUS_ABS` after 7 s of
  AF on the preview returned 224 (best manual focus at this height was
  ~210–220). uvcvideo/V4L2 hides this (returns the last set value).
- **Stills are compressed harder** than full-res video frames: est. JPEG
  Q≈38 (luma table starts 21 14 13 21) vs Q≈56 (14 9 8 14) for a 6528 video
  frame of the same scene (2.74 MB). The still compression index (0, 1, 2)
  is ignored — identical tables.
- **But on body text the still looked better**: the full-res video frame
  was exposed brighter (mean 132 vs 119) and thin strokes washed out near
  the LED hotspot; the still kept the preview's exposure and solid strokes.
  Laplacian detail on a photo tile: 1946 (still) vs 2031 (video) — about
  equal. Exposure control matters more than the JPEG quality difference.

### Extension unit — read-only survey (2026-12-04, `tools/xu-probe.py`)
GET requests only (GET_LEN/INFO/CUR/MIN/MAX/RES/DEF via uvcvideo's
`UVCIOC_CTRL_QUERY`, no detaching). Unit 2, selectors 1–13 (14+ don't exist):

| Sel | Len | CUR (1st / 2nd read) | Notes |
|---|---|---|---|
| 1, 4, 8 | 1 | 3 / 1 | changes on read |
| 2, 7 | 1 | 0 / 0 | |
| 3 | 2 | 256 / 256 | |
| 5 | 10 | `03 00…` / `01 00…` | command-sized |
| 6, 9 | 1024 | not read | data blocks |
| 10 | 12 | `27 00 … 00 d8` constant | |
| 11, 12, 13 | 2 | 3 / 1 | changes on read |

All report the same placeholder range (MIN 0, MAX all-ones, RES 1, DEF 1)
and GET+SET capability — no real ranges, so not image controls. It looks
like a **command mailbox**: status registers that change when read, a
10-byte command register, 1024-byte data buffers.
- Conclusion: **no JPEG-quality (or other image) knob is exposed**; the
  camera's formats and quality are fixed by firmware (MJPEG ≤ 6528×4896,
  YUYV ≤ 1920×1080; stills Q≈38, video Q≈56). Capture, focus and exposure
  need only the standard UVC controls.
- **Never SET_CUR on this unit**: a command channel like this can reach the
  firmware and the USB descriptors, and a wrong write could leave the
  camera unusable.

## 4. Open-source prior art (2026-12-03, stars/licences via GitHub API)

| Area | Project | Licence / status | Relevance |
|---|---|---|---|
| Camera capture | [suhren/camscan](https://github.com/suhren/camscan) | MIT, ★32, active | Python/OpenCV, two-page mode; reference |
| | [jordanhubbard/bookscan](https://github.com/jordanhubbard/bookscan) | **no licence**, ★0 | Qt6 doc-camera app; look, don't copy |
| | [jglev/voussoir](https://github.com/jglev/voussoir) | ISC, archived | De-keystoning |
| Post-processing | [ScanTailor Advanced](https://github.com/4lex4/scantailor-advanced) | GPL-3, ★1.6k, last push 2023 | UX benchmark: split, deskew, dewarp, margins |
| | [unpaper](https://github.com/unpaper/unpaper) | GPL, ★1.2k | Cleanup |
| OCR | [OCRmyPDF](https://github.com/ocrmypdf/OCRmyPDF) | MPL-2, ★35k, active | Searchable PDF |
| Dewarp | [lmmx/page-dewarp](https://github.com/lmmx/page-dewarp) | MIT, ★256, active | Cubic-sheet model, no training |
| | [mzucker/page_dewarp](https://github.com/mzucker/page_dewarp) | MIT, ★1.5k, 2023 | The original |
| | [tanguymagne/UVDoc](https://github.com/tanguymagne/UVDoc) | MIT, ★274, weights included | Neural grid unwarp |
| | [fh2019ustc/DocTr](https://github.com/fh2019ustc/DocTr) | non-commercial | Avoid |
| | Leptonica `dewarp.c` | BSD-2 | Text-line disparity dewarp |

Android scanners surveyed (FairScan GPL-3, OSS-DocumentScanner MIT, MakeACopy
Apache-2, OpenNoteScanner) — all phone-photographs-paper apps; Android scope
deferred.

**Gap:** nothing combines live overhead capture + spread handling + dewarp +
page queue + searchable PDF in one tool.

## PaperTrail test page read by the camera (2026-12-04)

PaperTrail's fixed test page (A4, 771 × 1054 modules of 254 µm), flat on the
mat under the ruler and a weight, captured as a raw UVC still (6528 × 4896,
autofocus) by `pagelifter-capture`, scored by `papertrail test-scan --module-mm
0.254` with no preprocessing:

| Arm | px / module | Raw bit errors | Worst RS(255,223) codeword | Result |
|---|---|---|---|---|
| Default height | 2.71 | 3.06 % (19,835 black→white, 2,097 white→black) | 100 % of margin | does not decode |
| Lowered | 3.46 | 0.10 % (701 black→white, 21 white→black) | 50 % of margin | **byte-exact** |

| Lowered, **LED off** (room light) | 3.46 | 0.064 % (273 black→white, 185 white→black) | 25 % of margin | **byte-exact** |

- With the LED on, errors are almost all black modules read as white, in one
  round patch (lower middle-right of the page). **LED off removes the patch**
  (black→white 701 → 273, worst codeword 50 % → 25 %). Overall tone there is
  unchanged, so it is not exposure: it is the **specular reflection of the
  LED off glossy laser toner** — where LED → page → lens is a mirror angle,
  black modules shine white. Implication for PageLifter: the built-in LED puts
  a specular hotspot on glossy material (toner, coated paper, photos);
  detect and flag it, or capture with LED on/off or from two angles.
- Remaining errors sit mostly along the top edge next to the ruler.
- The camera clips to ≈1 / 254 and sharpens: the decoder gets almost no
  grey information. Worth testing the UVC sharpness / contrast controls.

## OCR on a real Swedish magazine (2026-12-04)

Glossy magazine spread (Naturkompaniet 365, summer 2025, pp. 34–35) under the
ScanMax at the default arm height, LED on, autofocus (214); 6528×4896 still,
spread ≈ 65 % of the frame width; left page visibly bent toward the spine.

- PP-OCRv6 (tiny det + small rec): 132 lines in 5.0 s on CPU. Every text
  line on both pages detected, including the bent left page (curved bands);
  Sámi place names with á read correctly (Sáluhávrre, Vásstenjávrre).
- With the full dictionary: 16 look-alike errors, ā×5 õ×3 â×2 ă×2 ō ô í à
  (`lânga`, `fjāllviol`, `mōts`, `fjällgrõna`, …).
- Constrained to Swedish & English letters (`Alphabet::SwedishEnglish`, now
  the default): 15 of 16 fixed, none made worse; `blà` → `bla` (truth `blå`).
- Remaining errors are ordinary misreads: `fjäiikattfot`, `vaxter`,
  `jagfortsätter`, `blätt` (blått).

### Camera calibration, first real shot (2026-12-04)
Printed A4 calibration sheet (`pagelifter_core::calib::A4`, check bars
measured 100 mm), flat on the mat near the frame centre; prototype
`tools/calib/proto_dots.py`.
- All 456 dots found and numbered (markers identify orientation).
- **Homography alone: 1.34 px rms, 4.6 px max** over the sheet
  (≈ 2450 × 3150 px of the frame). Adding radial k1/k2 only reaches 1.16 px
  rms with an unstable centre → lens distortion is negligible over the
  centre of the frame; corners still to be measured.
- **Tilt confirmed:** local scale 13.75 → 13.45 px/mm left → right
  (−2.2 %), 13.72 → 13.61 top → bottom (−0.8 %). Matches the magazine
  cover (−2.4 %) and explains the right page's false "lift".
- **Scale now ≈ 13.57 px/mm ≈ 345 ppi** at the centre — the camera was
  lowered since the 265 ppi measurement; the app's fixed 265 ppi is stale.

## HEIC decoders in pure Rust (2026-12-10)
Which decoder for HEIC photos, without libheif (LGPL, a native library
on three systems). Five MIT/Apache crates; `heic` (imazen) left out:
AGPL-3.0-only or commercial. Reference: libheif 1.23.7 (through
pillow-heif, test only). Samples: four public iPhone-style files
(`tigranbs/test-heic-images`: 512×512 HEVC tile grids, full-range
4:2:0, up to 4242×2828), libheif's `example.heic`, and the Nokia HEIF
conformance files. Mean / max absolute RGB difference from libheif:

| file | zune-heic 0.5.1 | heif-oxide 0.2 | heic-rs 0.1.5 | heifer 1.3 | heic-decoder 0.1.1 |
|---|---|---|---|---|---|
| iPhone-style grids (4) | ≤ 0.033 / 1 | 0.5–3.8 / ≤ 136 | 0.14–1.7 / ≤ 89 | 0.15–1.7 / ≤ 91 | 0.5–3.8 / ≤ 95 |
| Nokia 8-bit, crop/turn/mirror (12) | exact on all | 1.3–3.2 | 0.7–1.7, two garbled (mean ≈ 100) | 0.5–1.5 | 1.3–3.2 |
| 10-bit (MIAF002) | refused | 6.9 | 0.29 / 2 | 0.27 / 2 | 6.8 |
| turned via `iden` item (C008, C014) | refused | refused | refused | 0.7 / 38, right size | 1.4–1.6 |

Speed on a 12 MP iPhone grid (this laptop, release build): 0.10–0.28 s
for all five. Image sequences (bursts, `moov` without `meta`) are read
only by heic-decoder; not photos of pages, so left out.

**Chosen:** zune-heic, with heifer only for what it refuses. Both pure
Rust, no C, licences MIT/Apache/Zlib/BSD in the whole tree.

