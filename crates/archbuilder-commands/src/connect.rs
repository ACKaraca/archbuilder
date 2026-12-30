//! Joining devices to the runs that serve them ([`archbuilder_model::connect`]):
//! `archbuilder.run.connect` lays a pipe or duct from each free connector of the devices to the
//! nearest run of its class, or to a device such as a boiler where there is no run yet.

use std::collections::VecDeque;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::Snapshot;
use archbuilder_model::connect::{self, Goal, Lead, Router};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::network::Network;
use archbuilder_model::run::{self, Class, System};
use archbuilder_model::spatial;
use archbuilder_model::types::{COMPONENT, SYSTEM};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::run::{CreateRun, CreateSystem, create_run, create_system};
use crate::structure::ensure_valid;

/// The identifier of the command.
pub const RUN_CONNECT: &str = "archbuilder.run.connect";

/// Parameters of `archbuilder.run.connect`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Connect {
    /// The devices; else those of the selection.
    pub objects: Option<Vec<IdParam>>,
    /// The run or the device they are joined to; else the nearest run of the class of each
    /// connector, else the nearest device with a free connector of it.
    pub to: Option<IdParam>,
}

/// A connector that was not joined.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct LeftOpen {
    /// The device.
    pub device: IdParam,
    /// The class of the system the connector wants.
    pub class: &'static str,
}

/// What `archbuilder.run.connect` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct Connected {
    /// The new runs.
    pub runs: Vec<IdParam>,
    /// The new runs that go through a column or another run.
    pub crossing: Vec<IdParam>,
    /// The connectors with no run or device of their class near.
    pub left: Vec<LeftOpen>,
}

/// The system of `class`: that of the run or the first there is, else a new one.
pub(crate) fn system_of(ctx: &mut Context<'_>, class: Class) -> Result<ObjectId> {
    let there = spatial::objects(ctx.snapshot(), SYSTEM)
        .iter()
        .filter_map(|o| System::of(o))
        .find(|s| s.class == class);
    if let Some(system) = there {
        return Ok(system.id);
    }
    let made = create_system(
        ctx,
        CreateSystem {
            class: Some(class.name().to_owned()),
            name: None,
            objects: Some(Vec::new()),
        },
    )?;
    made.system
        .map(|id| id.0)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))
}

fn system_at(snapshot: &Snapshot, goal: Goal) -> Option<ObjectId> {
    match goal {
        Goal::Run(id) => {
            run::derived(snapshot, &*spatial::get(snapshot, id)?)?
                .run
                .system
        }
        Goal::Device(..) => None,
    }
}

