//! Water against fire ([`archbuilder_model::fire_water`]): `archbuilder.fire_water.set` keeps
//! what the calculation goes by, `archbuilder.fire_water.report` tells the flow, the pressure,
//! the store of water and the rooms left out, and `archbuilder.fire_water.lay_out` places the
//! sprinkler heads and hose cabinets of storeys with the pipes that feed them.

use std::collections::BTreeMap;

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::expr::{Evaluated, Stored};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::fire_water::{self, Hazard, Rules};
use archbuilder_model::run::{Class, Domain, Run, Shape, System};
use archbuilder_model::types::{COMPONENT, RUN, SYSTEM, length};
use archbuilder_model::{ceiling, defaults, sizing, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::family_project::{LoadLibrary, load_library};
use crate::run::{free_name, project};
use crate::structure::{create, ensure_valid, language};

type P = [f64; 2];

/// The identifier of the command that keeps the rules.
pub const FIRE_WATER_SET: &str = "archbuilder.fire_water.set";
/// The identifier of the query of the calculation.
pub const FIRE_WATER_REPORT: &str = "archbuilder.fire_water.report";
/// The identifier of the command that places heads, cabinets and pipes.
pub const FIRE_WATER_LAY_OUT: &str = "archbuilder.fire_water.lay_out";

/// The library families of the heads and cabinets.
const HEAD: &str = "sprinkler";
const CABINET: &str = "fire_hose_cabinet";
/// The sizes of the library head and cabinet: width, depth and height, in meters.
const HEAD_SIZE: [f64; 3] = [0.06, 0.06, 0.08];
const CABINET_SIZE: [f64; 3] = [0.7, 0.25, 0.8];
/// The height of a cabinet above its floor, in meters.
const CABINET_HEIGHT: f64 = 0.6;
/// How far the pipes lie over a ceiling, and under the storey above without one, in meters.
const OVER_CEILING: f64 = 0.12;
const UNDER_SLAB: f64 = 0.35;
/// How far a head hangs under its pipe where there is no ceiling, in meters.
const DROP: f64 = 0.1;
/// Heads in nearly one line share a branch, in meters.
const LINE: f64 = 0.3;
/// The distance of the riser to the walls, in meters.
const RISER_GAP: f64 = 0.15;

/// Parameters of `archbuilder.fire_water.set`; what is absent stays.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SetFireWater {
    /// The hazard class of EN 12845: `light`, `ordinary1` (at first), `ordinary2`, `ordinary3`,
    /// `ordinary4` or `high`.
    pub hazard: Option<String>,
    /// The flow of a hose reel, in litres per minute; 100 at first.
    pub hose: Option<f64>,
    /// The hose reels used at once; 2 at first.
    pub hoses: Option<u32>,
    /// How far a hose reaches along the way, in meters; 30 at first.
    pub reach: Option<f64>,
}

/// The rules as they are now.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FireWaterRules {
    /// The hazard class.
    pub hazard: &'static str,
    /// The flow of a hose reel, in litres per minute.
    pub hose: f64,
    /// The hose reels used at once.
    pub hoses: u32,
    /// How far a hose reaches, in meters.
    pub reach: f64,
}

impl From<Rules> for FireWaterRules {
    fn from(r: Rules) -> Self {
        Self {
            hazard: r.hazard.name(),
            hose: r.hose,
            hoses: r.hoses,
            reach: r.reach,
        }
    }
}

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoParams {}

/// A room with too little water.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoomLack {
    /// The room.
    pub room: IdParam,
    /// Its name.
    pub name: String,
    /// The share of its floor that no head covers, in percent.
    pub open: f64,
    /// The heads it needs.
    pub needed: usize,
    /// The heads it has.
    pub heads: usize,
    /// Whether it lies too far from a hose cabinet.
    pub far: bool,
}

/// The fire water of a storey.
#[derive(Debug, Serialize, JsonSchema)]
pub struct StoreyFireWater {
    /// The storey.
    pub storey: IdParam,
    /// Its name.
    pub name: String,
    /// The area of its rooms, in square meters.
    pub area: f64,
    /// Its sprinkler heads.
    pub heads: usize,
    /// Its hose cabinets.
    pub cabinets: usize,
    /// The rooms with too little.
    pub rooms: Vec<RoomLack>,
}

