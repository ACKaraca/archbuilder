//! The window of the floor heating: the pipes in the floor of a room, drawn with their circuits and
//! compared with the heat the room loses.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Color32, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use archbuilder_commands::floor_heating::SET_HEATING;
use archbuilder_model::floor_heating::{
    self, DROP_RANGE, Heating, LONGEST_RANGE, Laid, MARGIN_RANGE, MOST_LOSS, PIPE_RANGE,
    SPACING_RANGE, WARMEST, WATER_RANGE,
};
use archbuilder_model::types::ROOM;
use archbuilder_model::{loads, room, spatial, targets, tiling, units};

use crate::performance_window::{Message, Say, plain, tall};
use crate::properties::kit;
use crate::tiling_window::length;

const TITLE: Message = Message {
    message_id: "ab-heating-title",
};
const NO_ROOM: Message = Message {
    message_id: "ab-heating-no-room",
};
const SPACING: Message = Message {
    message_id: "ab-heating-spacing",
};
const MARGIN: Message = Message {
    message_id: "ab-heating-margin",
};
const PIPE: Message = Message {
    message_id: "ab-heating-pipe",
};
const WATER: Message = Message {
    message_id: "ab-heating-water",
};
const DROP: Message = Message {
    message_id: "ab-heating-drop",
};
const COVER: Message = Message {
    message_id: "ab-heating-cover",
};
const LONGEST: Message = Message {
    message_id: "ab-heating-longest",
};
const HINT: Message = Message {
    message_id: "ab-heating-hint",
};
const NOTHING: Message = Message {
    message_id: "ab-heating-nothing",
};
const TOTAL: Message = Message {
    message_id: "ab-heating-total",
};
const ENOUGH: Message = Message {
    message_id: "ab-heating-enough",
};
const SHORT: Message = Message {
    message_id: "ab-heating-short",
};
const HOT: Message = Message {
    message_id: "ab-heating-hot",
};
const CIRCUIT: Message = Message {
    message_id: "ab-heating-circuit",
};
const LOSS: Message = Message {
    message_id: "ab-heating-loss",
};
const COPY: Message = Message {
    message_id: "ab-heating-copy",
};
const APPLY: Message = Message {
    message_id: "ab-heating-apply",
};
const REMOVE: Message = Message {
    message_id: "ab-heating-remove",
};
const COVERS: [(f64, Message); 4] = [
    (
        0.01,
        Message {
            message_id: "ab-heating-cover-tiles",
        },
    ),
    (
        0.05,
        Message {
            message_id: "ab-heating-cover-thin",
        },
    ),
    (
        0.1,
        Message {
            message_id: "ab-heating-cover-parquet",
        },
    ),
    (
        0.15,
        Message {
            message_id: "ab-heating-cover-carpet",
        },
    ),
];

/// What a document has, read once for each state of it.
struct Read {
    snapshot: Snapshot,
    rooms: Vec<(ObjectId, String)>,
    loads: Vec<loads::Load>,
}

/// What the typed heating makes of the floor.
struct Derived {
    room: ObjectId,
    of: Heating,
    loops: Vec<Vec<[f64; 2]>>,
    laid: Option<Laid>,
}

struct Window {
    open: bool,
    read: Option<Read>,
    room: Option<ObjectId>,
    /// The room selected in the view the last time, so that another choice in the window stays.
    selected: Option<ObjectId>,
    typed: Option<Heating>,
    derived: Option<Derived>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        open: false,
        read: None,
        room: None,
        selected: None,
        typed: None,
        derived: None,
    }) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.read = None;
        w.derived = None;
        w.selected = None;
    });
}

impl Window {
    fn read(&mut self, snapshot: &Snapshot, selected: Option<ObjectId>) {
        let same = |r: &Read| r.snapshot.ptr_eq(snapshot);
        if !self.read.as_ref().is_some_and(same) {
            let mut rooms: Vec<(ObjectId, String)> = spatial::objects(snapshot, ROOM)
                .iter()
                .map(|o| (o.id, targets::room_name(snapshot, o.id)))
                .collect();
            rooms.sort_by(|a, b| archbuilder_model::schedule::natural(&a.1, &b.1));
            self.read = Some(Read {
                snapshot: snapshot.clone(),
                rooms,
                loads: loads::of(snapshot, &loads::Design::default()),
            });
            self.derived = None;
        }
        if selected.is_some() && selected != self.selected {
            self.room = selected;
            self.typed = None;
        }
        self.selected = selected;
        let rooms = self.read.as_ref().map_or(&[][..], |r| &r.rooms);
        if !rooms.iter().any(|(id, _)| Some(*id) == self.room) {
            self.room = rooms.first().map(|(id, _)| *id);
            self.typed = None;
        }
        if self.typed.is_none() {
            self.typed = Some(self.kept().unwrap_or_default());
        }
    }

