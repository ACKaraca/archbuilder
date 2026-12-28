//! The window of the key tables: a name with the values its elements should have, such as the
//! finishes of every bedroom. It says how many values of the model differ from the table.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::key_table::{KEY_TABLE_APPLY, KEY_TABLE_DELETE, KEY_TABLE_SAVE};
use archbuilder_model::key_table::{self, Difference, KeyTable, Row};
use archbuilder_model::schedule::{self, Category, Measure};
use archbuilder_model::units::{self, UnitKind, UnitSettings};
use serde_json::Value as Json;

use crate::interaction::select_intent;
use crate::performance_window::{Message, Say};
use crate::properties::kit;
use crate::schedule_panel::column_name;

const TITLE: Message = Message {
    message_id: "ab-keys-title",
};
const NONE: Message = Message {
    message_id: "ab-keys-none",
};
const NEW: Message = Message {
    message_id: "ab-keys-new",
};
const NEW_NAME: Message = Message {
    message_id: "ab-keys-new-name",
};
const NAME: Message = Message {
    message_id: "ab-keys-name",
};
const CATEGORY: Message = Message {
    message_id: "ab-keys-category",
};
const BY: Message = Message {
    message_id: "ab-keys-by",
};
const COLUMNS: Message = Message {
    message_id: "ab-keys-columns",
};
const ADD_ROW: Message = Message {
    message_id: "ab-keys-add-row",
};
const FROM_MODEL: Message = Message {
    message_id: "ab-keys-from-model",
};
const REMOVE: Message = Message {
    message_id: "ab-keys-remove",
};
const HINT: Message = Message {
    message_id: "ab-keys-hint",
};
const SAVE: Message = Message {
    message_id: "ab-keys-save",
};
const DELETE: Message = Message {
    message_id: "ab-keys-delete",
};
const SAME: Message = Message {
    message_id: "ab-keys-same",
};
const DIFFER: Message = Message {
    message_id: "ab-keys-differ",
};
const APPLY: Message = Message {
    message_id: "ab-keys-apply",
};
const SELECT: Message = Message {
    message_id: "ab-keys-select",
};

/// The categories a table can be of.
const CATEGORIES: [(Category, Message); 9] = [
    (
        Category::Rooms,
        Message {
            message_id: "ab-graphics-cat-room",
        },
    ),
    (
        Category::Areas,
        Message {
            message_id: "ab-schedules-new-areas",
        },
    ),
    (
        Category::Doors,
        Message {
            message_id: "ab-graphics-cat-door",
        },
    ),
    (
        Category::Windows,
        Message {
            message_id: "ab-graphics-cat-window",
        },
    ),
    (
        Category::Walls,
        Message {
            message_id: "ab-graphics-cat-wall",
        },
    ),
    (
        Category::Components,
        Message {
            message_id: "ab-graphics-cat-component",
        },
    ),
    (
        Category::StructuralColumns,
        Message {
            message_id: "ab-graphics-cat-column",
        },
    ),
    (
        Category::Framing,
        Message {
            message_id: "ab-graphics-cat-framing",
        },
    ),
    (
        Category::Foundations,
        Message {
            message_id: "ab-graphics-cat-foundation",
        },
    ),
];

/// The table that is shown: as the project has it, and with the texts in the fields.
struct Open {
    kept: Option<KeyTable>,
    table: KeyTable,
    /// The values as typed, row by row.
    typed: Vec<Vec<String>>,
}

struct Window {
    open: bool,
    shown: Option<Open>,
    /// Where the model differs from the kept table, with the model it was worked out for.
    differences: Option<(Snapshot, String, Vec<Difference>)>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        open: false,
        shown: None,
        differences: None,
    }) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

fn measure(table: &KeyTable, key: &str) -> Measure {
    table
        .category()
        .and_then(|c| schedule::column(c, key))
        .map_or(Measure::Text, |c| c.measure)
}

