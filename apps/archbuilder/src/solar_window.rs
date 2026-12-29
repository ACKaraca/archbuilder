//! The window of the solar panels: what they make in a year against what the building uses, by
//! where they face, and the form that lays them on the roofs. The figures are worked out again
//! after every change of the model while the window is open, and never stored.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Color32, Sense, Ui, Vec2};
use archbuilder_commands::solar::SOLAR_PLACE;
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_io::solar::LOSSES as USUAL;
use archbuilder_model::performance::Settings;
use archbuilder_model::solar::{self, Field};
use archbuilder_model::types::{FLOOR, ROOF};
use archbuilder_model::{spatial, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-solar-title",
};
const RUNNING: Message = Message {
    message_id: "ab-solar-running",
};
const FAILED: Message = Message {
    message_id: "ab-solar-failed",
};
const NONE: Message = Message {
    message_id: "ab-solar-none",
};
const MADE: Message = Message {
    message_id: "ab-solar-made",
};
const USED: Message = Message {
    message_id: "ab-solar-used",
};
const CARBON: Message = Message {
    message_id: "ab-solar-carbon",
};
const FIELD_LINE: Message = Message {
    message_id: "ab-solar-field-line",
};
const FIELD_NAME: Message = Message {
    message_id: "ab-solar-field-name",
};
const MONTH: Message = Message {
    message_id: "ab-solar-month",
};
const LAY: Message = Message {
    message_id: "ab-solar-lay",
};
const ON_SELECTED: Message = Message {
    message_id: "ab-solar-on-selected",
};
const ON_ALL: Message = Message {
    message_id: "ab-solar-on-all",
};
const BEST: Message = Message {
    message_id: "ab-solar-best",
};
const UPRIGHT: Message = Message {
    message_id: "ab-solar-upright",
};
const LYING: Message = Message {
    message_id: "ab-solar-lying",
};
const LARGE: Message = Message {
    message_id: "ab-solar-large",
};
const MARGIN: Message = Message {
    message_id: "ab-solar-margin",
};
const TILT: Message = Message {
    message_id: "ab-solar-tilt",
};
const LEAST: Message = Message {
    message_id: "ab-solar-least",
};
const MOST: Message = Message {
    message_id: "ab-solar-most",
};
const LOSSES: Message = Message {
    message_id: "ab-solar-losses",
};
const REMOVE: Message = Message {
    message_id: "ab-solar-remove",
};
const COPY: Message = Message {
    message_id: "ab-solar-copy",
};
const LIMITS: Message = Message {
    message_id: "ab-solar-limits",
};

/// The ways panels may lie: the message and the name in the command.
const WAYS: [(&Message, &str); 3] = [(&BEST, "best"), (&UPRIGHT, "upright"), (&LYING, "lying")];

struct Figures {
    fields: Vec<Field>,
    used: f64,
    /// Kilograms of carbon dioxide of a kilowatt hour.
    carbon: f64,
}

struct Outcome {
    of: Snapshot,
    /// `None` when the work broke off.
    figures: Option<Figures>,
}

struct Running {
    of: Snapshot,
    done: Receiver<Outcome>,
    /// Set to end the work early.
    stop: Arc<AtomicBool>,
}

/// The values of the form.
struct Form {
    way: usize,
    large: bool,
    margin: f64,
    tilt: f64,
    least: f64,
    most: f64,
}

struct Window {
    open: bool,
    running: Option<Running>,
    outcome: Option<Outcome>,
    form: Form,
    /// What is lost, in percent.
    losses: f64,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            open: false,
            running: None,
            outcome: None,
            form: Form {
                way: 0,
                large: false,
                margin: 0.3,
                tilt: 15.0,
                least: 85.0,
                most: 0.0,
            },
            losses: USUAL * 100.0,
        }
    }
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        if !w.open {
            w.rest();
        }
    });
}

