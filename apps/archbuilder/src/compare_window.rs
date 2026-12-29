//! The window that holds designs against each other: the design options side by side with their
//! area, cost, energy and carbon, and the search that tries many volumes on the site and
//! shows the best. Nothing is stored; the volumes chosen become design options.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::egui::{self, Ui, Vec2};
use arc_ui::{Intent, OverlayColor, ProductOverlay};
use archbuilder_commands::compare::{
    MASS_ADD_VARIANTS, Row, VariantParams, csv, ground, rows, storey_height,
};
use archbuilder_commands::options::SHOW as OPTION_SHOW;
use archbuilder_model::massing::{self, Form, Rules, Site, Variant, Weights};
use archbuilder_model::targets::Targets;
use archbuilder_model::{spatial, units};

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-compare-title",
};
const OPTIONS: Message = Message {
    message_id: "ab-compare-options",
};
const VOLUMES: Message = Message {
    message_id: "ab-compare-volumes",
};
const RUNNING: Message = Message {
    message_id: "ab-compare-running",
};
const FAILED: Message = Message {
    message_id: "ab-compare-failed",
};
const NONE: Message = Message {
    message_id: "ab-compare-none",
};
const NAME: Message = Message {
    message_id: "ab-compare-name",
};
const STOREYS: Message = Message {
    message_id: "ab-compare-storeys",
};
const AREA: Message = Message {
    message_id: "ab-compare-area",
};
const ROOMS: Message = Message {
    message_id: "ab-compare-rooms",
};
const COST: Message = Message {
    message_id: "ab-compare-cost",
};
const COST_AREA: Message = Message {
    message_id: "ab-compare-cost-area",
};
const ENERGY: Message = Message {
    message_id: "ab-compare-energy",
};
const CARBON: Message = Message {
    message_id: "ab-compare-carbon",
};
const YEARLY: Message = Message {
    message_id: "ab-compare-yearly",
};
const NOTE: Message = Message {
    message_id: "ab-compare-note",
};
const OF_MASSES: Message = Message {
    message_id: "ab-compare-of-masses",
};
const COPY: Message = Message {
    message_id: "ab-compare-copy",
};
const SHOW: Message = Message {
    message_id: "ab-compare-show",
};
const NO_SITE: Message = Message {
    message_id: "ab-compare-no-site",
};
const HINT: Message = Message {
    message_id: "ab-compare-hint",
};
const LIMITS: Message = Message {
    message_id: "ab-compare-limits",
};
const LIMIT_STOREYS: Message = Message {
    message_id: "ab-compare-limit-storeys",
};
const LIMIT_HEIGHT: Message = Message {
    message_id: "ab-compare-limit-height",
};
const LIMIT_COVERAGE: Message = Message {
    message_id: "ab-compare-limit-coverage",
};
const LIMIT_RATIO: Message = Message {
    message_id: "ab-compare-limit-ratio",
};
const LIMIT_DEPTH: Message = Message {
    message_id: "ab-compare-limit-depth",
};
const ZERO: Message = Message {
    message_id: "ab-compare-zero",
};
const WEIGHTS: Message = Message {
    message_id: "ab-compare-weights",
};
const BY_AREA: Message = Message {
    message_id: "ab-compare-by-area",
};
const BY_LIGHT: Message = Message {
    message_id: "ab-compare-by-light",
};
const BY_COMPACT: Message = Message {
    message_id: "ab-compare-by-compact",
};
const BY_SUN: Message = Message {
    message_id: "ab-compare-by-sun",
};
const AGAIN: Message = Message {
    message_id: "ab-compare-again",
};
const MODEL: Message = Message {
    message_id: "ab-compare-model",
};
const FIND: Message = Message {
    message_id: "ab-compare-find",
};
const TRIED: Message = Message {
    message_id: "ab-compare-tried",
};
const NOTHING: Message = Message {
    message_id: "ab-compare-nothing",
};
const LINE: Message = Message {
    message_id: "ab-compare-line",
};
const LINE_MORE: Message = Message {
    message_id: "ab-compare-line-more",
};
const BAR: Message = Message {
    message_id: "ab-compare-bar",
};
const BLOCK: Message = Message {
    message_id: "ab-compare-block",
};
const ANGLE: Message = Message {
    message_id: "ab-compare-angle",
};
const HORSESHOE: Message = Message {
    message_id: "ab-compare-horseshoe",
};
const RING: Message = Message {
    message_id: "ab-compare-ring",
};
const SET: Message = Message {
    message_id: "ab-compare-set",
};
const PLACE_ONE: Message = Message {
    message_id: "ab-compare-place-one",
};
const PLACE: Message = Message {
    message_id: "ab-compare-place",
};
const PLACE_HINT: Message = Message {
    message_id: "ab-compare-place-hint",
};

