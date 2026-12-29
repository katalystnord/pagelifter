//! PageLifter main window — layout from docs/ui-review.md §4:
//! top status bar, live view centre (on a grid), last/selected capture on
//! the right, capture bar + page strip at the bottom. One workspace, no
//! mode tabs; every control visible and labelled (Parallel Universe David).

pub mod autoturn;
pub mod book_size;
mod calibration;
mod capture;
mod chrome;
pub mod cli;
pub mod decode;
mod grid;
pub mod help;
pub mod import;
pub mod lama;
pub mod margins;
pub mod mat;
pub mod matwatch;
mod outline_draft;
mod overlays;
mod page_view;
pub mod pagenum;
mod panels;
pub mod process;
mod processing;
mod project_ops;
mod project_place;
pub mod ruler;
pub mod settings;
mod settings_ui;
mod sheet_read;
mod test_api;
pub mod theme;
pub use calibration::{CalibrationStore, StoredCalibration};
pub use page_view::View;
pub use panels::RailCard;
use {calibration::*, chrome::*, overlays::*, page_view::*, panels::*};

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use egui::{
    Align, Color32, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Vec2,
};
use pagelifter_capture::{
    ButtonEvent, Camera, CameraKind, CameraStatus, Command, Event, FocusCaps, FocusMode,
    FocusReport, ScanButton, Source,
};
pub use pagelifter_core::Split;
use pagelifter_core::{Capture, NewShot, Profile, Project, Trigger};

use decode::{DecodedDetail, DecodedPreview, DecodedStill, DetailJob, StillJob};
use pagelifter_ocr::PageText;
use pagelifter_pages::look::{Colours, Look};
use process::{Output, ProcEvent, ProcJob, Processed, Stage};
use theme::{Palette, ThemePref};

/// Uncalibrated scale until rig calibration exists (RESEARCH.md: ≈ 265 ppi
/// at the default arm height on 6528-px stills).
const UNCALIBRATED_PX_PER_MM_FULL: f32 = 265.0 / 25.4;
const FULL_WIDTH: f32 = 6528.0;

#[derive(Clone)]
pub struct AppConfig {
    pub fake_camera: bool,
    /// With the fake camera: a JPEG returned for every still (tests, demos).
    pub fake_still: Option<PathBuf>,
    pub projects_root: PathBuf,
    /// Where settings and camera calibrations are kept between runs.
    pub config_dir: PathBuf,
    pub scan_button: bool,
}

impl AppConfig {
    pub fn from_env() -> AppConfig {
        AppConfig {
            fake_camera: std::env::var_os("PAGELIFTER_FAKE_CAMERA").is_some(),
            fake_still: std::env::var_os("PAGELIFTER_FAKE_STILL").map(PathBuf::from),
            projects_root: std::env::var_os("PAGELIFTER_PROJECTS")
                .map(PathBuf::from)
                .unwrap_or_else(pagelifter_core::default_root),
            config_dir: std::env::var_os("PAGELIFTER_CONFIG")
                .map(PathBuf::from)
                .unwrap_or_else(settings::default_dir),
            scan_button: std::env::var_os("PAGELIFTER_NO_SCAN_BUTTON").is_none(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TriggerMode {
    Manual,
    Timer,
    AutoPageTurn,
}

struct Pending {
    /// A calibration sheet shot: kept out of the book.
    for_calibration: bool,
    /// A mat shot (empty mat or holders): kept out of the book.
    mat: Option<mat::MatStep>,
    trigger: Trigger,
    replace: Option<u64>,
    insert_after: Option<u64>,
    since: Instant,
}

#[derive(Clone, Debug, PartialEq)]
enum VoiceStatus {
    Off,
    Starting,
    Listening(String),
    Failed(String),
}

enum Flash {
    Captured {
        page_no: usize,
        latency: Duration,
        replaced: bool,
    },
    Failed(String),
    Removed(usize),
    /// Pages moved: how many, and to which page number.
    Moved(usize, usize),
}

/// Processing of one page's current shot (`stamp` = which shot, layout and
/// language): pages found and flattened, then their text read.
enum ProcState {
    Queued {
        stamp: String,
    },
    Working {
        stamp: String,
        stage: Stage,
        pages: Option<Arc<Processed>>,
    },
    Done {
        stamp: String,
        pages: Arc<Processed>,
        texts: Vec<Arc<PageText>>,
        checks: Vec<process::PageCheck>,
        secs: Option<f32>,
    },
    Failed {
        stamp: String,
        msg: String,
    },
}

/// "Page 3" or "Page 3 (left)", as the page is called in lists.
fn page_name(capture: usize, k: usize, of: usize) -> String {
    if of > 1 {
        format!(
            "Page {} ({})",
            capture + 1,
            if k == 0 { "left" } else { "right" }
        )
    } else {
        format!("Page {}", capture + 1)
    }
}

/// A page's own problems, in words.
fn page_warnings(c: &process::PageCheck) -> Vec<String> {
    let mut out = Vec::new();
    if c.glare() {
        out.push(format!(
            "glare — the lamp's reflection covers {:.0} % of it; shoot it flatter, or with a polarising filter",
            (c.glare * 100.0).max(1.0)
        ));
    }
    if c.soft() {
        out.push(format!(
            "blurred text (sharpness {:.2}; sharp pages read about 0.40) — reshoot, check the focus",
            c.sharpness.unwrap_or(0.0)
        ));
    }
    out
}

impl ProcState {
    fn stamp(&self) -> &str {
        match self {
            ProcState::Queued { stamp }
            | ProcState::Working { stamp, .. }
            | ProcState::Done { stamp, .. }
            | ProcState::Failed { stamp, .. } => stamp,
        }
    }
    fn pages(&self) -> Option<&Arc<Processed>> {
        match self {
            ProcState::Working { pages, .. } => pages.as_ref(),
            ProcState::Done { pages, .. } => Some(pages),
            _ => None,
        }
    }
}

struct PageTex {
    display: TextureHandle,
    thumb: TextureHandle,
}

/// What the centre area shows. All three are visible as buttons on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CentreMode {
    Live,
    Page,
    Grid,
}

/// Opens a file or folder in the system's own app (file manager, image viewer).
fn open_path(path: impl AsRef<std::ffi::OsStr>) {
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(path.as_ref());
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(path.as_ref());
        c
    };
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path.as_ref());
        c
    };
    let _ = cmd.spawn();
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// Where a capture's pages are (see `made_of`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// Made with the settings now.
    Done,
    /// Being made.
    Making,
    /// Waiting to be made (new, or made with other settings).
    Waiting,
    Failed,
}

