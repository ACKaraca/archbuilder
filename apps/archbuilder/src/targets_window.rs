//! The window of what the project is held against: the development ratios with the areas by storey
//! and department, and the room program with what the model has of each line. The figures are worked
//! out beside the window, again after every change of the model, and never stored.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, RichText, Ui, Vec2};
use archbuilder_commands::targets::SET_TARGETS;
use archbuilder_model::code_needs::{self, Needs, Usage};
use archbuilder_model::land_shares::{self, Entry, Land, Share};
use archbuilder_model::names::fold;
use archbuilder_model::targets::{self, Found, Line, Ratios, Targets, Unit};
use archbuilder_model::{area, spatial, types, units};

use crate::interaction::select_intent;
use crate::performance_window::{Message, Say, list, plain};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-targets-title",
};
const RATIOS: Message = Message {
    message_id: "ab-targets-ratios",
};
const PROGRAM: Message = Message {
    message_id: "ab-targets-program",
};
const FAILED: Message = Message {
    message_id: "ab-targets-failed",
};
const PLOT: Message = Message {
    message_id: "ab-targets-plot",
};
const NO_PLOT: Message = Message {
    message_id: "ab-targets-no-plot",
};
const COVERAGE: Message = Message {
    message_id: "ab-targets-coverage",
};
const RATIO: Message = Message {
    message_id: "ab-targets-ratio",
};
const HIGH: Message = Message {
    message_id: "ab-targets-high",
};
const STALLS: Message = Message {
    message_id: "ab-targets-stalls",
};
const VALUE: Message = Message {
    message_id: "ab-targets-value",
};
const LIMITED: Message = Message {
    message_id: "ab-targets-limited",
};
const STOREYS: Message = Message {
    message_id: "ab-targets-storeys",
};
const STOREY_LINE: Message = Message {
    message_id: "ab-targets-storey-line",
};
const UNITS: Message = Message {
    message_id: "ab-targets-units",
};
const UNIT_LINE: Message = Message {
    message_id: "ab-targets-unit-line",
};
const NO_UNIT: Message = Message {
    message_id: "ab-targets-no-unit",
};
const LIMITS: Message = Message {
    message_id: "ab-targets-limits",
};
const LIMIT_PLOT: Message = Message {
    message_id: "ab-targets-limit-plot",
};
const LIMIT_COVERAGE: Message = Message {
    message_id: "ab-targets-limit-coverage",
};
const LIMIT_RATIO: Message = Message {
    message_id: "ab-targets-limit-ratio",
};
const LIMIT_STOREYS: Message = Message {
    message_id: "ab-targets-limit-storeys",
};
const SCHEME: Message = Message {
    message_id: "ab-targets-scheme",
};
const NO_SCHEME: Message = Message {
    message_id: "ab-targets-no-scheme",
};
const FACTOR: Message = Message {
    message_id: "ab-targets-factor",
};
const NO_USE: Message = Message {
    message_id: "ab-targets-no-use",
};
const BELOW: Message = Message {
    message_id: "ab-targets-below",
};
const ZERO: Message = Message {
    message_id: "ab-targets-zero",
};
const PROGRAM_NONE: Message = Message {
    message_id: "ab-targets-program-none",
};
const ADD: Message = Message {
    message_id: "ab-targets-add",
};
const REMOVE: Message = Message {
    message_id: "ab-targets-remove",
};
const ROOM: Message = Message {
    message_id: "ab-targets-room",
};
const COUNT: Message = Message {
    message_id: "ab-targets-count",
};
const AREA: Message = Message {
    message_id: "ab-targets-area",
};
const BESIDE: Message = Message {
    message_id: "ab-targets-beside",
};
const DEPARTMENT: Message = Message {
    message_id: "ab-targets-department",
};
const FOUND: Message = Message {
    message_id: "ab-targets-found",
};
const SMALL: Message = Message {
    message_id: "ab-targets-small",
};
const APART: Message = Message {
    message_id: "ab-targets-apart",
};
const SELECT: Message = Message {
    message_id: "ab-targets-select",
};
const SHARES: Message = Message {
    message_id: "ab-targets-shares",
};
const SHARES_NONE: Message = Message {
    message_id: "ab-targets-shares-none",
};
const SHARES_WHOLE: Message = Message {
    message_id: "ab-targets-shares-whole",
};
const SHARES_COMMON: Message = Message {
    message_id: "ab-targets-shares-common",
};
const SHARES_LINE: Message = Message {
    message_id: "ab-targets-shares-line",
};
const SHARES_HINT: Message = Message {
    message_id: "ab-targets-shares-hint",
};
const SHARES_IS_COMMON: Message = Message {
    message_id: "ab-targets-shares-is-common",
};
const SHARES_NUMBER: Message = Message {
    message_id: "ab-targets-shares-number",
};
const SHARES_KIND: Message = Message {
    message_id: "ab-targets-shares-kind",
};
const SHARES_EXTRAS: Message = Message {
    message_id: "ab-targets-shares-extras",
};
const SHARES_FACTOR: Message = Message {
    message_id: "ab-targets-shares-factor",
};
const NEEDS: Message = Message {
    message_id: "ab-targets-needs",
};
const NEEDS_USE: Message = Message {
    message_id: "ab-targets-needs-use",
};
const NEEDS_STALLS: Message = Message {
    message_id: "ab-targets-needs-stalls",
};
const NEEDS_HAS: Message = Message {
    message_id: "ab-targets-needs-has",
};
const NEEDS_PARKING: Message = Message {
    message_id: "ab-targets-needs-parking",
};
const NEEDS_CHARGING: Message = Message {
    message_id: "ab-targets-needs-charging",
};
const NEEDS_SHELTER: Message = Message {
    message_id: "ab-targets-needs-shelter",
};
const NEEDS_AREA: Message = Message {
    message_id: "ab-targets-needs-area",
};
const NEEDS_NONE: Message = Message {
    message_id: "ab-targets-needs-none",
};
const NEEDS_PEOPLE: Message = Message {
    message_id: "ab-targets-needs-people",
};
const NEEDS_LARGE: Message = Message {
    message_id: "ab-targets-needs-large",
};
const NEEDS_LOW: Message = Message {
    message_id: "ab-targets-needs-low",
};
const NEEDS_USES: Message = Message {
    message_id: "ab-targets-needs-uses",
};
const NEEDS_TOLD: Message = Message {
    message_id: "ab-targets-needs-told",
};
const NEEDS_HINT: Message = Message {
    message_id: "ab-targets-needs-hint",
};
const RUNNING: Message = Message {
    message_id: "ab-performance-running",
};
const COPY: Message = Message {
    message_id: "ab-performance-copy",
};
const KEEP: Message = Message {
    message_id: "ab-performance-keep",
};

