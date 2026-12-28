//! The window of the macros: records what is done, keeps it in the application's own folder, shows
//! the steps with their values, and runs them again on other elements, on another storey or many
//! times. Another project sees the same macros, since they are no part of a project.

use std::cell::RefCell;
use std::path::PathBuf;

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext};
use arc_base::error::Value;
use arc_base::{Error, ObjectId, Result, TransactionId};
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::error::codes;
use archbuilder_commands::macros::{self, MAX_BYTES, MAX_STEPS, MAX_TIMES, Macro, Taken};
use serde_json::Value as Json;

use crate::properties::kit;
use crate::shortcuts::ui::MACRO_RUN;

struct Message {
    message_id: &'static str,
}

const TITLE: Message = Message {
    message_id: "ab-macro-title",
};
const RECORD: Message = Message {
    message_id: "ab-macro-record",
};
const STOP: Message = Message {
    message_id: "ab-macro-stop",
};
const RECORDING: Message = Message {
    message_id: "ab-macro-recording",
};
const LAST: Message = Message {
    message_id: "ab-macro-last",
};
const TAKE: Message = Message {
    message_id: "ab-macro-take",
};
const NEW_NAME: Message = Message {
    message_id: "ab-macro-new-name",
};
const NONE: Message = Message {
    message_id: "ab-macro-none",
};
const NAME: Message = Message {
    message_id: "ab-macro-name",
};
const STEPS: Message = Message {
    message_id: "ab-macro-steps",
};
const PARAM: Message = Message {
    message_id: "ab-macro-param",
};
const ASK: Message = Message {
    message_id: "ab-macro-ask",
};
const REMOVE_STEP: Message = Message {
    message_id: "ab-macro-remove-step",
};
const WORKS_ON: Message = Message {
    message_id: "ab-macro-works-on",
};
const ON_STOREY: Message = Message {
    message_id: "ab-macro-on-storey",
};
const OFFSET: Message = Message {
    message_id: "ab-macro-offset",
};
const TIMES: Message = Message {
    message_id: "ab-macro-times",
};
const RUN: Message = Message {
    message_id: "ab-macro-run",
};
const SAVE: Message = Message {
    message_id: "ab-macro-save",
};
const DELETE: Message = Message {
    message_id: "ab-macro-delete",
};
const FOLDER: Message = Message {
    message_id: "ab-macro-folder",
};

/// The most macros listed.
const MAX_LISTED: usize = 200;
/// The longest name in characters.
const MAX_NAME: usize = 64;

/// A macro in the folder.
struct Kept {
    file: PathBuf,
    it: Macro,
}

/// The macro shown, with changes that are not saved yet.
struct Open {
    file: Option<PathBuf>,
    it: Macro,
}

struct Window {
    open: bool,
    /// The tab that is recorded and where its history ended when it began.
    recording: Option<(TabId, Option<TransactionId>)>,
    /// The macros of the folder; `None` until it is read.
    kept: Option<Vec<Kept>>,
    shown: Option<Open>,
    last: usize,
    on_storey: bool,
    offset: [f64; 2],
    times: u32,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            recording: None,
            kept: None,
            shown: None,
            last: 1,
            on_storey: true,
            offset: [0.0, 0.0],
            times: 1,
        })
    };
}

/// Opens the window, or closes it when it is open. A recording goes on meanwhile.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.kept = None;
    });
}

/// The folder the macros are kept in.
fn folder() -> PathBuf {
    crate::data_dir().join("macros")
}

/// The macros of the folder, by name. A file that is no macro is passed over.
fn listed() -> Vec<Kept> {
    let mut out: Vec<Kept> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .take(MAX_LISTED)
        .filter_map(|file| {
            let size = std::fs::metadata(&file).ok()?.len();
            let text = (size <= MAX_BYTES).then(|| std::fs::read_to_string(&file).ok())??;
            let it = Macro::parse(&text).ok()?;
            Some(Kept { file, it })
        })
        .collect();
    out.sort_by_key(|k| k.it.name.to_lowercase());
    out
}

/// The macro called `name`, whatever the letter case.
pub fn named(name: &str) -> Option<Macro> {
    let name = name.trim().to_lowercase();
    listed()
        .into_iter()
        .find(|k| k.it.name.to_lowercase() == name)
        .map(|k| k.it)
}

