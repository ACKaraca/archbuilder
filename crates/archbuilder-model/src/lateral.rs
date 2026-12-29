//! Earthquake and wind on the building: the weight at each floor, the equivalent forces of a
//! design spectrum and of the wind, how far the floors move against each other, and what makes the
//! building irregular.
//!
//! The frame is that of [`crate::analytical`] with the concrete and bearing walls as upright
//! members in it and every floor stiff in its plane. The forces follow the equivalent static
//! method of the usual codes (spectrum by its short and one second values, a force of
//! mass by height, five percent eccentricity) and the wind the peak pressure of EN 1991-1-4.
//! The vibration modes of the same frame give the response of the spectrum ([`modes`]), and what
//! stands on the foundations their pressure on the ground ([`ground`]). Snow lies after
//! EN 1991-1-3.
//! It is a first check while designing and not the calculation of an engineer. Only [`Rules`]
//! are kept.

use std::f64::consts::TAU;

use arc_base::math::{Point3, Vector3};
use arc_base::{Limits, ObjectId, Tolerance};
use arc_doc::Snapshot;
use arc_geom::{BooleanOp, Region};
use serde::{Deserialize, Serialize};

use crate::analytical;
use crate::element_type::{self as et, TypeKind, WallType};
use crate::frame::{self, Frame, Member};
use crate::insert::Insert;
use crate::material::{Class, Library, Material};
use crate::profile::Material as Grade;
use crate::types::{self, COLUMN, DOOR, FLOOR, ROOF, STOREY, WALL, WINDOW, project};
use crate::wall::Wall;
use crate::{bodies, floor, phase, roof, spatial, structural};

pub mod ground;
pub mod modes;

/// The longest text the rules are kept as.
pub const MAX_BYTES: u64 = 1024;
/// The acceleration of gravity, in m/s².
const GRAVITY: f64 = 9.81;
/// The weight of a roof with its covering, in N/m² of plan.
const ROOF_WEIGHT: f64 = 1000.0;
/// The share of the snow that swings with the building.
const SNOW_SHARE: f64 = 0.3;
/// Slab tops closer than this are one floor, in meters.
const NEAR: f64 = 0.6;
/// The part of the width by which the mass may lie off its middle.
const ECCENTRICITY: f64 = 0.05;
/// The second period corner of the spectrum: from here on the displacement stays, in seconds.
const LONG: f64 = 6.0;
/// Pressure on the windward and suction on the leeward side together.
const WIND_SHAPE: f64 = 1.3;
/// The shares of the stiffness left in cracked concrete: columns, beams and walls.
const CRACKED: [f64; 3] = [0.7, 0.35, 0.5];
/// The stiffness of a floor in its plane, in N/m.
const STIFF: f64 = 1.0e11;
/// The bending stiffness of a floor out of its plane, in N m²: next to none, so that only beams
/// hold the heads of columns, and that of a strip of slab where columns stand on the slab alone.
const PLATE: [f64; 2] = [1.0e3, 2.0e7];

type P = [f64; 2];

/// What the check goes by.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// The design acceleration of the spectrum at short periods, in g.
    pub short: f64,
    /// The design acceleration of the spectrum at one second, in g.
    pub long: f64,
    /// How much the frame may yield: the behavior factor R.
    pub behavior: f64,
    /// The overstrength factor D.
    pub overstrength: f64,
    /// The importance factor I.
    pub importance: f64,
    /// The live load, in N/m².
    pub live: f64,
    /// The share of the live load that swings with the building.
    pub share: f64,
    /// Finishes and partitions on the slabs, in N/m².
    pub finishes: f64,
    /// The most a floor may move against the one below, as a share of the height between them.
    pub drift: f64,
    /// The basic wind speed, in m/s.
    pub wind: f64,
    /// The snow on the ground, in N/m².
    pub snow: f64,
    /// The pressure the ground takes from the standing loads, in N/m².
    pub bearing: f64,
    /// The same with an earthquake.
    pub bearing_quake: f64,
    /// The terrain: 0 open sea, 1 lakes, 2 open country, 3 suburbs, 4 city.
    pub terrain: u8,
    /// Whether concrete counts as cracked.
    pub cracked: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            short: 1.0,
            long: 0.35,
            behavior: 8.0,
            overstrength: 3.0,
            importance: 1.0,
            live: 2000.0,
            share: 0.3,
            finishes: 1500.0,
            drift: 0.016,
            wind: 28.0,
            snow: 750.0,
            bearing: 200_000.0,
            bearing_quake: 300_000.0,
            terrain: 3,
            cracked: true,
        }
    }
}

impl Rules {
    /// Whether the project can keep them.
    #[must_use]
    pub fn valid(&self) -> bool {
        [
            (self.short, 0.0, 4.0),
            (self.long, 0.0, 4.0),
            (self.behavior, 1.0, 10.0),
            (self.overstrength, 1.0, 5.0),
            (self.importance, 0.5, 2.0),
            (self.live, 0.0, 50_000.0),
            (self.share, 0.0, 1.0),
            (self.finishes, 0.0, 50_000.0),
            (self.drift, 0.001, 0.1),
            (self.wind, 0.0, 100.0),
            (self.snow, 0.0, 50_000.0),
            (self.bearing, 1_000.0, 1.0e8),
            (self.bearing_quake, 1_000.0, 1.0e8),
        ]
        .into_iter()
        .all(|(v, low, high)| (low..=high).contains(&v))
            && self.terrain <= 4
            && self.behavior >= self.overstrength * self.importance
    }

    /// The elastic acceleration at the period `t`, in g.
    fn spectrum(&self, t: f64) -> f64 {
        if self.short <= 0.0 {
            return 0.0;
        }
        let corner = self.long / self.short;
        let rise = 0.2 * corner;
        if t < rise {
            (0.4 + 0.6 * t / rise) * self.short
        } else if t <= corner {
            self.short
        } else if t <= LONG {
            self.long / t
        } else {
            self.long * LONG / (t * t)
        }
    }

