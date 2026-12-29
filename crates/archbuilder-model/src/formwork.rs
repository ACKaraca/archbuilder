//! The formwork of concrete and the scaffolding, derived and never stored.
//!
//! The measurement method:
//!
//! - **Sides:** the upright faces of columns, walls, beams, floor edges and foundations, less what
//!   touches another concrete body. A face two bodies have in one plane counts once: for the
//!   column before the wall, the wall before the beam, the beam before the floor.
//! - **Undersides:** those of floors, beams and what a wall has over an opening, less what stands
//!   on or runs into another concrete body. What lies on the ground has none.
//! - **Stairs:** the sloped underside, the risers and the two strings of the runs; the underside of
//!   landings and turning treads.
//! - **Falsework:** the underside of a floor or a beam times the clear height under it, down to
//!   the next floor or to the ground at elevation 0.
//! - **Facade scaffold:** the outer outline of the walls of a storey above the ground times the
//!   height of the storey.
//!
//! Concrete is what the class of the material says; a floor whose core does not say what it is of
//! counts too.
// shortcut: a leaning column takes its outline along its axis whole and piles have no formwork;
// refine when a project needs them measured to the contact.

use arc_base::{Limits, ObjectId, Tolerance};
use arc_doc::{Object, Snapshot};
use arc_geom::{BooleanOp, Region};

use crate::element_type as et;
use crate::floor::Derived;
use crate::foundation::{Foundation, FoundationKind};
use crate::material::{Class, Library, Material};
use crate::types::{BEAM, COLUMN, FLOOR, FOUNDATION, STAIR, WALL};
use crate::{bodies, cleanup, foundation, profile, spatial, stair, structural};

type P = [f64; 2];

/// How far beside a face its neighbor is looked for, in meters.
const BESIDE: f64 = 0.005;
/// A clear height under which nothing is propped: the body lies on the ground.
const LEAST_CLEAR: f64 = 0.3;

/// What a row of the table is of. A face two kinds share belongs to the first of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A column.
    Column,
    /// A wall.
    Wall,
    /// A beam.
    Beam,
    /// A floor.
    Floor,
    /// A foundation.
    Foundation,
    /// A stair.
    Stair,
    /// The facade of a storey.
    Facade,
}

/// The formwork of one element, or the scaffold of one storey.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The element, or the storey of a facade.
    pub id: ObjectId,
    /// What it is.
    pub kind: Kind,
    /// Its storey.
    pub storey: Option<ObjectId>,
    /// The formwork under it, in square meters.
    pub soffit: f64,
    /// The formwork beside it, in square meters.
    pub sides: f64,
    /// The space that is propped under it, in cubic meters.
    pub falsework: f64,
    /// The face of the scaffold, in square meters.
    pub scaffold: f64,
}

/// A part of a concrete body: a region of plan over a range of heights.
struct Unit {
    /// The body in the list of lines.
    body: usize,
    kind: Kind,
    region: Region,
    rings: Vec<Vec<P>>,
    low: P,
    high: P,
    z: (f64, f64),
}

