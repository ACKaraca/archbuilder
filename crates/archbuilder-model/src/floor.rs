//! The floor (slab): authored data read from a record, the boundary derived from it, and the solid.
//!
//! A floor record holds a thickness, a top offset from the level of its storey (the slab hangs
//! down from its top) and the boundary as a list of vertices: the outer loop first, then the
//! holes, each loop in order, straight edges only. The edge that starts at a vertex runs to the
//! next vertex of its loop. Every vertex keeps its authored point; an edge may also be associated
//! with a wall face ([`Association`]).
//!
//! Associated edges are derived each time ([`Floor::boundary`]): the edge lies on the line of the
//! chosen face of the wall (the interior face, the exterior face or the core center line), moved across by the offset, and a vertex that touches
//! an associated edge is the intersection of the two lines of its edges. So the floor follows when
//! the wall moves or changes thickness. An edge that is not associated lies on the line through
//! its two authored points. [`Floor::frozen`] gives the vertices after a wall is deleted: the
//! edges that followed it keep their last derived position and lose the association.
//!
//! Nothing derived is stored: the area and the solid come from the boundary each time. The
//! boundary a floor shows ([`Derived`]) also has the shaft openings of the stairs that arrive at
//! its level taken out ([`Boundary::with_openings`]).

use std::collections::BTreeSet;

use arc_base::math::{Point2, Point3};
use arc_base::{Limits, ObjectId, Result, Tolerance};
use arc_doc::{Snapshot, Value};
use arc_geom::{
    Curve2, Loop2, Polyhedron, Polyline2, PolylineSegment, PolylineVertex, Region, RegionPart,
    Segment2, prism,
};

use crate::ceiling::{Arrow, MAX_SLOPE};
use crate::terrain::Plane;
use crate::types::{self, COORDINATE_RANGE, MIN_WALL_LENGTH, floor};
use crate::wall::Wall;

/// The most vertices in all loops of a floor.
pub const MAX_VERTICES: usize = 1000;
/// The most loops of a floor, the outer one included.
pub const MAX_LOOPS: usize = 64;
/// The least area of a floor, in square meters, and the largest.
pub const AREA_RANGE: (f64, f64) = (1.0e-4, 1.0e9);
/// The shortest edge of a floor, in meters: the model tolerance of a boundary.
pub const MIN_EDGE: f64 = MIN_WALL_LENGTH;
/// The most walls a click inside a closed loop of walls may pick, and the most pieces it searches.
const MAX_PICKED: usize = 1000;
/// How far from a wall's body a click still picks it, in meters.
const PICK_MARGIN: f64 = 0.05;
/// The slab's chord for the solid kernel; the boundary has no curves.
const CHORD: f64 = 0.01;

/// Which line of a wall an associated edge lies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Face {
    /// The interior face of the wall (the right of its baseline's direction).
    #[default]
    Interior,
    /// The exterior face (the left of the baseline's direction).
    Exterior,
    /// The middle of the core of the wall's type.
    Center,
    /// The face of the core on the right of the baseline's direction (the interior side).
    CoreInterior,
    /// The face of the core on the left of the baseline's direction (the exterior side).
    CoreExterior,
}

impl Face {
    /// Every face, in code order.
    pub const ALL: [Self; 5] = [
        Self::Interior,
        Self::Exterior,
        Self::Center,
        Self::CoreInterior,
        Self::CoreExterior,
    ];

    /// The name in the record.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Interior => "interior",
            Self::Exterior => "exterior",
            Self::Center => "center",
            Self::CoreInterior => "core_interior",
            Self::CoreExterior => "core_exterior",
        }
    }

    /// The code stored in the record.
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::Interior => 0,
            Self::Exterior => 1,
            Self::Center => 2,
            Self::CoreInterior => 3,
            Self::CoreExterior => 4,
        }
    }

    /// The face of a stored code; the default for a code that names none.
    #[must_use]
    pub fn from_code(code: u32) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.code() == code)
            .unwrap_or_default()
    }

    /// The offset of this face across the baseline of `wall`, toward the left of its direction.
    #[must_use]
    pub fn across(self, wall: &Wall) -> f64 {
        let (low, high) = wall.extent();
        match self {
            Self::Interior => low,
            Self::Exterior => high,
            Self::Center => {
                let (low, high) = wall.core_extent();
                (low + high) / 2.0
            }
            Self::CoreInterior => wall.core_extent().0,
            Self::CoreExterior => wall.core_extent().1,
        }
    }
}

/// The association of an edge with a wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Association {
    /// The wall.
    pub wall: ObjectId,
    /// The face of the wall the edge lies on.
    pub face: Face,
    /// The distance the edge is moved from that face toward the left of the wall's baseline
    /// direction, in meters.
    pub offset: f64,
}

/// One vertex of the boundary: its authored point and the association of the edge that starts
/// there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    /// The loop: 0 for the outer loop, 1 and up for the holes.
    pub loop_index: u32,
    /// The authored point, in meters.
    pub point: [f64; 2],
    /// The wall the edge from this vertex follows, when it does.
    pub edge: Option<Association>,
    /// The bulge of the edge that starts here: the tangent of a quarter of its included angle,
    /// positive for an arc that bends counterclockwise, 0 for a straight edge. An arc edge
    /// follows no wall.
    pub bulge: f64,
}

/// The authored data of a floor, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Floor {
    /// The thickness of the slab.
    pub thickness: f64,
    /// The top's distance above the level of the storey.
    pub top_offset: f64,
    /// The vertices of all loops, loop by loop.
    pub vertices: Vec<Vertex>,
}

/// The derived boundary: the points of each loop, the outer loop first, and the arcs between them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Boundary {
    /// The loops; each lists its vertices once, without repeating the first. An arc edge is
    /// given by its chord here and by its bulge in [`Self::bulges`].
    pub loops: Vec<Vec<[f64; 2]>>,
    /// The bulge of the edge that starts at each vertex, like `loops` (see [`Vertex::bulge`]);
    /// empty, or short, for straight edges.
    pub bulges: Vec<Vec<f64>>,
}

/// The least bulge that makes an edge an arc.
pub const MIN_BULGE: f64 = 1.0e-9;
/// The largest bulge of an arc edge: a sweep of about 337 degrees.
pub const MAX_BULGE: f64 = 10.0;
/// The chord tolerance, in meters, at which arcs are flattened to test, draw and export them.
pub const FLAT_CHORD: f64 = 0.002;

/// Why a boundary is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A loop has fewer than three vertices, the record is malformed, or a count or number is out
    /// of its bounds.
    Malformed,
    /// An edge is shorter than the model tolerance.
    EdgeTooShort,
    /// A loop crosses or touches itself.
    SelfIntersecting,
    /// The outer loop has no area, or too much.
    Area,
    /// A hole is not inside the outer loop.
    HoleOutside,
    /// Two holes overlap, or a hole lies inside another.
    HolesOverlap,
}

/// A line: a point and a unit direction.
#[derive(Debug, Clone, Copy)]
struct Line {
    at: [f64; 2],
    dir: [f64; 2],
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

impl Line {
    fn through(a: [f64; 2], b: [f64; 2]) -> Option<Self> {
        let d = sub(b, a);
        let length = d[0].hypot(d[1]);
        (length.is_finite() && length > 0.0).then(|| Self {
            at: a,
            dir: [d[0] / length, d[1] / length],
        })
    }

    /// The line of a wall's face, moved by `offset` toward the left of its direction.
    fn of_face(wall: &Wall, face: Face, offset: f64) -> Option<Self> {
        let base = Self::through(wall.start, wall.end)?;
        let side = face.across(wall) + offset;
        Some(Self {
            at: [
                base.at[0] - base.dir[1] * side,
                base.at[1] + base.dir[0] * side,
            ],
            dir: base.dir,
        })
    }

    /// The point where two lines meet; `None` for lines that are (nearly) parallel.
    fn meet(&self, other: &Self) -> Option<[f64; 2]> {
        let denominator = cross(self.dir, other.dir);
        if denominator.abs() < 1.0e-9 {
            return None;
        }
        let t = cross(sub(other.at, self.at), other.dir) / denominator;
        Some([self.at[0] + self.dir[0] * t, self.at[1] + self.dir[1] * t])
    }

    /// The foot of the perpendicular from `p`.
    fn project(&self, p: [f64; 2]) -> [f64; 2] {
        let t = dot(sub(p, self.at), self.dir);
        [self.at[0] + self.dir[0] * t, self.at[1] + self.dir[1] * t]
    }
}

/// The index ranges of the loops of `vertices`, when the loop numbers run 0, 1, 2, ... in order.
fn loop_ranges(vertices: &[Vertex]) -> Option<Vec<std::ops::Range<usize>>> {
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    for (at, v) in vertices.iter().enumerate() {
        match ranges.len() {
            n if u32::try_from(n).ok() == Some(v.loop_index) => ranges.push(at..at + 1),
            n if u32::try_from(n.checked_sub(1)?).ok() == Some(v.loop_index) => {
                ranges.last_mut()?.end = at + 1;
            }
            _ => return None,
        }
    }
    (!ranges.is_empty()).then_some(ranges)
}

/// Where a record keeps what a boundary reads: floors, ceilings, shafts and vertical openings
/// share the vertex and arc records and differ in the positions of the fields.
#[derive(Debug, Clone, Copy)]
pub struct Slots {
    /// The thickness, when the record has one.
    pub thickness: Option<usize>,
    /// The top offset, when the record has one.
    pub top: Option<usize>,
    /// The vertex list.
    pub vertices: usize,
    /// The arc list.
    pub arcs: usize,
}

/// The slots of a floor; a ceiling has the same.
pub const FLOOR_SLOTS: Slots = Slots {
    thickness: Some(floor::THICKNESS),
    top: Some(floor::TOP_OFFSET),
    vertices: floor::VERTICES,
    arcs: floor::ARCS,
};

/// The slots of a shaft.
pub const SHAFT_SLOTS: Slots = Slots {
    thickness: None,
    top: None,
    vertices: types::shaft::VERTICES,
    arcs: types::shaft::ARCS,
};

/// The slots of a vertical opening.
pub const VERTICAL_SLOTS: Slots = Slots {
    thickness: None,
    top: None,
    vertices: types::vertical_opening::VERTICES,
    arcs: types::vertical_opening::ARCS,
};

/// The slots of the element type `key`, for the elements whose boundary is a sketch: floors,
/// ceilings, shafts and vertical openings.
#[must_use]
pub fn slots_of(key: &str) -> Option<Slots> {
    match key {
        types::FLOOR | types::CEILING => Some(FLOOR_SLOTS),
        types::SHAFT => Some(SHAFT_SLOTS),
        types::VERTICAL_OPENING => Some(VERTICAL_SLOTS),
        _ => None,
    }
}

impl Floor {
    /// The floor of a record's field values; `None` when a field is missing or malformed.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        Self::read(values, FLOOR_SLOTS)
    }

    /// The boundary data of a record whose fields are at `slots`; the thickness and the top
    /// offset are 0 for a record without them.
    #[must_use]
    pub fn read(values: &[Option<Value>], slots: Slots) -> Option<Self> {
        let thickness = match slots.thickness {
            Some(at) => types::meters(values, at)?,
            None => 0.0,
        };
        let top_offset = match slots.top {
            Some(at) => types::meters(values, at)?,
            None => 0.0,
        };
        let Some(Some(Value::List(items))) = values.get(slots.vertices) else {
            return None;
        };
        let mut vertices = Vec::with_capacity(items.len().min(MAX_VERTICES));
        for item in items.iter().take(MAX_VERTICES + 1) {
            let Value::Record(fields) = item else {
                return None;
            };
            let m = |at| types::meters(fields, at);
            let loop_index = match fields.get(floor::vertex::LOOP)? {
                Some(Value::I64(n)) => u32::try_from(*n).ok()?,
                _ => return None,
            };
            let edge = match fields.get(floor::vertex::WALL) {
                Some(Some(Value::Reference(wall))) => Some(Association {
                    wall: *wall,
                    face: match fields.get(floor::vertex::FACE) {
                        Some(Some(Value::Enum(code))) => Face::from_code(*code),
                        _ => Face::default(),
                    },
                    offset: m(floor::vertex::OFFSET).unwrap_or(0.0),
                }),
                _ => None,
            };
            vertices.push(Vertex {
                loop_index,
                point: [m(floor::vertex::X)?, m(floor::vertex::Y)?],
                edge,
                bulge: 0.0,
            });
        }
        // The arcs are a list of their own, so that files from before them load as they were.
        if let Some(Some(Value::List(arcs))) = values.get(slots.arcs) {
            for arc in arcs {
                if let Value::Record(fields) = arc
                    && let (Some(Some(Value::I64(at))), Some(Some(Value::F64(bulge)))) =
                        (fields.first(), fields.get(1))
                    && let Some(v) = usize::try_from(*at)
                        .ok()
                        .and_then(|at| vertices.get_mut(at))
                {
                    v.bulge = *bulge;
                }
            }
        }
        Some(Self {
            thickness,
            top_offset,
            vertices,
        })
    }

    /// The vertex records of `vertices`, for the record's list field.
    #[must_use]
    pub fn vertex_values(vertices: &[Vertex]) -> Value {
        Value::List(
            vertices
                .iter()
                .map(|v| {
                    Value::Record(vec![
                        Some(Value::I64(i64::from(v.loop_index))),
                        Some(types::length(v.point[0])),
                        Some(types::length(v.point[1])),
                        v.edge.map(|e| Value::Reference(e.wall)),
                        Some(Value::Enum(v.edge.map_or(0, |e| e.face.code()))),
                        Some(types::length(v.edge.map_or(0.0, |e| e.offset))),
                    ])
                })
                .collect(),
        )
    }

    /// The value of the record's arc list for `vertices`; `None` when no edge is an arc.
    #[must_use]
    pub fn arc_values(vertices: &[Vertex]) -> Option<Value> {
        let arcs: Vec<Value> = vertices
            .iter()
            .enumerate()
            .filter(|(_, v)| v.bulge.abs() >= MIN_BULGE)
            .map(|(at, v)| {
                Value::Record(vec![
                    Some(Value::I64(i64::try_from(at).unwrap_or(i64::MAX))),
                    Some(Value::F64(v.bulge)),
                ])
            })
            .collect();
        (!arcs.is_empty()).then_some(Value::List(arcs))
    }

    /// The walls the edges follow, each once, in the order of the vertices.
    #[must_use]
    pub fn walls(&self) -> Vec<ObjectId> {
        let mut seen = Vec::new();
        for id in self.vertices.iter().filter_map(|v| v.edge.map(|e| e.wall)) {
            if !seen.contains(&id) {
                seen.push(id);
            }
        }
        seen
    }

