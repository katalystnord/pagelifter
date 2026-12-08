//! Searchable PDF: each page is the capture's JPEG, embedded byte for byte
//! (no recompression), with the OCR text laid over it invisibly so it can be
//! searched, selected and copied where it appears on the image.
//!
//! The text uses a glyph-less font, the usual technique for OCR text layers:
//! a tiny generated TrueType font with one blank glyph, every character code
//! (UTF-16 code unit, Identity-H) drawn with it, and a ToUnicode map that
//! gives the code back as the character. Any script works (å ä ö included)
//! and no font file is shipped or licensed.

mod calib;
pub use calib::{calibration_sheet, grid_sheet};

use anyhow::{Context, Result, bail};
use pagelifter_ocr::{PageText, Quad};
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, TextRenderingMode};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

/// One page of the document.
pub struct Page<'a> {
    /// The capture as stored: a baseline or progressive JPEG.
    pub jpeg: &'a [u8],
    /// Pixels per inch on the original — sets the PDF page size.
    pub ppi: f32,
    /// OCR of this very image (same pixel grid), if any.
    pub text: Option<&'a PageText>,
}

/// Glyph advance in text space units per character (DW / 1000).
const ADVANCE: f32 = 0.5;

pub fn searchable_pdf(title: &str, pages: &[Page]) -> Result<Vec<u8>> {
    let mut pdf = Pdf::new();
    let mut next = 1;
    let mut alloc = || {
        let r = Ref::new(next);
        next += 1;
        r
    };
    let catalog = alloc();
    let tree = alloc();
    let info = alloc();
    let font = alloc();
    let cid_font = alloc();
    let descriptor = alloc();
    let font_file = alloc();
    let gid_map = alloc();
    let to_unicode = alloc();

    let page_refs: Vec<(Ref, Ref, Ref)> =
        pages.iter().map(|_| (alloc(), alloc(), alloc())).collect();
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids(page_refs.iter().map(|p| p.0))
        .count(pages.len() as i32);
    pdf.document_info(info)
        .title(TextStr(title))
        .producer(TextStr("PageLifter"));

    for (page, &(page_id, image_id, content_id)) in pages.iter().zip(&page_refs) {
        let j = jpeg_info(page.jpeg).context("page image is not a readable JPEG")?;
        let k = 72.0 / page.ppi;
        let (pw, ph) = (j.width as f32 * k, j.height as f32 * k);

        let mut img = pdf.image_xobject(image_id, page.jpeg);
        img.width(j.width as i32)
            .height(j.height as i32)
            .bits_per_component(8);
        img.filter(Filter::DctDecode);
        match j.components {
            1 => img.color_space().device_gray(),
            3 => img.color_space().device_rgb(),
            4 => img.color_space().device_cmyk(),
            n => bail!("JPEG with {n} components"),
        };
        img.finish();

        let mut c = Content::new();
        c.save_state()
            .transform([pw, 0.0, 0.0, ph, 0.0, 0.0])
            .x_object(Name(b"Im0"))
            .restore_state();
        if let Some(t) = page.text {
            // The OCR must describe this image; scale if it was run on a
            // resized copy.
            let (sx, sy) = (
                j.width as f32 / t.width.max(1) as f32,
                j.height as f32 / t.height.max(1) as f32,
            );
            c.begin_text()
                .set_text_rendering_mode(TextRenderingMode::Invisible)
                .set_font(Name(b"F0"), 1.0);
            for w in t.lines.iter().flat_map(|l| &l.words) {
                let units: Vec<u16> = w.text.encode_utf16().collect();
                if units.is_empty() {
                    continue;
                }
                let m = word_matrix(&w.quad, sx * k, sy * k, ph, units.len());
                let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_be_bytes()).collect();
                c.set_text_matrix(m).show(Str(&bytes));
            }
            c.end_text();
        }
        let data = c.finish();
        pdf.stream(content_id, &data);

        let mut p = pdf.page(page_id);
        p.parent(tree)
            .media_box(Rect::new(0.0, 0.0, pw, ph))
            .contents(content_id);
        let mut res = p.resources();
        res.x_objects().pair(Name(b"Im0"), image_id);
        res.fonts().pair(Name(b"F0"), font);
        res.finish();
        p.finish();
    }

    // The glyph-less font.
    pdf.type0_font(font)
        .base_font(Name(b"GlyphLessFont"))
        .encoding_predefined(Name(b"Identity-H"))
        .descendant_font(cid_font)
        .to_unicode(to_unicode);
    pdf.cid_font(cid_font)
        .subtype(CidFontType::Type2)
        .base_font(Name(b"GlyphLessFont"))
        .system_info(SystemInfo {
            registry: Str(b"Adobe"),
            ordering: Str(b"Identity"),
            supplement: 0,
        })
        .font_descriptor(descriptor)
        .default_width(ADVANCE * 1000.0)
        .cid_to_gid_map_stream(gid_map);
    pdf.font_descriptor(descriptor)
        .name(Name(b"GlyphLessFont"))
        .flags(FontFlags::FIXED_PITCH | FontFlags::SYMBOLIC)
        .bbox(Rect::new(0.0, 0.0, ADVANCE * 1000.0, 1000.0))
        .italic_angle(0.0)
        .ascent(1000.0)
        .descent(0.0)
        .cap_height(1000.0)
        .stem_v(80.0)
        .font_file2(font_file);
    let ttf = glyphless_ttf();
    pdf.stream(font_file, &deflate(&ttf))
        .filter(Filter::FlateDecode)
        .pair(Name(b"Length1"), ttf.len() as i32);
    // Every CID → glyph 1 (the blank).
    let map: Vec<u8> = std::iter::repeat_n([0u8, 1u8], 65536).flatten().collect();
    pdf.stream(gid_map, &deflate(&map))
        .filter(Filter::FlateDecode);
    let cmap = deflate(&identity_to_unicode());
    let mut cm = pdf.cmap(to_unicode, &cmap);
    cm.name(Name(b"Adobe-Identity-UCS"))
        .system_info(SystemInfo {
            registry: Str(b"Adobe"),
            ordering: Str(b"UCS"),
            supplement: 0,
        });
    cm.filter(Filter::FlateDecode);
    cm.finish();

    Ok(pdf.finish())
}

