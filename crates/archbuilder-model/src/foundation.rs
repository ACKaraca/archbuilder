//! Foundations: isolated footings (alone or under a column), strip footings (along a path or
//! under a wall), rafts, piles and pile caps. One record kind, `archbuilder.foundation`; the
//! solids follow from it and from the column or wall it stands under.

use arc_base::math::Point3;
use arc_base::{Limits, ObjectId, Tolerance};
use arc_doc::{Bound, FieldDecl, Object, Snapshot, Value, ValueType};
use arc_geom::Polyhedron;

use crate::profile::{self, Section};
use crate::spatial;
use crate::structural::{self, Body, Column};
use crate::transform::Xform;
use crate::types::{
    self, COLUMN, WALL, angle_field, coded_field, foundation as f, length_field, name_field,
    pinned_field, real,
};
use crate::wall::Wall;

/// The range of a plan size or a pile diameter, in meters.
pub const SIZE_RANGE: (f64, f64) = (0.05, 200.0);
/// The range of a thickness, in meters.
pub const THICKNESS_RANGE: (f64, f64) = (0.05, 20.0);
/// The range of a pile's length, in meters.
pub const PILE_LENGTH_RANGE: (f64, f64) = (0.5, 200.0);
/// The most points of a strip's path or a raft's boundary.
pub const MAX_PATH: usize = 200;
/// The most piles along one side of a cap.
pub const MAX_PILES: i64 = 20;
/// The sides of the polygon a round pile is made of.
const PILE_SIDES: u32 = 24;

coded! {
    /// What a foundation is.
    FoundationKind {
        /// A pad under a point or a column.
        #[default]
        Isolated = 0, "isolated";
        /// A continuous footing along a path or under a wall.
        Strip = 1, "strip";
        /// A slab foundation inside a boundary.
        Raft = 2, "raft";
        /// A cap on a group of piles.
        PileCap = 3, "pile_cap";
        /// A single pile.
        Pile = 4, "pile";
        /// A wall that holds back the ground: a base along a path and a stem that thins upward.
        RetainingWall = 5, "retaining_wall";
    }
}

/// The authored data of a foundation, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Foundation {
    /// What it is.
    pub kind: FoundationKind,
    /// The middle of a footing, cap or pile without a column.
    pub at: [f64; 2],
    /// The rotation in plan, in radians.
    pub rotation: f64,
    /// The x size of a pad or cap, the width of a strip, the diameter of a pile.
    pub width: f64,
    /// The y size of a pad or cap, the length of a pile, the height of a retaining wall's stem.
    pub length: f64,
    /// The thickness of a pad, strip, raft or cap.
    pub thickness: f64,
    /// The top above the storey's level (or above the base of the column or wall it is under).
    pub top_offset: f64,
    /// A strip's path or a raft's boundary; a path whose ends meet is closed.
    pub path: Vec<[f64; 2]>,
    /// The column a footing, cap or pile stands under.
    pub column: Option<ObjectId>,
    /// The wall a strip runs under.
    pub wall: Option<ObjectId>,
    /// Piles along the cap's x.
    pub piles_x: i64,
    /// Piles along the cap's y.
    pub piles_y: i64,
    /// The distance between pile centers.
    pub spacing: f64,
    /// The diameter of the cap's piles.
    pub pile_diameter: f64,
    /// The length of the cap's piles.
    pub pile_length: f64,
    /// The thickness of a retaining wall's stem at its top.
    pub stem_top: f64,
    /// Its thickness at the base.
    pub stem_bottom: f64,
    /// How far the base reaches in front of the stem, to the left of the path.
    pub toe: f64,
}