/// Writes a macro to its file, a new one to a file named after it, and gives the file.
fn save(open: &Open) -> Result<PathBuf> {
    let folder = folder();
    std::fs::create_dir_all(&folder)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    let file = open.file.clone().unwrap_or_else(|| {
        let plain: String = open
            .it
            .name
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        (1_u32..)
            .map(|n| {
                folder.join(if n == 1 {
                    format!("{plain}.json")
                } else {
                    format!("{plain}-{n}.json")
                })
            })
            .find(|f| !f.exists())
            .unwrap_or_else(|| folder.join("macro.json"))
    });
    // An interrupted write leaves the macro as it was.
    let part = file.with_extension("part");
    archbuilder_commands::export_file::write_path(&part, open.it.to_text().as_bytes())?;
    archbuilder_commands::export_file::move_to(&part, &file)?;
    Ok(file)
}

type Say<'a> = &'a dyn Fn(&Message, &[(&str, Value)]) -> String;

/// Draws the window while it is open and a project is shown.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let Some(tab) = cx.tab else {
            w.open = false;
            return;
        };
        let localize = cx.localize;
        let say = |m: &Message, args: &[(&str, Value)]| {
            localize
                .message(m.message_id, args)
                .unwrap_or_else(|| m.message_id.to_owned())
        };
        let registry = &cx.app.product().headless().registry;
        let command = |id: &str| {
            registry
                .get(id)
                .and_then(|spec| localize.message(spec.label(), &[]))
                .unwrap_or_else(|| id.to_owned())
        };
        let document = cx.app.tab(tab).ok().map(|t| t.document());
        let selected = cx.view.as_ref().map_or(0, |v| v.selection().len());
        let (mut done, mut stays) = (Vec::new(), true);
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say(&TITLE, &[]))
            .id(egui::Id::unique("ab-macros"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                if let Some(document) = document {
                    record(ui, w, (tab, document), &say, &mut done);
                }
                if w.kept.is_none() {
                    w.kept = Some(listed());
                }
                list(ui, w, &say);
                if let Some(mut open) = w.shown.take() {
                    let keeps = one(ui, w, &mut open, (&say, &command, selected), &mut done);
                    w.shown = keeps.then_some(open);
                }
            });
        w.open = stays;
        cx.actions.extend(done);
    });
}

/// The buttons that make a macro.
fn record(
    ui: &mut Ui,
    w: &mut Window,
    (tab, document): (TabId, &arc_doc::Document),
    say: Say<'_>,
    done: &mut Vec<Action>,
) {
    let mut taken = None;
    if let Some((of, mark)) = w.recording {
        kit::note(ui, &say(&RECORDING, &[]));
        // The history of another project says nothing of this recording.
        if ui
            .add_enabled_ui(of == tab, |ui| kit::danger(ui, &say(&STOP, &[])))
            .inner
            .clicked()
        {
            taken = Some(Taken::Since(mark));
            w.recording = None;
        }
    } else {
        if ui.button(say(&RECORD, &[])).clicked() {
            w.recording = Some((tab, macros::mark(document)));
        }
        kit::field(ui, &say(&LAST, &[]), |ui, label| {
            ui.add(
                egui::DragValue::new(&mut w.last)
                    .range(1..=MAX_STEPS)
                    .speed(0.1),
            )
            .labelled_by(label);
            if ui.button(say(&TAKE, &[])).clicked() {
                taken = Some(Taken::Last(w.last));
            }
        });
    }
    if let Some(taken) = taken {
        match macros::take(document, &say(&NEW_NAME, &[]), taken) {
            Ok(it) => w.shown = Some(Open { file: None, it }),
            Err(error) => done.push(Action::Error(error)),
        }
    }
}

fn list(ui: &mut Ui, w: &mut Window, say: Say<'_>) {
    let kept = w.kept.as_deref().unwrap_or_default();
    if kept.is_empty() {
        kit::note(ui, &say(&NONE, &[]));
        return;
    }
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    let mut chosen = None;
    egui::ScrollArea::vertical()
        .id_salt("macros")
        .max_height(row * 5.0)
        .show(ui, |ui| {
            for k in kept {
                let on = w.shown.as_ref().and_then(|o| o.file.as_ref()) == Some(&k.file);
                if ui.selectable_label(on, &k.it.name).clicked() {
                    chosen = Some(Open {
                        file: Some(k.file.clone()),
                        it: k.it.clone(),
                    });
                }
            }
        });
    if chosen.is_some() {
        w.shown = chosen;
    }
}

