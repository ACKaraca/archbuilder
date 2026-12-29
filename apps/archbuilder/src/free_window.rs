//! The window of free forms: the places a mass is pulled at and the panels on its body. Pulling
//! itself is done by the handles of the selected mass in the 3D view.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::free_form::{MASS_PANELS, MASS_PULL};
use archbuilder_commands::schedules::SCHEDULE_CREATE;
use archbuilder_model::mass::{self, Mass, REACH_RANGE};
use archbuilder_model::panels::{self, DEPTH_RANGE, JOINT_RANGE, Panels, Pattern, SIZE_RANGE};
use archbuilder_model::types::MASS;
use archbuilder_model::{spatial, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-free-title",
};
const SELECT: Message = Message {
    message_id: "ab-free-select",
};
const HOW: Message = Message {
    message_id: "ab-free-how",
};
const PULLS: Message = Message {
    message_id: "ab-free-pulls",
};
const PULL: Message = Message {
    message_id: "ab-free-pull",
};
const REACH: Message = Message {
    message_id: "ab-free-reach",
};
const TAKE_OFF: Message = Message {
    message_id: "ab-free-take-off",
};
const CLEAR: Message = Message {
    message_id: "ab-free-clear",
};
const PANELS: Message = Message {
    message_id: "ab-free-panels",
};
const WIDTH: Message = Message {
    message_id: "ab-free-width",
};
const HEIGHT: Message = Message {
    message_id: "ab-free-height",
};
const JOINT: Message = Message {
    message_id: "ab-free-joint",
};
const DEPTH: Message = Message {
    message_id: "ab-free-depth",
};
const MATERIAL: Message = Message {
    message_id: "ab-free-material",
};
const TOP: Message = Message {
    message_id: "ab-free-top",
};
const NOW: Message = Message {
    message_id: "ab-free-now",
};
const WARP: Message = Message {
    message_id: "ab-free-warp",
};
const LAY: Message = Message {
    message_id: "ab-free-lay",
};
const REMOVE: Message = Message {
    message_id: "ab-free-remove",
};
const LIST: Message = Message {
    message_id: "ab-free-list",
};
const FRAME: Message = Message {
    message_id: "ab-free-frame",
};
const PATTERNS: [(Message, Pattern, &str); 4] = [
    (
        Message {
            message_id: "ab-free-grid",
        },
        Pattern::Grid,
        "grid",
    ),
    (
        Message {
            message_id: "ab-free-shifted",
        },
        Pattern::Shifted,
        "shifted",
    ),
    (
        Message {
            message_id: "ab-free-diamond",
        },
        Pattern::Diamond,
        "diamond",
    ),
    (
        Message {
            message_id: "ab-free-triangle",
        },
        Pattern::Triangle,
        "triangle",
    ),
];

/// The warp a panel may have without a word, in meters.
const FLAT: f64 = 0.002;

/// The selected mass, read once for each state.
struct Read {
    snapshot: Snapshot,
    id: ObjectId,
    mass: Mass,
    base: f64,
    /// Panels, kinds, area and warp.
    made: (usize, usize, f64, f64),
}

#[derive(Default)]
struct Window {
    open: bool,
    read: Option<Read>,
    panels: Panels,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        *w = Window {
            open: !w.open,
            ..Window::default()
        };
    });
}

impl Window {
    fn read(&mut self, snapshot: &Snapshot, selected: &[ObjectId]) {
        let id = selected
            .iter()
            .copied()
            .find(|id| spatial::type_of(snapshot, *id).as_deref() == Some(MASS));
        if let (Some(r), Some(id)) = (&self.read, id)
            && r.snapshot.ptr_eq(snapshot)
            && r.id == id
        {
            return;
        }
        let before = self.read.take();
        let Some(object) = id.and_then(|id| spatial::get(snapshot, id)) else {
            return;
        };
        let Some(mass) = Mass::from_values(&object.values).filter(|m| !m.void) else {
            return;
        };
        if before.is_none_or(|b| b.id != object.id || b.mass.panels != mass.panels) {
            // What is there already is what is typed over.
            self.panels = mass.panels.clone().unwrap_or_default();
        }
        let kinds = panels::kinds(snapshot, &object);
        let made = (
            kinds.iter().map(|k| k.count).sum(),
            kinds.len(),
            panels::of(snapshot, &object)
                .iter()
                .map(panels::Cell::area)
                .sum(),
            kinds.iter().map(|k| k.warp).fold(0.0, f64::max),
        );
        self.read = Some(Read {
            snapshot: snapshot.clone(),
            id: object.id,
            base: mass::base(snapshot, &object, &mass),
            mass,
            made,
        });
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
        let selected: Vec<ObjectId> = cx
            .view
            .as_ref()
            .map(|v| v.selection().to_vec())
            .unwrap_or_default();
        w.read(&snapshot, &selected);
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-free"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let Some(read) = &w.read else {
                    kit::note(ui, &say.text(&SELECT));
                    return;
                };
                made = pulls(ui, read, &say);
                ui.separator();
                made = made.take().or(lay(ui, read, &mut w.panels, &say));
            });
        w.open = stays;
        cx.actions.extend(made.map(Action::Intent));
    });
}