/// How many volumes the search shows.
const SHOWN: usize = 10;

/// Something worked out beside the window; dropping it ends the work.
struct Running<T> {
    stop: Arc<AtomicBool>,
    done: Receiver<Option<T>>,
}

impl<T> Drop for Running<T> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl<T: Send + 'static> Running<T> {
    fn start(
        ctx: &egui::Context,
        work: impl FnOnce(&dyn Fn() -> bool) -> Option<T> + Send + 'static,
    ) -> Self {
        let (send, done) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (ctx, stopped) = (ctx.clone(), Arc::clone(&stop));
        std::thread::spawn(move || {
            // The window may have been closed meanwhile.
            let _ = send.send(work(&|| !stopped.load(Ordering::Relaxed)));
            ctx.request_repaint();
        });
        Self { stop, done }
    }

    /// What came of it once it is done; `Some(None)` when it failed.
    fn outcome(&self) -> Option<Option<T>> {
        match self.done.try_recv() {
            Ok(out) => Some(out),
            Err(TryRecvError::Disconnected) => Some(None),
            Err(TryRecvError::Empty) => None,
        }
    }
}

/// What the volumes have to keep to; zero for no limit.
#[derive(Clone, Copy)]
struct Limits {
    storeys: u32,
    height: f64,
    coverage: f64,
    ratio: f64,
    depth: f64,
}

struct Found {
    /// The elevation they stand on.
    base: f64,
    tried: usize,
    /// The volumes, the best first, with whether each is to be made.
    variants: Vec<(Variant, bool)>,
}

#[derive(Default)]
struct Window {
    open: bool,
    volumes: bool,
    /// The options of a snapshot being worked out.
    comparing: Option<(Snapshot, Running<Vec<Row>>)>,
    table: Option<(Snapshot, Option<Vec<Row>>)>,
    limits: Option<Limits>,
    weights: Weights,
    searching: Option<Running<Found>>,
    failed: bool,
    found: Option<Found>,
    /// The volume under the pointer, or the one last looked at.
    seen: usize,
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

/// The volume looked at in the list: its outline at the ground in a plan, its storeys in 3D.
pub fn overlays(plan: bool) -> Vec<ProductOverlay> {
    WINDOW.with_borrow(|w| {
        let shown = w.found.as_ref().filter(|_| w.open && w.volumes);
        let Some((found, (v, _))) = shown.and_then(|f| Some((f, f.variants.get(w.seen)?))) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut line = |points: Vec<Point3>, dashed: bool| {
            let path = ProductOverlay::Path { points, dashed };
            out.push(path.colored(OverlayColor::Accent));
        };
        let step = v.height / f64::from(v.storeys);
        let levels = if plan { 0 } else { v.storeys };
        for ring in [Some(&v.outline), v.court.as_ref()].into_iter().flatten() {
            for n in 0..=levels {
                let z = found.base + step * f64::from(n);
                let closed = ring.iter().chain(ring.first());
                let points = closed.map(|p| Point3::new(p[0], p[1], z)).collect();
                line(points, n > 0 && n < levels);
            }
            if !plan {
                for p in ring {
                    let at = |z: f64| Point3::new(p[0], p[1], found.base + z);
                    line(vec![at(0.0), at(v.height)], false);
                }
            }
        }
        out
    })
}

impl Window {
    /// Works the table out again when the model is another one than it was made from.
    fn follow(&mut self, snapshot: &Snapshot, ctx: &egui::Context) {
        if let Some((of, running)) = &self.comparing
            && let Some(outcome) = running.outcome()
        {
            self.table = Some((of.clone(), outcome));
            self.comparing = None;
        }
        if let Some(outcome) = self.searching.as_ref().and_then(Running::outcome) {
            self.searching = None;
            self.failed = outcome.is_none();
            self.found = outcome;
            self.seen = 0;
        }
        let current = self.table.as_ref().is_some_and(|(s, _)| s.ptr_eq(snapshot));
        if !self.volumes && !current && self.comparing.is_none() {
            let of = snapshot.clone();
            let work = move |go_on: &dyn Fn() -> bool| rows(&of, go_on).ok().flatten();
            self.comparing = Some((snapshot.clone(), Running::start(ctx, work)));
        }
    }