/// The page in view, reduced for the Image card's preview: its pages,
/// their full size, and the scale of the reduction.
type AdjustBase = (Vec<image::RgbImage>, PageSizes, f32);
/// The capture and its stamp without the look.
type AdjustKey = (u64, String);

/// Pages' full sizes, px.
type PageSizes = Vec<[u32; 2]>;

pub struct PageLifterApp {
    config: AppConfig,
    pub theme: ThemePref,
    applied_theme: Option<ThemePref>,
    /// The settings as last saved (saved again whenever one changes).
    saved_settings: settings::Settings,
    settings_error: Option<String>,

    camera: Option<Camera>,
    camera_status: CameraStatus,
    /// What the open camera's focus can do (from its streaming status).
    focus_caps: FocusCaps,
    /// The cameras found when the camera was last opened (or looked for).
    sources: Vec<Source>,
    /// The one open now.
    source: Option<Source>,
    /// The camera chosen in the camera menu (remembered).
    camera_key: Option<String>,
    previews: Option<Receiver<DecodedPreview>>,
    live: Option<TextureHandle>,
    live_size: Vec2,
    sharpness: f32,
    sharpness_peak: f32,
    focus: FocusReport,
    focus_manual: bool,
    focus_value: u16,

    button: Option<ScanButton>,
    /// A message that stays until closed (a reopened project after a crash).
    notice: Option<String>,
    /// Where the mode bar ends and the notice ends (last frame; screen y).
    mode_bar_bottom: f32,
    notice_bottom: Option<f32>,
    /// All pages shows the photos as shot, not the pages made from them.
    pub grid_photos: bool,
    /// Projects found, listed when Open… is pressed.
    project_list: Vec<pagelifter_core::ProjectEntry>,
    places: project_place::Places,
    /// Voice capture: on, the listener and what it last said.
    voice_on: bool,
    voice_mic: Option<String>,
    voice: Option<pagelifter_voice::Listener>,
    voice_status: VoiceStatus,
    voice_level: f32,
    /// The microphones, listed when Settings is opened.
    mics: Vec<pagelifter_voice::Mic>,
    button_status: Option<ButtonEvent>,

    title: String,
    profile: Profile,
    /// How the shots of a project not yet created are split.
    pub new_split: Split,
    project: Option<Project>,
    pages_tex: HashMap<u64, PageTex>,
    still_jobs: Sender<StillJob>,
    /// Photos being added (Add photos, or dropped on the window): the
    /// reader, how many are done of how many, and those that failed.
    import_rx: Option<Receiver<import::ImportMsg>>,
    import_count: (usize, usize),
    import_failed: Vec<String>,
    stills: Receiver<DecodedStill>,

    pub view: View,
    pub mode: CentreMode,
    grid_sel: std::collections::BTreeSet<u64>,
    /// The "Move to page N" field, while it is being set.
    move_target: Option<usize>,
    grid_anchor: Option<u64>,
    /// The shots being dragged to a new place in All pages.
    pub grid_drag: Option<Vec<u64>>,
    /// Each grid cell's place this frame (for where a drag drops).
    grid_rects: Vec<(usize, Rect)>,
    /// All pages: each shot's page numbers in the book, this frame.
    grid_ranges: Vec<Option<(usize, usize)>>,
    grid_size: f32,
    last_removed: Option<Vec<(usize, Capture)>>,
    append_while_viewing: Option<u64>,
    detail_jobs: Sender<DetailJob>,
    details: Receiver<DecodedDetail>,
    detail: Option<(DetailJob, TextureHandle)>,
    detail_sent: Option<DetailJob>,

