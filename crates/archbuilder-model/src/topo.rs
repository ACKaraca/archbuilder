//! The site: terrain (`archbuilder.terrain`), building pads (`archbuilder.pad`) and property
//! lines (`archbuilder.property_line`), all owned by the site.
//!
//! A terrain is a set of surveyed points; its surface is their constrained Delaunay
//! triangulation inside their convex hull, and its solid reaches a base below the lowest point.
//! A pad flattens the terrain inside its boundary to its elevation; the cut and fill volumes are
//! exact integrals of the difference. Surfaces, contours and volumes are derived, never stored.
//!
//! shortcut: the outline of a terrain is the convex hull of its points; add a boundary loop when
//! a site with a concave edge needs one.

use arc_base::math::{Point2, Point3};
use arc_base::{Error, ObjectId, Result};
use arc_doc::{Object, Snapshot, Value};
use arc_geom::{FaceTag, Polyhedron, triangulate_graph};

use crate::error::codes;
use crate::grading::Shape;
use crate::site_region::Region;
use crate::terrain::{self, Bottom, Piece, Plane};
use crate::transform::Xform;
use crate::types::{self, PAD, PROPERTY_LINE, TERRAIN, pad, property_line, terrain as field};
use crate::{floor, spatial};

/// The most points of one terrain.
pub const MAX_POINTS: usize = 5000;
/// The most corners of a pad or property line.
pub const MAX_CORNERS: usize = 500;
/// The most contour lines of one terrain.
pub const MAX_LEVELS: usize = 2000;
/// The range of the depth of a terrain below its lowest point, in meters.
pub const DEPTH_RANGE: (f64, f64) = (0.1, 1000.0);
/// The range of the contour interval, in meters.
pub const INTERVAL_RANGE: (f64, f64) = (0.05, 100.0);
/// The depth of a new terrain.
pub const DEFAULT_DEPTH: f64 = 3.0;
/// The contour interval of a new terrain.
pub const DEFAULT_INTERVAL: f64 = 1.0;
/// The most pieces a graded surface is split into.
pub(crate) const MAX_PIECES: usize = 40_000;
/// Areas below this, in square meters, are slivers of clipping.
pub(crate) const SLIVER: f64 = 1e-8;
/// The closure error within which a property line bounds an area, in meters.
pub const CLOSED: f64 = 0.01;

/// The authored data of a terrain.
#[derive(Debug, Clone, PartialEq)]
pub struct Terrain {
    /// The surveyed points `[x, y, z]`.
    pub points: Vec<[f64; 3]>,
    /// How far the solid reaches below the lowest point.
    pub depth: f64,
    /// The contour interval.
    pub interval: f64,
    /// The material's name; may be empty.
    pub material: String,
}

/// The authored data of a pad.
#[derive(Debug, Clone, PartialEq)]
pub struct Pad {
    /// The boundary, without a repeated end.
    pub boundary: Vec<[f64; 2]>,
    /// The elevation of its level surface.
    pub elevation: f64,
    /// The working space around the boundary at the level of the surface.
    pub space: f64,
    /// The run of the banks around it per meter of height; 0 is upright.
    pub batter: f64,
    /// Whether the ground outside the boundary is filled up again: the working space and the
    /// banks then count in the earthwork and do not show.
    pub filled: bool,
}

/// A list of records of lengths as rows of numbers.
pub(crate) fn rows<const N: usize>(
    values: &[Option<Value>],
    at: usize,
    max: usize,
) -> Option<Vec<[f64; N]>> {
    let Some(Some(Value::List(items))) = values.get(at) else {
        return None;
    };
    items
        .iter()
        .take(max)
        .map(|item| {
            let Value::Record(fields) = item else {
                return None;
            };
            let mut row = [0.0; N];
            for (i, slot) in row.iter_mut().enumerate() {
                *slot = types::meters(fields, i)?;
            }
            Some(row)
        })
        .collect()
}

/// The stored list of `rows`.
#[must_use]
pub fn list<const N: usize>(rows: &[[f64; N]]) -> Value {
    Value::List(
        rows.iter()
            .map(|r| Value::Record(r.iter().map(|v| Some(types::length(*v))).collect()))
            .collect(),
    )
}