    /// The part of the weight that pushes at the period `t`: the spectrum over what the yielding
    /// takes away, but not less than the least of the code.
    #[must_use]
    pub fn coefficient(&self, t: f64) -> f64 {
        self.reduced(t).max(0.04 * self.importance * self.short)
    }

    /// The spectrum at the period `t` over what the yielding takes away, in g.
    fn reduced(&self, t: f64) -> f64 {
        let corner = if self.short > 0.0 {
            self.long / self.short
        } else {
            0.0
        };
        let whole = self.behavior / self.importance;
        let less = if t < corner {
            self.overstrength + (whole - self.overstrength) * t / corner
        } else {
            whole
        };
        self.spectrum(t) / less
    }

    /// The peak pressure of the wind at the height `z` over the ground, in N/m².
    #[must_use]
    pub fn pressure(&self, z: f64) -> f64 {
        let (rough, least) = match self.terrain {
            0 => (0.003, 1.0),
            1 => (0.01, 1.0),
            2 => (0.05, 2.0),
            3 => (0.3, 5.0),
            _ => (1.0, 10.0),
        };
        let slowed: f64 = (z.max(least) / rough).ln();
        let speed = 0.19 * (rough / 0.05_f64).powf(0.07) * slowed * self.wind;
        (1.0 + 7.0 / slowed) * 0.5 * 1.25 * speed * speed
    }
}

/// The part of the snow on the ground that lies on a roof with the slope `rise` (its tangent).
#[must_use]
pub fn snow_shape(rise: f64) -> f64 {
    0.8 * ((60.0 - rise.atan().to_degrees()) / 30.0).clamp(0.0, 1.0)
}

/// The rules of the project; the usual ones when it has none.
#[must_use]
pub fn of(snapshot: &Snapshot) -> Rules {
    spatial::project(snapshot)
        .and_then(|p| serde_json::from_str(types::text(&p.values, project::LATERAL)?).ok())
        .filter(Rules::valid)
        .unwrap_or_default()
}

/// What makes a building irregular, or is too much.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finding {
    /// The floor turns: one side moves more than 1.2 times the mean.
    Torsion,
    /// The storey is softer than the next one.
    Soft,
    /// The storey has less column and wall area to take shear than the one above.
    Weak,
    /// More than a third of the floor is open.
    Open,
    /// The floor juts out or is cut in by more than a fifth both ways.
    Notched,
    /// Columns or walls begin on this floor with nothing under them.
    Hanging,
    /// The floor moves more than allowed against the one below.
    Drift,
}

impl Finding {
    /// The name in command results.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Torsion => "torsion",
            Self::Soft => "soft_storey",
            Self::Weak => "weak_storey",
            Self::Open => "openings",
            Self::Notched => "projections",
            Self::Hanging => "discontinuous",
            Self::Drift => "drift",
        }
    }
}

/// A floor of the building; pairs of values are along x and along y.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    /// The storey it is at.
    pub name: String,
    /// Its elevation.
    pub z: f64,
    /// The height from the level below.
    pub height: f64,
    /// The weight that swings with it, in newtons.
    pub weight: f64,
    /// The force of the earthquake, in newtons.
    pub quake: P,
    /// The force of the wind, in newtons.
    pub wind: P,
    /// The most it moves against the level below in an earthquake, over the height.
    pub drift: P,
    /// The same in the wind.
    pub sway: P,
    /// The most over the mean movement against the level below.
    pub torsion: P,
    /// What is wrong.
    pub findings: Vec<Finding>,
    /// The force that passes to the level below in the response of the modes, in newtons.
    pub shear: P,
    /// The most it moves against the level below in that response, over the height.
    pub swing: P,
    /// The columns and walls that begin here with nothing under them.
    pub hanging: Vec<ObjectId>,
}

/// The check of a building; pairs of values are along x and along y.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    /// The floors from the lowest.
    pub levels: Vec<Level>,
    /// The first period, in seconds.
    pub period: P,
    /// The force of the earthquake at the ground, in newtons.
    pub quake: P,
    /// The force of the wind at the ground, in newtons.
    pub wind: P,
    /// The walls that stand in the frame.
    pub walls: usize,
    /// The vibration modes from the slowest.
    pub modes: Vec<modes::Mode>,
    /// The force at the ground in the response of the modes, in newtons.
    pub response: P,
    /// What that response was multiplied by to reach the least of the code.
    pub raised: P,
    /// The snow on the roofs and the open floors, in newtons.
    pub snow: f64,
    /// The foundations and the ground under them.
    pub ground: Vec<ground::Bearing>,
}

impl Check {
    /// The weight that swings, in newtons.
    #[must_use]
    pub fn weight(&self) -> f64 {
        self.levels.iter().map(|l| l.weight).sum()
    }

    /// The modes from the slowest until 95 percent of the mass moves in them, both ways.
    #[must_use]
    pub fn main_modes(&self) -> &[modes::Mode] {
        let mut held = [0.0; 2];
        let enough = self.modes.iter().position(|m| {
            held = [held[0] + m.mass[0], held[1] + m.mass[1]];
            held.iter().all(|v| *v >= 0.95)
        });
        &self.modes[..enough.map_or(self.modes.len(), |k| k + 1)]
    }
}

/// A slab at a level.
struct Slab {
    level: usize,
    region: Region,
    outer: Vec<P>,
    /// The outer loop and those of its openings.
    loops: Vec<Vec<P>>,
    /// Its own weight and its finishes, in N/m².
    dead: f64,
}

/// A load that a floor, a roof or a wall puts down at a place of a level, in newtons.
#[derive(Debug, Clone, Copy)]
struct Load {
    at: P,
    level: usize,
    dead: f64,
    live: f64,
    snow: f64,
}

/// A wall that carries, as an upright member.
struct Pier {
    id: ObjectId,
    middle: P,
    along: P,
    length: f64,
    thickness: f64,
    modulus: f64,
    /// Bottom and top.
    z: P,
    /// The whole weight, in newtons.
    weight: f64,
}

