//! Joins and cuts of bodies: `archbuilder.body.join`, `separate`, `leave`, `swap_priority`,
//! `cut`, `remove_cut` and the read-only `archbuilder.body.list`.
//!
//! Each names two elements (walls, columns, beams, floors, roofs), or takes the two selected
//! ones. A join and a cut are records (`archbuilder_model::bodies`); nothing else is stored, and
//! the bodies, the views, the quantities and the exchange files derive from them. One call is one
//! transaction and one undo step.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::bodies::{self, Cut, Join, State, Through};
use archbuilder_model::spatial;
use archbuilder_model::types::{BODY_CUT, BODY_JOIN};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid};

/// The identifier of the command that joins two bodies.
pub const BODY_JOIN_COMMAND: &str = "archbuilder.body.join";
/// The identifier of the command that separates two joined bodies.
pub const BODY_SEPARATE: &str = "archbuilder.body.separate";
/// The identifier of the command that leaves two overlapping bodies apart for good.
pub const BODY_LEAVE: &str = "archbuilder.body.leave";
/// The identifier of the command that swaps which body of a join runs through.
pub const BODY_SWAP_PRIORITY: &str = "archbuilder.body.swap_priority";
/// The identifier of the command that cuts one body with another.
pub const BODY_CUT_COMMAND: &str = "archbuilder.body.cut";
/// The identifier of the command that removes a cut.
pub const BODY_REMOVE_CUT: &str = "archbuilder.body.remove_cut";
/// The identifier of the command that lists joins, cuts and overlaps.
pub const BODY_LIST: &str = "archbuilder.body.list";

/// Two bodies: both named, or the two selected elements.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    /// The first body; for a cut, the body that loses space.
    #[serde(default)]
    pub first: Option<IdParam>,
    /// The second body; for a cut, the body whose space is removed from the first.
    #[serde(default)]
    pub second: Option<IdParam>,
}

/// What a join or cut command returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Bonded {
    /// The two bodies, as the record names them.
    pub bodies: [IdParam; 2],
    /// The body that runs through, for a join that is active.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through: Option<IdParam>,
    /// Whether the join has an effect now; a join of bodies that do not touch sleeps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
}

/// The pair a command works on: the two named bodies, else the two selected elements.
fn pair_of(ctx: &Context<'_>, p: &Pair) -> Result<(ObjectId, ObjectId)> {
    let (a, b) = match (p.first, p.second, ctx.selection()) {
        (Some(IdParam(a)), Some(IdParam(b)), _) => (a, b),
        (None, None, [a, b]) => (*a, *b),
        _ => return Err(Error::new(codes::BODY_PAIR)),
    };
    let snapshot = ctx.snapshot();
    if a == b || !bodies::is_body(snapshot, a) || !bodies::is_body(snapshot, b) {
        return Err(Error::new(codes::BODY_PAIR));
    }
    Ok((a, b))
}

fn bonded(snapshot: &Snapshot, a: ObjectId, b: ObjectId) -> Bonded {
    let join = bodies::join_of(snapshot, a, b);
    let active = join.map(|j| bodies::is_active(snapshot, &j));
    Bonded {
        bodies: join.map_or([IdParam(a), IdParam(b)], |j| {
            [IdParam(j.first), IdParam(j.second)]
        }),
        through: join
            .filter(|_| active == Some(true))
            .map(|j| IdParam(bodies::runs_through(snapshot, &j))),
        active,
    }
}

/// Writes the state of the join of the pair, making the record when there is none.
fn set_state(ctx: &mut Context<'_>, a: ObjectId, b: ObjectId, state: State) -> Result<()> {
    match bodies::join_of(ctx.snapshot(), a, b) {
        Some(join) => ctx.txn()?.modify(
            join.id,
            FieldPath::new("state"),
            Some(Value::Enum(state.code())),
        )?,
        None => {
            create(
                ctx,
                BODY_JOIN,
                None,
                Join::values(a, b, state, Through::Auto),
            )?;
        }
    }
    ensure_valid(ctx)
}

