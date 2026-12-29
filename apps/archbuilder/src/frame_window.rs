//! The window of the frames of roofs, walls and floors: how far apart the rafters, studs or joists
//! stand, the purlins, posts, plates and noggings, the slab units and sheets of floors, their
//! sections, and what is there now.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::{Snapshot, Value};
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use archbuilder_commands::schedules::SCHEDULE_CREATE;
use archbuilder_commands::timber::SET_FRAME;
use archbuilder_model::framing::Role;
use archbuilder_model::timber::{
    self, LONGEST_RANGE, MAX_PLATES, OFFSET_RANGE, Rules, SPACING_RANGE,
};
use archbuilder_model::types::{FLOOR, MASS, ROOF, WALL, beam_system as b};
use archbuilder_model::{framing, spatial, structural, units};

use crate::performance_window::{Message, Say};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-frame-title",
};
const SELECT: Message = Message {
    message_id: "ab-frame-select",
};
const ROOFS: Message = Message {
    message_id: "ab-frame-roofs",
};
const WALLS: Message = Message {
    message_id: "ab-frame-walls",
};
const FLOORS: Message = Message {
    message_id: "ab-frame-floors",
};
const JOISTS: Message = Message {
    message_id: "ab-frame-joists",
};
const UNITS: Message = Message {
    message_id: "ab-frame-units",
};
const SHEETS: Message = Message {
    message_id: "ab-frame-sheets",
};
const JOIST_SPACING: Message = Message {
    message_id: "ab-frame-joist-spacing",
};
const TURNED: Message = Message {
    message_id: "ab-frame-turned",
};
const ANGLE: Message = Message {
    message_id: "ab-frame-angle",
};
const LONGEST: Message = Message {
    message_id: "ab-frame-longest",
};
const MEMBER_SECTION: Message = Message {
    message_id: "ab-frame-member-section",
};
const FILL: Message = Message {
    message_id: "ab-frame-fill",
};
const RAFTER_SPACING: Message = Message {
    message_id: "ab-frame-rafter-spacing",
};
const STUD_SPACING: Message = Message {
    message_id: "ab-frame-stud-spacing",
};
const OFFSET: Message = Message {
    message_id: "ab-frame-offset",
};
const PURLINS: Message = Message {
    message_id: "ab-frame-purlins",
};
const POSTS: Message = Message {
    message_id: "ab-frame-posts",
};
const PLATES: Message = Message {
    message_id: "ab-frame-plates",
};
const NOGGINGS: Message = Message {
    message_id: "ab-frame-noggings",
};
const APART: Message = Message {
    message_id: "ab-frame-apart",
};
const SECTIONS: Message = Message {
    message_id: "ab-frame-sections",
};
const SECTIONS_HINT: Message = Message {
    message_id: "ab-frame-sections-hint",
};
const ROOF_SECTIONS: [Message; 3] = [
    Message {
        message_id: "ab-frame-rafters",
    },
    Message {
        message_id: "ab-frame-beams",
    },
    Message {
        message_id: "ab-frame-post-section",
    },
];
const WALL_SECTIONS: [Message; 3] = [
    Message {
        message_id: "ab-frame-studs",
    },
    Message {
        message_id: "ab-frame-plate-section",
    },
    Message {
        message_id: "ab-frame-headers",
    },
];
const MASSES: Message = Message {
    message_id: "ab-frame-masses",
};
const UPRIGHTS: Message = Message {
    message_id: "ab-frame-uprights",
};
const AROUND: Message = Message {
    message_id: "ab-frame-around",
};
const INSIDE: Message = Message {
    message_id: "ab-frame-inside",
};
const MASS_SECTIONS: [Message; 2] = [
    Message {
        message_id: "ab-frame-upright-section",
    },
    Message {
        message_id: "ab-frame-around-section",
    },
];
const USUAL: Message = Message {
    message_id: "ab-frame-usual",
};
const NOW: Message = Message {
    message_id: "ab-frame-now",
};
const APPLY: Message = Message {
    message_id: "ab-frame-apply",
};
const REMOVE: Message = Message {
    message_id: "ab-frame-remove",
};
const CUT_LIST: Message = Message {
    message_id: "ab-frame-cut-list",
};

/// The designation of the sheets a floor starts with.
const SHEET: &str = "TR55x915x0.8x183";

/// What is framed: one kind at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Host {
    Roof,
    Wall,
    Floor,
    Mass,
}

/// The roofs, walls or floors selected and the frames they have, read once for each state.
struct Read {
    snapshot: Snapshot,
    selected: Vec<ObjectId>,
    kind: Host,
    hosts: Vec<ObjectId>,
    frames: Vec<ObjectId>,
    /// The members of the frames by role, their length and volume.
    members: Vec<(Role, usize)>,
    length: f64,
    volume: f64,
    /// The concrete cast between or on them.
    fill: f64,
}

