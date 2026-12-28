//! The use of rooms and their heating and cooling loads.
//!
//! - `archbuilder.space.set`: the zone, people, gains, temperatures and air changes of rooms.
//! - `archbuilder.space.loads`: the load of every enclosed room and zone, also as CSV.

use std::collections::BTreeMap;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::FieldPath;
use archbuilder_model::loads::{self, Design, Space};
use archbuilder_model::spatial;
use archbuilder_model::types::{ROOM, SPACE, space as slot};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::run::project;
use crate::structure::{create, ensure_valid};

/// The identifier of the command that sets the use of rooms.
pub const SPACE_SET: &str = "archbuilder.space.set";
/// The identifier of the load report.
pub const SPACE_LOADS: &str = "archbuilder.space.loads";

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// `text` as a cell of a comma-separated table; one that a spreadsheet would read as a formula is
/// marked as text.
#[must_use]
pub fn quoted(text: &str) -> String {
    let safe = if text.starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    format!("\"{safe}{}\"", text.replace('"', "\"\""))
}

/// Parameters of `archbuilder.space.set`; only what is given changes.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSpace {
    /// The rooms; else the selected rooms.
    #[serde(default)]
    pub rooms: Option<Vec<IdParam>>,
    /// The thermal zone, by name; empty takes the room out of its zone.
    #[serde(default)]
    pub zone: Option<String>,
    /// People in each room.
    #[serde(default)]
    pub people: Option<i64>,
    /// Lighting in watts per square meter.
    #[serde(default)]
    pub lighting: Option<f64>,
    /// Equipment in watts per square meter.
    #[serde(default)]
    pub equipment: Option<f64>,
    /// The winter temperature inside.
    #[serde(default)]
    pub heating: Option<f64>,
    /// The summer temperature inside.
    #[serde(default)]
    pub cooling: Option<f64>,
    /// Air changes per hour.
    #[serde(default)]
    pub air_changes: Option<f64>,
}

/// What `archbuilder.space.set` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SetSpaceResult {
    /// The rooms set.
    pub rooms: usize,
}

fn set(ctx: &mut Context<'_>, p: SetSpace) -> Result<SetSpaceResult> {
    let snapshot = ctx.snapshot();
    let rooms: Vec<ObjectId> = match &p.rooms {
        Some(rooms) => rooms.iter().map(|r| r.0).collect(),
        None => ctx
            .selection()
            .iter()
            .copied()
            .filter(|id| spatial::type_of(snapshot, *id).as_deref() == Some(ROOM))
            .collect(),
    };
    let within =
        |v: Option<f64>, (low, high): (f64, f64)| v.is_none_or(|v| (low..=high).contains(&v));
    if rooms.is_empty()
        || rooms
            .iter()
            .any(|id| spatial::type_of(snapshot, *id).as_deref() != Some(ROOM))
        || p.people
            .is_some_and(|n| !(slot::PEOPLE_RANGE.0..=slot::PEOPLE_RANGE.1).contains(&n))
        || !within(p.lighting, slot::GAIN_RANGE)
        || !within(p.equipment, slot::GAIN_RANGE)
        || !within(p.heating, slot::TEMPERATURE_RANGE)
        || !within(p.cooling, slot::TEMPERATURE_RANGE)
        || !within(p.air_changes, slot::AIR_CHANGE_RANGE)
        || p.zone.as_deref().is_some_and(|z| z.chars().count() > 128)
    {
        return Err(invalid());
    }
    let existing = loads::spaces(snapshot);
    let owner = project(snapshot)?;
    for &room in &rooms {
        let before = existing.get(&room);
        let mut new = before.map_or_else(Space::default, |(_, s)| s.clone());
        new.room = Some(room);
        if let Some(zone) = &p.zone {
            new.zone = Some(zone.trim().to_owned()).filter(|z| !z.is_empty());
        }
        new.people = p.people.or(new.people);
        new.lighting = p.lighting.unwrap_or(new.lighting);
        new.equipment = p.equipment.unwrap_or(new.equipment);
        new.heating = p.heating.unwrap_or(new.heating);
        new.cooling = p.cooling.unwrap_or(new.cooling);
        new.air_changes = p.air_changes.unwrap_or(new.air_changes);
        match before {
            Some((id, old)) => {
                let names = [
                    "room",
                    "zone",
                    "people",
                    "lighting",
                    "equipment",
                    "heating",
                    "cooling",
                    "air_changes",
                ];
                for ((name, value), was) in names.into_iter().zip(new.values()).zip(old.values()) {
                    if value != was {
                        ctx.txn()?.modify(*id, FieldPath::new(name), value)?;
                    }
                }
            }
            None => {
                create(ctx, SPACE, Some(owner), new.values())?;
            }
        }
    }
    ensure_valid(ctx)?;
    Ok(SetSpaceResult { rooms: rooms.len() })
}

