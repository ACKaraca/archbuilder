//! Concept masses: an outline drawn up by a height from a storey, straight or with a top of
//! another size, turned, moved aside or with a belly, and voids that are cut out of the masses they
//! overlap. A place of its body can be pulled out or pushed in, which bends the body around it, and
//! panels can lie on it ([`crate::panels`]). A mass is a study volume, not a building element; the floors it would hold are read from
//! the storeys inside its height.

use arc_base::math::Point3;
use arc_base::{Limits, ObjectId, Result, Tolerance};
use arc_doc::{FieldDecl, Object, Snapshot, Value, ValueType};
use arc_geom::{BooleanOp, Region};
use arc_mesh::TriMesh;

use crate::floor::Boundary;
use crate::panels::Panels;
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

/// The range of how far around a pull the body bends, in meters.
pub const REACH_RANGE: (f64, f64) = (0.2, 500.0);
/// The most places a mass is pulled at.
pub const MAX_PULLS: usize = 200;
/// The most places around a level a mass is taken at to pull it.
const MAX_GRIPS: usize = 24;
/// The most triangles a pulled body is drawn in.
const MAX_TRIANGLES: usize = 24_000;
/// How near the outlines of a pulled body are to it, in meters.
const CLOSE: f64 = 0.005;

type P = [f64; 2];
type P3 = [f64; 3];

/// A place of the body that is pulled out or pushed in, with the body around it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pull {
    /// The place on the body as it is without pulls: in plan, and above the base.
    pub at: P3,
    /// How far it goes.
    pub by: P3,
    /// How far around it the body bends along.
    pub reach: f64,
}

impl Pull {
    /// How much of the pull a point that far from it takes: all at the place, nothing at the reach.
    fn part(&self, p: P3) -> f64 {
        let d2: f64 = (0..3).map(|k| (p[k] - self.at[k]).powi(2)).sum();
        (1.0 - d2 / (self.reach * self.reach)).max(0.0).powi(2)
    }

    /// Whether every number of it can be.
    #[must_use]
    pub fn valid(&self) -> bool {
        let inside = |v: &f64| v.is_finite() && v.abs() <= types::COORDINATE_RANGE.1;
        self.at.iter().chain(&self.by).all(inside)
            && (REACH_RANGE.0..=REACH_RANGE.1).contains(&self.reach)
    }
}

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
    /// Where the body is pulled out or pushed in.
    pub pulls: Vec<Pull>,
    /// The panels on the body.
    pub panels: Option<Panels>,
    /// The canonical text of the definition whose forms are the body, in plan where the mass is and
    /// above its base ([`crate::family::forming`]). The outline and the height are then those
    /// around the body, and what shapes a drawn up outline has no effect.
    pub body: Option<String>,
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

/// The fields of a body bent by hand and the panels on it.
pub(crate) fn free_fields() -> Vec<FieldDecl> {
    let row = ["x", "y", "z", "by_x", "by_y", "by_z", "reach"]
        .map(|name| types::length_field(name, Some(types::real(types::COORDINATE_RANGE))));
    vec![
        FieldDecl::new(
            "pulls",
            ValueType::List(Box::new(ValueType::Record(row.to_vec()))),
        )
        .optional()
        .with_bound(arc_doc::Bound::Length {
            max: MAX_PULLS as u64,
        })
        .in_aspect("geometry"),
        types::text_field("panels", crate::panels::MAX_BYTES).in_aspect("geometry"),
    ]
}

/// The field of a body formed in place.
pub(crate) fn body_field() -> Vec<FieldDecl> {
    vec![types::text_field("body", MAX_BODY).in_aspect("geometry")]
}

/// The most bytes of the text of a body formed in place.
pub const MAX_BODY: u64 = 1024 * 1024;

