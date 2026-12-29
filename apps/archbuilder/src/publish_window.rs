//! The window that hands the project over: the saved sets of files with the names of their files, a
//! password for the PDF files, and the printers of the computer.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_io::cad_layers::CAD_LAYERS_SET;
use archbuilder_io::package::{PUBLISH_PACKAGE, SETUP_DELETE, SETUP_SAVE};
use archbuilder_io::pdf_lock::{MAX_PASSWORD, protect_next};
use archbuilder_io::publish::{PublishOptions, publish_pdf};
use archbuilder_model::cad_layers::{self, Layers};
use archbuilder_model::publish_setup::{self, Pdf, Setup};
use archbuilder_model::types::{self, SHEET_SET};
use archbuilder_model::view::Category;
use archbuilder_model::{names, sheet, spatial, units};

use crate::graphics_panel::category_label;
use crate::performance_window::{Message, Say};
use crate::printer::{self, Fault, Job};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-publish-title",
};
const SETUP: Message = Message {
    message_id: "ab-publish-setup",
};
const NEW: Message = Message {
    message_id: "ab-publish-new",
};
const NAME: Message = Message {
    message_id: "ab-publish-name",
};
const SHEETS: Message = Message {
    message_id: "ab-publish-sheets",
};
const ALL_SHEETS: Message = Message {
    message_id: "ab-publish-all-sheets",
};
const PDF: Message = Message {
    message_id: "ab-publish-pdf",
};
const DWG: Message = Message {
    message_id: "ab-publish-dwg",
};
const DXF: Message = Message {
    message_id: "ab-publish-dxf",
};
const ONE_DRAWING: Message = Message {
    message_id: "ab-publish-one-drawing",
};
const LAYERS: Message = Message {
    message_id: "ab-publish-layers",
};
const LAYERS_NOTE: Message = Message {
    message_id: "ab-publish-layers-note",
};
const LAYERS_USUAL: Message = Message {
    message_id: "ab-publish-layers-usual",
};
const IFC: Message = Message {
    message_id: "ab-publish-ifc",
};
const MODEL: Message = Message {
    message_id: "ab-publish-model",
};
const SCHEDULES: Message = Message {
    message_id: "ab-publish-schedules",
};
const PATTERN: Message = Message {
    message_id: "ab-publish-pattern",
};
const PATTERN_HINT: Message = Message {
    message_id: "ab-publish-pattern-hint",
};
const KEEP: Message = Message {
    message_id: "ab-publish-keep",
};
const DELETE: Message = Message {
    message_id: "ab-publish-delete",
};
const UNSOUND: Message = Message {
    message_id: "ab-publish-unsound",
};
const LOCK: Message = Message {
    message_id: "ab-publish-lock",
};
const PASSWORD: Message = Message {
    message_id: "ab-publish-password",
};
const SHOW_PASSWORD: Message = Message {
    message_id: "ab-publish-show-password",
};
const LOCK_NOTE: Message = Message {
    message_id: "ab-publish-lock-note",
};
const LOCK_BAD: Message = Message {
    message_id: "ab-publish-lock-bad",
};
const PUBLISH: Message = Message {
    message_id: "ab-publish-run",
};
const PUBLISH_NOTE: Message = Message {
    message_id: "ab-publish-run-note",
};
const PRINT: Message = Message {
    message_id: "ab-publish-print",
};
const PRINTER: Message = Message {
    message_id: "ab-publish-printer",
};
const LOOKING: Message = Message {
    message_id: "ab-publish-looking",
};
const NO_PRINTERS: Message = Message {
    message_id: "ab-publish-no-printers",
};
const COPIES: Message = Message {
    message_id: "ab-publish-copies",
};
const FIT: Message = Message {
    message_id: "ab-publish-fit",
};
const FIT_HINT: Message = Message {
    message_id: "ab-publish-fit-hint",
};
const SEND: Message = Message {
    message_id: "ab-publish-send",
};
const SENDING: Message = Message {
    message_id: "ab-publish-sending",
};
const SENT: Message = Message {
    message_id: "ab-publish-sent",
};
const NO_SHEETS: Message = Message {
    message_id: "ab-publish-no-sheets",
};
const REFUSED: Message = Message {
    message_id: "ab-publish-refused",
};
/// The ways the sheets go into PDF files, in the order of the buttons.
const PDFS: [(Pdf, Message); 3] = [
    (
        Pdf::None,
        Message {
            message_id: "ab-publish-pdf-none",
        },
    ),
    (
        Pdf::One,
        Message {
            message_id: "ab-publish-pdf-one",
        },
    ),
    (
        Pdf::Each,
        Message {
            message_id: "ab-publish-pdf-each",
        },
    ),
];