    fn search(&mut self, snapshot: &Snapshot, site: Site, ctx: &egui::Context) {
        let Some(l) = self.limits else {
            return;
        };
        let part = |share: f64| {
            if share > 0.0 {
                share * site.plot
            } else {
                f64::INFINITY
            }
        };
        let rules = Rules {
            storeys: l.storeys,
            storey_height: l.height,
            footprint: part(l.coverage),
            floor: part(l.ratio),
            depth: (l.depth > 0.0).then_some(l.depth),
        };
        let (weights, place) = (self.weights, massing::place(snapshot));
        self.found = None;
        self.failed = false;
        self.searching = Some(Running::start(ctx, move |go_on| {
            let (best, tried) = massing::explore(&site, &rules, &weights, place, SHOWN, go_on)?;
            Some(Found {
                base: site.base,
                tried,
                // The first three are the usual choice.
                variants: best.into_iter().zip((0..).map(|k| k < 3)).collect(),
            })
        }));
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
            *w = Window::default();
            return;
        };
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let (mut run, mut stays) = (None, true);
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-compare"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 20.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut w.volumes, false, say.text(&OPTIONS));
                        ui.selectable_value(&mut w.volumes, true, say.text(&VOLUMES));
                    });
                    w.follow(&snapshot, ui.ctx());
                    run = if w.volumes {
                        volumes(ui, w, &snapshot, &say)
                    } else {
                        options(ui, w, &say)
                    };
                })
            });
        if !stays {
            *w = Window::default();
        }
        cx.actions.extend(run.map(Action::Intent));
    });
}

fn waiting(ui: &mut Ui, say: &Say<'_>) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(say.text(&RUNNING));
    });
}

/// Whether no option of its set has a better figure than `r`, and one has a worse one.
fn best(rows: &[Row], r: &Row, of: fn(&Row) -> Option<f64>, least: bool) -> bool {
    let set = rows.iter().filter(|o| o.names.0 == r.names.0);
    let others: Vec<f64> = set.filter_map(of).collect();
    of(r).is_some_and(|v| {
        others.iter().all(|o| if least { v <= *o } else { v >= *o })
            && others.iter().any(|o| (v - o).abs() > 1.0e-6)
    })
}

