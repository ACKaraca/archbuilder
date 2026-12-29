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
pub(crate) fn set_state(
    ctx: &mut Context<'_>,
    a: ObjectId,
    b: ObjectId,
    state: State,
) -> Result<()> {
    write_state(ctx, a, b, state)?;
    ensure_valid(ctx)
}

fn write_state(ctx: &mut Context<'_>, a: ObjectId, b: ObjectId, state: State) -> Result<()> {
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
    Ok(())
}

/// Refuses what the records of the pair would do without an effect or with a wrong one, on the
/// records as the command has written them: the body that loses space must be able to give it
/// (`winner` takes from `loser`), and no ring of bodies that take from each other may close.
fn settle(ctx: &mut Context<'_>, winner: ObjectId, loser: ObjectId) -> Result<()> {
    // The members that could not be taken out of the floor before this command.
    let left_out = |snapshot: &Snapshot| {
        spatial::get(snapshot, loser)
            .filter(|o| {
                spatial::type_of(snapshot, o.id).as_deref() == Some(archbuilder_model::types::FLOOR)
            })
            .and_then(|floor| archbuilder_model::floor::Derived::of(snapshot, &floor))
            .map_or_else(Vec::new, |d| d.unpassed)
    };
    let before = left_out(ctx.txn()?.base());
    let snapshot = ctx.snapshot();
    let named = |code| {
        Error::new(code)
            .with_arg("name", bodies::name_of(snapshot, loser))
            .with_arg("other", bodies::name_of(snapshot, winner))
    };
    let able = spatial::get(snapshot, loser)
        .zip(spatial::get(snapshot, winner))
        .is_some_and(|(l, w)| {
            bodies::gives_way_to(snapshot, &l, &w) && bodies::takes_space_from(snapshot, &w, &l)
        });
    if !able {
        return Err(named(codes::BODY_FIXED));
    }
    if bodies::closes_ring(snapshot, winner, loser) {
        return Err(named(codes::BODY_RING));
    }
    // A floor stays one piece: a command that would close a ring of members through it, and
    // so divide it, is refused (one member alone is refused before anything is written). The
    // members are taken out in the order of their records, so the one that cannot be taken
    // out may be another than the member of this command: the command is refused when any
    // member is left out that was not before. One that came to divide the floor by a later
    // change was left out before, has no effect and stands in the way of no other.
    if let Some(new) = left_out(snapshot)
        .into_iter()
        .find(|id| !before.contains(id))
    {
        return Err(Error::new(codes::BODY_DIVIDES)
            .with_arg("name", bodies::name_of(snapshot, loser))
            .with_arg("other", bodies::name_of(snapshot, new)));
    }
    ensure_valid(ctx)
}

/// The records of the pair, every one a file may hold: joins, then cuts.
fn records(snapshot: &Snapshot, a: ObjectId, b: ObjectId) -> (Vec<ObjectId>, Vec<ObjectId>) {
    (
        spatial::objects(snapshot, BODY_JOIN)
            .iter()
            .filter(|o| Join::of(o).is_some_and(|j| j.is_of(a, b)))
            .map(|o| o.id)
            .collect(),
        spatial::objects(snapshot, BODY_CUT)
            .iter()
            .filter(|o| Cut::of(o).is_some_and(|c| c.is_of(a, b)))
            .map(|o| o.id)
            .collect(),
    )
}

/// Gives `piece` the joins and cuts of `of`, as `snapshot` has them: a piece split off a wall
/// keeps what the wall had. A join of the piece with a body it does not touch sleeps.
pub(crate) fn copy_records(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    of: ObjectId,
    piece: ObjectId,
) -> Result<()> {
    let swap = |id: ObjectId| if id == of { piece } else { id };
    for join in bodies::joins(snapshot) {
        if join.partner(of).is_some() {
            let values = Join::values(
                swap(join.first),
                swap(join.second),
                join.state,
                join.through,
            );
            create(ctx, BODY_JOIN, None, values)?;
        }
    }
    for cut in bodies::cuts(snapshot) {
        if cut.target == of || cut.cutter == of {
            create(
                ctx,
                BODY_CUT,
                None,
                Cut::values(swap(cut.target), swap(cut.cutter)),
            )?;
        }
    }
    Ok(())
}

