//! Drives the real app with the synthetic camera and saves screenshots of the
//! main window in both themes to target/screenshots/ — the "can a peer who
//! didn't build it use only what's on screen?" check (see ~/.claude/CLAUDE.md).

use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pagelifter_app::{AppConfig, CentreMode, PageLifterApp, RailCard, Split, theme::ThemePref};

/// The app tests run one at a time: run together, each with its own text
/// reader and synthetic camera, they starved each other's camera past the
/// app's 8 s still timeout (a load artefact; the ScanMax takes 0.8 s).
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

/// Folds out a card on the rail (left of the page area).
fn open_card(h: &mut Harness<'_, PageLifterApp>, card: &str) {
    h.get_by_role_and_label(Role::Button, card).click();
    for _ in 0..4 {
        h.step();
    }
}

/// Before the first shot: shots of one page each, chosen in the Pages
/// card (left as it was found).
fn one_page_shots(h: &mut Harness<'_, PageLifterApp>) {
    let was = h.state().rail;
    if was != Some(RailCard::Pages) {
        open_card(h, "Pages");
    }
    h.get_by_label("One page").click();
    for _ in 0..3 {
        h.step();
    }
    assert_eq!(h.state().new_split, Split::One);
    if was != Some(RailCard::Pages) {
        open_card(h, "Pages");
    }
}

/// Scrolls the widget into view (as a user scrolls the panel), then
/// clicks it.
fn scroll_and_click(h: &mut Harness<'_, PageLifterApp>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label(label).click();
}

/// Opens "Pages to check" and picks `entry` until `page` is shown: under a
/// loaded machine (the whole suite at once) one click can land on a frame
/// where the popup is still settling.
fn pick_check(h: &mut Harness<'_, PageLifterApp>, entry: &str, page: u64) {
    let t = Instant::now();
    while h.state().selected != Some(page) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "{entry} never showed its page"
        );
        if h.query_by_label(entry).is_none() {
            h.get_by_label("Pages to check: 2").click();
            for _ in 0..3 {
                h.step();
            }
        }
        h.get_by_label(entry).click();
        for _ in 0..4 {
            h.step();
        }
    }
}

fn wait(h: &mut Harness<'_, PageLifterApp>, what: &str, done: impl Fn(&PageLifterApp) -> bool) {
    let t = Instant::now();
    while !done(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "timed out waiting for {what} ({})",
            h.state().status_for_test()
        );
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn main_window_both_themes() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();

    for (name, pref, theme) in [
        ("dark", ThemePref::Dark, egui::Theme::Dark),
        ("light", ThemePref::Light, egui::Theme::Light),
    ] {
        let config = AppConfig {
            fake_camera: true,
            fake_still: None,
            projects_root: root.path().join(name),
            config_dir: root.path().join(name).join("config"),
            scan_button: false,
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(1600.0, 1000.0))
            .with_theme(theme)
            .build_eframe(|cc| PageLifterApp::new(cc, config));
        h.state_mut().theme = pref;

        wait(&mut h, "live preview", |a| a.has_live_image());
        for _ in 0..5 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("01-empty-{name}.png")))
            .unwrap();
        // The top bar is the header bar: the window's own buttons at its right.
        for b in ["Minimise", "Maximise", "Close"] {
            h.get_by_role_and_label(Role::Button, b);
        }

        for n in 1..=3 {
            h.key_press(egui::Key::Space);
            wait(&mut h, "capture", |a| a.page_count() == n);
            wait(&mut h, "decoded page", |a| a.decoded_pages() == n);
            std::thread::sleep(Duration::from_millis(300)); // debounce
        }
        for _ in 0..5 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("02-three-pages-{name}.png")))
            .unwrap();

        // All pages: grid, select two by checkbox, remove, undo.
        h.get_by_label("All pages (3)").click();
        h.step();
        h.step();
        assert_eq!(h.state().mode, CentreMode::Grid);
        h.get_by_role_and_label(Role::CheckBox, "Shot 1").click();
        h.step();
        h.step();
        h.get_by_role_and_label(Role::CheckBox, "Shot 3").click();
        h.step();
        h.step();
        assert_eq!(h.state().grid_selection(), vec![1, 3]);
        for _ in 0..3 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("04-grid-two-selected-{name}.png")))
            .unwrap();
        h.get_by_label("Remove 2 pages").click();
        h.step();
        h.step();
        assert_eq!(h.state().page_count(), 1);
        h.step();
        h.render()
            .unwrap()
            .save(out.join(format!("05-grid-removed-{name}.png")))
            .unwrap();
        h.get_by_label("Undo remove (2)").click();
        h.step();
        h.step();
        assert_eq!(h.state().page_count(), 3);

        // Open page 3 from the grid, then step back and forth.
        h.get_by_label("Select none").click();
        h.step();
        h.step();
        h.get_by_role_and_label(Role::CheckBox, "Shot 3").click();
        h.step();
        h.step();
        h.get_by_label("Open").click();
        h.step();
        h.step();
        assert_eq!(h.state().mode, CentreMode::Page);
        h.get_by_label("‹ Previous").click();
        h.step();
        h.step();
        h.get_by_label("Next ›").click();
        h.step();
        h.step();
        assert_eq!(h.state().selected, Some(3));

        // Deep zoom on that page: 100 % must show full-resolution detail.
        h.get_all_by_label("100 %").last().unwrap().click(); // the sharpness bar can also read "100 %"
        wait(&mut h, "full-resolution detail", |a| a.has_detail());
        for _ in 0..5 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("03-zoom-100-{name}.png")))
            .unwrap();
        // Changing view snaps back to Fit.
        h.get_by_label("All pages (3)").click();
        h.step();
        h.step();
        assert_eq!(h.state().view.zoom, 1.0);
        h.get_by_label("Page").click();
        h.step();
        h.step();
        h.get_all_by_label("100 %").last().unwrap().click();
        h.step();
        h.step();
        assert!(h.state().view.zoom > 1.0);
        h.get_by_label("Fit").click();
        h.step();
        h.step();
        assert_eq!(h.state().view.zoom, 1.0);
    }
}

/// Same flow against the real ScanMax (run with `--ignored`; needs the camera
/// plugged in and the udev rule installed).
#[test]
#[ignore]
fn main_window_real_scanmax() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let config = AppConfig {
        fake_camera: false,
        fake_still: None,
        projects_root: root.path().into(),
        config_dir: root.path().join("config"),
        scan_button: true,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Dark)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    wait(&mut h, "live preview", |a| a.has_live_image());
    // let autofocus settle
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(3) {
        h.step();
        std::thread::sleep(Duration::from_millis(30));
    }
    h.render()
        .unwrap()
        .save(out.join("10-scanmax-live.png"))
        .unwrap();
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 1);
    wait(&mut h, "decoded page", |a| a.decoded_pages() == 1);
    for _ in 0..5 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("11-scanmax-captured.png"))
        .unwrap();
    wait(&mut h, "page processing", |a| a.pages_finished() == 1);
    h.get_by_label("Page").click();
    for _ in 0..5 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("12-scanmax-flattened.png"))
        .unwrap();
    h.get_by_label("Original").click();
    for _ in 0..5 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("13-scanmax-original-outline.png"))
        .unwrap();
    h.get_all_by_label("100 %").last().unwrap().click();
    wait(&mut h, "full-resolution detail", |a| a.has_detail());
    for _ in 0..5 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("14-scanmax-zoom-100.png"))
        .unwrap();
}

/// Capture → text recognition → searchable PDF, through the UI only: the
/// synthetic camera returns a rendered Swedish page, the Text section shows
/// what was read, "Show text boxes" outlines it, "Export PDF" writes the file
/// and its text layer gives å ä ö back.
#[test]
fn text_and_pdf_export() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../pagelifter-ocr/tests/fixtures/swedish.png");
    // The rendered Swedish page lying on the dark mat.
    let still = root.path().join("swedish.jpg");
    let page = image::open(&fixture).unwrap().to_rgb8();
    let mut shot = image::RgbImage::from_pixel(2400, 1500, image::Rgb([20, 20, 22]));
    image::imageops::overlay(&mut shot, &page, 500, 480);
    // A thumb holding the sheet: its hand on the mat, the tip on the left
    // margin (clear of the text).
    let skin = image::Rgb([200, 150, 120]);
    for (x0, x1, y0, y1) in [(250, 400, 640, 900), (380, 545, 700, 780)] {
        for y in y0..y1 {
            for x in x0..x1 {
                shot.put_pixel(x, y, skin);
            }
        }
    }
    shot.save(&still).unwrap();

    for (name, pref, theme) in [
        ("dark", ThemePref::Dark, egui::Theme::Dark),
        ("light", ThemePref::Light, egui::Theme::Light),
    ] {
        let config = AppConfig {
            fake_camera: true,
            fake_still: Some(still.clone()),
            projects_root: root.path().join(name),
            config_dir: root.path().join(name).join("config"),
            scan_button: false,
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(1600.0, 1000.0))
            .with_theme(theme)
            .build_eframe(|cc| PageLifterApp::new(cc, config));
        h.state_mut().theme = pref;
        wait(&mut h, "live preview", |a| a.has_live_image());
        // The calibration sheet, from Calibration on the rail.
        open_card(&mut h, "Calibration");
        h.get_by_label("Save calibration sheet (PDF)").click();
        for _ in 0..3 {
            h.step();
        }
        let sheet = h
            .state()
            .calibration_sheet_saved()
            .unwrap()
            .expect("sheet saved");
        assert!(std::fs::read(&sheet).unwrap().starts_with(b"%PDF"));
        // The page-shape sheet, further down the same card.
        h.get_by_label("Save page-shape sheet (PDF)").click();
        for _ in 0..3 {
            h.step();
        }
        let grid = h
            .state()
            .shape_sheet_saved()
            .unwrap()
            .expect("page-shape sheet saved");
        assert!(std::fs::read(&grid).unwrap().starts_with(b"%PDF"));
        h.render()
            .unwrap()
            .save(out.join(format!("11-calibration-sheet-{name}.png")))
            .unwrap();
        open_card(&mut h, "Calibration");
        assert_eq!(h.state().rail, None, "pressed again, folded away");
        // A single sheet, not a book spread: chosen in the Pages card.
        one_page_shots(&mut h);

        for n in 1..=2 {
            h.key_press(egui::Key::Space);
            wait(&mut h, "capture", |a| a.page_count() == n);
            wait(&mut h, "decoded page", |a| a.decoded_pages() == n);
            std::thread::sleep(Duration::from_millis(300));
        }
        wait(&mut h, "page processing", |a| a.pages_finished() == 2);
        let last = h.state().last_page_id().unwrap();
        assert_eq!(h.state().flat_pages(last), Some(1), "one cropped page");
        assert_eq!(h.state().fingers_found(last), Some(1), "the thumb");
        h.get_by_label("Page").click();
        h.step();
        h.step();
        h.render()
            .unwrap()
            .save(out.join(format!("debug-{name}.png")))
            .unwrap();
        h.get_by_label("Original").click();
        for _ in 0..3 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("10-finger-original-{name}.png")))
            .unwrap();
        h.get_by_label("Flattened").click();
        h.step();
        h.get_by_label("Show text boxes on the page").click();
        for _ in 0..4 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("08-text-{name}.png")))
            .unwrap();

        // Page tools: crop this page, make it the reference, crop the book to it.
        let first = h.state().first_page_id().unwrap();
        h.state_mut()
            .set_page_crop(last, 0, Some([0.02, 0.03, 0.98, 0.97]));
        h.step();
        open_card(&mut h, "Crop");
        scroll_and_click(&mut h, "Set as reference");
        for _ in 0..3 {
            h.step();
        }
        h.get_by_label("Line up the text with the reference")
            .scroll_to_me();
        for _ in 0..3 {
            h.step();
        }
        h.get_by_label_contains("Crop every page to the reference")
            .click();
        h.step();
        let c1 = h
            .state()
            .crop_of(first, 0)
            .expect("page 1 cropped to the reference");
        assert!(((c1[2] - c1[0]) - 0.96).abs() < 0.02, "{c1:?}");
        // Lined up by the text: the same top margin, and the facing page
        // mirrored as far as it goes (this page's text sits in a corner, so
        // the full mirror would leave the page; the crop stops at its edge).
        let (r, f) = (
            h.state().text_margins(last, 0).unwrap(),
            h.state().text_margins(first, 0).unwrap(),
        );
        assert!((f[1] - r[1]).abs() < 0.5, "reference {r:?} first {f:?}");
        assert!(f[0] > r[0] + 5.0, "reference {r:?} first {f:?}");
        assert!(c1[0].abs() < 1e-4, "at the page's edge: {c1:?}");
        assert!(((c1[3] - c1[1]) - 0.94).abs() < 0.02, "{c1:?}");
        assert!(h.state().crop_edit, "the Crop card is the crop tool");
        h.render()
            .unwrap()
            .save(out.join(format!("15-crop-{name}.png")))
            .unwrap();
        open_card(&mut h, "Crop");
        assert!(!h.state().crop_edit);

        h.get_by_label("Export PDF").click();
        wait(&mut h, "PDF export", |a| a.export_outcome().is_some());
        for _ in 0..3 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("09-exported-{name}.png")))
            .unwrap();
        let pdf = h.state().export_outcome().unwrap().expect("export ok");
        assert!(pdf.exists());
        // The text layer reads back exactly (when poppler-utils is installed).
        if let Ok(o) = std::process::Command::new("pdftotext")
            .arg(&pdf)
            .arg("-")
            .output()
        {
            let text = String::from_utf8_lossy(&o.stdout);
            assert!(text.contains("Räksmörgås"), "{text}");
            assert!(text.contains("ÅÄÖ åäö"), "{text}");
            assert_eq!(text.matches("Räksmörgås").count(), 2, "two pages");
        }
    }
}

