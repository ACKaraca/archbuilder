//! The window of the elevator traffic: whether the elevators of the building carry its people, and
//! what they ask of the motor and the pit.

use std::cell::RefCell;

use arc_app::shell::PanelContext;
use arc_doc::Snapshot;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_model::elevator_traffic::{
    self as traffic, Building, Drive, Purpose, Traffic, forces, usual_weight,
};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::tiling_window::length;

const TITLE: Message = Message {
    message_id: "ab-traffic-title",
};
const EMPTY: Message = Message {
    message_id: "ab-traffic-empty",
};
const PURPOSE: Message = Message {
    message_id: "ab-traffic-purpose",
};
const CARS: Message = Message {
    message_id: "ab-traffic-cars",
};
const LOAD: Message = Message {
    message_id: "ab-traffic-load",
};
const SPEED: Message = Message {
    message_id: "ab-traffic-speed",
};
const DOORS: Message = Message {
    message_id: "ab-traffic-doors",
};
const WEIGHT: Message = Message {
    message_id: "ab-traffic-weight",
};
const READ: Message = Message {
    message_id: "ab-traffic-read",
};
const NONE: Message = Message {
    message_id: "ab-traffic-none",
};
const PEOPLE: Message = Message {
    message_id: "ab-traffic-people",
};
const PEOPLE_HINT: Message = Message {
    message_id: "ab-traffic-people-hint",
};
const RESULT: Message = Message {
    message_id: "ab-traffic-result",
};
const CARRIED: Message = Message {
    message_id: "ab-traffic-carried",
};
const INTERVAL: Message = Message {
    message_id: "ab-traffic-interval",
};
const TRIP: Message = Message {
    message_id: "ab-traffic-trip",
};
const ENOUGH: Message = Message {
    message_id: "ab-traffic-enough",
};
const NEEDS: Message = Message {
    message_id: "ab-traffic-needs",
};
const NEVER: Message = Message {
    message_id: "ab-traffic-never",
};
const NOBODY: Message = Message {
    message_id: "ab-traffic-nobody",
};
const FORCES: Message = Message {
    message_id: "ab-traffic-forces",
};
const COPY: Message = Message {
    message_id: "ab-traffic-copy",
};
const PURPOSES: [(Purpose, Message); 4] = [
    (
        Purpose::Dwellings,
        Message {
            message_id: "ab-traffic-dwellings",
        },
    ),
    (
        Purpose::Offices,
        Message {
            message_id: "ab-traffic-offices",
        },
    ),
    (
        Purpose::Hotel,
        Message {
            message_id: "ab-traffic-hotel",
        },
    ),
    (
        Purpose::Hospital,
        Message {
            message_id: "ab-traffic-hospital",
        },
    ),
];

/// The most elevators tried.
const MOST: u32 = 12;

struct Window {
    open: bool,
    read: Option<(Snapshot, Building)>,
    purpose: Purpose,
    drive: Drive,
    cars: u32,
    load: f64,
    weight: f64,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        open: false,
        read: None,
        purpose: Purpose::Dwellings,
        drive: Drive { speed: 1.0, acceleration: 0.7, doors: 6.0, person: 1.2 },
        cars: 1,
        load: 630.0,
        weight: 800.0,
    }) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.read = None;
    });
}

impl Window {
    fn read(&mut self, snapshot: &Snapshot) {
        if self.read.as_ref().is_some_and(|(s, _)| s.ptr_eq(snapshot)) {
            return;
        }
        let building = traffic::of(snapshot);
        let count = u32::try_from(building.cars.len()).unwrap_or(MOST).min(MOST);
        if count > 0 {
            self.cars = count;
            let all: f64 = building.cars.iter().map(|c| c.load).sum();
            self.load = (all / f64::from(count)).round();
            self.weight = usual_weight(self.load);
        }
        self.read = Some((snapshot.clone(), building));
    }

    fn traffic(&self, cars: u32) -> Option<Traffic> {
        let (_, building) = self.read.as_ref()?;
        let storeys: Vec<(f64, f64)> = building
            .storeys
            .iter()
            .map(|s| (s.elevation, s.people))
            .collect();
        let loads = vec![self.load; cars.try_into().ok()?];
        traffic::traffic(
            building.entrance.as_ref()?.elevation,
            &storeys,
            &loads,
            &self.drive,
        )
    }