impl Default for Foundation {
    fn default() -> Self {
        Self {
            kind: FoundationKind::Isolated,
            at: [0.0, 0.0],
            rotation: 0.0,
            width: 1.5,
            length: 1.5,
            thickness: 0.5,
            top_offset: 0.0,
            path: Vec::new(),
            column: None,
            wall: None,
            piles_x: 2,
            piles_y: 2,
            spacing: 1.2,
            pile_diameter: 0.4,
            pile_length: 10.0,
            stem_top: 0.25,
            stem_bottom: 0.4,
            toe: 0.6,
        }
    }
}

fn within(v: f64, (lo, hi): (f64, f64)) -> bool {
    v.is_finite() && v >= lo && v <= hi
}

impl Foundation {
    /// The foundation of a record's field values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let d = Self::default();
        let m = |at, or| types::meters(values, at).unwrap_or(or);
        let reference = |at: usize| match values.get(at) {
            Some(Some(Value::Reference(id))) => Some(*id),
            _ => None,
        };
        let count = |at: usize, or| match values.get(at) {
            Some(Some(Value::I64(n))) => *n,
            _ => or,
        };
        let path = match values.get(f::PATH) {
            Some(Some(Value::List(items))) => items
                .iter()
                .take(MAX_PATH)
                .filter_map(|v| match v {
                    Value::Record(r) => Some([types::meters(r, 0)?, types::meters(r, 1)?]),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        Some(Self {
            kind: FoundationKind::of_field(values, f::KIND),
            at: [types::meters(values, f::X)?, types::meters(values, f::Y)?],
            rotation: match values.get(f::ROTATION) {
                Some(Some(Value::Quantity(q))) => q.value(),
                _ => 0.0,
            },
            width: m(f::WIDTH, d.width),
            length: m(f::LENGTH, d.length),
            thickness: m(f::THICKNESS, d.thickness),
            top_offset: m(f::TOP_OFFSET, 0.0),
            path,
            column: reference(f::COLUMN),
            wall: reference(f::WALL),
            piles_x: count(f::PILES_X, d.piles_x),
            piles_y: count(f::PILES_Y, d.piles_y),
            spacing: m(f::SPACING, d.spacing),
            pile_diameter: m(f::PILE_DIAMETER, d.pile_diameter),
            pile_length: m(f::PILE_LENGTH, d.pile_length),
            stem_top: m(f::STEM_TOP, d.stem_top),
            stem_bottom: m(f::STEM_BOTTOM, d.stem_bottom),
            toe: m(f::TOE, d.toe),
        })
    }

    /// The field values of a record of this foundation named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let l = |v| Some(types::length(v));
        let path = (!self.path.is_empty()).then(|| {
            Value::List(
                self.path
                    .iter()
                    .map(|p| Value::Record(vec![l(p[0]), l(p[1])]))
                    .collect(),
            )
        });
        vec![
            Some(Value::String(name.to_owned())),
            Some(Value::Enum(self.kind.code())),
            l(self.at[0]),
            l(self.at[1]),
            Some(types::angle(self.rotation)),
            l(self.width),
            l(self.length),
            l(self.thickness),
            l(self.top_offset),
            path,
            self.column.map(Value::Reference),
            self.wall.map(Value::Reference),
            Some(Value::I64(self.piles_x)),
            Some(Value::I64(self.piles_y)),
            l(self.spacing),
            l(self.pile_diameter),
            l(self.pile_length),
        ]
    }

    /// Whether the piles of a cap lie under it.
    #[must_use]
    pub fn piles_fit(&self) -> bool {
        #[allow(clippy::cast_precision_loss, reason = "a pile count")]
        let reach = |n: i64| (n.max(1) - 1) as f64 * self.spacing + self.pile_diameter;
        self.kind != FoundationKind::PileCap
            || (reach(self.piles_x) <= self.width + 1.0e-6
                && reach(self.piles_y) <= self.length + 1.0e-6)
    }

    /// Whether every size is in its range.
    #[must_use]
    pub fn sizes_ok(&self) -> bool {
        let coordinates = self
            .path
            .iter()
            .chain([&self.at])
            .all(|p| p.iter().all(|v| within(*v, types::COORDINATE_RANGE)));
        let path = match self.kind {
            FoundationKind::Strip => self.wall.is_some() || self.path.len() >= 2,
            FoundationKind::RetainingWall => {
                self.path.len() >= 2
                    && within(self.stem_top, SIZE_RANGE)
                    && within(self.stem_bottom, SIZE_RANGE)
                    && self.toe >= 0.0
                    && self.toe + self.stem_bottom.max(self.stem_top) <= self.width + 1.0e-6
            }
            FoundationKind::Raft => self.path.len() >= 3,
            _ => true,
        };
        let piles = self.kind != FoundationKind::PileCap
            || ((1..=MAX_PILES).contains(&self.piles_x)
                && (1..=MAX_PILES).contains(&self.piles_y)
                && within(self.pile_diameter, SIZE_RANGE)
                && within(self.pile_length, PILE_LENGTH_RANGE)
                && self.spacing >= self.pile_diameter
                && within(self.spacing, SIZE_RANGE));
        let length = if self.kind == FoundationKind::Pile {
            within(self.length, PILE_LENGTH_RANGE)
        } else {
            within(self.length, SIZE_RANGE)
        };
        coordinates
            && path
            && piles
            && length
            && self.path.len() <= MAX_PATH
            && self.rotation.is_finite()
            && within(self.width, SIZE_RANGE)
            && within(self.thickness, THICKNESS_RANGE)
            && within(self.top_offset, structural::OFFSET_RANGE)
    }

    /// The foundation under the plane motion `xf`.
    #[must_use]
    pub fn moved(&self, xf: &Xform) -> Self {
        let (s, c) = self.rotation.sin_cos();
        let at = xf.point(self.at);
        let ahead = xf.point([self.at[0] + c, self.at[1] + s]);
        Self {
            at,
            rotation: (ahead[1] - at[1]).atan2(ahead[0] - at[0]),
            path: {
                let mut path: Vec<[f64; 2]> = self.path.iter().map(|p| xf.point(*p)).collect();
                // The front of a mirrored retaining wall stays to the left of its path.
                if self.kind == FoundationKind::RetainingWall && xf.reflects() {
                    path.reverse();
                }
                path
            },
            ..self.clone()
        }
    }
}

/// The record of type `key` that `id` names, if it is one.
fn of_type(snapshot: &Snapshot, id: ObjectId, key: &str) -> Option<std::sync::Arc<Object>> {
    (spatial::type_of(snapshot, id).as_deref() == Some(key))
        .then(|| spatial::get(snapshot, id))
        .flatten()
}

/// The offset of the path `points` by `d` to its left, corners mitered (at most four times `d`).
fn offset(points: &[[f64; 2]], d: f64, closed: bool) -> Vec<[f64; 2]> {
    let n = points.len();
    let normal = |a: usize| {
        let (p, q) = (points[a % n], points[(a + 1) % n]);
        let len = (q[0] - p[0]).hypot(q[1] - p[1]).max(1.0e-9);
        [-(q[1] - p[1]) / len, (q[0] - p[0]) / len]
    };
    (0..n)
        .map(|k| {
            let before = (closed || k > 0).then(|| normal(k + n - 1));
            let after = (closed || k + 1 < n).then(|| normal(k));
            let (a, b) = match (before, after) {
                (Some(a), Some(b)) => (a, b),
                (Some(a), None) | (None, Some(a)) => (a, a),
                (None, None) => ([0.0, 0.0], [0.0, 0.0]),
            };
            let scale = d / (1.0 + a[0] * b[0] + a[1] * b[1]).max(0.125);
            [
                points[k][0] + (a[0] + b[0]) * scale,
                points[k][1] + (a[1] + b[1]) * scale,
            ]
        })
        .collect()
}

fn signed_area(ring: &[[f64; 2]]) -> f64 {
    crate::floor::signed_area(ring)
}

/// The plan quads of a strip of `width` along `path`, one for each segment, meeting in mitres.
fn strip_quads(path: &[[f64; 2]], width: f64) -> Vec<Vec<[f64; 2]>> {
    band(path, width / 2.0, -width / 2.0)
}

/// The plan quads between the lines `left` and `right` to the left of `path`, one for each segment,
/// meeting in mitres.
fn band(path: &[[f64; 2]], left: f64, right: f64) -> Vec<Vec<[f64; 2]>> {
    let mut points: Vec<[f64; 2]> = Vec::new();
    for p in path {
        if points
            .last()
            .is_none_or(|q| (q[0] - p[0]).hypot(q[1] - p[1]) > 1.0e-3)
        {
            points.push(*p);
        }
    }
    let closed = points.len() > 3
        && points
            .first()
            .zip(points.last())
            .is_some_and(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) <= 1.0e-3);
    if closed {
        points.pop();
    }
    let n = points.len();
    if n < 2 {
        return Vec::new();
    }
    let left = offset(&points, left, closed);
    let right = offset(&points, right, closed);
    (0..if closed { n } else { n - 1 })
        .map(|k| {
            let next = (k + 1) % n;
            vec![right[k], right[next], left[next], left[k]]
        })
        .collect()
}

