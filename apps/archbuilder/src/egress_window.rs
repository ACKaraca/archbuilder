//! The window of leaving the building in a fire: the way out of every room over the stairs, the
//! doors, stairs and storeys with the width and the exits their people need, and the fire zones
//! with the walls and doors that do not hold between them. The figures are worked out again after
//! every change of the model while the window is open; only the zone of a room is stored.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::egress::EGRESS_SET_ZONE;
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::egress::{self, Report, Rules};
use archbuilder_model::{spatial, types, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-egress-title",
};
const RUNNING: Message = Message {
    message_id: "ab-egress-running",
};
const FAILED: Message = Message {
    message_id: "ab-egress-failed",
};
const NONE: Message = Message {
    message_id: "ab-egress-none",
};
const WAYS: Message = Message {
    message_id: "ab-egress-ways",
};
const EXITS: Message = Message {
    message_id: "ab-egress-exits",
};
const ZONES: Message = Message {
    message_id: "ab-egress-zones",
};
const WAY_LINE: Message = Message {
    message_id: "ab-egress-way-line",
};
const WAY_NONE: Message = Message {
    message_id: "ab-egress-way-none",
};
const WAY_OVER: Message = Message {
    message_id: "ab-egress-way-over",
};
const EXIT_LINE: Message = Message {
    message_id: "ab-egress-exit-line",
};
const STOREY_LINE: Message = Message {
    message_id: "ab-egress-storey-line",
};
const ZONE_LINE: Message = Message {
    message_id: "ab-egress-zone-line",
};
const ZONE_OVER: Message = Message {
    message_id: "ab-egress-zone-over",
};
const GAP_LINE: Message = Message {
    message_id: "ab-egress-gap-line",
};
const GAP_NONE: Message = Message {
    message_id: "ab-egress-gap-none",
};
const GAP_OPENING: Message = Message {
    message_id: "ab-egress-gap-opening",
};
const GAP_TITLE: Message = Message {
    message_id: "ab-egress-gap-title",
};
const GAP_FINE: Message = Message {
    message_id: "ab-egress-gap-fine",
};
const NO_ZONES: Message = Message {
    message_id: "ab-egress-no-zones",
};
const ZONE_NAME: Message = Message {
    message_id: "ab-egress-zone-name",
};
const ZONE_SET: Message = Message {
    message_id: "ab-egress-zone-set",
};
const LIMIT_WAY: Message = Message {
    message_id: "ab-egress-limit-way",
};
const PERSON_AREA: Message = Message {
    message_id: "ab-egress-person-area",
};
const DOOR_EACH: Message = Message {
    message_id: "ab-egress-door-each",
};
const STAIR_EACH: Message = Message {
    message_id: "ab-egress-stair-each",
};
const DOOR_LEAST: Message = Message {
    message_id: "ab-egress-door-least",
};
const STAIR_LEAST: Message = Message {
    message_id: "ab-egress-stair-least",
};
const ONE_EXIT: Message = Message {
    message_id: "ab-egress-one-exit",
};
const ZONE_AREA: Message = Message {
    message_id: "ab-egress-zone-area",
};
const WALL_RATING: Message = Message {
    message_id: "ab-egress-wall-rating",
};
const DOOR_RATING: Message = Message {
    message_id: "ab-egress-door-rating",
};
const COPY: Message = Message {
    message_id: "ab-egress-copy",
};
const LIMITS: Message = Message {
    message_id: "ab-egress-limits",
};

struct Outcome {
    of: Snapshot,
    with: Rules,
    /// What the check found; `None` when the work broke off.
    report: Option<Report>,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Ways,
    Exits,
    Zones,
}

struct Window {
    open: bool,
    running: Option<(Snapshot, Rules, Receiver<Outcome>)>,
    outcome: Option<Outcome>,
    rules: Rules,
    tab: Tab,
    zone: String,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        running: None,
        outcome: None,
        rules: Rules::default(),
        tab: Tab::Ways,
        zone: String::new(),
    });
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

