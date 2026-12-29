//! PageLifter project model.
//!
//! A project is a plain folder (no database — see docs/ui-review.md):
//!
//! ```text
//! <project>/
//!   project.json          title, profile, page order (written atomically)
//!   captures/0001.jpg     raw camera JPEG, never modified
//!   captures/0001.json    sidecar: when, how, focus, latency
//!   captures/0001.r1.jpg  earlier shot of a reshot page (kept, not deleted)
//! ```
//!
//! Pages are addressed by a stable `id`, never by list position.

pub mod calib;

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Profile {
    #[default]
    BookSpread,
    SinglePages,
    LooseDocuments,
}

impl Profile {
    pub const ALL: [Profile; 3] = [
        Profile::BookSpread,
        Profile::SinglePages,
        Profile::LooseDocuments,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Profile::BookSpread => "Book spread",
            Profile::SinglePages => "Single pages",
            Profile::LooseDocuments => "Loose documents",
        }
    }
}

/// How many pages a shot holds, and so how it is cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Split {
    /// Found from the paper: two pages when it is clearly wider than tall
    /// (an open book or magazine), otherwise one.
    #[default]
    Auto,
    /// An open book or magazine: two pages, split at the spine.
    Two,
    /// One page or sheet.
    One,
    /// An open book held or tilted so one page faces the camera: that page
    /// only (a book shot one page at a time).
    Facing,
    /// The photo as shot: nothing found, flattened or cut out.
    AsShot,
}

impl Split {
    pub const ALL: [Split; 5] = [
        Split::Auto,
        Split::Two,
        Split::One,
        Split::Facing,
        Split::AsShot,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Split::Auto => "Automatic",
            Split::Two => "Two pages",
            Split::One => "One page",
            Split::Facing => "Facing page",
            Split::AsShot => "As shot",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Split::Auto => {
                "One or two pages, found from the paper: clearly wider than tall is an \
                 open book or magazine (two pages, split at the spine), otherwise one page."
            }
            Split::Two => "An open book or magazine: two pages, split at the spine.",
            Split::One => "One page or sheet, however wide.",
            Split::Facing => {
                "An open book shot one page at a time, held or tilted so one page faces \
                 the camera: that page is kept, the other (turned away, seen at a slant) \
                 is left out."
            }
            Split::AsShot => {
                "The photo exactly as shot: nothing is found, flattened, cut out or turned. \
                 Text is still read, and the page look still applies."
            }
        }
    }
}

/// What started a capture — recorded so behaviour can be audited later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trigger {
    OnScreenButton,
    SpaceKey,
    ScanButton,
    Timer,
    /// Said "scan".
    Voice,
    /// Auto page turn: the turned page settled.
    AutoTurn,
    /// A photo taken elsewhere, added from a file.
    Photo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capture {
    pub id: u64,
    /// Raw JPEG, relative to the project folder.
    pub file: String,
    pub taken_at: DateTime<Local>,
    pub trigger: Trigger,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    pub latency_ms: u32,
    pub focus_auto: bool,
    pub focus_position: Option<u16>,
    pub camera: String,
    /// Earlier shots of this page, oldest first (kept on disk).
    #[serde(default)]
    pub replaced: Vec<String>,
    /// The camera calibration this page is made with: its id, or
    /// [`UNCALIBRATED`]. None: not recorded (pages from before calibrations
    /// were kept per page) — the one in use applies.
    #[serde(default)]
    pub calibration: Option<String>,
    /// Per flattened page (reading order): the user's crop, if any.
    #[serde(default)]
    pub crops: Vec<Option<Crop>>,
    /// Per flattened page: the user's turn (degrees counter-clockwise: 0,
    /// 90, 180, 270), in place of the automatic one. None: automatic.
    #[serde(default)]
    pub turns: Vec<Option<u32>>,
    /// The spine put by hand. None: found.
    #[serde(default)]
    pub spine: Option<SpineEdit>,
    /// The page outline corrected by hand. None: as found.
    #[serde(default, deserialize_with = "outline_put")]
    pub outline: Option<OutlineEdit>,
    /// How many pages the shot holds (see [`Split`]).
    #[serde(default)]
    pub split: Split,
}

/// An outline kept before 2026-12-07 (moves of the edges found) reads as
/// no corner put: none at all.
fn outline_put<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<OutlineEdit>, D::Error> {
    Ok(Option::<OutlineEdit>::deserialize(d)?.filter(|o| !o.is_none()))
}

/// The spine of a spread put by hand.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SpineEdit {
    /// Its top and bottom end, in capture pixels as shot: each end is put
    /// on its own, so the spine may lie at a slant to the pages' edges.
    Ends { top: [f32; 2], bottom: [f32; 2] },
    /// Its place across the spread (0 at the left page's outer edge, 1 at
    /// the right page's), square to the spread (as kept before 2026-12-07).
    Share(f32),
}