/// The closed body of the forms in `text`, its base at zero; `None` where they make none. Drawing,
/// picking and the floors of a mass ask for the same few again and again, so they are kept.
fn formed(text: &str) -> Option<std::sync::Arc<TriMesh>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, PoisonError};
    type Kept = HashMap<String, Option<Arc<TriMesh>>>;
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    let key = crate::family::checksum(text);
    let lock = || KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = lock().as_ref().and_then(|m| m.get(&key)) {
        return found.clone();
    }
    // Not under the lock: extraction threads ask beside each other.
    let made = crate::family::Definition::from_text(text)
        .and_then(|def| crate::family::forming::mesh(&def))
        .ok()
        .map(Arc::new);
    let mut guard = lock();
    let map = guard.get_or_insert_with(HashMap::new);
    if map.len() >= 64 {
        map.clear();
    }
    map.insert(key, made.clone());
    made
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
            pulls: Vec::new(),
            panels: None,
            body: None,
        }
    }

    /// The mass whose body is the forms of `def`, in plan where the mass is and above its base.
    /// `None` where they make no body.
    #[must_use]
    pub fn formed(name: String, def: &crate::family::Definition, offset: f64) -> Option<Self> {
        // The base of the mass is the lowest place of its body.
        let low = formed(&def.to_text().ok()?)?.bounding_box().min().z;
        let mut def = def.clone();
        let keys: Vec<String> = def.forms.iter().map(|f| f.key.clone()).collect();
        let down = crate::family::forming::shift([0.0, 0.0, -low]);
        crate::family::forming::displace(&mut def, &keys, &down).ok()?;
        let text = def.to_text().ok()?;
        let mesh = formed(&text)?;
        let around = mesh.positions().iter().map(|p| [p.x, p.y]).collect();
        let points = crate::structural::convex_hull(around);
        let height = mesh
            .bounding_box()
            .max()
            .z
            .clamp(HEIGHT_RANGE.0, HEIGHT_RANGE.1);
        // A round body has more corners than an outline takes.
        let step = points
            .len()
            .div_ceil(crate::topo::MAX_CORNERS.min(200))
            .max(1);
        Some(Self {
            body: Some(text),
            ..Self::straight(
                name,
                points.into_iter().step_by(step).collect(),
                height,
                offset + low,
            )
        })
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
            pulls: crate::topo::rows::<7>(values, field::PULLS, MAX_PULLS)
                .unwrap_or_default()
                .into_iter()
                .map(|[x, y, z, a, b, c, reach]| Pull {
                    at: [x, y, z],
                    by: [a, b, c],
                    reach,
                })
                .collect(),
            panels: types::text(values, field::PANELS).and_then(|t| serde_json::from_str(t).ok()),
            body: types::text(values, field::BODY).map(str::to_owned),
        })
    }

    /// The record's values.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        let mut out = vec![None; field::BODY + 1];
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
        out[field::PULLS] = pulls_value(&self.pulls);
        out[field::PANELS] = self.panels.as_ref().and_then(Panels::value);
        out[field::BODY] = self.body.clone().map(Value::String);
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

    /// The mass moved, turned or mirrored in plan, named `name`.
    #[must_use]
    pub fn moved(&self, xf: &crate::transform::Xform, name: &str) -> Self {
        let zero = xf.point([0.0; 2]);
        let way = |v: P| {
            let p = xf.point(v);
            [p[0] - zero[0], p[1] - zero[1]]
        };
        Self {
            name: name.to_owned(),
            body: self.body.as_ref().map(|text| {
                crate::family::forming::carried(text, xf).unwrap_or_else(|| text.clone())
            }),
            points: self.points.iter().map(|p| xf.point(*p)).collect(),
            shift: way(self.shift),
            turn: if xf.reflects() { -self.turn } else { self.turn },
            pulls: self
                .pulls
                .iter()
                .map(|pull| {
                    let ([x, y, z], [a, b, c]) = (pull.at, pull.by);
                    let ([x, y], [a, b]) = (xf.point([x, y]), way([a, b]));
                    Pull {
                        at: [x, y, z],
                        by: [a, b, c],
                        reach: pull.reach,
                    }
                })
                .collect(),
            ..self.clone()
        }
    }

    /// Whether every level has the outline of the base.
    #[must_use]
    pub fn is_straight(&self) -> bool {
        self.body.is_none()
            && self.top == 1.0
            && self.turn == 0.0
            && self.shift == [0.0; 2]
            && self.belly == 0.0
    }

    /// The outline at `t` of the height, 0 at the base and 1 at the top.
    #[must_use]
    pub fn ring(&self, t: f64) -> Vec<P> {
        if self.is_straight() {
            return self.points.clone();
        }
        self.points.iter().map(self.at(t)).collect()
    }

    /// The largest outline of a body formed in place at `t` of its height, with the middle of its
    /// box.
    fn slice(&self, t: f64) -> Option<(Vec<P>, P)> {
        self.body.as_ref()?;
        let (low, high) = self.extent();
        let ring = self
            .cuts(low + (high - low) * t)
            .into_iter()
            .max_by(|a, b| crate::floor::signed_area(a).total_cmp(&crate::floor::signed_area(b)))?;
        let (lo, hi) = ring
            .iter()
            .fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
                (
                    [lo[0].min(p[0]), lo[1].min(p[1])],
                    [hi[0].max(p[0]), hi[1].max(p[1])],
                )
            });
        let middle = [f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1])];
        Some((ring, middle))
    }

    /// Whether the body is not the outline drawn up.
    fn is_free(&self) -> bool {
        self.body.is_some() || !self.pulls.is_empty()
    }

    /// Where a point of the base is at `t` of the height, without the pulls.
    pub(crate) fn at(&self, t: f64) -> impl Fn(&P) -> P + use<> {
        let c = self.center();
        let size = (1.0 + (self.top - 1.0) * t + self.belly * 4.0 * t * (1.0 - t)).max(0.0);
        let (sin, cos) = (self.turn * t).sin_cos();
        let shift = self.shift.map(|v| v * t);
        let slice = self.slice(t);
        move |p| {
            if let Some((ring, middle)) = &slice {
                // Where the outline of the body lies in the direction of the point.
                return outward(ring, *middle, [p[0] - c[0], p[1] - c[1]]);
            }
            let (x, y) = ((p[0] - c[0]) * size, (p[1] - c[1]) * size);
            [
                c[0] + x * cos - y * sin + shift[0],
                c[1] + x * sin + y * cos + shift[1],
            ]
        }
    }

    /// Where the pulls bring the point `p` of the body, in plan and above the base.
    #[must_use]
    pub fn bent(&self, p: P3) -> P3 {
        self.pulls.iter().fold(p, |mut out, pull| {
            let part = pull.part(p);
            for (v, by) in out.iter_mut().zip(pull.by) {
                *v += by * part;
            }
            out
        })
    }

    /// The outline at `t` of the height as it goes around the bent body, above the base.
    #[must_use]
    pub fn bent_ring(&self, t: f64) -> Vec<P3> {
        self.ring(t)
            .iter()
            .map(|p| self.bent([p[0], p[1], self.height * t]))
            .collect()
    }

    /// [`Self::bent_ring`] with the sides in short pieces, so that they show their bend.
    #[must_use]
    pub fn bent_outline(&self, t: f64) -> Vec<P3> {
        let ring = self.ring(t);
        let pieces = if self.pulls.is_empty() { 1 } else { 8 };
        let next = ring.iter().cycle().skip(1);
        ring.iter()
            .zip(next)
            .flat_map(|(a, b)| {
                (0..pieces).map(move |k| {
                    let s = f64::from(k) / f64::from(pieces);
                    [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s]
                })
            })
            .map(|p| self.bent([p[0], p[1], self.height * t]))
            .collect()
    }

    /// How far a pull bends the body around it when nothing says: half of its largest size.
    #[must_use]
    pub fn usual_reach(&self) -> f64 {
        let size = |k: usize| {
            let (lo, hi) = self
                .points
                .iter()
                .fold((f64::MAX, f64::MIN), |(lo, hi), p| {
                    (lo.min(p[k]), hi.max(p[k]))
                });
            hi - lo
        };
        let reach = size(0).max(size(1)).max(self.height) / 2.0;
        // Whole half meters read better than what a drawn outline gives.
        ((reach * 2.0).round() / 2.0).clamp(REACH_RANGE.0.max(0.5), REACH_RANGE.1)
    }

    /// The places the body is taken at to pull it, each without the pulls and above the base, with
    /// the direction it faces: the corners and middles of the sides below, half way and above, and
    /// the middle of the top.
    #[must_use]
    pub fn grips(&self) -> Vec<(P3, P3)> {
        let n = self.points.len();
        // A round outline is taken at some of its many corners.
        let step = n.div_ceil(MAX_GRIPS);
        let turn = crate::floor::signed_area(&self.points).signum();
        let mut out = Vec::new();
        for t in [0.0, 0.5, 1.0] {
            let ring = self.ring(t);
            let z = self.height * t;
            let normal = |k: usize| {
                let (a, b) = (ring[k % n], ring[(k + 1) % n]);
                let d = [(b[1] - a[1]) * turn, (a[0] - b[0]) * turn];
                let length = d[0].hypot(d[1]).max(1.0e-9);
                [d[0] / length, d[1] / length]
            };
            for k in (0..n).step_by(step.max(1)) {
                let (before, after) = (normal(k + n - 1), normal(k));
                let sum = [before[0] + after[0], before[1] + after[1]];
                let length = sum[0].hypot(sum[1]);
                if length > 1.0e-6 {
                    let p = ring[k];
                    out.push(([p[0], p[1], z], [sum[0] / length, sum[1] / length, 0.0]));
                }
                if step <= 1 && n <= MAX_GRIPS / 2 {
                    let (a, b) = (ring[k], ring[(k + 1) % n]);
                    let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
                    out.push(([middle[0], middle[1], z], [after[0], after[1], 0.0]));
                }
            }
        }
        let c = self.at(1.0)(&self.center());
        out.push(([c[0], c[1], self.height], [0.0, 0.0, 1.0]));
        out
    }

    /// The lowest and the highest place of the body above the base.
    #[must_use]
    pub fn extent(&self) -> (f64, f64) {
        match self.free_mesh(0.0) {
            Some(Ok(mesh)) => (mesh.bounding_box().min().z, mesh.bounding_box().max().z),
            _ => (0.0, self.height),
        }
    }

    /// The outlines of a bent body at `z` above the base, those of its holes clockwise.
    fn cuts(&self, z: f64) -> Vec<Vec<P>> {
        match self.free_mesh(0.0) {
            Some(Ok(mesh)) => slices(&mesh, z),
            _ => Vec::new(),
        }
    }

    /// The bent body with its base at `base`; `None` when nothing is pulled.
    fn free_mesh(&self, base: f64) -> Option<Result<TriMesh>> {
        if !self.is_free() {
            return None;
        }
        let plain = match &self.body {
            Some(text) => formed(text)
                .map(|m| m.as_ref().clone())
                .ok_or_else(|| arc_base::Error::new(crate::error::codes::BOUNDARY_INVALID)),
            None => self.plain_mesh(0.0),
        };
        Some(plain.and_then(|mesh| {
            let (points, triangles) = refined(&mesh, &self.pulls);
            let points = points
                .into_iter()
                .map(|p| {
                    let [x, y, z] = self.bent(p);
                    Point3::new(x, y, base + z)
                })
                .collect();
            TriMesh::new(points, triangles, &Limits::DEFAULT)
        }))
    }

    /// The outline at `z` above the base; `None` outside of the height.
    #[must_use]
    pub fn section(&self, z: f64) -> Option<Vec<P>> {
        if self.is_free() {
            return self.cuts(z).into_iter().max_by(|a, b| {
                crate::floor::signed_area(a).total_cmp(&crate::floor::signed_area(b))
            });
        }
        let near = 1.0e-6;
        (z >= -near && z <= self.height + near)
            .then(|| self.ring((z / self.height).clamp(0.0, 1.0)))
    }

    /// The levels the sides are drawn between, as parts of the height.
    #[must_use]
    pub fn levels(&self) -> Vec<f64> {
        let steps = if self.turn == 0.0 && self.belly == 0.0 && !self.is_free() {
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
        self.free_mesh(base)
            .unwrap_or_else(|| self.plain_mesh(base))
    }

    /// The body without the pulls.
    fn plain_mesh(&self, base: f64) -> Result<TriMesh> {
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
        self.pulls.iter().all(Pull::valid)
            && self.panels.as_ref().is_none_or(Panels::valid)
            && self.mesh(0.0).is_ok_and(|m| {
                m.triangle_count() > 0
                    // Pushed through its other side it turns inside out.
                    && (!self.is_free()
                        || arc_mesh::measure::volume(&m, &Limits::DEFAULT)
                            .is_ok_and(|v| v > 0.0))
            })
            // A belly inward does not close the middle.
            && self.levels().iter().all(|t| {
                *t >= 1.0 || 1.0 + (self.top - 1.0) * t + self.belly * 4.0 * t * (1.0 - t) > 0.01
            })
    }
}

