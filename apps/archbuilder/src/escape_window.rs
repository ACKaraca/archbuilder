//! The window of the escape lighting: the emergency lights and exit signs of each storey, the
//! places without them, and the button that hangs what is missing.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::escape_lighting::ESCAPE_LIGHTING_LAY_OUT;
use archbuilder_model::escape_lighting::{self, Finding, Storey, Why};
use archbuilder_model::units;

use crate::low_voltage_window::element;
use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::worked::Worked;

const TITLE: Message = Message {
    message_id: "ab-escape-title",
};
const RUNNING: Message = Message {
    message_id: "ab-escape-running",
};
const FAILED: Message = Message {
    message_id: "ab-escape-failed",
};
const NONE: Message = Message {
    message_id: "ab-escape-none",
};
const STOREY: Message = Message {
    message_id: "ab-escape-storey",
};
const NO_WAY: Message = Message {
    message_id: "ab-escape-no-way",
};
const GOOD: Message = Message {
    message_id: "ab-escape-good",
};
const LAY_OUT: Message = Message {
    message_id: "ab-escape-lay-out",
};
const LAY_OUT_HINT: Message = Message {
    message_id: "ab-escape-lay-out-hint",
};
const LIMITS: Message = Message {
    message_id: "ab-escape-limits",
};

const fn dark(why: Why) -> Message {
    match why {
        Why::Exit => Message {
            message_id: "ab-escape-dark-exit",
        },
        Why::Stair => Message {
            message_id: "ab-escape-dark-stair",
        },
        Why::Turn => Message {
            message_id: "ab-escape-dark-turn",
        },
        Why::Way => Message {
            message_id: "ab-escape-dark-way",
        },
        Why::Open => Message {
            message_id: "ab-escape-dark-open",
        },
    }
}

const fn unsigned(why: Why) -> Message {
    match why {
        Why::Exit => Message {
            message_id: "ab-escape-sign-exit",
        },
        Why::Stair => Message {
            message_id: "ab-escape-sign-stair",
        },
        Why::Turn | Why::Way | Why::Open => Message {
            message_id: "ab-escape-sign-turn",
        },
    }
}

struct Window {
    open: bool,
    worked: Worked<Vec<Storey>>,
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
            .id(egui::Id::unique("ab-escape-lighting"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 18.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let Some(done) = w
                    .worked
                    .follow(&snapshot, ui.ctx(), escape_lighting::report)
                else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some(report) = done else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                tall(ui, |ui| {
                    body(ui, report, &selected, &say, &mut started);
                });
            });
        w.open = stays;
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn body(
    ui: &mut Ui,
    storeys: &[Storey],
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    if storeys.is_empty() {
        kit::note(ui, &say.text(&NONE));
        return;
    }
    let mut missing = false;
    for s in storeys {
        let words = [
            ("name", s.name.clone()),
            ("lights", s.lights.to_string()),
            ("signs", s.signs.to_string()),
        ];
        kit::muted(ui, say.with(&STOREY, &words));
        if s.findings.is_empty() {
            ui.label(say.text(&GOOD));
        }
        for f in &s.findings {
            let (id, name, note) = match f {
                Finding::Dark(id, name, why, n) => (
                    *id,
                    name,
                    say.with(&dark(*why), &[("count", n.to_string())]),
                ),
                Finding::NoSign(id, name, why, n) => {
                    let note = say.with(&unsigned(*why), &[("count", n.to_string())]);
                    (*id, name, note)
                }
                Finding::NoWay(id, name) => (*id, name, say.text(&NO_WAY)),
            };
            missing |= !matches!(f, Finding::NoWay(..));
            element(ui, (id, name, &note), Some("warnings"), selected, started);
        }
    }
    ui.separator();
    if kit::primary(ui, &say.text(&LAY_OUT), missing)
        .on_hover_text(say.text(&LAY_OUT_HINT))
        .clicked()
    {
        started.push(Intent::new(ESCAPE_LIGHTING_LAY_OUT));
    }
    kit::note(ui, &say.text(&LIMITS));
}
