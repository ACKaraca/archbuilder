//! The window of vehicles: the ground a car or a truck sweeps along a line of the plan with what
//! stands in its way, and ramps a vehicle climbs without touching the ground.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Color32, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use archbuilder_commands::detail::DETAIL_LINE;
use archbuilder_commands::vehicle::{ENDS, FIT_RAMP, STEEPEST, SWEEP};
use archbuilder_model::annotation::{self, Annotation};
use archbuilder_model::ramp::Placed;
use archbuilder_model::types::{ANNOTATION, RAMP};
use archbuilder_model::vehicle::{self, Gear, Kind, Sweep};
use archbuilder_model::{spatial, units, view};

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::tiling_window::length;

const TITLE: Message = Message {
    message_id: "ab-vehicle-title",
};
const WAY: Message = Message {
    message_id: "ab-vehicle-way",
};
const RAMP_TAB: Message = Message {
    message_id: "ab-vehicle-ramp",
};
const VEHICLE: Message = Message {
    message_id: "ab-vehicle-vehicle",
};
const MARGIN: Message = Message {
    message_id: "ab-vehicle-margin",
};
const NO_LINE: Message = Message {
    message_id: "ab-vehicle-no-line",
};
const DRAW_LINE: Message = Message {
    message_id: "ab-vehicle-draw-line",
};
const LENGTH: Message = Message {
    message_id: "ab-vehicle-length",
};
const FREE: Message = Message {
    message_id: "ab-vehicle-free",
};
const HITS: Message = Message {
    message_id: "ab-vehicle-hits",
};
const TIGHT: Message = Message {
    message_id: "ab-vehicle-tight",
};
const APPLY: Message = Message {
    message_id: "ab-vehicle-apply",
};
const NO_RAMP: Message = Message {
    message_id: "ab-vehicle-no-ramp",
};
const SLOPE: Message = Message {
    message_id: "ab-vehicle-slope",
};
const ENDS_LABEL: Message = Message {
    message_id: "ab-vehicle-ends",
};
const WIDTH: Message = Message {
    message_id: "ab-vehicle-width",
};
const IS_SLOPE: Message = Message {
    message_id: "ab-vehicle-is-slope",
};
const STEEP: Message = Message {
    message_id: "ab-vehicle-steep",
};
const CREST_OK: Message = Message {
    message_id: "ab-vehicle-crest-ok",
};
const CREST_BAD: Message = Message {
    message_id: "ab-vehicle-crest-bad",
};
const NARROW: Message = Message {
    message_id: "ab-vehicle-narrow",
};
const FIT: Message = Message {
    message_id: "ab-vehicle-fit",
};
const PLAN: Message = Message {
    message_id: "ab-vehicle-plan",
};
const KINDS: [(Kind, &str, Message); 4] = [
    (
        Kind::Car,
        "car",
        Message {
            message_id: "ab-vehicle-car",
        },
    ),
    (
        Kind::Van,
        "van",
        Message {
            message_id: "ab-vehicle-van",
        },
    ),
    (
        Kind::Truck,
        "truck",
        Message {
            message_id: "ab-vehicle-truck",
        },
    ),
    (
        Kind::FireEngine,
        "fire_engine",
        Message {
            message_id: "ab-vehicle-fire-engine",
        },
    ),
];

const BACK_LINE: Message = Message {
    message_id: "ab-vehicle-back-line",
};

/// How it goes along its line.
const GEARS: [(Gear, &str, Message); 3] = [
    (
        Gear::Forward,
        "forward",
        Message {
            message_id: "ab-vehicle-forward",
        },
    ),
    (
        Gear::Reverse,
        "reverse",
        Message {
            message_id: "ab-vehicle-reverse",
        },
    ),
    (
        Gear::BackIn,
        "back_in",
        Message {
            message_id: "ab-vehicle-back-in",
        },
    ),
];

/// What stays free of a ramp on both sides of a vehicle together, in meters.
const RAMP_ROOM: f64 = 0.6;

/// The way of the selected line.
struct Way {
    snapshot: Snapshot,
    line: ObjectId,
    kind: Kind,
    gear: Gear,
    margin: f64,
    points: Vec<[f64; 2]>,
    swept: Option<Sweep>,
}

