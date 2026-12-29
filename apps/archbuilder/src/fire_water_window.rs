//! The window of the water against fire: the flow, pressure and store of water the sprinklers
//! and hoses ask for, the rooms they leave out, what the calculation goes by, and the button
//! that places heads, cabinets and pipes. The figures are worked out again after every change of
//! the model while the window is open, and never stored.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::fire_water::{FIRE_WATER_LAY_OUT, FIRE_WATER_SET};
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::fire_water::{
    self, HOSE_RANGE, HOSES_RANGE, Hazard, Lack, REACH_RANGE, Report, Rules,
};
use archbuilder_model::units;

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-fire-water-title",
};
const RUNNING: Message = Message {
    message_id: "ab-fire-water-running",
};
const FAILED: Message = Message {
    message_id: "ab-fire-water-failed",
};
const NO_ROOMS: Message = Message {
    message_id: "ab-fire-water-no-rooms",
};
const FLOW: Message = Message {
    message_id: "ab-fire-water-flow",
};
const FLOW_VALUE: Message = Message {
    message_id: "ab-fire-water-flow-value",
};
const STORE: Message = Message {
    message_id: "ab-fire-water-store",
};
const STORE_VALUE: Message = Message {
    message_id: "ab-fire-water-store-value",
};
const SOURCE_VALUE: Message = Message {
    message_id: "ab-fire-water-source-value",
};
const STOREYS: Message = Message {
    message_id: "ab-fire-water-storeys",
};
const STOREY_VALUE: Message = Message {
    message_id: "ab-fire-water-storey-value",
};
const OPEN: Message = Message {
    message_id: "ab-fire-water-open",
};
const FAR: Message = Message {
    message_id: "ab-fire-water-far",
};
const LAY_OUT: Message = Message {
    message_id: "ab-fire-water-lay-out",
};
const LAY_OUT_HINT: Message = Message {
    message_id: "ab-fire-water-lay-out-hint",
};
const SPRINKLERS: Message = Message {
    message_id: "ab-fire-water-sprinklers",
};
const CABINETS: Message = Message {
    message_id: "ab-fire-water-cabinets",
};
const RULES: Message = Message {
    message_id: "ab-fire-water-rules",
};
const HOSE: Message = Message {
    message_id: "ab-fire-water-hose",
};
const HOSES: Message = Message {
    message_id: "ab-fire-water-hoses",
};
const REACH: Message = Message {
    message_id: "ab-fire-water-reach",
};
const KEEP: Message = Message {
    message_id: "ab-fire-water-keep",
};
const LIMITS: Message = Message {
    message_id: "ab-fire-water-limits",
};

const fn hazard_name(hazard: Hazard) -> Message {
    match hazard {
        Hazard::Light => Message {
            message_id: "ab-fire-water-light",
        },
        Hazard::Ordinary1 => Message {
            message_id: "ab-fire-water-ordinary1",
        },
        Hazard::Ordinary2 => Message {
            message_id: "ab-fire-water-ordinary2",
        },
        Hazard::Ordinary3 => Message {
            message_id: "ab-fire-water-ordinary3",
        },
        Hazard::Ordinary4 => Message {
            message_id: "ab-fire-water-ordinary4",
        },
        Hazard::High => Message {
            message_id: "ab-fire-water-high",
        },
    }
}

struct Outcome {
    of: Snapshot,
    /// `None` when the work broke off.
    report: Option<Report>,
}

struct Window {
    open: bool,
    running: Option<(Snapshot, Receiver<Outcome>)>,
    outcome: Option<Outcome>,
    /// The rules being typed, and those of the project they were read from.
    typed: Option<(Rules, Rules)>,
    sprinklers: bool,
    cabinets: bool,
}

impl Window {
    const fn new() -> Self {
        Self {
            open: false,
            running: None,
            outcome: None,
            typed: None,
            sprinklers: true,
            cabinets: true,
        }
    }

    /// Takes finished figures, and starts new ones when the last are of another model.
    fn follow(&mut self, snapshot: &Snapshot, ctx: &egui::Context) {
        if let Some((of, done)) = &self.running {
            match done.try_recv() {
                Ok(outcome) => self.outcome = Some(outcome),
                // The work broke off: say so, and do not start it again on the same model.
                Err(TryRecvError::Disconnected) => {
                    self.outcome = Some(Outcome {
                        of: of.clone(),
                        report: None,
                    });
                }
                Err(TryRecvError::Empty) => return,
            }
            self.running = None;
        }
        if self.outcome.as_ref().is_some_and(|o| o.of.ptr_eq(snapshot)) {
            return;
        }
        let (send, done) = channel();
        let (of, ctx) = (snapshot.clone(), ctx.clone());
        self.running = Some((of.clone(), done));
        std::thread::spawn(move || {
            let report = Some(fire_water::report(&of));
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, report });
            ctx.request_repaint();
        });
    }
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window::new()) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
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
            *w = Window::new();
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
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-fire-water"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                w.follow(&snapshot, ui.ctx());
                let Some(outcome) = &w.outcome else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some(report) = &outcome.report else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                if report.floors.is_empty() {
                    kit::note(ui, &say.text(&NO_ROOMS));
                    return;
                }
                figures(ui, report, &selected, &say, &mut started);
                ui.separator();
                floors(ui, report, &selected, &say, &mut started);
                ui.checkbox(&mut w.sprinklers, say.text(&SPRINKLERS));
                ui.checkbox(&mut w.cabinets, say.text(&CABINETS));
                let ready = w.sprinklers || w.cabinets;
                if kit::primary(ui, &say.text(&LAY_OUT), ready)
                    .on_hover_text(say.text(&LAY_OUT_HINT))
                    .clicked()
                {
                    started.push(
                        Intent::new(FIRE_WATER_LAY_OUT)
                            .with("sprinklers", w.sprinklers)
                            .with("cabinets", w.cabinets),
                    );
                }
                ui.separator();
                rules(ui, &mut w.typed, report.rules, &say, &mut started);
                kit::note(ui, &say.text(&LIMITS));
            });
        if !stays {
            *w = Window::new();
        }
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn select(id: ObjectId) -> Intent {
    Intent::new(OBJECT_SELECT).with("objects", vec![id.to_string()])
}

