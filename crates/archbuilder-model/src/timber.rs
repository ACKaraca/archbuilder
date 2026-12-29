//! The members of roofs and walls that carry them: rafters, purlins, posts, ridge, hip and valley
//! beams under a roof; studs, plates, noggings and headers in a wall. They are the members of a
//! beam system with a host ([`crate::framing::pieces`]), of timber or of light steel, and follow
//! the roof or the wall. Under a floor they are joists, slab units or profiled sheets. The record keeps the rules ([`Rules`]) and the sections only.
//!
//! The members end square to their axes; notches and bevels are not cut.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_base::math::Point3;
use arc_doc::{Object, Snapshot, Value};
use arc_geom::ArcKind;
use serde::{Deserialize, Serialize};

use crate::framing::{MAX_CROSS, Piece, Role, scan};
use crate::insert::Insert;
use crate::profile::{Section, Shape};
use crate::roof::Surface;
use crate::types::{self, BEAM_SYSTEM, FLOOR, MASS, ROOF, WALL, beam_system as b};
use crate::wall::Wall;
use crate::{floor, framing, insert, roof, spatial, structural};

/// The most bytes of the stored rules.
pub const MAX_BYTES: u64 = 512;
/// The range of a spacing of members, in meters.
pub const SPACING_RANGE: (f64, f64) = (0.1, 10.0);
/// The range of the longest member under a floor, in meters.
pub const LONGEST_RANGE: (f64, f64) = (0.5, 30.0);
/// The range of the distance of the rafters from the underside of the roof, in meters.
pub const OFFSET_RANGE: (f64, f64) = (-2.0, 2.0);
/// The most plates on top of each other.
pub const MAX_PLATES: u32 = 3;
/// The shortest member made, in meters.
const SHORTEST: f64 = 0.05;
/// The share of the depth of a profiled sheet that its ribs fill.
const DECK_FILL: f64 = 0.45;
/// How near two places are the same, in meters.
const NEAR: f64 = 1.0e-3;

type P = [f64; 2];

/// How the members of a roof or a wall are laid out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    /// The most the rafters, studs or joists stand apart, center to center.
    pub spacing: f64,
    /// A roof: how far the tops of the rafters lie below its underside, square to the slope; below
    /// zero they lie in the roof.
    #[serde(skip_serializing_if = "is_zero")]
    pub offset: f64,
    /// A roof: the most the purlins lie apart, along the slope; without it there are none and the
    /// rafters meet at a ridge beam.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purlins: Option<f64>,
    /// A roof: the most the posts under the purlins stand apart; none without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub posts: Option<f64>,
    /// A wall: the number of plates on the studs.
    pub plates: u32,
    /// A wall: the most the rows of noggings between the studs lie apart; none without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub noggings: Option<f64>,
    /// A floor: the members lie side by side, as slab units and sheets do.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tight: bool,
    /// A floor: the direction of the members, in radians; the short way without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    /// A floor: the longest a member is made; longer ones are cut into even parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longest: Option<f64>,
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature serde asks"
)]
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            spacing: 0.6,
            offset: 0.0,
            purlins: None,
            posts: None,
            plates: 2,
            noggings: None,
            tight: false,
            angle: None,
            longest: None,
        }
    }
}

impl Rules {
    /// Whether every value is in its range.
    #[must_use]
    pub fn valid(&self) -> bool {
        let within = |v: f64, (lo, hi): (f64, f64)| v.is_finite() && v >= lo && v <= hi;
        let apart = |v: Option<f64>| v.is_none_or(|v| within(v, SPACING_RANGE));
        within(self.spacing, SPACING_RANGE)
            && within(self.offset, OFFSET_RANGE)
            && apart(self.purlins)
            && apart(self.posts)
            && apart(self.noggings)
            && self.angle.is_none_or(f64::is_finite)
            && self.longest.is_none_or(|v| within(v, LONGEST_RANGE))
            && (1..=MAX_PLATES).contains(&self.plates)
    }
}

/// The roof or wall the beam system with `values` frames, and how; `None` for one of its own.
#[must_use]
pub fn of(values: &[Option<Value>]) -> Option<(ObjectId, Rules)> {
    let Some(Some(Value::Reference(host))) = values.get(b::HOST) else {
        return None;
    };
    let rules = types::text(values, b::FRAME).and_then(|t| serde_json::from_str(t).ok())?;
    Some((*host, rules))
}

/// The beam system that frames `host`, when there is one.
#[must_use]
pub fn frame_of(snapshot: &Snapshot, host: ObjectId) -> Option<std::sync::Arc<Object>> {
    spatial::objects(snapshot, BEAM_SYSTEM)
        .into_iter()
        .find(|o| of(&o.values).is_some_and(|(h, _)| h == host))
}

/// The three sections of a frame: rafters or studs, beams or plates, posts or headers.
struct Sections {
    ids: [ObjectId; 3],
    /// Width and depth of each.
    sizes: [P; 3],
    /// The shape of the first.
    shape: Shape,
}

impl Sections {
    fn of(snapshot: &Snapshot, values: &[Option<Value>]) -> Option<Self> {
        let at = |k: usize| match values.get(k) {
            Some(Some(Value::Reference(id))) => {
                structural::section(snapshot, *id).map(|s| (*id, [s.width, s.depth]))
            }
            _ => None,
        };
        let first = at(b::SECTION)?;
        let shape = structural::section(snapshot, first.0)?.shape;
        let second = at(b::SECOND_SECTION).unwrap_or(first);
        let third = at(b::THIRD_SECTION).unwrap_or(second);
        Some(Self {
            ids: [first.0, second.0, third.0],
            sizes: [first.1, second.1, third.1],
            shape,
        })
    }
}

