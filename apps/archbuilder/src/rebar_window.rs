//! The window of the reinforcement check: the bars of the concrete elements beside what the code
//! and the forces ask for, and the safety of the retaining walls. The figures are worked out again
//! after every change of the model while the window is open, and never stored.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::rebar_check::{self, Options, Place, Row, Stand, Verdict};
use archbuilder_model::rebar_proof::{self, Kind, Proof};
use archbuilder_model::types::{LOAD_CASE, LOAD_COMBINATION};
use archbuilder_model::{frame_diagram, units};

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::results_window::{Acting, named};

const TITLE: Message = Message {
    message_id: "ab-rebar-check-title",
};
const RUNNING: Message = Message {
    message_id: "ab-pressure-running",
};
const FAILED: Message = Message {
    message_id: "ab-pressure-failed",
};
const NONE: Message = Message {
    message_id: "ab-rebar-check-none",
};
const LOADS: Message = Message {
    message_id: "ab-results-loads",
};
const ALL_LOADS: Message = Message {
    message_id: "ab-results-all-loads",
};
const NO_FORCES: Message = Message {
    message_id: "ab-rebar-check-no-forces",
};
const WITH_FORCES: Message = Message {
    message_id: "ab-rebar-check-with-forces",
};
const ONLY_LACKS: Message = Message {
    message_id: "ab-rebar-check-only-lacks",
};
const SUMMARY: Message = Message {
    message_id: "ab-rebar-check-summary",
};
const AREAS: Message = Message {
    message_id: "ab-rebar-check-areas",
};
const AREAS_FORCES: Message = Message {
    message_id: "ab-rebar-check-areas-forces",
};
const WALLS: Message = Message {
    message_id: "ab-rebar-check-walls",
};
const WALL_LINE: Message = Message {
    message_id: "ab-rebar-check-wall-line",
};
const TIPS: Message = Message {
    message_id: "ab-rebar-check-tips",
};
const SOIL: Message = Message {
    message_id: "ab-rebar-check-soil",
};
const COLUMN_LEAST: Message = Message {
    message_id: "ab-rebar-check-column-least",
};
const WEIGHT: Message = Message {
    message_id: "ab-rebar-check-weight",
};
const FRICTION: Message = Message {
    message_id: "ab-rebar-check-friction",
};
const BASE_FRICTION: Message = Message {
    message_id: "ab-rebar-check-base-friction",
};
const SURCHARGE: Message = Message {
    message_id: "ab-rebar-check-surcharge",
};
const BEARING: Message = Message {
    message_id: "ab-rebar-check-bearing",
};
const SAFETY: Message = Message {
    message_id: "ab-rebar-check-safety",
};
const COPY: Message = Message {
    message_id: "ab-pressure-copy",
};
const LIMITS: Message = Message {
    message_id: "ab-rebar-check-limits",
};
const PROOFS: Message = Message {
    message_id: "ab-rebar-proof-proofs",
};
const PUNCHING: Message = Message {
    message_id: "ab-rebar-proof-punching",
};
const SLENDER: Message = Message {
    message_id: "ab-rebar-proof-slender",
};
const BUCKLING: Message = Message {
    message_id: "ab-rebar-proof-buckling",
};
const JOINT: Message = Message {
    message_id: "ab-rebar-proof-joint",
};
const FIRE_SIZE: Message = Message {
    message_id: "ab-rebar-proof-fire-size",
};
const FIRE_DEPTH: Message = Message {
    message_id: "ab-rebar-proof-fire-depth",
};
const AT_MOST: Message = Message {
    message_id: "ab-rebar-proof-at-most",
};
const AT_LEAST: Message = Message {
    message_id: "ab-rebar-proof-at-least",
};
const SLAB_LOAD: Message = Message {
    message_id: "ab-rebar-proof-slab-load",
};
const BUCKLING_LENGTH: Message = Message {
    message_id: "ab-rebar-proof-buckling-length",
};
const JOINT_LEAST: Message = Message {
    message_id: "ab-rebar-proof-joint-least",
};
const FIRE: Message = Message {
    message_id: "ab-rebar-proof-fire",
};
const FIRE_NONE: Message = Message {
    message_id: "ab-rebar-proof-fire-none",
};
const MINUTES: Message = Message {
    message_id: "ab-rebar-proof-minutes",
};

/// The rows drawn at most.
const MOST_ROWS: usize = 500;

const fn place_message(place: Place) -> Message {
    match place {
        Place::Column => Message {
            message_id: "ab-rebar-check-place-column",
        },
        Place::Bottom => Message {
            message_id: "ab-rebar-check-place-bottom",
        },
        Place::Top => Message {
            message_id: "ab-rebar-check-place-top",
        },
        Place::Ties => Message {
            message_id: "ab-rebar-check-place-ties",
        },
        Place::Mesh => Message {
            message_id: "ab-rebar-check-place-mesh",
        },
        Place::Upright => Message {
            message_id: "ab-rebar-check-place-upright",
        },
        Place::Level => Message {
            message_id: "ab-rebar-check-place-level",
        },
        Place::Stem => Message {
            message_id: "ab-rebar-check-place-stem",
        },
    }
}