struct Window {
    open: bool,
    read: Option<Read>,
    rules: Rules,
    sections: [String; 3],
}

thread_local! {
    static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        let open = !w.as_ref().is_some_and(|w| w.open);
        *w = Some(Window {
            open,
            read: None,
            rules: Rules::default(),
            sections: [const { String::new() }; 3],
        });
    });
}

/// Opens the window, whether it was open or not.
pub fn open() {
    if !WINDOW.with_borrow(|w| w.as_ref().is_some_and(|w| w.open)) {
        toggle();
    }
}

/// The rules that lay members under the joints of the panels of the mass `id`.
fn under_panels(snapshot: &Snapshot, id: ObjectId) -> Option<Rules> {
    let mass = spatial::get(snapshot, id).and_then(|o| {
        let is = spatial::type_of(snapshot, id).as_deref() == Some(MASS);
        archbuilder_model::mass::Mass::from_values(&o.values).filter(|_| is)
    })?;
    let panels = mass.panels.unwrap_or_default();
    Some(Rules {
        spacing: panels.width,
        purlins: Some(panels.height),
        offset: panels.depth,
        ..Rules::default()
    })
}

impl Window {
    fn read(&mut self, snapshot: &Snapshot, selected: &[ObjectId]) {
        if let Some(r) = &self.read
            && r.snapshot.ptr_eq(snapshot)
            && r.selected == selected
        {
            return;
        }
        // A selected frame stands for what it carries.
        let hosts: Vec<(ObjectId, Host)> = selected
            .iter()
            .filter_map(|id| {
                let object = spatial::get(snapshot, *id)?;
                let host = timber::of(&object.values).map_or(*id, |(host, _)| host);
                match spatial::type_of(snapshot, host).as_deref() {
                    Some(WALL) => Some((host, Host::Wall)),
                    Some(ROOF) => Some((host, Host::Roof)),
                    Some(FLOOR) => Some((host, Host::Floor)),
                    Some(MASS) => Some((host, Host::Mass)),
                    _ => None,
                }
            })
            .collect();
        let kind = hosts.first().map_or(Host::Roof, |h| h.1);
        let mut hosts: Vec<ObjectId> = hosts
            .into_iter()
            .filter(|h| h.1 == kind)
            .map(|h| h.0)
            .collect();
        hosts.sort_unstable();
        hosts.dedup();
        let frames: Vec<_> = hosts
            .iter()
            .filter_map(|h| timber::frame_of(snapshot, *h))
            .collect();
        let same = self
            .read
            .as_ref()
            .is_some_and(|r| r.hosts == hosts && r.kind == kind);
        if !same {
            // What is there already is what is typed over.
            let first = frames.first();
            self.rules = first
                .and_then(|f| timber::of(&f.values))
                .map(|(_, rules)| rules)
                .or_else(|| under_panels(snapshot, *hosts.first()?))
                .unwrap_or_default();
            self.sections = [b::SECTION, b::SECOND_SECTION, b::THIRD_SECTION].map(|at| match first
                .and_then(|f| f.values.get(at))
            {
                Some(Some(Value::Reference(id))) => {
                    structural::section(snapshot, *id).map_or_else(String::new, |s| s.name)
                }
                _ => String::new(),
            });
        }
        let pieces: Vec<_> = frames
            .iter()
            .flat_map(|f| framing::pieces(snapshot, f))
            .collect();
        let (mut length, mut volume) = (0.0, 0.0);
        for p in &pieces {
            let long = (p.to - p.from).norm();
            length += long;
            volume += structural::section(snapshot, p.section).map_or(0.0, |s| s.properties().area)
                * long;
        }
        self.read = Some(Read {
            snapshot: snapshot.clone(),
            selected: selected.to_vec(),
            kind,
            hosts,
            frames: frames.iter().map(|f| f.id).collect(),
            members: Role::ALL
                .into_iter()
                .map(|r| (r, pieces.iter().filter(|p| p.role == r).count()))
                .filter(|(_, n)| *n > 0)
                .collect(),
            length,
            volume,
            fill: frames
                .iter()
                .filter_map(|f| timber::fill(snapshot, f))
                .sum(),
        });
    }
}