/// "Level text lines" is on at first, on show in the Pages card beside AI
/// flattening, and turning it off is remembered.
#[test]
fn level_text_lines_on_show_and_remembered() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: None,
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Dark)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    wait(&mut h, "live preview", |a| a.has_live_image());
    one_page_shots(&mut h);
    open_card(&mut h, "Pages");
    assert!(h.state().level_lines);
    h.get_by_label("Level text lines").click();
    for _ in 0..3 {
        h.step();
    }
    assert!(!h.state().level_lines);
    let saved = std::fs::read_to_string(root.path().join("config/settings.json")).unwrap();
    assert!(saved.contains("\"level_lines\": false"), "{saved}");
}

/// AI flattening, turned on in Settings: the page is still made, keeps its
/// size, and its text still reads exactly; the choice is remembered.
#[test]
fn ai_flattening_from_settings() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../pagelifter-ocr/tests/fixtures/swedish.png");
    let still = root.path().join("swedish.jpg");
    let page = image::open(&fixture).unwrap().to_rgb8();
    let mut shot = image::RgbImage::from_pixel(2400, 1500, image::Rgb([20, 20, 22]));
    image::imageops::overlay(&mut shot, &page, 500, 480);
    shot.save(&still).unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: Some(still.clone()),
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Dark)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Dark;
    wait(&mut h, "live preview", |a| a.has_live_image());
    one_page_shots(&mut h);
    open_card(&mut h, "Pages");
    h.get_by_label("AI flattening").click();
    for _ in 0..3 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("18-ai-flattening-settings.png"))
        .unwrap();
    let saved = std::fs::read_to_string(root.path().join("config/settings.json")).unwrap();
    assert!(saved.contains("\"ai_flatten\": true"), "{saved}");
    h.key_press(egui::Key::Escape);
    h.step();

    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 1);
    wait(&mut h, "page processing", |a| a.pages_finished() == 1);
    let id = h.state().last_page_id().unwrap();
    assert_eq!(h.state().flat_pages(id), Some(1));
    let text = h.state().page_texts(id).unwrap()[0].text();
    assert!(text.contains("Räksmörgås"), "{text}");
    assert!(text.contains("ÅÄÖ åäö"), "{text}");
    open_card(&mut h, "Pages");
    h.get_by_label_contains("(edges + AI)");
}

/// Voice capture: the Voice toggle in the bottom bar starts listening
/// (the synthetic camera has no microphone, so it listens to silence), and
/// a heard "scan" captures, recorded as a voice capture; remembered.
#[test]
fn voice_capture() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: None,
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Light)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Light;
    wait(&mut h, "live preview", |a| a.has_live_image());
    h.get_by_label("Voice").click();
    wait(&mut h, "listening", |a| a.voice_listening());
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label("Say \u{201c}scan\u{201d}");
    h.render()
        .unwrap()
        .save(out.join("19-voice-light.png"))
        .unwrap();
    let saved = std::fs::read_to_string(root.path().join("config/settings.json")).unwrap();
    assert!(saved.contains("\"voice\": true"), "{saved}");
    // Other words do nothing; "scan" captures.
    h.state_mut().heard("light_up");
    h.step();
    assert_eq!(h.state().page_count(), 0);
    h.state_mut().heard("scan");
    wait(&mut h, "capture", |a| a.page_count() == 1);
    // Text recognition (ONNX Runtime via `ort`) works with the voice
    // spotter (its own ONNX Runtime) loaded in the same process.
    wait(&mut h, "page processing", |a| a.pages_finished() == 1);
    let id = h.state().last_page_id().unwrap();
    assert!(h.state().page_texts(id).is_some());
    // The Settings card shows it too, with the microphone choice.
    h.get_by_label("      Settings").click();
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label("Say \u{201c}scan\u{201d} to capture");
    h.get_by_label_contains("Listening on test audio");
    h.render()
        .unwrap()
        .save(out.join("20-voice-settings-light.png"))
        .unwrap();
}

/// Crash recovery: a book being scanned when PageLifter stopped (the
/// running marker left behind, the last shot on disk but not yet in the
/// page list) opens again at start with every page, and says so. Open…
/// lists the projects.
#[test]
fn a_crashed_scan_opens_again() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let projects = root.path().join("p");
    let config_dir = root.path().join("config");
    let config = || AppConfig {
        fake_camera: true,
        fake_still: None,
        projects_root: projects.clone(),
        config_dir: config_dir.clone(),
        scan_button: false,
    };
    // First run: three pages, then "the crash".
    {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1600.0, 1000.0))
            .build_eframe(|cc| PageLifterApp::new(cc, config()));
        wait(&mut h, "live preview", |a| a.has_live_image());
        for n in 1..=3 {
            h.key_press(egui::Key::Space);
            wait(&mut h, "capture before the crash", |a| a.page_count() == n);
            std::thread::sleep(Duration::from_millis(300));
        }
        h.step();
        // No on_exit: the window just goes away, as in a crash.
    }
    assert!(config_dir.join("running").exists());
    let dir = std::fs::read_dir(&projects)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    // The last shot was on disk but the page list was not yet saved.
    let pj = dir.join("project.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&pj).unwrap()).unwrap();
    v["pages"].as_array_mut().unwrap().pop();
    std::fs::write(&pj, serde_json::to_vec(&v).unwrap()).unwrap();

    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Dark)
        .build_eframe(|cc| PageLifterApp::new(cc, config()));
    h.state_mut().theme = ThemePref::Dark;
    assert_eq!(h.state().page_count(), 3, "all three pages, one recovered");
    wait(&mut h, "pages shown", |a| a.decoded_pages() == 3);
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label_contains("stopped unexpectedly");
    h.get_by_label_contains("1 capture taken just before the stop was put back");
    h.render()
        .unwrap()
        .save(out.join("21-reopened-after-crash-dark.png"))
        .unwrap();
    // New captures go on at its end.
    wait(&mut h, "live preview", |a| a.has_live_image());
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture after reopening", |a| a.page_count() == 4);
    // Open… lists it.
    h.get_by_label("Open…").click();
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label_contains("Untitled  ·  4 pages");
    h.render()
        .unwrap()
        .save(out.join("22-open-project-dark.png"))
        .unwrap();
}

/// Holders: the empty mat is measured, a yellow finger cot on it is
/// taught (Settings), and the cot lying wholly on a page is then found and
/// painted out — not found without teaching.
#[test]
fn a_taught_holder_is_painted_out() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let px = 265.0 / 25.4 * 0.5; // the synthetic still is half the ScanMax's width
    let mat = image::Rgb([33u8, 34, 34]);
    let cot = image::Rgb([225u8, 190, 40]);
    let rect = |img: &mut image::RgbImage, x: f32, y: f32, w: f32, h: f32, c: image::Rgb<u8>| {
        for yy in (y * px) as u32..((y + h) * px) as u32 {
            for xx in (x * px) as u32..((x + w) * px) as u32 {
                img.put_pixel(xx, yy, c);
            }
        }
    };
    let save = |img: &image::RgbImage, name: &str| {
        let p = root.path().join(name);
        img.save(&p).unwrap();
        p
    };
    let empty = image::RgbImage::from_pixel(3264, 2448, mat);
    let mut held = empty.clone();
    rect(&mut held, 150.0, 120.0, 22.0, 30.0, cot);
    let mut book = empty.clone();
    rect(
        &mut book,
        60.0,
        20.0,
        150.0,
        200.0,
        image::Rgb([232, 228, 218]),
    );
    for k in 0..28 {
        rect(
            &mut book,
            75.0,
            35.0 + k as f32 * 6.0,
            120.0,
            2.0,
            image::Rgb([30, 30, 30]),
        );
    }
    rect(&mut book, 130.0, 110.0, 20.0, 28.0, cot);
    let (empty, held, book) = (
        save(&empty, "empty.jpg"),
        save(&held, "held.jpg"),
        save(&book, "book.jpg"),
    );

    let config = AppConfig {
        fake_camera: true,
        fake_still: Some(empty),
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1100.0))
        .with_theme(egui::Theme::Light)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Light;
    wait(&mut h, "live preview", |a| a.has_live_image());
    one_page_shots(&mut h);
    open_card(&mut h, "Mat");
    h.get_by_label("Measure empty mat").click();
    let t = Instant::now();
    while h.query_by_label("Measure empty mat again").is_none() {
        assert!(t.elapsed() < Duration::from_secs(30), "empty mat");
        h.step();
    }
    // The measured mat also watches for a moved camera, and says whether
    // this mat can show one.
    let t = Instant::now();
    while h.query_by_label_contains("Camera position:").is_none()
        && h.query_by_label_contains("A moved camera cannot be seen")
            .is_none()
    {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "camera position line"
        );
        h.step();
    }
    h.state_mut().set_fake_still(held);
    wait(&mut h, "live preview", |a| a.has_live_image());
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label("Teach holders").click();
    wait(&mut h, "holder taught", |a| a.holders_taught() == 1);
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label_contains("Holder 1");
    h.render()
        .unwrap()
        .save(out.join("23-holders-mat-card-light.png"))
        .unwrap();
    h.key_press(egui::Key::Escape);
    h.step();

    h.state_mut().set_fake_still(book);
    wait(&mut h, "live preview", |a| a.has_live_image());
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 1);
    wait(&mut h, "page processing", |a| a.pages_finished() == 1);
    let id = h.state().last_page_id().unwrap();
    assert_eq!(h.state().fingers_found(id), Some(1), "the cot on the page");
}