    /// The line of the edge that starts at vertex `at` of the loop `range`.
    fn edge_line(
        &self,
        range: &std::ops::Range<usize>,
        at: usize,
        wall_of: &dyn Fn(ObjectId) -> Option<Wall>,
    ) -> Option<Line> {
        let v = self.vertices.get(range.start + at)?;
        if v.bulge.abs() < MIN_BULGE
            && let Some(a) = v.edge
            && let Some(wall) = wall_of(a.wall)
        {
            return Line::of_face(&wall, a.face, a.offset);
        }
        let next = self.vertices.get(range.start + (at + 1) % range.len())?;
        Line::through(v.point, next.point)
    }

    /// Whether the edge that starts at vertex `at` follows a wall that `wall_of` finds.
    fn follows(
        &self,
        range: &std::ops::Range<usize>,
        at: usize,
        wall_of: &dyn Fn(ObjectId) -> Option<Wall>,
    ) -> bool {
        self.vertices
            .get(range.start + at)
            .filter(|v| v.bulge.abs() < MIN_BULGE)
            .and_then(|v| v.edge)
            .is_some_and(|a| wall_of(a.wall).is_some())
    }

    /// The boundary: the authored points, with the vertices of associated edges derived from the
    /// walls `wall_of` finds (an association whose wall is missing counts as none). `None` for a
    /// malformed record or an edge that has no line.
    #[must_use]
    pub fn boundary(&self, wall_of: &dyn Fn(ObjectId) -> Option<Wall>) -> Option<Boundary> {
        let ranges = loop_ranges(&self.vertices)?;
        let mut loops = Vec::with_capacity(ranges.len());
        let mut bulges = Vec::with_capacity(ranges.len());
        for range in &ranges {
            let n = range.len();
            let mut points = Vec::with_capacity(n);
            let mut arcs = Vec::with_capacity(n);
            for at in 0..n {
                let own = self.vertices.get(range.start + at)?.point;
                let before = (at + n - 1) % n;
                let (a, b) = (
                    self.follows(range, before, wall_of),
                    self.follows(range, at, wall_of),
                );
                let arc_before = self
                    .vertices
                    .get(range.start + before)
                    .is_some_and(|v| v.bulge.abs() >= MIN_BULGE);
                let arc_at = self
                    .vertices
                    .get(range.start + at)
                    .is_some_and(|v| v.bulge.abs() >= MIN_BULGE);
                let point = if a || b {
                    let l0 = self.edge_line(range, before, wall_of)?;
                    let l1 = self.edge_line(range, at, wall_of)?;
                    // Two lines meet where they cross: a wall's edge and the free edge beside it
                    // (at any angle) too. An arc has no line, so the vertex stays on the line of
                    // the wall's edge, at the point nearest to where it was drawn; parallel
                    // edges stay on the wall's line.
                    match (a, b) {
                        (true, true) => l0.meet(&l1).unwrap_or_else(|| l1.project(own)),
                        (true, false) if arc_at => l0.project(own),
                        (false, true) if arc_before => l1.project(own),
                        (true, false) => l0.meet(&l1).unwrap_or_else(|| l0.project(own)),
                        (false, _) => l0.meet(&l1).unwrap_or_else(|| l1.project(own)),
                    }
                } else {
                    own
                };
                points.push(point);
                arcs.push(self.vertices.get(range.start + at)?.bulge);
            }
            loops.push(points);
            bulges.push(arcs);
        }
        Some(Boundary { loops, bulges })
    }

    /// The boundary read from the record's own wall data in `snapshot`.
    #[must_use]
    pub fn boundary_in(&self, snapshot: &Snapshot) -> Option<Boundary> {
        // An edge cannot follow the face of an arc wall: it is left unresolved and reported.
        self.boundary(&|id| {
            crate::spatial::get(snapshot, id)
                .and_then(|o| Wall::from_values(&o.values))
                .filter(|w| !w.is_arc())
        })
    }

    /// The vertices after the walls `deleted` are gone: each edge that followed one keeps the
    /// position it has now (`boundary`, derived while the wall still exists) and loses the
    /// association. `None` when the boundary cannot be derived.
    #[must_use]
    pub fn frozen(&self, boundary: &Boundary, deleted: &BTreeSet<ObjectId>) -> Option<Vec<Vertex>> {
        let ranges = loop_ranges(&self.vertices)?;
        let mut out = self.vertices.clone();
        for (range, points) in ranges.iter().zip(&boundary.loops) {
            let n = range.len();
            for at in 0..n {
                let lost = self.vertices.get(range.start + at)?.edge;
                if lost.is_some_and(|a| deleted.contains(&a.wall)) {
                    // The line through both derived ends is the edge's last position.
                    for k in [at, (at + 1) % n] {
                        out.get_mut(range.start + k)?.point = *points.get(k)?;
                    }
                    out.get_mut(range.start + at)?.edge = None;
                }
            }
        }
        Some(out)
    }
}

impl Floor {
    /// The walls whose associated edge no longer lies along them: the derived edge runs past
    /// either end of the wall by more than the wall's thickness plus the edge's offset. A floor
    /// whose boundary cannot be read has none.
    #[must_use]
    pub fn unsupported_edges(
        &self,
        boundary: &Boundary,
        wall_of: &dyn Fn(ObjectId) -> Option<Wall>,
    ) -> Vec<ObjectId> {
        let mut out = Vec::new();
        let Some(ranges) = loop_ranges(&self.vertices) else {
            return out;
        };
        for (range, points) in ranges.iter().zip(&boundary.loops) {
            let n = range.len();
            for at in 0..n {
                let Some(a) = self.vertices.get(range.start + at).and_then(|v| v.edge) else {
                    continue;
                };
                let (Some(wall), Some(p), Some(q)) =
                    (wall_of(a.wall), points.get(at), points.get((at + 1) % n))
                else {
                    continue;
                };
                let length = wall.length();
                if length <= 0.0 {
                    continue;
                }
                let u = [
                    (wall.end[0] - wall.start[0]) / length,
                    (wall.end[1] - wall.start[1]) / length,
                ];
                let s =
                    |pt: &[f64; 2]| (pt[0] - wall.start[0]) * u[0] + (pt[1] - wall.start[1]) * u[1];
                let margin = wall.thickness + a.offset.abs() + 0.05;
                let (lo, hi) = (s(p).min(s(q)), s(p).max(s(q)));
                if (lo < -margin || hi > length + margin) && !out.contains(&a.wall) {
                    out.push(a.wall);
                }
            }
        }
        out
    }
}

impl Floor {
    /// The vertices after the walls in `flips` (each with its wall before and after) were flipped:
    /// a flip reverses a baseline, so the left of its direction changes. Each association that
    /// follows such a wall takes the face and offset that keep its line where it is, preferring
    /// the swapped face (interior and exterior swap sides). `None` when nothing follows them.
    #[must_use]
    pub fn flipped(&self, flips: &[(ObjectId, Wall, Wall)]) -> Option<Vec<Vertex>> {
        let mut out = self.vertices.clone();
        let mut changed = false;
        for v in &mut out {
            let Some(a) = v.edge else { continue };
            let Some((_, old, new)) = flips.iter().find(|(id, _, _)| *id == a.wall) else {
                continue;
            };
            let target = -(a.face.across(old) + a.offset);
            let swapped = match a.face {
                Face::Interior => Face::Exterior,
                Face::Exterior => Face::Interior,
                Face::Center => Face::Center,
                Face::CoreInterior => Face::CoreExterior,
                Face::CoreExterior => Face::CoreInterior,
            };
            let mut best: Option<(f64, Face)> = None;
            for f in [swapped, a.face].into_iter().chain(Face::ALL) {
                let off = target - f.across(new);
                if best.is_none_or(|(b, _)| off.abs() + 1.0e-12 < b.abs()) {
                    best = Some((off, f));
                }
            }
            if let Some((offset, face)) = best {
                v.edge = Some(Association { face, offset, ..a });
                changed = true;
            }
        }
        changed.then_some(out)
    }
}

/// Whether the closed loop through `points` crosses or touches itself or folds back.
#[must_use]
pub fn loop_crosses(points: &[[f64; 2]]) -> bool {
    let n = points.len();
    (0..n).any(|k| {
        let (a, b) = (points[k], points[(k + 1) % n]);
        let (d, e) = (sub(b, a), sub(points[(k + 2) % n], b));
        let folds =
            cross(d, e).abs() <= 1.0e-9 * d[0].hypot(d[1]) * e[0].hypot(e[1]) && dot(d, e) < 0.0;
        folds
            || (k + 2..n).any(|j| {
                !(k == 0 && j == n - 1) && segments_touch(a, b, points[j], points[(j + 1) % n])
            })
    })
}

fn segments_touch(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let eps = 1.0e-9;
    let o = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        let v = cross(sub(q, p), sub(r, p));
        if v.abs() <= eps {
            0
        } else if v > 0.0 {
            1
        } else {
            -1
        }
    };
    let on = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        r[0] >= p[0].min(q[0]) - eps
            && r[0] <= p[0].max(q[0]) + eps
            && r[1] >= p[1].min(q[1]) - eps
            && r[1] <= p[1].max(q[1]) + eps
    };
    let (o1, o2, o3, o4) = (o(a, b, c), o(a, b, d), o(c, d, a), o(c, d, b));
    (o1 != o2 && o3 != o4)
        || (o1 == 0 && on(a, b, c))
        || (o2 == 0 && on(a, b, d))
        || (o3 == 0 && on(c, d, a))
        || (o4 == 0 && on(c, d, b))
}

/// The signed area of a loop (positive counterclockwise).
#[must_use]
pub fn signed_area(points: &[[f64; 2]]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|k| cross(points[k], points[(k + 1) % n]))
        .sum::<f64>()
        / 2.0
}

