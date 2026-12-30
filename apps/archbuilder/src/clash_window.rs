//! The window of the clash rules of the project: which elements are checked against which, how deep
//! an overlap has to be and how near two elements may come. The issues panel checks the rules.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_io::clash::{CLASH_RULE_DELETE, CLASH_RULE_SAVE};
use archbuilder_model::coordination::{self, ClashRule, Side};
use archbuilder_model::types::{self, VIEW_FILTER};
use archbuilder_model::{spatial, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-clash-title",
};
const HINT: Message = Message {
    message_id: "ab-clash-hint",
};
const NEW: Message = Message {
    message_id: "ab-clash-new",
};
const NAME: Message = Message {
    message_id: "ab-clash-name",
};
const FIRST: Message = Message {
    message_id: "ab-clash-first",
};
const SECOND: Message = Message {
    message_id: "ab-clash-second",
};
const EVERY: Message = Message {
    message_id: "ab-clash-every",
};
const FILTER: Message = Message {
    message_id: "ab-clash-filter",
};
const NO_FILTER: Message = Message {
    message_id: "ab-clash-no-filter",
};
const DEPTH: Message = Message {
    message_id: "ab-clash-depth",
};
const CLEARANCE: Message = Message {
    message_id: "ab-clash-clearance",
};
const SAVE: Message = Message {
    message_id: "ab-clash-save",
};
const DELETE: Message = Message {
    message_id: "ab-clash-delete",
};

/// The element kinds to choose from, those that belong together under one name.
const KINDS: [(Message, &[&str]); 15] = [
    (
        Message {
            message_id: "ab-graphics-cat-wall",
        },
        &["wall"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-floor",
        },
        &["floor"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-roof",
        },
        &["roof", "roof_extrusion"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-ceiling",
        },
        &["ceiling"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-door",
        },
        &["door"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-window",
        },
        &["window"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-stair",
        },
        &["stair"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-ramp",
        },
        &["ramp"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-railing",
        },
        &["railing"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-component",
        },
        &["component"],
    ),
    (
        Message {
            message_id: "ab-clash-kind-runs",
        },
        &["run"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-column",
        },
        &["column"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-framing",
        },
        &["beam", "truss", "beam_system"],
    ),
    (
        Message {
            message_id: "ab-graphics-cat-foundation",
        },
        &["foundation"],
    ),
    (
        Message {
            message_id: "ab-clash-kind-links",
        },
        &["link"],
    ),
];

struct Window {
    open: bool,
    /// The rule as the project has it, `None` for a new one, and as it is typed.
    shown: Option<(Option<ClashRule>, ClashRule)>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        open: false,
        shown: None,
    }) };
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
            w.shown = None;
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let all = coordination::rules(&snapshot);
        // A rule that was saved, changed elsewhere or undone is shown as the project has it now.
        if let Some((kept, typed)) = &w.shown
            && !kept.as_ref().is_some_and(|k| all.contains(k))
        {
            let name = typed.name.trim();
            match all.iter().find(|r| r.name == name) {
                Some(now) if kept.is_some() || now == typed => {
                    w.shown = Some((Some(now.clone()), now.clone()));
                }
                None if kept.is_some() => w.shown = None,
                _ => {}
            }
        }
        if w.shown.is_none() {
            w.shown = all.first().map(|r| (Some(r.clone()), r.clone()));
        }
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-clash"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                kit::note(ui, &say.text(&HINT));
                choose(ui, w, &all, &say);
                if let Some((kept, typed)) = &mut w.shown {
                    made = form(ui, kept.as_ref(), typed, &snapshot, &say);
                }
            });
        w.open = stays;
        cx.actions.extend(made.map(Action::Intent));
    });
}

/// The list of the rules, and the button that starts a new one.
fn choose(ui: &mut Ui, w: &mut Window, all: &[ClashRule], say: &Say<'_>) {
    ui.horizontal_wrapped(|ui| {
        for rule in all {
            let on = matches!(&w.shown, Some((Some(k), _)) if k.name == rule.name);
            if ui.selectable_label(on, &rule.name).clicked() && !on {
                w.shown = Some((Some(rule.clone()), rule.clone()));
            }
        }
        if ui.button(say.text(&NEW)).clicked() {
            let name = say.text(&NEW);
            let free = std::iter::once(name.clone())
                .chain((2..).map(|n| format!("{name} {n}")))
                .find(|n| all.iter().all(|r| r.name != *n));
            let rule = ClashRule {
                name: free.unwrap_or(name),
                first: Side {
                    kinds: vec!["run".to_owned()],
                    filter: None,
                },
                second: Side::default(),
                tolerance: 0.005,
                clearance: 0.0,
            };
            w.shown = Some((None, rule));
        }
    });
}