impl Window {
    /// Takes finished figures, and starts new ones when the last are of another model.
    fn follow(&mut self, snapshot: &Snapshot, ctx: &egui::Context) {
        if let Some(running) = &self.running {
            match running.done.try_recv() {
                Ok(outcome) => self.outcome = Some(outcome),
                // The work broke off: say so, and do not start it again on the same model.
                Err(TryRecvError::Disconnected) => {
                    self.outcome = Some(Outcome {
                        of: running.of.clone(),
                        figures: None,
                    });
                }
                Err(TryRecvError::Empty) => {
                    if !running.of.ptr_eq(snapshot) {
                        running.stop.store(true, Ordering::Relaxed);
                    }
                    return;
                }
            }
            self.running = None;
        }
        if self.outcome.as_ref().is_some_and(|o| o.of.ptr_eq(snapshot)) {
            return;
        }
        let (send, done) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(Running {
            of: snapshot.clone(),
            done,
            stop: Arc::clone(&stop),
        });
        let (of, ctx) = (snapshot.clone(), ctx.clone());
        std::thread::spawn(move || {
            let go_on = || !stop.load(Ordering::Relaxed);
            let settings = Settings::of(&of);
            // Without panels there is nothing to throw a shade on.
            let fields = if solar::panels(&of).is_empty() {
                Some(Vec::new())
            } else {
                archbuilder_io::solar::fields(&of, 0.0, &go_on).ok()
            };
            let figures = fields.map(|fields| Figures {
                used: if fields.is_empty() {
                    0.0
                } else {
                    solar::used(&of, &settings)
                },
                fields,
                carbon: settings.power_carbon,
            });
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, figures });
            ctx.request_repaint();
        });
    }

    /// Lets go of the model; the form stays.
    fn rest(&mut self) {
        if let Some(running) = self.running.take() {
            running.stop.store(true, Ordering::Relaxed);
        }
        self.outcome = None;
        self.open = false;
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
            w.rest();
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let selected: Vec<ObjectId> = cx.view.as_ref().map_or_else(Vec::new, |v| {
            let is = |id: &ObjectId| {
                matches!(
                    spatial::type_of(&snapshot, *id).as_deref(),
                    Some(ROOF | FLOOR)
                )
            };
            v.selection().iter().copied().filter(is).collect()
        });
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-solar"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                w.follow(&snapshot, ui.ctx());
                let Window {
                    running,
                    outcome,
                    form,
                    losses,
                    ..
                } = w;
                match outcome.as_ref().map(|o| o.figures.as_ref()) {
                    None => {
                        kit::note(ui, &say.text(&RUNNING));
                    }
                    Some(None) => {
                        kit::note(ui, &say.text(&FAILED));
                    }
                    Some(Some(f)) if f.fields.is_empty() => {
                        kit::note(ui, &say.text(&NONE));
                    }
                    Some(Some(f)) => {
                        figures(ui, f, losses, &say, &mut started);
                        if running.is_some() {
                            kit::note(ui, &say.text(&RUNNING));
                        }
                    }
                }
                ui.separator();
                lay(ui, form, &selected, &say, &mut started);
                kit::note(ui, &say.text(&LIMITS));
            });
        if !stays {
            w.rest();
        }
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

/// What the panels make: the sums, the months and the fields.
fn figures(
    ui: &mut Ui,
    figures: &Figures,
    losses: &mut f64,
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    let left = 1.0 - *losses / 100.0;
    let made = figures.fields.iter().map(Field::yearly).sum::<f64>() * left;
    let power: f64 = figures.fields.iter().map(|f| f.power).sum();
    let numbers = [
        ("made", say.number(made, 0)),
        ("power", say.number(power, 1)),
        ("used", say.number(figures.used, 0)),
        (
            "share",
            say.number(100.0 * made / figures.used.max(1.0e-6), 0),
        ),
        ("carbon", say.number(made * figures.carbon / 1000.0, 1)),
    ];
    kit::line(ui, say.with(&MADE, &numbers));
    if figures.used > 0.0 {
        kit::muted(ui, say.with(&USED, &numbers));
    }
    kit::muted(ui, say.with(&CARBON, &numbers));
    months(ui, figures, left, say);
    for f in &figures.fields {
        let numbers = [
            ("count", f.panels.len().to_string()),
            ("azimuth", say.number(f.azimuth.to_degrees(), 0)),
            ("tilt", say.number(f.tilt.to_degrees(), 0)),
            ("power", say.number(f.power, 1)),
            ("made", say.number(f.yearly() * left, 0)),
            ("shade", say.number(f.shade * 100.0, 0)),
        ];
        let (label, note) = (
            say.with(&FIELD_NAME, &numbers),
            say.with(&FIELD_LINE, &numbers),
        );
        let row = kit::Row {
            label: &label,
            icon: (f.shade > 0.15).then_some("warnings"),
            note: &note,
            ..kit::Row::default()
        };
        if kit::row(ui, &row, |_| {}).on_hover_text(&note).clicked() {
            let ids: Vec<String> = f.panels.iter().map(ToString::to_string).collect();
            started.push(Intent::new(OBJECT_SELECT).with("objects", ids));
        }
    }
    kit::field(ui, &say.text(&LOSSES), |ui, label| {
        ui.add(kit::number(losses).range(0.0..=60.0).max_decimals(0))
            .labelled_by(label);
    });
    if ui.button(say.text(&COPY)).clicked() {
        ui.ctx().copy_text(table(figures, left, say));
    }
}

