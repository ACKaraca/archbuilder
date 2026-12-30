//! Concept masses and their conversion to building elements.
//!
//! `archbuilder.mass.create` draws an outline up by a height, `archbuilder.mass.push` moves one of
//! its sides. `archbuilder.mass.build` makes the walls (or curtain walls), floors, terraces and roofs
//! of one or several masses together from the storeys inside their height, as ordinary elements, and
//! `archbuilder.mass.wall` the walls of one side: one call is one transaction, and the elements do
//! not follow the mass afterwards.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{Accept, PointDims, PromptSequence, PromptStep};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::mass::{self, HEIGHT_RANGE, Mass};
use archbuilder_model::roof;
use archbuilder_model::types::MASS;
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::codes;
use crate::points::PointsPrompts;
use crate::structure::{create, ensure_valid, expect};

/// The identifier of the create-mass command.
pub const MASS_CREATE: &str = "archbuilder.mass.create";
/// The identifier of the command that builds walls, floors and a roof from a mass.
pub const MASS_BUILD: &str = "archbuilder.mass.build";

/// The identifier of the command that moves a side of a mass.
pub const MASS_PUSH: &str = "archbuilder.mass.push";
/// The identifier of the command that makes the walls of one side of a mass.
pub const MASS_WALL: &str = "archbuilder.mass.wall";
/// The identifier of the command that makes the curtain walls of one side of a mass.
pub const MASS_CURTAIN: &str = "archbuilder.mass.curtain";

/// How near a point must be to a side of a mass in plan, in meters.
const REACH: f64 = 1.0;
/// How far a wall may lie beside the bent body it is built from, in meters.
const BENT: f64 = 0.05;
/// Two sides closer than this in direction (the sine of the angle) are parallel.
const PARALLEL: f64 = 0.02;
/// A piece of a storey's plan smaller than this gets no terrace, in square meters.
const LEAST_TERRACE: f64 = 0.5;
/// How far below the top of a mass its plan is read for the roof, in meters.
const UNDER_TOP: f64 = 0.01;

/// The slope of the roof of a mass: as flat as a roof may be, for drainage.
const FLAT_SLOPE: f64 = 1.5;
/// The thickness a roof is tried with before it is made, in meters: more than usual types have.
const THICK: f64 = 0.5;
/// The height of a new mass when none is given, in meters.
const DEFAULT_HEIGHT: f64 = 9.0;

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.mass.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateMass {
    /// The storey the mass stands on; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The outline `[x, y]` in meters, in order, closed implicitly.
    #[schemars(length(min = 3, max = 1000))]
    pub points: Vec<[f64; 2]>,
    /// The height (a bare number is meters); 9 m when absent.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The base above the storey's level (a bare number is meters).
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// The size of the top against the base, 0 to 5: 1 is straight, 0 a point.
    #[serde(default)]
    pub top_size: Option<f64>,
    /// How far the top is turned against the base, in degrees.
    #[serde(default)]
    pub top_turn: Option<f64>,
    /// How far the top is moved aside, `[x, y]` in meters.
    #[serde(default)]
    pub top_shift: Option<[f64; 2]>,
    /// How much wider the middle is than a straight side has it: 0.2 is a fifth of the outline.
    #[serde(default)]
    pub belly: Option<f64>,
    /// Whether the mass is cut out of the masses it overlaps.
    #[serde(default)]
    pub void: bool,
    /// The name; `Mass n` when absent.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub name: Option<String>,
}

/// What `archbuilder.mass.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MassCreated {
    /// The new mass.
    pub mass: IdParam,
    /// The area of the outline, in square meters.
    pub footprint: f64,
    /// The floor area on all storeys inside the height, in square meters.
    pub gross_floor_area: f64,
}

