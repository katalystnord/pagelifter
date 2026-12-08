# Rocking book cradle and page clamps

For **Facing page** (Pages card → Pages in this shot): a book shot one page
at a time, for bindings that will not lie open flat. The cradle holds the
open book in a V of 120°. Rocked onto one foot, the left page lies level
under the camera; rocked onto the other, the right page does. PageLifter
keeps the level page and leaves out the one turned away.

![profile](profile.png)

## Parts

| Part | Print | Notes |
|---|---|---|
| `bracket` | 2 | 191 × 71 × 15 mm, flat on its profile. 4 walls, 30 % infill. |
| `clamp` | 4 | Clips on a board's outer edge. PETG flexes better than PLA. |
| `finger` | 4 | Bolted to a clamp's post; its tip presses the page margin. |
| Boards | 2 | 6 mm plywood, MDF or acrylic: page width + 40 mm across, page height + 40 mm along the spine. |
| M3 × 16 bolt, nut, washer | 4 | One per finger; tighten with the finger at the page's height. |

STL files with the default sizes are in `stl/`. To change a size (board
thickness, spine gap, opening angle), edit the numbers at the top of
`cradle.scad` (OpenSCAD) or `parts.py` (`pip install manifold3d numpy`,
then `python3 parts.py`). Keep the two in step.

## Putting it together

1. Stand the two brackets upright, one at the head and one at the tail of
   where the book will lie, and lay the boards on their arms, inner edges
   against the stops. Fix them with double-sided tape or a drop of glue.
2. Clip two clamps on each board's outer edge, near the head and tail of
   the page.
3. Bolt a finger to each post, its tip on the page's outer margin, just
   pressing.

## Shooting

1. In PageLifter, choose **Facing page** in the Pages card and press
   **later shots**.
2. Rock the cradle onto its left foot: the left page lies level. Capture.
3. Rock it onto its right foot. Capture. Turn the page, move the fingers
   over, repeat.

The fingers are on the margin, not the text. Teach them to PageLifter as
holders (Mat card) so they are told from the page.