/// Given a capture with a striped finger cot and the hand wearing it over
/// the page's edge, the right panel says that the cot and the hand were
/// removed with AI, the page has no yellow left where the cot lay, and
/// the visible checkbox turns it off (back to painting with the paper
/// colour).
#[test]
fn striped_finger_cots_are_removed_with_ai() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let mut img = image::RgbImage::from_pixel(3264, 2448, image::Rgb([33u8, 34, 34]));
    let fill =
        |img: &mut image::RgbImage, x0: u32, x1: u32, y0: u32, y1: u32, c: image::Rgb<u8>| {
            for y in y0..y1 {
                for x in x0..x1 {
                    img.put_pixel(x, y, c);
                }
            }
        };
    fill(&mut img, 700, 2500, 300, 2150, image::Rgb([232, 228, 218]));
    for k in 0..40 {
        let y = 420 + k * 40;
        fill(&mut img, 860, 2340, y, y + 12, image::Rgb([30, 30, 30]));
    }
    // The hand on the mat, the cot over the page's left edge.
    fill(&mut img, 200, 560, 1000, 1400, image::Rgb([205, 150, 125]));
    fill(&mut img, 540, 900, 1120, 1260, image::Rgb([215, 200, 40]));
    for x in (560..860).step_by(24) {
        fill(&mut img, x, x + 10, 1120, 1260, image::Rgb([15, 15, 15]));
    }
    let still = root.path().join("cot.jpg");
    img.save(&still).unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: Some(still),
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1100.0))
        .with_theme(egui::Theme::Light)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Light;
    wait(&mut h, "live preview", |a| a.has_live_image());
    one_page_shots(&mut h);
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 1);
    wait(&mut h, "page processing", |a| a.pages_finished() == 1);
    let id = h.state().last_page_id().unwrap();
    assert_eq!(h.state().ai_cots(id), Some(1));
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label_contains("1 finger cot and the hand wearing it removed with AI");
    h.get_by_label("Remove finger cots with AI");
    h.render()
        .unwrap()
        .save(out.join("44-finger-cots-removed-with-ai-light.png"))
        .unwrap();
    // Off: painted with the paper colour again, as before.
    scroll_and_click(&mut h, "Remove finger cots with AI");
    for _ in 0..3 {
        h.step();
    }
    wait(&mut h, "page processing", |a| {
        a.pages_finished() == 1 && a.fingers_found(id).is_some()
    });
    assert_eq!(h.state().ai_cots(id), None);
    for _ in 0..3 {
        h.step();
    }
    assert!(h.query_by_label_contains("removed with AI").is_none());
}

/// A printed book page: body text and the page number centred in the
/// footer, `w`×`h` px, upside down when `flip`.
fn book_page(number: u32, w: u32, h: u32, flip: bool) -> image::RgbImage {
    use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
    let font = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR).unwrap();
    let mut img = image::RgbImage::from_pixel(w, h, image::Rgb([236, 232, 222]));
    let mut draw = |text: &str, x: f32, y: f32, size: f32| {
        let f = font.as_scaled(PxScale::from(size));
        let mut pen = x;
        for ch in text.chars() {
            let g = f.scaled_glyph(ch);
            let adv = f.h_advance(g.id);
            if let Some(o) = font.outline_glyph(ab_glyph::Glyph {
                position: ab_glyph::point(pen, y + f.ascent()),
                ..g
            }) {
                let b = o.px_bounds();
                o.draw(|gx, gy, c| {
                    let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                    if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                        let p = img.get_pixel_mut(px as u32, py as u32);
                        for v in p.0.iter_mut() {
                            *v = (*v as f32 * (1.0 - c) + 25.0 * c) as u8;
                        }
                    }
                });
            }
            pen += adv;
        }
    };
    let body = [
        "Det var en gång en bok som",
        "skulle skannas sida för sida,",
        "och ingen sida fick saknas.",
        "Varje uppslag fotograferades",
        "ovanifrån medan boken låg",
        "öppen på den mörka mattan.",
        "Sidnumren längst ned visar",
        "om någon sida hoppades över",
        "eller togs två gånger. Så",
        "fortsatte arbetet i timmar,",
        "sida efter sida, tills hela",
        "boken var läst och sparad.",
    ];
    let size = h as f32 / 34.0;
    for (k, line) in body.iter().enumerate() {
        draw(
            line,
            w as f32 * 0.1,
            h as f32 * 0.1 + k as f32 * size * 1.6,
            size,
        );
    }
    let n = number.to_string();
    draw(&n, w as f32 / 2.0 - size * 0.6, h as f32 * 0.92, size);
    if flip {
        image::imageops::rotate180(&img)
    } else {
        img
    }
}

/// The checks on the book: pages 21, 22 (shot upside down), 24, 25, 26
/// (blurred) and a blank page. Page 22 is turned the right way up; the
/// bottom bar's "Pages to check" lists that page 23 is missing and that
/// page 26's text is blurred, each entry opening its page; the blank page
/// is marked as such.
#[test]
fn page_numbers_and_upside_down_pages() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let book = [
        (21, false),
        (22, true),
        (24, false),
        (25, false),
        (26, false),
        (0, false),
    ];
    let shots: Vec<_> = book
        .into_iter()
        .map(|(n, flip)| {
            let mut shot = image::RgbImage::from_pixel(3264, 2448, image::Rgb([33, 34, 34]));
            let page = match n {
                0 => image::RgbImage::from_pixel(1300, 1900, image::Rgb([236, 232, 222])),
                26 => image::imageops::blur(&book_page(n, 1300, 1900, flip), 4.0),
                _ => book_page(n, 1300, 1900, flip),
            };
            image::imageops::overlay(&mut shot, &page, 980, 270);
            let p = root.path().join(format!("p{n}.jpg"));
            shot.save(&p).unwrap();
            p
        })
        .collect();
    let config = AppConfig {
        fake_camera: true,
        fake_still: Some(shots[0].clone()),
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Dark)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Dark;
    wait(&mut h, "live preview", |a| a.has_live_image());
    one_page_shots(&mut h);
    for (k, shot) in shots.iter().enumerate() {
        if k > 0 {
            h.state_mut().set_fake_still(shot.clone());
            wait(&mut h, "live preview", |a| a.has_live_image());
        }
        h.key_press(egui::Key::Space);
        wait(&mut h, "capture", |a| a.page_count() == k + 1);
        wait(&mut h, "decoded page", |a| a.decoded_pages() == k + 1);
    }
    wait(&mut h, "page processing", |a| {
        a.pages_finished() == shots.len()
    });
    for _ in 0..3 {
        h.step();
    }
    let ids = h.state().page_ids();
    let turned: Vec<_> = ids.iter().map(|&id| h.state().pages_turned(id)).collect();
    assert_eq!(turned, [0, 180, 0, 0, 0, 0].map(|d| vec![d]));
    let numbers: Vec<_> = ids
        .iter()
        .map(|&id| h.state().printed_number(id, 0))
        .collect();
    assert_eq!(
        numbers,
        [Some(21), Some(22), Some(24), Some(25), Some(26), None]
    );
    let issues: Vec<_> = h
        .state()
        .to_check
        .iter()
        .map(|(_, why)| why.clone())
        .collect();
    assert_eq!(issues.len(), 2, "{issues:?}");
    assert_eq!(
        issues[0],
        "Page 3: Page 23 seems to be missing (numbers jump from 22 to 24)."
    );
    assert!(issues[1].starts_with("Page 5: blurred text"), "{issues:?}");
    assert_eq!(h.state().blank_pages(), vec![ids[5]]);

    h.get_by_label("Pages to check: 2").click();
    for _ in 0..3 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("24-pages-to-check-dark.png"))
        .unwrap();
    pick_check(&mut h, &issues[0], ids[2]);
    assert_eq!(h.state().mode, CentreMode::Page);
    for (name, pref) in [("dark", ThemePref::Dark), ("light", ThemePref::Light)] {
        h.state_mut().theme = pref;
        for _ in 0..4 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("25-page-number-gap-{name}.png")))
            .unwrap();
    }
    // The blurred page, then the blank one.
    pick_check(&mut h, &issues[1], ids[4]);
    h.render()
        .unwrap()
        .save(out.join("26-blurred-page-light.png"))
        .unwrap();
    h.get_by_label("Next ›").click();
    for _ in 0..4 {
        h.step();
    }
    h.get_by_label_contains("is blank — kept in the PDF");

    // Turning by hand: page 22 (turned automatically) put back as shot,
    // then left to PageLifter again.
    h.state_mut().selected = Some(ids[1]);
    for _ in 0..3 {
        h.step();
    }
    assert_eq!(h.state().pages_turned(ids[1]), vec![180]);
    open_card(&mut h, "Pages");
    scroll_and_click(&mut h, "Turn round");
    wait(&mut h, "page 22 as shot", |a| {
        a.pages_turned(ids[1]) == vec![0]
    });
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label("The page: not turned (by hand)");
    h.render()
        .unwrap()
        .save(out.join("34-turned-by-hand-light.png"))
        .unwrap();
    // The turn's Automatic (the shot's split above has one too).
    h.get_all_by_label("Automatic")
        .last()
        .unwrap()
        .scroll_to_me();
    for _ in 0..3 {
        h.step();
    }
    h.get_all_by_label("Automatic").last().unwrap().click();
    wait(&mut h, "page 22 turned again", |a| {
        a.pages_turned(ids[1]) == vec![180]
    });
}