fn create_mass(ctx: &mut Context<'_>, p: CreateMass) -> Result<MassCreated> {
    let storey = crate::wall::storey_for(ctx, p.storey)?;
    let meters = |ctx: &Context<'_>, q: &Option<QuantityParam>, or: f64| match q {
        Some(q) => crate::length(ctx, q).map(|q| q.value()),
        None => Ok(or),
    };
    let height = meters(ctx, &p.height, DEFAULT_HEIGHT)?;
    let offset = meters(ctx, &p.offset, 0.0)?;
    let finite = p.points.len() <= archbuilder_model::topo::MAX_CORNERS
        && p.points
            .iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() <= types::COORDINATE_RANGE.1);
    if !finite || !(HEIGHT_RANGE.0..=HEIGHT_RANGE.1).contains(&height) || !offset.is_finite() {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let name = match p.name {
        Some(name) => name,
        None => crate::spaces::next_name(ctx, MASS, storey.id)?,
    };
    let record = Mass {
        top: p.top_size.unwrap_or(1.0),
        turn: p.top_turn.unwrap_or(0.0).to_radians(),
        shift: p.top_shift.unwrap_or_default(),
        belly: p.belly.unwrap_or(0.0),
        void: p.void,
        ..Mass::straight(name, p.points, height, offset)
    };
    let within = |v: f64, (lo, hi): (f64, f64)| (lo..=hi).contains(&v);
    if !within(record.top, mass::TOP_RANGE)
        || !within(record.turn, mass::TURN_RANGE)
        || !within(record.belly, mass::BELLY_RANGE)
        || !record
            .shift
            .iter()
            .all(|v| within(*v, types::COORDINATE_RANGE))
    {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let id = create(ctx, MASS, Some(storey.id), record.values())?;
    ensure_valid(ctx)?;
    let footprint = record.footprint();
    let snapshot = ctx.txn()?.snapshot();
    let gross_floor_area = spatial::get(snapshot, id)
        .filter(|_| !record.void)
        .map_or(0.0, |object| mass::gross_area(snapshot, &object));
    Ok(MassCreated {
        mass: IdParam(id),
        footprint,
        gross_floor_area,
    })
}

/// What a build makes of a mass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// A wall on every side, for every storey.
    Walls,
    /// A curtain wall on every side, for every storey, in place of the walls.
    Curtain,
    /// A floor on every storey.
    Floors,
    /// A nearly flat roof on the highest top and terraces on the lower ones.
    Roof,
}

/// Parameters of `archbuilder.mass.build`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildMass {
    /// The mass; else the selected ones, built as one body where they overlap.
    #[serde(default)]
    pub mass: Option<IdParam>,
    /// What to make; walls, floors and the roof when empty.
    #[serde(default)]
    #[schemars(length(max = 4))]
    pub parts: Vec<Part>,
}

/// What `archbuilder.mass.build` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct MassBuilt {
    /// The new walls.
    pub walls: Vec<IdParam>,
    /// The new floors, the terraces among them.
    pub floors: Vec<IdParam>,
    /// The first of the new roofs.
    pub roof: Option<IdParam>,
    /// The other roofs, of masses that end at the same height apart from each other.
    pub more_roofs: Vec<IdParam>,
}

fn params<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> Result<T> {
    serde_json::from_value(value).map_err(|_| Error::new(codes::VALUE_INVALID))
}

type P = [f64; 2];

/// The outlines of the parts of a plan: outer ones counterclockwise, the holes with each.
type Outlines = Vec<(Vec<P>, Vec<Vec<P>>)>;

fn turned(mut points: Vec<P>, counterclockwise: bool) -> Vec<P> {
    if (archbuilder_model::floor::signed_area(&points) > 0.0) != counterclockwise {
        points.reverse();
    }
    points
}

/// The outline without the points that lie less than [`BENT`] beside it, from the two points
/// farthest from each other on: what a bent body needs to get walls that can be built.
fn simplified(ring: &[P]) -> Vec<P> {
    fn keep(line: &[P], out: &mut Vec<P>) {
        let (Some(a), Some(b)) = (line.first(), line.last()) else {
            return;
        };
        let (d, length) = (
            [b[0] - a[0], b[1] - a[1]],
            (b[0] - a[0]).hypot(b[1] - a[1]).max(1.0e-9),
        );
        let off = |p: &P| ((p[0] - a[0]) * d[1] - (p[1] - a[1]) * d[0]).abs() / length;
        let far = (1..line.len().saturating_sub(1))
            .max_by(|i, j| off(&line[*i]).total_cmp(&off(&line[*j])));
        match far.filter(|k| off(&line[*k]) > BENT) {
            Some(k) => {
                keep(&line[..=k], out);
                keep(&line[k..], out);
            }
            None => out.push(*a),
        }
    }
    let Some(first) = ring.first() else {
        return Vec::new();
    };
    let away = |p: &P| (p[0] - first[0]).hypot(p[1] - first[1]);
    let far = (0..ring.len())
        .max_by(|i, j| away(&ring[*i]).total_cmp(&away(&ring[*j])))
        .unwrap_or(0);
    let mut out = Vec::new();
    keep(&ring[..=far], &mut out);
    let back: Vec<P> = ring[far..].iter().chain([first]).copied().collect();
    keep(&back, &mut out);
    if out.len() < 3 { ring.to_vec() } else { out }
}