    proc_jobs: Sender<ProcJob>,
    proc_events: Receiver<ProcEvent>,
    procs: HashMap<u64, ProcState>,
    /// Flattened page previews per capture, with the stamp they belong to.
    flat_tex: HashMap<u64, (String, Vec<TextureHandle>)>,
    /// Full-resolution tiles of the flattened pages in view (loaded when
    /// zoomed past the previews), and the load under way.
    flat_detail: Option<FlatDetail>,
    flat_detail_rx: Option<(u64, String, Receiver<FlatTiles>)>,
    /// Page view shows the flattened pages (true) or the capture as shot.
    pub view_flat: bool,
    pub show_text_boxes: bool,
    /// Paint fingers found over the pages out (Clean-up, right panel).
    pub paint_out_fingers: bool,
    /// With it: remove striped finger cots and the hands wearing them
    /// with AI (Clean-up, right panel).
    pub ai_fingers: bool,
    /// Cropping to the reference lines each page's text up with the
    /// reference's (same margins), not just centred where its crop was.
    pub align_text: bool,
    /// Every page of the book made one size (Crop card).
    pub same_size: bool,
    /// With Same size: each page placed by its read text, not its outer edge.
    pub same_size_text: bool,
    /// Keep each page lossless as well (PNG), for Export images.
    pub lossless: bool,
    /// Refine flattened pages with the AI model (AADD).
    ai_flatten: bool,
    /// Level the flattened pages by their text lines.
    pub level_lines: bool,
    /// Language the text is read as (visible in the Text section).
    pub language: pagelifter_ocr::Language,
    /// Read the text (OCR); off: no text, no text layer in the PDF.
    pub read_text: bool,
    /// The AI models on the graphics card (Settings).
    pub gpu: bool,
    export: Option<Receiver<Result<PathBuf, String>>>,
    /// The last export's outcome (None while none finished).
    export_result: Option<Result<PathBuf, String>>,
    /// Where the calibration sheet was saved (or why it wasn't).
    calib_sheet: Option<Result<PathBuf, String>>,
    shape_sheet: Option<Result<PathBuf, String>>,
    /// The saved calibrations, one per camera height, and the one in use.
    calibrations: CalibrationStore,
    /// The Settings card is open (folds down from the gear button).
    pub settings_open: bool,
    /// Where the gear button is (the card hangs from it).
    settings_anchor: Rect,
    /// The top bar (header bar) as last drawn: its empty part moves the window.
    header_rect: Rect,
    /// Width of the header bar's right part (Help, Settings, window buttons).
    header_right_w: f32,
    /// The Help card (the manual) is open.
    pub help_open: bool,
    help_anchor: Rect,
    help_toggled: bool,
    /// Scroll the manual to this section next frame.
    help_jump: Option<usize>,
    /// Where the bottom bar's Calibration button is (it opens the card too).
    calibration_button: Rect,
    /// A button opened or closed Settings this frame (so that click is not
    /// also taken as a click outside the card).
    settings_toggled: bool,
    /// Name for the calibration being measured.
    calib_name: String,
    /// Asking to confirm deleting this calibration (id).
    calib_delete: Option<String>,
    /// The sheet shot being measured is a check of the saved calibrations
    /// (not a shot for a new one).
    calib_checking: bool,
    /// The last check: every saved calibration against the sheet now.
    calib_check: Option<Result<Vec<CheckRow>, String>>,
    /// Page calibration changes apply to the pages after it too.
    cal_apply_after: bool,
    /// Crop mode in Page view: each flattened page shows handles.
    pub crop_edit: bool,
    /// The left rail's open card, if any.
    pub rail: Option<RailCard>,
    /// The look being set in the Image section, before it is let go of.
    pub look_draft: Look,
    /// When a slider last moved by key or typing (it is taken after a pause).
    adjust_changed_at: Option<Instant>,
    /// The page in view, reduced, from its masters: (capture, pages, their
    /// full size, scale of the reduction).
    adjust_base: Option<(AdjustKey, Arc<Vec<image::RgbImage>>, PageSizes, f32)>,
    adjust_base_rx: Option<(AdjustKey, Receiver<Option<AdjustBase>>)>,
    /// The page in view in the draft look: (capture, look, textures).
    adjust_preview: Option<(AdjustKey, Look, Vec<TextureHandle>)>,
    adjust_rx: Option<Receiver<(AdjustKey, Look, Vec<egui::ColorImage>)>>,
    /// LaMa being downloaded (or failed to be).
    lama_dl: Option<Arc<lama::Download>>,
    /// A text recogniser for another script being downloaded.
    script_dl: Option<Arc<lama::Download>>,
    canvas_rect: Rect,
    /// Original view: the page outline's handles shown, to correct it.
    pub outline_edit: bool,
    /// The capture whose outline is being edited.
    outline_edit_of: Option<u64>,
    /// Dragging an outline handle: the capture, the handle, how far (screen px).
    outline_drag: Option<(u64, OutlineHandle, Vec2)>,
    /// A crop being dragged: (capture, page, crop now, handle).
    crop_drag: Option<(u64, usize, pagelifter_core::Crop, CropHandle)>,
    /// Dragging the spine in Original: the capture, which part (an end or
    /// the line), and how far (screen px).
    spine_drag: Option<(u64, overlays::SpinePart, Vec2)>,
    /// Tests: where the outline handles were last drawn (screen; order of
    /// Left, Right, Top, Bottom, then the corners from top left, clockwise).
    #[doc(hidden)]
    pub outline_on_screen: Vec<Pos2>,
    /// Tests: where the spine was last drawn (screen, middle).
    #[doc(hidden)]
    pub spine_on_screen: Option<Pos2>,
    /// The outline and spine last drawn on a capture, kept on show (dashed)
    /// while its pages are made again after a correction.
    shape_shown: Option<overlays::ShapeShown>,
    /// Outlines being corrected by hand, by capture: not made into pages yet.
    drafts: HashMap<u64, outline_draft::Draft>,
    /// Where the corner or spine end being dragged is now (screen): the
    /// magnifier is drawn over it.
    drag_point: Option<Pos2>,
    /// Corrections by hand, newest last: the capture and its outline and
    /// spine before each (for Undo correction).
    hand_undo: Vec<(
        u64,
        Option<pagelifter_core::OutlineEdit>,
        Option<pagelifter_core::SpineEdit>,
    )>,
    /// Tests: where the spine's two grips (top, bottom) were last drawn.
    #[doc(hidden)]
    pub spine_grips_on_screen: Option<[Pos2; 2]>,
    /// Draw the reference page's size on the other pages.
    pub show_reference: bool,
    /// The ruler overlay (true mm on the mat; needs a calibration).
    pub show_ruler: bool,
    /// Measure mode: a drag measures instead of panning.
    pub measure_mode: bool,
    /// The last measurement, in mat mm (stays with the image).
    measure: Option<([f64; 2], [f64; 2])>,
    /// The view shown has a ruler (set each frame; for the zoom controls).
    ruler_here: bool,
    /// Folder of the calibration being measured (its sheet shots).
    calib_dir: Option<PathBuf>,
    /// Calibrating now: the sheet shots so far and their joint fit.
    calib_shots: Vec<pagelifter_pages::calib::SheetShot>,
    calib_fit: Option<Result<pagelifter_pages::Calibration, String>>,
    /// The taught holders, the mat shot being worked on and what it said.
    holders: mat::HolderStore,
    mat_busy: Option<Receiver<Result<mat::MatResult, String>>>,
    mat_msg: Option<String>,
    /// Watching the empty mat for a moved camera.
    mat_watch: matwatch::MatWatch,
    calib_busy: Option<Receiver<Result<pagelifter_pages::calib::SheetShot, String>>>,
    /// Reading the page-shape sheet on a capture's pages, and what was read.
    sheet_busy: Option<Receiver<sheet_read::SheetReading>>,
    sheet_reading: Option<sheet_read::SheetReading>,
    calib_msg: Option<String>,
    /// For waking the UI from worker threads.
    ctx: egui::Context,

