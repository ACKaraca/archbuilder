//! COBie handover data as a spreadsheet: the people, the facility, its floors, spaces and zones,
//! types, components and systems, and the drawings.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use arc_base::{ObjectId, Result};
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use arc_doc::{Object, Snapshot, Value};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::insert::Insert;
use archbuilder_model::maintenance::Upkeep;
use archbuilder_model::network::Network;
use archbuilder_model::types::{self, project};
use archbuilder_model::wall::{Wall, inside_outline};
use archbuilder_model::{circuit, classification, contact, elevator, loads, names, room, spatial};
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
    /// The people.
    pub contacts: usize,
    /// The storeys.
    pub floors: usize,
    /// The rooms.
    pub spaces: usize,
    /// The element types.
    pub types: usize,
    /// The zones and departments with rooms.
    pub zones: usize,
    /// The components.
    pub components: usize,
    /// The systems and circuits with components.
    pub systems: usize,
    /// The drawings.
    pub documents: usize,
    /// What a handover still lacks: rooms without a number, doors and windows without a type,
    /// a project without an author or without people.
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

/// The rooms of a storey with their names on the sheet of the spaces.
type Spaces = BTreeMap<ObjectId, Vec<(room::Entry, String)>>;

/// The spaces at `points` of `storey`, parted by commas.
fn space_at(spaces: &Spaces, storey: Option<ObjectId>, points: &[[f64; 2]]) -> String {
    let Some(rooms) = storey.and_then(|s| spaces.get(&s)) else {
        return NONE.to_owned();
    };
    let mut found: Vec<&str> = Vec::new();
    for p in points {
        let here = rooms.iter().find(|(entry, _)| {
            entry.area().is_some()
                && inside_outline(&entry.footprint.polygon, *p)
                && !entry.footprint.holes.iter().any(|h| inside_outline(h, *p))
        });
        if let Some((_, name)) = here
            && !found.contains(&name.as_str())
        {
            found.push(name);
        }
    }
    if found.is_empty() {
        NONE.to_owned()
    } else {
        found.join(",")
    }
}

/// The storey a component stands on and the points of the plan that say which rooms it serves: a
/// door or window has one on either side of its wall.
fn place(snapshot: &Snapshot, object: &Object) -> (Option<ObjectId>, Vec<[f64; 2]>) {
    if let Some(component) = Component::of(object) {
        return (component.storey, vec![component.origin]);
    }
    if let Some(lift) = spatial::type_of(snapshot, object.id)
        .filter(|key| key == types::ELEVATOR)
        .and_then(|_| elevator::Elevator::from_values(&object.values))
    {
        return (object.header.owner, vec![lift.center]);
    }
    let host = object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id));
    let read = host
        .as_ref()
        .and_then(|h| Some((Insert::of(snapshot, object)?, Wall::from_values(&h.values)?)));
    let points = read.map_or_else(Vec::new, |(insert, wall)| {
        let at = wall.point_at(insert.distance);
        let along = wall.tangent_at(insert.distance);
        let reach = wall.thickness + 0.1;
        [reach, -reach]
            .into_iter()
            .map(|r| [at[0] - along[1] * r, at[1] + along[0] * r])
            .collect()
    });
    (host.and_then(|h| h.header.owner), points)
}

