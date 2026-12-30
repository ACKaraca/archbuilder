//! The window of the landscape: pavers and watering of a region of the site, fences and garden
//! walls along a line, green roofs and the list of the plants.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::landscape::{ENCLOSE, MAKE_GREEN, SET_WORKS};
use archbuilder_commands::schedules::SCHEDULE_CREATE;
use archbuilder_model::family::library;
use archbuilder_model::landscape::{
    self, HEAD_RANGE, NEED_RANGE, ROW_RANGE, SOURCE_RANGE, SPACING_RANGE, Watering, Way, Works,
};
use archbuilder_model::site_region::Region;
use archbuilder_model::tiling::{JOINT_RANGE, Pattern, SIZE_RANGE, Tiling};
use archbuilder_model::types::{FLOOR, PROPERTY_LINE, ROOF, SITE_REGION};
use archbuilder_model::{railing, spatial, types, units};
use serde_json::json;

use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::tiling_window::{PATTERNS, length};

const TITLE: Message = Message {
    message_id: "ab-landscape-title",
};
const REGION: Message = Message {
    message_id: "ab-landscape-region",
};
const NO_REGION: Message = Message {
    message_id: "ab-landscape-no-region",
};
const PAVING: Message = Message {
    message_id: "ab-landscape-paving",
};
const LENGTH: Message = Message {
    message_id: "ab-landscape-length",
};
const WIDTH: Message = Message {
    message_id: "ab-landscape-width",
};
const JOINT: Message = Message {
    message_id: "ab-landscape-joint",
};
const PATTERN: Message = Message {
    message_id: "ab-landscape-pattern",
};
const ANGLE: Message = Message {
    message_id: "ab-landscape-angle",
};
const PAVED: Message = Message {
    message_id: "ab-landscape-paved",
};
const TOO_MANY: Message = Message {
    message_id: "ab-landscape-too-many",
};
const WATERING: Message = Message {
    message_id: "ab-landscape-watering",
};
const SPRINKLER: Message = Message {
    message_id: "ab-landscape-sprinkler",
};
const DRIP: Message = Message {
    message_id: "ab-landscape-drip",
};
const SPACING: Message = Message {
    message_id: "ab-landscape-spacing",
};
const ROW: Message = Message {
    message_id: "ab-landscape-row",
};
const HEAD: Message = Message {
    message_id: "ab-landscape-head",
};
const SOURCE: Message = Message {
    message_id: "ab-landscape-source",
};
const NEED: Message = Message {
    message_id: "ab-landscape-need",
};
const WATERED: Message = Message {
    message_id: "ab-landscape-watered",
};
const ZONES: Message = Message {
    message_id: "ab-landscape-zones",
};
const APPLY: Message = Message {
    message_id: "ab-landscape-apply",
};
const FENCE: Message = Message {
    message_id: "ab-landscape-fence",
};
const AS_FENCE: Message = Message {
    message_id: "ab-landscape-as-fence",
};
const AS_WALL: Message = Message {
    message_id: "ab-landscape-as-wall",
};
const HIGH: Message = Message {
    message_id: "ab-landscape-high",
};
const POSTS: Message = Message {
    message_id: "ab-landscape-posts",
};
const THICK: Message = Message {
    message_id: "ab-landscape-thick",
};
const DEEP: Message = Message {
    message_id: "ab-landscape-deep",
};
const GATE_AT: Message = Message {
    message_id: "ab-landscape-gate-at",
};
const GATE_LEAVES: Message = Message {
    message_id: "ab-landscape-gate-leaves",
};
const GATE_OUTWARD: Message = Message {
    message_id: "ab-landscape-gate-outward",
};
/// What closes a gate.
const LEAVES: [(&str, Message); 4] = [
    (
        "gap",
        Message {
            message_id: "ab-landscape-gate-gap",
        },
    ),
    (
        "hinged",
        Message {
            message_id: "ab-landscape-gate-hinged",
        },
    ),
    (
        "hinged_double",
        Message {
            message_id: "ab-landscape-gate-double",
        },
    ),
    (
        "sliding",
        Message {
            message_id: "ab-landscape-gate-sliding",
        },
    ),
];
const GATE_WIDE: Message = Message {
    message_id: "ab-landscape-gate-wide",
};
const DRAW: Message = Message {
    message_id: "ab-landscape-draw",
};
const ALONG: Message = Message {
    message_id: "ab-landscape-along",
};
const FENCE_HINT: Message = Message {
    message_id: "ab-landscape-fence-hint",
};
const GREEN: Message = Message {
    message_id: "ab-landscape-green",
};
const EXTENSIVE: Message = Message {
    message_id: "ab-landscape-extensive",
};
const SEMI: Message = Message {
    message_id: "ab-landscape-semi",
};
const INTENSIVE: Message = Message {
    message_id: "ab-landscape-intensive",
};
const GREEN_BUTTON: Message = Message {
    message_id: "ab-landscape-make-green",
};
const GREEN_LOAD: Message = Message {
    message_id: "ab-landscape-green-load",
};
const PLANTS: Message = Message {
    message_id: "ab-landscape-plants",
};
const PLANTS_MAKE: Message = Message {
    message_id: "ab-landscape-plants-make",
};