    pending: Option<Pending>,
    flash: Option<(Flash, Instant)>,
    pub selected: Option<u64>,
    /// Printed page numbers believed, by (capture, page), and the
    /// skipped / repeated pages they show (see `pagenum`).
    numbers: HashMap<(u64, usize), u32>,
    /// The likeliest number on each page, believed or not.
    number_guess: HashMap<(u64, usize), u32>,
    pub number_issues: Vec<pagenum::Issue>,
    /// Everything to check, book-wide, in book order: the page and why.
    pub to_check: Vec<(pagenum::At, String)>,
    /// Leave blank pages out of the PDF.
    pub skip_blank: bool,
    /// How the finished pages look.
    pub look: Look,
    /// A right-panel section to open and scroll to (from the steps row).
    open_section: Option<&'static str>,
    /// What a capture becomes: separate pages, a whole spread, as shot.
    pub output: Output,
    pub follow_newest: bool,
    pub trigger_mode: TriggerMode,
    timer_secs: f32,
    timer_running: bool,
    timer_next: Option<Instant>,
    auto_turn: autoturn::AutoTurn,
    /// Auto page turn asked for a capture (taken after polling).
    auto_turn_fire: bool,
    error: Option<String>,
}

impl PageLifterApp {
    pub fn new(cc: &eframe::CreationContext<'_>, config: AppConfig) -> Self {
        let ctx = cc.egui_ctx.clone();
        install_fonts(&ctx);
        let (still_jobs, stills) = decode::spawn_still_decoder(ctx.clone());
        let (detail_jobs, details) = decode::spawn_detail_decoder(ctx.clone());
        let (proc_jobs, proc_events) = process::spawn_worker(ctx.clone());
        let saved = settings::Settings::load(&config.config_dir);
        let mut app = PageLifterApp {
            config: config.clone(),
            saved_settings: saved.clone(),
            settings_error: None,
            theme: saved.theme,
            applied_theme: None,
            camera: None,
            camera_status: CameraStatus::Connecting,
            focus_caps: FocusCaps::SCANMAX,
            sources: Vec::new(),
            source: None,
            camera_key: saved.camera.clone(),
            previews: None,
            live: None,
            live_size: Vec2::new(1600.0, 1200.0),
            sharpness: 0.0,
            sharpness_peak: 1.0,
            focus: FocusReport::default(),
            focus_manual: saved.focus_manual,
            focus_value: saved.focus_value,
            button: None,
            button_status: None,
            title: "Untitled".into(),
            profile: saved.profile,
            new_split: Split::Auto,
            project: None,
            pages_tex: HashMap::new(),
            still_jobs,
            import_rx: None,
            import_count: (0, 0),
            import_failed: Vec::new(),
            stills,
            view: View::default(),
            mode: CentreMode::Live,
            grid_sel: Default::default(),
            move_target: None,
            grid_anchor: None,
            grid_drag: None,
            grid_rects: Vec::new(),
            grid_ranges: Vec::new(),
            grid_size: 220.0,
            last_removed: None,
            append_while_viewing: None,
            detail_jobs,
            details,
            detail: None,
            detail_sent: None,
            proc_jobs,
            proc_events,
            procs: HashMap::new(),
            flat_tex: HashMap::new(),
            flat_detail: None,
            flat_detail_rx: None,
            view_flat: true,
            show_text_boxes: false,
            paint_out_fingers: saved.paint_out_fingers,
            ai_fingers: saved.ai_fingers,
            align_text: saved.align_text,
            same_size: saved.same_size,
            same_size_text: saved.same_size_text,
            lossless: saved.lossless,
            ai_flatten: saved.ai_flatten,
            level_lines: saved.level_lines,
            notice: None,
            mode_bar_bottom: 0.0,
            notice_bottom: None,
            grid_photos: false,
            project_list: Vec::new(),
            places: project_place::Places {
                folder: saved.projects_folder.clone(),
                elsewhere: saved.other_projects.clone(),
                ..Default::default()
            },
            voice_on: saved.voice,
            voice_mic: saved.voice_mic.clone(),
            voice: None,
            voice_status: VoiceStatus::Off,
            voice_level: 0.0,
            mics: Vec::new(),
            language: saved.language,
            read_text: saved.read_text,
            gpu: {
                pagelifter_ocr::set_gpu(saved.gpu);
                saved.gpu
            },
            export: None,
            export_result: None,
            calib_sheet: None,
            shape_sheet: None,
            calibrations: CalibrationStore::load(&config.config_dir, &config.projects_root),
            settings_open: false,
            settings_anchor: Rect::NOTHING,
            header_rect: Rect::NOTHING,
            header_right_w: 260.0,
            calibration_button: Rect::NOTHING,
            help_open: false,
            help_anchor: Rect::NOTHING,
            help_toggled: false,
            help_jump: None,
            settings_toggled: false,
            calib_name: String::new(),
            calib_delete: None,
            calib_checking: false,
            calib_check: None,
            calib_dir: None,
            cal_apply_after: true,
            crop_edit: false,
            rail: None,
            look_draft: saved.look,
            adjust_changed_at: None,
            adjust_base: None,
            adjust_base_rx: None,
            adjust_preview: None,
            adjust_rx: None,
            lama_dl: None,
            script_dl: None,
            canvas_rect: Rect::NOTHING,
            outline_edit: false,
            outline_edit_of: None,
            outline_drag: None,
            crop_drag: None,
            spine_drag: None,
            spine_on_screen: None,
            spine_grips_on_screen: None,
            shape_shown: None,
            drafts: HashMap::new(),
            drag_point: None,
            hand_undo: Vec::new(),
            outline_on_screen: Vec::new(),
            show_reference: true,
            show_ruler: saved.ruler_overlay,
            measure_mode: false,
            measure: None,
            ruler_here: false,
            calib_shots: Vec::new(),
            calib_fit: None,
            holders: mat::HolderStore::load(&config.config_dir),
            mat_busy: None,
            mat_msg: None,
            mat_watch: Default::default(),
            calib_busy: None,
            sheet_busy: None,
            sheet_reading: None,
            calib_msg: None,
            ctx: ctx.clone(),
            pending: None,
            flash: None,
            selected: None,
            numbers: HashMap::new(),
            number_guess: HashMap::new(),
            number_issues: Vec::new(),
            to_check: Vec::new(),
            skip_blank: saved.skip_blank,
            look: saved.look,
            open_section: None,
            // As shot is chosen per shot now (Pages); the setting is for
            // shots of two pages.
            output: match saved.output {
                Output::AsShot => Output::Separate,
                o => o,
            },
            follow_newest: true,
            trigger_mode: saved.trigger_mode,
            timer_secs: saved.timer_secs,
            timer_running: false,
            timer_next: None,
            auto_turn: autoturn::AutoTurn::default(),
            auto_turn_fire: false,
            error: None,
        };
        // Calibrations found beside the projects (earlier versions) move
        // into the config folder; the old files are left where they were.
        if !CalibrationStore::path(&config.config_dir).exists() && !app.calibrations.list.is_empty()
        {
            app.save_calibrations();
        }
        app.open_camera(&ctx);
        if config.scan_button && !config.fake_camera {
            app.button = Some(ScanButton::spawn());
        }
        app.sync_voice();
        // Crash recovery: a marker exists while PageLifter runs; found at
        // start, the last run did not end normally.
        let marker = config.config_dir.join("running");
        let crashed = marker.exists();
        let _ = std::fs::create_dir_all(&config.config_dir);
        let _ = std::fs::write(&marker, std::process::id().to_string());
        if let Some(dir) = saved
            .last_project
            .as_ref()
            .filter(|d| d.join("project.json").exists())
        {
            app.open_project(dir, crashed);
        }
        app
    }