impl Terrain {
    /// The terrain of a record's values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        Some(Self {
            points: rows::<3>(values, field::POINTS, MAX_POINTS)?,
            depth: types::meters(values, field::DEPTH)?,
            interval: types::meters(values, field::INTERVAL)?,
            material: types::text(values, field::MATERIAL)
                .unwrap_or_default()
                .to_owned(),
        })
    }

    /// The values of the record named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let mut out = vec![None; field::PINNED + 1];
        out[field::NAME] = Some(Value::String(name.to_owned()));
        out[field::POINTS] = Some(list(&self.points));
        out[field::DEPTH] = Some(types::length(self.depth));
        out[field::INTERVAL] = Some(types::length(self.interval));
        out[field::MATERIAL] =
            (!self.material.is_empty()).then(|| Value::String(self.material.clone()));
        out
    }

    /// The terrain moved in plan by `xf`.
    #[must_use]
    pub fn moved(&self, xf: &Xform) -> Self {
        let mut out = self.clone();
        for p in &mut out.points {
            let q = xf.point([p[0], p[1]]);
            (p[0], p[1]) = (q[0], q[1]);
        }
        out
    }

    /// The lowest and highest elevation.
    #[must_use]
    pub fn heights(&self) -> (f64, f64) {
        self.points
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p[2]), hi.max(p[2]))
            })
    }

    /// The triangles of the surface.
    ///
    /// # Errors
    /// `ab.model.terrain_invalid` when fewer than three points have distinct places or all lie
    /// on one line.
    pub fn surface(&self) -> Result<Vec<Piece>> {
        let invalid = || Error::new(codes::TERRAIN_INVALID);
        // The first of two points at one place counts.
        let mut kept: Vec<[f64; 3]> = Vec::with_capacity(self.points.len());
        let mut sorted: Vec<&[f64; 3]> = self.points.iter().collect();
        sorted.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        for p in sorted {
            let same = |q: &[f64; 3]| (q[0] - p[0]).abs() < 1e-4 && (q[1] - p[1]).abs() < 1e-4;
            if !kept.iter().rev().take(16).any(same) {
                kept.push(*p);
            }
        }
        let plan: Vec<[f64; 2]> = kept.iter().map(|p| [p[0], p[1]]).collect();
        let hull = hull(&plan);
        if hull.len() < 3 {
            return Err(invalid());
        }
        let triangles = triangulate(&plan, hull)?;
        let pieces: Vec<Piece> = triangles
            .iter()
            .filter_map(|t| {
                let corner = |k: usize| kept.get(t[k]).copied();
                let (a, b, c) = (corner(0)?, corner(1)?, corner(2)?);
                let points = vec![[a[0], a[1]], [b[0], b[1]], [c[0], c[1]]];
                (area(&points) > SLIVER).then(|| Piece {
                    points,
                    plane: through(a, b, c),
                    upper: None,
                })
            })
            .collect();
        if pieces.is_empty() {
            return Err(invalid());
        }
        Ok(pieces)
    }
}

impl Pad {
    /// A level surface with an upright edge.
    #[must_use]
    pub const fn flat(boundary: Vec<[f64; 2]>, elevation: f64) -> Self {
        Self {
            boundary,
            elevation,
            space: 0.0,
            batter: 0.0,
            filled: false,
        }
    }

