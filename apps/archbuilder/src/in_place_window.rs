//! The window of an element modeled in place: the dialog that names it and gives it a category,
//! and, while its session is open, the forms with their numbers, the numbers of the next form, the
//! work plane and the ready starts. Numbers change the session at once; everything else is sent as
//! a word of the session, as the buttons of its tab do.

use std::cell::RefCell;

use arc_app::shell::{Action, PanelContext};
use arc_ui::Intent;
use arc_ui::egui::{self, Ui, Vec2};
use arc_ui::theme::tokens;
use archbuilder_model::family::def::{
    Category, Detail, Discipline, FormDef, FormKind, ViewKind, Visibility,
};
use archbuilder_model::family::forming::{self, Dial};
use archbuilder_model::family::starts::{Measure, Number, STARTS, Start, usual};
use archbuilder_model::material::Library;
use archbuilder_model::names::fold;
use archbuilder_model::units;

use crate::in_place::{self, Preset, Session, Target};
use crate::performance_window::{Message, Say};
use crate::properties::kit;
use crate::shortcuts::ui as commands;

const TITLE: Message = Message {
    message_id: "ab-in-place-title",
};
const NAME: Message = Message {
    message_id: "ab-in-place-name",
};
const CATEGORY: Message = Message {
    message_id: "ab-in-place-category",
};
const SEARCH: Message = Message {
    message_id: "ab-in-place-search",
};
const BEGIN: Message = Message {
    message_id: "ab-in-place-begin",
};
const FORMS: Message = Message {
    message_id: "ab-in-place-forms",
};
const NO_FORMS: Message = Message {
    message_id: "ab-in-place-no-forms",
};
const SOLID: Message = Message {
    message_id: "ab-in-place-solid",
};
const VOID: Message = Message {
    message_id: "ab-in-place-void",
};
const SOLID_ITEM: Message = Message {
    message_id: "ab-in-place-solid-item",
};
const VOID_ITEM: Message = Message {
    message_id: "ab-in-place-void-item",
};
const JOINED: Message = Message {
    message_id: "ab-in-place-joined",
};
const VOLUME: Message = Message {
    message_id: "ab-in-place-volume",
};
const SELECTED: Message = Message {
    message_id: "ab-in-place-selected",
};
const NEXT: Message = Message {
    message_id: "ab-in-place-next",
};
const START: Message = Message {
    message_id: "ab-in-place-start",
};
const END: Message = Message {
    message_id: "ab-in-place-end",
};
const TAPER: Message = Message {
    message_id: "ab-in-place-taper",
};
const TWIST: Message = Message {
    message_id: "ab-in-place-twist",
};
const FROM: Message = Message {
    message_id: "ab-in-place-from",
};
const ANGLE: Message = Message {
    message_id: "ab-in-place-angle",
};
const RISE: Message = Message {
    message_id: "ab-in-place-rise",
};
const MATERIAL: Message = Message {
    message_id: "ab-in-place-material",
};
const SHOW: Message = Message {
    message_id: "ab-in-place-show",
};
const IN_PLAN: Message = Message {
    message_id: "ab-in-place-in-plan",
};
const IN_3D: Message = Message {
    message_id: "ab-in-place-in-3d",
};
const DETAIL: Message = Message {
    message_id: "ab-in-place-detail",
};
const DETAIL_LOW: Message = Message {
    message_id: "ab-in-place-detail-low",
};
const DETAIL_MEDIUM: Message = Message {
    message_id: "ab-in-place-detail-medium",
};
const DETAIL_HIGH: Message = Message {
    message_id: "ab-in-place-detail-high",
};
const SECTION: Message = Message {
    message_id: "ab-in-place-section",
};
const RECTANGLE: Message = Message {
    message_id: "ab-in-place-rectangle",
};
const CIRCLE: Message = Message {
    message_id: "ab-in-place-circle",
};
const ROUNDED: Message = Message {
    message_id: "ab-in-place-rounded",
};
const L_SHAPE: Message = Message {
    message_id: "ab-in-place-l-shape",
};
const WIDTH: Message = Message {
    message_id: "ab-in-place-width",
};
const HEIGHT: Message = Message {
    message_id: "ab-in-place-height",
};
const END_SIZE: Message = Message {
    message_id: "ab-in-place-end-size",
};
const SIDES: Message = Message {
    message_id: "ab-in-place-sides",
};
const COPIES: Message = Message {
    message_id: "ab-in-place-copies",
};
const PLANE: Message = Message {
    message_id: "ab-in-place-plane",
};
const PLANE_LEVEL: Message = Message {
    message_id: "ab-in-place-plane-level",
};
const PLANE_FACE: Message = Message {
    message_id: "ab-in-place-plane-face",
};
const PLANE_PICK: Message = Message {
    message_id: "ab-in-place-plane-pick",
};
const PLANE_SHIFT: Message = Message {
    message_id: "ab-in-place-plane-shift",
};
const READY: Message = Message {
    message_id: "ab-in-place-ready",
};
const PLACE: Message = Message {
    message_id: "ab-in-place-place",
};
const OTHERS: Message = Message {
    message_id: "ab-in-place-others",
};
const ALONE: Message = Message {
    message_id: "ab-in-place-alone",
};
const PROBLEM: Message = Message {
    message_id: "ab-in-place-problem",
};
const CUTS: Message = Message {
    message_id: "ab-in-place-cuts",
};

