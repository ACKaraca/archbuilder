//! The window of the yearly figures: the energy by month and room, the carbon of the materials,
//! and the daylight of the rooms, drawn as a map on their floors. The figures are worked out beside
//! the window, again after every change of the model, and never stored.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_base::error::Value;
use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::egui::{self, Color32, Sense, Ui, Vec2};
use arc_ui::{Intent, OverlayColor, ProductOverlay};
use archbuilder_commands::performance::ANALYSIS_SETTINGS;
use archbuilder_io::weather::{WEATHER_IMPORT, WEATHER_REMOVE};
use archbuilder_model::hourly::Building;
use archbuilder_model::performance::{self, Daylight, Footprint, Settings, Year};
use archbuilder_model::weather::{Weather, date_of};
use archbuilder_model::{types, units};

use crate::properties::kit;

/// A message of the application.
pub(crate) struct Message {
    pub(crate) message_id: &'static str,
}

const TITLE: Message = Message {
    message_id: "ab-performance-title",
};
const ENERGY: Message = Message {
    message_id: "ab-performance-energy",
};
const CARBON: Message = Message {
    message_id: "ab-performance-carbon",
};
const DAYLIGHT: Message = Message {
    message_id: "ab-performance-daylight",
};
const RUNNING: Message = Message {
    message_id: "ab-performance-running",
};
const EMPTY: Message = Message {
    message_id: "ab-performance-empty",
};
const FAILED: Message = Message {
    message_id: "ab-performance-failed",
};
const TOTAL: Message = Message {
    message_id: "ab-performance-total",
};
const INTENSITY: Message = Message {
    message_id: "ab-performance-intensity",
};
const HEAT: Message = Message {
    message_id: "ab-performance-heat",
};
const COOLING: Message = Message {
    message_id: "ab-performance-cooling",
};
const LIGHTING: Message = Message {
    message_id: "ab-performance-lighting",
};
const EQUIPMENT: Message = Message {
    message_id: "ab-performance-equipment",
};
const OPERATION: Message = Message {
    message_id: "ab-performance-operation",
};
const ASSUMED: Message = Message {
    message_id: "ab-performance-assumed",
};
const ROOMS: Message = Message {
    message_id: "ab-performance-rooms",
};
const ROOM_LINE: Message = Message {
    message_id: "ab-performance-room-line",
};
const EMBODIED: Message = Message {
    message_id: "ab-performance-embodied",
};
const PER_AREA: Message = Message {
    message_id: "ab-performance-per-area",
};
const LIFE_TIME: Message = Message {
    message_id: "ab-performance-life",
};
const UNKNOWN: Message = Message {
    message_id: "ab-performance-unknown",
};
const WINDOWS: Message = Message {
    message_id: "ab-performance-windows",
};
const DOORS: Message = Message {
    message_id: "ab-performance-doors",
};
const MATERIAL_LINE: Message = Message {
    message_id: "ab-performance-material-line",
};
const LIT_LINE: Message = Message {
    message_id: "ab-performance-lit-line",
};
const LEGEND: Message = Message {
    message_id: "ab-performance-legend",
};
const COPY: Message = Message {
    message_id: "ab-performance-copy",
};
const SETTINGS_TITLE: Message = Message {
    message_id: "ab-performance-settings",
};
const KEEP: Message = Message {
    message_id: "ab-performance-keep",
};
const LIMITS_HOURLY: Message = Message {
    message_id: "ab-performance-limits-hourly",
};
const WEATHER: Message = Message {
    message_id: "ab-performance-weather",
};
const WEATHER_READ: Message = Message {
    message_id: "ab-performance-weather-read",
};
const WEATHER_REMOVED: Message = Message {
    message_id: "ab-performance-weather-remove",
};
const PEAK_HEATING: Message = Message {
    message_id: "ab-performance-peak-heating",
};
const PEAK_COOLING: Message = Message {
    message_id: "ab-performance-peak-cooling",
};
const COPY_HOURS: Message = Message {
    message_id: "ab-performance-copy-hours",
};
const LIMITS_ENERGY: Message = Message {
    message_id: "ab-performance-limits-energy",
};
const LIMITS_CARBON: Message = Message {
    message_id: "ab-performance-limits-carbon",
};
const LIMITS_DAYLIGHT: Message = Message {
    message_id: "ab-performance-limits-daylight",
};
const HEATING_BARS: Message = Message {
    message_id: "ab-performance-heating-bars",
};
const COOLING_BARS: Message = Message {
    message_id: "ab-performance-cooling-bars",
};