/// The green roofs with the thickness of their substrate.
const GREENS: [(&str, Message, f64); 3] = [
    ("extensive", EXTENSIVE, 0.1),
    ("semi_intensive", SEMI, 0.2),
    ("intensive", INTENSIVE, 0.4),
];

#[derive(Debug, Clone, Copy)]
struct Fence {
    wall: bool,
    height: f64,
    posts: f64,
    thick: f64,
    deep: f64,
    gate: [f64; 2],
    /// The place of its leaves in [`LEAVES`], and whether they open outward.
    leaves: usize,
    outward: bool,
}

struct Window {
    open: bool,
    read: Option<Snapshot>,
    regions: Vec<(ObjectId, String)>,
    lines: Vec<ObjectId>,
    chosen: Option<ObjectId>,
    selected: Vec<ObjectId>,
    /// The outline of the chosen region.
    outline: Vec<[f64; 2]>,
    kept: Works,
    works: Works,
    /// What the works take, for the works they were worked out for.
    derived: Option<Derived>,
    fence: Fence,
    green: usize,
}

struct Derived {
    of: Works,
    laid: Option<archbuilder_model::tiling::Laid>,
    water: Option<landscape::Water>,
}

thread_local! {
    static WINDOW: RefCell<Window> = const { RefCell::new(Window {
        open: false,
        read: None,
        regions: Vec::new(),
        lines: Vec::new(),
        chosen: None,
        selected: Vec::new(),
        outline: Vec::new(),
        kept: Works { paving: None, watering: None },
        works: Works { paving: None, watering: None },
        derived: None,
        fence: Fence { wall: false, height: 1.5, posts: 2.5, thick: 0.2, deep: 0.5, gate: [2.0, 0.0], leaves: 1, outward: false },
        green: 0,
    }) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.read = None;
        w.selected.clear();
    });
}

impl Window {
    fn read(&mut self, snapshot: &Snapshot, selected: &[ObjectId]) {
        let changed = !self.read.as_ref().is_some_and(|s| s.ptr_eq(snapshot));
        if changed {
            self.read = Some(snapshot.clone());
            self.regions = spatial::objects(snapshot, SITE_REGION)
                .iter()
                .map(|o| {
                    let name = types::text(&o.values, 0).unwrap_or_default();
                    (o.id, name.to_owned())
                })
                .collect();
            self.lines = spatial::objects(snapshot, PROPERTY_LINE)
                .iter()
                .map(|o| o.id)
                .collect();
        }
        let mut chosen = self.chosen;
        if selected != self.selected {
            self.selected = selected.to_vec();
            let is = |id: &ObjectId| self.regions.iter().any(|r| r.0 == *id);
            chosen = selected.iter().copied().find(is).or(chosen);
        }
        if !self.regions.iter().any(|r| Some(r.0) == chosen) {
            chosen = self.regions.first().map(|r| r.0);
        }
        if changed || chosen != self.chosen {
            self.choose(chosen);
        }
    }