impl SpineEdit {
    /// Short and stable, for stamps.
    pub fn key(&self) -> String {
        match self {
            SpineEdit::Share(f) => format!("{f:.4}"),
            SpineEdit::Ends { top, bottom } => format!(
                "{:.0},{:.0},{:.0},{:.0}",
                top[0], top[1], bottom[0], bottom[1]
            ),
        }
    }
}

/// The page outline corrected by hand: the corners put, each on its own,
/// in capture pixels as shot (top left, top right, bottom right, bottom
/// left); a corner not put stays where it was found. Between its corners
/// each edge keeps the shape it was found with: it tells the page's lift.
///
/// (Before 2026-12-07 an outline was kept as moves of the edges found;
/// those are no longer read, and such an outline is found again.)
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutlineEdit {
    pub corners: [Option<[f32; 2]>; 4],
}

impl OutlineEdit {
    pub fn is_none(&self) -> bool {
        self.corners.iter().all(Option::is_none)
    }

    /// Short and stable, for stamps.
    pub fn key(&self) -> String {
        self.corners
            .iter()
            .map(|c| match c {
                Some(p) => format!("{:.0}:{:.0}", p[0], p[1]),
                None => "-".into(),
            })
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// A crop of one flattened page: left, top, right, bottom, as fractions
/// (0..1) of the page — so it survives the page being made again.
pub type Crop = [f32; 4];

/// The page the others are measured against: its (cropped) size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    pub capture: u64,
    /// Which flattened page of that capture (reading order).
    pub page: usize,
    /// Width, height, mm.
    pub size_mm: [f32; 2],
}

/// [`Capture::calibration`] for a page made without a calibration.
pub const UNCALIBRATED: &str = "none";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectFile {
    pub format: u32,
    pub title: String,
    pub created: DateTime<Local>,
    pub profile: Profile,
    pub next_id: u64,
    /// Page order.
    pub pages: Vec<Capture>,
    /// The reference page, if one is set.
    #[serde(default)]
    pub reference: Option<Reference>,
    /// How new shots are split (see [`Split`]); each shot keeps its own.
    #[serde(default)]
    pub split: Split,
}

impl ProjectFile {
    /// The shot with this id.
    pub fn capture(&self, id: u64) -> Option<&Capture> {
        self.pages.iter().find(|c| c.id == id)
    }
}

pub struct Project {
    pub dir: PathBuf,
    pub file: ProjectFile,
}

/// Facts about a new shot, supplied by the capture layer.
pub struct NewShot<'a> {
    pub jpeg: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub trigger: Trigger,
    pub latency_ms: u32,
    pub focus_auto: bool,
    pub focus_position: Option<u16>,
    pub camera: String,
    /// The calibration in use when it was taken (see [`Capture::calibration`]).
    pub calibration: Option<String>,
}

/// Default parent folder for projects: ~/Documents/PageLifter (or
/// ~/PageLifter). The folder of the app's former name (PageLift) is moved
/// here the first time.
pub fn default_root() -> PathBuf {
    let dirs = directories::UserDirs::new();
    let base = match dirs.as_ref().and_then(|d| d.document_dir()) {
        Some(docs) => docs.to_path_buf(),
        None => dirs
            .map(|d| d.home_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".")),
    };
    let root = base.join("PageLifter");
    adopt_former(&root, &base.join("PageLift"));
    root
}

/// A project found in the projects folder.
#[derive(Clone, Debug)]
pub struct ProjectEntry {
    pub dir: PathBuf,
    pub title: String,
    pub pages: usize,
    pub changed: std::time::SystemTime,
}

/// The projects in `root`, most recently changed first.
pub fn list_projects(root: &Path) -> Vec<ProjectEntry> {
    let Ok(rd) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut v: Vec<ProjectEntry> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| project_entry(&e.path()))
        .collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.changed));
    v
}

/// The project in the folder `dir`, for a list of projects.
pub fn project_entry(dir: &Path) -> Option<ProjectEntry> {
    let f = dir.join("project.json");
    let changed = f.metadata().ok()?.modified().ok()?;
    let p: ProjectFile = serde_json::from_slice(&std::fs::read(&f).ok()?).ok()?;
    Some(ProjectEntry {
        dir: dir.into(),
        title: p.title,
        pages: p.pages.len(),
        changed,
    })
}

