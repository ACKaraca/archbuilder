//! The window of the plant room: what is asked of it, the store of water with its booster set and
//! the central heating it gives, and the button that sets the machines out in a room.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::plant_room::PLANT_PLACE;
use archbuilder_model::plant_room::{Basis, Heating, Plant, Wanted, Water};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-plant-title",
};
const RUNNING: Message = Message {
    message_id: "ab-plant-running",
};
const FAILED: Message = Message {
    message_id: "ab-plant-failed",
};
const NO_ROOM: Message = Message {
    message_id: "ab-plant-no-room",
};
const ROOM: Message = Message {
    message_id: "ab-plant-room",
};
const PEOPLE: Message = Message {
    message_id: "ab-plant-people",
};
const PEOPLE_HINT: Message = Message {
    message_id: "ab-plant-people-hint",
};
const WATER: Message = Message {
    message_id: "ab-plant-water",
};
const LITERS: Message = Message {
    message_id: "ab-plant-liters",
};
const DAYS: Message = Message {
    message_id: "ab-plant-days",
};
const PRESSURE: Message = Message {
    message_id: "ab-plant-pressure",
};
const WATER_NEED: Message = Message {
    message_id: "ab-plant-water-need",
};
const WATER_SET: Message = Message {
    message_id: "ab-plant-water-set",
};
const HEATING: Message = Message {
    message_id: "ab-plant-heating",
};
const HOT: Message = Message {
    message_id: "ab-plant-hot",
};
const WINTER: Message = Message {
    message_id: "ab-plant-winter",
};
const HEAT_NEED: Message = Message {
    message_id: "ab-plant-heat-need",
};
const HEAT_STORE: Message = Message {
    message_id: "ab-plant-heat-store",
};
const HEAT_AIR: Message = Message {
    message_id: "ab-plant-heat-air",
};
const PLACE: Message = Message {
    message_id: "ab-plant-place",
};
const PIPES: Message = Message {
    message_id: "ab-plant-pipes",
};
const FITTINGS: Message = Message {
    message_id: "ab-plant-fittings",
};
const CHIMNEY: Message = Message {
    message_id: "ab-plant-chimney",
};
const CHIMNEY_HINT: Message = Message {
    message_id: "ab-plant-chimney-hint",
};
const PLACE_HINT: Message = Message {
    message_id: "ab-plant-place-hint",
};
const LIMITS: Message = Message {
    message_id: "ab-plant-limits",
};

struct Window {
    open: bool,
    wanted: Wanted,
    /// The people typed; zero takes those the rooms tell.
    people: f64,
    room: Option<ObjectId>,
    /// Whether the machines are joined with pipes.
    pipes: bool,
    /// Whether these get their valves, pumps and insulation.
    fittings: bool,
    /// Whether the boilers get a chimney.
    chimney: bool,
    worked: Worked<Basis>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        wanted: Wanted::default(),
        people: 0.0,
        room: None,
        pipes: true,
        fittings: true,
        chimney: true,
        worked: Worked::new(),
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
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-plant-room"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 17.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let Window {
                    wanted,
                    people,
                    room,
                    pipes,
                    fittings,
                    chimney,
                    worked,
                    ..
                } = w;
                let Some(done) = worked.follow(&snapshot, ui.ctx(), Basis::of) else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some(basis) = done else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                tall(ui, |ui| {
                    made = body(
                        ui,
                        basis,
                        (wanted, people, room),
                        [pipes, fittings, chimney],
                        &say,
                    );
                });
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn number(ui: &mut Ui, title: &str, value: &mut f64, range: (f64, f64), speed: f64) {
    kit::field(ui, title, |ui, label| {
        let field = kit::number(value).range(range.0..=range.1).speed(speed);
        ui.add(field.max_decimals(1)).labelled_by(label);
    });
}