fn circle(c: [f64; 2], radius: f64) -> Vec<[f64; 2]> {
    (0..PILE_SIDES)
        .map(|k| {
            let t = std::f64::consts::TAU * f64::from(k) / f64::from(PILE_SIDES);
            [c[0] + radius * t.cos(), c[1] + radius * t.sin()]
        })
        .collect()
}

/// The vertical prism over the plan ring between `z0` and `z1`.
fn prism(ring: &[[f64; 2]], z0: f64, z1: f64) -> Option<Polyhedron> {
    let mut points = ring.to_vec();
    if signed_area(&points) < 0.0 {
        points.reverse();
    }
    let region = crate::floor::Boundary::polygons(vec![points])
        .region()
        .ok()?;
    arc_geom::prism(
        &region,
        z0,
        z1 - z0,
        0.01,
        &Tolerance::DEFAULT,
        &Limits::DEFAULT,
    )
    .ok()
}

/// Where a foundation stands: its middle, its rotation, its path and the elevation of its top.
struct Place {
    at: [f64; 2],
    rotation: f64,
    path: Vec<[f64; 2]>,
    top: f64,
}

/// The middle line of a straight wall's footprint: its baseline may run along a face.
#[must_use]
pub fn middle_line(w: &Wall) -> [[f64; 2]; 2] {
    let across = [w.end[0] - w.start[0], w.end[1] - w.start[1]];
    let len = across[0].hypot(across[1]).max(1.0e-9);
    let v = [-across[1] / len, across[0] / len];
    let ring = w.plain_footprint();
    let offsets = ring
        .iter()
        .map(|p| (p[0] - w.start[0]) * v[0] + (p[1] - w.start[1]) * v[1]);
    let (lo, hi) = offsets.fold((f64::MAX, f64::MIN), |(lo, hi), o| (lo.min(o), hi.max(o)));
    let shift = if lo <= hi { (lo + hi) / 2.0 } else { 0.0 };
    [w.start, w.end].map(|p| [p[0] + v[0] * shift, p[1] + v[1] * shift])
}

