//! The window of comfort and climate: the rooms that get too warm without cooling, what people say
//! of the rooms when they are heated and cooled, the wind of the place as a rose, and the hours of
//! sun on the facades, drawn on the outside walls. Worked out beside the window, again after every
//! change of the model, and never stored.

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_base::math::{Point3, Vector3};
use arc_doc::Snapshot;
use arc_ui::egui::{self, Color32, Sense, Ui, Vec2};
use arc_ui::{Intent, OverlayColor, ProductOverlay};
use archbuilder_commands::performance::ANALYSIS_SETTINGS;
use archbuilder_io::weather::WEATHER_IMPORT;
use archbuilder_model::climate::{Air, CLASSES, Rose, SECTORS, SPEEDS};
use archbuilder_model::coordinates::Coordinates;
use archbuilder_model::hourly::comfort::Comfort;
use archbuilder_model::performance::Settings;
use archbuilder_model::sunshine::{self, Spot, Sunny};
use archbuilder_model::units;
use archbuilder_model::weather::{Weather, date_of};

use crate::performance_window::{Message, Say, blend, list, plain, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-comfort-title",
};
const SUMMER: Message = Message {
    message_id: "ab-comfort-summer",
};
const FEEL: Message = Message {
    message_id: "ab-comfort-feel",
};
const WIND: Message = Message {
    message_id: "ab-comfort-wind",
};
const SUN: Message = Message {
    message_id: "ab-comfort-sun",
};
const RUNNING: Message = Message {
    message_id: "ab-comfort-running",
};
const EMPTY: Message = Message {
    message_id: "ab-comfort-empty",
};
const FAILED: Message = Message {
    message_id: "ab-comfort-failed",
};
const NO_WEATHER: Message = Message {
    message_id: "ab-comfort-no-weather",
};
const NO_WIND: Message = Message {
    message_id: "ab-comfort-no-wind",
};
const READ: Message = Message {
    message_id: "ab-comfort-read",
};
const COPY: Message = Message {
    message_id: "ab-comfort-copy",
};
const KEEP: Message = Message {
    message_id: "ab-comfort-keep",
};
const VALUES: Message = Message {
    message_id: "ab-comfort-values",
};
const TOO_WARM: Message = Message {
    message_id: "ab-comfort-too-warm",
};
const COOL_ENOUGH: Message = Message {
    message_id: "ab-comfort-cool-enough",
};
const SUMMER_LINE: Message = Message {
    message_id: "ab-comfort-summer-line",
};
const SUMMER_HINT: Message = Message {
    message_id: "ab-comfort-summer-hint",
};
const PLEASED: Message = Message {
    message_id: "ab-comfort-pleased",
};
const FEEL_LINE: Message = Message {
    message_id: "ab-comfort-feel-line",
};
const FEEL_HINT: Message = Message {
    message_id: "ab-comfort-feel-hint",
};
const MOST: Message = Message {
    message_id: "ab-comfort-most",
};
const CALM: Message = Message {
    message_id: "ab-comfort-calm",
};
const DAMP: Message = Message {
    message_id: "ab-comfort-damp",
};
const SPEED: Message = Message {
    message_id: "ab-comfort-speed",
};
const OUTWARD: Message = Message {
    message_id: "ab-comfort-outward",
};
const SIDE_LINE: Message = Message {
    message_id: "ab-comfort-side-line",
};
const DARK: Message = Message {
    message_id: "ab-comfort-dark",
};
const LIGHT: Message = Message {
    message_id: "ab-comfort-light",
};
const HOURS: Message = Message {
    message_id: "ab-comfort-hours",
};
const NO_WINDOW: Message = Message {
    message_id: "ab-comfort-no-window",
};
const LEGEND: Message = Message {
    message_id: "ab-comfort-legend",
};
const LIMITS_SUMMER: Message = Message {
    message_id: "ab-comfort-limits-summer",
};
const LIMITS_FEEL: Message = Message {
    message_id: "ab-comfort-limits-feel",
};
const LIMITS_WIND: Message = Message {
    message_id: "ab-comfort-limits-wind",
};
const LIMITS_SUN: Message = Message {
    message_id: "ab-comfort-limits-sun",
};
/// The seasons, the first the whole year.
const SEASONS: [Message; 5] = [
    Message {
        message_id: "ab-comfort-year",
    },
    Message {
        message_id: "ab-comfort-season-winter",
    },
    Message {
        message_id: "ab-comfort-season-spring",
    },
    Message {
        message_id: "ab-comfort-season-summer",
    },
    Message {
        message_id: "ab-comfort-season-autumn",
    },
];
/// The sixteen directions from north, clockwise, in one text.
const POINTS: Message = Message {
    message_id: "ab-comfort-points",
};
/// The four sides of a building from north, clockwise.
const SIDES: [Message; 4] = [
    Message {
        message_id: "ab-comfort-north",
    },
    Message {
        message_id: "ab-comfort-east",
    },
    Message {
        message_id: "ab-comfort-south",
    },
    Message {
        message_id: "ab-comfort-west",
    },
];
/// The days of the sun: the start of spring, the longest and the shortest day.
const DAYS: [(u32, Message); 3] = [
    (
        3,
        Message {
            message_id: "ab-comfort-march",
        },
    ),
    (
        6,
        Message {
            message_id: "ab-comfort-june",
        },
    ),
    (
        12,
        Message {
            message_id: "ab-comfort-december",
        },
    ),
];