/// Joins the free connectors of `devices`, the nearest to `from` first. `to` limits what they are
/// joined to.
pub(crate) fn join(
    ctx: &mut Context<'_>,
    devices: &[ObjectId],
    to: Option<ObjectId>,
    from: Option<[f64; 2]>,
) -> Result<Connected> {
    let net = Network::of(ctx.snapshot());
    let mut router = Router::new(ctx.snapshot(), &net);
    // The free connectors of all devices: what is joined to, and what is kept clear.
    let mut open = connect::free(ctx.snapshot(), &net, &[]);
    let mut todo: Vec<Lead> = open
        .iter()
        .filter(|l| devices.contains(&l.device) && Some(l.device) != to)
        .cloned()
        .collect();
    // From the source outwards, so that later ones end on the pipes of the nearer ones.
    if let Some(at) = from {
        let far = |l: &Lead| (l.point[0] - at[0]).hypot(l.point[1] - at[1]);
        todo.sort_by(|a, b| far(a).total_cmp(&far(b)));
    }
    let mut out = Connected::default();
    // A device that was asked for by name is reached over the runs that hang on it.
    let mut laid: Vec<(Class, ObjectId)> = Vec::new();
    for lead in todo {
        let targets: Vec<Option<ObjectId>> = match to {
            None => vec![None],
            Some(id) => laid
                .iter()
                .filter(|(class, _)| *class == lead.class)
                .map(|(_, run)| Some(*run))
                .chain([Some(id)])
                .collect(),
        };
        let long = |w: &connect::Way| -> f64 {
            w.path
                .windows(2)
                .map(|p| run::distance(p[0], p[1]))
                .sum::<f64>()
        };
        let way = targets
            .into_iter()
            .filter_map(|only| router.way(&lead, &open, only))
            .min_by(|a, b| {
                (a.clashes, long(a))
                    .partial_cmp(&(b.clashes, long(b)))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        let Some(way) = way else {
            out.left.push(LeftOpen {
                device: IdParam(lead.device),
                class: lead.class.name(),
            });
            continue;
        };
        let system = match system_at(ctx.snapshot(), way.goal) {
            Some(system) => system,
            None => system_of(ctx, lead.class)?,
        };
        let id = lay(ctx, &lead, &way.path, system)?;
        if way.clashes > 0 {
            out.crossing.push(IdParam(id));
        }
        out.runs.push(IdParam(id));
        laid.push((lead.class, id));
        open.retain(|l| {
            (l.device, l.index) != (lead.device, lead.index)
                && way.goal != Goal::Device(l.device, l.index)
        });
        if let Some(made) =
            spatial::get(ctx.snapshot(), id).and_then(|o| run::derived(ctx.snapshot(), &o))
        {
            router.add(&made);
        }
    }
    Ok(out)
}

/// The run along `path` from `lead`.
fn lay(
    ctx: &mut Context<'_>,
    lead: &Lead,
    path: &[[f64; 3]],
    system: ObjectId,
) -> Result<ObjectId> {
    let storey = spatial::get(ctx.snapshot(), lead.device).and_then(|o| o.header.owner);
    let base = storey
        .and_then(|s| spatial::get(ctx.snapshot(), s))
        .map_or(0.0, |s| spatial::storey_elevation(ctx.snapshot(), &s));
    let made = create_run(
        ctx,
        CreateRun {
            storey: storey.map(IdParam),
            points: path.iter().map(|p| vec![p[0], p[1], p[2] - base]).collect(),
            shape: Some("round".to_owned()),
            diameter: Some(QuantityParam::Si(lead.size)),
            system: Some(system.to_string()),
            ..CreateRun::default()
        },
        lead.domain,
    )?;
    Ok(made.run.0)
}

/// A connector of a device, by its place in the family.
pub(crate) type Joint = (ObjectId, usize);

/// Joins the connectors of each group to the goal of the group, over the runs laid for it, with a
/// router that knows what to keep clear of.
pub(crate) fn gather(
    ctx: &mut Context<'_>,
    mut router: Router,
    groups: &[(Vec<Joint>, Joint)],
) -> Result<Connected> {
    let net = Network::of(ctx.snapshot());
    let mut open = connect::free(ctx.snapshot(), &net, &[]);
    let mut out = Connected::default();
    for (leads, goal) in groups {
        let is = |l: &Lead, j: &Joint| (l.device, l.index) == *j;
        let Some(end) = open.iter().find(|l| is(l, goal)).cloned() else {
            continue;
        };
        let mut todo: Vec<Lead> = open
            .iter()
            .filter(|l| leads.iter().any(|j| is(l, j)))
            .cloned()
            .collect();
        let far = |l: &Lead| run::distance(l.point, end.point);
        // The thick pipes first: the thin ones join them.
        todo.sort_by(|a, b| {
            let thick = b.size.total_cmp(&a.size);
            thick.then(far(a).total_cmp(&far(b)))
        });
        let mut laid: Vec<ObjectId> = Vec::new();
        // One without a way gets a second try, when the others are there to join.
        let mut todo: VecDeque<(Lead, bool)> = todo.into_iter().map(|l| (l, false)).collect();
        while let Some((lead, again)) = todo.pop_front() {
            // Only the connector asked for: a pump has two of one class.
            let others: Vec<Lead> = open
                .iter()
                .filter(|l| l.device != goal.0 || l.index == goal.1)
                .cloned()
                .collect();
            let targets = laid.iter().copied().chain([goal.0]);
            let cost = |w: &connect::Way| {
                let long = w.path.windows(2).map(|p| run::distance(p[0], p[1]));
                (w.clashes, long.sum::<f64>())
            };
            let way = targets
                .filter_map(|only| router.way(&lead, &others, Some(only)))
                .min_by(|a, b| {
                    let (a, b) = (cost(a), cost(b));
                    a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
                });
            let Some(way) = way else {
                if !again && !todo.is_empty() {
                    todo.push_back((lead, true));
                    continue;
                }
                out.left.push(LeftOpen {
                    device: IdParam(lead.device),
                    class: lead.class.name(),
                });
                continue;
            };
            let system = system_of(ctx, lead.class)?;
            let id = lay(ctx, &lead, &way.path, system)?;
            if way.clashes > 0 {
                out.crossing.push(IdParam(id));
            }
            out.runs.push(IdParam(id));
            laid.push(id);
            open.retain(|l| {
                (l.device, l.index) != (lead.device, lead.index)
                    && way.goal != Goal::Device(l.device, l.index)
            });
            let made = spatial::get(ctx.snapshot(), id);
            if let Some(made) = made.and_then(|o| run::derived(ctx.snapshot(), &o)) {
                router.add(&made);
            }
        }
    }
    Ok(out)
}

fn connect(ctx: &mut Context<'_>, p: Connect) -> Result<Connected> {
    let given: Vec<ObjectId> = match p.objects {
        Some(list) => list.into_iter().map(|i| i.0).collect(),
        None => ctx.selection().to_vec(),
    };
    let devices: Vec<ObjectId> = given
        .into_iter()
        .filter(|id| spatial::type_of(ctx.snapshot(), *id).as_deref() == Some(COMPONENT))
        .take(crate::modify::MAX_OBJECTS)
        .collect();
    if devices.is_empty() {
        return Err(Error::new(codes::CONNECT_NO_DEVICE));
    }
    let to = p.to.map(|i| i.0);
    let from = to
        .and_then(|id| spatial::get(ctx.snapshot(), id))
        .and_then(|o| Component::of(&o))
        .map(|c| c.origin);
    let out = join(ctx, &devices, to, from)?;
    if out.runs.is_empty() {
        let code = if out.left.is_empty() {
            codes::CONNECT_NOTHING
        } else {
            codes::CONNECT_NO_GOAL
        };
        return Err(Error::new(code));
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(out.runs.iter().map(|i| i.0).collect());
    Ok(out)
}

struct Msg {
    message_id: &'static str,
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-run-connect-label",
    };
    let description = Msg {
        message_id: "ab-cmd-run-connect-description",
    };
    registry.register(CommandSpec::new(
        RUN_CONNECT,
        label.message_id,
        description.message_id,
        connect,
    ))
}
