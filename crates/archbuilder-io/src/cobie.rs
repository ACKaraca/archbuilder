//! COBie handover data as a spreadsheet: the facility, its floors, spaces, types and components.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use arc_base::{ObjectId, Result};
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use arc_doc::Value;
use archbuilder_model::types::{self, project};
use archbuilder_model::{room, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::issue::Msg;
use crate::xlsx::{Lines, workbook};

/// Writes the handover data of the model.
pub const EXPORT_COBIE: &str = "archbuilder.file.export_cobie";

/// The value COBie takes for what is not known.
const NONE: &str = "n/a";

/// Parameters of `archbuilder.file.export_cobie`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportCobie {
    /// The `.xlsx` file.
    pub path: String,
}

/// What the export wrote.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CobieExported {
    /// The storeys.
    pub floors: usize,
    /// The rooms.
    pub spaces: usize,
    /// The element types.
    pub types: usize,
    /// The components.
    pub components: usize,
    /// What a handover still lacks: rooms without a number, doors and windows without a type,
    /// a project without an author.
    pub missing: Vec<String>,
}

/// Makes `wanted` unique among `taken`, as every COBie name has to be on its sheet.
fn unique(taken: &mut BTreeSet<String>, wanted: &str) -> String {
    let wanted = if wanted.trim().is_empty() {
        NONE
    } else {
        wanted.trim()
    };
    let mut name = wanted.to_owned();
    let mut n = 2;
    while !taken.insert(name.to_lowercase()) {
        name = format!("{wanted} ({n})");
        n += 1;
    }
    name
}

fn line(cells: &[&str]) -> Vec<(String, bool)> {
    cells.iter().map(|c| ((*c).to_owned(), false)).collect()
}

fn number(v: f64) -> (String, bool) {
    (format!("{v:.3}"), true)
}

#[allow(clippy::too_many_lines, reason = "one sheet after another")]
fn export(ctx: &mut Context<'_>, p: ExportCobie) -> Result<CobieExported> {
    ctx.checkpoint()?;
    let created = crate::time::iso8601(ctx.now_unix_millis());
    let snapshot = ctx.snapshot().clone();
    let mut missing = Vec::new();
    let text_of = |o: &arc_doc::Object, at: usize| {
        types::text(&o.values, at)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
    };
    let project = spatial::project(&snapshot);
    let author = project
        .as_ref()
        .and_then(|p| text_of(p, project::AUTHOR))
        .unwrap_or_else(|| {
            missing.push("project: author".to_owned());
            NONE.to_owned()
        });
    let by = author.as_str();
    let on = created.as_str();
    let project_name = project
        .as_ref()
        .and_then(|p| text_of(p, 0))
        .unwrap_or_else(|| NONE.to_owned());
    let site_name = spatial::site(&snapshot)
        .and_then(|s| text_of(&s, 0))
        .unwrap_or_else(|| NONE.to_owned());

    let mut facility: Lines = vec![line(&[
        "Name",
        "CreatedBy",
        "CreatedOn",
        "Category",
        "ProjectName",
        "SiteName",
        "LinearUnits",
        "AreaUnits",
        "VolumeUnits",
    ])];
    let mut floors: Lines = vec![line(&[
        "Name",
        "CreatedBy",
        "CreatedOn",
        "Category",
        "Elevation",
    ])];
    let mut spaces: Lines = vec![line(&[
        "Name",
        "CreatedBy",
        "CreatedOn",
        "Category",
        "FloorName",
        "Description",
        "RoomTag",
        "GrossArea",
        "NetArea",
    ])];
    let (mut floor_names, mut space_names) = (BTreeSet::new(), BTreeSet::new());
    for building in spatial::buildings(&snapshot) {
        let name = text_of(&building, 0).unwrap_or_else(|| project_name.clone());
        facility.push(line(&[
            &name,
            by,
            on,
            NONE,
            &project_name,
            &site_name,
            "meters",
            "square meters",
            "cubic meters",
        ]));
        for entry in spatial::storeys(&snapshot, building.id) {
            ctx.checkpoint()?;
            let floor = unique(
                &mut floor_names,
                &text_of(&entry.storey, 0).unwrap_or_default(),
            );
            let mut row = line(&[&floor, by, on, "Floor"]);
            row.push(number(entry.elevation()));
            floors.push(row);
            for found in room::of_storey(&snapshot, entry.storey.id) {
                let tag = found.room.number.clone().unwrap_or_else(|| {
                    missing.push(format!("room without a number: {}", found.room.name));
                    NONE.to_owned()
                });
                let wanted = found
                    .room
                    .number
                    .clone()
                    .unwrap_or_else(|| found.room.name.clone());
                let space = unique(&mut space_names, &wanted);
                let mut row = line(&[&space, by, on, NONE, &floor, &found.room.name, &tag]);
                match found.area() {
                    Some(net) => {
                        row.push(number(found.footprint.gross));
                        row.push(number(net));
                    }
                    None => {
                        missing.push(format!("room not enclosed: {}", found.room.name));
                        row.extend(line(&[NONE, NONE]));
                    }
                }
                spaces.push(row);
            }
        }
    }

    let mut kinds: Lines = vec![line(&["Name", "CreatedBy", "CreatedOn", "Category"])];
    let mut components: Lines = vec![line(&[
        "Name",
        "CreatedBy",
        "CreatedOn",
        "TypeName",
        "Space",
        "Description",
    ])];
    let (mut type_names, mut component_names) = (BTreeSet::new(), BTreeSet::new());
    let mut named: BTreeMap<ObjectId, String> = BTreeMap::new();
    for (key, label) in [
        (types::DOOR, "Door"),
        (types::WINDOW, "Window"),
        (types::COMPONENT, "Component"),
        (types::ELEVATOR, "Elevator"),
    ] {
        for object in spatial::objects(&snapshot, key) {
            ctx.checkpoint()?;
            let type_of = object.values.iter().flatten().find_map(|v| match v {
                Value::Reference(id) => spatial::type_of(&snapshot, *id)
                    .is_some_and(|t| t.ends_with("_type"))
                    .then_some(*id),
                _ => None,
            });
            let type_name = match type_of {
                Some(id) => named
                    .entry(id)
                    .or_insert_with(|| {
                        let wanted = spatial::get(&snapshot, id)
                            .and_then(|o| text_of(&o, 0))
                            .unwrap_or_default();
                        let name = unique(&mut type_names, &wanted);
                        kinds.push(line(&[&name, by, on, label]));
                        name
                    })
                    .clone(),
                None => {
                    missing.push(format!("{label} without a type"));
                    NONE.to_owned()
                }
            };
            let own = text_of(&object, 0).unwrap_or_else(|| label.to_owned());
            let name = unique(&mut component_names, &own);
            components.push(line(&[&name, by, on, &type_name, NONE, label]));
        }
    }

    let out = CobieExported {
        floors: floors.len() - 1,
        spaces: spaces.len() - 1,
        types: kinds.len() - 1,
        components: components.len() - 1,
        missing,
    };
    let bytes = workbook(&[
        ("Facility", &facility),
        ("Floor", &floors),
        ("Space", &spaces),
        ("Type", &kinds),
        ("Component", &components),
    ])?;
    archbuilder_commands::export_file::write(ctx, Path::new(&p.path), &bytes)?;
    Ok(out)
}

pub(crate) fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            EXPORT_COBIE,
            Msg {
                message_id: "ab-cmd-export-cobie-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-export-cobie-description",
            }
            .message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