/// The members made so far, the short ones left out.
struct Members<'a> {
    sections: &'a Sections,
    out: Vec<Piece>,
}

impl Members<'_> {
    fn add(&mut self, from: Point3, to: Point3, section: usize, role: Role, roll: f64) {
        if (to - from).norm() >= SHORTEST && self.out.len() < MAX_CROSS {
            self.out.push(Piece {
                from,
                to,
                section: self.sections.ids[section.min(2)],
                role,
                roll,
            });
        }
    }
}

/// The members of the frame `object` around its host; empty when the host has no surface to
/// frame, such as a leaning wall.
#[must_use]
pub fn pieces(snapshot: &Snapshot, object: &Object) -> Vec<Piece> {
    let made = || {
        let (host, rules) = of(&object.values).filter(|(_, r)| r.valid())?;
        let host = spatial::get(snapshot, host)?;
        let sections = Sections::of(snapshot, &object.values)?;
        let mut members = Members {
            sections: &sections,
            out: Vec::new(),
        };
        match spatial::type_of(snapshot, host.id).as_deref() {
            Some(ROOF) => {
                let derived = roof::Derived::of(snapshot, &host).ok()?;
                roof_members(&mut members, &derived, &rules);
            }
            Some(FLOOR) => {
                floor_members(&mut members, &floor::Derived::of(snapshot, &host)?, &rules)
            }
            Some(WALL) => wall_members(snapshot, &mut members, &host, &rules)?,
            Some(MASS) => mass_members(snapshot, &mut members, &host, &rules)?,
            _ => return None,
        }
        Some(members.out)
    };
    made().unwrap_or_default()
}

/// The members under the panels of a mass: uprights and those that go around, on the grid of its
/// panels when the spacings are theirs. Their depth points out of the body.
fn mass_members(
    snapshot: &Snapshot,
    m: &mut Members<'_>,
    host: &Object,
    rules: &Rules,
) -> Option<()> {
    let mass = crate::mass::Mass::from_values(&host.values).filter(|m| !m.void)?;
    let base = crate::mass::base(snapshot, host, &mass);
    let around = rules.purlins.unwrap_or(rules.spacing);
    for (from, to, out, upright) in crate::panels::lines(&mass, base, rules.spacing, around) {
        let section = usize::from(!upright);
        let out = arc_base::math::Vector3::new(out[0], out[1], out[2]);
        let down = out * (rules.offset + m.sections.sizes[section][1] / 2.0);
        let point = |p: [f64; 3]| Point3::new(p[0], p[1], p[2]) - down;
        let (from, to) = (point(from), point(to));
        let way = to - from;
        if way.norm() < SHORTEST {
            continue;
        }
        let [_, _, side, deep] = structural::section_axes(way.normalize(), 0.0);
        let roll = (-out.dot(&side)).atan2(out.dot(&deep));
        let role = if upright { Role::Post } else { Role::Purlin };
        m.add(from, to, section, role, roll);
    }
    Some(())
}

/// The places of members `width` wide from `lo` to `hi`, evenly and at most `most` apart, the
/// outer ones flush with the ends.
fn places(lo: f64, hi: f64, width: f64, most: f64) -> Vec<f64> {
    let (first, last) = (lo + width / 2.0, hi - width / 2.0);
    if last - first < NEAR {
        return if hi - lo > NEAR {
            vec![f64::midpoint(lo, hi)]
        } else {
            Vec::new()
        };
    }
    let n = ((last - first) / most - 1.0e-6).ceil().clamp(1.0, 5000.0);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a small count"
    )]
    let count = n as u32;
    (0..=count)
        .map(|k| first + (last - first) * f64::from(k) / n)
        .collect()
}

/// `spans` without what lies between the ends of each of `cuts`.
fn without(mut spans: Vec<P>, cuts: &[P]) -> Vec<P> {
    for [lo, hi] in cuts {
        spans = spans
            .into_iter()
            .flat_map(|[a, z]| [[a, z.min(*lo)], [a.max(*hi), z]])
            .filter(|[a, z]| z - a > NEAR)
            .collect();
    }
    spans
}

/// The distance of `p` from the segment `a`-`z`.
fn off(p: P, a: P, z: P) -> f64 {
    let d = [z[0] - a[0], z[1] - a[1]];
    let l2 = (d[0] * d[0] + d[1] * d[1]).max(f64::MIN_POSITIVE);
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0);
    (a[0] + d[0] * t - p[0]).hypot(a[1] + d[1] * t - p[1])
}

/// One slope of a roof in its own axes: `u` up the slope and `v` along the eave, in plan.
struct Slope {
    points: Vec<P>,
    up: P,
    tan: f64,
    /// The elevation of the underside at `u = 0`.
    zero: f64,
    /// The boxes of the openings that cut it, each `[u, v]` ranges.
    cuts: Vec<[P; 2]>,
}

impl Slope {
    fn local(&self, p: P) -> P {
        [
            p[0] * self.up[0] + p[1] * self.up[1],
            p[1] * self.up[0] - p[0] * self.up[1],
        ]
    }

