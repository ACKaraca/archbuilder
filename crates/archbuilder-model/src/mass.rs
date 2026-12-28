//! Concept masses: an outline drawn up by a height from a storey, straight or with a top of
//! another size, turned, moved aside or with a belly, and voids that are cut out of the masses they
//! overlap. A mass is a study volume, not a building element; the floors it would hold are read from
//! the storeys inside its height.

use arc_base::math::Point3;
use arc_base::{Limits, ObjectId, Result, Tolerance};
use arc_doc::{FieldDecl, Object, Snapshot, Value, ValueType};
use arc_geom::{BooleanOp, Region};
use arc_mesh::TriMesh;

use crate::floor::Boundary;
use crate::spatial;
use crate::types::{self, MASS, mass as field};

/// The least and greatest height of a mass, in meters.
pub const HEIGHT_RANGE: (f64, f64) = (0.5, 1000.0);
/// How large the top may be against the base; 0 is a point.
pub const TOP_RANGE: (f64, f64) = (0.0, 5.0);
/// How far the top may be turned against the base, in radians: two rounds.
pub const TURN_RANGE: (f64, f64) = (-4.0 * std::f64::consts::PI, 4.0 * std::f64::consts::PI);
/// How much wider or narrower than straight the middle may be, as a part of the outline's size.
pub const BELLY_RANGE: (f64, f64) = (-0.9, 3.0);
/// A storey closer than this to the top of a mass holds no floor of it.
const LEAST_STOREY: f64 = 0.1;
/// The steps the height of a turned or bellied mass is drawn in.
const STEPS: u32 = 24;
/// The pieces along one side of a turned mass.
const PIECES: u32 = 8;
/// A top smaller than this part of the base is a point.
const POINT: f64 = 1.0e-6;
/// The most voids cut from one mass.
const MAX_VOIDS: usize = 64;

type P = [f64; 2];

/// The authored fields of a mass.
#[derive(Debug, Clone, PartialEq)]
pub struct Mass {
    /// The name.
    pub name: String,
    /// The outline `[x, y]` in meters, closed implicitly.
    pub points: Vec<P>,
    /// The height, in meters.
    pub height: f64,
    /// The base above the storey's level, in meters.
    pub offset: f64,
    /// The size of the top against the base; 1 for a straight mass.
    pub top: f64,
    /// How far the top is turned against the base, in radians, counterclockwise.
    pub turn: f64,
    /// How far the top is moved aside, in meters.
    pub shift: P,
    /// How much wider the middle is than a straight side has it, as a part of the outline's size.
    pub belly: f64,
    /// Whether it is cut out of the masses it overlaps.
    pub void: bool,
    /// Whether the 3D view draws only its edges.
    pub frame: bool,
}

/// The fields that came after the first format of the record.
pub(crate) fn late_fields() -> Vec<FieldDecl> {
    let number = |name: &str, range: (f64, f64)| {
        FieldDecl::new(name, ValueType::F64)
            .optional()
            .with_bound(types::real(range))
            .in_aspect("geometry")
    };
    let switch = |name: &str, aspect: &str| {
        FieldDecl::new(name, ValueType::Bool)
            .optional()
            .in_aspect(aspect)
    };
    vec![
        number("top_size", TOP_RANGE),
        FieldDecl::new("top_turn", ValueType::Quantity(arc_base::Dimension::ANGLE))
            .optional()
            .with_bound(types::real(TURN_RANGE))
            .in_aspect("geometry"),
        types::optional_length("top_x", types::COORDINATE_RANGE),
        types::optional_length("top_y", types::COORDINATE_RANGE),
        number("belly", BELLY_RANGE),
        switch("void", "geometry"),
        switch("frame", "graphics"),
    ]
}

impl Mass {
    /// A straight mass.
    #[must_use]
    pub fn straight(name: String, points: Vec<P>, height: f64, offset: f64) -> Self {
        Self {
            name,
            points,
            height,
            offset,
            top: 1.0,
            turn: 0.0,
            shift: [0.0; 2],
            belly: 0.0,
            void: false,
            frame: false,
        }
    }

