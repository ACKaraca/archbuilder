//! What else a concrete frame is checked for beside its steel: slabs that a column could punch
//! through, columns that could buckle, columns weaker than the beams that meet them, and whether
//! the concrete is thick enough and covers its bars deep enough in a fire. By EN 1992-1-1 and the
//! tables of EN 1992-1-2; nothing of it is stored, and it does not replace the design of an
//! engineer.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_base::math::Vector3;
use arc_doc::{Object, Snapshot};

use crate::analytical;
use crate::frame_diagram::Solved;
use crate::profile::{Section, Shape};
use crate::rebar::{self, BarLayout, MeshFace, Rebar};
use crate::rebar_check::{
    CONCRETE_WEIGHT, STEEL_MODULUS, Sets, Strengths, column_bars, concrete_section, halves, mesh,
    moment_with, sets_of,
};
use crate::types::{self, BEAM, COLUMN, FLOOR, WALL};
use crate::{floor, spatial, structural};

/// The creep that counts for the bending of a slender column.
const CREEP: f64 = 1.5;
/// The places of a slab that are tried for the column nearest to them, at most.
const MOST_PLACES: f64 = 20_000.0;

/// What the proofs are made with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// The load on a slab beside its own weight, already multiplied for the design, in Pa.
    pub slab_load: f64,
    /// The length a column buckles over, as a part of its free length.
    pub buckling: f64,
    /// How much stronger the columns of a joint are to be than its beams.
    pub joint: f64,
    /// The minutes the concrete is to stand in a fire: one of [`FIRE`]; 0 for no proof.
    pub fire: u16,
}

/// The minutes the tables have.
pub const FIRE: [u16; 5] = [30, 60, 90, 120, 180];

impl Default for Options {
    fn default() -> Self {
        Self {
            slab_load: 6_000.0,
            buckling: 1.0,
            joint: 1.2,
            fire: 60,
        }
    }
}

/// What is proved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The shear stress in the slab around a column, in Pa.
    Punching,
    /// The slenderness of a column that does not have to be checked for buckling.
    Slender,
    /// The part of the strength of a slender column its bending with the buckling uses.
    Buckling,
    /// The moments of the columns of a joint as a part of those of its beams.
    Joint,
    /// The least size of an element in a fire, in meters.
    FireSize,
    /// The depth of the middle of the bars below the surface in a fire, in meters.
    FireDepth,
}

impl Kind {
    /// The stable name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Punching => "punching",
            Self::Slender => "slender",
            Self::Buckling => "buckling",
            Self::Joint => "joint",
            Self::FireSize => "fire_size",
            Self::FireDepth => "fire_depth",
        }
    }

    /// Whether the value is to be at least the limit; else at most.
    #[must_use]
    pub const fn at_least(self) -> bool {
        matches!(self, Self::Joint | Self::FireSize | Self::FireDepth)
    }
}

/// One proof of one element.
#[derive(Debug, Clone, PartialEq)]
pub struct Proof {
    /// The element.
    pub host: ObjectId,
    /// Its name.
    pub name: String,
    /// What is proved.
    pub kind: Kind,
    /// What there is.
    pub value: f64,
    /// What it is held against.
    pub limit: f64,
    /// Whether it holds.
    pub holds: bool,
}

fn proof(host: &Object, kind: Kind, value: f64, limit: f64) -> Proof {
    // A tenth of a percent is no lack.
    let holds = if kind.at_least() {
        value >= limit * 0.999
    } else {
        value <= limit * 1.001
    };
    Proof {
        host: host.id,
        name: types::text(&host.values, 0).unwrap_or_default().to_owned(),
        kind,
        value,
        limit,
        holds,
    }
}