pub(crate) fn inside(points: &[[f64; 2]], p: [f64; 2]) -> bool {
    let n = points.len();
    let mut result = false;
    for k in 0..n {
        let (a, b) = (points[k], points[(k + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            result = !result;
        }
    }
    result
}

/// Whether two loops have neither an edge nor a part of their inside in common.
pub(crate) fn loops_apart(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    let holds = |l: &[[f64; 2]], of: &[[f64; 2]]| of.first().is_some_and(|p| inside(l, *p));
    !loops_touch(a, b) && !holds(a, b) && !holds(b, a)
}

/// Whether two loops cross or touch each other.
fn loops_touch(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    (0..a.len()).any(|i| {
        (0..b.len()).any(|j| segments_touch(a[i], a[(i + 1) % a.len()], b[j], b[(j + 1) % b.len()]))
    })
}

/// The center, the signed sweep and the radius of the arc from `a` to `b` with `bulge`; `None`
/// for a straight edge or points that coincide.
pub(crate) fn arc_geometry(a: [f64; 2], b: [f64; 2], bulge: f64) -> Option<([f64; 2], f64, f64)> {
    arc_of(a, b, bulge)
}

fn arc_of(a: [f64; 2], b: [f64; 2], bulge: f64) -> Option<([f64; 2], f64, f64)> {
    let d = sub(b, a);
    let chord = d[0].hypot(d[1]);
    if bulge.abs() < MIN_BULGE || !bulge.is_finite() || chord <= 0.0 || !chord.is_finite() {
        return None;
    }
    let k = 0.25 * (1.0 / bulge - bulge);
    let center = [
        (a[0] + b[0]) / 2.0 - d[1] * k,
        (a[1] + b[1]) / 2.0 + d[0] * k,
    ];
    let radius = 0.25 * chord * (1.0 / bulge.abs() + bulge.abs());
    Some((center, 4.0 * bulge.atan(), radius))
}

/// The points of the arc from `a` to `b` with `bulge`, from `a` up to but not including `b`, so
/// that no point of the arc is farther than `chord` from the polyline; `[a]` for a straight edge.
#[must_use]
pub fn flatten_edge(a: [f64; 2], b: [f64; 2], bulge: f64, chord: f64) -> Vec<[f64; 2]> {
    let Some((center, sweep, radius)) = arc_of(a, b, bulge) else {
        return vec![a];
    };
    let step = if chord >= radius {
        std::f64::consts::FRAC_PI_2
    } else {
        2.0 * (1.0 - chord / radius).acos()
    };
    let n = (sweep.abs() / step.max(1.0e-3)).ceil().clamp(2.0, 512.0);
    let first = (a[1] - center[1]).atan2(a[0] - center[0]);
    let mut out = Vec::new();
    let mut k = 0.0;
    while k < n {
        let t = first + sweep * k / n;
        out.push(if k == 0.0 {
            a
        } else {
            [center[0] + radius * t.cos(), center[1] + radius * t.sin()]
        });
        k += 1.0;
    }
    out
}

/// The area between the arc and its chord, in square meters.
fn segment_area(a: [f64; 2], b: [f64; 2], bulge: f64) -> f64 {
    arc_of(a, b, bulge).map_or(0.0, |(_, sweep, r)| {
        0.5 * r * r * (sweep.abs() - sweep.abs().sin())
    })
}

impl Boundary {
    /// A boundary of straight edges.
    #[must_use]
    pub fn polygons(loops: Vec<Vec<[f64; 2]>>) -> Self {
        Self {
            loops,
            bulges: Vec::new(),
        }
    }

    /// The bulge of the edge that starts at vertex `at` of loop `l`.
    #[must_use]
    pub fn bulge(&self, l: usize, at: usize) -> f64 {
        self.bulges
            .get(l)
            .and_then(|b| b.get(at))
            .copied()
            .unwrap_or(0.0)
    }

    /// Whether some edge is an arc.
    #[must_use]
    pub fn has_arcs(&self) -> bool {
        self.bulges.iter().flatten().any(|b| b.abs() >= MIN_BULGE)
    }

    /// The loops with every arc replaced by the chords of [`flatten_edge`] within `chord`.
    #[must_use]
    pub fn flattened(&self, chord: f64) -> Vec<Vec<[f64; 2]>> {
        self.loops
            .iter()
            .enumerate()
            .map(|(l, points)| {
                let n = points.len();
                (0..n)
                    .flat_map(|k| {
                        flatten_edge(points[k], points[(k + 1) % n], self.bulge(l, k), chord)
                    })
                    .collect()
            })
            .collect()
    }

    /// The boundary of the flattened loops, which has straight edges only.
    #[must_use]
    pub fn faceted(&self, chord: f64) -> Self {
        Self::polygons(self.flattened(chord))
    }

    /// The area: the outer loop minus the holes, in square meters.
    #[must_use]
    pub fn area(&self) -> f64 {
        self.loops
            .iter()
            .enumerate()
            .map(|(l, points)| {
                let n = points.len();
                let a = (signed_area(points)
                    + (0..n)
                        .map(|k| {
                            let b = self.bulge(l, k);
                            // An arc that bends the way the loop runs adds its segment.
                            segment_area(points[k], points[(k + 1) % n], b) * b.signum()
                        })
                        .sum::<f64>())
                .abs();
                if l == 0 { a } else { -a }
            })
            .sum()
    }

    /// Whether `p` is inside the outer loop and outside every hole.
    #[must_use]
    pub fn contains(&self, p: [f64; 2]) -> bool {
        let flat;
        let loops = if self.has_arcs() {
            flat = self.flattened(FLAT_CHORD / 4.0);
            &flat
        } else {
            &self.loops
        };
        loops
            .iter()
            .enumerate()
            .all(|(k, l)| inside(l, p) == (k == 0))
    }

    /// The perimeter of all loops, in meters.
    #[must_use]
    pub fn perimeter(&self) -> f64 {
        self.loops
            .iter()
            .enumerate()
            .flat_map(|(l, points)| (0..points.len()).map(move |k| (l, k, points)))
            .map(|(l, k, points)| {
                let (a, b) = (points[k], points[(k + 1) % points.len()]);
                let d = sub(b, a);
                let chord = d[0].hypot(d[1]);
                arc_of(a, b, self.bulge(l, k)).map_or(chord, |(_, sweep, r)| r * sweep.abs())
            })
            .sum()
    }

    /// Checks the boundary: each loop simple with edges of at least [`MIN_EDGE`], an outer loop
    /// with an area in [`AREA_RANGE`], holes inside it and apart from each other. Arcs are
    /// checked as the chords of [`flatten_edge`] within [`FLAT_CHORD`].
    ///
    /// # Errors
    /// The [`Refusal`] that names what is wrong.
    pub fn check(&self) -> std::result::Result<(), Refusal> {
        let count: usize = self.loops.iter().map(Vec::len).sum();
        let (low, high) = COORDINATE_RANGE;
        let arcs = self.has_arcs();
        if self.loops.is_empty()
            || self.loops.len() > MAX_LOOPS
            || count > MAX_VERTICES
            || self.loops.iter().enumerate().any(|(l, p)| {
                p.len()
                    < if arcs && self.bulges.get(l).is_some() {
                        2
                    } else {
                        3
                    }
            })
            || self
                .loops
                .iter()
                .flatten()
                .any(|p| p.iter().any(|c| !c.is_finite() || *c < low || *c > high))
            || self
                .bulges
                .iter()
                .flatten()
                .any(|b| !b.is_finite() || b.abs() > MAX_BULGE)
        {
            return Err(Refusal::Malformed);
        }
        // The edges are measured on the authored vertices, the crossings on the flattened loops.
        for points in &self.loops {
            let n = points.len();
            for k in 0..n {
                let d = sub(points[(k + 1) % n], points[k]);
                if d[0].hypot(d[1]) < MIN_EDGE {
                    return Err(Refusal::EdgeTooShort);
                }
            }
        }
        let flat = self.flattened(FLAT_CHORD);
        for points in &flat {
            let n = points.len();
            if n < 3 {
                return Err(Refusal::Malformed);
            }
            for k in 0..n {
                let (a, b) = (points[k], points[(k + 1) % n]);
                let d = sub(b, a);
                // The next edge may only share its start; folding back on itself is a crossing.
                let e = sub(points[(k + 2) % n], b);
                if cross(d, e).abs() <= 1.0e-12 * d[0].hypot(d[1]) * e[0].hypot(e[1])
                    && dot(d, e) < 0.0
                {
                    return Err(Refusal::SelfIntersecting);
                }
                for j in k + 2..n {
                    if k == 0 && j == n - 1 {
                        continue;
                    }
                    if segments_touch(a, b, points[j], points[(j + 1) % n]) {
                        return Err(Refusal::SelfIntersecting);
                    }
                }
            }
        }
        let outer_area = self.loop_area(0).abs();
        if outer_area < AREA_RANGE.0 || outer_area > AREA_RANGE.1 {
            return Err(Refusal::Area);
        }
        for (k, hole) in flat.iter().enumerate().skip(1) {
            if loops_touch(&flat[0], hole) || !inside(&flat[0], hole[0]) {
                return Err(Refusal::HoleOutside);
            }
            for other in flat.iter().skip(1).take(k - 1) {
                if loops_touch(other, hole) || inside(other, hole[0]) || inside(hole, other[0]) {
                    return Err(Refusal::HolesOverlap);
                }
            }
        }
        Ok(())
    }

    /// The area of loop `l` alone, arcs included.
    fn loop_area(&self, l: usize) -> f64 {
        Self {
            loops: self.loops.get(l).cloned().into_iter().collect(),
            bulges: self.bulges.get(l).cloned().into_iter().collect(),
        }
        .area()
    }

    /// The solid: a prism of the boundary from `top - thickness` up to `top`, where `top` is the
    /// elevation of the level plus the top offset.
    ///
    /// # Errors
    /// The solid kernel's errors for a boundary it cannot make a solid of.
    pub fn solid(&self, top: f64, thickness: f64) -> Result<Polyhedron> {
        let tolerance = Tolerance::DEFAULT;
        prism(
            &self.region()?,
            top - thickness,
            thickness,
            CHORD,
            &tolerance,
            &Limits::DEFAULT,
        )
    }

    /// The boundary as convex pieces (a triangulation, arcs faceted), each with `plane`.
    #[must_use]
    pub fn pieces(&self, plane: crate::terrain::Plane) -> Vec<crate::terrain::Piece> {
        let Ok(region) = self.region() else {
            return Vec::new();
        };
        let Ok(mesh) = arc_geom::triangulate(&region, 0.01, std::f64::consts::PI, 4 * MAX_VERTICES)
        else {
            return Vec::new();
        };
        mesh.triangles()
            .iter()
            .filter_map(|t| {
                let mut points: Vec<[f64; 2]> = t
                    .iter()
                    .map(|i| {
                        mesh.vertices()
                            .get(usize::try_from(*i).ok()?)
                            .map(|p| [p.x, p.y])
                    })
                    .collect::<Option<_>>()?;
                if crate::terrain::double_area(&points) < 0.0 {
                    points.reverse();
                }
                Some(crate::terrain::Piece {
                    points,
                    plane,
                    upper: None,
                })
            })
            .collect()
    }

    /// The boundary as a region of the solid kernel, with exact arcs.
    ///
    /// # Errors
    /// The solid kernel's errors for loops it cannot make a region of.
    pub fn region(&self) -> Result<Region> {
        let tolerance = Tolerance::DEFAULT;
        let mut parts = Vec::with_capacity(self.loops.len());
        for (l, points) in self.loops.iter().enumerate() {
            let pts: Vec<Point2> = points.iter().map(|p| Point2::new(p[0], p[1])).collect();
            let mut curves = Vec::with_capacity(pts.len());
            for k in 0..pts.len() {
                let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
                let bulge = self.bulge(l, k);
                if bulge.abs() < MIN_BULGE {
                    curves.push(Curve2::Segment(Segment2::new(a, b)?));
                } else {
                    let line = Polyline2::new(
                        vec![PolylineVertex::new(a, bulge), PolylineVertex::new(b, 0.0)],
                        false,
                    )?;
                    for segment in line.segments() {
                        curves.push(match segment {
                            PolylineSegment::Line(s) => Curve2::Segment(s),
                            PolylineSegment::Arc(a) => Curve2::Arc(a),
                        });
                    }
                }
            }
            parts.push(Loop2::new(curves, &tolerance)?);
        }
        let mut loops = parts.into_iter();
        let outer = loops
            .next()
            .ok_or_else(|| arc_base::Error::new(arc_geom::error::codes::REGION_EMPTY))?;
        Region::new(vec![RegionPart::new(outer, loops.collect())])
    }

    /// The boundary of a region of the solid kernel: its first part, one loop per boundary with
    /// the arcs kept as bulges; `None` when it has several parts or a curve that is neither a
    /// segment nor a circular arc.
    #[must_use]
    pub fn of_region(region: &Region) -> Option<Self> {
        let [part] = region.parts() else {
            return None;
        };
        let mut loops = Vec::new();
        let mut bulges = Vec::new();
        for l in std::iter::once(part.outer()).chain(part.holes()) {
            let (points, arcs) = loop_points(l)?;
            loops.push(points);
            bulges.push(arcs);
        }
        Some(Self { loops, bulges })
    }

    /// The boundary with the shaft `openings` taken out, and how many openings that reach the
    /// boundary could not be cut. An opening inside the outer loop and clear of the holes is a new
    /// hole; one that crosses an edge is subtracted, which leaves a notch, as long as the result
    /// is one valid boundary. An opening that does not reach the boundary changes nothing.
    #[must_use]
    pub fn with_openings(&self, openings: &[Vec<[f64; 2]>]) -> (Self, usize) {
        let mut out = self.clone();
        let mut uncut = 0;
        // Openings that overlap are cut as one, so two stairs side by side leave one hole.
        let merged = merge_loops(openings);
        for opening in merged.iter().take(MAX_LOOPS) {
            let mut hole = out.clone();
            hole.loops.push(opening.clone());
            hole.bulges.resize(hole.loops.len(), Vec::new());
            if hole.check().is_ok() {
                out = hole;
                continue;
            }
            let flat = out.flattened(FLAT_CHORD);
            let outer = &flat[0];
            let reaches = opening.iter().any(|p| inside(outer, *p))
                || outer.iter().any(|p| inside(opening, *p))
                || loops_touch(outer, opening);
            if !reaches {
                continue;
            }
            match out.subtract(opening) {
                Some(cut) => out = cut,
                None => uncut += 1,
            }
        }
        (out, uncut)
    }

    /// The boundary without the plan `outline` of a member that passes through the slab: a hole
    /// where the outline lies inside, a notch where it crosses an edge, the boundary as it is
    /// where it does not reach. `None` when what is left is nothing or more than one piece.
    /// Unlike the shafts of [`Self::with_openings`], such outlines are taken out one by one
    /// (the space they enclose stays slab) and their number has no limit.
    #[must_use]
    pub fn without(&self, outline: &[[f64; 2]]) -> Option<Self> {
        if outline.len() < 3 {
            return Some(self.clone());
        }
        let box_of = |points: &[[f64; 2]]| {
            points
                .iter()
                .fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
                    (
                        [lo[0].min(p[0]), lo[1].min(p[1])],
                        [hi[0].max(p[0]), hi[1].max(p[1])],
                    )
                })
        };
        let (lo, hi) = box_of(outline);
        let meets = |other: ([f64; 2], [f64; 2])| {
            (0..2).all(|k| other.0[k] <= hi[k] + MIN_EDGE && other.1[k] >= lo[k] - MIN_EDGE)
        };
        let outer = self.loops.first()?;
        // The usual case costs no boolean: the outline lies inside the outer loop, clear of its
        // edges and of every hole, and becomes a hole as it is.
        let clear = !self.has_arcs()
            && outline.iter().all(|p| inside(outer, *p))
            && !(0..outer.len()).any(|k| meets(box_of(&[outer[k], outer[(k + 1) % outer.len()]])))
            && !self.loops.iter().skip(1).any(|hole| meets(box_of(hole)));
        if clear {
            let mut out = self.clone();
            out.loops.push(outline.to_vec());
            if !out.bulges.is_empty() {
                out.bulges.resize(out.loops.len(), Vec::new());
            }
            return Some(out);
        }
        let tool = Self::polygons(vec![outline.to_vec()]).region().ok()?;
        let result = arc_geom::boolean(
            &self.region().ok()?,
            &tool,
            arc_geom::BooleanOp::Difference,
            &Tolerance::DEFAULT,
            &Limits::DEFAULT,
        )
        .ok()??;
        Self::of_region(&result)
    }

    /// The boundary less the polygon `cut`, when the result is one valid boundary.
    fn subtract(&self, cut: &[[f64; 2]]) -> Option<Self> {
        let tool = Self::polygons(vec![cut.to_vec()]).region().ok()?;
        let result = arc_geom::boolean(
            &self.region().ok()?,
            &tool,
            arc_geom::BooleanOp::Difference,
            &Tolerance::DEFAULT,
            &Limits::DEFAULT,
        )
        .ok()??;
        let boundary = Self::of_region(&result)?;
        boundary.check().is_ok().then_some(boundary)
    }
}

/// The start points and bulges of the curves of a loop; `None` for a curve that is neither a
/// segment nor a circular arc.
fn loop_points(l: &Loop2) -> Option<(Vec<[f64; 2]>, Vec<f64>)> {
    let mut points = Vec::new();
    let mut bulges = Vec::new();
    for curve in l.curves() {
        let p = curve.start_point()?;
        points.push([p.x, p.y]);
        bulges.push(match curve {
            Curve2::Segment(_) => 0.0,
            Curve2::Arc(arc) => (arc.sweep() / 4.0).tan(),
            _ => return None,
        });
    }
    Some((points, bulges))
}

/// The union of `loops` as the outer loops of its parts (an enclosed gap is filled); `loops`
/// as they are when the solid kernel cannot unite them.
pub(crate) fn merge_loops(loops: &[Vec<[f64; 2]>]) -> Vec<Vec<[f64; 2]>> {
    if loops.len() < 2 {
        return loops.to_vec();
    }
    let region = |l: &Vec<[f64; 2]>| Boundary::polygons(vec![l.clone()]).region().ok();
    let mut acc: Option<Region> = None;
    for l in loops.iter().take(MAX_LOOPS) {
        let Some(r) = region(l) else {
            return loops.to_vec();
        };
        acc = Some(match acc {
            None => r,
            Some(a) => match arc_geom::boolean(
                &a,
                &r,
                arc_geom::BooleanOp::Union,
                &Tolerance::DEFAULT,
                &Limits::DEFAULT,
            ) {
                Ok(Some(u)) => u,
                _ => return loops.to_vec(),
            },
        });
    }
    let Some(acc) = acc else {
        return loops.to_vec();
    };
    acc.parts()
        .iter()
        .map(|p| {
            p.outer()
                .curves()
                .iter()
                .filter_map(|c| c.start_point().map(|q| [q.x, q.y]))
                .collect()
        })
        .collect()
}

/// What a floor reads from a snapshot: its data, the elevation of the top and the boundary.
#[derive(Debug, Clone)]
pub struct Derived {
    /// The authored data.
    pub floor: Floor,
    /// The elevation of the slab's top: the level plus the top offset, in meters.
    pub top: f64,
    /// The boundary, derived from the walls, with the shaft openings of the stairs that arrive at
    /// the floor's level taken out.
    pub boundary: Boundary,
    /// The shaft openings that reach the floor but could not be cut.
    pub uncut: usize,
    /// The columns and beams that pass through the slab by a join or a cut but could not be
    /// taken out of it, because the slab would be left in two pieces or not at all.
    pub unpassed: Vec<ObjectId>,
    /// The slope arrow; `None` for a level slab.
    pub arrow: Option<Arrow>,
    /// The plane of the top over the plan: level at `top` without an arrow.
    pub plane: Plane,
}