/// The app was called PageLift until 2026-12-05: when `new` does not exist
/// yet and the former-name folder `old` does, move it (a failed move leaves
/// it where it was).
pub fn adopt_former(new: &Path, old: &Path) {
    if !new.exists() && old.is_dir() {
        match std::fs::rename(old, new) {
            Ok(()) => log::info!("moved {} to {}", old.display(), new.display()),
            Err(e) => log::warn!("could not move {} to {}: {e}", old.display(), new.display()),
        }
    }
}

/// Copies the project folder `dir` into the folder `into`, under its own name
/// (numbered when that is taken); `keep` false: moves it. Returns the new
/// folder. The original is only removed once every file of the copy has been
/// found to be there in full.
pub fn relocate(dir: &Path, into: &Path, keep: bool) -> anyhow::Result<PathBuf> {
    let from = dir.canonicalize()?;
    let into = into.canonicalize()?;
    anyhow::ensure!(
        !into.starts_with(&from),
        "that folder is inside the project itself"
    );
    let name = from
        .file_name()
        .context("the project has no folder name")?
        .to_string_lossy()
        .into_owned();
    if !keep && from.parent() == Some(into.as_path()) {
        return Ok(dir.into()); // there already
    }
    let mut to = into.join(&name);
    let mut n = 2;
    while to.exists() {
        to = into.join(format!("{name} ({n})"));
        n += 1;
    }
    if !keep && std::fs::rename(&from, &to).is_ok() {
        return Ok(to); // on the same disk
    }
    if let Err(e) = copy_tree(&from, &to) {
        // Only what this copy made.
        let _ = std::fs::remove_dir_all(&to);
        return Err(e.context(format!("could not copy to {}", to.display())));
    }
    if !keep {
        std::fs::remove_dir_all(&from).with_context(|| {
            format!(
                "the project is now in {}, but the old folder could not be removed",
                to.display()
            )
        })?;
    }
    Ok(to)
}

fn copy_tree(from: &Path, to: &Path) -> anyhow::Result<()> {
    std::fs::create_dir(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let (a, b) = (e.path(), to.join(e.file_name()));
        if e.file_type()?.is_dir() {
            copy_tree(&a, &b)?;
        } else {
            std::fs::copy(&a, &b)?;
            anyhow::ensure!(
                a.metadata()?.len() == b.metadata()?.len(),
                "{} was not copied in full",
                a.display()
            );
        }
    }
    Ok(())
}

impl Project {
    /// Gives the project another title (its folder keeps its name).
    pub fn rename(&mut self, title: &str) -> anyhow::Result<()> {
        let was = std::mem::replace(&mut self.file.title, title.into());
        self.save().inspect_err(|_| self.file.title = was)
    }

    /// Create a new project folder `<root>/<date time> <title>`.
    pub fn create(root: &Path, title: &str, profile: Profile) -> anyhow::Result<Project> {
        let now = Local::now();
        let safe: String = title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || " -_".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let mut dir = root.join(format!("{} {}", now.format("%Y-%m-%d %H%M"), safe.trim()));
        let mut n = 2;
        while dir.exists() {
            dir = root.join(format!(
                "{} {} ({n})",
                now.format("%Y-%m-%d %H%M"),
                safe.trim()
            ));
            n += 1;
        }
        std::fs::create_dir_all(dir.join("captures"))
            .with_context(|| format!("create {}", dir.display()))?;
        let p = Project {
            dir,
            file: ProjectFile {
                format: 1,
                title: title.into(),
                created: now,
                profile,
                next_id: 1,
                pages: vec![],
                reference: None,
                split: Split::Auto,
            },
        };
        p.save()?;
        Ok(p)
    }

    pub fn open(dir: &Path) -> anyhow::Result<Project> {
        let s = std::fs::read_to_string(dir.join("project.json"))
            .with_context(|| format!("{} is not a project", dir.display()))?;
        Ok(Project {
            dir: dir.into(),
            file: serde_json::from_str(&s)?,
        })
    }

    /// Shots saved but missing from the page list — the program stopped
    /// between writing the photo and its sidecar and saving project.json —
    /// are put back at the end, in the order taken. Returns how many.
    pub fn recover(&mut self) -> anyhow::Result<usize> {
        let mut found: Vec<Capture> = std::fs::read_dir(self.dir.join("captures"))?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .filter_map(|p| serde_json::from_slice::<Capture>(&std::fs::read(&p).ok()?).ok())
            .filter(|c| self.index_of(c.id).is_none() && self.dir.join(&c.file).exists())
            .collect();
        if found.is_empty() {
            return Ok(0);
        }
        found.sort_by_key(|c| c.id);
        let n = found.len();
        for c in found {
            self.file.next_id = self.file.next_id.max(c.id + 1);
            self.file.pages.push(c);
        }
        self.save()?;
        Ok(n)
    }