/// The proofs of the concrete elements, those that do not hold first. `frame` gives the forces;
/// without them no column is checked for buckling.
#[must_use]
pub fn check(snapshot: &Snapshot, frame: Option<&Solved>, options: &Options) -> Vec<Proof> {
    let sets = sets_of(snapshot);
    let mut out = punching(snapshot, &sets, options);
    if let Some(frame) = frame {
        out.extend(buckling(snapshot, &sets, frame, options));
    }
    out.extend(joints(snapshot, &sets, frame, options));
    out.extend(fire(snapshot, &sets, options.fire));
    out.sort_by(|a, b| {
        (a.holds.cmp(&b.holds))
            .then(a.kind.cmp(&b.kind))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn own(sets: &BTreeMap<ObjectId, Sets>, host: ObjectId) -> &[(Rebar, std::sync::Arc<Object>)] {
    sets.get(&host).map_or(&[][..], Vec::as_slice)
}

fn along(sets: &[(Rebar, std::sync::Arc<Object>)]) -> Vec<&Rebar> {
    (sets.iter().map(|(s, _)| s))
        .filter(|s| s.layout == BarLayout::Longitudinal)
        .collect()
}

/// A column under a slab: its middle and the half sizes of what presses into the slab, in its own
/// directions.
struct Head {
    at: [f64; 2],
    turn: f64,
    half: [f64; 2],
    round: bool,
}

impl Head {
    /// The line `far` outside the column, as points with the same length of line each, and that
    /// length.
    fn around(&self, far: f64) -> (Vec<[f64; 2]>, f64) {
        const STEP: f64 = 0.02;
        let tau = std::f64::consts::TAU;
        let mut own: Vec<[f64; 2]> = Vec::new();
        // Four straight sides and a quarter of a circle at each corner.
        let half = if self.round { [0.0; 2] } else { self.half };
        let radius = if self.round { self.half[0] + far } else { far };
        for quarter in 0..4_u8 {
            let turn = tau / 4.0 * f64::from(quarter);
            let (sin, cos) = turn.sin_cos();
            let (reach, side) = if quarter % 2 == 0 {
                (half[0], half[1])
            } else {
                (half[1], half[0])
            };
            let mut push =
                |p: [f64; 2]| own.push([p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos]);
            let mut t = STEP / 2.0 - side;
            while t < side {
                push([reach + radius, t]);
                t += STEP;
            }
            let mut arc = STEP / 2.0;
            while arc < radius * tau / 4.0 {
                let (s, c) = (arc / radius).sin_cos();
                push([reach + radius * c, side + radius * s]);
                arc += STEP;
            }
        }
        let (sin, cos) = self.turn.sin_cos();
        for p in &mut own {
            *p = [
                self.at[0] + p[0] * cos - p[1] * sin,
                self.at[1] + p[0] * sin + p[1] * cos,
            ];
        }
        (own, STEP)
    }
}

/// The columns that end under the slab from `under` to `top` with no beam between, and the plan
/// lines of the walls that carry it.
fn heads(
    snapshot: &Snapshot,
    model: &analytical::Model,
    slab: &floor::Derived,
) -> Vec<(std::sync::Arc<Object>, Head, bool)> {
    let under = slab.top - slab.floor.thickness;
    let mut out = Vec::new();
    for object in spatial::objects(snapshot, COLUMN) {
        let Some(column) = structural::Column::from_values(&object.values) else {
            continue;
        };
        let Some(body) = structural::body(snapshot, &object) else {
            continue;
        };
        let to = body.frame.1;
        let at = [to.x, to.y];
        if to.z < under - 0.1 || body.frame.0.z > under - 0.5 || to.z > slab.top + 0.1 {
            continue;
        }
        if !slab.boundary.contains(at) {
            continue;
        }
        let s = &body.section;
        let mut half = [s.width / 2.0, s.depth / 2.0];
        let mut round = s.shape == Shape::Round;
        if column.capital.size > 0.0 && column.capital.depth > 0.0 {
            let more = column.capital.size / s.width.max(s.depth).max(1.0e-3);
            half = half.map(|h| h * more.max(1.0));
        }
        if column.capital.drop_size > 0.0 && column.capital.drop_depth > 0.0 {
            half = half.map(|h| h.max(column.capital.drop_size / 2.0));
            round = false;
        }
        let carried = model.members.iter().any(|m| {
            let (Some(a), Some(b)) = (model.nodes.get(m.a), model.nodes.get(m.b)) else {
                return false;
            };
            let d = b - a;
            let flat = d.x.hypot(d.y);
            if flat < d.z.abs() || (a.z - to.z).abs() > 1.0 {
                return false;
            }
            let t = (((at[0] - a.x) * d.x + (at[1] - a.y) * d.y) / (flat * flat)).clamp(0.0, 1.0);
            let reach = half[0].max(half[1]) + 0.1;
            (a.x + d.x * t - at[0]).hypot(a.y + d.y * t - at[1]) < reach
        });
        let across = body.frame.2;
        let head = Head {
            at,
            turn: across.y.atan2(across.x),
            half,
            round,
        };
        out.push((object, head, carried));
    }
    out
}

/// The area of the slab that lies nearest to each of `heads`; what a wall or a beam is nearer to
/// goes to none.
fn shares(slab: &floor::Derived, heads: &[[f64; 2]], lines: &[[[f64; 2]; 2]]) -> Vec<f64> {
    let mut out = vec![0.0; heads.len()];
    let points = || slab.boundary.loops.first().into_iter().flatten();
    let bound = |k: usize| {
        points().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
            (lo.min(p[k]), hi.max(p[k]))
        })
    };
    let (x, y) = (bound(0), bound(1));
    let area = (x.1 - x.0) * (y.1 - y.0);
    if area.is_nan() || area <= 0.0 || area > 1.0e8 {
        return out;
    }
    let step = (area / MOST_PLACES).sqrt().max(0.1);
    let mut p = [x.0 + step / 2.0, 0.0];
    while p[0] < x.1 {
        p[1] = y.0 + step / 2.0;
        while p[1] < y.1 {
            let far = |a: &[f64; 2]| (a[0] - p[0]).hypot(a[1] - p[1]);
            let nearest = (heads.iter().map(far).enumerate()).min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((k, distance)) = nearest
                && slab.boundary.contains(p)
                && !lines.iter().any(|[a, b]| to_line(p, *a, *b) < distance)
                && let Some(sum) = out.get_mut(k)
            {
                *sum += step * step;
            }
            p[1] += step;
        }
        p[0] += step;
    }
    out
}

pub(crate) fn to_line(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let q = [p[0] - a[0], p[1] - a[1]];
    let t =
        ((q[0] * d[0] + q[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1.0e-12)).clamp(0.0, 1.0);
    (q[0] - d[0] * t).hypot(q[1] - d[1] * t)
}

/// The stress a slab takes around a column without bars across it, in Pa, with `d` the depth of
/// its bars and `part` their steel as a part of the section.
fn punched(characteristic: f64, d: f64, part: f64) -> f64 {
    let k = (1.0 + (0.2 / d).sqrt()).min(2.0);
    let bars = 0.12 * k * (100.0 * part.min(0.02) * characteristic).cbrt();
    bars.max(0.035 * k.powf(1.5) * characteristic.sqrt()) * 1.0e6
}

fn punching(snapshot: &Snapshot, sets: &BTreeMap<ObjectId, Sets>, options: &Options) -> Vec<Proof> {
    let mut out = Vec::new();
    let floors = spatial::objects(snapshot, FLOOR);
    if floors.is_empty() {
        return out;
    }
    let model = analytical::model(snapshot);
    for object in floors {
        let Some(slab) = floor::Derived::of(snapshot, &object) else {
            continue;
        };
        let heads = heads(snapshot, &model, &slab);
        if heads.iter().all(|h| h.2) {
            continue;
        }
        let under = slab.top - slab.floor.thickness;
        let mut lines: Vec<[[f64; 2]; 2]> = (model.members.iter())
            .filter_map(|m| Some([model.nodes.get(m.a)?, model.nodes.get(m.b)?]))
            .filter(|[a, b]| (a.z - b.z).abs() < 0.5 && (a.z - under).abs() < 1.0)
            .map(|ends| ends.map(|p| [p.x, p.y]))
            .collect();
        for wall in spatial::objects(snapshot, WALL) {
            if let Some(w) = crate::wall::Wall::of(snapshot, &wall)
                && !w.is_arc()
                && let Some(base) = structural::level_of(snapshot, &wall)
                && (base + w.base_offset + w.height - under).abs() < slab.floor.thickness + 0.1
            {
                lines.push([w.start, w.end]);
            }
        }
        let own = own(sets, object.id);
        let first = own.first().map(|s| &s.0);
        let d = (slab.floor.thickness - first.map_or(0.035, |s| s.cover + s.diameter)).max(0.02);
        let characteristic = rebar::strength_of(snapshot, &object);
        let takes = punched(characteristic, d, mesh(own, &[MeshFace::Second]) / d);
        let load = 1.35 * CONCRETE_WEIGHT * slab.floor.thickness + options.slab_load;
        let at: Vec<[f64; 2]> = heads.iter().map(|h| h.1.at).collect();
        for ((column, head, carried), area) in heads.iter().zip(shares(&slab, &at, &lines)) {
            if *carried || area <= 0.0 {
                continue;
            }
            let (line, step) = head.around(2.0 * d);
            let within = line.iter().filter(|p| slab.boundary.contains(**p)).count();
            #[allow(
                clippy::cast_precision_loss,
                reason = "a few thousand points of a line"
            )]
            let (length, part) = (
                within as f64 * step,
                within as f64 / line.len().max(1) as f64,
            );
            // The slab bends the column: more at an edge, most at a corner.
            let more = if part > 0.98 {
                1.15
            } else if part > 0.45 {
                1.4
            } else {
                1.5
            };
            if length > 0.0 {
                let stress = more * load * area / (length * d);
                out.push(proof(column, Kind::Punching, stress, takes));
            }
        }
    }
    out
}

