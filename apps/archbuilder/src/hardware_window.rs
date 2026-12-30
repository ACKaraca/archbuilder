//! The window of the door hardware: the sets of the project with their items, the doors that have
//! them, and what all of them need together.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::hardware::{
    HARDWARE_ASSIGN, HARDWARE_DELETE, HARDWARE_DRAFT, HARDWARE_DRAW, HARDWARE_EXPORT, HARDWARE_SAVE,
};
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::hardware::{self, Item, KINDS, MOST_PIECES, Report, Set, kind_name};
use archbuilder_model::types::{DOOR, WINDOW as WINDOW_KEY};
use archbuilder_model::{spatial, units};
use serde_json::json;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-hardware-title",
};
const NEW: Message = Message {
    message_id: "ab-hardware-new",
};
const DRAFT: Message = Message {
    message_id: "ab-hardware-draft",
};
const DRAFT_HINT: Message = Message {
    message_id: "ab-hardware-draft-hint",
};
const WITHOUT: Message = Message {
    message_id: "ab-hardware-without",
};
const NAME: Message = Message {
    message_id: "ab-hardware-name",
};
const PRODUCT: Message = Message {
    message_id: "ab-hardware-product",
};
const FINISH: Message = Message {
    message_id: "ab-hardware-finish",
};
const ADD: Message = Message {
    message_id: "ab-hardware-add",
};
const SAVE: Message = Message {
    message_id: "ab-hardware-save",
};
const DELETE: Message = Message {
    message_id: "ab-hardware-delete",
};
const GIVE: Message = Message {
    message_id: "ab-hardware-give",
};
const TAKE: Message = Message {
    message_id: "ab-hardware-take",
};
const DOORS: Message = Message {
    message_id: "ab-hardware-doors",
};
const MISSING: Message = Message {
    message_id: "ab-hardware-missing",
};
const TOTALS: Message = Message {
    message_id: "ab-hardware-totals",
};
const DRAW: Message = Message {
    message_id: "ab-hardware-draw",
};
const EXPORT: Message = Message {
    message_id: "ab-hardware-export",
};

struct Window {
    open: bool,
    worked: Worked<Report>,
    /// The set as the project has it, `None` for a new one, and as it is typed.
    shown: Option<(Option<Set>, Set)>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            worked: Worked::new(),
            shown: None,
        })
    };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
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
            w.shown = None;
            return;
        };
        let localize = cx.localize;
        let language = cx.language;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(language),
        };
        let selected: Vec<ObjectId> = cx
            .view
            .as_ref()
            .map_or_else(Vec::new, |v| v.selection().to_vec())
            .into_iter()
            .filter(|id| {
                spatial::type_of(&snapshot, *id).is_some_and(|k| k == DOOR || k == WINDOW_KEY)
            })
            .collect();
        let sets = hardware::sets(&snapshot);
        // A set that was saved, changed elsewhere or undone is shown as the project has it now.
        if let Some((kept, typed)) = &w.shown
            && !kept.as_ref().is_some_and(|k| sets.contains(k))
        {
            let name = typed.name.trim();
            match sets.iter().find(|r| r.name == name) {
                Some(now) if kept.is_some() || now == typed => {
                    w.shown = Some((Some(now.clone()), now.clone()));
                }
                None if kept.is_some() => w.shown = None,
                _ => {}
            }
        }
        if w.shown.is_none() {
            w.shown = sets.first().map(|s| (Some(s.clone()), s.clone()));
        }
        let mut done = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-hardware"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 20.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let shown = &mut w.shown;
                let report = w
                    .worked
                    .follow(&snapshot, ui.ctx(), hardware::report)
                    .flatten();
                tall(ui, |ui| {
                    choose(ui, shown, &sets, &say);
                    if let Some((kept, typed)) = shown {
                        form(
                            ui,
                            kept.as_ref(),
                            typed,
                            (&selected, language),
                            &say,
                            &mut done,
                        );
                    }
                    if let Some(report) = report {
                        ui.separator();
                        needed(ui, report, language, &say, &mut done);
                    }
                });
            });
        w.open = stays;
        cx.actions.extend(done.into_iter().map(Action::Intent));
    });
}

/// The list of the sets, and the button that starts a new one.
fn choose(ui: &mut Ui, shown: &mut Option<(Option<Set>, Set)>, sets: &[Set], say: &Say<'_>) {
    ui.horizontal_wrapped(|ui| {
        for set in sets {
            let on = matches!(shown, Some((Some(k), _)) if k.name == set.name);
            if ui.selectable_label(on, &set.name).clicked() && !on {
                *shown = Some((Some(set.clone()), set.clone()));
            }
        }
        if ui.button(say.text(&NEW)).clicked() {
            let name = say.text(&NEW);
            let free = std::iter::once(name.clone())
                .chain((2..).map(|n| format!("{name} {n}")))
                .find(|n| sets.iter().all(|r| r.name != *n));
            let set = Set {
                name: free.unwrap_or(name),
                items: vec![item("hinge", 3), item("lock", 1), item("handle", 1)],
            };
            *shown = Some((None, set));
        }
    });
}

fn item(kind: &str, count: u32) -> Item {
    Item {
        kind: kind.to_owned(),
        count,
        product: String::new(),
        finish: String::new(),
    }
}