    /// Write project.json atomically (temp file, flushed to disk, then
    /// renamed), so a crash or power cut leaves the old or the new list.
    pub fn save(&self) -> anyhow::Result<()> {
        use std::io::Write;
        let tmp = self.dir.join("project.json.tmp");
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(&self.file)?)?;
        f.sync_all()?;
        std::fs::rename(&tmp, self.dir.join("project.json"))?;
        Ok(())
    }

    fn write_shot(
        &self,
        id: u64,
        shot: &NewShot,
        replaced: Vec<String>,
    ) -> anyhow::Result<Capture> {
        let file = format!("captures/{id:04}.jpg");
        std::fs::write(self.dir.join(&file), shot.jpeg)?;
        let c = Capture {
            id,
            file,
            taken_at: Local::now(),
            trigger: shot.trigger,
            width: shot.width,
            height: shot.height,
            bytes: shot.jpeg.len(),
            latency_ms: shot.latency_ms,
            focus_auto: shot.focus_auto,
            focus_position: shot.focus_position,
            camera: shot.camera.clone(),
            replaced,
            calibration: shot.calibration.clone(),
            crops: vec![],
            turns: vec![],
            spine: None,
            outline: None,
            split: self.file.split,
        };
        std::fs::write(
            self.dir.join(format!("captures/{id:04}.json")),
            serde_json::to_vec_pretty(&c)?,
        )?;
        Ok(c)
    }

    /// Add a page at the end (or after `after` — an explicit insert).
    pub fn add(&mut self, shot: &NewShot, after: Option<u64>) -> anyhow::Result<Capture> {
        let id = self.file.next_id;
        self.file.next_id += 1;
        let c = self.write_shot(id, shot, vec![])?;
        let pos = after
            .and_then(|a| self.file.pages.iter().position(|p| p.id == a))
            .map(|i| i + 1)
            .unwrap_or(self.file.pages.len());
        self.file.pages.insert(pos, c.clone());
        self.save()?;
        Ok(c)
    }

    /// Reshoot page `id`: the old raw file is kept as `NNNN.rK.jpg`.
    pub fn replace(&mut self, id: u64, shot: &NewShot) -> anyhow::Result<Capture> {
        let idx = self
            .file
            .pages
            .iter()
            .position(|p| p.id == id)
            .context("page not found")?;
        let old = &self.file.pages[idx];
        let k = old.replaced.len() + 1;
        let kept = format!("captures/{id:04}.r{k}.jpg");
        std::fs::rename(self.dir.join(&old.file), self.dir.join(&kept))?;
        let _ = std::fs::remove_dir_all(self.dir.join(Self::derived(old))); // stale
        let mut replaced = old.replaced.clone();
        replaced.push(kept);
        let crops = old.crops.clone();
        let split = old.split;
        let mut c = self.write_shot(id, shot, replaced)?;
        if c.split != split {
            // A reshot page holds what the old one did.
            c.split = split;
            self.write_sidecar(&c)?;
        }
        if !crops.is_empty() {
            // The reshot page lies about where the old one did: keep its crop.
            c.crops = crops;
            self.write_sidecar(&c)?;
        }
        self.file.pages[idx] = c.clone();
        self.save()?;
        Ok(c)
    }

    /// Take pages out of the book. Nothing is deleted: the raw files, their
    /// sidecars and earlier shots move to `captures/removed/`. Returns what
    /// [`Project::restore`] needs to put them back (position + capture).
    pub fn remove(&mut self, ids: &[u64]) -> anyhow::Result<Vec<(usize, Capture)>> {
        let bin = self.dir.join("captures/removed");
        std::fs::create_dir_all(&bin)?;
        let mut out = Vec::new();
        for (i, c) in self.file.pages.iter().enumerate() {
            if ids.contains(&c.id) {
                out.push((i, c.clone()));
            }
        }
        for (_, c) in &out {
            for f in Self::files_of(c) {
                let from = self.dir.join(&f);
                if from.exists() {
                    std::fs::rename(&from, bin.join(Path::new(&f).file_name().unwrap()))?;
                }
            }
        }
        self.file.pages.retain(|c| !ids.contains(&c.id));
        self.save()?;
        Ok(out)
    }

    /// Moves pages `ids` (kept in their order, as one block) so the first
    /// of them ends up at position `to` (0-based, clamped). Saved at once.
    /// False when nothing moved.
    pub fn move_to(&mut self, ids: &[u64], to: usize) -> anyhow::Result<bool> {
        let before: Vec<u64> = self.file.pages.iter().map(|c| c.id).collect();
        let (moving, mut rest): (Vec<Capture>, Vec<Capture>) =
            self.file.pages.drain(..).partition(|c| ids.contains(&c.id));
        let at = to.min(rest.len());
        rest.splice(at..at, moving);
        self.file.pages = rest;
        let changed = self.file.pages.iter().map(|c| c.id).ne(before);
        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    /// Undo [`Project::remove`].
    pub fn restore(&mut self, removed: &[(usize, Capture)]) -> anyhow::Result<()> {
        let bin = self.dir.join("captures/removed");
        for (pos, c) in removed {
            // ascending positions: each insert lands where it was
            for f in Self::files_of(c) {
                let from = bin.join(Path::new(&f).file_name().unwrap());
                if from.exists() {
                    std::fs::rename(&from, self.dir.join(&f))?;
                }
            }
            let pos = (*pos).min(self.file.pages.len());
            self.file.pages.insert(pos, c.clone());
        }
        self.save()
    }

    /// Folder for everything derived from this page's current shot
    /// (flattened pages, text). Deleted when the page is reshot; moved with
    /// the page on remove/undo; can always be rebuilt from the raw capture.
    pub fn derived_dir(&self, c: &Capture) -> PathBuf {
        self.dir.join(Self::derived(c))
    }

    fn derived(c: &Capture) -> String {
        c.file.replace(".jpg", ".pages")
    }

    fn files_of(c: &Capture) -> Vec<String> {
        let mut v = vec![
            c.file.clone(),
            c.file.replace(".jpg", ".json"),
            Self::derived(c),
        ];
        v.extend(c.replaced.iter().cloned());
        v
    }

    /// Makes pages `ids` with calibration `cal` (an id or [`UNCALIBRATED`]).
    pub fn set_calibration(&mut self, ids: &[u64], cal: &str) -> anyhow::Result<()> {
        for c in self.file.pages.iter_mut().filter(|c| ids.contains(&c.id)) {
            c.calibration = Some(cal.to_string());
        }
        for c in self.file.pages.iter().filter(|c| ids.contains(&c.id)) {
            self.write_sidecar(c)?;
        }
        self.save()
    }

    /// Sets (or with None removes) the crop of flattened page `page` of
    /// capture `id`.
    pub fn set_crop(&mut self, id: u64, page: usize, crop: Option<Crop>) -> anyhow::Result<()> {
        let c = self
            .file
            .pages
            .iter_mut()
            .find(|c| c.id == id)
            .context("page not found")?;
        if c.crops.len() <= page {
            c.crops.resize(page + 1, None);
        }
        c.crops[page] = crop;
        while c.crops.last() == Some(&None) {
            c.crops.pop();
        }
        let c = c.clone();
        self.write_sidecar(&c)?;
        self.save()
    }

    /// Turns one flattened page by hand (None: back to automatic). Its
    /// crop goes, as it was drawn on the page the other way round.
    pub fn set_turn(&mut self, id: u64, page: usize, turn: Option<u32>) -> anyhow::Result<()> {
        let c = self
            .file
            .pages
            .iter_mut()
            .find(|c| c.id == id)
            .context("page not found")?;
        if c.turns.len() <= page {
            c.turns.resize(page + 1, None);
        }
        c.turns[page] = turn.map(|d| d % 360);
        while c.turns.last() == Some(&None) {
            c.turns.pop();
        }
        if let Some(k) = c.crops.get_mut(page) {
            *k = None;
        }
        while c.crops.last() == Some(&None) {
            c.crops.pop();
        }
        let c = c.clone();
        self.write_sidecar(&c)?;
        self.save()
    }

    /// Puts the spine of a spread by hand (None: found again). The crops
    /// of its pages go, as the pages change.
    pub fn set_spine(&mut self, id: u64, spine: Option<SpineEdit>) -> anyhow::Result<()> {
        let c = self
            .file
            .pages
            .iter_mut()
            .find(|c| c.id == id)
            .context("page not found")?;
        c.spine = spine;
        c.crops.clear();
        let c = c.clone();
        self.write_sidecar(&c)?;
        self.save()
    }

    /// Corrects the page outline by hand (None: as found). The crops of
    /// its pages go, as the pages change.
    pub fn set_outline(&mut self, id: u64, outline: Option<OutlineEdit>) -> anyhow::Result<()> {
        let c = self
            .file
            .pages
            .iter_mut()
            .find(|c| c.id == id)
            .context("page not found")?;
        c.outline = outline.filter(|o| !o.is_none());
        c.crops.clear();
        let c = c.clone();
        self.write_sidecar(&c)?;
        self.save()
    }

    /// Sets how the shots `ids` are split. A shot whose split changes
    /// loses its crops and hand turns (they were per page) and its spine
    /// put by hand when it is no longer two pages. `new_shots`: also how
    /// shots taken from now on are split. Returns the shots changed.
    pub fn set_split(
        &mut self,
        ids: &[u64],
        split: Split,
        new_shots: bool,
    ) -> anyhow::Result<Vec<Capture>> {
        let mut changed = Vec::new();
        for c in self.file.pages.iter_mut() {
            if !ids.contains(&c.id) || c.split == split {
                continue;
            }
            c.split = split;
            c.crops.clear();
            c.turns.clear();
            if !matches!(split, Split::Two | Split::Auto) {
                c.spine = None;
            }
            changed.push(c.clone());
        }
        for c in &changed {
            self.write_sidecar(c)?;
        }
        if new_shots {
            self.file.split = split;
        }
        self.save()?;
        Ok(changed)
    }

    pub fn set_reference(&mut self, r: Option<Reference>) -> anyhow::Result<()> {
        self.file.reference = r;
        self.save()
    }

    fn write_sidecar(&self, c: &Capture) -> anyhow::Result<()> {
        std::fs::write(
            self.dir.join(format!("captures/{:04}.json", c.id)),
            serde_json::to_vec_pretty(c)?,
        )?;
        Ok(())
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.file.pages.iter().position(|p| p.id == id)
    }

    pub fn reshoot_count(&self) -> usize {
        self.file.pages.iter().map(|p| p.replaced.len()).sum()
    }
}