/// What the last print came to.
enum Printed {
    Sent,
    NoSheets,
    Refused(String),
}

#[derive(Default)]
struct Window {
    open: bool,
    /// The set in the fields, and the name of the saved one it comes from.
    edited: Setup,
    from: Option<String>,
    /// Whether the PDF files get a password, the password, and whether it is shown.
    lock: bool,
    password: String,
    shown: bool,
    /// The printers, once they are known, and the work that looks for them.
    printers: Option<Vec<String>>,
    looking: Option<Receiver<Vec<String>>>,
    printer: String,
    copies: u16,
    fit: bool,
    sending: Option<Receiver<Printed>>,
    printed: Option<Printed>,
    /// The layer whose name is being typed: its part and the text.
    typed: Option<(&'static str, String)>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        copies: 1,
        ..Window::default()
    });
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        if !w.open {
            w.close();
        }
    });
}

impl Window {
    fn close(&mut self) {
        self.open = false;
        self.lock = false;
        self.password.clear();
        // Printers come and go: the next time they are looked for again.
        self.printers = None;
        self.printed = None;
        protect_next(None);
    }

    /// Whether the password can be used.
    fn locks(&self) -> bool {
        !self.password.is_empty() && self.password.len() <= MAX_PASSWORD
    }

    fn follow(&mut self, setups: &[Setup], ctx: &egui::Context) {
        // The set was deleted, or its deletion undone.
        let kept = |name: &String| setups.iter().any(|s| names::same(&s.name, name));
        if !self.from.as_ref().is_some_and(kept) {
            match setups
                .first()
                .filter(|_| self.from.is_some() || self.edited.name.is_empty())
            {
                Some(first) => self.take(first),
                None => self.from = None,
            }
        }
        if self.printers.is_none() && self.looking.is_none() {
            let (send, looking) = channel();
            self.looking = Some(looking);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // The window may have been closed meanwhile.
                let _ = send.send(printer::printers());
                ctx.request_repaint();
            });
        }
        if let Some(found) = arrived(&mut self.looking) {
            let found = found.unwrap_or_default();
            if !found.contains(&self.printer) {
                self.printer = found.first().cloned().unwrap_or_default();
            }
            self.printers = Some(found);
        }
        if let Some(done) = arrived(&mut self.sending) {
            self.printed = Some(done.unwrap_or(Printed::Refused(String::new())));
        }
    }

    fn take(&mut self, setup: &Setup) {
        self.edited = setup.clone();
        self.from = Some(setup.name.clone());
    }
}

/// What work beside the window came to, once it is done: nothing inside when it broke off.
fn arrived<T>(work: &mut Option<Receiver<T>>) -> Option<Option<T>> {
    let result = match work.as_ref()?.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Disconnected) => None,
        Err(TryRecvError::Empty) => return None,
    };
    *work = None;
    Some(result)
}

/// Draws the window while it is open and the tab shows a plan or a 3D view.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let tab = cx.tab.and_then(|tab| cx.app.tab(tab).ok());
        let Some(snapshot) = tab.map(|t| t.document().snapshot()) else {
            w.close();
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let language = spatial::language(&snapshot)
            .unwrap_or(cx.language)
            .to_owned();
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-publish"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .vscroll(true)
            .max_height(ui.max_rect().height() - row * 3.0)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let setups = publish_setup::setups(&snapshot);
                w.follow(&setups, ui.ctx());
                sheets(ui, w, &snapshot, &say);
                kit::fold(ui, "publish-files", &say.text(&PUBLISH), true, |ui| {
                    files(ui, w, &setups, (&say, &mut started));
                });
                kit::fold(ui, "publish-layers", &say.text(&LAYERS), false, |ui| {
                    layers(ui, w, &snapshot, (&say, &mut started));
                });
                kit::fold(ui, "publish-print", &say.text(&PRINT), true, |ui| {
                    print(ui, w, (&snapshot, language), &say);
                });
            });
        if stays {
            // For whatever publishes PDF files while the window stands open; a file takes it.
            protect_next((w.lock && w.locks()).then(|| w.password.clone()));
        } else {
            w.close();
        }
        cx.actions.extend(started.into_iter().map(Action::Intent));
    });
}

