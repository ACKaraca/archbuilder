//! The window of the electrical figures: the light of the rooms, drawn as a map on their floors,
//! with the lamps that would light them, and what the panels draw on each phase. The figures are
//! worked out beside the window, again after every change of the model, and never stored.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::egui::{self, Color32, Sense, Ui, Vec2};
use arc_ui::{Intent, ProductOverlay};
use archbuilder_commands::circuit::CIRCUIT_SET;
use archbuilder_commands::electric::{
    ELECTRIC_SETTINGS, LIGHT_LAYOUT, PANEL_BALANCE, PANEL_PROTECT,
};
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_io::light::{LIGHT_CLEAR_FILE, LIGHT_READ_FILE};
use archbuilder_model::circuit::{self, Board};
use archbuilder_model::electric::{self, LUX_RANGE, Lit, Settings};
use archbuilder_model::protection::{self, Check, Curve, Finding, Protection, Supply};
use archbuilder_model::units;

use crate::performance_window::{Message, Say, blend, plain, squares};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-electric-title",
};
const LIGHT: Message = Message {
    message_id: "ab-electric-light",
};
const PANELS: Message = Message {
    message_id: "ab-electric-panels",
};
const RUNNING: Message = Message {
    message_id: "ab-electric-running",
};
const FAILED: Message = Message {
    message_id: "ab-electric-failed",
};
const NO_ROOMS: Message = Message {
    message_id: "ab-electric-no-rooms",
};
const NO_PANELS: Message = Message {
    message_id: "ab-electric-no-panels",
};
const LEGEND: Message = Message {
    message_id: "ab-electric-legend",
};
const GLARE_LINE: Message = Message {
    message_id: "ab-electric-glare-line",
};
const GLARE_NONE: Message = Message {
    message_id: "ab-electric-glare-none",
};
const LAMP_FILE: Message = Message {
    message_id: "ab-electric-lamp-file",
};
const LAMP_FILE_HINT: Message = Message {
    message_id: "ab-electric-lamp-file-hint",
};
const LAMP_FILE_OFF: Message = Message {
    message_id: "ab-electric-lamp-file-off",
};
const LIT_LINE: Message = Message {
    message_id: "ab-electric-lit-line",
};
const ROOM_LINE: Message = Message {
    message_id: "ab-electric-room-line",
};
const PICK_ROOM: Message = Message {
    message_id: "ab-electric-pick-room",
};
const WANTED: Message = Message {
    message_id: "ab-electric-wanted",
};
const SET: Message = Message {
    message_id: "ab-electric-set",
};
const USUAL: Message = Message {
    message_id: "ab-electric-usual",
};
const LAY_OUT: Message = Message {
    message_id: "ab-electric-lay-out",
};
const LAY_OUT_ALL: Message = Message {
    message_id: "ab-electric-lay-out-all",
};
const LAY_OUT_HINT: Message = Message {
    message_id: "ab-electric-lay-out-hint",
};
const PANEL_LINE: Message = Message {
    message_id: "ab-electric-panel-line",
};
const CONNECTED: Message = Message {
    message_id: "ab-electric-connected",
};
const DEMAND: Message = Message {
    message_id: "ab-electric-demand",
};
const PHASE_LINE: Message = Message {
    message_id: "ab-electric-phase-line",
};
const UNEVEN: Message = Message {
    message_id: "ab-electric-uneven",
};
const MAIN: Message = Message {
    message_id: "ab-electric-main",
};
const NO_MAIN: Message = Message {
    message_id: "ab-electric-no-main",
};
const FED: Message = Message {
    message_id: "ab-electric-fed",
};
const PHASES: Message = Message {
    message_id: "ab-electric-phases",
};
const BALANCE: Message = Message {
    message_id: "ab-electric-balance",
};
const COPY: Message = Message {
    message_id: "ab-electric-copy",
};
const SETTINGS_TITLE: Message = Message {
    message_id: "ab-electric-settings",
};
const KEEP: Message = Message {
    message_id: "ab-electric-keep",
};
const LIMITS_LIGHT: Message = Message {
    message_id: "ab-electric-limits-light",
};
const LIMITS_PANELS: Message = Message {
    message_id: "ab-electric-limits-panels",
};
const PROTECTION: Message = Message {
    message_id: "ab-electric-protection",
};
const CHECK_LINE: Message = Message {
    message_id: "ab-electric-check-line",
};
const CIRCUIT_LINE: Message = Message {
    message_id: "ab-electric-circuit-line",
};
const END_LINE: Message = Message {
    message_id: "ab-electric-end-line",
};
const SELECTIVE_ALL: Message = Message {
    message_id: "ab-electric-selective-all",
};
const SELECTIVE_TO: Message = Message {
    message_id: "ab-electric-selective-to",
};
const SELECTIVE_NOT: Message = Message {
    message_id: "ab-electric-selective-not",
};
const PANEL_SHORT: Message = Message {
    message_id: "ab-electric-panel-short",
};
const SERVICE_WIRE: Message = Message {
    message_id: "ab-electric-service-wire",
};
const ALL_GOOD: Message = Message {
    message_id: "ab-electric-all-good",
};
const ADD_RESIDUAL: Message = Message {
    message_id: "ab-electric-add-residual",
};
const FIT_WIRES: Message = Message {
    message_id: "ab-electric-fit-wires",
};
const OWN_EARTH: Message = Message {
    message_id: "ab-electric-own-earth",
};
const LIMITS_PROTECTION: Message = Message {
    message_id: "ab-electric-limits-protection",
};
const CURVE: Message = Message {
    message_id: "ab-electric-curve",
};
const RESIDUAL: Message = Message {
    message_id: "ab-electric-residual",
};
const NO_DEVICE: Message = Message {
    message_id: "ab-electric-no-device",
};