#[cfg(test)]
mod move_tests {
    use super::*;

    fn ids(p: &Project) -> Vec<u64> {
        p.file.pages.iter().map(|c| c.id).collect()
    }

    #[test]
    fn pages_move_as_a_block_and_are_saved() {
        let root = tempfile::tempdir().unwrap();
        let mut p = Project::create(root.path(), "Bok", Profile::SinglePages).unwrap();
        for _ in 0..5 {
            let shot = NewShot {
                jpeg: b"x",
                trigger: Trigger::SpaceKey,
                width: 10,
                height: 10,
                latency_ms: 1,
                focus_auto: true,
                focus_position: None,
                camera: "test".into(),
                calibration: None,
            };
            p.add(&shot, None).unwrap();
        }
        let all = ids(&p);
        // Pages 4 and 5 (shot late) belong after page 1.
        assert!(p.move_to(&[all[3], all[4]], 1).unwrap());
        assert_eq!(ids(&p), vec![all[0], all[3], all[4], all[1], all[2]]);
        assert_eq!(ids(&Project::open(&p.dir).unwrap()), ids(&p), "saved");
        // Past the end: to the end. Same place: nothing moves.
        assert!(p.move_to(&[all[0]], 99).unwrap());
        assert_eq!(*ids(&p).last().unwrap(), all[0]);
        assert!(!p.move_to(&[all[0]], 4).unwrap());
    }

