//! The window of the details: the library of the application's own folder with a picture of the
//! chosen detail, which it places in the open view or makes from the selected detail items; and
//! what the open view is to the model: a view that can be detached, or a drawing that was.

use std::cell::RefCell;
use std::path::PathBuf;

use arc_app::shell::{Action, PanelContext};
use arc_base::{Error, ObjectId, Result};
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Sense, Shape as Paint, Stroke, Ui, Vec2};
use archbuilder_commands::crop::VIEW_CREATE_DRAFTING;
use archbuilder_commands::detail_part::{COMPONENT_KEEP, DETAIL_FOLLOW, FOLLOWING};
use archbuilder_commands::detail_set::{DETAIL_INSERT, MAX_INSERTED, VIEW_DETACH};
use archbuilder_model::annotation::{Annotation, Role};
use archbuilder_model::detail_library::{self, Detail, MAX_BYTES, MAX_NAME};
use archbuilder_model::detail_set::{self, SOURCE_SETTING, Source};
use archbuilder_model::{drawing, spatial, types, units, view_settings};

use crate::performance_window::{Message, Say};
use crate::properties::kit;
use crate::shortcuts::ui::OPEN_VIEW;

const TITLE: Message = Message {
    message_id: "ab-details-title",
};
const PLACE: Message = Message {
    message_id: "ab-details-place",
};
const DELETE: Message = Message {
    message_id: "ab-details-delete",
};
const NAME: Message = Message {
    message_id: "ab-details-name",
};
const SAVE: Message = Message {
    message_id: "ab-details-save",
};
const SAVE_HINT: Message = Message {
    message_id: "ab-details-save-hint",
};
const PART: Message = Message {
    message_id: "ab-details-part",
};
const PART_HINT: Message = Message {
    message_id: "ab-details-part-hint",
};
const FOLLOW: Message = Message {
    message_id: "ab-details-follow",
};
const FOLLOW_HINT: Message = Message {
    message_id: "ab-details-follow-hint",
};
const STAY: Message = Message {
    message_id: "ab-details-stay",
};
const VIEW: Message = Message {
    message_id: "ab-details-view",
};
const DETACH: Message = Message {
    message_id: "ab-details-detach",
};
const DETACH_HINT: Message = Message {
    message_id: "ab-details-detach-hint",
};
const FROM: Message = Message {
    message_id: "ab-details-from",
};
const FROM_GONE: Message = Message {
    message_id: "ab-details-from-gone",
};
const CHECK: Message = Message {
    message_id: "ab-details-check",
};
const SAME: Message = Message {
    message_id: "ab-details-same",
};
const CHANGED: Message = Message {
    message_id: "ab-details-changed",
};
const SMALL: Message = Message {
    message_id: "ab-details-small",
};
const DRAFTING: Message = Message {
    message_id: "ab-details-drafting",
};
const REDRAW: Message = Message {
    message_id: "ab-details-redraw",
};

/// The most details that are listed.
const MAX_LISTED: usize = 500;
/// The smallest scale at which a detail can be read, as the number after `1:`.
const SMALLEST: f64 = 25.0;
const PREVIEW: f32 = 150.0;

struct Kept {
    /// Its file; a ready detail has none.
    file: Option<PathBuf>,
    detail: Detail,
}

struct Window {
    open: bool,
    kept: Option<(String, Vec<Kept>)>,
    chosen: usize,
    name: String,
    /// What the last look at the source of a drawing found, for that model.
    checked: Option<(ObjectId, Snapshot, Source)>,
    /// The model before a drawing was asked for, which opens once it is there.
    before: Option<Snapshot>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        open: false,
        kept: None,
        chosen: 0,
        name: String::new(),
        checked: None,
        before: None,
    }) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.kept = None;
    });
}

fn folder() -> PathBuf {
    crate::data_dir().join("details")
}