/// Draws the window while it is open.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        let Some(w) = w.as_mut().filter(|w| w.open) else {
            return;
        };
        let snapshot = cx
            .tab
            .and_then(|tab| Some(cx.app.tab(tab).ok()?.document().snapshot()));
        let Some(snapshot) = snapshot else {
            w.open = false;
            return;
        };
        let selected: Vec<ObjectId> = cx
            .view
            .as_ref()
            .map(|v| v.selection().to_vec())
            .unwrap_or_default();
        w.read(&snapshot, &selected);
        let localize = cx.localize;
        let language = cx.language;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(language),
        };
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-frame"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 15.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                let Some(read) = w.read.as_ref().filter(|r| !r.hosts.is_empty()) else {
                    kit::note(ui, &say.text(&SELECT));
                    return;
                };
                let count = [("count", read.hosts.len().to_string())];
                let title = match read.kind {
                    Host::Roof => &ROOFS,
                    Host::Wall => &WALLS,
                    Host::Floor => &FLOORS,
                    Host::Mass => &MASSES,
                };
                kit::note(ui, &say.with(title, &count));
                form(ui, read.kind, &mut w.rules, &mut w.sections, &say);
                sections(ui, read.kind, &mut w.sections, &say);
                present(ui, read, language, &say);
                made = buttons(ui, read, &w.rules, &w.sections, &say);
            });
        w.open = stays;
        cx.actions.extend(made.map(Action::Intent));
    });
}

/// A length typed in centimeters.
fn length(ui: &mut Ui, label: &str, value: &mut f64, (lo, hi): (f64, f64)) {
    kit::field(ui, label, |ui, label| {
        let mut shown = *value * 100.0;
        let typed = ui
            .add(
                kit::number(&mut shown)
                    .range(lo * 100.0..=hi * 100.0)
                    .max_decimals(1)
                    .speed(0.5),
            )
            .labelled_by(label);
        if typed.changed() {
            *value = shown / 100.0;
        }
    });
}

/// Something that is there at a distance, or not at all.
fn optional(ui: &mut Ui, name: &Message, value: &mut Option<f64>, usual: f64, say: &Say<'_>) {
    let mut there = value.is_some();
    if ui.checkbox(&mut there, say.text(name)).changed() {
        *value = there.then_some(usual);
    }
    if let Some(value) = value {
        length(ui, &say.text(&APART), value, SPACING_RANGE);
    }
}

fn form(ui: &mut Ui, kind: Host, rules: &mut Rules, sections: &mut [String; 3], say: &Say<'_>) {
    match kind {
        Host::Wall => {
            length(
                ui,
                &say.text(&STUD_SPACING),
                &mut rules.spacing,
                SPACING_RANGE,
            );
            kit::field(ui, &say.text(&PLATES), |ui, label| {
                ui.add(kit::number(&mut rules.plates).range(1..=MAX_PLATES))
                    .labelled_by(label);
            });
            optional(ui, &NOGGINGS, &mut rules.noggings, 1.3, say);
        }
        Host::Roof => {
            length(
                ui,
                &say.text(&RAFTER_SPACING),
                &mut rules.spacing,
                SPACING_RANGE,
            );
            length(ui, &say.text(&OFFSET), &mut rules.offset, OFFSET_RANGE);
            optional(ui, &PURLINS, &mut rules.purlins, 2.0, say);
            if rules.purlins.is_some() {
                optional(ui, &POSTS, &mut rules.posts, 2.5, say);
            } else {
                rules.posts = None;
            }
        }
        Host::Mass => {
            length(ui, &say.text(&UPRIGHTS), &mut rules.spacing, SPACING_RANGE);
            let around = rules.purlins.get_or_insert(rules.spacing);
            length(ui, &say.text(&AROUND), around, SPACING_RANGE);
            length(ui, &say.text(&INSIDE), &mut rules.offset, OFFSET_RANGE);
        }
        Host::Floor => under_floor(ui, rules, &mut sections[0], say),
    }
}

/// Joists, slab units or sheets, their direction and the longest one.
fn under_floor(ui: &mut Ui, rules: &mut Rules, section: &mut String, say: &Say<'_>) {
    let sheet = section.trim().to_uppercase().starts_with("TR");
    ui.horizontal(|ui| {
        for (label, tight, first, now) in [
            (&JOISTS, false, "", !rules.tight),
            (&UNITS, true, "", rules.tight && !sheet),
            (&SHEETS, true, SHEET, rules.tight && sheet),
        ] {
            if ui.radio(now, say.text(label)).clicked() && !now {
                rules.tight = tight;
                first.clone_into(section);
            }
        }
    });
    if !rules.tight {
        length(
            ui,
            &say.text(&JOIST_SPACING),
            &mut rules.spacing,
            SPACING_RANGE,
        );
    }
    let mut turned = rules.angle.is_some();
    if ui.checkbox(&mut turned, say.text(&TURNED)).changed() {
        rules.angle = turned.then_some(0.0);
    }
    if let Some(angle) = &mut rules.angle {
        kit::field(ui, &say.text(&ANGLE), |ui, label| {
            let mut degrees = angle.to_degrees();
            let typed = ui
                .add(
                    kit::number(&mut degrees)
                        .range(-180.0..=180.0)
                        .max_decimals(1),
                )
                .labelled_by(label);
            if typed.changed() {
                *angle = degrees.to_radians();
            }
        });
    }
    let mut cut = rules.longest.is_some();
    if ui.checkbox(&mut cut, say.text(&LONGEST)).changed() {
        rules.longest = cut.then_some(12.0);
    }
    if let Some(longest) = &mut rules.longest {
        length(ui, &say.text(&APART), longest, LONGEST_RANGE);
    }
}