/// What was worked out of a model.
struct Figures {
    targets: Targets,
    ratios: Ratios,
    units: Vec<Unit>,
    program: Vec<Found>,
    needs: Needs,
}

impl Figures {
    fn of(snapshot: &Snapshot) -> Self {
        let targets = Targets::of(snapshot);
        let ratios = targets::ratios(snapshot, &targets);
        let units = targets::units(snapshot);
        Self {
            needs: code_needs::of(snapshot, &units, &ratios, &targets.land),
            ratios,
            units,
            program: targets::program(snapshot, &targets),
            targets,
        }
    }
}

/// What the window shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Ratios,
    Program,
    Shares,
    Needs,
}

struct Window {
    open: bool,
    tab: Tab,
    running: Option<(Snapshot, Receiver<Figures>)>,
    /// The last figures with their model; `None` for work that broke off.
    outcome: Option<(Snapshot, Option<Figures>)>,
    /// The targets of the project, and those in the fields.
    kept: Option<Targets>,
    edited: Targets,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        tab: Tab::Ratios,
        running: None,
        outcome: None,
        kept: None,
        edited: Targets::default(),
    });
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
                Ok(figures) => self.outcome = Some((of.clone(), Some(figures))),
                Err(TryRecvError::Disconnected) => self.outcome = Some((of.clone(), None)),
                Err(TryRecvError::Empty) => return,
            }
            self.running = None;
        }
        if self
            .outcome
            .as_ref()
            .is_some_and(|(of, _)| of.ptr_eq(snapshot))
        {
            return;
        }
        let (send, done) = channel();
        self.running = Some((snapshot.clone(), done));
        let (of, ctx) = (snapshot.clone(), ctx.clone());
        std::thread::spawn(move || {
            // The window may have been closed meanwhile.
            let _ = send.send(Figures::of(&of));
            ctx.request_repaint();
        });
    }

    fn close(&mut self) {
        self.open = false;
        self.running = None;
        self.outcome = None;
        self.kept = None;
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
            w.close();
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let kept = Targets::of(&snapshot);
        // The targets changed elsewhere, or were undone: the fields follow.
        if w.kept.as_ref() != Some(&kept) {
            w.edited = kept.clone();
            w.kept = Some(kept.clone());
        }
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-targets"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    for (tab, name) in [
                        (Tab::Ratios, &RATIOS),
                        (Tab::Program, &PROGRAM),
                        (Tab::Shares, &SHARES),
                        (Tab::Needs, &NEEDS),
                    ] {
                        ui.selectable_value(&mut w.tab, tab, say.text(name));
                    }
                });
                w.follow(&snapshot, ui.ctx());
                if w.running.is_some() {
                    kit::note(ui, &say.text(&RUNNING));
                }
                let figures = w
                    .outcome
                    .as_ref()
                    .filter(|(of, _)| of.ptr_eq(&snapshot))
                    .and_then(|(_, f)| f.as_ref());
                if figures.is_none() && w.running.is_none() {
                    kit::note(ui, &say.text(&FAILED));
                }
                match w.tab {
                    Tab::Program => program(ui, &mut w.edited, figures, &say, &mut started),
                    Tab::Shares => {
                        if let Some(figures) = figures {
                            shares(ui, &snapshot, &figures.units, &mut w.edited.land, &say);
                        }
                    }
                    Tab::Needs => {
                        if let Some(figures) = figures {
                            let turkish = cx.language.starts_with("tr");
                            needs(ui, figures, &mut w.edited.land, turkish, &say);
                        }
                    }
                    Tab::Ratios => {
                        if let Some(figures) = figures {
                            ratios(ui, figures, &say);
                        }
                        kit::fold(ui, "targets-limits", &say.text(&LIMITS), true, |ui| {
                            limits(ui, &snapshot, &mut w.edited, &say)
                        });
                    }
                }
                let sound = w.edited != kept && w.edited.valid();
                if kit::primary(ui, &say.text(&KEEP), sound).clicked() {
                    started.push(keep(&w.edited));
                }
            });
        if !stays {
            w.close();
        }
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