impl Open {
    fn of(table: KeyTable, units: &UnitSettings, separator: char) -> Self {
        let typed = table
            .rows
            .iter()
            .map(|r| {
                r.values
                    .iter()
                    .zip(&table.columns)
                    .map(|(v, key)| match v {
                        Json::String(s) => s.clone(),
                        Json::Number(n) => match (measure(&table, key), n.as_f64()) {
                            (Measure::Length, Some(v)) => {
                                units.text(UnitKind::Length, v, separator)
                            }
                            (_, Some(v)) => schedule::plain(v),
                            _ => String::new(),
                        },
                        _ => String::new(),
                    })
                    .collect()
            })
            .collect();
        Self {
            kept: Some(table.clone()),
            table,
            typed,
        }
    }

    /// The table with the typed values.
    fn read(&self, units: &UnitSettings, separator: char) -> KeyTable {
        let mut table = self.table.clone();
        for (row, typed) in table.rows.iter_mut().zip(&self.typed) {
            row.values = typed
                .iter()
                .zip(&self.table.columns)
                .map(|(text, key)| match measure(&self.table, key) {
                    _ if text.trim().is_empty() => Json::Null,
                    Measure::Text => text.trim().into(),
                    Measure::Length => units
                        .parse(UnitKind::Length, text, separator)
                        .map_or(Json::Null, Json::from),
                    _ => text
                        .trim()
                        .replace(',', ".")
                        .parse::<f64>()
                        .map_or(Json::Null, Json::from),
                })
                .collect();
        }
        table
    }

    /// Adds the column `key`, or takes it out.
    fn toggle_column(&mut self, key: &str) {
        if let Some(at) = self.table.columns.iter().position(|c| c == key) {
            self.table.columns.remove(at);
            for row in &mut self.typed {
                if at < row.len() {
                    row.remove(at);
                }
            }
        } else {
            self.table.columns.push(key.to_owned());
            for row in &mut self.typed {
                row.push(String::new());
            }
        }
    }

    fn add_row(&mut self, key: String) {
        self.table.rows.push(Row {
            key,
            values: Vec::new(),
        });
        self.typed
            .push(vec![String::new(); self.table.columns.len()]);
    }

    /// Starts anew for another category or key column.
    fn restart(&mut self, category: Category) {
        category.name().clone_into(&mut self.table.category);
        let keys: Vec<&str> = key_table::key_columns(category).collect();
        // A room is known by its name, not by its number or its building.
        let known = ["name", "type", "mark"].into_iter();
        let by = known
            .chain(keys.first().copied())
            .find(|k| keys.contains(k));
        let by = by.unwrap_or_default();
        by.clone_into(&mut self.table.by);
        self.table.columns = Vec::new();
        self.table.rows = Vec::new();
        self.typed = Vec::new();
    }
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
            w.differences = None;
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let units = archbuilder_model::spatial::unit_settings(&snapshot);
        let all = key_table::all(&snapshot);
        // A table changed elsewhere, or undone, is shown as the project has it now.
        if let Some(open) = &w.shown
            && let Some(kept) = &open.kept
            && !all.contains(kept)
        {
            w.shown = all
                .iter()
                .find(|t| t.name == kept.name || t.name == open.table.name.trim())
                .map(|t| Open::of(t.clone(), &units, say.separator));
        }
        // A new table is kept once it is in the project.
        if let Some(open) = &mut w.shown
            && open.kept.is_none()
            && let Some(t) = all.iter().find(|t| **t == open.read(&units, say.separator))
        {
            open.kept = Some(t.clone());
        }
        if w.shown.is_none()
            && let Some(first) = all.first()
        {
            w.shown = Some(Open::of(first.clone(), &units, say.separator));
        }
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-keys"))
            .open(&mut stays)
            .collapsible(true)
            .default_size([row * 28.0, row * 14.0])
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                choose(ui, w, &all, &units, &say);
                if let Some(open) = &mut w.shown {
                    form(ui, open, &snapshot, localize, &say);
                    buttons(ui, open, &units, &say, &mut started);
                } else {
                    kit::note(ui, &say.text(&NONE));
                }
                state(ui, w, &snapshot, &say, &mut started);
            });
        w.open = stays;
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

