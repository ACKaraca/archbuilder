//! Dimensions that keep their lengths or equal distances ([`archbuilder_model::hold`]): the elements
//! they measure follow what moved, and `archbuilder.annotation.restore` brings back what was lost.

use std::collections::BTreeSet;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::Snapshot;
use archbuilder_model::annotation::{Annotation, Hold};
use archbuilder_model::hold as model;
use archbuilder_model::spatial;
use archbuilder_model::transform::Xform;
use archbuilder_model::types::ANNOTATION;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::modify::{gather, transform_in_place};
use crate::structure::ensure_valid;

/// The identifier of the command that moves elements until dimensions measure what they keep.
pub const RESTORE: &str = "archbuilder.annotation.restore";

/// The most elements that follow one command.
const MAX_FOLLOWERS: usize = 200;

fn read(snapshot: &Snapshot, id: ObjectId) -> Option<Annotation> {
    spatial::get(snapshot, id)
        .filter(|_| spatial::type_of(snapshot, id).as_deref() == Some(ANNOTATION))
        .and_then(|o| Annotation::from_values(&o.values))
}

/// Moves the elements of the dimension `id` until it measures what it keeps; those of `still`
/// stay, and what moved is added to them. Returns how many moved.
fn settle(ctx: &mut Context<'_>, id: ObjectId, still: &mut BTreeSet<ObjectId>) -> Result<usize> {
    let mut moved = 0;
    // The elements move one at a time: the corners of a wall may carry the next one along.
    while moved < MAX_FOLLOWERS {
        let now = ctx.txn()?.snapshot().clone();
        let Some(annotation) = read(&now, id).filter(|a| model::is_broken(&now, a)) else {
            break;
        };
        // Points between equal ends are put back even when they are what moved.
        let none = BTreeSet::new();
        let equal = annotation.hold == Hold::Equal && moved == 0;
        let stay = if equal { &none } else { &*still };
        let Some((object, by)) = model::moves(&now, &annotation, stay).into_iter().next() else {
            break;
        };
        let set = gather(ctx, Some(vec![IdParam(object)]))?;
        transform_in_place(ctx, &set, &Xform::Translate(by), false)?;
        still.insert(object);
        moved += 1;
    }
    Ok(moved)
}

/// Makes the elements of locked and equal dimensions follow what this command moved. A dimension
/// that was broken before is left alone.
///
/// # Errors
/// `ab.cmd.dimension_holds` when an element cannot go where a dimension needs it.
pub(crate) fn follow(ctx: &mut Context<'_>, moved: &[ObjectId]) -> Result<()> {
    let holding = model::holding(ctx.snapshot());
    if holding.is_empty() {
        return Ok(());
    }
    let base = ctx.txn()?.base().clone();
    let mut still: BTreeSet<ObjectId> = moved.iter().copied().collect();
    // Each round may break another dimension, which then follows too.
    for _ in 0..=holding.len() {
        let mut any = false;
        for entry in &holding {
            if !model::is_broken(&base, &entry.annotation) {
                any |= settle(ctx, entry.id, &mut still).map_err(|error| {
                    Error::new(codes::DIMENSION_HOLDS).with_arg("reason", error.code())
                })? > 0;
            }
        }
        if !any {
            break;
        }
    }
    Ok(())
}

/// Moves the elements of the dimension `id` until it measures what it keeps.
///
/// # Errors
/// `ab.cmd.dimension_holds` when that is not possible.
pub(crate) fn restore_one(ctx: &mut Context<'_>, id: ObjectId) -> Result<usize> {
    let moved = settle(ctx, id, &mut BTreeSet::new())?;
    let now = ctx.txn()?.snapshot().clone();
    if read(&now, id).is_some_and(|a| model::is_broken(&now, &a)) {
        return Err(Error::new(codes::DIMENSION_HOLDS).with_arg("reason", ""));
    }
    Ok(moved)
}

/// Parameters of `archbuilder.annotation.restore`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Restore {
    /// The dimensions; else the selected ones.
    #[serde(default)]
    pub annotations: Option<Vec<IdParam>>,
}

/// What `archbuilder.annotation.restore` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Restored {
    /// How many elements moved.
    pub moved: usize,
}

fn restore(ctx: &mut Context<'_>, p: Restore) -> Result<Restored> {
    let snapshot = ctx.snapshot().clone();
    let ids: Vec<ObjectId> = match p.annotations {
        Some(list) => list.into_iter().map(|IdParam(id)| id).collect(),
        None => ctx
            .selection()
            .iter()
            .copied()
            .filter(|id| read(&snapshot, *id).is_some())
            .collect(),
    };
    if ids.is_empty() {
        return Err(Error::new(codes::NOTHING_SELECTED));
    }
    let mut moved = 0;
    for id in ids {
        read(&snapshot, id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        moved += restore_one(ctx, id)?;
    }
    ensure_valid(ctx)?;
    Ok(Restored { moved })
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        RESTORE,
        Msg {
            message_id: "ab-cmd-annotation-restore-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-annotation-restore-description",
        }
        .message_id,
        restore,
    ))
}
