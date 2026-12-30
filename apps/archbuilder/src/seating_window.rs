//! The window of the auditorium and the stand: what is asked of the rows, a section with the lines
//! of sight, the figures, and the button that asks for the line of the first row and builds them.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_ui::Intent;
use arc_ui::egui::{self, Pos2, Sense, Shape, Stroke, Ui, Vec2};
use archbuilder_commands::seating::SEATING_PLACE;
use archbuilder_model::bend::RADIUS_RANGE;
use archbuilder_model::seating::{self, Finding, Kind, Plan, Wanted};
use archbuilder_model::units;
use serde_json::json;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-seating-title",
};
const HALL: Message = Message {
    message_id: "ab-seating-hall",
};
const STAND: Message = Message {
    message_id: "ab-seating-stand",
};
const WIDTH: Message = Message {
    message_id: "ab-seating-width",
};
const ROWS: Message = Message {
    message_id: "ab-seating-rows",
};
const DEPTH: Message = Message {
    message_id: "ab-seating-depth",
};
const DISTANCE: Message = Message {
    message_id: "ab-seating-distance",
};
const FOCUS: Message = Message {
    message_id: "ab-seating-focus",
};
const CLEARANCE: Message = Message {
    message_id: "ab-seating-clearance",
};
const FIRST: Message = Message {
    message_id: "ab-seating-first",
};
const AISLE: Message = Message {
    message_id: "ab-seating-aisle",
};
const BETWEEN: Message = Message {
    message_id: "ab-seating-between",
};
const ENDS: Message = Message {
    message_id: "ab-seating-ends",
};
const CURVE: Message = Message {
    message_id: "ab-seating-curve",
};
const CURVE_HINT: Message = Message {
    message_id: "ab-seating-curve-hint",
};
const TIGHT: Message = Message {
    message_id: "ab-seating-tight",
};
const OPEN_BELOW: Message = Message {
    message_id: "ab-seating-open-below",
};
const SEATS: Message = Message {
    message_id: "ab-seating-seats",
};
const FIGURES: Message = Message {
    message_id: "ab-seating-figures",
};
const STEEP: Message = Message {
    message_id: "ab-seating-steep",
};
const NARROW: Message = Message {
    message_id: "ab-seating-narrow",
};
const NO_SEATS: Message = Message {
    message_id: "ab-seating-no-seats",
};
const PLACE: Message = Message {
    message_id: "ab-seating-place",
};
const PLACE_HINT: Message = Message {
    message_id: "ab-seating-place-hint",
};
const PICTURE: Message = Message {
    message_id: "ab-seating-picture",
};
const GUARDS: Message = Message {
    message_id: "ab-seating-guards",
};
const LEAVING: Message = Message {
    message_id: "ab-seating-leaving",
};
const LEAVING_TUNNELS: Message = Message {
    message_id: "ab-seating-leaving-tunnels",
};
const TUNNELS: Message = Message {
    message_id: "ab-seating-tunnels",
};
const TUNNEL_WIDTH: Message = Message {
    message_id: "ab-seating-tunnel-width",
};
const TUNNEL_ROW: Message = Message {
    message_id: "ab-seating-tunnel-row",
};
const NO_TUNNEL: Message = Message {
    message_id: "ab-seating-no-tunnel",
};
const LIMITS: Message = Message {
    message_id: "ab-seating-limits",
};