/// The categories an element can be modeled in place with, and their names, in the order they are
/// listed.
const CATEGORIES: [(Category, Message); 46] = [
    (
        Category::Wall,
        Message {
            message_id: "ab-family-category-wall",
        },
    ),
    (
        Category::Floor,
        Message {
            message_id: "ab-family-category-floor",
        },
    ),
    (
        Category::Roof,
        Message {
            message_id: "ab-family-category-roof",
        },
    ),
    (
        Category::Ceiling,
        Message {
            message_id: "ab-family-category-ceiling",
        },
    ),
    (
        Category::Column,
        Message {
            message_id: "ab-family-category-column",
        },
    ),
    (
        Category::Stair,
        Message {
            message_id: "ab-family-category-stair",
        },
    ),
    (
        Category::Ramp,
        Message {
            message_id: "ab-family-category-ramp",
        },
    ),
    (
        Category::Railing,
        Message {
            message_id: "ab-family-category-railing",
        },
    ),
    (
        Category::Furniture,
        Message {
            message_id: "ab-family-category-furniture",
        },
    ),
    (
        Category::Casework,
        Message {
            message_id: "ab-family-category-casework",
        },
    ),
    (
        Category::Mass,
        Message {
            message_id: "ab-family-category-mass",
        },
    ),
    (
        Category::GenericModel,
        Message {
            message_id: "ab-family-category-generic",
        },
    ),
    (
        Category::Planting,
        Message {
            message_id: "ab-family-category-planting",
        },
    ),
    (
        Category::Site,
        Message {
            message_id: "ab-family-category-site",
        },
    ),
    (
        Category::Paving,
        Message {
            message_id: "ab-family-category-paving",
        },
    ),
    (
        Category::Parking,
        Message {
            message_id: "ab-family-category-parking",
        },
    ),
    (
        Category::Signage,
        Message {
            message_id: "ab-family-category-signage",
        },
    ),
    (
        Category::SpecialtyEquipment,
        Message {
            message_id: "ab-family-category-specialty",
        },
    ),
    (
        Category::KitchenEquipment,
        Message {
            message_id: "ab-family-category-kitchen",
        },
    ),
    (
        Category::MedicalEquipment,
        Message {
            message_id: "ab-family-category-medical",
        },
    ),
    (
        Category::StructuralColumn,
        Message {
            message_id: "ab-family-category-structural-column",
        },
    ),
    (
        Category::Beam,
        Message {
            message_id: "ab-family-category-beam",
        },
    ),
    (
        Category::Foundation,
        Message {
            message_id: "ab-family-category-foundation",
        },
    ),
    (
        Category::StructuralConnection,
        Message {
            message_id: "ab-family-category-connection",
        },
    ),
    (
        Category::TemporaryWork,
        Message {
            message_id: "ab-family-category-temporary",
        },
    ),
    (
        Category::MechanicalEquipment,
        Message {
            message_id: "ab-family-category-mechanical",
        },
    ),
    (
        Category::AirTerminal,
        Message {
            message_id: "ab-family-category-air-terminal",
        },
    ),
    (
        Category::DuctAccessory,
        Message {
            message_id: "ab-family-category-duct-accessory",
        },
    ),
    (
        Category::DuctFitting,
        Message {
            message_id: "ab-family-category-duct-fitting",
        },
    ),
    (
        Category::ControlDevice,
        Message {
            message_id: "ab-family-category-control",
        },
    ),
    (
        Category::LightingFixture,
        Message {
            message_id: "ab-family-category-light",
        },
    ),
    (
        Category::LightingDevice,
        Message {
            message_id: "ab-family-category-switch",
        },
    ),
    (
        Category::ElectricalEquipment,
        Message {
            message_id: "ab-family-category-electrical",
        },
    ),
    (
        Category::ElectricalFixture,
        Message {
            message_id: "ab-family-category-socket",
        },
    ),
    (
        Category::DataDevice,
        Message {
            message_id: "ab-family-category-data",
        },
    ),
    (
        Category::FireAlarmDevice,
        Message {
            message_id: "ab-family-category-fire-alarm",
        },
    ),
    (
        Category::CableFitting,
        Message {
            message_id: "ab-family-category-cable-fitting",
        },
    ),
    (
        Category::CommunicationDevice,
        Message {
            message_id: "ab-family-category-communication",
        },
    ),
    (
        Category::SecurityDevice,
        Message {
            message_id: "ab-family-category-security",
        },
    ),
    (
        Category::AudioVisualDevice,
        Message {
            message_id: "ab-family-category-audio-visual",
        },
    ),
    (
        Category::PlumbingFixture,
        Message {
            message_id: "ab-family-category-plumbing",
        },
    ),
    (
        Category::PlumbingEquipment,
        Message {
            message_id: "ab-family-category-plumbing-equipment",
        },
    ),
    (
        Category::PipeAccessory,
        Message {
            message_id: "ab-family-category-pipe-accessory",
        },
    ),
    (
        Category::PipeFitting,
        Message {
            message_id: "ab-family-category-pipe-fitting",
        },
    ),
    (
        Category::FireEquipment,
        Message {
            message_id: "ab-family-category-fire-equipment",
        },
    ),
    (
        Category::Sprinkler,
        Message {
            message_id: "ab-family-category-sprinkler",
        },
    ),
];