/// The command that keeps `targets`.
fn keep(targets: &Targets) -> Intent {
    let program: Vec<_> = targets
        .program
        .iter()
        .map(|l| {
            serde_json::json!({
                "room": l.room,
                "department": l.department,
                "count": l.count,
                "area": l.area,
                "beside": l.beside,
            })
        })
        .collect();
    let units: Vec<_> = targets
        .land
        .units
        .iter()
        .map(|u| {
            serde_json::json!({
                "department": u.department,
                "number": u.number,
                "kind": u.kind,
                "factor": u.factor,
                "extras": u.extras,
                "common": u.common,
                "usage": u.usage,
            })
        })
        .collect();
    Intent::new(SET_TARGETS)
        .with("land_whole", targets.land.whole)
        .with("land_units", units)
        .with("plot", targets.plot)
        .with("coverage", targets.coverage)
        .with("ratio", targets.ratio)
        .with("storeys", targets.storeys)
        .with("scheme", targets.scheme.clone())
        .with("factors", serde_json::json!(targets.factors))
        .with("below", targets.below)
        .with("program", program)
}

/// A figure with its limit, in the color of an error when it is passed.
fn figure(ui: &mut Ui, name: &str, text: String, over: bool) {
    let color = arc_ui::theme::tokens(ui).colors.error;
    kit::field(ui, name, |ui, _| {
        let text = RichText::new(text);
        kit::line(
            ui,
            if over {
                text.color(color).strong()
            } else {
                text
            },
        );
    });
}

