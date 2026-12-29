//! The window of the pressures of ducts and pipes: what each fan or pump has to give, the way to
//! every terminal and what an easier way has to throttle. The figures are worked out again after
//! every change of the model while the window is open, and never stored.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::pressure::{self, Circuit, Options, Way};
use archbuilder_model::units;

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-pressure-title",
};
const RUNNING: Message = Message {
    message_id: "ab-pressure-running",
};
const FAILED: Message = Message {
    message_id: "ab-pressure-failed",
};
const NONE: Message = Message {
    message_id: "ab-pressure-none",
};
const CIRCUIT_LINE: Message = Message {
    message_id: "ab-pressure-circuit-line",
};
const GAS_LINE: Message = Message {
    message_id: "ab-pressure-gas-line",
};
const DUTY: Message = Message {
    message_id: "ab-pressure-duty",
};
const WAYS: Message = Message {
    message_id: "ab-pressure-ways",
};
const WAY_LINE: Message = Message {
    message_id: "ab-pressure-way-line",
};
const WORST_LINE: Message = Message {
    message_id: "ab-pressure-worst-line",
};
const PARTS: Message = Message {
    message_id: "ab-pressure-parts",
};
const MARGIN: Message = Message {
    message_id: "ab-pressure-margin",
};
const EFFICIENCY: Message = Message {
    message_id: "ab-pressure-efficiency",
};
const COPY: Message = Message {
    message_id: "ab-pressure-copy",
};
const LIMITS: Message = Message {
    message_id: "ab-pressure-limits",
};

struct Outcome {
    of: Snapshot,
    with: Options,
    /// The circuits; `None` when the work broke off.
    circuits: Option<Vec<Circuit>>,
}

struct Window {
    open: bool,
    running: Option<(Snapshot, Options, Receiver<Outcome>)>,
    outcome: Option<Outcome>,
    options: Options,
    shown: Option<ObjectId>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        running: None,
        outcome: None,
        options: Options::default(),
        shown: None,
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
                        circuits: None,
                    });
                }
                Err(TryRecvError::Empty) => return,
            }
            self.running = None;
        }
        let current = |o: &Outcome| o.of.ptr_eq(snapshot) && o.with == self.options;
        if self.outcome.as_ref().is_some_and(current) {
            return;
        }
        let (send, done) = channel();
        let (of, with, ctx) = (snapshot.clone(), self.options, ctx.clone());
        self.running = Some((of.clone(), with, done));
        std::thread::spawn(move || {
            let circuits = Some(pressure::circuits(&of, None, &with));
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, with, circuits });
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
        let mut chosen = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-pressure"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                w.follow(&snapshot, ui.ctx());
                chosen = body(ui, w, &selected, &say);
                for (label, value, range) in [
                    (&MARGIN, &mut w.options.margin, 0.0..=100.0),
                    (&EFFICIENCY, &mut w.options.efficiency, 5.0..=95.0),
                ] {
                    let mut percent = *value * 100.0;
                    let name = say.text(label);
                    ui.horizontal(|ui| {
                        let label = ui.label(name);
                        let field = egui::DragValue::new(&mut percent)
                            .range(range)
                            .max_decimals(0)
                            .suffix(" %");
                        if ui.add(field).labelled_by(label.id).changed() {
                            *value = percent / 100.0;
                        }
                    });
                }
                kit::note(ui, &say.text(&LIMITS));
            });
        if !stays {
            w.close();
        }
        if let Some(id) = chosen {
            cx.actions.push(Action::Start(
                Intent::new(OBJECT_SELECT).with("objects", vec![id.to_string()]),
            ));
        }
    });
}

/// The circuits and the ways of the one that is shown; the element a click selects.
fn body(ui: &mut Ui, w: &mut Window, selected: &[ObjectId], say: &Say<'_>) -> Option<ObjectId> {
    let Some(outcome) = &w.outcome else {
        kit::note(ui, &say.text(&RUNNING));
        return None;
    };
    let Some(circuits) = &outcome.circuits else {
        kit::note(ui, &say.text(&FAILED));
        return None;
    };
    let Some(first) = circuits.first() else {
        kit::note(ui, &say.text(&NONE));
        return None;
    };
    let mut chosen = None;
    let shown = circuits
        .iter()
        .find(|c| c.ways.iter().any(|x| selected.contains(&x.terminal)))
        .or_else(|| circuits.iter().find(|c| Some(c.source) == w.shown))
        .unwrap_or(first);
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("pressure-circuits")
        .max_height(height * 4.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for c in circuits {
                let numbers = [
                    ("flow", say.number(c.flow, 2)),
                    ("pressure", say.number(c.pressure, 0)),
                ];
                let line = if c.power > 0.0 {
                    &CIRCUIT_LINE
                } else {
                    &GAS_LINE
                };
                let note = say.with(line, &numbers);
                let row = kit::Row {
                    label: &c.name,
                    icon: Some("system"),
                    note: &note,
                    selected: std::ptr::eq(c, shown),
                    ..kit::Row::default()
                };
                if kit::row(ui, &row, |_| {}).clicked() {
                    chosen = Some(c.source);
                }
            }
        });
    if shown.power > 0.0 {
        let numbers = [
            ("power", say.number(shown.power, 0)),
            ("motor", say.number(shown.motor / 1000.0, 2)),
        ];
        ui.label(say.with(&DUTY, &numbers));
    }
    kit::muted(ui, say.text(&WAYS));
    egui::ScrollArea::vertical()
        .id_salt("pressure-ways")
        .max_height(height * 7.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for way in &shown.ways {
                if one_way(ui, way, selected.contains(&way.terminal), say) {
                    chosen = Some(way.terminal);
                }
            }
        });
    if ui.button(say.text(&COPY)).clicked() {
        ui.ctx().copy_text(table(circuits, say));
    }
    if chosen.is_some_and(|id| circuits.iter().any(|c| c.source == id)) {
        w.shown = chosen;
    }
    chosen
}

/// The row of a way; whether it was clicked.
fn one_way(ui: &mut Ui, way: &Way, selected: bool, say: &Say<'_>) -> bool {
    let numbers = [
        ("total", say.number(way.total, 0)),
        ("excess", say.number(way.excess, 0)),
    ];
    let worst = way.excess < 0.5;
    let note = say.with(if worst { &WORST_LINE } else { &WAY_LINE }, &numbers);
    let row = kit::Row {
        label: &way.name,
        note: &note,
        selected,
        ..kit::Row::default()
    };
    let parts = say.with(
        &PARTS,
        &[
            ("flow", say.number(way.flow, 2)),
            ("length", say.number(way.length, 1)),
            ("friction", say.number(way.friction, 0)),
            ("fittings", say.number(way.fittings, 0)),
            ("needed", say.number(way.needed, 0)),
            ("lift", say.number(way.lift, 0)),
        ],
    );
    kit::row(ui, &row, |_| {}).on_hover_text(parts).clicked()
}

/// The ways of all circuits as cells to paste into a table.
fn table(circuits: &[Circuit], say: &Say<'_>) -> String {
    let mut out = String::new();
    for c in circuits {
        for w in &c.ways {
            let numbers = [
                w.flow, w.length, w.friction, w.fittings, w.needed, w.lift, w.total, w.excess,
            ]
            .map(|v| say.number(v, 2));
            out.push_str(&format!("{}\t{}\t{}\n", c.name, w.name, numbers.join("\t")));
        }
    }
    out
}