/// The ready details and those of the folder, by name. A file that is no detail is passed over.
fn listed(language: &str) -> Vec<Kept> {
    let ready = detail_library::ready(language)
        .into_iter()
        .map(|detail| Kept { file: None, detail });
    let mut own: Vec<Kept> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .take(MAX_LISTED)
        .filter_map(|file| {
            let size = std::fs::metadata(&file).ok()?.len();
            let text = (size <= MAX_BYTES).then(|| std::fs::read_to_string(&file).ok())??;
            let detail = Detail::parse(&text)?;
            Some(Kept {
                file: Some(file),
                detail,
            })
        })
        .collect();
    own.sort_by_key(|k| k.detail.name.to_lowercase());
    ready.chain(own).collect()
}

/// Writes a detail to a new file named after it.
fn save(detail: &Detail) -> Result<()> {
    let folder = folder();
    std::fs::create_dir_all(&folder)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    let plain: String = detail
        .name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let file = (1_u32..)
        .map(|n| match n {
            1 => folder.join(format!("{plain}.json")),
            n => folder.join(format!("{plain}-{n}.json")),
        })
        .find(|f| !f.exists())
        .unwrap_or_else(|| folder.join("detail.json"));
    // An interrupted write leaves no half detail in the list.
    let part = file.with_extension("part");
    archbuilder_commands::export_file::write_path(&part, detail.to_text().as_bytes())?;
    archbuilder_commands::export_file::move_to(&part, &file)
}

/// Draws the window while it is open and a project is shown.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let Some((tab, snapshot)) = cx
            .tab
            .and_then(|tab| Some((tab, cx.app.tab(tab).ok()?.document().snapshot())))
        else {
            w.open = false;
            w.checked = None;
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
        let view = crate::plan_state::current_in(tab, &snapshot)
            .or_else(|| crate::plan_state::model_in(tab, &snapshot));
        if w.kept.as_ref().is_none_or(|(l, _)| l != cx.language) {
            w.kept = Some((cx.language.to_owned(), listed(cx.language)));
        }
        let (mut done, mut stays) = (Vec::new(), true);
        if let Some(before) = w.before.take_if(|b| b.revision() != snapshot.revision()) {
            done.extend(
                spatial::objects(&snapshot, types::PLAN_VIEW)
                    .iter()
                    .find(|v| spatial::get(&before, v.id).is_none())
                    .map(|v| {
                        Action::Line(arc_ui::LineAction::Invoke(
                            Intent::new(OPEN_VIEW).with("view", v.id.to_string()),
                        ))
                    }),
            );
        }
        let asked = done.len();
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-details"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 13.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                library(ui, w, &say, &mut done);
                let scale = view.and_then(|v| drawing::view_scale(&snapshot, v));
                if let Some(scale) = scale.filter(|s| *s > SMALLEST) {
                    small(ui, scale, &say, &mut done);
                }
                keep(ui, w, (&snapshot, &selected), &say, &mut done);
                if let Some(view) = view {
                    source(ui, w, (&snapshot, view), &say, &mut done);
                }
            });
        w.open = stays;
        let makes = |a: &Action| {
            matches!(a, Action::Intent(i) if [VIEW_DETACH, VIEW_CREATE_DRAFTING].contains(&i.command.as_str()))
        };
        if done.iter().skip(asked).any(makes) {
            w.before = Some(snapshot);
        }
        cx.actions.extend(done);
    });
}

/// The list with the picture of the chosen detail and what can be done with it.
fn library(ui: &mut Ui, w: &mut Window, say: &Say<'_>, done: &mut Vec<Action>) {
    let kept = w.kept.as_ref().map_or(&[][..], |(_, k)| k);
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("ab-details-list")
        .max_height(row * 7.0)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (at, k) in kept.iter().enumerate() {
                let line = kit::Row {
                    label: &k.detail.name,
                    icon: Some("detail-component"),
                    selected: at == w.chosen,
                    ..kit::Row::default()
                };
                if kit::row(ui, &line, |_| {}).clicked() {
                    w.chosen = at;
                }
            }
        });
    let Some(k) = kept.get(w.chosen) else {
        w.chosen = 0;
        return;
    };
    picture(ui, &k.detail);
    let mut gone = false;
    ui.horizontal(|ui| {
        if kit::primary(ui, &say.text(&PLACE), true).clicked() {
            match serde_json::to_value(&k.detail.items) {
                Ok(items) => done.push(Action::Start(
                    Intent::new(DETAIL_INSERT).with("items", items),
                )),
                Err(e) => done.push(Action::Error(
                    Error::new(arc_command::error::codes::PARAMS_INVALID).with_source(e),
                )),
            }
        }
        if let Some(file) = &k.file
            && kit::danger(ui, &say.text(&DELETE)).clicked()
        {
            match std::fs::remove_file(file) {
                Ok(()) => gone = true,
                Err(e) => done.push(Action::Error(
                    Error::new(arc_command::error::codes::PATH_IO).with_source(e),
                )),
            }
        }
    });
    if gone {
        w.kept = None;
        w.chosen = 0;
    }
}