    // ---------------------------------------------------------------- events

    fn poll(&mut self, ctx: &egui::Context) {
        // LaMa downloaded: the pages are made again with it.
        if self
            .lama_dl
            .as_ref()
            .is_some_and(|d| matches!(d.ended(), Some(Ok(()))))
        {
            self.lama_dl = None;
            self.requeue_all();
        }
        // A text recogniser downloaded: the text is read with it.
        if self
            .script_dl
            .as_ref()
            .is_some_and(|d| matches!(d.ended(), Some(Ok(()))))
        {
            self.script_dl = None;
            self.requeue_all();
        }
        self.poll_calibration();
        self.poll_sheet_read();
        self.poll_drafts();
        self.poll_moving(ctx);
        self.poll_import(ctx);
        self.poll_mat();
        if let Some((id, stamp, rx)) = &self.flat_detail_rx
            && let Ok(pages) = rx.try_recv()
        {
            let pages = pages
                .into_iter()
                .enumerate()
                .map(|(p, tiles)| {
                    tiles
                        .into_iter()
                        .enumerate()
                        .map(|(k, (img, r))| {
                            let t = ctx.load_texture(
                                format!("flat-detail-{id}-{p}-{k}"),
                                img,
                                egui::TextureOptions::LINEAR,
                            );
                            (t, r)
                        })
                        .collect()
                })
                .collect();
            self.flat_detail = Some(FlatDetail {
                id: *id,
                stamp: stamp.clone(),
                pages,
            });
            self.flat_detail_rx = None;
        }
        if let Some(rx) = &self.previews
            && let Ok(p) = rx.try_recv()
        {
            self.live_size = Vec2::new(
                p.image.resolution()[0] as f32,
                p.image.resolution()[1] as f32,
            );
            self.sharpness = p.sharpness;
            self.sharpness_peak = (self.sharpness_peak * 0.999).max(p.sharpness).max(1.0);
            // Auto page turn watches the live view (not while a still is
            // being taken: that view is the page being captured).
            if self.trigger_mode == TriggerMode::AutoPageTurn
                && self.pending.is_none()
                && self.auto_turn.feed(&p.thumb, Instant::now())
            {
                self.auto_turn_fire = true;
            }
            // A moved camera, seen on the empty mat (not while a still is
            // being taken).
            if self.pending.is_none() {
                let f = self.mat_file();
                self.mat_watch.set_mat(f.exists().then_some(f));
                self.mat_watch.feed(|| {
                    let [w, h] = p.image.resolution();
                    let raw = p
                        .image
                        .pixels()
                        .iter()
                        .flat_map(|c| [c.r(), c.g(), c.b()])
                        .collect();
                    image::RgbImage::from_raw(w as u32, h as u32, raw).unwrap_or_default()
                });
            }
            match &mut self.live {
                Some(t) => t.set(p.image, egui::TextureOptions::LINEAR),
                None => {
                    self.live =
                        Some(ctx.load_texture("live", p.image, egui::TextureOptions::LINEAR))
                }
            }
        }
        if let Some(pagelifter_pages::MatCheck::Moved { scale, shift }) = self.mat_watch.poll() {
            self.notice = Some(format!(
                "The camera seems to have moved since the empty mat was measured: {}. \
                 Calibrate again (Calibration card), then measure the empty mat again (Mat \
                 card).",
                matwatch::describe(scale, shift)
            ));
        }
        self.poll_camera(ctx);
        self.poll_processing(ctx);
        self.poll_triggers(ctx);
    }

