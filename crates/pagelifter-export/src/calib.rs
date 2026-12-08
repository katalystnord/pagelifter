//! The printable sheets (see `pagelifter_core::calib`): the camera
//! calibration dot grid and the page-shape millimetre grid.

use pagelifter_core::calib::{GridSheet, Sheet};
use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

const PT_PER_MM: f32 = 72.0 / 25.4;
/// Bézier constant for a quarter circle.
const KAPPA: f32 = 0.552_284_8;

/// The sheet as a one-page PDF, drawn at exact size (vector shapes only).
pub fn calibration_sheet(s: &Sheet) -> Vec<u8> {
    // mm (y down, from the top-left) → PDF points (y up).
    let x = |mm: f32| mm * PT_PER_MM;
    let y = |mm: f32| (s.page_h - mm) * PT_PER_MM;
    let mut c = Content::new();

    // The dots.
    c.set_fill_gray(0.0);
    for (_, _, p, d) in s.dots() {
        let (cx, cy, r) = (x(p[0]), y(p[1]), d / 2.0 * PT_PER_MM);
        let k = r * KAPPA;
        c.move_to(cx + r, cy)
            .cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r)
            .cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy)
            .cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r)
            .cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy)
            .close_path();
    }
    c.fill_nonzero();

    // Two 100 mm check bars (printers can scale each axis differently):
    // across the foot of the sheet and down its left margin.
    let bar_y = s.grid_bottom() + 9.0;
    let bar_x = 6.0;
    c.set_line_width(0.25 * PT_PER_MM);
    let tick = |i: u32| {
        if i.is_multiple_of(10) {
            3.0
        } else if i.is_multiple_of(5) {
            2.0
        } else {
            1.0
        }
    };
    c.move_to(x(s.origin[0]), y(bar_y))
        .line_to(x(s.origin[0] + 100.0), y(bar_y));
    c.move_to(x(bar_x), y(s.origin[1]))
        .line_to(x(bar_x), y(s.origin[1] + 100.0));
    for i in 0..=100 {
        let l = tick(i);
        let hx = s.origin[0] + i as f32;
        c.move_to(x(hx), y(bar_y)).line_to(x(hx), y(bar_y - l));
        let vy = s.origin[1] + i as f32;
        c.move_to(x(bar_x), y(vy)).line_to(x(bar_x + l), y(vy));
    }
    c.stroke();

    let text = |c: &mut Content, font: &[u8], size: f32, at: [f32; 2], t: &str| {
        text(c, s.page_h, font, size, at, t)
    };
    let title = format!(
        "PageLifter camera calibration sheet - A4, {:.0} mm dot grid (v{})",
        s.pitch, s.version
    );
    text(&mut c, b"F2", 12.0, [s.origin[0], 13.0], &title);
    text(
        &mut c,
        b"F1",
        8.5,
        [s.origin[0], 19.0],
        "Print at 100 % / \"Actual size\" - NOT \"Fit to page\". Lay it flat on the mat, fully in view,",
    );
    text(
        &mut c,
        b"F1",
        8.5,
        [s.origin[0], 23.0],
        "and follow the steps under Camera calibration in PageLifter.",
    );
    for i in (0..=100).step_by(10) {
        let label = i.to_string();
        let w = label.len() as f32 * 1.0;
        text(
            &mut c,
            b"F1",
            6.0,
            [s.origin[0] + i as f32 - w / 2.0, bar_y + 4.0],
            &label,
        );
    }
    text(
        &mut c,
        b"F1",
        8.5,
        [s.origin[0], bar_y + 10.0],
        "Check: this bar and the one down the left margin must each measure exactly 100 mm.",
    );
    text(
        &mut c,
        b"F1",
        8.5,
        [s.origin[0], bar_y + 14.0],
        "If they do not, print again at actual size. Keep the sheet clean, flat and unfolded.",
    );

    one_page("PageLifter camera calibration sheet", s.page_w, s.page_h, c)
}