/// What the check finds, in words.
const FINDINGS: [(Finding, Message); 10] = [
    (
        Finding::Overload,
        Message {
            message_id: "ab-electric-finding-overload",
        },
    ),
    (
        Finding::Conductor,
        Message {
            message_id: "ab-electric-finding-conductor",
        },
    ),
    (
        Finding::Disconnection,
        Message {
            message_id: "ab-electric-finding-disconnection",
        },
    ),
    (
        Finding::Energy,
        Message {
            message_id: "ab-electric-finding-energy",
        },
    ),
    (
        Finding::Residual,
        Message {
            message_id: "ab-electric-finding-residual",
        },
    ),
    (
        Finding::Selectivity,
        Message {
            message_id: "ab-electric-finding-selectivity",
        },
    ),
    (
        Finding::ResidualSelectivity,
        Message {
            message_id: "ab-electric-finding-residual-selectivity",
        },
    ),
    (
        Finding::Drop,
        Message {
            message_id: "ab-electric-finding-drop",
        },
    ),
    (
        Finding::Service,
        Message {
            message_id: "ab-electric-finding-service",
        },
    ),
    (
        Finding::Main,
        Message {
            message_id: "ab-electric-finding-main",
        },
    ),
];
/// The names of the classes of load, in their order.
const CLASSES: [Message; 4] = [
    Message {
        message_id: "ab-electric-lighting",
    },
    Message {
        message_id: "ab-electric-sockets",
    },
    Message {
        message_id: "ab-electric-machines",
    },
    Message {
        message_id: "ab-electric-other",
    },
];

/// A number of the settings: its parameter, its name, its range and its place.
type Setting = (
    &'static str,
    Message,
    (f64, f64),
    fn(&mut Settings) -> &mut f64,
);

const SETTINGS: [Setting; 7] = [
    (
        "lighting",
        Message {
            message_id: "ab-electric-share-lighting",
        },
        (0.0, 1.0),
        |s| &mut s.lighting,
    ),
    (
        "sockets",
        Message {
            message_id: "ab-electric-share-sockets",
        },
        (0.0, 1.0),
        |s| &mut s.sockets,
    ),
    (
        "machines",
        Message {
            message_id: "ab-electric-share-machines",
        },
        (0.0, 1.0),
        |s| &mut s.machines,
    ),
    (
        "other",
        Message {
            message_id: "ab-electric-share-other",
        },
        (0.0, 1.0),
        |s| &mut s.other,
    ),
    (
        "reserve",
        Message {
            message_id: "ab-electric-reserve",
        },
        (0.0, 1.0),
        |s| &mut s.reserve,
    ),
    (
        "upkeep",
        Message {
            message_id: "ab-electric-upkeep",
        },
        (0.1, 1.0),
        |s| &mut s.upkeep,
    ),
    (
        "desk",
        Message {
            message_id: "ab-electric-desk",
        },
        (0.0, 2.0),
        |s| &mut s.desk,
    ),
];

