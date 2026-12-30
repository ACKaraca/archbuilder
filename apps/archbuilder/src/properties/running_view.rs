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
        cx.actions.push(Action::Start(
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
        LABELS.iter().find(|(n, _)| *n == name).map_or_else(
            || super::label_text(localize, name),
            |(_, m)| say(localize, m),
        )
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

/// How a parameter of a one-command tool is edited, with what it shows before a choice.
#[derive(Clone, Copy)]
enum Param {
    Length(f64),
    /// The height of the level above the storey, else 3 m.
    Above,
    Text(&'static str),
    RailingType,
}

/// A parameter of a tool: its name, its label and how it is edited.
type Row = (&'static str, Message, Param);

const SECTION: Message = Message {
    message_id: "ab-new-section",
};
const TOOLS: [(&str, Message, &[Row]); 6] = [
    (
        archbuilder_commands::room::ROOM_PLACE,
        Message {
            message_id: "ab-new-rooms",
        },
        &[
            (
                "name",
                Message {
                    message_id: "ab-prop-name",
                },
                Param::Text(""),
            ),
            (
                "department",
                Message {
                    message_id: "ab-prop-department",
                },
                Param::Text(""),
            ),
        ],
    ),
    (
        archbuilder_commands::structural::COLUMN_CREATE,
        Message {
            message_id: "ab-new-columns",
        },
        &[
            ("section", SECTION, Param::Text("30x30")),
            (
                "base_offset",
                Message {
                    message_id: "ab-prop-base-offset",
                },
                Param::Length(0.0),
            ),
            (
                "top_offset",
                Message {
                    message_id: "ab-prop-top-offset",
                },
                Param::Length(0.0),
            ),
        ],
    ),
    (
        archbuilder_commands::structural::BEAM_CREATE,
        Message {
            message_id: "ab-new-beams",
        },
        &[
            ("section", SECTION, Param::Text("30x50")),
            (
                "z",
                Message {
                    message_id: "ab-prop-height",
                },
                Param::Above,
            ),
        ],
    ),
    (
        archbuilder_commands::stair::STAIR_CREATE,
        Message {
            message_id: "ab-new-stairs",
        },
        &[
            (
                "width",
                Message {
                    message_id: "ab-prop-width",
                },
                Param::Length(archbuilder_model::stair::DEFAULT_WIDTH),
            ),
            (
                "tread",
                Message {
                    message_id: "ab-new-tread",
                },
                Param::Length(archbuilder_model::stair::DEFAULT_TREAD),
            ),
            (
                "max_riser",
                Message {
                    message_id: "ab-new-max-riser",
                },
                Param::Length(archbuilder_model::stair::DEFAULT_MAX_RISER),
            ),
        ],
    ),
    (
        archbuilder_commands::circulation::RAILING_CREATE,
        Message {
            message_id: "ab-new-railings",
        },
        &[(
            "railing_type",
            Message {
                message_id: "ab-new-railing-type",
            },
            Param::RailingType,
        )],
    ),
    (
        archbuilder_commands::family_project::COMPONENT_PLACE,
        Message {
            message_id: "ab-new-components",
        },
        &[],
    ),
];

/// The heading of the palette for a one-command tool; `None` for a command without one.
pub(crate) fn tool_heading(localize: &dyn Localize, command: &str) -> Option<String> {
    TOOLS
        .iter()
        .find(|(c, ..)| *c == command)
        .map(|(_, title, _)| say(localize, title))
}

/// Draws the storey and the parameters of a one-command tool.
#[allow(clippy::too_many_lines, reason = "one pass over the rows of a tool")]
pub(crate) fn show_tool(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    grid: &mut PropertyGrid,
    snapshot: &Snapshot,
    tool: &running::Tool,
) {
    let (Some(tab), Some((.., rows))) = (cx.tab, TOOLS.iter().find(|(c, ..)| *c == tool.command))
    else {
        return;
    };
    let localize = cx.localize;
    let mut storeys = spatial::objects(snapshot, STOREY);
    storeys.sort_by(|a, b| {
        spatial::storey_elevation(snapshot, a).total_cmp(&spatial::storey_elevation(snapshot, b))
    });
    storeys.truncate(MAX_LEVELS);
    let at = storeys.iter().position(|s| s.id == tool.storey);
    let names = storeys
        .iter()
        .map(|s| {
            types::text(&s.values, storey::NAME)
                .unwrap_or_default()
                .to_owned()
        })
        .collect();
    let levels = choice("storey", names, at.unwrap_or(0), Vec::new());
    let railings = et_names(snapshot, types::RAILING_TYPE);
    let mut fields = vec![levels.field];
    let mut values = vec![Some(levels.value)];
    let length = |v: f64| Value::Quantity(arc_base::Quantity::new(v, Dimension::LENGTH));
    for (name, _, param) in *rows {
        let chosen = tool.chosen.get(*name);
        let number = |default: f64| {
            chosen
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(default)
        };
        let (field, value) = match param {
            Param::Length(default) => (
                FieldDecl::new(*name, ValueType::Quantity(Dimension::LENGTH)),
                length(number(*default)),
            ),
            Param::Above => {
                let above = spatial::get(snapshot, tool.storey).and_then(|s| {
                    let top = archbuilder_model::room::levels_above(snapshot, &s);
                    Some(
                        spatial::storey_elevation(snapshot, top.first()?)
                            - spatial::storey_elevation(snapshot, &s),
                    )
                });
                (
                    FieldDecl::new(*name, ValueType::Quantity(Dimension::LENGTH)),
                    length(number(above.unwrap_or(3.0))),
                )
            }
            Param::Text(default) => (
                FieldDecl::new(*name, ValueType::String),
                Value::String(
                    chosen
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or(default)
                        .to_owned(),
                ),
            ),
            Param::RailingType => {
                // Create similar gives the type by its identifier, a choice by its name; without
                // either the command takes the default by name.
                let given = chosen.and_then(serde_json::Value::as_str);
                let similar = given
                    .and_then(|c| c.parse().ok())
                    .and_then(|id| spatial::get(snapshot, id))
                    .and_then(|t| types::text(&t.values, 0).map(str::to_owned));
                let wanted = similar
                    .as_deref()
                    .or(given)
                    .unwrap_or_else(|| archbuilder_model::defaults::railing_type(cx.language));
                let at = railings.iter().position(|n| n == wanted);
                let c = choice(name, railings.clone(), at.unwrap_or(0), Vec::new());
                (c.field, c.value)
            }
        };
        fields.push(field);
        values.push(Some(value));
    }
    let object = PropertyObject {
        id: tool.storey,
        fields: &fields,
        values: &values,
        read_only: &[],
        overridden: &[],
    };
    let Ok(model) = PropertyModel::build(&[object]) else {
        return;
    };
    let units = spatial::unit_settings(snapshot).display_units();
    let label = |name: &str| {
        if name == "storey" {
            return say(localize, &LABELS_STOREY);
        }
        rows.iter().find(|(n, ..)| *n == name).map_or_else(
            || super::label_text(localize, name),
            |(_, m, _)| say(localize, m),
        )
    };
    let context = GridContext {
        localize,
        label: &label,
        units: &units,
        decimal_separator: crate::labels::decimal_separator(cx.language),
        edit_command: "archbuilder.running",
    };
    let edit = ScrollArea::vertical()
        .id_salt("archbuilder-running-tool")
        .auto_shrink([false, false])
        .show(ui, |ui| grid.show(ui, &model, &context))
        .inner;
    let Some((field, value)) = edit.as_ref().and_then(|e| {
        Some((
            e.params.get("field")?.as_str()?,
            e.params.get("value")?.clone(),
        ))
    }) else {
        return;
    };
    let code = || usize::try_from(value.as_u64()?).ok();
    let change = if field == "storey" {
        code()
            .and_then(|at| storeys.get(at))
            .map(|s| Change::Storey(s.id))
    } else {
        rows.iter()
            .find(|(n, ..)| *n == field)
            .and_then(|(name, _, param)| {
                let value = match param {
                    Param::RailingType => serde_json::Value::from(railings.get(code()?)?.as_str()),
                    _ => value.clone(),
                };
                Some(Change::Param(name, value))
            })
    };
    if let Some(change) = change {
        running::change(tab, change);
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
    }
}

const LABELS_STOREY: Message = Message {
    message_id: "ab-prop-storey",
};

/// The names of the types of the record type `key`.
fn et_names(snapshot: &Snapshot, key: &str) -> Vec<String> {
    spatial::objects(snapshot, key)
        .iter()
        .take(MAX_LEVELS)
        .filter_map(|t| types::text(&t.values, 0).map(str::to_owned))
        .collect()
}