/// The list of the tables, and the button that starts a new one.
fn choose(ui: &mut Ui, w: &mut Window, all: &[KeyTable], units: &UnitSettings, say: &Say<'_>) {
    ui.horizontal_wrapped(|ui| {
        for table in all {
            let on = w
                .shown
                .as_ref()
                .and_then(|o| o.kept.as_ref())
                .is_some_and(|k| k.name == table.name);
            if ui.selectable_label(on, &table.name).clicked() && !on {
                w.shown = Some(Open::of(table.clone(), units, say.separator));
            }
        }
        if ui.button(say.text(&NEW)).clicked() {
            let name = say.text(&NEW_NAME);
            let free = std::iter::once(name.clone())
                .chain((2..).map(|n| format!("{name} {n}")))
                .find(|n| all.iter().all(|t| t.name != *n));
            let mut open = Open {
                kept: None,
                table: KeyTable {
                    name: free.unwrap_or(name),
                    ..KeyTable::default()
                },
                typed: Vec::new(),
            };
            open.restart(Category::Rooms);
            for key in [
                "floor_finish",
                "wall_finish",
                "ceiling_finish",
                "base_finish",
            ] {
                open.toggle_column(key);
            }
            w.shown = Some(open);
        }
    });
}

fn form(
    ui: &mut Ui,
    open: &mut Open,
    snapshot: &Snapshot,
    localize: &dyn arc_ui::Localize,
    say: &Say<'_>,
) {
    kit::field(ui, &say.text(&NAME), |ui, label| {
        ui.add(kit::edit(&mut open.table.name).char_limit(100))
            .labelled_by(label);
    });
    let Some(category) = open.table.category() else {
        return;
    };
    kit::field(ui, &say.text(&CATEGORY), |ui, _| {
        let name = CATEGORIES.iter().find(|(c, _)| *c == category);
        kit::combo("keys-category")
            .selected_text(name.map(|(_, m)| say.text(m)).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (c, message) in &CATEGORIES {
                    let on = *c == category;
                    if ui.selectable_label(on, say.text(message)).clicked() && !on {
                        open.restart(*c);
                    }
                }
            });
    });
    kit::field(ui, &say.text(&BY), |ui, _| {
        kit::combo("keys-by")
            .selected_text(column_name(localize, &open.table.by))
            .show_ui(ui, |ui| {
                for key in key_table::key_columns(category) {
                    let on = key == open.table.by;
                    if ui
                        .selectable_label(on, column_name(localize, key))
                        .clicked()
                    {
                        if open.table.columns.iter().any(|c| c == key) {
                            open.toggle_column(key);
                        }
                        key.clone_into(&mut open.table.by);
                    }
                }
            });
    });
    kit::field(ui, &say.text(&COLUMNS), |ui, _| {
        let names: Vec<String> = open
            .table
            .columns
            .iter()
            .map(|c| column_name(localize, c))
            .collect();
        kit::combo("keys-columns")
            .selected_text(names.join(", "))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                for column in key_table::value_columns(category) {
                    let key = column.key;
                    if key == open.table.by {
                        continue;
                    }
                    let mut on = open.table.columns.iter().any(|c| c == key);
                    if ui.checkbox(&mut on, column_name(localize, key)).clicked() {
                        open.toggle_column(key);
                    }
                }
            });
    });
    rows(ui, open, localize, say);
    ui.horizontal(|ui| {
        if ui.button(say.text(&ADD_ROW)).clicked() {
            open.add_row(String::new());
        }
        if ui.button(say.text(&FROM_MODEL)).clicked()
            && let Ok(keys) = open.table.keys(snapshot)
        {
            for key in keys {
                if open.table.row_of(&key).is_none() {
                    open.add_row(key);
                }
            }
        }
    });
    kit::note(ui, &say.text(&HINT));
}

