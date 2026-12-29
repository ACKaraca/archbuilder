//! The window of how a stair is built: a cast slab or beams and treads with their sizes and
//! materials, and how much of what they can take is used.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::rebar::REBAR_AREA;
use archbuilder_commands::stair_frame::STAIR_BUILD;
use archbuilder_model::material::element_material;
use archbuilder_model::stair_check::{self, Checked, Load, What};
use archbuilder_model::stair_frame::{Build, Carriage};
use archbuilder_model::types::{self, STAIR};
use archbuilder_model::{spatial, units};

use crate::performance_window::{Message, Say, list, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-stairs-title",
};
const SELECT: Message = Message {
    message_id: "ab-stairs-select",
};
const SLAB: Message = Message {
    message_id: "ab-stairs-slab",
};
const TWO_BEAMS: Message = Message {
    message_id: "ab-stairs-two-beams",
};
const MIDDLE_BEAM: Message = Message {
    message_id: "ab-stairs-middle-beam",
};
const CHEEKS: Message = Message {
    message_id: "ab-stairs-cheeks",
};
const WIDTH: Message = Message {
    message_id: "ab-stairs-width",
};
const DEPTH: Message = Message {
    message_id: "ab-stairs-depth",
};
const PLATE: Message = Message {
    message_id: "ab-stairs-plate",
};
const OPEN: Message = Message {
    message_id: "ab-stairs-open",
};
const MATERIAL: Message = Message {
    message_id: "ab-stairs-material",
};
const TREADS: Message = Message {
    message_id: "ab-stairs-treads",
};
const SAME: Message = Message {
    message_id: "ab-stairs-same",
};
const APPLY: Message = Message {
    message_id: "ab-stairs-apply",
};
const LIVE: Message = Message {
    message_id: "ab-stairs-live",
};
const RUN: Message = Message {
    message_id: "ab-stairs-run",
};
const NO_BARS: Message = Message {
    message_id: "ab-stairs-no-bars",
};
const BARS: Message = Message {
    message_id: "ab-stairs-bars",
};
const HOLDS: Message = Message {
    message_id: "ab-stairs-holds",
};
const WEAK: Message = Message {
    message_id: "ab-stairs-weak",
};
const HINT: Message = Message {
    message_id: "ab-stairs-hint",
};
const USE_BARS: Message = Message {
    message_id: "ab-stairs-use-bars",
};
const USE_DEPTH: Message = Message {
    message_id: "ab-stairs-use-depth",
};
const USE_BEAM: Message = Message {
    message_id: "ab-stairs-use-beam",
};
const USE_SHEAR: Message = Message {
    message_id: "ab-stairs-use-shear",
};
const USE_SAG: Message = Message {
    message_id: "ab-stairs-use-sag",
};
const USE_TREAD: Message = Message {
    message_id: "ab-stairs-use-tread",
};
const USE_TREAD_SAG: Message = Message {
    message_id: "ab-stairs-use-tread-sag",
};

/// The ways a stair is carried, as they are offered.
const WAYS: [(Carriage, &Message); 4] = [
    (Carriage::Slab, &SLAB),
    (Carriage::TwoBeams, &TWO_BEAMS),
    (Carriage::MiddleBeam, &MIDDLE_BEAM),
    (Carriage::Cheeks, &CHEEKS),
];

const fn what(of: What) -> &'static Message {
    match of {
        What::Bars => &USE_BARS,
        What::Depth => &USE_DEPTH,
        What::Beam => &USE_BEAM,
        What::Shear => &USE_SHEAR,
        What::Sag => &USE_SAG,
        What::Tread => &USE_TREAD,
        What::TreadSag => &USE_TREAD_SAG,
    }
}

struct Window {
    open: bool,
    /// The stairs selected the last time, whose first one was read into the fields.
    selected: Vec<ObjectId>,
    build: Build,
    material: String,
    treads: String,
    /// The live load, in kN on a square meter.
    live: f64,
}

impl Window {
    const fn new() -> Self {
        Self {
            open: false,
            selected: Vec::new(),
            build: Build::usual(Carriage::Slab),
            material: String::new(),
            treads: String::new(),
            live: 3.5,
        }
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
        let stairs: Vec<ObjectId> = cx.view.as_ref().map_or_else(Vec::new, |v| {
            let is = |id: &ObjectId| spatial::type_of(&snapshot, *id).as_deref() == Some(STAIR);
            v.selection().iter().copied().filter(is).collect()
        });
        let first = stairs.first().and_then(|id| spatial::get(&snapshot, *id));
        if stairs != w.selected {
            if let Some(stair) = &first {
                w.build = Build::from_values(&stair.values);
                w.material = element_material(&snapshot, STAIR, stair);
                w.treads = types::text(&stair.values, types::stair::TREAD_MATERIAL)
                    .unwrap_or_default()
                    .to_owned();
            }
            w.selected.clone_from(&stairs);
        }
        let load = Load {
            area: w.live * 1000.0,
            ..Load::default()
        };
        let checked = first
            .as_ref()
            .and_then(|s| stair_check::check(&snapshot, s, &load));
        let mut made = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-stair-build"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    made.extend(form(ui, w, &say, || {
                        archbuilder_model::material::Library::of(&snapshot)
                            .iter()
                            .map(|(_, m)| m.name.clone())
                            .collect()
                    }));
                    ui.separator();
                    kit::field(ui, &say.text(&LIVE), |ui, label| {
                        ui.add(kit::number(&mut w.live).range(0.5..=20.0).max_decimals(1))
                            .labelled_by(label);
                    });
                    if let Some(checked) = &checked {
                        made.extend(result(ui, checked, &stairs, &say));
                    }
                });
            });
        if !stays {
            *w = Window::new();
        }
        cx.actions.extend(made.into_iter().map(Action::Intent));
    });
}

