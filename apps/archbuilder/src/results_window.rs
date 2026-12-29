//! The window of the frame analysis: which loads, what is drawn on the members of the 3D view, how
//! large, and the loads themselves. The analysis runs beside the window and again after every
//! change of the model; its results are drawn over the view and never stored.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_base::error::Value;
use arc_doc::Snapshot;
use arc_ui::egui::{self, Ui, Vec2};
use arc_ui::{Intent, OverlayColor, ProductOverlay};
use archbuilder_commands::analytical::{LOAD_COMBINATION_CREATE, LOAD_CREATE};
use archbuilder_model::analytical::CaseCategory;
use archbuilder_model::frame_diagram::{self, Diagram, Quantity, Solved, Tone};
use archbuilder_model::types::{self, LOAD_CASE, LOAD_COMBINATION};
use archbuilder_model::{spatial, units};

use crate::display_dialog::Shown;
use crate::properties::kit;

struct Message {
    message_id: &'static str,
}

const TITLE: Message = Message {
    message_id: "ab-results-title",
};
const LOADS: Message = Message {
    message_id: "ab-results-loads",
};
const ALL_LOADS: Message = Message {
    message_id: "ab-results-all-loads",
};
const DRAWN: Message = Message {
    message_id: "ab-results-drawn",
};
const SIZE: Message = Message {
    message_id: "ab-results-size",
};
const VALUES: Message = Message {
    message_id: "ab-results-values",
};
const PEAK: Message = Message {
    message_id: "ab-results-peak",
};
const RUNNING: Message = Message {
    message_id: "ab-results-running",
};
const NO_CASE: Message = Message {
    message_id: "ab-results-no-case",
};
const FAILED: Message = Message {
    message_id: "ab-results-failed",
};
const IDLE: Message = Message {
    message_id: "ab-results-idle",
};
const ADD_LOAD: Message = Message {
    message_id: "ab-results-add-load",
};
const CASE: Message = Message {
    message_id: "ab-results-case",
};
const DOWN: Message = Message {
    message_id: "ab-results-down",
};
const DOWN_HINT: Message = Message {
    message_id: "ab-results-down-hint",
};
const APPLY: Message = Message {
    message_id: "ab-results-apply",
};
const COMBINE: Message = Message {
    message_id: "ab-results-combine",
};
const ADD_COMBINATION: Message = Message {
    message_id: "ab-results-add-combination",
};
const LIMITS: Message = Message {
    message_id: "ab-results-limits",
};

/// The most values written in the view.
const MOST_VALUES: usize = 40;
/// Values smaller than this part of the largest one are not written.
const LEAST_VALUE: f64 = 0.05;

/// What the drawn overlays were made for: the quantity, the size, the values and the separator.
type Look = (Quantity, u32, bool, char);

const fn quantity_name(q: Quantity) -> &'static str {
    match q {
        Quantity::Moment => {
            Message {
                message_id: "ab-results-moment",
            }
            .message_id
        }
        Quantity::Shear => {
            Message {
                message_id: "ab-results-shear",
            }
            .message_id
        }
        Quantity::Axial => {
            Message {
                message_id: "ab-results-axial",
            }
            .message_id
        }
        Quantity::Deflection => {
            Message {
                message_id: "ab-results-deflection",
            }
            .message_id
        }
        Quantity::Stress => {
            Message {
                message_id: "ab-results-stress",
            }
            .message_id
        }
        Quantity::Reactions => {
            Message {
                message_id: "ab-results-reactions",
            }
            .message_id
        }
    }
}

const fn category_name(c: CaseCategory) -> &'static str {
    match c {
        CaseCategory::Dead => {
            Message {
                message_id: "ab-results-dead",
            }
            .message_id
        }
        CaseCategory::Live => {
            Message {
                message_id: "ab-results-live",
            }
            .message_id
        }
        CaseCategory::Snow => {
            Message {
                message_id: "ab-results-snow",
            }
            .message_id
        }
        CaseCategory::Wind => {
            Message {
                message_id: "ab-results-wind",
            }
            .message_id
        }
        CaseCategory::Seismic => {
            Message {
                message_id: "ab-results-seismic",
            }
            .message_id
        }
    }
}

