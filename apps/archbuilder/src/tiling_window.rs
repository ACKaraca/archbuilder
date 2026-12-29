//! The window of the tiles: how the floor and the walls of a room are tiled, with a drawing of the
//! joints and the number of tiles, and the grid of ceilings.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use archbuilder_commands::tiling::{ALIGN_FIXTURES, CENTER_GRID, SET_TILING};
use archbuilder_model::tiling::{
    self, JOINT_RANGE, Laid, Pattern, SIZE_RANGE, Segment, Sheet, Tiled, Tiling,
};
use archbuilder_model::types::{ROOM, STOREY};
use archbuilder_model::{room, spatial, targets, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-tiling-title",
};
const NO_ROOM: Message = Message {
    message_id: "ab-tiling-no-room",
};
const ROOM_LABEL: Message = Message {
    message_id: "ab-tiling-room",
};
const FLOOR: Message = Message {
    message_id: "ab-tiling-floor",
};
const WALLS: Message = Message {
    message_id: "ab-tiling-walls",
};
const LENGTH: Message = Message {
    message_id: "ab-tiling-length",
};
const WIDTH: Message = Message {
    message_id: "ab-tiling-width",
};
const JOINT: Message = Message {
    message_id: "ab-tiling-joint",
};
const PATTERN: Message = Message {
    message_id: "ab-tiling-pattern",
};
pub(crate) const PATTERNS: [(Pattern, Message); 3] = [
    (
        Pattern::Grid,
        Message {
            message_id: "ab-tiling-pattern-grid",
        },
    ),
    (
        Pattern::Half,
        Message {
            message_id: "ab-tiling-pattern-half",
        },
    ),
    (
        Pattern::Third,
        Message {
            message_id: "ab-tiling-pattern-third",
        },
    ),
];
const ANGLE: Message = Message {
    message_id: "ab-tiling-angle",
};
const SHIFT_X: Message = Message {
    message_id: "ab-tiling-shift-x",
};
const SHIFT_Y: Message = Message {
    message_id: "ab-tiling-shift-y",
};
const TO_CEILING: Message = Message {
    message_id: "ab-tiling-to-ceiling",
};
const HEIGHT: Message = Message {
    message_id: "ab-tiling-height",
};
const SHEET: Message = Message {
    message_id: "ab-tiling-sheet",
};
const COUNTED: Message = Message {
    message_id: "ab-tiling-counted",
};
const NOTHING: Message = Message {
    message_id: "ab-tiling-nothing",
};
const APPLY: Message = Message {
    message_id: "ab-tiling-apply",
};
const REMOVE: Message = Message {
    message_id: "ab-tiling-remove",
};
const CEILINGS: Message = Message {
    message_id: "ab-tiling-ceilings",
};
const CEILINGS_HINT: Message = Message {
    message_id: "ab-tiling-ceilings-hint",
};
const CENTER: Message = Message {
    message_id: "ab-tiling-center",
};
const ALIGN: Message = Message {
    message_id: "ab-tiling-align",
};

/// What a room has, read once for each state of the document.
struct Read {
    snapshot: Snapshot,
    rooms: Vec<(ObjectId, String)>,
}

/// What the typed tiles make of the surface.
struct Derived {
    room: ObjectId,
    walls: bool,
    of: Tiling,
    sheets: Vec<Sheet>,
    lines: Vec<Vec<Segment>>,
    laid: Option<Laid>,
}

