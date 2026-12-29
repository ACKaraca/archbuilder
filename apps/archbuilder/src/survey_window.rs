//! The window of a room measured by tape: its lengths, angles and diagonals, the shape that fits
//! them best with what does not fit, and its walls, doors and windows drawn into the storey.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_ui::Intent;
use arc_ui::egui::{self, Align2, Pos2, Sense, Stroke, Ui, Vec2};
use archbuilder_commands::insert as usual;
use archbuilder_commands::room_survey::{
    OpeningKind, SURVEY_DRAW, SurveyDiagonal, SurveyOpening, SurveySide,
};
use archbuilder_model::room_survey::{self, Diagonal, Fitted, Place, Side, Survey, TOLERANCE};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-survey-title",
};
const HINT: Message = Message {
    message_id: "ab-survey-hint",
};
const LENGTH: Message = Message {
    message_id: "ab-survey-length",
};
const ANGLE: Message = Message {
    message_id: "ab-survey-angle",
};
const DRAWN: Message = Message {
    message_id: "ab-survey-drawn",
};
const ADD_SIDE: Message = Message {
    message_id: "ab-survey-add-side",
};
const REMOVE: Message = Message {
    message_id: "ab-survey-remove",
};
const DIAGONALS: Message = Message {
    message_id: "ab-survey-diagonals",
};
const ADD_DIAGONAL: Message = Message {
    message_id: "ab-survey-add-diagonal",
};
const OPENINGS: Message = Message {
    message_id: "ab-survey-openings",
};
const ADD_OPENING: Message = Message {
    message_id: "ab-survey-add-opening",
};
const SIDE: Message = Message {
    message_id: "ab-survey-side",
};
const FROM_CORNER: Message = Message {
    message_id: "ab-survey-from-corner",
};
const WIDTH: Message = Message {
    message_id: "ab-survey-width",
};
const DOOR: Message = Message {
    message_id: "ab-survey-door",
};
const WINDOW_KIND: Message = Message {
    message_id: "ab-survey-window",
};
const BARE: Message = Message {
    message_id: "ab-survey-bare",
};
const PLACE: Message = Message {
    message_id: "ab-survey-place",
};
const START: Message = Message {
    message_id: "ab-survey-start",
};
const DIRECTION: Message = Message {
    message_id: "ab-survey-direction",
};
const CLOCKWISE: Message = Message {
    message_id: "ab-survey-clockwise",
};
const THICKNESS: Message = Message {
    message_id: "ab-survey-thickness",
};
const NAME: Message = Message {
    message_id: "ab-survey-name",
};
const DRAW: Message = Message {
    message_id: "ab-survey-draw",
};
const NO_ROOM: Message = Message {
    message_id: "ab-survey-no-room",
};
const FITS: Message = Message {
    message_id: "ab-survey-fits",
};
const MISSING: Message = Message {
    message_id: "ab-survey-missing",
};
const MISSES: Message = Message {
    message_id: "ab-survey-misses",
};
const WRONG_SIDE: Message = Message {
    message_id: "ab-survey-wrong-side",
};
const WRONG_DIAGONAL: Message = Message {
    message_id: "ab-survey-wrong-diagonal",
};

/// A side as it is typed: meters and degrees.
#[derive(Clone, Copy)]
struct TypedSide {
    length: f64,
    angle: f64,
    drawn: bool,
}

/// An opening on the side `side`, counted from 1.
#[derive(Clone, Copy)]
struct TypedOpening {
    side: usize,
    kind: OpeningKind,
    distance: f64,
    width: f64,
}

struct Window {
    open: bool,
    sides: Vec<TypedSide>,
    /// Two corners, counted from 1, and the length between them.
    diagonals: Vec<(usize, usize, f64)>,
    openings: Vec<TypedOpening>,
    start: [f64; 2],
    /// In degrees.
    direction: f64,
    clockwise: bool,
    /// In centimeters.
    thickness: f64,
    name: String,
    /// The shape of the measures it was found for.
    fitted: Option<(Survey, Option<Fitted>)>,
}

impl Window {
    const fn new() -> Self {
        Self {
            open: false,
            sides: Vec::new(),
            diagonals: Vec::new(),
            openings: Vec::new(),
            start: [0.0; 2],
            direction: 0.0,
            clockwise: false,
            thickness: 20.0,
            name: String::new(),
            fitted: None,
        }
    }

    fn survey(&self) -> Survey {
        Survey {
            sides: self
                .sides
                .iter()
                .map(|s| Side {
                    length: s.length,
                    angle: s.angle.to_radians(),
                })
                .collect(),
            diagonals: self
                .diagonals
                .iter()
                .map(|(from, to, length)| Diagonal {
                    from: from.saturating_sub(1),
                    to: to.saturating_sub(1),
                    length: *length,
                })
                .collect(),
        }
    }

