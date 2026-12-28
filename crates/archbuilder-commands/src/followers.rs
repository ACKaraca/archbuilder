//! What was made to fit something else goes with it: the lintel over an opening, the holes that the
//! layers of a split wall have where a door goes through its core, and the openings around a run.
//!
//! Nothing records these pairs. An element belongs to another one when it fitted it exactly before
//! the command, so one that a person moved apart is left alone from then on.

use std::sync::Arc;

use arc_base::{ObjectId, Result};
use arc_command::Context;
use arc_doc::{FieldPath, Object, Snapshot, Value};
use archbuilder_model::floor::{Floor, VERTICAL_SLOTS, Vertex};
use archbuilder_model::insert::{self, Insert};
use archbuilder_model::penetrations::{self, Penetration};
use archbuilder_model::spatial;
use archbuilder_model::structural::{Beam, BeamUsage};
use archbuilder_model::types::{
    self, BEAM, DOOR, FAMILY_INSERT, RUN, VERTICAL_OPENING, WALL_OPENING, WINDOW,
};
use archbuilder_model::wall::Wall;

/// Two lengths that are one, in meters.
const SAME: f64 = 1.0e-3;
/// The farthest that the axes of a wall and of a layer of it lie apart, in meters.
const LAYERS: f64 = 1.0;
/// The most an opening is wider or higher than the run in it, in meters on each side.
const MOST_CLEARANCE: f64 = 0.5;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < SAME
}

/// An opening of a straight wall where it is in the building.
struct Place {
    host: Arc<Object>,
    /// The middle of the opening on the wall's line, in plan.
    center: [f64; 2],
    /// The direction of the wall.
    along: [f64; 2],
    /// The height of its sill.
    sill: f64,
    item: Insert,
}

fn place(snapshot: &Snapshot, id: ObjectId) -> Option<Place> {
    let object = spatial::get(snapshot, id)?;
    let item = Insert::of(snapshot, &object)?;
    let host = spatial::get(snapshot, object.header.owner?)?;
    let wall = Wall::from_values(&host.values).filter(|w| w.bulge == 0.0)?;
    let storey = spatial::get(snapshot, host.header.owner?)?;
    let level = spatial::storey_elevation(snapshot, &storey);
    let along = direction(&wall)?;
    Some(Place {
        center: [
            wall.start[0] + along[0] * item.distance,
            wall.start[1] + along[1] * item.distance,
        ],
        along,
        sill: level + wall.base_offset + item.sill,
        host,
        item,
    })
}

fn direction(wall: &Wall) -> Option<[f64; 2]> {
    let d = [wall.end[0] - wall.start[0], wall.end[1] - wall.start[1]];
    let length = d[0].hypot(d[1]);
    (length > 0.0).then(|| d.map(|v| v / length))
}

/// `p` from `origin`, along `u` and across it.
fn local(origin: [f64; 2], u: [f64; 2], p: [f64; 2]) -> [f64; 2] {
    let d = [p[0] - origin[0], p[1] - origin[1]];
    [d[0] * u[0] + d[1] * u[1], d[1] * u[0] - d[0] * u[1]]
}

/// The records of the type `key` that this command has left as they were.
fn untouched(base: &Snapshot, now: &Snapshot, key: &str) -> Vec<Arc<Object>> {
    spatial::objects(base, key)
        .into_iter()
        .filter(|o| {
            !types::is_pinned(key, &o.values)
                && spatial::get(now, o.id)
                    .is_some_and(|n| n.values == o.values && n.header.owner == o.header.owner)
        })
        .collect()
}

/// Moves what fitted the openings and runs this command changed.
///
/// # Errors
/// What a refused change of a record gives.
pub(crate) fn follow(ctx: &mut Context<'_>) -> Result<()> {
    let txn = ctx.txn()?;
    let (base, now) = (txn.base().clone(), txn.snapshot().clone());
    let (mut openings, mut runs) = (Vec::new(), Vec::new());
    for id in txn.touched().keys() {
        let Some(old) = spatial::get(&base, *id) else {
            continue;
        };
        let new = spatial::get(&now, *id);
        if new
            .as_ref()
            .is_some_and(|n| n.values == old.values && n.header.owner == old.header.owner)
        {
            continue;
        }
        match spatial::type_of(&base, *id).as_deref() {
            Some(DOOR | WINDOW | WALL_OPENING | FAMILY_INSERT) => openings.push(*id),
            Some(RUN) => runs.push(*id),
            _ => {}
        }
    }
    let moved: Vec<(ObjectId, Place, Option<Place>)> = openings
        .into_iter()
        .filter_map(|id| Some((id, place(&base, id)?, place(&now, id))))
        .filter(|(_, old, new)| {
            new.as_ref().is_none_or(|new| {
                old.center.iter().zip(new.center).any(|(a, b)| !near(*a, b))
                    || !near(old.sill, new.sill)
                    || !near(old.item.width, new.item.width)
                    || !near(old.item.height, new.item.height)
            })
        })
        .collect();
    if !moved.is_empty() {
        lintels(ctx, &base, &now, &moved)?;
        layers(ctx, &base, &now, &moved)?;
    }
    if !runs.is_empty() {
        around_runs(ctx, &base, &now, &runs)?;
    }
    Ok(())
}