/// Which loads act.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Acting {
    All,
    Case(ObjectId),
    Combination(ObjectId),
}

impl Acting {
    /// The case and the combination it names.
    pub(crate) fn ids(self) -> (Option<ObjectId>, Option<ObjectId>) {
        match self {
            Self::All => (None, None),
            Self::Case(id) => (Some(id), None),
            Self::Combination(id) => (None, Some(id)),
        }
    }
}

/// An analysis: of which model and loads, and what came out.
struct Outcome {
    of: Snapshot,
    acting: Acting,
    solved: Option<Solved>,
}

struct Window {
    open: bool,
    acting: Acting,
    quantity: Quantity,
    /// The size of the ordinates in percent of the usual one.
    size: u32,
    values: bool,
    running: Option<(Snapshot, Acting, Receiver<Outcome>)>,
    outcome: Option<Outcome>,
    /// The diagram as drawn, with the quantity, the size and the language it was made for.
    drawn: Option<(Look, Vec<ProductOverlay>)>,
    peak: f64,
    category: CaseCategory,
    down: f64,
    factors: [f64; 5],
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            open: false,
            acting: Acting::All,
            quantity: Quantity::Moment,
            size: 100,
            values: true,
            running: None,
            outcome: None,
            drawn: None,
            peak: 0.0,
            category: CaseCategory::Dead,
            down: 5.0,
            factors: [1.35, 1.5, 0.0, 0.0, 0.0],
        })
    };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// `value` of `quantity` in the unit it is written in, with the unit.
fn written(quantity: Quantity, value: f64, separator: char) -> String {
    let (value, unit) = match quantity {
        Quantity::Moment => (value / 1.0e3, "kNm"),
        Quantity::Shear | Quantity::Axial | Quantity::Reactions => (value / 1.0e3, "kN"),
        Quantity::Deflection => (value * 1.0e3, "mm"),
        Quantity::Stress => (value / 1.0e6, "MPa"),
    };
    let text = format!("{value:.1} {unit}");
    if separator == '.' {
        text
    } else {
        text.replace('.', &separator.to_string())
    }
}

/// Green over yellow to red.
fn level_color(level: f64) -> OverlayColor {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a byte"
    )]
    let part = |v: f64| (v.clamp(0.0, 1.0) * 200.0) as u8 + 30;
    OverlayColor::Rgba([part(2.0 * level), part(2.0 - 2.0 * level), 40, 255])
}

fn overlays_of(diagram: &Diagram, w: &Window, separator: char) -> Vec<ProductOverlay> {
    let mut out: Vec<ProductOverlay> = diagram
        .lines
        .iter()
        .map(|(points, tone)| {
            let color = match tone {
                Tone::Axis => OverlayColor::Muted,
                Tone::Positive => OverlayColor::Rgba([70, 150, 240, 255]),
                Tone::Negative => OverlayColor::Rgba([235, 90, 70, 255]),
                Tone::Level(level) => level_color(*level),
            };
            ProductOverlay::Path {
                points: points.clone(),
                dashed: false,
            }
            .colored(color)
        })
        .collect();
    if w.values {
        let least = LEAST_VALUE * diagram.peak;
        out.extend(
            diagram
                .values
                .iter()
                .take(MOST_VALUES)
                .take_while(|(_, v)| v.abs() > least)
                .map(|(at, v)| {
                    ProductOverlay::Label {
                        at: *at,
                        text: written(w.quantity, *v, separator),
                    }
                    .colored(OverlayColor::Ink)
                }),
        );
    }
    out
}

/// The results over the 3D view of this frame, while the window is open and they are those of
/// `snapshot`.
pub fn overlays(snapshot: &Snapshot, language: &str) -> Vec<ProductOverlay> {
    let separator = units::decimal_separator(language);
    WINDOW.with_borrow_mut(|w| {
        let current = w
            .outcome
            .as_ref()
            .filter(|o| w.open && o.of.ptr_eq(snapshot) && o.acting == w.acting);
        let Some(solved) = current.and_then(|o| o.solved.as_ref()) else {
            return Vec::new();
        };
        let key = (w.quantity, w.size, w.values, separator);
        if let Some((of, lines)) = &w.drawn
            && *of == key
        {
            return lines.clone();
        }
        let diagram = solved.diagram(w.quantity, f64::from(w.size) / 100.0);
        let lines = overlays_of(&diagram, w, separator);
        w.peak = diagram.peak;
        w.drawn = Some((key, lines.clone()));
        lines
    })
}

