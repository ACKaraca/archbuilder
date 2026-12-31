//! The type editor: a panel that edits the types of the document. It shows the type of the
//! selected wall, floor, door or window (else the kind and type chosen in the panel), with its
//! name and, for a wall type, its function flags; for a wall or floor type a table of its layers
//! (function, material, thickness, core marker; add, remove, move up and down), the total
//! thickness and a section strip of the layers drawn to scale with the core boundary; for a door
//! or window type its size, frame, operation and sill. Duplicate, rename and delete work on the
//! shown type; deleting a type in use asks for the type its objects get instead.
//!
//! Edits are kept in a draft that is checked as it is typed, with a message that says what to
//! change, and become one `archbuilder.type.set` on Apply, so every object of the type changes
//! with it in one undo step.

use arc_app::application::TabId;
use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::egui::{self, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use arc_ui::theme::tokens;
use arc_ui::{Intent, Localize};
use archbuilder_commands::element_type::{TYPE_DELETE, TYPE_DUPLICATE, TYPE_SET};
use archbuilder_model::element_type::{
    self as et, Exposure, Function, InsertType, Layer, Layers, TypeKind, WallType, Wrap,
};
use archbuilder_model::insert::Operation;
use archbuilder_model::material::Library;
use archbuilder_model::roof::{EaveCut, RafterCut};
use archbuilder_model::sash::Sashes;
use archbuilder_model::{spatial, types};

use crate::circ_types::{self, CircKind};
use crate::properties::{kit, picture};
use crate::sash_panel::Outer;

/// A message of the application.
pub(crate) struct Message {
    pub(crate) message_id: &'static str,
}

const KIND_LABELS: [(TypeKind, Message); 5] = [
    (
        TypeKind::Wall,
        Message {
            message_id: "ab-types-kind-wall",
        },
    ),
    (
        TypeKind::Floor,
        Message {
            message_id: "ab-types-kind-floor",
        },
    ),
    (
        TypeKind::Door,
        Message {
            message_id: "ab-types-kind-door",
        },
    ),
    (
        TypeKind::Window,
        Message {
            message_id: "ab-types-kind-window",
        },
    ),
    (
        TypeKind::Family,
        Message {
            message_id: "ab-types-kind-family",
        },
    ),
];
const FUNCTION_LABELS: [(Function, Message); 5] = [
    (
        Function::Structure,
        Message {
            message_id: "ab-layer-structure",
        },
    ),
    (
        Function::Substrate,
        Message {
            message_id: "ab-layer-substrate",
        },
    ),
    (
        Function::Thermal,
        Message {
            message_id: "ab-layer-thermal",
        },
    ),
    (
        Function::Membrane,
        Message {
            message_id: "ab-layer-membrane",
        },
    ),
    (
        Function::Finish,
        Message {
            message_id: "ab-layer-finish",
        },
    ),
];
const PANES: Message = Message {
    message_id: "ab-sash-panes",
};
const OPERATION_LABELS: [(Operation, Message); 9] = [
    (
        Operation::SingleSwing,
        Message {
            message_id: "ab-op-single-swing",
        },
    ),
    (
        Operation::DoubleSwing,
        Message {
            message_id: "ab-op-double-swing",
        },
    ),
    (
        Operation::Sliding,
        Message {
            message_id: "ab-op-sliding",
        },
    ),
    (
        Operation::Fixed,
        Message {
            message_id: "ab-op-fixed",
        },
    ),
    (
        Operation::Casement,
        Message {
            message_id: "ab-op-casement",
        },
    ),
    (
        Operation::Folding,
        Message {
            message_id: "ab-op-folding",
        },
    ),
    (
        Operation::Awning,
        Message {
            message_id: "ab-op-awning",
        },
    ),
    (
        Operation::Hopper,
        Message {
            message_id: "ab-op-hopper",
        },
    ),
    (
        Operation::Pivot,
        Message {
            message_id: "ab-op-pivot",
        },
    ),
];
const CIRC_LABELS: [(CircKind, Message); 2] = [
    (
        CircKind::Railing,
        Message {
            message_id: "ab-types-kind-railing",
        },
    ),
    (
        CircKind::Ramp,
        Message {
            message_id: "ab-types-kind-ramp",
        },
    ),
];
const PROFILE_LABELS: [(archbuilder_model::railing::Profile, Message); 2] = [
    (
        archbuilder_model::railing::Profile::Square,
        Message {
            message_id: "ab-types-profile-square",
        },
    ),
    (
        archbuilder_model::railing::Profile::Round,
        Message {
            message_id: "ab-types-profile-round",
        },
    ),
];
const CORNER_LABELS: [(archbuilder_model::railing::Corner, Message); 2] = [
    (
        archbuilder_model::railing::Corner::Miter,
        Message {
            message_id: "ab-types-corner-miter",
        },
    ),
    (
        archbuilder_model::railing::Corner::Fillet,
        Message {
            message_id: "ab-types-corner-fillet",
        },
    ),
];
const RAIL_PROFILE: Message = Message {
    message_id: "ab-types-rail-profile",
};
const BALUSTER_PROFILE: Message = Message {
    message_id: "ab-types-baluster-profile",
};
const CORNER: Message = Message {
    message_id: "ab-types-corner",
};
const CIRC_INVALID: Message = Message {
    message_id: "ab-types-circ-invalid",
};
const TYPE_LABEL: Message = Message {
    message_id: "ab-types-type",
};
const NAME: Message = Message {
    message_id: "ab-types-name",
};
const RENAME: Message = Message {
    message_id: "ab-types-rename",
};
const AT_ONCE: Message = Message {
    message_id: "ab-types-at-once",
};
const DUPLICATE: Message = Message {
    message_id: "ab-types-duplicate",
};
const DELETE: Message = Message {
    message_id: "ab-types-delete",
};
const REPLACE_WITH: Message = Message {
    message_id: "ab-types-replace-with",
};
const IN_USE: Message = Message {
    message_id: "ab-types-in-use",
};
const EXTERIOR: Message = Message {
    message_id: "ab-types-exterior",
};
const INTERIOR: Message = Message {
    message_id: "ab-types-interior",
};
const LOAD_BEARING: Message = Message {
    message_id: "ab-types-load-bearing",
};
const ROOM_BOUNDING: Message = Message {
    message_id: "ab-types-room-bounding",
};
const WRAP_ENDS: Message = Message {
    message_id: "ab-types-wrap-ends",
};
const WRAP_INSERTS: Message = Message {
    message_id: "ab-types-wrap-inserts",
};
const WRAP_LABELS: [(Wrap, Message); 4] = [
    (
        Wrap::None,
        Message {
            message_id: "ab-types-wrap-none",
        },
    ),
    (
        Wrap::Exterior,
        Message {
            message_id: "ab-types-wrap-exterior",
        },
    ),
    (
        Wrap::Interior,
        Message {
            message_id: "ab-types-wrap-interior",
        },
    ),
    (
        Wrap::Both,
        Message {
            message_id: "ab-types-wrap-both",
        },
    ),
];
const EAVE_CUT: Message = Message {
    message_id: "ab-types-eave-cut",
};
const FASCIA_DEPTH: Message = Message {
    message_id: "ab-types-fascia-depth-mm",
};
const EAVE_LABELS: [(RafterCut, Message); 4] = [
    (
        RafterCut::Plumb,
        Message {
            message_id: "ab-types-eave-plumb",
        },
    ),
    (
        RafterCut::Square,
        Message {
            message_id: "ab-types-eave-square",
        },
    ),
    (
        RafterCut::TwoCutPlumb,
        Message {
            message_id: "ab-types-eave-two-cut-plumb",
        },
    ),
    (
        RafterCut::TwoCutSquare,
        Message {
            message_id: "ab-types-eave-two-cut-square",
        },
    ),
];
const LAYERS_BACK: Message = Message {
    message_id: "ab-types-layers-back",
};
const LAYERS_HEADING: Message = Message {
    message_id: "ab-types-layers",
};
const CORE: Message = Message {
    message_id: "ab-types-core",
};
const FUNCTION: Message = Message {
    message_id: "ab-types-function",
};
const MATERIAL: Message = Message {
    message_id: "ab-types-material",
};
const THICKNESS: Message = Message {
    message_id: "ab-types-thickness-mm",
};
const ADD_LAYER: Message = Message {
    message_id: "ab-types-add-layer",
};
const TOTAL: Message = Message {
    message_id: "ab-types-total",
};
const APPLY: Message = Message {
    message_id: "ab-types-apply",
};
const REVERT: Message = Message {
    message_id: "ab-types-revert",
};
const WIDTH: Message = Message {
    message_id: "ab-types-width-mm",
};
const HEIGHT: Message = Message {
    message_id: "ab-types-height-mm",
};
const FRAME_WIDTH: Message = Message {
    message_id: "ab-types-frame-width-mm",
};
const FRAME_DEPTH: Message = Message {
    message_id: "ab-types-frame-depth-mm",
};
const OPERATION: Message = Message {
    message_id: "ab-types-operation",
};
const SILL: Message = Message {
    message_id: "ab-types-sill-mm",
};
const DATA_INVALID: Message = Message {
    message_id: "ab-types-data-invalid",
};
const NUMBER_INVALID: Message = Message {
    message_id: "ab-types-number-invalid",
};
const CORE_GAP: Message = Message {
    message_id: "ab-types-core-gap",
};
const EXTERIOR_SIDE: Message = Message {
    message_id: "ab-types-exterior-side",
};
const TOP_SIDE: Message = Message {
    message_id: "ab-types-top-side",
};
const EMPTY_HINT: Message = Message {
    message_id: "ab-types-empty-hint",
};
const IDENTITY: Message = Message {
    message_id: "ab-types-section-identity",
};
const DIMENSIONS: Message = Message {
    message_id: "ab-types-section-dimensions",
};
const BEHAVIOR: Message = Message {
    message_id: "ab-types-section-behavior",
};
const LAYER_UP: Message = Message {
    message_id: "ab-types-layer-up",
};
const LAYER_DOWN: Message = Message {
    message_id: "ab-types-layer-down",
};
const LAYER_REMOVE: Message = Message {
    message_id: "ab-types-layer-remove",
};
const EMPTY: Message = Message {
    message_id: "ab-types-empty",
};

const EDIT_TYPE: Message = Message {
    message_id: "ab-types-edit",
};
const EDIT_LAYERS: Message = Message {
    message_id: "ab-types-edit-layers",
};
const OK: Message = Message {
    message_id: "ab-types-ok",
};
const CANCEL: Message = Message {
    message_id: "ab-types-cancel",
};
const THERMAL: Message = Message {
    message_id: "ab-types-thermal",
};
const THERMAL_UNKNOWN: Message = Message {
    message_id: "ab-types-thermal-unknown",
};

/// The most keynotes listed at once.
const MAX_LISTED: usize = 500;
/// The groups of the type data, by the index a row names.
const DATA_GROUPS: [Message; 4] = [
    Message {
        message_id: "ab-types-group-identity",
    },
    Message {
        message_id: "ab-types-group-codes",
    },
    Message {
        message_id: "ab-types-group-performance",
    },
    Message {
        message_id: "ab-types-group-cost",
    },
];
/// The type data: the field, its label and its group.
const DATA_ROWS: [(&str, Message, usize); 10] = [
    (
        "type_mark",
        Message {
            message_id: "ab-type-data-type-mark",
        },
        0,
    ),
    (
        "manufacturer",
        Message {
            message_id: "ab-type-data-manufacturer",
        },
        0,
    ),
    (
        "product_model",
        Message {
            message_id: "ab-type-data-product-model",
        },
        0,
    ),
    (
        "url",
        Message {
            message_id: "ab-type-data-url",
        },
        0,
    ),
    (
        "description",
        Message {
            message_id: "ab-type-data-description",
        },
        0,
    ),
    (
        "comments",
        Message {
            message_id: "ab-type-data-comments",
        },
        0,
    ),
    (
        "keynote",
        Message {
            message_id: "ab-type-data-keynote",
        },
        1,
    ),
    (
        "ifc_predefined_type",
        Message {
            message_id: "ab-type-data-ifc-predefined",
        },
        1,
    ),
    (
        et::FIRE_RATING_FIELD,
        Message {
            message_id: "ab-type-data-fire-rating",
        },
        2,
    ),
    (
        et::COST_FIELD,
        Message {
            message_id: "ab-type-data-cost",
        },
        3,
    ),
];
const DATA: Message = Message {
    message_id: "ab-types-data",
};
const DATA_SEARCH: Message = Message {
    message_id: "ab-types-data-search",
};
const DATA_SORTED: Message = Message {
    message_id: "ab-types-data-az",
};
const JOINS: Message = Message {
    message_id: "ab-types-layer-joins",
};
const JOINS_ENDS: Message = Message {
    message_id: "ab-types-layer-wraps-ends",
};
const JOINS_INSERTS: Message = Message {
    message_id: "ab-types-layer-wraps-inserts",
};
const JOINS_BOTH: Message = Message {
    message_id: "ab-types-layer-wraps-both",
};

/// What a wall layer does at joins and edges: its priority follows its function, and a layer
/// outside the core wraps where the type wraps its side.
fn layer_note(localize: &dyn Localize, draft: &Draft, k: usize) -> String {
    let core: Vec<usize> = (0..draft.rows.len())
        .filter(|i| draft.rows[*i].core)
        .collect();
    let exterior = core.first().is_some_and(|first| k < *first);
    let interior = core.last().is_some_and(|last| k > *last);
    let wraps = |wrap: Wrap| match wrap {
        Wrap::None => false,
        Wrap::Exterior => exterior,
        Wrap::Interior => interior,
        Wrap::Both => exterior || interior,
    };
    let row = draft.rows.get(k);
    let thick = row.is_some_and(|r| r.function != Function::Membrane);
    let message = match (
        thick && wraps(draft.wrap_ends),
        thick && wraps(draft.wrap_inserts),
    ) {
        (true, true) => &JOINS_BOTH,
        (true, false) => &JOINS_ENDS,
        (false, true) => &JOINS_INSERTS,
        (false, false) => &JOINS,
    };
    let priority = row.map_or(0, |r| archbuilder_model::layered::rank(r.function));
    say(
        localize,
        message,
        &[("n", arc_base::error::Value::Int(i64::from(priority) + 1))],
    )
}

const ASSEMBLY_CODE: Message = Message {
    message_id: "ab-type-data-assembly-code",
};

/// The identity data of the type: searched by label, in foldable groups or from A to Z. The
/// assembly code is the classification of the type, set by its own command.
fn type_data(
    ui: &mut Ui,
    snapshot: &Snapshot,
    localize: &dyn Localize,
    id: ObjectId,
    values: &mut [String],
) {
    let state = egui::Id::unique("archbuilder-types-data-view");
    let (mut search, mut sorted): (String, bool) =
        ui.data_mut(|d| d.get_temp(state)).unwrap_or_default();
    ui.horizontal(|ui| {
        let label = ui.label(say(localize, &DATA_SEARCH, &[])).id;
        let width = ui.spacing().interact_size.x * 3.0;
        ui.add(kit::edit(&mut search).desired_width(width))
            .labelled_by(label);
        ui.checkbox(&mut sorted, say(localize, &DATA_SORTED, &[]));
    });
    ui.data_mut(|d| d.insert_temp(state, (search.clone(), sorted)));
    let wanted = search.trim().to_lowercase();
    let mut rows: Vec<(String, &str, usize, &mut String)> = DATA_ROWS
        .iter()
        .zip(values)
        .map(|((field, label, group), value)| (say(localize, label, &[]), *field, *group, value))
        .filter(|(label, ..)| label.to_lowercase().contains(&wanted))
        .collect();
    let codes = archbuilder_model::classification::all(snapshot);
    let own = id.to_string();
    let code = codes
        .iter()
        .filter(|c| c.of == own)
        .map(|c| format!("{} {}", c.system, c.code))
        .collect::<Vec<_>>()
        .join(", ");
    let assembly = say(localize, &ASSEMBLY_CODE, &[]);
    let coded = !code.is_empty() && assembly.to_lowercase().contains(&wanted);
    let notes = archbuilder_model::keynote::all(snapshot);
    let row = |ui: &mut Ui, label: &str, field: &str, value: &mut String| {
        if field != "keynote" || notes.is_empty() {
            text_field(ui, label, value);
            return;
        }
        kit::field(ui, label, |ui, label| {
            kit::combo("archbuilder-types-keynote")
                .selected_text(value.clone())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    ui.selectable_value(value, String::new(), "");
                    for note in notes.iter().take(MAX_LISTED) {
                        let shown = format!("{} {}", note.key, note.text);
                        ui.selectable_value(value, note.key.clone(), shown);
                    }
                })
                .response
                .labelled_by(label);
        });
    };
    if sorted {
        rows.sort_by_key(|(label, ..)| label.to_lowercase());
        for (label, field, _, value) in rows {
            row(ui, &label, field, value);
        }
        if coded {
            kit::note(ui, &format!("{assembly}: {code}"));
        }
        return;
    }
    for (group, title) in DATA_GROUPS.iter().enumerate() {
        let coded = coded && group == 1;
        if !coded && rows.iter().all(|(_, _, g, _)| *g != group) {
            continue;
        }
        egui::CollapsingHeader::new(say(localize, title, &[]))
            .id_salt(("archbuilder-types-data", group))
            .default_open(true)
            .open((!wanted.is_empty()).then_some(true))
            .show(ui, |ui| {
                for (label, field, _, value) in rows.iter_mut().filter(|r| r.2 == group) {
                    row(ui, label, field, value);
                }
                if coded {
                    kit::note(ui, &format!("{assembly}: {code}"));
                }
            });
    }
}