/// A value of the project the comfort goes by: its parameter, its name, its range and unit.
struct Field {
    key: &'static str,
    name: Message,
    range: (f64, f64),
    unit: &'static str,
    of: fn(&mut Settings) -> &mut f64,
}

const FIELDS: [Field; 4] = [
    Field {
        key: "open_air",
        name: Message {
            message_id: "ab-comfort-open-air",
        },
        range: (0.0, 50.0),
        unit: " 1/h",
        of: |s| &mut s.open_air,
    },
    Field {
        key: "activity",
        name: Message {
            message_id: "ab-comfort-activity",
        },
        range: (0.8, 4.0),
        unit: " met",
        of: |s| &mut s.activity,
    },
    Field {
        key: "winter_clothes",
        name: Message {
            message_id: "ab-comfort-winter-clothes",
        },
        range: (0.0, 2.0),
        unit: " clo",
        of: |s| &mut s.winter_clothes,
    },
    Field {
        key: "summer_clothes",
        name: Message {
            message_id: "ab-comfort-summer-clothes",
        },
        range: (0.0, 2.0),
        unit: " clo",
        of: |s| &mut s.summer_clothes,
    },
];

/// The hours of sun where the colors of the facades change, with their colors.
const COLORS: [(f64, [u8; 3]); 5] = [
    (0.0, [52, 60, 120]),
    (1.5, [52, 120, 170]),
    (4.0, [70, 165, 110]),
    (7.0, [240, 205, 70]),
    (10.0, [235, 120, 50]),
];
/// The colors of the classes of wind, from slow to fast.
const WINDS: [Color32; CLASSES] = [
    Color32::from_rgb(110, 170, 220),
    Color32::from_rgb(80, 185, 160),
    Color32::from_rgb(150, 195, 80),
    Color32::from_rgb(240, 200, 70),
    Color32::from_rgb(235, 135, 55),
    Color32::from_rgb(205, 65, 60),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Summer,
    Feel,
    Wind,
    Sun,
}

/// What is worked out for a tab; the sun for the day of a month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Feel,
    Wind,
    Sun(u32),
}

enum Figures {
    Feel(Vec<Comfort>),
    Wind(Box<Air>),
    Sun(Vec<Sunny>),
    /// The project has no weather, or its weather no wind.
    Missing,
    Failed,
}

struct Outcome {
    of: Snapshot,
    work: Work,
    figures: Figures,
}

struct Running {
    of: Snapshot,
    work: Work,
    /// Set when the figures are no longer wanted.
    stop: Arc<AtomicBool>,
    done: Receiver<Outcome>,
}