/// Says that the notes of a detail are too large for a view of 1:`scale`, and offers a drawing
/// for it.
fn small(ui: &mut Ui, scale: f64, say: &Say<'_>, done: &mut Vec<Action>) {
    let scale = format!("1:{scale:.0}");
    kit::note(ui, &say.with(&SMALL, &[("scale", scale)]));
    if ui.button(say.text(&DRAFTING)).clicked() {
        done.push(Action::Intent(Intent::new(VIEW_CREATE_DRAFTING)));
    }
}

/// Draws the lines of the detail as large as the space takes.
fn picture(ui: &mut Ui, detail: &Detail) {
    let t = arc_ui::theme::tokens(ui);
    let size = Vec2::new(ui.available_width(), PREVIEW + t.metrics.margin);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let (ground, color) = (t.colors.viewport, t.colors.text);
    let stroke = Stroke::new(t.metrics.stroke, color);
    ui.painter()
        .rect_filled(area, t.metrics.radius_control, ground);
    let lines = detail_set::outlines(&detail.items);
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in lines.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let span = |k: usize| (hi[k] - lo[k]).max(1.0e-3);
    let scale = (f64::from(area.width() - 16.0) / span(0)).min(f64::from(PREVIEW - 8.0) / span(1));
    let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    for line in lines {
        #[expect(clippy::cast_possible_truncation, reason = "screen points")]
        let points: Vec<_> = line
            .iter()
            .map(|p| {
                area.center()
                    + Vec2::new(
                        ((p[0] - middle[0]) * scale) as f32,
                        ((middle[1] - p[1]) * scale) as f32,
                    )
            })
            .collect();
        ui.painter_at(area).add(Paint::line(points, stroke));
    }
}

/// Makes a detail of the selected detail items.
fn keep(
    ui: &mut Ui,
    w: &mut Window,
    (snapshot, selected): (&Snapshot, &[ObjectId]),
    say: &Say<'_>,
    done: &mut Vec<Action>,
) {
    ui.separator();
    kit::field(ui, &say.text(&NAME), |ui, label| {
        ui.add(kit::edit(&mut w.name).char_limit(MAX_NAME))
            .labelled_by(label);
    });
    let some = selected
        .iter()
        .any(|id| spatial::type_of(snapshot, *id).as_deref() == Some(types::ANNOTATION));
    let ready = some && !w.name.trim().is_empty();
    let button = ui
        .add_enabled(ready, egui::Button::new(say.text(&SAVE)))
        .on_disabled_hover_text(say.text(&SAVE_HINT));
    let part = ui
        .add_enabled(ready, egui::Button::new(say.text(&PART)))
        .on_hover_text(say.text(&PART_HINT))
        .on_disabled_hover_text(say.text(&PART_HINT));
    if part.clicked() {
        done.push(Action::Intent(
            Intent::new(COMPONENT_KEEP).with("name", w.name.trim()),
        ));
        w.name.clear();
        return;
    }
    follow(ui, (snapshot, selected), say, done);
    if !some {
        kit::note(ui, &say.text(&SAVE_HINT));
    }
    if !button.clicked() {
        return;
    }
    let items = detail_set::copied(snapshot, selected);
    if items.is_empty() || items.len() > MAX_INSERTED {
        done.push(Action::Error(Error::new(
            archbuilder_commands::error::codes::NOTHING_SELECTED,
        )));
        return;
    }
    let detail = Detail {
        name: w.name.trim().to_owned(),
        items,
    };
    match save(&detail) {
        Ok(()) => {
            w.kept = None;
            w.name.clear();
        }
        Err(error) => done.push(Action::Error(error)),
    }
}