pub(crate) fn say(
    localize: &dyn Localize,
    message: &Message,
    args: &[(&str, arc_base::error::Value)],
) -> String {
    localize
        .message(message.message_id, args)
        .unwrap_or_else(|| message.message_id.to_owned())
}

/// One row of the layer table being edited: the texts as typed.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    function: Function,
    material: String,
    thickness: String,
    core: bool,
}

/// The values of the shown type as edited.
#[derive(Debug, Clone, PartialEq)]
struct Draft {
    id: ObjectId,
    name: String,
    rows: Vec<Row>,
    exposure: Exposure,
    load_bearing: bool,
    room_bounding: bool,
    wrap_ends: Wrap,
    wrap_inserts: Wrap,
    sizes: [String; 5],
    operation: Operation,
    /// Door and window types: the division into panes.
    sashes: Option<Sashes>,
    /// Roof types: how the eave ends are cut, and the fascia depth in millimeters as typed.
    rafter_cut: RafterCut,
    fascia: String,
    /// The type data as typed, in the order of [`DATA_ROWS`].
    data: Vec<String>,
    /// Library materials chosen for layers, not yet in the project.
    taken: Vec<crate::material_browser::Taken>,
}

fn mm(meters: f64) -> String {
    let v = (meters * 1000.0 * 100.0).round() / 100.0;
    if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        format!("{v}")
    }
}