fn outlines(region: &arc_geom::Region) -> Outlines {
    archbuilder_model::cleanup::flatten_parts(region)
        .into_iter()
        .map(|(outer, holes)| {
            let holes = holes.into_iter().map(|h| turned(h, false)).collect();
            (turned(outer, true), holes)
        })
        .collect()
}

/// The sides of a plan with the space inside on the right, so that the exterior of a wall drawn
/// along one is outside.
fn sides(parts: &Outlines) -> Vec<[P; 2]> {
    let mut out = Vec::new();
    for (outer, holes) in parts {
        for line in std::iter::once(outer).chain(holes) {
            let n = line.len();
            out.extend((0..n).map(|k| [line[(k + 1) % n], line[k]]));
        }
    }
    out
}

/// How many degrees a wall along `side` leans to stand `height` higher on the side of `above` that
/// belongs to it; 0 when none runs along it (a turned mass) or it is too far away.
fn lean(side: &[P; 2], above: &[[P; 2]], height: f64) -> f64 {
    let [a, b] = side;
    let (d, length) = ([b[0] - a[0], b[1] - a[1]], (b[0] - a[0]).hypot(b[1] - a[1]));
    if length <= 1.0e-6 || height <= 1.0e-6 {
        return 0.0;
    }
    let u = [d[0] / length, d[1] / length];
    let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
    above
        .iter()
        .filter_map(|[c, e]| {
            let v = [e[0] - c[0], e[1] - c[1]];
            let size = v[0].hypot(v[1]);
            if size <= 1.0e-6
                || (u[0] * v[1] - u[1] * v[0]).abs() > PARALLEL * size
                || u[0] * v[0] + u[1] * v[1] <= 0.0
            {
                return None;
            }
            let m = [f64::midpoint(c[0], e[0]), f64::midpoint(c[1], e[1])];
            let w = [m[0] - middle[0], m[1] - middle[1]];
            // To the left of the wall, and how far along it the other side has slid.
            let across = u[0] * w[1] - u[1] * w[0];
            let along = (u[0] * w[0] + u[1] * w[1]).abs();
            Some((across.hypot(along), across))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, across)| across.atan2(height).to_degrees())
        .filter(|degrees| degrees.abs() > 0.05 && degrees.abs() < 60.0)
        .unwrap_or(0.0)
}

/// Makes a wall or a curtain wall along `side`.
fn side_wall(
    ctx: &mut Context<'_>,
    storey: ObjectId,
    side: &[P; 2],
    (rise, height): (f64, f64),
    degrees: f64,
    curtain: bool,
) -> Result<IdParam> {
    let made: crate::wall::CreateWall = params(json!({
        "storey": storey.to_string(), "start": side[0], "end": side[1],
        "base_offset": rise, "height": height,
    }))?;
    if curtain {
        return Ok(crate::curtain::curtain_wall(ctx, made)?.wall);
    }
    let wall = crate::wall::create_wall(ctx, made)?.wall;
    if degrees != 0.0 {
        crate::wall_shape::set_lean(ctx, params(json!({"walls": [wall], "degrees": degrees}))?)?;
    }
    Ok(wall)
}

fn long(side: &[P; 2]) -> bool {
    (side[0][0] - side[1][0]).hypot(side[0][1] - side[1][1]) >= 0.05
}

/// The masses to build: the one named, else the selected ones, without voids.
fn chosen(ctx: &Context<'_>, named: Option<IdParam>) -> Result<Vec<arc_doc::Object>> {
    let ids: Vec<ObjectId> = match named {
        Some(IdParam(id)) => vec![id],
        None => ctx
            .selection()
            .iter()
            .copied()
            .filter(|id| spatial::type_of(ctx.snapshot(), *id).as_deref() == Some(MASS))
            .collect(),
    };
    let mut out = Vec::new();
    for id in ids {
        let object = expect(ctx.snapshot(), id, MASS)?;
        let mass =
            Mass::from_values(&object.values).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        if !mass.void {
            out.push(object);
        }
    }
    if out.is_empty() {
        return Err(Error::new(codes::NO_MASS_SELECTED));
    }
    Ok(out)
}