/// A number of the settings: its parameter, its name, its range, its step and its unit.
struct Setting {
    key: &'static str,
    name: Message,
    range: (f64, f64),
    step: f64,
    unit: &'static str,
    of: fn(&mut Settings) -> &mut f64,
}

const SETTINGS: [Setting; 21] = [
    Setting {
        key: "latitude",
        name: Message {
            message_id: "ab-performance-latitude",
        },
        range: (-90.0, 90.0),
        step: 0.5,
        unit: "",
        of: |s| &mut s.latitude,
    },
    Setting {
        key: "january",
        name: Message {
            message_id: "ab-performance-january",
        },
        range: (-60.0, 60.0),
        step: 0.1,
        unit: " °C",
        of: |s| &mut s.january,
    },
    Setting {
        key: "july",
        name: Message {
            message_id: "ab-performance-july",
        },
        range: (-60.0, 60.0),
        step: 0.1,
        unit: " °C",
        of: |s| &mut s.july,
    },
    Setting {
        key: "winter_sun",
        name: Message {
            message_id: "ab-performance-winter-sun",
        },
        range: (0.05, 0.8),
        step: 0.01,
        unit: "",
        of: |s| &mut s.winter_sun,
    },
    Setting {
        key: "summer_sun",
        name: Message {
            message_id: "ab-performance-summer-sun",
        },
        range: (0.05, 0.8),
        step: 0.01,
        unit: "",
        of: |s| &mut s.summer_sun,
    },
    Setting {
        key: "window_u",
        name: Message {
            message_id: "ab-performance-window-u",
        },
        range: (0.0, 10.0),
        step: 0.01,
        unit: " W/m²K",
        of: |s| &mut s.window_u,
    },
    Setting {
        key: "door_u",
        name: Message {
            message_id: "ab-performance-door-u",
        },
        range: (0.0, 10.0),
        step: 0.01,
        unit: " W/m²K",
        of: |s| &mut s.door_u,
    },
    Setting {
        key: "roof_u",
        name: Message {
            message_id: "ab-performance-roof-u",
        },
        range: (0.0, 10.0),
        step: 0.01,
        unit: " W/m²K",
        of: |s| &mut s.roof_u,
    },
    Setting {
        key: "floor_u",
        name: Message {
            message_id: "ab-performance-floor-u",
        },
        range: (0.0, 10.0),
        step: 0.01,
        unit: " W/m²K",
        of: |s| &mut s.floor_u,
    },
    Setting {
        key: "in_use",
        name: Message {
            message_id: "ab-performance-in-use",
        },
        range: (0.0, 1.0),
        step: 0.01,
        unit: "",
        of: |s| &mut s.in_use,
    },
    Setting {
        key: "water",
        name: Message {
            message_id: "ab-performance-water",
        },
        range: (0.0, 10000.0),
        step: 5.0,
        unit: " kWh",
        of: |s| &mut s.water,
    },
    Setting {
        key: "heating_yield",
        name: Message {
            message_id: "ab-performance-heating-yield",
        },
        range: (0.1, 20.0),
        step: 0.01,
        unit: "",
        of: |s| &mut s.heating_yield,
    },
    Setting {
        key: "cooling_yield",
        name: Message {
            message_id: "ab-performance-cooling-yield",
        },
        range: (0.1, 20.0),
        step: 0.01,
        unit: "",
        of: |s| &mut s.cooling_yield,
    },
    Setting {
        key: "heat_carbon",
        name: Message {
            message_id: "ab-performance-heat-carbon",
        },
        range: (0.0, 5.0),
        step: 0.01,
        unit: " kg/kWh",
        of: |s| &mut s.heat_carbon,
    },
    Setting {
        key: "power_carbon",
        name: Message {
            message_id: "ab-performance-power-carbon",
        },
        range: (0.0, 5.0),
        step: 0.01,
        unit: " kg/kWh",
        of: |s| &mut s.power_carbon,
    },
    Setting {
        key: "glass",
        name: Message {
            message_id: "ab-performance-glass",
        },
        range: (0.0, 1.0),
        step: 0.01,
        unit: "",
        of: |s| &mut s.glass,
    },
    Setting {
        key: "desk",
        name: Message {
            message_id: "ab-performance-desk",
        },
        range: (0.0, 2.0),
        step: 0.01,
        unit: " m",
        of: |s| &mut s.desk,
    },
    Setting {
        key: "bridge_window",
        name: Message {
            message_id: "ab-performance-bridge-window",
        },
        range: (0.0, 2.0),
        step: 0.01,
        unit: " W/mK",
        of: |s| &mut s.bridge_window,
    },
    Setting {
        key: "bridge_edge",
        name: Message {
            message_id: "ab-performance-bridge-edge",
        },
        range: (0.0, 2.0),
        step: 0.01,
        unit: " W/mK",
        of: |s| &mut s.bridge_edge,
    },
    Setting {
        key: "night",
        name: Message {
            message_id: "ab-performance-night",
        },
        range: (0.0, 15.0),
        step: 0.1,
        unit: " K",
        of: |s| &mut s.night,
    },
    Setting {
        key: "blinds",
        name: Message {
            message_id: "ab-performance-blinds",
        },
        range: (0.0, 1.0),
        step: 0.01,
        unit: "",
        of: |s| &mut s.blinds,
    },
];