    /// The mass stored in `values`.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let number = |at: usize| match values.get(at) {
            Some(Some(Value::F64(v))) => Some(*v),
            Some(Some(Value::Quantity(q))) => Some(q.value()),
            _ => None,
        };
        let on = |at: usize| match values.get(at) {
            Some(Some(Value::Bool(v))) => Some(*v),
            _ => None,
        };
        Some(Self {
            name: types::text(values, field::NAME)
                .unwrap_or_default()
                .to_owned(),
            points: crate::topo::rows::<2>(values, field::POINTS, crate::topo::MAX_CORNERS)?,
            height: types::meters(values, field::HEIGHT)?,
            offset: types::meters(values, field::OFFSET).unwrap_or(0.0),
            top: number(field::TOP_SIZE).unwrap_or(1.0),
            turn: number(field::TOP_TURN).unwrap_or(0.0),
            shift: [field::TOP_X, field::TOP_Y].map(|at| number(at).unwrap_or(0.0)),
            belly: number(field::BELLY).unwrap_or(0.0),
            void: on(field::VOID).unwrap_or(false),
            // A mass drawn before there were faces keeps the frame it was drawn as.
            frame: on(field::FRAME).unwrap_or(true),
        })
    }

    /// The record's values.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        let mut out = vec![None; field::FRAME + 1];
        out[field::NAME] = Some(Value::String(self.name.clone()));
        out[field::POINTS] = Some(crate::topo::list(&self.points));
        out[field::HEIGHT] = Some(types::length(self.height));
        out[field::OFFSET] = Some(types::length(self.offset));
        out[field::TOP_SIZE] = Some(Value::F64(self.top));
        out[field::TOP_TURN] = Some(types::angle(self.turn));
        out[field::TOP_X] = Some(types::length(self.shift[0]));
        out[field::TOP_Y] = Some(types::length(self.shift[1]));
        out[field::BELLY] = Some(Value::F64(self.belly));
        out[field::VOID] = Some(Value::Bool(self.void));
        out[field::FRAME] = Some(Value::Bool(self.frame));
        out
    }

    /// The area of the outline, in square meters.
    #[must_use]
    pub fn footprint(&self) -> f64 {
        crate::floor::signed_area(&self.points).abs()
    }

    /// The middle the outline grows and turns about: the center of its area.
    #[must_use]
    pub fn center(&self) -> P {
        let n = self.points.len();
        let Some(o) = self.points.first().copied() else {
            return [0.0; 2];
        };
        let (mut twice, mut sum) = (0.0, [0.0; 2]);
        for k in 0..n {
            let (a, b) = (self.points[k], self.points[(k + 1) % n]);
            let (a, b) = ([a[0] - o[0], a[1] - o[1]], [b[0] - o[0], b[1] - o[1]]);
            let cross = a[0] * b[1] - b[0] * a[1];
            twice += cross;
            sum[0] += (a[0] + b[0]) * cross;
            sum[1] += (a[1] + b[1]) * cross;
        }
        if twice == 0.0 {
            return o;
        }
        [o[0] + sum[0] / (3.0 * twice), o[1] + sum[1] / (3.0 * twice)]
    }

    /// Whether every level has the outline of the base.
    #[must_use]
    pub fn is_straight(&self) -> bool {
        self.top == 1.0 && self.turn == 0.0 && self.shift == [0.0; 2] && self.belly == 0.0
    }

    /// The outline at `t` of the height, 0 at the base and 1 at the top.
    #[must_use]
    pub fn ring(&self, t: f64) -> Vec<P> {
        if self.is_straight() {
            return self.points.clone();
        }
        let c = self.center();
        let size = (1.0 + (self.top - 1.0) * t + self.belly * 4.0 * t * (1.0 - t)).max(0.0);
        let (sin, cos) = (self.turn * t).sin_cos();
        self.points
            .iter()
            .map(|p| {
                let (x, y) = ((p[0] - c[0]) * size, (p[1] - c[1]) * size);
                [
                    c[0] + x * cos - y * sin + self.shift[0] * t,
                    c[1] + x * sin + y * cos + self.shift[1] * t,
                ]
            })
            .collect()
    }

    /// The outline at `z` above the base; `None` outside of the height.
    #[must_use]
    pub fn section(&self, z: f64) -> Option<Vec<P>> {
        let near = 1.0e-6;
        (z >= -near && z <= self.height + near)
            .then(|| self.ring((z / self.height).clamp(0.0, 1.0)))
    }

    /// The levels the sides are drawn between, as parts of the height.
    #[must_use]
    pub fn levels(&self) -> Vec<f64> {
        let steps = if self.turn == 0.0 && self.belly == 0.0 {
            1
        } else {
            STEPS
        };
        (0..=steps)
            .map(|k| f64::from(k) / f64::from(steps))
            .collect()
    }

    /// The closed body, its base at `base`, before voids are cut from it.
    ///
    /// # Errors
    /// An outline that crosses itself or encloses nothing.
    pub fn mesh(&self, base: f64) -> Result<TriMesh> {
        let invalid = || arc_base::Error::new(crate::error::codes::BOUNDARY_INVALID);
        let mut outline = Self {
            points: self.points.clone(),
            ..self.clone()
        };
        if crate::floor::signed_area(&outline.points) < 0.0 {
            outline.points.reverse();
        }
        if self.turn != 0.0 {
            // A turned side is warped: short pieces of it follow the shape.
            let points = &outline.points;
            let ends = points.iter().zip(points.iter().cycle().skip(1));
            outline.points = ends
                .flat_map(|(a, b)| {
                    (0..PIECES).map(move |k| {
                        let t = f64::from(k) / f64::from(PIECES);
                        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
                    })
                })
                .collect();
        }
        // The lid and the bottom are the triangles of the flat outline.
        let flat = Boundary::polygons(vec![outline.points.clone()]);
        flat.check().map_err(|_| invalid())?;
        let caps = caps(&outline.points).ok_or_else(invalid)?;
        let n = u32::try_from(outline.points.len()).map_err(|_| invalid())?;
        let levels = outline.levels();
        let mut positions = Vec::new();
        let mut triangles: Vec<[u32; 3]> = caps.iter().map(|t| [t[0], t[2], t[1]]).collect();
        let mut below: Option<u32> = None;
        for t in &levels {
            let first = u32::try_from(positions.len()).map_err(|_| invalid())?;
            let z = base + self.height * t;
            let point = *t >= 1.0 && self.top <= POINT;
            let ring = outline.ring(*t);
            if point {
                let tip = ring.first().ok_or_else(invalid)?;
                positions.push(Point3::new(tip[0], tip[1], z));
            } else {
                positions.extend(ring.iter().map(|p| Point3::new(p[0], p[1], z)));
            }
            if let Some(low) = below {
                for k in 0..n {
                    let (a, b) = (low + k, low + (k + 1) % n);
                    if point {
                        triangles.push([a, b, first]);
                    } else {
                        let (c, d) = (first + (k + 1) % n, first + k);
                        triangles.push([a, b, c]);
                        triangles.push([a, c, d]);
                    }
                }
            }
            if *t >= 1.0 && !point {
                triangles.extend(caps.iter().map(|t| t.map(|v| v + first)));
            }
            below = Some(first);
        }
        TriMesh::new(positions, triangles, &Limits::DEFAULT)
    }

    /// Whether the outline and the shape make a body.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.mesh(0.0).is_ok_and(|m| m.triangle_count() > 0)
            // A belly inward does not close the middle.
            && self.levels().iter().all(|t| {
                *t >= 1.0 || 1.0 + (self.top - 1.0) * t + self.belly * 4.0 * t * (1.0 - t) > 0.01
            })
    }
}