fn build_mass(ctx: &mut Context<'_>, p: BuildMass) -> Result<MassBuilt> {
    let objects = chosen(ctx, p.mass)?;
    let refs: Vec<&arc_doc::Object> = objects.iter().collect();
    let snapshot = ctx.snapshot().clone();
    let wants = |part| p.parts.is_empty() || p.parts.contains(&part);
    let curtain = p.parts.contains(&Part::Curtain);
    let plans = mass::plans(&snapshot, &refs);
    if plans.is_empty() {
        return Err(Error::new(codes::MASS_NO_STOREY));
    }
    let tops = tops(&snapshot, &refs);
    let bent = objects
        .iter()
        .filter_map(|o| Mass::from_values(&o.values))
        .any(|m| !m.pulls.is_empty());
    let mut out = MassBuilt::default();
    for (at, (storey, elevation, plan)) in plans.iter().enumerate() {
        let mut parts = outlines(plan);
        if bent {
            for (outer, holes) in &mut parts {
                *outer = simplified(outer);
                for hole in holes {
                    *hole = simplified(hole);
                }
            }
        }
        if wants(Part::Floors) {
            for (outer, holes) in &parts {
                let made = json!({"storey": storey.to_string(), "points": outer, "holes": holes});
                let made = crate::floor::create_floor(ctx, params(made)?)?;
                out.floors.push(made.floor);
            }
        }
        if curtain || wants(Part::Walls) {
            // Up to the next storey, or to the lowest top on the way.
            let next = plans.get(at + 1).map(|p| p.1);
            for side in sides(&parts).iter().filter(|s| long(s)) {
                let top = side_top(&snapshot, &refs, side, *elevation);
                let top = next.map_or(top, |n| n.min(top));
                let above = mass::plan_at(&snapshot, &refs, top - 1.0e-4)
                    .map(|r| sides(&outlines(&r)))
                    .unwrap_or_default();
                let height = top - elevation;
                let degrees = lean(side, &above, height);
                let made = side_wall(ctx, *storey, side, (0.0, height), degrees, curtain)?;
                out.walls.push(made);
            }
        }
    }
    if wants(Part::Roof) {
        roofs(ctx, &snapshot, &refs, (&plans, &tops), &mut out)?;
    }
    // The building stands in the masses now: they show as frames around it.
    for object in &objects {
        ctx.txn()?.modify(
            object.id,
            arc_doc::FieldPath::new("frame"),
            Some(arc_doc::Value::Bool(true)),
        )?;
    }
    ensure_valid(ctx)?;
    Ok(out)
}

/// The elevations of the tops of the masses, each once, from the lowest.
fn tops(snapshot: &arc_doc::Snapshot, objects: &[&arc_doc::Object]) -> Vec<f64> {
    let mut tops: Vec<f64> = objects
        .iter()
        .filter_map(|o| {
            let m = Mass::from_values(&o.values)?;
            Some(mass::base(snapshot, o, &m) + m.extent().1)
        })
        .collect();
    tops.sort_by(f64::total_cmp);
    tops.dedup_by(|a, b| (*a - *b).abs() < UNDER_TOP);
    tops
}

/// The top of the highest mass the middle of `side` belongs to, seen from `elevation`.
fn side_top(
    snapshot: &arc_doc::Snapshot,
    objects: &[&arc_doc::Object],
    side: &[P; 2],
    elevation: f64,
) -> f64 {
    let middle = [
        f64::midpoint(side[0][0], side[1][0]),
        f64::midpoint(side[0][1], side[1][1]),
    ];
    let reach = |o: &&arc_doc::Object| -> Option<(bool, f64)> {
        let m = Mass::from_values(&o.values)?;
        let low = mass::base(snapshot, o, &m);
        let ring = m.section(elevation - low)?;
        let near = nearest(&ring, middle).is_some_and(|(_, away)| away < 0.01);
        Some((near, low + m.height))
    };
    let all: Vec<(bool, f64)> = objects.iter().filter_map(reach).collect();
    let highest = |own: bool| {
        all.iter()
            .filter(|(near, _)| *near || !own)
            .map(|(_, top)| *top)
            .fold(f64::NEG_INFINITY, f64::max)
    };
    // The side of a void belongs to no outline: it goes up with the highest mass.
    let own = highest(true);
    if own.is_finite() { own } else { highest(false) }
}