/// Millimeters typed as text, with a comma or a point as the decimal separator.
fn meters(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| v / 1000.0)
}

impl Draft {
    fn of(snapshot: &Snapshot, kind: TypeKind, id: ObjectId) -> Option<Self> {
        let object = spatial::get(snapshot, id)?;
        let mut draft = Self {
            id,
            name: et::name(&object).to_owned(),
            rows: Vec::new(),
            exposure: Exposure::Exterior,
            load_bearing: false,
            room_bounding: true,
            wrap_ends: Wrap::None,
            wrap_inserts: Wrap::None,
            sizes: Default::default(),
            operation: Operation::SingleSwing,
            sashes: None,
            rafter_cut: RafterCut::Plumb,
            fascia: mm(EaveCut::default().fascia_depth),
            taken: Vec::new(),
            data: DATA_ROWS
                .iter()
                .map(|(field, ..)| et::data(snapshot, &object, field))
                .collect(),
        };
        if kind == TypeKind::Roof {
            let cut = EaveCut::from_values(&object.values);
            draft.rafter_cut = cut.cut;
            draft.fascia = mm(cut.fascia_depth);
        }
        if kind == TypeKind::Family {
            // The values of a family type are listed beside the name; they change through
            // `archbuilder.type.set` with `values`.
        } else if kind.layered() {
            let layers = Layers::from_values(&object.values)?;
            draft.rows = layers
                .layers
                .iter()
                .enumerate()
                .map(|(k, l)| Row {
                    function: l.function,
                    material: l.material.clone(),
                    thickness: mm(l.thickness),
                    core: (layers.core.0..layers.core.1).contains(&k),
                })
                .collect();
            if let Some(w) = WallType::from_values(&object.values) {
                draft.exposure = w.exposure;
                draft.load_bearing = w.load_bearing;
                draft.room_bounding = w.room_bounding;
                draft.wrap_ends = w.wrap_ends;
                draft.wrap_inserts = w.wrap_inserts;
            }
        } else {
            let t = InsertType::from_values(&object.values)?;
            draft.sizes = [t.width, t.height, t.frame_width, t.frame_depth, t.sill].map(mm);
            draft.operation = t.operation;
            draft.sashes =
                types::text(&object.values, types::insert_type::SASHES).and_then(Sashes::parse);
        }
        Some(draft)
    }

    /// The layers of the table, or the reason they cannot be applied.
    fn layers(&self, localize: &dyn Localize) -> Result<Layers, String> {
        let mut layers = Vec::with_capacity(self.rows.len());
        for (k, row) in self.rows.iter().enumerate() {
            let thickness = meters(&row.thickness).ok_or_else(|| {
                say(
                    localize,
                    &NUMBER_INVALID,
                    &[(
                        "layer",
                        arc_base::error::Value::Int(i64::try_from(k + 1).unwrap_or(0)),
                    )],
                )
            })?;
            layers.push(Layer::new(row.function, &row.material, thickness));
        }
        let marked: Vec<usize> = (0..self.rows.len())
            .filter(|k| self.rows[*k].core)
            .collect();
        let core = match (marked.first(), marked.last()) {
            (Some(&a), Some(&b)) if b - a + 1 == marked.len() => (a, b + 1),
            (Some(_), Some(_)) => return Err(say(localize, &CORE_GAP, &[])),
            _ => (0, 0),
        };
        let layers = Layers { layers, core };
        match layers.problems().first() {
            Some(error) => {
                let args: Vec<(&str, arc_base::error::Value)> = error
                    .arguments()
                    .iter()
                    .map(|(k, v)| (*k, v.clone()))
                    .collect();
                Err(localize
                    .message(error.message_id(), &args)
                    .unwrap_or_else(|| error.code().to_owned()))
            }
            None => Ok(layers),
        }
    }