const fn verdict_message(verdict: Verdict) -> Message {
    match verdict {
        Verdict::Missing => Message {
            message_id: "ab-rebar-check-missing",
        },
        Verdict::Section => Message {
            message_id: "ab-rebar-check-section",
        },
        Verdict::Forces => Message {
            message_id: "ab-rebar-check-forces",
        },
        Verdict::Least => Message {
            message_id: "ab-rebar-check-least",
        },
        Verdict::Most => Message {
            message_id: "ab-rebar-check-most",
        },
        Verdict::Enough => Message {
            message_id: "ab-rebar-check-enough",
        },
    }
}

const fn kind_message(kind: Kind) -> Message {
    match kind {
        Kind::Punching => PUNCHING,
        Kind::Slender => SLENDER,
        Kind::Buckling => BUCKLING,
        Kind::Joint => JOINT,
        Kind::FireSize => FIRE_SIZE,
        Kind::FireDepth => FIRE_DEPTH,
    }
}

/// What the figures are worked out from.
#[derive(Clone, Copy, PartialEq)]
struct With {
    acting: Acting,
    options: Options,
    proofs: rebar_proof::Options,
}

struct Figures {
    /// Whether the forces of a frame were used.
    forces: bool,
    rows: Vec<Row>,
    walls: Vec<Stand>,
    proofs: Vec<Proof>,
}

struct Outcome {
    of: Snapshot,
    with: With,
    /// The figures; `None` when the work broke off.
    figures: Option<Figures>,
}

struct Window {
    open: bool,
    with: With,
    only_lacks: bool,
    running: Option<(Snapshot, With, Receiver<Outcome>)>,
    outcome: Option<Outcome>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        with: With {
            acting: Acting::All,
            options: Options::default(),
            proofs: rebar_proof::Options::default(),
        },
        only_lacks: false,
        running: None,
        outcome: None,
    });
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

fn figures(snapshot: &Snapshot, with: With) -> Figures {
    let (case, combination) = with.acting.ids();
    let solved = if named(snapshot, LOAD_CASE).is_empty() {
        None
    } else {
        frame_diagram::solve(snapshot, case, combination)
    };
    Figures {
        forces: solved.is_some(),
        rows: rebar_check::check(snapshot, solved.as_ref(), &with.options),
        walls: rebar_check::stands(snapshot, &with.options.soil),
        proofs: rebar_proof::check(snapshot, solved.as_ref(), &with.proofs),
    }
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
                        figures: None,
                    });
                }
                Err(TryRecvError::Empty) => return,
            }
            self.running = None;
        }
        let current = |o: &Outcome| o.of.ptr_eq(snapshot) && o.with == self.with;
        if self.outcome.as_ref().is_some_and(current) {
            return;
        }
        let (send, done) = channel();
        let (of, with, ctx) = (snapshot.clone(), self.with, ctx.clone());
        self.running = Some((of.clone(), with, done));
        std::thread::spawn(move || {
            let figures = Some(figures(&of, with));
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, with, figures });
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
            .id(egui::Id::unique("ab-rebar-check"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    loads(ui, w, &snapshot, &say);
                    w.follow(&snapshot, ui.ctx());
                    chosen = body(ui, w, &selected, &say);
                    kit::fold(ui, "rebar-check-soil", &say.text(&SOIL), false, |ui| {
                        settings(ui, &mut w.with, &say);
                    });
                    kit::note(ui, &say.text(&LIMITS));
                });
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

/// The choice of the loads.
fn loads(ui: &mut Ui, w: &mut Window, snapshot: &Snapshot, say: &Say<'_>) {
    let cases = named(snapshot, LOAD_CASE);
    if cases.is_empty() {
        w.with.acting = Acting::All;
        return;
    }
    let mut offered = vec![(Acting::All, say.text(&ALL_LOADS))];
    offered.extend(cases.into_iter().map(|c| (Acting::Case(c.0), c.1)));
    offered.extend(
        named(snapshot, LOAD_COMBINATION)
            .into_iter()
            .map(|c| (Acting::Combination(c.0), c.1)),
    );
    if !offered.iter().any(|o| o.0 == w.with.acting) {
        w.with.acting = Acting::All;
    }
    kit::field(ui, &say.text(&LOADS), |ui, label| {
        let chosen = offered.iter().find(|o| o.0 == w.with.acting);
        kit::combo("ab-rebar-check-loads")
            .width(150.0)
            .selected_text(chosen.map_or("", |o| o.1.as_str()))
            .show_ui(ui, |ui| {
                for (acting, name) in &offered {
                    ui.selectable_value(&mut w.with.acting, *acting, name);
                }
            })
            .response
            .labelled_by(label);
    });
}