fn buckling(
    snapshot: &Snapshot,
    sets: &BTreeMap<ObjectId, Sets>,
    frame: &Solved,
    options: &Options,
) -> Vec<Proof> {
    let mut out = Vec::new();
    for object in spatial::objects(snapshot, COLUMN) {
        let Some(section) = concrete_section(snapshot, COLUMN, &object) else {
            continue;
        };
        let long = along(own(sets, object.id));
        let bars = column_bars(&section, &long);
        let s = Strengths::of(snapshot, &object, long.first().copied());
        let mut worst: Option<Proof> = None;
        for (element, [from, to], along) in frame.members() {
            if element.source != object.id {
                continue;
            }
            let length = (to - from).norm() * options.buckling;
            let press = (along.stations.iter())
                .map(|t| -t.axial)
                .fold(0.0, f64::max);
            for axis in [0, 1] {
                let moment = (along.stations.iter())
                    .map(|t| t.moment[axis].abs())
                    .fold(0.0, f64::max);
                let one = slender(&object, &section, &bars, s, (axis, length, press, moment));
                let rank = |p: &Proof| (p.kind, p.value / p.limit);
                if worst.as_ref().is_none_or(|w| rank(w) < rank(&one)) {
                    worst = Some(one);
                }
            }
        }
        out.extend(worst);
    }
    out
}