/// Text matrix for a word: baseline along the quad's bottom edge, glyph box as
/// tall as the quad, `n` characters stretched over its length. `kx`, `ky`:
/// image px → PDF points; `ph`: page height in points (PDF y runs up).
fn word_matrix(q: &Quad, kx: f32, ky: f32, ph: f32, n: usize) -> [f32; 6] {
    let [tl, tr, _, bl] = q.0;
    let pt = |p: [f32; 2]| [p[0] * kx, ph - p[1] * ky];
    let (o, r, t) = (pt(bl), pt(tr), pt(tl));
    // Along the text and up from the baseline, in points.
    let along = [r[0] - t[0], r[1] - t[1]];
    let up = [t[0] - o[0], t[1] - o[1]];
    let s = 1.0 / (ADVANCE * n as f32);
    [along[0] * s, along[1] * s, up[0], up[1], o[0], o[1]]
}

struct JpegInfo {
    width: u32,
    height: u32,
    components: u8,
}

/// Reads the frame header (SOF) of a JPEG.
fn jpeg_info(b: &[u8]) -> Option<JpegInfo> {
    if b.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut i = 2;
    loop {
        while *b.get(i)? != 0xFF {
            i += 1;
        }
        while *b.get(i)? == 0xFF {
            i += 1;
        }
        let marker = *b.get(i)?;
        i += 1;
        if matches!(marker, 0xD8 | 0x01 | 0xD0..=0xD7) {
            continue;
        }
        let len = u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]) as usize;
        // SOF0..SOF15 except DHT (C4), JPG (C8), DAC (CC).
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let s = b.get(i + 2..i + 8)?;
            return Some(JpegInfo {
                height: u16::from_be_bytes([s[1], s[2]]) as u32,
                width: u16::from_be_bytes([s[3], s[4]]) as u32,
                components: s[5],
            });
        }
        i += len;
    }
}

fn deflate(data: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(data, 6)
}

/// ToUnicode: every 2-byte code is its own UTF-16 code unit.
fn identity_to_unicode() -> Vec<u8> {
    let mut s = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    // A bfrange may only vary the last byte; surrogates (D8..DF) are skipped.
    let highs: Vec<u32> = (0..=0xFFu32)
        .filter(|h| !(0xD8..=0xDF).contains(h))
        .collect();
    for chunk in highs.chunks(100) {
        s += &format!("{} beginbfrange\n", chunk.len());
        for h in chunk {
            s += &format!("<{h:02X}00> <{h:02X}FF> <{h:02X}00>\n");
        }
        s += "endbfrange\n";
    }
    s += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
    s.into_bytes()
}