const DISCIPLINES: [(Discipline, Message); 5] = [
    (
        Discipline::Architecture,
        Message {
            message_id: "ab-in-place-architecture",
        },
    ),
    (
        Discipline::Structure,
        Message {
            message_id: "ab-in-place-structure",
        },
    ),
    (
        Discipline::Mechanical,
        Message {
            message_id: "ab-in-place-mechanical",
        },
    ),
    (
        Discipline::Electrical,
        Message {
            message_id: "ab-in-place-electrical",
        },
    ),
    (
        Discipline::Piping,
        Message {
            message_id: "ab-in-place-piping",
        },
    ),
];

/// The names of the ready starts.
const START_NAMES: [(&str, Message); 11] = [
    (
        "leaning_wall",
        Message {
            message_id: "ab-in-place-start-leaning-wall",
        },
    ),
    (
        "tapered_wall",
        Message {
            message_id: "ab-in-place-start-tapered-wall",
        },
    ),
    (
        "wave_wall",
        Message {
            message_id: "ab-in-place-start-wave-wall",
        },
    ),
    (
        "opening_wall",
        Message {
            message_id: "ab-in-place-start-opening-wall",
        },
    ),
    (
        "twisted_tower",
        Message {
            message_id: "ab-in-place-start-twisted-tower",
        },
    ),
    (
        "shell",
        Message {
            message_id: "ab-in-place-start-shell",
        },
    ),
    (
        "bench",
        Message {
            message_id: "ab-in-place-start-bench",
        },
    ),
    (
        "table",
        Message {
            message_id: "ab-in-place-start-table",
        },
    ),
    (
        "shelf",
        Message {
            message_id: "ab-in-place-start-shelf",
        },
    ),
    (
        "reception",
        Message {
            message_id: "ab-in-place-start-reception",
        },
    ),
    (
        "planter",
        Message {
            message_id: "ab-in-place-start-planter",
        },
    ),
];

/// The names of their numbers.
const NUMBER_NAMES: [(&str, Message); 22] = [
    (
        "length",
        Message {
            message_id: "ab-in-place-number-length",
        },
    ),
    (
        "height",
        Message {
            message_id: "ab-in-place-number-height",
        },
    ),
    (
        "thickness",
        Message {
            message_id: "ab-in-place-number-thickness",
        },
    ),
    (
        "lean",
        Message {
            message_id: "ab-in-place-number-lean",
        },
    ),
    (
        "bottom",
        Message {
            message_id: "ab-in-place-number-bottom",
        },
    ),
    (
        "top",
        Message {
            message_id: "ab-in-place-number-top",
        },
    ),
    (
        "wave",
        Message {
            message_id: "ab-in-place-number-wave",
        },
    ),
    (
        "waves",
        Message {
            message_id: "ab-in-place-number-waves",
        },
    ),
    (
        "openings",
        Message {
            message_id: "ab-in-place-number-openings",
        },
    ),
    (
        "open",
        Message {
            message_id: "ab-in-place-number-open",
        },
    ),
    (
        "sill",
        Message {
            message_id: "ab-in-place-number-sill",
        },
    ),
    (
        "clear",
        Message {
            message_id: "ab-in-place-number-clear",
        },
    ),
    (
        "depth",
        Message {
            message_id: "ab-in-place-number-depth",
        },
    ),
    (
        "width",
        Message {
            message_id: "ab-in-place-number-width",
        },
    ),
    (
        "twist",
        Message {
            message_id: "ab-in-place-number-twist",
        },
    ),
    (
        "span",
        Message {
            message_id: "ab-in-place-number-span",
        },
    ),
    (
        "rise",
        Message {
            message_id: "ab-in-place-number-rise",
        },
    ),
    (
        "above",
        Message {
            message_id: "ab-in-place-number-above",
        },
    ),
    (
        "leg",
        Message {
            message_id: "ab-in-place-number-leg",
        },
    ),
    (
        "shelves",
        Message {
            message_id: "ab-in-place-number-shelves",
        },
    ),
    (
        "bow",
        Message {
            message_id: "ab-in-place-number-bow",
        },
    ),
    (
        "foot",
        Message {
            message_id: "ab-in-place-number-foot",
        },
    ),
];