fn place(snapshot: &Snapshot, object: &Object, d: &Foundation) -> Option<Place> {
    let level = structural::level_of(snapshot, object)?;
    let mut out = Place {
        at: d.at,
        rotation: d.rotation,
        path: d.path.clone(),
        top: level + d.top_offset,
    };
    if let Some(column) = d.column.and_then(|id| of_type(snapshot, id, COLUMN)) {
        let c = Column::from_values(&column.values)?;
        let section = structural::section(snapshot, c.section)?;
        out.at = c.center(&section);
        out.rotation = c.rotation + d.rotation;
        out.top = structural::level_of(snapshot, &column)? + c.base_offset + d.top_offset;
    }
    if let Some(wall) = d.wall.and_then(|id| of_type(snapshot, id, WALL)) {
        let w = Wall::from_values(&wall.values)?;
        out.path = middle_line(&w).to_vec();
        out.top = structural::level_of(snapshot, &wall)? + w.base_offset + d.top_offset;
    }
    Some(out)
}

/// The record of `object` standing on its own, where it is now: what a copy of a foundation under
/// a column or wall takes, which must not stay tied to the original's host.
#[must_use]
pub fn detached(snapshot: &Snapshot, object: &Object) -> Option<Vec<Option<Value>>> {
    let mut d = Foundation::from_values(&object.values)?;
    if d.column.is_none() && d.wall.is_none() {
        return Some(object.values.clone());
    }
    let p = place(snapshot, object, &d)?;
    d.at = p.at;
    d.rotation = p.rotation;
    d.path = p.path;
    d.top_offset = p.top - structural::level_of(snapshot, object)?;
    (d.column, d.wall) = (None, None);
    let mut values = d.values(types::text(&object.values, f::NAME).unwrap_or_default());
    values.extend(object.values.iter().skip(values.len()).cloned());
    Some(values)
}

