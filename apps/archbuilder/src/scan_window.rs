//! The window that finds a building in the linked scans: what was found on each storey, to keep or
//! leave out one by one, drawn over the points, and the button that makes it.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::egui::{self, Ui, Vec2};
use arc_ui::{Intent, OverlayColor, ProductOverlay};
use archbuilder_commands::scan_build::{BuildScan, SCAN_BUILD};
use archbuilder_io::scan_build::to_build;
use archbuilder_model::scan_build::{Found, find};
use archbuilder_model::{link, spatial, types, units};

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-scan-title",
};
const NO_SCAN: Message = Message {
    message_id: "ab-scan-none",
};
const HINT: Message = Message {
    message_id: "ab-scan-hint",
};
const FIND: Message = Message {
    message_id: "ab-scan-find",
};
const RUNNING: Message = Message {
    message_id: "ab-scan-running",
};
const NOTHING: Message = Message {
    message_id: "ab-scan-nothing",
};
const FAILED: Message = Message {
    message_id: "ab-scan-failed",
};
const STOREY: Message = Message {
    message_id: "ab-scan-storey",
};
const ALL: Message = Message {
    message_id: "ab-scan-all",
};
const WALL: Message = Message {
    message_id: "ab-scan-wall",
};
const COLUMN: Message = Message {
    message_id: "ab-scan-column",
};
const ROUND: Message = Message {
    message_id: "ab-scan-round",
};
const FLOOR: Message = Message {
    message_id: "ab-scan-floor",
};
const ASSUMED: Message = Message {
    message_id: "ab-scan-assumed",
};
const MAKE: Message = Message {
    message_id: "ab-scan-make",
};
const LIMITS: Message = Message {
    message_id: "ab-scan-limits",
};

/// How long the points of the scans may take to be read.
const PATIENCE: Duration = Duration::from_secs(300);

/// An element that was found.
struct Item {
    storey: usize,
    name: String,
    assumed: bool,
    /// Its outline on the plan.
    ring: Vec<[f64; 2]>,
    kept: bool,
}

struct Result {
    found: Found,
    build: BuildScan,
    /// The walls, then the columns, then the floors.
    items: Vec<Item>,
}

struct Running {
    stop: Arc<AtomicBool>,
    done: Receiver<Option<Found>>,
}

#[derive(Default)]
struct Window {
    open: bool,
    running: Option<Running>,
    failed: bool,
    result: Option<Result>,
    /// The element under the pointer.
    hovered: Option<usize>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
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

/// Finds the building in the scans of `snapshot`; `None` when they cannot be read.
fn work(snapshot: &Snapshot, stop: &AtomicBool) -> Option<Found> {
    let since = std::time::Instant::now();
    let points = loop {
        if stop.load(Ordering::Relaxed) || since.elapsed() > PATIENCE {
            return None;
        }
        if let Some(points) = crate::cloud_view::all_points(snapshot) {
            break points;
        }
        if !crate::cloud_view::is_reading() {
            // It may have ended since the points were asked for.
            break crate::cloud_view::all_points(snapshot)?;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    find(&points, &|| !stop.load(Ordering::Relaxed))
}

impl Window {
    fn start(&mut self, snapshot: &Snapshot, ctx: &egui::Context) {
        let (send, done) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        *self = Self {
            open: true,
            running: Some(Running {
                stop: Arc::clone(&stop),
                done,
            }),
            ..Self::default()
        };
        let (of, ctx) = (snapshot.clone(), ctx.clone());
        std::thread::spawn(move || {
            // The window may have been closed meanwhile.
            let _ = send.send(work(&of, &stop));
            ctx.request_repaint();
        });
    }

    fn follow(&mut self, say: &Say<'_>) {
        let Some(running) = &self.running else {
            return;
        };
        let found = match running.done.try_recv() {
            Ok(found) => found,
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return,
        };
        self.running = None;
        self.failed = found.is_none();
        self.result = found.map(|found| Result {
            items: items(&found, say),
            build: to_build(&found),
            found,
        });
    }
}

/// The corners of the rectangle around `at` with the half sides `half`, turned by `turn`.
fn corners(at: [f64; 2], half: [f64; 2], turn: f64) -> Vec<[f64; 2]> {
    let (sin, cos) = turn.sin_cos();
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .map(|(x, y)| {
            let (x, y) = (x * half[0], y * half[1]);
            [at[0] + x * cos - y * sin, at[1] + x * sin + y * cos]
        })
        .to_vec()
}

fn items(found: &Found, say: &Say<'_>) -> Vec<Item> {
    let cm = |v: f64| say.number(v * 100.0, 1);
    let mut out = Vec::new();
    for w in &found.walls {
        let d = [w.end[0] - w.start[0], w.end[1] - w.start[1]];
        let length = d[0].hypot(d[1]);
        let middle = [(w.start[0] + w.end[0]) / 2.0, (w.start[1] + w.end[1]) / 2.0];
        out.push(Item {
            storey: w.storey,
            name: say.with(
                &WALL,
                &[
                    ("length", say.number(length, 2)),
                    ("thickness", cm(w.thickness)),
                ],
            ),
            assumed: w.assumed,
            ring: corners(middle, [length / 2.0, w.thickness / 2.0], d[1].atan2(d[0])),
            kept: true,
        });
    }
    for c in &found.columns {
        let size = [("width", cm(c.size[0])), ("depth", cm(c.size[1]))];
        out.push(Item {
            storey: c.storey,
            name: say.with(if c.round { &ROUND } else { &COLUMN }, &size),
            assumed: false,
            ring: corners(c.at, c.size.map(|s| s / 2.0), c.rotation),
            kept: true,
        });
    }
    for f in &found.floors {
        let area = archbuilder_model::floor::signed_area(&f.outline).abs();
        out.push(Item {
            storey: f.storey,
            name: say.with(
                &FLOOR,
                &[
                    ("area", say.number(area, 1)),
                    ("thickness", cm(f.thickness)),
                ],
            ),
            assumed: f.assumed,
            ring: f.outline.clone(),
            kept: true,
        });
    }
    out
}

/// What was found, drawn at its storey while the window is open; in a plan that of `storey` only.
pub fn overlays(snapshot: &Snapshot, storey: Option<ObjectId>, plan: bool) -> Vec<ProductOverlay> {
    WINDOW.with_borrow(|w| {
        let Some(result) = w.result.as_ref().filter(|_| w.open) else {
            return Vec::new();
        };
        let level = storey
            .filter(|_| plan)
            .and_then(|id| spatial::get(snapshot, id))
            .map(|s| spatial::storey_elevation(snapshot, &s));
        let mut out = Vec::new();
        for (k, item) in result.items.iter().enumerate().filter(|(_, i)| i.kept) {
            let elevation = result
                .found
                .storeys
                .get(item.storey)
                .map_or(0.0, |s| s.elevation);
            if level.is_some_and(|l| (l - elevation).abs() > 0.5) {
                continue;
            }
            let z = level.unwrap_or(elevation);
            let mut points: Vec<Point3> = item
                .ring
                .iter()
                .map(|p| Point3::new(p[0], p[1], z))
                .collect();
            points.extend(points.first().copied());
            let color = if w.hovered == Some(k) {
                OverlayColor::Selection
            } else {
                OverlayColor::Accent
            };
            out.push(
                ProductOverlay::Path {
                    points,
                    dashed: item.assumed,
                }
                .colored(color),
            );
        }
        out
    })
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
        w.follow(&say);
        let any = spatial::objects(&snapshot, types::LINK)
            .iter()
            .any(|o| link::is_scan(&o.values));
        let (mut made, mut stays) = (None, true);
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-scan"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 17.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    if !any {
                        kit::note(ui, &say.text(&NO_SCAN));
                        return;
                    }
                    kit::note(ui, &say.text(&HINT));
                    if w.running.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(say.text(&RUNNING));
                        });
                        return;
                    }
                    if ui.button(say.text(&FIND)).clicked() {
                        w.start(&snapshot, ui.ctx());
                        return;
                    }
                    if w.failed {
                        kit::note(ui, &say.text(&FAILED));
                    }
                    made = results(ui, w, &say);
                })
            });
        if !stays || made.is_some() {
            *w = Window {
                open: stays && made.is_none(),
                ..Window::default()
            };
        }
        cx.actions.extend(made.map(Action::Intent));
    });
}