/// Parameters of `archbuilder.space.loads`; what is left out takes a temperate design day.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpaceLoads {
    /// The winter temperature outside, -3 without it.
    #[serde(default)]
    pub winter: Option<f64>,
    /// The summer temperature outside, 33 without it.
    #[serde(default)]
    pub summer: Option<f64>,
    /// U-value of windows, 1.4 without it.
    #[serde(default)]
    pub window_u: Option<f64>,
    /// U-value of doors, 1.8 without it.
    #[serde(default)]
    pub door_u: Option<f64>,
    /// U-value of the roof, 0.3 without it.
    #[serde(default)]
    pub roof_u: Option<f64>,
    /// U-value of the lowest floor, 0.5 without it.
    #[serde(default)]
    pub floor_u: Option<f64>,
}

/// The load of one room.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoomLoad {
    /// The room.
    pub room: IdParam,
    /// Its number and name.
    pub name: String,
    /// Its zone.
    pub zone: Option<String>,
    /// Floor area in square meters.
    pub area: f64,
    /// Outside wall area in square meters.
    pub wall_area: f64,
    /// Window area in square meters.
    pub window_area: f64,
    /// Heating load in watts.
    pub heating: f64,
    /// Cooling load in watts.
    pub cooling: f64,
    /// Whether a wall without known materials took an assumed U-value.
    pub assumed: bool,
}

/// What `archbuilder.space.loads` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LoadReport {
    /// The rooms by storey and number.
    pub rooms: Vec<RoomLoad>,
    /// Heating and cooling in watts per zone; rooms without one are under an empty name.
    pub zones: BTreeMap<String, [f64; 2]>,
    /// Heating load of the whole building.
    pub heating: f64,
    /// Cooling load of the whole building.
    pub cooling: f64,
    /// The report.
    pub csv: String,
}

fn report(ctx: &Context<'_>, p: &SpaceLoads) -> Result<LoadReport> {
    let base = Design::default();
    let design = Design {
        winter: p.winter.unwrap_or(base.winter),
        summer: p.summer.unwrap_or(base.summer),
        window: p.window_u.unwrap_or(base.window),
        door: p.door_u.unwrap_or(base.door),
        roof: p.roof_u.unwrap_or(base.roof),
        floor: p.floor_u.unwrap_or(base.floor),
    };
    let temperature = |t: f64| (-70.0..=70.0).contains(&t);
    if !temperature(design.winter)
        || !temperature(design.summer)
        || [design.window, design.door, design.roof, design.floor]
            .iter()
            .any(|u| !(0.0..=10.0).contains(u))
    {
        return Err(invalid());
    }
    let mut zones: BTreeMap<String, [f64; 2]> = BTreeMap::new();
    let mut csv = String::from("room,zone,area_m2,wall_m2,window_m2,heating_w,cooling_w\n");
    let mut rooms = Vec::new();
    for load in loads::of(ctx.snapshot(), &design) {
        let Some(room) = load.room else {
            continue;
        };
        let zone = load.zone.clone().unwrap_or_default();
        csv.push_str(&format!(
            "{},{},{:.2},{:.2},{:.2},{:.0},{:.0}\n",
            quoted(&load.name),
            quoted(&zone),
            load.area,
            load.wall_area,
            load.window_area,
            load.heating,
            load.cooling
        ));
        // Spellings of one zone that differ only in case are one zone.
        let key = zones
            .keys()
            .find(|k| loads::same_zone(k, &zone))
            .cloned()
            .unwrap_or(zone);
        let sum = zones.entry(key).or_default();
        sum[0] += load.heating;
        sum[1] += load.cooling;
        rooms.push(RoomLoad {
            room: IdParam(room),
            name: load.name,
            zone: load.zone,
            area: load.area,
            wall_area: load.wall_area,
            window_area: load.window_area,
            heating: load.heating,
            cooling: load.cooling,
            assumed: load.assumed,
        });
    }
    Ok(LoadReport {
        heating: rooms.iter().map(|r| r.heating).sum(),
        cooling: rooms.iter().map(|r| r.cooling).sum(),
        rooms,
        zones,
        csv,
    })
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        SPACE_SET,
        Msg {
            message_id: "ab-cmd-space-set-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-space-set-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: SetSpace| set(ctx, p),
    ))?;
    registry.register(
        CommandSpec::new(
            SPACE_LOADS,
            Msg {
                message_id: "ab-cmd-space-loads-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-space-loads-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: SpaceLoads| report(ctx, &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