/// The farthest place of `ring` from `middle` in the direction `d`; the middle where there is none.
fn outward(ring: &[P], middle: P, d: P) -> P {
    let next = ring.iter().cycle().skip(1);
    let far = ring
        .iter()
        .zip(next)
        .filter_map(|(a, b)| {
            let e = [b[0] - a[0], b[1] - a[1]];
            let w = [a[0] - middle[0], a[1] - middle[1]];
            let across = d[0] * e[1] - d[1] * e[0];
            if across.abs() < 1.0e-12 {
                return None;
            }
            let along = (w[0] * e[1] - w[1] * e[0]) / across;
            let on = (w[0] * d[1] - w[1] * d[0]) / across;
            (along >= 0.0 && (-1.0e-9..=1.0 + 1.0e-9).contains(&on)).then_some(along)
        })
        .fold(0.0, f64::max);
    [middle[0] + d[0] * far, middle[1] + d[1] * far]
}

/// The stored list of `pulls`; none when there are none.
#[must_use]
pub fn pulls_value(pulls: &[Pull]) -> Option<Value> {
    let rows: Vec<[f64; 7]> = pulls
        .iter()
        .map(|p| {
            let ([x, y, z], [a, b, c]) = (p.at, p.by);
            [x, y, z, a, b, c, p.reach]
        })
        .collect();
    (!rows.is_empty()).then(|| crate::topo::list(&rows))
}