/// What the buttons of a session say: the word they send, the label and the hint.
pub(crate) const WORDS: [(&str, Message, Message); 24] = [
    (
        "extrude",
        Message {
            message_id: "ab-in-place-do-extrude",
        },
        Message {
            message_id: "ab-in-place-do-extrude-hint",
        },
    ),
    (
        "blend",
        Message {
            message_id: "ab-in-place-do-blend",
        },
        Message {
            message_id: "ab-in-place-do-blend-hint",
        },
    ),
    (
        "revolve",
        Message {
            message_id: "ab-in-place-do-revolve",
        },
        Message {
            message_id: "ab-in-place-do-revolve-hint",
        },
    ),
    (
        "sweep",
        Message {
            message_id: "ab-in-place-do-sweep",
        },
        Message {
            message_id: "ab-in-place-do-sweep-hint",
        },
    ),
    (
        "sweepblend",
        Message {
            message_id: "ab-in-place-do-sweepblend",
        },
        Message {
            message_id: "ab-in-place-do-sweepblend-hint",
        },
    ),
    (
        "solid",
        Message {
            message_id: "ab-in-place-do-solid",
        },
        Message {
            message_id: "ab-in-place-do-solid-hint",
        },
    ),
    (
        "void",
        Message {
            message_id: "ab-in-place-do-void",
        },
        Message {
            message_id: "ab-in-place-do-void-hint",
        },
    ),
    (
        "makesolid",
        Message {
            message_id: "ab-in-place-do-makesolid",
        },
        Message {
            message_id: "ab-in-place-do-makesolid-hint",
        },
    ),
    (
        "makevoid",
        Message {
            message_id: "ab-in-place-do-makevoid",
        },
        Message {
            message_id: "ab-in-place-do-makevoid-hint",
        },
    ),
    (
        "plane",
        Message {
            message_id: "ab-in-place-do-plane",
        },
        Message {
            message_id: "ab-in-place-do-plane-hint",
        },
    ),
    (
        "workplane",
        Message {
            message_id: "ab-in-place-do-workplane",
        },
        Message {
            message_id: "ab-in-place-do-workplane-hint",
        },
    ),
    (
        "level",
        Message {
            message_id: "ab-in-place-do-level",
        },
        Message {
            message_id: "ab-in-place-do-level-hint",
        },
    ),
    (
        "outline",
        Message {
            message_id: "ab-in-place-do-outline",
        },
        Message {
            message_id: "ab-in-place-do-outline-hint",
        },
    ),
    (
        "top",
        Message {
            message_id: "ab-in-place-do-top",
        },
        Message {
            message_id: "ab-in-place-do-top-hint",
        },
    ),
    (
        "section",
        Message {
            message_id: "ab-in-place-do-section",
        },
        Message {
            message_id: "ab-in-place-do-section-hint",
        },
    ),
    (
        "move",
        Message {
            message_id: "ab-in-place-do-move",
        },
        Message {
            message_id: "ab-in-place-do-move-hint",
        },
    ),
    (
        "rotate",
        Message {
            message_id: "ab-in-place-do-rotate",
        },
        Message {
            message_id: "ab-in-place-do-rotate-hint",
        },
    ),
    (
        "mirror",
        Message {
            message_id: "ab-in-place-do-mirror",
        },
        Message {
            message_id: "ab-in-place-do-mirror-hint",
        },
    ),
    (
        "join",
        Message {
            message_id: "ab-in-place-do-join",
        },
        Message {
            message_id: "ab-in-place-do-join-hint",
        },
    ),
    (
        "separate",
        Message {
            message_id: "ab-in-place-do-separate",
        },
        Message {
            message_id: "ab-in-place-do-separate-hint",
        },
    ),
    (
        "cut",
        Message {
            message_id: "ab-in-place-do-cut",
        },
        Message {
            message_id: "ab-in-place-do-cut-hint",
        },
    ),
    (
        "delete",
        Message {
            message_id: "ab-in-place-do-delete",
        },
        Message {
            message_id: "ab-in-place-do-delete-hint",
        },
    ),
    (
        "finish",
        Message {
            message_id: "ab-in-place-do-finish",
        },
        Message {
            message_id: "ab-in-place-do-finish-hint",
        },
    ),
    (
        "cancel",
        Message {
            message_id: "ab-in-place-do-cancel",
        },
        Message {
            message_id: "ab-in-place-do-cancel-hint",
        },
    ),
];

struct Window {
    /// The dialog is open.
    asking: bool,
    name: String,
    category: Category,
    search: String,
    /// The chosen ready start and its numbers.
    start: Option<(&'static str, Vec<f64>)>,
    /// How far the plane is moved out.
    shift: f64,
}

thread_local! {
    static WINDOW: RefCell<Window> = const {
        RefCell::new(Window {
            asking: false,
            name: String::new(),
            category: Category::Wall,
            search: String::new(),
            start: None,
            shift: 0.0,
        })
    };
}

/// Opens the dialog, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.asking = !w.asking;
        w.search.clear();
        w.name.clear();
    });
}

/// A session began: the dialog has done its work.
pub fn session_opened() {
    WINDOW.with_borrow_mut(|w| {
        w.asking = false;
        w.start = None;
        w.shift = 0.0;
    });
}

/// The numbers the next start is placed with.
#[must_use]
pub fn start_values(start: &Start) -> Vec<f64> {
    WINDOW.with_borrow(|w| match &w.start {
        Some((id, values)) if *id == start.id => values.clone(),
        _ => usual(start),
    })
}

fn category_name(category: Category) -> Option<&'static Message> {
    CATEGORIES
        .iter()
        .find(|(c, _)| *c == category)
        .map(|(_, m)| m)
}

