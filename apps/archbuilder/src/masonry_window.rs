//! The window of the masonry check: the bearing walls, their openings and the building beside what
//! the earthquake code asks for, and a button that places the missing ties and bond beams. The
//! figures are worked out again after every change of the model while the window is open.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::masonry::PLACE;
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::masonry::{self, Build, Kind, Options, Report, Row, Unit};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-masonry-title",
};
const NONE: Message = Message {
    message_id: "ab-masonry-none",
};
const BUILD: Message = Message {
    message_id: "ab-masonry-build",
};
const UNIT: Message = Message {
    message_id: "ab-masonry-unit",
};
const MILD: Message = Message {
    message_id: "ab-masonry-mild",
};
const UNIT_STRENGTH: Message = Message {
    message_id: "ab-masonry-unit-strength",
};
const WALL_STRENGTH: Message = Message {
    message_id: "ab-masonry-wall-strength",
};
const SHEAR_STRENGTH: Message = Message {
    message_id: "ab-masonry-shear-strength",
};
const STRENGTHS: Message = Message {
    message_id: "ab-masonry-strengths",
};
const SUMMARY: Message = Message {
    message_id: "ab-masonry-summary",
};
const ONLY_LACKS: Message = Message {
    message_id: "ab-masonry-only-lacks",
};
const PLACE_TIES: Message = Message {
    message_id: "ab-masonry-place",
};
const LIMITS: Message = Message {
    message_id: "ab-masonry-limits",
};
const COPY: Message = Message {
    message_id: "ab-pressure-copy",
};
const AT_MOST: Message = Message {
    message_id: "ab-rebar-proof-at-most",
};
const AT_LEAST: Message = Message {
    message_id: "ab-rebar-proof-at-least",
};

/// The rows drawn at most.
const MOST_ROWS: usize = 500;

const fn build_message(build: Build) -> Message {
    match build {
        Build::Plain => Message {
            message_id: "ab-masonry-build-plain",
        },
        Build::Confined => Message {
            message_id: "ab-masonry-build-confined",
        },
        Build::Reinforced => Message {
            message_id: "ab-masonry-build-reinforced",
        },
    }
}

const fn unit_message(unit: Unit) -> Message {
    match unit {
        Unit::Brick => Message {
            message_id: "ab-masonry-unit-brick",
        },
        Unit::HollowBrick => Message {
            message_id: "ab-masonry-unit-hollow-brick",
        },
        Unit::Concrete => Message {
            message_id: "ab-masonry-unit-concrete",
        },
        Unit::Aerated => Message {
            message_id: "ab-masonry-unit-aerated",
        },
        Unit::Stone => Message {
            message_id: "ab-masonry-unit-stone",
        },
    }
}

const fn kind_message(kind: Kind) -> Message {
    match kind {
        Kind::Height => Message {
            message_id: "ab-masonry-kind-height",
        },
        Kind::ShearX => Message {
            message_id: "ab-masonry-kind-shear-x",
        },
        Kind::ShearY => Message {
            message_id: "ab-masonry-kind-shear-y",
        },
        Kind::Load => Message {
            message_id: "ab-masonry-kind-load",
        },
        Kind::Thickness => Message {
            message_id: "ab-masonry-kind-thickness",
        },
        Kind::Slender => Message {
            message_id: "ab-masonry-kind-slender",
        },
        Kind::Free => Message {
            message_id: "ab-masonry-kind-free",
        },
        Kind::Opening => Message {
            message_id: "ab-masonry-kind-opening",
        },
        Kind::Openings => Message {
            message_id: "ab-masonry-kind-openings",
        },
        Kind::Corner => Message {
            message_id: "ab-masonry-kind-corner",
        },
        Kind::Between => Message {
            message_id: "ab-masonry-kind-between",
        },
        Kind::Crossing => Message {
            message_id: "ab-masonry-kind-crossing",
        },
        Kind::Ties => Message {
            message_id: "ab-masonry-kind-ties",
        },
        Kind::Bond => Message {
            message_id: "ab-masonry-kind-bond",
        },
        Kind::Slab => Message {
            message_id: "ab-masonry-kind-slab",
        },
        Kind::RatioX => Message {
            message_id: "ab-masonry-kind-ratio-x",
        },
        Kind::RatioY => Message {
            message_id: "ab-masonry-kind-ratio-y",
        },
    }
}

