//! The window of cold, damp and noise: what every build-up in use does, January through the one
//! that is chosen, and what the walls and slabs between rooms keep out. The figures are worked
//! out again after every change of the model while the window is open, and never stored.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Pos2, Sense, Shape, Stroke, Ui, Vec2};
use archbuilder_commands::envelope::ENVELOPE_SET;
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_model::envelope::{
    self, Between, Figures, HUMIDITY_RANGE, INDOOR_RANGE, Point, Rules, SOUND_RANGE, STEPS_RANGE,
};
use archbuilder_model::insulation::{self, Check, Part, USES};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-envelope-title",
};
const RUNNING: Message = Message {
    message_id: "ab-envelope-running",
};
const FAILED: Message = Message {
    message_id: "ab-envelope-failed",
};
const TYPES: Message = Message {
    message_id: "ab-envelope-types",
};
const NONE: Message = Message {
    message_id: "ab-envelope-none",
};
const TYPE_LINE: Message = Message {
    message_id: "ab-envelope-type-line",
};
const UNKNOWN: Message = Message {
    message_id: "ab-envelope-unknown",
};
const MASS: Message = Message {
    message_id: "ab-envelope-mass",
};
const STEPS: Message = Message {
    message_id: "ab-envelope-steps",
};
const DRY: Message = Message {
    message_id: "ab-envelope-dry",
};
const DRIES: Message = Message {
    message_id: "ab-envelope-dries",
};
const WET: Message = Message {
    message_id: "ab-envelope-wet",
};
const CLEAN: Message = Message {
    message_id: "ab-envelope-clean",
};
const MOLD: Message = Message {
    message_id: "ab-envelope-mold",
};
const JANUARY: Message = Message {
    message_id: "ab-envelope-january",
};
const INSIDE: Message = Message {
    message_id: "ab-envelope-inside",
};
const OUTSIDE: Message = Message {
    message_id: "ab-envelope-outside",
};
const BETWEEN: Message = Message {
    message_id: "ab-envelope-between",
};
const NO_ROOMS: Message = Message {
    message_id: "ab-envelope-no-rooms",
};
const ROOMS: Message = Message {
    message_id: "ab-envelope-rooms",
};
const WALL_LINE: Message = Message {
    message_id: "ab-envelope-wall-line",
};
const SLAB_LINE: Message = Message {
    message_id: "ab-envelope-slab-line",
};
const DEPARTMENTS: Message = Message {
    message_id: "ab-envelope-departments",
};
const RULES: Message = Message {
    message_id: "ab-envelope-rules",
};
const KEEP: Message = Message {
    message_id: "ab-envelope-keep",
};
const COPY: Message = Message {
    message_id: "ab-envelope-copy",
};
const LIMITS: Message = Message {
    message_id: "ab-envelope-limits",
};

/// One of the rules: its label, its parameter, its range, what it is shown in and its place.
type Rule = (
    Message,
    &'static str,
    (f64, f64),
    f64,
    fn(&mut Rules) -> &mut f64,
);

const FIELDS: [Rule; 9] = [
    (
        Message {
            message_id: "ab-envelope-indoor",
        },
        "indoor",
        INDOOR_RANGE,
        1.0,
        |r| &mut r.indoor,
    ),
    (
        Message {
            message_id: "ab-envelope-humidity",
        },
        "humidity",
        HUMIDITY_RANGE,
        100.0,
        |r| &mut r.humidity,
    ),
    (
        Message {
            message_id: "ab-envelope-winter",
        },
        "winter",
        HUMIDITY_RANGE,
        100.0,
        |r| &mut r.outdoor[0],
    ),
    (
        Message {
            message_id: "ab-envelope-summer",
        },
        "summer",
        HUMIDITY_RANGE,
        100.0,
        |r| &mut r.outdoor[1],
    ),
    (
        Message {
            message_id: "ab-envelope-wanted",
        },
        "sound",
        SOUND_RANGE,
        1.0,
        |r| &mut r.sound,
    ),
    (
        Message {
            message_id: "ab-envelope-allowed",
        },
        "steps",
        STEPS_RANGE,
        1.0,
        |r| &mut r.steps,
    ),
    (
        Message {
            message_id: "ab-envelope-flanking",
        },
        "flanking",
        (0.0, 15.0),
        1.0,
        |r| &mut r.flanking,
    ),
    (
        Message {
            message_id: "ab-envelope-door",
        },
        "door",
        SOUND_RANGE,
        1.0,
        |r| &mut r.openings[0],
    ),
    (
        Message {
            message_id: "ab-envelope-window",
        },
        "window",
        SOUND_RANGE,
        1.0,
        |r| &mut r.openings[1],
    ),
];