fn ratios(ui: &mut Ui, f: &Figures, say: &Say<'_>) {
    let (r, passed) = (&f.ratios, f.ratios.passed(&f.targets));
    if r.plot > 0.0 {
        let plot = say.with(&VALUE, &[("value", say.number(r.plot, 2))]);
        figure(ui, &say.text(&PLOT), plot, false);
    } else {
        kit::note(ui, &say.text(&NO_PLOT));
    }
    let limited = |value: String, limit: Option<String>, area: Option<f64>| {
        let value = area.map_or(value.clone(), |a| {
            let area = say.with(&VALUE, &[("value", say.number(a, 2))]);
            if value.is_empty() {
                area
            } else {
                format!("{value}  ·  {area}")
            }
        });
        match limit {
            Some(limit) => say.with(&LIMITED, &[("value", value), ("limit", limit)]),
            None => value,
        }
    };
    let part = |v: Option<f64>| v.map_or_else(String::new, |v| say.number(v, 2));
    let limit = |v: f64| (v > 0.0).then(|| say.number(v, 2));
    let rows = [
        (
            &COVERAGE,
            "coverage",
            limited(
                part(r.coverage()),
                limit(f.targets.coverage),
                Some(r.footprint),
            ),
        ),
        (
            &RATIO,
            "ratio",
            limited(part(r.ratio()), limit(f.targets.ratio), Some(r.counted())),
        ),
        (
            &HIGH,
            "storeys",
            limited(
                r.high.to_string(),
                (f.targets.storeys > 0).then(|| f.targets.storeys.to_string()),
                None,
            ),
        ),
    ];
    for (name, key, text) in rows {
        figure(ui, &say.text(name), text, passed.contains(&key));
    }
    if r.stalls > 0 {
        figure(ui, &say.text(&STALLS), r.stalls.to_string(), false);
    }
    tables(ui, f, say);
}

/// The areas by storey and by department, with a button that copies both.
fn tables(ui: &mut Ui, f: &Figures, say: &Say<'_>) {
    let storeys: Vec<_> = f
        .ratios
        .storeys
        .iter()
        .map(|s| {
            let numbers = [
                ("built", say.number(s.built, 1)),
                ("counted", say.number(s.counted, 1)),
                ("net", say.number(s.net, 1)),
            ];
            (s.name.clone(), say.with(&STOREY_LINE, &numbers))
        })
        .collect();
    kit::muted(ui, say.text(&STOREYS));
    list(ui, "targets-storeys", &storeys);
    let name = |u: &Unit| {
        if u.name.is_empty() {
            say.text(&NO_UNIT)
        } else {
            u.name.clone()
        }
    };
    let units: Vec<_> = f
        .units
        .iter()
        .map(|u| {
            let numbers = [
                ("rooms", u.rooms.len().to_string()),
                ("net", say.number(u.net, 1)),
                ("gross", say.number(u.gross, 1)),
            ];
            (name(u), say.with(&UNIT_LINE, &numbers))
        })
        .collect();
    kit::muted(ui, say.text(&UNITS));
    list(ui, "targets-units", &units);
    if ui.button(say.text(&COPY)).clicked() {
        let storeys = f.ratios.storeys.iter().map(|s| {
            let v = [s.built, s.counted, s.net].map(|v| plain(v, 2, say));
            format!("{}\t{}", s.name, v.join("\t"))
        });
        let units = f.units.iter().map(|u| {
            let v = [u.net, u.gross].map(|v| plain(v, 2, say));
            format!("{}\t{}\t{}", name(u), u.rooms.len(), v.join("\t"))
        });
        let lines: Vec<String> = storeys.chain([String::new()]).chain(units).collect();
        ui.ctx().copy_text(lines.join("\n"));
    }
}

fn limits(ui: &mut Ui, snapshot: &Snapshot, t: &mut Targets, say: &Say<'_>) {
    let number = |ui: &mut Ui, name: &Message, value: &mut f64, top: f64, step: f64, unit| {
        kit::field(ui, &say.text(name), |ui, label| {
            ui.add(kit::number(value).range(0.0..=top).speed(step).suffix(unit))
                .labelled_by(label);
        });
    };
    number(ui, &LIMIT_PLOT, &mut t.plot, 1.0e9, 1.0, " m²");
    number(ui, &LIMIT_COVERAGE, &mut t.coverage, 1.0, 0.01, "");
    number(ui, &LIMIT_RATIO, &mut t.ratio, 100.0, 0.01, "");
    kit::field(ui, &say.text(&LIMIT_STOREYS), |ui, label| {
        ui.add(kit::number(&mut t.storeys).range(0..=1000).speed(0.1))
            .labelled_by(label);
    });
    let schemes = area::schemes(snapshot);
    if !schemes.is_empty() || !t.scheme.is_empty() {
        kit::field(ui, &say.text(&SCHEME), |ui, _| {
            let none = say.text(&NO_SCHEME);
            let shown = if t.scheme.is_empty() {
                none.clone()
            } else {
                t.scheme.clone()
            };
            kit::combo("targets-scheme")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut t.scheme, String::new(), none);
                    for (_, s) in &schemes {
                        ui.selectable_value(&mut t.scheme, s.name.clone(), &s.name);
                    }
                });
        });
        factors(ui, snapshot, t, say);
    }
    ui.checkbox(&mut t.below, say.text(&BELOW));
    kit::note(ui, &say.text(&ZERO));
}