/// What was found, by storey; the intent that makes the kept part once it is asked for.
fn results(ui: &mut Ui, w: &mut Window, say: &Say<'_>) -> Option<Intent> {
    let result = w.result.as_mut()?;
    if result.items.is_empty() {
        kit::note(ui, &say.text(&NOTHING));
        return None;
    }
    let mut hovered = None;
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("scan-found")
        .max_height(height * 12.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (k, storey) in result.found.storeys.iter().enumerate() {
                let mut items: Vec<(usize, &mut Item)> = result
                    .items
                    .iter_mut()
                    .enumerate()
                    .filter(|(_, i)| i.storey == k)
                    .collect();
                let args = [
                    ("elevation", say.number(storey.elevation, 2)),
                    ("height", say.number(storey.clear, 2)),
                    ("count", items.len().to_string()),
                ];
                let salt = format!("scan-storey-{k}");
                kit::fold(ui, &salt, &say.with(&STOREY, &args), k == 0, |ui| {
                    let mut all = items.iter().all(|(_, i)| i.kept);
                    if ui.checkbox(&mut all, say.text(&ALL)).changed() {
                        for (_, item) in &mut items {
                            item.kept = all;
                        }
                    }
                    for (k, item) in items {
                        let mark = if item.assumed {
                            format!("{} *", item.name)
                        } else {
                            item.name.clone()
                        };
                        if ui.checkbox(&mut item.kept, mark).hovered() {
                            hovered = Some(k);
                        }
                    }
                });
            }
        });
    w.hovered = hovered;
    if result.items.iter().any(|i| i.assumed) {
        kit::note(ui, &say.text(&ASSUMED));
    }
    kit::note(ui, &say.text(&LIMITS));
    let kept = result.items.iter().filter(|i| i.kept).count();
    let label = say.with(&MAKE, &[("count", kept.to_string())]);
    if !kit::primary(ui, &label, kept > 0).clicked() {
        return None;
    }
    let mut keep = result.items.iter().map(|i| i.kept);
    let mut kept = || keep.next().unwrap_or(false);
    let mut build = result.build.clone();
    build.walls.retain(|_| kept());
    build.columns.retain(|_| kept());
    build.floors.retain(|_| kept());
    let mut intent = Intent::new(SCAN_BUILD);
    if let Ok(serde_json::Value::Object(params)) = serde_json::to_value(build) {
        intent.params = params;
        intent.params.retain(|_, v| !v.is_null());
    }
    Some(intent)
}