/// The years the energy counts against the carbon of the materials.
const LIFE: f64 = 60.0;
/// The daylight factors where the colors of the map change, in percent, with their colors.
const COLORS: [(f64, [u8; 3]); 5] = [
    (0.0, [52, 60, 120]),
    (1.0, [52, 120, 170]),
    (2.0, [70, 165, 110]),
    (4.0, [240, 205, 70]),
    (8.0, [255, 240, 190]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Energy,
    Carbon,
    Daylight,
}

impl Tab {
    const ALL: [(Self, Message); 3] = [
        (Self::Energy, ENERGY),
        (Self::Carbon, CARBON),
        (Self::Daylight, DAYLIGHT),
    ];
}

/// What was worked out.
enum Figures {
    Energy(Year, Vec<Year>),
    /// The place of the weather and the year hour by hour.
    Hourly(String, Box<Building>),
    Carbon(Year, Vec<Footprint>),
    Daylight(Vec<Daylight>),
    Failed,
}

struct Outcome {
    of: Snapshot,
    tab: Tab,
    figures: Figures,
}

struct Running {
    of: Snapshot,
    tab: Tab,
    /// Set when the figures are no longer wanted.
    stop: Arc<AtomicBool>,
    done: Receiver<Outcome>,
}

struct Window {
    open: bool,
    tab: Tab,
    running: Option<Running>,
    outcome: Option<Outcome>,
    /// The map of the storey it was drawn for.
    drawn: Option<(Option<ObjectId>, Vec<ProductOverlay>)>,
    /// The settings of the project, and those in the fields.
    kept: Option<Settings>,
    edited: Settings,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        tab: Tab::Energy,
        running: None,
        outcome: None,
        drawn: None,
        kept: None,
        edited: Settings::default(),
    });
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// `value` with `decimals`, its thousands apart.
fn written(value: f64, decimals: usize, separator: char) -> String {
    let text = format!("{:.decimals$}", value.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    if value < 0.0 && text.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        out.push('-');
    }
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push('\u{202f}');
        }
        out.push(c);
    }
    if !part.is_empty() {
        out.push(separator);
        out.push_str(part);
    }
    out
}