fn between(a: P3, b: P3) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

/// The corners and triangles of `mesh` with the long edges around the pulls cut until the bend can
/// be seen. Both sides of an edge cut it alike, so the body stays closed.
fn refined(mesh: &TriMesh, pulls: &[Pull]) -> (Vec<P3>, Vec<[u32; 3]>) {
    let mut points: Vec<P3> = mesh.positions().iter().map(|p| [p.x, p.y, p.z]).collect();
    let mut triangles = mesh.triangles().to_vec();
    let long = |a: P3, b: P3| {
        let length = between(a, b);
        pulls.iter().any(|pull| {
            length > pull.reach / 5.0 && {
                let t: f64 = (0..3).map(|k| (pull.at[k] - a[k]) * (b[k] - a[k])).sum();
                let t = (t / (length * length)).clamp(0.0, 1.0);
                let near = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
                between(near, pull.at) < pull.reach
            }
        })
    };
    for _ in 0..24 {
        let mut middles: std::collections::HashMap<(u32, u32), u32> =
            std::collections::HashMap::new();
        for t in &triangles {
            // Of each triangle only its longest edge: thin pieces do not get thinner.
            let edge = [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]
                .into_iter()
                .map(|[a, b]| {
                    let (p, q) = (points[a as usize], points[b as usize]);
                    (between(p, q), (a.min(b), a.max(b)), p, q)
                })
                .max_by(|x, y| x.0.total_cmp(&y.0));
            if let Some((_, key, p, q)) = edge
                && long(p, q)
                && !middles.contains_key(&key)
                && let Ok(at) = u32::try_from(points.len())
            {
                points.push([0, 1, 2].map(|k| f64::midpoint(p[k], q[k])));
                middles.insert(key, at);
            }
        }
        if middles.is_empty() || triangles.len() + 2 * middles.len() > MAX_TRIANGLES {
            break;
        }
        triangles = triangles
            .into_iter()
            .flat_map(|t| split(t, &points, &middles))
            .collect();
    }
    (points, triangles)
}