const SUPPLY: [Setting; 5] = [
    (
        "transformer",
        Message {
            message_id: "ab-electric-transformer",
        },
        Supply::RANGES[0],
        |s| &mut s.supply.transformer,
    ),
    (
        "impedance",
        Message {
            message_id: "ab-electric-impedance",
        },
        Supply::RANGES[1],
        |s| &mut s.supply.impedance,
    ),
    (
        "service_length",
        Message {
            message_id: "ab-electric-service-length",
        },
        Supply::RANGES[2],
        |s| &mut s.supply.length,
    ),
    (
        "service_wire",
        Message {
            message_id: "ab-electric-service-wire-size",
        },
        Supply::RANGES[3],
        |s| &mut s.supply.wire,
    ),
    (
        "earth",
        Message {
            message_id: "ab-electric-earth",
        },
        Supply::RANGES[4],
        |s| &mut s.supply.earth,
    ),
];

/// The light where the colors of the map change, in lux, with their colors.
const COLORS: [(f64, [u8; 3]); 6] = [
    (0.0, [52, 60, 120]),
    (100.0, [52, 120, 170]),
    (200.0, [70, 165, 110]),
    (300.0, [190, 195, 75]),
    (500.0, [250, 205, 80]),
    (1000.0, [255, 245, 215]),
];

struct Outcome {
    of: Snapshot,
    /// The rooms, the panels and the check of their breakers; `None` when the work broke off.
    figures: Option<(Vec<Lit>, Vec<Board>, Protection)>,
}

struct Running {
    of: Snapshot,
    /// Set when the figures are no longer wanted.
    stop: Arc<AtomicBool>,
    done: Receiver<Outcome>,
}

/// What the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Light,
    Panels,
    Protection,
}

struct Window {
    open: bool,
    page: Page,
    /// The circuit whose check is shown.
    circuit: Option<ObjectId>,
    running: Option<Running>,
    outcome: Option<Outcome>,
    /// The map of the storey it was drawn for.
    drawn: Option<(Option<ObjectId>, Vec<ProductOverlay>)>,
    /// The panel whose figures are shown.
    board: Option<ObjectId>,
    /// The room the field for the light wanted is for, and its value.
    wanted: Option<(ObjectId, f64)>,
    /// The settings of the project, and those in the fields.
    kept: Option<Settings>,
    edited: Settings,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window {
        open: false,
        page: Page::Light,
        circuit: None,
        running: None,
        outcome: None,
        drawn: None,
        board: None,
        wanted: None,
        kept: None,
        edited: Settings::default(),
    });
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// The map of the light in the rooms of `storey`, of all without one, while the window shows it
/// and the figures are those of `snapshot`.
pub fn overlays(snapshot: &Snapshot, storey: Option<ObjectId>) -> Vec<ProductOverlay> {
    WINDOW.with_borrow_mut(|w| {
        let current = w
            .outcome
            .as_ref()
            .filter(|o| w.open && w.page == Page::Light && o.of.ptr_eq(snapshot));
        let Some((rooms, ..)) = current.and_then(|o| o.figures.as_ref()) else {
            return Vec::new();
        };
        if let Some((of, map)) = &w.drawn
            && *of == storey
        {
            return map.clone();
        }
        let mut out = Vec::new();
        for room in rooms {
            // A room without a lamp is dark all over: no map says more than the list.
            if room.lamps > 0 && (storey.is_none() || Some(room.storey) == storey) {
                squares(
                    (&room.points, room.step, room.level),
                    // Ten lux are no difference to the eye.
                    &|v| blend(&COLORS, (v / 10.0).round() * 10.0),
                    &mut out,
                );
            }
        }
        w.drawn = Some((storey, out.clone()));
        out
    })
}