/// The proof of one stretch of a column that bends along `axis` of its section.
fn slender(
    object: &Object,
    section: &Section,
    bars: &[([f64; 2], f64)],
    s: Strengths,
    (axis, length, press, moment): (usize, f64, f64, f64),
) -> Proof {
    let round = section.shape == Shape::Round;
    let deep = if axis == 0 || round {
        section.width
    } else {
        section.depth
    };
    let slenderness = length
        / if round {
            deep / 4.0
        } else {
            deep / 12.0_f64.sqrt()
        };
    let part = press / (section.properties().area * s.concrete);
    // 20 A B C with the values that stand for a creep, bars and moments that are not known.
    let limit = 10.78 / part.max(0.01).sqrt();
    if slenderness <= limit {
        return proof(object, Kind::Slender, slenderness, limit);
    }
    let creep = 1.0 + (0.35 + s.characteristic / 200.0 - slenderness / 150.0).max(0.0) * CREEP;
    let bend = creep * s.steel / (STEEL_MODULUS * 1.0e6) / (0.45 * 0.9 * deep);
    let aside = bend * length * length / 10.0 + length / 400.0;
    let takes = moment_with(section, bars, axis, press, s);
    let used = (moment + press * aside) / takes.max(1.0);
    proof(object, Kind::Buckling, used.min(100.0), 1.0)
}