fn form(
    ui: &mut Ui,
    kept: Option<&ClashRule>,
    typed: &mut ClashRule,
    snapshot: &Snapshot,
    say: &Say<'_>,
) -> Option<Intent> {
    kit::field(ui, &say.text(&NAME), |ui, label| {
        ui.add(kit::edit(&mut typed.name).char_limit(100))
            .labelled_by(label);
    });
    let filters: Vec<String> = spatial::objects(snapshot, VIEW_FILTER)
        .iter()
        .filter_map(|f| types::text(&f.values, 0).map(str::to_owned))
        .collect();
    side(ui, &FIRST, &mut typed.first, &filters, say);
    side(ui, &SECOND, &mut typed.second, &filters, say);
    ui.separator();
    for (message, value, range) in [
        (&DEPTH, &mut typed.tolerance, 0.1..=1000.0),
        (&CLEARANCE, &mut typed.clearance, 0.0..=10_000.0),
    ] {
        kit::field(ui, &say.text(message), |ui, label| {
            let mut millimeters = *value * 1000.0;
            let field = kit::number(&mut millimeters).range(range).speed(1.0);
            if ui.add(field).labelled_by(label).changed() {
                *value = (millimeters * 10.0).round() / 10_000.0;
            }
        });
    }
    let mut made = None;
    ui.horizontal(|ui| {
        let changed = kept != Some(&*typed) && !typed.name.trim().is_empty();
        if kit::primary(ui, &say.text(&SAVE), changed).clicked() {
            typed.name = typed.name.trim().to_owned();
            made = Some(save(kept, typed));
        }
        if let Some(kept) = kept
            && ui.button(say.text(&DELETE)).clicked()
        {
            made = Some(Intent::new(CLASH_RULE_DELETE).with("name", kept.name.clone()));
        }
    });
    made
}

/// The kinds of one side in three columns, and its filter.
fn side(ui: &mut Ui, title: &Message, side: &mut Side, filters: &[String], say: &Say<'_>) {
    ui.separator();
    let title = say.text(title);
    ui.horizontal(|ui| {
        ui.label(&title);
        if side.kinds.is_empty() {
            kit::muted(ui, say.text(&EVERY));
        }
    });
    egui::Grid::new(("clash-side", &title)).show(ui, |ui| {
        for (at, (name, kinds)) in KINDS.iter().enumerate() {
            let mut on = kinds.iter().any(|k| side.kinds.iter().any(|s| s == k));
            if ui.checkbox(&mut on, say.text(name)).changed() {
                side.kinds.retain(|s| !kinds.contains(&s.as_str()));
                if on {
                    side.kinds.extend(kinds.iter().map(|k| (*k).to_owned()));
                }
            }
            if at % 3 == 2 {
                ui.end_row();
            }
        }
    });
    if filters.is_empty() && side.filter.is_none() {
        return;
    }
    kit::field(ui, &say.text(&FILTER), |ui, _| {
        let none = say.text(&NO_FILTER);
        kit::combo(("clash-filter", &title))
            .selected_text(side.filter.clone().unwrap_or_else(|| none.clone()))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut side.filter, None, none);
                for name in filters {
                    ui.selectable_value(&mut side.filter, Some(name.clone()), name);
                }
            });
    });
}

fn save(kept: Option<&ClashRule>, rule: &ClashRule) -> Intent {
    let mut intent = Intent::new(CLASH_RULE_SAVE)
        .with("name", rule.name.clone())
        .with("first", rule.first.kinds.clone())
        .with("second", rule.second.kinds.clone())
        .with("tolerance", rule.tolerance)
        .with("clearance", rule.clearance);
    if let Some(kept) = kept {
        intent = intent.with("replaces", kept.name.clone());
    }
    for (key, side) in [
        ("first_filter", &rule.first),
        ("second_filter", &rule.second),
    ] {
        if let Some(filter) = &side.filter {
            intent = intent.with(key, filter.clone());
        }
    }
    intent
}