/// The dialog or the window of the session, whichever is open.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    let Some(tab) = cx.tab else {
        return;
    };
    let session = in_place::active(tab);
    WINDOW.with_borrow_mut(|w| {
        if !(session || w.asking) {
            return;
        }
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let materials: Vec<String> = cx
            .app
            .tab(tab)
            .map(|t| {
                Library::of(&t.document().snapshot())
                    .iter()
                    .map(|(_, m)| m.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let mut sent = Vec::new();
        let mut stays = true;
        let row = tokens(ui).metrics.row_height;
        let mut window = egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-in-place"))
            .collapsible(session)
            .resizable(false)
            .default_width(row * 13.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0));
        if !session {
            window = window.open(&mut stays);
        }
        window.show(ui.ctx(), |ui| {
            if session {
                in_place::with(tab, |s| body(ui, w, s, &materials, &say, &mut sent));
            } else {
                dialog(ui, w, &say, &mut sent);
            }
        });
        w.asking &= stays;
        cx.actions.extend(sent.into_iter().map(Action::Start));
    });
}

/// The name and the category of a new element.
fn dialog(ui: &mut Ui, w: &mut Window, say: &Say<'_>, sent: &mut Vec<Intent>) {
    kit::field(ui, &say.text(&NAME), |ui, label| {
        ui.add(kit::edit(&mut w.name).char_limit(256))
            .labelled_by(label);
    });
    kit::search_field(ui, &mut w.search, &say.text(&SEARCH));
    categories(ui, &mut w.category, &w.search, say);
    let fallback = category_name(w.category)
        .map(|m| say.text(m))
        .unwrap_or_default();
    ui.horizontal(|ui| {
        if kit::primary(ui, &say.text(&BEGIN), true).clicked() {
            let name = w.name.trim();
            let name = if name.is_empty() { &fallback } else { name };
            sent.push(
                Intent::new(commands::IN_PLACE_START)
                    .with("name", name.to_owned())
                    .with("category", w.category.name()),
            );
        }
    });
}

/// The categories that `search` finds, by field of work.
fn categories(ui: &mut Ui, chosen: &mut Category, search: &str, say: &Say<'_>) {
    let query = fold(search.trim());
    let row = tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("ab-in-place-categories")
        .max_height(row * 10.0)
        .show(ui, |ui| {
            for (discipline, title) in &DISCIPLINES {
                let title = say.text(title);
                let whole = fold(&title).contains(&query);
                let mut titled = false;
                for (category, name) in &CATEGORIES {
                    let label = say.text(name);
                    if category.discipline() != *discipline
                        || !(whole || fold(&label).contains(&query))
                    {
                        continue;
                    }
                    if !std::mem::replace(&mut titled, true) {
                        kit::muted(ui, title.as_str());
                    }
                    if ui.selectable_label(*chosen == *category, label).clicked() {
                        *chosen = *category;
                    }
                }
            }
        });
}

fn word(sent: &mut Vec<Intent>, word: &str) {
    sent.push(Intent::new(commands::IN_PLACE_DO).with("do", word.to_owned()));
}

/// The button of a word.
fn button(ui: &mut Ui, of: &str, enabled: bool, say: &Say<'_>, sent: &mut Vec<Intent>) {
    let Some((id, label, hint)) = WORDS.iter().find(|(id, ..)| *id == of) else {
        return;
    };
    let pressed = ui
        .add_enabled(enabled, egui::Button::new(say.text(label)))
        .on_hover_text(say.text(hint));
    if pressed.clicked() {
        word(sent, id);
    }
}

fn body(
    ui: &mut Ui,
    w: &mut Window,
    s: &mut Session,
    materials: &[String],
    say: &Say<'_>,
    sent: &mut Vec<Intent>,
) {
    heading(ui, s, say, sent);
    let row = tokens(ui).metrics.row_height;
    egui::ScrollArea::vertical()
        .id_salt("ab-in-place-session")
        .max_height(row * 20.0)
        .show(ui, |ui| {
            kit::section(ui, "in-place-forms", &say.text(&FORMS), |ui| {
                forms(ui, s, say);
            });
            if !s.selected.is_empty() {
                kit::section(ui, "in-place-selected", &say.text(&SELECTED), |ui| {
                    selected(ui, s, materials, say, sent);
                });
            }
            kit::section(ui, "in-place-next", &say.text(&NEXT), |ui| {
                ui.horizontal_wrapped(|ui| {
                    for of in ["extrude", "blend", "revolve", "sweep", "sweepblend"] {
                        button(ui, of, true, say, sent);
                    }
                });
                next(ui, s, materials, say);
            });
            kit::section(ui, "in-place-plane", &say.text(&PLANE), |ui| {
                plane(ui, w, s, say, sent);
            });
            kit::section(ui, "in-place-ready", &say.text(&READY), |ui| {
                ready(ui, w, say, sent);
            });
        });
}

/// The name, the category and how the element stands, with its end.
fn heading(ui: &mut Ui, s: &mut Session, say: &Say<'_>, sent: &mut Vec<Intent>) {
    kit::field(ui, &say.text(&NAME), |ui, label| {
        let mut name = s.def.header.name.clone();
        let typed = ui
            .add(kit::edit(&mut name).char_limit(256))
            .labelled_by(label);
        // An element has a name at every moment.
        if typed.changed() && !name.trim().is_empty() {
            s.def.header.name = name;
        }
    });
    kit::field(ui, &say.text(&CATEGORY), |ui, _| {
        let now = s.def.header.category;
        let mut chosen = now;
        kit::combo("in-place-category")
            .selected_text(category_name(now).map(|m| say.text(m)).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (category, name) in &CATEGORIES {
                    // A mass is a record of its own: an element there is does not become one.
                    let other = (*category == Category::Mass) != (now == Category::Mass);
                    if matches!(s.target, Target::Element(_)) && other {
                        continue;
                    }
                    ui.selectable_value(&mut chosen, *category, say.text(name));
                }
            });
        if chosen != now {
            s.def.header.category = chosen;
        }
    });
    if s.others > 0 {
        kit::note(ui, &say.with(&OTHERS, &[("count", s.others.to_string())]));
        ui.checkbox(&mut s.alone, say.text(&ALONE));
    }
    if s.def.forms.is_empty() {
        kit::note(ui, &say.text(&NO_FORMS));
    } else if s.problem().is_some() {
        let color = tokens(ui).colors.warning;
        kit::remark(ui, "warning", color, say.text(&PROBLEM));
    } else {
        kit::note(
            ui,
            &say.with(&VOLUME, &[("volume", say.number(s.volume(), 3))]),
        );
    }
    ui.horizontal(|ui| {
        let label = |of: &str| {
            WORDS
                .iter()
                .find(|(id, ..)| *id == of)
                .map(|(_, l, _)| say.text(l))
                .unwrap_or_default()
        };
        let ready = !s.def.forms.is_empty() && s.problem().is_none();
        let colors = tokens(ui).colors;
        let text = egui::RichText::new(label("finish")).color(colors.on_accent);
        let finish = egui::Button::new(text).fill(colors.success);
        if ui.add_enabled(ready, finish).clicked() {
            word(sent, "finish");
        }
        if kit::danger(ui, &label("cancel")).clicked() {
            word(sent, "cancel");
        }
    });
}

