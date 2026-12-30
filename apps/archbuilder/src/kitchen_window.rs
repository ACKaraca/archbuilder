//! The window that puts a fitted kitchen along the walls of the selected room.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::kitchen::KITCHEN_LAY_OUT;
use archbuilder_commands::room_sheet::ROOM_DRAW_SHEET;
use archbuilder_model::types::ROOM;
use archbuilder_model::{spatial, types, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-kitchen-title",
};
const SELECT: Message = Message {
    message_id: "ab-kitchen-select",
};
const ROOM_NAME: Message = Message {
    message_id: "ab-kitchen-room",
};
const REFRIGERATOR: Message = Message {
    message_id: "ab-kitchen-refrigerator",
};
const DISHWASHER: Message = Message {
    message_id: "ab-kitchen-dishwasher",
};
const TALL_OVEN: Message = Message {
    message_id: "ab-kitchen-tall-oven",
};
const WALL_CABINETS: Message = Message {
    message_id: "ab-kitchen-wall-cabinets",
};
const ISLAND: Message = Message {
    message_id: "ab-kitchen-island",
};
const HOOD_DUCT: Message = Message {
    message_id: "ab-kitchen-hood-duct",
};
const HOOD_HINT: Message = Message {
    message_id: "ab-kitchen-hood-hint",
};
const APPLY: Message = Message {
    message_id: "ab-kitchen-apply",
};
const SHEET: Message = Message {
    message_id: "ab-kitchen-sheet",
};
const REPLACES: Message = Message {
    message_id: "ab-kitchen-replaces",
};

/// The shapes with their names in the command.
const SHAPES: [(&str, Message); 6] = [
    (
        "auto",
        Message {
            message_id: "ab-kitchen-auto",
        },
    ),
    (
        "line",
        Message {
            message_id: "ab-kitchen-line",
        },
    ),
    (
        "corner",
        Message {
            message_id: "ab-kitchen-corner",
        },
    ),
    (
        "two_corners",
        Message {
            message_id: "ab-kitchen-two-corners",
        },
    ),
    (
        "facing",
        Message {
            message_id: "ab-kitchen-facing",
        },
    ),
    (
        "facing_corner",
        Message {
            message_id: "ab-kitchen-facing-corner",
        },
    ),
];

struct Window {
    open: bool,
    /// The room the units go in.
    room: Option<ObjectId>,
    /// The room selected last in the view.
    selected: Option<ObjectId>,
    shape: &'static str,
    /// The refrigerator, the dishwasher, the tall oven, the wall cabinets, the
    /// island and the duct of the hood.
    wishes: [bool; 6],
}

impl Window {
    const fn new() -> Self {
        Self {
            open: false,
            room: None,
            selected: None,
            shape: "auto",
            wishes: [true, true, false, true, false, true],
        }
    }
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window::new()) };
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
            *w = Window::new();
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let is = |id: &ObjectId| spatial::type_of(&snapshot, *id).as_deref() == Some(ROOM);
        let selected = cx
            .view
            .as_ref()
            .and_then(|v| v.selection().iter().copied().find(is));
        // The room stays chosen when the new units are selected.
        w.room = w.room.filter(is);
        if selected.is_some() && selected != w.selected {
            w.room = selected;
        }
        w.selected = selected;
        let mut rooms: Vec<(ObjectId, String)> = spatial::objects(&snapshot, ROOM)
            .iter()
            .map(|o| {
                let text = |at| types::text(&o.values, at).unwrap_or_default();
                let name = format!("{} {}", text(types::room::NUMBER), text(types::room::NAME));
                (o.id, name.trim().to_owned())
            })
            .collect();
        rooms.sort_by(|a, b| a.1.cmp(&b.1));
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-kitchen"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| made = form(ui, w, &rooms, &say));
        if !stays {
            *w = Window::new();
        }
        cx.actions.extend(made.map(Action::Intent));
    });
}

fn form(
    ui: &mut Ui,
    w: &mut Window,
    rooms: &[(ObjectId, String)],
    say: &Say<'_>,
) -> Option<Intent> {
    let chosen = rooms.iter().find(|(id, _)| w.room == Some(*id));
    let chosen = chosen.map_or_else(
        || say.text(&SELECT),
        |(_, name)| say.with(&ROOM_NAME, &[("name", name.clone())]),
    );
    egui::ComboBox::from_id_salt("ab-kitchen-room")
        .width(ui.available_width())
        .selected_text(chosen)
        .show_ui(ui, |ui| {
            for (id, name) in rooms {
                ui.selectable_value(&mut w.room, Some(*id), name);
            }
        });
    for (shape, label) in &SHAPES {
        ui.radio_value(&mut w.shape, *shape, say.text(label));
    }
    ui.separator();
    let labels = [
        &REFRIGERATOR,
        &DISHWASHER,
        &TALL_OVEN,
        &WALL_CABINETS,
        &ISLAND,
        &HOOD_DUCT,
    ];
    for (wish, label) in w.wishes.iter_mut().zip(labels) {
        let made = ui.checkbox(wish, say.text(label));
        if label.message_id == HOOD_DUCT.message_id {
            made.on_hover_text(say.text(&HOOD_HINT));
        }
    }
    let room = w.room.map(|id| id.to_string());
    let mut made = None;
    ui.horizontal(|ui| {
        if kit::primary(ui, &say.text(&APPLY), room.is_some()).clicked()
            && let Some(room) = &room
        {
            let [
                refrigerator,
                dishwasher,
                tall_oven,
                wall_cabinets,
                island,
                duct,
            ] = w.wishes;
            made = Some(
                Intent::new(KITCHEN_LAY_OUT)
                    .with("room", room.clone())
                    .with("shape", w.shape)
                    .with("refrigerator", refrigerator)
                    .with("dishwasher", dishwasher)
                    .with("tall_oven", tall_oven)
                    .with("wall_cabinets", wall_cabinets)
                    .with("island", island)
                    .with("hood_duct", duct && wall_cabinets),
            );
        }
        let sheet = egui::Button::new(say.text(&SHEET));
        if ui.add_enabled(room.is_some(), sheet).clicked()
            && let Some(room) = &room
        {
            made = Some(Intent::new(ROOM_DRAW_SHEET).with("rooms", vec![room.clone()]));
        }
    });
    kit::note(ui, &say.text(&REPLACES));
    made
}
