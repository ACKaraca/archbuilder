//! Leaving a building in a fire ([`archbuilder_model::egress`]).
//!
//! - `archbuilder.egress.report`: the ways out over the storeys, the widths of doors and stairs
//!   for the people, the exits of each storey, and the fire zones with what does not hold.
//! - `archbuilder.egress.set_zone`: puts rooms into a fire zone.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Value};
use archbuilder_model::egress::{self, RATING_RANGE, Report, Rules};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, BUILDING, ROOM};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::structure::ensure_valid;

/// The identifier of the report.
pub const EGRESS_REPORT: &str = "archbuilder.egress.report";
/// The identifier of the command that sets the fire zone of rooms.
pub const EGRESS_SET_ZONE: &str = "archbuilder.egress.set_zone";
/// The most characters of the name of a zone.
const MAX_NAME: usize = 128;

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// Parameters of `archbuilder.egress.report`; what is left out takes a common value.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EgressParams {
    /// The building; else the first one.
    #[serde(default)]
    pub building: Option<IdParam>,
    /// The clear width that a way is looked for with, in meters (0.2 to 3); 0.6.
    #[serde(default)]
    pub way_width: Option<f64>,
    /// The longest way to the outside, stairs included, in meters; 45.
    #[serde(default)]
    pub way: Option<f64>,
    /// The area of one person in a room without a number of people, in square meters; 10.
    #[serde(default)]
    pub person_area: Option<f64>,
    /// The width of a door for each person, in meters; 0.005.
    #[serde(default)]
    pub door_each: Option<f64>,
    /// The width of a stair for each person, in meters; 0.008.
    #[serde(default)]
    pub stair_each: Option<f64>,
    /// The least width of an exit door, in meters; 0.8.
    #[serde(default)]
    pub door: Option<f64>,
    /// The least width of a stair, in meters; 1.2.
    #[serde(default)]
    pub stair: Option<f64>,
    /// A storey with more people needs two exits; 50.
    #[serde(default)]
    pub one_exit: Option<f64>,
    /// The largest area of a fire zone in square meters; 1500.
    #[serde(default)]
    pub zone_area: Option<f64>,
    /// The minutes a wall between two zones withstands a fire (0 to 360); 60.
    #[serde(default)]
    pub wall_rating: Option<i64>,
    /// The minutes a door or window in it does (0 to 360); 30.
    #[serde(default)]
    pub door_rating: Option<i64>,
}

/// The way out of a room.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EgressRoom {
    /// The room.
    pub room: IdParam,
    /// Its number and name.
    pub name: String,
    /// The people in it.
    pub people: f64,
    /// The way to the outside in meters; absent without one.
    pub length: Option<f64>,
    /// Whether it is missing or too long.
    pub over: bool,
}

/// A door to the outside or a stair.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EgressExit {
    /// The door, opening or stair.
    pub object: IdParam,
    /// Its name.
    pub name: String,
    /// Whether it is a stair.
    pub stair: bool,
    /// The people that pass it, of the storey that sends the most.
    pub people: f64,
    /// Its width in meters.
    pub width: f64,
    /// The width they need, in meters.
    pub needed: f64,
}

/// The exits of a storey.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EgressStorey {
    /// The storey.
    pub storey: IdParam,
    /// Its name.
    pub name: String,
    /// The people on it.
    pub people: f64,
    /// The exits it has.
    pub exits: usize,
    /// The exits it needs.
    pub needed: usize,
}

/// A fire zone.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FireZone {
    /// Its name.
    pub name: String,
    /// Its area in square meters.
    pub area: f64,
    /// The people in it.
    pub people: f64,
    /// Whether it is larger than allowed.
    pub over: bool,
    /// Its rooms.
    pub rooms: Vec<IdParam>,
}

/// Something between two fire zones that does not hold the fire long enough.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FireGap {
    /// The wall, door, window or opening.
    pub object: IdParam,
    /// Its name.
    pub name: String,
    /// The zones on its sides.
    pub zones: [String; 2],
    /// Its fire resistance in minutes; absent when it says none.
    pub rating: Option<i64>,
    /// What is asked for; absent for an opening.
    pub needed: Option<i64>,
}

/// What `archbuilder.egress.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EgressResult {
    /// The rooms, the longest way first.
    pub rooms: Vec<EgressRoom>,
    /// The doors and stairs, the narrowest for their people first.
    pub exits: Vec<EgressExit>,
    /// The storeys with rooms, from below.
    pub storeys: Vec<EgressStorey>,
    /// The fire zones.
    pub zones: Vec<FireZone>,
    /// What does not hold between them.
    pub gaps: Vec<FireGap>,
}