struct Window {
    open: bool,
    wanted: Wanted,
    open_below: bool,
    guards: bool,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            wanted: Wanted::of(Kind::Hall),
            open_below: false,
            guards: false,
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
        if cx.tab.is_none() {
            w.open = false;
            return;
        }
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-seating"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 17.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| made = body(ui, w, &say));
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn number(
    ui: &mut Ui,
    title: &str,
    value: &mut f64,
    range: (f64, f64),
    speed: f64,
) -> egui::Response {
    kit::field(ui, title, |ui, label| {
        let field = kit::number(value).range(range.0..=range.1).speed(speed);
        ui.add(field.max_decimals(2)).labelled_by(label)
    })
}

fn count(ui: &mut Ui, title: &str, value: &mut usize, range: (usize, usize)) {
    kit::field(ui, title, |ui, label| {
        let field = kit::number(value).range(range.0..=range.1).speed(0.1);
        ui.add(field).labelled_by(label);
    });
}

#[allow(clippy::too_many_lines, reason = "one line for each field")]
fn body(ui: &mut Ui, w: &mut Window, say: &Say<'_>) -> Option<Action> {
    let of = &mut w.wanted;
    ui.horizontal(|ui| {
        for (kind, name) in [(Kind::Hall, &HALL), (Kind::Stand, &STAND)] {
            if ui.radio(of.kind == kind, say.text(name)).clicked() && of.kind != kind {
                *of = Wanted::of(kind);
                w.open_below = kind == Kind::Stand;
                w.guards = kind == Kind::Stand;
            }
        }
    });
    number(ui, &say.text(&WIDTH), &mut of.width, (1.0, 200.0), 0.1);
    number(
        ui,
        &say.text(&CURVE),
        &mut of.curve,
        (0.0, RADIUS_RANGE.1),
        0.1,
    )
    .on_hover_text(say.text(&CURVE_HINT));
    count(ui, &say.text(&ROWS), &mut of.rows, (1, 80));
    number(ui, &say.text(&DEPTH), &mut of.depth, (0.6, 3.0), 0.01);
    number(
        ui,
        &say.text(&DISTANCE),
        &mut of.distance,
        (0.5, 200.0),
        0.1,
    );
    number(ui, &say.text(&FOCUS), &mut of.focus, (-20.0, 20.0), 0.05);
    number(
        ui,
        &say.text(&CLEARANCE),
        &mut of.clearance,
        (0.0, 0.5),
        0.005,
    );
    number(ui, &say.text(&FIRST), &mut of.first, (0.0, 10.0), 0.05);
    number(ui, &say.text(&AISLE), &mut of.aisle, (0.6, 5.0), 0.05);
    count(ui, &say.text(&BETWEEN), &mut of.between, (2, 60));
    count(ui, &say.text(&TUNNELS), &mut of.tunnels, (0, 20));
    if of.tunnels > 0 {
        number(
            ui,
            &say.text(&TUNNEL_WIDTH),
            &mut of.tunnel,
            (1.0, 6.0),
            0.05,
        );
        // People count rows from 1.
        let mut row = of.tunnel_row + 1;
        count(ui, &say.text(&TUNNEL_ROW), &mut row, (2, of.rows.max(2)));
        of.tunnel_row = row - 1;
    }
    ui.checkbox(&mut of.ends, say.text(&ENDS));
    ui.checkbox(&mut w.open_below, say.text(&OPEN_BELOW));
    ui.checkbox(&mut w.guards, say.text(&GUARDS));
    ui.separator();
    if !of.valid() {
        let error = arc_ui::theme::tokens(ui).colors.error;
        ui.colored_label(error, say.text(&TIGHT));
    }
    let plan = seating::plan(of);
    section(ui, of, &plan, say);
    let seats = [
        ("seats", plan.seats.len().to_string()),
        ("wheelchairs", plan.wheelchairs.len().to_string()),
        ("aisles", plan.aisles.len().to_string()),
    ];
    ui.strong(say.with(&SEATS, &seats));
    let least = plan.clearances.iter().copied().reduce(f64::min);
    let top = plan.levels.last().copied().unwrap_or(0.0);
    let figures = [
        ("top", say.number(top, 2)),
        ("rake", say.number(plan.rake, 0)),
        ("clearance", say.number(least.unwrap_or(0.0) * 100.0, 1)),
        ("passage", say.number(plan.passage * 100.0, 0)),
    ];
    ui.label(say.with(&FIGURES, &figures));
    let leaving = [("minutes", say.number(plan.leaving, 1))];
    let line = if plan.tunnels.is_empty() {
        &LEAVING
    } else {
        &LEAVING_TUNNELS
    };
    ui.label(say.with(line, &leaving));
    let error = arc_ui::theme::tokens(ui).colors.error;
    for finding in &plan.findings {
        let line = match finding {
            Finding::Steep => &STEEP,
            Finding::Narrow => &NARROW,
            Finding::NoSeats => &NO_SEATS,
            Finding::NoTunnel => &NO_TUNNEL,
        };
        ui.colored_label(error, say.text(line));
    }
    let clicked = kit::primary(ui, &say.text(&PLACE), of.valid() && !plan.seats.is_empty())
        .on_hover_text(say.text(&PLACE_HINT))
        .clicked();
    kit::note(ui, &say.text(&LIMITS));
    let kind = match of.kind {
        Kind::Hall => "hall",
        Kind::Stand => "stand",
    };
    clicked.then(|| {
        Action::Start(
            Intent::new(SEATING_PLACE)
                .with("open_below", w.open_below)
                .with("guards", w.guards)
                .with(
                    "seating",
                    json!({
                        "kind": kind,
                        "rows": of.rows,
                        "row_depth": of.depth,
                        "distance": of.distance,
                        "focus": of.focus,
                        "clearance": of.clearance,
                        "first_level": of.first,
                        "aisle": of.aisle,
                        "between": of.between,
                        "end_aisles": of.ends,
                        "curve": of.curve,
                        "tunnels": of.tunnels,
                        "tunnel_width": of.tunnel,
                        "tunnel_row": of.tunnel_row + 1,
                    }),
                ),
        )
    })
}

/// The section of the rows with a line of sight from every eye to the point to be seen.
fn section(ui: &mut Ui, w: &Wanted, plan: &Plan, say: &Say<'_>) {
    let tokens = arc_ui::theme::tokens(ui);
    let (strong, faint, accent) = (
        ui.visuals().text_color(),
        ui.visuals().weak_text_color(),
        tokens.colors.accent,
    );
    let (wide, high) = (ui.available_width().min(420.0), 130.0);
    let (area, response) = ui.allocate_exact_size(Vec2::new(wide, high), Sense::hover());
    let label = say.text(&PICTURE);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, label.clone()));
    #[allow(clippy::cast_precision_loss, reason = "a few rows")]
    let deep = w.depth * plan.levels.len() as f64;
    let top = plan.levels.last().copied().unwrap_or(0.0) + 1.4;
    // The eyes sit at the back third of a row.
    let sits = w.depth * 0.7;
    let (left, right) = (sits - w.distance, deep);
    let (low, high) = (w.focus.min(0.0), top.max(w.focus));
    #[allow(clippy::cast_possible_truncation, reason = "a place on the screen")]
    let at = |v: f64, z: f64| {
        let scale = (f64::from(area.width() - 8.0) / (right - left))
            .min(f64::from(area.height() - 8.0) / (high - low).max(0.1));
        Pos2::new(
            area.left() + 4.0 + ((v - left) * scale) as f32,
            area.bottom() - 4.0 - ((z - low) * scale) as f32,
        )
    };
    let painter = ui.painter_at(area);
    let focus = at(left, w.focus);
    let mut treads = vec![at(left, 0.0)];
    for (k, level) in plan.levels.iter().enumerate() {
        #[allow(clippy::cast_precision_loss, reason = "a few rows")]
        let v = w.depth * k as f64;
        treads.push(at(v, *level));
        treads.push(at(v + w.depth, *level));
        let eye = at(v + sits, level + 1.2);
        painter.line_segment([eye, focus], Stroke::new(0.5, faint));
        painter.circle_filled(eye, 2.0, strong);
    }
    painter.add(Shape::line(treads, Stroke::new(1.5, strong)));
    painter.circle_filled(focus, 3.0, accent);
}