    /// The pad of a record's values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        Some(Self {
            boundary: rows::<2>(values, pad::BOUNDARY, MAX_CORNERS)?,
            elevation: types::meters(values, pad::ELEVATION)?,
            space: types::meters(values, pad::SPACE).unwrap_or(0.0),
            batter: match values.get(pad::BATTER) {
                Some(Some(Value::F64(v))) => *v,
                _ => 0.0,
            },
            filled: matches!(values.get(pad::FILLED), Some(Some(Value::Bool(true)))),
        })
    }

    /// The values of the record named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let mut out = vec![None; pad::PINNED + 1];
        out[pad::NAME] = Some(Value::String(name.to_owned()));
        out[pad::BOUNDARY] = Some(list(&self.boundary));
        out[pad::ELEVATION] = Some(types::length(self.elevation));
        if self.space > 0.0 || self.batter > 0.0 || self.filled {
            out.resize(pad::FILLED + 1, None);
            out[pad::SPACE] = Some(types::length(self.space));
            out[pad::BATTER] = Some(Value::F64(self.batter));
            out[pad::FILLED] = Some(Value::Bool(self.filled));
        }
        out
    }

    /// The pad moved in plan by `xf`.
    #[must_use]
    pub fn moved(&self, xf: &Xform) -> Self {
        Self {
            boundary: self.boundary.iter().map(|p| xf.point(*p)).collect(),
            ..self.clone()
        }
    }

    /// What the pad lays into the ground: `whole` with its working space and banks.
    fn shape(&self, whole: bool) -> Result<Shape> {
        let level = Plane::level(self.elevation);
        let mut ring: Vec<[f64; 3]> = self
            .boundary
            .iter()
            .map(|p| [p[0], p[1], self.elevation])
            .collect();
        if area(&self.boundary) < 0.0 {
            ring.reverse();
        }
        Ok(Shape {
            ring,
            faces: self.triangles()?.into_iter().map(|t| (t, level)).collect(),
            space: if whole { self.space } else { 0.0 },
            batter: if whole { self.batter } else { 0.0 },
        })
    }

    /// The boundary as convex pieces (triangles).
    ///
    /// # Errors
    /// `ab.model.boundary_invalid` when the boundary crosses itself or encloses nothing.
    pub fn triangles(&self) -> Result<Vec<Vec<[f64; 2]>>> {
        let invalid = || Error::new(codes::BOUNDARY_INVALID);
        if self.boundary.len() < 3 || area(&self.boundary).abs() <= SLIVER {
            return Err(invalid());
        }
        let loop_of: Vec<usize> = if area(&self.boundary) > 0.0 {
            (0..self.boundary.len()).collect()
        } else {
            (0..self.boundary.len()).rev().collect()
        };
        let triangles = triangulate(&self.boundary, loop_of).map_err(|_| invalid())?;
        Ok(triangles
            .iter()
            .filter_map(|t| {
                t.iter()
                    .map(|&k| self.boundary.get(k).copied())
                    .collect::<Option<Vec<_>>>()
            })
            .collect())
    }
}

/// The points of a property line in the stored values, the end repeated when it closes.
#[must_use]
pub fn line_points(values: &[Option<Value>]) -> Option<Vec<[f64; 2]>> {
    rows::<2>(values, property_line::POINTS, MAX_CORNERS + 1)
}

/// The values of a property line named `name`.
#[must_use]
pub fn line_values(name: &str, points: &[[f64; 2]]) -> Vec<Option<Value>> {
    let mut out = vec![None; property_line::PINNED + 1];
    out[property_line::NAME] = Some(Value::String(name.to_owned()));
    out[property_line::POINTS] = Some(list(points));
    out
}

/// What a property line measures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measure {
    /// The length of all its segments.
    pub length: f64,
    /// The distance from its end back to its start.
    pub closure: f64,
    /// The enclosed area; `None` while it does not close.
    pub area: Option<f64>,
}

