//! The window of the shared library: a folder, on this computer or on a network, that holds
//! families, projects to take types, families and materials from, and sets of elements. What is
//! chosen comes into the open project; a selection can be kept in the folder for others.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::{Error, ObjectId, Result};
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::error::codes;
use archbuilder_commands::family_project::FAMILY_LOAD;
use archbuilder_commands::modify::CLIPBOARD_PASTE;
use archbuilder_io::standards::{TRANSFER_STANDARDS, contents};
use archbuilder_model::{spatial, types, units};
use serde_json::{Value as Json, json};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-library-title",
};
const FOLDER: Message = Message {
    message_id: "ab-library-folder",
};
#[cfg(windows)]
const CHOOSE: Message = Message {
    message_id: "ab-library-choose",
};
const REFRESH: Message = Message {
    message_id: "ab-library-refresh",
};
const NO_FOLDER: Message = Message {
    message_id: "ab-library-no-folder",
};
const NOTHING: Message = Message {
    message_id: "ab-library-nothing",
};
const READING: Message = Message {
    message_id: "ab-library-reading",
};
const SEARCH: Message = Message {
    message_id: "ab-library-search",
};
const LOAD: Message = Message {
    message_id: "ab-library-load",
};
const PLACE: Message = Message {
    message_id: "ab-library-place",
};
const BRING: Message = Message {
    message_id: "ab-library-bring",
};
const ALL: Message = Message {
    message_id: "ab-library-all",
};
const RENAME: Message = Message {
    message_id: "ab-library-rename",
};
const NAME: Message = Message {
    message_id: "ab-library-name",
};
const KEEP: Message = Message {
    message_id: "ab-library-keep",
};
const KEEP_HINT: Message = Message {
    message_id: "ab-library-keep-hint",
};
const FAMILIES: Message = Message {
    message_id: "ab-library-families",
};
const MATERIALS: Message = Message {
    message_id: "ab-library-materials",
};
const TYPES: Message = Message {
    message_id: "ab-library-types",
};

/// The most files listed.
const MAX_FILES: usize = 2000;
/// How deep folders inside the folder are looked through.
const DEPTH: usize = 4;
/// The largest set of elements read, in bytes.
const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// The extension of a set of elements.
const SET: &str = "archbset";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Family,
    Project,
    Set,
}

#[derive(Debug, Clone)]
struct Entry {
    path: PathBuf,
    /// The path inside the folder without the extension.
    name: String,
    kind: Kind,
}

/// A thing of a project: its kind as the transfer names it, and its name.
struct Thing {
    kind: String,
    name: String,
    chosen: bool,
}

/// What a worker reads meanwhile.
enum Job {
    Files(Receiver<Vec<Entry>>),
    Things(Receiver<Result<Vec<(String, String)>>>),
    #[cfg(windows)]
    Folder(Receiver<Option<PathBuf>>),
}

#[derive(Default)]
struct Window {
    open: bool,
    folder: String,
    files: Option<Vec<Entry>>,
    search: String,
    chosen: Option<PathBuf>,
    things: Vec<Thing>,
    rename: bool,
    name: String,
    job: Option<Job>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Where the folder is kept: it is the choice of a person on a computer, not of a project.
fn kept() -> PathBuf {
    crate::data_dir().join("library.txt")
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        if w.open && w.folder.is_empty() {
            w.folder = std::fs::read_to_string(kept())
                .map(|t| t.trim().to_owned())
                .unwrap_or_default();
        }
        w.files = None;
    });
}

/// The files of the library in `folder`, by name.
fn listed(folder: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut open = vec![(folder.to_path_buf(), 0)];
    while let Some((at, depth)) = open.pop() {
        for entry in std::fs::read_dir(&at).into_iter().flatten().flatten() {
            let path = entry.path();
            // A link could lead around in a circle.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && depth < DEPTH {
                open.push((path, depth + 1));
                continue;
            }
            let extension = path.extension().and_then(|e| e.to_str());
            let kind = match extension.map(str::to_lowercase).as_deref() {
                Some("archbfam") => Kind::Family,
                Some("archb") => Kind::Project,
                Some(SET) => Kind::Set,
                _ => continue,
            };
            let name = path.strip_prefix(folder).unwrap_or(&path);
            out.push(Entry {
                name: name.with_extension("").display().to_string(),
                path,
                kind,
            });
            if out.len() >= MAX_FILES {
                open.clear();
                break;
            }
        }
    }
    out.sort_by_key(|e| e.name.to_lowercase());
    out
}