/// Points the joins and cuts of `from` at `to`, before `from` is deleted: the wall two walls
/// are merged into keeps what both had. A record `to` already has for the same partner, and one
/// between the two, goes with `from`.
pub(crate) fn repoint_records(
    ctx: &mut Context<'_>,
    snapshot: &Snapshot,
    from: ObjectId,
    to: ObjectId,
) -> Result<()> {
    let (joins, cuts) = (bodies::joins(snapshot), bodies::cuts(snapshot));
    let known = |partner: ObjectId| {
        partner == to
            || joins.iter().any(|j| j.is_of(to, partner))
            || cuts.iter().any(|c| c.is_of(to, partner))
    };
    let point = |ctx: &mut Context<'_>, record: ObjectId, field: &str| {
        ctx.txn()?
            .modify(record, FieldPath::new(field), Some(Value::Reference(to)))
    };
    for join in &joins {
        if join.partner(from).is_some_and(|p| !known(p)) {
            let field = if join.first == from {
                "first"
            } else {
                "second"
            };
            point(ctx, join.id, field)?;
        }
    }
    for cut in &cuts {
        let partner = if cut.target == from {
            cut.cutter
        } else if cut.cutter == from {
            cut.target
        } else {
            continue;
        };
        if !known(partner) {
            point(
                ctx,
                cut.id,
                if cut.target == from {
                    "target"
                } else {
                    "cutter"
                },
            )?;
        }
    }
    Ok(())
}

fn touching(snapshot: &Snapshot, a: ObjectId, b: ObjectId) -> bool {
    let parts = |id| spatial::get(snapshot, id).and_then(|o| bodies::around(snapshot, &o));
    parts(a)
        .zip(parts(b))
        .is_some_and(|(x, y)| bodies::touch(&x, &y))
}

/// The body of the pair that gives way when `first` and `second` are joined now: the one the
/// join of the pair names, else the one the table names; the second where neither decides.
#[must_use]
pub fn gives_way_in_join(snapshot: &Snapshot, first: ObjectId, second: ObjectId) -> ObjectId {
    let join = bodies::join_of(snapshot, first, second).unwrap_or(Join {
        id: first,
        first,
        second,
        state: State::Joined,
        through: Through::Auto,
    });
    let through = bodies::runs_through(snapshot, &join);
    join.partner(through).unwrap_or(second)
}

/// What `command` (one of join, swap priority, cut and remove cut) would refuse for the pair,
/// as far as the document says it before anything is written: the commands ask this first, and
/// a tool asks it for its preview, so a pair that is shown as possible is not refused for one of
/// these reasons. A ring of bodies that take from each other is found by the command alone.
#[must_use]
pub fn refusal(
    snapshot: &Snapshot,
    command: &str,
    first: ObjectId,
    second: ObjectId,
) -> Option<Error> {
    if first == second || !bodies::is_body(snapshot, first) || !bodies::is_body(snapshot, second) {
        return Some(Error::new(codes::BODY_PAIR));
    }
    let named = |code, loser: ObjectId, winner: ObjectId| {
        Error::new(code)
            .with_arg("name", bodies::name_of(snapshot, loser))
            .with_arg("other", bodies::name_of(snapshot, winner))
    };
    // The body that loses space must be able to give it, and the other must have a body to take
    // it with.
    let fixed = |loser: ObjectId, winner: ObjectId| {
        let able = spatial::get(snapshot, loser)
            .zip(spatial::get(snapshot, winner))
            .is_some_and(|(l, w)| {
                bodies::gives_way_to(snapshot, &l, &w) && bodies::takes_space_from(snapshot, &w, &l)
            });
        (!able).then(|| named(codes::BODY_FIXED, loser, winner))
    };
    let apart =
        || (!touching(snapshot, first, second)).then(|| named(codes::BODIES_APART, first, second));
    let other = |id: ObjectId| if id == first { second } else { first };
    match command {
        BODY_JOIN_COMMAND => apart().or_else(|| {
            let loser = gives_way_in_join(snapshot, first, second);
            fixed(loser, other(loser))
        }),
        BODY_SWAP_PRIORITY => {
            let Some(joined) =
                bodies::join_of(snapshot, first, second).filter(|j| j.state == State::Joined)
            else {
                return Some(Error::new(codes::NOT_JOINED));
            };
            // After the swap the body that runs through now gives way.
            let loser = bodies::runs_through(snapshot, &joined);
            fixed(loser, other(loser))
        }
        BODY_CUT_COMMAND => apart().or_else(|| fixed(first, second)),
        BODY_REMOVE_CUT => cut_of(snapshot, first, second)
            .is_none()
            .then(|| Error::new(codes::NOT_JOINED)),
        _ => None,
    }
}