fn touching(snapshot: &Snapshot, a: ObjectId, b: ObjectId) -> bool {
    let parts = |id| spatial::get(snapshot, id).and_then(|o| bodies::prisms(snapshot, &o));
    parts(a)
        .zip(parts(b))
        .is_some_and(|(x, y)| bodies::touch(&x, &y))
}

/// Joins two bodies that touch: they read and count as one, and the one with priority runs
/// through. Bodies that do not touch are refused; a join made once sleeps while they are apart.
fn join(ctx: &mut Context<'_>, p: Pair) -> Result<Bonded> {
    let (a, b) = pair_of(ctx, &p)?;
    if !touching(ctx.snapshot(), a, b) {
        return Err(Error::new(codes::BODIES_APART)
            .with_arg("name", bodies::name_of(ctx.snapshot(), a))
            .with_arg("other", bodies::name_of(ctx.snapshot(), b)));
    }
    set_state(ctx, a, b, State::Joined)?;
    Ok(bonded(ctx.snapshot(), a, b))
}

/// Separates two bodies. The pair is remembered as left apart, so its overlap is not asked about
/// again; `join` joins it again.
fn separate(ctx: &mut Context<'_>, p: Pair) -> Result<Bonded> {
    let (a, b) = pair_of(ctx, &p)?;
    set_state(ctx, a, b, State::Leave)?;
    Ok(bonded(ctx.snapshot(), a, b))
}

/// Swaps which body of a join runs through.
fn swap_priority(ctx: &mut Context<'_>, p: Pair) -> Result<Bonded> {
    let (a, b) = pair_of(ctx, &p)?;
    let join = bodies::join_of(ctx.snapshot(), a, b)
        .filter(|j| j.state == State::Joined)
        .ok_or_else(|| Error::new(codes::NOT_JOINED))?;
    let through = if bodies::first_runs_through(ctx.snapshot(), &join) {
        Through::Second
    } else {
        Through::First
    };
    ctx.txn()?.modify(
        join.id,
        FieldPath::new("through"),
        Some(Value::Enum(through.code())),
    )?;
    ensure_valid(ctx)?;
    Ok(bonded(ctx.snapshot(), a, b))
}

fn cut_of(snapshot: &Snapshot, target: ObjectId, cutter: ObjectId) -> Option<Cut> {
    bodies::cuts(snapshot)
        .into_iter()
        .find(|c| c.target == target && c.cutter == cutter)
}

/// Cuts the first body with the second: the space of the second is removed from the first in
/// every view, in the quantities and in exchange files. Without the cutter the body heals.
fn cut(ctx: &mut Context<'_>, p: Pair) -> Result<Bonded> {
    let (target, cutter) = pair_of(ctx, &p)?;
    if cut_of(ctx.snapshot(), target, cutter).is_none() {
        create(ctx, BODY_CUT, None, Cut::values(target, cutter))?;
        ensure_valid(ctx)?;
    }
    Ok(Bonded {
        bodies: [IdParam(target), IdParam(cutter)],
        through: None,
        active: None,
    })
}

/// Removes the cut of the first body by the second.
fn remove_cut(ctx: &mut Context<'_>, p: Pair) -> Result<Bonded> {
    let (target, cutter) = pair_of(ctx, &p)?;
    let cut =
        cut_of(ctx.snapshot(), target, cutter).ok_or_else(|| Error::new(codes::NOT_JOINED))?;
    ctx.txn()?.delete(cut.id)?;
    ensure_valid(ctx)?;
    Ok(Bonded {
        bodies: [IdParam(target), IdParam(cutter)],
        through: None,
        active: None,
    })
}

/// Parameters of `archbuilder.body.list`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {}

/// One join of the list.
#[derive(Debug, Serialize, JsonSchema)]
pub struct JoinRow {
    /// The two bodies.
    pub bodies: [IdParam; 2],
    /// Their names.
    pub names: [String; 2],
    /// `joined`, `inactive` (joined, but the bodies do not touch) or `left` (left apart on
    /// purpose).
    pub state: &'static str,
    /// The body that runs through, for an active join.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through: Option<IdParam>,
}