/// The storey, and whether it is a plan, of the colors drawn on the walls.
type Place = (Option<ObjectId>, bool);

/// The color on a piece of a facade, and the direction to its outside.
type Colored = ([f64; 2], ProductOverlay);

struct Window {
    open: bool,
    tab: Tab,
    /// The month of the sun.
    month: u32,
    /// The season of the rose; 0 for the year.
    season: usize,
    running: Option<Running>,
    outcome: Option<Outcome>,
    drawn: Option<(Place, Vec<Colored>)>,
    /// The way the view looks, on the plan.
    forward: [f64; 2],
    /// The settings of the project, and those in the fields.
    kept: Option<Settings>,
    edited: Settings,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        tab: Tab::Summer,
        month: 3,
        season: 0,
        running: None,
        outcome: None,
        drawn: None,
        forward: [0.0; 2],
        kept: None,
        edited: Settings::default(),
    });
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        if w.open {
            w.close();
        } else {
            w.open = true;
        }
    });
}

fn figures(of: &Snapshot, work: Work, stop: &AtomicBool) -> Figures {
    let go_on = || !stop.load(Ordering::Relaxed);
    match work {
        Work::Feel if Weather::of(of).is_none() => Figures::Missing,
        Work::Feel => match archbuilder_io::comfort::rooms(of, &Settings::of(of), &go_on) {
            Ok(Some(found)) => Figures::Feel(found),
            _ => Figures::Failed,
        },
        Work::Wind => Air::of(of).map_or(Figures::Missing, |a| Figures::Wind(Box::new(a))),
        Work::Sun(month) => match archbuilder_io::comfort::facade_sun(of, (month, 21), &go_on) {
            Ok(Some(found)) => Figures::Sun(found),
            _ => Figures::Failed,
        },
    }
}

impl Window {
    fn work(&self) -> Work {
        match self.tab {
            Tab::Summer | Tab::Feel => Work::Feel,
            Tab::Wind => Work::Wind,
            Tab::Sun => Work::Sun(self.month),
        }
    }

    /// Takes finished figures, and starts new ones when the last are of another model or kind.
    fn follow(&mut self, snapshot: &Snapshot, ctx: &egui::Context) {
        let work = self.work();
        if let Some(running) = &self.running {
            if !running.of.ptr_eq(snapshot) || running.work != work {
                running.stop.store(true, Ordering::Relaxed);
            }
            let outcome = match running.done.try_recv() {
                Ok(outcome) => outcome,
                // The work broke off: say so, and do not start it again on the same model.
                Err(TryRecvError::Disconnected) => Outcome {
                    of: running.of.clone(),
                    work: running.work,
                    figures: Figures::Failed,
                },
                Err(TryRecvError::Empty) => return,
            };
            self.outcome = Some(outcome);
            self.running = None;
            self.drawn = None;
        }
        if self.current(snapshot).is_some() {
            return;
        }
        let (send, done) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(Running {
            of: snapshot.clone(),
            work,
            stop: Arc::clone(&stop),
            done,
        });
        let (of, ctx) = (snapshot.clone(), ctx.clone());
        std::thread::spawn(move || {
            let figures = figures(&of, work, &stop);
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, work, figures });
            ctx.request_repaint();
        });
    }

    /// The figures of `snapshot` for the open tab.
    fn current(&self, snapshot: &Snapshot) -> Option<&Figures> {
        self.outcome
            .as_ref()
            .filter(|o| o.of.ptr_eq(snapshot) && o.work == self.work())
            .map(|o| &o.figures)
    }

    fn close(&mut self) {
        if let Some(running) = self.running.take() {
            running.stop.store(true, Ordering::Relaxed);
        }
        self.open = false;
        self.outcome = None;
        self.drawn = None;
        self.kept = None;
    }
}