/// Which sheets go out, to files and to paper.
fn sheets(ui: &mut Ui, w: &mut Window, snapshot: &Snapshot, say: &Say<'_>) {
    let all = say.text(&ALL_SHEETS);
    kit::field(ui, &say.text(&SHEETS), |ui, label| {
        kit::combo("publish-sheets")
            .selected_text(w.edited.sheets.clone().unwrap_or_else(|| all.clone()))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut w.edited.sheets, None, &all);
                for set in spatial::objects(snapshot, SHEET_SET) {
                    if let Some(name) = types::text(&set.values, 0) {
                        ui.selectable_value(&mut w.edited.sheets, Some(name.to_owned()), name);
                    }
                }
            })
            .response
            .labelled_by(label);
    });
}

/// The set of files: which is chosen, what it holds and what is done with it.
fn files(
    ui: &mut Ui,
    w: &mut Window,
    setups: &[Setup],
    (say, started): (&Say<'_>, &mut Vec<Intent>),
) {
    let new = say.text(&NEW);
    if !setups.is_empty() {
        let mut chosen = None;
        kit::field(ui, &say.text(&SETUP), |ui, label| {
            kit::combo("publish-setup")
                .selected_text(w.from.clone().unwrap_or_else(|| new.clone()))
                .show_ui(ui, |ui| {
                    for setup in setups {
                        let on = w.from.as_deref() == Some(&setup.name);
                        if ui.selectable_label(on, &setup.name).clicked() {
                            chosen = Some(Some(setup));
                        }
                    }
                    if ui.selectable_label(w.from.is_none(), &new).clicked() {
                        chosen = Some(None);
                    }
                })
                .response
                .labelled_by(label);
        });
        match chosen {
            Some(Some(setup)) => w.take(setup),
            Some(None) => {
                w.from = None;
                // A name, so that the first set does not take the fields again.
                w.edited.name = free_name(&new, setups);
            }
            None => {}
        }
    }
    if w.edited.name.is_empty() && w.from.is_none() && setups.is_empty() {
        w.edited.name = say.text(&TITLE);
    }
    contents(ui, &mut w.edited, say);
    let saved = setups.contains(&w.edited);
    let sound = w.edited.sound();
    if !sound {
        kit::note(ui, &say.text(&UNSOUND));
    }
    ui.horizontal_wrapped(|ui| {
        let keep = egui::Button::new(say.text(&KEEP));
        if ui.add_enabled(sound && !saved, keep).clicked() {
            w.from = Some(w.edited.name.trim().to_owned());
            started.push(save(&w.edited));
        }
        if let Some(name) = w.from.clone()
            && ui.button(say.text(&DELETE)).clicked()
        {
            started.push(Intent::new(SETUP_DELETE).with("name", name));
        }
    });
    let can_lock = w.edited.pdf != Pdf::None;
    if can_lock {
        password(ui, w, say);
    }
    let ready = saved && (!can_lock || !w.lock || w.locks());
    if kit::primary(ui, &say.text(&PUBLISH), ready).clicked() {
        started.push(Intent::new(PUBLISH_PACKAGE).with("setup", w.edited.name.clone()));
    }
    kit::note(ui, &say.text(&PUBLISH_NOTE));
}

fn free_name(name: &str, setups: &[Setup]) -> String {
    let free = |n: &String| !setups.iter().any(|s| names::same(&s.name, n));
    std::iter::once(name.to_owned())
        .chain((2..=setups.len() + 2).map(|k| format!("{name} {k}")))
        .find(free)
        .unwrap_or_default()
}

fn save(setup: &Setup) -> Intent {
    let pdf = match setup.pdf {
        Pdf::None => "none",
        Pdf::One => "one",
        Pdf::Each => "each",
    };
    let mut intent = Intent::new(SETUP_SAVE)
        .with("name", setup.name.clone())
        .with("pdf", pdf)
        .with("dwg", setup.dwg)
        .with("dxf", setup.dxf)
        .with("one_drawing", setup.one_drawing)
        .with("ifc", setup.ifc)
        .with("model", setup.model)
        .with("schedules", setup.schedules)
        .with("pattern", setup.pattern.clone());
    if let Some(sheets) = &setup.sheets {
        intent = intent.with("sheets", sheets.clone());
    }
    intent
}

fn contents(ui: &mut Ui, setup: &mut Setup, say: &Say<'_>) {
    kit::field(ui, &say.text(&NAME), |ui, label| {
        ui.add(kit::edit(&mut setup.name).char_limit(200))
            .labelled_by(label);
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(say.text(&PDF));
        for (way, name) in &PDFS {
            ui.radio_value(&mut setup.pdf, *way, say.text(name));
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (on, name) in [
            (&mut setup.dwg, &DWG),
            (&mut setup.dxf, &DXF),
            (&mut setup.ifc, &IFC),
            (&mut setup.model, &MODEL),
            (&mut setup.schedules, &SCHEDULES),
        ] {
            ui.checkbox(on, say.text(name));
        }
    });
    if setup.draws() {
        ui.checkbox(&mut setup.one_drawing, say.text(&ONE_DRAWING));
    }
    if setup.by_sheet() {
        kit::field(ui, &say.text(&PATTERN), |ui, label| {
            ui.add(kit::edit(&mut setup.pattern).char_limit(200))
                .labelled_by(label)
                .on_hover_text(say.text(&PATTERN_HINT));
        });
        let example = setup.file_of("Villa", ("A-101", "Plan"), "2026-01-31");
        kit::muted(ui, example);
    }
}

/// The name of a part of the drawings.
fn part_name(key: &str) -> &'static str {
    let named = [
        (
            "connection",
            Message {
                message_id: "ab-publish-part-connection",
            },
        ),
        (
            "site",
            Message {
                message_id: "ab-publish-part-site",
            },
        ),
        (
            "grid",
            Message {
                message_id: "ab-publish-part-grid",
            },
        ),
        (
            cad_layers::ANNOTATION,
            Message {
                message_id: "ab-publish-part-annotation",
            },
        ),
        (
            cad_layers::SHEET,
            Message {
                message_id: "ab-publish-part-sheet",
            },
        ),
    ];
    let other = Message {
        message_id: "ab-publish-part-other",
    };
    if let Some((_, message)) = named.iter().find(|(k, _)| *k == key) {
        return message.message_id;
    }
    Category::ALL
        .into_iter()
        .chain(Category::STRUCTURAL)
        .find(|c| c.key() == key)
        .map_or(other.message_id, category_label)
}

/// The layer of each part of the drawings, with its color.
fn layers(
    ui: &mut Ui,
    w: &mut Window,
    snapshot: &Snapshot,
    (say, started): (&Say<'_>, &mut Vec<Intent>),
) {
    let kept = Layers::of(snapshot);
    let set = |key: &str, name: &str, color: i16| {
        Intent::new(CAD_LAYERS_SET)
            .with("part", key)
            .with("layer", name)
            .with("color", i64::from(color))
    };
    egui::Grid::new("publish-layers")
        .num_columns(3)
        .show(ui, |ui| {
            for (key, ..) in cad_layers::USUAL {
                let (name, color) = kept.get(key);
                let label = ui.label((say.message)(part_name(key), &[]));
                let typed = w.typed.as_ref().filter(|(k, _)| *k == key);
                let mut text = typed.map_or_else(|| name.to_owned(), |(_, t)| t.clone());
                let edit = ui
                    .add(kit::edit(&mut text).char_limit(cad_layers::MAX_NAME))
                    .labelled_by(label.id);
                if edit.changed() {
                    w.typed = Some((key, text.clone()));
                }
                if edit.lost_focus() {
                    w.typed = None;
                    if text.trim() != name && cad_layers::sound(text.trim(), color) {
                        started.push(set(key, text.trim(), color));
                    }
                }
                let mut picked = color;
                ui.add(
                    egui::DragValue::new(&mut picked)
                        .range(1..=255)
                        .speed(0.0)
                        .update_while_editing(false),
                )
                .labelled_by(label.id);
                if picked != color {
                    started.push(set(key, name, picked));
                }
                ui.end_row();
            }
        });
    if ui
        .add_enabled(
            kept != Layers::default(),
            egui::Button::new(say.text(&LAYERS_USUAL)),
        )
        .clicked()
    {
        started.push(Intent::new(CAD_LAYERS_SET));
    }
    kit::note(ui, &say.text(&LAYERS_NOTE));
}

fn password(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    ui.checkbox(&mut w.lock, say.text(&LOCK));
    if !w.lock {
        return;
    }
    kit::field(ui, &say.text(&PASSWORD), |ui, label| {
        ui.add(kit::edit(&mut w.password).password(!w.shown))
            .labelled_by(label);
    });
    ui.checkbox(&mut w.shown, say.text(&SHOW_PASSWORD));
    kit::note(
        ui,
        &say.text(if w.locks() { &LOCK_NOTE } else { &LOCK_BAD }),
    );
}

fn print(ui: &mut Ui, w: &mut Window, (snapshot, language): (&Snapshot, String), say: &Say<'_>) {
    let Some(printers) = &w.printers else {
        kit::note(ui, &say.text(&LOOKING));
        return;
    };
    if printers.is_empty() {
        kit::note(ui, &say.text(&NO_PRINTERS));
        return;
    }
    kit::field(ui, &say.text(&PRINTER), |ui, label| {
        kit::combo("publish-printer")
            .selected_text(w.printer.clone())
            .show_ui(ui, |ui| {
                for name in printers {
                    ui.selectable_value(&mut w.printer, name.clone(), name);
                }
            })
            .response
            .labelled_by(label);
    });
    kit::field(ui, &say.text(&COPIES), |ui, label| {
        ui.add(egui::DragValue::new(&mut w.copies).range(1..=99))
            .labelled_by(label);
    });
    ui.checkbox(&mut w.fit, say.text(&FIT))
        .on_hover_text(say.text(&FIT_HINT));
    if kit::primary(ui, &say.text(&SEND), w.sending.is_none()).clicked() {
        w.printed = None;
        w.sending = Some(send(w, (snapshot, language), ui.ctx(), say.text(&TITLE)));
    }
    if w.sending.is_some() {
        kit::note(ui, &say.text(&SENDING));
    }
    match &w.printed {
        Some(Printed::Sent) => {
            kit::note(ui, &say.text(&SENT));
        }
        Some(Printed::NoSheets) => {
            kit::note(ui, &say.text(&NO_SHEETS));
        }
        Some(Printed::Refused(said)) => {
            kit::note(ui, &say.with(&REFUSED, &[("said", said.clone())]));
        }
        None => {}
    }
}

/// Draws the sheets and sends them to the printer beside the window.
fn send(
    w: &Window,
    (snapshot, language): (&Snapshot, String),
    ctx: &egui::Context,
    title: String,
) -> Receiver<Printed> {
    let (send, done) = channel();
    let job = Job {
        printer: w.printer.clone(),
        title,
        copies: w.copies,
        fit: w.fit,
    };
    let sheets = match &w.edited.sheets {
        Some(name) => sheet::set_of(snapshot, name)
            .map(|s| s.1)
            .unwrap_or_default(),
        None => sheet::sheets(snapshot).iter().map(|s| s.id).collect(),
    };
    let (snapshot, ctx) = (snapshot.clone(), ctx.clone());
    std::thread::spawn(move || {
        let printed = if sheets.is_empty() {
            Printed::NoSheets
        } else {
            let options = PublishOptions {
                sheets: Some(sheets),
                language,
                ..PublishOptions::default()
            };
            match publish_pdf(&snapshot, &options).map(|p| printer::print(p.bytes, &job)) {
                Ok(Ok(())) => Printed::Sent,
                Ok(Err(Fault::NoPrinter)) => Printed::Refused(job.printer.clone()),
                Ok(Err(Fault::Failed(said))) => Printed::Refused(said),
                Err(e) => Printed::Refused(e.code().to_owned()),
            }
        };
        // The window may have been closed meanwhile.
        let _ = send.send(printed);
        ctx.request_repaint();
    });
    done
}
