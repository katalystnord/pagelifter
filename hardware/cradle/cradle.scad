// PageLifter rocking book cradle: for Facing page, a book shot one page at
// a time under the camera. Parametric; parts.py makes the same parts as STL
// without OpenSCAD (keep the numbers in step).
//
// Two brackets hold two boards (plywood, MDF or acrylic) at OPEN degrees.
// Each bracket's underside has two flat feet: rocked onto one, that side's
// board lies level under the camera; onto the other, the other board does.
// Clamps clip on each board's outer edge; a finger bolted to the clamp's
// post presses the page's outer margin.
//
// part = "bracket" | "clamp" | "finger" | "all"

part = "all";

OPEN   = 120;   // angle between the boards, degrees
ARM    = 100;   // bracket arm length from the apex, mm
DEPTH  = 18;    // bracket material under each board
THICK  = 15;    // bracket thickness (along the spine)
SPINE  = 12;    // board inner edge from the apex: half the spine gap
STOP   = 6;     // height of the stop the board rests against
BOARD  = 6;     // board thickness
FIT    = 0.3;   // clearance
HOLE   = 3.4;   // M3
CLIP_W = 12;    // clamp width along the board edge
POST   = 60;    // clamp post height above the board
FINGER = 32;    // how far the finger reaches in over the page

$fn = 32;
t = (180 - OPEN) / 2;            // each board's slope when centred
ul = [-cos(t), sin(t)];          // along the left arm
ur = [ cos(t), sin(t)];
dl = [-sin(t), -cos(t)];         // down from the left arm's top face
dr = [ sin(t), -cos(t)];

module bracket() {
    linear_extrude(THICK) union() {
        polygon([ul * ARM, [0, 0], ur * ARM, ur * ARM + dr * DEPTH,
                 [0, -DEPTH / cos(t)], ul * ARM + dl * DEPTH]);
        // The stop at each board's inner edge (the spine gap).
        for (s = [[ul, [sin(t), cos(t)]], [ur, [-sin(t), cos(t)]]]) {
            u = s[0]; up = s[1]; a = u * SPINE; w = 4;
            polygon([a - up * 2, a - u * w - up * 2, a - u * w + up * STOP, a + up * STOP]);
        }
    }
}

module slot(x, y0, y1, d) {
    hull() { translate([x, y0]) circle(d = d); translate([x, y1]) circle(d = d); }
}

module clamp() {
    w = 3; g = BOARD + FIT;
    linear_extrude(CLIP_W) difference() {
        union() {
            translate([0, -w]) square([w, g + POST + w]);        // wall and post
            translate([-15, -w]) square([15, w]);                // under-jaw
            translate([-8, g]) square([8, w]);                   // top jaw
            translate([-15, -w - 1]) square([3, 1]);             // grip ridge
            translate([w, g + 4]) square([3, POST - 4]);         // thickened post
        }
        slot(w, g + 10, g + POST - 6, HOLE);
    }
}

module finger() {
    linear_extrude(3) difference() {
        union() {
            translate([-FINGER, 0]) square([FINGER + 6, 8]);     // over the page
            square([6, 24]);                                     // up the post
            translate([-FINGER, -3]) square([6, 3]);             // the tip
        }
        translate([3, 18]) circle(d = HOLE);
    }
}

if (part == "bracket") bracket();
else if (part == "clamp") clamp();
else if (part == "finger") finger();
else {
    bracket();
    translate([0, 100, 0]) for (i = [0:3]) translate([i * 30, 0, 0]) clamp();
    translate([0, 190, 0]) for (i = [0:3]) translate([i * 45, 0, 0]) finger();
}