    /// The parameters of `archbuilder.type.set` for the draft, or the reason it cannot apply.
    fn params(&self, kind: TypeKind, localize: &dyn Localize) -> Result<serde_json::Value, String> {
        let mut params = serde_json::json!({"type": self.id.to_string(), "name": self.name.trim()});
        let Some(map) = params.as_object_mut() else {
            return Err(String::new());
        };
        if kind == TypeKind::Family {
            // Only the name is edited here.
            return Ok(params);
        }
        // Refused here, so the window does not close on a command that would refuse it.
        for ((field, message, _), text) in DATA_ROWS.iter().zip(&self.data) {
            let text = text.trim();
            let (min, max) = archbuilder_model::egress::RATING_RANGE;
            let fine = text.is_empty()
                || if *field == et::FIRE_RATING_FIELD {
                    text.parse::<i64>().is_ok_and(|v| (min..=max).contains(&v))
                } else if *field == et::COST_FIELD {
                    let cost = text.replace(',', ".").parse::<f64>();
                    cost.is_ok_and(|v| (0.0..=et::MAX_COST).contains(&v))
                } else {
                    true
                };
            if !fine {
                let name = say(localize, message, &[]);
                return Err(say(localize, &DATA_INVALID, &[("field", name.into())]));
            }
        }
        map.insert(
            "data".into(),
            DATA_ROWS
                .iter()
                .zip(&self.data)
                .map(|((field, ..), value)| ((*field).to_owned(), value.clone().into()))
                .collect::<serde_json::Map<_, _>>()
                .into(),
        );
        if kind.layered() {
            let layers = self.layers(localize)?;
            // Only what a layer still names.
            let used: Vec<_> = self
                .taken
                .iter()
                .filter(|t| layers.layers.iter().any(|l| l.material == t.name))
                .collect();
            if let Some(first) = used.first() {
                let keys: Vec<_> = used.iter().map(|t| t.key).collect();
                map.insert(
                    "from_library".into(),
                    serde_json::json!({"keys": keys, "language": first.language}),
                );
            }
            map.insert(
                "layers".into(),
                layers
                    .layers
                    .iter()
                    .map(|l| {
                        serde_json::json!({"function": l.function.name(), "material": l.material, "thickness": l.thickness})
                    })
                    .collect(),
            );
            map.insert(
                "core".into(),
                serde_json::json!([layers.core.0, layers.core.1]),
            );
            if kind == TypeKind::Roof {
                let depth = meters(&self.fascia).filter(|v| *v > 0.0).ok_or_else(|| {
                    say(
                        localize,
                        &NUMBER_INVALID,
                        &[("layer", arc_base::error::Value::Int(0))],
                    )
                })?;
                map.insert("rafter_cut".into(), self.rafter_cut.name().into());
                map.insert("fascia_depth".into(), depth.into());
            }
            if kind == TypeKind::Wall {
                map.insert("exposure".into(), self.exposure.name().into());
                map.insert("load_bearing".into(), self.load_bearing.into());
                map.insert("room_bounding".into(), self.room_bounding.into());
                map.insert("wrap_ends".into(), self.wrap_ends.name().into());
                map.insert("wrap_inserts".into(), self.wrap_inserts.name().into());
            }
        } else {
            for (name, text) in ["width", "height", "frame_width", "frame_depth", "sill"]
                .iter()
                .zip(&self.sizes)
            {
                let value = meters(text).filter(|v| *v >= 0.0).ok_or_else(|| {
                    say(
                        localize,
                        &NUMBER_INVALID,
                        &[("layer", arc_base::error::Value::Int(0))],
                    )
                })?;
                map.insert((*name).into(), value.into());
            }
            map.insert("operation".into(), self.operation.name().into());
            let sashes = self.sashes.map(|s| s.to_text()).unwrap_or_default();
            map.insert("sashes".into(), sashes.into());
        }
        Ok(params)
    }
}

/// The section strip: the layers to scale across the panel's width, the core boundary as two
/// lines in the accent color, a membrane as a line.
fn strip(ui: &mut Ui, rows: &[Row], localize: &dyn Localize, kind: TypeKind) {
    let thick: Vec<f64> = rows
        .iter()
        .map(|r| meters(&r.thickness).unwrap_or(0.0).max(0.0))
        .collect();
    let total: f64 = thick.iter().sum();
    let side = if kind == TypeKind::Wall {
        &EXTERIOR_SIDE
    } else {
        &TOP_SIDE
    };
    let theme = tokens(ui);
    let line = Stroke::new(theme.metrics.stroke, theme.colors.border);
    let over = theme.metrics.spacing;
    let size = Vec2::new(
        ui.available_width(),
        theme.metrics.row_height * 2.0 + over * 2.0,
    );
    let (response, painter) = ui.allocate_painter(size, Sense::hover());
    let rect = response
        .rect
        .shrink2(Vec2::new(theme.metrics.indicator, over));
    painter.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
    if total <= 0.0 {
        return;
    }
    let scale = f64::from(rect.width()) / total;
    let mut x = rect.left();
    let mut core_lines = Vec::new();
    for (k, (row, t)) in rows.iter().zip(&thick).enumerate() {
        #[allow(clippy::cast_possible_truncation, reason = "pixels")]
        let w = (t * scale) as f32;
        let start = x;
        if row.function == Function::Membrane {
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                Stroke::new(
                    theme.metrics.indicator,
                    picture::layer_color(Function::Membrane, &theme.colors),
                ),
            );
        } else {
            let cell =
                Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(x + w, rect.bottom()));
            painter.rect_filled(cell, 0.0, picture::layer_color(row.function, &theme.colors));
            painter.rect_stroke(cell, 0.0, line, StrokeKind::Middle);
        }
        x += w;
        let core_before = k > 0 && rows[k - 1].core;
        if row.core && !core_before {
            core_lines.push(start);
        }
        let core_after = rows.get(k + 1).is_some_and(|r| r.core);
        if row.core && !core_after {
            core_lines.push(x);
        }
    }
    for x in core_lines {
        painter.line_segment(
            [
                egui::pos2(x, rect.top() - over),
                egui::pos2(x, rect.bottom() + over),
            ],
            Stroke::new(theme.metrics.indicator, theme.colors.accent),
        );
    }
    kit::muted(ui, say(localize, side, &[]));
}

/// The type editor panel.
#[derive(Default)]
pub struct TypePanel {
    kind: Option<TypeKind>,
    chosen: Option<ObjectId>,
    /// The draft as it was read and as edited.
    draft: Option<(Draft, Draft)>,
    replacement: Option<ObjectId>,
    /// The selection the panel last followed, so a new selection shows its type.
    followed: Vec<ObjectId>,
    /// After Duplicate: the kind and the types it had, so the panel shows the copy once it exists.
    copying: Option<(TypeKind, Vec<ObjectId>)>,
    /// The railing or ramp types the panel shows instead of an element kind.
    circ: Option<CircKind>,
    /// The draft of a railing or ramp type, as read and as edited.
    circ_draft: Option<(ObjectId, circ_types::Draft, circ_types::Draft)>,
    /// After Duplicate of a railing or ramp type: the types it had.
    circ_copying: Option<Vec<ObjectId>>,
    /// Drawn in the type window: OK, Cancel and Apply, and the layers in their own window.
    window: bool,
    /// The window was closed by OK or Cancel.
    close: bool,
    layers_open: bool,
    /// The frames in which it still has to come to the front.
    layers_rise: u8,
}

thread_local! {
    /// The type window asked for, and the tab whose document it edits. The viewport draws it, so
    /// it stays while the Properties panel is closed.
    static OPEN: std::cell::RefCell<Option<(TabId, TypeWindow)>> =
        const { std::cell::RefCell::new(None) };
}

/// Opens the type window of `tab` on the type `id`.
pub(crate) fn open_window(tab: TabId, kind: TypeKind, id: ObjectId) {
    OPEN.set(Some((tab, TypeWindow::new(kind, id))));
}

/// Draws the type window while it is open and its tab is shown.
pub(crate) fn show_window(ui: &Ui, cx: &mut PanelContext<'_>) {
    let Some((tab, mut window)) = OPEN.take() else {
        return;
    };
    let open = cx.tab != Some(tab) || window.show(ui, cx);
    // An opening asked for while it drew wins over the window just drawn.
    OPEN.with_borrow_mut(|slot| {
        if open && slot.is_none() {
            *slot = Some((tab, window));
        }
    });
}

/// The window that edits a type: the type panel beside a large preview of the type as edited.
struct TypeWindow {
    panel: TypePanel,
}

impl TypeWindow {
    fn new(kind: TypeKind, id: ObjectId) -> Self {
        Self {
            panel: TypePanel {
                kind: Some(kind),
                chosen: Some(id),
                window: true,
                ..TypePanel::default()
            },
        }
    }

    /// Draws the window; false once it was closed.
    fn show(&mut self, ui: &Ui, cx: &mut PanelContext<'_>) -> bool {
        let Some(tab) = cx.tab.and_then(|t| cx.app.tab(t).ok()) else {
            return false;
        };
        let snapshot = tab.document().snapshot();
        let mut open = true;
        let title = say(cx.localize, &EDIT_TYPE, &[]);
        egui::Window::new(title)
            .id(egui::Id::unique("archbuilder-type-window"))
            .open(&mut open)
            .resizable(true)
            .default_size([720.0, 520.0])
            .default_pos(ui.ctx().content_rect().center() - egui::vec2(360.0, 260.0))
            .show(ui.ctx(), |ui| {
                kit::muted(ui, say(cx.localize, &AT_ONCE, &[]));
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(240.0);
                        self.panel
                            .preview(ui, &snapshot, cx.localize, Vec2::new(240.0, 260.0));
                    });
                    ui.separator();
                    ui.vertical(|ui| self.panel.body(ui, cx));
                });
            });
        open && !self.panel.close
    }
}