    fn fit(&mut self) -> Option<Fitted> {
        let survey = self.survey();
        if self.fitted.as_ref().is_none_or(|(of, _)| *of != survey) {
            let shape = survey.fit();
            self.fitted = Some((survey, shape));
        }
        self.fitted.as_ref().and_then(|(_, shape)| shape.clone())
    }

    /// Two corners that no measure joins yet.
    fn free(&self) -> Option<(usize, usize)> {
        let n = self.sides.len();
        let taken = |a: usize, b: usize| {
            self.diagonals
                .iter()
                .any(|(p, q, _)| (*p, *q) == (a, b) || (*p, *q) == (b, a))
        };
        (1..=n)
            .flat_map(|a| (a + 2..=n).map(move |b| (a, b)))
            .find(|(a, b)| (*a, *b) != (1, n) && !taken(*a, *b))
    }

    fn intent(&self, storey: Option<ObjectId>) -> Intent {
        let sides: Vec<SurveySide> = self
            .sides
            .iter()
            .enumerate()
            .map(|(i, s)| SurveySide {
                length: s.length,
                angle: Some(s.angle.to_radians()),
                thickness: None,
                drawn: s.drawn,
                openings: self
                    .openings
                    .iter()
                    .filter(|o| o.side == i + 1)
                    .map(|o| SurveyOpening {
                        kind: o.kind,
                        distance: o.distance,
                        width: o.width,
                        height: None,
                        sill: None,
                    })
                    .collect(),
            })
            .collect();
        let diagonals: Vec<SurveyDiagonal> = self
            .diagonals
            .iter()
            .map(|(from, to, length)| SurveyDiagonal {
                from: *from,
                to: *to,
                length: *length,
            })
            .collect();
        let json = |v: serde_json::Result<serde_json::Value>| v.unwrap_or_default();
        let mut intent = Intent::new(SURVEY_DRAW)
            .with("sides", json(serde_json::to_value(sides)))
            .with("diagonals", json(serde_json::to_value(diagonals)))
            .with("start", self.start.to_vec())
            .with("direction", self.direction.to_radians())
            .with("clockwise", self.clockwise)
            .with("thickness", self.thickness / 100.0);
        if !self.name.trim().is_empty() {
            intent = intent.with("name", self.name.trim().to_owned());
        }
        if let Some(storey) = storey {
            intent = intent.with("storey", storey.to_string());
        }
        intent
    }
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window::new()) };
}

/// Opens the window, or closes it when it is open; what was typed stays.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        if w.sides.is_empty() {
            let side = |length| TypedSide {
                length,
                angle: 90.0,
                drawn: false,
            };
            w.sides = [4.0, 3.0, 4.0, 3.0].map(side).to_vec();
        }
    });
}

/// Draws the window while it is open; the room goes on the storey the view shows.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        let Some(tab) = cx.tab.filter(|_| w.open) else {
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let fitted = w.fit();
        let mut stays = true;
        let mut draw = false;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-room-survey"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    kit::muted(ui, say.text(&HINT));
                    sketch(ui, fitted.as_ref(), w.clockwise);
                    result(ui, w, fitted.as_ref(), &say);
                    sides(ui, w, fitted.as_ref(), &say);
                    diagonals(ui, w, fitted.as_ref(), &say);
                    openings(ui, w, &say);
                    ui.separator();
                    placement(ui, w, &say);
                    draw = kit::primary(ui, &say.text(&DRAW), fitted.is_some()).clicked();
                });
            });
        w.open = stays;
        if draw {
            let document = cx.app.tab(tab).ok().map(|t| t.document().snapshot());
            let storey = document.and_then(|s| crate::assist::active_storey(tab, &s));
            cx.actions.push(Action::Intent(w.intent(storey)));
        }
    });
}