impl Window {
    /// Takes finished figures, and starts new ones when the last are of another model.
    fn follow(&mut self, snapshot: &Snapshot, ctx: &egui::Context) {
        if let Some((of, with, done)) = &self.running {
            match done.try_recv() {
                Ok(outcome) => self.outcome = Some(outcome),
                // The work broke off: say so, and do not start it again on the same model.
                Err(TryRecvError::Disconnected) => {
                    self.outcome = Some(Outcome {
                        of: of.clone(),
                        with: *with,
                        report: None,
                    });
                }
                Err(TryRecvError::Empty) => return,
            }
            self.running = None;
        }
        let current = |o: &Outcome| o.of.ptr_eq(snapshot) && o.with == self.rules;
        if self.outcome.as_ref().is_some_and(current) {
            return;
        }
        let (send, done) = channel();
        let (of, with, ctx) = (snapshot.clone(), self.rules, ctx.clone());
        self.running = Some((of.clone(), with, done));
        std::thread::spawn(move || {
            let building = spatial::buildings(&of).first().map(|b| b.id);
            let report = building.map(|b| egress::report(&of, b, &with));
            let report = Some(report.unwrap_or_default());
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, with, report });
            ctx.request_repaint();
        });
    }

    fn close(&mut self) {
        self.open = false;
        self.running = None;
        self.outcome = None;
    }
}

/// Draws the window while it is open and the tab shows a plan or a 3D view.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let snapshot = cx
            .tab
            .and_then(|tab| Some(cx.app.tab(tab).ok()?.document().snapshot()));
        let Some(snapshot) = snapshot else {
            w.close();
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
        let mut started = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-egress"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                w.follow(&snapshot, ui.ctx());
                ui.horizontal(|ui| {
                    for (tab, name) in [
                        (Tab::Ways, &WAYS),
                        (Tab::Exits, &EXITS),
                        (Tab::Zones, &ZONES),
                    ] {
                        ui.selectable_value(&mut w.tab, tab, say.text(name));
                    }
                });
                let mut rows = Rows {
                    ui,
                    selected: &selected,
                    say: &say,
                    chosen: None,
                };
                match w.outcome.as_ref().map(|o| o.report.as_ref()) {
                    None => {
                        kit::note(rows.ui, &say.text(&RUNNING));
                    }
                    Some(None) => {
                        kit::note(rows.ui, &say.text(&FAILED));
                    }
                    Some(Some(report)) if report.rooms.is_empty() => {
                        kit::note(rows.ui, &say.text(&NONE));
                    }
                    Some(Some(report)) => match w.tab {
                        Tab::Ways => rows.ways(report),
                        Tab::Exits => rows.exits(report),
                        Tab::Zones => rows.zones(report, &w.rules),
                    },
                }
                started = rows.chosen.map(|ids| {
                    let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
                    Intent::new(OBJECT_SELECT).with("objects", ids)
                });
                if w.tab == Tab::Zones {
                    let rooms = selected
                        .iter()
                        .any(|id| spatial::type_of(&snapshot, *id).as_deref() == Some(types::ROOM));
                    if let Some(intent) = zone_row(ui, &mut w.zone, rooms, &say) {
                        started = Some(intent);
                    }
                }
                limits(ui, w.tab, &mut w.rules, &say);
                if let Some(Some(report)) = w.outcome.as_ref().map(|o| o.report.as_ref())
                    && ui.button(say.text(&COPY)).clicked()
                {
                    ui.ctx().copy_text(table(report, &say));
                }
                kit::note(ui, &say.text(&LIMITS));
            });
        if !stays {
            w.close();
        }
        if let Some(intent) = started {
            cx.actions.push(Action::Start(intent));
        }
    });
}