/// Page look: a page shot, then "Whiter paper" and "Black and white" from
/// its Pages section. The page is remade from its colour master without
/// reading the text again, saved in one channel, and exported.
#[test]
fn page_look_black_and_white() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let mut shot = image::RgbImage::from_pixel(3264, 2448, image::Rgb([33, 34, 34]));
    // Yellowed paper, as old books are.
    let mut page = book_page(7, 1300, 1900, false);
    for p in page.pixels_mut() {
        p[2] = (p[2] as f32 * 0.8) as u8;
    }
    image::imageops::overlay(&mut shot, &page, 980, 270);
    let still = root.path().join("page.jpg");
    shot.save(&still).unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: Some(still),
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Light)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Light;
    wait(&mut h, "live preview", |a| a.has_live_image());
    one_page_shots(&mut h);
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 1);
    wait(&mut h, "page processing", |a| a.pages_finished() == 1);
    let id = h.state().last_page_id().unwrap();
    assert!(h.state().processing_secs(id).is_some(), "read once");
    let file = h.state().page_files(id)[0].clone();
    assert_eq!(image::open(&file).unwrap().color(), image::ColorType::Rgb8);

    scroll_and_click(&mut h, "Whiter paper");
    for _ in 0..3 {
        h.step();
    }
    scroll_and_click(&mut h, "Black and white");
    wait(&mut h, "new look", |a| {
        a.pages_finished() == 1
            && a.page_files(id).len() == 1
            && image::open(&file).is_ok_and(|i| i.color() == image::ColorType::L8)
    });
    assert_eq!(
        h.state().processing_secs(id),
        None,
        "remade from the master, text not read again"
    );
    let img = image::open(&file).unwrap();
    assert_eq!(img.color(), image::ColorType::L8);
    let g = img.to_luma8();
    let mid = g.as_raw().iter().filter(|&&v| v > 60 && v < 195).count();
    assert!(
        mid * 100 < g.as_raw().len(),
        "black and white: {mid} grey pixels"
    );
    assert!(file.with_extension("master.jpg").exists());
    h.get_by_label("Page").click();
    for _ in 0..4 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("27-page-look-bw-light.png"))
        .unwrap();
    h.get_by_label("Export PDF").click();
    wait(&mut h, "PDF export", |a| a.export_outcome().is_some());
    let pdf = h.state().export_outcome().unwrap().expect("export ok");
    let bytes = std::fs::read(pdf).unwrap();
    assert!(
        bytes.windows(10).any(|w| w == b"DeviceGray"),
        "a one-channel page in the PDF"
    );
}

/// Auto page turn: with it chosen in the bottom bar, turning the page (the
/// synthetic camera's view changes to the next page) captures it by itself
/// once it lies still; nothing is captured while the page lies unchanged.
#[test]
fn auto_page_turn_captures_a_turned_page() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let shot = |n: u32| {
        let mut s = image::RgbImage::from_pixel(3264, 2448, image::Rgb([33, 34, 34]));
        image::imageops::overlay(&mut s, &book_page(n, 1300, 1900, false), 980, 270);
        let p = root.path().join(format!("p{n}.jpg"));
        s.save(&p).unwrap();
        p
    };
    // Two pages that look alike at a glance (only the number differs).
    let (first, second) = (shot(1), shot(2));
    let config = AppConfig {
        fake_camera: true,
        fake_still: Some(first),
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Dark)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Dark;
    wait(&mut h, "live preview", |a| a.has_live_image());
    h.get_by_label("Auto page turn").click();
    // The page lies unchanged: nothing is captured.
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(2) {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(h.state().page_count(), 0);
    let status = h.state().status_for_test();
    assert!(status.contains("Auto page turn: turn the page"), "{status}");
    h.render()
        .unwrap()
        .save(out.join("28-auto-page-turn-dark.png"))
        .unwrap();
    // Turn the page: half-way over, it covers much of the view (here the
    // mid-turn page is the bare mat), then the next page lies flat.
    let mid = root.path().join("mid.jpg");
    image::RgbImage::from_pixel(3264, 2448, image::Rgb([33, 34, 34]))
        .save(&mid)
        .unwrap();
    h.state_mut().set_fake_still(mid);
    wait(&mut h, "the turn seen", |a| {
        let s = a.status_for_test();
        s.contains("page moving") || s.contains("hold still")
    });
    h.state_mut().set_fake_still(second);
    wait(&mut h, "auto capture", |a| a.page_count() == 1);
    assert_eq!(
        h.state().triggers(),
        vec![pagelifter_core::Trigger::AutoTurn]
    );
    // And it stays at one while the page lies still.
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(2) {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(h.state().page_count(), 1);
}

/// Reordering and speck removal: pages 11, 12, 14, 13, 15 shot in that order
/// are listed as swapped; "Move later" in All pages puts them in order and
/// the list empties. A speck in a page's margin goes with "Remove specks".
#[test]
fn reorder_pages_and_remove_specks() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let shots: Vec<_> = [11, 12, 14, 13, 15]
        .into_iter()
        .map(|n| {
            let mut page = book_page(n, 1300, 1900, false);
            if n == 14 {
                // A speck of dirt in the margin.
                for y in 900..903 {
                    for x in 1220..1223 {
                        page.put_pixel(x, y, image::Rgb([20, 20, 20]));
                    }
                }
            }
            let mut s = image::RgbImage::from_pixel(3264, 2448, image::Rgb([33, 34, 34]));
            image::imageops::overlay(&mut s, &page, 980, 270);
            let p = root.path().join(format!("p{n}.jpg"));
            s.save(&p).unwrap();
            p
        })
        .collect();
    let config = AppConfig {
        fake_camera: true,
        fake_still: Some(shots[0].clone()),
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Light)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Light;
    wait(&mut h, "live preview", |a| a.has_live_image());
    one_page_shots(&mut h);
    for (k, shot) in shots.iter().enumerate() {
        if k > 0 {
            h.state_mut().set_fake_still(shot.clone());
            wait(&mut h, "live preview", |a| a.has_live_image());
        }
        h.key_press(egui::Key::Space);
        wait(&mut h, "capture", |a| a.page_count() == k + 1);
        wait(&mut h, "decoded page", |a| a.decoded_pages() == k + 1);
    }
    wait(&mut h, "page processing", |a| {
        a.pages_finished() == shots.len()
    });
    for _ in 0..3 {
        h.step();
    }
    let issues: Vec<_> = h.state().to_check.iter().map(|(_, w)| w.clone()).collect();
    assert_eq!(
        issues,
        vec![
            "Page 3: Pages 13 and 14 are swapped — put them in order with Move earlier / later in All pages."
        ]
    );
    let ids = h.state().page_ids();

    h.get_by_label("All pages (5)").click();
    for _ in 0..3 {
        h.step();
    }
    h.get_by_role_and_label(Role::CheckBox, "Shot 3").click();
    for _ in 0..3 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("29-move-pages-light.png"))
        .unwrap();
    h.get_by_label("Move later ›").click();
    for _ in 0..4 {
        h.step();
    }
    assert_eq!(
        h.state().page_ids(),
        vec![ids[0], ids[1], ids[3], ids[2], ids[4]]
    );
    assert!(h.state().to_check.is_empty(), "{:?}", h.state().to_check);

    // Drag and drop: shot 5 dragged onto the left half of shot 1 goes
    // first; the drop place is marked while dragging. Then back to the end.
    let cell = |h: &Harness<'_, PageLifterApp>, i: usize| h.state().grid_cell_rect(i).unwrap();
    let (from, to) = (
        cell(&h, 4).center(),
        cell(&h, 0).left_center() + egui::vec2(20.0, 0.0),
    );
    drag(&mut h, from, to, |h| {
        h.render()
            .unwrap()
            .save(out.join("52-drag-to-move-light.png"))
            .unwrap();
    });
    for _ in 0..4 {
        h.step();
    }
    assert_eq!(
        h.state().page_ids(),
        vec![ids[4], ids[0], ids[1], ids[3], ids[2]]
    );
    let (from, to) = (
        cell(&h, 0).center(),
        cell(&h, 4).right_center() - egui::vec2(20.0, 0.0),
    );
    drag(&mut h, from, to, |_| {});
    for _ in 0..4 {
        h.step();
    }
    assert_eq!(
        h.state().page_ids(),
        vec![ids[0], ids[1], ids[3], ids[2], ids[4]]
    );
    h.get_by_role_and_label(Role::CheckBox, "Shot 5").click();
    for _ in 0..3 {
        h.step();
    }
    h.get_by_role_and_label(Role::CheckBox, "Shot 4").click();
    for _ in 0..3 {
        h.step();
    }

    // The page with the speck (now page 4), large.
    h.get_by_label("Open").click();
    for _ in 0..4 {
        h.step();
    }
    assert_eq!(h.state().selected, Some(ids[2]));
    let file = h.state().page_files(ids[2])[0].clone();
    scroll_and_click(&mut h, "Remove specks");
    wait(&mut h, "specks removed", |a| {
        a.pages_finished() == 5 && file.with_extension("master.jpg").exists()
    });
    let (look, master) = (
        image::open(&file).unwrap().to_luma8(),
        image::open(file.with_extension("master.jpg"))
            .unwrap()
            .to_luma8(),
    );
    let changed = look
        .pixels()
        .zip(master.pixels())
        .filter(|(a, b)| a[0].abs_diff(b[0]) > 40)
        .count();
    assert!(changed > 0 && changed < 100, "{changed} pixels changed");
    h.render()
        .unwrap()
        .save(out.join("30-remove-specks-light.png"))
        .unwrap();
    // Clean edges sits beside it and remakes the pages from the masters.
    scroll_and_click(&mut h, "Clean edges");
    h.step();
    assert!(h.state().look.edges);
    wait(&mut h, "pages remade with clean edges", |a| {
        a.pages_finished() == 5
    });
    h.get_by_label("Clean edges").scroll_to_me();
    for _ in 0..3 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("33-clean-edges-light.png"))
        .unwrap();
}