impl Derived {
    /// Reads the floor `object` of `snapshot`; `None` when the record or its edges are unreadable.
    #[must_use]
    pub fn of(snapshot: &Snapshot, object: &arc_doc::Object) -> Option<Self> {
        let made = crate::made::Made::of(snapshot);
        if !made.owns(object) {
            return Self::make(snapshot, object);
        }
        let make = || Self::make(snapshot, object).map(std::sync::Arc::new);
        crate::made::once(&made.floors, object.id, make).map(|d| d.as_ref().clone())
    }

    /// The floor as its record, its walls and its shafts alone make it, before joins and cuts:
    /// what another body takes space from, and what says whether the floor can give any.
    #[must_use]
    pub fn plain(snapshot: &Snapshot, object: &arc_doc::Object) -> Option<Self> {
        let made = crate::made::Made::of(snapshot);
        if !made.owns(object) {
            return Self::make_with(snapshot, object, false);
        }
        let make = || Self::make_with(snapshot, object, false).map(std::sync::Arc::new);
        crate::made::once(&made.plain_floors, object.id, make).map(|d| d.as_ref().clone())
    }

    fn make(snapshot: &Snapshot, object: &arc_doc::Object) -> Option<Self> {
        Self::make_with(snapshot, object, true)
    }

    fn make_with(snapshot: &Snapshot, object: &arc_doc::Object, joined: bool) -> Option<Self> {
        let floor = Floor::from_values(&object.values)?;
        let level = object
            .header
            .owner
            .and_then(|id| crate::spatial::get(snapshot, id))
            .map_or(0.0, |s| crate::spatial::storey_elevation(snapshot, &s));
        let mut openings = crate::stair::openings_of_floor(snapshot, object);
        openings.extend(crate::ramp::openings_of_floor(snapshot, object));
        let top = level + floor.top_offset;
        // Shafts and vertical openings that pass through the slab's body cut it like a stair.
        openings.extend(crate::opening::cuts(
            snapshot,
            object,
            (top - floor.thickness, top),
        ));
        let arrow = Arrow::read(&object.values, floor::ARROW);
        // A column or a beam the slab gives way to by a join or a cut passes through it like
        // a shaft (see `bodies::gives_way_to`); a sloped slab gives way to none.
        let (mut boundary, uncut) = floor.boundary_in(snapshot)?.with_openings(&openings);
        let mut unpassed = Vec::new();
        if joined && arrow.is_none() {
            for (member, outline) in crate::bodies::passing(snapshot, object.id) {
                match boundary.without(&outline) {
                    Some(rest) => boundary = rest,
                    None => unpassed.push(member),
                }
            }
        }
        let plane = match arrow {
            Some(a) => {
                let g = a.gradient(floor.top_offset);
                Plane {
                    at: a.start,
                    z: top,
                    grad: [g * a.direction.cos(), g * a.direction.sin()],
                }
            }
            None => Plane::level(top),
        };
        Some(Self {
            top,
            floor,
            boundary,
            uncut,
            unpassed,
            arrow,
            plane,
        })
    }

    /// Whether the top slopes.
    #[must_use]
    pub fn sloped(&self) -> bool {
        self.plane.grad[0].hypot(self.plane.grad[1]) > 1.0e-9
    }

    /// Whether the slope is within [`MAX_SLOPE`] (a level slab is).
    #[must_use]
    pub fn slope_ok(&self) -> bool {
        self.arrow.is_none_or(|a| {
            let g = a.gradient(self.floor.top_offset);
            g.is_finite() && g.atan().abs() <= MAX_SLOPE + 1.0e-9
        })
    }

    /// The lowest elevation of the underside and the highest of the top over the slab's plan
    /// (the openings do not matter: they lie inside the outline).
    #[must_use]
    pub fn z_range(&self) -> (f64, f64) {
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for p in self.boundary.loops.iter().flatten() {
            let z = self.plane.z(*p);
            lo = lo.min(z);
            hi = hi.max(z);
        }
        if lo > hi {
            (lo, hi) = (self.top, self.top);
        }
        (lo - self.floor.thickness, hi)
    }

    /// The plane of the underside: the top's, lowered by the thickness.
    #[must_use]
    pub fn underside(&self) -> Plane {
        Plane {
            z: self.plane.z - self.floor.thickness,
            ..self.plane
        }
    }

    /// The area in square meters.
    #[must_use]
    pub fn area(&self) -> f64 {
        self.boundary.area()
    }

    /// The volume of the slab, in cubic meters: the area times the thickness.
    #[must_use]
    pub fn volume(&self) -> f64 {
        self.area() * self.floor.thickness
    }

    /// The solid of the slab.
    ///
    /// # Errors
    /// The solid kernel's errors.
    pub fn solid(&self) -> Result<Polyhedron> {
        if !self.sloped() {
            return self.boundary.solid(self.top, self.floor.thickness);
        }
        shear(
            &self
                .boundary
                .faceted(FLAT_CHORD)
                .solid(0.0, self.floor.thickness)?,
            self.plane,
        )
    }
}

/// `flat`, a slab whose top is at 0, followed along `plane`: every vertex rises by the height of
/// the plane over it. Planes stay planes and the volume stays.
///
/// # Errors
/// The solid kernel's errors.
pub fn shear(flat: &Polyhedron, plane: Plane) -> Result<Polyhedron> {
    let vertices = flat
        .vertices()
        .iter()
        .map(|v| Point3::new(v.x, v.y, v.z + plane.z([v.x, v.y])))
        .collect();
    Polyhedron::new(
        vertices,
        flat.faces().to_vec(),
        &Tolerance::DEFAULT,
        &Limits::DEFAULT,
    )
}

/// The walls of `storey` that have a readable baseline, in identifier order.
#[must_use]
pub fn storey_walls(snapshot: &Snapshot, storey: ObjectId) -> Vec<(ObjectId, Wall)> {
    crate::spatial::walls(snapshot, storey)
        .iter()
        .filter_map(|o| Wall::from_values(&o.values).map(|w| (o.id, w)))
        .filter(|(_, w)| w.length() >= MIN_WALL_LENGTH)
        // An arc wall bounds rooms by its facets.
        .flat_map(|(id, w)| w.facets().into_iter().map(move |f| (id, f)))
        .collect()
}

/// The storey whose walls carry a roof laid on `storey`, and how far it is below it in meters:
/// `storey` itself, or the one under it when `storey` has no walls (a level drawn for the roof).
#[must_use]
pub fn roof_storey(snapshot: &Snapshot, storey: ObjectId) -> (ObjectId, f64) {
    let own = || {
        let object = crate::spatial::get(snapshot, storey)?;
        if !crate::spatial::walls(snapshot, storey).is_empty() {
            return None;
        }
        let level = crate::spatial::storey_elevation(snapshot, &object);
        let below = crate::spatial::storeys(snapshot, object.header.owner?)
            .into_iter()
            .rfind(|s| s.elevation() < level)?;
        Some((below.storey.id, level - below.elevation()))
    };
    own().unwrap_or((storey, 0.0))
}

/// The walls of `storey` that bound rooms: [`storey_walls`] without those whose type is not
/// room-bounding and those a phase demolishes (rooms are those of the finished work).
#[must_use]
pub fn room_walls(snapshot: &Snapshot, storey: ObjectId) -> Vec<(ObjectId, Wall)> {
    use crate::element_type::{TypeKind, WallType, type_of};
    let bounding = |id: ObjectId| {
        let Some(wall) = crate::spatial::get(snapshot, id) else {
            return true;
        };
        // What the wall itself says wins over its type.
        match wall.values.get(crate::types::wall::ROOM_BOUNDING) {
            Some(Some(arc_doc::Value::Bool(own))) => *own,
            _ => type_of(snapshot, TypeKind::Wall, &wall.values)
                .and_then(|t| WallType::from_values(&t.values))
                .is_none_or(|t| t.room_bounding),
        }
    };
    storey_walls(snapshot, storey)
        .into_iter()
        .filter(|(id, _)| bounding(*id) && !crate::phase::is_demolished(snapshot, *id))
        .collect()
}

/// Why walls cannot make a floor boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallsRefusal {
    /// Fewer than three walls, a wall named twice, or no closed loop around the point.
    NoLoop,
    /// Two walls that follow each other are parallel: they do not meet.
    Parallel,
}

/// Where two collinear walls that follow each other meet: the middle of their nearest ends, on
/// the line of the second; `None` when the lines are not the same line. The walls may run either
/// way (a wall drawn back over part of another).
fn junction(w0: &Wall, w1: &Wall, a: &Line, b: &Line) -> Option<[f64; 2]> {
    if cross(a.dir, b.dir).abs() > 1.0e-9 || cross(sub(b.at, a.at), a.dir).abs() > 1.0e-3 {
        return None;
    }
    let ends = |w: &Wall| [w.start, w.end];
    let mut best: Option<(f64, [f64; 2])> = None;
    for p in ends(w0) {
        for q in ends(w1) {
            let d = sub(q, p);
            let gap = d[0].hypot(d[1]);
            if best.is_none_or(|(g, _)| gap < g) {
                best = Some((gap, [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]));
            }
        }
    }
    best.map(|(_, m)| b.project(m))
}

/// The vertices of a floor over the closed chain `walls` (in order, each meeting the next and the
/// last meeting the first; a wall that bounds the region on two separate stretches, such as a
/// through wall that a notch ends on, appears twice), edges on the chosen `face`. For [`Face::Interior`] and
/// [`Face::Exterior`] the face is the one that looks into, or away from, the area the chain
/// encloses, whichever side of its baseline that is.
///
/// # Errors
/// [`WallsRefusal`].
pub fn vertices_of_walls(
    walls: &[(ObjectId, Wall)],
    face: Face,
    offset: f64,
) -> std::result::Result<Vec<Vertex>, WallsRefusal> {
    vertices_by(walls, offset, &|_, _| face)
}

/// [`vertices_of_walls`] with a face per wall: `want` names the face of the edge along wall `k`,
/// given the center-line polygon of the chain. A wall that continues one of another thickness on
/// the same line makes a step of two vertices.
///
/// # Errors
/// [`WallsRefusal`].
pub fn vertices_by(
    walls: &[(ObjectId, Wall)],
    offset: f64,
    want: &dyn Fn(usize, &[[f64; 2]]) -> Face,
) -> std::result::Result<Vec<Vertex>, WallsRefusal> {
    // shortcut: an arc of which one piece is in the chain is not seen as an arc here, pass the
    // arcs of the storey with `vertices_with` where a wall region is at hand.
    vertices_with(walls, offset, want, &arcs_of(walls))
}

/// The arc walls among `walls`, which holds the pieces of an arc one after the other: the
/// walls with two pieces that turn from each other.
#[must_use]
pub fn arcs_of(walls: &[(ObjectId, Wall)]) -> Vec<ObjectId> {
    let n = walls.len();
    let mut arcs: Vec<ObjectId> = (0..n)
        .filter(|&k| {
            let (a, b) = (&walls[k], &walls[(k + 1) % n]);
            a.0 == b.0
                && cross(sub(a.1.end, a.1.start), sub(b.1.end, b.1.start)).abs()
                    > 1.0e-9 * a.1.length() * b.1.length()
        })
        .map(|k| walls[k].0)
        .collect();
    arcs.sort_unstable();
    arcs.dedup();
    arcs
}

/// [`vertices_by`] with the arc walls named: `arcs` holds the walls of which `walls` has
/// pieces of an arc (a wall region names those of its storey).
///
/// A chain of straight walls is read with every face run to where it meets the next; where
/// that is a sound loop it is the boundary, whatever its shape. A chain with a piece of an arc
/// must also lie along its center line ([`near`]); one that does not, in no reading, is
/// refused, because a loop that runs far out of its walls is worse than none.
///
/// # Errors
/// [`WallsRefusal`].
pub fn vertices_with(
    walls: &[(ObjectId, Wall)],
    offset: f64,
    want: &dyn Fn(usize, &[[f64; 2]]) -> Face,
    arcs: &[ObjectId],
) -> std::result::Result<Vec<Vertex>, WallsRefusal> {
    // The faces are asked once, with the center line of the whole chain.
    let center = vec![Face::Center; walls.len()];
    let polygon = read(walls, offset, &center, Steps::None, arcs)?.polygon;
    let asked: Vec<Face> = (0..walls.len()).map(|k| want(k, &polygon)).collect();
    let inner = offset.abs() < 1.0e-12
        && asked
            .iter()
            .all(|f| matches!(f, Face::Interior | Face::CoreInterior));
    let fits =
        |vertices: &[Vertex]| sound(vertices) && near(vertices, &polygon, walls, offset, inner);
    // Every face runs to where it meets the next, but for the step where an arc runs into a
    // wall of another thickness.
    let first = read(walls, offset, &asked, Steps::Arcs, arcs)?;
    if !walls.iter().any(|(id, _)| arcs.contains(id)) {
        // Straight walls: where that is a sound loop it is the boundary, so a plan that closes
        // this way is read in no other.
        if sound(&first.vertices) {
            return Ok(first.vertices);
        }
        return Ok(repaired(walls, offset, &asked, arcs)
            .filter(|vertices| fits(vertices))
            .unwrap_or(first.vertices));
    }
    if fits(&first.vertices) {
        return Ok(first.vertices);
    }

    if let Some(vertices) = repaired(walls, offset, &asked, arcs).filter(|v| fits(v)) {
        return Ok(vertices);
    }
    // The reading without a step, which closed such plans before, unless it is turned inside
    // out, larger than its center line, or a loop of inner faces that leaves its center line: a
    // sharp corner whose faces meet far off lies inside, a spike does not.
    let plain = if first.stepped {
        read(walls, offset, &asked, Steps::None, arcs)?.vertices
    } else {
        first.vertices
    };
    let points: Vec<[f64; 2]> = plain.iter().map(|v| v.point).collect();
    let kept = !inner
        || points
            .iter()
            .all(|p| inside(&polygon, *p) || away(&polygon, *p) < 1.0e-6);
    // Faces that are not inner ones (the outline of a gross area) were taken as they came,
    // with a crossing of millimeters in a corner: they stay, where they lie along the center
    // line.
    if sound(&plain) && right_way(&points, &polygon, inner) && kept
        || !inner && near(&plain, &polygon, walls, offset, false)
    {
        Ok(plain)
    } else {
        Err(WallsRefusal::NoLoop)
    }
}

/// Whether the vertices are a loop a boundary may have: simple, with edges long enough.
fn sound(vertices: &[Vertex]) -> bool {
    Boundary {
        loops: vec![vertices.iter().map(|v| v.point).collect()],
        ..Boundary::default()
    }
    .check()
    .is_ok()
}

/// Whether the loop `points` runs the way its center line `polygon` does and, as a loop of
/// inner faces, is no larger than it.
fn right_way(points: &[[f64; 2]], polygon: &[[f64; 2]], inner: bool) -> bool {
    let (own, center) = (signed_area(points), signed_area(polygon));
    own * center > 0.0 && (!inner || own.abs() <= center.abs() + 1.0e-9)
}