/// The family types of the project grouped by family: each family with its version and its own
/// types, then the families it nests, each with its version and types indented under it. Returns
/// the family type clicked.
fn family_menu(
    ui: &mut Ui,
    snapshot: &Snapshot,
    all: &[std::sync::Arc<arc_doc::Object>],
    current: Option<ObjectId>,
    localize: &dyn Localize,
) -> Option<ObjectId> {
    use archbuilder_model::family::loaded::{FamilyType, Loaded, families};
    let family_of = |id: ObjectId| {
        spatial::get(snapshot, id)
            .and_then(|o| FamilyType::of(&o))
            .map(|t| t.family)
    };
    let heading = |f: &Loaded| {
        let v = f.version;
        format!("{} {}.{}.{}", f.name, v.major, v.minor, v.patch)
    };
    let mut picked = None;
    let mut row = |ui: &mut Ui, indent: f32, t: &std::sync::Arc<arc_doc::Object>| {
        ui.horizontal(|ui| {
            ui.add_space(indent);
            if ui
                .selectable_label(current == Some(t.id), et::name(t))
                .clicked()
            {
                picked = Some(t.id);
            }
        });
    };
    let families = families(snapshot);
    for family in &families {
        ui.label(arc_ui::fonts::title(heading(family)));
        for t in all
            .iter()
            .filter(|t| family_of(t.id) == Some(family.record))
        {
            row(ui, 8.0, t);
        }
        let Ok(definition) = family.definition() else {
            continue;
        };
        for nested in &definition.nested {
            let Some(child) = families.iter().find(|f| f.family == nested.family) else {
                continue;
            };
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                kit::muted(
                    ui,
                    say(localize, &NESTS, &[("family", heading(child).into())]),
                );
            });
            for t in all.iter().filter(|t| family_of(t.id) == Some(child.record)) {
                row(ui, 20.0, t);
            }
        }
    }
    picked
}

/// The values of a family type, one row each: the parameter and its literal or formula.
fn family_values(ui: &mut Ui, snapshot: &Snapshot, id: ObjectId) {
    use archbuilder_model::expr::{Evaluated, Stored};
    use archbuilder_model::family::loaded::{FamilyType, Loaded};
    let Some(ty) = spatial::get(snapshot, id).and_then(|o| FamilyType::of(&o)) else {
        return;
    };
    let definition = spatial::get(snapshot, ty.family)
        .and_then(|o| Loaded::of(&o))
        .and_then(|f| f.definition().ok());
    for (key, value) in &ty.values {
        let name = definition
            .as_ref()
            .and_then(|d| d.parameter(key))
            .map_or_else(|| key.clone(), |p| p.name.clone());
        let text = match value {
            Stored::Formula(f) => format!("= {}", f.text()),
            Stored::Literal(Evaluated::Number(v)) => v.to_string(),
            Stored::Literal(Evaluated::Bool(b)) => b.to_string(),
            Stored::Literal(Evaluated::Text(t)) => t.clone(),
        };
        kit::field(ui, &name, |ui, _| kit::line(ui, text));
    }
}

const NESTS: Message = Message {
    message_id: "ab-types-nests",
};
const FAMILY_VALUES_HEADING: Message = Message {
    message_id: "ab-types-family-values",
};

/// Says why the values typed so far cannot be applied. The place is taken with or without a
/// reason: a line that comes and goes would give every field after it another identity, and the
/// field being typed in would lose the keyboard.
fn problem(ui: &mut egui::Ui, reason: Option<&str>) {
    ui.scope(|ui| {
        if let Some(reason) = reason {
            let color = tokens(ui).colors.error;
            kit::padded(ui, |ui| kit::remark(ui, "error", color, reason));
        }
    });
}

fn combo_text<T: PartialEq + Copy>(
    items: &[(T, Message)],
    value: T,
    localize: &dyn Localize,
) -> String {
    items
        .iter()
        .find(|(v, _)| *v == value)
        .map(|(_, m)| say(localize, m, &[]))
        .unwrap_or_default()
}

impl Panel for TypePanel {
    fn flush(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        self.body(ui, cx);
    }
}

impl TypePanel {
    /// The type as edited, large: its layers, or its front.
    fn preview(&self, ui: &mut Ui, snapshot: &Snapshot, localize: &dyn Localize, size: Vec2) {
        let (Some(kind), Some((_, draft))) = (self.kind, &self.draft) else {
            return;
        };
        if kind.layered() {
            if let Ok(shown) = draft.layers(localize) {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let standing = kind == TypeKind::Wall;
                let materials = archbuilder_model::material::Library::of(snapshot);
                picture::layered(ui, rect, &shown, standing, &tokens(ui), &materials);
            }
        } else if let Some(mut insert) =
            spatial::get(snapshot, draft.id).and_then(|o| InsertType::from_values(&o.values))
        {
            insert.width = meters(&draft.sizes[0]).unwrap_or(insert.width);
            insert.height = meters(&draft.sizes[1]).unwrap_or(insert.height);
            insert.operation = draft.operation;
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            picture::front(ui, rect, &insert, kind == TypeKind::Door, &tokens(ui));
        }
    }

    /// The header: which kind and which type is shown, and the copy or the removal of it that
    /// was asked for.
    fn header(
        &mut self,
        ui: &mut Ui,
        localize: &dyn Localize,
        kind: Kind,
        types: &Types<'_>,
        id: Option<ObjectId>,
    ) -> Option<Order> {
        let mut order = None;
        let replacement = &mut self.replacement;
        let mut picked = (None, None);
        kit::header(
            ui,
            |ui| {
                let users = types.users;
                let others: Vec<_> = types.names.iter().filter(|(t, _)| Some(*t) != id).collect();
                let label = say(localize, &DELETE, &[]);
                if users > 0 && !others.is_empty() {
                    // The objects of a type in use get another one.
                    kit::popup(ui, "delete", &label, |ui| {
                        kit::note(ui, &in_use(users, localize));
                        ui.label(say(localize, &REPLACE_WITH, &[]));
                        let chosen = replacement
                            .filter(|r| others.iter().any(|(t, _)| t == r))
                            .unwrap_or(others[0].0);
                        egui::ScrollArea::vertical()
                            .max_height(tokens(ui).metrics.row_height * 8.0)
                            .show(ui, |ui| {
                                for (t, name) in &others {
                                    if ui.radio(*t == chosen, name).clicked() {
                                        *replacement = Some(*t);
                                    }
                                }
                            });
                        if kit::danger(ui, &label).clicked() {
                            order = Some(Order::Delete(Some(chosen)));
                            ui.close();
                        }
                    });
                } else if kit::delete(ui, &label, id.is_some()).clicked() {
                    order = Some(Order::Delete(None));
                }
                let label = say(localize, &DUPLICATE, &[]);
                if kit::tool(ui, "copy", &label, id.is_some()).clicked() {
                    order = Some(Order::Duplicate);
                }
            },
            |ui| {
                let (icon, name) = match kind {
                    Kind::Element(k) => (kind_icon(k), combo_text(&KIND_LABELS, k, localize)),
                    Kind::Circulation(c) => {
                        let icon = if c == CircKind::Ramp {
                            "ramp"
                        } else {
                            "railing"
                        };
                        (icon, combo_text(&CIRC_LABELS, c, localize))
                    }
                };
                kit::picker(ui, icon, &name, |ui| {
                    let elements = KIND_LABELS.iter().map(|(k, m)| (Kind::Element(*k), m));
                    let others = CIRC_LABELS.iter().map(|(c, m)| (Kind::Circulation(*c), m));
                    for (k, m) in elements.chain(others) {
                        let label = say(localize, m, &[]);
                        if ui.selectable_label(k == kind, label).clicked() {
                            picked.0 = Some(k);
                        }
                    }
                });
                let current = types.names.iter().find(|(t, _)| Some(*t) == id);
                let chosen = kit::combo("archbuilder-types-type")
                    .width(ui.available_width().min(360.0))
                    .selected_text(current.map(|(_, n)| n.clone()).unwrap_or_default())
                    .show_ui(ui, |ui| {
                        if let Some((snapshot, all)) = types.families {
                            picked.1 = family_menu(ui, snapshot, all, id, localize);
                            return;
                        }
                        for (t, name) in &types.names {
                            if ui.selectable_label(Some(*t) == id, name).clicked() {
                                picked.1 = Some(*t);
                            }
                        }
                    });
                chosen
                    .response
                    .on_hover_text(say(localize, &TYPE_LABEL, &[]));
            },
        );
        if let Some(kind) = picked.0 {
            self.chosen = None;
            match kind {
                Kind::Element(kind) => {
                    self.kind = Some(kind);
                    self.circ = None;
                }
                Kind::Circulation(circ) => self.circ = Some(circ),
            }
        }
        if picked.1.is_some() {
            self.chosen = picked.1;
        }
        order
    }