impl Window {
    /// Takes a finished analysis, and starts one when the last is of another model or load.
    fn follow(&mut self, snapshot: &Snapshot, ctx: &egui::Context) {
        if let Some((_, _, done)) = &self.running {
            match done.try_recv() {
                Ok(outcome) => {
                    self.outcome = Some(outcome);
                    self.running = None;
                    self.drawn = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.running = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
            }
        }
        let current = |of: &Snapshot, acting| of.ptr_eq(snapshot) && acting == self.acting;
        if self
            .outcome
            .as_ref()
            .is_some_and(|o| current(&o.of, o.acting))
        {
            return;
        }
        let (send, done) = channel();
        let (of, acting, ctx) = (snapshot.clone(), self.acting, ctx.clone());
        self.running = Some((snapshot.clone(), acting, done));
        std::thread::spawn(move || {
            let (case, combination) = match acting {
                Acting::All => (None, None),
                Acting::Case(id) => (Some(id), None),
                Acting::Combination(id) => (None, Some(id)),
            };
            let solved = frame_diagram::solve(&of, case, combination);
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, acting, solved });
            ctx.request_repaint();
        });
    }
}

/// The records of the type `key` with their names.
pub(crate) fn named(snapshot: &Snapshot, key: &str) -> Vec<(ObjectId, String)> {
    let name = |o: &arc_doc::Object| types::text(&o.values, 0).unwrap_or_default().to_owned();
    spatial::objects(snapshot, key)
        .iter()
        .map(|o| (o.id, name(o)))
        .collect()
}

type Say<'a> = &'a dyn Fn(&str, &[(&str, Value)]) -> String;

