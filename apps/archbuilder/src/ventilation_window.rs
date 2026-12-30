//! The window of the ventilation: the outside air each room needs against what its terminals
//! bring and take, and the buttons that hang the missing ones and lay their ducts.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::ventilation::{GARAGE_LAY_OUT, VENTILATION_CONNECT, VENTILATION_LAY_OUT};
use archbuilder_model::garage_air::{self, CHANGES, CHANGES_RANGE, Garage, Rule};
use archbuilder_model::units;
use archbuilder_model::ventilation::{self, MOST, Part, Rates, RoomAir};

use crate::low_voltage_window::element;
use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-ventilation-title",
};
const RUNNING: Message = Message {
    message_id: "ab-ventilation-running",
};
const FAILED: Message = Message {
    message_id: "ab-ventilation-failed",
};
const NONE: Message = Message {
    message_id: "ab-ventilation-none",
};
const PERSON: Message = Message {
    message_id: "ab-ventilation-person",
};
const AREA: Message = Message {
    message_id: "ab-ventilation-area",
};
const KITCHEN: Message = Message {
    message_id: "ab-ventilation-kitchen",
};
const WET: Message = Message {
    message_id: "ab-ventilation-wet",
};
const SUM: Message = Message {
    message_id: "ab-ventilation-sum",
};
const ROOM: Message = Message {
    message_id: "ab-ventilation-room",
};
const PASSAGE: Message = Message {
    message_id: "ab-ventilation-passage",
};
const LOOSE: Message = Message {
    message_id: "ab-ventilation-loose",
};
const PLACE: Message = Message {
    message_id: "ab-ventilation-place",
};
const PLACE_HINT: Message = Message {
    message_id: "ab-ventilation-place-hint",
};
const CONNECT: Message = Message {
    message_id: "ab-ventilation-connect",
};
const CONNECT_HINT: Message = Message {
    message_id: "ab-ventilation-connect-hint",
};
const LIMITS: Message = Message {
    message_id: "ab-ventilation-limits",
};

const GARAGES: Message = Message {
    message_id: "ab-garage-air",
};
const GARAGE_NONE: Message = Message {
    message_id: "ab-garage-air-none",
};
const GARAGE_CHANGES: Message = Message {
    message_id: "ab-garage-air-changes",
};
const GARAGE_RULE: Message = Message {
    message_id: "ab-garage-air-rule",
};
const GARAGE_2007: Message = Message {
    message_id: "ab-garage-air-2007",
};
const GARAGE_2026: Message = Message {
    message_id: "ab-garage-air-2026",
};
const GARAGE_DAILY: Message = Message {
    message_id: "ab-garage-air-daily",
};
const GARAGE_SMOKE: Message = Message {
    message_id: "ab-garage-air-smoke",
};
const GARAGE_PLACE: Message = Message {
    message_id: "ab-garage-air-place",
};
const GARAGE_PLACE_HINT: Message = Message {
    message_id: "ab-garage-air-place-hint",
};
const GARAGE_LIMITS: Message = Message {
    message_id: "ab-garage-air-limits",
};

struct Window {
    open: bool,
    /// The figures typed, in cubic meters an hour.
    rates: Option<Rates>,
    worked: Worked<(Vec<RoomAir>, Vec<Garage>)>,
    /// The changes an hour and the rules of car parks.
    garage: (f64, Rule),
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            rates: None,
            worked: Worked::new(),
            garage: (CHANGES, Rule::Of2007),
        })
    };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