/// What a network needs at its source.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SourceReport {
    /// The pipe or machine the water comes from.
    pub source: IdParam,
    /// Its name.
    pub name: String,
    /// The flow, in litres per minute.
    pub flow: f64,
    /// The pressure, in bar.
    pub pressure: f64,
    /// The power of the pump at its shaft, in kilowatts.
    pub power: f64,
}

/// What `archbuilder.fire_water.report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FireWaterReport {
    /// What the calculation goes by.
    pub rules: FireWaterRules,
    /// The storeys with rooms.
    pub storeys: Vec<StoreyFireWater>,
    /// The flow of the heads that open at once, in litres per minute.
    pub head_flow: f64,
    /// The flow of the hoses used at once, in litres per minute.
    pub hose_flow: f64,
    /// The water to be kept, in cubic meters.
    pub store: f64,
    /// The networks and what they need.
    pub sources: Vec<SourceReport>,
}

/// Parameters of `archbuilder.fire_water.lay_out`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LayOut {
    /// The storeys; all with rooms when absent.
    pub storeys: Option<Vec<IdParam>>,
    /// Whether rooms without sprinkler heads get them.
    #[serde(default = "yes")]
    pub sprinklers: bool,
    /// Whether storeys without hose cabinets get them.
    #[serde(default = "yes")]
    pub cabinets: bool,
    /// Where the riser stands, `[x, y]` in meters; a place near the middle of the building that
    /// has a room on every storey when absent.
    pub at: Option<P>,
}

const fn yes() -> bool {
    true
}

/// What `archbuilder.fire_water.lay_out` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LaidOut {
    /// The new heads.
    pub heads: usize,
    /// The new hose cabinets.
    pub cabinets: usize,
    /// The new pipes.
    pub pipes: usize,
}

fn set(ctx: &mut Context<'_>, p: SetFireWater) -> Result<FireWaterRules> {
    let mut rules = fire_water::of(ctx.snapshot());
    if let Some(text) = &p.hazard {
        rules.hazard = Hazard::parse(text.trim()).ok_or_else(|| Error::new(PARAMS_INVALID))?;
    }
    rules.hose = p.hose.unwrap_or(rules.hose);
    rules.hoses = p.hoses.unwrap_or(rules.hoses);
    rules.reach = p.reach.unwrap_or(rules.reach);
    if !rules.valid() {
        return Err(Error::new(PARAMS_INVALID));
    }
    let text = serde_json::to_string(&rules).map_err(|_| Error::new(PARAMS_INVALID))?;
    let id = project(ctx.snapshot())?;
    ctx.txn()?
        .modify(id, FieldPath::new("fire_water"), Some(Value::String(text)))?;
    ensure_valid(ctx)?;
    Ok(rules.into())
}

fn report(snapshot: &Snapshot) -> FireWaterReport {
    let found = fire_water::report(snapshot);
    FireWaterReport {
        rules: found.rules.into(),
        storeys: found
            .floors
            .into_iter()
            .map(|f| StoreyFireWater {
                storey: IdParam(f.storey),
                name: f.name,
                area: f.area,
                heads: f.heads,
                cabinets: f.cabinets,
                rooms: f
                    .lacks
                    .into_iter()
                    .map(|l| RoomLack {
                        room: IdParam(l.room),
                        name: l.name,
                        open: l.open * 100.0,
                        needed: l.needed,
                        heads: l.there,
                        far: l.far.is_some(),
                    })
                    .collect(),
            })
            .collect(),
        head_flow: found.head_flow,
        hose_flow: found.hose_flow,
        store: found.store,
        sources: found
            .circuits
            .into_iter()
            .map(|c| SourceReport {
                source: IdParam(c.source),
                name: c.name,
                flow: c.flow * 60.0,
                pressure: c.pressure / 100_000.0,
                power: c.power / 1000.0,
            })
            .collect(),
    }
}