/// Runs `work` beside the interface.
pub(crate) fn aside<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (send, receive) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        // The window may have been closed meanwhile.
        let _ = send.send(work());
        ctx.request_repaint();
    });
    receive
}

fn io(e: std::io::Error) -> Error {
    Error::new(arc_command::error::codes::PATH_IO).with_source(e)
}

/// Keeps the elements `selected` as `name` in `folder`.
fn save(folder: &Path, name: &str, snapshot: &Snapshot, selected: &[ObjectId]) -> Result<()> {
    let elements: Vec<ObjectId> = selected
        .iter()
        .copied()
        .filter(|id| spatial::type_of(snapshot, *id).is_some_and(|k| types::is_element(&k)))
        .collect();
    let base = crate::selection::base_point(snapshot, &elements)
        .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))?;
    let content = archbuilder_commands::clip::capture(snapshot, &elements)?;
    let text = json!({"format": "archbuilder-set", "version": 1, "base": base, "content": content});
    let plain: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    let file = (1_u32..)
        .map(|n| match n {
            1 => folder.join(format!("{plain}.{SET}")),
            n => folder.join(format!("{plain} {n}.{SET}")),
        })
        .find(|f| !f.exists())
        .unwrap_or_else(|| folder.join(format!("set.{SET}")));
    let part = file.with_extension("part");
    archbuilder_commands::export_file::write_path(&part, text.to_string().as_bytes())?;
    archbuilder_commands::export_file::move_to(&part, &file)
}

/// Puts the set of elements in `file` on the clipboard.
fn take(file: &Path) -> Result<()> {
    let invalid = || Error::new(arc_command::error::codes::PARAMS_INVALID);
    if std::fs::metadata(file).map_err(io)?.len() > MAX_BYTES {
        return Err(invalid());
    }
    let text = std::fs::read_to_string(file).map_err(io)?;
    let mut set: Json = serde_json::from_str(&text).map_err(|e| invalid().with_source(e))?;
    let base = set
        .get("base")
        .and_then(|b| serde_json::from_value(b.clone()).ok())
        .ok_or_else(invalid)?;
    let content = set.get_mut("content").map(Json::take).ok_or_else(invalid)?;
    crate::clipboard::set(content, base);
    Ok(())
}

impl Window {
    /// Takes what a worker has read.
    fn follow(&mut self, done: &mut Vec<Action>) {
        let Some(job) = self.job.take() else {
            return;
        };
        let waits = |e: TryRecvError| e == TryRecvError::Empty;
        match job {
            Job::Files(r) => match r.try_recv() {
                Ok(files) => self.files = Some(files),
                Err(e) if waits(e) => self.job = Some(Job::Files(r)),
                Err(_) => self.files = Some(Vec::new()),
            },
            Job::Things(r) => match r.try_recv() {
                Ok(Ok(things)) => {
                    self.things = things
                        .into_iter()
                        .map(|(kind, name)| Thing {
                            kind,
                            name,
                            chosen: false,
                        })
                        .collect();
                }
                Ok(Err(e)) => done.push(Action::Error(e)),
                Err(e) if waits(e) => self.job = Some(Job::Things(r)),
                Err(_) => {}
            },
            #[cfg(windows)]
            Job::Folder(r) => match r.try_recv() {
                Ok(Some(folder)) => {
                    self.folder = folder.display().to_string();
                    self.keep_folder(done);
                }
                Err(e) if waits(e) => self.job = Some(Job::Folder(r)),
                _ => {}
            },
        }
    }

    fn keep_folder(&mut self, done: &mut Vec<Action>) {
        // What is still read belongs to the old folder.
        self.job = None;
        self.files = None;
        self.chosen = None;
        self.things.clear();
        let written = std::fs::create_dir_all(crate::data_dir())
            .map_err(io)
            .and_then(|()| {
                let folder = self.folder.trim().as_bytes();
                archbuilder_commands::export_file::write_path(&kept(), folder)
            });
        done.extend(written.err().map(Action::Error));
    }