/// Whether the loop of `vertices` lies along the center line `polygon` of its walls: it runs
/// the same way, a loop of inner faces is no larger, its area differs from that of the center
/// line by no more than the band of the walls' thickness, and no vertex is farther from the
/// center line than one and a half times the thickest wall.
fn near(
    vertices: &[Vertex],
    polygon: &[[f64; 2]],
    walls: &[(ObjectId, Wall)],
    offset: f64,
    inner: bool,
) -> bool {
    let points: Vec<[f64; 2]> = vertices.iter().map(|v| v.point).collect();
    let n = polygon.len();
    let around: f64 = (0..n)
        .map(|k| sub(polygon[(k + 1) % n], polygon[k]))
        .map(|d| d[0].hypot(d[1]))
        .sum();
    let thickest = walls.iter().map(|(_, w)| w.thickness).fold(0.0, f64::max) + offset.abs();
    right_way(&points, polygon, inner)
        && (signed_area(&points).abs() - signed_area(polygon).abs()).abs() <= around * thickest
        && points.iter().all(|p| away(polygon, *p) <= 1.5 * thickest)
}

/// The distance of `p` from the nearest edge of the loop `polygon`.
fn away(polygon: &[[f64; 2]], p: [f64; 2]) -> f64 {
    let n = polygon.len();
    (0..n)
        .map(|k| {
            let (from, d) = (polygon[k], sub(polygon[(k + 1) % n], polygon[k]));
            let t = (dot(sub(p, from), d) / dot(d, d).max(1.0e-18)).clamp(0.0, 1.0);
            let foot = sub(p, [from[0] + d[0] * t, from[1] + d[1] * t]);
            foot[0].hypot(foot[1])
        })
        .fold(f64::MAX, f64::min)
}

/// The reading of a chain whose first reading is no sound loop. Two things are read otherwise:
///
/// - The step of [`Steps`] is made between any two walls, not only where an arc ends.
/// - A wall shorter than it is thick may have no edge of its own on the chosen face: the faces
///   of its neighbors meet before they reach it (a rest of a few millimeters between two
///   rounded corners). Such walls are left out and the chain is read again, until every wall
///   that is left has its edge. A chain that cannot be read without them stays as it was read
///   with them.
fn repaired(
    walls: &[(ObjectId, Wall)],
    offset: f64,
    asked: &[Face],
    arcs: &[ObjectId],
) -> Option<Vec<Vertex>> {
    let mut chain: Vec<usize> = (0..walls.len()).collect();
    let mut before = None;
    // Every round leaves a wall out, so there are no more rounds than walls.
    loop {
        let current: Vec<(ObjectId, Wall)> = chain
            .iter()
            .filter_map(|k| walls.get(*k).copied())
            .collect();
        let faces: Vec<Face> = chain
            .iter()
            .filter_map(|k| asked.get(*k).copied())
            .collect();
        let Ok(reading) = read(&current, offset, &faces, Steps::All, arcs) else {
            return before;
        };
        if reading.swallowed.is_empty() {
            return Some(reading.vertices);
        }
        let mut at = 0;
        chain.retain(|_| {
            at += 1;
            !reading.swallowed.contains(&(at - 1))
        });
        before = Some(reading.vertices);
    }
}

/// What one reading of a chain gives.
struct Reading {
    /// The center line of the chain: vertex k is where wall k-1 meets wall k.
    polygon: Vec<[f64; 2]>,
    vertices: Vec<Vertex>,
    /// The walls that have no edge of their own; only a reading with [`Steps::All`] names any.
    swallowed: Vec<usize>,
    /// Whether a step was made.
    stepped: bool,
}

/// Where a reading makes a step between two walls that follow each other. Walls that go on
/// nearly in one line but whose faces do not (another thickness) have face lines that meet far
/// from where the walls meet. Where the drawn walls do not join in such a corner (it would
/// reach farther past an end, or deeper into a wall, than a corner may), each wall ends square
/// and the boundary makes a step where they meet, as it does for walls in one line.
#[derive(Clone, Copy, PartialEq)]
enum Steps {
    /// Nowhere.
    None,
    /// Where a piece of an arc wall meets another wall: an arc that runs into a wall of
    /// another thickness. No third wall is looked for there.
    Arcs,
    /// Between any two walls.
    All,
}

/// The sine of the angle below which two walls that follow each other run nearly in one line:
/// 7.5 degrees, more than a facet of an arc turns from the wall the arc runs into.
const NEARLY_IN_LINE: f64 = 0.13;

/// The face of each wall of a chain with the center line `polygon` on its baseline, for the
/// faces `asked`, which look toward the area the chain encloses or away from it.
fn facing(walls: &[(ObjectId, Wall)], polygon: &[[f64; 2]], asked: &[Face]) -> Vec<Face> {
    let n = walls.len();
    let ccw = signed_area(polygon) > 0.0;
    (0..n)
        .map(|k| {
            let face = asked[k];
            if face == Face::Center {
                return Face::Center;
            }
            // The wall runs from vertex k to vertex k+1 of the polygon; the area is on the left
            // of that run when the polygon runs counterclockwise.
            let run = sub(polygon[(k + 1) % n], polygon[k]);
            let base = sub(walls[k].1.end, walls[k].1.start);
            let same = dot(run, base) >= 0.0;
            let area_on_left_of_baseline = ccw == same;
            // The left of the baseline is the exterior face.
            let toward_area = if area_on_left_of_baseline {
                Face::Exterior
            } else {
                Face::Interior
            };
            // The face the caller asked for, looking toward the area or away from it, on the
            // wall's surface (`Interior`, `Exterior`) or on its core.
            let core = matches!(face, Face::CoreInterior | Face::CoreExterior);
            let toward = matches!(face, Face::Interior | Face::CoreInterior);
            let left = (toward_area == Face::Exterior) == toward;
            match (core, left) {
                (false, true) => Face::Exterior,
                (false, false) => Face::Interior,
                (true, true) => Face::CoreExterior,
                (true, false) => Face::CoreInterior,
            }
        })
        .collect()
}

/// The step between the faces `a` of the wall `w0` and `b` of the wall `w1` that follows it,
/// whose lines meet in `p`: the two points of the step, or `None` where the faces run to `p`.
/// `center` holds the loop's center line before, at and after the corner.
fn step(
    (w0, a): (&Wall, &Line),
    (w1, b): (&Wall, &Line),
    p: [f64; 2],
    [before, m, after]: [[f64; 2]; 3],
) -> Option<[[f64; 2]; 2]> {
    let (back, on) = (sub(before, m), sub(after, m));
    let to = sub(p, m);
    let (from, onto) = (a.project(m), b.project(m));
    // How far the two faces are out of line where the walls meet.
    let reach = |q: [f64; 2]| {
        let d = sub(q, m);
        d[0].hypot(d[1])
    };
    let apart = (reach(onto) - reach(from)).abs();
    // As for the drawn walls: a corner may reach past the end of a wall only so far, and into
    // a wall only a share of its length. Of the two corners of walls out of line, one lies as
    // far into each wall as the other lies past its end.
    let refused = to[0].hypot(to[1]) > crate::join::MITER_LIMIT * w0.thickness.max(w1.thickness)
        || dot(to, back).abs() > crate::join::MAX_REACH * dot(back, back)
        || dot(to, on).abs() > crate::join::MAX_REACH * dot(on, on);
    (dot(back, on) < 0.0
        && cross(a.dir, b.dir).abs() < NEARLY_IN_LINE
        && apart > MIN_EDGE
        && refused)
        .then_some([from, onto])
}

/// Reads the chain `walls` with the faces `asked` of its walls and the steps of `steps`.
fn read(
    walls: &[(ObjectId, Wall)],
    offset: f64,
    asked: &[Face],
    steps: Steps,
    arcs: &[ObjectId],
) -> std::result::Result<Reading, WallsRefusal> {
    let n = walls.len();
    if !(3..=MAX_VERTICES).contains(&n) || asked.len() != n {
        return Err(WallsRefusal::NoLoop);
    }
    let stepped = std::cell::Cell::new(false);
    // Vertex k is where wall k-1 meets wall k: one point, or two where a step is needed.
    let lines = |faces: &[Face],
                 center: Option<&[[f64; 2]]>|
     -> std::result::Result<Vec<Vec<[f64; 2]>>, WallsRefusal> {
        (0..n)
            .map(|k| {
                let before = (k + n - 1) % n;
                let (w0, w1) = (&walls[before].1, &walls[k].1);
                let a = Line::of_face(w0, faces[before], offset);
                let b = Line::of_face(w1, faces[k], offset);
                let (a, b) = a.zip(b).ok_or(WallsRefusal::Parallel)?;
                if let Some(p) = a.meet(&b) {
                    let here = match steps {
                        Steps::None => false,
                        Steps::All => true,
                        Steps::Arcs => {
                            walls[before].0 != walls[k].0
                                && (arcs.contains(&walls[before].0) || arcs.contains(&walls[k].0))
                        }
                    };
                    // The step, measured on the loop's own center line.
                    if let Some(center) = center.filter(|_| here) {
                        let (m, back, on) = (center[k], center[before], center[(k + 1) % n]);
                        if let Some(step) = step((w0, &a), (w1, &b), p, [back, m, on]) {
                            stepped.set(true);
                            return Ok(step.to_vec());
                        }
                    }
                    return Ok(vec![p]);
                }
                // Collinear neighbors (a wall split in two) meet where their ends meet.
                if let Some(p) = junction(w0, w1, &a, &b) {
                    return Ok(vec![p]);
                }
                let base = Line::through(w0.start, w0.end).zip(Line::through(w1.start, w1.end));
                match base.and_then(|(x, y)| junction(w0, w1, &x, &y)) {
                    Some(m) => Ok(vec![a.project(m), b.project(m)]),
                    None => Err(WallsRefusal::Parallel),
                }
            })
            .collect()
    };
    // The center lines give the polygon whose direction says which side the area is on.
    let centers = lines(&vec![Face::Center; n], None)?;
    let polygon: Vec<[f64; 2]> = centers.iter().filter_map(|p| p.last().copied()).collect();
    if polygon.len() != n {
        return Err(WallsRefusal::NoLoop);
    }
    let faces = facing(walls, &polygon, asked);
    let points = lines(&faces, Some(&polygon))?;
    // A short stretch whose edge on its face would run against it has none.
    let swallowed: Vec<usize> = (0..n)
        .filter(|&k| {
            let next = (k + 1) % n;
            let (Some(from), Some(to)) = (points[k].last(), points[next].first()) else {
                return false;
            };
            let run = sub(polygon[next], polygon[k]);
            steps == Steps::All
                && dot(sub(*to, *from), run) < -1.0e-12
                && run[0].hypot(run[1]) < walls[k].1.thickness
        })
        .collect();
    let vertices = (0..n)
        .flat_map(|k| {
            let last = points[k].len() - 1;
            points[k]
                .iter()
                .enumerate()
                .map(move |(i, point)| (k, i == last, *point))
        })
        .map(|(k, along_wall, point)| Vertex {
            loop_index: 0,
            point,
            // The edge from vertex k follows wall k; the step of a separation line follows none.
            edge: along_wall.then_some(Association {
                wall: walls[k].0,
                face: faces[k],
                offset,
            }),
            bulge: 0.0,
        })
        .collect();
    Ok(Reading {
        polygon,
        vertices,
        stepped: stepped.get(),
        swallowed: if n - swallowed.len() >= 3 {
            swallowed
        } else {
            Vec::new()
        },
    })
}

/// The vertices of an outline over the open chain `walls` (two or more, in order, each meeting the
/// next; the last does not meet the first): edges on the chosen `face` follow each wall, and the
/// closing edge from the end of the last wall back to the start of the first follows none. This is
/// the outline of a dormer, which a roof closes along the line it meets the dormer's walls.
/// [`Face::Interior`] and [`Face::Exterior`] look into, or away from, the area the chain encloses.
///
/// # Errors
/// [`WallsRefusal`].
pub fn vertices_of_chain(
    walls: &[(ObjectId, Wall)],
    face: Face,
    offset: f64,
) -> std::result::Result<Vec<Vertex>, WallsRefusal> {
    let n = walls.len();
    if !(2..MAX_VERTICES).contains(&n) {
        return Err(WallsRefusal::NoLoop);
    }
    let lines = |faces: &[Face]| -> std::result::Result<Vec<Line>, WallsRefusal> {
        walls
            .iter()
            .zip(faces)
            .map(|((_, w), f)| Line::of_face(w, *f, offset).ok_or(WallsRefusal::Parallel))
            .collect()
    };
    let meets = |lines: &[Line]| -> std::result::Result<Vec<[f64; 2]>, WallsRefusal> {
        (1..n)
            .map(|k| {
                lines[k - 1]
                    .meet(&lines[k])
                    .or_else(|| junction(&walls[k - 1].1, &walls[k].1, &lines[k - 1], &lines[k]))
                    .ok_or(WallsRefusal::Parallel)
            })
            .collect()
    };
    let centers = lines(&vec![Face::Center; n])?;
    let joints = meets(&centers)?;
    // The open ends: the end of each outer wall that is farther from its joint.
    let far = |w: &Wall, joint: [f64; 2]| {
        let d = |p: [f64; 2]| sub(p, joint)[0].hypot(sub(p, joint)[1]);
        if d(w.start) >= d(w.end) {
            w.start
        } else {
            w.end
        }
    };
    let mut polygon = vec![far(&walls[0].1, joints[0])];
    polygon.extend(joints.iter().copied());
    polygon.push(far(&walls[n - 1].1, joints[n - 2]));
    let ccw = signed_area(&polygon) > 0.0;
    let faces: Vec<Face> = (0..n)
        .map(|k| {
            if face == Face::Center {
                return Face::Center;
            }
            let run = sub(polygon[k + 1], polygon[k]);
            let base = sub(walls[k].1.end, walls[k].1.start);
            let area_on_left_of_baseline = ccw == (dot(run, base) >= 0.0);
            let toward_area = if area_on_left_of_baseline {
                Face::Exterior
            } else {
                Face::Interior
            };
            let core = matches!(face, Face::CoreInterior | Face::CoreExterior);
            let toward = matches!(face, Face::Interior | Face::CoreInterior);
            match (core, (toward_area == Face::Exterior) == toward) {
                (false, true) => Face::Exterior,
                (false, false) => Face::Interior,
                (true, true) => Face::CoreExterior,
                (true, false) => Face::CoreInterior,
            }
        })
        .collect();
    let face_lines = lines(&faces)?;
    let inner = meets(&face_lines)?;
    let mut points = vec![face_lines[0].project(polygon[0])];
    points.extend(inner);
    points.push(face_lines[n - 1].project(polygon[n]));
    Ok(points
        .into_iter()
        .enumerate()
        .map(|(k, point)| Vertex {
            loop_index: 0,
            point,
            // Vertex k starts the edge that follows wall k; the last one starts the closing edge.
            edge: walls.get(k).map(|(id, _)| Association {
                wall: *id,
                face: faces[k],
                offset,
            }),
            bulge: 0.0,
        })
        .collect())
}