/// Concrete volume, in cubic metres, from the plan area (the cross section for a strip) and the
/// length.
fn volume(d: &Foundation, area: f64, length: f64) -> f64 {
    match d.kind {
        FoundationKind::Strip | FoundationKind::RetainingWall => area * length,
        FoundationKind::Raft => area * d.thickness,
        FoundationKind::Pile => area * d.length,
        FoundationKind::Isolated => area * d.thickness,
        FoundationKind::PileCap => {
            let piles = std::f64::consts::PI * d.pile_diameter * d.pile_diameter / 4.0;
            #[allow(clippy::cast_precision_loss, reason = "at most four hundred piles")]
            let count = (d.piles_x * d.piles_y) as f64;
            area * d.thickness + piles * d.pile_length * count
        }
    }
}

/// The stem of the retaining wall `d` over its base, one solid for each segment of the path, and the
/// front and the back edge of its top in plan.
#[allow(clippy::type_complexity, reason = "one caller")]
fn stem(d: &Foundation, p: &Place) -> Option<(Vec<Polyhedron>, Vec<[[f64; 2]; 2]>)> {
    let front = d.width / 2.0 - d.toe;
    let foot = band(&p.path, front, front - d.stem_bottom);
    let head = band(&p.path, front, front - d.stem_top);
    let at =
        |ring: &[[f64; 2]], z: f64| vec![ring.iter().map(|q| Point3::new(q[0], q[1], z)).collect()];
    let (mut solids, mut lines) = (Vec::new(), Vec::new());
    for (foot, head) in foot.iter().zip(&head) {
        let stations = [at(foot, p.top), at(head, p.top + d.length)];
        solids.push(profile::through(&stations).ok()?);
        if let [r0, r1, l1, l0] = head.as_slice() {
            lines.extend([[*r0, *r1], [*l0, *l1]]);
        }
    }
    Some((solids, lines))
}

/// A line `depth` inside a face of a stem over one segment of its path.
pub(crate) struct StemFace {
    /// The line at the foot and at the top of the stem, in plan.
    pub lines: [[[f64; 2]; 2]; 2],
    /// The height of the top of the base.
    pub top: f64,
}