    fn range(&self, axis: usize) -> P {
        self.points.iter().fold([f64::MAX, f64::MIN], |r, p| {
            [r[0].min(p[axis]), r[1].max(p[axis])]
        })
    }

    /// The point over `[u, v]`, `down` below the underside, straight down.
    fn at(&self, [u, v]: P, down: f64) -> Point3 {
        Point3::new(
            u * self.up[0] - v * self.up[1],
            u * self.up[1] + v * self.up[0],
            self.zero + self.tan * u - down,
        )
    }

    /// How much longer a distance square to the slope is straight down.
    fn plumb(&self) -> f64 {
        self.tan.hypot(1.0)
    }

    fn of(points: &[P], plane: &crate::terrain::Plane, cuts: &[Vec<P>]) -> Option<Self> {
        let tan = plane.grad[0].hypot(plane.grad[1]);
        if tan.is_nan() || tan < NEAR {
            return None;
        }
        let mut out = Self {
            points: Vec::new(),
            up: [plane.grad[0] / tan, plane.grad[1] / tan],
            tan,
            zero: 0.0,
            cuts: Vec::new(),
        };
        out.points = points.iter().map(|p| out.local(*p)).collect();
        out.zero = plane.z(plane.at) - tan * out.local(plane.at)[0];
        let (us, vs) = (out.range(0), out.range(1));
        out.cuts = cuts
            .iter()
            .map(|c| {
                c.iter()
                    .map(|p| out.local(*p))
                    .fold([[f64::MAX, f64::MIN]; 2], |r, p| {
                        [
                            [r[0][0].min(p[0]), r[0][1].max(p[0])],
                            [r[1][0].min(p[1]), r[1][1].max(p[1])],
                        ]
                    })
            })
            .filter(|[u, v]| u[1] > us[0] && u[0] < us[1] && v[1] > vs[0] && v[0] < vs[1])
            .collect();
        Some(out)
    }
}

fn roof_members(m: &mut Members<'_>, roof: &roof::Derived, rules: &Rules) {
    let surface = &roof.surface;
    let slopes: Vec<Slope> = surface
        .slopes()
        .iter()
        .filter_map(|(points, plane)| Slope::of(points, plane, &roof.cuts))
        .collect();
    for slope in &slopes {
        rafters(m, surface, slope, rules);
    }
    ridges(m, roof, &slopes, rules);
    if let Some(most) = rules.purlins {
        for slope in &slopes {
            purlins(m, surface, slope, rules, most);
        }
    }
}

/// The rafters of one slope and the headers at its openings.
fn rafters(m: &mut Members<'_>, surface: &Surface, slope: &Slope, rules: &Rules) {
    let [[wide, deep], [beam, beam_deep], _] = m.sections.sizes;
    let down = (rules.offset + deep / 2.0) * slope.plumb();
    let across = slope.range(1);
    let at = places(across[0], across[1], wide, rules.spacing);
    let lines = surface.lines();
    // The corner of its square end reaches past the end of its axis.
    let corner = deep / 2.0 * slope.tan / slope.plumb();
    // A rafter ends at the side of the beam over a ridge, hip or valley, or at the one across.
    let pull = |end: P| {
        let p = slope.at(end, 0.0);
        lines
            .iter()
            .filter(|l| off([p.x, p.y], l.from, l.to) < NEAR)
            .map(|l| {
                let d = [l.to[0] - l.from[0], l.to[1] - l.from[1]];
                let length = d[0].hypot(d[1]).max(f64::MIN_POSITIVE);
                let along = (d[0] * slope.up[0] + d[1] * slope.up[1]) / length;
                let sin = (1.0 - along * along).max(0.09).sqrt();
                let side = if l.kind == ArcKind::Ridge && rules.purlins.is_some() {
                    0.0
                } else {
                    beam
                };
                corner + (side + wide * along.abs()) / 2.0 / sin
            })
            .fold(0.0, f64::max)
    };
    for v in &at {
        let cuts: Vec<P> = slope
            .cuts
            .iter()
            .filter(|c| v + wide / 2.0 > c[1][0] + NEAR && v - wide / 2.0 < c[1][1] - NEAR)
            .map(|c| [c[0][0] - beam, c[0][1] + beam])
            .collect();
        let whole = scan_near(&slope.points, *v);
        for [a, z] in whole {
            let (a, z) = (a + pull([a, *v]), z - pull([z, *v]));
            for [a, z] in without(vec![[a, z]], &cuts) {
                m.add(
                    slope.at([a, *v], down),
                    slope.at([z, *v], down),
                    0,
                    Role::Rafter,
                    0.0,
                );
            }
        }
    }
    let down = (rules.offset + beam_deep / 2.0) * slope.plumb();
    for [us, vs] in &slope.cuts {
        let left = at.iter().rfind(|v| **v + wide / 2.0 <= vs[0] + NEAR);
        let right = at.iter().find(|v| **v - wide / 2.0 >= vs[1] - NEAR);
        let from = left.map_or(across[0], |v| v + wide / 2.0);
        let to = right.map_or(across[1], |v| v - wide / 2.0);
        for u in [us[0] - beam / 2.0, us[1] + beam / 2.0] {
            let there = scan_near(&slope.points, f64::midpoint(from, to))
                .iter()
                .any(|[a, z]| (*a..=*z).contains(&u));
            if there {
                // Square to the slope, like the rafters.
                m.add(
                    slope.at([u, from], down),
                    slope.at([u, to], down),
                    1,
                    Role::Header,
                    -slope.tan.atan(),
                );
            }
        }
    }
}