/// Lets the selected detail items go along with the element selected beside them, or stay.
fn follow(
    ui: &mut Ui,
    (snapshot, selected): (&Snapshot, &[ObjectId]),
    say: &Say<'_>,
    done: &mut Vec<Action>,
) {
    let note =
        |id: &&ObjectId| spatial::type_of(snapshot, **id).as_deref() == Some(types::ANNOTATION);
    let items: Vec<Annotation> = selected
        .iter()
        .filter(note)
        .filter_map(|id| spatial::get(snapshot, *id))
        .filter_map(|o| Annotation::from_values(&o.values))
        .filter(|a| FOLLOWING.contains(&a.kind) && a.anchors.iter().all(|n| n.role == Role::Free))
        .collect();
    if items.is_empty() {
        return;
    }
    let element = selected.iter().filter(|id| !note(id)).count() == 1;
    ui.horizontal(|ui| {
        let button = ui
            .add_enabled(element, egui::Button::new(say.text(&FOLLOW)))
            .on_hover_text(say.text(&FOLLOW_HINT))
            .on_disabled_hover_text(say.text(&FOLLOW_HINT));
        if button.clicked() {
            done.push(Action::Intent(Intent::new(DETAIL_FOLLOW)));
        }
        let bound = items
            .iter()
            .any(|a| a.anchors.iter().any(|n| n.object.is_some()));
        if bound && ui.button(say.text(&STAY)).clicked() {
            done.push(Action::Intent(
                Intent::new(DETAIL_FOLLOW).with("follow", false),
            ));
        }
    });
}

/// What the open view is to the model.
fn source(
    ui: &mut Ui,
    w: &mut Window,
    (snapshot, view): (&Snapshot, ObjectId),
    say: &Say<'_>,
    done: &mut Vec<Action>,
) {
    let name = |id: ObjectId| {
        spatial::get(snapshot, id)
            .and_then(|v| types::text(&v.values, 0).map(str::to_owned))
            .unwrap_or_default()
    };
    let detached = view_settings::of_view(snapshot, view, SOURCE_SETTING);
    if detached.is_none() && archbuilder_model::crop::is_drafting(snapshot, view) {
        return;
    }
    ui.separator();
    kit::line(ui, say.with(&VIEW, &[("name", name(view))]));
    let mut detach = |view: ObjectId| {
        done.push(Action::Intent(
            Intent::new(VIEW_DETACH).with("view", view.to_string()),
        ));
    };
    let Some(text) = detached else {
        if ui
            .button(say.text(&DETACH))
            .on_hover_text(say.text(&DETACH_HINT))
            .clicked()
        {
            detach(view);
        }
        return;
    };
    let from = text
        .split_once(' ')
        .and_then(|(id, _)| id.parse::<ObjectId>().ok())
        .filter(|id| spatial::get(snapshot, *id).is_some());
    let Some(from) = from else {
        kit::note(ui, &say.text(&FROM_GONE));
        return;
    };
    kit::note(ui, &say.with(&FROM, &[("name", name(from))]));
    if ui.button(say.text(&CHECK)).clicked() {
        w.checked = detail_set::source(snapshot, view, say.separator)
            .map(|found| (view, snapshot.clone(), found));
    }
    let Some((_, _, found)) = w
        .checked
        .as_ref()
        .filter(|(v, s, _)| *v == view && s.revision() == snapshot.revision())
    else {
        return;
    };
    if !found.changed {
        kit::note(ui, &say.text(&SAME));
        return;
    }
    kit::note(ui, &say.text(&CHANGED));
    if ui.button(say.text(&REDRAW)).clicked() {
        detach(from);
    }
}