    /// Camera events and decoded stills.
    fn poll_camera(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(cam) = &self.camera {
            while let Ok(e) = cam.events().try_recv() {
                events.push(e);
            }
        }
        for e in events {
            match e {
                Event::Status(s) => {
                    if matches!(s, CameraStatus::Failed(_) | CameraStatus::Stopped) {
                        self.pending = None;
                    }
                    if let CameraStatus::Streaming { focus, .. } = &s {
                        self.focus_caps = *focus;
                    }
                    self.camera_status = s;
                }
                Event::Still(s) => self.on_still(s),
                Event::StillFailed(m) => {
                    self.pending = None;
                    self.flash = Some((Flash::Failed(m), Instant::now()));
                }
                Event::Focus(f) => {
                    self.focus = f;
                    if let (false, Some(p)) = (self.focus_manual, f.position) {
                        self.focus_value = p;
                    }
                }
                Event::Log(m) => log::info!("camera: {m}"),
            }
        }
        while let Ok(d) = self.stills.try_recv() {
            let display = ctx.load_texture(
                format!("page-{}", d.id),
                d.display,
                egui::TextureOptions::LINEAR,
            );
            let thumb = ctx.load_texture(
                format!("thumb-{}", d.id),
                d.thumb,
                egui::TextureOptions::LINEAR,
            );
            self.pages_tex.insert(d.id, PageTex { display, thumb });
        }
    }