    /// The railing or ramp types: the kind and type choosers, name, duplicate, delete, the
    /// fields of the draft and Apply.
    #[allow(clippy::too_many_lines, reason = "the panel's rows, top to bottom")]
    fn circ_body(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        snapshot: &Snapshot,
        circ: CircKind,
    ) {
        let localize = cx.localize;
        let all = circ_types::types_of(snapshot, circ);
        if let Some(before) = &self.circ_copying
            && let Some((copy, _)) = all.iter().find(|(id, _)| !before.contains(id))
        {
            self.chosen = Some(*copy);
            self.circ_copying = None;
            self.circ_draft = None;
        }
        let id = self
            .chosen
            .filter(|id| all.iter().any(|(t, _)| t == id))
            .or_else(|| all.first().map(|(t, _)| *t));
        let mut actions: Vec<Intent> = Vec::new();
        let types = Types {
            users: id.map_or(0, |id| circ_types::users(snapshot, id)),
            names: all,
            families: None,
        };
        let order = self.header(ui, localize, Kind::Circulation(circ), &types, id);
        let Some(id) = id else {
            let title = say(localize, &EMPTY, &[]);
            kit::empty(ui, &title, &say(localize, &EMPTY_HINT, &[]), None);
            return;
        };
        let Some(fresh) = circ_types::Draft::of(snapshot, circ, id) else {
            return;
        };
        let follow = self
            .circ_draft
            .as_ref()
            .is_none_or(|(at, base, draft)| *at != id || (draft == base && *base != fresh));
        if follow {
            self.circ_draft = Some((id, fresh.clone(), fresh));
        }
        let Some((_, base, draft)) = self.circ_draft.as_mut() else {
            return;
        };
        let base = base.clone();
        let params = draft.params(id);
        let invalid = params.as_ref().err().map(|label| {
            let field = localize
                .message(label, &[])
                .unwrap_or_else(|| (*label).to_owned());
            say(localize, &CIRC_INVALID, &[("field", field.into())])
        });
        problem(ui, invalid.as_deref());
        if base != *draft {
            match decide(ui, localize, params.is_ok()) {
                Some(true) => {
                    if let Ok((command, serde_json::Value::Object(map))) = &params {
                        let mut intent = Intent::new(*command);
                        intent.params = map.clone();
                        actions.push(intent);
                    }
                }
                Some(false) => *draft = base.clone(),
                None => {}
            }
        }
        egui::ScrollArea::vertical()
            .id_salt("archbuilder-types-details")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                kit::section(ui, "types-identity", &say(localize, &IDENTITY, &[]), |ui| {
                    text_field(ui, &say(localize, &NAME, &[]), draft.name_mut());
                    kit::note(ui, &in_use(types.users, localize));
                });
                let title = say(localize, &DIMENSIONS, &[]);
                kit::section(ui, "types-sizes", &title, |ui| match draft {
                    circ_types::Draft::Railing(d) => {
                        let labels = circ_types::RAILING_LABELS.iter();
                        for (label, text) in labels.zip(d.lengths.iter_mut()) {
                            let label = localize.message(label.message_id, &[]).unwrap_or_default();
                            text_field(ui, &label, text);
                        }
                        choice(
                            ui,
                            localize,
                            &RAIL_PROFILE,
                            &PROFILE_LABELS,
                            &mut d.rail_profile,
                        );
                        choice(
                            ui,
                            localize,
                            &BALUSTER_PROFILE,
                            &PROFILE_LABELS,
                            &mut d.baluster_profile,
                        );
                        choice(ui, localize, &CORNER, &CORNER_LABELS, &mut d.corner);
                    }
                    circ_types::Draft::Ramp(d) => {
                        let texts = [&mut d.max_slope, &mut d.thickness];
                        for (label, text) in circ_types::RAMP_LABELS.iter().zip(texts) {
                            let label = localize.message(label.message_id, &[]).unwrap_or_default();
                            text_field(ui, &label, text);
                        }
                    }
                });
            });
        match order {
            Some(Order::Duplicate) => {
                actions.push(Intent::new(TYPE_DUPLICATE).with("type", id.to_string()));
                self.circ_copying = Some(types.names.iter().map(|(t, _)| *t).collect());
            }
            Some(Order::Delete(replacement)) => actions.push(removal(id, replacement)),
            None => {}
        }
        if !actions.is_empty() {
            self.circ_draft = None;
        }
        cx.actions.extend(actions.into_iter().map(Action::Intent));
    }

    #[allow(clippy::too_many_lines, reason = "the panel's rows, top to bottom")]
    fn body(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let (Some(view), Some(tab)) = (cx.view.as_deref(), cx.tab) else {
            return;
        };
        let Ok(tab) = cx.app.tab(tab) else {
            return;
        };
        let snapshot = tab.document().snapshot();
        let localize = cx.localize;
        // A new selection shows the type of its first wall, floor, door or window.
        if !self.window && view.selection() != self.followed.as_slice() {
            self.followed = view.selection().to_vec();
            if let Some((kind, Some(id))) = crate::tool_type::shown(&snapshot, view.selection()) {
                self.kind = Some(kind);
                self.chosen = Some(id);
                self.circ = None;
            } else if let Some((circ, found)) = view
                .selection()
                .iter()
                .find_map(|id| CircKind::of_object(&snapshot, *id))
            {
                self.circ = Some(circ);
                self.chosen = found;
            }
        }
        if let Some(circ) = self.circ {
            self.circ_body(ui, cx, &snapshot, circ);
            return;
        }
        // The copy a Duplicate made is the type shown next, so a rename edits the copy.
        if let Some((kind, before)) = &self.copying {
            let copy = et::of_kind(&snapshot, *kind)
                .into_iter()
                .find(|t| !before.contains(&t.id));
            if let Some(copy) = copy {
                self.kind = Some(*kind);
                self.chosen = Some(copy.id);
                self.copying = None;
                self.draft = None;
            }
        }
        let kind = self.kind.unwrap_or(TypeKind::Wall);
        let all = et::of_kind(&snapshot, kind);
        let id = self
            .chosen
            .filter(|id| all.iter().any(|t| t.id == *id))
            .or_else(|| all.first().map(|t| t.id));
        let mut actions: Vec<Intent> = Vec::new();
        let types = Types {
            users: id.map_or(0, |id| et::instances(&snapshot, kind, id).len()),
            names: all.iter().map(|t| (t.id, et::name(t).to_owned())).collect(),
            families: (kind == TypeKind::Family).then_some((&snapshot, all.as_slice())),
        };
        let order = self.header(ui, localize, Kind::Element(kind), &types, id);
        let Some(id) = id else {
            let title = say(localize, &EMPTY, &[]);
            kit::empty(ui, &title, &say(localize, &EMPTY_HINT, &[]), None);
            return;
        };
        // The draft follows the document until it is edited.
        let Some(fresh) = Draft::of(&snapshot, kind, id) else {
            return;
        };
        let follow = self
            .draft
            .as_ref()
            .is_none_or(|(base, draft)| base.id != id || (draft == base && *base != fresh));
        if follow {
            self.draft = Some((fresh.clone(), fresh.clone()));
        }
        let Some((base, draft)) = self.draft.as_mut() else {
            return;
        };
        let base = base.clone();
        // Checked on the draft as edited so far; the decision stays in view under the details.
        let params = draft.params(kind, localize);
        problem(ui, params.as_ref().err().map(String::as_str));
        let apply = if self.window {
            let dirty = base != *draft;
            let mut apply = false;
            ui.horizontal(|ui| {
                let ok = egui::Button::new(say(localize, &OK, &[]));
                if ui.add_enabled(params.is_ok(), ok).clicked() {
                    apply = dirty;
                    self.close = true;
                }
                if ui.button(say(localize, &CANCEL, &[])).clicked() {
                    self.close = true;
                }
                let button = egui::Button::new(say(localize, &APPLY, &[]));
                apply |= ui.add_enabled(dirty && params.is_ok(), button).clicked();
            });
            apply
        } else if base != *draft {
            match decide(ui, localize, params.is_ok()) {
                Some(true) => true,
                Some(false) => {
                    *draft = base.clone();
                    false
                }
                None => false,
            }
        } else {
            false
        };
        if let (true, Ok(serde_json::Value::Object(map))) = (apply, &params) {
            let mut intent = Intent::new(TYPE_SET);
            intent.params = map.clone();
            actions.push(intent);
        }
        egui::ScrollArea::vertical()
            .id_salt("archbuilder-types-details")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                kit::section(ui, "types-identity", &say(localize, &IDENTITY, &[]), |ui| {
                    kit::field(ui, &say(localize, &NAME, &[]), |ui, label| {
                        let room = ui.available_width() - ui.spacing().interact_size.y;
                        let wide = room - ui.spacing().item_spacing.x;
                        ui.add(kit::edit(&mut draft.name).desired_width(wide))
                            .labelled_by(label);
                        // The name alone, while the rest of the form is not ready.
                        let renamed = draft.name != base.name;
                        let label = say(localize, &RENAME, &[]);
                        if kit::tool(ui, "check", &label, renamed).clicked() {
                            actions.push(
                                Intent::new(TYPE_SET)
                                    .with("type", id.to_string())
                                    .with("name", draft.name.trim()),
                            );
                        }
                    });
                    kit::note(ui, &in_use(types.users, localize));
                });
                if kind == TypeKind::Wall {
                    let title = say(localize, &BEHAVIOR, &[]);
                    kit::section(ui, "types-behavior", &title, |ui| {
                        behavior(ui, localize, draft);
                    });
                }
                if kind == TypeKind::Roof {
                    let title = say(localize, &EAVE_CUT, &[]);
                    kit::section(ui, "types-eave", &title, |ui| {
                        choice(ui, localize, &EAVE_CUT, &EAVE_LABELS, &mut draft.rafter_cut);
                        if matches!(
                            draft.rafter_cut,
                            RafterCut::TwoCutPlumb | RafterCut::TwoCutSquare
                        ) {
                            let label = say(localize, &FASCIA_DEPTH, &[]);
                            text_field(ui, &label, &mut draft.fascia);
                        }
                    });
                }
                if kind == TypeKind::Family {
                    let title = say(localize, &FAMILY_VALUES_HEADING, &[]);
                    kit::section(ui, "types-values", &title, |ui| {
                        family_values(ui, &snapshot, id);
                    });
                } else if kind.layered() {
                    let title = say(localize, &LAYERS_HEADING, &[]);
                    kit::section(ui, "types-layers", &title, |ui| {
                        thermal(ui, &snapshot, localize, draft, kind);
                        if self.window {
                            if ui.button(say(localize, &EDIT_LAYERS, &[])).clicked() {
                                self.layers_open = true;
                                self.layers_rise = 2;
                            }
                        } else {
                            layers(ui, localize, &snapshot, draft, kind);
                        }
                    });
                } else {
                    let title = say(localize, &DIMENSIONS, &[]);
                    kit::section(ui, "types-sizes", &title, |ui| {
                        let labels = [&WIDTH, &HEIGHT, &FRAME_WIDTH, &FRAME_DEPTH, &SILL];
                        for (label, text) in labels.iter().zip(draft.sizes.iter_mut()) {
                            text_field(ui, &say(localize, label, &[]), text);
                        }
                        // A divided one opens pane by pane.
                        if draft.sashes.is_none() {
                            let insert = kind.insert();
                            choice_among(
                                ui,
                                localize,
                                &OPERATION,
                                &OPERATION_LABELS,
                                &mut draft.operation,
                                |o| insert.is_some_and(|i| o.allowed(i)),
                            );
                        }
                    });
                    let title = say(localize, &PANES, &[]);
                    kit::section(ui, "types-panes", &title, |ui| {
                        let size = |k: usize| meters(&draft.sizes[k]).unwrap_or(0.0);
                        let outer = Outer {
                            width: size(0),
                            height: size(1),
                            frame: size(2),
                        };
                        let door = kind == TypeKind::Door;
                        crate::sash_panel::edit(ui, localize, &mut draft.sashes, outer, door);
                    });
                }
                if kind != TypeKind::Family {
                    kit::section(ui, "types-data", &say(localize, &DATA, &[]), |ui| {
                        type_data(ui, &snapshot, localize, id, &mut draft.data);
                    });
                }
            });
        if self.layers_open && kind.layered() {
            // The same draft as the type window's: closing returns to it.
            let (mut open, mut back) = (true, false);
            // Opened again, it would stand behind the window just clicked, which rises in the
            // frame of the click: this one rises in the next.
            if self.layers_rise > 0 {
                self.layers_rise -= 1;
                let layer = egui::LayerId::new(egui::Order::Middle, layers_window());
                ui.ctx().move_to_top(layer);
                ui.ctx().request_repaint();
            }
            egui::Window::new(say(localize, &LAYERS_HEADING, &[]))
                .id(layers_window())
                .open(&mut open)
                .resizable(true)
                .default_size([640.0, 460.0])
                .default_pos(ui.ctx().content_rect().center() - egui::vec2(320.0, 230.0))
                .show(ui.ctx(), |ui| {
                    // It lies over the type window, whose buttons apply what is changed here.
                    back = kit::primary(ui, &say(localize, &LAYERS_BACK, &[]), true).clicked();
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(220.0);
                            if let Ok(shown) = draft.layers(localize) {
                                let size = Vec2::new(220.0, 260.0);
                                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                                let standing = kind == TypeKind::Wall;
                                let materials = archbuilder_model::material::Library::of(&snapshot);
                                picture::layered(
                                    ui,
                                    rect,
                                    &shown,
                                    standing,
                                    &tokens(ui),
                                    &materials,
                                );
                            }
                            thermal(ui, &snapshot, localize, draft, kind);
                            if kind == TypeKind::Wall {
                                wraps(ui, localize, draft);
                            }
                        });
                        ui.separator();
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.vertical(|ui| layers(ui, localize, &snapshot, draft, kind));
                        });
                    });
                });
            self.layers_open = open && !back;
        }
        match order {
            Some(Order::Duplicate) => {
                actions.push(Intent::new(TYPE_DUPLICATE).with("type", id.to_string()));
                self.copying = Some((kind, all.iter().map(|t| t.id).collect()));
            }
            Some(Order::Delete(replacement)) => actions.push(removal(id, replacement)),
            None => {}
        }
        if !actions.is_empty() {
            // After an edit the draft follows the document again.
            self.draft = None;
        }
        cx.actions.extend(actions.into_iter().map(Action::Intent));
    }
}

