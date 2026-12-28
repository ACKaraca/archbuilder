//! The window that numbers rooms, doors, columns and other elements: in the order they lie in the
//! plan, or along a line whose points are clicked through them.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, DragValue, Ui, Vec2};
use archbuilder_commands::numbering::{Numbered, RENUMBER, RENUMBER_ALONG, sound};
use archbuilder_model::{spatial, types, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-numbering-title",
};
const KIND: Message = Message {
    message_id: "ab-numbering-kind",
};
const STOREY: Message = Message {
    message_id: "ab-numbering-storey",
};
const EVERY_STOREY: Message = Message {
    message_id: "ab-numbering-every-storey",
};
const PATTERN: Message = Message {
    message_id: "ab-numbering-pattern",
};
const PLACES: Message = Message {
    message_id: "ab-numbering-places",
};
const UNSOUND: Message = Message {
    message_id: "ab-numbering-unsound",
};
const START: Message = Message {
    message_id: "ab-numbering-start",
};
const STEP: Message = Message {
    message_id: "ab-numbering-step",
};
const DIGITS: Message = Message {
    message_id: "ab-numbering-digits",
};
const ORDER: Message = Message {
    message_id: "ab-numbering-order",
};
const RUN: Message = Message {
    message_id: "ab-numbering-run",
};
const RUN_SELECTED: Message = Message {
    message_id: "ab-numbering-run-selected",
};
const ALONG: Message = Message {
    message_id: "ab-numbering-along",
};
const ALONG_HINT: Message = Message {
    message_id: "ab-numbering-along-hint",
};
const ORDERS: [(&str, Message); 3] = [
    (
        "rows",
        Message {
            message_id: "ab-numbering-rows",
        },
    ),
    (
        "columns",
        Message {
            message_id: "ab-numbering-columns",
        },
    ),
    (
        "around",
        Message {
            message_id: "ab-numbering-around",
        },
    ),
];
/// The kinds with their word in the parameters.
const KINDS: [(&str, Numbered); 8] = [
    ("rooms", Numbered::Rooms),
    ("doors", Numbered::Doors),
    ("windows", Numbered::Windows),
    ("columns", Numbered::Columns),
    ("beams", Numbered::Beams),
    ("foundations", Numbered::Foundations),
    ("walls", Numbered::Walls),
    ("components", Numbered::Components),
];

struct Window {
    open: bool,
    /// The place in [`KINDS`].
    kind: usize,
    storey: Option<ObjectId>,
    pattern: String,
    start: u32,
    step: u32,
    digits: u8,
    /// The place in [`ORDERS`].
    order: usize,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        kind: 0,
        storey: None,
        pattern: "{level}{n}".to_owned(),
        start: 1,
        step: 1,
        digits: 2,
        order: 0,
    });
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
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let storeys: Vec<(ObjectId, String)> = spatial::objects(&snapshot, types::STOREY)
            .iter()
            .map(|s| {
                let name = types::text(&s.values, types::storey::NAME).unwrap_or_default();
                (s.id, name.to_owned())
            })
            .collect();
        if w.storey
            .is_some_and(|s| storeys.iter().all(|(id, _)| *id != s))
        {
            w.storey = None;
        }
        let selected: Vec<String> = cx.view.as_ref().map_or_else(Vec::new, |v| {
            let key = KINDS.get(w.kind).map(|(_, k)| k.key());
            v.selection()
                .iter()
                .filter(|id| spatial::type_of(&snapshot, **id).as_deref() == key)
                .map(ToString::to_string)
                .collect()
        });
        let mut started = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-numbering"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 13.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                form(ui, w, &storeys, &say);
                started = buttons(ui, w, &selected, &say);
            });
        w.open = stays;
        cx.actions.extend(started.map(Action::Start));
    });
}