/// The piece of the facade of `spot` in its color: upright, or in a plan a strip beside the wall.
fn strip(spot: &Spot, plan: bool) -> ProductOverlay {
    let along = [-spot.normal[1], spot.normal[0]].map(|v| v * spot.width / 2.0);
    let [x, y, z] = spot.at;
    let corner = |side: f64, out: f64, up: f64| {
        Point3::new(
            x + along[0] * side + spot.normal[0] * out,
            y + along[1] * side + spot.normal[1] * out,
            z + up,
        )
    };
    let ring = if plan {
        [(-1.0, 0.0), (1.0, 0.0), (1.0, 0.3), (-1.0, 0.3)].map(|(s, o)| corner(s, o, 0.0))
    } else {
        let half = spot.area / spot.width.max(1.0e-6) / 2.0;
        [(-1.0, -half), (1.0, -half), (1.0, half), (-1.0, half)].map(|(s, u)| corner(s, 0.02, u))
    };
    let [r, g, b] = blend(&COLORS, spot.hours);
    ProductOverlay::Fill {
        rings: vec![ring.to_vec()],
    }
    .colored(OverlayColor::Rgba([r, g, b, if plan { 255 } else { 200 }]))
}

/// Remembers the direction a view looks along: the sides turned away from it are not colored.
pub fn seen_along(forward: Vector3) {
    WINDOW.with_borrow_mut(|w| w.forward = [forward.x, forward.y]);
}

/// The hours of sun while the window shows them: over the outside walls of the plan of `storey`,
/// or in 3D on every facade that faces the viewer.
pub fn overlays(snapshot: &Snapshot, storey: Option<ObjectId>, plan: bool) -> Vec<ProductOverlay> {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return Vec::new();
        }
        let place = (storey.filter(|_| plan), plan);
        let Some(Figures::Sun(rooms)) = w.current(snapshot) else {
            return Vec::new();
        };
        if w.drawn.as_ref().is_none_or(|(of, _)| *of != place) {
            let out = rooms
                .iter()
                .filter(|r| place.0.is_none() || r.storey == place.0)
                .flat_map(|r| &r.spots)
                .filter(|s| !plan || s.foot)
                .map(|s| (s.normal, strip(s, plan)))
                .collect();
            w.drawn = Some((place, out));
        }
        let faces = |n: &[f64; 2]| plan || n[0] * w.forward[0] + n[1] * w.forward[1] < 0.0;
        w.drawn
            .iter()
            .flat_map(|(_, strips)| strips)
            .filter(|(normal, _)| faces(normal))
            .map(|(_, strip)| strip.clone())
            .collect()
    })
}