    /// The folder and what it holds.
    fn library(&mut self, ui: &mut Ui, snapshot: &Snapshot, say: &Say<'_>, done: &mut Vec<Action>) {
        let (typing, changed) = kit::field(ui, &say.text(&FOLDER), |ui, id| {
            let edit = kit::edit(&mut self.folder).desired_width(ui.available_width());
            let field = ui.add(edit).labelled_by(id);
            (field.has_focus(), field.lost_focus())
        });
        if changed {
            self.keep_folder(done);
        }
        ui.horizontal(|ui| {
            #[cfg(windows)]
            if ui.button(say.text(&CHOOSE)).clicked() && self.job.is_none() {
                self.job = Some(Job::Folder(aside(ui.ctx(), || {
                    rfd::FileDialog::new().pick_folder()
                })));
            }
            if ui.button(say.text(&REFRESH)).clicked() {
                self.job = None;
                self.files = None;
            }
        });
        let folder = PathBuf::from(self.folder.trim());
        if self.folder.trim().is_empty() {
            kit::note(ui, &say.text(&NO_FOLDER));
            return;
        }
        let Some(files) = &self.files else {
            if self.job.is_none() && !typing {
                self.job = Some(Job::Files(aside(ui.ctx(), move || listed(&folder))));
            }
            kit::note(ui, &say.text(&READING));
            return;
        };
        if files.is_empty() {
            kit::note(ui, &say.text(&NOTHING));
            return;
        }
        kit::search_field(ui, &mut self.search, &say.text(&SEARCH));
        let wanted = self.search.to_lowercase();
        let shown: Vec<&Entry> = files
            .iter()
            .filter(|f| f.name.to_lowercase().contains(&wanted))
            .collect();
        let mut picked = None;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::ScrollArea::vertical()
            .id_salt("ab-library-files")
            .max_height(row * 8.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                kit::spread(ui, shown.len(), row, |ui, k| {
                    let entry = shown[k];
                    let line = kit::Row {
                        label: &entry.name,
                        icon: Some(match entry.kind {
                            Kind::Family => "component",
                            Kind::Project => "open",
                            Kind::Set => "group-place",
                        }),
                        selected: self.chosen.as_ref() == Some(&entry.path),
                        ..kit::Row::default()
                    };
                    if kit::row(ui, &line, |_| {}).clicked() {
                        picked = Some(entry.clone());
                    }
                });
            });
        if let Some(entry) = picked {
            self.things.clear();
            if entry.kind == Kind::Project {
                let (path, registry) = (entry.path.clone(), snapshot.registry().clone());
                let read = aside(ui.ctx(), move || contents(&path, &registry));
                self.job = Some(Job::Things(read));
            }
            self.chosen = Some(entry.path);
        }
        let kind = files
            .iter()
            .find(|f| Some(&f.path) == self.chosen.as_ref())
            .map(|f| f.kind);
        if let (Some(kind), Some(path)) = (kind, self.chosen.clone()) {
            self.chosen(ui, kind, &path, say, done);
        }
    }

    /// What can be done with the chosen file.
    fn chosen(
        &mut self,
        ui: &mut Ui,
        kind: Kind,
        path: &Path,
        say: &Say<'_>,
        done: &mut Vec<Action>,
    ) {
        let file = path.display().to_string();
        match kind {
            Kind::Family => {
                if kit::primary(ui, &say.text(&LOAD), true).clicked() {
                    let intent = Intent::new(FAMILY_LOAD).with("path", file);
                    done.push(Action::Start(intent));
                }
            }
            Kind::Set => {
                if kit::primary(ui, &say.text(&PLACE), true).clicked() {
                    match take(path) {
                        Ok(()) => done.push(Action::Start(Intent::new(CLIPBOARD_PASTE))),
                        Err(e) => done.push(Action::Error(e)),
                    }
                }
            }
            Kind::Project if matches!(self.job, Some(Job::Things(_))) => {
                kit::note(ui, &say.text(&READING));
            }
            Kind::Project => self.project(ui, file, say, done),
        }
    }

    /// The types, families and materials of the chosen project, to choose from.
    fn project(&mut self, ui: &mut Ui, file: String, say: &Say<'_>, done: &mut Vec<Action>) {
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        let part = |t: &Thing| match t.kind.as_str() {
            "family" => 0,
            "material" => 1,
            _ => 2,
        };
        egui::ScrollArea::vertical()
            .id_salt("ab-library-things")
            .max_height(row * 10.0)
            .show(ui, |ui| {
                for (k, title) in [&FAMILIES, &MATERIALS, &TYPES].into_iter().enumerate() {
                    let mut own: Vec<&mut Thing> =
                        self.things.iter_mut().filter(|t| part(t) == k).collect();
                    if own.is_empty() {
                        continue;
                    }
                    kit::fold(ui, title.message_id, &say.text(title), k == 0, |ui| {
                        let mut all = own.iter().all(|t| t.chosen);
                        if ui.checkbox(&mut all, say.text(&ALL)).changed() {
                            own.iter_mut().for_each(|t| t.chosen = all);
                        }
                        for thing in own {
                            ui.checkbox(&mut thing.chosen, thing.name.as_str());
                        }
                    });
                }
            });
        ui.checkbox(&mut self.rename, say.text(&RENAME));
        let chosen: Vec<&Thing> = self.things.iter().filter(|t| t.chosen).collect();
        if kit::primary(ui, &say.text(&BRING), !chosen.is_empty()).clicked() {
            let mut kinds: Vec<&str> = chosen.iter().map(|t| t.kind.as_str()).collect();
            kinds.sort_unstable();
            kinds.dedup();
            let names: Vec<&str> = chosen.iter().map(|t| t.name.as_str()).collect();
            done.push(Action::Start(
                Intent::new(TRANSFER_STANDARDS)
                    .with("path", file)
                    .with("kinds", json!(kinds))
                    .with("names", json!(names))
                    .with("conflict", if self.rename { "rename" } else { "keep" })
                    .with("settings", false),
            ));
        }
    }

    /// Keeps the selection in the folder.
    fn keep(
        &mut self,
        ui: &mut Ui,
        (snapshot, selected): (&Snapshot, &[ObjectId]),
        say: &Say<'_>,
        done: &mut Vec<Action>,
    ) {
        ui.separator();
        kit::field(ui, &say.text(&NAME), |ui, id| {
            ui.add(kit::edit(&mut self.name).desired_width(ui.available_width()))
                .labelled_by(id)
        });
        let ready =
            !selected.is_empty() && !self.name.trim().is_empty() && !self.folder.trim().is_empty();
        if ui
            .add_enabled(ready, egui::Button::new(say.text(&KEEP)))
            .clicked()
        {
            match save(
                Path::new(self.folder.trim()),
                &self.name,
                snapshot,
                selected,
            ) {
                Ok(()) => {
                    self.name.clear();
                    self.files = None;
                }
                Err(e) => done.push(Action::Error(e)),
            }
        }
        kit::note(ui, &say.text(&KEEP_HINT));
    }
}