fn form(ui: &mut Ui, w: &mut Window, storeys: &[(ObjectId, String)], say: &Say<'_>) {
    let kind = |(word, kind): &(&str, Numbered)| {
        crate::properties::kind_message(kind.key())
            .map_or_else(|| (*word).to_owned(), |id| (say.message)(id, &[]))
    };
    kit::field(ui, &say.text(&KIND), |ui, _| {
        kit::combo("numbering-kind")
            .selected_text(KINDS.get(w.kind).map(kind).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (at, k) in KINDS.iter().enumerate() {
                    ui.selectable_value(&mut w.kind, at, kind(k));
                }
            });
    });
    kit::field(ui, &say.text(&STOREY), |ui, _| {
        let every = say.text(&EVERY_STOREY);
        let shown = storeys
            .iter()
            .find(|(id, _)| Some(*id) == w.storey)
            .map_or_else(|| every.clone(), |(_, name)| name.clone());
        kit::combo("numbering-storey")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut w.storey, None, every);
                for (id, name) in storeys {
                    ui.selectable_value(&mut w.storey, Some(*id), name);
                }
            });
    });
    kit::field(ui, &say.text(&PATTERN), |ui, label| {
        ui.add(kit::edit(&mut w.pattern).char_limit(100))
            .labelled_by(label);
    });
    kit::note(ui, &say.text(&PLACES));
    kit::field(ui, &say.text(&START), |ui, label| {
        ui.add(DragValue::new(&mut w.start).range(0..=1_000_000).speed(0.1))
            .labelled_by(label);
    });
    kit::field(ui, &say.text(&STEP), |ui, label| {
        ui.add(DragValue::new(&mut w.step).range(1..=1000).speed(0.1))
            .labelled_by(label);
    });
    kit::field(ui, &say.text(&DIGITS), |ui, label| {
        ui.add(DragValue::new(&mut w.digits).range(1..=9).speed(0.05))
            .labelled_by(label);
    });
    kit::field(ui, &say.text(&ORDER), |ui, _| {
        kit::combo("numbering-order")
            .selected_text(
                ORDERS
                    .get(w.order)
                    .map(|(_, m)| say.text(m))
                    .unwrap_or_default(),
            )
            .show_ui(ui, |ui| {
                for (at, (_, name)) in ORDERS.iter().enumerate() {
                    ui.selectable_value(&mut w.order, at, say.text(name));
                }
            });
    });
}

/// The buttons that number everything, only what is selected, or along a line.
fn buttons(ui: &mut Ui, w: &Window, selected: &[String], say: &Say<'_>) -> Option<Intent> {
    let sound = sound(w.pattern.trim());
    if !sound {
        kit::note(ui, &say.text(&UNSOUND));
    }
    let with = |command: &'static str| {
        let word = KINDS.get(w.kind).map_or("rooms", |(word, _)| *word);
        let intent = Intent::new(command)
            .with("kind", word)
            .with("pattern", w.pattern.trim())
            .with("start", w.start)
            .with("step", w.step)
            .with("digits", w.digits);
        match w.storey {
            Some(storey) => intent.with("storey", storey.to_string()),
            None => intent,
        }
    };
    let order = ORDERS.get(w.order).map_or("rows", |(word, _)| *word);
    let mut started = None;
    ui.horizontal_wrapped(|ui| {
        let (name, enabled) = if selected.is_empty() {
            (say.text(&RUN), sound)
        } else {
            let count = [("count", selected.len().to_string())];
            (say.with(&RUN_SELECTED, &count), sound)
        };
        if kit::primary(ui, &name, enabled).clicked() {
            let intent = with(RENUMBER).with("order", order);
            started = Some(if selected.is_empty() {
                // Every element of the kind, whatever else is selected.
                intent
            } else {
                intent.with("elements", selected.to_vec())
            });
        }
        if ui
            .add_enabled(sound, egui::Button::new(say.text(&ALONG)))
            .on_hover_text(say.text(&ALONG_HINT))
            .clicked()
        {
            started = Some(with(RENUMBER_ALONG));
        }
    });
    started
}