    fn kept(&self) -> Option<Heating> {
        let read = self.read.as_ref()?;
        Heating::of(&*spatial::get(&read.snapshot, self.room?)?)
    }

    /// The heat the room loses, in watts.
    fn need(&self) -> Option<f64> {
        let loads = &self.read.as_ref()?.loads;
        Some(loads.iter().find(|l| l.room == self.room)?.heating)
    }

    fn derive(&mut self) {
        let (Some(read), Some(id), Some(typed)) = (&self.read, self.room, &self.typed) else {
            return;
        };
        let same = |d: &Derived| d.room == id && d.of == *typed;
        if self.derived.as_ref().is_some_and(same) {
            return;
        }
        let sheet = spatial::get(&read.snapshot, id)
            .and_then(|o| o.header.owner)
            .and_then(|s| {
                let all = room::of_storey(&read.snapshot, s);
                tiling::floor_sheet(all.iter().find(|e| e.id == id)?)
            });
        let warm = loads::spaces(&read.snapshot)
            .get(&id)
            .map_or(loads::Space::default().heating, |(_, s)| s.heating);
        self.derived = Some(Derived {
            room: id,
            laid: sheet
                .as_ref()
                .and_then(|s| floor_heating::lay(&s.loops, s.angle, typed, warm)),
            of: typed.clone(),
            loops: sheet.map(|s| s.loops).unwrap_or_default(),
        });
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
            w.open = false;
            return;
        };
        let selected = cx.view.as_ref().and_then(|v| {
            let is = |id: &ObjectId| spatial::type_of(&snapshot, *id).as_deref() == Some(ROOM);
            v.selection().iter().copied().find(is)
        });
        w.read(&snapshot, selected);
        w.derive();
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-floor-heating"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    if w.room.is_none() {
                        kit::note(ui, &say.text(&NO_ROOM));
                    } else {
                        form(ui, w, &say);
                        drawing(ui, w, &say);
                        results(ui, w, &say);
                        made = buttons(ui, w, &say);
                    }
                });
            });
        w.open = stays;
        cx.actions.extend(made.map(Action::Intent));
    });
}

fn form(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let mut room = w.room;
    let rooms = w.read.as_ref().map_or(&[][..], |r| &r.rooms);
    let shown = rooms.iter().find(|(id, _)| Some(*id) == room);
    kit::combo("heating-room")
        .selected_text(shown.map(|(_, name)| name.clone()).unwrap_or_default())
        .show_ui(ui, |ui| {
            for (id, name) in rooms {
                ui.selectable_value(&mut room, Some(*id), name);
            }
        });
    if room != w.room {
        w.room = room;
        w.typed = None;
        return;
    }
    let Some(h) = &mut w.typed else {
        return;
    };
    length(
        ui,
        &say.text(&SPACING),
        &mut h.spacing,
        SPACING_RANGE,
        100.0,
    );
    length(ui, &say.text(&MARGIN), &mut h.margin, MARGIN_RANGE, 100.0);
    length(ui, &say.text(&PIPE), &mut h.pipe, PIPE_RANGE, 1000.0);
    length(ui, &say.text(&WATER), &mut h.water, WATER_RANGE, 1.0);
    length(ui, &say.text(&DROP), &mut h.drop, DROP_RANGE, 1.0);
    length(ui, &say.text(&LONGEST), &mut h.longest, LONGEST_RANGE, 1.0);
    kit::field(ui, &say.text(&COVER), |ui, _| {
        let off = |v: f64| (v - h.cover).abs();
        let now = COVERS.iter().min_by(|a, b| off(a.0).total_cmp(&off(b.0)));
        kit::combo("heating-cover")
            .selected_text(now.map(|(_, m)| say.text(m)).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (value, message) in &COVERS {
                    ui.selectable_value(&mut h.cover, *value, say.text(message));
                }
            });
    });
}