/// The part that counts of every use of the chosen area scheme.
fn factors(ui: &mut Ui, snapshot: &Snapshot, t: &mut Targets, say: &Say<'_>) {
    let Some((id, _)) = area::schemes(snapshot)
        .into_iter()
        .find(|(_, s)| s.name == t.scheme)
    else {
        return;
    };
    let uses: BTreeSet<String> = spatial::objects(snapshot, types::AREA)
        .iter()
        .filter_map(|o| area::Area::from_values(&o.values))
        .filter(|a| a.scheme == id)
        .map(|a| a.usage.unwrap_or_default().trim().to_owned())
        .collect();
    for name in uses {
        let key = t
            .factors
            .keys()
            .find(|k| fold(k) == fold(&name))
            .cloned()
            .unwrap_or_else(|| name.clone());
        let shown = if name.is_empty() {
            say.text(&NO_USE)
        } else {
            name
        };
        let mut factor = t.factors.get(&key).copied().unwrap_or(1.0);
        let changed = kit::field(ui, &say.with(&FACTOR, &[("name", shown)]), |ui, label| {
            ui.add(kit::number(&mut factor).range(0.0..=10.0).speed(0.01))
                .labelled_by(label)
                .changed()
        });
        if changed {
            t.factors.insert(key, factor);
        }
    }
}

fn program(
    ui: &mut Ui,
    edited: &mut Targets,
    figures: Option<&Figures>,
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    if edited.program.is_empty() {
        kit::note(ui, &say.text(&PROGRAM_NONE));
    }
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    let mut removed = None;
    egui::ScrollArea::vertical()
        .id_salt("targets-program")
        .max_height(row * 14.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (at, line) in edited.program.iter_mut().enumerate() {
                ui.push_id(at, |ui| {
                    if fields(ui, line, say) {
                        removed = Some(at);
                    }
                    // What was found is of the line as it was kept.
                    let found = figures
                        .and_then(|f| f.program.get(at).zip(f.targets.program.get(at)))
                        .filter(|(_, of)| *of == line);
                    if let Some((found, _)) = found {
                        state(ui, line, found, say, started);
                    }
                    ui.separator();
                });
            }
        });
    if let Some(at) = removed {
        edited.program.remove(at);
    }
    let more = edited.program.len() < targets::MAX_LINES;
    if ui
        .add_enabled(more, egui::Button::new(say.text(&ADD)))
        .clicked()
    {
        edited.program.push(Line {
            count: 1,
            ..Line::default()
        });
    }
}