/// [`scan`] of one loop.
fn scan_near(points: &[P], v: f64) -> Vec<P> {
    scan(&[points.to_vec()], v)
}

/// The beams over the ridges, hips and valleys; with purlins, the ridge lies under the rafters.
fn ridges(m: &mut Members<'_>, roof: &roof::Derived, slopes: &[Slope], rules: &Rules) {
    let [[_, deep], [beam, beam_deep], _] = m.sections.sizes;
    let surface = &roof.surface;
    let tan = slopes.iter().map(|s| s.tan).fold(0.0, f64::max);
    for line in surface.lines() {
        let d = [line.to[0] - line.from[0], line.to[1] - line.from[1]];
        let length = d[0].hypot(d[1]);
        let (Some(low), Some(high)) = (surface.eave_at(line.from), surface.eave_at(line.to)) else {
            continue;
        };
        if length < SHORTEST {
            continue;
        }
        let rise = (high - low) / length;
        let under = line.kind == ArcKind::Ridge && rules.purlins.is_some();
        let top = if under {
            (rules.offset + deep) * tan.hypot(1.0)
        } else {
            rules.offset * tan.hypot(1.0)
        };
        // A valley beam lies in the fold, the others under the peak between the slopes.
        let sides = if line.kind == ArcKind::Valley {
            0.0
        } else {
            beam / 2.0 * tan
        };
        let down = top + sides + beam_deep / 2.0 * rise.hypot(1.0);
        let dir = [d[0] / length, d[1] / length];
        let cuts: Vec<P> = roof
            .cuts
            .iter()
            .flat_map(|c| {
                let local: Vec<P> = c
                    .iter()
                    .map(|p| {
                        let r = [p[0] - line.from[0], p[1] - line.from[1]];
                        [r[0] * dir[0] + r[1] * dir[1], r[1] * dir[0] - r[0] * dir[1]]
                    })
                    .collect();
                scan_near(&local, 0.0)
            })
            .collect();
        for [a, z] in without(vec![[0.0, length]], &cuts) {
            let at = |t: f64| {
                Point3::new(
                    line.from[0] + dir[0] * t,
                    line.from[1] + dir[1] * t,
                    low + rise * t - down,
                )
            };
            let role = if line.kind == ArcKind::Ridge {
                Role::Ridge
            } else {
                Role::Hip
            };
            m.add(at(a), at(z), 1, role, 0.0);
            if under {
                posts(m, surface.base, [at(a), at(z)], rules);
            }
        }
    }
}

/// The purlins of one slope below its rafters: one over the line of the walls and the rows up to
/// the ridge, with their posts.
fn purlins(m: &mut Members<'_>, surface: &Surface, slope: &Slope, rules: &Rules, most: f64) {
    let [[_, deep], [beam, beam_deep], _] = m.sections.sizes;
    let down = (rules.offset + deep) * slope.plumb() + beam / 2.0 * slope.tan + beam_deep / 2.0;
    let [lo, hi] = slope.range(0);
    let plate = ((surface.base - slope.zero) / slope.tan).max(lo + beam / 2.0);
    let run = hi - plate;
    if run <= SHORTEST {
        return;
    }
    let flipped: Vec<P> = slope.points.iter().map(|p| [p[1], p[0]]).collect();
    let rows = (run * slope.plumb() / most - 1.0e-6)
        .ceil()
        .clamp(1.0, 200.0);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a small count"
    )]
    for k in 0..rows as u32 {
        let u = plate + run * f64::from(k) / rows;
        let cuts: Vec<P> = slope
            .cuts
            .iter()
            .filter(|c| u + beam / 2.0 > c[0][0] && u - beam / 2.0 < c[0][1])
            .map(|c| c[1])
            .collect();
        for [a, z] in without(scan_near(&flipped, u), &cuts) {
            let ends = [slope.at([u, a], down), slope.at([u, z], down)];
            m.add(ends[0], ends[1], 1, Role::Purlin, 0.0);
            if k > 0 {
                posts(m, surface.base, ends, rules);
            }
        }
    }
}

/// The posts from the elevation `foot` to the underside of the level beam between `ends`.
fn posts(m: &mut Members<'_>, foot: f64, ends: [Point3; 2], rules: &Rules) {
    let Some(most) = rules.posts else {
        return;
    };
    let [_, [_, beam_deep], [wide, _]] = m.sections.sizes;
    let d = ends[1] - ends[0];
    let length = d.norm();
    let top = ends[0].z.min(ends[1].z) - beam_deep / 2.0;
    if length < SHORTEST || top - foot < SHORTEST {
        return;
    }
    let turn = d.y.atan2(d.x);
    for t in places(0.0, length, wide, most) {
        let p = ends[0] + d * (t / length);
        m.add(
            Point3::new(p.x, p.y, foot),
            Point3::new(p.x, p.y, top),
            2,
            Role::Post,
            turn,
        );
    }
}