/// The places the mass is pulled at.
fn pulls(ui: &mut Ui, read: &Read, say: &Say<'_>) -> Option<Intent> {
    let mut made = None;
    kit::note(ui, &say.text(&HOW));
    if read.mass.pulls.is_empty() {
        return None;
    }
    let id = read.id.to_string();
    kit::section(ui, "free-pulls", &say.text(&PULLS), |ui| {
        egui::ScrollArea::vertical()
            .max_height(arc_ui::theme::tokens(ui).metrics.row_height * 8.0)
            .show(ui, |ui| {
                for (k, pull) in read.mass.pulls.iter().enumerate() {
                    let far = pull.by.iter().map(|v| v * v).sum::<f64>().sqrt();
                    let words = [("number", (k + 1).to_string()), ("far", say.number(far, 2))];
                    let at = [pull.at[0], pull.at[1], pull.at[2] + read.base];
                    let change = |by: [f64; 3], reach: f64| {
                        Intent::new(MASS_PULL)
                            .with("mass", id.clone())
                            .with("at", serde_json::json!(at))
                            .with("by", serde_json::json!(by))
                            .with("reach", reach)
                    };
                    ui.horizontal(|ui| {
                        ui.label(say.with(&PULL, &words));
                        // The reach is sent when the typing or dragging ends.
                        let key = ui.scope_id().with(("reach", read.id, k));
                        let mut reach = ui.data(|d| d.get_temp(key)).unwrap_or(pull.reach);
                        let typed = ui
                            .add(
                                kit::number(&mut reach)
                                    .range(REACH_RANGE.0..=REACH_RANGE.1)
                                    .max_decimals(2)
                                    .speed(0.05),
                            )
                            .on_hover_text(say.text(&REACH));
                        if typed.changed() {
                            ui.data_mut(|d| d.insert_temp(key, reach));
                        }
                        if typed.drag_stopped() || typed.lost_focus() {
                            ui.data_mut(|d| d.remove::<f64>(key));
                            if (reach - pull.reach).abs() > 1.0e-6 {
                                made = Some(change(pull.by, reach));
                            }
                        }
                        if ui.button(say.text(&TAKE_OFF)).clicked() {
                            made = Some(change([0.0; 3], pull.reach));
                        }
                    });
                }
            });
        if ui.button(say.text(&CLEAR)).clicked() {
            made = Some(
                Intent::new(MASS_PULL)
                    .with("mass", id.clone())
                    .with("clear", true),
            );
        }
    });
    made
}

/// A length typed in centimeters.
fn length(ui: &mut Ui, label: &str, value: &mut f64, (lo, hi): (f64, f64)) {
    kit::field(ui, label, |ui, label| {
        let mut shown = *value * 100.0;
        let typed = ui
            .add(
                kit::number(&mut shown)
                    .range(lo * 100.0..=hi * 100.0)
                    .max_decimals(1)
                    .speed(0.5),
            )
            .labelled_by(label);
        if typed.changed() {
            *value = shown / 100.0;
        }
    });
}

/// The form of the panels and what lies on the mass now.
fn lay(ui: &mut Ui, read: &Read, panels: &mut Panels, say: &Say<'_>) -> Option<Intent> {
    let mut made = None;
    let id = read.id.to_string();
    kit::section(ui, "free-panels", &say.text(&PANELS), |ui| {
        ui.horizontal_wrapped(|ui| {
            for (label, pattern, _) in &PATTERNS {
                ui.radio_value(&mut panels.pattern, *pattern, say.text(label));
            }
        });
        length(ui, &say.text(&WIDTH), &mut panels.width, SIZE_RANGE);
        length(ui, &say.text(&HEIGHT), &mut panels.height, SIZE_RANGE);
        length(ui, &say.text(&JOINT), &mut panels.joint, JOINT_RANGE);
        length(ui, &say.text(&DEPTH), &mut panels.depth, DEPTH_RANGE);
        kit::field(ui, &say.text(&MATERIAL), |ui, label| {
            ui.add(
                egui::TextEdit::singleline(&mut panels.material)
                    .char_limit(128)
                    .desired_width(ui.available_width()),
            )
            .labelled_by(label);
        });
        ui.checkbox(&mut panels.top, say.text(&TOP));
        let (count, kinds, area, warp) = read.made;
        if count > 0 {
            let words = [
                ("count", count.to_string()),
                ("kinds", kinds.to_string()),
                ("area", say.number(area, 1)),
                ("warp", say.number(warp * 1000.0, 0)),
            ];
            kit::note(ui, &say.with(&NOW, &words));
            if warp > FLAT {
                kit::note(ui, &say.with(&WARP, &words));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if kit::primary(ui, &say.text(&LAY), panels.valid()).clicked() {
                let pattern = PATTERNS
                    .iter()
                    .find(|p| p.1 == panels.pattern)
                    .map_or("grid", |p| p.2);
                made = Some(
                    Intent::new(MASS_PANELS)
                        .with("mass", id.clone())
                        .with("pattern", pattern)
                        .with("width", panels.width)
                        .with("height", panels.height)
                        .with("joint", panels.joint)
                        .with("depth", panels.depth)
                        .with("material", panels.material.trim())
                        .with("top", panels.top),
                );
            }
            if count == 0 {
                return;
            }
            if ui.button(say.text(&FRAME)).clicked() {
                crate::frame_window::open();
            }
            if ui.button(say.text(&LIST)).clicked() {
                made = Some(
                    Intent::new(SCHEDULE_CREATE)
                        .with("name", say.text(&LIST))
                        .with("category", "panels"),
                );
            }
            if kit::danger(ui, &say.text(&REMOVE)).clicked() {
                made = Some(
                    Intent::new(MASS_PANELS)
                        .with("mass", id.clone())
                        .with("remove", true),
                );
            }
        });
    });
    made
}