fn sections(ui: &mut Ui, kind: Host, typed: &mut [String; 3], say: &Say<'_>) {
    kit::section(ui, "frame-sections", &say.text(&SECTIONS), |ui| {
        kit::note(ui, &say.text(&SECTIONS_HINT));
        let labels: &[Message] = match kind {
            Host::Roof => &ROOF_SECTIONS,
            Host::Wall => &WALL_SECTIONS,
            Host::Mass => &MASS_SECTIONS,
            Host::Floor => std::slice::from_ref(&MEMBER_SECTION),
        };
        for (label, text) in labels.iter().zip(typed) {
            kit::field(ui, &say.text(label), |ui, label| {
                ui.add(
                    egui::TextEdit::singleline(text)
                        .char_limit(128)
                        .hint_text(say.text(&USUAL))
                        .desired_width(ui.available_width()),
                )
                .labelled_by(label);
            });
        }
    });
}

/// What the frames have now.
fn present(ui: &mut Ui, read: &Read, language: &str, say: &Say<'_>) {
    if read.members.is_empty() {
        return;
    }
    let members: Vec<String> = read
        .members
        .iter()
        .map(|(role, n)| format!("{n} {}", timber::role_name(*role, language).to_lowercase()))
        .collect();
    let words = [
        ("members", members.join(", ")),
        ("length", say.number(read.length, 1)),
        ("volume", say.number(read.volume, 3)),
    ];
    kit::note(ui, &say.with(&NOW, &words));
    if read.fill > 0.0 {
        let words = [("volume", say.number(read.fill, 2))];
        kit::note(ui, &say.with(&FILL, &words));
    }
}

fn buttons(
    ui: &mut Ui,
    read: &Read,
    rules: &Rules,
    sections: &[String; 3],
    say: &Say<'_>,
) -> Option<Intent> {
    let ids = |ids: &[ObjectId]| {
        serde_json::json!(ids.iter().map(ToString::to_string).collect::<Vec<_>>())
    };
    let mut made = None;
    ui.horizontal_wrapped(|ui| {
        if kit::primary(ui, &say.text(&APPLY), rules.valid()).clicked() {
            let mut intent = Intent::new(SET_FRAME)
                .with("hosts", ids(&read.hosts))
                .with("spacing", rules.spacing);
            let (roof, wall, floor) = (
                matches!(read.kind, Host::Roof | Host::Mass),
                read.kind == Host::Wall,
                read.kind == Host::Floor,
            );
            intent = match read.kind {
                Host::Wall => intent.with("plates", rules.plates),
                Host::Roof | Host::Mass => intent.with("offset", rules.offset),
                Host::Floor => intent.with("tight", rules.tight),
            };
            for (name, value) in [
                ("purlins", rules.purlins.filter(|_| roof)),
                ("posts", rules.posts.filter(|_| roof)),
                ("noggings", rules.noggings.filter(|_| wall)),
                ("angle", rules.angle.filter(|_| floor)),
                ("longest", rules.longest.filter(|_| floor)),
            ] {
                if let Some(value) = value {
                    intent = intent.with(name, value);
                }
            }
            for (name, text) in ["section", "second_section", "third_section"]
                .into_iter()
                .zip(sections)
            {
                if !text.trim().is_empty() {
                    intent = intent.with(name, text.trim());
                }
            }
            made = Some(intent);
        }
        if read.frames.is_empty() {
            return;
        }
        if ui.button(say.text(&CUT_LIST)).clicked() {
            made = Some(
                Intent::new(SCHEDULE_CREATE)
                    .with("name", say.text(&CUT_LIST))
                    .with("category", "member_cuts"),
            );
        }
        if kit::danger(ui, &say.text(&REMOVE)).clicked() {
            made = Some(
                Intent::new(SET_FRAME)
                    .with("hosts", ids(&read.hosts))
                    .with("remove", true),
            );
        }
    });
    made
}