/// The flow, the store and what each network needs at its source.
fn figures(
    ui: &mut Ui,
    report: &Report,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    let numbers = [
        ("heads", say.number(report.head_flow, 0)),
        ("hoses", say.number(report.hose_flow, 0)),
        ("volume", say.number(report.store, 1)),
        ("minutes", say.number(report.rules.hazard.minutes(), 0)),
    ];
    for (label, value) in [(&FLOW, &FLOW_VALUE), (&STORE, &STORE_VALUE)] {
        let row = kit::Row {
            label: &say.text(label),
            note: &say.with(value, &numbers),
            ..kit::Row::default()
        };
        kit::row(ui, &row, |_| {});
    }
    for c in &report.circuits {
        let note = say.with(
            &SOURCE_VALUE,
            &[
                ("pressure", say.number(c.pressure / 100_000.0, 1)),
                ("flow", say.number(c.flow * 60.0, 0)),
                ("power", say.number(c.power / 1000.0, 1)),
            ],
        );
        let row = kit::Row {
            label: &c.name,
            note: &note,
            selected: selected.contains(&c.source),
            ..kit::Row::default()
        };
        if kit::row(ui, &row, |_| {}).clicked() {
            started.push(select(c.source));
        }
    }
}

/// What a room lacks, in words.
fn told(lack: &Lack, say: &Say<'_>) -> String {
    let open = (lack.open > 0.02).then(|| {
        say.with(
            &OPEN,
            &[
                ("open", say.number(lack.open * 100.0, 0)),
                ("there", lack.there.to_string()),
                ("needed", lack.needed.to_string()),
            ],
        )
    });
    let far = lack.far.map(|_| say.text(&FAR));
    open.into_iter().chain(far).collect::<Vec<_>>().join(" · ")
}

/// The storeys with their heads and cabinets, and the rooms left out.
fn floors(
    ui: &mut Ui,
    report: &Report,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    kit::muted(ui, say.text(&STOREYS));
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("fire-water-floors")
        .max_height(height * 8.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for floor in &report.floors {
                let note = say.with(
                    &STOREY_VALUE,
                    &[
                        ("area", say.number(floor.area, 0)),
                        ("heads", floor.heads.to_string()),
                        ("cabinets", floor.cabinets.to_string()),
                    ],
                );
                let row = kit::Row {
                    label: &floor.name,
                    note: &note,
                    ..kit::Row::default()
                };
                kit::row(ui, &row, |_| {});
                for lack in &floor.lacks {
                    let note = told(lack, say);
                    let row = kit::Row {
                        label: &lack.name,
                        icon: Some("warnings"),
                        note: &note,
                        selected: selected.contains(&lack.room),
                        ..kit::Row::default()
                    };
                    if kit::row(ui, &row, |_| {}).on_hover_text(&note).clicked() {
                        started.push(select(lack.room));
                    }
                }
            }
        });
}

/// What the calculation goes by; kept in the project with the button.
fn rules(
    ui: &mut Ui,
    typed: &mut Option<(Rules, Rules)>,
    kept: Rules,
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    if typed.is_none_or(|(_, of)| of != kept) {
        *typed = Some((kept, kept));
    }
    let Some((now, _)) = typed else { return };
    kit::fold(ui, "fire-water-rules", &say.text(&RULES), true, |ui| {
        for hazard in Hazard::ALL {
            ui.radio_value(&mut now.hazard, hazard, say.text(&hazard_name(hazard)));
        }
        let mut hoses = f64::from(now.hoses);
        for (label, value, (low, high)) in [
            (&HOSE, &mut now.hose, HOSE_RANGE),
            (
                &HOSES,
                &mut hoses,
                (f64::from(HOSES_RANGE.0), f64::from(HOSES_RANGE.1)),
            ),
            (&REACH, &mut now.reach, REACH_RANGE),
        ] {
            kit::field(ui, &say.text(label), |ui, label| {
                let field = kit::number(value).range(low..=high).max_decimals(0);
                ui.add(field).labelled_by(label);
            });
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "bounded by the field"
        )]
        let hoses = hoses.round() as u32;
        now.hoses = hoses;
        if kit::primary(ui, &say.text(&KEEP), *now != kept).clicked() {
            started.push(
                Intent::new(FIRE_WATER_SET)
                    .with("hazard", now.hazard.name())
                    .with("hose", now.hose)
                    .with("hoses", now.hoses)
                    .with("reach", now.reach),
            );
        }
    });
}
