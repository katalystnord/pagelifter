//! Languages read with a downloaded recogniser (Cyrillic, Greek, Korean). The
//! fixtures are rendered text (Noto Sans, Noto Sans CJK) at half size. Each
//! test passes without checking when its recogniser is not downloaded (as in
//! CI): `cargo test -p pagelifter-app --lib lama -- --ignored` fetches them.
use pagelifter_ocr::{Language, Reader};

fn read(fixture: &str, lang: Language) -> Option<String> {
    if !lang.script()?.downloaded() {
        eprintln!("{}: recogniser not downloaded, not checked", lang.label());
        return None;
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let img = image::open(dir.join(fixture)).unwrap().to_rgb8();
    let mut r = Reader::load(&Reader::default_dir()).unwrap();
    r.set_language(lang).unwrap();
    Some(r.read(&img).unwrap().text())
}

#[test]
fn reads_russian_bulgarian_and_serbian() {
    let Some(t) = read("cyrillic.png", Language::Serbian) else {
        return;
    };
    for want in [
        "Българският език е индоевропейски език",
        "Српски језик: ђак, љубав, њива, џеп, ћерка.",
        "Война и мир — роман Льва Толстого.",
    ] {
        assert!(t.contains(want), "{want:?} not in {t:?}");
    }
}

#[test]
fn reads_ukrainian_letters() {
    let Some(t) = read("ukrainian.png", Language::Ukrainian) else {
        return;
    };
    assert!(t.contains("Україна, їжак, ґанок, Європа."), "{t:?}");
    assert!(t.contains("Ёлка и щука."), "{t:?}");
}

#[test]
fn reads_korean() {
    let Some(t) = read("korean.png", Language::Korean) else {
        return;
    };
    // Spaces after punctuation are not always read.
    let t: String = t.split_whitespace().collect();
    for want in [
        "대한민국은동아시아의한반도남부에위치한",
        "수도는서울특별시이며",
        "국기는태극기",
    ] {
        assert!(t.contains(want), "{want:?} not in {t:?}");
    }
}

/// Without its recogniser a language says what to download, and the
/// reader stays as it was.
#[test]
fn a_missing_recogniser_is_named() {
    if Language::Korean.script().unwrap().downloaded() {
        return;
    }
    let mut r = Reader::load(&Reader::default_dir()).unwrap();
    let e = r.set_language(Language::Korean).unwrap_err().to_string();
    assert!(e.contains("Korean text recogniser"), "{e}");
    assert_eq!(r.language(), Language::Swedish);
}

#[test]
fn reads_greek_with_its_accents() {
    let Some(t) = read("greek.png", Language::Greek) else {
        return;
    };
    for want in [
        "Η ελληνική γλώσσα είναι μία από τις",
        "ινδοευρωπαϊκές γλώσσες. Ομιλείται",
        "στην Ελλάδα και την Κύπρο από το 1974.",
    ] {
        assert!(t.contains(want), "{want:?} not in {t:?}");
    }
}
