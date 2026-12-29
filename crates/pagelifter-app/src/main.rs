//! PageLifter — photos of books into beautiful pages.
//!
//! `pagelifter --help` for the command line (pages without the window).
//!
//! Environment (for development and tests):
//!   PAGELIFTER_FAKE_CAMERA=1      synthetic camera instead of a real one
//!   PAGELIFTER_PROJECTS=<dir>     where projects are created (default ~/Documents/PageLifter)
//!   PAGELIFTER_CONFIG=<dir>       settings and calibrations (default ~/.config/pagelifter)
//!   PAGELIFTER_NO_SCAN_BUTTON=1   don't grab the scanner's HID button

// Windows: a windowed program, without a console window beside it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    // PageLifter's own notes; only warnings from the libraries beneath it.
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,pagelifter=info,ort=error"),
    )
    .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = pagelifter_app::cli::run(&args) {
        std::process::exit(code);
    }
    let config = pagelifter_app::AppConfig::from_env();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PageLifter")
            // Without one, eframe shows egui's own logo.
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png"))
                    .expect("the built-in icon is a PNG"),
            )
            .with_inner_size([1600.0, 1000.0])
            .with_min_inner_size([1100.0, 700.0])
            // PageLifter's top bar is the header bar (window buttons, drag to
            // move): winit's own title bar left a 1-px gap of desktop above it
            // when maximised at fractional scale (GNOME, 1.67).
            .with_decorations(false),
        ..Default::default()
    };
    eframe::run_native(
        "PageLifter",
        options,
        Box::new(move |cc| Ok(Box::new(pagelifter_app::PageLifterApp::new(cc, config)))),
    )
}