fn form(
    ui: &mut Ui,
    kept: Option<&Set>,
    typed: &mut Set,
    (selected, language): (&[ObjectId], &str),
    say: &Say<'_>,
    done: &mut Vec<Intent>,
) {
    kit::field(ui, &say.text(&NAME), |ui, label| {
        ui.add(kit::edit(&mut typed.name).char_limit(100))
            .labelled_by(label);
    });
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    let mut gone = None;
    egui::Grid::new("hardware-items").show(ui, |ui| {
        for (at, item) in typed.items.iter_mut().enumerate() {
            ui.add(kit::number(&mut item.count).range(1..=MOST_PIECES));
            kit::combo(("hardware-kind", at))
                .width(row * 5.0)
                .selected_text(kind_name(&item.kind, language))
                .show_ui(ui, |ui| {
                    for (key, _) in KINDS {
                        ui.selectable_value(
                            &mut item.kind,
                            key.to_owned(),
                            kind_name(key, language),
                        );
                    }
                });
            for (text, hint, wide) in [
                (&mut item.product, &PRODUCT, 7.0),
                (&mut item.finish, &FINISH, 3.5),
            ] {
                let field = kit::edit(text)
                    .char_limit(100)
                    .hint_text(say.text(hint))
                    .desired_width(row * wide);
                ui.add_sized([row * wide, row], field);
            }
            if ui.small_button("×").clicked() {
                gone = Some(at);
            }
            ui.end_row();
        }
    });
    if let Some(at) = gone {
        typed.items.remove(at);
    }
    ui.horizontal(|ui| {
        if ui.button(say.text(&ADD)).clicked() {
            typed.items.push(item("other", 1));
        }
        let changed = kept != Some(&*typed) && !typed.name.trim().is_empty();
        if kit::primary(ui, &say.text(&SAVE), changed).clicked() {
            typed.name = typed.name.trim().to_owned();
            for i in &mut typed.items {
                i.product = i.product.trim().to_owned();
                i.finish = i.finish.trim().to_owned();
            }
            let mut intent = Intent::new(HARDWARE_SAVE)
                .with("name", typed.name.clone())
                .with("items", json!(typed.items));
            if let Some(kept) = kept {
                intent = intent.with("replaces", kept.name.clone());
            }
            done.push(intent);
        }
        if let Some(kept) = kept
            && ui.button(say.text(&DELETE)).clicked()
        {
            done.push(Intent::new(HARDWARE_DELETE).with("name", kept.name.clone()));
        }
    });
    let ids: Vec<String> = selected.iter().map(ToString::to_string).collect();
    ui.horizontal(|ui| {
        let words = [("count", ids.len().to_string())];
        let assign = Intent::new(HARDWARE_ASSIGN).with("objects", ids.clone());
        let give = kit::primary(
            ui,
            &say.with(&GIVE, &words),
            !ids.is_empty() && kept.is_some(),
        );
        if give.clicked()
            && let Some(kept) = kept
        {
            done.push(assign.clone().with("set", kept.name.clone()));
        }
        if !ids.is_empty() && ui.button(say.text(&TAKE)).clicked() {
            done.push(assign);
        }
    });
}

/// Which doors have which set, those without one, and the totals.
fn needed(ui: &mut Ui, report: &Report, language: &str, say: &Say<'_>, done: &mut Vec<Intent>) {
    let mut row = |ui: &mut Ui, (label, note): (&str, &str), on: &[(ObjectId, String)]| {
        let row = kit::Row {
            label,
            note,
            ..kit::Row::default()
        };
        if kit::row(ui, &row, |_| {}).on_hover_text(note).clicked() {
            let ids: Vec<String> = on.iter().map(|d| d.0.to_string()).collect();
            done.push(Intent::new(OBJECT_SELECT).with("objects", ids));
        }
    };
    for group in report.groups.iter().filter(|g| !g.on.is_empty()) {
        let note = if group.known {
            say.with(&DOORS, &[("count", group.on.len().to_string())])
        } else {
            say.text(&MISSING)
        };
        row(ui, (&group.set.name, &note), &group.on);
    }
    if !report.without.is_empty() {
        let label = say.with(&WITHOUT, &[("count", report.without.len().to_string())]);
        row(ui, (&label, ""), &report.without);
        if ui
            .button(say.text(&DRAFT))
            .on_hover_text(say.text(&DRAFT_HINT))
            .clicked()
        {
            done.push(Intent::new(HARDWARE_DRAFT));
        }
    }
    if report.totals.is_empty() {
        return;
    }
    ui.separator();
    kit::muted(ui, say.text(&TOTALS));
    egui::Grid::new("hardware-totals").show(ui, |ui| {
        for item in &report.totals {
            ui.label(item.count.to_string());
            ui.label(kind_name(&item.kind, language));
            let product = [item.product.as_str(), item.finish.as_str()]
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            ui.label(product);
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        if ui.button(say.text(&DRAW)).clicked() {
            done.push(Intent::new(HARDWARE_DRAW));
        }
        if ui.button(say.text(&EXPORT)).clicked() {
            done.push(Intent::new(HARDWARE_EXPORT));
        }
    });
}