/// Draws the window while it is open and the tab shows a model.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let snapshot = cx
            .tab
            .and_then(|tab| Some(cx.app.tab(tab).ok()?.document().snapshot()));
        let Some(snapshot) = snapshot else {
            w.close();
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-comfort"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (tab, name) in [
                            (Tab::Summer, SUMMER),
                            (Tab::Feel, FEEL),
                            (Tab::Wind, WIND),
                            (Tab::Sun, SUN),
                        ] {
                            ui.selectable_value(&mut w.tab, tab, say.text(&name));
                        }
                    });
                    match w.tab {
                        Tab::Sun => {
                            ui.horizontal(|ui| {
                                for (month, name) in &DAYS {
                                    ui.selectable_value(&mut w.month, *month, say.text(name));
                                }
                            });
                        }
                        Tab::Wind => {
                            ui.horizontal(|ui| {
                                for (k, name) in SEASONS.iter().enumerate() {
                                    ui.selectable_value(&mut w.season, k, say.text(name));
                                }
                            });
                        }
                        _ => {}
                    }
                    w.follow(&snapshot, ui.ctx());
                    body(ui, w, &snapshot, &say, &mut started);
                    if matches!(w.tab, Tab::Summer | Tab::Feel) {
                        kit::fold(ui, "comfort-values", &say.text(&VALUES), false, |ui| {
                            edit(ui, w, Settings::of(&snapshot), &say, &mut started);
                        });
                    }
                    kit::note(
                        ui,
                        &say.text(match w.tab {
                            Tab::Summer => &LIMITS_SUMMER,
                            Tab::Feel => &LIMITS_FEEL,
                            Tab::Wind => &LIMITS_WIND,
                            Tab::Sun => &LIMITS_SUN,
                        }),
                    );
                })
            });
        if !stays {
            w.close();
        }
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn body(ui: &mut Ui, w: &Window, snapshot: &Snapshot, say: &Say<'_>, started: &mut Vec<Intent>) {
    let rows = match w.current(snapshot) {
        None => {
            kit::note(ui, &say.text(&RUNNING));
            return;
        }
        Some(Figures::Failed) => {
            kit::note(ui, &say.text(&FAILED));
            return;
        }
        Some(Figures::Missing) => {
            let known = Weather::of(snapshot).is_some();
            kit::note(ui, &say.text(if known { &NO_WIND } else { &NO_WEATHER }));
            if ui.button(say.text(&READ)).clicked() {
                started.push(Intent::new(WEATHER_IMPORT));
            }
            return;
        }
        Some(Figures::Feel(rooms)) if rooms.is_empty() => {
            kit::note(ui, &say.text(&EMPTY));
            return;
        }
        Some(Figures::Sun(rooms)) if rooms.is_empty() => {
            kit::note(ui, &say.text(&EMPTY));
            return;
        }
        Some(Figures::Feel(rooms)) if w.tab == Tab::Summer => summer(ui, rooms, say),
        Some(Figures::Feel(rooms)) => feel(ui, rooms, say),
        Some(Figures::Wind(air)) => wind(ui, air, w.season, say),
        Some(Figures::Sun(rooms)) => {
            let north = Coordinates::of(snapshot).true_north;
            sun(ui, rooms, north, say)
        }
    };
    if ui.button(say.text(&COPY)).clicked() {
        let lines: Vec<String> = rows.iter().map(|r| r.join("\t")).collect();
        ui.ctx().copy_text(lines.join("\n"));
    }
}

/// Counts for a sentence.
fn count(value: usize) -> String {
    value.to_string()
}

fn summer(ui: &mut Ui, rooms: &[Comfort], say: &Say<'_>) -> Vec<Vec<String>> {
    let mut order: Vec<&Comfort> = rooms.iter().collect();
    order.sort_by(|a, b| b.excess.total_cmp(&a.excess));
    let bad = rooms.iter().filter(|r| r.overheats()).count();
    let numbers = [("count", count(bad)), ("all", count(rooms.len()))];
    kit::line(
        ui,
        say.with(if bad > 0 { &TOO_WARM } else { &COOL_ENOUGH }, &numbers),
    );
    kit::muted(ui, say.text(&SUMMER_HINT));
    let rows: Vec<_> = order
        .iter()
        .map(|r| {
            let (day, month) = date_of(r.warmest.hour);
            let numbers = [
                ("share", say.number(r.over * 100.0, 0)),
                ("warmest", say.number(r.warmest.power, 1)),
                ("day", day.to_string()),
                ("month", month.to_string()),
                ("nights", r.nights.to_string()),
            ];
            (r.name.clone(), say.with(&SUMMER_LINE, &numbers))
        })
        .collect();
    list(ui, "comfort-summer", &rows);
    order
        .iter()
        .map(|r| {
            vec![
                r.name.clone(),
                plain(r.over * 100.0, 1, say),
                plain(r.excess, 0, say),
                plain(r.warmest.power, 1, say),
                r.nights.to_string(),
            ]
        })
        .collect()
}