/// The length, closure error and area of the line through `points`.
#[must_use]
pub fn measure(points: &[[f64; 2]]) -> Measure {
    let distance = |a: &[f64; 2], b: &[f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    let length = points
        .windows(2)
        .map(|w| distance(&w[0], &w[1]))
        .sum::<f64>();
    let closure = match (points.first(), points.last()) {
        (Some(a), Some(b)) => distance(a, b),
        _ => 0.0,
    };
    let area = (closure <= CLOSED && points.len() > 3).then(|| area(points).abs());
    Measure {
        length,
        closure,
        area,
    }
}

/// The signed area of a polygon, positive counterclockwise.
#[must_use]
pub fn area(points: &[[f64; 2]]) -> f64 {
    terrain::double_area(points) / 2.0
}

fn cross(o: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// The corners of the convex hull, counterclockwise, as indices into `points` (which are sorted
/// by x, then y).
fn hull(points: &[[f64; 2]]) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let turn = |out: &mut Vec<usize>, keep: usize, i: usize| {
        while out.len() >= keep + 2 {
            let n = out.len();
            let (Some(o), Some(a), Some(b)) = (
                out.get(n - 2).and_then(|&k| points.get(k)),
                out.get(n - 1).and_then(|&k| points.get(k)),
                points.get(i),
            ) else {
                break;
            };
            if cross(*o, *a, *b) > 1e-9 {
                break;
            }
            out.pop();
        }
        out.push(i);
    };
    for i in 0..points.len() {
        turn(&mut out, 0, i);
    }
    let lower = out.len().saturating_sub(1);
    for i in (0..points.len().saturating_sub(1)).rev() {
        turn(&mut out, lower, i);
    }
    out.pop();
    out
}

/// The triangles inside the loop `outline` over `points`, counterclockwise.
fn triangulate(points: &[[f64; 2]], outline: Vec<usize>) -> Result<Vec<[usize; 3]>> {
    let wide = |i: usize| u32::try_from(i).map_err(|_| Error::new(codes::TERRAIN_INVALID));
    let outline = outline.into_iter().map(wide).collect::<Result<Vec<_>>>()?;
    let places: Vec<Point2> = points.iter().map(|p| Point2::new(p[0], p[1])).collect();
    Ok(triangulate_graph(&places, &[outline], &[])?
        .into_iter()
        .filter_map(|t| {
            Some([
                usize::try_from(t[0]).ok()?,
                usize::try_from(t[1]).ok()?,
                usize::try_from(t[2]).ok()?,
            ])
        })
        .collect())
}

/// The plane through three points that are not on one line in plan.
pub(crate) fn through(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> Plane {
    let (u, v) = (
        [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
        [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
    );
    let d = u[0] * v[1] - u[1] * v[0];
    Plane {
        at: [a[0], a[1]],
        z: a[2],
        grad: [
            (u[2] * v[1] - u[1] * v[2]) / d,
            (u[0] * v[2] - u[2] * v[0]) / d,
        ],
    }
}

/// The part of the convex polygon `points` where `side` is not negative; `side` is affine.
pub(crate) fn clip(points: &[[f64; 2]], side: impl Fn([f64; 2]) -> f64) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(points.len() + 1);
    for (k, &a) in points.iter().enumerate() {
        let Some(&b) = points.get((k + 1) % points.len()) else {
            continue;
        };
        let (u, v) = (side(a), side(b));
        if u >= 0.0 {
            out.push(a);
        }
        if (u > 0.0 && v < 0.0) || (u < 0.0 && v > 0.0) {
            let t = u / (u - v);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-7);
    if out.len() > 1
        && let (Some(a), Some(b)) = (out.first(), out.last())
        && (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-7
    {
        out.pop();
    }
    if out.len() < 3 || area(&out) <= SLIVER {
        out.clear();
    }
    out
}

/// The parts of the convex counterclockwise polygon `subject` outside and inside the convex
/// counterclockwise polygon `cutter`.
pub(crate) fn split(
    subject: &[[f64; 2]],
    cutter: &[[f64; 2]],
) -> (Vec<Vec<[f64; 2]>>, Vec<[f64; 2]>) {
    let mut rest = subject.to_vec();
    let mut outside = Vec::new();
    for (k, &a) in cutter.iter().enumerate() {
        let Some(&b) = cutter.get((k + 1) % cutter.len()) else {
            continue;
        };
        let out = clip(&rest, |p| -cross(a, b, p));
        if !out.is_empty() {
            outside.push(out);
        }
        rest = clip(&rest, |p| cross(a, b, p));
        if rest.is_empty() {
            break;
        }
    }
    (outside, rest)
}

/// The earth a pad moves.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Earthwork {
    /// The volume removed, in cubic meters.
    pub cut: f64,
    /// The volume added, in cubic meters.
    pub fill: f64,
    /// The area of the pad over the terrain, in square meters.
    pub area: f64,
    /// The part of the volume removed that is filled in again, in cubic meters.
    pub back: f64,
}

/// The surface of a terrain with the pads laid in, and what each pad moves.
#[derive(Debug, Clone, PartialEq)]
pub struct Graded {
    /// The pieces of the finished surface.
    pub pieces: Vec<Piece>,
    /// Per pad and road, in the order given; where they overlap the earlier one counts.
    pub earthwork: Vec<(ObjectId, Earthwork)>,
}

/// The integral of `max(height, 0)` over the convex polygon; `height` is affine.
pub(crate) fn above(points: &[[f64; 2]], height: impl Fn([f64; 2]) -> f64) -> f64 {
    let part = clip(points, &height);
    // A fan of triangles; the integral of an affine function over a triangle is its area times
    // the value at its middle.
    let Some(&first) = part.first() else {
        return 0.0;
    };
    part.windows(2)
        .skip(1)
        .map(|w| {
            let middle = [
                (first[0] + w[0][0] + w[1][0]) / 3.0,
                (first[1] + w[0][1] + w[1][1]) / 3.0,
            ];
            cross(first, w[0], w[1]) / 2.0 * height(middle)
        })
        .sum()
}

/// Lays `pads`, then `roads` (with their axes) into the surface `pieces`.
///
/// # Errors
/// `ab.model.boundary_invalid` for a pad boundary that crosses itself; `ab.model.terrain_invalid`
/// when the grading splits the surface into too many pieces.
pub fn grade(
    pieces: Vec<Piece>,
    pads: &[(ObjectId, Pad)],
    roads: &[(ObjectId, Region)],
) -> Result<Graded> {
    let mut rest = pieces;
    let mut graded = Vec::new();
    let mut earthwork = Vec::with_capacity(pads.len() + roads.len());
    for (id, pad) in pads {
        // The ground of a pit that is filled up again shows only where the building stands in it.
        let pit = if pad.filled {
            let (mut rest, mut graded) = (rest.clone(), Vec::new());
            Some(pad.shape(true)?.lay(&mut rest, &mut graded)?)
        } else {
            None
        };
        let mut work = pad.shape(pit.is_none())?.lay(&mut rest, &mut graded)?;
        if let Some(pit) = pit {
            work = Earthwork {
                back: (pit.cut - work.cut).max(0.0),
                ..pit
            };
        }
        earthwork.push((*id, work));
    }
    for (id, region) in roads {
        let shape = region
            .road
            .and_then(|r| r.shape(&region.points, &[&rest, &graded]));
        if let Some(shape) = shape {
            earthwork.push((*id, shape.lay(&mut rest, &mut graded)?));
        }
    }
    rest.extend(graded);
    Ok(Graded {
        pieces: rest,
        earthwork,
    })
}

/// The pads of the document with their identifiers.
#[must_use]
pub fn pads(snapshot: &Snapshot) -> Vec<(ObjectId, Pad)> {
    spatial::objects(snapshot, PAD)
        .iter()
        .filter(|o| !crate::phase::is_demolished(snapshot, o.id))
        .filter_map(|o| Pad::from_values(&o.values).map(|p| (o.id, p)))
        .collect()
}

/// The surface of the terrain record `object` with the document's pads and roads.
///
/// # Errors
/// As [`Terrain::surface`] and [`grade`].
pub fn graded(snapshot: &Snapshot, object: &Object) -> Result<Graded> {
    let terrain =
        Terrain::from_values(&object.values).ok_or_else(|| Error::new(codes::TERRAIN_INVALID))?;
    grade(
        terrain.surface()?,
        &pads(snapshot),
        &crate::road::all(snapshot),
    )
}

/// The solid of the terrain record `object`: the graded surface down to the base.
///
/// # Errors
/// As [`graded`], and the errors of the solid.
pub fn solid(snapshot: &Snapshot, object: &Object) -> Result<Polyhedron> {
    let terrain =
        Terrain::from_values(&object.values).ok_or_else(|| Error::new(codes::TERRAIN_INVALID))?;
    let graded = graded(snapshot, object)?;
    let lowest = graded
        .pieces
        .iter()
        .flat_map(|p| p.points.iter().map(|&q| p.plane.z(q)))
        .fold(terrain.heights().0, f64::min);
    terrain::solid(
        &graded.pieces,
        0.0,
        Bottom::Level(lowest - terrain.depth),
        &|_, _| FaceTag::Untagged,
    )
}

/// One segment of a contour line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contour {
    /// The elevation.
    pub z: f64,
    /// The ends.
    pub ends: [[f64; 2]; 2],
}

/// The contour segments of the surface every `interval` meters, at most [`MAX_LEVELS`] levels.
#[must_use]
pub fn contours(pieces: &[Piece], interval: f64) -> Vec<Contour> {
    let mut out = Vec::new();
    if interval.is_nan() || interval < INTERVAL_RANGE.0 {
        return out;
    }
    for piece in pieces {
        let heights: Vec<f64> = piece.points.iter().map(|&p| piece.plane.z(p)).collect();
        let lo = heights.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mut z = (lo / interval).ceil() * interval;
        for _ in 0..MAX_LEVELS {
            if z > hi {
                break;
            }
            let mut ends = Vec::with_capacity(2);
            for (k, (&a, &u)) in piece.points.iter().zip(&heights).enumerate() {
                let n = piece.points.len();
                let (Some(&b), Some(&v)) =
                    (piece.points.get((k + 1) % n), heights.get((k + 1) % n))
                else {
                    continue;
                };
                // Half open, so a corner on the level counts once.
                if (u < z) != (v < z) {
                    let t = (z - u) / (v - u);
                    ends.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
                }
            }
            if let [a, b] = ends[..]
                && (b[0] - a[0]).hypot(b[1] - a[1]) > 1e-7
            {
                out.push(Contour { z, ends: [a, b] });
            }
            z += interval;
        }
    }
    out
}

/// Whether `key` is a site element.
#[must_use]
pub fn is_site_key(key: &str) -> bool {
    matches!(
        key,
        TERRAIN
            | PAD
            | PROPERTY_LINE
            | crate::types::SITE_REGION
            | crate::types::LINK
            | crate::types::UNDERLAY
    )
}

/// The corners in plan of the site element `object`: a terrain's hull, a pad's boundary, a
/// property line's points.
#[must_use]
pub fn plan_points(key: &str, object: &Object) -> Vec<[f64; 2]> {
    match key {
        TERRAIN => Terrain::from_values(&object.values).map_or_else(Vec::new, |t| {
            let mut plan: Vec<[f64; 2]> = t.points.iter().map(|p| [p[0], p[1]]).collect();
            plan.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
            hull(&plan)
                .into_iter()
                .filter_map(|k| plan.get(k).copied())
                .collect()
        }),
        PAD => Pad::from_values(&object.values).map_or_else(Vec::new, |p| p.boundary),
        PROPERTY_LINE => line_points(&object.values).unwrap_or_default(),
        crate::types::SITE_REGION => crate::site_region::Region::from_values(&object.values)
            .map_or_else(Vec::new, |r| r.outline()),
        crate::types::UNDERLAY => crate::underlay::corners(&object.values),
        crate::types::LINK => crate::link::bounds(&object.values)
            .map_or_else(Vec::new, |(a, b)| {
                vec![[a[0], a[1]], [b[0], a[1]], [b[0], b[1]], [a[0], b[1]]]
            }),
        _ => Vec::new(),
    }
}

/// A point of the surface as a space point, for drawing.
#[must_use]
pub fn lift(piece: &Piece, p: [f64; 2]) -> Point3 {
    Point3::new(p[0], p[1], piece.plane.z(p))
}

/// The storey whose plan views draw the site: the lowest of each building.
#[must_use]
pub fn draws_site(snapshot: &Snapshot, storey: ObjectId) -> bool {
    spatial::buildings(snapshot).iter().any(|b| {
        spatial::storeys(snapshot, b.id)
            .first()
            .is_some_and(|s| s.storey.id == storey)
    })
}

/// Whether `p` is inside the polygon `points`.
#[must_use]
pub fn contains(points: &[[f64; 2]], p: [f64; 2]) -> bool {
    floor::inside(points, p)
}
