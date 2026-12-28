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
    write(ctx, ids, &[("bend", rise)], rise.abs() < STRAIGHT)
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
    )
}