struct Window {
    open: bool,
    options: Options,
    unit: Unit,
    only_lacks: bool,
    found: Option<(Snapshot, Options, Report)>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        options: Options::default(),
        unit: Unit::default(),
        only_lacks: false,
        found: None,
    });
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.found = None;
    });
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
        let current = |f: &(Snapshot, Options, Report)| f.0.ptr_eq(&snapshot) && f.1 == w.options;
        if !w.found.as_ref().is_some_and(current) {
            let report = masonry::check(&snapshot, &w.options);
            w.found = Some((snapshot, w.options, report));
        }
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let selected: Vec<ObjectId> = cx
            .view
            .as_ref()
            .map_or_else(Vec::new, |v| v.selection().to_vec());
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-masonry"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 17.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    form(ui, w, &say);
                    made = results(ui, w, &selected, &say);
                    kit::note(ui, &say.text(&LIMITS));
                });
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn form(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    kit::field(ui, &say.text(&BUILD), |ui, label| {
        kit::combo("ab-masonry-build")
            .selected_text(say.text(&build_message(w.options.build)))
            .show_ui(ui, |ui| {
                for build in Build::ALL {
                    let text = say.text(&build_message(build));
                    ui.selectable_value(&mut w.options.build, build, text);
                }
            })
            .response
            .labelled_by(label);
    });
    let unit = w.unit;
    kit::field(ui, &say.text(&UNIT), |ui, label| {
        kit::combo("ab-masonry-unit")
            .selected_text(say.text(&unit_message(w.unit)))
            .show_ui(ui, |ui| {
                for unit in Unit::ALL {
                    ui.selectable_value(&mut w.unit, unit, say.text(&unit_message(unit)));
                }
            })
            .response
            .labelled_by(label);
    });
    if unit != w.unit {
        w.options = w.options.laid_of(w.unit);
    }
    ui.checkbox(&mut w.options.mild, say.text(&MILD));
    kit::fold(
        ui,
        "masonry-strengths",
        &say.text(&STRENGTHS),
        false,
        |ui| {
            let o = &mut w.options;
            for (label, value, most) in [
                (&UNIT_STRENGTH, &mut o.unit, 100.0),
                (&WALL_STRENGTH, &mut o.wall, 50.0),
                (&SHEAR_STRENGTH, &mut o.shear, 5.0),
            ] {
                let mut shown = *value / 1.0e6;
                kit::field(ui, &say.text(label), |ui, label| {
                    let field = kit::number(&mut shown)
                        .range(0.05..=most)
                        .speed(0.05)
                        .max_decimals(2);
                    if ui.add(field).labelled_by(label).changed() {
                        *value = shown * 1.0e6;
                    }
                });
            }
        },
    );
}

/// The value and the limit of a row as they are read, and their unit.
fn figures(r: &Row, say: &Say<'_>) -> (String, String, &'static str) {
    let (part, unit, decimals) = match r.kind {
        Kind::ShearX | Kind::ShearY | Kind::Load | Kind::Openings | Kind::Bond => (100.0, " %", 0),
        Kind::Thickness | Kind::Slab => (100.0, " cm", 1),
        Kind::Slender => (1.0, "", 1),
        Kind::Ties => (1.0, "", 0),
        Kind::RatioX | Kind::RatioY => (1.0, " m/m²", 2),
        _ => (1.0, " m", 2),
    };
    let number = |v: f64| say.number(v * part, decimals);
    (number(r.value), number(r.limit), unit)
}

fn results(ui: &mut Ui, w: &mut Window, selected: &[ObjectId], say: &Say<'_>) -> Option<Action> {
    let (_, _, report) = w.found.as_ref()?;
    if report.walls == 0 {
        kit::note(ui, &say.text(&NONE));
        return None;
    }
    let lacks = report.rows.iter().filter(|r| !r.holds).count();
    ui.label(say.with(
        &SUMMARY,
        &[
            ("lacks", lacks.to_string()),
            ("all", report.rows.len().to_string()),
            ("walls", report.walls.to_string()),
        ],
    ));
    ui.checkbox(&mut w.only_lacks, say.text(&ONLY_LACKS));
    let mut made = None;
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("masonry-rows")
        .max_height(height * 12.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let shown = report.rows.iter().filter(|r| !w.only_lacks || !r.holds);
            for r in shown.take(MOST_ROWS) {
                let (value, limit, unit) = figures(r, say);
                let form = if r.kind.at_least() {
                    &AT_LEAST
                } else {
                    &AT_MOST
                };
                let words = [
                    ("value", value),
                    ("limit", limit),
                    ("unit", unit.to_owned()),
                ];
                let row = kit::Row {
                    label: &format!("{}, {}", r.name, say.text(&kind_message(r.kind))),
                    icon: (!r.holds).then_some("warnings"),
                    note: &say.with(form, &words),
                    selected: selected.contains(&r.of),
                    ..kit::Row::default()
                };
                if kit::row(ui, &row, |_| {}).clicked() {
                    made = Some(Action::Start(
                        Intent::new(OBJECT_SELECT).with("objects", vec![r.of.to_string()]),
                    ));
                }
            }
        });
    ui.horizontal(|ui| {
        let ties = report.ties.len();
        let words = [
            ("ties", ties.to_string()),
            ("beams", report.bonds.len().to_string()),
        ];
        let any = ties + report.bonds.len() > 0;
        if any && kit::primary(ui, &say.with(&PLACE_TIES, &words), true).clicked() {
            let ties = w.options.build == Build::Confined;
            made = Some(Action::Start(Intent::new(PLACE).with("ties", ties)));
        }
        if ui.button(say.text(&COPY)).clicked() {
            let mut out = String::new();
            for r in &report.rows {
                let (value, limit, unit) = figures(r, say);
                let kind = say.text(&kind_message(r.kind));
                out.push_str(&[r.name.as_str(), &kind, &value, &limit, unit.trim()].join("\t"));
                out.push('\n');
            }
            ui.ctx().copy_text(out);
        }
    });
    made
}