/// The triangles that fill the simple counterclockwise outline `points`, by their corners.
fn caps(points: &[P]) -> Option<Vec<[u32; 3]>> {
    let solid = Boundary::polygons(vec![points.to_vec()])
        .solid(1.0, 1.0)
        .ok()?;
    let face =
        (0..solid.faces().len()).find(|k| solid.face_normal(*k).is_some_and(|n| n.z > 0.5))?;
    let at = |v: u32| -> Option<u32> {
        let v = solid.vertices().get(usize::try_from(v).ok()?)?;
        let near = |p: &P| (p[0] - v.x).abs() < 1.0e-9 && (p[1] - v.y).abs() < 1.0e-9;
        u32::try_from(points.iter().position(near)?).ok()
    };
    solid
        .triangulate_face(face, &Tolerance::DEFAULT)
        .ok()?
        .into_iter()
        .map(|t| Some([at(t[0])?, at(t[1])?, at(t[2])?]))
        .collect()
}

/// The elevation of the mass's base.
#[must_use]
pub fn base(snapshot: &Snapshot, object: &Object, mass: &Mass) -> f64 {
    let storey = object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id));
    storey.map_or(0.0, |s| spatial::storey_elevation(snapshot, &s)) + mass.offset
}

/// The storeys that hold a floor of the mass, with their elevations, from the lowest.
#[must_use]
pub fn floors(snapshot: &Snapshot, object: &Object) -> Vec<(ObjectId, f64)> {
    let Some(mass) = Mass::from_values(&object.values) else {
        return Vec::new();
    };
    let building = object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id))
        .and_then(|s| s.header.owner);
    let Some(building) = building else {
        return Vec::new();
    };
    let low = base(snapshot, object, &mass);
    spatial::storeys(snapshot, building)
        .into_iter()
        .map(|s| (s.storey.id, spatial::storey_elevation(snapshot, &s.storey)))
        .filter(|(_, e)| *e >= low - 1.0e-6 && *e < low + mass.height - LEAST_STOREY)
        .collect()
}