    /// Each shot keeps its own split; new shots take the project's; a
    /// changed split drops the per-page crops and turns; a reshot page
    /// keeps its split; old project files read as Automatic.
    #[test]
    fn each_shot_keeps_its_own_split() {
        let root = tempfile::tempdir().unwrap();
        let mut p = Project::create(root.path(), "Bok", Profile::BookSpread).unwrap();
        let shot = NewShot {
            jpeg: b"x",
            trigger: Trigger::SpaceKey,
            width: 10,
            height: 10,
            latency_ms: 1,
            focus_auto: true,
            focus_position: None,
            camera: "test".into(),
            calibration: None,
        };
        let a = p.add(&shot, None).unwrap().id;
        let b = p.add(&shot, None).unwrap().id;
        assert_eq!(p.file.pages[0].split, Split::Auto);
        p.file.pages[0].turns = vec![Some(90)];
        p.file.pages[0].spine = Some(SpineEdit::Share(0.4));
        let changed = p.set_split(&[a, b], Split::One, false).unwrap();
        assert_eq!(changed.len(), 2);
        assert!(p.file.pages[0].turns.is_empty());
        assert_eq!(p.file.pages[0].spine, None);
        // The same again changes nothing.
        assert!(p.set_split(&[a], Split::One, false).unwrap().is_empty());
        assert_eq!(p.add(&shot, None).unwrap().split, Split::Auto);
        p.set_split(&[b], Split::Two, true).unwrap();
        let c = p.add(&shot, None).unwrap();
        assert_eq!(c.split, Split::Two);
        p.set_split(&[c.id], Split::AsShot, false).unwrap();
        assert_eq!(p.replace(c.id, &shot).unwrap().split, Split::AsShot);
        let back = Project::open(&p.dir).unwrap();
        let splits: Vec<Split> = back.file.pages.iter().map(|c| c.split).collect();
        assert_eq!(
            splits,
            vec![Split::One, Split::Two, Split::Auto, Split::AsShot]
        );
        assert_eq!(back.file.split, Split::Two);
        // A project file from before splits: every shot Automatic.
        let mut v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(p.dir.join("project.json")).unwrap()).unwrap();
        v.as_object_mut().unwrap().remove("split");
        for c in v["pages"].as_array_mut().unwrap() {
            c.as_object_mut().unwrap().remove("split");
        }
        let old: ProjectFile = serde_json::from_value(v).unwrap();
        assert_eq!(old.split, Split::Auto);
        assert!(old.pages.iter().all(|c| c.split == Split::Auto));
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;