/// The electricity of each month as bars.
fn months(ui: &mut Ui, figures: &Figures, left: f64, say: &Say<'_>) {
    let mut made = [0.0; 12];
    for f in &figures.fields {
        for (sum, m) in made.iter_mut().zip(f.made) {
            *sum += m * left;
        }
    }
    let height = arc_ui::theme::tokens(ui).metrics.row_height * 3.0;
    let size = Vec2::new(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let top = made.iter().fold(1.0_f64, |a, b| a.max(*b));
    let slot = rect.width() / 12.0;
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(rect.x_range(), rect.bottom(), line);
    let mut lines = Vec::with_capacity(12);
    let mut from = rect.left() + slot * 0.15;
    for (k, v) in made.iter().enumerate() {
        #[expect(clippy::cast_possible_truncation, reason = "a height on the screen")]
        let high = (v / top) as f32 * rect.height();
        let bar = egui::Rect::from_min_max(
            egui::pos2(from, rect.bottom() - high),
            egui::pos2(from + slot * 0.7, rect.bottom()),
        );
        ui.painter()
            .rect_filled(bar, 1.0, Color32::from_rgb(232, 172, 56));
        from += slot;
        let numbers = [("month", (k + 1).to_string()), ("value", say.number(*v, 0))];
        lines.push(say.with(&MONTH, &numbers));
    }
    response.on_hover_text(lines.join("\n"));
}

/// The form that lays panels.
fn lay(
    ui: &mut Ui,
    form: &mut Form,
    selected: &[ObjectId],
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    kit::section(ui, "solar-lay", &say.text(&LAY), |ui| {
        for (k, (label, _)) in WAYS.iter().enumerate() {
            if ui.radio(form.way == k, say.text(label)).clicked() {
                form.way = k;
            }
        }
        ui.checkbox(&mut form.large, say.text(&LARGE));
        for (label, value, high, decimals) in [
            (&MARGIN, &mut form.margin, 5.0, 2),
            (&TILT, &mut form.tilt, 60.0, 0),
            (&LEAST, &mut form.least, 100.0, 0),
            (&MOST, &mut form.most, 10_000.0, 1),
        ] {
            kit::field(ui, &say.text(label), |ui, label| {
                ui.add(kit::number(value).range(0.0..=high).max_decimals(decimals))
                    .labelled_by(label);
            });
        }
        let on = |intent: Intent| {
            if selected.is_empty() {
                intent
            } else {
                let ids: Vec<String> = selected.iter().map(ToString::to_string).collect();
                intent.with("hosts", ids)
            }
        };
        let label = if selected.is_empty() {
            say.text(&ON_ALL)
        } else {
            say.with(&ON_SELECTED, &[("count", selected.len().to_string())])
        };
        if kit::primary(ui, &label, true).clicked() {
            let mut intent = on(Intent::new(SOLAR_PLACE))
                .with("orientation", WAYS.get(form.way).map_or("best", |w| w.1))
                .with("large", form.large)
                .with("margin", form.margin)
                .with("tilt", form.tilt.to_radians())
                .with("least", form.least);
            if form.most > 0.0 {
                intent = intent.with("most", form.most);
            }
            started.push(intent);
        }
        if ui.button(say.text(&REMOVE)).clicked() {
            started.push(on(Intent::new(SOLAR_PLACE)).with("remove", true));
        }
    });
}

/// The figures as cells to paste into a table.
fn table(figures: &Figures, left: f64, say: &Say<'_>) -> String {
    let mut out = String::new();
    for f in &figures.fields {
        let numbers = [
            f.azimuth.to_degrees(),
            f.tilt.to_degrees(),
            f.power,
            f.shade * 100.0,
            f.yearly() * left,
        ]
        .into_iter()
        .chain(f.made.iter().map(|m| m * left))
        .map(|v| say.number(v, 1));
        let cells: Vec<String> = numbers.collect();
        out.push_str(&format!("{}\t{}\n", f.panels.len(), cells.join("\t")));
    }
    out
}