/// The table of the options; the intent that shows the one that is clicked.
fn options(ui: &mut Ui, w: &Window, say: &Say<'_>) -> Option<Intent> {
    if w.comparing.is_some() {
        waiting(ui, say);
    }
    let rows = match &w.table {
        None => return None,
        Some((_, None)) => {
            kit::note(ui, &say.text(&FAILED));
            return None;
        }
        Some((_, Some(rows))) => rows,
    };
    if rows.iter().all(|r| r.option.is_none()) {
        kit::note(ui, &say.text(&NONE));
    }
    let ton = |v: Option<f64>| v.map(|v| v / 1000.0);
    // Each column with its decimals, and whether the least of it is the best.
    type Column = (
        &'static Message,
        usize,
        Option<bool>,
        fn(&Row) -> Option<f64>,
    );
    let columns: [Column; 8] = [
        (&STOREYS, 0, None, |r| {
            u32::try_from(r.figures.storeys).ok().map(f64::from)
        }),
        (&AREA, 0, Some(false), |r| Some(r.figures.area)),
        (&ROOMS, 0, Some(false), |r| {
            (r.figures.net > 0.0).then_some(r.figures.net)
        }),
        (&COST, 0, Some(true), |r| r.figures.cost),
        (&COST_AREA, 0, Some(true), |r| {
            (r.figures.area > 0.0)
                .then(|| r.figures.cost.map(|c| c / r.figures.area))
                .flatten()
        }),
        (&ENERGY, 1, Some(true), |r| r.figures.energy),
        (&CARBON, 1, Some(true), |r| r.figures.carbon),
        (&YEARLY, 1, Some(true), |r| r.figures.yearly),
    ];
    let tons = |k: usize, v: Option<f64>| if k >= 6 { ton(v) } else { v };
    let mut chosen = None;
    egui::ScrollArea::both()
        .id_salt("compare-options")
        .max_height(arc_ui::theme::tokens(ui).metrics.row_height * 14.0)
        .show(ui, |ui| {
            // A figure in each line, an option in each column.
            egui::Grid::new("compare-table")
                .striped(true)
                .num_columns(rows.len() + 1)
                .show(ui, |ui| {
                    if rows.iter().any(|r| r.option.is_some()) {
                        ui.label("");
                        let mut set = None;
                        for r in rows {
                            let head = if set == Some(&r.names.0) {
                                ""
                            } else {
                                &r.names.0
                            };
                            set = Some(&r.names.0);
                            ui.weak(head);
                        }
                        ui.end_row();
                    }
                    ui.strong(say.text(&NAME));
                    for r in rows {
                        let Some(id) = r.option else {
                            ui.strong(say.text(&MODEL));
                            continue;
                        };
                        let button = ui.selectable_label(r.shown, &r.names.1);
                        if button.on_hover_text(say.text(&SHOW)).clicked() {
                            chosen = Some(id);
                        }
                    }
                    ui.end_row();
                    for (k, (head, decimals, least, of)) in columns.iter().enumerate() {
                        ui.label(say.text(head));
                        for r in rows {
                            let value = of(r);
                            let text = tons(k, value)
                                .map_or_else(|| "–".to_owned(), |v| say.number(v, *decimals));
                            if least.is_some_and(|least| best(rows, r, *of, least)) {
                                ui.strong(format!("✔ {text}"));
                            } else {
                                ui.label(text);
                            }
                        }
                        ui.end_row();
                    }
                });
        });
    if rows.iter().any(|r| r.figures.of_masses) {
        kit::note(ui, &say.text(&OF_MASSES));
    }
    kit::note(ui, &say.text(&NOTE));
    if ui.button(say.text(&COPY)).clicked() {
        ui.ctx().copy_text(csv(rows).replace(',', "\t"));
    }
    chosen.map(|id: ObjectId| Intent::new(OPTION_SHOW).with("option", id.to_string()))
}

const fn form(form: Form) -> &'static Message {
    match form {
        Form::Bar => &BAR,
        Form::Block => &BLOCK,
        Form::Angle => &ANGLE,
        Form::Horseshoe => &HORSESHOE,
        Form::Ring => &RING,
    }
}