/// Writes the lengths `fields` of the record `id`.
fn write(ctx: &mut Context<'_>, id: ObjectId, fields: &[(&str, f64)]) -> Result<()> {
    for (name, value) in fields {
        ctx.txn()?
            .modify(id, FieldPath::new(*name), Some(types::length(*value)))?;
    }
    Ok(())
}

/// Puts the lintels over the openings that moved over them again, as far into the wall as before.
fn lintels(
    ctx: &mut Context<'_>,
    base: &Snapshot,
    now: &Snapshot,
    moved: &[(ObjectId, Place, Option<Place>)],
) -> Result<()> {
    let beams: Vec<(Arc<Object>, Beam)> = untouched(base, now, BEAM)
        .into_iter()
        .filter_map(|o| {
            let beam = Beam::from_values(&o.values)?;
            (beam.usage == BeamUsage::Lintel).then_some((o, beam))
        })
        .collect();
    for (id, old, _) in moved {
        let Some((_, storey, over)) = crate::concrete::over(base, *id, 0.0) else {
            continue;
        };
        for (object, beam) in &beams {
            let start = local(over.start, old.along, beam.start);
            let end = local(over.end, old.along, beam.end);
            // It lies on the opening and reaches as far past both of its sides.
            let fits = object.header.owner == Some(storey)
                && near(start[1], 0.0)
                && near(end[1], 0.0)
                && near(beam.start_z, over.start_z)
                && near(-start[0], end[0])
                && end[0] > -SAME;
            if !fits {
                continue;
            }
            let Some(((host, ..), to, new)) = crate::concrete::over(now, *id, end[0].max(0.0))
            else {
                continue;
            };
            if to != storey {
                continue;
            }
            write(
                ctx,
                object.id,
                &[
                    ("start_x", new.start[0]),
                    ("start_y", new.start[1]),
                    ("end_x", new.end[0]),
                    ("end_y", new.end[1]),
                    ("start_z", new.start_z),
                    ("end_z", new.end_z),
                ],
            )?;
            if host != old.host.id {
                let joined = archbuilder_model::bodies::State::Joined;
                crate::bodies::set_state(ctx, object.id, host, joined)?;
            }
        }
    }
    Ok(())
}

/// Whether the opening `b` is the same hole as `a` in another wall beside the one of `a`.
fn lines_up(a: &Place, b: &Place) -> bool {
    let [along, across] = local(a.center, a.along, b.center);
    let turn = a.along[0] * b.along[0] + a.along[1] * b.along[1];
    a.host.id != b.host.id
        && near(along, 0.0)
        && across.abs() < LAYERS
        && turn.abs() > 1.0 - 1.0e-9
        && near(a.sill, b.sill)
        && near(a.item.width, b.item.width)
        && near(a.item.height, b.item.height)
}

/// Moves the holes of the layers in front of and behind the openings that moved, and takes away
/// those of an opening that is gone from its wall.
fn layers(
    ctx: &mut Context<'_>,
    base: &Snapshot,
    now: &Snapshot,
    moved: &[(ObjectId, Place, Option<Place>)],
) -> Result<()> {
    let holes: Vec<(ObjectId, Place)> = untouched(base, now, WALL_OPENING)
        .into_iter()
        .filter_map(|o| Some((o.id, place(base, o.id)?)))
        .collect();
    for (id, old, new) in moved {
        // A hole that belongs to a door leads no other hole of that door.
        let led = spatial::type_of(base, *id).as_deref() == Some(WALL_OPENING)
            && [DOOR, WINDOW, FAMILY_INSERT]
                .iter()
                .flat_map(|key| spatial::objects(base, key))
                .any(|o| place(base, o.id).is_some_and(|p| lines_up(&p, old)));
        for (hole, at) in holes.iter().filter(|_| !led) {
            let Some(wall) = spatial::get(now, at.host.id)
                .and_then(|w| Wall::from_values(&w.values))
                .filter(|_| lines_up(old, at))
            else {
                continue;
            };
            let Some(new) = new.as_ref().filter(|n| n.host.id == old.host.id) else {
                ctx.txn()?.delete(*hole)?;
                continue;
            };
            let distance = local(wall.start, at.along, new.center)[0];
            let sill = at.item.sill + new.sill - old.sill;
            let half = new.item.width / 2.0;
            // Where the layer ends sooner the hole stays, and the check of the model says so.
            if distance - half < 0.0
                || distance + half > wall.length()
                || sill < -SAME
                || sill + new.item.height > wall.height
            {
                continue;
            }
            write(
                ctx,
                *hole,
                &[
                    ("distance", distance),
                    ("width", new.item.width),
                    ("height", new.item.height),
                    ("sill", sill.max(0.0)),
                ],
            )?;
        }
    }
    Ok(())
}

