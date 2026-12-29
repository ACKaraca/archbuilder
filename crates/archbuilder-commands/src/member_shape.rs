//! `archbuilder.column.lean` and `archbuilder.beam.bend`: columns out of plumb and beams on an
//! arc in plan ([`archbuilder_model::structural`]).

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{Accept, PointDims, PromptSequence, PromptStep};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::FieldPath;
use archbuilder_model::sketch::bulge_through;
use archbuilder_model::structural::{Beam, Column};
use archbuilder_model::types::{self, BEAM, COLUMN};
use archbuilder_model::{spatial, structural};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::structural::MembersCreated;
use crate::structure::{ensure_valid, expect};

/// The identifier of the command that leans columns.
pub const COLUMN_LEAN: &str = "archbuilder.column.lean";
/// The identifier of the command that bends beams.
pub const BEAM_BEND: &str = "archbuilder.beam.bend";

/// The identifier of the command that moves an end of a column or a beam.
pub const MEMBER_MOVE_END: &str = "archbuilder.member.move_end";
/// The identifier of the command that breaks the axis of beams.
pub const BEAM_CRANK: &str = "archbuilder.beam.crank";

/// The most members one call shapes.
const MAX_MEMBERS: usize = 2000;
/// A shorter length straightens the member, in meters.
const STRAIGHT: f64 = 1.0e-4;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.column.lean`: exactly one of `top` and `by`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeanColumns {
    /// The columns; else the selected ones.
    #[serde(default)]
    pub columns: Option<Vec<IdParam>>,
    /// Where the top of the first column stands, `[x, y]` in meters; the others lean alike.
    #[serde(default)]
    pub top: Option<[f64; 2]>,
    /// How far each top stands from its base, `[x, y]` in meters; `[0, 0]` sets them upright.
    #[serde(default)]
    pub by: Option<[f64; 2]>,
}

/// Parameters of `archbuilder.beam.bend`: exactly one of `through` and `rise`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BendBeams {
    /// The beams; else the selected ones.
    #[serde(default)]
    pub beams: Option<Vec<IdParam>>,
    /// A point `[x, y]` the first beam passes through, in meters; the others bend as far.
    #[serde(default)]
    pub through: Option<[f64; 2]>,
    /// How far the middle lies from the line between the ends, positive to the left of the
    /// direction from start to end; 0 straightens. At most half the distance of the ends.
    #[serde(default)]
    pub rise: Option<QuantityParam>,
}

/// Parameters of `archbuilder.beam.crank`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CrankBeams {
    /// The beams; else the selected ones.
    #[serde(default)]
    pub beams: Option<Vec<IdParam>>,
    /// Where the axis breaks, `[x, y]` in meters: the closest place of the plan line of each beam.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// How far the axis lies above the line between the ends there; negative below.
    #[serde(default)]
    pub up: Option<QuantityParam>,
    /// How far it lies to the left of the direction from start to end, in plan; 0.
    #[serde(default)]
    pub side: Option<QuantityParam>,
    /// Takes every kink away instead.
    #[serde(default)]
    pub remove: Option<bool>,
}

/// Parameters of `archbuilder.member.move_end`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveEnd {
    /// The column or the straight beam.
    pub member: IdParam,
    /// The end: `start` or `end`. A column starts at its base.
    pub end: String,
    /// Where the end of a beam goes in plan, `[x, y]` in meters.
    #[serde(default)]
    pub to: Option<[f64; 2]>,
    /// The elevation the end goes to. The other end stays where it is.
    #[serde(default)]
    pub z: Option<QuantityParam>,
}

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// The members of `kind` that `given` names, else the selected ones; at least one.
fn members(ctx: &Context<'_>, given: Option<Vec<IdParam>>, kind: &str) -> Result<Vec<ObjectId>> {
    let ids: Vec<ObjectId> = match given {
        Some(list) => list.into_iter().map(|IdParam(id)| id).collect(),
        None => ctx
            .selection()
            .iter()
            .copied()
            .filter(|id| spatial::type_of(ctx.snapshot(), *id).as_deref() == Some(kind))
            .collect(),
    };
    if ids.is_empty() {
        return Err(Error::new(crate::error::codes::NOTHING_SELECTED));
    }
    if ids.len() > MAX_MEMBERS {
        return Err(invalid());
    }
    for id in &ids {
        expect(ctx.snapshot(), *id, kind)?;
    }
    Ok(ids)
}

/// Writes the lengths `fields` to each of `ids`; `straight` clears them.
fn write(
    ctx: &mut Context<'_>,
    ids: Vec<ObjectId>,
    fields: &[(&str, f64)],
    straight: bool,
) -> Result<MembersCreated> {
    for id in &ids {
        for (field, length) in fields {
            let value = (!straight).then(|| types::length(*length));
            ctx.txn()?.modify(*id, FieldPath::new(*field), value)?;
        }
    }
    ensure_valid(ctx)?;
    Ok(MembersCreated {
        members: ids.into_iter().map(IdParam).collect(),
    })
}

fn lean(ctx: &mut Context<'_>, p: LeanColumns) -> Result<MembersCreated> {
    let ids = members(ctx, p.columns, COLUMN)?;
    let by = match (p.top, p.by) {
        (Some(top), None) => {
            let first = expect(ctx.snapshot(), ids[0], COLUMN)?;
            let at = Column::from_values(&first.values).ok_or_else(invalid)?.at;
            [top[0] - at[0], top[1] - at[1]]
        }
        (None, Some(by)) => by,
        _ => return Err(invalid()),
    };
    if !by.iter().all(|v| v.is_finite()) {
        return Err(invalid());
    }
    let straight = by[0].hypot(by[1]) < STRAIGHT;
    write(ctx, ids, &[("lean_x", by[0]), ("lean_y", by[1])], straight)
}

fn bend(ctx: &mut Context<'_>, p: BendBeams) -> Result<MembersCreated> {
    let ids = members(ctx, p.beams, BEAM)?;
    let rise = match (p.through, p.rise) {
        (Some(via), None) => {
            let first = expect(ctx.snapshot(), ids[0], BEAM)?;
            let b = Beam::from_values(&first.values).ok_or_else(invalid)?;
            // A bulge is positive to the right of the direction from start to end.
            let bulge = bulge_through(b.start, via, b.end).ok_or_else(invalid)?;
            -bulge * b.plan_length() / 2.0
        }
        (None, Some(rise)) => crate::length(ctx, &rise)?.value(),
        _ => return Err(invalid()),
    };
    if !rise.is_finite() || rise.abs() > structural::BEND_RANGE.1 {
        return Err(invalid());
    }
    for id in &ids {
        ctx.txn()?.modify(*id, FieldPath::new("kinks"), None)?;
    }
    write(ctx, ids, &[("bend", rise)], rise.abs() < STRAIGHT)
}

/// Adds a kink to the beams at `at`, in place of one that is there; a beam on an arc loses its arc.
fn crank(ctx: &mut Context<'_>, p: CrankBeams) -> Result<MembersCreated> {
    let ids = members(ctx, p.beams, BEAM)?;
    if p.remove == Some(true) {
        for id in &ids {
            ctx.txn()?.modify(*id, FieldPath::new("kinks"), None)?;
        }
        ensure_valid(ctx)?;
        return Ok(MembersCreated {
            members: ids.into_iter().map(IdParam).collect(),
        });
    }
    let at = p.at.filter(|at| at.iter().all(|v| v.is_finite()));
    let (at, up) = at.zip(p.up).ok_or_else(invalid)?;
    let up = crate::length(ctx, &up)?.value();
    let side = match &p.side {
        Some(side) => crate::length(ctx, side)?.value(),
        None => 0.0,
    };
    for id in &ids {
        let object = expect(ctx.snapshot(), *id, BEAM)?;
        let mut b = Beam::from_values(&object.values).ok_or_else(invalid)?;
        let run = [b.end[0] - b.start[0], b.end[1] - b.start[1]];
        let part = ((at[0] - b.start[0]) * run[0] + (at[1] - b.start[1]) * run[1])
            / (run[0] * run[0] + run[1] * run[1]);
        if !(structural::KINK_PARTS.0..=structural::KINK_PARTS.1).contains(&part) {
            return Err(invalid());
        }
        b.kinks
            .retain(|k| (k.part - part).abs() >= structural::KINK_PARTS.0);
        if b.kinks.len() >= structural::MAX_KINKS {
            return Err(invalid());
        }
        b.kinks.push(structural::Kink { part, up, side });
        b.kinks.sort_by(|x, y| x.part.total_cmp(&y.part));
        let value = structural::kinks_value(&b.kinks);
        let txn = ctx.txn()?;
        txn.modify(*id, FieldPath::new("kinks"), value)?;
        txn.modify(*id, FieldPath::new("bend"), None)?;
    }
    ensure_valid(ctx)?;
    Ok(MembersCreated {
        members: ids.into_iter().map(IdParam).collect(),
    })
}

/// Moves one end; the other keeps its place. A column that reached a floor gets a height of its
/// own when its top is moved; one that reaches a level keeps it, with another offset.
fn move_end(ctx: &mut Context<'_>, p: MoveEnd) -> Result<MembersCreated> {
    let IdParam(id) = p.member;
    let at_end = match p.end.as_str() {
        "start" => false,
        "end" => true,
        _ => return Err(invalid()),
    };
    let z = match &p.z {
        Some(z) => Some(crate::length(ctx, z)?.value()).filter(|z| z.is_finite()),
        None => None,
    };
    if !p.to.iter().flatten().all(|v| v.is_finite()) || (p.to.is_none() && z.is_none()) {
        return Err(invalid());
    }
    let snapshot = ctx.snapshot().clone();
    let object = spatial::get(&snapshot, id).ok_or_else(invalid)?;
    let level = object
        .header
        .owner
        .and_then(|s| spatial::get(&snapshot, s))
        .map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s));
    let mut fields: Vec<(&str, Option<arc_doc::Value>)> = Vec::new();
    match spatial::type_of(&snapshot, id).as_deref() {
        Some(COLUMN) => {
            let c = Column::from_values(&object.values).ok_or_else(invalid)?;
            let (base, top) = c.span(&snapshot, level).ok_or_else(invalid)?;
            let (Some(z), None) = (z, p.to) else {
                return Err(invalid());
            };
            let named = c.top_level.is_some() && c.top_host.is_none();
            if at_end {
                if named {
                    let offset = c.top_offset + z - top;
                    fields.push(("top_offset", Some(types::length(offset))));
                } else {
                    fields.push(("top_host", None));
                    fields.push(("top_level", None));
                    fields.push(("height", Some(types::length(z - base))));
                }
            } else {
                fields.push(("base_offset", Some(types::length(z - level))));
                if !named && c.top_host.is_none() {
                    fields.push(("height", Some(types::length(top - z))));
                }
            }
        }
        Some(BEAM) => {
            let b = Beam::from_values(&object.values).ok_or_else(invalid)?;
            let [x, y, height] = if at_end {
                ["end_x", "end_y", "end_z"]
            } else {
                ["start_x", "start_y", "start_z"]
            };
            let other = if at_end { b.start } else { b.end };
            if let Some(to) = p.to {
                if (to[0] - other[0]).hypot(to[1] - other[1]) < structural::LENGTH_RANGE.0 {
                    return Err(invalid());
                }
                fields.push((x, Some(types::length(to[0]))));
                fields.push((y, Some(types::length(to[1]))));
            }
            if let Some(z) = z {
                fields.push((height, Some(types::length(z - level))));
            }
        }
        _ => return Err(invalid()),
    }
    for (field, value) in fields {
        ctx.txn()?.modify(id, FieldPath::new(field), value)?;
    }
    ensure_valid(ctx)?;
    Ok(MembersCreated {
        members: vec![IdParam(id)],
    })
}

fn point(key: &str, message: &Msg) -> PromptSequence {
    PromptSequence::new().step(PromptStep::new(
        key,
        message.message_id,
        Accept::Point {
            dims: PointDims::Two,
        },
    ))
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            COLUMN_LEAN,
            Msg {
                message_id: "ab-cmd-column-lean-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-column-lean-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: LeanColumns| lean(ctx, p),
        )
        .with_prompts(point(
            "top",
            &Msg {
                message_id: "ab-prompt-column-lean-top",
            },
        )),
    )?;
    let place = PromptStep::new(
        "at",
        Msg {
            message_id: "ab-prompt-beam-crank-at",
        }
        .message_id,
        Accept::Point {
            dims: PointDims::Two,
        },
    );
    let height = PromptStep::new(
        "up",
        Msg {
            message_id: "ab-prompt-beam-crank-up",
        }
        .message_id,
        Accept::Distance {
            min: Some(structural::OFFSET_RANGE.0),
            max: Some(structural::OFFSET_RANGE.1),
        },
    );
    registry.register(
        CommandSpec::new(
            BEAM_CRANK,
            Msg {
                message_id: "ab-cmd-beam-crank-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-beam-crank-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: CrankBeams| crank(ctx, p),
        )
        .with_prompts(PromptSequence::new().step(place).step(height)),
    )?;
    registry.register(
        CommandSpec::new(
            BEAM_BEND,
            Msg {
                message_id: "ab-cmd-beam-bend-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-beam-bend-description",
            }
            .message_id,
            |ctx: &mut Context<'_>, p: BendBeams| bend(ctx, p),
        )
        .with_prompts(point(
            "through",
            &Msg {
                message_id: "ab-prompt-beam-bend-through",
            },
        )),
    )?;
    registry.register(CommandSpec::new(
        MEMBER_MOVE_END,
        Msg {
            message_id: "ab-cmd-member-move-end-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-member-move-end-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: MoveEnd| move_end(ctx, p),
    ))
}