/// What is in each system, in order: the kind, the name and the names of its components.
fn systems(
    snapshot: &Snapshot,
    named: &BTreeMap<ObjectId, String>,
) -> Vec<(&'static str, String, BTreeSet<String>)> {
    let net = Network::of(snapshot);
    let system: BTreeMap<ObjectId, (ObjectId, &str)> = net
        .runs
        .iter()
        .filter_map(|r| {
            let id = r.run.system?;
            Some((r.id, (id, r.system.as_ref()?.name.as_str())))
        })
        .collect();
    let element = |port: usize| net.ports.get(port).map(|p| p.element);
    // A component is in the system of every run that ends at it.
    let joints = net
        .links
        .iter()
        .flat_map(|(i, j)| [(element(*i), element(*j)), (element(*j), element(*i))])
        .chain(net.tees.iter().map(|(i, main)| (element(*i), Some(*main))));
    let mut piped: BTreeMap<ObjectId, (String, BTreeSet<String>)> = BTreeMap::new();
    for (component, run) in joints {
        let (Some(name), Some((id, label))) = (
            component.and_then(|c| named.get(&c)),
            run.and_then(|r| system.get(&r)),
        ) else {
            continue;
        };
        piped
            .entry(*id)
            .or_insert_with(|| ((*label).to_owned(), BTreeSet::new()))
            .1
            .insert(name.clone());
    }
    let wired = circuit::all(snapshot).into_iter().map(|c| {
        let members = c.panel.iter().chain(&c.loads);
        let members = members.filter_map(|id| named.get(id).cloned()).collect();
        ("Circuit", c.name, members)
    });
    piped
        .into_values()
        .map(|(name, members)| ("System", name, members))
        .chain(wired)
        .filter(|(_, _, members): &(_, _, BTreeSet<String>)| !members.is_empty())
        .collect()
}

/// The sheet of the people; without any, the author stands alone on it.
fn people(contacts: &[contact::Contact], by: &str, on: &str) -> Lines {
    let mut out: Lines = vec![line(&[
        "Email",
        "CreatedBy",
        "CreatedOn",
        "Category",
        "Company",
        "Phone",
        "GivenName",
        "FamilyName",
    ])];
    for c in contacts {
        out.push(line(&[
            &c.email,
            by,
            on,
            known(&c.role),
            known(&c.company),
            known(&c.phone),
            known(&c.given),
            known(&c.family),
        ]));
    }
    out
}

/// `text`, or what COBie takes for nothing.
fn known(text: &str) -> &str {
    if text.trim().is_empty() { NONE } else { text }
}