/// A one-page PDF of `c` on a `w` × `h` mm page, with Helvetica as F1 and
/// Helvetica-Bold as F2.
fn one_page(title: &str, w: f32, h: f32, c: Content) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let (catalog, tree, page, content, regular, bold, info) = (
        Ref::new(1),
        Ref::new(2),
        Ref::new(3),
        Ref::new(4),
        Ref::new(5),
        Ref::new(6),
        Ref::new(7),
    );
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree).kids([page]).count(1);
    pdf.document_info(info)
        .title(TextStr(title))
        .producer(TextStr("PageLifter"));
    for (id, name) in [(regular, &b"Helvetica"[..]), (bold, &b"Helvetica-Bold"[..])] {
        pdf.type1_font(id)
            .base_font(Name(name))
            .encoding_predefined(Name(b"WinAnsiEncoding"));
    }
    pdf.stream(content, &c.finish());
    let mut p = pdf.page(page);
    p.parent(tree)
        .media_box(Rect::new(0.0, 0.0, w * PT_PER_MM, h * PT_PER_MM))
        .contents(content);
    let mut res = p.resources();
    res.fonts()
        .pair(Name(b"F1"), regular)
        .pair(Name(b"F2"), bold);
    res.finish();
    p.finish();
    pdf.finish()
}

/// Text at `at` mm (baseline start; y down from the top of an `h` mm page).
/// WinAnsi: plain ASCII only.
fn text(c: &mut Content, h: f32, font: &[u8], size: f32, at: [f32; 2], t: &str) {
    c.begin_text()
        .set_font(Name(font), size)
        .next_line(at[0] * PT_PER_MM, (h - at[1]) * PT_PER_MM)
        .show(Str(t.as_bytes()))
        .end_text();
}