/// The masses of the building of `object` that are voids, without itself.
fn voids(snapshot: &Snapshot, object: &Object) -> Vec<(Mass, f64)> {
    let building = |o: &Object| spatial::get(snapshot, o.header.owner?)?.header.owner;
    let own = building(object);
    spatial::objects(snapshot, MASS)
        .iter()
        .filter(|o| o.id != object.id && building(o) == own)
        .filter_map(|o| Some((Mass::from_values(&o.values)?, o)))
        .filter(|(m, _)| m.void)
        .take(MAX_VOIDS)
        .map(|(m, o)| {
            let low = base(snapshot, o, &m);
            (m, low)
        })
        .collect()
}

/// The body of the mass `object` with the voids taken out of it, and whether one could not be:
/// it is then left whole there. `None` for a record without a body, and empty when nothing is left.
#[must_use]
pub fn body(snapshot: &Snapshot, object: &Object) -> Option<(TriMesh, bool)> {
    let mass = Mass::from_values(&object.values)?;
    let mut mesh = mass.mesh(base(snapshot, object, &mass)).ok()?;
    let mut failed = false;
    if mass.void {
        return Some((mesh, false));
    }
    for (void, low) in voids(snapshot, object) {
        let Ok(tool) = void.mesh(low) else {
            continue;
        };
        let (a, b) = (mesh.bounding_box(), tool.bounding_box());
        let apart = (0..3).any(|k| a.min()[k] >= b.max()[k] || b.min()[k] >= a.max()[k]);
        if apart || mesh.triangle_count() == 0 {
            continue;
        }
        match arc_mesh::boolean::boolean(
            &mesh,
            &tool,
            arc_mesh::boolean::BooleanOp::Difference,
            &Tolerance::DEFAULT,
            &Limits::DEFAULT,
        ) {
            Ok(rest) => mesh = rest,
            Err(_) => failed = true,
        }
    }
    Some((mesh, failed))
}