    fn choose(&mut self, region: Option<ObjectId>) {
        let same = region == self.chosen;
        self.chosen = region;
        let found = (self.read.as_ref())
            .and_then(|s| spatial::get(s, region?))
            .and_then(|o| Region::from_values(&o.values));
        let kept = found.as_ref().map(|r| r.works.clone()).unwrap_or_default();
        self.outline = found.map(|r| r.outline()).unwrap_or_default();
        self.derived = None;
        if !same || kept != self.kept {
            self.works.clone_from(&kept);
        }
        self.kept = kept;
    }

    fn derive(&mut self) {
        if self.derived.as_ref().is_some_and(|d| d.of == self.works) {
            return;
        }
        let outline = &self.outline;
        self.derived = Some(Derived {
            of: self.works.clone(),
            laid: (self.works.paving.as_ref()).and_then(|t| landscape::paved(outline, t)),
            water: (self.works.watering.as_ref()).and_then(|w| landscape::water(outline, w)),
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
        let selected: Vec<ObjectId> = (cx.view.as_ref())
            .map(|v| v.selection().to_vec())
            .unwrap_or_default();
        w.read(&snapshot, &selected);
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-landscape"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 16.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    region(ui, w, &say, &mut made);
                    kit::fold(ui, "landscape-fence", &say.text(&FENCE), false, |ui| {
                        fence(ui, w, &say, &mut made);
                    });
                    kit::fold(ui, "landscape-green", &say.text(&GREEN), false, |ui| {
                        green(ui, w, &snapshot, &say, &mut made);
                    });
                    if ui.button(say.text(&PLANTS_MAKE)).clicked() {
                        made = Some(Action::Intent(plants(&snapshot, &say)));
                    }
                });
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn region(ui: &mut Ui, w: &mut Window, say: &Say<'_>, made: &mut Option<Action>) {
    let Some(mut chosen) = w.chosen else {
        kit::note(ui, &say.text(&NO_REGION));
        return;
    };
    let shown = w.regions.iter().find(|r| r.0 == chosen);
    kit::field(ui, &say.text(&REGION), |ui, label| {
        kit::combo("landscape-region")
            .selected_text(shown.map(|r| r.1.clone()).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (id, name) in &w.regions {
                    ui.selectable_value(&mut chosen, *id, name);
                }
            })
            .response
            .labelled_by(label);
    });
    if Some(chosen) != w.chosen {
        w.choose(Some(chosen));
    }
    w.derive();
    paving(ui, w, say);
    watering(ui, w, say);
    if kit::primary(ui, &say.text(&APPLY), w.works != w.kept).clicked() {
        *made = Some(Action::Intent(set_works(chosen, &w.works)));
    }
}

fn set_works(region: ObjectId, works: &Works) -> Intent {
    let mut intent = Intent::new(SET_WORKS).with("regions", json!([region.to_string()]));
    if let Some(t) = &works.paving {
        let pattern = match t.pattern {
            Pattern::Grid => "grid",
            Pattern::Half => "half",
            Pattern::Third => "third",
        };
        intent = intent.with(
            "paving",
            json!({"length": t.size[0], "width": t.size[1], "joint": t.joint,
                   "angle": t.angle, "pattern": pattern}),
        );
    }
    if let Some(o) = &works.watering {
        let way = match o.way {
            Way::Sprinkler => "sprinkler",
            Way::Drip => "drip",
        };
        intent = intent.with(
            "watering",
            json!({"way": way, "spacing": o.spacing, "row": o.row, "head": o.head,
                   "source": o.source, "need": o.need}),
        );
    }
    intent
}

fn paving(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let mut on = w.works.paving.is_some();
    if ui.checkbox(&mut on, say.text(&PAVING)).changed() {
        w.works.paving = on.then(|| Tiling {
            size: [0.2, 0.1],
            joint: 0.003,
            pattern: Pattern::Half,
            ..Tiling::default()
        });
    }
    let Some(t) = &mut w.works.paving else {
        return;
    };
    length(ui, &say.text(&LENGTH), &mut t.size[0], SIZE_RANGE, 100.0);
    length(ui, &say.text(&WIDTH), &mut t.size[1], SIZE_RANGE, 100.0);
    length(ui, &say.text(&JOINT), &mut t.joint, JOINT_RANGE, 1000.0);
    let half = std::f64::consts::FRAC_PI_2;
    let turn = 1.0_f64.to_degrees();
    length(ui, &say.text(&ANGLE), &mut t.angle, (-half, half), turn);
    kit::field(ui, &say.text(&PATTERN), |ui, label| {
        let now = PATTERNS.iter().find(|p| p.0 == t.pattern);
        kit::combo("landscape-pattern")
            .selected_text(now.map(|p| say.text(&p.1)).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (pattern, message) in &PATTERNS {
                    ui.selectable_value(&mut t.pattern, *pattern, say.text(message));
                }
            })
            .response
            .labelled_by(label);
    });
    match w.derived.as_ref().and_then(|d| d.laid.as_ref()) {
        Some(laid) => {
            let words = [
                ("area", say.number(laid.area, 1)),
                ("whole", laid.whole.to_string()),
                ("cut", laid.cut.to_string()),
                ("needed", laid.needed.to_string()),
            ];
            ui.label(say.with(&PAVED, &words));
        }
        None => {
            kit::note(ui, &say.text(&TOO_MANY));
        }
    }
}