fn rules_of(p: &EgressParams) -> Result<Rules> {
    let usual = Rules::default();
    let within = |v: Option<f64>, usual: f64, (low, high): (f64, f64)| {
        let v = v.unwrap_or(usual);
        (low..=high).contains(&v).then_some(v).ok_or_else(invalid)
    };
    let minutes = |v: Option<i64>, usual: i64| {
        let v = v.unwrap_or(usual);
        (RATING_RANGE.0..=RATING_RANGE.1)
            .contains(&v)
            .then_some(v)
            .ok_or_else(invalid)
    };
    let width = archbuilder_model::travel::WIDTH_RANGE;
    Ok(Rules {
        way_width: within(p.way_width, usual.way_width, width)?,
        way: within(p.way, usual.way, (1.0, 1000.0))?,
        person_area: within(p.person_area, usual.person_area, (0.1, 1000.0))?,
        door_each: within(p.door_each, usual.door_each, (0.0, 0.1))?,
        stair_each: within(p.stair_each, usual.stair_each, (0.0, 0.1))?,
        door: within(p.door, usual.door, (0.0, 10.0))?,
        stair: within(p.stair, usual.stair, (0.0, 10.0))?,
        one_exit: within(p.one_exit, usual.one_exit, (0.0, 1.0e6))?,
        zone_area: within(p.zone_area, usual.zone_area, (1.0, 1.0e6))?,
        wall_rating: minutes(p.wall_rating, usual.wall_rating)?,
        door_rating: minutes(p.door_rating, usual.door_rating)?,
    })
}

fn report(ctx: &Context<'_>, p: &EgressParams) -> Result<EgressResult> {
    let rules = rules_of(p)?;
    let snapshot = ctx.snapshot();
    let building = match p.building {
        Some(id) if spatial::type_of(snapshot, id.0).as_deref() == Some(BUILDING) => id.0,
        Some(_) => return Err(invalid()),
        None => spatial::buildings(snapshot).first().ok_or_else(invalid)?.id,
    };
    let Report {
        rooms,
        exits,
        storeys,
        zones,
        gaps,
    } = egress::report(snapshot, building, &rules);
    Ok(EgressResult {
        rooms: rooms
            .into_iter()
            .map(|r| EgressRoom {
                room: IdParam(r.room),
                name: r.name,
                people: r.people,
                length: r.length,
                over: r.over,
            })
            .collect(),
        exits: exits
            .into_iter()
            .map(|e| EgressExit {
                object: IdParam(e.object),
                name: e.name,
                stair: e.stair,
                people: e.people,
                width: e.width,
                needed: e.needed,
            })
            .collect(),
        storeys: storeys
            .into_iter()
            .map(|s| EgressStorey {
                storey: IdParam(s.storey),
                name: s.name,
                people: s.people,
                exits: s.exits,
                needed: s.needed,
            })
            .collect(),
        zones: zones
            .into_iter()
            .map(|z| FireZone {
                name: z.name,
                over: z.area > rules.zone_area,
                area: z.area,
                people: z.people,
                rooms: z.rooms.into_iter().map(IdParam).collect(),
            })
            .collect(),
        gaps: gaps
            .into_iter()
            .map(|g| FireGap {
                object: IdParam(g.object),
                name: g.name,
                zones: g.zones,
                rating: g.rating,
                needed: g.needed,
            })
            .collect(),
    })
}

/// Parameters of `archbuilder.egress.set_zone`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetFireZone {
    /// The rooms; else the selected ones.
    #[serde(default)]
    pub rooms: Option<Vec<IdParam>>,
    /// The name of the zone; empty takes the rooms out of theirs.
    pub fire_zone: String,
}

/// What `archbuilder.egress.set_zone` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SetFireZoneResult {
    /// The rooms in the zone now.
    pub rooms: usize,
}

fn set_zone(ctx: &mut Context<'_>, p: SetFireZone) -> Result<SetFireZoneResult> {
    let is_room =
        |ctx: &Context<'_>, id| spatial::type_of(ctx.snapshot(), id).as_deref() == Some(ROOM);
    let rooms: Vec<ObjectId> = match &p.rooms {
        Some(rooms) => rooms.iter().map(|r| r.0).collect(),
        None => ctx
            .selection()
            .iter()
            .copied()
            .filter(|id| is_room(ctx, *id))
            .collect(),
    };
    let name = p.fire_zone.trim();
    if rooms.is_empty()
        || !rooms.iter().all(|id| is_room(ctx, *id))
        || name.chars().count() > MAX_NAME
    {
        return Err(invalid());
    }
    let value = (!name.is_empty()).then(|| Value::String(name.to_owned()));
    for id in &rooms {
        let now = spatial::get(ctx.snapshot(), *id)
            .and_then(|o| types::text(&o.values, types::room::FIRE_ZONE).map(str::to_owned));
        if now.as_deref().unwrap_or_default() != name {
            ctx.txn()?
                .modify(*id, FieldPath::new("fire_zone"), value.clone())?;
        }
    }
    ensure_valid(ctx)?;
    Ok(SetFireZoneResult { rooms: rooms.len() })
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            EGRESS_REPORT,
            Msg {
                message_id: "ab-cmd-egress-report-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-egress-report-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: EgressParams| report(ctx, &p),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    registry.register(CommandSpec::new(
        EGRESS_SET_ZONE,
        Msg {
            message_id: "ab-cmd-egress-set-zone-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-egress-set-zone-description",
        }
        .message_id,
        set_zone,
    ))
}
