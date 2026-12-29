# PageLifter

**Flat pages from a curved book.** A camera over a book takes a whole spread
in a second, but the pages come out curved, with your fingers on them.
PageLifter makes them flat: it finds the pages, unrolls the curve, paints out
the fingers, reads the text and writes one searchable PDF, all on your own
computer. Any camera looking down (a webcam, a document camera, a phone or a
camera on a stand) or photos you already have.

Free software for Linux, macOS and Windows that runs on your own computer.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/app-flat-dark.webp">
  <img alt="PageLifter with a spread open: the photo with the found outline and spine, the flattened pages along the bottom, settings on the right" src="docs/assets/app-flat-light.webp">
</picture>

**Website:** https://katalystnord.github.io/pagelifter/ (examples, what it
does, figures) · **Manual:** [docs/MANUAL.md](docs/MANUAL.md) (also in the app,
under **Help**)

## Download

From [Releases](https://github.com/katalystnord/pagelifter/releases/latest):

- **macOS** (Apple silicon): open the .dmg and drag PageLifter to
  Applications. It is not signed by Apple, so the first time macOS refuses
  it: open System Settings → Privacy & Security and click **Open Anyway**.
- **Windows** 10 and 11 (x64): unpack the .zip anywhere and run
  PageLifter.exe. No installer. If Windows warns, choose **More info → Run
  anyway**.
- **Linux** (x86-64; Ubuntu 24.04, Debian 13, Fedora 39 or newer): the
  AppImage runs on any distribution (`chmod +x`, then run it); the .deb adds
  a menu entry and camera access.

Everything it needs, the AI models included, is in the download; nothing is
fetched later and nothing leaves your computer.

## Command line

The same processing without the window, for scripts and whole folders:

```sh
pagelifter --pages OUT_DIR photo1.jpg photo2.jpg   # OUT_DIR/photo1/p1.jpg, p2.jpg …
pagelifter --pages OUT_DIR *.jpg --ai --text English
pagelifter --help
```

## Build from source

Rust (stable, edition 2024) and a C toolchain:

- **Linux:** `sudo apt install libclang-dev pkg-config libusb-1.0-0-dev
  libasound2-dev libudev-dev libxkbcommon-dev libwayland-dev` (or your
  distribution's equivalents).
- **macOS:** the Xcode command-line tools (`xcode-select --install`).
- **Windows:** Visual Studio Build Tools with the C++ workload.

```sh
git clone https://github.com/katalystnord/pagelifter
cd pagelifter
cargo run --release -p pagelifter-app
```

The models are in the repository (`models/`, about 375 MB), so the clone is
large but needs nothing else. ONNX Runtime and sherpa-onnx come as prebuilt
libraries, downloaded during the first build. `cargo test --workspace
--release` runs the tests. The packages are made by
`packaging/{linux,macos,windows}` and `.github/workflows/release.yml`, which
also runs each package once on a test photo (`packaging/smoke-test.sh`).

## Finding your way around

PageLifter is a Rust workspace; each crate can be used on its own.

| Crate | What it does |
|---|---|
| `pagelifter-pages` | Page geometry: finds the book on the mat, the spine and the page edges, flattens and crops each page. Image processing, no AI. |
| `pagelifter-ai` | The AI models (ONNX): AADD page flattening, the book pointed out when in doubt and finger-cot removal (SAM 2.1; MI-GAN, optionally LaMa). |
| `pagelifter-ocr` | Text reading with PP-OCRv6 (ONNX) in 23 languages; text lines for levelling the page. |
| `pagelifter-export` | Searchable PDF: the page image with an invisible text layer. |
| `pagelifter-capture` | Cameras: webcams and document cameras (UVC), full-size stills, a scanner's button. |
| `pagelifter-core` | The project on disk: raw captures (never changed), sidecars, page order. |
| `pagelifter-voice` | Say "scan": on-device keyword spotting (sherpa-onnx). |
| `pagelifter-app` | The desktop app (egui) and the command line. |

Each crate has small programs in `examples/` that run one step on a photo,
for instance `cargo run --release -p pagelifter-pages --example pages --
photo.jpg OUT_DIR`. The design notes are in
[docs/processing-stack.md](docs/processing-stack.md), what was measured and
tried in [RESEARCH.md](RESEARCH.md), and what comes next (and what was tried
and rejected) in [ROADMAP.md](ROADMAP.md). [CLAUDE.md](CLAUDE.md) is the
working brief the project is developed with.

`hardware/cradle/` holds a printable cradle that tilts a book between its
two pages, for shooting one page at a time.

## Licence

PageLifter is free software under the GNU General Public License, version 3
or (at your option) any later version: see [LICENSE](LICENSE). Copyright ©
2026 Katalyst Nord. The models and libraries it is built from keep their own
licences: see [THIRD-PARTY.md](THIRD-PARTY.md) and each folder in `models/`.

"PageLifter" is Katalyst Nord's name for this program; please give a changed
version you distribute a name of its own.