impl Window {
    /// Takes finished figures, and starts new ones when the last are of another model.
    fn follow(&mut self, snapshot: &Snapshot, ctx: &egui::Context) {
        if let Some(running) = &self.running {
            if !running.of.ptr_eq(snapshot) {
                running.stop.store(true, Ordering::Relaxed);
            }
            match running.done.try_recv() {
                Ok(outcome) => self.outcome = Some(outcome),
                // The work broke off: say so, and do not start it again on the same model.
                Err(TryRecvError::Disconnected) => {
                    self.outcome = Some(Outcome {
                        of: running.of.clone(),
                        figures: None,
                    });
                }
                Err(TryRecvError::Empty) => return,
            }
            self.running = None;
            self.drawn = None;
        }
        if self.outcome.as_ref().is_some_and(|o| o.of.ptr_eq(snapshot)) {
            return;
        }
        let (send, done) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(Running {
            of: snapshot.clone(),
            stop: Arc::clone(&stop),
            done,
        });
        let (of, ctx) = (snapshot.clone(), ctx.clone());
        std::thread::spawn(move || {
            let go_on = || !stop.load(Ordering::Relaxed);
            let rooms = electric::rooms(&of, &Settings::of(&of), &go_on);
            let figures = Some((rooms, circuit::boards(&of), protection::of(&of)));
            // The window may have been closed meanwhile.
            let _ = send.send(Outcome { of, figures });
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
        let selected: Vec<ObjectId> = cx
            .view
            .as_ref()
            .map_or_else(Vec::new, |v| v.selection().to_vec());
        let mut started = Vec::new();
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-electric"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 14.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut w.page, Page::Light, say.text(&LIGHT));
                    ui.selectable_value(&mut w.page, Page::Panels, say.text(&PANELS));
                    ui.selectable_value(&mut w.page, Page::Protection, say.text(&PROTECTION));
                });
                w.follow(&snapshot, ui.ctx());
                let settings = Settings::of(&snapshot);
                body(ui, w, (&settings, &selected), &say, &mut started);
                kit::fold(
                    ui,
                    "electric-settings",
                    &say.text(&SETTINGS_TITLE),
                    false,
                    |ui| edit(ui, w, &settings, &say, &mut started),
                );
                kit::note(
                    ui,
                    &say.text(match w.page {
                        Page::Light => &LIMITS_LIGHT,
                        Page::Panels => &LIMITS_PANELS,
                        Page::Protection => &LIMITS_PROTECTION,
                    }),
                );
            });
        if !stays {
            w.close();
        }
        cx.actions.extend(started.into_iter().map(Action::Start));
    });
}

fn body(
    ui: &mut Ui,
    w: &mut Window,
    (settings, selected): (&Settings, &[ObjectId]),
    say: &Say<'_>,
    started: &mut Vec<Intent>,
) {
    if w.running.is_some() {
        kit::note(ui, &say.text(&RUNNING));
        return;
    }
    let Some(outcome) = w.outcome.take() else {
        return;
    };
    let rows = match &outcome.figures {
        None => {
            kit::note(ui, &say.text(&FAILED));
            Vec::new()
        }
        Some((_, boards, _)) if w.page != Page::Light && boards.is_empty() => {
            kit::note(ui, &say.text(&NO_PANELS));
            Vec::new()
        }
        Some((rooms, ..)) if w.page == Page::Light && rooms.is_empty() => {
            kit::note(ui, &say.text(&NO_ROOMS));
            Vec::new()
        }
        Some((rooms, boards, found)) => match w.page {
            Page::Light => light(ui, w, (rooms, selected), settings, (say, started)),
            Page::Panels => panels(ui, w, boards, settings, (say, started)),
            Page::Protection => protect(ui, w, found, (say, started)),
        },
    };
    w.outcome = Some(outcome);
    if !rows.is_empty() && ui.button(say.text(&COPY)).clicked() {
        let lines: Vec<String> = rows.iter().map(|r| r.join("\t")).collect();
        ui.ctx().copy_text(lines.join("\n"));
    }
}

/// The texts and the commands started.
type Out<'a> = (&'a Say<'a>, &'a mut Vec<Intent>);

fn select(id: ObjectId) -> Intent {
    Intent::new(OBJECT_SELECT).with("objects", vec![id.to_string()])
}

