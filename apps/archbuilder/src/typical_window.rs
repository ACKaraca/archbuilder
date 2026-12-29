//! The window of the typical storeys: which storey is as which, and more storeys above one.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::typical::{ADD_TYPICAL, MAX_ADDED, SET_TYPICAL, content};
use archbuilder_model::{spatial, types, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-typical-title",
};
const HINT: Message = Message {
    message_id: "ab-typical-hint",
};
const ALONE: Message = Message {
    message_id: "ab-typical-alone",
};
const REPLACE: Message = Message {
    message_id: "ab-typical-replace",
};
const REPLACE_YES: Message = Message {
    message_id: "ab-typical-replace-yes",
};
const REPLACE_NO: Message = Message {
    message_id: "ab-typical-replace-no",
};
const MORE: Message = Message {
    message_id: "ab-typical-more",
};
const PATTERN: Message = Message {
    message_id: "ab-typical-pattern",
};
const COUNT: Message = Message {
    message_id: "ab-typical-count",
};
const ADD: Message = Message {
    message_id: "ab-typical-add",
};

struct Storey {
    id: ObjectId,
    building: Option<ObjectId>,
    name: String,
    of: Option<ObjectId>,
}

struct Window {
    open: bool,
    /// The storey more are added above.
    pattern: Option<ObjectId>,
    count: u32,
    /// A storey that is not empty and what it is to become, until the answer.
    asked: Option<(ObjectId, ObjectId)>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        open: false,
        pattern: None,
        count: 1,
        asked: None,
    }) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.asked = None;
    });
}

/// The storeys, the highest of each building first.
fn storeys(snapshot: &Snapshot) -> Vec<Storey> {
    spatial::buildings(snapshot)
        .iter()
        .flat_map(|b| spatial::storeys(snapshot, b.id).into_iter().rev())
        .map(|s| Storey {
            id: s.storey.id,
            building: s.storey.header.owner,
            name: types::text(&s.storey.values, types::storey::NAME)
                .unwrap_or_default()
                .to_owned(),
            of: types::storey::typical_of(&s.storey.values),
        })
        .collect()
}

/// Draws the window while it is open.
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
        let all = storeys(&snapshot);
        let there = |id: ObjectId| all.iter().any(|s| s.id == id);
        w.asked = w.asked.filter(|(a, b)| there(*a) && there(*b));
        // The storey of the open plan is meant first.
        let shown = cx
            .tab
            .and_then(|t| crate::plan_state::current_in(t, &snapshot))
            .and_then(|view| crate::plan_state::storey_of(&snapshot, view))
            .map(|(storey, _)| storey);
        let stands = |id: &ObjectId| all.iter().any(|s| s.id == *id && s.of.is_none());
        w.pattern = w
            .pattern
            .or(shown)
            .filter(stands)
            .or_else(|| all.iter().rev().find(|s| s.of.is_none()).map(|s| s.id));
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-typical"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 13.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                kit::note(ui, &say.text(&HINT));
                egui::ScrollArea::vertical()
                    .max_height(row * 12.0)
                    .show(ui, |ui| made = links(ui, w, &all, &snapshot, &say));
                kit::section(ui, "typical-more", &say.text(&MORE), |ui| {
                    made = made.take().or(more(ui, w, &all, &say));
                });
            });
        w.open = stays;
        cx.actions.extend(made.map(Action::Intent));
    });
}

fn set(storey: ObjectId, of: Option<ObjectId>) -> Intent {
    let intent = Intent::new(SET_TYPICAL).with("storey", storey.to_string());
    match of {
        Some(of) => intent.with("of", of.to_string()),
        None => intent,
    }
}

/// A row for each storey with the one it is as.
fn links(
    ui: &mut Ui,
    w: &mut Window,
    all: &[Storey],
    snapshot: &Snapshot,
    say: &Say<'_>,
) -> Option<Intent> {
    let mut made = None;
    for s in all {
        let alone = say.text(&ALONE);
        let name_of = |id: ObjectId| all.iter().find(|o| o.id == id).map(|o| o.name.clone());
        // A storey that others are as stands on its own.
        let followed = all.iter().any(|o| o.of == Some(s.id));
        kit::field(ui, &s.name, |ui, _| {
            ui.add_enabled_ui(!followed, |ui| {
                kit::combo(("typical-of", s.id))
                    .selected_text(s.of.and_then(name_of).unwrap_or_else(|| alone.clone()))
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(s.of.is_none(), &alone).clicked() && s.of.is_some() {
                            made = Some(set(s.id, None));
                        }
                        let others = all
                            .iter()
                            .filter(|o| o.id != s.id && o.building == s.building && o.of.is_none());
                        for other in others {
                            let on = s.of == Some(other.id);
                            if !ui.selectable_label(on, &other.name).clicked() || on {
                                continue;
                            }
                            if content(snapshot, s.id).is_empty() {
                                made = Some(set(s.id, Some(other.id)));
                            } else {
                                w.asked = Some((s.id, other.id));
                            }
                        }
                    });
            });
        });
        let Some((_, of)) = w.asked.filter(|(id, _)| *id == s.id) else {
            continue;
        };
        let words = [
            ("name", s.name.clone()),
            ("of", name_of(of).unwrap_or_default()),
        ];
        kit::note(ui, &say.with(&REPLACE, &words));
        ui.horizontal(|ui| {
            if kit::danger(ui, &say.text(&REPLACE_YES)).clicked() {
                made = Some(set(s.id, Some(of)).with("replace", true));
                w.asked = None;
            }
            if ui.button(say.text(&REPLACE_NO)).clicked() {
                w.asked = None;
            }
        });
    }
    made
}

/// The form that adds storeys above one.
fn more(ui: &mut Ui, w: &mut Window, all: &[Storey], say: &Say<'_>) -> Option<Intent> {
    kit::field(ui, &say.text(&PATTERN), |ui, _| {
        let shown = all.iter().find(|s| Some(s.id) == w.pattern);
        kit::combo("typical-pattern")
            .selected_text(shown.map(|s| s.name.clone()).unwrap_or_default())
            .show_ui(ui, |ui| {
                for s in all.iter().filter(|s| s.of.is_none()) {
                    ui.selectable_value(&mut w.pattern, Some(s.id), &s.name);
                }
            });
    });
    kit::field(ui, &say.text(&COUNT), |ui, label| {
        ui.add(kit::number(&mut w.count).range(1..=MAX_ADDED).speed(0.1))
            .labelled_by(label);
    });
    let clicked = kit::primary(ui, &say.text(&ADD), w.pattern.is_some()).clicked();
    w.pattern.filter(|_| clicked).map(|storey| {
        Intent::new(ADD_TYPICAL)
            .with("storey", storey.to_string())
            .with("count", w.count)
    })
}