/// The drawings of the project as documents of `facility`.
fn documents(snapshot: &Snapshot, facility: &str, by: &str, on: &str) -> Lines {
    let mut out: Lines = vec![line(&[
        "Name",
        "CreatedBy",
        "CreatedOn",
        "Category",
        "ApprovalBy",
        "Stage",
        "SheetName",
        "RowName",
        "Directory",
        "File",
        "Description",
        "Reference",
    ])];
    let stage = spatial::project(snapshot)
        .and_then(|p| types::text(&p.values, project::STATUS).map(str::to_owned))
        .unwrap_or_default();
    let mut sheets: Vec<(String, String)> = spatial::objects(snapshot, types::SHEET)
        .iter()
        .map(|s| {
            let text = |at| types::text(&s.values, at).unwrap_or_default().to_owned();
            (text(types::sheet::NUMBER), text(types::sheet::NAME))
        })
        .collect();
    sheets.sort();
    let mut taken = BTreeSet::new();
    for (number, name) in sheets {
        let own = unique(&mut taken, &format!("{number} {name}"));
        out.push(line(&[
            &own,
            by,
            on,
            "Drawings",
            NONE,
            known(&stage),
            "Facility",
            facility,
            NONE,
            NONE,
            known(&name),
            known(&number),
        ]));
    }
    out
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
    let contacts = contact::all(&snapshot);
    if contacts.is_empty() {
        missing.push("project: people".to_owned());
    }
    // Who made the data is named by the address the sheet of the people lists.
    let by = contacts
        .iter()
        .find(|c| names::same(&c.name(), &author) || names::same(&c.email, &author))
        .or_else(|| contacts.first())
        .map_or(author.as_str(), |c| c.email.as_str());
    let codes = classification::all(&snapshot);
    let category = |object: &Object| {
        classification::of_object(&codes, &snapshot, object)
            .first()
            .map_or_else(|| NONE.to_owned(), |c| format!("{}: {}", c.code, c.name))
    };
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
    let mut zones: Lines = vec![line(&[
        "Name",
        "CreatedBy",
        "CreatedOn",
        "Category",
        "SpaceNames",
    ])];
    let zone_of = loads::spaces(&snapshot);
    let mut placed = Spaces::new();
    let mut zone_names = BTreeSet::new();
    let (mut floor_names, mut space_names) = (BTreeSet::new(), BTreeSet::new());
    for building in spatial::buildings(&snapshot) {
        let name = text_of(&building, 0).unwrap_or_else(|| project_name.clone());
        facility.push(line(&[
            &name,
            by,
            on,
            &category(&building),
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
                let kind = spatial::get(&snapshot, found.id)
                    .map_or_else(|| NONE.to_owned(), |o| category(&o));
                let mut row = line(&[&space, by, on, &kind, &floor, &found.room.name, &tag]);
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
                let zone = zone_of.get(&found.id).and_then(|(_, s)| s.zone.clone());
                for (name, what) in [
                    (zone, "Thermal zone"),
                    (found.room.department.clone(), "Department"),
                ] {
                    if let Some(name) = name {
                        zones.push(line(&[&name, by, on, what, &space]));
                        zone_names.insert((what, name));
                    }
                }
                placed
                    .entry(entry.storey.id)
                    .or_default()
                    .push((found, space));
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
        "SerialNumber",
        "InstallationDate",
    ])];
    let (mut type_names, mut component_names) = (BTreeSet::new(), BTreeSet::new());
    let mut named: BTreeMap<ObjectId, String> = BTreeMap::new();
    let mut parts: BTreeMap<ObjectId, String> = BTreeMap::new();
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
                        let record = spatial::get(&snapshot, id);
                        let wanted = record.as_ref().and_then(|o| text_of(o, 0));
                        let name = unique(&mut type_names, &wanted.unwrap_or_default());
                        let kind = record
                            .map(|o| category(&o))
                            .filter(|c| c != NONE)
                            .unwrap_or_else(|| label.to_owned());
                        kinds.push(line(&[&name, by, on, &kind]));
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
            let (storey, points) = place(&snapshot, &object);
            let space = space_at(&placed, storey, &points);
            let upkeep = Some(&object)
                .filter(|_| key == types::COMPONENT)
                .map(|o| Upkeep::of(o))
                .unwrap_or_default();
            let serial = Some(upkeep.serial.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(NONE);
            let installed = upkeep.installed.as_deref().unwrap_or(NONE);
            components.push(line(&[
                &name, by, on, &type_name, &space, label, serial, installed,
            ]));
            parts.insert(object.id, name);
        }
    }

    let mut circuits: Lines = vec![line(&[
        "Name",
        "CreatedBy",
        "CreatedOn",
        "Category",
        "ComponentNames",
    ])];
    let found = systems(&snapshot, &parts);
    for (kind, name, members) in &found {
        for member in members {
            circuits.push(line(&[name, by, on, kind, member]));
        }
    }
    let building = facility
        .get(1)
        .and_then(|row| row.first())
        .map_or_else(|| NONE.to_owned(), |cell| cell.0.clone());
    let drawings = documents(&snapshot, &building, by, on);
    let out = CobieExported {
        contacts: contacts.len(),
        zones: zone_names.len(),
        systems: found.len(),
        documents: drawings.len() - 1,
        floors: floors.len() - 1,
        spaces: spaces.len() - 1,
        types: kinds.len() - 1,
        components: components.len() - 1,
        missing,
    };
    let bytes = workbook(&[
        ("Contact", &people(&contacts, by, on)),
        ("Facility", &facility),
        ("Floor", &floors),
        ("Space", &spaces),
        ("Zone", &zones),
        ("Type", &kinds),
        ("Component", &components),
        ("System", &circuits),
        ("Document", &drawings),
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