/// The units with their shares of the plot, as `land` in the fields has them.
fn shares(ui: &mut Ui, snapshot: &Snapshot, units: &[Unit], land: &mut Land, say: &Say<'_>) {
    let (found, whole) = land_shares::of(snapshot, units, land);
    if found.is_empty() {
        kit::note(ui, &say.text(&SHARES_NONE));
        return;
    }
    // Written down, so that saving puts the shares on the sheet.
    land.whole = whole;
    kit::field(ui, &say.text(&SHARES_WHOLE), |ui, label| {
        ui.add(kit::number(&mut land.whole).range(1..=land_shares::MAX_WHOLE))
            .labelled_by(label);
    });
    egui::ScrollArea::vertical()
        .max_height(arc_ui::theme::tokens(ui).metrics.row_height * 14.0)
        .show(ui, |ui| {
            for share in &found {
                let e = &share.entry;
                let title = if e.common {
                    format!("{} · {}", e.department, say.text(&SHARES_COMMON))
                } else {
                    format!("{} · {} · {}/{whole}", e.number, e.department, share.part)
                };
                let salt = format!("targets-share-{}", e.department);
                kit::fold(ui, &salt, &title, false, |ui| {
                    let numbers = [
                        ("storeys", share.storeys.clone()),
                        ("net", say.number(share.net, 1)),
                        ("gross", say.number(share.gross, 1)),
                    ];
                    kit::muted(ui, say.with(&SHARES_LINE, &numbers));
                    if let Some(entry) = share_fields(ui, e, say) {
                        land.keep(entry);
                    }
                });
            }
        });
    kit::muted(ui, say.text(&SHARES_HINT));
    if ui.button(say.text(&COPY)).clicked() {
        let line = |s: &Share| {
            let part = if s.entry.common {
                String::new()
            } else {
                format!("{}/{whole}", s.part)
            };
            let e = &s.entry;
            let areas = [plain(s.net, 2, say), plain(s.gross, 2, say)].join("\t");
            [&e.number, &e.department, &e.kind, &s.storeys]
                .into_iter()
                .chain([&areas, &e.extras, &part])
                .cloned()
                .collect::<Vec<_>>()
                .join("\t")
        };
        let lines: Vec<String> = found.iter().map(line).collect();
        ui.ctx().copy_text(lines.join("\n"));
    }
}

/// What the building needs for its cars and its people, with the use of every unit in the fields.
fn needs(ui: &mut Ui, f: &Figures, land: &mut Land, turkish: bool, say: &Say<'_>) {
    let n = &f.needs;
    if n.rows.is_empty() {
        kit::note(ui, &say.text(&SHARES_NONE));
        return;
    }
    let count = |v: usize| v.to_string();
    let rows: Vec<_> = (n.rows.iter())
        .map(|r| {
            let numbers = [
                ("units", count(r.units)),
                ("area", say.number(r.gross, 1)),
                ("stalls", count(r.stalls)),
            ];
            let name = r.usage.name(turkish).to_owned();
            (name, say.with(&NEEDS_USE, &numbers))
        })
        .collect();
    list(ui, "targets-needs", &rows);
    let numbers = [("needed", count(n.stalls)), ("has", count(n.has_stalls))];
    figure(
        ui,
        &say.text(&NEEDS_STALLS),
        say.with(&NEEDS_HAS, &numbers),
        n.has_stalls < n.stalls,
    );
    let numbers = [("area", say.number(n.parking_area, 0))];
    kit::note(ui, &say.with(&NEEDS_PARKING, &numbers));
    if n.charging > 0 {
        let numbers = [("charging", count(n.charging))];
        kit::note(ui, &say.with(&NEEDS_CHARGING, &numbers));
    }
    if let Some(s) = &n.shelter {
        let numbers = [
            ("needed", say.number(s.area, 0)),
            ("has", say.number(n.has_shelter, 1)),
        ];
        let text = say.with(&NEEDS_AREA, &numbers);
        figure(ui, &say.text(&NEEDS_SHELTER), text, n.has_shelter < s.area);
        let numbers = [
            ("people", count(s.people)),
            ("toilets", count(s.toilets)),
            ("air", say.number(s.air, 0)),
        ];
        kit::note(ui, &say.with(&NEEDS_PEOPLE, &numbers));
        if s.large {
            kit::note(ui, &say.text(&NEEDS_LARGE));
        }
        if let Some(low) = n.low {
            let height = [("height", say.number(low, 2))];
            kit::note(ui, &say.with(&NEEDS_LOW, &height));
        }
    } else {
        kit::note(ui, &say.text(&NEEDS_NONE));
    }
    kit::fold(ui, "targets-uses", &say.text(&NEEDS_USES), false, |ui| {
        uses(ui, &f.units, land, turkish, say)
    });
    kit::note(ui, &say.text(&NEEDS_HINT));
}