/// The spine dragged in Original: the spread is split where it is let go,
/// the pages are made again, and Automatic finds it again.
#[test]
fn the_spine_dragged_by_hand() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: None,
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Light)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Light;
    wait(&mut h, "live preview", |a| a.has_live_image());
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 1);
    wait(&mut h, "page processing", |a| a.pages_finished() == 1);
    let id = h.state().last_page_id().unwrap();
    let widths = |h: &Harness<'_, PageLifterApp>| -> Vec<u32> {
        h.state()
            .page_files(id)
            .iter()
            .map(|f| image::image_dimensions(f).unwrap().0)
            .collect()
    };
    let found = widths(&h);
    h.get_by_label("Page").click();
    h.step();
    h.get_by_label("Original").click();
    for _ in 0..4 {
        h.step();
    }
    open_card(&mut h, "Pages");
    h.get_by_label_contains("Spine: found");
    open_card(&mut h, "Pages"); // folded away again, off the page
    let at = h.state().spine_on_screen.expect("the spine is drawn");
    let to = at + egui::vec2(-60.0, 0.0);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    for i in 1..=6 {
        h.event(egui::Event::PointerMoved(at + (to - at) * (i as f32 / 6.0)));
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("35-spine-drag-light.png"))
        .unwrap();
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    // Only drawn so far: nothing is made until asked for.
    assert_eq!(h.state().spine_of(id), None);
    assert_eq!(h.state().pages_finished(), 1);
    make_pages(&mut h);
    let f = h.state().spine_of(id).expect("the spine put by hand");
    wait(&mut h, "pages made again", |a| a.pages_finished() == 1);
    let moved = widths(&h);
    assert!(
        moved[0] < found[0] && moved[1] > found[1],
        "found {found:?}, moved to {f:?}: {moved:?}"
    );
    for _ in 0..4 {
        h.step();
    }
    open_card(&mut h, "Pages");
    h.get_by_label_contains("Spine: put by hand");
    h.render()
        .unwrap()
        .save(out.join("36-spine-by-hand-light.png"))
        .unwrap();
    h.get_by_label("Automatic").click();
    h.step();
    assert_eq!(h.state().spine_of(id), None);
    wait(&mut h, "pages found again", |a| a.pages_finished() == 1);
    assert_eq!(widths(&h), found);
    // One end on its own: the bottom grip dragged left, the top stays.
    open_card(&mut h, "Pages"); // folded away, off the page
    for _ in 0..4 {
        h.step();
    }
    let [top, bottom] = h
        .state()
        .spine_grips_on_screen
        .expect("the grips are drawn");
    drag(&mut h, bottom, bottom + egui::vec2(-60.0, 0.0), |_| {});
    make_pages(&mut h);
    assert!(
        matches!(
            h.state().spine_of(id),
            Some(pagelifter_core::SpineEdit::Ends { .. })
        ),
        "{:?}",
        h.state().spine_of(id)
    );
    wait(&mut h, "pages made again", |a| a.pages_finished() == 1);
    for _ in 0..4 {
        h.step();
    }
    let [t2, b2] = h.state().spine_grips_on_screen.unwrap();
    assert!(
        (t2 - top).length() < 4.0,
        "the top end stays: {top:?} -> {t2:?}"
    );
    assert!(
        (b2.x - (bottom.x - 60.0)).abs() < 4.0,
        "{bottom:?} -> {b2:?}"
    );
    h.render()
        .unwrap()
        .save(out.join("36b-spine-one-end-light.png"))
        .unwrap();
}

/// The Save menu says that all is saved and where; the project is renamed,
/// copied, moved, and new projects go in a folder of the user's choice. All
/// of them stay in Open….
#[test]
fn where_a_project_is_saved() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: None,
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1340.0, 830.0))
        .with_theme(egui::Theme::Dark)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Dark;
    let steps = |h: &mut Harness<'_, PageLifterApp>| {
        for _ in 0..4 {
            h.step();
        }
    };
    wait(&mut h, "live preview", |a| a.has_live_image());
    h.get_by_label("Save").click();
    steps(&mut h);
    h.get_by_label("Choose the folder for new projects…");
    h.key_press(egui::Key::Escape);
    steps(&mut h);
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 1);
    wait(&mut h, "page processing", |a| a.pages_finished() == 1);
    let first = h.state().project_dir().unwrap();
    h.get_by_label("Save").click();
    steps(&mut h);
    h.get_by_label_contains("Everything is saved");
    h.get_by_label("Move to another folder…");
    h.render()
        .unwrap()
        .save(out.join("51-save-menu-dark.png"))
        .unwrap();
    h.state_mut().theme = ThemePref::Light;
    for _ in 0..3 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("51-save-menu-light.png"))
        .unwrap();
    h.state_mut().theme = ThemePref::Dark;
    h.step();
    h.key_press(egui::Key::Escape);
    steps(&mut h);

    let usb = root.path().join("usb");
    std::fs::create_dir(&usb).unwrap();
    h.state_mut().rename_project("Nordic trees");
    h.state_mut().place_project(usb.clone(), true);
    wait(&mut h, "the copy", |a| !a.moving_project());
    assert_eq!(
        h.state().project_dir().unwrap(),
        first,
        "a copy: stays here"
    );
    h.state_mut().place_project(usb.clone(), false);
    wait(&mut h, "the move", |a| !a.moving_project());
    let now = h.state().project_dir().unwrap();
    assert!(now.starts_with(usb.canonicalize().unwrap()) && !first.exists());
    // It goes on there: the pages are there, a new shot lands there.
    assert_eq!(h.state().pages_finished(), 1);
    std::thread::sleep(Duration::from_millis(300));
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 2);
    assert!(now.join("captures/0002.jpg").exists());
    assert_eq!(h.state().known_titles(), ["Nordic trees", "Nordic trees"]);
    // New projects elsewhere.
    let books = root.path().join("books");
    std::fs::create_dir(&books).unwrap();
    h.state_mut().set_projects_folder(books.clone());
    wait(&mut h, "page processing", |a| a.pages_finished() == 2);
    h.get_by_label("New project").click();
    steps(&mut h);
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 1);
    assert!(h.state().project_dir().unwrap().starts_with(&books));
    assert_eq!(h.state().known_titles().len(), 3);
}

/// Presses Make the pages in the bar over a corrected outline.
fn make_pages(h: &mut Harness<'_, PageLifterApp>) {
    for _ in 0..2 {
        h.step();
    }
    h.get_by_label("Make the pages").click();
    h.step();
}

/// Drags `from` → `to` with the primary button, in small steps; `mid`
/// runs while still held (for a screenshot of the drag).
fn drag(
    h: &mut Harness<'_, PageLifterApp>,
    from: egui::Pos2,
    to: egui::Pos2,
    mid: impl FnOnce(&mut Harness<'_, PageLifterApp>),
) {
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    for i in 1..=6 {
        h.event(egui::Event::PointerMoved(
            from + (to - from) * (i as f32 / 6.0),
        ));
        h.step();
    }
    mid(h);
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
}

/// Edit outline in Original: the right edge's handle dragged in makes the
/// right page narrower; Automatic puts the outline as found back.
#[test]
fn the_outline_corrected_by_hand() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: None,
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Dark)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Dark;
    wait(&mut h, "live preview", |a| a.has_live_image());
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 1);
    wait(&mut h, "page processing", |a| a.pages_finished() == 1);
    let id = h.state().last_page_id().unwrap();
    let widths = |h: &Harness<'_, PageLifterApp>| -> Vec<u32> {
        h.state()
            .page_files(id)
            .iter()
            .map(|f| image::image_dimensions(f).unwrap().0)
            .collect()
    };
    let found = widths(&h);
    h.get_by_label("Page").click();
    h.step();
    h.get_by_label("Original").click();
    h.step();
    open_card(&mut h, "Pages");
    h.get_by_label_contains("Outline: found");
    open_card(&mut h, "Pages"); // folded away again, off the page
    h.get_by_label("Edit outline").click();
    for _ in 0..4 {
        h.step();
    }
    let right = h.state().outline_on_screen[1];
    drag(&mut h, right, right + egui::vec2(-70.0, 0.0), |h| {
        h.render()
            .unwrap()
            .save(out.join("37-edit-outline-dark.png"))
            .unwrap();
    });
    // A draft: no pages are made from it yet.
    assert_eq!(h.state().outline_of(id), None);
    assert_eq!(h.state().pages_finished(), 1);
    wait(&mut h, "the look for the others", |a| {
        a.draft_of(id) == Some(false)
    });
    h.step();
    h.render()
        .unwrap()
        .save(out.join("37a-outline-draft-dark.png"))
        .unwrap();
    h.state_mut().theme = ThemePref::Light;
    for _ in 0..3 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("37a-outline-draft-light.png"))
        .unwrap();
    h.state_mut().theme = ThemePref::Dark;
    h.step();
    make_pages(&mut h);
    // At once, while the pages are made again: the outline let go stays
    // on show, dashed, and says so.
    h.step();
    h.render()
        .unwrap()
        .save(out.join("37b-outline-remaking-dark.png"))
        .unwrap();
    let e = h.state().outline_of(id).expect("the outline corrected");
    // The right edge's handle puts both right corners, and only them.
    assert!(e.corners[1].is_some() && e.corners[2].is_some(), "{e:?}");
    assert!(e.corners[0].is_none() && e.corners[3].is_none(), "{e:?}");
    wait(&mut h, "pages made again", |a| a.pages_finished() == 1);
    let moved = widths(&h);
    assert!(
        moved[1] + 100 < found[1] && moved[0].abs_diff(found[0]) < 30,
        "found {found:?}, now {moved:?}"
    );
    for _ in 0..4 {
        h.step();
    }
    open_card(&mut h, "Pages");
    h.get_by_label_contains("Outline: corrected by hand");
    h.render()
        .unwrap()
        .save(out.join("38-outline-by-hand-dark.png"))
        .unwrap();
    h.get_by_label("Automatic").click();
    h.step();
    assert_eq!(h.state().outline_of(id), None);
    wait(&mut h, "pages found again", |a| a.pages_finished() == 1);
    assert_eq!(widths(&h), found);

    // The corners are on show without Edit outline (named on the image:
    // see 39-outline-corners-dark.png), and drag too.
    open_card(&mut h, "Pages"); // folded away, off the corner
    if h.state().outline_edit {
        h.get_by_label("Edit outline").click();
    }
    for _ in 0..4 {
        h.step();
    }
    assert!(!h.state().outline_edit);
    h.render()
        .unwrap()
        .save(out.join("39-outline-corners-dark.png"))
        .unwrap();
    let top_left = h.state().outline_on_screen[4];
    let bottom_left = h.state().outline_on_screen[7];
    // Undo move takes the only move back, and the draft with it.
    drag(&mut h, top_left, top_left + egui::vec2(60.0, 0.0), |_| {});
    for _ in 0..2 {
        h.step();
    }
    h.get_by_label("Undo move").click();
    for _ in 0..2 {
        h.step();
    }
    assert_eq!(h.state().draft_of(id), None);
    // Nor does Discard leave anything.
    drag(&mut h, top_left, top_left + egui::vec2(60.0, 0.0), |_| {});
    for _ in 0..2 {
        h.step();
    }
    h.get_by_label("Discard").click();
    for _ in 0..2 {
        h.step();
    }
    assert_eq!(
        (h.state().draft_of(id), h.state().outline_of(id)),
        (None, None)
    );
    assert_eq!(h.state().pages_finished(), 1);
    drag(&mut h, top_left, top_left + egui::vec2(60.0, 0.0), |_| {});
    make_pages(&mut h);
    let e = h.state().outline_of(id).expect("the corner moved");
    assert!(e.corners[0].is_some(), "{e:?}");
    assert!(e.corners[1..].iter().all(Option::is_none), "{e:?}");
    // Made again, that corner is where it was let go and the one below
    // it has stayed: each corner moves on its own.
    wait(&mut h, "pages made again", |a| a.pages_finished() == 1);
    for _ in 0..4 {
        h.step();
    }
    let (tl, bl) = (
        h.state().outline_on_screen[4],
        h.state().outline_on_screen[7],
    );
    assert!(
        (tl - (top_left + egui::vec2(60.0, 0.0))).length() < 4.0,
        "{top_left:?} -> {tl:?}"
    );
    assert!(
        (bl - bottom_left).length() < 4.0,
        "{bottom_left:?} -> {bl:?}"
    );
    // Undo correction takes back the corner, then Automatic, then the
    // right edge's move — one at a time.
    h.get_by_label("Undo correction").click();
    h.step();
    assert_eq!(h.state().outline_of(id), None);
    h.step();
    h.get_by_label("Undo correction").click();
    h.step();
    let back = h
        .state()
        .outline_of(id)
        .expect("the right edge's move is back");
    assert!(
        back.corners[1].is_some() && back.corners[0].is_none(),
        "{back:?}"
    );
    wait(&mut h, "pages made again", |a| a.pages_finished() == 1);
}