/// What is placed on one storey, in the frame turned with the building.
struct Floor {
    storey: ObjectId,
    /// The elevation of its level.
    level: f64,
    /// The height of its pipes above its level.
    pipes: f64,
    /// The heads: where they are, and the top of each above the level.
    heads: Vec<(P, f64)>,
    /// The cabinets: a point on a wall and the direction into the room.
    cabinets: Vec<(P, P)>,
}

/// What goes on the storey `storey`; `None` when nothing does.
fn plan(
    snapshot: &Snapshot,
    storey: &spatial::StoreyLevel,
    p: &LayOut,
    rules: &Rules,
) -> Option<Floor> {
    let id = storey.storey.id;
    let level = storey.elevation();
    let rooms = fire_water::rooms(snapshot, id);
    let there = fire_water::terminals(snapshot, id);
    let hanging = fire_water::components(snapshot, id);
    let ceilings = ceiling::of_storey(snapshot, id);
    let under = |at: P| {
        let over = ceilings.iter().filter(|c| c.boundary.contains(at));
        over.map(|c| c.underside_at(at)).reduce(f64::min)
    };
    let top = rooms.iter().map(|r| r.top).reduce(f64::min)? - level;
    let mut heads: Vec<(P, Option<f64>)> = Vec::new();
    for room in rooms.iter().filter(|_| p.sprinklers) {
        let boundary = room.footprint.boundary();
        if there
            .iter()
            .any(|(_, at, hose)| !hose && boundary.contains(*at))
        {
            continue;
        }
        let new = fire_water::heads(&boundary, rules.hazard);
        // Aside of a lamp, along the branch it hangs on.
        let (s, c) = fire_water::longest_edge(&room.footprint.polygon).sin_cos();
        heads.extend(new.into_iter().map(|at| {
            let at = fire_water::beside(&boundary, &hanging, at, [-s, c]);
            (at, under(at).map(|z| z - level))
        }));
    }
    let cabinets = if p.cabinets && !there.iter().any(|t| t.2) {
        fire_water::cabinets(snapshot, id, rules)
    } else {
        Vec::new()
    };
    if heads.is_empty() && cabinets.is_empty() {
        return None;
    }
    let highest = heads.iter().filter_map(|h| h.1).reduce(f64::max);
    let pipes = highest.map_or(top - UNDER_SLAB, |z| (z + OVER_CEILING).min(top - 0.05));
    Some(Floor {
        storey: id,
        level,
        pipes,
        heads: heads
            .into_iter()
            .map(|(at, z)| (at, z.unwrap_or(pipes - DROP)))
            .collect(),
        cabinets,
    })
}

/// A place for the riser near the middle of the rooms of the lowest storey: beside a corner of a
/// room, inside a room on every storey.
fn riser_place(snapshot: &Snapshot, storeys: &[ObjectId]) -> Option<P> {
    let floors: Vec<Vec<_>> = storeys
        .iter()
        .map(|s| {
            fire_water::rooms(snapshot, *s)
                .iter()
                .map(|r| r.footprint.boundary())
                .collect::<Vec<_>>()
        })
        .collect();
    let corners: Vec<P> = floors
        .iter()
        .flatten()
        .flat_map(|b| b.loops.concat())
        .collect();
    let count = f64::from(u32::try_from(corners.len()).ok().filter(|n| *n > 0)?);
    let sum = |k: usize| corners.iter().map(|c| c[k]).sum::<f64>() / count;
    let middle = [sum(0), sum(1)];
    let away = |p: &P| (p[0] - middle[0]).hypot(p[1] - middle[1]);
    let clear = |p: &P| {
        let around = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0], [0.0, 0.0]];
        floors.iter().all(|rooms| {
            rooms.iter().any(|b| {
                around
                    .iter()
                    .all(|d| b.contains([p[0] + d[0] * 0.08, p[1] + d[1] * 0.08]))
            })
        })
    };
    let mut best: Option<P> = None;
    for corner in &corners {
        for (dx, dy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            let p = [corner[0] + dx * RISER_GAP, corner[1] + dy * RISER_GAP];
            if best.is_none_or(|b| away(&p) < away(&b)) && clear(&p) {
                best = Some(p);
            }
        }
    }
    best.or(Some(middle))
}