/// Draws the window while it is open and a project is shown.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let snapshot = cx
            .tab
            .and_then(|tab| Some(cx.app.tab(tab).ok()?.document().snapshot()));
        let Some(snapshot) = snapshot else {
            w.open = false;
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let selected = cx
            .view
            .as_ref()
            .map_or_else(Vec::new, |v| v.selection().to_vec());
        let (mut done, mut stays) = (Vec::new(), true);
        w.follow(&mut done);
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-library"))
            .open(&mut stays)
            .collapsible(true)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                w.library(ui, &snapshot, &say, &mut done);
                w.keep(ui, (&snapshot, &selected), &say, &mut done);
            });
        w.open = stays;
        cx.actions.extend(done);
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn the_files_of_a_library_are_found_in_its_folders() {
        let dir = std::env::temp_dir().join(format!("archbuilder-library-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("doors")).unwrap();
        for file in [
            "doors/a.archbfam",
            "Office.archb",
            "flat.archbset",
            "note.txt",
        ] {
            std::fs::write(dir.join(file), "x").unwrap();
        }
        let found: Vec<_> = listed(&dir)
            .into_iter()
            .map(|e| (e.name.replace('\\', "/"), e.kind))
            .collect();
        assert_eq!(
            found,
            [
                ("doors/a".to_owned(), Kind::Family),
                ("flat".to_owned(), Kind::Set),
                ("Office".to_owned(), Kind::Project)
            ]
        );
        assert!(take(&dir.join("flat.archbset")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
