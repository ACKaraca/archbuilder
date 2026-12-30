//! The palette while a tool makes something: what the next element gets. Its edits change the
//! options of the tool, never the document.

use arc_app::shell::{Action, PanelContext};
use arc_base::{Dimension, ObjectId};
use arc_doc::schema::FieldDecl;
use arc_doc::{EnumVariant, Snapshot, Value, ValueType};
use arc_ui::egui::{self, ScrollArea, Ui};
use arc_ui::{GridContext, Intent, Localize, PropertyGrid, PropertyModel, PropertyObject};
use archbuilder_model::element_type::TypeKind;
use archbuilder_model::spatial;
use archbuilder_model::types::{self, STOREY, level, storey};
use archbuilder_model::wall::LocationLine;

use super::{kit, picture};
use crate::running::{self, Change, Running};
use crate::shortcuts::ui as ui_commands;

/// The most storeys and levels offered.
const MAX_LEVELS: usize = 500;

struct Message {
    message_id: &'static str,
}

const NEW_WALLS: Message = Message {
    message_id: "ab-new-walls",
};
const NEW_FLOORS: Message = Message {
    message_id: "ab-new-floors",
};
const NEW_ROOFS: Message = Message {
    message_id: "ab-new-roofs",
};
const NEW_CEILINGS: Message = Message {
    message_id: "ab-new-ceilings",
};
const NEW_DOORS: Message = Message {
    message_id: "ab-new-doors",
};
const NEW_WINDOWS: Message = Message {
    message_id: "ab-new-windows",
};
const UNCONNECTED: Message = Message {
    message_id: "ab-new-unconnected",
};
const NOTE: Message = Message {
    message_id: "ab-new-note",
};
const EDIT_TYPE: Message = Message {
    message_id: "ab-types-edit",
};

const BOUNDS: [Message; 3] = [
    Message {
        message_id: "ab-room-bounding-type",
    },
    Message {
        message_id: "ab-room-bounding-yes",
    },
    Message {
        message_id: "ab-room-bounding-no",
    },
];

const LABELS: [(&str, Message); 11] = [
    (
        "top_offset",
        Message {
            message_id: "ab-prop-top-offset",
        },
    ),
    (
        "room_bounding",
        Message {
            message_id: "ab-prop-room-bounding",
        },
    ),
    (
        "storey",
        Message {
            message_id: "ab-prop-storey",
        },
    ),
    (
        "location_line",
        Message {
            message_id: "ab-prop-location-line",
        },
    ),
    (
        "base_offset",
        Message {
            message_id: "ab-prop-base-offset",
        },
    ),
    (
        "top_constraint",
        Message {
            message_id: "ab-prop-top-constraint",
        },
    ),
    (
        "height",
        Message {
            message_id: "ab-prop-height",
        },
    ),
    (
        "offset",
        Message {
            message_id: "ab-prop-offset",
        },
    ),
    (
        "overhang",
        Message {
            message_id: "ab-prop-overhang",
        },
    ),
    (
        "width",
        Message {
            message_id: "ab-prop-width",
        },
    ),
    (
        "sill",
        Message {
            message_id: "ab-prop-sill",
        },
    ),
];

/// The message of each location line, in the order of [`LocationLine::ALL`].
const LOCATIONS: [Message; 6] = [
    Message {
        message_id: "ab-location-center",
    },
    Message {
        message_id: "ab-location-exterior",
    },
    Message {
        message_id: "ab-location-interior",
    },
    Message {
        message_id: "ab-location-core-center",
    },
    Message {
        message_id: "ab-location-core-exterior",
    },
    Message {
        message_id: "ab-location-core-interior",
    },
];

fn say(localize: &dyn Localize, message: &Message) -> String {
    localize
        .message(message.message_id, &[])
        .unwrap_or_else(|| message.message_id.to_owned())
}

/// The heading of the palette for a tool that makes `kind`.
pub(crate) fn heading(localize: &dyn Localize, kind: TypeKind) -> String {
    let message = match kind {
        TypeKind::Floor => &NEW_FLOORS,
        TypeKind::Roof => &NEW_ROOFS,
        TypeKind::Ceiling => &NEW_CEILINGS,
        TypeKind::Door => &NEW_DOORS,
        TypeKind::Window => &NEW_WINDOWS,
        _ => &NEW_WALLS,
    };
    say(localize, message)
}

/// A choice the grid shows, and what its codes stand for.
struct Choice {
    field: FieldDecl,
    value: Value,
    changes: Vec<Change>,
}

fn choice(name: &str, names: Vec<String>, at: usize, changes: Vec<Change>) -> Choice {
    let variants = (0_u32..)
        .zip(names)
        .map(|(code, name)| EnumVariant::new(name, code))
        .collect();
    Choice {
        field: FieldDecl::new(name, ValueType::Enum(variants)),
        value: Value::Enum(u32::try_from(at).unwrap_or(0)),
        changes,
    }
}