    /// Processing progress, exports and detail views.
    fn poll_processing(&mut self, ctx: &egui::Context) {
        while let Ok(e) = self.proc_events.try_recv() {
            let id = match &e {
                ProcEvent::Stage { id, .. }
                | ProcEvent::Pages { id, .. }
                | ProcEvent::Done { id, .. }
                | ProcEvent::Failed { id, .. } => *id,
            };
            // Only for the shot (and settings) still current.
            let Some(cur) = self.procs.get(&id) else {
                continue;
            };
            let stamp = match &e {
                ProcEvent::Stage { stamp, .. }
                | ProcEvent::Pages { stamp, .. }
                | ProcEvent::Done { stamp, .. }
                | ProcEvent::Failed { stamp, .. } => stamp.clone(),
            };
            if cur.stamp() != stamp {
                continue;
            }
            let pages = cur.pages().cloned();
            let next = match e {
                ProcEvent::Stage { stage, .. } => ProcState::Working {
                    stamp,
                    stage,
                    pages,
                },
                ProcEvent::Pages {
                    pages, previews, ..
                } => {
                    let tex = previews
                        .into_iter()
                        .enumerate()
                        .map(|(k, img)| {
                            // Mipmapped: shown small in All pages too.
                            ctx.load_texture(
                                format!("flat-{id}-{k}"),
                                img,
                                egui::TextureOptions {
                                    mipmap_mode: Some(egui::TextureFilter::Linear),
                                    ..egui::TextureOptions::LINEAR
                                },
                            )
                        })
                        .collect();
                    self.flat_tex.insert(id, (stamp.clone(), tex));
                    ProcState::Working {
                        stamp,
                        stage: Stage::Text,
                        pages: Some(pages),
                    }
                }
                ProcEvent::Done {
                    texts,
                    secs,
                    checks,
                    ..
                } => match pages {
                    Some(pages) => ProcState::Done {
                        stamp,
                        pages,
                        texts,
                        checks,
                        secs,
                    },
                    None => ProcState::Failed {
                        stamp,
                        msg: "pages missing".into(),
                    },
                },
                ProcEvent::Failed { msg, .. } => ProcState::Failed { stamp, msg },
            };
            self.procs.insert(id, next);
        }
        if let Some(rx) = &self.export
            && let Ok(r) = rx.try_recv()
        {
            self.export = None;
            self.export_result = Some(r);
        }
        while let Ok(d) = self.details.try_recv() {
            let tex = ctx.load_texture("detail", d.image, egui::TextureOptions::LINEAR);
            self.detail = Some((d.job, tex));
        }
    }