/// The colors that tell circuits apart.
fn color(k: usize) -> Color32 {
    const COLORS: [Color32; 6] = [
        Color32::from_rgb(214, 73, 51),
        Color32::from_rgb(45, 125, 210),
        Color32::from_rgb(226, 149, 30),
        Color32::from_rgb(55, 155, 95),
        Color32::from_rgb(150, 85, 190),
        Color32::from_rgb(20, 155, 165),
    ];
    COLORS[k % COLORS.len()]
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a drawing a few meters wide on a screen"
)]
fn drawing(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let Some(d) = &w.derived else {
        return;
    };
    let t = arc_ui::theme::tokens(ui);
    let size = vec2(ui.available_width(), t.metrics.row_height * 9.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, say.text(&HINT)));
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 4.0, t.colors.field);
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in d.loops.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if lo[0] > hi[0] {
        return;
    }
    let area = rect.shrink(12.0);
    let scale = (f64::from(area.width()) / (hi[0] - lo[0]).max(0.01))
        .min(f64::from(area.height()) / (hi[1] - lo[1]).max(0.01));
    let middle = [f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1])];
    let at = |p: [f64; 2]| {
        pos2(
            area.center().x + ((p[0] - middle[0]) * scale) as f32,
            area.center().y - ((p[1] - middle[1]) * scale) as f32,
        )
    };
    for (k, c) in d.laid.iter().flat_map(|l| l.circuits.iter().enumerate()) {
        painter.add(Shape::line(
            c.points.iter().map(|p| at(*p)).collect(),
            Stroke::new(1.5, color(k)),
        ));
    }
    for ring in &d.loops {
        painter.add(Shape::closed_line(
            ring.iter().map(|p| at(*p)).collect(),
            Stroke::new(1.5, t.colors.text),
        ));
    }
    if let Some(p) = d.of.manifold {
        painter.rect_filled(
            Rect::from_center_size(at(p), Vec2::splat(9.0)).intersect(rect),
            1.0,
            t.colors.accent,
        );
    }
    if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
        && let Some(h) = &mut w.typed
    {
        h.manifold = Some([
            middle[0] + f64::from(p.x - area.center().x) / scale,
            middle[1] - f64::from(p.y - area.center().y) / scale,
        ]);
    }
    kit::note(ui, &say.text(&HINT));
}

fn results(ui: &mut Ui, w: &Window, say: &Say<'_>) {
    let Some(laid) = w.derived.as_ref().and_then(|d| d.laid.as_ref()) else {
        kit::note(ui, &say.text(&NOTHING));
        return;
    };
    let colors = arc_ui::theme::tokens(ui).colors;
    let total = [
        ("pipe", say.number(laid.length, 0)),
        ("heat", say.number(laid.output, 0)),
        ("surface", say.number(laid.surface, 1)),
    ];
    ui.label(say.with(&TOTAL, &total));
    if let Some(need) = w.need() {
        let missing = need - laid.output;
        let words = [
            ("need", say.number(need, 0)),
            ("missing", say.number(missing, 0)),
        ];
        if missing > 0.0 {
            ui.colored_label(colors.error, say.with(&SHORT, &words));
        } else {
            ui.label(say.with(&ENOUGH, &words));
        }
    }
    if laid.surface > WARMEST {
        let most = [("most", say.number(WARMEST, 0))];
        ui.colored_label(colors.error, say.with(&HOT, &most));
    }
    if laid.circuits.iter().any(|c| c.loss > MOST_LOSS) {
        let most = [("most", say.number(MOST_LOSS, 0))];
        ui.colored_label(colors.error, say.with(&LOSS, &most));
    }
    for (k, c) in laid.circuits.iter().enumerate() {
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, color(k));
            let words = [
                ("number", (k + 1).to_string()),
                ("length", say.number(c.length, 1)),
                ("flow", say.number(c.flow, 0)),
                ("loss", say.number(c.loss, 1)),
            ];
            ui.label(say.with(&CIRCUIT, &words));
        });
    }
    if ui.button(say.text(&COPY)).clicked() {
        let lines: Vec<String> = laid
            .circuits
            .iter()
            .enumerate()
            .map(|(k, c)| {
                let cells = [
                    plain(c.length, 1, say),
                    plain(c.flow, 0, say),
                    plain(c.loss, 1, say),
                ];
                format!("{}\t{}", k + 1, cells.join("\t"))
            })
            .collect();
        ui.ctx().copy_text(lines.join("\n"));
    }
}

fn buttons(ui: &mut Ui, w: &Window, say: &Say<'_>) -> Option<Intent> {
    let (Some(room), Some(typed)) = (w.room, &w.typed) else {
        return None;
    };
    let kept = w.kept();
    let base = Intent::new(SET_HEATING).with("rooms", serde_json::json!([room.to_string()]));
    let mut made = None;
    ui.horizontal(|ui| {
        let fits = w.derived.as_ref().is_some_and(|d| d.laid.is_some());
        let ready = fits && typed.valid() && kept.as_ref() != Some(typed);
        if kit::primary(ui, &say.text(&APPLY), ready).clicked() {
            let mut intent = base
                .clone()
                .with("spacing", typed.spacing)
                .with("margin", typed.margin)
                .with("pipe", typed.pipe)
                .with("water", typed.water)
                .with("drop", typed.drop)
                .with("cover", typed.cover)
                .with("longest", typed.longest);
            if let Some(manifold) = typed.manifold {
                intent = intent.with("manifold", serde_json::json!(manifold));
            }
            made = Some(intent);
        }
        if kept.is_some() && kit::danger(ui, &say.text(&REMOVE)).clicked() {
            made = Some(base.clone());
        }
    });
    made
}