/// The moment of the beams that meet a joint: for each side its bars at the underside and at the
/// top.
fn joints(
    snapshot: &Snapshot,
    sets: &BTreeMap<ObjectId, Sets>,
    frame: Option<&Solved>,
    options: &Options,
) -> Vec<Proof> {
    let model = analytical::model(snapshot);
    let mut columns = BTreeMap::new();
    for object in spatial::objects(snapshot, COLUMN) {
        if let Some(section) = concrete_section(snapshot, COLUMN, &object) {
            let long = along(own(sets, object.id));
            let bars = column_bars(&section, &long);
            let s = Strengths::of(snapshot, &object, long.first().copied());
            // A column pressed less bends sooner.
            let press = (frame.iter().flat_map(|f| f.along_of(object.id)))
                .map(|(t, _)| -t.axial)
                .reduce(f64::min)
                .unwrap_or(0.0);
            let takes = [0, 1].map(|k| moment_with(&section, &bars, k, press.max(0.0), s));
            columns.insert(object.id, (object, takes));
        }
    }
    let mut beams = BTreeMap::new();
    for object in spatial::objects(snapshot, BEAM) {
        if let Some(section) = concrete_section(snapshot, BEAM, &object) {
            let long = along(own(sets, object.id));
            let (given, d) = halves(&section, &long);
            let s = Strengths::of(snapshot, &object, long.first().copied());
            beams.insert(object.id, given.map(|a| a * 0.9 * d * s.steel));
        }
    }
    let mut out = Vec::new();
    let model = &model;
    for (n, at) in model.nodes.iter().enumerate() {
        let near = || {
            model.members.iter().filter_map(move |m| {
                let far = if m.a == n {
                    m.b
                } else if m.b == n {
                    m.a
                } else {
                    return None;
                };
                let way = (model.nodes.get(far)? - at).try_normalize(1.0e-9)?;
                Some((m, way))
            })
        };
        let stands: Vec<_> = near()
            .filter_map(|(m, way)| Some((columns.get(&m.source)?, m.across, way)))
            .collect();
        let below = stands.iter().find(|c| c.2.z < -0.5);
        // The top of the building is free of the rule.
        let (Some((lower, across, _)), true) = (below, stands.iter().any(|c| c.2.z > 0.5)) else {
            continue;
        };
        let least = [0, 1]
            .into_iter()
            .filter_map(|k| {
                let plane = if k == 0 {
                    *across
                } else {
                    Vector3::z().cross(across)
                };
                // Swaying one way pulls the top of the beams of one side and the underside of
                // those of the other.
                let mut sway = [0.0_f64; 2];
                for (m, way) in near() {
                    let part = way.dot(&plane);
                    if let Some([under, top]) = beams.get(&m.source)
                        && part.abs() > 0.7
                    {
                        let (one, other) = if part > 0.0 {
                            (top, under)
                        } else {
                            (under, top)
                        };
                        sway[0] += one;
                        sway[1] += other;
                    }
                }
                let beams = sway[0].max(sway[1]);
                let columns: f64 = (stands.iter())
                    .map(|(c, u, _)| c.1[usize::from(u.dot(&plane).abs() < 0.7)])
                    .sum();
                (beams > 0.0).then(|| columns / beams)
            })
            .reduce(f64::min);
        if let Some(part) = least {
            out.push(proof(&lower.0, Kind::Joint, part.min(100.0), options.joint));
        }
    }
    out
}

/// The least size and the least depth of the bars for a fire, in millimeters, the pairs of one
/// line of a table in the order of their sizes.
type Pairs = &'static [(f64, f64)];

fn table(key: &str, minutes: u16) -> Pairs {
    match (key, minutes) {
        (COLUMN, 30) => &[(200.0, 32.0), (300.0, 27.0)],
        (COLUMN, 60) => &[(250.0, 46.0), (350.0, 40.0)],
        (COLUMN, 90) => &[(350.0, 53.0), (450.0, 40.0)],
        (COLUMN, 120) => &[(350.0, 57.0), (450.0, 51.0)],
        (COLUMN, 180) => &[(450.0, 70.0)],
        (BEAM, 30) => &[(80.0, 25.0), (120.0, 20.0), (160.0, 15.0)],
        (BEAM, 60) => &[(120.0, 40.0), (160.0, 35.0), (200.0, 30.0), (300.0, 25.0)],
        (BEAM, 90) => &[(150.0, 55.0), (200.0, 45.0), (300.0, 40.0), (400.0, 35.0)],
        (BEAM, 120) => &[(200.0, 65.0), (240.0, 60.0), (300.0, 55.0), (500.0, 50.0)],
        (BEAM, 180) => &[(240.0, 80.0), (300.0, 70.0), (400.0, 65.0), (600.0, 60.0)],
        (FLOOR, 30) => &[(60.0, 10.0)],
        (FLOOR, 60) => &[(80.0, 20.0)],
        (FLOOR, 90) => &[(100.0, 30.0)],
        (FLOOR, 120) => &[(120.0, 40.0)],
        (FLOOR, 180) => &[(150.0, 55.0)],
        (WALL, 30) => &[(120.0, 10.0)],
        (WALL, 60) => &[(130.0, 10.0)],
        (WALL, 90) => &[(140.0, 25.0)],
        (WALL, 120) => &[(160.0, 35.0)],
        (WALL, 180) => &[(210.0, 50.0)],
        _ => &[],
    }
}