impl Unit {
    fn new(body: usize, kind: Kind, region: Region, z: (f64, f64)) -> Option<Self> {
        let rings: Vec<Vec<P>> = cleanup::flatten_parts(&region)
            .into_iter()
            .flat_map(|(outer, holes)| std::iter::once(outer).chain(holes))
            .collect();
        let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in rings.iter().flatten() {
            for k in 0..2 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
        (z.1 - z.0 > BESIDE && !rings.is_empty()).then_some(Self {
            body,
            kind,
            region,
            rings,
            low,
            high,
            z,
        })
    }

    fn edges(&self) -> impl Iterator<Item = (P, P)> {
        self.rings
            .iter()
            .flat_map(|r| r.iter().copied().zip(r.iter().copied().cycle().skip(1)))
    }

    fn contains(&self, p: P) -> bool {
        self.edges()
            .filter(|(a, b)| (a[1] > p[1]) != (b[1] > p[1]))
            .filter(|(a, b)| p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
            .count()
            % 2
            == 1
    }

    fn near(&self, other: &Self) -> bool {
        (0..2)
            .all(|k| self.low[k] <= other.high[k] + BESIDE && other.low[k] <= self.high[k] + BESIDE)
    }

    /// The parts of the segment from `a` to `b` inside, as shares of it.
    fn along(&self, a: P, b: P) -> Vec<(f64, f64)> {
        let d = [b[0] - a[0], b[1] - a[1]];
        let mut at = vec![0.0, 1.0];
        for (p, q) in self.edges() {
            let e = [q[0] - p[0], q[1] - p[1]];
            let cross = d[0] * e[1] - d[1] * e[0];
            if cross == 0.0 {
                continue;
            }
            let w = [p[0] - a[0], p[1] - a[1]];
            let t = (w[0] * e[1] - w[1] * e[0]) / cross;
            let s = (w[0] * d[1] - w[1] * d[0]) / cross;
            if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s) {
                at.push(t);
            }
        }
        at.sort_by(f64::total_cmp);
        at.windows(2)
            .filter(|w| w[1] > w[0])
            .filter(|w| {
                let t = f64::midpoint(w[0], w[1]);
                self.contains([a[0] + d[0] * t, a[1] + d[1] * t])
            })
            .map(|w| (w[0], w[1]))
            .collect()
    }

    /// Whether a face this and `other` have in one plane is this one's.
    fn before(&self, other: &Self) -> bool {
        (self.kind, self.body) < (other.kind, other.body)
    }
}

/// The area of the upright faces of `unit` nothing of `others` touches.
fn sides(unit: &Unit, others: &[&Unit]) -> f64 {
    let mut sum = 0.0;
    for (a, b) in unit.edges() {
        let d = [b[0] - a[0], b[1] - a[1]];
        let length = d[0].hypot(d[1]);
        if length <= 1.0e-6 {
            continue;
        }
        let n = [-d[1] / length * BESIDE, d[0] / length * BESIDE];
        let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
        let left = unit.contains([middle[0] + n[0], middle[1] + n[1]]);
        let out = if left { [-n[0], -n[1]] } else { n };
        let beside = |p: P, side: f64| [p[0] + out[0] * side, p[1] + out[1] * side];
        // What hides a part of the face, as shares of its length and heights.
        let mut hidden: Vec<((f64, f64), (f64, f64))> = Vec::new();
        for other in others {
            let z = (other.z.0.max(unit.z.0), other.z.1.min(unit.z.1));
            if z.1 <= z.0 {
                continue;
            }
            let outside = other.along(beside(a, 1.0), beside(b, 1.0));
            hidden.extend(outside.into_iter().map(|t| (t, z)));
            if other.body != unit.body && other.before(unit) {
                let inside = other.along(beside(a, -1.0), beside(b, -1.0));
                hidden.extend(inside.into_iter().map(|t| (t, z)));
            }
        }
        let mut at: Vec<f64> = hidden.iter().flat_map(|(t, _)| [t.0, t.1]).collect();
        at.extend([0.0, 1.0]);
        at.sort_by(f64::total_cmp);
        for w in at.windows(2) {
            let t = f64::midpoint(w[0], w[1]);
            let mut bands: Vec<(f64, f64)> = hidden
                .iter()
                .filter(|(s, _)| s.0 <= t && t <= s.1)
                .map(|(_, z)| *z)
                .collect();
            bands.sort_by(|p, q| p.0.total_cmp(&q.0));
            let (mut free, mut top) = (0.0, unit.z.0);
            for (low, high) in bands {
                free += (low - top).max(0.0);
                top = top.max(high);
            }
            sum += (free + (unit.z.1 - top).max(0.0)) * (w[1] - w[0]) * length;
        }
    }
    sum
}

pub(crate) fn combined(a: &Region, b: &Region, op: BooleanOp) -> Option<Region> {
    match arc_geom::boolean(a, b, op, &Tolerance::DEFAULT, &Limits::DEFAULT) {
        Ok(region) => region,
        // What cannot be cut stays whole, and what cannot be shared is not.
        Err(_) => (op == BooleanOp::Difference).then(|| a.clone()),
    }
}

/// The underside of `unit` that nothing of `others` holds.
fn underside(unit: &Unit, others: &[&Unit]) -> Option<Region> {
    let z = unit.z.0;
    let at = |u: &Unit, z: f64| u.z.0 < z && z < u.z.1;
    others
        .iter()
        .filter(|u| {
            at(u, z - BESIDE) || (u.body != unit.body && u.before(unit) && at(u, z + BESIDE))
        })
        .try_fold(unit.region.clone(), |rest, u| {
            combined(&rest, &u.region, BooleanOp::Difference)
        })
}

/// What `under`, an underside at the elevation `z`, is propped on: its area less what lies on the
/// ground, and the space under it down to the floors `tops`, highest first, or the ground.
fn propped(under: Region, z: f64, tops: &[(Region, f64)]) -> (f64, f64) {
    let (mut area, mut space) = (0.0, 0.0);
    let mut add = |plan: f64, clear: f64| {
        if clear >= LEAST_CLEAR {
            area += plan;
            space += plan * clear;
        }
    };
    let mut rest = Some(under);
    for (floor, top) in tops.iter().filter(|(_, top)| *top <= z) {
        let Some(left) = &rest else { break };
        if let Some(shared) = combined(left, floor, BooleanOp::Intersection) {
            add(bodies::area(&shared), z - top);
            rest = combined(left, floor, BooleanOp::Difference);
        }
    }
    if let Some(left) = rest {
        add(bodies::area(&left), z);
    }
    (area, space)
}

/// Whether the material `name` is concrete.
fn is_concrete(library: &Library, name: &str) -> bool {
    library.get(name).map_or_else(
        || Material::guess(name).class == Class::Concrete,
        |m| m.class == Class::Concrete,
    )
}

pub(crate) fn layers(snapshot: &Snapshot, object: &Object) -> Vec<et::Layer> {
    et::type_of_object(snapshot, object)
        .and_then(|(_, t)| et::Layers::from_values(&t.values))
        .map(|l| l.layers)
        .unwrap_or_default()
}

/// The range of heights of the concrete of a floor with its top at `top`.
fn slab(
    snapshot: &Snapshot,
    library: &Library,
    object: &Object,
    d: &Derived,
) -> Option<(f64, f64)> {
    let (low, high) = d.z_range();
    let layers = layers(snapshot, object);
    let whole: f64 = layers.iter().map(|l| l.thickness).sum();
    // A sloped slab by its middle.
    let thickness = if whole > 0.0 { whole } else { high - low };
    let top = f64::midpoint(low, high) + thickness.min(high - low) / 2.0;
    let mut z = top;
    let mut of: Option<(f64, f64)> = None;
    for layer in &layers {
        let next = z - layer.thickness;
        if layer.thickness > 0.0 && is_concrete(library, &layer.material) {
            of = Some((next, of.map_or(z, |o| o.1)));
        }
        z = next;
    }
    let unsaid = layers.iter().all(|l| {
        let name = l.material.trim();
        library
            .get(name)
            .map_or_else(|| Material::guess(name).class, |m| m.class)
            == Class::Generic
    });
    of.or_else(|| unsaid.then_some((top - thickness, top)))
}

/// The parts in plan and height of the concrete of a foundation; none for piles.
fn footing(snapshot: &Snapshot, object: &Object) -> Vec<(Region, (f64, f64))> {
    let (Some(d), Some(body)) = (
        Foundation::from_values(&object.values),
        foundation::body(snapshot, object),
    ) else {
        return Vec::new();
    };
    let base = |low: f64| (low, low + d.thickness);
    let z = match d.kind {
        FoundationKind::Pile => return Vec::new(),
        FoundationKind::PileCap => base(body.z.1 - d.thickness),
        _ => base(body.z.0),
    };
    // The first outline of a pile cap is the cap, the others are its piles.
    let count = if d.kind == FoundationKind::PileCap {
        1
    } else {
        body.outlines.len()
    };
    let outlines = body.outlines.iter().take(count);
    outlines
        .filter_map(|o| Some((bodies::region(o)?, z)))
        .collect()
}

/// The concrete bodies of a snapshot, taken together.
#[derive(Default)]
struct Bodies {
    lines: Vec<Line>,
    units: Vec<Unit>,
}

impl Bodies {
    fn add(&mut self, object: &Object, kind: Kind, parts: Vec<(Region, (f64, f64))>, sides: f64) {
        let body = self.lines.len();
        let before = self.units.len();
        self.units.extend(
            parts
                .into_iter()
                .filter_map(|(region, z)| Unit::new(body, kind, region, z)),
        );
        if self.units.len() == before && sides <= 0.0 {
            return;
        }
        self.lines.push(Line {
            id: object.id,
            kind,
            storey: object.header.owner,
            soffit: 0.0,
            sides,
            falsework: 0.0,
            scaffold: 0.0,
        });
    }