struct Window {
    open: bool,
    ramps: bool,
    kind: Kind,
    gear: Gear,
    margin: f64,
    slope: f64,
    ends: f64,
    /// The ramp whose width is typed.
    width: Option<(ObjectId, f64)>,
    way: Option<Way>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        open: false,
        ramps: false,
        kind: Kind::Car,
        gear: Gear::Forward,
        margin: 0.3,
        slope: 0.15,
        ends: ENDS,
        width: None,
        way: None,
    }) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.way = None;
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
        let selected = |key: &str| {
            cx.view.as_ref().and_then(|v| {
                let is = |id: &ObjectId| spatial::type_of(&snapshot, *id).as_deref() == Some(key);
                v.selection().iter().copied().find(is)
            })
        };
        let (line, ramp) = (selected(ANNOTATION), selected(RAMP));
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-vehicle"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut w.ramps, false, say.text(&WAY));
                        ui.selectable_value(&mut w.ramps, true, say.text(&RAMP_TAB));
                    });
                    kit::field(ui, &say.text(&VEHICLE), |ui, _| {
                        let now = KINDS.iter().find(|(k, ..)| *k == w.kind);
                        kit::combo("vehicle-kind")
                            .selected_text(now.map(|(.., m)| say.text(m)).unwrap_or_default())
                            .show_ui(ui, |ui| {
                                for (kind, _, message) in &KINDS {
                                    ui.selectable_value(&mut w.kind, *kind, say.text(message));
                                }
                            });
                    });
                    made = if w.ramps {
                        climb(ui, w, &snapshot, ramp, &say)
                    } else {
                        way(ui, w, &snapshot, line, &say)
                    };
                });
            });
        w.open = stays;
        cx.actions.extend(made.map(Action::Intent));
    });
}

impl Window {
    /// Follows the selected line; the last one stays when it is a line no more.
    fn follow(&mut self, snapshot: &Snapshot, line: ObjectId) {
        let same = |w: &Way| {
            w.snapshot.ptr_eq(snapshot)
                && w.line == line
                && w.kind == self.kind
                && w.gear == self.gear
                && w.margin.to_bits() == self.margin.to_bits()
        };
        if self.way.as_ref().is_some_and(same) {
            return;
        }
        let read = || {
            let o = spatial::get(snapshot, line)?;
            let a =
                Annotation::from_values(&o.values).filter(|a| a.kind == annotation::Kind::Line)?;
            let (storey, ..) =
                view::levels_of(snapshot, &*spatial::get(snapshot, o.header.owner?)?)?;
            Some((storey, annotation::points(snapshot, &a)))
        };
        self.way = read().map(|(storey, points)| Way {
            snapshot: snapshot.clone(),
            line,
            kind: self.kind,
            gear: self.gear,
            margin: self.margin,
            swept: vehicle::on_storey(
                snapshot,
                storey,
                &points,
                (&self.kind.vehicle(), self.gear),
                self.margin,
            ),
            points,
        });
    }
}

fn way(
    ui: &mut Ui,
    w: &mut Window,
    snapshot: &Snapshot,
    line: Option<ObjectId>,
    say: &Say<'_>,
) -> Option<Intent> {
    ui.horizontal(|ui| {
        for (gear, _, message) in &GEARS {
            ui.selectable_value(&mut w.gear, *gear, say.text(message));
        }
    });
    length(ui, &say.text(&MARGIN), &mut w.margin, (0.0, 2.0), 100.0);
    match line {
        Some(line) => w.follow(snapshot, line),
        None => w.way = None,
    }
    let found = w.way.as_ref().and_then(|d| Some((d, d.swept.as_ref()?)));
    let Some((d, swept)) = found else {
        kit::note(
            ui,
            &say.text(if w.gear == Gear::BackIn {
                &BACK_LINE
            } else {
                &NO_LINE
            }),
        );
        let draw = ui.button(say.text(&DRAW_LINE)).clicked();
        return draw.then(|| Intent::new(DETAIL_LINE));
    };
    drawing(ui, &d.points, swept, say);
    ui.label(say.with(&LENGTH, &[("length", say.number(swept.length, 1))]));
    let colors = arc_ui::theme::tokens(ui).colors;
    if swept.hits.is_empty() && swept.tight.is_empty() {
        ui.label(say.text(&FREE));
    }
    for (points, message) in [(&swept.hits, &HITS), (&swept.tight, &TIGHT)] {
        if !points.is_empty() {
            let count = [("count", points.len().to_string())];
            ui.colored_label(colors.error, say.with(message, &count));
        }
    }
    let name = KINDS
        .iter()
        .find(|(k, ..)| *k == w.kind)
        .map_or("car", |k| k.1);
    let gear = GEARS
        .iter()
        .find(|(g, ..)| *g == w.gear)
        .map_or("forward", |g| g.1);
    kit::primary(ui, &say.text(&APPLY), true)
        .clicked()
        .then(|| {
            Intent::new(SWEEP)
                .with("line", d.line.to_string())
                .with("vehicle", name)
                .with("gear", gear)
                .with("margin", w.margin)
        })
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a drawing a few meters wide on a screen"
)]
fn drawing(ui: &mut Ui, line: &[[f64; 2]], swept: &Sweep, say: &Say<'_>) {
    let t = arc_ui::theme::tokens(ui);
    let size = vec2(ui.available_width(), t.metrics.row_height * 9.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, say.text(&WAY)));
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 4.0, t.colors.field);
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in swept.traces.iter().flatten().chain(line) {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let area = rect.shrink(10.0);
    let scale = (f64::from(area.width()) / (hi[0] - lo[0]).max(0.01))
        .min(f64::from(area.height()) / (hi[1] - lo[1]).max(0.01));
    let middle = [f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1])];
    let at = |p: &[f64; 2]| {
        pos2(
            area.center().x + ((p[0] - middle[0]) * scale) as f32,
            area.center().y - ((p[1] - middle[1]) * scale) as f32,
        )
    };
    let thin = Stroke::new(1.0, t.colors.text_muted);
    for body in &swept.bodies {
        painter.add(Shape::closed_line(body.iter().map(at).collect(), thin));
    }
    for trace in &swept.traces {
        let stroke = Stroke::new(1.5, t.colors.text);
        painter.add(Shape::line(trace.iter().map(at).collect(), stroke));
    }
    painter.extend(Shape::dashed_line(
        &line.iter().map(at).collect::<Vec<_>>(),
        Stroke::new(1.0, t.colors.accent),
        5.0,
        3.0,
    ));
    for (points, color) in [
        (&swept.tight, Color32::from_rgb(230, 140, 20)),
        (&swept.hits, t.colors.error),
    ] {
        for p in points {
            painter.circle_filled(at(p), 4.0, color);
        }
    }
}

