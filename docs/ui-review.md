# UI review of scanning software → PageLifter layout and workflow

Review done 2026-12-04: Joyusing Scanner Pro (its manual), plus web research on three groups — overhead/book scanner vendor
apps, high-volume/open book scanning and mobile capture, and desktop
scanning + tethered-capture tools. Sources are linked; claims we could not
verify are marked. Design yardstick: **Parallel Universe David** (only what
is on screen; fast once fluent).

## 1. What we looked at

| Group | Software | Most useful lesson |
|---|---|---|
| Our vendor | **Joyusing Scanner Pro** | Live view is right; everything else hidden behind icons, mode tabs and an expand-arrow |
| Overhead scanners | **CZUR** (ET/Aura/Shine), **ScanSnap SV600** (Book Image Viewer, Point Retouch), IRIScan Desk, IPEVO Visualizer | Geometry drawn on the live view; correction by dragging detected shapes; auto-capture that double-shoots and misses pages |
| High volume / open | **Internet Archive Scribe3**, Pi Scan, Spreads | One Shoot action from many triggers; spread strip with markers; reshoot in place; debounce + "page turned" gating |
| Mobile capture | **Adobe Scan**, Genius Scan, Microsoft Lens, Apple VisionKit, Google ML Kit | Named automation states; optimistic commit with cheap undo; re-crop against the full original |
| Desktop / tethered | NAPS2, GNOME Document Scanner, gscan2pdf, VueScan, ScanSnap Home, ABBYY FineReader, **Lightroom / Capture One / darktable tethering** | Page pane + large page + per-page problems list; "follow newest capture" that pauses while you review; neutral-grey image surround independent of theme |

### Joyusing Scanner Pro (from its manual)
- Dark-only. Four mode tabs on top (Camera Scanner / Book Scanner /
  Document Camera / File Processing); a column of **icon-only** buttons on
  the left (names only as tooltips); big live view; one round capture
  button; manual / auto page-turn / continuous capture hidden behind a
  small **expand arrow** next to it.
- Book mode draws an orange **centre line** on the live view — good.
- Captured pages are **not visible while scanning**: reviewing means
  switching to the File Processing tab (thumbnail list left, page centre,
  output formats right, rescan/insert per page).
- Focus is an icon; the user found the manual focus control only later.
  Settings (DPI, compression, paths, hotkey) live in a gear dialog.