/// The joists, slab units or sheets under a floor.
fn floor_members(m: &mut Members<'_>, floor: &floor::Derived, rules: &Rules) {
    let [[wide, deep], ..] = m.sections.sizes;
    let loops = floor.boundary.flattened(floor::FLAT_CHORD);
    let Some(outer) = loops.first() else {
        return;
    };
    let span = |of: &dyn Fn(&P) -> f64| {
        outer
            .iter()
            .map(of)
            .fold([f64::MAX, f64::MIN], |r, v| [r[0].min(v), r[1].max(v)])
    };
    let long = |r: P| r[1] - r[0];
    let angle = rules.angle.unwrap_or_else(|| {
        if long(span(&|p| p[0])) > long(span(&|p| p[1])) {
            std::f64::consts::FRAC_PI_2
        } else {
            0.0
        }
    });
    let (sn, cs) = angle.sin_cos();
    let local: Vec<Vec<P>> = loops
        .iter()
        .map(|l| {
            l.iter()
                .map(|p| [p[0] * cs + p[1] * sn, p[1] * cs - p[0] * sn])
                .collect()
        })
        .collect();
    let [lo, hi] = local.iter().flatten().fold([f64::MAX, f64::MIN], |r, p| {
        [r[0].min(p[1]), r[1].max(p[1])]
    });
    let sheet = m.sections.shape == Shape::Deck;
    let at = if !rules.tight {
        places(lo, hi, wide, rules.spacing)
    } else if sheet {
        // The sheets lap a little more, so that whole ones cover the floor.
        places(lo, hi, wide, wide)
    } else {
        // Whole units, what is left over shared by both edges and filled on site.
        let n = ((hi - lo) / wide + 1.0e-6).floor().min(5000.0);
        let first = f64::midpoint(lo, hi) - (n - 1.0) / 2.0 * wide;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to a small count"
        )]
        (0..n as u32).map(|k| first + f64::from(k) * wide).collect()
    };
    let role = match (rules.tight, sheet) {
        (_, true) => Role::Sheet,
        (true, _) => Role::Plank,
        _ => Role::Joist,
    };
    // A joist is placed by its top, the others by their middle.
    let down =
        floor.floor.thickness + rules.offset + if role == Role::Joist { 0.0 } else { deep / 2.0 };
    for v in at {
        for [a, z] in scan(&local, v) {
            let parts = rules.longest.map_or(1.0, |most| {
                ((z - a) / most - 1.0e-6).ceil().clamp(1.0, 200.0)
            });
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to a small count"
            )]
            for k in 0..parts as u32 {
                let end = |k: u32| {
                    let u = a + (z - a) * f64::from(k) / parts;
                    let p = [u * cs - v * sn, u * sn + v * cs];
                    Point3::new(p[0], p[1], floor.plane.z(p) - down)
                };
                m.add(end(k), end(k + 1), 0, role, 0.0);
            }
        }
    }
}

/// The concrete in the ribs of the sheets of `object` and between its slab units, in cubic
/// meters: what is cast besides the floor itself.
#[must_use]
pub fn fill(snapshot: &Snapshot, object: &Object) -> Option<f64> {
    let (host, rules) = of(&object.values).filter(|(_, r)| r.tight)?;
    let floor = floor::Derived::of(snapshot, &*spatial::get(snapshot, host)?)?;
    let first = Sections::of(snapshot, &object.values)?;
    let [[wide, deep], ..] = first.sizes;
    let area = floor
        .boundary
        .region()
        .ok()?
        .measure(&arc_base::Tolerance::DEFAULT)
        .ok()?
        .area;
    if first.shape == Shape::Deck {
        // The ribs of the outline are 0.45 of their distance wide, sides included by half.
        return Some(area * deep * DECK_FILL);
    }
    if !rules.tight {
        return None;
    }
    let covered: f64 = pieces(snapshot, object)
        .iter()
        .map(|p| (p.to - p.from).norm() * wide)
        .sum();
    Some((area - covered).max(0.0) * deep)
}

/// A wall being framed, in its own axes: `s` along the baseline and `z` up from its base.
struct Face {
    wall: Wall,
    base: f64,
    /// The middle of the core across the baseline.
    side: f64,
    /// The places the baseline bends at.
    marks: Vec<f64>,
    /// The top: stretches between two places, each with its heights.
    top: Vec<[P; 2]>,
}

impl Face {
    fn point(&self, s: f64, z: f64) -> Point3 {
        let (p, t) = (self.wall.point_at(s), self.wall.tangent_at(s));
        Point3::new(
            p[0] - t[1] * self.side,
            p[1] + t[0] * self.side,
            self.base + z,
        )
    }

