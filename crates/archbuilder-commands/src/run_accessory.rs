//! Valves, dampers and other accessories that stand in a run. `archbuilder.component.place` with
//! such a family on a pipe, duct or conduit cuts the run there, turns the accessory along it and
//! gives it the size of the run; deleting the accessory makes the run whole again.

use std::collections::BTreeSet;

use arc_base::{Error, ObjectId, Result};
use arc_command::Context;
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::expr::{Evaluated, Stored};
use archbuilder_model::family::def::{Definition, Scope};
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::network::{self, Network};
use archbuilder_model::run::{self, Derived, Run};
use archbuilder_model::types::{self, COMPONENT, RUN};
use archbuilder_model::{defaults, spatial};

use crate::error::codes;
use crate::structure::{create, language};

/// How far beside a run a point still means the run, in meters.
const REACH: f64 = 0.15;
/// What stays of the run on both sides of an accessory, in meters.
const LEFT_OVER: f64 = 0.02;
/// The steepest run an accessory stands in: components only turn about the vertical axis.
const LEVEL: f64 = 0.1;

/// The connector domain of a family that stands in a run: two connectors of one domain and no
/// system of their own that look away from each other.
fn domain_of(def: &Definition) -> Option<&str> {
    let [a, b] = &def.connectors[..] else {
        return None;
    };
    let opposite = matches!(
        (a.direction.as_str(), b.direction.as_str()),
        ("x-", "x+") | ("x+", "x-")
    );
    (opposite && a.domain == b.domain && a.class.is_empty() && b.class.is_empty())
        .then_some(a.domain.as_str())
}

/// A place in a run: the run, the segment and the distance from the start of the segment.
struct Hit {
    run: Derived,
    segment: usize,
    along: f64,
}

/// The run of `domain` on `storey` that passes `point` in plan; the nearest one, and of runs
/// over each other the highest.
fn hit(snapshot: &Snapshot, storey: ObjectId, domain: &str, point: [f64; 2]) -> Option<Hit> {
    let mut best: Option<(f64, f64, Hit)> = None;
    for run in run::all(snapshot) {
        if run.storey != Some(storey) || network::connector_domain(run.run.domain) != domain {
            continue;
        }
        let half = run.run.outer().0 / 2.0;
        for (segment, w) in run.run.path.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let flat = d[0].hypot(d[1]);
            if flat < run::MIN_SEGMENT || (b[2] - a[2]).abs() > LEVEL * flat {
                continue;
            }
            let t = ((point[0] - a[0]) * d[0] + (point[1] - a[1]) * d[1]) / (flat * flat);
            let t = t.clamp(0.0, 1.0);
            let gap = (point[0] - a[0] - t * d[0]).hypot(point[1] - a[1] - t * d[1]);
            // Inside the body every run is equally near.
            let gap = (gap - half).max(0.0);
            let z = a[2] + t * (b[2] - a[2]);
            let nearer = best
                .as_ref()
                .is_none_or(|(g, h, _)| gap < g - 1.0e-6 || (gap <= g + 1.0e-6 && z > *h));
            if gap <= REACH && nearer {
                let along = t * run::distance(a, b);
                let run = run.clone();
                best = Some((
                    gap,
                    z,
                    Hit {
                        run,
                        segment,
                        along,
                    },
                ));
            }
        }
    }
    best.map(|(.., hit)| hit)
}

/// The point `along` meters from `a` toward `b`.
fn toward(a: [f64; 3], b: [f64; 3], along: f64) -> [f64; 3] {
    let t = along / run::distance(a, b).max(1.0e-9);
    std::array::from_fn(|i| a[i] + t * (b[i] - a[i]))
}

/// Puts `component`, whose family is `def`, into the run it was placed on; `None` when the
/// family does not stand in runs or no run passes there. Sizes in `component.values` are kept.
pub(crate) fn place(
    ctx: &mut Context<'_>,
    def: &Definition,
    component: Component,
) -> Result<Option<ObjectId>> {
    let (Some(domain), Some(storey)) = (domain_of(def), component.storey) else {
        return Ok(None);
    };
    let Some(hit) = hit(ctx.snapshot(), storey, domain, component.origin) else {
        return Ok(None);
    };
    into(ctx, def, component, &hit)
}

/// Puts `component`, whose family is `def`, into the segment `segment` of `run`, its middle
/// `along` meters from the start of the segment. The run keeps the part before it.
pub(crate) fn place_at(
    ctx: &mut Context<'_>,
    def: &Definition,
    component: Component,
    (run, segment, along): (Derived, usize, f64),
) -> Result<Option<ObjectId>> {
    let hit = Hit {
        run,
        segment,
        along,
    };
    into(ctx, def, component, &hit)
}