/// The field with the name of a zone and the button that puts the selected rooms into it.
fn zone_row(ui: &mut Ui, zone: &mut String, rooms: bool, say: &Say<'_>) -> Option<Intent> {
    ui.horizontal(|ui| {
        let label = ui.label(say.text(&ZONE_NAME));
        ui.add(
            egui::TextEdit::singleline(zone)
                .char_limit(128)
                .desired_width(120.0),
        )
        .labelled_by(label.id);
        ui.add_enabled(rooms, egui::Button::new(say.text(&ZONE_SET)))
            .clicked()
            .then(|| Intent::new(EGRESS_SET_ZONE).with("fire_zone", zone.trim()))
    })
    .inner
}

/// The numbers the shown figures are held against.
fn limits(ui: &mut Ui, tab: Tab, rules: &mut Rules, say: &Say<'_>) {
    let mut number = |label: &Message, value: &mut f64, scale: f64, range, suffix: &str| {
        let mut shown = *value * scale;
        ui.horizontal(|ui| {
            let label = ui.label(say.text(label));
            let field = egui::DragValue::new(&mut shown)
                .range(range)
                .max_decimals(1)
                .suffix(suffix);
            if ui.add(field).labelled_by(label.id).changed() {
                *value = shown / scale;
            }
        });
    };
    match tab {
        Tab::Ways => number(&LIMIT_WAY, &mut rules.way, 1.0, 1.0..=1000.0, " m"),
        Tab::Exits => {
            number(
                &PERSON_AREA,
                &mut rules.person_area,
                1.0,
                0.1..=1000.0,
                " m²",
            );
            number(&DOOR_EACH, &mut rules.door_each, 1000.0, 0.0..=100.0, " mm");
            number(
                &STAIR_EACH,
                &mut rules.stair_each,
                1000.0,
                0.0..=100.0,
                " mm",
            );
            number(&DOOR_LEAST, &mut rules.door, 100.0, 0.0..=1000.0, " cm");
            number(&STAIR_LEAST, &mut rules.stair, 100.0, 0.0..=1000.0, " cm");
            number(&ONE_EXIT, &mut rules.one_exit, 1.0, 0.0..=10_000.0, "");
        }
        Tab::Zones => {
            number(&ZONE_AREA, &mut rules.zone_area, 1.0, 1.0..=1.0e6, " m²");
            for (label, value) in [
                (&WALL_RATING, &mut rules.wall_rating),
                (&DOOR_RATING, &mut rules.door_rating),
            ] {
                ui.horizontal(|ui| {
                    let label = ui.label(say.text(label));
                    let (low, high) = egress::RATING_RANGE;
                    let field = egui::DragValue::new(value).range(low..=high).suffix(" min");
                    ui.add(field).labelled_by(label.id);
                });
            }
        }
    }
}

/// The lists; a click on a row selects what it is about.
struct Rows<'a, 'u> {
    ui: &'u mut Ui,
    selected: &'a [ObjectId],
    say: &'a Say<'a>,
    chosen: Option<Vec<ObjectId>>,
}

impl Rows<'_, '_> {
    fn list(&mut self, salt: &str, rows: &[(String, String, Vec<ObjectId>, bool)]) {
        let height = arc_ui::theme::tokens(self.ui).metrics.row_height;
        egui::ScrollArea::vertical()
            .id_salt(salt)
            .max_height(height * 7.0)
            .auto_shrink([false, true])
            .show(self.ui, |ui| {
                for (label, note, ids, bad) in rows {
                    let row = kit::Row {
                        label,
                        icon: bad.then_some("warnings"),
                        note,
                        selected: ids.iter().any(|id| self.selected.contains(id)),
                        ..kit::Row::default()
                    };
                    if kit::row(ui, &row, |_| {}).on_hover_text(note).clicked() {
                        self.chosen = Some(ids.clone());
                    }
                }
            });
    }