/// The riser of fire water the project has already: its place, and its lower and upper end.
fn riser_there(snapshot: &Snapshot) -> Option<(P, [f64; 2])> {
    archbuilder_model::network::Network::of(snapshot)
        .runs
        .iter()
        .filter(|d| d.system.as_ref().is_some_and(|s| s.class == Class::Fire))
        .find_map(|d| {
            let path = d.world_path();
            let (a, b) = (path.first()?, path.last()?);
            let upright = path.len() == 2 && (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01;
            let long = (a[2] - b[2]).abs() > 1.5;
            (upright && long).then(|| ([a[0], a[1]], [a[2].min(b[2]), a[2].max(b[2])]))
        })
}

/// The paths of the pipes of a floor from the riser at `riser`: a main along the building, a
/// branch to each line of heads, a drop to each head, and a pipe to each cabinet.
fn paths(floor: &Floor, riser: P, turn: f64) -> Vec<Vec<[f64; 3]>> {
    let (s, c) = turn.sin_cos();
    let into = |p: P| [p[0] * c + p[1] * s, p[1] * c - p[0] * s];
    let back = |u: f64, v: f64, z: f64| [u * c - v * s, u * s + v * c, z];
    let [u0, v0] = into(riser);
    let z = floor.pipes;
    let mut heads: Vec<(P, f64)> = floor.heads.iter().map(|(p, h)| (into(*p), *h)).collect();
    heads.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    // The heads in one line across the main, each line with where it leaves the main.
    let mut lines: Vec<Vec<(P, f64)>> = Vec::new();
    for head in heads {
        match lines.last_mut() {
            Some(line) if line.first().is_some_and(|f| head.0[0] - f.0[0] < LINE) => {
                line.push(head);
            }
            _ => lines.push(vec![head]),
        }
    }
    let mut out = Vec::new();
    let mut ends = [u0, u0];
    let mut reach = |u: f64| ends = [ends[0].min(u), ends[1].max(u)];
    for line in &lines {
        let u = line.first().map_or(u0, |h| h.0[0]);
        reach(u);
        let far = |sign: f64| {
            let side = line.iter().map(|h| (h.0[1] - v0) * sign);
            side.fold(0.0, f64::max)
        };
        for sign in [1.0, -1.0] {
            let long = far(sign);
            if long > 0.01 {
                out.push(vec![back(u, v0, z), back(u, v0 + sign * long, z)]);
            }
        }
        for ([hu, hv], top) in line {
            // A head beside the branch gets an arm.
            let mut path = vec![back(u, *hv, z)];
            if (hu - u).abs() > 0.01 {
                path.push(back(*hu, *hv, z));
            }
            path.push(back(*hu, *hv, *top));
            out.push(path);
        }
    }
    let joint = CABINET_HEIGHT + CABINET_SIZE[2] / 2.0;
    for (at, _) in &floor.cabinets {
        let [u, v] = into(*at);
        reach(u);
        let mut path = vec![back(u, v0, z)];
        if (v - v0).abs() > 0.01 {
            path.push(back(u, v, z));
        }
        path.push(back(u, v, joint));
        out.push(path);
    }
    for end in ends {
        if (end - u0).abs() > 0.01 {
            out.push(vec![back(u0, v0, z), back(end, v0, z)]);
        }
    }
    out
}

/// The numbers a head of `hazard` has of its own.
fn head_values(hazard: Hazard) -> BTreeMap<String, Stored> {
    let number = |v: f64| Stored::Literal(Evaluated::Number(v));
    BTreeMap::from([
        ("water_flow".to_owned(), number(hazard.head_flow() / 60.0)),
        ("pressure_drop".to_owned(), number(hazard.head_pressure())),
    ])
}

/// Places a component whose middle in plan is `at`, turned by `turn`.
pub(crate) fn place(
    ctx: &mut Context<'_>,
    storey: ObjectId,
    family_type: ObjectId,
    (at, turn, offset): (P, f64, f64),
    [w, d]: [f64; 2],
    values: BTreeMap<String, Stored>,
) -> Result<ObjectId> {
    let (s, c) = turn.sin_cos();
    let component = Component {
        work_plane: None,
        id: storey,
        storey: Some(storey),
        name: String::new(),
        family_type,
        offset,
        origin: [
            at[0] - c * w / 2.0 + s * d / 2.0,
            at[1] - s * w / 2.0 - c * d / 2.0,
        ],
        rotation: turn,
        mirror: false,
        values,
    };
    create(ctx, COMPONENT, Some(storey), component.record())
}

/// The middle in plan and the turn of a thing of depth `d` with its back to the wall at `at`.
pub(crate) fn against(at: P, inward: P, d: f64) -> (P, f64) {
    let middle = [at[0] + inward[0] * d / 2.0, at[1] + inward[1] * d / 2.0];
    let turn = (-inward[1]).atan2(-inward[0]) - std::f64::consts::FRAC_PI_2;
    (middle, turn)
}

struct Maker {
    head: ObjectId,
    cabinet: ObjectId,
    system: ObjectId,
    tongue: String,
    pipes: usize,
}

impl Maker {
    fn new(ctx: &mut Context<'_>) -> Result<Self> {
        let library = load_library(
            ctx,
            LoadLibrary {
                category: None,
                families: vec![HEAD.to_owned(), CABINET.to_owned()],
            },
        )?;
        let of = |key: &str| {
            let family = library.families.iter().find(|f| f.key == key);
            let first = family.and_then(|f| f.types.first()).map(|t| t.id.0);
            first.ok_or_else(|| Error::new(codes::KIND_MISMATCH))
        };
        let (head, cabinet) = (of(HEAD)?, of(CABINET)?);
        let tongue = language(ctx);
        let there = spatial::objects(ctx.snapshot(), SYSTEM)
            .iter()
            .find(|o| System::of(o).is_some_and(|s| s.class == Class::Fire))
            .map(|o| o.id);
        let system = if let Some(id) = there {
            id
        } else {
            let owner = project(ctx.snapshot())?;
            let name = free_name(ctx.snapshot(), SYSTEM, None, |n| {
                defaults::system(&tongue, Class::Fire, n)
            });
            let values = vec![
                Some(Value::String(name)),
                Some(Value::Enum(Class::Fire.code())),
            ];
            create(ctx, SYSTEM, Some(owner), values)?
        };
        Ok(Self {
            head,
            cabinet,
            system,
            tongue,
            pipes: 0,
        })
    }

    fn pipe(&mut self, ctx: &mut Context<'_>, storey: ObjectId, path: Vec<[f64; 3]>) -> Result<()> {
        let run = Run {
            domain: Domain::Pipe,
            shape: Shape::Round,
            path,
            width: 0.025,
            height: 0.025,
            diameter: 0.025,
            insulation: 0.0,
            lining: 0.0,
            system: Some(self.system),
            run_type: None,
            hanger_spacing: 0.0,
            hanger_group: None,
        };
        let snapshot = ctx.txn()?.snapshot().clone();
        let name = free_name(&snapshot, RUN, Some(storey), |n| {
            defaults::run(&self.tongue, Domain::Pipe, n)
        });
        create(ctx, RUN, Some(storey), run.values(&name))?;
        self.pipes += 1;
        Ok(())
    }

    fn floor(
        &mut self,
        ctx: &mut Context<'_>,
        floor: &Floor,
        riser: P,
        turn: f64,
        hazard: Hazard,
    ) -> Result<()> {
        for (at, top) in &floor.heads {
            let [w, d, h] = HEAD_SIZE;
            let place = (*at, turn, top - h);
            let values = head_values(hazard);
            self::place(ctx, floor.storey, self.head, place, [w, d], values)?;
        }
        for (at, inward) in &floor.cabinets {
            let [w, d, _] = CABINET_SIZE;
            let (middle, turn) = against(*at, *inward, d);
            let place = (middle, turn, CABINET_HEIGHT);
            self::place(
                ctx,
                floor.storey,
                self.cabinet,
                place,
                [w, d],
                BTreeMap::new(),
            )?;
        }
        for path in paths(floor, riser, turn) {
            self.pipe(ctx, floor.storey, path)?;
        }
        Ok(())
    }
}

fn lay_out(ctx: &mut Context<'_>, p: LayOut) -> Result<LaidOut> {
    let snapshot = ctx.snapshot().clone();
    let rules = fire_water::of(&snapshot);
    if p.at.is_some_and(|at| !at.iter().all(|v| v.is_finite())) {
        return Err(Error::new(PARAMS_INVALID));
    }
    let asked: Option<Vec<ObjectId>> = p
        .storeys
        .as_ref()
        .map(|s| s.iter().map(|id| id.0).collect());
    let mut maker: Option<Maker> = None;
    let mut done = (0, 0);
    for building in spatial::buildings(&snapshot) {
        ctx.checkpoint()?;
        let floors: Vec<Floor> = spatial::storeys(&snapshot, building.id)
            .iter()
            .filter(|s| asked.as_ref().is_none_or(|a| a.contains(&s.storey.id)))
            .filter_map(|s| plan(&snapshot, s, &p, &rules))
            .collect();
        let (Some(low), Some(high)) = (floors.first(), floors.last()) else {
            continue;
        };
        let largest = floors
            .iter()
            .flat_map(|f| fire_water::rooms(&snapshot, f.storey))
            .max_by(|a, b| a.area().unwrap_or(0.0).total_cmp(&b.area().unwrap_or(0.0)));
        let turn = largest.map_or(0.0, |r| fire_water::longest_edge(&r.footprint.polygon));
        let there = p.at.is_none().then(|| riser_there(&snapshot)).flatten();
        let storeys: Vec<ObjectId> = floors.iter().map(|f| f.storey).collect();
        let riser = match (p.at, &there) {
            (Some(at), _) => at,
            (None, Some((at, _))) => *at,
            (None, None) => riser_place(&snapshot, &storeys)
                .ok_or_else(|| Error::new(codes::FIRE_WATER_NOTHING))?,
        };
        let maker = match &mut maker {
            Some(maker) => maker,
            none => none.insert(Maker::new(ctx)?),
        };
        // The riser from the floor of the lowest storey up to the highest pipes.
        let mut from = low.level;
        let to = high.level + high.pipes;
        if let Some((_, [bottom, top])) = there
            && bottom <= from + 0.5
        {
            from = top;
        }
        if to > from + 0.01 {
            let at = |z: f64| [riser[0], riser[1], z - low.level];
            maker.pipe(ctx, low.storey, vec![at(from), at(to)])?;
        }
        for floor in &floors {
            maker.floor(ctx, floor, riser, turn, rules.hazard)?;
            done.0 += floor.heads.len();
            done.1 += floor.cabinets.len();
        }
    }
    let Some(maker) = maker else {
        return Err(Error::new(codes::FIRE_WATER_NOTHING));
    };
    let made = ctx.txn()?.snapshot().clone();
    for row in sizing::size(&made, Some(maker.system), sizing::Method::Friction(None)) {
        if (row.size - row.new_size).abs() > 1.0e-9 {
            ctx.txn()?.modify(
                row.run,
                FieldPath::new(row.field),
                Some(length(row.new_size)),
            )?;
        }
    }
    ensure_valid(ctx)?;
    Ok(LaidOut {
        heads: done.0,
        cabinets: done.1,
        pipes: maker.pipes,
    })
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-fire-water-set-label",
    };
    let description = Msg {
        message_id: "ab-cmd-fire-water-set-description",
    };
    registry.register(CommandSpec::new(
        FIRE_WATER_SET,
        label.message_id,
        description.message_id,
        set,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-fire-water-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-fire-water-report-description",
    };
    registry.register(
        CommandSpec::new(
            FIRE_WATER_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: NoParams| Ok(report(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-fire-water-lay-out-label",
    };
    let description = Msg {
        message_id: "ab-cmd-fire-water-lay-out-description",
    };
    registry.register(CommandSpec::new(
        FIRE_WATER_LAY_OUT,
        label.message_id,
        description.message_id,
        lay_out,
    ))
}
