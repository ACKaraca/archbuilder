//! The window that shows what an IFC file holds and imports what is chosen: the storeys, and what
//! the elements of each class become.

use std::cell::RefCell;
use std::collections::BTreeMap;

use arc_app::shell::{Action, PanelContext};
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_io::import::choice::{Becomes, Contents};
use archbuilder_io::import::{IFC_CONTENTS, IMPORT_IFC};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-ifc-choice-title",
};
const OPEN: Message = Message {
    message_id: "ab-ifc-choice-open",
};
const NONE: Message = Message {
    message_id: "ab-ifc-choice-none",
};
const STOREYS: Message = Message {
    message_id: "ab-ifc-choice-storeys",
};
const CLASSES: Message = Message {
    message_id: "ab-ifc-choice-classes",
};
const ROW: Message = Message {
    message_id: "ab-ifc-choice-row",
};
const USUAL: Message = Message {
    message_id: "ab-ifc-choice-usual",
};
const NOTHING: Message = Message {
    message_id: "ab-ifc-choice-nothing",
};
const AS_IS: Message = Message {
    message_id: "ab-ifc-choice-as-is",
};
const WALL: Message = Message {
    message_id: "ab-ifc-choice-wall",
};
const FLOOR: Message = Message {
    message_id: "ab-ifc-choice-floor",
};
const CEILING: Message = Message {
    message_id: "ab-ifc-choice-ceiling",
};
const KEEP: Message = Message {
    message_id: "ab-ifc-choice-keep",
};
const IMPORT: Message = Message {
    message_id: "ab-ifc-choice-import",
};
const IMPORT_HINT: Message = Message {
    message_id: "ab-ifc-choice-import-hint",
};
const NOTE: Message = Message {
    message_id: "ab-ifc-choice-note",
};

/// What a class can become; the first two are for every class.
const CHOICES: [(Option<Becomes>, &Message); 6] = [
    (None, &USUAL),
    (Some(Becomes::Nothing), &NOTHING),
    (Some(Becomes::AsIs), &AS_IS),
    (Some(Becomes::Wall), &WALL),
    (Some(Becomes::Floor), &FLOOR),
    (Some(Becomes::Ceiling), &CEILING),
];

type Class = (String, Option<String>);

struct Window {
    open: bool,
    held: Option<Contents>,
    /// Whether each storey is taken.
    storeys: Vec<bool>,
    /// The rules stay for the next file.
    rules: BTreeMap<Class, Becomes>,
    keep: bool,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            held: None,
            storeys: Vec::new(),
            rules: BTreeMap::new(),
            keep: true,
        })
    };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// Takes what a file holds, as its query gave it.
pub fn take(value: &serde_json::Value) {
    if let Ok(held) = serde_json::from_value::<Contents>(value.clone()) {
        WINDOW.with_borrow_mut(|w| {
            w.open = true;
            w.storeys = vec![true; held.storeys.len()];
            w.held = Some(held);
        });
    }
}

/// Draws the window while it is open.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        if cx.tab.is_none() {
            w.open = false;
            return;
        }
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-ifc-choice"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 18.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                if ui.button(say.text(&OPEN)).clicked() {
                    made = Some(Action::Start(Intent::new(IFC_CONTENTS)));
                }
                tall(ui, |ui| made = body(ui, w, &say).or(made.take()));
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn body(ui: &mut Ui, w: &mut Window, say: &Say<'_>) -> Option<Action> {
    let Some(held) = &w.held else {
        kit::note(ui, &say.text(&NONE));
        return None;
    };
    let file = std::path::Path::new(&held.path).file_name();
    let file = file.map_or_else(String::new, |f| f.to_string_lossy().into_owned());
    ui.strong(format!("{file} ({})", held.schema));
    kit::fold(
        ui,
        "ab-ifc-choice-storeys",
        &say.text(&STOREYS),
        true,
        |ui| {
            for (storey, taken) in held.storeys.iter().zip(&mut w.storeys) {
                let text = format!("{} ({} m)", storey.name, say.number(storey.elevation, 2));
                ui.checkbox(taken, text);
            }
        },
    );
    kit::fold(
        ui,
        "ab-ifc-choice-classes",
        &say.text(&CLASSES),
        true,
        |ui| {
            for c in &held.classes {
                let key = (c.class.clone(), c.predefined_type.clone());
                let class = match &c.predefined_type {
                    Some(p) => format!("{} · {p}", c.class),
                    None => c.class.clone(),
                };
                let words = [("class", class), ("count", c.count.to_string())];
                ui.label(say.with(&ROW, &words));
                let mut now = w.rules.get(&key).copied();
                let name = CHOICES.iter().find(|r| r.0 == now).map_or(&USUAL, |r| r.1);
                let offered = if c.element { CHOICES.len() } else { 2 };
                kit::combo(("ab-ifc-choice", &key))
                    .selected_text(say.text(name))
                    .show_ui(ui, |ui| {
                        for (becomes, name) in CHOICES.iter().take(offered) {
                            ui.selectable_value(&mut now, *becomes, say.text(name));
                        }
                    });
                match now {
                    Some(becomes) => w.rules.insert(key, becomes),
                    None => w.rules.remove(&key),
                };
            }
        },
    );
    ui.checkbox(&mut w.keep, say.text(&KEEP));
    let some = held.storeys.is_empty() || w.storeys.contains(&true);
    let import = kit::primary(ui, &say.text(&IMPORT), some)
        .on_hover_text(say.text(&IMPORT_HINT))
        .clicked();
    kit::note(ui, &say.text(&NOTE));
    import.then(|| {
        let rules: Vec<serde_json::Value> = held
            .classes
            .iter()
            .filter_map(|c| {
                let key = (c.class.clone(), c.predefined_type.clone());
                let becomes = w.rules.get(&key)?;
                Some(serde_json::json!({
                    "class": c.class, "predefined_type": c.predefined_type, "becomes": becomes,
                }))
            })
            .collect();
        let intent = Intent::new(IMPORT_IFC)
            .with("path", held.path.as_str())
            .with("keep_source", w.keep)
            .with("rules", rules);
        // All storeys taken is no choice, so elements outside of them come too.
        let all = w.storeys.iter().all(|s| *s);
        let taken = held.storeys.iter().zip(&w.storeys).filter(|(_, t)| **t);
        let taken: Vec<String> = taken.map(|(s, _)| s.id.clone()).collect();
        Action::Start(if all {
            intent
        } else {
            intent.with("storeys", taken)
        })
    })
}