fn watering(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let mut on = w.works.watering.is_some();
    if ui.checkbox(&mut on, say.text(&WATERING)).changed() {
        w.works.watering = on.then(Watering::default);
    }
    let Some(o) = &mut w.works.watering else {
        return;
    };
    ui.horizontal(|ui| {
        for (way, message) in [(Way::Sprinkler, &SPRINKLER), (Way::Drip, &DRIP)] {
            if ui.radio(o.way == way, say.text(message)).clicked() && o.way != way {
                *o = Watering {
                    source: o.source,
                    need: o.need,
                    ..Watering::of(way)
                };
            }
        }
    });
    length(
        ui,
        &say.text(&SPACING),
        &mut o.spacing,
        SPACING_RANGE,
        100.0,
    );
    if o.way == Way::Drip {
        length(ui, &say.text(&ROW), &mut o.row, ROW_RANGE, 100.0);
    }
    length(ui, &say.text(&HEAD), &mut o.head, HEAD_RANGE, 1.0);
    length(ui, &say.text(&SOURCE), &mut o.source, SOURCE_RANGE, 1.0);
    length(ui, &say.text(&NEED), &mut o.need, NEED_RANGE, 1.0);
    match w.derived.as_ref().and_then(|d| d.water.as_ref()) {
        Some(water) => {
            let words = [
                ("heads", water.heads.len().to_string()),
                ("pipe", say.number(water.length, 0)),
                ("flow", say.number(water.flow, 0)),
            ];
            ui.label(say.with(&WATERED, &words));
            let words = [
                ("zones", water.zones.to_string()),
                ("minutes", say.number(water.minutes, 0)),
                ("daily", say.number(water.daily, 2)),
            ];
            ui.label(say.with(&ZONES, &words));
        }
        None => {
            kit::note(ui, &say.text(&TOO_MANY));
        }
    }
}

