//! Wall corner arrangements: `archbuilder.wall.corner` sets how the walls whose ends meet at a
//! point join there, and the read-only `archbuilder.wall.corner_list` lists the ways they can.
//!
//! The list is `archbuilder_model::corner::arrangements`: finite, without repeats, each entry
//! with the footprints it gives, which is also what a tool previews. Applying an entry writes the
//! join styles of the ends at that corner only, in one transaction; the other ends of the walls
//! do not change.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::corner::{self, Arrangement, Corner};
use archbuilder_model::spatial;
use archbuilder_model::types::STOREY;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::ensure_valid;

/// The identifier of the command that sets the arrangement of a wall corner.
pub const WALL_CORNER: &str = "archbuilder.wall.corner";
/// The identifier of the command that lists the arrangements of a wall corner.
pub const WALL_CORNER_LIST: &str = "archbuilder.wall.corner_list";

/// The pick radius of a corner when none is given, in meters.
const RADIUS: f64 = 0.3;

/// Parameters of `archbuilder.wall.corner` and `archbuilder.wall.corner_list`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AtCorner {
    /// A point `[x, y]` at the corner, in meters.
    pub at: [f64; 2],
    /// The storey; the first storey with a corner there when absent.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The pick radius in meters; 0.3 when absent.
    #[serde(default)]
    pub radius: Option<f64>,
    /// `corner`: the arrangement to apply, by its position in the list (from 0).
    #[serde(default)]
    pub arrangement: Option<usize>,
    /// `corner`, instead of `arrangement`: how many entries to step from the present one, 1 for
    /// the next and -1 for the previous; the list goes round.
    #[serde(default)]
    pub step: Option<i64>,
}

/// One arrangement of the list.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Row {
    /// `joined` (two walls mitered, more in a star or stopped at the walls that run on), `butt`
    /// or `square` (one wall stops at the other), `without` (one wall left out) or `apart` (no
    /// join).
    pub kind: &'static str,
    /// The wall that stops or is left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wall: Option<IdParam>,
}

/// What the corner commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Arranged {
    /// The point of the corner.
    pub at: [f64; 2],
    /// The walls whose ends meet there.
    pub walls: Vec<IdParam>,
    /// At a T: the wall the ends lie on, which runs through.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through: Option<IdParam>,
    /// The arrangements, without repeats.
    pub arrangements: Vec<Row>,
    /// The position of the arrangement the corner has (after the command); absent when its ends
    /// have join styles that no entry of the list gives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<usize>,
}

fn found(snapshot: &Snapshot, p: &AtCorner) -> Result<(Corner, Vec<Arrangement>)> {
    let radius = match p.radius {
        None => RADIUS,
        Some(r) if r.is_finite() && r > 0.0 && r <= 1000.0 => r,
        Some(_) => return Err(Error::new(arc_command::error::codes::PARAMS_INVALID)),
    };
    if !p.at.iter().all(|v| v.is_finite()) {
        return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
    }
    let storeys: Vec<ObjectId> = match p.storey {
        Some(IdParam(id)) => vec![id],
        None => spatial::objects(snapshot, STOREY)
            .iter()
            .map(|s| s.id)
            .collect(),
    };
    let corner = storeys
        .into_iter()
        .find_map(|storey| corner::corner_at(snapshot, storey, p.at, radius))
        .ok_or_else(|| Error::new(codes::NO_CORNER_AT))?;
    let list = corner::arrangements(snapshot, &corner);
    Ok((corner, list))
}

fn arranged(snapshot: &Snapshot, corner: &Corner, list: &[Arrangement]) -> Arranged {
    Arranged {
        at: corner.at,
        walls: corner.ends.iter().map(|e| IdParam(e.wall)).collect(),
        through: corner.through.map(IdParam),
        arrangements: list
            .iter()
            .map(|a| Row {
                kind: a.kind.name(),
                wall: a.wall.map(IdParam),
            })
            .collect(),
        current: corner::current(snapshot, corner, list),
    }
}

/// Applies an arrangement to the corner at a point: by position, or stepped from the present one.
fn set_corner(ctx: &mut Context<'_>, p: AtCorner) -> Result<Arranged> {
    let snapshot = ctx.snapshot().clone();
    let (corner, list) = found(&snapshot, &p)?;
    let count = list.len();
    let now = corner::current(&snapshot, &corner, &list);
    let target = match (p.arrangement, p.step) {
        (Some(k), None) if k < count => k,
        (None, Some(step)) => {
            let count = i64::try_from(count).unwrap_or(1).max(1);
            // From a corner without a present entry, the next is the first and the previous
            // the last.
            let from = match now {
                Some(now) => i64::try_from(now).unwrap_or(0),
                None => -i64::from(step > 0),
            };
            let at = (from + step % count).rem_euclid(count);
            usize::try_from(at).unwrap_or(0)
        }
        _ => return Err(Error::new(arc_command::error::codes::PARAMS_INVALID)),
    };
    let present = corner::styles_of(&snapshot, &corner);
    let wanted = &list
        .get(target)
        .ok_or_else(|| Error::new(arc_command::error::codes::PARAMS_INVALID))?
        .styles;
    for ((end, before), after) in corner.ends.iter().zip(&present).zip(wanted) {
        if before != after {
            let field = if end.end == 0 {
                "start_join"
            } else {
                "end_join"
            };
            ctx.txn()?.modify(
                end.wall,
                FieldPath::new(field),
                Some(Value::Enum(after.code())),
            )?;
        }
    }
    ensure_valid(ctx)?;
    Ok(arranged(ctx.snapshot(), &corner, &list))
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when a command is registered twice.
pub fn register(registry: &mut Registry) -> Result<()> {
    let (label, description) = (
        Msg {
            message_id: "ab-cmd-wall-corner-label",
        },
        Msg {
            message_id: "ab-cmd-wall-corner-description",
        },
    );
    registry.register(CommandSpec::new(
        WALL_CORNER,
        label.message_id,
        description.message_id,
        set_corner,
    ))?;
    let (label, description) = (
        Msg {
            message_id: "ab-cmd-wall-corner-list-label",
        },
        Msg {
            message_id: "ab-cmd-wall-corner-list-description",
        },
    );
    registry.register(
        CommandSpec::new(
            WALL_CORNER_LIST,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, p: AtCorner| {
                let (corner, list) = found(ctx.snapshot(), &p)?;
                Ok(arranged(ctx.snapshot(), &corner, &list))
            },
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