/// A shot's split changed after capturing (two pages → one page) remakes
/// its pages; the Image card (Adjust, in Page view) brightens
/// the page from its Brightness slider.
#[test]
fn split_change_and_image_corrections() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: None,
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Dark)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Dark;
    wait(&mut h, "live preview", |a| a.has_live_image());
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 1);
    wait(&mut h, "page processing", |a| a.pages_finished() == 1);
    let id = h.state().last_page_id().unwrap();
    assert_eq!(h.state().flat_pages(id), Some(2));

    // The shot made again as one page, from the Pages card.
    open_card(&mut h, "Pages");
    h.get_by_label("One page").click();
    for _ in 0..3 {
        h.step();
    }
    assert_eq!(h.state().split_of(id), Some(Split::One));
    wait(&mut h, "one page", |a| {
        a.pages_finished() == 1 && a.flat_pages(id) == Some(1)
    });

    let mean = |h: &Harness<'_, PageLifterApp>| -> f64 {
        let f = h.state().page_files(id)[0].clone();
        let g = image::open(f).unwrap().to_luma8();
        g.as_raw().iter().map(|&v| v as f64).sum::<f64>() / g.as_raw().len() as f64
    };
    let before = mean(&h);
    h.get_by_label("Page").click();
    for _ in 0..3 {
        h.step();
    }
    // The image corrections are in the right panel (output), always there.
    h.get_by_label("Image");
    let slider = h.get_by_role_and_label(Role::Slider, "Brightness");
    slider.focus();
    // egui keeps the arrows on a slider from its second focused frame.
    h.step();
    h.step();
    for _ in 0..15 {
        // One press a frame, as a person types.
        h.key_press(egui::Key::ArrowRight);
        h.step();
    }
    assert_eq!(h.state().look_draft.adjust.brightness, 15);
    for _ in 0..3 {
        h.step();
    }
    assert!(h.state().look_draft.adjust.brightness > 0);
    wait(&mut h, "brighter page", |a| {
        a.pages_finished() == 1 && a.look.adjust.brightness == a.look_draft.adjust.brightness
    });
    wait(&mut h, "remade", |a| a.pages_finished() == 1);
    let t = std::time::Instant::now();
    while mean(&h) <= before + 5.0 {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "never brighter: {before} vs {} ({:?}, {})",
            mean(&h),
            h.state().look,
            h.state().status_for_test()
        );
        h.step();
        std::thread::sleep(Duration::from_millis(50));
    }
    for _ in 0..6 {
        h.step();
    }
    h.render()
        .unwrap()
        .save(out.join("39-image-corrections-dark.png"))
        .unwrap();
}

/// Output, for handing the pages to another tool (ScanTailor): a book
/// spread becomes two pages, then one whole flattened spread, then the
/// photo as shot; "Export images" writes them in order with their real
/// resolution.
#[test]
fn output_choices_and_image_export() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: None,
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Dark)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Dark;
    wait(&mut h, "live preview", |a| a.has_live_image());
    h.key_press(egui::Key::Space);
    wait(&mut h, "capture", |a| a.page_count() == 1);
    wait(&mut h, "page processing", |a| a.pages_finished() == 1);
    let id = h.state().last_page_id().unwrap();
    assert_eq!(h.state().flat_pages(id), Some(2), "split at the spine");
    let size = |h: &Harness<'_, PageLifterApp>| -> Vec<(u32, u32)> {
        h.state()
            .page_files(id)
            .iter()
            .map(|f| image::image_dimensions(f).unwrap())
            .collect()
    };
    let split = size(&h);

    // Output (right panel) → Whole spread.
    h.render()
        .unwrap()
        .save(out.join("31-output-dark.png"))
        .unwrap();
    h.get_by_label("Whole spread").click();
    wait(&mut h, "whole spread", |a| {
        a.pages_finished() == 1 && a.flat_pages(id) == Some(1)
    });
    let whole = size(&h);
    assert_eq!(
        whole[0].0,
        split[0].0 + split[1].0,
        "both pages side by side"
    );
    // Crop on a whole spread: one box round both pages, the spine marked,
    // and the card says how to crop each page instead.
    h.get_by_label("Page").click();
    for _ in 0..4 {
        h.step();
    }
    open_card(&mut h, "Crop");
    h.get_by_label_contains("Whole spread: one crop round both pages");
    h.render()
        .unwrap()
        .save(out.join("50-crop-whole-spread-dark.png"))
        .unwrap();
    h.key_press(egui::Key::Escape);
    for _ in 0..3 {
        h.step();
    }
    // Photo to page: every step in order, with what it did, each a click
    // to its controls (a card on the left or a section on the right).
    h.get_by_label_contains("Photo to page");
    h.get_by_label("Output: Whole spread");
    h.get_by_label("Crop: automatic").click();
    for _ in 0..4 {
        h.step();
    }
    assert_eq!(h.state().rail, Some(pagelifter_app::RailCard::Crop));
    h.get_by_label("Image: as made").click();
    for _ in 0..4 {
        h.step();
    }
    assert!(h.query_all_by_label("Brightness").count() > 0);
    h.render()
        .unwrap()
        .save(out.join("51-photo-to-page-steps-dark.png"))
        .unwrap();
    h.key_press(egui::Key::Escape);
    for _ in 0..3 {
        h.step();
    }
    // → As shot, for this shot (Pages card): the photo itself.
    open_card(&mut h, "Pages");
    h.get_by_label("As shot").click();
    wait(&mut h, "as shot", |a| {
        a.pages_finished() == 1
            && a.page_files(id)
                .first()
                .is_some_and(|f| image::image_dimensions(f).is_ok_and(|d| d.0 > whole[0].0))
    });
    assert_eq!(h.state().split_of(id), Some(Split::AsShot));
    open_card(&mut h, "Pages");
    h.key_press(egui::Key::Escape);
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label("Page").click();
    for _ in 0..4 {
        h.step();
    }
    open_card(&mut h, "Pages");
    h.get_by_label_contains("As shot: the whole photo");
    h.render()
        .unwrap()
        .save(out.join("32-as-shot-dark.png"))
        .unwrap();

    h.get_by_label("Export images").click();
    wait(&mut h, "image export", |a| a.export_outcome().is_some());
    let dir = h.state().export_outcome().unwrap().expect("export ok");
    let files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(files, vec![std::ffi::OsString::from("0001.jpg")]);
    let j = std::fs::read(dir.join("0001.jpg")).unwrap();
    assert_eq!(&j[6..11], b"JFIF\0");
    assert_eq!(j[13], 1);
    assert!(
        u16::from_be_bytes([j[14], j[15]]) > 100,
        "a real resolution"
    );
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label_contains("Images saved in");

    // Separate pages again, kept lossless: Export images writes PNG files
    // with their resolution.
    h.state_mut().output = pagelifter_app::process::Output::Separate;
    h.state_mut().put_split(&[id], Split::Auto, false);
    h.step();
    scroll_and_click(&mut h, "Lossless copies (PNG) for Export images");
    h.step();
    assert!(h.state().lossless);
    wait(&mut h, "pages kept lossless", |a| {
        a.pages_finished() == 1
            && a.page_files(id).len() == 2
            && a.page_files(id)
                .iter()
                .all(|f| f.with_extension("png").exists())
    });
    h.get_by_label("Export images").click();
    wait(&mut h, "lossless export", |a| {
        a.export_outcome()
            .and_then(|r| r.ok())
            .is_some_and(|d| d.join("0002.png").exists())
    });
    let png = std::fs::read(dir.join("0001.png")).unwrap();
    assert_eq!(&png[37..41], b"pHYs");
    assert!(!dir.join("0001.jpg").exists());
    // Same size for every page (on by default): both pages at the book's
    // page size — the height they share, the wider one's width.
    let d1 = image::image_dimensions(dir.join("0001.png")).unwrap();
    let d2 = image::image_dimensions(dir.join("0002.png")).unwrap();
    assert_eq!(d1, d2, "every page one size");
    assert!(
        d1.0.abs_diff(split[0].0.max(split[1].0)) <= 1,
        "{d1:?} {split:?}"
    );
    assert!(d1.1.abs_diff(split[0].1) <= 1, "{d1:?} {split:?}");
    open_card(&mut h, "Crop");
    h.get_by_label_contains("Book page ");
    h.get_by_label("Same size for every page");
    h.get_by_label("Line up the text");
}

