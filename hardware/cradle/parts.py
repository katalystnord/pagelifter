#!/usr/bin/env python3
"""The cradle's printed parts as STL, from the same numbers as cradle.scad
(for those without OpenSCAD). Needs: pip install manifold3d numpy.

    python3 parts.py [out-dir]      # default: stl/

Every part is a flat profile extruded, printed lying on that profile.
"""
import math
import sys
from pathlib import Path

import numpy as np
from manifold3d import CrossSection, Manifold

# ---- the numbers (keep in step with cradle.scad) -------------------------
OPEN = 120.0  # angle between the two boards, degrees
ARM = 100.0  # bracket arm length from the apex, mm
DEPTH = 18.0  # bracket material under each board, mm
THICK = 15.0  # bracket thickness (along the spine), mm
SPINE = 12.0  # board inner edge from the apex: half the spine gap, mm
STOP = 6.0  # height of the stop the board rests against, mm
BOARD = 6.0  # board thickness (plywood, MDF or acrylic), mm
FIT = 0.3  # clearance for a sliding fit, mm
HOLE = 3.4  # M3 bolt
CLIP_W = 12.0  # clamp width along the board edge, mm
POST = 60.0  # clamp post height above the board, mm
FINGER = 32.0  # how far the finger reaches in over the page, mm


def poly(pts):
    """A polygon, whichever way round its points go."""
    a = sum(x0 * y1 - x1 * y0 for (x0, y0), (x1, y1) in zip(pts, pts[1:] + pts[:1]))
    return CrossSection([pts if a > 0 else pts[::-1]])


def rect(x0, y0, x1, y1):
    return poly([(x0, y0), (x1, y0), (x1, y1), (x0, y1)])


def slot(x, y0, y1, d):
    """A slot of width d from (x, y0) to (x, y1), round ends."""
    r = d / 2
    c = CrossSection.circle(r, 32)
    return rect(x - r, y0, x + r, y1) + c.translate((x, y0)) + c.translate((x, y1))


def bracket():
    """Holds the two boards at OPEN degrees. Its underside has two flat
    feet: rocked onto one, that side's board lies level; onto the other,
    the other board does."""
    t = math.radians((180 - OPEN) / 2)  # each board's slope when centred
    u_l = np.array([-math.cos(t), math.sin(t)])  # along the left arm
    u_r = np.array([math.cos(t), math.sin(t)])
    # Down from each arm's top face (perpendicular, away from the V).
    d_l = np.array([-math.sin(t), -math.cos(t)])
    d_r = np.array([math.sin(t), -math.cos(t)])
    end_l, end_r = u_l * ARM, u_r * ARM
    bottom = np.array([0.0, -DEPTH / math.cos(t)])  # where the feet meet
    body = poly(
        [
            tuple(end_l),
            (0.0, 0.0),
            tuple(end_r),
            tuple(end_r + d_r * DEPTH),
            tuple(bottom),
            tuple(end_l + d_l * DEPTH),
        ]
    )
    # A stop at the board's inner edge on each arm (the spine gap).
    for u, sgn in ((u_l, -1), (u_r, 1)):
        a = u * SPINE
        up = np.array([-u[1], u[0]]) * (1 if sgn > 0 else -1)
        w = 4.0
        sunk = a - up * 2.0  # into the arm, so they are one piece
        body += poly(
            [
                tuple(sunk),
                tuple(sunk - u * w),
                tuple(a - u * w + up * STOP),
                tuple(a + up * STOP),
            ]
        )
    return Manifold.extrude(body, THICK)


def clamp():
    """Clips on the board's outer edge; the post holds a finger at any
    height (M3 bolt and nut through the slot)."""
    w = 3.0  # wall
    g = BOARD + FIT
    c = rect(0, -w, w, g + POST)  # the outer wall and post
    c += rect(-15, -w, 0, 0)  # under-jaw
    c += rect(-8, g, 0, g + w)  # top jaw
    c += rect(-15, -w - 1.0, -12, -w)  # a ridge under the jaw: grips
    # The post is thickened (outwards, away from the book) round the slot.
    c += rect(w, g + 4, w + 3, g + POST)
    c -= slot(w, g + 10, g + POST - 6, HOLE)
    return Manifold.extrude(c, CLIP_W)


def finger():
    """Bolted to the post's face; its tip presses the page's outer margin."""
    t = 3.0
    arm = rect(-FINGER, 0, 6, 8)  # reaching in over the page
    bar = rect(0, 0, 6, 24)  # up the post
    tip = rect(-FINGER, -3, -FINGER + 6, 0)  # the one place it touches
    shape = arm + bar + tip
    shape -= CrossSection.circle(HOLE / 2, 32).translate((3, 18))
    return Manifold.extrude(shape, t)


def write_stl(m: Manifold, path: Path):
    mesh = m.to_mesh()
    v = np.asarray(mesh.vert_properties)[:, :3]
    f = np.asarray(mesh.tri_verts)
    with open(path, "w") as out:
        out.write(f"solid {path.stem}\n")
        for a, b, c in f:
            p, q, r = v[a], v[b], v[c]
            n = np.cross(q - p, r - p)
            n = n / (np.linalg.norm(n) or 1)
            out.write(f" facet normal {n[0]:.6f} {n[1]:.6f} {n[2]:.6f}\n  outer loop\n")
            for x in (p, q, r):
                out.write(f"   vertex {x[0]:.4f} {x[1]:.4f} {x[2]:.4f}\n")
            out.write("  endloop\n endfacet\n")
        out.write(f"endsolid {path.stem}\n")


if __name__ == "__main__":
    out = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).parent / "stl")
    out.mkdir(parents=True, exist_ok=True)
    for name, part in (("bracket", bracket()), ("clamp", clamp()), ("finger", finger())):
        assert part.status().name == "NoError" if hasattr(part.status(), "name") else True
        bb = part.bounding_box()
        print(f"{name}: {bb[3]-bb[0]:.0f} × {bb[4]-bb[1]:.0f} × {bb[5]-bb[2]:.0f} mm, "
              f"{part.volume()/1000:.1f} cm³, genus {part.genus()}")
        write_stl(part, out / f"{name}.stl")