    /// The scan button, voice, Space, auto page turn and the timer.
    fn poll_triggers(&mut self, ctx: &egui::Context) {
        let mut presses = 0;
        if let Some(b) = &self.button {
            while let Ok(e) = b.events().try_recv() {
                if e == ButtonEvent::Pressed {
                    presses += 1;
                } else {
                    self.button_status = Some(e);
                }
            }
        }
        if presses > 0 {
            self.trigger(Trigger::ScanButton);
        }
        let mut said = Vec::new();
        if let Some(v) = &self.voice {
            while let Ok(e) = v.events().try_recv() {
                match e {
                    pagelifter_voice::VoiceEvent::Listening { mic } => {
                        self.voice_status = VoiceStatus::Listening(mic)
                    }
                    pagelifter_voice::VoiceEvent::Level(l) => self.voice_level = l,
                    pagelifter_voice::VoiceEvent::Heard(k) => said.push(k),
                    pagelifter_voice::VoiceEvent::Failed(m) => {
                        self.voice_status = VoiceStatus::Failed(m)
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        for k in said {
            self.heard(&k);
        }
        // Space = Capture (visible on the button), unless typing in a text field.
        if ctx.input(|i| i.key_pressed(egui::Key::Space)) && !ctx.egui_wants_keyboard_input() {
            self.trigger(Trigger::SpaceKey);
        }
        // Auto page turn.
        if std::mem::take(&mut self.auto_turn_fire) {
            self.trigger(Trigger::AutoTurn);
        }
        if self.trigger_mode == TriggerMode::AutoPageTurn {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        // Timer mode.
        if self.trigger_mode == TriggerMode::Timer && self.timer_running {
            let next = *self
                .timer_next
                .get_or_insert_with(|| Instant::now() + Duration::from_secs_f32(self.timer_secs));
            if Instant::now() >= next && self.pending.is_none() {
                self.trigger(Trigger::Timer);
                self.timer_next = Some(Instant::now() + Duration::from_secs_f32(self.timer_secs));
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.since.elapsed() > Duration::from_secs(8))
        {
            self.pending = None;
            self.flash = Some((
                Flash::Failed("no still from the camera".into()),
                Instant::now(),
            ));
        }
        if self.pending.is_some() || self.flash.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

impl eframe::App for PageLifterApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.applied_theme != Some(self.theme) {
            ctx.set_theme(self.theme.egui());
            self.applied_theme = Some(self.theme);
        }
        self.poll(&ctx);
        self.dropped_photos(&ctx);
        self.check_book();
        if let Some((_, t)) = &self.flash
            && t.elapsed() > Duration::from_secs(3)
        {
            self.flash = None;
        }
        let pal = Palette::for_dark_mode(ctx.theme() == egui::Theme::Dark);

        let header = egui::Panel::top("top").show(ui, |ui| {
            // Under everything in the bar: its empty part is the title bar.
            let bar = ui.interact(
                self.header_rect,
                egui::Id::unique("header-drag"),
                Sense::click_and_drag(),
            );
            if bar.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if bar.double_clicked() {
                let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
            ui.add_space(4.0);
            self.top_bar(ui, &pal);
            ui.add_space(2.0);
        });
        self.header_rect = header.response.rect;
        egui::Panel::bottom("bottom").show(ui, |ui| self.bottom_bar(ui, &pal));
        egui::Panel::right("right")
            .default_size(380.0)
            .min_size(300.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.output_panel(ui));
            });
        egui::CentralPanel::no_frame().show(ui, |ui| self.centre(ui, &pal));
        if self.mode == CentreMode::Page && self.view_flat {
            self.adjust_feed(&ctx);
        }
        self.rail_ui(&ctx, &pal);
        self.settings_window(&ctx);
        self.help_window(&ctx);
        self.notice_ui(&ctx);
        resize_edges(&ctx);
        self.save_settings_if_changed();
    }

    fn on_exit(&mut self) {
        self.camera = None; // release the camera (uvcvideo re-attaches)
        self.save_settings_if_changed();
        let _ = std::fs::remove_file(self.config.config_dir.join("running"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_drags_stay_inside_the_page() {
        let c = [0.1, 0.1, 0.9, 0.9];
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        let m = drag_crop(c, CropHandle::Move, Vec2::new(0.5, -0.5));
        assert!(near(m, [0.2, 0.0, 1.0, 0.8]), "{m:?}");
        let l = drag_crop(c, CropHandle::TopLeft, Vec2::new(0.9, -0.3));
        assert!(
            (l[0] - 0.85).abs() < 1e-6 && l[1] == 0.0 && l[2] == 0.9,
            "{l:?}"
        );
        let r = drag_crop(c, CropHandle::Right, Vec2::new(0.05, 0.4));
        assert!(
            (r[2] - 0.95).abs() < 1e-6 && r[1] == 0.1 && r[3] == 0.9,
            "{r:?}"
        );
        // To a reference size near the edge: moved inside, never larger than the page.
        assert!(near(
            crop_centred([0.9, 0.5], [0.5, 0.4]),
            [0.5, 0.3, 1.0, 0.7]
        ));
        assert!(near(
            crop_centred([0.5, 0.5], [1.3, 0.5]),
            [0.0, 0.25, 1.0, 0.75]
        ));
    }

    #[test]
    fn a_single_old_calibration_becomes_the_first_of_the_list() {
        let root = tempfile::tempdir().unwrap();
        assert!(
            CalibrationStore::load(&root.path().join("config"), root.path())
                .active()
                .is_none()
        );
        let c: pagelifter_pages::Calibration = serde_json::from_value(serde_json::json!({
            "table_to_raw": [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            "rectify": {"m": [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "ppi": 348.0},
            "px_per_mm": 13.7, "rms_px": 5.0, "max_px": 15.0, "shots": 3, "points": 1368,
            "scale_change_x": -7.0, "scale_change_y": -1.0, "width": 6528, "height": 4896
        }))
        .unwrap();
        let old = serde_json::json!({"created": "2026-12-04T22:00:00+01:00", "calibration": c});
        std::fs::write(root.path().join("camera-calibration.json"), old.to_string()).unwrap();
        let s = CalibrationStore::load(&root.path().join("config"), root.path());
        let k = s.active().expect("the old one is in use");
        assert_eq!(k.name, "Camera height 1");
        assert_eq!(s.next_name(), "Camera height 2");
        s.save(&root.path().join("config")).unwrap();
        std::fs::remove_file(root.path().join("camera-calibration.json")).unwrap();
        assert_eq!(
            CalibrationStore::load(&root.path().join("config"), root.path())
                .list
                .len(),
            1
        );
    }
}
