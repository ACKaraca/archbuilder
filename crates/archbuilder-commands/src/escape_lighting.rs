//! Escape lighting ([`archbuilder_model::escape_lighting`]): `archbuilder.escape_lighting.lay_out`
//! hangs emergency lights and exit signs along the ways out, and
//! `archbuilder.escape_lighting.report` tells where they are missing.

use std::collections::BTreeMap;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::Snapshot;
use archbuilder_model::escape_lighting::{self, Finding, Seat};
use archbuilder_model::spatial;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::fire_water::{against, place};
use crate::structure::ensure_valid;

/// The identifier of the command that places the lights and signs.
pub const ESCAPE_LIGHTING_LAY_OUT: &str = "archbuilder.escape_lighting.lay_out";
/// The identifier of the query of what is missing.
pub const ESCAPE_LIGHTING_REPORT: &str = "archbuilder.escape_lighting.report";

/// The families with their width, depth and height, in meters.
const LIGHT: (&str, [f64; 3]) = ("emergency_light", [0.35, 0.07, 0.12]);
const SIGN: (&str, [f64; 3]) = ("exit_sign", [0.35, 0.05, 0.18]);
/// How high the lower edge of a sign over a door is, in meters.
const OVER_DOOR: f64 = 2.25;
/// The lowest a sign hangs in a way, in meters.
const HEAD: f64 = 2.1;

/// Parameters of `archbuilder.escape_lighting.lay_out`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LayOut {
    /// The storeys; all with rooms when absent.
    pub storeys: Option<Vec<IdParam>>,
}

/// What `archbuilder.escape_lighting.lay_out` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LaidOut {
    /// The new lights and signs.
    pub components: Vec<IdParam>,
    /// How many of them are lights.
    pub lights: usize,
    /// How many of them are signs.
    pub signs: usize,
}

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoParams {}

/// Something that is missing.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FindingReport {
    /// `dark`, `no_sign` or `no_way`.
    pub finding: &'static str,
    /// Where in the room: `exit`, `stair`, `turn`, `way` or `large_room`.
    pub place: Option<&'static str>,
    /// The room.
    pub room: IdParam,
    /// Its name.
    pub name: String,
    /// The number of places.
    pub count: usize,
}

/// The escape lighting of a storey.
#[derive(Debug, Serialize, JsonSchema)]
pub struct StoreyReport {
    /// The storey.
    pub storey: IdParam,
    /// Its name.
    pub name: String,
    /// Its emergency lights.
    pub lights: usize,
    /// Its exit signs.
    pub signs: usize,
    /// What is missing.
    pub findings: Vec<FindingReport>,
}

/// What `archbuilder.escape_lighting.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EscapeReport {
    /// The storeys with rooms, the lowest first.
    pub storeys: Vec<StoreyReport>,
}

fn lay_out(ctx: &mut Context<'_>, p: LayOut) -> Result<LaidOut> {
    let snapshot = ctx.snapshot().clone();
    let asked: Vec<ObjectId> = p.storeys.iter().flatten().map(|id| id.0).collect();
    let seats: Vec<Seat> = spatial::buildings(&snapshot)
        .iter()
        .flat_map(|b| spatial::storeys(&snapshot, b.id))
        .map(|s| s.storey.id)
        .filter(|id| asked.is_empty() || asked.contains(id))
        .flat_map(|id| escape_lighting::seats(&snapshot, id))
        .collect();
    if seats.is_empty() {
        return Err(Error::new(codes::ESCAPE_LIGHTING_NOTHING));
    }
    let library = LoadLibrary {
        category: None,
        families: vec![LIGHT.0.to_owned(), SIGN.0.to_owned()],
    };
    let types: BTreeMap<String, ObjectId> = load_library(ctx, library)?
        .families
        .into_iter()
        .filter_map(|f| Some((f.key, f.types.first()?.id.0)))
        .collect();
    let mut out = LaidOut {
        components: Vec::new(),
        lights: 0,
        signs: 0,
    };
    for seat in &seats {
        ctx.checkpoint()?;
        let (key, [w, d, h]) = if seat.sign { SIGN } else { LIGHT };
        let family_type = types
            .get(key)
            .copied()
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let wall = seat.door.and_then(|door| {
            crate::lettering::face(
                &snapshot,
                seat.storey,
                [0, 1].map(|i| {
                    // A point just inside the door.
                    door[i] + (seat.at[i] - door[i]) * 0.7
                }),
            )
        });
        let (at, turn, offset) = if let Some((at, out)) = wall {
            let (at, turn) = against(at, out, d);
            (at, turn, OVER_DOOR)
        } else {
            let turn = against(seat.at, seat.facing, d).1;
            let under = crate::low_voltage::underside(&snapshot, seat.storey, seat.at) - h;
            // Over a door in a glass front the sign hangs before it.
            (
                seat.at,
                turn,
                if seat.sign {
                    under.clamp(HEAD, 2.6)
                } else {
                    under
                },
            )
        };
        let id = place(
            ctx,
            seat.storey,
            family_type,
            (at, turn, offset),
            [w, d],
            BTreeMap::new(),
        )?;
        out.components.push(IdParam(id));
        if seat.sign {
            out.signs += 1;
        } else {
            out.lights += 1;
        }
    }
    ensure_valid(ctx)?;
    Ok(out)
}

fn report(snapshot: &Snapshot) -> EscapeReport {
    let storeys = escape_lighting::report(snapshot).into_iter().map(|s| {
        let findings = s.findings.into_iter().map(|f| {
            let (finding, room, name, place, count) = match f {
                Finding::Dark(id, name, why, n) => ("dark", id, name, Some(why.name()), n),
                Finding::NoSign(id, name, why, n) => ("no_sign", id, name, Some(why.name()), n),
                Finding::NoWay(id, name) => ("no_way", id, name, None, 1),
            };
            FindingReport {
                finding,
                place,
                room: IdParam(room),
                name,
                count,
            }
        });
        StoreyReport {
            storey: IdParam(s.id),
            name: s.name,
            lights: s.lights,
            signs: s.signs,
            findings: findings.collect(),
        }
    });
    EscapeReport {
        storeys: storeys.collect(),
    }
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-escape-lighting-lay-out-label",
    };
    let description = Msg {
        message_id: "ab-cmd-escape-lighting-lay-out-description",
    };
    registry.register(CommandSpec::new(
        ESCAPE_LIGHTING_LAY_OUT,
        label.message_id,
        description.message_id,
        lay_out,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-escape-lighting-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-escape-lighting-report-description",
    };
    registry.register(
        CommandSpec::new(
            ESCAPE_LIGHTING_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: NoParams| Ok(report(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