/// A field with the use of every unit.
fn uses(ui: &mut Ui, units: &[Unit], land: &mut Land, turkish: bool, say: &Say<'_>) {
    egui::ScrollArea::vertical()
        .max_height(arc_ui::theme::tokens(ui).metrics.row_height * 8.0)
        .show(ui, |ui| {
            for unit in units.iter().filter(|u| !u.name.is_empty()) {
                let mut entry = land.entry(&unit.name);
                if entry.common {
                    continue;
                }
                let (_, told) = code_needs::usage_of(land, &unit.name);
                let name = |usage: Usage| {
                    if usage == Usage::Auto {
                        let told = told.name(turkish).to_owned();
                        say.with(&NEEDS_TOLD, &[("usage", told)])
                    } else {
                        usage.name(turkish).to_owned()
                    }
                };
                let before = entry.usage;
                kit::field(ui, &unit.name, |ui, _| {
                    kit::combo(("targets-use", &unit.name))
                        .selected_text(name(before))
                        .show_ui(ui, |ui| {
                            for usage in Usage::ALL {
                                ui.selectable_value(&mut entry.usage, usage, name(usage));
                            }
                        });
                });
                if entry.usage != before {
                    land.keep(entry);
                }
            }
        });
}

/// The fields of a unit; what they hold after a change.
fn share_fields(ui: &mut Ui, before: &Entry, say: &Say<'_>) -> Option<Entry> {
    let mut e = before.clone();
    ui.checkbox(&mut e.common, say.text(&SHARES_IS_COMMON));
    if !e.common {
        for (name, value) in [
            (&SHARES_NUMBER, &mut e.number),
            (&SHARES_KIND, &mut e.kind),
            (&SHARES_EXTRAS, &mut e.extras),
        ] {
            kit::field(ui, &say.text(name), |ui, label| {
                ui.add(kit::edit(value).char_limit(100)).labelled_by(label);
            });
        }
        kit::field(ui, &say.text(&SHARES_FACTOR), |ui, label| {
            let (low, high) = land_shares::FACTOR_RANGE;
            ui.add(kit::number(&mut e.factor).range(low..=high).speed(0.01))
                .labelled_by(label);
        });
    }
    (e != *before).then_some(e)
}

/// The fields of a line of the program; `true` when it is taken out.
fn fields(ui: &mut Ui, line: &mut Line, say: &Say<'_>) -> bool {
    let mut removed = false;
    let text = |ui: &mut Ui, name: &Message, value: &mut String| {
        kit::field(ui, &say.text(name), |ui, label| {
            ui.add(kit::edit(value).char_limit(100)).labelled_by(label);
        });
    };
    kit::line_with(
        ui,
        |ui| removed = kit::delete(ui, &say.text(&REMOVE), true).clicked(),
        |ui| {
            ui.add(
                kit::edit(&mut line.room)
                    .hint_text(say.text(&ROOM))
                    .char_limit(100),
            );
        },
    );
    kit::field(ui, &say.text(&COUNT), |ui, label| {
        ui.add(kit::number(&mut line.count).range(0..=100_000).speed(0.1))
            .labelled_by(label);
    });
    kit::field(ui, &say.text(&AREA), |ui, label| {
        ui.add(
            kit::number(&mut line.area)
                .range(0.0..=1.0e6)
                .speed(0.1)
                .suffix(" m²"),
        )
        .labelled_by(label);
    });
    text(ui, &BESIDE, &mut line.beside);
    text(ui, &DEPARTMENT, &mut line.department);
    removed
}

/// What the model has of `line`, with buttons that select the rooms that miss it.
fn state(ui: &mut Ui, line: &Line, found: &Found, say: &Say<'_>, started: &mut Vec<Intent>) {
    let numbers = [
        ("rooms", found.rooms.len().to_string()),
        ("count", line.count.to_string()),
        ("area", say.number(found.area, 1)),
        ("people", found.people.to_string()),
    ];
    let color = arc_ui::theme::tokens(ui).colors.error;
    let text = RichText::new(say.with(&FOUND, &numbers));
    let few = u32::try_from(found.rooms.len()).is_ok_and(|n| n < line.count);
    kit::line(ui, if few { text.color(color) } else { text });
    let mut select = |ui: &mut Ui, name: String, rooms: &[ObjectId]| {
        if !rooms.is_empty() && ui.button(name).clicked() {
            started.push(select_intent(rooms, "replace"));
        }
    };
    let some = |rooms: &[ObjectId]| [("count", rooms.len().to_string())];
    ui.horizontal_wrapped(|ui| {
        select(ui, say.text(&SELECT), &found.rooms);
        select(ui, say.with(&SMALL, &some(&found.small)), &found.small);
        select(ui, say.with(&APART, &some(&found.apart)), &found.apart);
    });
}
