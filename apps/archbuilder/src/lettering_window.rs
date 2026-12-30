//! The window of letters and signs: a text with its size, on a board and with an arrow, placed by
//! a click or given to the selected letters, and the signs beside the doors of the rooms.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::lettering::{LETTERING_CHANGE, LETTERING_PLACE, SIGN_EXPORT, SIGN_ROOMS};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-lettering-title",
};
const TEXT: Message = Message {
    message_id: "ab-lettering-text",
};
const HEIGHT: Message = Message {
    message_id: "ab-lettering-height",
};
const DEPTH: Message = Message {
    message_id: "ab-lettering-depth",
};
const BOARD: Message = Message {
    message_id: "ab-lettering-board",
};
const ARROW: Message = Message {
    message_id: "ab-lettering-arrow",
};
const NO_ARROW: Message = Message {
    message_id: "ab-lettering-no-arrow",
};
const LEFT: Message = Message {
    message_id: "ab-lettering-left",
};
const RIGHT: Message = Message {
    message_id: "ab-lettering-right",
};
const UP: Message = Message {
    message_id: "ab-lettering-up",
};
const DOWN: Message = Message {
    message_id: "ab-lettering-down",
};
const PLACE: Message = Message {
    message_id: "ab-lettering-place",
};
const PLACE_HINT: Message = Message {
    message_id: "ab-lettering-place-hint",
};
const CHANGE: Message = Message {
    message_id: "ab-lettering-change",
};
const CHANGE_HINT: Message = Message {
    message_id: "ab-lettering-change-hint",
};
const ROOMS: Message = Message {
    message_id: "ab-lettering-rooms",
};
const ROOMS_HINT: Message = Message {
    message_id: "ab-lettering-rooms-hint",
};

const LIST: Message = Message {
    message_id: "ab-lettering-list",
};
const LIST_HINT: Message = Message {
    message_id: "ab-lettering-list-hint",
};

/// The arrows with their names in the command; the first is none.
const ARROWS: [(&str, &Message); 5] = [
    ("", &NO_ARROW),
    ("left", &LEFT),
    ("right", &RIGHT),
    ("up", &UP),
    ("down", &DOWN),
];

struct Window {
    open: bool,
    text: String,
    height: f64,
    depth: f64,
    board: bool,
    arrow: usize,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            text: String::new(),
            height: 0.3,
            depth: 0.03,
            board: false,
            arrow: 0,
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
        if cx.tab.is_none() {
            w.open = false;
            return;
        }
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let chosen = cx.view.as_ref().is_some_and(|v| !v.selection().is_empty());
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-lettering"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| made = body(ui, w, chosen, &say));
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn number(ui: &mut Ui, title: &str, value: &mut f64, range: (f64, f64), speed: f64) {
    kit::field(ui, title, |ui, label| {
        let field = kit::number(value).range(range.0..=range.1).speed(speed);
        ui.add(field.max_decimals(3)).labelled_by(label);
    });
}

fn body(ui: &mut Ui, w: &mut Window, chosen: bool, say: &Say<'_>) -> Option<Action> {
    kit::field(ui, &say.text(&TEXT), |ui, label| {
        let field = egui::TextEdit::multiline(&mut w.text)
            .desired_rows(2)
            .char_limit(100);
        ui.add(field).labelled_by(label);
    });
    number(ui, &say.text(&HEIGHT), &mut w.height, (0.01, 20.0), 0.01);
    number(ui, &say.text(&DEPTH), &mut w.depth, (0.001, 10.0), 0.002);
    ui.checkbox(&mut w.board, say.text(&BOARD));
    kit::field(ui, &say.text(&ARROW), |ui, label| {
        let now = ARROWS.get(w.arrow).map_or(&NO_ARROW, |a| a.1);
        kit::combo("ab-lettering-arrow")
            .selected_text(say.text(now))
            .show_ui(ui, |ui| {
                for (k, (_, name)) in ARROWS.iter().enumerate() {
                    ui.selectable_value(&mut w.arrow, k, say.text(name));
                }
            })
            .response
            .labelled_by(label);
    });
    let written = !w.text.trim().is_empty();
    let place = kit::primary(ui, &say.text(&PLACE), written)
        .on_hover_text(say.text(&PLACE_HINT))
        .clicked();
    let change = ui
        .add_enabled(written && chosen, egui::Button::new(say.text(&CHANGE)))
        .on_hover_text(say.text(&CHANGE_HINT))
        .clicked();
    ui.separator();
    let rooms = ui
        .button(say.text(&ROOMS))
        .on_hover_text(say.text(&ROOMS_HINT))
        .clicked();
    let list = ui
        .button(say.text(&LIST))
        .on_hover_text(say.text(&LIST_HINT))
        .clicked();
    let with = |id: &str| {
        Intent::new(id)
            .with("text", w.text.trim_end())
            .with("height", w.height)
            .with("depth", w.depth)
            .with("board", w.board)
    };
    if place {
        let intent = with(LETTERING_PLACE);
        Some(Action::Start(match ARROWS.get(w.arrow) {
            Some((arrow, _)) if !arrow.is_empty() => intent.with("arrow", *arrow),
            _ => intent,
        }))
    } else if change {
        let arrow = ARROWS.get(w.arrow).map_or("", |a| a.0);
        let arrow = if arrow.is_empty() { "none" } else { arrow };
        Some(Action::Intent(with(LETTERING_CHANGE).with("arrow", arrow)))
    } else if list {
        Some(Action::Intent(Intent::new(SIGN_EXPORT)))
    } else {
        rooms.then(|| Action::Intent(Intent::new(SIGN_ROOMS)))
    }
}