/// A wall, as a pier when it carries.
struct Standing {
    pier: Option<Pier>,
    middle: P,
    weight: f64,
    z: P,
}

impl Pier {
    /// The bending stiffness along the wall of a stretch `height` high with the shear in it.
    fn stiffness(&self, height: f64) -> f64 {
        let bending = self.modulus * self.thickness * self.length.powi(3) / 12.0;
        let shear = self.modulus / 2.4 * self.thickness * self.length / 1.2;
        bending / (1.0 + 12.0 * bending / (shear * height * height).max(1.0))
    }
}

/// The class of the material `name`.
fn class(library: &Library, name: &str) -> Class {
    library
        .get(name)
        .map_or_else(|| Material::guess(name).class, |m| m.class)
}

fn density(library: &Library, name: &str) -> f64 {
    library
        .get(name)
        .map_or_else(|| Material::guess(name).density, |m| m.density)
}

/// What carries the building and what it weighs.
struct Building {
    /// The elevations of the floors over the base, from the lowest.
    levels: Vec<f64>,
    base: f64,
    slabs: Vec<Slab>,
    piers: Vec<Pier>,
    weights: Vec<f64>,
    loads: Vec<Load>,
    /// The walls that carry nothing and stand on the ground: their middle, bottom and weight.
    resting: Vec<(P, f64, f64)>,
}

/// The level of `levels` nearest to `z`.
fn nearest(levels: &[f64], z: f64) -> Option<usize> {
    (0..levels.len()).min_by(|a, b| (levels[*a] - z).abs().total_cmp(&(levels[*b] - z).abs()))
}

/// The level of `levels` at `z`, when one is.
fn level_at(levels: &[f64], z: f64) -> Option<usize> {
    nearest(levels, z).filter(|k| (levels[*k] - z).abs() < NEAR)
}

/// The walls of the building.
fn walls(snapshot: &Snapshot, library: &Library) -> Vec<Standing> {
    let inserts: Vec<(Option<ObjectId>, f64)> = [DOOR, WINDOW]
        .iter()
        .flat_map(|key| spatial::objects(snapshot, key))
        .filter_map(|o| Insert::of(snapshot, &o).map(|i| (o.header.owner, i.width)))
        .collect();
    spatial::objects(snapshot, WALL)
        .iter()
        .filter(|o| !phase::is_demolished(snapshot, o.id))
        .filter_map(|o| {
            let w = Wall::of(snapshot, o)?;
            let base = structural::level_of(snapshot, o)? + w.base_offset;
            let d = [w.end[0] - w.start[0], w.end[1] - w.start[1]];
            let length = d[0].hypot(d[1]);
            let ty = et::type_of(snapshot, TypeKind::Wall, &o.values)
                .and_then(|t| WallType::from_values(&t.values));
            let bears = ty.as_ref().is_some_and(|t| t.load_bearing);
            let layers = ty.map(|t| t.layers.layers).unwrap_or_default();
            let per_area: f64 = if layers.is_empty() {
                w.thickness * Material::guess("").density
            } else {
                layers
                    .iter()
                    .map(|l| l.thickness * density(library, &l.material))
                    .sum()
            };
            let of = |c: Class| -> f64 {
                layers
                    .iter()
                    .filter(|l| class(library, &l.material) == c)
                    .map(|l| l.thickness)
                    .sum()
            };
            let (concrete, masonry) = (of(Class::Concrete), of(Class::Masonry));
            let (thickness, modulus) = if concrete > 0.09 {
                (concrete, Grade::Concrete.elastic_modulus())
            } else if bears && masonry > 0.0 {
                (masonry, 4.0e9)
            } else {
                (0.0, 0.0)
            };
            // What the doors and windows leave of its length.
            let open: f64 = inserts
                .iter()
                .filter(|(host, _)| *host == Some(o.id))
                .map(|(_, width)| width)
                .sum();
            let left = length - open;
            let z = [base, base + w.height];
            let weight = per_area * length * w.height * GRAVITY;
            let middle = middle_of([w.start, w.end]);
            let pier =
                (thickness > 0.0 && left > 0.5 && !w.is_arc() && w.height > 1.5).then(|| Pier {
                    id: o.id,
                    middle,
                    along: d.map(|v| v / length),
                    length: left,
                    thickness,
                    modulus,
                    z,
                    weight,
                });
            Some(Standing {
                pier,
                middle,
                weight,
                z,
            })
        })
        .collect()
}