/// What a click picks among the walls of a storey.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// The click is on this wall.
    Wall(ObjectId),
    /// The click is inside a closed loop of joined walls: the walls of the smallest such loop, in
    /// order around it.
    Loop(Vec<ObjectId>),
}

/// The wall whose body (with a small margin) holds `p`, the nearest one.
#[must_use]
pub fn wall_at(walls: &[(ObjectId, Wall)], p: [f64; 2]) -> Option<ObjectId> {
    walls
        .iter()
        .filter_map(|(id, w)| {
            let base = Line::through(w.start, w.end)?;
            let rel = sub(p, w.start);
            let along = dot(rel, base.dir);
            let across = cross(base.dir, rel);
            let (low, high) = w.extent();
            let gap = (low - across).max(across - high).max(0.0);
            let beyond = (-along).max(along - w.length()).max(0.0);
            let miss = gap.hypot(beyond);
            (miss <= PICK_MARGIN).then_some((miss, *id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| id)
}

/// The pairs of walls that lie on top of each other: collinear within the region tolerance and
/// sharing a stretch longer than it. A model-check finding; region finding counts each shared
/// stretch once, so such walls bound regions as one wall.
#[must_use]
pub fn overlapping_walls(walls: &[(ObjectId, Wall)]) -> Vec<(ObjectId, ObjectId)> {
    let tol = 1.0e-3;
    let mut out = Vec::new();
    for (i, (a_id, a)) in walls.iter().enumerate().take(MAX_PICKED) {
        let Some(base) = Line::through(a.start, a.end) else {
            continue;
        };
        let length = a.length();
        for (b_id, b) in walls.iter().skip(i + 1).take(MAX_PICKED) {
            let across = |q: [f64; 2]| cross(base.dir, sub(q, a.start)).abs();
            if across(b.start) > tol || across(b.end) > tol {
                continue;
            }
            let (s, e) = (
                dot(sub(b.start, a.start), base.dir),
                dot(sub(b.end, a.start), base.dir),
            );
            if s.max(e).min(length) - s.min(e).max(0.0) > tol {
                out.push((*a_id, *b_id));
            }
        }
    }
    out
}

/// The directed piece of a wall between two nodes.
#[derive(Debug, Clone, Copy)]
struct Piece {
    from: usize,
    to: usize,
    wall: usize,
}

/// Where the center lines of two walls cross strictly inside both; `None` for parallel walls and
/// for walls that only meet at an end (the ends are nodes already).
fn crossing(a: &Wall, b: &Wall, tol: f64) -> Option<[f64; 2]> {
    let (r, s) = (sub(a.end, a.start), sub(b.end, b.start));
    let denom = cross(r, s);
    let (la, lb) = (a.length(), b.length());
    if denom.abs() <= 1.0e-12 * la * lb {
        return None;
    }
    let q = sub(b.start, a.start);
    let t = cross(q, s) / denom;
    let u = cross(q, r) / denom;
    let (ta, tb) = (tol / la, tol / lb);
    ((ta..=1.0 - ta).contains(&t) && (tb..=1.0 - tb).contains(&u))
        .then(|| [a.start[0] + r[0] * t, a.start[1] + r[1] * t])
}

/// The walls of a loop in order, as they were given. The facets of an arc wall share its id, so a
/// loop carries the pieces themselves.
pub type Chain = Vec<(ObjectId, Wall)>;

/// The ids of `chain`, in order.
#[must_use]
pub fn ids(chain: &[(ObjectId, Wall)]) -> Vec<ObjectId> {
    chain.iter().map(|(id, _)| *id).collect()
}

/// One closed region of a storey's walls: a face of the plan the walls make.
#[derive(Debug, Clone, PartialEq)]
pub struct WallRegion {
    /// The area inside the center lines of the walls, in square meters.
    pub area: f64,
    /// The corners of the loop on the center lines, counterclockwise.
    pub polygon: Vec<[f64; 2]>,
    /// The walls around the region in order, one entry per stretch (a through wall that another
    /// wall's ends land on appears twice); `None` when the loop has fewer than three walls.
    pub walls: Option<Chain>,
    /// The closed loops of walls inside the region that touch none of its walls (a courtyard), each
    /// as its walls in order: the region's holes, bounded by the outer faces of those walls. Only
    /// the outermost loops are listed; a loop inside a hole is a region of its own.
    pub holes: Vec<Chain>,
    /// The area inside the center lines of the walls with the holes' center-line areas taken out,
    /// in square meters.
    pub center_area: f64,
    /// The arc walls among the walls the regions were found in ([`arcs_of`]).
    pub arcs: Vec<ObjectId>,
}

impl WallRegion {
    /// Whether `p` is inside the loop on the center lines.
    #[must_use]
    pub fn contains(&self, p: [f64; 2]) -> bool {
        inside(&self.polygon, p)
    }
}

/// The smallest of `regions` that holds `p`.
#[must_use]
pub fn smallest_around(regions: &[WallRegion], p: [f64; 2]) -> Option<usize> {
    regions
        .iter()
        .enumerate()
        .filter(|(_, r)| r.contains(p))
        .min_by(|a, b| a.1.area.total_cmp(&b.1.area))
        .map(|(k, _)| k)
}

/// The walls of the smallest closed loop of walls around `p`, in order; walls are joined where
/// their ends meet or an end lies on another wall (a T). `None` when no loop encloses the point,
/// or the search exceeds its bounds.
#[must_use]
pub fn loop_around(walls: &[(ObjectId, Wall)], p: [f64; 2]) -> Option<Vec<ObjectId>> {
    region_around(walls, p)?.walls.map(|chain| ids(&chain))
}

/// The smallest region around `p`: the walls of its loop and the loops of its holes. A point in
/// a courtyard is in the courtyard's own region, which is smaller.
#[must_use]
pub fn region_around(walls: &[(ObjectId, Wall)], p: [f64; 2]) -> Option<WallRegion> {
    let all = regions(walls)?;
    all.get(smallest_around(&all, p)?).cloned()
}

/// The walls around the whole building at `p`, in order: the outer loop of the joined walls that
/// hold the point, without the partitions inside. `None` when no closed loop holds it.
#[must_use]
pub fn outline_around(walls: &[(ObjectId, Wall)], p: [f64; 2]) -> Option<Vec<ObjectId>> {
    let outer = faces(walls)?.1;
    let around = outer.into_iter().filter(|r| r.contains(p));
    let widest = around.max_by(|a, b| a.area.total_cmp(&b.area))?;
    widest.walls.map(|chain| ids(&chain))
}

/// Points that [`wall_at`] reads as the walls around the whole building at `p`. `None` where those
/// are the walls of the smallest loop around it, or a wall has no point of its own.
#[must_use]
pub fn outline_picks(walls: &[(ObjectId, Wall)], p: [f64; 2]) -> Option<Vec<[f64; 2]>> {
    let outline = outline_around(walls, p)?;
    let room = loop_around(walls, p).unwrap_or_default();
    if room.len() == outline.len() && room.iter().all(|id| outline.contains(id)) {
        return None;
    }
    outline
        .into_iter()
        .map(|id| {
            let (_, w) = walls.iter().find(|(k, w)| *k == id && w.length() > 0.0)?;
            [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8, 0.1, 0.9]
                .into_iter()
                .map(|t| [0, 1].map(|k| w.start[k] + (w.end[k] - w.start[k]) * t))
                .find(|q| wall_at(walls, *q) == Some(id))
        })
        .collect()
}

/// Every closed region of the plan the walls make, found once: walls are joined where their ends
/// meet or an end lies on another wall (a T). `None` when the search exceeds its bounds.
#[must_use]
pub fn regions(walls: &[(ObjectId, Wall)]) -> Option<Vec<WallRegion>> {
    faces(walls).map(|(inner, _)| inner)
}

/// The closed regions of the walls, and the outer loop of each group of joined walls.
#[allow(
    clippy::too_many_lines,
    reason = "one search: nodes, pieces, face walk, spur removal"
)]
fn faces(walls: &[(ObjectId, Wall)]) -> Option<(Vec<WallRegion>, Vec<WallRegion>)> {
    if walls.is_empty() || walls.len() > MAX_PICKED {
        return None;
    }
    let given = walls;
    let arcs = arcs_of(given);
    let snapped = snap_ends_to_walls(walls, &arcs);
    let walls = snapped.as_slice();
    let tol = 1.0e-3;
    let mut nodes: Vec<[f64; 2]> = Vec::new();
    let node_of = |q: [f64; 2], nodes: &mut Vec<[f64; 2]>| -> usize {
        match nodes
            .iter()
            .position(|n| (n[0] - q[0]).hypot(n[1] - q[1]) < tol)
        {
            Some(k) => k,
            None => {
                nodes.push(q);
                nodes.len() - 1
            }
        }
    };
    // Each wall's nodes along it: its ends, the ends of other walls that lie on it, and the
    // points where other walls cross it.
    let ends: Vec<[f64; 2]> = walls.iter().flat_map(|(_, w)| [w.start, w.end]).collect();
    let mut pieces: Vec<Piece> = Vec::new();
    // Walls on top of each other make the same pieces; each stretch is kept once and belongs to
    // the longest wall over it, so overlapping walls bound regions as their union instead of
    // leaving a face of no width or a chain that turns back on one line.
    let mut taken: std::collections::BTreeMap<(usize, usize), usize> =
        std::collections::BTreeMap::new();
    for (k, (_, w)) in walls.iter().enumerate() {
        let base = Line::through(w.start, w.end)?;
        let length = w.length();
        let mut along: Vec<(f64, [f64; 2])> = vec![(0.0, w.start), (length, w.end)];
        for q in &ends {
            let rel = sub(*q, w.start);
            let t = dot(rel, base.dir);
            if t > tol && t < length - tol && cross(base.dir, rel).abs() < tol {
                along.push((t, *q));
            }
        }
        // Walls that cross this one split it too, whether or not they end beyond it.
        for (j, (_, other)) in walls.iter().enumerate() {
            if j == k {
                continue;
            }
            if let Some(at) = crossing(w, other, tol) {
                along.push((dot(sub(at, w.start), base.dir), at));
            }
        }
        along.sort_by(|a, b| a.0.total_cmp(&b.0));
        let ids: Vec<usize> = along.iter().map(|(_, q)| node_of(*q, &mut nodes)).collect();
        for pair in ids.windows(2) {
            if pair[0] == pair[1] {
                continue;
            }
            let key = (pair[0].min(pair[1]), pair[0].max(pair[1]));
            if let Some(&at) = taken.get(&key) {
                // A wall wins over a separation line on the same stretch, then the longer one.
                let other = &walls[pieces[at].wall].1;
                if (w.thickness > 0.0, length) > (other.thickness > 0.0, other.length()) {
                    pieces[at].wall = k;
                    pieces[at + 1].wall = k;
                }
            } else {
                taken.insert(key, pieces.len());
                pieces.push(Piece {
                    from: pair[0],
                    to: pair[1],
                    wall: k,
                });
                pieces.push(Piece {
                    from: pair[1],
                    to: pair[0],
                    wall: k,
                });
            }
        }
    }
    // The next piece of the face on the left of a piece: at its end, the piece that turns most
    // clockwise from the way back.
    let angle = |piece: &Piece| {
        let d = sub(nodes[piece.to], nodes[piece.from]);
        d[1].atan2(d[0])
    };
    let next_of = |piece: &Piece| -> Option<usize> {
        let back = angle(piece) + std::f64::consts::PI;
        let mut best: Option<(f64, usize)> = None;
        for (k, q) in pieces.iter().enumerate() {
            if q.from != piece.to || (q.to == piece.from && q.wall == piece.wall) {
                continue;
            }
            // Counterclockwise angle from the way back to the candidate, in (0, 2 pi].
            let mut turn = (angle(q) - back).rem_euclid(std::f64::consts::TAU);
            if turn <= 1.0e-12 {
                turn = std::f64::consts::TAU;
            }
            if best.is_none_or(|(t, _)| turn > t) {
                best = Some((turn, k));
            }
        }
        // A dead end turns back along the same piece.
        best.map(|(_, k)| k).or_else(|| {
            pieces
                .iter()
                .position(|q| q.from == piece.to && q.to == piece.from && q.wall == piece.wall)
        })
    };
    let mut seen = vec![false; pieces.len()];
    let mut found: Vec<WallRegion> = Vec::new();
    let mut outer: Vec<WallRegion> = Vec::new();
    let mut sides: Vec<Vec<usize>> = Vec::new();
    for start in 0..pieces.len() {
        if seen[start] {
            continue;
        }
        let mut cycle = Vec::new();
        let mut at = start;
        while !seen[at] && cycle.len() <= pieces.len() {
            seen[at] = true;
            cycle.push(at);
            at = next_of(&pieces[at])?;
        }
        if at != start {
            continue;
        }
        let stack = without_spurs(&cycle, &pieces);
        if stack.len() < 3 {
            continue;
        }
        let polygon: Vec<[f64; 2]> = stack.iter().map(|&k| nodes[pieces[k].from]).collect();
        let area = signed_area(&polygon);
        if area <= 0.0 {
            // The walk around the outside of joined walls runs clockwise.
            outer.push(WallRegion {
                area: -area,
                polygon: polygon.into_iter().rev().collect(),
                walls: chain_of(&stack, &pieces, given)
                    .map(|chain| chain.into_iter().rev().collect()),
                holes: Vec::new(),
                center_area: -area,
                arcs: arcs.clone(),
            });
            continue;
        }
        found.push(WallRegion {
            area,
            polygon,
            walls: chain_of(&stack, &pieces, given),
            holes: Vec::new(),
            center_area: area,
            arcs: arcs.clone(),
        });
        sides.push(stack);
    }
    nest(&mut found, &sides, &pieces, given);
    Some((found, outer))
}

/// The walls along `sides` (indices of `pieces`, a closed walk), each once; `None` for fewer than
/// three.
fn chain_of(sides: &[usize], pieces: &[Piece], walls: &[(ObjectId, Wall)]) -> Option<Chain> {
    let mut order: Vec<usize> = Vec::new();
    for &k in sides {
        let wall = pieces[k].wall;
        if order.last() != Some(&wall) {
            order.push(wall);
        }
    }
    // The loop closes: the last wall may be the first one continued.
    if order.len() > 1 && order.first() == order.last() {
        order.pop();
    }
    (order.len() >= 3).then(|| order.into_iter().map(|k| walls[k]).collect())
}

/// `walls` with each end that lands in the body of another wall (not at its ends, not on its
/// line) moved onto that wall's baseline, so a partition drawn to the face of a wall, which is
/// where the pointer snaps, still makes a T with it. An end beside the body that already makes a
/// corner with a third wall stays: it is a lining along the other wall (`arcs` make none). Only the
/// topology uses the copy.
fn snap_ends_to_walls(walls: &[(ObjectId, Wall)], arcs: &[ObjectId]) -> Vec<(ObjectId, Wall)> {
    let tol = 1.0e-3;
    let mut out = walls.to_vec();
    for (k, (id, w)) in out.iter_mut().enumerate() {
        for end in [&mut w.start, &mut w.end] {
            let corner = walls.iter().enumerate().any(|(j, (other, o))| {
                j != k
                    && ![&*id, other].iter().any(|i| arcs.contains(i))
                    && [o.start, o.end]
                        .iter()
                        .any(|q| (q[0] - end[0]).hypot(q[1] - end[1]) < tol)
            });
            let hit = walls.iter().enumerate().find_map(|(j, (_, o))| {
                let base = Line::through(o.start, o.end).filter(|_| j != k)?;
                let rel = sub(*end, o.start);
                let (t, d) = (dot(rel, base.dir), cross(base.dir, rel));
                let reach = if corner { 0.5 } else { 1.0 } * o.thickness + tol;
                (t > tol && t < o.length() - tol && d.abs() > tol && d.abs() <= reach)
                    .then(|| [o.start[0] + base.dir[0] * t, o.start[1] + base.dir[1] * t])
            });
            if let Some(q) = hit {
                *end = q;
            }
        }
    }
    out
}

/// `cycle` (indices of `pieces`, a closed walk) without its dead-end spurs, which walk out and
/// back: each piece followed by its reverse is dropped. The walk is closed, so a spur that
/// straddles its start (the walk began on the spur) leaves its out piece first and its back piece
/// last: those go too.
fn without_spurs(cycle: &[usize], pieces: &[Piece]) -> Vec<usize> {
    let back = |a: usize, b: usize| {
        pieces[a].from == pieces[b].to
            && pieces[a].to == pieces[b].from
            && pieces[a].wall == pieces[b].wall
    };
    let mut stack: Vec<usize> = Vec::new();
    for &k in cycle {
        match stack.last() {
            Some(&top) if back(top, k) => {
                stack.pop();
            }
            _ => stack.push(k),
        }
    }
    let (mut lo, mut hi) = (0, stack.len());
    while hi - lo >= 2 && back(stack[lo], stack[hi - 1]) {
        lo += 1;
        hi -= 1;
    }
    stack[lo..hi].to_vec()
}

/// Gives each region the regions directly inside it as holes; regions that share a side, such as
/// the rooms of a core in an open floor, make one hole together. A region is inside another when
/// all its corners are inside the other's center-line loop; faces of one plan never overlap, so
/// only a loop that touches no wall of the other can be inside it. A region with a hole whose
/// walls do make no chain (fewer than three walls) loses its own chain, so no room or floor is made
/// of it.
fn nest(
    found: &mut [WallRegion],
    sides: &[Vec<usize>],
    pieces: &[Piece],
    walls: &[(ObjectId, Wall)],
) {
    let mut inner: Vec<Vec<usize>> = vec![Vec::new(); found.len()];
    for s in 0..found.len() {
        let parent = (0..found.len())
            .filter(|&r| {
                r != s
                    && found[s].area < found[r].area
                    && found[s]
                        .polygon
                        .iter()
                        .all(|q| inside(&found[r].polygon, *q))
            })
            .min_by(|&a, &b| found[a].area.total_cmp(&found[b].area));
        if let Some(r) = parent {
            inner[r].push(s);
        }
    }
    for (r, inner) in inner.into_iter().enumerate() {
        for &s in &inner {
            found[r].center_area -= found[s].area;
        }
        for hole in outlines_of(&inner, sides, pieces) {
            match chain_of(&hole, pieces, walls) {
                Some(chain) => found[r].holes.push(chain),
                None => found[r].walls = None,
            }
        }
    }
}

/// The outlines of the regions `inner` as closed walks: the sides that no two of them share, in
/// the order of the regions.
fn outlines_of(inner: &[usize], sides: &[Vec<usize>], pieces: &[Piece]) -> Vec<Vec<usize>> {
    let all: Vec<usize> = inner.iter().flat_map(|&s| sides[s].clone()).collect();
    let used: std::collections::BTreeSet<(usize, usize)> = all
        .iter()
        .map(|&k| (pieces[k].from, pieces[k].to))
        .collect();
    let mut open: Vec<usize> = all
        .into_iter()
        .filter(|&k| !used.contains(&(pieces[k].to, pieces[k].from)))
        .collect();
    let mut out = Vec::new();
    while !open.is_empty() {
        let mut walk = vec![open.remove(0)];
        while let Some(at) = walk
            .last()
            .and_then(|&k| open.iter().position(|&n| pieces[n].from == pieces[k].to))
            .filter(|_| pieces[walk[walk.len() - 1]].to != pieces[walk[0]].from)
        {
            walk.push(open.remove(at));
        }
        out.push(walk);
    }
    out
}

/// The slope arrow of the floor values `values` under `xf`.
pub fn moved_slope(values: &mut [Option<Value>], xf: &crate::transform::Xform) {
    use types::floor as f;
    let m = |values: &[Option<Value>], at| types::meters(values, at);
    if let (Some(x), Some(y)) = (m(values, f::SLOPE_X), m(values, f::SLOPE_Y)) {
        let theta = match values.get(f::SLOPE_DIRECTION) {
            Some(Some(Value::Quantity(q))) => q.value(),
            _ => 0.0,
        };
        let (a, b) = (
            xf.point([x, y]),
            xf.point([x + theta.cos(), y + theta.sin()]),
        );
        for (slot, value) in [
            (f::SLOPE_X, types::length(a[0])),
            (f::SLOPE_Y, types::length(a[1])),
            (
                f::SLOPE_DIRECTION,
                types::angle((b[1] - a[1]).atan2(b[0] - a[0])),
            ),
        ] {
            if let Some(v) = values.get_mut(slot) {
                *v = Some(value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wall::{JoinStyle, LocationLine};
    use arc_base::id::Identifier as _;

    fn wall(start: [f64; 2], end: [f64; 2]) -> Wall {
        Wall {
            start,
            end,
            thickness: 0.2,
            core: [0.0, 0.0],
            height: 3.0,
            base_offset: 0.0,
            location: LocationLine::Center,
            start_join: JoinStyle::Auto,
            end_join: JoinStyle::Auto,
            bulge: 0.0,
            lean: [0.0; 2],
        }
    }

    fn id(n: u64) -> ObjectId {
        ObjectId::from_u128(u128::from(n))
    }

    /// The area between the drawn walls around a region: what its center line encloses, less
    /// the footprints of `walls` with their joins.
    fn between_drawn(walls: &[(ObjectId, Wall)], center: &[[f64; 2]]) -> Option<f64> {
        let all: Vec<Wall> = walls.iter().flat_map(|(_, w)| w.facets()).collect();
        let mut free = crate::bodies::region(center)?;
        for foot in crate::join::footprints(&all) {
            let body = crate::bodies::region(&foot)?;
            free = arc_geom::boolean(
                &free,
                &body,
                arc_geom::BooleanOp::Difference,
                &Tolerance::DEFAULT,
                &Limits::DEFAULT,
            )
            .ok()??;
        }
        free.measure(&Tolerance::DEFAULT).ok().map(|m| m.area)
    }

    /// A row of numbers between 0 and 1 that is the same in every run.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            #[allow(clippy::cast_precision_loss, reason = "31 bits fit")]
            let x = (self.0 >> 33) as f64;
            x / 2_147_483_648.0
        }

        fn thickness(&mut self) -> f64 {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "0 to 3"
            )]
            let k = (self.roll() * 4.0) as usize;
            [0.1, 0.2, 0.3, 0.4][k.min(3)]
        }
    }

    /// What a plan of straight walls gives, by the rule that a boundary which closes with every
    /// face run to the next is that boundary: `(rooms, closed, kept, widest gap to the drawn
    /// walls)`.
    fn judged(walls: &[(ObjectId, Wall)]) -> (usize, usize, usize, f64) {
        let facets: Vec<(ObjectId, Wall)> = walls
            .iter()
            .flat_map(|(id, w)| w.facets().into_iter().map(move |f| (*id, f)))
            .collect();
        let area_of =
            |v: &[Vertex]| signed_area(&v.iter().map(|v| v.point).collect::<Vec<_>>()).abs();
        let (mut rooms, mut closed, mut kept, mut gap) = (0, 0, 0, 0.0_f64);
        for region in regions(&facets).unwrap_or_default() {
            let Some(chain) = &region.walls else { continue };
            let asked = vec![Face::Interior; chain.len()];
            let Ok(plain) = read(chain, 0.0, &asked, Steps::None, &[]) else {
                continue;
            };
            let got =
                vertices_with(chain, 0.0, &|_, _| Face::Interior, &region.arcs).unwrap_or_default();
            rooms += 1;
            if sound(&plain.vertices) && got == plain.vertices {
                kept += 1;
            }
            if sound(&got) {
                closed += 1;
                let drawn = between_drawn(walls, &region.polygon).unwrap();
                gap = gap.max((area_of(&got) - drawn).abs());
            } else {
                // Only a chain with a piece of an arc may be refused though its faces close.
                assert!(
                    !sound(&plain.vertices) || chain.iter().any(|(id, _)| region.arcs.contains(id)),
                    "a plan that closed is open"
                );
            }
        }
        (rooms, closed, kept, gap)
    }

    #[test]
    fn random_plans_keep_their_boundaries_and_lie_between_the_drawn_walls() {
        let mut dice = Dice(20_260_101);
        // Houses of four walls with a partition from one long side to the other, and with one
        // that leaves a side at 3 to 15 degrees and ends on the next: every room closes with
        // every face run to the next and is read that way; with the partition from side to
        // side it is the area between the drawn walls.
        for trial in 0..400 {
            let (w, h) = (6.0 + 12.0 * dice.roll(), 4.0 + 6.0 * dice.roll());
            let from = w * (0.2 + 0.6 * dice.roll());
            let to = if trial % 2 == 0 {
                [w * (0.05 + 0.9 * dice.roll()), h]
            } else {
                let slope = (3.0 + 12.0 * dice.roll()).to_radians().tan();
                [w, (w - from) * slope]
            };
            // A partition that ends within the thickness of the side it left bounds nothing.
            if to[1] < 1.0 || to[1] > h - 0.5 {
                continue;
            }
            let c = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
            let mut walls: Vec<(ObjectId, Wall)> = (0..4)
                .map(|k| {
                    let own = Wall {
                        thickness: dice.thickness(),
                        ..wall(c[k], c[(k + 1) % 4])
                    };
                    (id(k as u64 + 1), own)
                })
                .collect();
            let partition = Wall {
                thickness: dice.thickness(),
                ..wall([from, 0.0], to)
            };
            walls.push((id(9), partition));
            let (rooms, closed, kept, gap) = judged(&walls);
            assert_eq!((rooms, closed, kept), (2, 2, 2), "house {trial}");
            // A partition thicker than the side it leaves at a slight angle has its face
            // run on past its end, as before; the drawn walls stop it there.
            let most = if trial % 2 == 0 { 1.0e-6 } else { 0.1 };
            assert!(gap < most, "house {trial}: {gap}");
        }
        // Rooms of four walls with one corner rounded, every wall and the arc of a thickness
        // of its own: all close, within what the facets of the arc leave of the drawn walls.
        for trial in 0..300 {
            let (w, h) = (4.0 + 8.0 * dice.roll(), 4.0 + 6.0 * dice.roll());
            let r = 0.3 + 1.7 * dice.roll();
            let quarter = std::f64::consts::FRAC_PI_8.tan();
            let lines = [
                ([0.0, 0.0], [w - r, 0.0], 0.0),
                ([w - r, 0.0], [w, r], quarter),
                ([w, r], [w, h], 0.0),
                ([w, h], [0.0, h], 0.0),
                ([0.0, h], [0.0, 0.0], 0.0),
            ];
            let walls: Vec<(ObjectId, Wall)> = lines
                .iter()
                .zip(1_u64..)
                .map(|((a, b, bulge), k)| {
                    let own = Wall {
                        thickness: dice.thickness(),
                        bulge: *bulge,
                        ..wall(*a, *b)
                    };
                    (id(k), own)
                })
                .collect();
            let (rooms, closed, _, gap) = judged(&walls);
            assert_eq!((rooms, closed), (1, 1), "rounded {trial}");
            assert!(gap < 2.0e-3, "rounded {trial}: {gap}");
        }
    }

    #[test]
    fn random_plans_with_sharp_corners_and_slight_bends_keep_their_boundaries() {
        let mut dice = Dice(20_260_102);
        // Plans of three to seven walls around a point, with corners as sharp and bends as
        // slight as they fall: what closes with every face run to the next is read that way.
        let (mut all, mut same) = (0, 0);
        for _ in 0..300 {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "3 to 7"
            )]
            let n = 3 + (dice.roll() * 5.0) as usize;
            let mut angles: Vec<f64> = (0..n)
                .map(|_| dice.roll() * std::f64::consts::TAU)
                .collect();
            angles.sort_by(f64::total_cmp);
            let walls: Vec<(ObjectId, Wall)> = (0..n)
                .zip(1_u64..)
                .map(|(k, name)| {
                    let at = |k: usize| {
                        let r = 2.0 + 7.0 * (0.5 + 0.5 * (angles[k] * 7.0).sin());
                        [r * angles[k].cos(), r * angles[k].sin()]
                    };
                    let own = Wall {
                        thickness: dice.thickness(),
                        ..wall(at(k), at((k + 1) % n))
                    };
                    (id(name), own)
                })
                .collect();
            if walls.iter().any(|(_, w)| w.length() < 0.5) {
                continue;
            }
            let asked = vec![Face::Interior; n];
            let Ok(plain) = read(&walls, 0.0, &asked, Steps::None, &[]) else {
                continue;
            };
            if sound(&plain.vertices) {
                all += 1;
                if vertices_of_walls(&walls, Face::Interior, 0.0).unwrap() == plain.vertices {
                    same += 1;
                }
            }
        }
        assert!(all > 150, "{all}");
        assert_eq!(same, all);
    }

    /// Walls as `(start, end, thickness, bulge)`.
    fn plan(lines: &[([f64; 2], [f64; 2], f64, f64)]) -> Vec<(ObjectId, Wall)> {
        lines
            .iter()
            .zip(1_u64..)
            .map(|((a, b, thickness, bulge), k)| {
                let own = Wall {
                    thickness: *thickness,
                    bulge: *bulge,
                    ..wall(*a, *b)
                };
                (id(k), own)
            })
            .collect()
    }

    #[test]
    fn a_room_with_arcs_is_never_a_loop_that_leaves_its_walls() {
        // Two arcs that cross just before their common end, where a thin wall ends too: the
        // room to the right had a spike 2.6 m out of the building, and the sliver between the
        // arcs was a room turned inside out. Neither is a room now; the room to the left is the
        // area between its drawn walls.
        let crossing = plan(&[
            ([0.0, 5.0], [6.0, 5.0], 0.3, 0.2),
            ([6.0, 5.0], [6.0, 0.0], 0.3, 0.2),
            ([9.5, 5.0], [6.0, 5.0], 0.1, 0.0),
            ([6.0, 0.0], [9.5, 0.0], 0.2, 0.0),
            ([9.5, 0.0], [9.5, 5.0], 0.2, 0.0),
            ([0.0, 0.0], [6.0, 0.0], 0.2, 0.0),
            ([0.0, 0.0], [0.0, 5.0], 0.2, 0.0),
        ]);
        assert_eq!(judged(&crossing).1, 1);
        assert!(judged(&crossing).3 < 1.0e-3);
        // A curved partition under a top wall that is an arc of another thickness on one side
        // and straight on the other: one piece of the arc lies in the room to the right, nearly
        // in line with the straight wall, and its face ran 7.5 m past the corner.
        let partition = plan(&[
            ([3.0, 0.0], [3.0, 3.4], 0.15, -0.1),
            ([3.0, 3.4], [0.0, 3.4], 0.4, 0.01),
            ([3.0, 3.4], [8.0, 3.4], 0.2, 0.0),
            ([0.0, 0.0], [0.0, 3.4], 0.25, 0.0),
            ([3.0, 0.0], [0.0, 0.0], 0.1, 0.0),
            ([3.0, 0.0], [8.0, 0.0], 0.1, 0.0),
            ([8.0, 0.0], [8.0, 3.4], 0.12, 0.0),
        ]);
        let (rooms, closed, _, gap) = judged(&partition);
        assert_eq!((rooms, closed), (2, 2));
        assert!(gap < 0.01, "{gap}");
    }

    #[test]
    fn random_plans_where_two_arcs_and_a_wall_meet_lie_between_the_drawn_walls() {
        // Two rooms under a top wall that is an arc on one side and straight on the other,
        // with an arc between them, every wall of a thickness of its own and the arcs bulging
        // either way: the arcs may cross before their common end. A room that closes lies
        // between its drawn walls; one that would not is no room.
        let mut dice = Dice(20_260_103);
        let (mut rooms, mut closed, mut worst) = (0, 0, 0.0_f64);
        for _ in 0..200 {
            let (w, h) = (6.0 + 8.0 * dice.roll(), 3.0 + 5.0 * dice.roll());
            let x = w * (0.3 + 0.4 * dice.roll());
            let bulge = |dice: &mut Dice| (dice.roll() - 0.5) * 0.5;
            let lines = [
                ([0.0, h], [x, h], dice.thickness(), bulge(&mut dice)),
                ([x, h], [x, 0.0], dice.thickness(), bulge(&mut dice)),
                ([w, h], [x, h], dice.thickness(), 0.0),
                ([x, 0.0], [w, 0.0], dice.thickness(), 0.0),
                ([w, 0.0], [w, h], dice.thickness(), 0.0),
                ([0.0, 0.0], [x, 0.0], dice.thickness(), 0.0),
                ([0.0, 0.0], [0.0, h], dice.thickness(), 0.0),
            ];
            let (found, sound, _, gap) = judged(&plan(&lines));
            rooms += found;
            closed += sound;
            worst = worst.max(gap);
        }
        assert!(closed * 20 > rooms * 19, "{closed} of {rooms}");
        assert!(worst < 0.1, "{worst}");
    }

    /// The 10 x 6 house, drawn clockwise: bottom-left, top-left, top-right, bottom-right.
    fn house(clockwise: bool) -> Vec<(ObjectId, Wall)> {
        let mut corners = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
        if !clockwise {
            corners.reverse();
        }
        (0..4)
            .map(|k| (id(k as u64 + 1), wall(corners[k], corners[(k + 1) % 4])))
            .collect()
    }

    #[test]
    fn the_interior_face_loop_of_the_house_has_the_clear_area_either_way_round() {
        for clockwise in [true, false] {
            let walls = house(clockwise);
            let vertices = vertices_of_walls(&walls, Face::Interior, 0.0).unwrap();
            let floor = Floor {
                thickness: 0.2,
                top_offset: 0.0,
                vertices,
            };
            let lookup = |w: ObjectId| walls.iter().find(|(i, _)| *i == w).map(|(_, w)| *w);
            let boundary = floor.boundary(&lookup).unwrap();
            assert!((boundary.area() - 9.8 * 5.8).abs() < 1e-9, "{clockwise}");
            boundary.check().unwrap();
            let exterior = vertices_of_walls(&walls, Face::Exterior, 0.0).unwrap();
            let f = Floor {
                vertices: exterior,
                ..floor
            };
            assert!((f.boundary(&lookup).unwrap().area() - 10.2 * 6.2).abs() < 1e-9);
        }
    }

    #[test]
    fn a_click_inside_picks_the_loop_and_a_click_on_a_wall_picks_the_wall() {
        let mut walls = house(true);
        // A stub wall inside the room that touches one wall only does not break the loop.
        walls.push((id(9), wall([5.0, 0.0], [5.0, 2.0])));
        let picked = loop_around(&walls, [5.0, 3.0]).unwrap();
        assert_eq!(picked.len(), 4);
        assert!(loop_around(&walls, [20.0, 3.0]).is_none());
        assert_eq!(wall_at(&walls, [5.0, 1.0]), Some(id(9)));
        assert_eq!(wall_at(&walls, [0.0, 3.0]), Some(id(1)));
        assert_eq!(wall_at(&walls, [3.0, 3.0]), None);
    }

    #[test]
    fn rooms_side_by_side_in_a_larger_room_are_one_hole_of_it() {
        let mut walls = house(true);
        // Two rooms of 2 x 2 m in the middle, and a third one that stands alone.
        let rooms = [
            ([3.0, 2.0], [7.0, 2.0]),
            ([7.0, 2.0], [7.0, 4.0]),
            ([7.0, 4.0], [3.0, 4.0]),
            ([3.0, 4.0], [3.0, 2.0]),
            ([5.0, 2.0], [5.0, 4.0]),
            ([1.0, 1.0], [2.0, 1.0]),
            ([2.0, 1.0], [2.0, 5.0]),
            ([2.0, 5.0], [1.0, 5.0]),
            ([1.0, 5.0], [1.0, 1.0]),
        ];
        walls.extend((10..).zip(rooms).map(|(n, (a, b))| (id(n), wall(a, b))));
        let print = &crate::room::footprints(&walls, &[[8.5, 3.0]])[0];
        assert_eq!(print.holes.len(), 2);
        let net = 9.8 * 5.8 - 4.2 * 2.2 - 1.2 * 4.2;
        assert!((print.area().unwrap() - net).abs() < 1e-9);
        assert!((print.gross_area().unwrap() - (60.0 - 8.0 - 4.0)).abs() < 1e-9);
    }

    #[test]
    fn a_partition_that_ends_at_the_face_of_a_wall_still_divides_the_house() {
        // The pointer snaps to the face of a wall (0.1 m from its baseline), not to the baseline.
        for end in [[5.0, 0.1], [5.0, 0.05], [5.0, -0.1]] {
            let mut walls = house(true);
            walls.push((id(9), wall([5.0, 6.0], end)));
            let found = regions(&walls).unwrap();
            assert_eq!(found.len(), 2, "{end:?}");
            assert!(
                (found[0].area + found[1].area - 60.0).abs() < 1e-6,
                "{end:?}"
            );
        }
        // A wall that stops short of the other wall's body stays a stub.
        let mut walls = house(true);
        walls.push((id(9), wall([5.0, 6.0], [5.0, 0.5])));
        assert_eq!(regions(&walls).unwrap().len(), 1);
    }

    #[test]
    fn walls_on_top_of_each_other_count_as_one_and_are_reported() {
        let mut walls = house(true);
        walls.push((id(8), wall([6.0, 6.0], [6.0, 2.0])));
        walls.push((id(9), wall([6.0, 2.0], [6.0, 6.0])));
        let found = regions(&walls).unwrap();
        assert_eq!(found.len(), 1);
        assert!((found[0].area - 60.0).abs() < 1e-9);
        assert_eq!(overlapping_walls(&walls), vec![(id(8), id(9))]);
        // An outer wall drawn twice still closes the house.
        let mut walls = house(true);
        walls.push((id(9), wall([0.0, 6.0], [0.0, 0.0])));
        let found = regions(&walls).unwrap();
        assert_eq!(found.len(), 1);
        assert!((found[0].area - 60.0).abs() < 1e-9);
        assert_eq!(overlapping_walls(&walls), vec![(id(1), id(9))]);
        // A partial overlap is reported; walls that only meet end to end are not.
        let mut walls = house(true);
        walls.push((id(8), wall([5.0, 0.0], [5.0, 4.0])));
        walls.push((id(9), wall([5.0, 3.0], [5.0, 6.0])));
        assert_eq!(overlapping_walls(&walls), vec![(id(8), id(9))]);
        walls[5].1 = wall([5.0, 4.0], [5.0, 6.0]);
        assert!(overlapping_walls(&walls).is_empty());
    }

    #[test]
    fn a_wall_that_divides_the_house_gives_the_smaller_room() {
        let mut walls = house(true);
        walls.push((id(9), wall([4.0, 0.0], [4.0, 6.0])));
        let picked = loop_around(&walls, [2.0, 3.0]).unwrap();
        assert!(picked.contains(&id(9)) && picked.contains(&id(1)));
        assert_eq!(picked.len(), 4);
    }

    #[test]
    fn overlapping_openings_are_cut_as_one_hole() {
        let rect =
            |x0: f64, y0: f64, x1: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let slab = Boundary {
            loops: vec![rect(0.0, 0.0, 10.0, 6.0)],
            ..Boundary::default()
        };
        let (cut, uncut) =
            slab.with_openings(&[rect(1.0, 1.0, 3.0, 3.0), rect(2.0, 2.0, 4.0, 4.0)]);
        assert_eq!(uncut, 0);
        assert_eq!(cut.loops.len(), 2);
        assert!((cut.area() - (60.0 - 7.0)).abs() < 1e-9, "{}", cut.area());
    }

    #[test]
    fn refusals_name_what_is_wrong() {
        let square = |s: f64, at: [f64; 2]| -> Vec<[f64; 2]> {
            vec![
                at,
                [at[0] + s, at[1]],
                [at[0] + s, at[1] + s],
                [at[0], at[1] + s],
            ]
        };
        let b = |loops: Vec<Vec<[f64; 2]>>| Boundary::polygons(loops);
        assert_eq!(b(vec![square(4.0, [0.0, 0.0])]).check(), Ok(()));
        // A bow tie.
        let bow = vec![[0.0, 0.0], [4.0, 4.0], [4.0, 0.0], [0.0, 4.0]];
        assert_eq!(b(vec![bow]).check(), Err(Refusal::SelfIntersecting));
        assert!(
            b(vec![vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]])
                .check()
                .is_err()
        );
        assert_eq!(
            b(vec![vec![[0.0, 0.0], [1.0, 0.0]]]).check(),
            Err(Refusal::Malformed)
        );
        assert_eq!(
            b(vec![vec![
                [0.0, 0.0],
                [0.0005, 0.0],
                [0.0005, 4.0],
                [0.0, 4.0]
            ]])
            .check(),
            Err(Refusal::EdgeTooShort)
        );
        let outer = square(10.0, [0.0, 0.0]);
        assert_eq!(
            b(vec![outer.clone(), square(2.0, [3.0, 3.0])]).check(),
            Ok(())
        );
        assert_eq!(
            b(vec![outer.clone(), square(2.0, [9.0, 3.0])]).check(),
            Err(Refusal::HoleOutside)
        );
        assert_eq!(
            b(vec![outer.clone(), square(2.0, [20.0, 3.0])]).check(),
            Err(Refusal::HoleOutside)
        );
        assert_eq!(
            b(vec![
                outer.clone(),
                square(3.0, [2.0, 2.0]),
                square(3.0, [4.0, 3.0])
            ])
            .check(),
            Err(Refusal::HolesOverlap)
        );
        assert_eq!(
            b(vec![
                outer.clone(),
                square(6.0, [2.0, 2.0]),
                square(2.0, [4.0, 4.0])
            ])
            .check(),
            Err(Refusal::HolesOverlap)
        );
        let holed = b(vec![outer, square(2.0, [3.0, 3.0])]);
        assert!((holed.area() - 96.0).abs() < 1e-12);
    }

    #[test]
    fn the_solid_is_the_area_times_the_thickness() {
        let b = Boundary::polygons(vec![
            vec![[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]],
            vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0]],
        ]);
        let solid = b.solid(3.0, 0.2).unwrap();
        assert!((solid.volume() - 59.0 * 0.2).abs() < 1e-9);
        let bounds = solid.bounding_box();
        assert!((bounds.min().z - 2.8).abs() < 1e-9 && (bounds.max().z - 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_vertex_between_a_wall_edge_and_an_angled_free_edge_is_where_their_lines_cross() {
        use arc_base::id::Identifier;
        let id = ObjectId::from_u128(5);
        let wall = Wall {
            start: [0.0, 0.0],
            end: [10.0, 0.0],
            thickness: 0.2,
            core: [0.0, 0.0],
            height: 3.0,
            base_offset: 0.0,
            location: crate::wall::LocationLine::Center,
            start_join: crate::wall::JoinStyle::Auto,
            end_join: crate::wall::JoinStyle::Auto,
            bulge: 0.0,
            lean: [0.0; 2],
        };
        let v = |x: f64, y: f64, edge: Option<Association>| Vertex {
            loop_index: 0,
            point: [x, y],
            edge,
            bulge: 0.0,
        };
        let follows = Some(Association {
            wall: id,
            face: Face::Center,
            offset: 0.0,
        });
        // The edge from the first vertex follows the wall; the edge from (10, 1) to (9, 5) is free
        // and slanted: the vertex at (10, 1) moves to where that line meets the wall's.
        let floor = Floor {
            thickness: 0.2,
            top_offset: 0.0,
            vertices: vec![
                v(0.0, 0.0, follows),
                v(10.0, 1.0, None),
                v(9.0, 5.0, None),
                v(1.0, 5.0, None),
            ],
        };
        let b = floor.boundary(&|w| (w == id).then_some(wall)).unwrap();
        assert!(
            (b.loops[0][1][0] - 10.25).abs() < 1e-9 && b.loops[0][1][1].abs() < 1e-9,
            "{:?}",
            b.loops[0][1]
        );
        // An arc beside the wall's edge cannot meet it: the vertex stays on the wall's line.
        let mut arc = floor.clone();
        arc.vertices[1].bulge = 0.5;
        let b = arc.boundary(&|w| (w == id).then_some(wall)).unwrap();
        assert!((b.loops[0][1][0] - 10.0).abs() < 1e-9 && b.loops[0][1][1].abs() < 1e-9);
    }
}