fn feel(ui: &mut Ui, rooms: &[Comfort], say: &Say<'_>) -> Vec<Vec<String>> {
    let mut order: Vec<&Comfort> = rooms.iter().collect();
    order.sort_by(|a, b| a.within.total_cmp(&b.within));
    let area: f64 = rooms.iter().map(|r| r.area).sum();
    let mean = rooms.iter().map(|r| r.within * r.area).sum::<f64>() / area.max(1.0e-9);
    kit::line(
        ui,
        say.with(&PLEASED, &[("share", say.number(mean * 100.0, 0))]),
    );
    kit::muted(ui, say.text(&FEEL_HINT));
    let rows: Vec<_> = order
        .iter()
        .map(|r| {
            let numbers = [
                ("share", say.number(r.within * 100.0, 0)),
                ("vote", say.number(r.vote, 1)),
                ("displeased", say.number(r.displeased, 0)),
            ];
            (r.name.clone(), say.with(&FEEL_LINE, &numbers))
        })
        .collect();
    list(ui, "comfort-feel", &rows);
    order
        .iter()
        .map(|r| {
            vec![
                r.name.clone(),
                plain(r.within * 100.0, 1, say),
                plain(r.vote, 2, say),
                plain(r.displeased, 0, say),
            ]
        })
        .collect()
}

/// The point at `reach` from `middle` toward `turn` from north, clockwise.
fn toward(middle: egui::Pos2, turn: f32, reach: f32) -> egui::Pos2 {
    middle + Vec2::new(turn.sin(), -turn.cos()) * reach
}

/// The rose: a wedge for each direction, its classes one outside the other.
fn rose(ui: &mut Ui, rose: &Rose, points: &[&str]) {
    let m = arc_ui::theme::tokens(ui).metrics;
    let side = ui.available_width().min(m.row_height * 11.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), side), Sense::hover());
    let (middle, most) = (rect.center(), side / 2.0 - m.row_height);
    let top = (0..SECTORS).map(|s| rose.from(s)).max().unwrap_or(0).max(1);
    #[expect(clippy::cast_precision_loss, reason = "a length on the screen")]
    let reach = |hours: u32| hours as f32 / top as f32 * most;
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    let ink = ui.visuals().text_color();
    for ring in [0.25, 0.5, 0.75, 1.0] {
        ui.painter().circle_stroke(middle, most * ring, line);
    }
    let mut turn = 0.0_f32;
    let wide = TAU / 16.0 * 0.4;
    for (k, hours) in rose.hours.iter().enumerate() {
        let mut inner = 0;
        for (class, more) in hours.iter().enumerate().filter(|(_, h)| **h > 0) {
            let (from, to) = (reach(inner), reach(inner + more));
            let corners = [
                toward(middle, turn - wide, from),
                toward(middle, turn - wide, to),
                toward(middle, turn + wide, to),
                toward(middle, turn + wide, from),
            ];
            let color = WINDS.get(class).copied().unwrap_or(ink);
            ui.painter().add(egui::Shape::convex_polygon(
                corners.to_vec(),
                color,
                egui::Stroke::NONE,
            ));
            inner += more;
        }
        if k % 2 == 0
            && let Some(name) = points.get(k)
        {
            ui.painter().text(
                toward(middle, turn, most + m.row_height * 0.5),
                egui::Align2::CENTER_CENTER,
                name,
                egui::TextStyle::Small.resolve(ui.style()),
                ink,
            );
        }
        turn += TAU / 16.0;
    }
}