/// The color of `value` in `table`, mixed between the colors of its neighbors.
pub(crate) fn blend(table: &[(f64, [u8; 3])], value: f64) -> [u8; 3] {
    let mut out = table.first().map_or([0; 3], |c| c.1);
    for pair in table.windows(2) {
        let [(low, from), (high, to)] = pair else {
            continue;
        };
        if value >= *low {
            let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "between two bytes"
            )]
            let mix = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * t) as u8;
            out = [
                mix(from[0], to[0]),
                mix(from[1], to[1]),
                mix(from[2], to[2]),
            ];
        }
    }
    out
}

/// The points of a room with their values, their distance and the elevation of the floor.
pub(crate) type Points<'a> = (&'a [([f64; 2], f64)], f64, f64);

/// The map of a room: a square for every point in the color `shade` gives it, equal neighbors in
/// a row as one.
pub(crate) fn squares(
    (points, step, level): Points<'_>,
    shade: &dyn Fn(f64) -> [u8; 3],
    out: &mut Vec<ProductOverlay>,
) {
    let half = step / 2.0;
    let mut rest = points;
    while let Some((first, value)) = rest.first() {
        let run = rest
            .windows(2)
            .take_while(|w| {
                matches!(w, [a, b] if (a.0[1] - b.0[1]).abs() < 1.0e-6
                    && b.0[0] - a.0[0] < step * 1.5
                    && shade(b.1) == shade(*value))
            })
            .count();
        let last = rest.get(run).map_or(*first, |p| p.0);
        let (x0, x1) = (first[0] - half, last[0] + half);
        let (y0, y1) = (first[1] - half, first[1] + half);
        let [r, g, b] = shade(*value);
        out.push(
            ProductOverlay::Fill {
                rings: vec![
                    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
                        .iter()
                        .map(|p| Point3::new(p[0], p[1], level))
                        .collect(),
                ],
            }
            .colored(OverlayColor::Rgba([r, g, b, 190])),
        );
        rest = rest.get(run + 1..).unwrap_or_default();
    }
}

/// The map of the daylight in `room`.
fn map(room: &Daylight, out: &mut Vec<ProductOverlay>) {
    // A quarter of a percent is no difference to the eye.
    let shade = |v: f64| blend(&COLORS, (v * 4.0).round() / 4.0);
    squares((&room.points, room.step, room.level), &shade, out);
}

/// The map of the rooms of `storey`, of all without one, while the window shows it and the
/// figures are those of `snapshot`.
pub fn overlays(snapshot: &Snapshot, storey: Option<ObjectId>) -> Vec<ProductOverlay> {
    WINDOW.with_borrow_mut(|w| {
        let current = w
            .outcome
            .as_ref()
            .filter(|o| w.open && w.tab == o.tab && o.of.ptr_eq(snapshot));
        let Some(Figures::Daylight(rooms)) = current.map(|o| &o.figures) else {
            return Vec::new();
        };
        if let Some((of, map)) = &w.drawn
            && *of == storey
        {
            return map.clone();
        }
        let mut out = Vec::new();
        for room in rooms {
            if storey.is_none() || room.storey == storey {
                map(room, &mut out);
            }
        }
        w.drawn = Some((storey, out.clone()));
        out
    })
}

fn figures(of: &Snapshot, tab: Tab, stop: &AtomicBool) -> Figures {
    let settings = Settings::of(of);
    match tab {
        Tab::Energy => {
            if let Some(weather) = Weather::of(of) {
                let go_on = || !stop.load(Ordering::Relaxed);
                return match archbuilder_io::weather::building(of, &settings, &go_on) {
                    Ok(Some(found)) => Figures::Hourly(weather.place, Box::new(found)),
                    _ => Figures::Failed,
                };
            }
            let (all, rooms) = performance::energy(of, &settings);
            Figures::Energy(all, rooms)
        }
        Tab::Carbon => Figures::Carbon(
            performance::energy(of, &settings).0,
            performance::carbon(of),
        ),
        Tab::Daylight => {
            let go_on = || !stop.load(Ordering::Relaxed);
            archbuilder_io::daylight::daylight(of, &settings, &go_on)
                .map_or(Figures::Failed, Figures::Daylight)
        }
    }
}