/// The identifiers of `stairs` as a command takes them.
fn ids(stairs: &[ObjectId]) -> Vec<String> {
    stairs.iter().map(ToString::to_string).collect()
}

fn form(
    ui: &mut Ui,
    w: &mut Window,
    say: &Say<'_>,
    names: impl Fn() -> Vec<String>,
) -> Option<Intent> {
    let any = !w.selected.is_empty();
    if !any {
        kit::note(ui, &say.text(&SELECT));
    }
    for (way, label) in WAYS {
        if ui.radio(w.build.carriage == way, say.text(label)).clicked() {
            w.build = Build {
                open: w.build.open,
                ..Build::usual(way)
            };
        }
    }
    let framed = w.build.framed();
    if framed {
        for (label, value, range) in [
            (&WIDTH, &mut w.build.beam_width, 5.0..=500.0),
            (&DEPTH, &mut w.build.beam_depth, 50.0..=1000.0),
            (&PLATE, &mut w.build.plate, 5.0..=200.0),
        ] {
            kit::field(ui, &say.text(label), |ui, label| {
                let mut shown = *value * 1000.0;
                let typed = ui
                    .add(kit::number(&mut shown).range(range).max_decimals(1))
                    .labelled_by(label);
                if typed.changed() {
                    *value = shown / 1000.0;
                }
            });
        }
        ui.checkbox(&mut w.build.open, say.text(&OPEN));
    }
    material(
        ui,
        "ab-stair-material",
        (&MATERIAL, None),
        &mut w.material,
        say,
        &names,
    );
    if framed {
        let same = say.text(&SAME);
        material(
            ui,
            "ab-stair-treads",
            (&TREADS, Some(&same)),
            &mut w.treads,
            say,
            &names,
        );
    }
    if !kit::primary(ui, &say.text(&APPLY), any).clicked() {
        return None;
    }
    let mut intent = Intent::new(STAIR_BUILD)
        .with("stairs", ids(&w.selected))
        .with("carriage", w.build.carriage.name())
        .with("material", w.material.clone());
    if framed {
        intent = intent
            .with("beam_width", w.build.beam_width)
            .with("beam_depth", w.build.beam_depth)
            .with("plate", w.build.plate)
            .with("open", w.build.open)
            .with("tread_material", w.treads.clone());
    }
    Some(intent)
}

/// The choice of a material from the ones of the project; `none` is offered for no name.
fn material(
    ui: &mut Ui,
    salt: &str,
    (label, none): (&Message, Option<&str>),
    chosen: &mut String,
    say: &Say<'_>,
    names: &impl Fn() -> Vec<String>,
) {
    kit::field(ui, &say.text(label), |ui, _| {
        let shown = if chosen.is_empty() {
            none.unwrap_or("–").to_owned()
        } else {
            chosen.clone()
        };
        kit::combo(salt).selected_text(shown).show_ui(ui, |ui| {
            if let Some(none) = none {
                ui.selectable_value(chosen, String::new(), none);
            }
            for name in names() {
                ui.selectable_value(chosen, name.clone(), name);
            }
        });
    });
}

/// How much is used, run by run, and the bars a cast stair asks for.
fn result(ui: &mut Ui, checked: &Checked, stairs: &[ObjectId], say: &Say<'_>) -> Option<Intent> {
    let rows: Vec<(String, String)> = checked
        .uses
        .iter()
        .map(|u| {
            let span = checked.spans.get(u.run).copied().unwrap_or_default();
            let named = [
                ("run", (u.run + 1).to_string()),
                ("span", say.number(span, 2)),
                ("what", say.text(what(u.what))),
            ];
            let part = if u.part.is_finite() {
                format!("{} %", say.number(u.part.min(9.99) * 100.0, 0))
            } else {
                say.text(&NO_BARS)
            };
            (say.with(&RUN, &named), part)
        })
        .collect();
    list(ui, "stair-uses", &rows);
    kit::note(ui, &say.text(if checked.holds() { &HOLDS } else { &WEAK }));
    kit::muted(ui, say.text(&HINT));
    let slab = checked.slab.as_ref()?;
    let asked = slab.needed.max(slab.least);
    if slab.small || slab.given >= asked {
        return None;
    }
    let (bar, spacing) = stair_check::bars_for((asked - slab.given) / 1.0e4)?;
    let named = [
        ("bar", say.number(bar * 1000.0, 0)),
        ("spacing", say.number(spacing * 100.0, 1)),
    ];
    ui.button(say.with(&BARS, &named)).clicked().then(|| {
        Intent::new(REBAR_AREA)
            .with("hosts", ids(stairs))
            .with("bar", bar)
            .with("spacing", spacing)
            .with("face", "both")
    })
}