const IN_CHECK: Message = Message {
    message_id: "ab-insulation-check",
};
const IN_ZONE: Message = Message {
    message_id: "ab-insulation-zone",
};
const IN_ZONE_ADDRESS: Message = Message {
    message_id: "ab-insulation-zone-address",
};
const IN_ZONE_NUMBER: Message = Message {
    message_id: "ab-insulation-zone-number",
};
const IN_USE: Message = Message {
    message_id: "ab-insulation-use",
};
const IN_NO_ZONE: Message = Message {
    message_id: "ab-insulation-no-zone",
};
const IN_WALL: Message = Message {
    message_id: "ab-insulation-wall",
};
const IN_ROOF: Message = Message {
    message_id: "ab-insulation-roof",
};
const IN_GROUND: Message = Message {
    message_id: "ab-insulation-ground",
};
const IN_PART_LINE: Message = Message {
    message_id: "ab-insulation-part-line",
};
const IN_MISSING: Message = Message {
    message_id: "ab-insulation-missing",
};
const IN_WINDOWS: Message = Message {
    message_id: "ab-insulation-windows",
};
const IN_WINDOW_LINE: Message = Message {
    message_id: "ab-insulation-window-line",
};
const IN_ENERGY: Message = Message {
    message_id: "ab-insulation-energy",
};
const IN_ENERGY_LINE: Message = Message {
    message_id: "ab-insulation-energy-line",
};
const IN_NO_AREA: Message = Message {
    message_id: "ab-insulation-no-area",
};
const IN_PASSES: Message = Message {
    message_id: "ab-insulation-passes",
};
const IN_FAILS: Message = Message {
    message_id: "ab-insulation-fails",
};
const IN_SAVE: Message = Message {
    message_id: "ab-insulation-save",
};
const IN_NOTE: Message = Message {
    message_id: "ab-insulation-note",
};
/// The names of [`USES`], in their order.
const USE_NAMES: [Message; 18] = [
    Message {
        message_id: "ab-insulation-use-house",
    },
    Message {
        message_id: "ab-insulation-use-apartments",
    },
    Message {
        message_id: "ab-insulation-use-office",
    },
    Message {
        message_id: "ab-insulation-use-school",
    },
    Message {
        message_id: "ab-insulation-use-hospital",
    },
    Message {
        message_id: "ab-insulation-use-restaurant",
    },
    Message {
        message_id: "ab-insulation-use-hotel",
    },
    Message {
        message_id: "ab-insulation-use-shops",
    },
    Message {
        message_id: "ab-insulation-use-worship-sports",
    },
    Message {
        message_id: "ab-insulation-use-assembly",
    },
    Message {
        message_id: "ab-insulation-use-industry",
    },
    Message {
        message_id: "ab-insulation-use-barracks",
    },
    Message {
        message_id: "ab-insulation-use-prison",
    },
    Message {
        message_id: "ab-insulation-use-museum",
    },
    Message {
        message_id: "ab-insulation-use-airport",
    },
    Message {
        message_id: "ab-insulation-use-station",
    },
    Message {
        message_id: "ab-insulation-use-pool",
    },
    Message {
        message_id: "ab-insulation-use-storage",
    },
];

/// What was worked out of one model.
struct Read {
    rules: Rules,
    /// The heat insulation; `None` while the climate zone is not known.
    check: Option<Check>,
    types: Vec<Figures>,
    between: Vec<Between>,
}

struct Outcome {
    of: Snapshot,
    /// `None` when the work broke off.
    read: Option<Read>,
}