impl Window {
    /// Takes finished figures, and starts new ones when the last are of another model or tab.
    fn follow(&mut self, snapshot: &Snapshot, ctx: &egui::Context) {
        if let Some(running) = &self.running {
            if !running.of.ptr_eq(snapshot) || running.tab != self.tab {
                running.stop.store(true, Ordering::Relaxed);
            }
            match running.done.try_recv() {
                Ok(outcome) => {
                    self.outcome = Some(outcome);
                    self.running = None;
                    self.drawn = None;
                }
                Err(TryRecvError::Disconnected) => {
                    // The work broke off: say so, and do not start it again on the same model.
                    self.outcome = Some(Outcome {
                        of: running.of.clone(),
                        tab: running.tab,
                        figures: Figures::Failed,
                    });
                    self.running = None;
                }
                Err(TryRecvError::Empty) => return,
            }
        }
        if self
            .outcome
            .as_ref()
            .is_some_and(|o| o.of.ptr_eq(snapshot) && o.tab == self.tab)
        {
            return;
        }
        let (send, done) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(Running {
            of: snapshot.clone(),
            tab: self.tab,
            stop: Arc::clone(&stop),
            done,
        });
        let (of, tab, ctx) = (snapshot.clone(), self.tab, ctx.clone());
        std::thread::spawn(move || {
            let figures = figures(&of, tab, &stop);
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, tab, figures });
            ctx.request_repaint();
        });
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

/// The message of an identifier with its arguments.
pub(crate) type Localize<'a> = dyn Fn(&str, &[(&str, Value)]) -> String + 'a;

/// Texts and numbers in the language of the window.
pub(crate) struct Say<'a> {
    pub(crate) message: &'a Localize<'a>,
    pub(crate) separator: char,
}

impl Say<'_> {
    pub(crate) fn text(&self, message: &Message) -> String {
        (self.message)(message.message_id, &[])
    }

    pub(crate) fn with(&self, message: &Message, numbers: &[(&str, String)]) -> String {
        let args: Vec<_> = numbers
            .iter()
            .map(|(k, v)| (*k, Value::Text(v.clone())))
            .collect();
        (self.message)(message.message_id, &args)
    }

    pub(crate) fn number(&self, value: f64, decimals: usize) -> String {
        written(value, decimals, self.separator)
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
            .id(egui::Id::unique("ab-performance"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    for (tab, name) in Tab::ALL {
                        ui.selectable_value(&mut w.tab, tab, say.text(&name));
                    }
                });
                w.follow(&snapshot, ui.ctx());
                let settings = Settings::of(&snapshot);
                body(ui, w, &settings, &say);
                let by_hours = matches!(
                    w.outcome.as_ref().map(|o| &o.figures),
                    Some(Figures::Hourly(..))
                );
                if w.tab == Tab::Energy {
                    weather(ui, by_hours, &say, &mut started);
                }
                kit::fold(
                    ui,
                    "performance-settings",
                    &say.text(&SETTINGS_TITLE),
                    false,
                    |ui| edit(ui, w, settings, &say, &mut started),
                );
                kit::note(
                    ui,
                    &say.text(match w.tab {
                        Tab::Energy if by_hours => &LIMITS_HOURLY,
                        Tab::Energy => &LIMITS_ENERGY,
                        Tab::Carbon => &LIMITS_CARBON,
                        Tab::Daylight => &LIMITS_DAYLIGHT,
                    }),
                );
            });
        if !stays {
            w.close();
        }
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn body(ui: &mut Ui, w: &Window, settings: &Settings, say: &Say<'_>) {
    if w.running.is_some() {
        kit::note(ui, &say.text(&RUNNING));
        return;
    }
    let rows = match w.outcome.as_ref().map(|o| &o.figures) {
        None => return,
        Some(Figures::Failed) => {
            kit::note(ui, &say.text(&FAILED));
            return;
        }
        Some(Figures::Energy(_, rooms)) if rooms.is_empty() => {
            kit::note(ui, &say.text(&EMPTY));
            return;
        }
        Some(Figures::Daylight(rooms)) if rooms.is_empty() => {
            kit::note(ui, &say.text(&EMPTY));
            return;
        }
        Some(Figures::Hourly(_, found)) if found.rooms.is_empty() => {
            kit::note(ui, &say.text(&EMPTY));
            return;
        }
        Some(Figures::Energy(all, rooms)) => energy(ui, all, rooms, settings, say),
        Some(Figures::Hourly(place, found)) => hourly(ui, place, found, settings, say),
        Some(Figures::Carbon(all, materials)) => carbon(ui, all, materials, settings, say),
        Some(Figures::Daylight(rooms)) => daylight(ui, rooms, say),
    };
    if ui.button(say.text(&COPY)).clicked() {
        let lines: Vec<String> = rows.iter().map(|r| r.join("\t")).collect();
        ui.ctx().copy_text(lines.join("\n"));
    }
}