fn combined(a: Option<Region>, b: Option<Region>, op: BooleanOp) -> Option<Region> {
    match (a, b) {
        (Some(a), Some(b)) => {
            arc_geom::boolean(&a, &b, op, &Tolerance::DEFAULT, &Limits::DEFAULT).unwrap_or(Some(a))
        }
        (Some(a), None) => Some(a),
        (None, Some(b)) if op == BooleanOp::Union => Some(b),
        _ => None,
    }
}

fn outline_at(mass: &Mass, low: f64, elevation: f64) -> Option<Region> {
    let ring = mass.section(elevation - low)?;
    Boundary::polygons(vec![ring]).region().ok()
}

/// The plan of the masses `objects` together at `elevation`: their outlines united, without the
/// voids of the building. `None` where there is none.
#[must_use]
pub fn plan_at(snapshot: &Snapshot, objects: &[&Object], elevation: f64) -> Option<Region> {
    let mut plan = None;
    for object in objects {
        let Some(mass) = Mass::from_values(&object.values).filter(|m| !m.void) else {
            continue;
        };
        let part = outline_at(&mass, base(snapshot, object, &mass), elevation);
        plan = combined(plan, part, BooleanOp::Union);
    }
    let first = objects.first()?;
    for (void, low) in voids(snapshot, first) {
        // A void that ends at this level leaves the floor on it whole.
        if elevation >= low + void.height - 1.0e-6 {
            continue;
        }
        plan = combined(
            plan,
            outline_at(&void, low, elevation),
            BooleanOp::Difference,
        );
    }
    plan
}

/// The storeys that hold a floor of one of the masses `objects`, with their elevations and the
/// plan there, from the lowest.
#[must_use]
pub fn plans(snapshot: &Snapshot, objects: &[&Object]) -> Vec<(ObjectId, f64, Region)> {
    // Each storey with the masses that have a floor on it: one that ends there has none.
    let mut storeys: Vec<(ObjectId, f64, Vec<&Object>)> = Vec::new();
    for object in objects {
        for (id, elevation) in floors(snapshot, object) {
            match storeys.iter_mut().find(|s| s.0 == id) {
                Some(storey) => storey.2.push(object),
                None => storeys.push((id, elevation, vec![object])),
            }
        }
    }
    storeys.sort_by(|a, b| a.1.total_cmp(&b.1));
    storeys
        .into_iter()
        .filter_map(|(id, z, masses)| Some((id, z, plan_at(snapshot, &masses, z)?)))
        .collect()
}

/// The floor area of the mass on all storeys inside its height, in square meters, without voids.
#[must_use]
pub fn gross_area(snapshot: &Snapshot, object: &Object) -> f64 {
    plans(snapshot, &[object])
        .iter()
        .map(|(_, _, region)| crate::bodies::area(region))
        .sum()
}

/// The volume of the body of the mass, in cubic meters, without voids.
#[must_use]
pub fn volume(snapshot: &Snapshot, object: &Object) -> Option<f64> {
    let (mesh, _) = body(snapshot, object)?;
    if mesh.triangle_count() == 0 {
        return Some(0.0);
    }
    arc_mesh::measure::volume(&mesh, &Limits::DEFAULT).ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn every_shape_is_a_closed_body_of_the_volume_it_should_have() {
        let square = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
        let straight = Mass::straight("m".to_owned(), square, 9.0, 0.0);
        let volume = |m: &Mass| {
            let mesh = m.mesh(0.0).unwrap();
            assert!(m.is_valid());
            arc_mesh::measure::volume(&mesh, &Limits::DEFAULT).unwrap()
        };
        assert!((volume(&straight) - 540.0).abs() < 1.0e-6);
        let point = Mass {
            top: 0.0,
            ..straight.clone()
        };
        assert!((volume(&point) - 180.0).abs() < 1.0e-6);
        let turned = Mass {
            turn: 1.0,
            ..straight.clone()
        };
        assert!((volume(&turned) - 540.0).abs() < 2.0, "{}", volume(&turned));
        let wide = Mass {
            belly: 0.3,
            ..straight
        };
        assert!(volume(&wide) > 700.0);
    }
}