fn fire(snapshot: &Snapshot, sets: &BTreeMap<ObjectId, Sets>, minutes: u16) -> Vec<Proof> {
    let mut out = Vec::new();
    for key in [COLUMN, BEAM, FLOOR, WALL] {
        let pairs = table(key, minutes);
        let Some(first) = pairs.first() else {
            continue;
        };
        for object in spatial::objects(snapshot, key) {
            let own = own(sets, object.id);
            let size = match key {
                COLUMN | BEAM => concrete_section(snapshot, key, &object).map(|s| {
                    if key == BEAM {
                        s.width
                    } else {
                        s.width.min(s.depth)
                    }
                }),
                // Whether a slab or a wall is of concrete is known by its bars.
                _ if own.is_empty() => None,
                FLOOR => floor::Derived::of(snapshot, &object).map(|f| f.floor.thickness),
                _ => crate::wall::Wall::of(snapshot, &object).map(|w| w.thickness),
            };
            let Some(size) = size else {
                continue;
            };
            if size < first.0 / 1.0e3 * 0.999 {
                out.push(proof(&object, Kind::FireSize, size, first.0 / 1.0e3));
                continue;
            }
            let depth = (own.iter())
                .filter(|(s, _)| s.layout != BarLayout::Ties)
                .map(|(s, _)| s.cover + s.diameter / 2.0)
                .reduce(f64::min);
            let Some(depth) = depth else {
                out.push(proof(&object, Kind::FireSize, size, first.0 / 1.0e3));
                continue;
            };
            let limit = (pairs.iter().rev())
                .find(|p| size >= p.0 / 1.0e3 * 0.999)
                .map_or(first.1, |p| p.1);
            out.push(proof(&object, Kind::FireDepth, depth, limit / 1.0e3));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, part: f64) {
        assert!((a - b).abs() <= b.abs() * part, "{a} != {b}");
    }

    #[test]
    fn a_slab_takes_the_stress_of_the_formula_around_a_line_of_the_right_length() {
        // d 200 mm, C30, 0.5 %: 0.12 * 2 * 15^(1/3) = 0.592 MPa.
        close(punched(30.0, 0.2, 0.005), 0.592e6, 0.01);
        // Without bars 0.035 * 2^1.5 * 30^0.5 = 0.542 MPa.
        close(punched(30.0, 0.2, 0.0), 0.542e6, 0.01);
        let mut head = Head {
            at: [1.0, 2.0],
            turn: 0.4,
            half: [0.2, 0.15],
            round: false,
        };
        let (line, step) = head.around(0.4);
        let length = f64::from(u32::try_from(line.len()).unwrap()) * step;
        close(length, 1.4 + std::f64::consts::TAU * 0.4, 0.02);
        head.round = true;
        let (line, step) = head.around(0.4);
        let length = f64::from(u32::try_from(line.len()).unwrap()) * step;
        close(length, std::f64::consts::TAU * 0.6, 0.02);
        for p in line {
            close((p[0] - 1.0).hypot(p[1] - 2.0), 0.6, 0.001);
        }
    }

    #[test]
    fn a_table_of_fire_asks_for_less_depth_in_a_wider_element() {
        for key in [COLUMN, BEAM, FLOOR, WALL] {
            for minutes in FIRE {
                let pairs = table(key, minutes);
                assert!(!pairs.is_empty());
                assert!(pairs.is_sorted_by(|a, b| a.0 < b.0 && a.1 > b.1));
            }
        }
        assert!(table(COLUMN, 0).is_empty());
    }
}