fn wind(ui: &mut Ui, air: &Air, season: usize, say: &Say<'_>) -> Vec<Vec<String>> {
    let found = air.rose(season.checked_sub(1));
    let names = say.text(&POINTS);
    let points: Vec<&str> = names.split_whitespace().collect();
    let total = f64::from(found.total().max(1));
    let share = |hours: u32| say.number(f64::from(hours) / total * 100.0, 0);
    if let Some(most) = found.most() {
        let words = [
            ("side", points.get(most).copied().unwrap_or_default().into()),
            ("share", share(found.from(most))),
        ];
        kit::line(ui, say.with(&MOST, &words));
    }
    rose(ui, &found, &points);
    ui.horizontal_wrapped(|ui| {
        let m = arc_ui::theme::tokens(ui).metrics;
        for (k, color) in WINDS.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(m.icon * 0.75), Sense::hover());
            ui.painter().rect_filled(rect, m.radius_small, *color);
            ui.label(match SPEEDS.get(k) {
                Some(speed) => format!("< {}", say.number(*speed, 0)),
                None => format!("≥ {}", say.number(SPEEDS[SPEEDS.len() - 1], 0)),
            });
        }
        ui.label(say.text(&SPEED));
    });
    kit::muted(ui, say.with(&CALM, &[("share", share(found.calm))]));
    let months = season.checked_sub(1).map_or(0..12, |s| s * 3..s * 3 + 3);
    let size = f64::from(u32::try_from(months.len()).unwrap_or(1));
    let damp: f64 = months
        // December starts the winter.
        .filter_map(|k| air.damp.get((k + 11) % 12))
        .sum::<f64>()
        / size;
    kit::muted(ui, say.with(&DAMP, &[("share", say.number(damp, 0))]));
    (0..SECTORS)
        .map(|k| {
            let mut row = vec![points.get(k).copied().unwrap_or_default().to_owned()];
            row.extend(found.hours[k].iter().map(ToString::to_string));
            row
        })
        .collect()
}

fn sun(ui: &mut Ui, rooms: &[Sunny], north: f64, say: &Say<'_>) -> Vec<Vec<String>> {
    let poor = rooms
        .iter()
        .filter(|r| r.hours.is_some_and(|h| h < sunshine::LEAST))
        .count();
    let numbers = [("count", count(poor)), ("all", count(rooms.len()))];
    kit::line(
        ui,
        say.with(if poor > 0 { &DARK } else { &LIGHT }, &numbers),
    );
    kit::muted(ui, say.text(&LEGEND));
    ui.horizontal(|ui| {
        let m = arc_ui::theme::tokens(ui).metrics;
        for (hours, [r, g, b]) in COLORS {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(m.icon * 0.75), Sense::hover());
            ui.painter()
                .rect_filled(rect, m.radius_small, Color32::from_rgb(r, g, b));
            ui.label(say.number(hours, usize::from(hours.fract() > 0.0)));
        }
    });
    let hours = |h: f64| say.with(&HOURS, &[("hours", say.number(h, 1))]);
    kit::muted(ui, say.text(&OUTWARD));
    for (name, (mean, area)) in SIDES.iter().zip(sunshine::by_side(rooms, north)) {
        if area > 0.0 {
            let numbers = [
                ("side", say.text(name)),
                ("hours", say.number(mean, 1)),
                ("area", say.number(area, 0)),
            ];
            kit::line(ui, say.with(&SIDE_LINE, &numbers));
        }
    }
    let rows: Vec<_> = rooms
        .iter()
        .map(|r| {
            let text = r.hours.map_or_else(|| say.text(&NO_WINDOW), hours);
            (r.name.clone(), text)
        })
        .collect();
    list(ui, "comfort-sun", &rows);
    rooms
        .iter()
        .map(|r| {
            let text = r.hours.map(|h| plain(h, 2, say)).unwrap_or_default();
            vec![r.name.clone(), text]
        })
        .collect()
}

fn edit(ui: &mut Ui, w: &mut Window, kept: Settings, say: &Say<'_>, started: &mut Vec<Intent>) {
    // The settings changed elsewhere, or were undone: the fields follow.
    if w.kept != Some(kept) {
        w.kept = Some(kept);
        w.edited = kept;
    }
    for f in &FIELDS {
        kit::field(ui, &say.text(&f.name), |ui, label| {
            ui.add(
                kit::number((f.of)(&mut w.edited))
                    .speed(0.05)
                    .range(f.range.0..=f.range.1)
                    .suffix(f.unit),
            )
            .labelled_by(label);
        });
    }
    if kit::primary(ui, &say.text(&KEEP), w.edited != kept).clicked() {
        let new = w.edited;
        let intent = FIELDS
            .iter()
            .fold(Intent::new(ANALYSIS_SETTINGS), |intent, f| {
                intent.with(f.key, *(f.of)(&mut new.clone()))
            });
        started.push(intent);
    }
}