    /// A shot written to disk but not yet in project.json (a crash in
    /// between) comes back; removed pages do not.
    #[test]
    fn a_shot_missing_from_the_list_is_recovered() {
        let t = tempfile::tempdir().unwrap();
        let mut p = Project::create(t.path(), "Book", Profile::BookSpread).unwrap();
        let shot = |b: &'static [u8]| NewShot {
            jpeg: b,
            trigger: Trigger::SpaceKey,
            width: 10,
            height: 10,
            latency_ms: 1,
            focus_auto: true,
            focus_position: None,
            camera: "test".into(),
            calibration: None,
        };
        let a = p.add(&shot(b"a"), None).unwrap().id;
        let _b = p.add(&shot(b"b"), None).unwrap().id;
        let c = p.add(&shot(b"c"), None).unwrap().id;
        p.remove(&[a]).unwrap();
        // The crash: project.json as it was before the last shot.
        p.file.pages.retain(|x| x.id != c);
        p.save().unwrap();
        let mut q = Project::open(&p.dir).unwrap();
        assert_eq!(q.recover().unwrap(), 1);
        let ids: Vec<u64> = q.file.pages.iter().map(|x| x.id).collect();
        assert_eq!(ids, [2, 3]);
        assert_eq!(Project::open(&p.dir).unwrap().recover().unwrap(), 0);
        let l = list_projects(t.path());
        assert_eq!((l.len(), l[0].pages, l[0].title.as_str()), (1, 2, "Book"));
    }
}

#[cfg(test)]
mod former_name_tests {
    use super::*;

    #[test]
    fn the_former_folder_is_moved_once() {
        let t = tempfile::tempdir().unwrap();
        let (old, new) = (t.path().join("PageLift"), t.path().join("PageLifter"));
        std::fs::create_dir_all(old.join("a project")).unwrap();
        adopt_former(&new, &old);
        assert!(new.join("a project").is_dir() && !old.exists());
        // Both there: nothing is touched.
        std::fs::create_dir_all(&old).unwrap();
        adopt_former(&new, &old);
        assert!(old.exists() && new.join("a project").is_dir());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(b: &[u8]) -> NewShot<'_> {
        NewShot {
            jpeg: b,
            width: 2,
            height: 1,
            trigger: Trigger::SpaceKey,
            latency_ms: 800,
            focus_auto: true,
            focus_position: Some(224),
            camera: "test".into(),
            calibration: None,
        }
    }