#[derive(Default)]
struct Window {
    open: bool,
    running: Option<(Snapshot, Receiver<Outcome>)>,
    outcome: Option<Outcome>,
    /// The type that is shown.
    shown: Option<ObjectId>,
    /// The rules being typed, and those of the project they were read from.
    typed: Option<(Rules, Rules)>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

impl Window {
    /// Takes finished figures, and starts new ones when the last are of another model.
    fn follow(&mut self, snapshot: &Snapshot, ctx: &egui::Context) {
        if let Some((of, done)) = &self.running {
            match done.try_recv() {
                Ok(outcome) => self.outcome = Some(outcome),
                // The work broke off: say so, and do not start it again on the same model.
                Err(TryRecvError::Disconnected) => {
                    self.outcome = Some(Outcome {
                        of: of.clone(),
                        read: None,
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
            let read = Some(Read {
                rules: envelope::of(&of),
                check: insulation::check(&of),
                types: envelope::types(&of),
                between: envelope::between(&of),
            });
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, read });
            ctx.request_repaint();
        });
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
            *w = Window::default();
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
            .id(egui::Id::unique("ab-envelope"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                w.follow(&snapshot, ui.ctx());
                let Some(outcome) = &w.outcome else {
                    kit::note(ui, &say.text(&RUNNING));
                    return;
                };
                let Some(read) = &outcome.read else {
                    kit::note(ui, &say.text(&FAILED));
                    return;
                };
                tall(ui, |ui| {
                    insulated(ui, read, &say, &mut started);
                    ui.separator();
                    build_ups(ui, read, &mut w.shown, &say);
                    ui.separator();
                    rooms(ui, read, &selected, &say, &mut started);
                    ui.separator();
                    rules(ui, &mut w.typed, read.rules, &say, &mut started);
                    if ui.button(say.text(&COPY)).clicked() {
                        ui.ctx().copy_text(table(read, &say));
                    }
                    kit::note(ui, &say.text(&LIMITS));
                });
            });
        if !stays {
            *w = Window::default();
        }
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

/// A number, or a dash when it is not known.
fn known(value: Option<f64>, decimals: usize, say: &Say<'_>) -> String {
    value.map_or_else(|| "–".to_owned(), |v| say.number(v, decimals))
}

/// The building against the heat insulation standard.
fn insulated(ui: &mut Ui, read: &Read, say: &Say<'_>, started: &mut Vec<Intent>) {
    kit::muted(ui, say.text(&IN_CHECK));
    basis(ui, &read.rules, say, started);
    let Some(check) = &read.check else {
        kit::note(ui, &say.text(&IN_NO_ZONE));
        return;
    };
    let line = |ui: &mut Ui, label: &str, note: &str, good: bool| {
        let row = kit::Row {
            label,
            icon: (!good).then_some("warnings"),
            note,
            ..kit::Row::default()
        };
        kit::row(ui, &row, |_| {});
    };
    for p in &check.parts {
        let part = match p.part {
            Part::Wall => &IN_WALL,
            Part::Roof => &IN_ROOF,
            Part::Ground => &IN_GROUND,
        };
        let label = say.with(part, &[("name", p.figures.name.clone())]);
        let numbers = [("u", known(p.u, 2, say)), ("limit", say.number(p.limit, 2))];
        line(ui, &label, &say.with(&IN_PART_LINE, &numbers), p.enough());
        if let Some(missing) = p.missing() {
            let thick = say.number((missing * 100.0).ceil(), 0);
            kit::note(ui, &say.with(&IN_MISSING, &[("thick", thick)]));
        }
    }
    let numbers = [
        ("u", say.number(check.window.0, 2)),
        ("limit", say.number(check.window.1, 2)),
    ];
    let note = say.with(&IN_WINDOW_LINE, &numbers);
    line(ui, &say.text(&IN_WINDOWS), &note, check.window_enough());
    if check.area > 0.0 {
        let numbers = [
            ("energy", say.number(check.energy.iter().sum(), 0)),
            ("limit", say.number(check.most, 0)),
        ];
        let note = say.with(&IN_ENERGY_LINE, &numbers);
        line(ui, &say.text(&IN_ENERGY), &note, check.energy_enough());
    } else {
        kit::note(ui, &say.text(&IN_NO_AREA));
    }
    let verdict = [("zone", check.zone.to_string())];
    let message = if check.passes() {
        &IN_PASSES
    } else {
        &IN_FAILS
    };
    kit::note(ui, &say.with(message, &verdict));
    if ui.button(say.text(&IN_SAVE)).clicked() {
        started.push(Intent::new(archbuilder_io::insulation_page::SAVE_REPORT));
    }
    kit::note(ui, &say.text(&IN_NOTE));
}

/// The climate zone and the use of the building; a choice is kept at once.
fn basis(ui: &mut Ui, rules: &Rules, say: &Say<'_>, started: &mut Vec<Intent>) {
    let zone_name = |zone: u8| match usize::from(zone).checked_sub(1) {
        None => say.text(&IN_ZONE_ADDRESS),
        Some(at) => {
            let provinces = insulation::PROVINCES.get(at).map_or(&[][..], |p| p);
            say.with(
                &IN_ZONE_NUMBER,
                &[
                    ("zone", zone.to_string()),
                    ("places", provinces.get(..3).unwrap_or(provinces).join(", ")),
                ],
            )
        }
    };
    kit::field(ui, &say.text(&IN_ZONE), |ui, label| {
        let _ = kit::combo("ab-insulation-zone")
            .width(ui.available_width())
            .selected_text(zone_name(rules.zone))
            .show_ui(ui, |ui| {
                for zone in 0..=6_u8 {
                    let row = ui.selectable_label(zone == rules.zone, zone_name(zone));
                    let places = usize::from(zone)
                        .checked_sub(1)
                        .and_then(|at| insulation::PROVINCES.get(at));
                    let row = match places {
                        Some(places) => row.on_hover_text(places.join(", ")),
                        None => row,
                    };
                    if row.clicked() {
                        started.push(Intent::new(ENVELOPE_SET).with("zone", i64::from(zone)));
                    }
                }
            })
            .response
            .labelled_by(label);
    });
    let usage = usize::from(rules.usage);
    kit::field(ui, &say.text(&IN_USE), |ui, label| {
        let _ = kit::combo("ab-insulation-use")
            .width(ui.available_width())
            .selected_text(
                USE_NAMES
                    .get(usage)
                    .map_or_else(String::new, |m| say.text(m)),
            )
            .show_ui(ui, |ui| {
                for (at, (name, (key, _))) in USE_NAMES.iter().zip(USES).enumerate() {
                    if ui.selectable_label(at == usage, say.text(name)).clicked() {
                        started.push(Intent::new(ENVELOPE_SET).with("usage", key));
                    }
                }
            })
            .response
            .labelled_by(label);
    });
}

/// The build-ups in use and what the chosen one does.
fn build_ups(ui: &mut Ui, read: &Read, shown: &mut Option<ObjectId>, say: &Say<'_>) {
    kit::muted(ui, say.text(&TYPES));
    let Some(first) = read.types.first() else {
        kit::note(ui, &say.text(&NONE));
        return;
    };
    let chosen = read
        .types
        .iter()
        .find(|f| Some(f.id) == *shown)
        .unwrap_or(first);
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("envelope-types")
        .max_height(height * 5.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for f in &read.types {
                let numbers = [("u", known(f.u, 2, say)), ("sound", known(f.sound, 0, say))];
                let note = say.with(&TYPE_LINE, &numbers);
                let row = kit::Row {
                    label: &f.name,
                    icon: (!f.dries() || !f.clean()).then_some("warnings"),
                    note: &note,
                    selected: std::ptr::eq(f, chosen),
                    ..kit::Row::default()
                };
                if kit::row(ui, &row, |_| {}).clicked() {
                    *shown = Some(f.id);
                }
            }
        });
    if chosen.u.is_none() {
        kit::note(ui, &say.text(&UNKNOWN));
    }
    kit::muted(ui, say.with(&MASS, &[("mass", say.number(chosen.mass, 0))]));
    if let Some(steps) = chosen.steps {
        kit::muted(ui, say.with(&STEPS, &[("steps", say.number(steps, 0))]));
    }
    if !chosen.outside || chosen.u.is_none() {
        return;
    }
    let line = match &chosen.damp {
        None => say.text(&DRY),
        Some(d) => {
            let numbers = [
                ("water", say.number(d.most * 1000.0, 0)),
                ("left", say.number(d.left * 1000.0, 0)),
                ("layer", (d.layer + 1).to_string()),
            ];
            say.with(if chosen.dries() { &DRIES } else { &WET }, &numbers)
        }
    };
    kit::note(ui, &line);
    let numbers = [
        ("factor", known(chosen.surface, 2, say)),
        ("needed", say.number(chosen.needed, 2)),
    ];
    kit::note(
        ui,
        &say.with(if chosen.clean() { &CLEAN } else { &MOLD }, &numbers),
    );
    diagram(ui, &chosen.january, say);
}

/// January from the inside to the outside: the vapor pressure under that of saturation.
fn diagram(ui: &mut Ui, points: &[Point], say: &Say<'_>) {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return;
    };
    kit::muted(ui, say.text(&JANUARY));
    let t = arc_ui::theme::tokens(ui);
    let size = Vec2::new(ui.available_width(), t.metrics.row_height * 4.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let top = points.iter().fold(1.0_f64, |a, p| a.max(p.saturation));
    let deep = last.depth.max(1.0e-6);
    #[expect(clippy::cast_possible_truncation, reason = "a place on the screen")]
    let at = |p: &Point, value: f64| {
        Pos2::new(
            rect.left() + (p.depth / deep) as f32 * rect.width(),
            rect.bottom() - (value / top) as f32 * rect.height(),
        )
    };
    let quiet = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter()
        .rect_stroke(rect, 0.0, quiet, egui::StrokeKind::Inside);
    let curve = |of: fn(&Point) -> f64| points.iter().map(|p| at(p, of(p))).collect::<Vec<_>>();
    ui.painter().add(Shape::line(
        curve(|p| p.saturation),
        Stroke::new(1.5, t.colors.text_muted),
    ));
    ui.painter().add(Shape::line(
        curve(|p| p.vapor),
        Stroke::new(1.5, t.colors.accent),
    ));
    // Water gathers where the two touch.
    for p in points.iter().take(points.len() - 1).skip(1) {
        if p.saturation - p.vapor < 0.5 {
            ui.painter()
                .circle_filled(at(p, p.vapor), 3.0, t.colors.warning);
        }
    }
    let ends = [(&INSIDE, first.temperature), (&OUTSIDE, last.temperature)]
        .map(|(m, v)| say.with(m, &[("temperature", say.number(v, 1))]));
    response.on_hover_text(ends.join("\n"));
    let [inside, outside] = ends;
    kit::line_with(
        ui,
        |ui| {
            kit::muted(ui, outside);
        },
        |ui| {
            kit::muted(ui, inside);
        },
    );
}

/// The walls and slabs between rooms.
fn rooms(
    ui: &mut Ui,
    read: &Read,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    kit::muted(ui, say.text(&BETWEEN));
    if read.between.is_empty() {
        kit::note(ui, &say.text(&NO_ROOMS));
        return;
    }
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("envelope-rooms")
        .max_height(height * 6.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for b in &read.between {
                let names = [("a", b.rooms[0].clone()), ("b", b.rooms[1].clone())];
                let numbers = [
                    ("sound", known(b.sound, 0, say)),
                    ("steps", known(b.steps, 0, say)),
                ];
                let line = if b.steps.is_some() {
                    &SLAB_LINE
                } else {
                    &WALL_LINE
                };
                let (label, note) = (say.with(&ROOMS, &names), say.with(line, &numbers));
                let row = kit::Row {
                    label: &label,
                    icon: (!b.enough).then_some("warnings"),
                    note: &note,
                    selected: selected.contains(&b.element),
                    ..kit::Row::default()
                };
                if kit::row(ui, &row, |_| {}).clicked() {
                    started.push(
                        Intent::new(OBJECT_SELECT).with("objects", vec![b.element.to_string()]),
                    );
                }
            }
        });
    if !read.between.iter().any(|b| b.apart) {
        kit::note(ui, &say.text(&DEPARTMENTS));
    }
}

/// What the figures are held against; kept in the project with the button.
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
    kit::fold(ui, "envelope-rules", &say.text(&RULES), false, |ui| {
        for (label, _, (low, high), unit, place) in &FIELDS {
            kit::field(ui, &say.text(label), |ui, label| {
                let value = place(now);
                let mut shown = *value * unit;
                let field = kit::number(&mut shown)
                    .range(low * unit..=high * unit)
                    .max_decimals(1);
                if ui.add(field).labelled_by(label).changed() {
                    *value = shown / unit;
                }
            });
        }
        if kit::primary(ui, &say.text(&KEEP), *now != kept).clicked() {
            let mut sent = *now;
            started.push(
                FIELDS
                    .iter()
                    .fold(Intent::new(ENVELOPE_SET), |i, (_, name, _, unit, place)| {
                        i.with(name, *place(&mut sent) * unit)
                    }),
            );
        }
    });
}

/// The figures as cells to paste into a table.
fn table(read: &Read, say: &Say<'_>) -> String {
    let mut out = String::new();
    for f in &read.types {
        let water = f.damp.as_ref().map_or(0.0, |d| d.most * 1000.0);
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            f.name,
            say.number(f.mass, 0),
            known(f.u, 3, say),
            say.number(water, 0),
            known(f.sound, 0, say),
            known(f.steps, 0, say),
        ));
    }
    for b in &read.between {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            b.rooms[0],
            b.rooms[1],
            known(b.sound, 0, say),
            known(b.steps, 0, say),
        ));
    }
    out
}