/// The rows of the bars and the walls; the element a click selects.
fn body(ui: &mut Ui, w: &mut Window, selected: &[ObjectId], say: &Say<'_>) -> Option<ObjectId> {
    let Some(outcome) = &w.outcome else {
        kit::note(ui, &say.text(&RUNNING));
        return None;
    };
    let Some(figures) = &outcome.figures else {
        kit::note(ui, &say.text(&FAILED));
        return None;
    };
    if figures.rows.is_empty() && figures.walls.is_empty() && figures.proofs.is_empty() {
        kit::note(ui, &say.text(&NONE));
        return None;
    }
    let forces = if figures.forces {
        &WITH_FORCES
    } else {
        &NO_FORCES
    };
    kit::note(ui, &say.text(forces));
    let lacks = |r: &&Row| r.verdict != Verdict::Enough;
    let count = figures.rows.iter().filter(lacks).count();
    ui.label(say.with(
        &SUMMARY,
        &[
            ("lacks", count.to_string()),
            ("all", figures.rows.len().to_string()),
        ],
    ));
    ui.checkbox(&mut w.only_lacks, say.text(&ONLY_LACKS));
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    let mut chosen = None;
    egui::ScrollArea::vertical()
        .id_salt("rebar-check-rows")
        .max_height(height * 9.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let shown = figures.rows.iter().filter(|r| !w.only_lacks || lacks(r));
            for r in shown.take(MOST_ROWS) {
                if bars_row(ui, r, selected.contains(&r.host), say) {
                    chosen = Some(r.host);
                }
            }
        });
    if !figures.walls.is_empty() {
        kit::muted(ui, say.text(&WALLS));
        for s in figures.walls.iter().take(MOST_ROWS) {
            if wall_row(ui, s, selected.contains(&s.wall), say) {
                chosen = Some(s.wall);
            }
        }
    }
    let shown = |p: &&Proof| !w.only_lacks || !p.holds;
    if figures.proofs.iter().any(|p| shown(&p)) {
        kit::muted(ui, say.text(&PROOFS));
        egui::ScrollArea::vertical()
            .id_salt("rebar-check-proofs")
            .max_height(height * 7.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for p in figures.proofs.iter().filter(shown).take(MOST_ROWS) {
                    if proof_row(ui, p, selected.contains(&p.host), say) {
                        chosen = Some(p.host);
                    }
                }
            });
    }
    if ui.button(say.text(&COPY)).clicked() {
        ui.ctx().copy_text(table(figures, say));
    }
    chosen
}

/// The row of the bars at one place; whether it was clicked.
fn bars_row(ui: &mut Ui, r: &Row, selected: bool, say: &Say<'_>) -> bool {
    let square = |v: f64| say.number(v * 1.0e4, 2);
    let label = format!("{}, {}", r.name, say.text(&place_message(r.place)));
    let numbers = [
        ("given", square(r.given)),
        ("least", square(r.least)),
        ("needed", square(r.needed.unwrap_or(0.0))),
    ];
    let areas = if r.needed.is_some() {
        &AREAS_FORCES
    } else {
        &AREAS
    };
    let row = kit::Row {
        label: &label,
        icon: (r.verdict != Verdict::Enough).then_some("warnings"),
        note: &say.text(&verdict_message(r.verdict)),
        selected,
        ..kit::Row::default()
    };
    kit::row(ui, &row, |_| {})
        .on_hover_text(say.with(areas, &numbers))
        .clicked()
}

/// The row of a retaining wall; whether it was clicked.
fn wall_row(ui: &mut Ui, s: &Stand, selected: bool, say: &Say<'_>) -> bool {
    let note = if s.pressure.is_finite() {
        say.with(
            &WALL_LINE,
            &[
                ("tipping", say.number(s.tipping, 2)),
                ("sliding", say.number(s.sliding, 2)),
                ("pressure", say.number(s.pressure / 1.0e3, 0)),
            ],
        )
    } else {
        say.text(&TIPS)
    };
    let row = kit::Row {
        label: &s.name,
        icon: (!s.stands).then_some("warnings"),
        note: &note,
        selected,
        ..kit::Row::default()
    };
    kit::row(ui, &row, |_| {}).clicked()
}

/// The value and the limit of a proof as they are read, and their unit.
fn figures_of(p: &Proof, say: &Say<'_>) -> (String, String, &'static str) {
    let (part, unit, decimals) = match p.kind {
        Kind::Punching => (1.0e-6, " MPa", 2),
        Kind::Slender => (1.0, "", 0),
        Kind::Buckling => (100.0, " %", 0),
        Kind::Joint => (1.0, "", 2),
        Kind::FireSize | Kind::FireDepth => (1.0e3, " mm", 0),
    };
    let number = |v: f64| say.number(v * part, decimals);
    (number(p.value), number(p.limit), unit)
}