/// The limits and wishes of the search, and what it found; the intent that makes the chosen ones.
fn volumes(ui: &mut Ui, w: &mut Window, snapshot: &Snapshot, say: &Say<'_>) -> Option<Intent> {
    let base = ground(snapshot).map_or(0.0, |g| g.1);
    let has_site = spatial::objects(snapshot, archbuilder_model::types::PROPERTY_LINE)
        .iter()
        .any(|o| archbuilder_model::site_region::parcel(&o.values).is_some());
    if !has_site {
        kit::note(ui, &say.text(&NO_SITE));
        return None;
    }
    if let Some(found) = w.found.as_mut().filter(|f| !f.variants.is_empty()) {
        let again = ui.button(say.text(&AGAIN)).clicked();
        let made = list(ui, found, &mut w.seen, say);
        if again {
            w.found = None;
        }
        return made;
    }
    kit::note(ui, &say.text(&HINT));
    let limits = w.limits.get_or_insert_with(|| {
        let targets = Targets::of(snapshot);
        Limits {
            storeys: Rules::of(&targets, 0.0).storeys,
            height: storey_height(snapshot),
            coverage: targets.coverage,
            ratio: targets.ratio,
            depth: 0.0,
        }
    });
    kit::fold(ui, "compare-limits", &say.text(&LIMITS), true, |ui| {
        kit::field(ui, &say.text(&LIMIT_STOREYS), |ui, label| {
            let storeys = kit::number(&mut limits.storeys).range(1..=100).speed(0.1);
            ui.add(storeys).labelled_by(label);
        });
        for (name, value, range, step) in [
            (&LIMIT_HEIGHT, &mut limits.height, 2.0..=10.0, 0.05),
            (&LIMIT_COVERAGE, &mut limits.coverage, 0.0..=1.0, 0.01),
            (&LIMIT_RATIO, &mut limits.ratio, 0.0..=100.0, 0.01),
            (&LIMIT_DEPTH, &mut limits.depth, 0.0..=60.0, 0.1),
        ] {
            kit::field(ui, &say.text(name), |ui, label| {
                ui.add(kit::number(value).range(range).speed(step))
                    .labelled_by(label);
            });
        }
        kit::note(ui, &say.text(&ZERO));
    });
    kit::fold(ui, "compare-weights", &say.text(&WEIGHTS), true, |ui| {
        for (name, value) in [
            (&BY_AREA, &mut w.weights.area),
            (&BY_LIGHT, &mut w.weights.daylight),
            (&BY_COMPACT, &mut w.weights.compact),
            (&BY_SUN, &mut w.weights.sun),
        ] {
            kit::field(ui, &say.text(name), |ui, label| {
                ui.add(egui::Slider::new(value, 0.0..=3.0).step_by(0.5))
                    .labelled_by(label);
            });
        }
    });
    if w.searching.is_some() {
        waiting(ui, say);
        return None;
    }
    // A depth between the least one and none is no depth.
    let sound = w.limits.is_some_and(|l| l.depth <= 0.0 || l.depth >= 5.0);
    if kit::primary(ui, &say.text(&FIND), sound).clicked()
        && let Some(site) = Site::of(snapshot, base)
    {
        w.search(snapshot, site, ui.ctx());
        return None;
    }
    if w.failed {
        kit::note(ui, &say.text(&FAILED));
    }
    if w.found.is_some() {
        kit::note(ui, &say.text(&NOTHING));
    }
    None
}

fn list(ui: &mut Ui, found: &mut Found, seen: &mut usize, say: &Say<'_>) -> Option<Intent> {
    ui.label(say.with(&TRIED, &[("count", found.tried.to_string())]));
    let name = |k: usize, v: &Variant| format!("{} {}", k + 1, say.text(form(v.form)));
    egui::ScrollArea::vertical()
        .id_salt("compare-found")
        .max_height(arc_ui::theme::tokens(ui).metrics.row_height * 10.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (k, (v, kept)) in found.variants.iter_mut().enumerate() {
                let args = [
                    ("name", name(k, v)),
                    ("score", say.number(v.score * 100.0, 0)),
                    ("area", say.number(v.area, 0)),
                    ("storeys", v.storeys.to_string()),
                ];
                let more = [
                    ("footprint", say.number(v.footprint, 0)),
                    ("daylight", say.number(v.daylight * 100.0, 0)),
                    ("envelope", say.number(v.envelope, 2)),
                    ("sun", say.number(v.sun, 1)),
                ];
                let line = ui.checkbox(kept, say.with(&LINE, &args));
                let note = kit::note(ui, &say.with(&LINE_MORE, &more));
                if line.hovered() || line.has_focus() || note.hovered() {
                    *seen = k;
                }
            }
        });
    let chosen: Vec<VariantParams> = found
        .variants
        .iter()
        .enumerate()
        .filter(|(_, (_, kept))| *kept)
        .map(|(k, (v, _))| VariantParams::of(v, name(k, v)))
        .collect();
    let label = if chosen.len() == 1 {
        say.text(&PLACE_ONE)
    } else {
        say.with(&PLACE, &[("count", chosen.len().to_string())])
    };
    kit::note(ui, &say.text(&PLACE_HINT));
    if !kit::primary(ui, &label, !chosen.is_empty()).clicked() {
        return None;
    }
    let variants = serde_json::to_value(chosen).ok()?;
    let intent = Intent::new(MASS_ADD_VARIANTS).with("variants", variants);
    Some(intent.with("set_name", say.text(&SET)))
}