/// Reads the floors, the walls and the weights; `None` without a floor or anything upright.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn building(snapshot: &Snapshot, rules: &Rules, model: &analytical::Model) -> Option<Building> {
    let library = Library::of(snapshot);
    let walls = walls(snapshot, &library);
    let base = model
        .supports
        .iter()
        .filter_map(|s| model.nodes.get(s.node).map(|p| p.z))
        .chain(walls.iter().filter_map(|w| w.pier.as_ref().map(|p| p.z[0])))
        .fold(f64::MAX, f64::min);
    // Footings a little under the ground: the slab on the ground is no floor that sways.
    let base = if (-2.0..0.0).contains(&base) {
        0.0
    } else {
        base
    };
    let floors: Vec<(floor::Derived, Region)> = spatial::objects(snapshot, FLOOR)
        .iter()
        .filter(|o| !phase::is_demolished(snapshot, o.id))
        .filter_map(|o| floor::Derived::of(snapshot, o))
        .filter(|d| d.top > base + 1.0)
        .filter_map(|d| {
            let region = d.boundary.region().ok()?;
            Some((d, region))
        })
        .collect();
    let mut tops: Vec<f64> = floors.iter().map(|(d, _)| d.top).collect();
    // Under a roof without a slab the heads of the columns and walls are a level too.
    let heads = model
        .members
        .iter()
        .flat_map(|m| [m.a, m.b])
        .filter_map(|n| model.nodes.get(n).map(|p| p.z))
        .chain(walls.iter().filter_map(|w| w.pier.as_ref().map(|p| p.z[1])))
        .fold(f64::MIN, f64::max);
    if heads > tops.iter().copied().fold(base, f64::max) + 1.5 {
        tops.push(heads);
    }
    tops.sort_by(f64::total_cmp);
    let mut levels: Vec<f64> = Vec::new();
    for z in tops {
        if levels.last().is_none_or(|l| z - l >= NEAR) {
            levels.push(z);
        }
    }
    if levels.is_empty() || !base.is_finite() {
        return None;
    }
    let mut weights = vec![0.0; levels.len()];
    let mut add = |z: f64, weight: f64| {
        if let Some(slot) = nearest(&levels, z).and_then(|k| weights.get_mut(k)) {
            *slot += weight;
        }
    };
    let on_slab = rules.finishes + rules.share * rules.live;
    let mut slabs = Vec::with_capacity(floors.len());
    for (d, region) in floors {
        let own = d.floor.thickness * Grade::Concrete.density() * GRAVITY;
        add(d.top, bodies::area(&region) * (own + on_slab));
        let loops = d.boundary.flattened(0.05);
        slabs.push(Slab {
            level: nearest(&levels, d.top)?,
            region,
            outer: loops.first()?.clone(),
            loops,
            dead: own + rules.finishes,
        });
    }
    // Half of what stands between two floors hangs on each; the half at the base rests.
    for m in &model.members {
        if let (Some(a), Some(b)) = (model.nodes.get(m.a), model.nodes.get(m.b)) {
            let weight =
                m.section.properties().area * m.section.class.density() * GRAVITY * (b - a).norm()
                    / 2.0;
            for z in [a.z, b.z] {
                if z > base + NEAR {
                    add(z, weight);
                }
            }
        }
    }
    for w in &walls {
        for z in w.z {
            if z > base + NEAR {
                add(z, w.weight / 2.0);
            }
        }
    }
    let roofs: Vec<roof::Derived> = spatial::objects(snapshot, ROOF)
        .iter()
        .filter(|o| !phase::is_demolished(snapshot, o.id))
        .filter_map(|o| roof::Derived::of(snapshot, o).ok())
        .collect();
    for r in &roofs {
        add(r.surface.base, r.surface.plan_area() * ROOF_WEIGHT);
    }
    let mut loads = ground::loads(&levels, &slabs, &roofs, rules);
    for load in &loads {
        if let Some(slot) = weights.get_mut(load.level) {
            *slot += SNOW_SHARE * load.snow;
        }
    }
    // A wall that carries nothing loads the floor or the foundation it stands on.
    let mut resting = Vec::new();
    for w in walls.iter().filter(|w| w.pier.is_none()) {
        match level_at(&levels, w.z[0]) {
            Some(level) => loads.push(Load {
                at: w.middle,
                level,
                dead: w.weight,
                live: 0.0,
                snow: 0.0,
            }),
            None => resting.push((w.middle, w.z[0], w.weight)),
        }
    }
    Some(Building {
        piers: walls.into_iter().filter_map(|w| w.pier).collect(),
        loads,
        resting,
        levels,
        base,
        slabs,
        weights,
    })
}

/// The frame with its walls and stiff floors.
struct Swaying {
    frame: Frame,
    /// The node each floor's forces act on.
    masters: Vec<usize>,
    /// The nodes held by each floor.
    held: Vec<Vec<usize>>,
}

/// The middle and the least and greatest corner of a level: of its slabs, else of its nodes.
fn extent(b: &Building, level: usize, nodes: &[Point3], held: &[usize]) -> (P, [P; 2]) {
    let mut points: Vec<P> = Vec::new();
    let (mut whole, mut at) = (0.0, [0.0, 0.0]);
    for slab in b.slabs.iter().filter(|s| s.level == level) {
        points.extend(&slab.outer);
        let area = crate::floor::signed_area(&slab.outer);
        let n = slab.outer.len();
        for k in 0..n {
            let (p, q) = (slab.outer[k], slab.outer[(k + 1) % n]);
            let part = (p[0] * q[1] - q[0] * p[1]) / 6.0 * area.signum();
            at = [at[0] + part * (p[0] + q[0]), at[1] + part * (p[1] + q[1])];
        }
        whole += area.abs();
    }
    if points.is_empty() {
        points = held.iter().map(|n| [nodes[*n].x, nodes[*n].y]).collect();
    }
    let bounds = points
        .iter()
        .fold([[f64::MAX; 2], [f64::MIN; 2]], |[lo, hi], p| {
            [
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            ]
        });
    let middle = if whole > 0.01 {
        at.map(|v| v / whole)
    } else {
        [0, 1].map(|i| f64::midpoint(bounds[0][i], bounds[1][i]))
    };
    (middle, bounds)
}