/// The rows of a table in a box that scrolls: a name and what is said of it.
pub(crate) fn list(ui: &mut Ui, salt: &str, rows: &[(String, String)]) {
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .max_height(row * 5.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (name, text) in rows {
                kit::line_with(
                    ui,
                    |ui| {
                        ui.label(text);
                    },
                    |ui| {
                        ui.add(egui::Label::new(name).truncate());
                    },
                );
            }
        });
}

/// The bars of the twelve months, heating beside cooling.
fn bars(ui: &mut Ui, year: &Year, say: &Say<'_>) {
    let m = arc_ui::theme::tokens(ui).metrics;
    let size = Vec2::new(ui.available_width(), m.row_height * 3.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let top = year
        .heating
        .iter()
        .chain(&year.cooling)
        .fold(1.0_f64, |a, b| a.max(*b));
    let slot = rect.width() / 12.0;
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(rect.x_range(), rect.bottom(), line);
    for (kind, months, tint) in [
        (0.0, &year.heating, Color32::from_rgb(226, 104, 72)),
        (1.0, &year.cooling, Color32::from_rgb(76, 150, 220)),
    ] {
        let mut left = rect.left() + slot * (0.12 + 0.38 * kind);
        for v in months {
            #[expect(clippy::cast_possible_truncation, reason = "a height on the screen")]
            let high = (v / top) as f32 * rect.height();
            let bar = egui::Rect::from_min_max(
                egui::pos2(left, rect.bottom() - high),
                egui::pos2(left + slot * 0.38, rect.bottom()),
            );
            ui.painter().rect_filled(bar, 1.0, tint);
            left += slot;
        }
    }
    let both = |v: &[f64; 12]| [("value", say.number(v.iter().sum(), 0))];
    let heating = say.with(&HEATING_BARS, &both(&year.heating));
    let cooling = say.with(&COOLING_BARS, &both(&year.cooling));
    response.on_hover_text(format!("{heating}\n{cooling}"));
    kit::muted(ui, format!("{heating}  ·  {cooling}"));
}

fn energy(
    ui: &mut Ui,
    all: &Year,
    rooms: &[Year],
    settings: &Settings,
    say: &Say<'_>,
) -> Vec<Vec<String>> {
    let bought = all.bought(settings);
    kit::line(
        ui,
        say.with(&TOTAL, &[("value", say.number(bought.iter().sum(), 0))]),
    );
    kit::line(
        ui,
        say.with(
            &INTENSITY,
            &[("value", say.number(all.intensity(settings), 0))],
        ),
    );
    bars(ui, all, say);
    for (name, value) in [&HEAT, &COOLING, &LIGHTING, &EQUIPMENT].iter().zip(bought) {
        kit::muted(ui, say.with(name, &[("value", say.number(value, 0))]));
    }
    kit::line(
        ui,
        say.with(
            &OPERATION,
            &[("value", say.number(all.carbon(settings) / 1000.0, 1))],
        ),
    );
    if all.assumed {
        kit::note(ui, &say.text(&ASSUMED));
    }
    kit::muted(ui, say.text(&ROOMS));
    let yearly = |r: &Year| -> [f64; 2] { [r.heating.iter().sum(), r.cooling.iter().sum()] };
    let rows: Vec<_> = rooms
        .iter()
        .map(|r| {
            let [heating, cooling] = yearly(r);
            let numbers = [
                ("heating", say.number(heating, 0)),
                ("cooling", say.number(cooling, 0)),
            ];
            (r.name.clone(), say.with(&ROOM_LINE, &numbers))
        })
        .collect();
    list(ui, "performance-rooms", &rows);
    rooms
        .iter()
        .map(|r| {
            let [heating, cooling] = yearly(r);
            vec![
                r.name.clone(),
                plain(r.area, 2, say),
                plain(heating, 0, say),
                plain(cooling, 0, say),
            ]
        })
        .collect()
}

/// The figures of the weather of `place`: those of the year, the peaks, and the hours to copy.
fn hourly(
    ui: &mut Ui,
    place: &str,
    found: &Building,
    settings: &Settings,
    say: &Say<'_>,
) -> Vec<Vec<String>> {
    kit::muted(ui, say.with(&WEATHER, &[("place", place.to_owned())]));
    for (name, peak) in [
        (&PEAK_HEATING, found.all.heating),
        (&PEAK_COOLING, found.all.cooling),
    ] {
        let (day, month) = date_of(peak.hour);
        let words = [
            ("power", say.number(peak.power / 1000.0, 1)),
            ("day", day.to_string()),
            ("month", month.to_string()),
            ("hour", (peak.hour % 24).to_string()),
        ];
        kit::line(ui, say.with(name, &words));
    }
    let rooms: Vec<Year> = found.rooms.iter().map(|r| r.year.clone()).collect();
    let mut rows = energy(ui, &found.all.year, &rooms, settings, say);
    for (row, room) in rows.iter_mut().zip(&found.rooms) {
        row.extend([
            plain(room.heating.power, 0, say),
            plain(room.cooling.power, 0, say),
            plain(room.shade * 100.0, 0, say),
        ]);
    }
    if ui.button(say.text(&COPY_HOURS)).clicked() {
        ui.ctx()
            .copy_text(archbuilder_io::weather::hours_csv(found).replace(',', "\t"));
    }
    rows
}

/// The buttons that read the weather of the place and take it out again.
fn weather(ui: &mut Ui, kept: bool, say: &Say<'_>, started: &mut Vec<Intent>) {
    ui.horizontal(|ui| {
        if ui.button(say.text(&WEATHER_READ)).clicked() {
            started.push(Intent::new(WEATHER_IMPORT));
        }
        if kept && ui.button(say.text(&WEATHER_REMOVED)).clicked() {
            started.push(Intent::new(WEATHER_REMOVE));
        }
    });
}

/// Draws `content` so that a window longer than the screen scrolls.
pub(crate) fn tall(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    let height = (ui.ctx().content_rect().height() * 0.8).max(160.0);
    egui::ScrollArea::vertical()
        .max_height(height)
        .min_scrolled_height(height)
        .show(ui, content);
}

/// A number a spreadsheet reads: without spaces between the thousands.
pub(crate) fn plain(value: f64, decimals: usize, say: &Say<'_>) -> String {
    say.number(value, decimals).replace('\u{202f}', "")
}

fn carbon(
    ui: &mut Ui,
    all: &Year,
    materials: &[Footprint],
    settings: &Settings,
    say: &Say<'_>,
) -> Vec<Vec<String>> {
    let embodied: f64 = materials.iter().map(|m| m.carbon).sum();
    let tons = |v: f64| [("value", say.number(v / 1000.0, 1))];
    kit::line(ui, say.with(&EMBODIED, &tons(embodied)));
    if all.area > 0.0 {
        let value = say.number(embodied / all.area, 0);
        kit::line(ui, say.with(&PER_AREA, &[("value", value)]));
    }
    let life = embodied + all.carbon(settings) * LIFE;
    kit::line(ui, say.with(&LIFE_TIME, &tons(life)));
    let name = |m: &Footprint| match m.material.as_str() {
        types::WINDOW => say.text(&WINDOWS),
        types::DOOR => say.text(&DOORS),
        other => other.to_owned(),
    };
    let rows: Vec<_> = materials
        .iter()
        .map(|m| {
            let text = if m.unknown {
                say.text(&UNKNOWN)
            } else {
                say.with(&MATERIAL_LINE, &tons(m.carbon))
            };
            (name(m), text)
        })
        .collect();
    list(ui, "performance-materials", &rows);
    materials
        .iter()
        .map(|m| vec![name(m), plain(m.mass, 0, say), plain(m.carbon, 0, say)])
        .collect()
}

fn daylight(ui: &mut Ui, rooms: &[Daylight], say: &Say<'_>) -> Vec<Vec<String>> {
    kit::muted(ui, say.text(&LEGEND));
    ui.horizontal(|ui| {
        let m = arc_ui::theme::tokens(ui).metrics;
        for (factor, [r, g, b]) in COLORS {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(m.icon * 0.75), Sense::hover());
            ui.painter()
                .rect_filled(rect, m.radius_small, Color32::from_rgb(r, g, b));
            ui.label(say.number(factor, 0));
        }
    });
    let rows: Vec<_> = rooms
        .iter()
        .map(|d| {
            let numbers = [
                ("average", say.number(d.average, 1)),
                ("lit", say.number(d.lit * 100.0, 0)),
            ];
            (d.name.clone(), say.with(&LIT_LINE, &numbers))
        })
        .collect();
    list(ui, "performance-daylight", &rows);
    rooms
        .iter()
        .map(|d| {
            vec![
                d.name.clone(),
                plain(d.average, 2, say),
                plain(d.lit * 100.0, 0, say),
            ]
        })
        .collect()
}