    /// The height of the wall at `s`, the lower one where it steps.
    fn height(&self, s: f64) -> f64 {
        self.top
            .iter()
            .filter(|[a, z]| s >= a[0] - NEAR && s <= z[0] + NEAR)
            .map(|[a, z]| {
                let t = ((s - a[0]) / (z[0] - a[0]).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
                a[1] + (z[1] - a[1]) * t
            })
            .fold(f64::MAX, f64::min)
    }

    /// How much longer the top is than its length in plan at `s`.
    fn slant(&self, s: f64) -> f64 {
        self.top
            .iter()
            .filter(|[a, z]| s >= a[0] - NEAR && s <= z[0] + NEAR)
            .map(|[a, z]| ((z[1] - a[1]) / (z[0] - a[0]).max(NEAR)).hypot(1.0))
            .fold(1.0, f64::max)
    }

    /// A member along the wall from `a` to `z`, bent with it.
    fn along(&self, m: &mut Members<'_>, a: P, z: P, section: usize, role: Role, roll: f64) {
        let mut stops = vec![a[0]];
        stops.extend(
            self.marks
                .iter()
                .filter(|s| **s > a[0] + NEAR && **s < z[0] - NEAR),
        );
        stops.push(z[0]);
        let rise = (z[1] - a[1]) / (z[0] - a[0]).max(f64::MIN_POSITIVE);
        for w in stops.windows(2) {
            let at = |s: f64| self.point(s, a[1] + rise * (s - a[0]));
            m.add(at(w[0]), at(w[1]), section, role, roll);
        }
    }
}

/// How far a wall's frame reaches past the start and the end of its baseline: at a corner one
/// frame runs through and the other stops at it, at a tee the frame stops at the other wall.
///
/// `framed` are the walls that are made of a frame, or of panels, like this one.
pub(crate) fn reach(snapshot: &Snapshot, object: &Object, wall: &Wall, framed: &[ObjectId]) -> P {
    let Some(storey) = object.header.owner else {
        return [0.0, 0.0];
    };
    let others: Vec<(ObjectId, Wall)> = spatial::children(snapshot, WALL, storey)
        .iter()
        .filter(|o| o.id != object.id)
        .filter_map(|o| Some((o.id, Wall::of(snapshot, o)?)))
        .collect();
    let end = |s: f64, sign: f64| {
        let (p, t) = (wall.point_at(s), wall.tangent_at(s));
        let out = [t[0] * sign, t[1] * sign];
        let (mut past, mut short) = (0.0_f64, 0.0_f64);
        for (id, other) in &others {
            let (q, along, distance) = other.nearest(p);
            if distance > other.thickness.max(wall.thickness) {
                continue;
            }
            let dir = other.tangent_at(along);
            let normal = [-dir[1], dir[0]];
            let facing = out[0] * normal[0] + out[1] * normal[1];
            if facing.abs() < 0.17 {
                continue;
            }
            let is_framed = framed.contains(id);
            let faces = if is_framed {
                other.core_extent()
            } else {
                other.extent()
            };
            let aside = (p[0] - q[0]) * normal[0] + (p[1] - q[1]) * normal[1];
            let to = [(faces.0 - aside) / facing, (faces.1 - aside) / facing];
            let corner = along < other.thickness || along > other.length() - other.thickness;
            if corner && is_framed && object.id < *id {
                past = past.max(to[0].max(to[1]));
            } else {
                short = short.min(to[0].min(to[1]));
            }
        }
        if short < 0.0 { short } else { past }
    };
    [end(0.0, -1.0), end(wall.length(), 1.0)]
}

/// The top of `wall` between `from` and `to`: its own, or the underside of the roof it is attached
/// to where that is over it.
pub(crate) fn top_of(
    snapshot: &Snapshot,
    object: &Object,
    wall: &Wall,
    base: f64,
    [from, to]: P,
) -> Vec<[P; 2]> {
    let own = vec![[[from, wall.height], [to, wall.height]]];
    let Some((_, surface)) = insert::attached_roof(snapshot, object).filter(|_| !wall.is_arc())
    else {
        return own;
    };
    let (low, high) = wall.core_extent();
    let t = wall.tangent_at(0.0);
    let at = |s: f64, side: f64| {
        let p = wall.point_at(s);
        [p[0] - t[1] * side, p[1] + t[0] * side]
    };
    // Where the roof folds or ends over either face.
    let mut stops = vec![from, to];
    let edges = surface
        .outline
        .iter()
        .zip(surface.outline.iter().cycle().skip(1))
        .map(|(a, z)| [*a, *z])
        .chain(surface.lines().into_iter().map(|l| [l.from, l.to]));
    for [a, z] in edges {
        for side in [low, high] {
            let o = at(0.0, side);
            let local = |p: P| {
                let r = [p[0] - o[0], p[1] - o[1]];
                [r[0] * t[0] + r[1] * t[1], r[1] * t[0] - r[0] * t[1]]
            };
            let (a, z) = (local(a), local(z));
            if (a[1] > 0.0) != (z[1] > 0.0) {
                let s = a[0] + (z[0] - a[0]) * a[1] / (a[1] - z[1]);
                if s > from + SHORTEST && s < to - SHORTEST {
                    stops.push(s);
                }
            }
        }
    }
    stops.sort_by(f64::total_cmp);
    stops.dedup_by(|a, b| (*a - *b).abs() < NEAR);
    let height = |s: f64| {
        [low, high]
            .iter()
            .map(|side| {
                surface
                    .underside(at(s, *side))
                    .map_or(wall.height, |z| z - base)
            })
            .fold(f64::MAX, f64::min)
    };
    let out: Vec<[P; 2]> = stops
        .windows(2)
        .map(|w| {
            // Read just inside, so that a step stays a step.
            let (a, z) = (w[0] + NEAR, w[1] - NEAR);
            let (ha, hz) = (height(a), height(z));
            let rise = (hz - ha) / (z - a).max(NEAR);
            [[w[0], ha - rise * NEAR], [w[1], hz + rise * NEAR]]
        })
        .collect();
    if out.iter().flatten().all(|p| p[1] > SHORTEST) {
        out
    } else {
        own
    }
}

/// A place a stud stands at, with its foot and its head.
struct Stud {
    s: f64,
    foot: f64,
    head: f64,
}

fn wall_members(
    snapshot: &Snapshot,
    m: &mut Members<'_>,
    object: &Object,
    rules: &Rules,
) -> Option<()> {
    let wall = Wall::of(snapshot, object)?;
    if wall.leans() || crate::wall::Profile::of(&object.values).is_some() {
        return None;
    }
    let level = structural::level_of(snapshot, object)?;
    let base = level + wall.base_offset;
    let framed: Vec<ObjectId> = object.header.owner.map_or_else(Vec::new, |storey| {
        let systems = spatial::children(snapshot, BEAM_SYSTEM, storey);
        let hosts = systems.iter().filter_map(|o| of(&o.values));
        hosts.map(|(host, _)| host).collect()
    });
    let [before, after] = reach(snapshot, object, &wall, &framed);
    let ends = [-before, wall.length() + after];
    let (low, high) = wall.core_extent();
    let face = Face {
        base,
        side: f64::midpoint(low, high),
        marks: if wall.is_arc() {
            wall.facet_marks()
        } else {
            Vec::new()
        },
        top: top_of(snapshot, object, &wall, base, ends),
        wall,
    };
    let openings: Vec<Insert> = insert::openings_of(snapshot, object.id)
        .into_iter()
        .filter(|i| i.extent().1 > ends[0] && i.extent().0 < ends[1])
        .collect();
    let [[thick, _], [plate, _], _] = m.sections.sizes;
    let flat = std::f64::consts::FRAC_PI_2;
    // The plate on the floor, open at the doors, and those that follow the top.
    let doors: Vec<P> = openings
        .iter()
        .filter(|i| i.sill <= plate)
        .map(|i| [i.extent().0, i.extent().1])
        .collect();
    for [a, z] in without(vec![ends], &doors) {
        face.along(m, [a, plate / 2.0], [z, plate / 2.0], 1, Role::Plate, flat);
    }
    let plates = f64::from(rules.plates) * plate;
    for [a, z] in &face.top {
        let rise = (z[1] - a[1]) / (z[0] - a[0]).max(NEAR);
        let slope = rise.hypot(1.0);
        // Square ends that meet at a fold keep clear of each other.
        let pull = plate / 2.0 * rise.abs() / slope;
        let from = if a[0] > ends[0] + NEAR {
            a[0] + pull
        } else {
            a[0]
        };
        let to = if z[0] < ends[1] - NEAR {
            z[0] - pull
        } else {
            z[0]
        };
        for k in 0..rules.plates {
            let down = (f64::from(k) + 0.5) * plate * slope;
            let height = |s: f64| a[1] + rise * (s - a[0]) - down;
            let (a, z) = ([from, height(from)], [to, height(to)]);
            face.along(m, a, z, 1, Role::Plate, flat);
        }
    }
    let studs = studs(m, &face, &openings, ends, plates, rules);
    for stud in &studs {
        let t = face.wall.tangent_at(stud.s);
        m.add(
            face.point(stud.s, stud.foot),
            face.point(stud.s, stud.head),
            0,
            Role::Stud,
            t[1].atan2(t[0]),
        );
    }
    if let Some(most) = rules.noggings {
        noggings(m, &face, &openings, &studs, thick, most);
    }
    Some(())
}

/// The studs of a wall by their places, and on the way the headers and sills of its openings.
fn studs(
    m: &mut Members<'_>,
    face: &Face,
    openings: &[Insert],
    ends: P,
    plates: f64,
    rules: &Rules,
) -> Vec<Stud> {
    let [[thick, _], [plate, _], [_, header]] = m.sections.sizes;
    let flat = std::f64::consts::FRAC_PI_2;
    // The lower of both sides, so that a stud stays under a sloping plate.
    let under = |s: f64| {
        let h = face
            .height(s - thick / 2.0)
            .min(face.height(s + thick / 2.0));
        if h == f64::MAX { face.height(s) } else { h }.min(face.height(s)) - plates * face.slant(s)
    };
    let mut out: Vec<Stud> = Vec::new();
    let clear = |out: &[Stud], s: f64| {
        s >= ends[0] + thick / 2.0 - NEAR
            && s <= ends[1] - thick / 2.0 + NEAR
            && out.iter().all(|k| (k.s - s).abs() >= thick - NEAR)
            && !openings.iter().any(|i| {
                let (a, z) = i.extent();
                s + thick / 2.0 > a + NEAR && s - thick / 2.0 < z - NEAR
            })
    };
    for i in openings {
        let ((a, z), top) = (i.extent(), i.top());
        // The studs beside the opening that carry the header, then those that run past it.
        let full = |s: f64| (top + header).min(under(s)) - header;
        let over = full(f64::midpoint(a, z)).max(top.min(under(f64::midpoint(a, z))));
        for (s, head) in [
            (a - thick / 2.0, Some(over)),
            (z + thick / 2.0, Some(over)),
            (a - thick * 1.5, None),
            (z + thick * 1.5, None),
        ] {
            if clear(&out, s) {
                let head = head.unwrap_or_else(|| under(s));
                out.push(Stud {
                    s,
                    foot: plate,
                    head,
                });
            }
        }
        let mid = over + header / 2.0;
        let reach = [(a - thick).max(ends[0]), (z + thick).min(ends[1])];
        face.along(m, [reach[0], mid], [reach[1], mid], 2, Role::Header, 0.0);
        if i.sill > plate * 2.0 {
            let mid = i.sill - plate / 2.0;
            face.along(m, [a, mid], [z, mid], 1, Role::Plate, flat);
        }
    }
    let grid = {
        let mut at = Vec::new();
        let mut s = ends[0] + thick / 2.0;
        while s < ends[1] - thick * 1.5 && at.len() < MAX_CROSS {
            at.push(s);
            s += rules.spacing;
        }
        at.push(ends[1] - thick / 2.0);
        at
    };
    for s in grid {
        if clear(&out, s) {
            out.push(Stud {
                s,
                foot: plate,
                head: under(s),
            });
            continue;
        }
        // The short studs above and below an opening keep the spacing.
        let Some(i) = openings.iter().find(|i| {
            let (a, z) = i.extent();
            s > a + thick / 2.0 && s < z - thick / 2.0
        }) else {
            continue;
        };
        let head = i.top() + header;
        if under(s) - head > SHORTEST {
            out.push(Stud {
                s,
                foot: head,
                head: under(s),
            });
        }
        if i.sill > plate * 2.0 {
            out.push(Stud {
                s,
                foot: plate,
                head: i.sill - plate,
            });
        }
    }
    out.retain(|k| k.head - k.foot > SHORTEST);
    out.sort_by(|a, b| a.s.total_cmp(&b.s));
    out
}

/// The rows of short members between the studs.
fn noggings(
    m: &mut Members<'_>,
    face: &Face,
    openings: &[Insert],
    studs: &[Stud],
    thick: f64,
    most: f64,
) {
    let highest = studs.iter().map(|s| s.head).fold(0.0, f64::max);
    let rows = (highest / most - 1.0e-6).ceil().clamp(1.0, 100.0);
    let flat = std::f64::consts::FRAC_PI_2;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a small count"
    )]
    for k in 1..rows as u32 {
        let z = highest * f64::from(k) / rows;
        let there: Vec<&Stud> = studs
            .iter()
            .filter(|s| s.foot < z - thick && s.head > z + thick)
            .collect();
        for w in there.windows(2) {
            let (a, b) = (w[0].s + thick / 2.0, w[1].s - thick / 2.0);
            let open = openings.iter().any(|i| {
                let (from, to) = i.extent();
                from < b - NEAR && to > a + NEAR && z > i.sill - thick && z < i.top() + thick
            });
            if !open {
                face.along(m, [a, z], [b, z], 0, Role::Nogging, flat);
            }
        }
    }
}