/// The keys with their values as a grid of fields.
fn rows(ui: &mut Ui, open: &mut Open, localize: &dyn arc_ui::Localize, say: &Say<'_>) {
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    let mut removed = None;
    egui::ScrollArea::both()
        .id_salt("keys-rows")
        .max_height(row * 9.0)
        .show(ui, |ui| {
            let grid = egui::Grid::new("keys-grid")
                .striped(true)
                .min_col_width(row * 4.5);
            grid.show(ui, |ui| {
                kit::muted(ui, column_name(localize, &open.table.by));
                for key in &open.table.columns {
                    kit::muted(ui, column_name(localize, key));
                }
                ui.end_row();
                for (at, (line, typed)) in
                    open.table.rows.iter_mut().zip(&mut open.typed).enumerate()
                {
                    let cell = |text| kit::edit(text).char_limit(500).desired_width(row * 4.5);
                    ui.add(cell(&mut line.key));
                    for text in typed {
                        ui.add(cell(text));
                    }
                    if kit::delete(ui, &say.text(&REMOVE), true).clicked() {
                        removed = Some(at);
                    }
                    ui.end_row();
                }
            });
        });
    if let Some(at) = removed {
        open.table.rows.remove(at);
        open.typed.remove(at);
    }
}

fn buttons(
    ui: &mut Ui,
    open: &Open,
    units: &UnitSettings,
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    let table = open.read(units, say.separator);
    let changed = open.kept.as_ref() != Some(&table);
    ui.horizontal(|ui| {
        if kit::primary(ui, &say.text(&SAVE), changed && table.valid()).clicked() {
            let rows: Vec<Json> = table
                .rows
                .iter()
                .map(|r| serde_json::json!({ "key": r.key, "values": r.values }))
                .collect();
            let intent = Intent::new(KEY_TABLE_SAVE)
                .with("name", table.name.trim())
                .with("category", table.category.clone())
                .with("by", table.by.clone())
                .with("columns", table.columns.clone())
                .with("rows", rows)
                .with("apply", true);
            started.push(match &open.kept {
                Some(kept) => intent.with("replaces", kept.name.clone()),
                None => intent,
            });
        }
        if let Some(kept) = &open.kept
            && kit::danger(ui, &say.text(&DELETE)).clicked()
        {
            started.push(Intent::new(KEY_TABLE_DELETE).with("name", kept.name.clone()));
        }
    });
}

/// How far the model is from the kept table.
fn state(
    ui: &mut Ui,
    w: &mut Window,
    snapshot: &Snapshot,
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    let Some(kept) = w.shown.as_ref().and_then(|o| o.kept.as_ref()) else {
        return;
    };
    let current = w
        .differences
        .as_ref()
        .is_some_and(|(of, name, _)| of.ptr_eq(snapshot) && *name == kept.name);
    if !current {
        let found = kept.differences(snapshot).unwrap_or_default();
        w.differences = Some((snapshot.clone(), kept.name.clone(), found));
    }
    let found = w
        .differences
        .as_ref()
        .map_or(&[][..], |(.., found)| found.as_slice());
    if found.is_empty() {
        kit::note(ui, &say.text(&SAME));
        return;
    }
    let count = [("count", found.len().to_string())];
    kit::note(ui, &say.with(&DIFFER, &count));
    ui.horizontal(|ui| {
        if ui.button(say.text(&APPLY)).clicked() {
            started.push(Intent::new(KEY_TABLE_APPLY).with("name", kept.name.clone()));
        }
        if ui.button(say.text(&SELECT)).clicked() {
            let mut ids: Vec<_> = found.iter().map(|d| d.element).collect();
            ids.dedup();
            started.push(select_intent(&ids, "replace"));
        }
    });
}