fn fence(ui: &mut Ui, w: &mut Window, say: &Say<'_>, made: &mut Option<Action>) {
    let f = &mut w.fence;
    ui.horizontal(|ui| {
        ui.radio_value(&mut f.wall, false, say.text(&AS_FENCE));
        ui.radio_value(&mut f.wall, true, say.text(&AS_WALL));
    });
    length(
        ui,
        &say.text(&HIGH),
        &mut f.height,
        railing::HEIGHT_LIMITS,
        100.0,
    );
    if f.wall {
        length(ui, &say.text(&THICK), &mut f.thick, (0.05, 1.0), 100.0);
        length(ui, &say.text(&DEEP), &mut f.deep, (0.0, 5.0), 100.0);
    } else {
        length(
            ui,
            &say.text(&POSTS),
            &mut f.posts,
            railing::POST_SPACING_RANGE,
            100.0,
        );
    }
    length(ui, &say.text(&GATE_WIDE), &mut f.gate[1], (0.0, 20.0), 1.0);
    if f.gate[1] > 0.0 {
        length(
            ui,
            &say.text(&GATE_AT),
            &mut f.gate[0],
            (0.0, 10_000.0),
            1.0,
        );
        kit::field(ui, &say.text(&GATE_LEAVES), |ui, _| {
            let now = LEAVES.get(f.leaves).map(|(_, m)| say.text(m));
            kit::combo("landscape-gate")
                .selected_text(now.unwrap_or_default())
                .show_ui(ui, |ui| {
                    for (k, (_, message)) in LEAVES.iter().enumerate() {
                        ui.selectable_value(&mut f.leaves, k, say.text(message));
                    }
                });
        });
        if f.leaves > 0 {
            ui.checkbox(&mut f.outward, say.text(&GATE_OUTWARD));
        }
    }
    let mut intent = Intent::new(ENCLOSE)
        .with("kind", if f.wall { "wall" } else { "fence" })
        .with("height", f.height)
        .with("spacing", f.posts)
        .with("thickness", f.thick)
        .with("depth", f.deep);
    if f.gate[1] > 0.0 {
        let leaves = LEAVES.get(f.leaves).map_or("gap", |l| l.0);
        intent = intent
            .with("gates", json!([f.gate]))
            .with("leaves", leaves)
            .with("outward", f.outward);
    }
    ui.horizontal(|ui| {
        if ui.button(say.text(&DRAW)).clicked() {
            *made = Some(Action::Start(intent.clone()));
        }
        // The one selected, else the first.
        let line = (w.lines.iter())
            .find(|l| w.selected.contains(l))
            .or(w.lines.first());
        if let Some(line) = line
            && ui.button(say.text(&ALONG)).clicked()
        {
            *made = Some(Action::Intent(
                intent.with("property_line", line.to_string()),
            ));
        }
    });
    kit::note(ui, &say.text(&FENCE_HINT));
}

fn green(
    ui: &mut Ui,
    w: &mut Window,
    snapshot: &Snapshot,
    say: &Say<'_>,
    made: &mut Option<Action>,
) {
    ui.horizontal_wrapped(|ui| {
        for (k, (_, message, _)) in GREENS.iter().enumerate() {
            ui.radio_value(&mut w.green, k, say.text(message));
        }
    });
    let Some((kind, _, soil)) = GREENS.get(w.green) else {
        return;
    };
    let load = archbuilder_commands::landscape::green_load(*soil);
    kit::note(ui, &say.with(&GREEN_LOAD, &[("load", say.number(load, 1))]));
    let chosen: Vec<String> = (w.selected.iter())
        .filter(|id| {
            let key = spatial::type_of(snapshot, **id);
            matches!(key.as_deref(), Some(ROOF | FLOOR))
        })
        .map(ToString::to_string)
        .collect();
    if kit::primary(ui, &say.text(&GREEN_BUTTON), !chosen.is_empty()).clicked() {
        *made = Some(Action::Intent(
            Intent::new(MAKE_GREEN)
                .with("objects", chosen)
                .with("kind", *kind),
        ));
    }
}

/// The schedule of the plants, the same kinds in one row.
fn plants(snapshot: &Snapshot, say: &Say<'_>) -> Intent {
    let word = library::outdoor_word(snapshot, "planting");
    Intent::new(SCHEDULE_CREATE)
        .with("name", say.text(&PLANTS))
        .with("category", "components")
        .with("fields", json!(["type", "count"]))
        .with("filter", format!("outdoor == \"{word}\""))
        .with("itemized", false)
}