/// Builds the frame that sways: columns, beams and walls, held together floor by floor.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn swaying(snapshot: &Snapshot, b: &Building, rules: &Rules) -> Option<Swaying> {
    let (model, mut frame, _) = analytical::frame(snapshot, None, None);
    frame.forces.clear();
    let cracked = |k: usize, class: Grade| {
        if rules.cracked && class == Grade::Concrete {
            CRACKED[k]
        } else {
            1.0
        }
    };
    for (element, m) in model.members.iter().zip(&mut frame.members) {
        m.load = Vector3::zeros();
        let axis = frame.nodes.get(m.b)? - frame.nodes.get(m.a)?;
        let upright = axis.z.abs() > 0.7 * axis.norm();
        let left = cracked(usize::from(!upright), element.section.class);
        m.ei_depth *= left;
        m.ei_width *= left;
    }
    // What rests on a floor or a wall higher up is held by the floor, not by the ground.
    let nodes = &frame.nodes;
    let mut plates = vec![PLATE[0]; b.levels.len()];
    frame.supports.retain(|(n, held)| {
        let level = nodes.get(*n).and_then(|p| level_at(&b.levels, p.z));
        if let Some(plate) = level.and_then(|k| plates.get_mut(k)).filter(|_| *held == 6) {
            *plate = PLATE[1];
        }
        level.is_none()
    });
    for pier in &b.piers {
        let snap = |z: f64| level_at(&b.levels, z).map_or(z, |k| b.levels[k]);
        let (low, high) = (snap(pier.z[0]), snap(pier.z[1]));
        let mut stops = vec![low];
        stops.extend(
            b.levels
                .iter()
                .copied()
                .filter(|z| *z > low + NEAR && *z < high - NEAR),
        );
        stops.push(high);
        let mut last: Option<usize> = None;
        for z in stops {
            let p = Point3::new(pier.middle[0], pier.middle[1], z);
            let found = frame
                .nodes
                .iter()
                .position(|q| (p - q).norm() < analytical::TOLERANCE);
            let node = found.unwrap_or_else(|| {
                frame.nodes.push(p);
                frame.nodes.len() - 1
            });
            if let Some(from) = last {
                let left = if pier.modulus > 1.0e10 && rules.cracked {
                    CRACKED[2]
                } else {
                    1.0
                };
                let height = (z - frame.nodes[from].z).max(0.1);
                let weak = pier.modulus * pier.length * pier.thickness.powi(3) / 12.0;
                frame.members.push(Member {
                    a: from,
                    b: node,
                    across: Vector3::new(pier.along[0], pier.along[1], 0.0),
                    ea: pier.modulus * pier.length * pier.thickness,
                    ei_depth: weak * left,
                    ei_width: pier.stiffness(height) * left,
                    gj: pier.modulus / 2.4 * pier.length * pier.thickness.powi(3) / 3.0 * left,
                    load: Vector3::zeros(),
                });
            } else if level_at(&b.levels, z).is_none()
                && !frame.supports.iter().any(|s| s.0 == node)
            {
                frame.supports.push((node, 6));
            }
            last = Some(node);
        }
    }
    let count = frame.nodes.len();
    let mut out = Swaying {
        masters: Vec::with_capacity(b.levels.len()),
        held: Vec::with_capacity(b.levels.len()),
        frame,
    };
    for (k, plate) in plates.into_iter().enumerate() {
        let held: Vec<usize> = (0..count)
            .filter(|n| level_at(&b.levels, out.frame.nodes[*n].z) == Some(k))
            .collect();
        if held.is_empty() {
            return None;
        }
        let (mut at, _) = extent(b, k, &out.frame.nodes, &held);
        // A link has a length.
        while held
            .iter()
            .any(|n| (out.frame.nodes[*n].x - at[0]).hypot(out.frame.nodes[*n].y - at[1]) < 0.1)
        {
            at = [at[0] + 0.13, at[1] + 0.17];
        }
        // Level with what it holds: a slanted link would hold it up and down too.
        let mut heights: Vec<f64> = held.iter().map(|n| out.frame.nodes[*n].z).collect();
        heights.sort_by(f64::total_cmp);
        let z = heights[heights.len() / 2];
        let master = out.frame.nodes.len();
        out.frame.nodes.push(Point3::new(at[0], at[1], z));
        for n in &held {
            let d = out.frame.nodes[*n] - out.frame.nodes[master];
            let l = d.norm();
            out.frame.members.push(Member {
                a: master,
                b: *n,
                across: Vector3::new(-d.y, d.x, 0.0),
                ea: STIFF * l,
                ei_depth: plate,
                ei_width: STIFF * l.powi(3) / 12.0,
                gj: plate,
                load: Vector3::zeros(),
            });
        }
        out.masters.push(master);
        out.held.push(held);
    }
    Some(out)
}

/// How a floor moves in its plane: the middle and the turn about it.
#[derive(Debug, Clone, Copy, Default)]
struct Motion {
    at: P,
    moved: P,
    turn: f64,
}

impl Motion {
    fn of(&self, p: P) -> P {
        [
            self.moved[0] - self.turn * (p[1] - self.at[1]),
            self.moved[1] + self.turn * (p[0] - self.at[0]),
        ]
    }

    fn with(&self, other: &Self, times: f64) -> Self {
        Self {
            at: self.at,
            moved: [0, 1].map(|i| self.moved[i] + times * other.moved[i]),
            turn: self.turn + times * other.turn,
        }
    }

    fn scaled(&self, by: f64) -> Self {
        Self {
            at: self.at,
            moved: self.moved.map(|v| v * by),
            turn: self.turn * by,
        }
    }
}

impl Swaying {
    /// The forces on the nodes of `push` on each floor and `twist` about each.
    fn forces(&self, push: &[P], twist: &[f64]) -> Option<Vec<(usize, Vector3)>> {
        let mut out = Vec::new();
        for ((master, held), (f, m)) in self
            .masters
            .iter()
            .zip(&self.held)
            .zip(push.iter().zip(twist))
        {
            if *f != [0.0; 2] {
                out.push((*master, Vector3::new(f[0], f[1], 0.0)));
            }
            if *m == 0.0 {
                continue;
            }
            // A pair of forces at the middle and the farthest node held.
            let c = self.frame.nodes[*master];
            let reach = |n: usize| (self.frame.nodes[n].x - c.x).hypot(self.frame.nodes[n].y - c.y);
            let far = held
                .iter()
                .copied()
                .max_by(|a, b| reach(*a).total_cmp(&reach(*b)))?;
            let r = reach(far);
            let d = self.frame.nodes[far] - c;
            let f = Vector3::new(-d.y, d.x, 0.0) * (m / (r * r));
            out.push((far, f));
            out.push((*master, -f));
        }
        Some(out)
    }