fn light(
    ui: &mut Ui,
    w: &mut Window,
    (rooms, selected): (&[Lit], &[ObjectId]),
    settings: &Settings,
    (say, started): Out<'_>,
) -> Vec<Vec<String>> {
    kit::muted(ui, say.text(&LEGEND));
    ui.horizontal(|ui| {
        let m = arc_ui::theme::tokens(ui).metrics;
        for (lux, [r, g, b]) in COLORS {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(m.icon * 0.75), Sense::hover());
            ui.painter()
                .rect_filled(rect, m.radius_small, Color32::from_rgb(r, g, b));
            ui.label(say.number(lux, 0));
        }
    });
    let t = arc_ui::theme::tokens(ui);
    egui::ScrollArea::vertical()
        .id_salt("electric-rooms")
        .max_height(t.metrics.row_height * 6.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for r in rooms {
                let numbers = [
                    ("average", say.number(r.average, 0)),
                    ("wanted", say.number(r.wanted, 0)),
                    ("lamps", r.lamps.to_string()),
                ];
                let note = say.with(&LIT_LINE, &numbers);
                let bad = !r.enough() || r.dazzles();
                let row = kit::Row {
                    label: &r.name,
                    icon: Some(if bad { "warnings" } else { "check" }),
                    tint: bad.then_some(t.colors.warning),
                    note: &note,
                    selected: selected.contains(&r.room),
                    ..kit::Row::default()
                };
                if kit::row(ui, &row, |_| {}).clicked() {
                    started.push(select(r.room));
                }
            }
        });
    match rooms.iter().find(|r| selected.contains(&r.room)) {
        Some(room) => one_room(ui, w, room, settings, (say, started)),
        None => {
            kit::note(ui, &say.text(&PICK_ROOM));
        }
    }
    // The commands say so when no lamp is among the selected objects.
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                !selected.is_empty(),
                egui::Button::new(say.text(&LAMP_FILE)),
            )
            .on_hover_text(say.text(&LAMP_FILE_HINT))
            .clicked()
        {
            started.push(Intent::new(LIGHT_READ_FILE));
        }
        if ui
            .add_enabled(
                !selected.is_empty(),
                egui::Button::new(say.text(&LAMP_FILE_OFF)),
            )
            .clicked()
        {
            started.push(Intent::new(LIGHT_CLEAR_FILE));
        }
    });
    let dark: Vec<String> = rooms
        .iter()
        .filter(|r| !r.enough())
        .map(|r| r.room.to_string())
        .collect();
    let all = say.with(&LAY_OUT_ALL, &[("count", dark.len().to_string())]);
    if ui
        .add_enabled(!dark.is_empty(), egui::Button::new(all))
        .on_hover_text(say.text(&LAY_OUT_HINT))
        .clicked()
    {
        started.push(Intent::new(LIGHT_LAYOUT).with("rooms", dark));
    }
    rooms
        .iter()
        .map(|r| {
            vec![
                r.name.clone(),
                plain(r.wanted, 0, say),
                plain(r.average, 0, say),
                plain(r.least, 0, say),
                r.lamps.to_string(),
                plain(r.load, 0, say),
                r.glare.map(|g| plain(g, 1, say)).unwrap_or_default(),
            ]
        })
        .collect()
}

