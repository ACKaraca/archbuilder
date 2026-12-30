//! The window of the radiators: the heat each room loses and what its radiators give at the
//! temperatures of the water, and the buttons that place the missing ones and join them to the
//! boiler.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::radiators::{RADIATOR_CONNECT, RADIATOR_LAY_OUT};
use archbuilder_model::radiators::{self, DROP_RANGE, FLOW_RANGE, RoomHeat, WINTER_RANGE, Water};
use archbuilder_model::units;

use crate::low_voltage_window::element;
use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-radiator-title",
};
const RUNNING: Message = Message {
    message_id: "ab-radiator-running",
};
const FAILED: Message = Message {
    message_id: "ab-radiator-failed",
};
const NONE: Message = Message {
    message_id: "ab-radiator-none",
};
const FLOW: Message = Message {
    message_id: "ab-radiator-flow",
};
const DROP: Message = Message {
    message_id: "ab-radiator-drop",
};
const WINTER: Message = Message {
    message_id: "ab-radiator-winter",
};
const SUM: Message = Message {
    message_id: "ab-radiator-sum",
};
const ROOM: Message = Message {
    message_id: "ab-radiator-room",
};
const ROOM_FLOOR: Message = Message {
    message_id: "ab-radiator-room-floor",
};
const ROOM_COLD: Message = Message {
    message_id: "ab-radiator-room-cold",
};
const LOOSE: Message = Message {
    message_id: "ab-radiator-loose",
};
const PLACE: Message = Message {
    message_id: "ab-radiator-place",
};
const PLACE_HINT: Message = Message {
    message_id: "ab-radiator-place-hint",
};
const CONNECT: Message = Message {
    message_id: "ab-radiator-connect",
};
const CONNECT_HINT: Message = Message {
    message_id: "ab-radiator-connect-hint",
};
const LIMITS: Message = Message {
    message_id: "ab-radiator-limits",
};

struct Window {
    open: bool,
    /// The temperatures typed, in °C, K and °C.
    water: Option<Water>,
    worked: Worked<Vec<RoomHeat>>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            water: None,
            worked: Worked::new(),
        })
    };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

fn rooms(snapshot: &Snapshot) -> Vec<RoomHeat> {
    radiators::report(snapshot, &Water::default())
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
        let selected: Vec<ObjectId> = cx
            .view
            .as_ref()
            .map_or_else(Vec::new, |v| v.selection().to_vec());
        let (mut started, mut done) = (Vec::new(), None);
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-radiators"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 18.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let water = w.water.get_or_insert_with(Water::default);
                number(ui, &say.text(&FLOW), &mut water.flow, FLOW_RANGE);
                number(ui, &say.text(&DROP), &mut water.drop, DROP_RANGE);
                number(ui, &say.text(&WINTER), &mut water.winter, WINTER_RANGE);
                let Some(found) = w.worked.follow(&snapshot, ui.ctx(), rooms) else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some(rooms) = found else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                let water = *water;
                let rooms: Vec<RoomHeat> = rooms.iter().map(|r| r.clone().with(&water)).collect();
                tall(ui, |ui| {
                    done = body(ui, &rooms, &water, &selected, &say, &mut started);
                });
            });
        w.open = stays;
        cx.actions.extend(started.into_iter().map(Action::Start));
        cx.actions.extend(done.map(Action::Intent));
    });
}

fn number(ui: &mut Ui, title: &str, value: &mut f64, range: (f64, f64)) {
    kit::field(ui, title, |ui, label| {
        let field = kit::number(value).range(range.0..=range.1).speed(1.0);
        ui.add(field.max_decimals(1)).labelled_by(label);
    });
}

fn body(
    ui: &mut Ui,
    rooms: &[RoomHeat],
    water: &Water,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) -> Option<Intent> {
    ui.separator();
    if rooms.is_empty() {
        kit::note(ui, &say.text(&NONE));
        return None;
    }
    let heated = || rooms.iter().filter(|r| !r.cold);
    let sum = [
        (
            "need",
            say.number(heated().map(|r| r.need).sum::<f64>() / 1000.0, 1),
        ),
        (
            "have",
            say.number(rooms.iter().map(|r| r.have).sum::<f64>() / 1000.0, 1),
        ),
    ];
    ui.strong(say.with(&SUM, &sum));
    let loose: usize = rooms.iter().map(|r| r.loose).sum();
    if loose > 0 {
        kit::muted(ui, say.with(&LOOSE, &[("count", loose.to_string())]));
    }
    for r in rooms {
        let words = [
            ("need", say.number(r.need, 0)),
            ("have", say.number(r.have, 0)),
            ("count", r.radiators.len().to_string()),
        ];
        let note = if r.floor {
            &ROOM_FLOOR
        } else if r.cold {
            &ROOM_COLD
        } else {
            &ROOM
        };
        let icon = (r.lacks() > 0.0).then_some("warnings");
        let note = say.with(note, &words);
        element(ui, (r.room, &r.name, &note), icon, selected, started);
    }
    ui.separator();
    let lacks = rooms.iter().any(|r| r.lacks() > 0.0);
    let mut done = None;
    if kit::primary(ui, &say.text(&PLACE), lacks)
        .on_hover_text(say.text(&PLACE_HINT))
        .clicked()
    {
        let intent = Intent::new(RADIATOR_LAY_OUT)
            .with("flow", water.flow)
            .with("drop", water.drop);
        done = Some(intent.with("winter", water.winter));
    }
    if kit::primary(ui, &say.text(&CONNECT), loose > 0)
        .on_hover_text(say.text(&CONNECT_HINT))
        .clicked()
    {
        done = Some(Intent::new(RADIATOR_CONNECT));
    }
    kit::note(ui, &say.text(&LIMITS));
    done
}