    fn ways(&mut self, report: &Report) {
        let say = self.say;
        let rows: Vec<_> = report
            .rooms
            .iter()
            .map(|r| {
                let note = match r.length {
                    None => say.text(&WAY_NONE),
                    Some(l) => {
                        let line = if r.over { &WAY_OVER } else { &WAY_LINE };
                        say.with(line, &[("length", say.number(l, 1))])
                    }
                };
                (r.name.clone(), note, vec![r.room], r.over)
            })
            .collect();
        self.list("egress-ways", &rows);
    }

    fn exits(&mut self, report: &Report) {
        let say = self.say;
        let storeys: Vec<_> = report
            .storeys
            .iter()
            .map(|s| {
                let numbers = [
                    ("people", say.number(s.people, 0)),
                    ("exits", s.exits.to_string()),
                    ("needed", s.needed.to_string()),
                ];
                let note = say.with(&STOREY_LINE, &numbers);
                (s.name.clone(), note, vec![s.storey], s.exits < s.needed)
            })
            .collect();
        self.list("egress-storeys", &storeys);
        let exits: Vec<_> = report
            .exits
            .iter()
            .map(|e| {
                let numbers = [
                    ("people", say.number(e.people, 0)),
                    ("width", say.number(e.width * 100.0, 0)),
                    ("needed", say.number(e.needed * 100.0, 0)),
                ];
                let note = say.with(&EXIT_LINE, &numbers);
                let narrow = e.width < e.needed - 1.0e-6;
                (e.name.clone(), note, vec![e.object], narrow)
            })
            .collect();
        self.list("egress-exits", &exits);
    }

    fn zones(&mut self, report: &Report, rules: &Rules) {
        let say = self.say;
        if report.zones.is_empty() {
            kit::note(self.ui, &say.text(&NO_ZONES));
            return;
        }
        let zones: Vec<_> = report
            .zones
            .iter()
            .map(|z| {
                let numbers = [
                    ("area", say.number(z.area, 1)),
                    ("people", say.number(z.people, 0)),
                    ("rooms", z.rooms.len().to_string()),
                ];
                let over = z.area > rules.zone_area;
                let note = say.with(if over { &ZONE_OVER } else { &ZONE_LINE }, &numbers);
                (z.name.clone(), note, z.rooms.clone(), over)
            })
            .collect();
        self.list("egress-zones", &zones);
        if report.gaps.is_empty() {
            kit::note(self.ui, &say.text(&GAP_FINE));
            return;
        }
        kit::muted(self.ui, say.text(&GAP_TITLE));
        let gaps: Vec<_> = report
            .gaps
            .iter()
            .map(|g| {
                let [a, b] = &g.zones;
                let mut words = vec![("a", a.clone()), ("b", b.clone())];
                let line = match (g.needed, g.rating) {
                    (None, _) => &GAP_OPENING,
                    (Some(needed), None) => {
                        words.push(("needed", needed.to_string()));
                        &GAP_NONE
                    }
                    (Some(needed), Some(rating)) => {
                        words.push(("needed", needed.to_string()));
                        words.push(("rating", rating.to_string()));
                        &GAP_LINE
                    }
                };
                (g.name.clone(), say.with(line, &words), vec![g.object], true)
            })
            .collect();
        self.list("egress-gaps", &gaps);
    }
}

/// The ways, exits and zones as cells to paste into a table.
fn table(report: &Report, say: &Say<'_>) -> String {
    let mut out = String::new();
    let mut line = |cells: &[String]| {
        out.push_str(&cells.join("\t"));
        out.push('\n');
    };
    for r in &report.rooms {
        let length = r.length.map(|l| say.number(l, 1)).unwrap_or_default();
        line(&[r.name.clone(), say.number(r.people, 0), length]);
    }
    for e in &report.exits {
        let widths = [e.width, e.needed].map(|w| say.number(w, 2));
        let [width, needed] = widths;
        line(&[e.name.clone(), say.number(e.people, 0), width, needed]);
    }
    for z in &report.zones {
        line(&[
            z.name.clone(),
            say.number(z.people, 0),
            say.number(z.area, 1),
        ]);
    }
    out
}
