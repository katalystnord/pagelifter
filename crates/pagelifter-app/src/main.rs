//! PageLifter — open overhead book scanning.
//!
//! Environment (for development and tests):
//!   PAGELIFTER_FAKE_CAMERA=1      synthetic camera instead of the ScanMax
//!   PAGELIFTER_PROJECTS=<dir>     where projects are created (default ~/Documents/PageLifter)
//!   PAGELIFTER_CONFIG=<dir>       settings and calibrations (default ~/.config/pagelifter)
//!   PAGELIFTER_NO_SCAN_BUTTON=1   don't grab the scanner's HID button

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let config = pagelifter_app::AppConfig::from_env();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PageLifter")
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