type Texts<'a> = (Say<'a>, &'a dyn Fn(&str) -> String, usize);

/// The macro that is shown; `false` once it is deleted.
fn one(
    ui: &mut Ui,
    w: &mut Window,
    open: &mut Open,
    (say, command, selected): Texts<'_>,
    done: &mut Vec<Action>,
) -> bool {
    ui.separator();
    kit::field(ui, &say(&NAME, &[]), |ui, label| {
        ui.add(kit::edit(&mut open.it.name).char_limit(MAX_NAME))
            .labelled_by(label);
    });
    for step in &mut open.it.steps {
        for name in &step.asked {
            if let Some(value) = step.params.get_mut(name) {
                field(ui, name, value, say, |_| ());
            }
        }
    }
    kit::fold(ui, "macro-steps", &say(&STEPS, &[]), false, |ui| {
        steps(ui, open, say, command);
    });
    let worked = open.it.worked_on().count();
    if worked > 0 {
        let number = |n: usize| Value::Int(i64::try_from(n).unwrap_or(i64::MAX));
        let numbers = [("count", number(worked)), ("selected", number(selected))];
        kit::note(ui, &say(&WORKS_ON, &numbers));
    }
    if open.it.storey().is_some() {
        ui.checkbox(&mut w.on_storey, say(&ON_STOREY, &[]));
    }
    kit::field(ui, &say(&OFFSET, &[]), |ui, _| {
        for v in &mut w.offset {
            ui.add(
                egui::DragValue::new(v)
                    .speed(0.1)
                    .range(-10_000.0..=10_000.0)
                    .suffix(" m"),
            );
        }
    });
    kit::field(ui, &say(&TIMES, &[]), |ui, label| {
        ui.add(
            egui::DragValue::new(&mut w.times)
                .range(1..=MAX_TIMES)
                .speed(0.1),
        )
        .labelled_by(label);
    });
    let mut keeps = true;
    ui.horizontal(|ui| {
        if kit::primary(ui, &say(&RUN, &[]), !open.it.steps.is_empty()).clicked() {
            done.push(Action::Start(
                Intent::new(MACRO_RUN)
                    .with("text", open.it.to_text())
                    .with("on_storey", w.on_storey)
                    .with("x", w.offset[0])
                    .with("y", w.offset[1])
                    .with("times", w.times),
            ));
        }
        let changed = open.file.is_none()
            || w.kept
                .iter()
                .flatten()
                .all(|k| Some(&k.file) != open.file.as_ref() || k.it != open.it);
        let named = !open.it.name.trim().is_empty();
        if ui
            .add_enabled(changed && named, egui::Button::new(say(&SAVE, &[])))
            .clicked()
        {
            match save(open) {
                Ok(file) => {
                    open.file = Some(file);
                    w.kept = None;
                }
                Err(error) => done.push(Action::Error(error)),
            }
        }
        if kit::danger(ui, &say(&DELETE, &[])).clicked() {
            match open.file.as_ref().map_or(Ok(()), std::fs::remove_file) {
                Ok(()) => {
                    w.kept = None;
                    keeps = false;
                }
                Err(e) => done.push(Action::Error(
                    Error::new(arc_command::error::codes::PATH_IO).with_source(e),
                )),
            }
        }
    });
    if open.file.is_some() {
        let path = folder().display().to_string();
        kit::muted(ui, say(&FOLDER, &[("folder", Value::Text(path))]));
    }
    keeps
}