    #[test]
    fn a_project_is_copied_moved_and_renamed() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let mut p = Project::create(root.path(), "Trees", Profile::BookSpread).unwrap();
        p.add(&shot(b"photo"), None).unwrap();
        p.rename("Nordic trees").unwrap();
        // A copy: both are whole.
        let copy = relocate(&p.dir, other.path(), true).unwrap();
        let c = Project::open(&copy).unwrap();
        assert_eq!(c.file.title, "Nordic trees");
        assert_eq!(
            std::fs::read(copy.join(&c.file.pages[0].file)).unwrap(),
            b"photo"
        );
        assert!(p.dir.join("project.json").exists());
        // Moved to where its name is taken: numbered, nothing overwritten.
        let moved = relocate(&p.dir, other.path(), false).unwrap();
        assert_ne!(moved, copy);
        assert!(!p.dir.exists());
        assert_eq!(Project::open(&moved).unwrap().file.pages.len(), 1);
        assert_eq!(list_projects(other.path()).len(), 2);
        // Not into itself.
        assert!(relocate(&moved, &moved.join("captures"), true).is_err());
        assert!(moved.join("project.json").exists());
    }

    #[test]
    fn crops_are_kept_and_survive_a_reshoot() {
        let root = tempfile::tempdir().unwrap();
        let mut p = Project::create(root.path(), "Crop", Profile::BookSpread).unwrap();
        let a = p.add(&shot(b"a"), None).unwrap();
        p.set_crop(a.id, 1, Some([0.1, 0.05, 0.9, 0.95])).unwrap();
        assert_eq!(
            p.file.pages[0].crops,
            vec![None, Some([0.1, 0.05, 0.9, 0.95])]
        );
        p.replace(a.id, &shot(b"a2")).unwrap();
        let r = Reference {
            capture: a.id,
            page: 1,
            size_mm: [148.0, 210.0],
        };
        p.set_reference(Some(r)).unwrap();
        let q = Project::open(&p.dir).unwrap();
        assert_eq!(q.file.pages[0].crops[1], Some([0.1, 0.05, 0.9, 0.95]));
        assert_eq!(q.file.reference, Some(r));
        p.set_crop(a.id, 1, None).unwrap();
        assert!(p.file.pages[0].crops.is_empty());
    }

    #[test]
    fn page_calibration_is_kept() {
        let root = tempfile::tempdir().unwrap();
        let mut p = Project::create(root.path(), "Cal", Profile::BookSpread).unwrap();
        let a = p.add(&shot(b"a"), None).unwrap();
        let b = p.add(&shot(b"b"), None).unwrap();
        assert_eq!(a.calibration, None);
        p.set_calibration(&[b.id], "2026-12-04T22:51:52+01:00")
            .unwrap();
        let q = Project::open(&p.dir).unwrap();
        assert_eq!(q.file.pages[0].calibration, None);
        assert_eq!(
            q.file.pages[1].calibration.as_deref(),
            Some("2026-12-04T22:51:52+01:00")
        );
    }

    #[test]
    fn add_insert_replace_reopen() {
        let root = tempfile::tempdir().unwrap();
        let mut p = Project::create(root.path(), "Test: book/1", Profile::BookSpread).unwrap();
        let a = p.add(&shot(b"a"), None).unwrap();
        let b = p.add(&shot(b"b"), None).unwrap();
        let c = p.add(&shot(b"c"), Some(a.id)).unwrap(); // insert between a and b
        assert_eq!(
            p.file.pages.iter().map(|x| x.id).collect::<Vec<_>>(),
            vec![a.id, c.id, b.id]
        );
        p.replace(c.id, &shot(b"c2")).unwrap();
        assert_eq!(
            std::fs::read(p.dir.join("captures/0003.jpg")).unwrap(),
            b"c2"
        );
        assert_eq!(
            std::fs::read(p.dir.join("captures/0003.r1.jpg")).unwrap(),
            b"c"
        );
        let q = Project::open(&p.dir).unwrap();
        assert_eq!(q.file.pages.len(), 3);
        assert_eq!(q.reshoot_count(), 1);
        assert!(
            p.dir
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .ends_with("Test_ book_1")
        );

        // remove a and b, then undo
        let removed = p.remove(&[a.id, b.id]).unwrap();
        assert_eq!(
            p.file.pages.iter().map(|x| x.id).collect::<Vec<_>>(),
            vec![c.id]
        );
        assert!(!p.dir.join("captures/0001.jpg").exists());
        assert!(p.dir.join("captures/removed/0001.jpg").exists());
        assert_eq!(Project::open(&p.dir).unwrap().file.pages.len(), 1);
        p.restore(&removed).unwrap();
        assert_eq!(
            p.file.pages.iter().map(|x| x.id).collect::<Vec<_>>(),
            vec![a.id, c.id, b.id]
        );
        assert_eq!(
            std::fs::read(p.dir.join("captures/0001.jpg")).unwrap(),
            b"a"
        );
    }
}

#[cfg(test)]
mod hand_edits {
    use super::*;

    /// A shot kept before 2026-12-07 still opens: its spine put by hand
    /// (a share) is kept, its outline (moves of the edges) is dropped.
    #[test]
    fn hand_edits_kept_before_still_open() {
        let old = r#"{"id": 26, "file": "captures/0026.jpg", "taken_at": "2026-12-07T17:05:16+01:00",
            "trigger": "SpaceKey", "width": 6528, "height": 4896, "bytes": 1,
            "latency_ms": 815, "focus_auto": true, "focus_position": 212,
            "camera": "Document camera (UVC still)", "replaced": [],
            "spine": 0.5371032,
            "outline": {"left": 499.1, "right": 0.0, "top": [0.0, 0.0], "bottom": [773.3, 0.0]}}"#;
        let c: Capture = serde_json::from_str(old).unwrap();
        assert_eq!(c.spine, Some(SpineEdit::Share(0.5371032)));
        assert_eq!(c.outline, None);
        // And the new forms come back as written.
        let mut e = OutlineEdit::default();
        e.corners[3] = Some([10.0, 20.0]);
        let c = Capture {
            spine: Some(SpineEdit::Ends {
                top: [1.0, 2.0],
                bottom: [3.0, 4.0],
            }),
            outline: Some(e),
            ..c
        };
        let back: Capture = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.spine, c.spine);
        assert_eq!(back.outline, Some(e));
    }
}