/// Draws the window while it is open and the viewport shows a 3D view.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>, shown: Option<&Shown>) {
    WINDOW.with_borrow_mut(|w| {
        let snapshot = shown
            .filter(|_| w.open)
            .and_then(|s| Some(cx.app.tab(s.tab).ok()?.document().snapshot()));
        let Some(snapshot) = snapshot else {
            w.open = false;
            w.outcome = None;
            w.drawn = None;
            return;
        };
        let localize = cx.localize;
        let say = |id: &str, args: &[(&str, Value)]| {
            localize.message(id, args).unwrap_or_else(|| id.to_owned())
        };
        let separator = units::decimal_separator(cx.language);
        let mut started = Vec::new();
        let mut stays = true;
        let width = arc_ui::theme::tokens(ui).metrics.row_height * 14.0;
        egui::Window::new(say(TITLE.message_id, &[]))
            .id(egui::Id::unique("ab-results"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(width)
            .default_pos(ui.max_rect().left_top() + Vec2::new(16.0, 16.0))
            .show(ui.ctx(), |ui| {
                results(ui, w, &snapshot, &say, separator);
                kit::fold(
                    ui,
                    "results-loads",
                    &say(ADD_LOAD.message_id, &[]),
                    named(&snapshot, LOAD_CASE).is_empty(),
                    |ui| loads(ui, w, &say, &mut started),
                );
                kit::fold(
                    ui,
                    "results-combination",
                    &say(COMBINE.message_id, &[]),
                    false,
                    |ui| combination(ui, w, &say, &mut started),
                );
                kit::note(ui, &say(LIMITS.message_id, &[]));
            });
        w.open = stays;
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn results(ui: &mut Ui, w: &mut Window, snapshot: &Snapshot, say: Say<'_>, separator: char) {
    let cases = named(snapshot, LOAD_CASE);
    let combinations = named(snapshot, LOAD_COMBINATION);
    let mut offered = vec![(Acting::All, say(ALL_LOADS.message_id, &[]))];
    offered.extend(cases.iter().map(|c| (Acting::Case(c.0), c.1.clone())));
    offered.extend(
        combinations
            .iter()
            .map(|c| (Acting::Combination(c.0), c.1.clone())),
    );
    if !offered.iter().any(|o| o.0 == w.acting) {
        w.acting = Acting::All;
    }
    kit::field(ui, &say(LOADS.message_id, &[]), |ui, label| {
        let chosen = offered.iter().find(|o| o.0 == w.acting);
        kit::combo("ab-results-loads")
            .width(150.0)
            .selected_text(chosen.map_or("", |o| o.1.as_str()))
            .show_ui(ui, |ui| {
                for (acting, name) in &offered {
                    ui.selectable_value(&mut w.acting, *acting, name);
                }
            })
            .response
            .labelled_by(label);
    });
    kit::field(ui, &say(DRAWN.message_id, &[]), |ui, label| {
        kit::combo("ab-results-drawn")
            .width(150.0)
            .selected_text(say(quantity_name(w.quantity), &[]))
            .show_ui(ui, |ui| {
                for q in Quantity::ALL {
                    ui.selectable_value(&mut w.quantity, q, say(quantity_name(q), &[]));
                }
            })
            .response
            .labelled_by(label);
    });
    kit::field(ui, &say(SIZE.message_id, &[]), |ui, label| {
        let slider = egui::Slider::new(&mut w.size, 10..=500).suffix(" %");
        ui.add_enabled(w.quantity != Quantity::Stress, slider)
            .labelled_by(label);
    });
    ui.checkbox(&mut w.values, say(VALUES.message_id, &[]));
    if cases.is_empty() {
        kit::note(ui, &say(NO_CASE.message_id, &[]));
        return;
    }
    w.follow(snapshot, ui.ctx());
    if w.running.is_some() {
        kit::note(ui, &say(RUNNING.message_id, &[]));
        return;
    }
    match w.outcome.as_ref().map(|o| o.solved.as_ref()) {
        Some(Some(solved)) => {
            let value = Value::Text(written(w.quantity, w.peak, separator));
            kit::line(ui, say(PEAK.message_id, &[("value", value)]));
            if !solved.idle.is_empty() {
                let count = Value::Int(i64::try_from(solved.idle.len()).unwrap_or(i64::MAX));
                kit::note(ui, &say(IDLE.message_id, &[("count", count)]));
            }
        }
        Some(None) => {
            kit::note(ui, &say(FAILED.message_id, &[]));
        }
        None => {}
    }
}

fn loads(ui: &mut Ui, w: &mut Window, say: Say<'_>, started: &mut Vec<Intent>) {
    kit::field(ui, &say(CASE.message_id, &[]), |ui, label| {
        kit::combo("ab-results-case")
            .width(150.0)
            .selected_text(say(category_name(w.category), &[]))
            .show_ui(ui, |ui| {
                for c in CaseCategory::ALL {
                    ui.selectable_value(&mut w.category, c, say(category_name(c), &[]));
                }
            })
            .response
            .labelled_by(label);
    });
    kit::field(ui, &say(DOWN.message_id, &[]), |ui, label| {
        ui.add(
            egui::DragValue::new(&mut w.down)
                .speed(0.1)
                .range(-1.0e5..=1.0e5),
        )
        .labelled_by(label)
        .on_hover_text(say(DOWN_HINT.message_id, &[]));
    });
    if kit::primary(ui, &say(APPLY.message_id, &[]), w.down != 0.0).clicked() {
        started.push(
            Intent::new(LOAD_CREATE)
                .with("category", w.category.name())
                .with("fz", -1000.0 * w.down),
        );
    }
}

fn combination(ui: &mut Ui, w: &mut Window, say: Say<'_>, started: &mut Vec<Intent>) {
    for (c, factor) in CaseCategory::ALL.into_iter().zip(&mut w.factors) {
        kit::field(ui, &say(category_name(c), &[]), |ui, label| {
            ui.add(egui::DragValue::new(factor).speed(0.05).range(-10.0..=10.0))
                .labelled_by(label);
        });
    }
    let any = w.factors.iter().any(|f| *f != 0.0);
    if kit::primary(ui, &say(ADD_COMBINATION.message_id, &[]), any).clicked() {
        let intent = Intent::new(LOAD_COMBINATION_CREATE);
        started.push(
            CaseCategory::ALL
                .into_iter()
                .zip(w.factors)
                .fold(intent, |i, (c, f)| i.with(c.name(), f)),
        );
    }
}