struct Window {
    open: bool,
    read: Option<Read>,
    room: Option<ObjectId>,
    /// The room selected in the view the last time, so that another choice in the window stays.
    selected: Option<ObjectId>,
    walls: bool,
    typed: Option<Tiling>,
    /// The wall drawn.
    sheet: usize,
    derived: Option<Derived>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        open: false,
        read: None,
        room: None,
        selected: None,
        walls: false,
        typed: None,
        sheet: 0,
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

/// The tiles a surface without any starts with.
fn usual(walls: bool) -> Tiling {
    Tiling {
        size: if walls { [0.6, 0.3] } else { [0.6, 0.6] },
        joint: 0.002,
        ..Tiling::default()
    }
}

impl Window {
    /// Reads the rooms of `snapshot` and takes the one selected in the view.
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
            });
            self.derived = None;
        }
        if selected.is_some() && selected != self.selected {
            self.choose(selected);
        }
        self.selected = selected;
        let rooms = self.read.as_ref().map_or(&[][..], |r| &r.rooms);
        if !rooms.iter().any(|(id, _)| Some(*id) == self.room) {
            let first = rooms.first().map(|(id, _)| *id);
            self.choose(first);
        }
        if self.typed.is_none() {
            let kept = self.kept();
            let of = if self.walls { kept.walls } else { kept.floor };
            self.typed = Some(of.unwrap_or_else(|| usual(self.walls)));
        }
    }

    fn choose(&mut self, room: Option<ObjectId>) {
        self.room = room;
        self.typed = None;
        self.sheet = 0;
    }

    fn kept(&self) -> Tiled {
        self.read
            .as_ref()
            .zip(self.room)
            .and_then(|(r, id)| spatial::get(&r.snapshot, id))
            .map(|o| tiling::of(&o))
            .unwrap_or_default()
    }

    fn derive(&mut self) {
        let (Some(read), Some(id), Some(typed)) = (&self.read, self.room, &self.typed) else {
            return;
        };
        let same = |d: &Derived| d.room == id && d.walls == self.walls && d.of == *typed;
        if self.derived.as_ref().is_some_and(same) {
            return;
        }
        let entry = spatial::get(&read.snapshot, id)
            .and_then(|o| o.header.owner)
            .filter(|s| spatial::type_of(&read.snapshot, *s).as_deref() == Some(STOREY))
            .and_then(|s| {
                let all = room::of_storey(&read.snapshot, s);
                all.into_iter().find(|e| e.id == id)
            });
        let sheets: Vec<Sheet> = entry.map_or_else(Vec::new, |entry| {
            if self.walls {
                tiling::wall_sheets(&read.snapshot, &entry, typed.height)
            } else {
                tiling::floor_sheet(&entry).into_iter().collect()
            }
        });
        self.derived = Some(Derived {
            room: id,
            walls: self.walls,
            lines: sheets.iter().map(|s| tiling::joints(s, typed)).collect(),
            laid: tiling::laid(&sheets, typed).filter(|_| !sheets.is_empty()),
            of: typed.clone(),
            sheets,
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
            .id(egui::Id::unique("ab-tiling"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                if w.room.is_none() {
                    kit::note(ui, &say.text(&NO_ROOM));
                } else {
                    form(ui, w, &say);
                    drawing(ui, w, &say);
                    made = buttons(ui, w, &say);
                }
                kit::section(ui, "tiling-ceilings", &say.text(&CEILINGS), |ui| {
                    kit::note(ui, &say.text(&CEILINGS_HINT));
                    ui.horizontal_wrapped(|ui| {
                        for (message, command) in [(&CENTER, CENTER_GRID), (&ALIGN, ALIGN_FIXTURES)]
                        {
                            if ui.button(say.text(message)).clicked() {
                                made = Some(Intent::new(command));
                            }
                        }
                    });
                });
            });
        w.open = stays;
        cx.actions.extend(made.map(Action::Intent));
    });
}

/// A length typed in a unit of `per` to the meter.
pub(crate) fn length(ui: &mut Ui, label: &str, value: &mut f64, range: (f64, f64), per: f64) {
    kit::field(ui, label, |ui, label| {
        let mut shown = *value * per;
        let typed = ui
            .add(
                kit::number(&mut shown)
                    .range(range.0 * per..=range.1 * per)
                    .max_decimals(1)
                    .speed(0.5),
            )
            .labelled_by(label);
        if typed.changed() {
            *value = shown / per;
        }
    });
}