fn edit(ui: &mut Ui, w: &mut Window, kept: Settings, say: &Say<'_>, started: &mut Vec<Intent>) {
    // The settings changed elsewhere, or were undone: the fields follow.
    if w.kept != Some(kept) {
        w.kept = Some(kept);
        w.edited = kept;
    }
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("performance-settings-list")
        .max_height(row * 5.0)
        .show(ui, |ui| {
            for s in &SETTINGS {
                kit::field(ui, &say.text(&s.name), |ui, label| {
                    ui.add(
                        kit::number((s.of)(&mut w.edited))
                            .speed(s.step)
                            .range(s.range.0..=s.range.1)
                            .suffix(s.unit),
                    )
                    .labelled_by(label);
                });
            }
        });
    if kit::primary(ui, &say.text(&KEEP), w.edited != kept).clicked() {
        let mut intent = Intent::new(ANALYSIS_SETTINGS);
        let (mut new, mut old) = (w.edited, kept);
        for s in &SETTINGS {
            let value = *(s.of)(&mut new);
            if (value - *(s.of)(&mut old)).abs() > 0.0 {
                intent = intent.with(s.key, value);
            }
        }
        started.push(intent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_of_equal_squares_is_one_fill_and_a_gap_parts_it() {
        let at = |x: f64, y: f64, v: f64| ([x, y], v);
        let room = Daylight {
            room: arc_base::id::Identifier::from_u128(1),
            name: String::new(),
            storey: None,
            level: 3.0,
            step: 0.5,
            points: vec![
                at(0.0, 0.0, 2.0),
                at(0.5, 0.0, 2.05),
                at(1.0, 0.0, 5.0),
                at(2.5, 0.0, 5.0),
                at(0.0, 0.5, 5.0),
            ],
            average: 0.0,
            lit: 0.0,
        };
        let mut out = Vec::new();
        map(&room, &mut out);
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn numbers_are_written_in_groups_of_three() {
        assert_eq!(written(1_234_567.0, 0, ','), "1\u{202f}234\u{202f}567");
        assert_eq!(written(-0.04, 1, ','), "0,0");
        assert_eq!(written(-12.34, 1, ','), "-12,3");
    }
}