/// A line of the cut list: members of one beam system or truss of the same section, role and
/// length.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// The beam system or truss.
    pub source: ObjectId,
    /// The roof or the wall they carry.
    pub host: Option<ObjectId>,
    /// What they are.
    pub role: Role,
    /// Their section.
    pub section: Section,
    /// The length of each, in meters.
    pub length: f64,
    /// How many there are.
    pub count: usize,
}

/// The cut list of every beam system and truss, the longest of each role first; lengths are
/// rounded up to the millimeter.
#[must_use]
pub fn cuts(snapshot: &Snapshot) -> Vec<Cut> {
    let mut out = Vec::new();
    for key in [BEAM_SYSTEM, types::TRUSS] {
        for object in spatial::objects(snapshot, key) {
            let mut counts: BTreeMap<(u32, ObjectId, std::cmp::Reverse<i64>), usize> =
                BTreeMap::new();
            for piece in framing::pieces(snapshot, &object) {
                #[allow(
                    clippy::cast_possible_truncation,
                    reason = "a length in millimeters of at most a kilometer"
                )]
                let length = ((piece.to - piece.from).norm() * 1000.0 - 1.0e-3).ceil() as i64;
                let at = (piece.role as u32, piece.section, std::cmp::Reverse(length));
                *counts.entry(at).or_default() += 1;
            }
            for ((role, section, length), count) in counts {
                let (Some(role), Some(section)) = (
                    Role::ALL.into_iter().find(|r| *r as u32 == role),
                    structural::section(snapshot, section),
                ) else {
                    continue;
                };
                #[allow(clippy::cast_precision_loss, reason = "a length in millimeters")]
                let length = length.0 as f64 / 1000.0;
                out.push(Cut {
                    source: object.id,
                    host: of(&object.values).map(|(h, _)| h),
                    role,
                    section,
                    length,
                    count,
                });
            }
        }
    }
    out
}

/// The word for `role` in `language`.
#[must_use]
pub fn role_name(role: Role, language: &str) -> &'static str {
    let (en, tr) = match role {
        Role::Joist => ("Joist", "Kiriş"),
        Role::Chord => ("Chord", "Başlık çubuğu"),
        Role::Web => ("Web member", "Örgü çubuğu"),
        Role::Rafter => ("Rafter", "Mertek"),
        Role::Purlin => ("Purlin", "Aşık"),
        Role::Ridge => ("Ridge beam", "Mahya kirişi"),
        Role::Hip => ("Hip or valley beam", "Eğik mahya veya dere kirişi"),
        Role::Post => ("Post", "Baba"),
        Role::Stud => ("Stud", "Dikme"),
        Role::Plate => ("Plate", "Başlık"),
        Role::Nogging => ("Nogging", "Ara kayıt"),
        Role::Header => ("Header", "Lento"),
        Role::Plank => ("Slab unit", "Döşeme elemanı"),
        Role::Sheet => ("Profiled sheet", "Trapez sac"),
    };
    if language.starts_with("tr") { tr } else { en }
}