### Overhead scanner vendors (CZUR, SV600, IRIScan, IPEVO)
- **CZUR**: orange crop box and dotted gutter line on the live view to
  align the book *before* capture
  ([FamilySearch](https://www.familysearch.org/en/fieldops/article/quick-start-guide-for-the-czur-aura-book-scanner)).
  Auto Scan "will sometimes take multiple photos even if you have not turned
  a new page… examine your images after you're done"
  ([SLCL guide](https://slcl.org/sites/default/files/2024-09/hg-memory-lab-CZUR-user-guide-scanning-a-book.pdf));
  PCMag's Auto Scan PDFs **missed pages**. Correction is a separate screen
  reached via "Back"; no sequential page-through ("a major shortcoming!",
  [octopup](https://octopup.org/stuff/czur)); finger removal is a buried
  setting; crashes after 450–500 pages
  ([Trustpilot](https://www.trustpilot.com/review/czur.com)); jargon ("1L/2L
  PDF", "Auxiliary Correction").
- **ScanSnap SV600**: page-turn mode is five clicks deep from a tray icon
  (hidden mode). But its correction UI is the best found: detected book
  outline as a red dashed shape with draggable corner/gutter points, split
  line in green, fingers outlined and removed by clicking them
  ([PFU](https://www.pfu.ricoh.com/imaging/downloads/manual/basic/win/en/topics/retouch_book_outlines.html)).
  Trap: a later correction silently overwrites finger retouch.
- **IPEVO Visualizer**: live view + one action button + Review mode; praised
  as intuitive. IRIScan / Plustek: little UI documentation (unverified).

### High-volume and open book scanning
- **Scribe3** (Internet Archive; ~450–800 pages/hour per operator):
  spread view of the last capture, per-leaf menus, a **spread slider with
  markers** for flagged leaves, Shoot from Space/Enter/pedal, one-key page
  type assertion, **debounce** while a capture is in flight, auto-shoot
  gated by a contact switch so an unturned page isn't shot twice. Fails our
  test twice: keys only in a JSON file, and shooting while scrolled back
  **silently inserts**.
  ([mirror source](https://github.com/webeng101/scribe3))
- **Pi Scan**: hotkey printed on every button; turn the next page while the
  previous one processes; Rescan last pair; a failed capture says so.
- **Spreads**: Retake = discard last *and* re-fire.
- Missing pages found after the book is back on the shelf are the costliest
  error ([PGDP](https://www.pgdp.net/wiki/How_to_avoid_missing_pages_in_your_project)) —
  check page sequence *during* capture.

### Mobile capture
- **Adobe Scan**: named states — "Looking for document" → "Capturing…
  hold steady" → "No document found. Capture manually"; book mode with a
  dotted divider to align the binding and a visible page-order switch;
  re-crop shows the full original with **Auto-Detect** to restore the
  machine's guess.
- **Genius Scan**: optimistic commit — the preview auto-accepts after a few
  seconds, retake is one tap; never blocks.
- **Microsoft Lens**: users call a jittery detection frame "disruptive" and
  a confirmation dialog mid-scan bad design.

### Desktop scanning and tethered capture
- **FineReader**: pages pane + image + a **warnings pane for the selected
  page** with next/previous.
- **GNOME Document Scanner**: one user scanned 60 pages before noticing no
  crop was set (invisible sticky state); reordering during a scan wrote into
  the wrong page — pages must be addressed by identity, not position.
- **VueScan**: a flat wall of options patched with a "Guide Me" wizard;
  dark mode ignores the OS.
- **Lightroom / Capture One tethering**: auto-advance to the newest capture
  yanked the view away while users reviewed — Capture One's *Auto Pause*
  and Lightroom's eventual off-switch fix it. "Apply adjustments to next
  captures".
- **darktable / Capture One**: image surround is neutral grey (ISO 12646),
  set separately from the light/dark chrome.

First-hand: David owned a first-generation CZUR scanner — the hardware was
fine, the software so poor it was unusable, and the scanner ended up thrown
away. The public complaints above match that experience.

## 2. Patterns we adopt

1. **One workspace, no mode tabs.** Live view, last result and the page
   strip are visible together while scanning (IPEVO, Scribe3); reviewing a
   page doesn't leave the capture screen (CZUR/Joyusing anti-pattern).
2. **Geometry on the live view.** Detected page outline and gutter drawn
   live, smoothed (not jittery), so the book is aligned *before* capture.
3. **One Capture action, every trigger equal and labelled.** On-screen
   button, Space, scan button, foot pedal, voice ("scan"/"nästa"), auto
   page-turn, timer — the button text says all of them.
4. **Named capture states** in one status pill: *Waiting for page turn* →
   *Hands in frame* → *Settling* → *Captured p. 46–47*; with the manual
   fallback in the same place. Debounced; auto-capture only after the scene
   changed and settled.
5. **Optimistic commit, cheap undo.** No dialogs in the loop. Every capture
   lands in the strip immediately; *Reshoot* replaces in place (and can
   re-fire at once).
6. **Correct by dragging detected shapes** (outline, gutter/split line,
   finger outlines, crop) against the **full original**, with *Reset to
   auto*. Every step marked **Auto** or **Manual**; edits are a
   non-destructive per-page stack; "apply to selected / odd / even / all
   following".
7. **Problems surfaced live, navigable later**: likely duplicate, page
   number skipped, low sharpness, finger detected, split uncertain — as
   markers on the page strip and a problems list with next/previous.
8. **Follow newest — pauses while you look.** A visible toggle; clicking an
   older page pauses following and says so; "Back to live" returns.
9. **Explicit insert.** Capturing while an older page is selected asks for
   nothing but shows a highlighted banner: *Inserting after p. 42 — Back to
   end*.
10. **Persistent status, not modal progress**: pages, reshoots, pages/hour,
    processing queue, camera/focus/exposure state.
11. **Profiles** (Book spread / Single pages / Loose documents) as a
    visible choice; settings shown next to the live view, remembered per
    project.
12. **Neutral-grey image surround** independent of theme; overlays with a
    light stroke + dark halo so they read on white paper and dark covers in
    both themes.
13. **Plain files**: a project folder with raw captures, sidecars and
    exports — no database lock-in; autosaved and crash-safe for 1000+
    pages.

## 3. Anti-patterns we avoid
Hidden modes (SV600 page-turn mode, CZUR finger setting, Joyusing's expand
arrow); icon-only controls; shortcut- or right-click-only features (Scribe3
keys, GNOME crop); separate edit mode reached by "Back"; auto-advance
stealing the view; silent insert; silent sticky settings; edits overwriting
each other; forced processing on the raw image; jargon labels; dark-only or
OS-ignoring themes; addressing pages by list position; crashes on long
books.

## 4. Proposed PageLifter main window

```
┌─ PageLifter ─ "Hantverk – Bok 1"  [Book spread ▾]   ● ScanMax 320  Focus AF 224 ▮▮▮▮▯  Exposure auto   ☀/☾   ⚙ ┐
├──────────────────────────────────────────────────────────────┬──────────────────────────────────────────────┤
│                                                              │ LAST CAPTURE  p. 46 | 47          [Reshoot]  │
│   LIVE VIEW (neutral grey surround)                          │ ┌───────────┐┌───────────┐                   │
│   ┌──────────────────────┬──────────────────────┐            │ │  left 46  ││ right 47  │  flattened, split │
│   │                      ┊                      │ ← detected │ └───────────┘└───────────┘                   │
│   │      page outline    ┊  gutter (draggable)  │   outline  │ Split      Auto  ✓        [Edit]             │
│   │                      ┊                      │            │ Flatten    Auto  ✓        [Edit]             │
│   └──────────────────────┴──────────────────────┘            │ Crop       Manual         [Reset to auto]    │
│                                                              │ Fingers    1 removed      [Show]             │
│  ◉ Waiting for page turn…                                    │ Page no.   46, 47 read    ✓                  │
│                                                              │ ⚠ p. 44 missing? (43 → 45)  [Go to]          │
├──────────────────────────────────────────────────────────────┴──────────────────────────────────────────────┤
│ [ ◉ Capture — Space · scan button · pedal · say "scan" ]   Trigger: (Manual)(Auto page turn)(Timer 3 s)      │
│ ◀ [40-41][42-43][⚠45][46-47]  ▶   ☑ Follow newest      23 spreads · 1 reshoot · 410 pages/h · queue 1     │
│                                                                              [Problems (2)]   [Finish → PDF] │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Top bar** — project, profile, device state (camera, focus mode + value
  + sharpness meter, exposure), theme toggle (system / light / dark),
  settings.
- **Centre** — the live view, always. Selecting an older page swaps the
  centre to that page (with its overlays and edit tools) and shrinks the
  live view to a corner; *Follow newest* turns off with a visible "Back to
  live".
- **Right** — the last (or selected) capture: processed result plus the
  list of automatic decisions, each Auto/Manual with Edit / Reset, and
  warnings for this page.
- **Bottom** — the Capture button with every trigger named, the trigger
  mode as visible segmented buttons, the page strip with flags, counters,
  problems, and Finish.

## 5. Workflow

1. **Start** — new or recent project; title; profile (Book spread / Single
   pages / Loose documents). One screen; remembers the last choice.
2. **Ready check** (inline, not a wizard) — camera, rig calibration for
   this arm height, focus (AF on preview, sharpness meter), page outline
   and gutter visible on the live view. Anything missing shows in the top
   bar with a "Fix" button.
3. **Capture loop** — turn page → trigger (any) → state pill shows what's
   happening → still taken (< 1 s) → thumbnail appears with flags →
   processing continues in the background while the next page is turned.
   Page numbers read live; skips/duplicates flagged immediately.
4. **Review** — in the same window: *Problems* first (next/previous), then
   page-through. Drag to correct; apply to selected/following; reshoot in
   place (camera stays live).
5. **Finish** — export panel: searchable PDF (OCR language), lossless
   images with true DPI, other formats later; progress in the status bar;
   the project folder stays editable.

## 6. Themes
Follow the system theme by default; visible toggle in the top bar
(system / light / dark). Image surround is a **calibrated grid** on neutral
grey in both themes — Blender-style top-down grid, but in true mm/cm on the
page plane, so it works as a ruler for size and skew; lines kept low-contrast
so paper colour can still be judged; overlay
colours have a halo; every custom colour is defined per theme; UI tests
take screenshots in both themes (egui supports light and dark visuals
natively).