/// The forms, each a line that selects it; with Shift or Ctrl beside the others.
fn forms(ui: &mut Ui, s: &mut Session, say: &Say<'_>) {
    let (mut solids, mut voids) = (0, 0);
    let mut picked = None;
    for f in &s.def.forms {
        let (count, name) = match f.kind {
            FormKind::Solid => (&mut solids, &SOLID_ITEM),
            FormKind::Void => (&mut voids, &VOID_ITEM),
        };
        *count += 1;
        let mut label = say.with(name, &[("number", count.to_string())]);
        if f.joined.is_some() {
            label = format!("{label} ({})", say.text(&JOINED));
        }
        if ui
            .selectable_label(s.selected.contains(&f.key), label)
            .clicked()
        {
            picked = Some(f.key.clone());
        }
    }
    if let Some(key) = picked {
        let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        s.tool = in_place::Tool::Select;
        if !add {
            s.selected = vec![key];
        } else if s.selected.contains(&key) {
            s.selected.retain(|k| *k != key);
        } else {
            s.selected.push(key);
        }
    }
}

/// A number typed or dragged in `unit`s; the new one while it changes.
fn dial(
    ui: &mut Ui,
    label: &str,
    value: f64,
    unit: f64,
    range: std::ops::RangeInclusive<f64>,
) -> Option<f64> {
    let mut shown = value / unit;
    // Degrees and percents are whole numbers, meters go to the millimeter.
    let whole = unit < 0.5;
    let changed = kit::field(ui, label, |ui, label| {
        ui.add(
            kit::number(&mut shown)
                .range(range)
                .max_decimals(if whole { 1 } else { 3 })
                .speed(if whole { 1.0 } else { 0.01 }),
        )
        .labelled_by(label)
        .changed()
    });
    changed.then_some(shown * unit)
}

const DEGREE: f64 = std::f64::consts::PI / 180.0;
/// The most a number of a form may be, in meters.
const FAR: f64 = 1000.0;

fn dial_field(of: Dial) -> (&'static Message, f64, std::ops::RangeInclusive<f64>) {
    match of {
        Dial::Start => (&START, 1.0, -FAR..=FAR),
        Dial::End => (&END, 1.0, -FAR..=FAR),
        Dial::Taper => (&TAPER, 0.01, 1.0..=10_000.0),
        Dial::Twist => (&TWIST, DEGREE, -3600.0..=3600.0),
        Dial::From => (&FROM, DEGREE, -360.0..=360.0),
        Dial::Angle => (&ANGLE, DEGREE, -360.0..=360.0),
        Dial::Rise => (&RISE, 1.0, -FAR..=FAR),
    }
}

/// What the selected forms are made of and what can be done with them.
fn selected(
    ui: &mut Ui,
    s: &mut Session,
    materials: &[String],
    say: &Say<'_>,
    sent: &mut Vec<Intent>,
) {
    let one = match s.selected.as_slice() {
        [key] => s.def.forms.iter().find(|f| f.key == *key).cloned(),
        _ => None,
    };
    if let Some(f) = &one {
        for (of, value) in forming::dials(&s.def, &f.key).unwrap_or_default() {
            let (label, unit, range) = dial_field(of);
            if let Some(typed) = dial(ui, &say.text(label), value, unit, range) {
                // A number that cannot be is not taken; the form shows it.
                let _ = s.set_dial(of, typed);
            }
        }
        if f.kind == FormKind::Solid {
            let mut name = f.material.clone();
            if material(ui, "in-place-material", &mut name, materials, say) {
                let keys = s.selected.clone();
                let _ = s.change(|def| forming::set_material(def, &keys, &name));
            }
            visibility(ui, s, f, say);
        } else {
            cut_list(ui, s, f, say);
        }
    }
    let solids = s.of_kind(FormKind::Solid).len();
    let voids = s.of_kind(FormKind::Void).len();
    ui.horizontal_wrapped(|ui| {
        button(ui, "outline", one.is_some(), say, sent);
        if one.as_ref().is_some_and(|f| f.path.is_some()) {
            button(ui, "section", true, say, sent);
        }
        if one.as_ref().is_some_and(|f| f.end_profile.is_some()) {
            button(ui, "top", true, say, sent);
        }
        for of in ["move", "rotate", "mirror"] {
            button(ui, of, true, say, sent);
        }
        button(ui, "makevoid", solids > 0, say, sent);
        button(ui, "makesolid", voids > 0, say, sent);
        button(ui, "join", solids > 1 && voids == 0, say, sent);
        let joined = |k: &String| {
            s.def
                .forms
                .iter()
                .any(|f| f.key == *k && f.joined.is_some())
        };
        button(ui, "separate", s.selected.iter().any(joined), say, sent);
        button(ui, "delete", true, say, sent);
    });
}