/// Joins two bodies that touch: they read and count as one, and the one with priority runs
/// through. Bodies that do not touch are refused; a join made once sleeps while they are apart.
fn join(ctx: &mut Context<'_>, p: Pair) -> Result<Bonded> {
    let (a, b) = pair_of(ctx, &p)?;
    if let Some(refused) = refusal(ctx.snapshot(), BODY_JOIN_COMMAND, a, b) {
        return Err(refused);
    }
    // One relation for a pair: a join replaces its cuts.
    for cut in records(ctx.snapshot(), a, b).1 {
        ctx.txn()?.delete(cut)?;
    }
    write_state(ctx, a, b, State::Joined)?;
    let winner = bodies::join_of(ctx.snapshot(), a, b)
        .map_or(a, |j| bodies::runs_through(ctx.snapshot(), &j));
    settle(ctx, winner, if winner == a { b } else { a })?;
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
    if let Some(refused) = refusal(ctx.snapshot(), BODY_SWAP_PRIORITY, a, b) {
        return Err(refused);
    }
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
    let winner = if through == Through::First {
        join.first
    } else {
        join.second
    };
    settle(ctx, winner, join.partner(winner).unwrap_or(winner))?;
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
        // A cut of bodies that do not touch would be stored and do nothing.
        if let Some(refused) = refusal(ctx.snapshot(), BODY_CUT_COMMAND, target, cutter) {
            return Err(refused);
        }
        // One relation for a pair: a cut replaces its join and the cut the other way.
        let (joins, cuts) = records(ctx.snapshot(), target, cutter);
        for record in joins.into_iter().chain(cuts) {
            ctx.txn()?.delete(record)?;
        }
        create(ctx, BODY_CUT, None, Cut::values(target, cutter))?;
        settle(ctx, cutter, target)?;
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
pub struct List {
    /// Only the overlaps of these elements: what an element that was just placed or dropped
    /// into another body shares, for the offer to join or leave at the spot. Joins and cuts are
    /// listed as ever.
    #[serde(default)]
    pub of: Option<Vec<IdParam>>,
}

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
    /// For an overlap: a point `[x, y]` of the shared space in plan, where it is shown and
    /// where an offer to join or leave stands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
    /// For a cut: whether it has its effect now. A cut whose cutter no longer reaches, or that
    /// would leave a floor in two pieces, has none; it is kept and works again when it can.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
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

fn list(snapshot: &Snapshot, p: &List) -> Listed {
    let wanted = |o: &bodies::Overlap| {
        p.of.as_ref()
            .is_none_or(|ids| ids.iter().any(|IdParam(id)| o.partner(*id).is_some()))
    };
    let names = |a, b| [bodies::name_of(snapshot, a), bodies::name_of(snapshot, b)];
    Listed {
        joins: bodies::joins(snapshot)
            .iter()
            .map(|j| {
                // A join whose member could not be taken out of its floor has no effect.
                let active = bodies::is_active(snapshot, j)
                    && bodies::taken_out(snapshot, j.first, j.second)
                    && bodies::taken_out(snapshot, j.second, j.first);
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
                at: None,
                active: Some(
                    bodies::cut_applies(snapshot, c)
                        && bodies::taken_out(snapshot, c.target, c.cutter),
                ),
            })
            .collect(),
        overlaps: bodies::overlaps(snapshot)
            .iter()
            .filter(|o| wanted(o))
            .map(|o| PairRow {
                bodies: [IdParam(o.first), IdParam(o.second)],
                names: names(o.first, o.second),
                volume: Some(o.volume),
                at: o.at(),
                active: None,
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
            |ctx: &mut Context<'_>, p: List| Ok(list(ctx.snapshot(), &p)),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