/// The steps with the values that can be changed in a field.
fn steps(ui: &mut Ui, open: &mut Open, say: Say<'_>, command: &dyn Fn(&str) -> String) {
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    let mut removed = None;
    egui::ScrollArea::vertical()
        .id_salt("macro-steps-list")
        .max_height(row * 9.0)
        .show(ui, |ui| {
            for (at, step) in open.it.steps.iter_mut().enumerate() {
                ui.push_id(at, |ui| {
                    kit::line_with(
                        ui,
                        |ui| {
                            if kit::delete(ui, &say(&REMOVE_STEP, &[]), true).clicked() {
                                removed = Some(at);
                            }
                        },
                        |ui| {
                            ui.add(
                                egui::Label::new(format!("{}. {}", at + 1, command(&step.command)))
                                    .truncate(),
                            );
                        },
                    );
                    let Json::Object(params) = &mut step.params else {
                        return;
                    };
                    for (name, value) in params.iter_mut().filter(|(_, v)| has_field(v)) {
                        let mut asked = step.asked.contains(name);
                        let changed = field(ui, name, value, say, |ui| {
                            let hint = say(&ASK, &[]);
                            ui.checkbox(&mut asked, "").on_hover_text(hint).changed()
                        });
                        if !changed {
                            continue;
                        }
                        if asked {
                            step.asked.insert(name.clone());
                        } else {
                            step.asked.remove(name);
                        }
                    }
                });
            }
        });
    if let Some(at) = removed {
        open.it.steps.remove(at);
    }
}

/// Whether a value is changed in a field: a number, a switch, a text that names no object, or a
/// point.
fn has_field(value: &Json) -> bool {
    match value {
        Json::Number(_) | Json::Bool(_) => true,
        Json::String(s) => s.parse::<ObjectId>().is_err() && s.len() <= 256,
        Json::Array(items) => (2..=3).contains(&items.len()) && items.iter().all(Json::is_number),
        _ => false,
    }
}

/// A field for `value` with what `more` puts after it.
fn field<R>(
    ui: &mut Ui,
    name: &str,
    value: &mut Json,
    say: Say<'_>,
    more: impl FnOnce(&mut Ui) -> R,
) -> R {
    let label = say(
        &PARAM,
        &[
            ("name", Value::Text(name.to_owned())),
            ("text", Value::Text(name.replace('_', " "))),
        ],
    );
    kit::field(ui, &label, |ui, label| {
        match value {
            Json::Bool(on) => {
                ui.checkbox(on, "").labelled_by(label);
            }
            Json::String(text) => {
                ui.add(kit::edit(text).char_limit(256).desired_width(96.0))
                    .labelled_by(label);
            }
            Json::Array(items) => {
                for item in items {
                    number(ui, item);
                }
            }
            other => number(ui, other),
        }
        more(ui)
    })
}

/// A number field; a whole number stays one, since a count is no length.
fn number(ui: &mut Ui, value: &mut Json) {
    if let Some(mut whole) = value.as_i64() {
        if ui
            .add(egui::DragValue::new(&mut whole).speed(0.1))
            .changed()
        {
            *value = whole.into();
        }
    } else if let Some(mut v) = value.as_f64()
        && ui
            .add(egui::DragValue::new(&mut v).speed(0.01).max_decimals(4))
            .changed()
    {
        // A length stays a number with a fraction, so the field does not turn whole while typing.
        *value = v.into();
    }
}

/// What a run of [`MACRO_RUN`] asks for: the macro and whether it goes to the storey shown.
///
/// # Errors
/// `ab.macro.unreadable` when the parameters name no macro.
pub fn asked(intent: &Intent) -> Result<(Macro, bool, [f64; 2], u32)> {
    let text = |key: &str| intent.params.get(key).and_then(Json::as_str);
    let it = match (text("text"), text("name")) {
        (Some(text), _) => Macro::parse(text)?,
        (_, Some(name)) => named(name)
            .ok_or_else(|| Error::new(codes::MACRO_UNKNOWN).with_arg("name", name.to_owned()))?,
        _ => return Err(Error::new(codes::MACRO_UNREADABLE)),
    };
    let number = |key: &str| intent.params.get(key).and_then(Json::as_f64).unwrap_or(0.0);
    let on_storey = intent
        .params
        .get("on_storey")
        .and_then(Json::as_bool)
        .unwrap_or(true);
    let times = intent.params.get("times").and_then(Json::as_u64);
    let times = times.and_then(|t| u32::try_from(t).ok()).unwrap_or(1);
    Ok((it, on_storey, [number("x"), number("y")], times))
}
