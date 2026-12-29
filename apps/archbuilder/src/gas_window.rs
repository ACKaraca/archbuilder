//! The window of the gas installation: the appliances and meters with their figures, what is
//! against the rules, and the button that places what is missing.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::gas::GAS_COMPLETE;
use archbuilder_commands::run_drawings::RUN_DRAW_ISOMETRIC;
use archbuilder_model::gas::{self, Finding, Issue, Report};
use archbuilder_model::run::Class;
use archbuilder_model::{run, units};

use crate::low_voltage_window::element;
use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-gas-title",
};
const RUNNING: Message = Message {
    message_id: "ab-gas-running",
};
const FAILED: Message = Message {
    message_id: "ab-gas-failed",
};
const NONE: Message = Message {
    message_id: "ab-gas-none",
};
const APPLIANCES: Message = Message {
    message_id: "ab-gas-appliances",
};
const APPLIANCE: Message = Message {
    message_id: "ab-gas-appliance",
};
const METER: Message = Message {
    message_id: "ab-gas-meter",
};
const FINDINGS: Message = Message {
    message_id: "ab-gas-findings",
};
const GOOD: Message = Message {
    message_id: "ab-gas-good",
};
const COMPLETE: Message = Message {
    message_id: "ab-gas-complete",
};
const COMPLETE_HINT: Message = Message {
    message_id: "ab-gas-complete-hint",
};
const ISOMETRIC: Message = Message {
    message_id: "ab-gas-isometric",
};
const LIMITS: Message = Message {
    message_id: "ab-gas-limits",
};

const fn issue_message(issue: Issue) -> Message {
    match issue {
        Issue::Place => Message {
            message_id: "ab-gas-place",
        },
        Issue::Small => Message {
            message_id: "ab-gas-small-room",
        },
        Issue::Air => Message {
            message_id: "ab-gas-air",
        },
        Issue::Vent => Message {
            message_id: "ab-gas-vent",
        },
        Issue::Detector => Message {
            message_id: "ab-gas-detector",
        },
        Issue::Flue => Message {
            message_id: "ab-gas-flue",
        },
        Issue::Opening => Message {
            message_id: "ab-gas-terminal-opening",
        },
        Issue::Ground => Message {
            message_id: "ab-gas-terminal-ground",
        },
        Issue::Terminals => Message {
            message_id: "ab-gas-terminals",
        },
        Issue::Meter => Message {
            message_id: "ab-gas-no-meter",
        },
        Issue::MeterSize => Message {
            message_id: "ab-gas-meter-size",
        },
        Issue::Quake => Message {
            message_id: "ab-gas-quake-valve",
        },
        Issue::Gap => Message {
            message_id: "ab-gas-gap",
        },
    }
}

struct Window {
    open: bool,
    worked: Worked<(Report, Vec<ObjectId>)>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            worked: Worked::new(),
        })
    };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// The check and the systems of gas that have pipes.
fn work(snapshot: &arc_doc::Snapshot) -> (Report, Vec<ObjectId>) {
    let mut systems: Vec<ObjectId> = run::all(snapshot)
        .into_iter()
        .filter_map(|d| d.system)
        .filter(|s| s.class == Class::Gas)
        .map(|s| s.id)
        .collect();
    systems.sort();
    systems.dedup();
    (gas::check(snapshot), systems)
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
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-gas"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 18.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let Some(done) = w.worked.follow(&snapshot, ui.ctx(), work) else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some((report, systems)) = done else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                tall(ui, |ui| {
                    body(ui, report, systems, &selected, &say, &mut started);
                });
            });
        w.open = stays;
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn body(
    ui: &mut Ui,
    report: &Report,
    systems: &[ObjectId],
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    if report.appliances.is_empty() {
        kit::note(ui, &say.text(&NONE));
    } else {
        let flow: f64 = report.appliances.iter().map(|a| a.flow).sum();
        let total = [
            ("power", say.number(flow * gas::HEAT, 0)),
            ("flow", say.number(flow, 1)),
        ];
        kit::muted(ui, say.with(&APPLIANCES, &total));
    }
    for a in &report.appliances {
        let note = say.with(
            &APPLIANCE,
            &[
                ("kind", a.kind.letter().to_owned()),
                ("power", say.number(a.power(), 0)),
                ("flow", say.number(a.flow, 1)),
            ],
        );
        let label = match &a.room {
            Some((_, room)) => format!("{} · {room}", a.name),
            None => a.name.clone(),
        };
        element(ui, (a.id, &label, &note), None, selected, started);
    }
    for m in &report.meters {
        let words = [
            ("flow", say.number(m.flow, 1)),
            ("most", say.number(m.most, 1)),
        ];
        let note = say.with(&METER, &words);
        element(ui, (m.id, &m.name, &note), None, selected, started);
    }
    if !report.findings.is_empty() {
        kit::muted(ui, say.text(&FINDINGS));
    } else if !report.appliances.is_empty() {
        ui.label(say.text(&GOOD));
    }
    for f in &report.findings {
        let note = figures(f, say);
        // Terminals have no name of their own: their note says it all.
        let (label, note) = if f.name.is_empty() {
            (note.as_str(), "")
        } else {
            (f.name.as_str(), note.as_str())
        };
        let warning = Some("warnings");
        element(ui, (f.element, label, note), warning, selected, started);
    }
    ui.separator();
    let placed = [Issue::Vent, Issue::Detector, Issue::Flue];
    let missing = (report.findings.iter()).any(|f| placed.contains(&f.issue));
    if kit::primary(ui, &say.text(&COMPLETE), missing)
        .on_hover_text(say.text(&COMPLETE_HINT))
        .clicked()
    {
        started.push(Intent::new(GAS_COMPLETE));
    }
    let drawn = ui.add_enabled(!systems.is_empty(), egui::Button::new(say.text(&ISOMETRIC)));
    if drawn.clicked() {
        let systems: Vec<String> = systems.iter().map(ToString::to_string).collect();
        started.push(Intent::new(RUN_DRAW_ISOMETRIC).with("systems", systems));
    }
    kit::note(ui, &say.text(&LIMITS));
}

/// What is wrong, with its figures.
fn figures(f: &Finding, say: &Say<'_>) -> String {
    let digits = match f.issue {
        Issue::Vent => 0,
        Issue::Small | Issue::Air | Issue::MeterSize => 1,
        _ => 2,
    };
    let [value, limit] = f.figures.unwrap_or_default();
    let words = [
        ("value", say.number(value, digits)),
        ("limit", say.number(limit, digits)),
    ];
    say.with(&issue_message(f.issue), &words)
}