    fn of(snapshot: &Snapshot, library: &Library) -> Self {
        let mut out = Self::default();
        let plain = |object: &Object| -> Vec<_> {
            bodies::spaces(snapshot, object)
                .into_iter()
                .map(|s| (s.region, s.z))
                .collect()
        };
        for (key, kind) in [(COLUMN, Kind::Column), (BEAM, Kind::Beam)] {
            for object in spatial::objects(snapshot, key) {
                let Some(body) = structural::plain_body(snapshot, &object)
                    .filter(|b| b.section.class == profile::Material::Concrete)
                else {
                    continue;
                };
                let parts = plain(&object);
                let around = if parts.is_empty() {
                    body.section
                        .loops()
                        .first()
                        .map_or(0.0, |r| perimeter(r) * body.length)
                } else {
                    0.0
                };
                out.add(&object, kind, parts, around);
            }
        }
        for object in spatial::objects(snapshot, WALL) {
            let concrete: Vec<bool> = layers(snapshot, &object)
                .iter()
                .map(|l| is_concrete(library, &l.material))
                .collect();
            if !concrete.contains(&true) {
                continue;
            }
            let parts = match cleanup::layer_parts(snapshot, &object, true) {
                Some(parts) => parts
                    .iter()
                    .filter(|p| concrete.get(p.layer).copied().unwrap_or(false))
                    .map(|p| (p.region.clone(), p.z))
                    .collect(),
                None => plain(&object),
            };
            out.add(&object, Kind::Wall, parts, 0.0);
        }
        for object in spatial::objects(snapshot, FLOOR) {
            let part = Derived::plain(snapshot, &object).and_then(|d| {
                let z = slab(snapshot, library, &object, &d)?;
                Some((d.boundary.region().ok()?, z))
            });
            out.add(&object, Kind::Floor, part.into_iter().collect(), 0.0);
        }
        for object in spatial::objects(snapshot, FOUNDATION) {
            // The stem of a retaining wall by its two faces.
            let stem = Foundation::from_values(&object.values)
                .filter(|d| d.kind == FoundationKind::RetainingWall)
                .zip(foundation::body(snapshot, &object))
                .map_or(0.0, |(d, body)| 2.0 * body.length * d.length);
            out.add(&object, Kind::Foundation, footing(snapshot, &object), stem);
        }
        out
    }
}

fn perimeter(ring: &[P]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
        .sum()
}

/// The scaffolds of the facades, storey by storey.
fn facades(snapshot: &Snapshot) -> Vec<Line> {
    let mut out = Vec::new();
    for building in spatial::buildings(snapshot) {
        for level in spatial::storeys(snapshot, building.id) {
            if level.elevation() < -0.01 {
                continue;
            }
            let rings = cleanup::storey_footprint(snapshot, level.storey.id);
            let regions: Vec<_> = rings
                .iter()
                .map(|r| crate::floor::Boundary::polygons(vec![r.clone()]))
                .collect();
            // Walls that stand free inside a ring of others are no facade.
            let around: f64 = (0..rings.len())
                .filter(|k| {
                    let first = rings[*k].first();
                    !first.is_some_and(|p| {
                        (0..rings.len()).any(|other| other != *k && regions[other].contains(*p))
                    })
                })
                .map(|k| perimeter(&rings[k]))
                .sum();
            if around > 0.0 {
                out.push(Line {
                    id: level.storey.id,
                    kind: Kind::Facade,
                    storey: Some(level.storey.id),
                    soffit: 0.0,
                    sides: 0.0,
                    falsework: 0.0,
                    scaffold: around * spatial::default_wall_height(snapshot, &level.storey),
                });
            }
        }
    }
    out
}

/// The formwork of every concrete element of `snapshot` and the scaffold of every storey.
#[must_use]
pub fn lines(snapshot: &Snapshot) -> Vec<Line> {
    let library = Library::of(snapshot);
    let Bodies { mut lines, units } = Bodies::of(snapshot, &library);
    // What props stand on: every floor, whatever it is of, highest first.
    let mut tops: Vec<(Region, f64)> = spatial::objects(snapshot, FLOOR)
        .iter()
        .filter_map(|o| Derived::plain(snapshot, o))
        .filter_map(|d| Some((d.boundary.region().ok()?, d.z_range().1)))
        .collect();
    tops.sort_by(|a, b| b.1.total_cmp(&a.1));
    // A wall stands on its lowest parts; those over an opening have an underside.
    let mut feet = vec![f64::MAX; lines.len()];
    for u in &units {
        feet[u.body] = feet[u.body].min(u.z.0);
    }
    for (k, unit) in units.iter().enumerate() {
        let others: Vec<&Unit> = units
            .iter()
            .enumerate()
            .filter(|(other, u)| *other != k && u.near(unit))
            .map(|(_, u)| u)
            .collect();
        let line = &mut lines[unit.body];
        line.sides += sides(unit, &others);
        let hangs = match unit.kind {
            Kind::Beam | Kind::Floor => true,
            Kind::Wall => unit.z.0 > feet[unit.body] + BESIDE,
            _ => false,
        };
        if !hangs {
            continue;
        }
        let Some(under) = underside(unit, &others) else {
            continue;
        };
        if unit.kind == Kind::Wall {
            line.soffit += bodies::area(&under);
        } else {
            let (area, space) = propped(under, unit.z.0, &tops);
            line.soffit += area;
            line.falsework += space;
        }
    }
    for object in spatial::objects(snapshot, STAIR) {
        let layout = stair::Placed::of(snapshot, &object).and_then(|p| p.layout.ok());
        if let Some(layout) = layout {
            let (soffit, sides) = layout.formwork();
            lines.push(Line {
                id: object.id,
                kind: Kind::Stair,
                storey: object.header.owner,
                soffit,
                sides,
                falsework: 0.0,
                scaffold: 0.0,
            });
        }
    }
    lines.retain(|l| l.soffit + l.sides > 0.0);
    lines.extend(facades(snapshot));
    lines.sort_by_key(|l| l.kind);
    lines
}

/// The name of `kind` in the language of the project.
#[must_use]
pub fn kind_name(snapshot: &Snapshot, kind: Kind) -> String {
    let (english, turkish) = match kind {
        Kind::Column => ("Column", "Kolon"),
        Kind::Wall => ("Wall", "Perde"),
        Kind::Beam => ("Beam", "Kiriş"),
        Kind::Floor => ("Floor", "Döşeme"),
        Kind::Foundation => ("Foundation", "Temel"),
        Kind::Stair => ("Stair", "Merdiven"),
        Kind::Facade => ("Facade scaffold", "Cephe iskelesi"),
    };
    crate::schedule_docs::word(snapshot, english, turkish)
}