/// Camera calibration end to end on the synthetic camera: the still is the
/// printed sheet seen through a known tilt; "Measure sheet" finds it, "Use
/// this calibration" saves it, and the measured scale is the true one.
#[test]
fn camera_calibration_from_the_sheet() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    // ≈ 6 px/mm (152 ppi), turned 2°, tilted (the scale falls to the right).
    let (sn, cs) = 2f64.to_radians().sin_cos();
    let k = 6.0;
    let truth = [
        k * cs,
        -k * sn,
        600.0,
        k * sn,
        k * cs,
        120.0,
        6e-5,
        0.0,
        1.0,
    ];
    let still = root.path().join("sheet.jpg");
    pagelifter_pages::calib::synthetic_sheet(&pagelifter_core::calib::A4, &truth, 2400, 2000)
        .save(&still)
        .unwrap();
    for (name, pref, theme) in [
        ("dark", ThemePref::Dark, egui::Theme::Dark),
        ("light", ThemePref::Light, egui::Theme::Light),
    ] {
        let config = AppConfig {
            fake_camera: true,
            fake_still: Some(still.clone()),
            projects_root: root.path().join(name),
            config_dir: root.path().join(name).join("config"),
            scan_button: false,
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(1600.0, 1000.0))
            .with_theme(theme)
            .build_eframe(|cc| PageLifterApp::new(cc, config));
        h.state_mut().theme = pref;
        wait(&mut h, "live preview", |a| a.has_live_image());
        assert!(h.state().calibration_in_use().is_none());
        h.get_by_label("Calibration: none").click();
        for _ in 0..3 {
            h.step();
        }
        assert_eq!(
            h.state().rail,
            Some(pagelifter_app::RailCard::Calibration),
            "the calibration button folds out Calibration"
        );
        h.get_by_label("Measure sheet").click();
        h.step();
        wait(&mut h, "sheet measured", |a| {
            a.calibration_shots() == 1 && !a.calibration_busy()
        });
        assert_eq!(h.state().page_count(), 0, "a sheet shot is not a page");
        // A second shot is added to the same calibration.
        h.get_by_label("Measure sheet again (shot 2)").click();
        h.step();
        wait(&mut h, "second shot", |a| {
            a.calibration_shots() == 2 && !a.calibration_busy()
        });
        for _ in 0..3 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("12-calibration-measured-{name}.png")))
            .unwrap();
        scroll_and_click(&mut h, "Save as new calibration");
        for _ in 0..3 {
            h.step();
        }
        let c = h.state().calibration_in_use().expect("calibrated").clone();
        // The table frame is the sheet's own (mm): compare with the truth.
        let est = c.table_to_raw;
        let ap = |m: &[f64; 9], p: [f64; 2]| {
            let w = m[6] * p[0] + m[7] * p[1] + m[8];
            [
                (m[0] * p[0] + m[1] * p[1] + m[2]) / w,
                (m[3] * p[0] + m[4] * p[1] + m[5]) / w,
            ]
        };
        for g in [[15.0, 30.0], [195.0, 260.0], [105.0, 145.0]] {
            let a = ap(&truth, g);
            let b = ap(&est, g);
            assert!(
                (a[0] - b[0]).hypot(a[1] - b[1]) < 0.6,
                "{g:?}: {a:?} vs {b:?}"
            );
        }
        assert!(c.scale_change_x < -2.0, "tilt seen: {}", c.scale_change_x);
        assert!(
            root.path()
                .join(name)
                .join("config")
                .join("calibrations.json")
                .exists()
        );
        // A second camera height: measured and saved under its own name.
        h.get_by_label("Measure sheet").click();
        h.step();
        wait(&mut h, "sheet measured again", |a| {
            a.calibration_shots() == 1 && !a.calibration_busy()
        });
        h.get_by_label("Save as new calibration").click();
        for _ in 0..3 {
            h.step();
        }
        let s = h.state().calibrations();
        assert_eq!(s.list.len(), 2);
        assert_eq!(s.list[1].name, "Camera height 2");
        assert_eq!(s.active.as_deref(), Some(s.list[1].created.as_str()));
        h.render()
            .unwrap()
            .save(out.join(format!("13-calibration-in-use-{name}.png")))
            .unwrap();
        // The ruler: on by default once calibrated; Measure is enabled.
        assert!(h.state().show_ruler);
        h.get_by_label("Measure").click();
        for _ in 0..2 {
            h.step();
        }
        assert!(h.state().measure_mode, "Measure is on");
        h.render()
            .unwrap()
            .save(out.join(format!("16-ruler-{name}.png")))
            .unwrap();
        h.get_by_label("Measure").click();
        h.get_by_label("Calibration: Camera height 2 (150 ppi)")
            .click();
        for _ in 0..3 {
            h.step();
        }
        // Help: the manual, with its contents; a section link scrolls to it.
        h.get_by_label("Help").click();
        for _ in 0..3 {
            h.step();
        }
        assert!(h.state().help_open && !h.state().settings_open);
        // The contents link (the heading has the same text).
        h.get_all_by_label("Ruler and Measure")
            .next()
            .unwrap()
            .click();
        for _ in 0..4 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("17-help-{name}.png")))
            .unwrap();
        h.get_by_label("Help").click();
        h.get_by_label("Calibration: Camera height 2 (150 ppi)")
            .click();
        for _ in 0..3 {
            h.step();
        }
        // The sheet is still there: the check finds that the one in use fits.
        h.get_by_label("Check with the sheet").click();
        h.step();
        wait(&mut h, "checked", |a| !a.calibration_busy());
        for _ in 0..3 {
            h.step();
        }
        h.get_by_label_contains("(in use) fits the camera now");
        h.render()
            .unwrap()
            .save(out.join(format!("14-calibration-checked-{name}.png")))
            .unwrap();
        h.get_by_label("None — uncalibrated (≈ 265 ppi, camera assumed straight down)")
            .click();
        h.step();
        assert!(h.state().calibration_in_use().is_none());
    }
}

/// The layout: what goes in on the rail at the page area's left (a card
/// per step, folded out beside it), what comes out in the right panel.
/// Given a capture:
/// - the rail shows Calibration, Mat, Pages, Crop, Text and Capture;
/// - Pages folds out a card with how the pages were found (outline, turn),
///   and those controls are not in the right panel;
/// - the right panel shows the result, Clean-up (Paint out fingers),
///   Output, Image (Brightness) and the text read;
/// - the bottom bar's calibration button folds out Calibration;
/// - the text language is in Text, not in the right panel;
/// - a rail button pressed again, or the card's ×, folds the card away.
#[test]
fn the_rail_takes_what_goes_in_the_right_panel_what_comes_out() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, theme, pref) in [
        ("dark", egui::Theme::Dark, ThemePref::Dark),
        ("light", egui::Theme::Light, ThemePref::Light),
    ] {
        let config = AppConfig {
            fake_camera: true,
            fake_still: None,
            projects_root: root.path().join(name),
            config_dir: root.path().join(name).join("config"),
            scan_button: false,
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(1600.0, 1000.0))
            .with_theme(theme)
            .build_eframe(|cc| PageLifterApp::new(cc, config));
        h.state_mut().theme = pref;
        wait(&mut h, "live preview", |a| a.has_live_image());
        h.key_press(egui::Key::Space);
        wait(&mut h, "capture", |a| a.page_count() == 1);
        wait(&mut h, "page processing", |a| a.pages_finished() == 1);
        for _ in 0..5 {
            h.step();
        }
        for b in ["Calibration", "Mat", "Pages", "Crop", "Text", "Capture"] {
            h.get_by_role_and_label(Role::Button, b);
        }
        // The right panel: what comes out.
        h.get_by_label("Clean-up");
        h.get_by_label("Paint out fingers");
        h.get_by_role_and_label(Role::Slider, "Brightness");
        h.get_by_label("Output");
        assert_eq!(h.query_all_by_label("Turn left").count(), 0);
        assert!(h.query_by_label_contains("Outline: found").is_none());
        h.render()
            .unwrap()
            .save(out.join(format!("40-rail-closed-{name}.png")))
            .unwrap();

        h.get_by_role_and_label(Role::Button, "Pages").click();
        for _ in 0..4 {
            h.step();
        }
        h.get_by_label_contains("Outline: found");
        assert!(h.query_all_by_label("Turn left").count() > 0);
        h.render()
            .unwrap()
            .save(out.join(format!("41-rail-pages-{name}.png")))
            .unwrap();
        h.get_by_role_and_label(Role::Button, "Pages").click();
        for _ in 0..4 {
            h.step();
        }
        assert_eq!(
            h.query_all_by_label("Turn left").count(),
            0,
            "pressed again, folded away"
        );

        h.get_by_role_and_label(Role::Button, "Text").click();
        for _ in 0..4 {
            h.step();
        }
        h.get_by_label_contains("Every page's text is read in this language");
        h.render()
            .unwrap()
            .save(out.join(format!("42-rail-text-{name}.png")))
            .unwrap();

        // Reading the text can be switched off; the language then has no say.
        h.get_by_label("Read the text (OCR)").click();
        for _ in 0..4 {
            h.step();
        }
        assert!(!h.state().read_text);
        h.get_by_label_contains("The text is not read: the PDF will not be searchable");
        h.render()
            .unwrap()
            .save(out.join(format!("42b-rail-text-off-{name}.png")))
            .unwrap();
        h.get_by_label("Read the text (OCR)").click();
        for _ in 0..4 {
            h.step();
        }
        assert!(h.state().read_text);

        h.get_by_label_contains("Calibration: none").click();
        for _ in 0..4 {
            h.step();
        }
        assert_eq!(h.state().rail, Some(pagelifter_app::RailCard::Calibration));
        h.get_by_label("Camera calibration");
        h.render()
            .unwrap()
            .save(out.join(format!("43-rail-calibration-{name}.png")))
            .unwrap();
        h.get_by_label("×").click();
        for _ in 0..4 {
            h.step();
        }
        assert_eq!(h.state().rail, None);
    }
}