/// Moves the openings around the runs that changed, with the same space around the run, and takes
/// away those of walls and floors that a run does not pass any more.
fn around_runs(
    ctx: &mut Context<'_>,
    base: &Snapshot,
    now: &Snapshot,
    runs: &[ObjectId],
) -> Result<()> {
    let walls = untouched(base, now, WALL_OPENING);
    let floors = untouched(base, now, VERTICAL_OPENING);
    if walls.is_empty() && floors.is_empty() {
        return Ok(());
    }
    for run in runs {
        let old = penetrations::crossed(base, *run);
        let new = penetrations::crossed(now, *run);
        for (k, crossing) in old.iter().enumerate() {
            let host = crossing.host();
            // A run that passes a wall twice keeps the order of its openings.
            let rank = old[..k].iter().filter(|c| c.host() == host).count();
            let next = new.iter().filter(|c| c.host() == host).nth(rank);
            let holes = match crossing {
                Penetration::Wall { .. } => &walls,
                Penetration::Floor { .. } => &floors,
            };
            for hole in holes.iter().filter(|h| h.header.owner == Some(host)) {
                let Some(space) = space(crossing, hole) else {
                    continue;
                };
                match next {
                    Some(next) => fit(ctx, now, hole, next, space)?,
                    None => ctx.txn()?.delete(hole.id)?,
                }
            }
        }
    }
    Ok(())
}

/// The space that the opening `hole` leaves around the run of `crossing`; `None` when it was not
/// made for it.
fn space(crossing: &Penetration, hole: &Object) -> Option<f64> {
    let space = match crossing {
        Penetration::Wall {
            distance,
            width,
            height,
            sill,
            ..
        } => {
            let item = Insert::from_values(insert::Kind::Opening, &hole.values)?;
            let space = (item.width - width) / 2.0;
            // An opening at the foot of the wall is cut there.
            let bottom = (sill - space).max(0.0);
            (near(item.distance, *distance)
                && near(item.sill, bottom)
                && near(item.top(), sill + height + space))
            .then_some(space)?
        }
        Penetration::Floor { points, .. } => {
            let (low, high) = corners(points.iter().copied());
            let floor = Floor::read(&hole.values, VERTICAL_SLOTS)?;
            let (a, b) = corners(floor.vertices.iter().map(|v| v.point));
            let space = low[0] - a[0];
            (floor.vertices.len() == 4
                && near(low[1] - a[1], space)
                && near(b[0] - high[0], space)
                && near(b[1] - high[1], space))
            .then_some(space)?
        }
    };
    (-SAME..=MOST_CLEARANCE + SAME)
        .contains(&space)
        .then_some(space.max(0.0))
}

fn corners(points: impl Iterator<Item = [f64; 2]>) -> ([f64; 2], [f64; 2]) {
    points.fold(
        ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
        |(low, high), p| {
            (
                [low[0].min(p[0]), low[1].min(p[1])],
                [high[0].max(p[0]), high[1].max(p[1])],
            )
        },
    )
}

/// Puts the opening `hole` around `crossing` with `space`; it stays where there is no room.
fn fit(
    ctx: &mut Context<'_>,
    now: &Snapshot,
    hole: &Object,
    crossing: &Penetration,
    space: f64,
) -> Result<()> {
    match crossing {
        Penetration::Wall {
            wall,
            distance,
            width,
            height,
            sill,
            ..
        } => {
            let Some(host) = spatial::get(now, *wall).and_then(|w| Wall::from_values(&w.values))
            else {
                return Ok(());
            };
            let (width, bottom) = (width + 2.0 * space, (sill - space).max(0.0));
            let top = sill + height + space;
            let half = width / 2.0;
            let taken = insert::hosted(ctx.txn()?.snapshot(), *wall)
                .iter()
                .any(|(o, i)| {
                    o.id != hole.id && (i.distance - distance).abs() < half + i.width / 2.0
                });
            if taken
                || distance - half < 0.0
                || distance + half > host.length()
                || top > host.height
            {
                return Ok(());
            }
            write(
                ctx,
                hole.id,
                &[
                    ("distance", *distance),
                    ("width", width),
                    ("height", top - bottom),
                    ("sill", bottom),
                ],
            )
        }
        Penetration::Floor { points, .. } => {
            let (low, high) = corners(points.iter().copied());
            let (low, high) = (low.map(|v| v - space), high.map(|v| v + space));
            let vertices: Vec<Vertex> = [low, [high[0], low[1]], high, [low[0], high[1]]]
                .into_iter()
                .map(|point| Vertex {
                    loop_index: 0,
                    point,
                    edge: None,
                    bulge: 0.0,
                })
                .collect();
            let value: Value = Floor::vertex_values(&vertices);
            ctx.txn()?
                .modify(hole.id, FieldPath::new("vertices"), Some(value))
        }
    }
}