    /// How every floor moves under a force of one along x, along y and a moment of one on each
    /// floor in turn, so that any load is a sum of them.
    fn answers(&self) -> Option<Answers> {
        let n = self.masters.len();
        let cases: Option<Vec<_>> = (0..3 * n)
            .map(|c| {
                let (mut push, mut twist) = (vec![[0.0; 2]; n], vec![0.0; n]);
                match c % 3 {
                    2 => twist[c / 3] = 1.0,
                    axis => push[c / 3][axis] = 1.0,
                }
                self.forces(&push, &twist)
            })
            .collect();
        let asked: Vec<usize> = self
            .masters
            .iter()
            .zip(&self.held)
            .flat_map(|(m, held)| std::iter::once(*m).chain(held.iter().copied()))
            .collect();
        let moved = frame::displacements(&self.frame, &cases?, &asked)?;
        let out: Vec<Vec<Motion>> = moved.iter().map(|u| self.read(u)).collect();
        out.iter()
            .flatten()
            .all(|m| {
                m.moved
                    .iter()
                    .chain([&m.turn])
                    .all(|v| v.is_finite() && v.abs() < 1.0e-3)
            })
            .then_some(Answers(out))
    }

    /// The motion of each floor from the displacements of its middle and the nodes it holds.
    fn read(&self, moved: &[Vector3]) -> Vec<Motion> {
        let mut rest = moved.iter();
        self.masters
            .iter()
            .zip(&self.held)
            .map(|(master, held)| {
                let c = self.frame.nodes[*master];
                let u = rest.next().copied().unwrap_or_default();
                let (mut turned, mut whole) = (0.0, 0.0);
                for (n, v) in held.iter().zip(rest.by_ref().take(held.len())) {
                    let (d, v) = (self.frame.nodes[*n] - c, v - u);
                    turned += d.x * v.y - d.y * v.x;
                    whole += d.x * d.x + d.y * d.y;
                }
                Motion {
                    at: [c.x, c.y],
                    moved: [u.x, u.y],
                    turn: turned / whole.max(1.0e-9),
                }
            })
            .collect()
    }
}

/// The motions of the floors under one unit of load each: along x, along y and about each floor.
struct Answers(Vec<Vec<Motion>>);

impl Answers {
    /// The motion of every floor under `push` on each and `twist` about each.
    fn motions(&self, push: &[P], twist: &[f64]) -> Vec<Motion> {
        let mut out: Vec<Motion> = self.0[0].iter().map(|m| m.scaled(0.0)).collect();
        for (k, (f, m)) in push.iter().zip(twist).enumerate() {
            for (case, by) in self.0[3 * k..].iter().zip([f[0], f[1], *m]) {
                if by != 0.0 {
                    for (sum, one) in out.iter_mut().zip(case) {
                        *sum = sum.with(one, by);
                    }
                }
            }
        }
        out
    }
}

/// The most the floors move against those below along `axis`, over the height, and the most over
/// the mean.
fn drifts(motions: &[Motion], bounds: &[[P; 2]], heights: &[f64], axis: usize) -> Vec<P> {
    (0..motions.len())
        .map(|k| {
            let [lo, hi] = bounds[k];
            let corners = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]].map(|p| {
                let below = if k == 0 {
                    0.0
                } else {
                    motions[k - 1].of(p)[axis]
                };
                motions[k].of(p)[axis] - below
            });
            let most = corners.iter().copied().fold(f64::MIN, f64::max);
            let least = corners.iter().copied().fold(f64::MAX, f64::min);
            let mean = f64::midpoint(most, least).abs();
            let most = most.abs().max(least.abs());
            [
                most / heights[k],
                if mean > 1.0e-12 { most / mean } else { 1.0 },
            ]
        })
        .collect()
}

/// The area of the columns and walls that take shear along x and along y between each level and
/// the one below.
fn shear_areas(snapshot: &Snapshot, b: &Building) -> Vec<P> {
    let mut out = vec![[0.0, 0.0]; b.levels.len()];
    let mut add = |z: P, area: P| {
        for (k, slot) in out.iter_mut().enumerate() {
            let low = if k == 0 { b.base } else { b.levels[k - 1] };
            let middle = f64::midpoint(low, b.levels[k]);
            if z[0] < middle && z[1] > middle {
                *slot = [slot[0] + area[0], slot[1] + area[1]];
            }
        }
    };
    for object in spatial::objects(snapshot, COLUMN) {
        if let Some(body) = structural::body(snapshot, &object)
            && !phase::is_demolished(snapshot, object.id)
        {
            let area = body.section.properties().area;
            add([body.frame.0.z, body.frame.1.z], [area, area]);
        }
    }
    for p in &b.piers {
        let area = p.length * p.thickness * p.modulus / Grade::Concrete.elastic_modulus();
        add(p.z, p.along.map(|v| area * v.abs()));
    }
    out
}

/// A column or a wall that carries.
struct Upright {
    id: ObjectId,
    ends: [P; 2],
    z: P,
    weight: f64,
}

/// The columns and the walls that carry.
fn uprights(snapshot: &Snapshot, b: &Building) -> Vec<Upright> {
    let columns = spatial::objects(snapshot, COLUMN);
    let columns = columns
        .iter()
        .filter(|o| !phase::is_demolished(snapshot, o.id))
        .filter_map(|o| {
            let body = structural::body(snapshot, o)?;
            let (from, to, _) = body.frame;
            let heavy = body.section.properties().area * body.section.class.density() * GRAVITY;
            Some(Upright {
                id: o.id,
                ends: [[from.x, from.y]; 2],
                z: [from.z, to.z],
                weight: heavy * (to - from).norm(),
            })
        });
    let walls = b.piers.iter().map(|p| {
        let half = p.along.map(|v| v * p.length / 2.0);
        Upright {
            id: p.id,
            ends: [
                [p.middle[0] - half[0], p.middle[1] - half[1]],
                [p.middle[0] + half[0], p.middle[1] + half[1]],
            ],
            z: p.z,
            weight: p.weight,
        }
    });
    columns.chain(walls).collect()
}