/// A minimal TrueType font: glyph 0 (.notdef) and glyph 1, both blank, 500
/// units wide on a 1000-unit em. Tables: head hhea maxp hmtx loca glyf — the
/// set the PDF spec requires for an embedded CIDFontType2 program.
fn glyphless_ttf() -> Vec<u8> {
    let be16 = |v: u16| v.to_be_bytes();
    let be32 = |v: u32| v.to_be_bytes();
    let mut head = Vec::new();
    head.extend(be32(0x0001_0000)); // version
    head.extend(be32(0x0001_0000)); // fontRevision
    head.extend(be32(0)); // checkSumAdjustment (filled in below)
    head.extend(be32(0x5F0F_3CF5)); // magic
    head.extend(be16(0x000B)); // flags
    head.extend(be16(1000)); // unitsPerEm
    head.extend([0u8; 16]); // created, modified
    for v in [0u16, 0, 500, 1000] {
        head.extend(be16(v)); // xMin yMin xMax yMax
    }
    head.extend(be16(0)); // macStyle
    head.extend(be16(8)); // lowestRecPPEM
    head.extend(be16(2)); // fontDirectionHint
    head.extend(be16(0)); // indexToLocFormat: short
    head.extend(be16(0)); // glyphDataFormat
    let mut hhea = Vec::new();
    hhea.extend(be32(0x0001_0000));
    // ascender descender lineGap advanceWidthMax minLSB minRSB xMaxExtent
    // caretSlopeRise caretSlopeRun caretOffset reserved×4 metricDataFormat
    // numberOfHMetrics
    for v in [1000u16, 0, 0, 500, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2] {
        hhea.extend(be16(v));
    }
    let mut maxp = Vec::new();
    maxp.extend(be32(0x0001_0000));
    for v in [2u16, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0] {
        maxp.extend(be16(v));
    }
    let mut hmtx = Vec::new();
    for _ in 0..2 {
        hmtx.extend(be16(500));
        hmtx.extend(be16(0));
    }
    let loca = vec![0u8; 6]; // 3 short offsets, all glyphs empty
    let glyf: Vec<u8> = Vec::new();

    let mut tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
    ];
    tables.sort_by_key(|t| *t.0);
    let n = tables.len() as u16;
    let pow = 1u16 << (15 - n.leading_zeros());
    let mut out = Vec::new();
    out.extend(be32(0x0001_0000));
    out.extend(be16(n));
    out.extend(be16(pow * 16));
    out.extend(be16(pow.trailing_zeros() as u16));
    out.extend(be16(n * 16 - pow * 16));
    let checksum = |d: &[u8]| -> u32 {
        d.chunks(4).fold(0u32, |s, c| {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            s.wrapping_add(u32::from_be_bytes(w))
        })
    };
    let mut offset = 12 + 16 * tables.len();
    let mut head_at = 0;
    for (tag, data) in &tables {
        if *tag == b"head" {
            head_at = offset;
        }
        out.extend(*tag);
        out.extend(be32(checksum(data)));
        out.extend(be32(offset as u32));
        out.extend(be32(data.len() as u32));
        offset += data.len().div_ceil(4) * 4;
    }
    for (_, data) in &tables {
        out.extend(data);
        out.resize(out.len().div_ceil(4) * 4, 0);
    }
    let adj = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
    out[head_at + 8..head_at + 12].copy_from_slice(&be32(adj));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_upright_word() {
        // A 100×20 px word at (10, 30) on a 72 ppi page 200 px high.
        let q = Quad([[10.0, 30.0], [110.0, 30.0], [110.0, 50.0], [10.0, 50.0]]);
        let m = word_matrix(&q, 1.0, 1.0, 200.0, 4);
        // 4 chars × 0.5 em = 2 em → 100 pt: 50 pt per em along x; 20 pt tall.
        assert_eq!(m, [50.0, 0.0, 0.0, 20.0, 10.0, 150.0]);
    }

    #[test]
    fn ttf_is_aligned_and_checksummed() {
        let f = glyphless_ttf();
        assert_eq!(f.len() % 4, 0);
        let sum = f.chunks(4).fold(0u32, |s, c| {
            s.wrapping_add(u32::from_be_bytes([c[0], c[1], c[2], c[3]]))
        });
        assert_eq!(sum, 0xB1B0_AFBA);
    }
}
