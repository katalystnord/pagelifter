//! Where projects are kept: the **Save** menu in the top bar. A project is
//! saved after every change, so there is nothing to press; but that has to
//! be on screen, with the place, and the place has to be the user's choice
//! (2026-12-29).

use super::*;

/// A project being moved or copied: its new folder, and whether the
/// original is kept.
pub(crate) type Moving = Receiver<Result<(PathBuf, bool), String>>;

/// Where projects are kept, and the ones kept elsewhere.
#[derive(Default)]
pub(crate) struct Places {
    /// The folder chosen for new projects (None: the usual one).
    pub(crate) folder: Option<PathBuf>,
    /// Projects outside that folder, for Open….
    pub(crate) elsewhere: Vec<PathBuf>,
    /// The title being typed in the Save menu.
    pub(crate) title: String,
    pub(crate) moving: Option<Moving>,
}

impl PageLifterApp {
    /// The folder new projects go in.
    pub fn projects_folder(&self) -> PathBuf {
        self.places
            .folder
            .clone()
            .unwrap_or_else(|| self.config.projects_root.clone())
    }

    /// Every project known, newest first.
    pub(crate) fn known_projects(&self) -> Vec<pagelifter_core::ProjectEntry> {
        let mut v = pagelifter_core::list_projects(&self.config.projects_root);
        if let Some(f) = &self.places.folder {
            v.extend(pagelifter_core::list_projects(f));
        }
        v.extend(
            self.places
                .elsewhere
                .iter()
                .filter_map(|d| pagelifter_core::project_entry(d)),
        );
        v.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.dir.cmp(&b.dir)));
        let mut seen = std::collections::HashSet::new();
        v.retain(|e| seen.insert(e.dir.clone()));
        v
    }

    /// Remembers a project kept outside the projects folders, so that Open…
    /// lists it.
    pub(crate) fn remember_place(&mut self, dir: &std::path::Path) {
        let listed = |root: &std::path::Path| dir.parent() == Some(root);
        if listed(&self.config.projects_root)
            || self.places.folder.as_deref().is_some_and(listed)
            || self.places.elsewhere.iter().any(|d| d == dir)
        {
            return;
        }
        self.places.elsewhere.push(dir.into());
    }

    /// Why the project cannot be moved or copied just now.
    fn cannot_move(&self) -> Option<&'static str> {
        let (_, making, waiting, _) = self.made_counts();
        if making + waiting > 0 {
            Some("Wait until its pages are made")
        } else if self.export.is_some() {
            Some("Wait until the export is done")
        } else if self.pending.is_some() || self.import_rx.is_some() {
            Some("Wait until the new shots are in")
        } else {
            None
        }
    }

    /// Whether the project is being moved or copied (nothing may be written
    /// to it meanwhile).
    pub fn moving_project(&self) -> bool {
        self.places.moving.is_some()
    }

    /// The Save menu.
    pub(crate) fn save_menu(&mut self, ui: &mut egui::Ui) {
        let mut pick_new = false;
        let mut place = None;
        let mut rename = false;
        let open = self
            .project
            .as_ref()
            .map(|p| (p.file.title.clone(), p.dir.clone()));
        let blocked = self.cannot_move();
        let new_in = self.projects_folder();
        let r = ui.menu_button("Save", |ui| {
            ui.set_min_width(380.0);
            if let Some((_, dir)) = &open {
                ui.label(
                    RichText::new("Everything is saved, after every shot and change.").strong(),
                );
                ui.label("This project is in the folder");
                ui.label(RichText::new(dir.display().to_string()).monospace());
                if ui.button("Show in folder").clicked() {
                    open_path(dir.clone());
                    ui.close();
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let l = ui.label("Title");
                    let t = ui
                        .add(
                            egui::TextEdit::singleline(&mut self.places.title).desired_width(220.0),
                        )
                        .labelled_by(l.id);
                    let enter = t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let can = !self.places.title.trim().is_empty();
                    rename = ui
                        .add_enabled(can, egui::Button::new("Rename"))
                        .on_hover_text("The title also names the PDF. The folder keeps its name.")
                        .clicked()
                        || (enter && can);
                });
                ui.separator();
                for (label, keep, hint) in [
                    (
                        "Move to another folder…",
                        false,
                        "The whole project moves there, and you go on working on it there",
                    ),
                    (
                        "Save a copy in another folder…",
                        true,
                        "A second, complete project; you go on working on this one",
                    ),
                ] {
                    if ui
                        .add_enabled(blocked.is_none(), egui::Button::new(label))
                        .on_hover_text(hint)
                        .on_disabled_hover_text(blocked.unwrap_or_default())
                        .clicked()
                    {
                        place = Some(keep);
                        ui.close();
                    }
                }
                ui.separator();
            } else {
                ui.label(
                    RichText::new(
                        "The project is made with its first shot, and saved from then on.",
                    )
                    .strong(),
                );
            }
            ui.label("New projects go in");
            ui.label(RichText::new(new_in.display().to_string()).monospace());
            if ui
                .button("Choose the folder for new projects…")
                .on_hover_text("Projects you have already stay where they are, and stay in Open…")
                .clicked()
            {
                pick_new = true;
                ui.close();
            }
        });
        let r = r.response.on_hover_text(
            "Everything is saved by itself. Where, and how to move, copy or rename it",
        );
        if r.clicked()
            && let Some((title, _)) = &open
        {
            self.places.title = title.clone();
        }
        if rename {
            let title = self.places.title.trim().to_string();
            self.rename_project(&title);
        }
        if let Some(keep) = place
            && let Some(into) = rfd::FileDialog::new()
                .set_title(if keep {
                    "Save a copy of the project in"
                } else {
                    "Move the project to"
                })
                .pick_folder()
        {
            self.place_project(into, keep);
        }
        if pick_new
            && let Some(f) = rfd::FileDialog::new()
                .set_title("The folder for new projects")
                .pick_folder()
        {
            self.set_projects_folder(f);
        }
    }

    pub fn rename_project(&mut self, title: &str) {
        let Some(p) = self.project.as_mut() else {
            return;
        };
        match p.rename(title) {
            Ok(()) => self.title = title.into(),
            Err(e) => self.error = Some(format!("Could not rename the project: {e:#}")),
        }
    }

    pub fn set_projects_folder(&mut self, folder: PathBuf) {
        // Those in the folder chosen before stay in Open….
        let before = self.places.folder.take();
        self.places.folder = (folder != self.config.projects_root).then_some(folder);
        for e in before
            .iter()
            .flat_map(|f| pagelifter_core::list_projects(f))
        {
            self.remember_place(&e.dir);
        }
    }

    /// Moves the project into the folder `into`, or copies it there (`keep`).
    pub fn place_project(&mut self, into: PathBuf, keep: bool) {
        let Some(dir) = self.project.as_ref().map(|p| p.dir.clone()) else {
            return;
        };
        if let Some(why) = self.cannot_move() {
            self.error = Some(format!("Not moved or copied. {why}."));
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.places.moving = Some(rx);
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("move-project".into())
            .spawn(move || {
                let r = pagelifter_core::relocate(&dir, &into, keep)
                    .map(|to| (to, keep))
                    .map_err(|e| format!("{e:#}"));
                let _ = tx.send(r);
                ctx.request_repaint();
            })
            .expect("spawn move-project");
    }

    /// Takes over a finished move or copy; while one runs, nothing else can
    /// be clicked.
    pub(crate) fn poll_moving(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.places.moving else {
            return;
        };
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(crossbeam_channel::TryRecvError::Empty) => {
                egui::Modal::new(egui::Id::unique("moving-project")).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Copying the project to its new folder…");
                    });
                });
                return;
            }
            Err(_) => Err("it stopped unexpectedly".into()),
        };
        self.places.moving = None;
        match r {
            Ok((to, keep)) => {
                self.remember_place(&to);
                self.notice = Some(format!(
                    "{} {}",
                    if keep {
                        "A copy of the project is saved in"
                    } else {
                        "The project is now in"
                    },
                    to.display()
                ));
                if !keep && let Some(p) = self.project.as_mut() {
                    self.places.elsewhere.retain(|d| *d != p.dir);
                    p.dir = to;
                }
            }
            Err(e) => self.error = Some(format!("Could not move or copy the project: {e}")),
        }
    }
}