fn form(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let mut room = w.room;
    kit::field(ui, &say.text(&ROOM_LABEL), |ui, _| {
        let rooms = w.read.as_ref().map_or(&[][..], |r| &r.rooms);
        let shown = rooms.iter().find(|(id, _)| Some(*id) == room);
        kit::combo("tiling-room")
            .selected_text(shown.map(|(_, name)| name.clone()).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (id, name) in rooms {
                    ui.selectable_value(&mut room, Some(*id), name);
                }
            });
    });
    if room != w.room {
        w.choose(room);
        return;
    }
    let mut walls = w.walls;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut walls, false, say.text(&FLOOR));
        ui.selectable_value(&mut walls, true, say.text(&WALLS));
    });
    if walls != w.walls {
        w.walls = walls;
        w.typed = None;
        w.sheet = 0;
        return;
    }
    let Some(t) = &mut w.typed else {
        return;
    };
    length(ui, &say.text(&LENGTH), &mut t.size[0], SIZE_RANGE, 100.0);
    length(ui, &say.text(&WIDTH), &mut t.size[1], SIZE_RANGE, 100.0);
    length(ui, &say.text(&JOINT), &mut t.joint, JOINT_RANGE, 1000.0);
    kit::field(ui, &say.text(&PATTERN), |ui, _| {
        let now = PATTERNS.iter().find(|(p, _)| *p == t.pattern);
        kit::combo("tiling-pattern")
            .selected_text(now.map(|(_, m)| say.text(m)).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (pattern, message) in &PATTERNS {
                    ui.selectable_value(&mut t.pattern, *pattern, say.text(message));
                }
            });
    });
    kit::field(ui, &say.text(&ANGLE), |ui, label| {
        let mut degrees = t.angle.to_degrees();
        let typed = ui
            .add(
                kit::number(&mut degrees)
                    .range(-90.0..=90.0)
                    .max_decimals(1),
            )
            .labelled_by(label);
        if typed.changed() {
            t.angle = degrees.to_radians();
        }
    });
    let reach = (-SIZE_RANGE.1, SIZE_RANGE.1);
    length(ui, &say.text(&SHIFT_X), &mut t.shift[0], reach, 100.0);
    length(ui, &say.text(&SHIFT_Y), &mut t.shift[1], reach, 100.0);
    if w.walls {
        let mut whole = t.height.is_none();
        if ui.checkbox(&mut whole, say.text(&TO_CEILING)).changed() {
            t.height = (!whole).then_some(2.1);
        }
        if let Some(height) = &mut t.height {
            length(ui, &say.text(&HEIGHT), height, (0.1, 20.0), 100.0);
        }
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a drawing a few meters wide on a screen"
)]
fn drawing(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let Some(d) = &w.derived else {
        return;
    };
    w.sheet = w.sheet.min(d.sheets.len().saturating_sub(1));
    if d.sheets.len() > 1 {
        let name = |k: usize| say.with(&SHEET, &[("number", (k + 1).to_string())]);
        kit::combo("tiling-sheet")
            .selected_text(name(w.sheet))
            .show_ui(ui, |ui| {
                for k in 0..d.sheets.len() {
                    ui.selectable_value(&mut w.sheet, k, name(k));
                }
            });
    }
    let t = arc_ui::theme::tokens(ui);
    let size = vec2(ui.available_width(), t.metrics.row_height * 8.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, say.text(&TITLE)));
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 4.0, t.colors.field);
    let (Some(sheet), Some(lines)) = (d.sheets.get(w.sheet), d.lines.get(w.sheet)) else {
        kit::note(ui, &say.text(&NOTHING));
        return;
    };
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in sheet.loops.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let area = rect.shrink(8.0);
    let scale = (f64::from(area.width()) / (hi[0] - lo[0]).max(0.01))
        .min(f64::from(area.height()) / (hi[1] - lo[1]).max(0.01));
    let middle = [f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1])];
    let at = |p: [f64; 2]| {
        pos2(
            area.center().x + ((p[0] - middle[0]) * scale) as f32,
            area.center().y - ((p[1] - middle[1]) * scale) as f32,
        )
    };
    let thin = Stroke::new(1.0, t.colors.text_muted);
    painter.extend(
        lines
            .iter()
            .map(|[a, b]| Shape::line_segment([at(*a), at(*b)], thin)),
    );
    let strong = Stroke::new(1.5, t.colors.text);
    for ring in &sheet.loops {
        painter.add(Shape::closed_line(
            ring.iter().map(|p| at(*p)).collect(),
            strong,
        ));
    }
    let text = d.laid.as_ref().map_or_else(
        || say.text(&NOTHING),
        |l| {
            let words = [
                ("whole", l.whole.to_string()),
                ("cut", l.cut.to_string()),
                ("needed", l.needed.to_string()),
                ("area", say.number(l.area, 2)),
                ("least", say.number(l.least.unwrap_or(0.0) * 100.0, 1)),
            ];
            say.with(&COUNTED, &words)
        },
    );
    kit::note(ui, &text);
}

fn buttons(ui: &mut Ui, w: &Window, say: &Say<'_>) -> Option<Intent> {
    let (Some(room), Some(typed)) = (w.room, &w.typed) else {
        return None;
    };
    let kept = w.kept();
    let there = if w.walls { kept.walls } else { kept.floor };
    let surface = if w.walls { "walls" } else { "floor" };
    let base = Intent::new(SET_TILING)
        .with("rooms", serde_json::json!([room.to_string()]))
        .with("surface", surface);
    let mut made = None;
    ui.horizontal(|ui| {
        let ready = typed.valid() && there.as_ref() != Some(typed);
        if kit::primary(ui, &say.text(&APPLY), ready).clicked() {
            let pattern = match typed.pattern {
                Pattern::Grid => "grid",
                Pattern::Half => "half",
                Pattern::Third => "third",
            };
            let mut intent = base
                .clone()
                .with("length", typed.size[0])
                .with("width", typed.size[1])
                .with("joint", typed.joint)
                .with("angle", typed.angle)
                .with("pattern", pattern)
                .with("shift", serde_json::json!(typed.shift));
            if let Some(height) = typed.height {
                intent = intent.with("height", height);
            }
            made = Some(intent);
        }
        if there.is_some() && kit::danger(ui, &say.text(&REMOVE)).clicked() {
            made = Some(base.clone());
        }
    });
    made
}