/// The figures of the chosen room, the light it wants and its lamps.
fn one_room(ui: &mut Ui, w: &mut Window, room: &Lit, settings: &Settings, (say, started): Out<'_>) {
    let density = if room.area > 0.0 {
        room.load / room.area
    } else {
        0.0
    };
    let numbers = [
        ("least", say.number(room.least, 0)),
        ("even", say.number(room.evenness(), 2)),
        ("load", say.number(density, 1)),
    ];
    kit::muted(ui, say.with(&ROOM_LINE, &numbers));
    let glare = room.glare.map_or_else(
        || say.text(&GLARE_NONE),
        |g| {
            let numbers = [
                ("value", say.number(g, 0)),
                ("limit", say.number(room.bearable, 0)),
            ];
            say.with(&GLARE_LINE, &numbers)
        },
    );
    if room.dazzles() {
        kit::note(ui, &glare);
    } else {
        kit::muted(ui, glare);
    }
    let mut lux = w
        .wanted
        .filter(|(id, _)| *id == room.room)
        .map_or(room.wanted, |(_, lux)| lux);
    kit::field(ui, &say.text(&WANTED), |ui, label| {
        ui.add(
            egui::DragValue::new(&mut lux)
                .speed(5.0)
                .range(LUX_RANGE.0..=LUX_RANGE.1)
                .max_decimals(0)
                .suffix(" lx"),
        )
        .labelled_by(label);
    });
    w.wanted = Some((room.room, lux));
    let id = room.room.to_string();
    ui.horizontal_wrapped(|ui| {
        let changed = (lux - room.wanted).abs() > 0.5;
        if ui
            .add_enabled(changed, egui::Button::new(say.text(&SET)))
            .clicked()
        {
            started.push(
                Intent::new(ELECTRIC_SETTINGS)
                    .with("rooms", vec![id.clone()])
                    .with("lux", lux),
            );
        }
        let own = settings.rooms.contains_key(&id);
        if ui
            .add_enabled(own, egui::Button::new(say.text(&USUAL)))
            .clicked()
        {
            w.wanted = None;
            started.push(
                Intent::new(ELECTRIC_SETTINGS)
                    .with("rooms", vec![id.clone()])
                    .with("lux", 0.0),
            );
        }
        if kit::primary(ui, &say.text(&LAY_OUT), !room.enough() && !changed)
            .on_hover_text(say.text(&LAY_OUT_HINT))
            .clicked()
        {
            started.push(Intent::new(LIGHT_LAYOUT).with("rooms", vec![id]));
        }
    });
}

fn panels(
    ui: &mut Ui,
    w: &mut Window,
    boards: &[Board],
    settings: &Settings,
    (say, started): Out<'_>,
) -> Vec<Vec<String>> {
    if boards.iter().all(|b| b.id != w.board) {
        w.board = boards.first().and_then(|b| b.id);
    }
    let height = arc_ui::theme::tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("electric-panels")
        .max_height(height * 4.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for b in boards {
                let numbers = [
                    ("demand", say.number(b.demand / 1000.0, 1)),
                    ("current", say.number(b.amperes, 0)),
                ];
                let note = say.with(&PANEL_LINE, &numbers);
                let row = kit::Row {
                    label: &b.name,
                    note: &note,
                    selected: b.id == w.board,
                    ..kit::Row::default()
                };
                if kit::row(ui, &row, |_| {}).clicked() {
                    w.board = b.id;
                    started.extend(b.id.map(select));
                }
            }
        });
    if let Some(board) = boards.iter().find(|b| b.id == w.board) {
        one_panel(ui, board, settings, (say, started));
    }
    boards
        .iter()
        .map(|b| {
            let mut row = vec![b.name.clone()];
            row.extend(b.connected.map(|v| plain(v, 0, say)));
            row.push(plain(b.demand, 0, say));
            row.extend(b.phases.map(|v| plain(v, 0, say)));
            row.push(plain(b.amperes, 1, say));
            row.push(b.main.map_or_else(String::new, |v| plain(v, 0, say)));
            row
        })
        .collect()
}

/// The figures of one panel: by class, by phase and its main breaker.
fn one_panel(ui: &mut Ui, board: &Board, settings: &Settings, (say, started): Out<'_>) {
    let Some(id) = board.id else {
        return;
    };
    for ((name, load), share) in CLASSES.iter().zip(board.connected).zip(settings.shares()) {
        if load > 0.0 {
            let numbers = [
                ("name", say.text(name)),
                ("load", say.number(load, 0)),
                ("share", say.number(share * 100.0, 0)),
            ];
            kit::muted(ui, say.with(&CONNECTED, &numbers));
        }
    }
    let numbers = [
        ("load", say.number(board.va(), 0)),
        ("demand", say.number(board.demand, 0)),
    ];
    kit::line(ui, say.with(&DEMAND, &numbers));
    let most = board.phases.iter().fold(1.0, |a: f64, b| a.max(*b));
    let shown = if board.three { 3 } else { 1 };
    for (name, load) in ["L1", "L2", "L3"].iter().zip(board.phases).take(shown) {
        let numbers = [
            ("phase", (*name).to_owned()),
            ("load", say.number(load, 0)),
            ("current", say.number(load / board.volts, 1)),
        ];
        #[expect(clippy::cast_possible_truncation, reason = "a share for the screen")]
        let bar = egui::ProgressBar::new((load / most) as f32);
        ui.add(bar.text(say.with(&PHASE_LINE, &numbers)));
    }
    if board.three {
        let value = say.number(board.uneven() * 100.0, 0);
        kit::muted(ui, say.with(&UNEVEN, &[("value", value)]));
    }
    kit::line(
        ui,
        board.main.map_or_else(
            || say.text(&NO_MAIN),
            |a| say.with(&MAIN, &[("value", say.number(a, 0))]),
        ),
    );
    if board.fed_by.is_some() {
        kit::muted(ui, say.text(&FED));
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(say.text(&PHASES));
        for (count, three) in [(1_u32, false), (3, true)] {
            if ui.radio(board.three == three, count.to_string()).clicked() && board.three != three {
                started.push(
                    Intent::new(ELECTRIC_SETTINGS)
                        .with("panels", vec![id.to_string()])
                        .with("phases", count),
                );
            }
        }
        if ui
            .add_enabled(
                board.three && board.uneven() > 0.01,
                egui::Button::new(say.text(&BALANCE)),
            )
            .clicked()
        {
            started.push(Intent::new(PANEL_BALANCE).with("panel", id.to_string()));
        }
    });
}