/// The triangle `t` in pieces that take the middles its edges got.
fn split(
    t: [u32; 3],
    points: &[P3],
    middles: &std::collections::HashMap<(u32, u32), u32>,
) -> Vec<[u32; 3]> {
    let mut out = Vec::with_capacity(4);
    let mut open = vec![t];
    while let Some(t) = open.pop() {
        let cut = (0..3)
            .filter_map(|k| {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let middle = *middles.get(&(a.min(b), a.max(b)))?;
                let far = between(points[a as usize], points[b as usize]);
                Some((far, [a, b, t[(k + 2) % 3]], middle))
            })
            .max_by(|x, y| x.0.total_cmp(&y.0));
        match cut {
            Some((_, [a, b, c], m)) => open.extend([[a, m, c], [m, b, c]]),
            None => out.push(t),
        }
    }
    out
}

/// The outlines of the closed `mesh` at `z`, those of holes clockwise.
fn slices(mesh: &TriMesh, z: f64) -> Vec<Vec<P>> {
    let (low, high) = (mesh.bounding_box().min().z, mesh.bounding_box().max().z);
    let near = 1.0e-6;
    if z < low - near || z > high + near {
        return Vec::new();
    }
    // A little inside of the lids, and never through a corner.
    let z = z.clamp(low + 1.0e-5, high - 1.0e-5) + 1.234_5e-7;
    let points = mesh.positions();
    let above = |v: u32| points.get(v as usize).is_some_and(|p| p.z > z);
    let cross = |(a, b): (u32, u32)| -> Option<P> {
        let (a, b) = (points.get(a as usize)?, points.get(b as usize)?);
        let t = (z - a.z) / (b.z - a.z);
        Some([a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t])
    };
    let key = |a: u32, b: u32| (a.min(b), a.max(b));
    // Each triangle leads from the edge that goes up to the one that goes down.
    let mut next = std::collections::BTreeMap::new();
    for t in mesh.triangles() {
        let (mut up, mut down) = (None, None);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            match (above(a), above(b)) {
                (false, true) => up = Some(key(a, b)),
                (true, false) => down = Some(key(a, b)),
                _ => {}
            }
        }
        if let (Some(up), Some(down)) = (up, down) {
            next.insert(down, up);
        }
    }
    let mut out = Vec::new();
    while let Some((start, mut at)) = next.pop_first() {
        let mut ring = vec![start];
        while at != start {
            ring.push(at);
            match next.remove(&at) {
                Some(on) => at = on,
                None => break,
            }
        }
        let ring: Vec<P> = ring.into_iter().filter_map(cross).collect();
        let ring = crate::plan::presentation::straightened(&ring, CLOSE);
        if ring.len() >= 3 && crate::floor::signed_area(&ring).abs() > 1.0e-4 {
            out.push(ring);
        }
    }
    out
}

/// The triangles that fill the simple counterclockwise outline `points`, by their corners.
pub(crate) fn caps(points: &[P]) -> Option<Vec<[u32; 3]>> {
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
    let (low, high) = mass.extent();
    let base = base(snapshot, object, &mass);
    let (low, high) = (base + low, base + high);
    spatial::storeys(snapshot, building)
        .into_iter()
        .map(|s| (s.storey.id, spatial::storey_elevation(snapshot, &s.storey)))
        .filter(|(_, e)| *e >= low - 1.0e-6 && *e < high - LEAST_STOREY)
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
    if mass.is_free() {
        let (outer, holes): (Vec<_>, Vec<_>) = mass
            .cuts(elevation - low)
            .into_iter()
            .partition(|ring| crate::floor::signed_area(ring) > 0.0);
        let region = |ring: Vec<P>| Boundary::polygons(vec![ring]).region().ok();
        let whole = outer
            .into_iter()
            .fold(None, |a, ring| combined(a, region(ring), BooleanOp::Union));
        return holes.into_iter().fold(whole, |a, ring| {
            combined(a, region(ring), BooleanOp::Difference)
        });
    }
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
        if elevation >= low + void.extent().1 - 1.0e-6 {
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