    fn enough(&self, t: &Traffic) -> bool {
        let (carried, interval) = self.purpose.wanted();
        t.carried >= carried && t.interval <= interval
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
            return;
        };
        w.read(&snapshot);
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-elevator-traffic"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    let there = w.read.as_ref().is_some_and(|(_, b)| !b.storeys.is_empty());
                    if there {
                        form(ui, w, &say);
                        people(ui, w, &say);
                        results(ui, w, &say);
                    } else {
                        kit::note(ui, &say.text(&EMPTY));
                    }
                });
            });
        w.open = stays;
    });
}

fn form(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let count = w.read.as_ref().map_or(0, |(_, b)| b.cars.len());
    kit::note(
        ui,
        &if count > 0 {
            say.with(&READ, &[("count", count.to_string())])
        } else {
            say.text(&NONE)
        },
    );
    kit::field(ui, &say.text(&PURPOSE), |ui, _| {
        let now = PURPOSES.iter().find(|(p, _)| *p == w.purpose);
        kit::combo("traffic-purpose")
            .selected_text(now.map(|(_, m)| say.text(m)).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (purpose, message) in &PURPOSES {
                    ui.selectable_value(&mut w.purpose, *purpose, say.text(message));
                }
            });
    });
    kit::field(ui, &say.text(&CARS), |ui, label| {
        ui.add(egui::DragValue::new(&mut w.cars).range(1..=MOST))
            .labelled_by(label);
    });
    let load = w.load;
    length(ui, &say.text(&LOAD), &mut w.load, (180.0, 5000.0), 1.0);
    if (load - w.load).abs() > 0.5 {
        w.weight = usual_weight(w.load);
    }
    length(ui, &say.text(&SPEED), &mut w.drive.speed, (0.15, 10.0), 1.0);
    length(ui, &say.text(&DOORS), &mut w.drive.doors, (1.0, 30.0), 1.0);
    length(
        ui,
        &say.text(&WEIGHT),
        &mut w.weight,
        (100.0, 10_000.0),
        1.0,
    );
}

fn people(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    kit::section(ui, "traffic-people", &say.text(&PEOPLE), |ui| {
        kit::note(ui, &say.text(&PEOPLE_HINT));
        let storeys = w.read.iter_mut().flat_map(|(_, b)| &mut b.storeys);
        for storey in storeys.rev() {
            length(
                ui,
                &storey.name.clone(),
                &mut storey.people,
                (0.0, 5000.0),
                1.0,
            );
        }
    });
}

fn results(ui: &mut Ui, w: &Window, say: &Say<'_>) {
    kit::section(ui, "traffic-result", &say.text(&RESULT), |ui| {
        let Some(t) = w.traffic(w.cars) else {
            kit::note(ui, &say.text(&NOBODY));
            return;
        };
        let bad = arc_ui::theme::tokens(ui).colors.error;
        let (carried, interval) = w.purpose.wanted();
        let mut lines = Vec::new();
        let mut line = |ui: &mut Ui, text: String, good: bool| {
            if good {
                ui.label(&text);
            } else {
                ui.colored_label(bad, &text);
            }
            lines.push(text);
        };
        let words = [
            ("value", say.number(t.carried * 100.0, 1)),
            ("wanted", say.number(carried * 100.0, 0)),
        ];
        line(ui, say.with(&CARRIED, &words), t.carried >= carried);
        let words = [
            ("value", say.number(t.interval, 0)),
            ("wanted", say.number(interval, 0)),
        ];
        line(ui, say.with(&INTERVAL, &words), t.interval <= interval);
        let words = [
            ("trip", say.number(t.round_trip, 0)),
            ("people", say.number(t.filled, 1)),
            ("stops", say.number(t.stops, 1)),
            ("top", say.number(t.to_top, 0)),
        ];
        line(ui, say.with(&TRIP, &words), true);
        let enough = |n: &u32| w.traffic(*n).is_some_and(|t| w.enough(&t));
        if w.enough(&t) {
            line(ui, say.text(&ENOUGH), true);
        } else if let Some(n) = (w.cars + 1..=MOST).find(enough) {
            line(ui, say.with(&NEEDS, &[("count", n.to_string())]), false);
        } else {
            line(ui, say.text(&NEVER), false);
        }
        let f = forces(w.load, w.weight, w.drive.speed);
        let words = [
            ("motor", say.number(f.motor, 1)),
            ("car", say.number(f.car, 0)),
            ("counter", say.number(f.counterweight, 0)),
        ];
        line(ui, say.with(&FORCES, &words), true);
        if ui.button(say.text(&COPY)).clicked() {
            ui.ctx().copy_text(lines.join("\n"));
        }
    });
}