fn climb(
    ui: &mut Ui,
    w: &mut Window,
    snapshot: &Snapshot,
    ramp: Option<ObjectId>,
    say: &Say<'_>,
) -> Option<Intent> {
    let read = ramp.and_then(|id| Placed::of(snapshot, &*spatial::get(snapshot, id)?));
    let Some((id, layout)) = read.and_then(|p| Some((p.id, p.layout.ok()?))) else {
        kit::note(ui, &say.text(&NO_RAMP));
        return None;
    };
    let body = w.kind.vehicle();
    let now = vehicle::climb(&layout);
    let bad = arc_ui::theme::tokens(ui).colors.error;
    let most = match w.kind {
        Kind::Car | Kind::Van => STEEPEST,
        Kind::Truck | Kind::FireEngine => 0.15,
    };
    let value = [("value", say.number(now.slope * 100.0, 1))];
    if now.slope > most + 1.0e-9 {
        ui.colored_label(bad, say.with(&STEEP, &value));
    } else {
        ui.label(say.with(&IS_SLOPE, &value));
    }
    if now.crest > body.crest() || now.dip > body.dip() {
        ui.colored_label(bad, say.text(&CREST_BAD));
    } else {
        ui.label(say.text(&CREST_OK));
    }
    let need = body.width + RAMP_ROOM;
    if now.width < need - 1.0e-9 {
        let words = [
            ("width", say.number(now.width * 100.0, 0)),
            ("need", say.number(need * 100.0, 0)),
        ];
        ui.colored_label(bad, say.with(&NARROW, &words));
    }
    if !layout.ramp.boundary.is_empty() || layout.ramp.runs.iter().any(|r| r.turn != 0.0) {
        kit::note(ui, &say.text(&NO_RAMP));
        return None;
    }
    length(ui, &say.text(&SLOPE), &mut w.slope, (0.02, STEEPEST), 100.0);
    length(ui, &say.text(&ENDS_LABEL), &mut w.ends, (1.0, 20.0), 1.0);
    let mut width = match w.width {
        Some((of, width)) if of == id => width,
        _ => now.width.max(need),
    };
    length(ui, &say.text(&WIDTH), &mut width, (1.0, 20.0), 100.0);
    w.width = Some((id, width));
    let rise = layout.height - layout.top_off();
    let d = vehicle::divide(rise, w.slope, w.ends)?;
    let words = [
        ("length", say.number(2.0 * d.end + d.main, 1)),
        ("end", say.number(d.end, 1)),
        ("main", say.number(d.main, 1)),
        ("half", say.number(w.slope * 50.0, 1)),
        ("slope", say.number(w.slope * 100.0, 1)),
    ];
    kit::note(ui, &say.with(&PLAN, &words));
    kit::primary(ui, &say.text(&FIT), true).clicked().then(|| {
        Intent::new(FIT_RAMP)
            .with("ramp", id.to_string())
            .with("slope", w.slope)
            .with("ends", w.ends)
            .with("width", width)
    })
}