fn choices(snapshot: &Snapshot, localize: &dyn Localize, run: &Running) -> Vec<Choice> {
    let name = |o: &arc_doc::Object, at: usize| types::text(&o.values, at).map(str::to_owned);
    let mut out = Vec::new();
    let mut storeys = spatial::objects(snapshot, STOREY);
    storeys.sort_by(|a, b| {
        spatial::storey_elevation(snapshot, a).total_cmp(&spatial::storey_elevation(snapshot, b))
    });
    storeys.truncate(MAX_LEVELS);
    // Doors and windows take the storey of their wall.
    if run.kind.layered() {
        let at = storeys.iter().position(|s| s.id == run.storey);
        out.push(choice(
            "storey",
            storeys
                .iter()
                .map(|s| name(s, storey::NAME).unwrap_or_default())
                .collect(),
            at.unwrap_or(0),
            storeys.iter().map(|s| Change::Storey(s.id)).collect(),
        ));
    }
    if let Some(line) = &run.location {
        let at = LocationLine::ALL.iter().position(|l| l.name() == line);
        out.push(choice(
            "location_line",
            LOCATIONS.iter().map(|m| say(localize, m)).collect(),
            at.unwrap_or(0),
            LocationLine::ALL
                .iter()
                .map(|l| Change::Location(l.name()))
                .collect(),
        ));
    }
    if let Some(bounds) = run.room_bounding {
        let states = [None, Some(true), Some(false)];
        let at = states.iter().position(|s| *s == bounds);
        out.push(choice(
            "room_bounding",
            BOUNDS.iter().map(|m| say(localize, m)).collect(),
            at.unwrap_or(0),
            states.into_iter().map(Change::RoomBounding).collect(),
        ));
    }
    if let (Some(top), Some(base)) = (run.top_level, spatial::get(snapshot, run.storey)) {
        let above = archbuilder_model::room::levels_above(snapshot, &base);
        let mut names = vec![say(localize, &UNCONNECTED)];
        let mut changes = vec![Change::TopLevel(None)];
        let mut at = 0;
        for l in above.iter().take(MAX_LEVELS) {
            if top == Some(l.id) {
                at = names.len();
            }
            names.push(name(l, level::NAME).unwrap_or_default());
            changes.push(Change::TopLevel(Some(l.id)));
        }
        out.push(choice("top_constraint", names, at, changes));
    }
    out
}

/// A length row: its field name, its value and what an edit of it asks for.
type Length = (&'static str, f64, fn(f64) -> Change);

/// The length rows: the field, its value and what an edit asks for.
fn lengths(run: &Running) -> Vec<Length> {
    // A wall held by a level has no height of its own.
    let height = run
        .height
        .filter(|_| !matches!(run.top_level, Some(Some(_))));
    [
        (
            "base_offset",
            run.base_offset,
            Change::BaseOffset as fn(f64) -> Change,
        ),
        ("top_offset", run.top_offset, Change::TopOffset),
        ("height", height, Change::Height),
        ("offset", run.offset, Change::Offset),
        ("overhang", run.overhang, Change::Overhang),
        ("width", run.width, Change::Width),
        ("sill", run.sill, Change::Sill),
    ]
    .into_iter()
    .filter_map(|(name, value, change)| Some((name, value?, change)))
    .collect()
}

/// Draws the type choice and the values of the next element.
pub(crate) fn show(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    grid: &mut PropertyGrid,
    snapshot: &Snapshot,
    run: &Running,
) -> Option<(TypeKind, ObjectId)> {
    let tab = cx.tab?;
    let current = crate::tool_type::current(snapshot, run.kind);
    let mut edit_type = None;
    let picked = kit::padded(ui, |ui| {
        let picked = picture::type_choice(ui, cx, snapshot, run.kind, current);
        if let Some(id) = current
            && ui.button(say(cx.localize, &EDIT_TYPE)).clicked()
        {
            edit_type = Some((run.kind, id));
        }
        picked
    });
    if let Some(t) = picked.and_then(|id| spatial::get(snapshot, id)) {
        cx.actions.push(Action::Intent(
            Intent::new(ui_commands::TYPE_PICK)
                .with("name", archbuilder_model::element_type::name(&t)),
        ));
    }
    let localize = cx.localize;
    let choices = choices(snapshot, localize, run);
    let lengths = lengths(run);
    let mut fields: Vec<FieldDecl> = choices.iter().map(|c| c.field.clone()).collect();
    let mut values: Vec<Option<Value>> = choices.iter().map(|c| Some(c.value.clone())).collect();
    for (name, value, _) in &lengths {
        fields.push(FieldDecl::new(
            *name,
            ValueType::Quantity(Dimension::LENGTH),
        ));
        values.push(Some(Value::Quantity(arc_base::Quantity::new(
            *value,
            Dimension::LENGTH,
        ))));
    }
    let object = PropertyObject {
        id: run.storey,
        fields: &fields,
        values: &values,
        read_only: &[],
        overridden: &[],
    };
    let Ok(model) = PropertyModel::build(&[object]) else {
        return edit_type;
    };
    let units = spatial::unit_settings(snapshot).display_units();
    let label = |name: &str| {
        LABELS
            .iter()
            .find(|(n, _)| *n == name)
            .map_or_else(|| name.to_owned(), |(_, m)| say(localize, m))
    };
    let context = GridContext {
        localize,
        label: &label,
        units: &units,
        decimal_separator: crate::labels::decimal_separator(cx.language),
        // Not a command: the edit is turned into a change of the tool's options below.
        edit_command: "archbuilder.running",
    };
    let edit = ScrollArea::vertical()
        .id_salt("archbuilder-running")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let edit = grid.show(ui, &model, &context);
            kit::padded(ui, |ui| kit::muted(ui, say(localize, &NOTE)));
            edit
        })
        .inner;
    let Some(edit) = edit else {
        return edit_type;
    };
    let (Some(field), Some(value)) = (
        edit.params.get("field").and_then(|f| f.as_str()),
        edit.params.get("value"),
    ) else {
        return edit_type;
    };
    let change = choices
        .iter()
        .find(|c| c.field.name == field)
        .and_then(|c| {
            let at = usize::try_from(value.as_u64()?).ok()?;
            c.changes.get(at).cloned()
        })
        .or_else(|| {
            let (.., change) = lengths.iter().find(|(name, ..)| *name == field)?;
            value.as_f64().filter(|v| v.is_finite()).map(change)
        });
    if let Some(change) = change {
        running::change(tab, change);
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
    }
    edit_type
}