fn into(
    ctx: &mut Context<'_>,
    def: &Definition,
    mut component: Component,
    hit: &Hit,
) -> Result<Option<ObjectId>> {
    let Some(storey) = component.storey else {
        return Ok(None);
    };
    let (across, up) = hit.run.run.outer();
    for (key, size) in [("Depth", across), ("Height", up)] {
        let own = def
            .parameter(key)
            .is_some_and(|p| p.scope == Scope::Instance);
        if own && !component.values.contains_key(key) {
            let value = Stored::Literal(Evaluated::Number(size));
            component.values.insert(key.to_owned(), value);
        }
    }
    let Some([a, b]) = hit.run.run.path.get(hit.segment..hit.segment + 2) else {
        return Ok(None);
    };
    let (a, b) = (*a, *b);
    // Against the run when mirrored: a check valve then opens the other way.
    let turned = if component.mirror {
        std::f64::consts::PI
    } else {
        0.0
    };
    component.mirror = false;
    // The run gives the height, above the storey.
    component.work_plane = None;
    component.rotation = (b[1] - a[1]).atan2(b[0] - a[0]) + turned;
    // The connectors of a trial at the origin say where the family lies about its own origin.
    (component.origin, component.offset) = ([0.0; 2], 0.0);
    let (trial, _) = loaded::connectors(ctx.snapshot(), &component);
    let [first, second] = &trial[..] else {
        return Ok(None);
    };
    let length = run::distance(first.point, second.point);
    let whole = run::distance(a, b);
    let room = length / 2.0 + LEFT_OVER;
    if whole < 2.0 * room {
        return Err(Error::new(codes::ACCESSORY_NO_ROOM).with_arg("run", hit.run.name.clone()));
    }
    let at = hit.along.clamp(room, whole - room);
    let center = toward(a, b, at);
    let middle: [f64; 3] = std::array::from_fn(|i| f64::midpoint(first.point[i], second.point[i]));
    component.origin = [center[0] - middle[0], center[1] - middle[1]];
    component.offset = center[2] + hit.run.base - middle[2];
    let ends = [
        toward(a, b, at - length / 2.0),
        toward(a, b, at + length / 2.0),
    ];
    split(ctx, hit, ends)?;
    create(ctx, COMPONENT, Some(storey), component.record()).map(Some)
}

/// Cuts the run of `hit` between `ends`: the run keeps the part before, a new one takes the rest.
fn split(ctx: &mut Context<'_>, hit: &Hit, [before, after]: [[f64; 3]; 2]) -> Result<()> {
    let mut head = hit.run.run.path.clone();
    let mut tail = head.split_off(hit.segment + 1);
    head.push(before);
    tail.insert(0, after);
    let Some(object) = spatial::get(ctx.snapshot(), hit.run.id) else {
        return Ok(());
    };
    let tongue = language(ctx);
    let name = crate::run::free_name(ctx.snapshot(), RUN, hit.run.storey, |n| {
        defaults::run(&tongue, hit.run.run.domain, n)
    });
    // The rest is the same run in every other field.
    let mut values = object.values.to_vec();
    for (at, value) in [
        (types::run::NAME, Value::String(name)),
        (types::run::PATH, Run::path_value(&tail)),
    ] {
        if let Some(slot) = values.get_mut(at) {
            *slot = Some(value);
        }
    }
    ctx.txn()?.modify(
        hit.run.id,
        FieldPath::new("path"),
        Some(Run::path_value(&head)),
    )?;
    create(ctx, RUN, hit.run.storey, values)?;
    Ok(())
}

/// Makes the runs whole that the accessories among `deleted` stood in. Runs that are `deleted`
/// too, or that became different on the two sides, stay as they are.
pub(crate) fn heal(ctx: &mut Context<'_>, deleted: &BTreeSet<ObjectId>) -> Result<()> {
    let accessories: Vec<ObjectId> = deleted
        .iter()
        .copied()
        .filter(|id| {
            spatial::get(ctx.snapshot(), *id)
                .filter(|o| spatial::type_of(ctx.snapshot(), o.id).as_deref() == Some(COMPONENT))
                .and_then(|o| Component::of(&o))
                .and_then(|c| loaded::resolve(ctx.snapshot(), &c).ok())
                .is_some_and(|r| domain_of(&r.definition).is_some())
        })
        .collect();
    for id in accessories {
        let Some((first, path, second)) = whole(ctx.txn()?.snapshot(), id, deleted) else {
            continue;
        };
        let txn = ctx.txn()?;
        txn.modify(first, FieldPath::new("path"), Some(Run::path_value(&path)))?;
        txn.delete(second)?;
    }
    Ok(())
}

/// The run that keeps its record, the joined path and the run that goes when the accessory `id`
/// is taken out.
fn whole(
    snapshot: &Snapshot,
    id: ObjectId,
    deleted: &BTreeSet<ObjectId>,
) -> Option<(ObjectId, Vec<[f64; 3]>, ObjectId)> {
    let net = Network::of(snapshot);
    // The run ends at the two connectors.
    let mut ends = net.links.iter().filter_map(|(i, j)| {
        let (a, b) = (net.ports.get(*i)?, net.ports.get(*j)?);
        match (a.element == id, b.element == id) {
            (true, false) if !b.connector => Some((b.element, b.index)),
            (false, true) if !a.connector => Some((a.element, a.index)),
            _ => None,
        }
    });
    let (first, second) = (ends.next()?, ends.next()?);
    // The part the accessory was placed after comes first, so the run keeps its direction.
    let (first, second) = if first.1 == 1 {
        (first, second)
    } else {
        (second, first)
    };
    if first.0 == second.0 || deleted.contains(&first.0) || deleted.contains(&second.0) {
        return None;
    }
    let of = |id: ObjectId| net.runs.iter().find(|d| d.id == id);
    let (a, b) = (of(first.0)?, of(second.0)?);
    let path = |from: &Derived| Run {
        path: Vec::new(),
        ..from.run.clone()
    };
    if path(a) != path(b) || a.storey != b.storey {
        return None;
    }
    let mut joined = a.run.path.clone();
    if first.1 == 0 {
        joined.reverse();
    }
    let mut rest = b.run.path.clone();
    if second.1 == 1 {
        rest.reverse();
    }
    // The two cut ends lie on the line between their neighbors.
    joined.pop();
    joined.extend(rest.into_iter().skip(1));
    (joined.len() >= 2 && joined.len() <= run::MAX_POINTS)
        .then(|| (first.0, run::simplified(&joined), second.0))
}