/// The lines `depth` inside the front or the back of the stem of the retaining wall `object`.
pub(crate) fn stem_faces(
    snapshot: &Snapshot,
    object: &Object,
    d: &Foundation,
    front: bool,
    depth: f64,
) -> Vec<StemFace> {
    let Some(p) = place(snapshot, object, d) else {
        return Vec::new();
    };
    let face = d.width / 2.0 - d.toe;
    let line = |thickness: f64| {
        let at = if front {
            face - depth
        } else {
            face - thickness + depth
        };
        band(&p.path, at, at)
    };
    line(d.stem_bottom)
        .into_iter()
        .zip(line(d.stem_top))
        .filter_map(|(foot, head)| match (foot.as_slice(), head.as_slice()) {
            ([a, b, ..], [c, e, ..]) => Some(StemFace {
                lines: [[*a, *b], [*c, *e]],
                top: p.top,
            }),
            _ => None,
        })
        .collect()
}

/// The plan rings of the piles of the cap `d`; `local` places a point of the cap.
fn cap_piles(d: &Foundation, local: &dyn Fn(f64, f64) -> [f64; 2]) -> Vec<Vec<[f64; 2]>> {
    #[allow(clippy::cast_precision_loss, reason = "at most twenty piles a side")]
    let along = |k: i64, n: i64| (k as f64 - (n - 1) as f64 / 2.0) * d.spacing;
    (0..d.piles_x)
        .flat_map(|i| (0..d.piles_y).map(move |j| (i, j)))
        .map(|(i, j)| {
            let at = local(along(i, d.piles_x), along(j, d.piles_y));
            circle(at, d.pile_diameter / 2.0)
        })
        .collect()
}

/// The body of the foundation `object`. For a pile cap the first solid is the cap and the rest are
/// its piles.
pub(crate) fn body(snapshot: &Snapshot, object: &Object) -> Option<Body> {
    let d = Foundation::from_values(&object.values)?;
    if !d.sizes_ok() {
        return None;
    }
    let p = place(snapshot, object, &d)?;
    let (s, c) = p.rotation.sin_cos();
    let local = |x: f64, y: f64| [p.at[0] + c * x - s * y, p.at[1] + s * x + c * y];
    let pad = |w: f64, l: f64| {
        vec![
            local(-w / 2.0, -l / 2.0),
            local(w / 2.0, -l / 2.0),
            local(w / 2.0, l / 2.0),
            local(-w / 2.0, l / 2.0),
        ]
    };
    let bottom = p.top - d.thickness;
    let mut outlines = Vec::new();
    let mut lines = Vec::new();
    let mut solids = Vec::new();
    let (mut length, mut low, mut top) = (d.thickness, bottom, p.top);
    let area;
    match d.kind {
        FoundationKind::Isolated | FoundationKind::PileCap => {
            let ring = pad(d.width, d.length);
            area = d.width * d.length;
            solids.push(prism(&ring, bottom, p.top)?);
            outlines.push(ring);
            if d.kind == FoundationKind::PileCap {
                low = bottom - d.pile_length;
                for ring in cap_piles(&d, &local) {
                    solids.push(prism(&ring, low, bottom)?);
                    outlines.push(ring);
                }
            }
        }
        FoundationKind::Pile => {
            let ring = circle(p.at, d.width / 2.0);
            area = std::f64::consts::PI * d.width * d.width / 4.0;
            length = d.length;
            low = p.top - d.length;
            solids.push(prism(&ring, low, p.top)?);
            outlines.push(ring);
        }
        FoundationKind::Strip | FoundationKind::RetainingWall => {
            let quads = strip_quads(&p.path, d.width);
            area = d.width * d.thickness
                + if d.kind == FoundationKind::RetainingWall {
                    top = p.top + d.length;
                    let (stem, edges) = stem(&d, &p)?;
                    solids.extend(stem);
                    lines.extend(edges);
                    (d.stem_top + d.stem_bottom) / 2.0 * d.length
                } else {
                    0.0
                };
            length = 0.0;
            for quad in quads {
                let [r0, r1, l1, l0] = <[[f64; 2]; 4]>::try_from(quad.clone()).ok()?;
                let a = [(r0[0] + l0[0]) / 2.0, (r0[1] + l0[1]) / 2.0];
                let b = [(r1[0] + l1[0]) / 2.0, (r1[1] + l1[1]) / 2.0];
                length += (b[0] - a[0]).hypot(b[1] - a[1]);
                if d.kind == FoundationKind::Strip {
                    lines.push([a, b]);
                }
                solids.push(prism(&quad, bottom, p.top)?);
                outlines.push(quad);
            }
        }
        FoundationKind::Raft => {
            area = signed_area(&p.path).abs();
            solids.push(prism(&p.path, bottom, p.top)?);
            outlines.push(p.path.clone());
        }
    }
    if solids.is_empty() {
        return None;
    }
    let volume = volume(&d, area, length);
    let name = types::text(&object.values, f::NAME).unwrap_or_default();
    let mut section = Section::rectangle(name, d.width, d.thickness);
    section.class = profile::Material::Concrete;
    Some(Body {
        solids,
        outlines,
        lines,
        z: (low, top),
        length,
        area,
        volume,
        section,
        frame: (
            Point3::new(p.at[0], p.at[1], low),
            Point3::new(p.at[0], p.at[1], top),
            arc_base::math::Vector3::new(c, s, 0.0),
        ),
        path: Vec::new(),
        shaped: false,
    })
}