/// Splitting, decided per shot: Automatic finds the fake spread's two
/// pages; one shot is changed to one page in the Pages card, then the same
/// for every shot (and new shots); the page view's toolbar shows the
/// choice; the strip marks shots while they are made again.
#[test]
fn each_shot_split_automatically_and_changed_after() {
    let _serial = serial();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, theme, egui_theme) in [
        ("light", ThemePref::Light, egui::Theme::Light),
        ("dark", ThemePref::Dark, egui::Theme::Dark),
    ] {
        let root = tempfile::tempdir().unwrap();
        let config = AppConfig {
            fake_camera: true,
            fake_still: None,
            projects_root: root.path().join("p"),
            config_dir: root.path().join("config"),
            scan_button: false,
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(1600.0, 1000.0))
            .with_theme(egui_theme)
            .build_eframe(|cc| PageLifterApp::new(cc, config));
        h.state_mut().theme = theme;
        wait(&mut h, "live preview", |a| a.has_live_image());
        // Nothing to choose first: the Pages card offers it, Automatic.
        open_card(&mut h, "Pages");
        h.get_by_label("Pages in new shots");
        open_card(&mut h, "Pages");
        for n in 1..=2 {
            h.key_press(egui::Key::Space);
            wait(&mut h, "capture", |a| a.page_count() == n);
            std::thread::sleep(Duration::from_millis(300));
        }
        wait(&mut h, "both made", |a| a.pages_finished() == 2);
        let ids = h.state().page_ids();
        for &id in &ids {
            assert_eq!(h.state().split_of(id), Some(Split::Auto));
            assert_eq!(h.state().flat_pages(id), Some(2), "the spread found");
        }
        assert_eq!(h.state().made_counts(), (2, 0, 0, 0));
        // The second shot (shown) changed to one page, in the Pages card.
        open_card(&mut h, "Pages");
        h.get_by_label("Automatic: two pages");
        h.get_by_label("One page").click();
        for _ in 0..2 {
            h.step();
        }
        assert_eq!(h.state().split_of(ids[1]), Some(Split::One));
        assert_eq!(h.state().split_of(ids[0]), Some(Split::Auto));
        h.render()
            .unwrap()
            .save(out.join(format!("45-split-one-shot-{name}.png")))
            .unwrap();
        wait(&mut h, "made again", |a| {
            a.pages_finished() == 2 && a.flat_pages(ids[1]) == Some(1)
        });
        assert_eq!(h.state().flat_pages(ids[0]), Some(2), "the other shot kept");
        // The same for every shot, and the shots taken from now on.
        h.get_by_label("every shot").click();
        for _ in 0..2 {
            h.step();
        }
        assert_eq!(h.state().split_of(ids[0]), Some(Split::One));
        h.get_by_label_contains("New shots: One page");
        let (done, ..) = h.state().made_counts();
        assert!(
            done < 2,
            "the changed shot is marked while it is made again"
        );
        h.get_by_label_contains("Making pages:");
        h.render()
            .unwrap()
            .save(out.join(format!("46-split-every-shot-remaking-{name}.png")))
            .unwrap();
        wait(&mut h, "all one page", |a| {
            a.pages_finished() == 2 && a.flat_pages(ids[0]) == Some(1)
        });
        h.key_press(egui::Key::Space);
        wait(&mut h, "capture", |a| a.page_count() == 3);
        let third = *h.state().page_ids().last().unwrap();
        assert_eq!(h.state().split_of(third), Some(Split::One));
        wait(&mut h, "all made", |a| a.pages_finished() == 3);
        // All pages shows what each shot became, with its page numbers;
        // Photos shows the shots as taken. The notice of an opened project
        // sits under the bar, the grid below it.
        h.state_mut().rail = None;
        let dir = h.state().project_dir().unwrap();
        h.state_mut().open_project(&dir, false);
        wait(&mut h, "all made", |a| a.pages_finished() == 3);
        h.get_by_label("All pages (3)").click();
        for _ in 0..4 {
            h.step();
        }
        assert!(!h.state().grid_photos, "pages made, by default");
        h.get_by_label("page 3");
        h.get_by_label_contains("is open (");
        h.render()
            .unwrap()
            .save(out.join(format!("48-all-pages-made-{name}.png")))
            .unwrap();
        h.get_by_label("Photos").click();
        for _ in 0..3 {
            h.step();
        }
        assert!(h.state().grid_photos);
        h.get_by_label("Pages made").click();
        for _ in 0..3 {
            h.step();
        }
        // The strip: the live camera after the shots, marked LIVE; a right
        // click on a shot offers its actions, Remove among them.
        h.get_by_role_and_label(Role::Button, "Live camera");
        h.get_by_role_and_label(Role::Button, "Shot 2")
            .click_secondary();
        for _ in 0..3 {
            h.step();
        }
        h.get_by_label("Pages in this shot");
        h.render()
            .unwrap()
            .save(out.join(format!("49-shot-right-click-menu-{name}.png")))
            .unwrap();
        h.get_by_label("Remove shot").click();
        for _ in 0..3 {
            h.step();
        }
        assert_eq!(h.state().page_count(), 2);
        h.get_by_label("Undo remove (1)").click();
        for _ in 0..3 {
            h.step();
        }
        assert_eq!(h.state().page_count(), 3);
        // … and moving: shot 1 one place later (from Page view, where no
        // selection's Move buttons are shown).
        h.get_by_label("Page").click();
        for _ in 0..3 {
            h.step();
        }
        let before = h.state().page_ids();
        h.get_by_role_and_label(Role::Button, "Shot 1")
            .click_secondary();
        for _ in 0..3 {
            h.step();
        }
        // The menu opens over the status pill, not under it: every row has
        // the menu's own background at its right end.
        let shot = h.render().unwrap();
        shot.save(out.join(format!("50-shot-menu-over-status-{name}.png")))
            .unwrap();
        let row_color = |label: &str| {
            let r = h.get_by_label(label).rect();
            *shot.get_pixel(r.right() as u32 - 4, r.center().y as u32)
        };
        for row in ["↻ Reshoot", "‹ Move earlier", "Move later ›"] {
            assert_eq!(row_color(row), row_color("Remove shot"), "{row} is covered");
        }
        h.get_by_label("Move later ›").click();
        for _ in 0..3 {
            h.step();
        }
        assert_eq!(h.state().page_ids(), vec![before[1], before[0], before[2]]);
        // The page view's toolbar shows this shot's choice.
        open_card(&mut h, "Pages");
        h.get_by_label("Page").click();
        for _ in 0..4 {
            h.step();
        }
        h.get_by_role_and_label(Role::ComboBox, "Pages");
        wait(&mut h, "all made", |a| a.pages_finished() == 3);
        h.render()
            .unwrap()
            .save(out.join(format!("47-split-in-the-toolbar-{name}.png")))
            .unwrap();
    }
}

/// The page-shape sheet read in the Pages card, on a real shot named by
/// PAGELIFTER_GRID_SHOT (scans are not in the repository; skipped
/// without it).
#[test]
fn sheet_reading_in_the_pages_card() {
    let Some(still) = std::env::var_os("PAGELIFTER_GRID_SHOT").map(std::path::PathBuf::from) else {
        return;
    };
    let _one = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, pref, theme) in [
        ("dark", ThemePref::Dark, egui::Theme::Dark),
        ("light", ThemePref::Light, egui::Theme::Light),
    ] {
        let config = AppConfig {
            fake_camera: true,
            fake_still: Some(still.clone()),
            projects_root: root.path().join(name),
            config_dir: root.path().join(name).join("config"),
            scan_button: false,
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(1600.0, 1000.0))
            .with_theme(theme)
            .build_eframe(|cc| PageLifterApp::new(cc, config));
        h.state_mut().theme = pref;
        wait(&mut h, "live preview", |a| a.has_live_image());
        h.key_press(egui::Key::Space);
        wait(&mut h, "capture", |a| a.page_count() == 1);
        wait(&mut h, "page processing", |a| a.pages_finished() == 1);
        open_card(&mut h, "Pages");
        scroll_and_click(&mut h, "Read the page-shape sheet");
        wait(&mut h, "sheet read", |a| a.sheet_reading().is_some());
        for _ in 0..3 {
            h.step();
        }
        let r = h.state().sheet_reading().unwrap();
        eprintln!("{name}: {r:#?}");
        h.get_by_label("Read the page-shape sheet").scroll_to_me();
        for _ in 0..3 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("30-sheet-reading-{name}.png")))
            .unwrap();
    }
}

/// Screenshots for the project page: a real spread (named by
/// PAGELIFTER_SITE_SHOT; scans are not in the repository, so skipped
/// without it) captured, flattened and shown in Page view, Flattened.
#[test]
fn site_screenshots() {
    let Some(still) = std::env::var_os("PAGELIFTER_SITE_SHOT").map(std::path::PathBuf::from) else {
        return;
    };
    let _one = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, pref, theme) in [
        ("dark", ThemePref::Dark, egui::Theme::Dark),
        ("light", ThemePref::Light, egui::Theme::Light),
    ] {
        let config = AppConfig {
            fake_camera: true,
            fake_still: Some(still.clone()),
            projects_root: root.path().join(name),
            config_dir: root.path().join(name).join("config"),
            scan_button: false,
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(1600.0, 1000.0))
            .with_theme(theme)
            .build_eframe(|cc| PageLifterApp::new(cc, config));
        h.state_mut().theme = pref;
        wait(&mut h, "live preview", |a| a.has_live_image());
        h.key_press(egui::Key::Space);
        wait(&mut h, "capture", |a| a.page_count() == 1);
        wait(&mut h, "page processing", |a| a.pages_finished() == 1);
        for _ in 0..3 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("site-live-{name}.png")))
            .unwrap();
        h.get_by_label("Page").click();
        h.step();
        h.get_by_label("Flattened").click();
        for _ in 0..4 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("site-flat-{name}.png")))
            .unwrap();
        h.get_by_label("Original").click();
        for _ in 0..4 {
            h.step();
        }
        h.render()
            .unwrap()
            .save(out.join(format!("site-original-{name}.png")))
            .unwrap();
    }
}

/// Photos taken elsewhere: Add photos is in the top bar; a folder of
/// photos (in name order, other files left out) becomes shots of the
/// project, made into pages like any other.
#[test]
fn photos_added_from_files() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let photos = root.path().join("phone");
    std::fs::create_dir_all(&photos).unwrap();
    let spread = pagelifter_capture::synthetic_spread(3264, 2448);
    spread.save(photos.join("IMG_10.jpg")).unwrap();
    spread.save(photos.join("IMG_9.png")).unwrap();
    std::fs::write(photos.join("notes.txt"), b"not a photo").unwrap();
    // An iPhone's own format: read like the others.
    let heic = heifer::encode_rgb8(
        spread.width(),
        spread.height(),
        spread.as_raw(),
        &heifer::EncodeOptions::new().with_quality(90),
    )
    .unwrap();
    std::fs::write(photos.join("IMG_11.HEIC"), heic).unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: None,
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_theme(egui::Theme::Light)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Light;
    wait(&mut h, "live preview", |a| a.has_live_image());
    h.get_by_label("Add photos…");
    h.state_mut().start_import(&[photos]);
    wait(&mut h, "photos added", |a| a.page_count() == 3);
    wait(&mut h, "pages made", |a| a.pages_finished() == 3);
    let id = h.state().last_page_id().unwrap();
    assert_eq!(h.state().flat_pages(id), Some(2), "split at the spine");
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label_contains("Added 3 photos.");
    h.render()
        .unwrap()
        .save(out.join("60-photos-added-light.png"))
        .unwrap();
}

/// No camera at all: the live area says so and offers Add photos; the
/// camera in the top bar is not shown as an error.
#[test]
fn no_camera_offers_add_photos() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let config = AppConfig {
        fake_camera: true,
        fake_still: None,
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    for (theme, pref, name) in [
        (
            egui::Theme::Light,
            ThemePref::Light,
            "61-no-camera-light.png",
        ),
        (egui::Theme::Dark, ThemePref::Dark, "61-no-camera-dark.png"),
    ] {
        let config = config.clone();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .with_theme(theme)
            .build_eframe(|cc| PageLifterApp::new(cc, config));
        h.state_mut().theme = pref;
        h.state_mut().no_camera();
        for _ in 0..4 {
            h.step();
        }
        h.get_by_label("No camera found");
        assert_eq!(
            h.query_all_by_label("Add photos…").count(),
            2,
            "top bar and live area"
        );
        h.render().unwrap().save(out.join(name)).unwrap();
    }
}

/// A language whose recogniser is not downloaded: the list says it
/// downloads, and the Text card says what is missing with the button to
/// get it.
#[test]
fn a_language_that_needs_a_download_says_so() {
    let _serial = serial();
    let root = tempfile::tempdir().unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&out).unwrap();
    // An empty data folder: nothing downloaded.
    let before = std::env::var_os("XDG_DATA_HOME");
    // SAFETY: the screenshot tests run one at a time (serial()).
    unsafe { std::env::set_var("XDG_DATA_HOME", root.path().join("data")) };
    let config = AppConfig {
        fake_camera: true,
        fake_still: None,
        projects_root: root.path().join("p"),
        config_dir: root.path().join("config"),
        scan_button: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_theme(egui::Theme::Light)
        .build_eframe(|cc| PageLifterApp::new(cc, config));
    h.state_mut().theme = ThemePref::Light;
    h.state_mut().read_text = true;
    h.state_mut().language = pagelifter_ocr::Language::Korean;
    open_card(&mut h, "Text");
    h.get_by_label_contains("Korean text needs the Korean reader");
    h.get_by_label("Download the Korean reader (13 MB)");
    h.render()
        .unwrap()
        .save(out.join("62-language-download-light.png"))
        .unwrap();
    match before {
        // SAFETY: as above.
        Some(v) => unsafe { std::env::set_var("XDG_DATA_HOME", v) },
        None => unsafe { std::env::remove_var("XDG_DATA_HOME") },
    }
}