fn body(
    ui: &mut Ui,
    basis: &Basis,
    (wanted, people, room): (&mut Wanted, &mut f64, &mut Option<ObjectId>),
    more: [&mut bool; 3],
    say: &Say<'_>,
) -> Option<Action> {
    let chosen = basis
        .rooms
        .iter()
        .find(|(_, r)| Some(r.id) == *room)
        .or(basis.rooms.first())
        .map(|(_, r)| r);
    kit::field(ui, &say.text(&ROOM), |ui, label| {
        kit::combo("ab-plant-room")
            .selected_text(chosen.map_or("", |r| r.room.name.as_str()))
            .show_ui(ui, |ui| {
                for (_, r) in &basis.rooms {
                    let on = chosen.is_some_and(|c| c.id == r.id);
                    if ui.selectable_label(on, &r.room.name).clicked() {
                        *room = Some(r.id);
                    }
                }
            })
            .response
            .labelled_by(label);
    });
    if chosen.is_none() {
        kit::note(ui, &say.text(&NO_ROOM));
    }
    number(ui, &say.text(&PEOPLE), people, (0.0, 100_000.0), 1.0);
    wanted.people = (*people > 0.0).then_some(*people);
    let plant = basis.plant(chosen, wanted);
    let counted = [
        ("people", say.number(plant.people, 0)),
        ("dwellings", plant.dwellings.to_string()),
        ("height", say.number(plant.height, 1)),
    ];
    kit::muted(ui, say.with(&PEOPLE_HINT, &counted));
    ui.separator();
    ui.checkbox(&mut wanted.water, say.text(&WATER));
    if wanted.water {
        number(
            ui,
            &say.text(&LITERS),
            &mut wanted.liters,
            (10.0, 1000.0),
            5.0,
        );
        wanted.hot = wanted.hot.min(wanted.liters);
        number(ui, &say.text(&DAYS), &mut wanted.days, (0.1, 10.0), 0.1);
        number(
            ui,
            &say.text(&PRESSURE),
            &mut wanted.pressure,
            (5.0, 50.0),
            1.0,
        );
        if let Some(water) = &plant.water {
            water_figures(ui, water, say);
        }
    }
    ui.separator();
    ui.checkbox(&mut wanted.heating, say.text(&HEATING));
    if wanted.heating {
        let most = wanted.liters;
        number(ui, &say.text(&HOT), &mut wanted.hot, (0.0, most), 1.0);
        number(
            ui,
            &say.text(&WINTER),
            &mut wanted.winter,
            (-50.0, 15.0),
            1.0,
        );
        if let Some(heating) = &plant.heating {
            heating_figures(ui, heating, say);
        }
    }
    ui.separator();
    let made = place(ui, chosen.map(|r| r.id), wanted, &plant, more, say);
    kit::note(ui, &say.text(&LIMITS));
    made
}

fn water_figures(ui: &mut Ui, w: &Water, say: &Say<'_>) {
    let need = [
        ("daily", say.number(w.daily, 1)),
        ("store", say.number(w.store, 1)),
    ];
    ui.strong(say.with(&WATER_NEED, &need));
    let set = [
        ("flow", say.number(w.flow, 1)),
        ("low", say.number(w.head[0], 0)),
        ("high", say.number(w.head[1], 0)),
        ("pumps", w.pumps.to_string()),
        ("power", say.number(w.power, 1)),
        ("vessel", say.number(w.vessel, 0)),
    ];
    ui.label(say.with(&WATER_SET, &set));
}

fn heating_figures(ui: &mut Ui, h: &Heating, say: &Say<'_>) {
    let need = [
        ("power", say.number(h.power(), 0)),
        ("rooms", say.number(h.rooms, 0)),
        ("water", say.number(h.water, 0)),
        ("boilers", h.boilers.to_string()),
        ("gas", say.number(h.gas(), 1)),
    ];
    ui.strong(say.with(&HEAT_NEED, &need));
    let store = [
        ("store", say.number(h.store, 0)),
        ("vessel", say.number(h.vessel, 0)),
        ("first", say.number(h.bar[0], 1)),
        ("valve", say.number(h.bar[1], 1)),
    ];
    ui.label(say.with(&HEAT_STORE, &store));
    let air = [
        ("below", say.number(h.air[0], 0)),
        ("above", say.number(h.air[1], 0)),
    ];
    ui.label(say.with(&HEAT_AIR, &air));
}

fn place(
    ui: &mut Ui,
    room: Option<ObjectId>,
    wanted: &Wanted,
    plant: &Plant,
    [pipes, fittings, chimney]: [&mut bool; 3],
    say: &Say<'_>,
) -> Option<Action> {
    ui.checkbox(pipes, say.text(&PIPES));
    ui.add_enabled(*pipes, egui::Checkbox::new(fittings, say.text(&FITTINGS)));
    ui.add_enabled(
        plant.heating.is_some(),
        egui::Checkbox::new(chimney, say.text(&CHIMNEY)),
    )
    .on_hover_text(say.text(&CHIMNEY_HINT));
    let some = plant.water.is_some() || plant.heating.is_some();
    let clicked = kit::primary(ui, &say.text(&PLACE), some && room.is_some())
        .on_hover_text(say.text(&PLACE_HINT))
        .clicked();
    let room = room.filter(|_| clicked)?;
    let mut intent = Intent::new(PLANT_PLACE)
        .with("room", room.to_string())
        .with("liters", wanted.liters)
        .with("hot", wanted.hot)
        .with("days", wanted.days)
        .with("pressure", wanted.pressure)
        .with("winter", wanted.winter)
        .with("water", wanted.water)
        .with("heating", wanted.heating)
        .with("pipes", *pipes)
        .with("fittings", *fittings)
        .with("chimney", *chimney);
    if let Some(people) = wanted.people {
        intent = intent.with("people", people);
    }
    Some(Action::Intent(intent))
}