/// The material of a form by name: one of the project's, or the word the family gives it. Whether
/// it changed.
fn material(ui: &mut Ui, salt: &str, name: &mut String, all: &[String], say: &Say<'_>) -> bool {
    let before = name.clone();
    kit::field(ui, &say.text(&MATERIAL), |ui, _| {
        kit::combo(salt)
            .selected_text(name.as_str())
            .show_ui(ui, |ui| {
                for m in ["body"].into_iter().chain(all.iter().map(String::as_str)) {
                    ui.selectable_value(name, m.to_owned(), m);
                }
            });
    });
    *name != before
}

/// In which views and from which detail level on a form shows.
fn visibility(ui: &mut Ui, s: &mut Session, f: &FormDef, say: &Say<'_>) {
    let v = &f.visibility;
    let shows = |view: ViewKind| v.views.is_empty() || v.views.contains(&view);
    let (mut plan, mut solid) = (shows(ViewKind::Plan), shows(ViewKind::ThreeD));
    let from = v
        .details
        .iter()
        .min_by_key(|d| d.code())
        .copied()
        .unwrap_or_default();
    let mut least = from;
    kit::field(ui, &say.text(&SHOW), |ui, _| {
        ui.checkbox(&mut plan, say.text(&IN_PLAN));
        ui.checkbox(&mut solid, say.text(&IN_3D));
    });
    let levels = [
        (Detail::Low, &DETAIL_LOW),
        (Detail::Medium, &DETAIL_MEDIUM),
        (Detail::High, &DETAIL_HIGH),
    ];
    kit::field(ui, &say.text(&DETAIL), |ui, _| {
        let now = levels.iter().find(|(d, _)| *d == least);
        kit::combo("in-place-detail")
            .selected_text(now.map(|(_, m)| say.text(m)).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (d, m) in &levels {
                    ui.selectable_value(&mut least, *d, say.text(m));
                }
            });
    });
    let same = (plan, solid) == (shows(ViewKind::Plan), shows(ViewKind::ThreeD)) && least == from;
    // A form that shows nowhere could not be found again.
    if same || !(plan || solid) {
        return;
    }
    let sides = [
        ViewKind::Front,
        ViewKind::Back,
        ViewKind::Left,
        ViewKind::Right,
    ];
    let views = if plan && solid {
        Vec::new()
    } else if plan {
        vec![ViewKind::Plan]
    } else {
        sides.into_iter().chain([ViewKind::ThreeD]).collect()
    };
    let details = if least == Detail::Low {
        Vec::new()
    } else {
        levels
            .iter()
            .map(|(d, _)| *d)
            .filter(|d| d.code() >= least.code())
            .collect()
    };
    let new = Visibility {
        details,
        views,
        when: v.when.clone(),
    };
    let keys = s.selected.clone();
    let _ = s.change(|def| forming::set_visibility(def, &keys, &new));
}

/// The solids a void cuts, each with a tick.
fn cut_list(ui: &mut Ui, s: &mut Session, f: &FormDef, say: &Say<'_>) {
    kit::muted(ui, say.text(&CUTS));
    let solids: Vec<String> = s
        .def
        .forms
        .iter()
        .filter(|o| o.kind == FormKind::Solid)
        .map(|o| o.key.clone())
        .collect();
    for (k, key) in solids.iter().enumerate() {
        let cuts = forming::cuts(&s.def, &f.key, key);
        let mut on = cuts;
        let label = say.with(&SOLID_ITEM, &[("number", (k + 1).to_string())]);
        ui.checkbox(&mut on, label);
        if on != cuts {
            let _ = s.change(|def| forming::set_cut(def, &f.key, key, on));
        }
    }
}