/// The check of the breakers: the circuits with something wrong first, and the chosen one.
fn protect(
    ui: &mut Ui,
    w: &mut Window,
    found: &Protection,
    (say, started): Out<'_>,
) -> Vec<Vec<String>> {
    let t = arc_ui::theme::tokens(ui);
    let kilo = |v: f64| say.number(v / 1000.0, 1);
    for p in &found.panels {
        let numbers = [
            ("name", p.name.clone()),
            ("current", kilo(p.most)),
            (
                "breaking",
                p.breaking
                    .map_or_else(|| "> 100".to_owned(), |b| say.number(b, 0)),
            ),
            ("drop", say.number(p.drop, 1)),
        ];
        ui.add(egui::Label::new(say.with(&PANEL_SHORT, &numbers)).wrap());
        for finding in &p.findings {
            kit::note(ui, &words(*finding, say));
        }
        if let Some(wire) = p.service.filter(|_| p.findings.contains(&Finding::Service)) {
            let value = say.number(wire, 0);
            kit::muted(ui, say.with(&SERVICE_WIRE, &[("value", value)]));
        }
    }
    let mut order: Vec<&Check> = found.circuits.iter().collect();
    order.sort_by_key(|c| c.findings.is_empty());
    egui::ScrollArea::vertical()
        .id_salt("electric-protection")
        .max_height(t.metrics.row_height * 7.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for c in order {
                let numbers = [
                    ("breaker", c.breaker.clone()),
                    ("count", c.findings.len().to_string()),
                ];
                let note = say.with(&CHECK_LINE, &numbers);
                let bad = !c.findings.is_empty();
                let row = kit::Row {
                    label: &c.name,
                    icon: Some(if bad { "warnings" } else { "check" }),
                    tint: bad.then_some(t.colors.warning),
                    note: &note,
                    selected: w.circuit == Some(c.id),
                    ..kit::Row::default()
                };
                if kit::row(ui, &row, |_| {}).clicked() {
                    w.circuit = Some(c.id);
                    started.push(select(c.panel));
                }
            }
        });
    if let Some(c) = found.circuits.iter().find(|c| Some(c.id) == w.circuit) {
        one_circuit(ui, c, (say, started));
    }
    let needs = |f: &[Finding]| {
        found
            .circuits
            .iter()
            .any(|c| c.findings.iter().any(|x| f.contains(x)))
    };
    ui.horizontal_wrapped(|ui| {
        for (name, key, on) in [
            (&ADD_RESIDUAL, "residual", needs(&[Finding::Residual])),
            (&FIT_WIRES, "wires", needs(&CONDUCTOR)),
        ] {
            if ui
                .add_enabled(on, egui::Button::new(say.text(name)))
                .clicked()
            {
                started.push(Intent::new(PANEL_PROTECT).with(key, true));
            }
        }
    });
    found
        .circuits
        .iter()
        .map(|c| {
            vec![
                c.name.clone(),
                c.breaker.clone(),
                plain(c.residual, 0, say),
                plain(c.least, 0, say),
                plain(c.opens, 0, say),
                plain(c.drop, 2, say),
                c.findings
                    .iter()
                    .map(|f| words(*f, say))
                    .collect::<Vec<_>>()
                    .join("; "),
            ]
        })
        .collect()
}