/// The shape with its corners numbered; the sides that miss their measure stand out.
fn sketch(ui: &mut Ui, fitted: Option<&Fitted>, clockwise: bool) {
    let t = arc_ui::theme::tokens(ui);
    let row = t.metrics.row_height;
    let room = Vec2::new(ui.available_width().min(row * 15.0), row * 6.0);
    let (response, painter) = ui.allocate_painter(room, Sense::hover());
    let Some(fitted) = fitted else {
        return;
    };
    let place = Place {
        start: [0.0; 2],
        direction: 0.0,
        clockwise,
    };
    let points: Vec<[f64; 2]> = fitted.corners.iter().map(|p| place.put(*p)).collect();
    let bounds = |k: usize| {
        let of = points.iter().map(|p| p[k]);
        (
            of.clone().fold(f64::MAX, f64::min),
            of.fold(f64::MIN, f64::max),
        )
    };
    let ((left, right), (low, high)) = (bounds(0), bounds(1));
    let area = response.rect.shrink(row * 0.7);
    let scale = (f64::from(area.width()) / (right - left).max(0.01))
        .min(f64::from(area.height()) / (high - low).max(0.01));
    #[allow(clippy::cast_possible_truncation, reason = "pixels")]
    let at = |p: [f64; 2]| {
        area.center()
            + Vec2::new(
                ((p[0] - f64::midpoint(left, right)) * scale) as f32,
                ((f64::midpoint(low, high) - p[1]) * scale) as f32,
            )
    };
    let ends: Vec<Pos2> = points.iter().map(|p| at(*p)).collect();
    let middle = area.center();
    for (i, a) in ends.iter().enumerate() {
        let b = ends[(i + 1) % ends.len()];
        let misses = fitted.misses.get(i).is_some_and(|m| m.abs() > TOLERANCE);
        let color = if misses {
            t.colors.error
        } else {
            t.colors.text
        };
        painter.line_segment([*a, b], Stroke::new(2.0, color));
        let out = (*a - middle).normalized() * row * 0.4;
        painter.text(
            *a + out,
            Align2::CENTER_CENTER,
            i + 1,
            egui::TextStyle::Small.resolve(ui.style()),
            t.colors.text_muted,
        );
    }
}

/// What the shape says about the measures.
fn result(ui: &mut Ui, w: &Window, fitted: Option<&Fitted>, say: &Say<'_>) {
    let Some(fitted) = fitted else {
        kit::note(ui, &say.text(&NO_ROOM));
        return;
    };
    let area = ("area", say.number(fitted.area(), 2));
    let worst = ("worst", say.number(fitted.worst() * 100.0, 1));
    if fitted.missing > 0 {
        let count = ("count", fitted.missing.to_string());
        kit::note(ui, &say.with(&MISSING, &[area, count]));
        return;
    }
    if fitted.worst() <= TOLERANCE {
        kit::note(ui, &say.with(&FITS, &[area, worst]));
        return;
    }
    kit::note(ui, &say.with(&MISSES, &[worst]));
    let sides = w.sides.len();
    match fitted.wrong {
        Some(k) if k < sides => {
            kit::note(ui, &say.with(&WRONG_SIDE, &[("side", (k + 1).to_string())]));
        }
        Some(k) => {
            if let Some((from, to, _)) = w.diagonals.get(k - sides) {
                let named = [("from", from.to_string()), ("to", to.to_string())];
                kit::note(ui, &say.with(&WRONG_DIAGONAL, &named));
            }
        }
        None => {}
    }
}

/// By how much the measure `k` misses, in centimeters.
fn missed(ui: &mut Ui, fitted: Option<&Fitted>, k: usize, say: &Say<'_>) {
    let miss = fitted.and_then(|f| f.misses.get(k)).copied();
    let text = miss.map_or_else(String::new, |m| {
        let sign = if m > 0.0005 { "+" } else { "" };
        format!("{sign}{} cm", say.number(m * 100.0, 1))
    });
    let color = if miss.is_some_and(|m| m.abs() > TOLERANCE) {
        arc_ui::theme::tokens(ui).colors.error
    } else {
        arc_ui::theme::tokens(ui).colors.text_muted
    };
    ui.label(egui::RichText::new(text).color(color));
}

fn meters(value: &mut f64) -> egui::DragValue<'_> {
    kit::number(value)
        .range(room_survey::LENGTH_RANGE.0..=room_survey::LENGTH_RANGE.1)
        .speed(0.01)
        .max_decimals(3)
        .suffix(" m")
}

fn corner(value: &mut usize, count: usize) -> egui::DragValue<'_> {
    kit::number(value).range(1..=count).speed(0.1)
}

fn sides(ui: &mut Ui, w: &mut Window, fitted: Option<&Fitted>, say: &Say<'_>) {
    let mut gone = None;
    let enough = w.sides.len() > 3;
    egui::Grid::new("ab-survey-sides")
        .num_columns(6)
        .show(ui, |ui| {
            ui.label("");
            for head in [&LENGTH, &ANGLE, &DRAWN] {
                kit::muted(ui, say.text(head));
            }
            ui.end_row();
            let count = w.sides.len();
            for (i, side) in w.sides.iter_mut().enumerate() {
                ui.label(format!("{}–{}", i + 1, (i + 1) % count + 1));
                ui.add(meters(&mut side.length));
                ui.add(
                    kit::number(&mut side.angle)
                        .range(10.0..=350.0)
                        .max_decimals(1)
                        .suffix("°"),
                );
                ui.checkbox(&mut side.drawn, "");
                missed(ui, fitted, i, say);
                if kit::delete(ui, &say.text(&REMOVE), enough).clicked() {
                    gone = Some(i);
                }
                ui.end_row();
            }
        });
    if let Some(i) = gone {
        w.sides.remove(i);
        w.openings.retain(|o| o.side != i + 1);
        for opening in w.openings.iter_mut().filter(|o| o.side > i + 1) {
            opening.side -= 1;
        }
        // The corners are others now.
        w.diagonals.clear();
    }
    if w.sides.len() < room_survey::MAX_SIDES && ui.button(say.text(&ADD_SIDE)).clicked() {
        w.sides.push(TypedSide {
            length: 1.0,
            angle: 90.0,
            drawn: false,
        });
    }
}

