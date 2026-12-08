//! ⚑ Swedish å ä ö are a hard requirement for PageLifter OCR.
//! The fixture is rendered text (Liberation Serif), tilted 1.5° and blurred,
//! so it also exercises the rotated-box path.
use pagelifter_ocr::Reader;

#[test]
fn reads_swedish_exactly() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let img = image::open(dir.join("swedish.png")).unwrap().to_rgb8();
    let want = std::fs::read_to_string(dir.join("swedish.txt")).unwrap();
    let mut r = Reader::load(&Reader::default_dir()).unwrap();
    let page = r.read(&img).unwrap();
    assert_eq!(page.text().trim(), want.trim());
    // Words carry boxes inside the image.
    let w = &page.lines[0].words[0];
    assert_eq!(w.text, "Räksmörgås");
    assert!(
        w.bbox.x0 < 120 && w.bbox.x1 > 200 && w.bbox.x1 < 400,
        "{:?}",
        w.bbox
    );
    // A second reader in the same process works (shared ORT environment).
    let mut r2 = Reader::load(&Reader::default_dir()).unwrap();
    assert_eq!(r2.read(&img).unwrap().text().trim(), want.trim());
}