/// What a larger conductor puts right.
const CONDUCTOR: [Finding; 4] = [
    Finding::Conductor,
    Finding::Disconnection,
    Finding::Energy,
    Finding::Drop,
];

fn words(finding: Finding, say: &Say<'_>) -> String {
    FINDINGS
        .iter()
        .find(|(f, _)| *f == finding)
        .map_or_else(String::new, |(_, m)| say.text(m))
}

/// The check of the chosen circuit, its curve and its device for residual current.
fn one_circuit(ui: &mut Ui, c: &Check, (say, started): Out<'_>) {
    let numbers = [
        ("least", say.number(c.least, 0)),
        ("opens", say.number(c.opens, 0)),
        ("drop", say.number(c.drop, 1)),
    ];
    kit::muted(ui, say.with(&END_LINE, &numbers));
    // The finding says it with its reason.
    if !c.findings.contains(&Finding::Selectivity) {
        let text = match c.selective {
            None => say.text(&SELECTIVE_ALL),
            Some(to) if to > 0.0 => say.with(&SELECTIVE_TO, &[("value", say.number(to, 0))]),
            Some(_) => say.text(&SELECTIVE_NOT),
        };
        kit::muted(ui, text);
    }
    if c.findings.is_empty() {
        kit::muted(ui, say.text(&ALL_GOOD));
    }
    for finding in &c.findings {
        kit::note(ui, &words(*finding, say));
    }
    if let Some(wire) = c
        .wire
        .filter(|_| c.findings.iter().any(|f| CONDUCTOR.contains(f)))
    {
        let value = say.number(wire, 1);
        kit::muted(ui, say.with(&CIRCUIT_LINE, &[("value", value)]));
    }
    let set = || Intent::new(CIRCUIT_SET).with("circuit", c.id.to_string());
    ui.horizontal_wrapped(|ui| {
        ui.label(say.text(&CURVE));
        for curve in Curve::ALL {
            let on = c.breaker.starts_with(curve.name());
            if ui.radio(on, curve.name()).clicked() && !on {
                started.push(set().with("curve", curve.name()));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(say.text(&RESIDUAL));
        for value in [0.0, 30.0, 100.0, 300.0] {
            let on = (c.residual - value).abs() < 0.5;
            let text = if value > 0.0 {
                say.number(value, 0)
            } else {
                say.text(&NO_DEVICE)
            };
            if ui.radio(on, text).clicked() && !on {
                started.push(set().with("residual", value));
            }
        }
    });
}

fn edit(ui: &mut Ui, w: &mut Window, kept: &Settings, say: &Say<'_>, started: &mut Vec<Intent>) {
    // The settings changed elsewhere, or were undone: the fields follow.
    if w.kept.as_ref() != Some(kept) {
        w.kept = Some(kept.clone());
        w.edited = kept.clone();
    }
    let fields: &[Setting] = if w.page == Page::Protection {
        &SUPPLY
    } else {
        &SETTINGS
    };
    for (_, name, (low, high), of) in fields {
        kit::field(ui, &say.text(name), |ui, label| {
            ui.add(
                egui::DragValue::new(of(&mut w.edited))
                    .speed(if *high > 2.0 { 1.0 } else { 0.01 })
                    .range(*low..=*high),
            )
            .labelled_by(label);
        });
    }
    if w.page == Page::Protection {
        ui.checkbox(&mut w.edited.supply.own_earth, say.text(&OWN_EARTH));
    }
    if kit::primary(ui, &say.text(&KEEP), w.edited != *kept).clicked() {
        let mut intent = Intent::new(ELECTRIC_SETTINGS);
        let (mut new, mut old) = (w.edited.clone(), kept.clone());
        if new.supply.own_earth != old.supply.own_earth {
            intent = intent.with("own_earth", new.supply.own_earth);
        }
        for (key, _, _, of) in SETTINGS.iter().chain(&SUPPLY) {
            let value = *of(&mut new);
            if (value - *of(&mut old)).abs() > 0.0 {
                intent = intent.with(key, value);
            }
        }
        started.push(intent);
    }
}