fn diagonals(ui: &mut Ui, w: &mut Window, fitted: Option<&Fitted>, say: &Say<'_>) {
    let count = w.sides.len();
    kit::section(ui, "ab-survey-diagonals", &say.text(&DIAGONALS), |ui| {
        let mut gone = None;
        egui::Grid::new("ab-survey-diagonal-rows")
            .num_columns(5)
            .show(ui, |ui| {
                for (i, (from, to, length)) in w.diagonals.iter_mut().enumerate() {
                    ui.add(corner(from, count));
                    ui.add(corner(to, count));
                    ui.add(meters(length));
                    missed(ui, fitted, count + i, say);
                    if kit::delete(ui, &say.text(&REMOVE), true).clicked() {
                        gone = Some(i);
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = gone {
            w.diagonals.remove(i);
        }
        let free = w.free();
        let add = egui::Button::new(say.text(&ADD_DIAGONAL));
        if ui.add_enabled(free.is_some(), add).clicked()
            && let Some((from, to)) = free
        {
            // As long as in the shape so far, so that the number is only corrected.
            let length = fitted.map_or(1.0, |f| {
                let (a, b) = (f.corners[from - 1], f.corners[to - 1]);
                ((b[0] - a[0]).hypot(b[1] - a[1]) * 1000.0).round() / 1000.0
            });
            w.diagonals.push((from, to, length));
        }
    });
}

fn openings(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let count = w.sides.len();
    let kinds = [
        (OpeningKind::Door, &DOOR),
        (OpeningKind::Window, &WINDOW_KIND),
        (OpeningKind::Opening, &BARE),
    ];
    kit::section(ui, "ab-survey-openings", &say.text(&OPENINGS), |ui| {
        let mut gone = None;
        if !w.openings.is_empty() {
            egui::Grid::new("ab-survey-opening-rows")
                .num_columns(5)
                .show(ui, |ui| {
                    ui.label("");
                    for head in [&SIDE, &FROM_CORNER, &WIDTH] {
                        kit::muted(ui, say.text(head));
                    }
                    ui.end_row();
                    for (i, o) in w.openings.iter_mut().enumerate() {
                        let shown = kinds.iter().find(|(k, _)| *k == o.kind);
                        kit::combo(("ab-survey-kind", i))
                            .width(80.0)
                            .selected_text(shown.map_or_else(String::new, |(_, m)| say.text(m)))
                            .show_ui(ui, |ui| {
                                for (kind, label) in kinds {
                                    ui.selectable_value(&mut o.kind, kind, say.text(label));
                                }
                            });
                        ui.add(corner(&mut o.side, count));
                        ui.add(meters(&mut o.distance).range(0.0..=200.0));
                        ui.add(meters(&mut o.width));
                        if kit::delete(ui, &say.text(&REMOVE), true).clicked() {
                            gone = Some(i);
                        }
                        ui.end_row();
                    }
                });
        }
        if let Some(i) = gone {
            w.openings.remove(i);
        }
        if ui.button(say.text(&ADD_OPENING)).clicked() {
            w.openings.push(TypedOpening {
                side: 1,
                kind: OpeningKind::Door,
                distance: 0.5,
                width: usual::DOOR_WIDTH,
            });
        }
    });
}

fn placement(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    kit::muted(ui, say.text(&PLACE));
    kit::field(ui, &say.text(&START), |ui, _| {
        for value in &mut w.start {
            ui.add(meters(value).range(-1.0e5..=1.0e5));
        }
    });
    kit::field(ui, &say.text(&DIRECTION), |ui, label| {
        ui.add(
            kit::number(&mut w.direction)
                .range(-360.0..=360.0)
                .max_decimals(2)
                .suffix("°"),
        )
        .labelled_by(label);
    });
    ui.checkbox(&mut w.clockwise, say.text(&CLOCKWISE));
    kit::field(ui, &say.text(&THICKNESS), |ui, label| {
        ui.add(
            kit::number(&mut w.thickness)
                .range(1.0..=200.0)
                .max_decimals(1),
        )
        .labelled_by(label);
    });
    kit::field(ui, &say.text(&NAME), |ui, label| {
        ui.add(kit::edit(&mut w.name).desired_width(f32::INFINITY))
            .labelled_by(label);
    });
}