/// The numbers the next form is made with.
fn next(ui: &mut Ui, s: &mut Session, materials: &[String], say: &Say<'_>) {
    ui.horizontal(|ui| {
        ui.radio_value(&mut s.void, false, say.text(&SOLID));
        ui.radio_value(&mut s.void, true, say.text(&VOID));
    });
    let n = &mut s.numbers;
    for (of, value) in [
        (Dial::Start, &mut n.start),
        (Dial::End, &mut n.end),
        (Dial::Taper, &mut n.taper),
        (Dial::Twist, &mut n.twist),
        (Dial::Angle, &mut n.angle),
        (Dial::Rise, &mut n.rise),
    ] {
        let (label, unit, range) = dial_field(of);
        if let Some(typed) = dial(ui, &say.text(label), *value, unit, range) {
            *value = typed;
        }
    }
    let presets = [
        (Preset::Rectangle, &RECTANGLE),
        (Preset::Circle, &CIRCLE),
        (Preset::Rounded, &ROUNDED),
        (Preset::Angle, &L_SHAPE),
    ];
    kit::field(ui, &say.text(&SECTION), |ui, _| {
        let now = presets.iter().find(|(p, _)| *p == n.section);
        kit::combo("in-place-section")
            .selected_text(now.map(|(_, m)| say.text(m)).unwrap_or_default())
            .show_ui(ui, |ui| {
                for (p, m) in &presets {
                    ui.selectable_value(&mut n.section, *p, say.text(m));
                }
            });
    });
    for (label, value, unit, range) in [
        (&WIDTH, &mut n.width, 1.0, 0.001..=100.0),
        (&HEIGHT, &mut n.height, 1.0, 0.001..=100.0),
        (&END_SIZE, &mut n.end_size, 0.01, 1.0..=10_000.0),
    ] {
        if let Some(typed) = dial(ui, &say.text(label), *value, unit, range) {
            *value = typed;
        }
    }
    kit::field(ui, &say.text(&SIDES), |ui, label| {
        ui.add(kit::number(&mut n.sides).range(3..=64))
            .labelled_by(label);
    });
    kit::field(ui, &say.text(&COPIES), |ui, label| {
        ui.add(kit::number(&mut n.copies).range(0..=forming::MAX_COPIES))
            .labelled_by(label);
    });
    material(
        ui,
        "in-place-next-material",
        &mut n.material,
        materials,
        say,
    );
}

/// The plane the next outlines lie on.
fn plane(ui: &mut Ui, w: &mut Window, s: &mut Session, say: &Say<'_>, sent: &mut Vec<Intent>) {
    kit::note(
        ui,
        &say.text(if s.on_level {
            &PLANE_LEVEL
        } else {
            &PLANE_FACE
        }),
    );
    ui.horizontal_wrapped(|ui| {
        if ui.button(say.text(&PLANE_PICK)).clicked() {
            word(sent, "plane");
        }
        button(ui, "workplane", true, say, sent);
        button(ui, "level", !s.on_level, say, sent);
    });
    if let Some(by) = dial(ui, &say.text(&PLANE_SHIFT), w.shift, 1.0, -FAR..=FAR) {
        // The plane follows the number as it is dragged.
        s.shift_plane(by - w.shift);
        w.shift = by;
    }
    if s.on_level {
        w.shift = 0.0;
    }
}

/// The ready starts: one is chosen, its numbers are set and the next click places it.
fn ready(ui: &mut Ui, w: &mut Window, say: &Say<'_>, sent: &mut Vec<Intent>) {
    let name = |id: &str| {
        START_NAMES
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, m)| say.text(m))
            .unwrap_or_default()
    };
    ui.horizontal_wrapped(|ui| {
        for start in &STARTS {
            let on = w.start.as_ref().is_some_and(|(id, _)| *id == start.id);
            if ui.selectable_label(on, name(start.id)).clicked() {
                w.start = Some((start.id, usual(start)));
                word(sent, &format!("start:{}", start.id));
            }
        }
    });
    let Some((id, values)) = &mut w.start else {
        return;
    };
    let Some(start) = STARTS.iter().find(|s| s.id == *id) else {
        return;
    };
    let mut changed = false;
    for (n, value) in start.numbers.iter().zip(values.iter_mut()) {
        if let Some(typed) = number_field(ui, n, *value, say) {
            *value = typed;
            changed = true;
        }
    }
    // The shape at the pointer follows the numbers.
    if ui.button(say.text(&PLACE)).clicked() || changed {
        word(sent, &format!("start:{id}"));
    }
}

fn number_field(ui: &mut Ui, n: &Number, value: f64, say: &Say<'_>) -> Option<f64> {
    let label = NUMBER_NAMES
        .iter()
        .find(|(k, _)| *k == n.id)
        .map(|(_, m)| say.text(m))
        .unwrap_or_default();
    let (unit, sign) = match n.measure {
        Measure::Length => (1.0, " (m)"),
        Measure::Angle => (DEGREE, " (°)"),
        Measure::Part => (0.01, " (%)"),
        Measure::Count => (1.0, ""),
    };
    let range = n.range.0 / unit..=n.range.1 / unit;
    if n.measure == Measure::Count {
        let mut shown = value;
        let changed = kit::field(ui, &label, |ui, label| {
            ui.add(
                kit::number(&mut shown)
                    .range(range)
                    .max_decimals(0)
                    .speed(0.1),
            )
            .labelled_by(label)
            .changed()
        });
        return changed.then_some(shown.round());
    }
    dial(ui, &format!("{label}{sign}"), value, unit, range)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_category_start_and_number_has_a_name() {
        for c in Category::ALL.into_iter().filter(|c| c.in_place()) {
            assert!(category_name(c).is_some(), "{}", c.name());
        }
        for s in &STARTS {
            assert!(START_NAMES.iter().any(|(k, _)| *k == s.id), "{}", s.id);
            for n in s.numbers {
                assert!(NUMBER_NAMES.iter().any(|(k, _)| *k == n.id), "{}", n.id);
            }
        }
    }
}