/// The identifier of the window of the layers.
fn layers_window() -> egui::Id {
    egui::Id::unique("archbuilder-layers-window")
}

/// The kind of types the panel shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Element(TypeKind),
    Circulation(CircKind),
}

/// The types of the shown kind.
struct Types<'a> {
    names: Vec<(ObjectId, String)>,
    /// How many objects have the shown type.
    users: usize,
    /// The document and its family types, which the menu groups by family.
    families: Option<(&'a Snapshot, &'a [std::sync::Arc<arc_doc::Object>])>,
}

/// What a button of the header asked for.
enum Order {
    Duplicate,
    /// With the type the objects of the deleted one get.
    Delete(Option<ObjectId>),
}

fn kind_icon(kind: TypeKind) -> &'static str {
    match kind {
        TypeKind::Wall => "wall",
        TypeKind::Floor => "floor",
        TypeKind::Door => "door",
        TypeKind::Window => "window",
        TypeKind::Roof => "roof",
        TypeKind::Ceiling => "ceiling",
        _ => "component",
    }
}

fn removal(id: ObjectId, replacement: Option<ObjectId>) -> Intent {
    let intent = Intent::new(TYPE_DELETE).with("type", id.to_string());
    match replacement {
        Some(r) => intent.with("replacement", r.to_string()),
        None => intent,
    }
}

fn in_use(users: usize, localize: &dyn Localize) -> String {
    let count = arc_base::error::Value::Int(i64::try_from(users).unwrap_or(0));
    say(localize, &IN_USE, &[("count", count)])
}