/// The row of a proof; whether it was clicked.
fn proof_row(ui: &mut Ui, p: &Proof, selected: bool, say: &Say<'_>) -> bool {
    let (value, limit, unit) = figures_of(p, say);
    let form = if p.kind.at_least() {
        &AT_LEAST
    } else {
        &AT_MOST
    };
    let note = say.with(
        form,
        &[
            ("value", value),
            ("limit", limit),
            ("unit", unit.to_owned()),
        ],
    );
    let row = kit::Row {
        label: &format!("{}, {}", p.name, say.text(&kind_message(p.kind))),
        icon: (!p.holds).then_some("warnings"),
        note: &note,
        selected,
        ..kit::Row::default()
    };
    kit::row(ui, &row, |_| {}).clicked()
}

fn settings(ui: &mut Ui, with: &mut With, say: &Say<'_>) {
    let (options, proofs) = (&mut with.options, &mut with.proofs);
    let minutes = |m: u16| match m {
        0 => say.text(&FIRE_NONE),
        m => say.with(&MINUTES, &[("minutes", m.to_string())]),
    };
    kit::field(ui, &say.text(&FIRE), |ui, label| {
        kit::combo("ab-rebar-check-fire")
            .width(110.0)
            .selected_text(minutes(proofs.fire))
            .show_ui(ui, |ui| {
                for m in std::iter::once(0).chain(rebar_proof::FIRE) {
                    ui.selectable_value(&mut proofs.fire, m, minutes(m));
                }
            })
            .response
            .labelled_by(label);
    });
    let soil = &mut options.soil;
    let degree = 1.0_f64.to_radians();
    for (label, value, unit, range, suffix, decimals) in [
        (
            &COLUMN_LEAST,
            &mut options.column_least,
            0.01,
            0.0..=4.0,
            " %",
            1,
        ),
        (&WEIGHT, &mut soil.weight, 1.0e3, 5.0..=30.0, " kN/m³", 1),
        (&FRICTION, &mut soil.friction, degree, 0.0..=60.0, "°", 0),
        (
            &BASE_FRICTION,
            &mut soil.base_friction,
            1.0,
            0.0..=1.5,
            "",
            2,
        ),
        (
            &SURCHARGE,
            &mut soil.surcharge,
            1.0e3,
            0.0..=1000.0,
            " kN/m²",
            1,
        ),
        (
            &BEARING,
            &mut soil.bearing,
            1.0e3,
            1.0..=10_000.0,
            " kN/m²",
            0,
        ),
        (&SAFETY, &mut soil.safety, 1.0, 0.5..=10.0, "", 2),
        (
            &SLAB_LOAD,
            &mut proofs.slab_load,
            1.0e3,
            0.0..=1000.0,
            " kN/m²",
            1,
        ),
        (
            &BUCKLING_LENGTH,
            &mut proofs.buckling,
            1.0,
            0.5..=5.0,
            "",
            2,
        ),
        (&JOINT_LEAST, &mut proofs.joint, 1.0, 0.5..=5.0, "", 2),
    ] {
        let mut shown = *value / unit;
        kit::field(ui, &say.text(label), |ui, label| {
            let field = kit::number(&mut shown)
                .range(range)
                .speed(0.1)
                .max_decimals(decimals)
                .suffix(suffix);
            if ui.add(field).labelled_by(label).changed() {
                *value = shown * unit;
            }
        });
    }
}

/// The figures as cells to paste into a table.
fn table(figures: &Figures, say: &Say<'_>) -> String {
    let square = |v: f64| say.number(v * 1.0e4, 2);
    let mut out = String::new();
    for r in &figures.rows {
        let cells = [
            r.name.clone(),
            say.text(&place_message(r.place)),
            square(r.given),
            square(r.least),
            r.needed.map(square).unwrap_or_default(),
            say.text(&verdict_message(r.verdict)),
        ];
        out.push_str(&cells.join("\t"));
        out.push('\n');
    }
    for s in &figures.walls {
        let cells = [
            s.name.clone(),
            say.number(s.tipping, 2),
            say.number(s.sliding, 2),
            say.number(s.pressure / 1.0e3, 0),
        ];
        out.push_str(&cells.join("\t"));
        out.push('\n');
    }
    for p in &figures.proofs {
        let (value, limit, unit) = figures_of(p, say);
        let kind = say.text(&kind_message(p.kind));
        let cells = [p.name.as_str(), &kind, &value, &limit, unit.trim()];
        out.push_str(&cells.join("\t"));
        out.push('\n');
    }
    out
}