/// One cut or overlap of the list.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PairRow {
    /// The two bodies: for a cut, the body that loses space and its cutter.
    pub bodies: [IdParam; 2],
    /// Their names.
    pub names: [String; 2],
    /// For an overlap: the volume the two share, in cubic meters, counted in both.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
}

/// What `archbuilder.body.list` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Listed {
    /// The joins, the inactive and the left ones included.
    pub joins: Vec<JoinRow>,
    /// The cuts.
    pub cuts: Vec<PairRow>,
    /// The overlaps: bodies that share space and have no record for the pair.
    pub overlaps: Vec<PairRow>,
}

fn list(snapshot: &Snapshot) -> Listed {
    let names = |a, b| [bodies::name_of(snapshot, a), bodies::name_of(snapshot, b)];
    Listed {
        joins: bodies::joins(snapshot)
            .iter()
            .map(|j| {
                let active = bodies::is_active(snapshot, j);
                JoinRow {
                    bodies: [IdParam(j.first), IdParam(j.second)],
                    names: names(j.first, j.second),
                    state: match (j.state, active) {
                        (State::Leave, _) => "left",
                        (State::Joined, true) => "joined",
                        (State::Joined, false) => "inactive",
                    },
                    through: active.then(|| IdParam(bodies::runs_through(snapshot, j))),
                }
            })
            .collect(),
        cuts: bodies::cuts(snapshot)
            .iter()
            .map(|c| PairRow {
                bodies: [IdParam(c.target), IdParam(c.cutter)],
                names: names(c.target, c.cutter),
                volume: None,
            })
            .collect(),
        overlaps: bodies::overlaps(snapshot)
            .iter()
            .map(|o| PairRow {
                bodies: [IdParam(o.first), IdParam(o.second)],
                names: names(o.first, o.second),
                volume: Some(o.volume),
            })
            .collect(),
    }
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
    type Run = fn(&mut Context<'_>, Pair) -> Result<Bonded>;
    let commands: [(&str, Msg, Msg, Run); 6] = [
        (
            BODY_JOIN_COMMAND,
            Msg {
                message_id: "ab-cmd-body-join-label",
            },
            Msg {
                message_id: "ab-cmd-body-join-description",
            },
            join,
        ),
        (
            BODY_SEPARATE,
            Msg {
                message_id: "ab-cmd-body-separate-label",
            },
            Msg {
                message_id: "ab-cmd-body-separate-description",
            },
            separate,
        ),
        (
            BODY_LEAVE,
            Msg {
                message_id: "ab-cmd-body-leave-label",
            },
            Msg {
                message_id: "ab-cmd-body-leave-description",
            },
            separate,
        ),
        (
            BODY_SWAP_PRIORITY,
            Msg {
                message_id: "ab-cmd-body-swap-priority-label",
            },
            Msg {
                message_id: "ab-cmd-body-swap-priority-description",
            },
            swap_priority,
        ),
        (
            BODY_CUT_COMMAND,
            Msg {
                message_id: "ab-cmd-body-cut-label",
            },
            Msg {
                message_id: "ab-cmd-body-cut-description",
            },
            cut,
        ),
        (
            BODY_REMOVE_CUT,
            Msg {
                message_id: "ab-cmd-body-remove-cut-label",
            },
            Msg {
                message_id: "ab-cmd-body-remove-cut-description",
            },
            remove_cut,
        ),
    ];
    for (name, label, description, run) in commands {
        registry.register(CommandSpec::new(
            name,
            label.message_id,
            description.message_id,
            run,
        ))?;
    }
    let (label, description) = (
        Msg {
            message_id: "ab-cmd-body-list-label",
        },
        Msg {
            message_id: "ab-cmd-body-list-description",
        },
    );
    registry.register(
        CommandSpec::new(
            BODY_LIST,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: List| Ok(list(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