/// The late fields of a retaining wall's stem.
pub(crate) fn stem_fields() -> Vec<FieldDecl> {
    vec![
        types::optional_length("stem_top", SIZE_RANGE),
        types::optional_length("stem_bottom", SIZE_RANGE),
        types::optional_length("toe", (0.0, SIZE_RANGE.1)),
    ]
}

/// The fields of `archbuilder.foundation`, in the order of [`types::foundation`].
pub(crate) fn fields() -> Vec<FieldDecl> {
    let d = Foundation::default();
    let size = |name: &str, range, default| {
        length_field(name, Some(real(range))).with_default(types::length(default))
    };
    let coordinate = |name: &str| length_field(name, Some(real(types::COORDINATE_RANGE)));
    let count = |name: &str| {
        FieldDecl::new(name, ValueType::I64)
            .with_default(Value::I64(2))
            .in_aspect("geometry")
    };
    vec![
        name_field("identity"),
        coded_field("kind", FoundationKind::ALL.map(|k| (k.name(), k.code())), 0),
        coordinate("x"),
        coordinate("y"),
        angle_field("rotation"),
        size("width", SIZE_RANGE, d.width),
        size("length", (SIZE_RANGE.0, PILE_LENGTH_RANGE.1), d.length),
        size("thickness", THICKNESS_RANGE, d.thickness),
        length_field("top_offset", Some(real(structural::OFFSET_RANGE))),
        FieldDecl::new(
            "path",
            ValueType::List(Box::new(ValueType::Record(vec![
                coordinate("x"),
                coordinate("y"),
            ]))),
        )
        .with_bound(Bound::Length {
            max: MAX_PATH as u64,
        })
        .optional()
        .in_aspect("geometry"),
        structural::optional_reference("under_column", COLUMN),
        structural::optional_reference("under_wall", WALL),
        count("piles_x"),
        count("piles_y"),
        size("pile_spacing", SIZE_RANGE, d.spacing),
        size("pile_diameter", SIZE_RANGE, d.pile_diameter),
        size("pile_length", PILE_LENGTH_RANGE, d.pile_length),
        pinned_field(0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mitred_strip_keeps_its_area_and_the_record_its_order() {
        let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0], [0.0, 0.0]];
        let quads = strip_quads(&square, 1.0);
        assert_eq!(quads.len(), 4);
        let area: f64 = quads.iter().map(|q| signed_area(q).abs()).sum();
        assert!((area - 16.0).abs() < 1e-9, "{area}");
        assert_eq!(fields().len(), f::PINNED + 1);
        let d = Foundation {
            path: square.to_vec(),
            ..Foundation::default()
        };
        assert_eq!(Foundation::from_values(&d.values("F")), Some(d));
    }
}