/// The nearest side of the closed outline `points` to `at`, by its first corner, and how far away.
fn nearest(points: &[P], at: P) -> Option<(usize, f64)> {
    let n = points.len();
    (0..n)
        .map(|k| {
            let (a, b) = (points[k], points[(k + 1) % n]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let square = d[0] * d[0] + d[1] * d[1];
            let v = [at[0] - a[0], at[1] - a[1]];
            let t = if square > 0.0 {
                ((v[0] * d[0] + v[1] * d[1]) / square).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (k, (v[0] - d[0] * t).hypot(v[1] - d[1] * t))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Whether the nearly flat roof covers `outer`: beside a narrow notch its slabs would meet.
fn drains(outer: &[P]) -> bool {
    let edge = |point: &P| roof::Edge {
        vertex: archbuilder_model::floor::Vertex {
            loop_index: 0,
            point: *point,
            edge: None,
            bulge: 0.0,
        },
        slope: Some(FLAT_SLOPE.to_radians()),
        overhang: None,
    };
    let record = roof::Roof {
        thickness: THICK,
        base_offset: 0.0,
        overhang: 0.0,
        edges: outer.iter().map(edge).collect(),
    };
    roof::Surface::compute(&record, outer.to_vec(), 0.0).is_ok()
}

/// A roof on the highest top, a level slab where it cannot be one; a terrace, a floor of the storey below, on what a lower top leaves
/// free, and where a roof would have a hole.
fn roofs(
    ctx: &mut Context<'_>,
    snapshot: &arc_doc::Snapshot,
    objects: &[&arc_doc::Object],
    (plans, tops): (&[(ObjectId, f64, arc_geom::Region)], &[f64]),
    out: &mut MassBuilt,
) -> Result<()> {
    for top in tops {
        let Some((storey, elevation, _)) = plans.iter().rfind(|p| p.1 < top - UNDER_TOP) else {
            continue;
        };
        let Some(under) = mass::plan_at(snapshot, objects, top - UNDER_TOP) else {
            continue;
        };
        let over = mass::plan_at(snapshot, objects, top + UNDER_TOP);
        let highest = over.is_none();
        let free = match over {
            None => Some(under),
            Some(over) => arc_geom::boolean(
                &under,
                &over,
                arc_geom::BooleanOp::Difference,
                &arc_base::Tolerance::DEFAULT,
                &arc_base::Limits::DEFAULT,
            )?,
        };
        let parts = free.map(|f| outlines(&f)).unwrap_or_default();
        for (outer, holes) in parts {
            if archbuilder_model::floor::signed_area(&outer).abs() < LEAST_TERRACE {
                continue;
            }
            let mut made = json!({"storey": storey.to_string(), "points": outer});
            if highest && holes.is_empty() && drains(&outer) {
                made["slope"] = json!(format!("{FLAT_SLOPE}°"));
                made["overhang"] = json!(0.0);
                made["base_offset"] = json!(top - elevation);
                let roof = crate::roof::create_roof(ctx, params(made)?)?.roof;
                match out.roof {
                    None => out.roof = Some(roof),
                    Some(_) => out.more_roofs.push(roof),
                }
            } else {
                made["holes"] = json!(holes);
                made["offset"] = json!(top - elevation);
                out.floors
                    .push(crate::floor::create_floor(ctx, params(made)?)?.floor);
            }
        }
    }
    Ok(())
}

/// Parameters of `archbuilder.mass.push`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PushSide {
    /// A point `[x, y]` on the side, in meters: the side of the base nearest to it is moved.
    pub at: [f64; 2],
    /// A point the side goes through afterwards; it moves square to itself.
    pub to: [f64; 2],
    /// The mass; else the one of the storey with the nearest side.
    #[serde(default)]
    pub mass: Option<IdParam>,
    /// The storey the mass is looked for in.
    #[serde(default)]
    pub storey: Option<IdParam>,
}

/// What `archbuilder.mass.push` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SidePushed {
    /// The mass.
    pub mass: IdParam,
    /// How far the side went, in meters: positive to the outside.
    pub distance: f64,
    /// The area of the outline afterwards, in square meters.
    pub footprint: f64,
}

/// The mass with the side of its base nearest to `at`, and the number of the side.
fn side_at(
    ctx: &Context<'_>,
    at: P,
    named: Option<IdParam>,
    storey: Option<IdParam>,
) -> Result<(Arc<arc_doc::Object>, Mass, usize)> {
    let ids: Vec<ObjectId> = match named {
        Some(IdParam(id)) => vec![expect(ctx.snapshot(), id, MASS)?.id],
        None => {
            let storey = crate::wall::storey_for(ctx, storey)?.id;
            let masses = spatial::children(ctx.snapshot(), MASS, storey);
            masses.iter().map(|o| o.id).collect()
        }
    };
    ids.into_iter()
        .filter_map(|id| {
            let object = spatial::get(ctx.snapshot(), id)?;
            let mass = Mass::from_values(&object.values)?;
            let (side, away) = nearest(&mass.points, at)?;
            (away <= REACH).then_some((away, object, mass, side))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, object, mass, side)| (object, mass, side))
        .ok_or_else(|| Error::new(codes::MASS_NO_SIDE))
}

/// The outline with the side that starts at the corner `side` moved by `distance` along its
/// normal `n`: the corners slide along the sides next to it, and a side that runs on in the same
/// line gets a step.
fn pushed(points: &[P], side: usize, n: P, distance: f64) -> Vec<P> {
    let count = points.len();
    let at = |k: usize| points[k % count];
    let slide = |corner: P, other: P| -> Option<P> {
        let d = [other[0] - corner[0], other[1] - corner[1]];
        let across = d[0] * n[0] + d[1] * n[1];
        (across.abs() > PARALLEL * d[0].hypot(d[1])).then(|| {
            let t = distance / across;
            [corner[0] + d[0] * t, corner[1] + d[1] * t]
        })
    };
    let moved = |p: P| [p[0] + n[0] * distance, p[1] + n[1] * distance];
    let next = (side + 1) % count;
    let mut out = Vec::with_capacity(count + 2);
    for (k, p) in points.iter().enumerate() {
        if k == side {
            match slide(*p, at(k + count - 1)) {
                Some(q) => out.push(q),
                None => out.extend([*p, moved(*p)]),
            }
        } else if k == next {
            match slide(*p, at(k + 1)) {
                Some(q) => out.push(q),
                None => out.extend([moved(*p), *p]),
            }
        } else {
            out.push(*p);
        }
    }
    out
}

fn push_side(ctx: &mut Context<'_>, p: PushSide) -> Result<SidePushed> {
    if !p.at.iter().chain(&p.to).all(|v| v.is_finite()) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let (object, mut mass, side) = side_at(ctx, p.at, p.mass, p.storey)?;
    // A body modeled in place has no sides that go up from its outline.
    if mass.body.is_some() {
        return Err(Error::new(codes::MASS_NO_SIDE));
    }
    let (a, b) = (
        mass.points[side],
        mass.points[(side + 1) % mass.points.len()],
    );
    let (d, length) = ([b[0] - a[0], b[1] - a[1]], (b[0] - a[0]).hypot(b[1] - a[1]));
    if length <= 1.0e-6 {
        return Err(Error::new(codes::MASS_NO_SIDE));
    }
    // Out of the mass: to the right of a counterclockwise outline.
    let out = archbuilder_model::floor::signed_area(&mass.points).signum();
    let n = [out * d[1] / length, -out * d[0] / length];
    let distance = (p.to[0] - a[0]) * n[0] + (p.to[1] - a[1]) * n[1];
    mass.points = pushed(&mass.points, side, n, distance);
    if mass.points.len() > archbuilder_model::topo::MAX_CORNERS {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    // Pushed through the other side the outline would turn over.
    if archbuilder_model::floor::signed_area(&mass.points) * out <= 0.0 {
        return Err(Error::new(
            archbuilder_model::error::codes::BOUNDARY_INVALID,
        ));
    }
    ctx.txn()?.modify(
        object.id,
        arc_doc::FieldPath::new("points"),
        Some(archbuilder_model::topo::list(&mass.points)),
    )?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![object.id]);
    Ok(SidePushed {
        mass: IdParam(object.id),
        distance,
        footprint: mass.footprint(),
    })
}

/// Parameters of `archbuilder.mass.wall` and `archbuilder.mass.curtain`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallSide {
    /// A point `[x, y]` on the side, in meters.
    pub at: [f64; 2],
    /// The mass; else the one of the storey with the nearest side.
    #[serde(default)]
    pub mass: Option<IdParam>,
    /// The storey the mass is looked for in.
    #[serde(default)]
    pub storey: Option<IdParam>,
}

/// What `archbuilder.mass.wall` and `archbuilder.mass.curtain` return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SideWalls {
    /// The new walls, from the lowest storey.
    pub walls: Vec<IdParam>,
}

fn walls_of_side(ctx: &mut Context<'_>, p: &WallSide, curtain: bool) -> Result<SideWalls> {
    if !p.at.iter().all(|v| v.is_finite()) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let (object, mass, side) = side_at(ctx, p.at, p.mass, p.storey)?;
    let low = mass::base(ctx.snapshot(), &object, &mass);
    let floors = mass::floors(ctx.snapshot(), &object);
    if floors.is_empty() {
        return Err(Error::new(codes::MASS_NO_STOREY));
    }
    let inside_right = archbuilder_model::floor::signed_area(&mass.points) < 0.0;
    let line = |z: f64| -> Option<[P; 2]> {
        // A body modeled in place has a slice of its own, whose corners `side` does not count.
        let ring: Vec<P> = if mass.pulls.is_empty() && mass.body.is_none() {
            mass.section(z - low)?
        } else {
            // A bent side is followed by straight walls from corner to corner.
            let ring = mass.bent_ring(((z - low) / mass.height).clamp(0.0, 1.0));
            ring.iter().map(|p| [p[0], p[1]]).collect()
        };
        let (a, b) = (ring[side], ring[(side + 1) % ring.len()]);
        Some(if inside_right { [a, b] } else { [b, a] })
    };
    let mut walls = Vec::new();
    for (k, (storey, elevation)) in floors.iter().enumerate() {
        let top = floors.get(k + 1).map_or(low + mass.height, |f| f.1);
        let Some(side) = line(*elevation).filter(long) else {
            continue;
        };
        let height = top - elevation;
        let degrees = line(top).map_or(0.0, |above| lean(&side, &[above], height));
        walls.push(side_wall(
            ctx,
            *storey,
            &side,
            (0.0, height),
            degrees,
            curtain,
        )?);
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(walls.iter().map(|w| w.0).collect());
    Ok(SideWalls { walls })
}

fn wall_side(ctx: &mut Context<'_>, p: WallSide) -> Result<SideWalls> {
    walls_of_side(ctx, &p, false)
}

fn curtain_side(ctx: &mut Context<'_>, p: WallSide) -> Result<SideWalls> {
    walls_of_side(ctx, &p, true)
}

fn point(param: &'static str, message: &Msg) -> PromptStep {
    PromptStep::new(
        param,
        message.message_id,
        Accept::Point {
            dims: PointDims::Two,
        },
    )
}

fn register_sides(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            MASS_PUSH,
            Msg {
                message_id: "ab-cmd-mass-push-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-mass-push-description",
            }
            .message_id,
            push_side,
        )
        .with_prompts(
            PromptSequence::new()
                .step(point(
                    "at",
                    &Msg {
                        message_id: "ab-prompt-mass-push-at",
                    },
                ))
                .step(point(
                    "to",
                    &Msg {
                        message_id: "ab-prompt-mass-push-to",
                    },
                )),
        ),
    )?;
    let side = || {
        PromptSequence::new().step(point(
            "at",
            &Msg {
                message_id: "ab-prompt-mass-side",
            },
        ))
    };
    registry.register(
        CommandSpec::new(
            MASS_WALL,
            Msg {
                message_id: "ab-cmd-mass-wall-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-mass-wall-description",
            }
            .message_id,
            wall_side,
        )
        .with_prompts(side()),
    )?;
    registry.register(
        CommandSpec::new(
            MASS_CURTAIN,
            Msg {
                message_id: "ab-cmd-mass-curtain-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-mass-curtain-description",
            }
            .message_id,
            curtain_side,
        )
        .with_prompts(side()),
    )
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    register_sides(registry)?;
    registry.register(
        CommandSpec::new(
            MASS_CREATE,
            Msg {
                message_id: "ab-cmd-mass-create-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-mass-create-description",
            }
            .message_id,
            create_mass,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-mass-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-mass-next",
            }
            .message_id,
            least: 3,
            keep: &["storey", "height"],
            shapes: true,
        })),
    )?;
    registry.register(CommandSpec::new(
        MASS_BUILD,
        Msg {
            message_id: "ab-cmd-mass-build-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-mass-build-description",
        }
        .message_id,
        build_mass,
    ))
}