fn decide(ui: &mut Ui, localize: &dyn Localize, ready: bool) -> Option<bool> {
    let (apply, revert) = (say(localize, &APPLY, &[]), say(localize, &REVERT, &[]));
    kit::decision(ui, "archbuilder-types-decision", &apply, &revert, ready)
}

fn text_field(ui: &mut Ui, label: &str, text: &mut String) {
    kit::field(ui, label, |ui, label| {
        let wide = ui.available_width();
        ui.add(kit::edit(text).desired_width(wide))
            .labelled_by(label);
    });
}

fn choice<T: PartialEq + Copy>(
    ui: &mut Ui,
    localize: &dyn Localize,
    label: &Message,
    items: &[(T, Message)],
    value: &mut T,
) {
    choice_among(ui, localize, label, items, value, |_| true);
}

/// A choice among the `items` that `offered` admits.
fn choice_among<T: PartialEq + Copy>(
    ui: &mut Ui,
    localize: &dyn Localize,
    label: &Message,
    items: &[(T, Message)],
    value: &mut T,
    offered: impl Fn(T) -> bool,
) {
    kit::field(ui, &say(localize, label, &[]), |ui, name| {
        let _ = kit::combo(label.message_id)
            .width(ui.available_width())
            .selected_text(combo_text(items, *value, localize))
            .show_ui(ui, |ui| {
                for (item, message) in items.iter().filter(|(item, _)| offered(*item)) {
                    ui.selectable_value(value, *item, say(localize, message, &[]));
                }
            })
            .response
            .labelled_by(name);
    });
}

/// What a wall type does in the model.
fn behavior(ui: &mut Ui, localize: &dyn Localize, draft: &mut Draft) {
    ui.horizontal_wrapped(|ui| {
        for (exposure, label) in [
            (Exposure::Exterior, &EXTERIOR),
            (Exposure::Interior, &INTERIOR),
        ] {
            ui.radio_value(&mut draft.exposure, exposure, say(localize, label, &[]));
        }
    });
    ui.checkbox(&mut draft.load_bearing, say(localize, &LOAD_BEARING, &[]));
    ui.checkbox(&mut draft.room_bounding, say(localize, &ROOM_BOUNDING, &[]));
    wraps(ui, localize, draft);
}

/// How the layers outside the core wrap at free ends and at openings.
fn wraps(ui: &mut Ui, localize: &dyn Localize, draft: &mut Draft) {
    choice(ui, localize, &WRAP_ENDS, &WRAP_LABELS, &mut draft.wrap_ends);
    choice(
        ui,
        localize,
        &WRAP_INSERTS,
        &WRAP_LABELS,
        &mut draft.wrap_inserts,
    );
}

/// The U-value, resistance and stored heat of the layers as typed.
fn thermal(
    ui: &mut Ui,
    snapshot: &Snapshot,
    localize: &dyn Localize,
    draft: &Draft,
    kind: TypeKind,
) {
    let outside =
        kind == TypeKind::Roof || (kind == TypeKind::Wall && draft.exposure == Exposure::Exterior);
    let figures = draft.layers(localize).ok().and_then(|layers| {
        archbuilder_model::envelope::thermal(&Library::of(snapshot), &layers, kind, outside)
    });
    let text = match figures {
        Some([u, r, stored]) => say(
            localize,
            &THERMAL,
            &[
                ("u", format!("{u:.2}").into()),
                ("r", format!("{r:.2}").into()),
                ("mass", format!("{stored:.0}").into()),
            ],
        ),
        None => say(localize, &THERMAL_UNKNOWN, &[]),
    };
    kit::muted(ui, text);
}

/// The layers from the outside in: the section to scale, then each layer on two lines, its
/// material and thickness over its function and what moves and removes it.
#[allow(
    clippy::too_many_lines,
    reason = "one row of the layers table after another"
)]
fn layers(
    ui: &mut Ui,
    localize: &dyn Localize,
    snapshot: &Snapshot,
    draft: &mut Draft,
    kind: TypeKind,
) {
    let t = tokens(ui);
    let m = &t.metrics;
    strip(ui, &draft.rows, localize, kind);
    let mut swap: Option<(usize, usize)> = None;
    let mut remove: Option<usize> = None;
    let count = draft.rows.len();
    let notes: Vec<String> = if kind == TypeKind::Wall {
        (0..count).map(|k| layer_note(localize, draft, k)).collect()
    } else {
        Vec::new()
    };
    for (k, row) in draft.rows.iter_mut().enumerate() {
        ui.push_id(("archbuilder-types-layer", k), |ui| {
            let (thickness, material) = (&mut row.thickness, &mut row.material);
            kit::line_with(
                ui,
                |ui| {
                    kit::muted(ui, "mm");
                    let field = kit::edit(thickness);
                    ui.add(field.desired_width(m.row_height * 2.0))
                        .on_hover_text(say(localize, &THICKNESS, &[]));
                },
                |ui| {
                    let (mark, _) =
                        ui.allocate_exact_size(Vec2::splat(m.icon * 0.75), Sense::hover());
                    let color = picture::layer_color(row.function, &t.colors);
                    ui.painter().rect_filled(mark, m.radius_small, color);
                    crate::material_browser::choice(
                        ui,
                        localize,
                        snapshot,
                        material,
                        &mut draft.taken,
                    );
                    let field = kit::edit(material).desired_width(ui.available_width());
                    ui.add(field).on_hover_text(say(localize, &MATERIAL, &[]));
                },
            );
            let mut order = None;
            kit::line_with(
                ui,
                |ui| {
                    let label = say(localize, &LAYER_REMOVE, &[]);
                    if kit::delete(ui, &label, count > 1).clicked() {
                        remove = Some(k);
                    }
                    let label = say(localize, &LAYER_DOWN, &[]);
                    if kit::tool(ui, "chevron-down", &label, k + 1 < count).clicked() {
                        order = Some((k, k + 1));
                    }
                    let label = say(localize, &LAYER_UP, &[]);
                    if kit::tool(ui, "chevron-up", &label, k > 0).clicked() {
                        order = Some((k - 1, k));
                    }
                },
                |ui| {
                    ui.add_space(m.icon * 0.75 + ui.spacing().item_spacing.x);
                    ui.scope(|ui| {
                        ui.set_max_width(m.row_height * 4.25);
                        kit::combo("archbuilder-types-function")
                            .width(m.row_height * 4.0)
                            .selected_text(combo_text(&FUNCTION_LABELS, row.function, localize))
                            .show_ui(ui, |ui| {
                                for (f, m) in &FUNCTION_LABELS {
                                    ui.selectable_value(
                                        &mut row.function,
                                        *f,
                                        say(localize, m, &[]),
                                    );
                                }
                            })
                            .response
                            .on_hover_text(say(localize, &FUNCTION, &[]));
                    });
                    ui.checkbox(&mut row.core, say(localize, &CORE, &[]));
                },
            );
            swap = swap.or(order);
            if let Some(note) = notes.get(k) {
                kit::muted(ui, note.as_str());
            }
        });
        ui.add_space(m.spacing);
    }
    if let Some((a, b)) = swap {
        draft.rows.swap(a, b);
    }
    if let Some(k) = remove {
        draft.rows.remove(k);
    }
    let room = draft.rows.len() < et::MAX_LAYERS;
    if kit::action(ui, "plus", &say(localize, &ADD_LAYER, &[]), room).clicked() {
        draft.rows.push(Row {
            function: Function::Finish,
            material: String::new(),
            thickness: "10".to_owned(),
            core: false,
        });
    }
    let total: f64 = draft.rows.iter().filter_map(|r| meters(&r.thickness)).sum();
    ui.label(say(localize, &TOTAL, &[("mm", mm(total).into())]));
}

#[cfg(test)]
mod tests {
    use arc_ui::egui::TextEdit;

    use super::*;

    /// The fields after the reason keep their identity while it comes and goes, so typing goes on.
    #[test]
    fn a_reason_that_appears_leaves_the_fields_after_it_their_identity() {
        let id_after = |reason: Option<&str>| {
            let ctx = egui::Context::default();
            let mut id = None;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                problem(ui, reason);
                id = Some(ui.add(TextEdit::singleline(&mut String::new())).id);
            });
            output.textures_delta.clear();
            id
        };
        assert!(id_after(None).is_some());
        assert_eq!(id_after(None), id_after(Some("no")));
    }
}