/// How far `p` is from the line between `a` and `z`.
fn away(p: P, [a, z]: [P; 2]) -> f64 {
    let d = [z[0] - a[0], z[1] - a[1]];
    let whole = d[0] * d[0] + d[1] * d[1];
    let t = if whole > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / whole).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * d[0]).hypot(p[1] - a[1] - t * d[1])
}

/// The columns and walls that begin on each level over the base with nothing upright under them.
fn hanging(snapshot: &Snapshot, b: &Building) -> Vec<Vec<ObjectId>> {
    let all = uprights(snapshot, b);
    let near = |p: P, ends: [P; 2]| away(p, ends) < 0.4;
    let mut out = vec![Vec::new(); b.levels.len()];
    for u in &all {
        let Some(k) = level_at(&b.levels, u.z[0]) else {
            continue;
        };
        let middle = middle_of(u.ends);
        let carried = all.iter().any(|v| {
            v.id != u.id
                && v.z[0] < u.z[0] - 1.0
                && (v.z[1] > u.z[0] - NEAR)
                && (near(middle, v.ends) || near(middle_of(v.ends), u.ends))
        });
        if !carried {
            out[k].push(u.id);
        }
    }
    out
}

fn middle_of(ends: [P; 2]) -> P {
    [0, 1].map(|i| f64::midpoint(ends[0][i], ends[1][i]))
}

/// Whether the slabs of level `k` are open by more than a third, and notched.
fn plan(b: &Building, k: usize) -> (bool, bool) {
    let (tolerance, limits) = (&Tolerance::DEFAULT, &Limits::DEFAULT);
    let of = || b.slabs.iter().filter(move |s| s.level == k);
    let whole: f64 = of()
        .map(|s| crate::floor::signed_area(&s.outer).abs())
        .sum();
    let left: f64 = of().map(|s| bodies::area(&s.region)).sum();
    let open = whole > 0.0 && left < whole * 2.0 / 3.0;
    let mut all: Option<Region> = None;
    for region in of().filter_map(|s| bodies::region(&s.outer)) {
        all = match all {
            None => Some(region),
            Some(a) => arc_geom::boolean(&a, &region, BooleanOp::Union, tolerance, limits)
                .unwrap_or(Some(a)),
        };
    }
    let box_of = |points: &[P]| {
        points
            .iter()
            .fold([[f64::MAX; 2], [f64::MIN; 2]], |[lo, hi], p| {
                [
                    [lo[0].min(p[0]), lo[1].min(p[1])],
                    [hi[0].max(p[0]), hi[1].max(p[1])],
                ]
            })
    };
    let points: Vec<P> = of().flat_map(|s| s.outer.iter().copied()).collect();
    let [lo, hi] = box_of(&points);
    let size = [hi[0] - lo[0], hi[1] - lo[1]];
    let notched = all.is_some_and(|all| {
        bodies::region(&[lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]])
            .and_then(|r| {
                arc_geom::boolean(&r, &all, BooleanOp::Difference, tolerance, limits).ok()?
            })
            .and_then(|rest| floor::Boundary::of_region(&rest))
            .is_some_and(|rest| {
                rest.flattened(0.05).iter().any(|l| {
                    let [a, z] = box_of(l);
                    z[0] - a[0] > 0.2 * size[0] && z[1] - a[1] > 0.2 * size[1]
                })
            })
    });
    (open, notched)
}

/// The forces of the wind on each level, along x and along y.
fn wind(b: &Building, rules: &Rules, bounds: &[[P; 2]]) -> Vec<P> {
    let n = b.levels.len();
    (0..n)
        .map(|k| {
            let low = if k == 0 { b.base } else { b.levels[k - 1] };
            let from = f64::midpoint(low, b.levels[k]).max(0.0);
            let to = b
                .levels
                .get(k + 1)
                .map_or(b.levels[k], |z| f64::midpoint(b.levels[k], *z))
                .max(0.0);
            let force = rules.pressure(b.levels[k]) * WIND_SHAPE * (to - from).max(0.0);
            let [lo, hi] = bounds[k];
            [force * (hi[1] - lo[1]), force * (hi[0] - lo[0])]
        })
        .collect()
}