fn rooms(snapshot: &Snapshot) -> (Vec<RoomAir>, Vec<Garage>) {
    let rooms = ventilation::report(snapshot, &Rates::default());
    (rooms, garage_air::garages(snapshot))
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
            .id(egui::Id::unique("ab-ventilation"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 18.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let rates = w.rates.get_or_insert_with(Rates::default);
                for (title, value) in [
                    (&PERSON, &mut rates.person),
                    (&AREA, &mut rates.area),
                    (&KITCHEN, &mut rates.kitchen),
                    (&WET, &mut rates.wet),
                ] {
                    number(ui, &say.text(title), value, (0.0, MOST));
                }
                let Some(found) = w.worked.follow(&snapshot, ui.ctx(), rooms) else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some((rooms, parks)) = found else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                let garage = &mut w.garage;
                let rates = *rates;
                let rooms = ventilation::balanced(rooms.clone(), &rates);
                tall(ui, |ui| {
                    done = body(ui, &rooms, &rates, &selected, &say, &mut started);
                    ui.separator();
                    let more = garages(ui, parks, garage, &selected, &say, &mut started);
                    done = done.take().or(more);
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
    rooms: &[RoomAir],
    rates: &Rates,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) -> Option<Intent> {
    ui.separator();
    if rooms.is_empty() {
        kit::note(ui, &say.text(&NONE));
        return None;
    }
    let air = |v: f64| say.number(v, 0);
    let sum = [
        ("need", air(rooms.iter().map(|r| r.supply).sum())),
        ("have", air(rooms.iter().map(|r| r.supplied).sum())),
    ];
    ui.strong(say.with(&SUM, &sum));
    let loose: usize = rooms.iter().map(|r| r.loose).sum();
    if loose > 0 {
        kit::muted(ui, say.with(&LOOSE, &[("count", loose.to_string())]));
    }
    let lacks = |r: &RoomAir| r.lacks().iter().any(|v| *v > 0.0);
    for r in rooms {
        let note = if r.part == Part::Passage {
            say.text(&PASSAGE)
        } else {
            let words = [
                ("supply", air(r.supply)),
                ("supplied", air(r.supplied)),
                ("extract", air(r.extract)),
                ("extracted", air(r.extracted)),
                ("changes", say.number(r.changes(), 1)),
            ];
            say.with(&ROOM, &words)
        };
        let icon = lacks(r).then_some("warnings");
        element(ui, (r.room, &r.name, &note), icon, selected, started);
    }
    ui.separator();
    let mut done = None;
    if kit::primary(ui, &say.text(&PLACE), rooms.iter().any(lacks))
        .on_hover_text(say.text(&PLACE_HINT))
        .clicked()
    {
        let intent = Intent::new(VENTILATION_LAY_OUT)
            .with("person", rates.person)
            .with("area", rates.area)
            .with("kitchen", rates.kitchen);
        done = Some(intent.with("wet", rates.wet));
    }
    if kit::primary(ui, &say.text(&CONNECT), loose > 0)
        .on_hover_text(say.text(&CONNECT_HINT))
        .clicked()
    {
        done = Some(Intent::new(VENTILATION_CONNECT));
    }
    kit::note(ui, &say.text(&LIMITS));
    done
}

/// The car parks, whose fans have nothing to do with the rest of the building.
fn garages(
    ui: &mut Ui,
    parks: &[Garage],
    (changes, rule): &mut (f64, Rule),
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) -> Option<Intent> {
    let mut done = None;
    kit::fold(
        ui,
        "ventilation-garages",
        &say.text(&GARAGES),
        false,
        |ui| {
            number(ui, &say.text(&GARAGE_CHANGES), changes, CHANGES_RANGE);
            kit::field(ui, &say.text(&GARAGE_RULE), |ui, label| {
                let name = |rule: Rule| {
                    say.text(match rule {
                        Rule::Of2007 => &GARAGE_2007,
                        Rule::Of2026 => &GARAGE_2026,
                    })
                };
                kit::combo("garage-rule")
                    .selected_text(name(*rule))
                    .show_ui(ui, |ui| {
                        for one in [Rule::Of2007, Rule::Of2026] {
                            ui.selectable_value(rule, one, name(one));
                        }
                    })
                    .response
                    .labelled_by(label);
            });
            let found = garage_air::asked(parks.to_vec(), *changes, *rule);
            if found.is_empty() {
                kit::note(ui, &say.text(&GARAGE_NONE));
                return;
            }
            for g in &found {
                let words = [
                    ("need", say.number(g.needs(), 0)),
                    ("extracted", say.number(g.extracted, 0)),
                    ("supplied", say.number(g.supplied, 0)),
                    ("jets", g.jets.to_string()),
                    ("detectors", g.detectors.to_string()),
                ];
                let line = if g.smoke.is_some() {
                    &GARAGE_SMOKE
                } else {
                    &GARAGE_DAILY
                };
                let note = say.with(line, &words);
                let icon = g.lacking().then_some("warnings");
                element(ui, (g.room, &g.name, &note), icon, selected, started);
            }
            if kit::primary(
                ui,
                &say.text(&GARAGE_PLACE),
                found.iter().any(Garage::lacking),
            )
            .on_hover_text(say.text(&GARAGE_PLACE_HINT))
            .clicked()
            {
                let year = match rule {
                    Rule::Of2007 => "2007",
                    Rule::Of2026 => "2026",
                };
                let intent = Intent::new(GARAGE_LAY_OUT).with("changes", *changes);
                done = Some(intent.with("rule", year));
            }
            kit::note(ui, &say.text(&GARAGE_LIMITS));
        },
    );
    done
}