/// The page-shape sheet as a one-page PDF, drawn at exact size: a
/// millimetre grid with bold centimetre lines and a label in every
/// centimetre square.
pub fn grid_sheet(s: &GridSheet) -> Vec<u8> {
    let x = |mm: f32| mm * PT_PER_MM;
    let y = |mm: f32| (s.page_h - mm) * PT_PER_MM;
    let [x0, y0] = s.origin;
    let [x1, y1] = s.end();
    let mut c = Content::new();

    // Lines, lightest first so the bold ones lie on top: every mm (light
    // grey), every 5 mm (dark grey), every cm (black).
    for (step, gray, width) in [(1u32, 0.62, 0.08), (5, 0.35, 0.14), (10, 0.0, 0.3)] {
        c.set_stroke_gray(gray).set_line_width(width * PT_PER_MM);
        for i in (0..=s.cols * 10).step_by(step as usize) {
            if step < 10 && i % (if step == 1 { 5 } else { 10 }) == 0 {
                continue; // drawn by a heavier pass
            }
            let lx = x0 + i as f32;
            c.move_to(x(lx), y(y0)).line_to(x(lx), y(y1));
        }
        for i in (0..=s.rows * 10).step_by(step as usize) {
            if step < 10 && i % (if step == 1 { 5 } else { 10 }) == 0 {
                continue;
            }
            let ly = y0 + i as f32;
            c.move_to(x(x0), y(ly)).line_to(x(x1), y(ly));
        }
        c.stroke();
    }

    // Labels: a white patch, then "col,row" on it.
    c.set_fill_gray(1.0);
    for r in 0..s.rows {
        for col in 0..s.cols {
            let [sx, sy] = s.square(col, r);
            let (bx, by) = (sx + s.label_at[0], sy + s.label_at[1]);
            c.rect(
                x(bx),
                y(by + s.label_box[1]),
                x(s.label_box[0]),
                x(s.label_box[1]),
            );
        }
    }
    c.fill_nonzero();
    c.set_fill_gray(0.0);
    let h = s.page_h;
    for r in 0..s.rows {
        for col in 0..s.cols {
            let [sx, sy] = s.square(col, r);
            let at = [sx + s.label_at[0] + 0.3, sy + s.label_at[1] + 2.1];
            text(&mut c, h, b"F1", 6.0, at, &format!("{col},{r}"));
        }
    }

    let title = format!(
        "PageLifter page-shape sheet - A4, millimetre grid {} x {} cm (v{})",
        s.cols, s.rows, s.version
    );
    text(&mut c, h, b"F2", 10.0, [x0 + 2.0, 8.0], &title);
    text(
        &mut c,
        h,
        b"F1",
        7.5,
        [x0 + 2.0, 12.0],
        "Print at 100 % / \"Actual size\". Lay it into an open book as one of its pages and \
         shoot the spread as usual.",
    );
    text(
        &mut c,
        h,
        b"F1",
        7.5,
        [x0 + 2.0, y1 + 5.0],
        "Check: 10 cm along a bold line must measure exactly 100 mm, across and down. Every \
         square says col,row in cm,",
    );
    text(
        &mut c,
        h,
        b"F1",
        7.5,
        [x0 + 2.0, y1 + 8.5],
        "so you may trim the sheet to the book's page size: any piece of it still works.",
    );
    one_page("PageLifter page-shape sheet", s.page_w, s.page_h, c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pagelifter_core::calib::A4;

    /// Rendered at 100 dpi (when poppler is installed), the dots sit at the
    /// sheet's millimetre positions.
    #[test]
    fn dots_land_at_their_millimetres() {
        let pdf = calibration_sheet(&A4);
        assert!(pdf.starts_with(b"%PDF"));
        let dir = std::env::temp_dir().join(format!("pl-calib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("sheet.pdf");
        std::fs::write(&f, &pdf).unwrap();
        let Ok(o) = std::process::Command::new("pdftoppm")
            .args(["-r", "100", "-gray", "-singlefile"])
            .arg(&f)
            .arg(dir.join("r"))
            .output()
        else {
            return; // poppler not installed
        };
        assert!(o.status.success());
        let pgm = std::fs::read(dir.join("r.pgm")).unwrap();
        // Binary PGM: "P5\nW H\n255\n" then pixels.
        let mut parts = pgm.splitn(4, |&b| b == b'\n');
        let (_, dims, _) = (parts.next(), parts.next().unwrap(), parts.next());
        let px = parts.next().unwrap();
        let dims: Vec<usize> = std::str::from_utf8(dims)
            .unwrap()
            .split(' ')
            .map(|v| v.parse().unwrap())
            .collect();
        let w = dims[0];
        let at = |mm: [f32; 2]| {
            let k = 100.0 / 25.4;
            px[(mm[1] * k) as usize * w + (mm[0] * k) as usize]
        };
        for (c, r, p, _) in A4.dots() {
            assert!(at(p) < 80, "dot ({c},{r}) not black at its centre");
            let between = [p[0] + A4.pitch / 2.0, p[1] + A4.pitch / 2.0];
            if c + 1 < A4.cols && r + 1 < A4.rows {
                assert!(at(between) > 200, "paper between dots at ({c},{r})");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Rendered at 300 dpi (when poppler is installed), the bold lines lie
    /// on whole centimetres and the paper between them is light.
    #[test]
    fn grid_lines_land_on_their_centimetres() {
        use pagelifter_core::calib::GRID_A4 as G;
        let pdf = grid_sheet(&G);
        assert!(pdf.starts_with(b"%PDF"));
        let dir = std::env::temp_dir().join(format!("pl-grid-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("grid.pdf");
        std::fs::write(&f, &pdf).unwrap();
        let Ok(o) = std::process::Command::new("pdftoppm")
            .args(["-r", "300", "-gray", "-singlefile"])
            .arg(&f)
            .arg(dir.join("r"))
            .output()
        else {
            return; // poppler not installed
        };
        assert!(o.status.success());
        let pgm = std::fs::read(dir.join("r.pgm")).unwrap();
        let mut parts = pgm.splitn(4, |&b| b == b'\n');
        let (_, dims, _) = (parts.next(), parts.next().unwrap(), parts.next());
        let px = parts.next().unwrap();
        let w: usize = std::str::from_utf8(dims)
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let k = 300.0 / 25.4;
        let at = |x: f32, y: f32| px[(y * k) as usize * w + (x * k) as usize];
        // Darkest pixel within ±0.2 mm across the line.
        let line_x = |x: f32, y: f32| (-2..=2).map(|d| at(x + d as f32 * 0.1, y)).min().unwrap();
        let line_y = |x: f32, y: f32| (-2..=2).map(|d| at(x, y + d as f32 * 0.1)).min().unwrap();
        for r in 0..G.rows {
            for c in 0..G.cols {
                let [sx, sy] = G.square(c, r);
                // Below the label: the square's left and top bold lines.
                assert!(line_x(sx, sy + 7.5) < 60, "line x={c} at row {r}");
                assert!(line_y(sx + 7.5, sy) < 60, "line y={r} at col {c}");
                // Between mm lines (at x.5 mm) the paper is white.
                assert!(at(sx + 6.5, sy + 7.5) > 220, "paper in ({c},{r})");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