/// Checks the building; `None` when it has no floor on columns or walls, or its frame is too
/// large or cannot stand.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
#[must_use]
pub fn check(snapshot: &Snapshot) -> Option<Check> {
    let rules = of(snapshot);
    let b = building(snapshot, &rules, &analytical::model(snapshot))?;
    let s = swaying(snapshot, &b, &rules)?;
    let answers = s.answers()?;
    let n = b.levels.len();
    let bounds: Vec<[P; 2]> = (0..n)
        .map(|k| extent(&b, k, &s.frame.nodes, &s.held[k]).1)
        .collect();
    let heights: Vec<f64> = (0..n)
        .map(|k| b.levels[k] - if k == 0 { b.base } else { b.levels[k - 1] })
        .collect();
    let weight: f64 = b.weights.iter().sum();
    let moment: f64 = b
        .weights
        .iter()
        .zip(&b.levels)
        .map(|(w, z)| w * (z - b.base))
        .sum();
    if weight <= 0.0 || moment <= 0.0 {
        return None;
    }
    // The part of the force at the ground on each floor.
    #[expect(clippy::cast_precision_loss, reason = "a number of storeys")]
    let top = (0.0075 * n as f64).min(0.25);
    let parts: Vec<f64> = (0..n)
        .map(|k| {
            (1.0 - top) * b.weights[k] * (b.levels[k] - b.base) / moment
                + if k + 1 == n { top } else { 0.0 }
        })
        .collect();
    let blown = wind(&b, &rules, &bounds);
    let mut levels: Vec<Level> = (0..n)
        .map(|k| Level {
            name: name_at(snapshot, b.levels[k]),
            z: b.levels[k],
            height: heights[k],
            weight: b.weights[k],
            quake: [0.0; 2],
            wind: blown[k],
            drift: [0.0; 2],
            sway: [0.0; 2],
            torsion: [1.0; 2],
            findings: Vec::new(),
            shear: [0.0; 2],
            swing: [0.0; 2],
            hanging: Vec::new(),
        })
        .collect();
    let (mut period, mut quake) = ([0.0; 2], [0.0; 2]);
    let still = vec![0.0; n];
    for axis in 0..2 {
        let along = |f: f64| if axis == 0 { [f, 0.0] } else { [0.0, f] };
        // As if the whole weight pushed, then scaled.
        let push: Vec<P> = parts.iter().map(|p| along(p * weight)).collect();
        let twist: Vec<f64> = (0..n)
            .map(|k| {
                let [lo, hi] = bounds[k];
                parts[k] * weight * ECCENTRICITY * (hi[1 - axis] - lo[1 - axis])
            })
            .collect();
        let straight = answers.motions(&push, &still);
        let turned = answers.motions(&vec![[0.0; 2]; n], &twist);
        let (mut kinetic, mut work) = (0.0, 0.0);
        for k in 0..n {
            let u = straight[k].moved[axis];
            kinetic += b.weights[k] / GRAVITY * u * u;
            work += parts[k] * weight * u;
        }
        period[axis] = TAU * (kinetic / work.max(1.0e-9)).max(0.0).sqrt();
        let share = rules.coefficient(period[axis]);
        quake[axis] = share * weight;
        let grown = share * rules.behavior / rules.importance;
        for side in [1.0, -1.0] {
            let motions: Vec<Motion> = straight
                .iter()
                .zip(&turned)
                .map(|(a, t)| a.with(t, side).scaled(grown))
                .collect();
            let found = drifts(&motions, &bounds, &heights, axis);
            for (level, [drift, torsion]) in levels.iter_mut().zip(found) {
                level.drift[axis] = level.drift[axis].max(drift);
                level.torsion[axis] = level.torsion[axis].max(torsion);
            }
        }
        for (level, part) in levels.iter_mut().zip(&parts) {
            level.quake[axis] = part * quake[axis];
        }
        let push: Vec<P> = blown.iter().map(|f| along(f[axis])).collect();
        let motions = answers.motions(&push, &still);
        let found = drifts(&motions, &bounds, &heights, axis);
        for (level, [sway, _]) in levels.iter_mut().zip(found) {
            level.sway[axis] = sway;
        }
    }
    judge(snapshot, &b, &rules, &mut levels);
    let found = modes::of(&answers, &b.weights, &bounds);
    let (response, raised) = modes::respond(&found, &rules, quake, &bounds, &mut levels);
    let pushes: Vec<P> = levels.iter().map(|l| l.quake).collect();
    let ground = ground::check(snapshot, &b, &s, &rules, &pushes);
    Some(Check {
        modes: found.into_iter().map(|f| f.mode).collect(),
        response,
        raised,
        snow: b.loads.iter().map(|l| l.snow).sum(),
        ground,
        period,
        quake,
        wind: [0, 1].map(|i| blown.iter().map(|f| f[i]).sum()),
        walls: b.piers.len(),
        levels,
    })
}

/// Writes down what is wrong with each level.
fn judge(snapshot: &Snapshot, b: &Building, rules: &Rules, levels: &mut [Level]) {
    let areas = shear_areas(snapshot, b);
    let mut loose = hanging(snapshot, b);
    let drifts: Vec<P> = levels.iter().map(|l| l.drift).collect();
    let n = levels.len();
    for (k, level) in levels.iter_mut().enumerate() {
        let mut told = |yes: bool, what: Finding| {
            if yes {
                level.findings.push(what);
            }
        };
        let either = |f: &dyn Fn(usize) -> bool| f(0) || f(1);
        told(either(&|i| drifts[k][i] > rules.drift), Finding::Drift);
        told(either(&|i| level.torsion[i] > 1.2), Finding::Torsion);
        // The top storey is not held against one above it.
        let softer = |i: usize| {
            [k.checked_sub(1), (k + 1 < n).then_some(k + 1)]
                .into_iter()
                .flatten()
                .any(|j| drifts[j][i] > 1.0e-7 && drifts[k][i] > 2.0 * drifts[j][i])
        };
        told(either(&softer), Finding::Soft);
        told(
            k + 1 < n && either(&|i| areas[k][i] < 0.8 * areas[k + 1][i]),
            Finding::Weak,
        );
        let (open, notched) = plan(b, k);
        told(open, Finding::Open);
        told(notched, Finding::Notched);
        let loose = std::mem::take(&mut loose[k]);
        told(!loose.is_empty(), Finding::Hanging);
        level.hanging = loose;
    }
}

/// The name of the storey at the elevation `z`; empty when none is near.
fn name_at(snapshot: &Snapshot, z: f64) -> String {
    spatial::objects(snapshot, STOREY)
        .iter()
        .map(|s| (spatial::storey_elevation(snapshot, s), s))
        .filter(|(e, _)| (e - z).abs() < NEAR)
        .min_by(|a, b| (a.0 - z).abs().total_cmp(&(b.0 - z).abs()))
        .and_then(|(_, s)| types::text(&s.values, 0).map(str::to_owned))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spectrum_and_the_wind_follow_the_published_formulas() {
        let rules = Rules {
            terrain: 2,
            ..Rules::default()
        };
        // On the plateau from 0.07 s to 0.35 s, then as one over the period.
        assert!((rules.spectrum(0.2) - 1.0).abs() < 1.0e-9);
        assert!((rules.spectrum(0.7) - 0.5).abs() < 1.0e-9);
        assert!((rules.spectrum(0.0) - 0.4).abs() < 1.0e-9);
        assert!((rules.coefficient(0.7) - 0.0625).abs() < 1.0e-9);
        // The least of the code holds from 1.1 s on.
        assert!((rules.coefficient(3.0) - 0.04).abs() < 1.0e-9);
        // EN 1991-1-4, open country, 28 m/s at 10 m: 1.15 kN/m².
        assert!((rules.pressure(10.0) - 1152.0).abs() < 3.0);
    }
}
