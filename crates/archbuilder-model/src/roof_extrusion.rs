//! The roof by extrusion: an open profile sketched in a vertical plane, extruded along the plane's
//! normal between a start and an end distance, thickened normal to the profile.
//!
//! The record holds authored data only: the plane (an origin on the storey and the direction of its
//! horizontal axis), the profile as points `(u, z)` (`u` along the axis, `z` above the storey's
//! level), the start and end distances along the plane's normal (the axis turned a quarter
//! counterclockwise), the thickness and the roof type. The profile is the roof's top surface. The
//! body is derived each time ([`Derived::of`]): the profile offset downward, normal to each
//! segment and mitered at the corners by the thickness (the total of the type's layers when the
//! roof has a type, the stored one else), closed into a section and extruded. Its underside, the
//! offset profile, bounds the rooms under it ([`Derived::pieces`]). The side a roof is thickened
//! to is the lower one: right of the profile's direction when it runs toward +u, left otherwise.
//!
//! A *revolved* roof (a dome) turns the profile once about the vertical line through the plane's
//! origin instead: `u` is the distance from that line, never negative, and the start and end
//! distances are not read. The turn is made of [`Derived::sectors`] flat sectors whose corners lie
//! on the circle. A barrel vault is an extruded arc ([`arc_profile`]).

use arc_base::math::Point3;
use arc_base::{Limits, Result, Tolerance};
use arc_doc::{Object, Snapshot, Value};
use arc_geom::{PolyFace, Polyhedron};

use crate::floor::{Boundary, signed_area};
use crate::terrain::{Piece, Plane};
use crate::types::{self, roof_extrusion as f};

/// The most points of a profile.
pub const MAX_PROFILE: usize = 128;
/// The range of a profile's `u`, in meters.
pub const PROFILE_RANGE: (f64, f64) = (-1000.0, 1000.0);
/// The range of the start and end distances, in meters.
pub const SPAN_RANGE: (f64, f64) = (-1000.0, 1000.0);
/// The longest extrusion, in meters.
pub const MAX_SPAN: f64 = 500.0;
/// The shortest extrusion, in meters.
pub const MIN_SPAN: f64 = 0.01;
/// The farthest a chord may lie from the arc it stands for, in meters.
const CHORD: f64 = 0.01;
/// The most chords of a half arch: two make a profile of [`MAX_PROFILE`] points at most.
const MAX_ARC_STEPS: usize = 32;
/// A point of a revolved profile closer to the axis lies on it, in meters.
const ON_AXIS: f64 = 1.0e-6;
/// The longest miter at a corner, as a multiple of the thickness: sharper corners are cut square.
const MAX_MITER: f64 = 8.0;

/// The authored data of a roof by extrusion, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct RoofExtrusion {
    /// The thickness stored (a copy of the type's total).
    pub thickness: f64,
    /// The start distance.
    pub start: f64,
    /// The end distance.
    pub end: f64,
    /// The direction of the plane's axis, an angle from the x axis.
    pub direction: f64,
    /// The plane's origin.
    pub origin: [f64; 2],
    /// The profile `(u, z)`.
    pub profile: Vec<[f64; 2]>,
    /// Whether the profile is turned about the vertical line through the origin.
    pub revolved: bool,
}

impl RoofExtrusion {
    /// The roof of a record's field values; `None` when a field is missing or malformed.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let m = |at| types::meters(values, at);
        let Some(Some(Value::List(points))) = values.get(f::PROFILE) else {
            return None;
        };
        if points.len() > MAX_PROFILE {
            return None;
        }
        let profile = points
            .iter()
            .map(|p| match p {
                Value::Record(r) => Some([types::meters(r, 0)?, types::meters(r, 1)?]),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            thickness: m(f::THICKNESS)?,
            start: m(f::START)?,
            end: m(f::END)?,
            direction: match values.get(f::DIRECTION) {
                Some(Some(Value::Quantity(q))) => q.value(),
                _ => 0.0,
            },
            origin: [m(f::X)?, m(f::Y)?],
            profile,
            revolved: matches!(values.get(f::REVOLVED), Some(Some(Value::Bool(true)))),
        })
    }

    /// The record's value of a profile.
    #[must_use]
    pub fn profile_value(profile: &[[f64; 2]]) -> Value {
        Value::List(
            profile
                .iter()
                .map(|p| Value::Record(vec![Some(types::length(p[0])), Some(types::length(p[1]))]))
                .collect(),
        )
    }

    /// The roof with its plane taken from the vertical work plane it was sketched on, when its
    /// record names one that resolves: moving the work plane's datum moves the roof. Any other
    /// plane (none, gone, not vertical) leaves the stored one.
    #[must_use]
    pub fn on_work_plane(self, snapshot: &Snapshot, values: &[Option<Value>]) -> Self {
        let plane = match values.get(f::WORK_PLANE) {
            Some(Some(Value::Reference(id))) => {
                crate::spatial::get(snapshot, *id).and_then(|w| crate::datum::resolve(snapshot, &w))
            }
            _ => None,
        };
        match plane {
            Some(p) if p.normal[2].abs() < 1.0e-9 => Self {
                origin: [p.origin[0], p.origin[1]],
                direction: p.u[1].atan2(p.u[0]),
                ..self
            },
            _ => self,
        }
    }

    /// The plane's axis and normal as unit vectors in plan.
    #[must_use]
    pub fn axes(&self) -> ([f64; 2], [f64; 2]) {
        let (s, c) = self.direction.sin_cos();
        ([c, s], [-s, c])
    }
}

/// The half arch over the half width `half` that rises by `rise` from the height `base`: from the
/// springing at `u = half` to the crown at `u = 0`. A segment of a circle up to a half circle, a
/// half ellipse where it rises higher than it is wide.
#[must_use]
pub fn arc_profile(half: f64, rise: f64, base: f64) -> Vec<[f64; 2]> {
    use std::f64::consts::FRAC_PI_2;
    let flat = rise < half;
    // The radius and the angle of the springing from the crown.
    let (radius, sweep) = if flat {
        let r = (half * half + rise * rise) / (2.0 * rise);
        (r, (half / r).clamp(-1.0, 1.0).asin())
    } else {
        (half.max(rise), FRAC_PI_2)
    };
    let steps = steps(radius, sweep).clamp(4, MAX_ARC_STEPS);
    (0..=steps)
        .map(|k| {
            if k == steps {
                return [0.0, base + rise];
            }
            #[allow(clippy::cast_precision_loss, reason = "a small count")]
            let (s, c) = (sweep * (steps - k) as f64 / steps as f64).sin_cos();
            if flat {
                [radius * s, base + rise - radius * (1.0 - c)]
            } else {
                [half * s, base + rise * c]
            }
        })
        .collect()
}

/// The chords that keep an arc of `radius` over `sweep` within [`CHORD`] of its curve.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a float to integer cast saturates"
)]
fn steps(radius: f64, sweep: f64) -> usize {
    let one = 2.0 * (1.0 - CHORD / radius.max(2.0 * CHORD)).acos();
    (sweep / one).ceil() as usize
}

/// The thickness of the roof `object`: the total of its type's layers, else the stored one; that
/// of the panels and bars of a glass roof.
#[must_use]
pub fn thickness_of(snapshot: &Snapshot, object: &Object, stored: f64) -> f64 {
    if let Some(ty) = crate::skin::type_of(snapshot, object) {
        return crate::skin::thickness(&ty);
    }
    crate::element_type::type_of(
        snapshot,
        crate::element_type::TypeKind::Roof,
        &object.values,
    )
    .and_then(|t| crate::element_type::Layers::from_values(&t.values))
    .map_or(stored, |l| l.total())
}

/// Why a roof by extrusion has no body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A field is missing or out of its bounds.
    Malformed,
    /// The profile has fewer than two points, a segment shorter than the tolerance or a point
    /// out of range.
    Profile,
    /// The section (the profile with its thickness) crosses itself: the thickness is too large
    /// for the profile's bends.
    Section,
    /// The extrusion is shorter than [`MIN_SPAN`] or longer than [`MAX_SPAN`].
    Span,
}

/// What a roof by extrusion reads from a snapshot.
#[derive(Debug, Clone)]
pub struct Derived {
    /// The authored data.
    pub roof: RoofExtrusion,
    /// The elevation of the storey's level.
    pub level: f64,
    /// The thickness in force, normal to the profile.
    pub thickness: f64,
    /// The offset profile: the underside, `(u, z)` relative to the level.
    pub under: Vec<[f64; 2]>,
}

/// The miter vector at a profile point between the unit normals `a` and `b`: the offset that is
/// one unit square to both segments; the first normal when the corner is too sharp.
fn miter(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    let c = 1.0 + a[0] * b[0] + a[1] * b[1];
    if c > 2.0 / (MAX_MITER * MAX_MITER) {
        [(a[0] + b[0]) / c, (a[1] + b[1]) / c]
    } else {
        a
    }
}

/// The offset of `profile` by `t` toward its lower side, mitered at the corners; `None` for a
/// profile of fewer than two points or a segment of no length.
fn offset(profile: &[[f64; 2]], t: f64) -> Option<Vec<[f64; 2]>> {
    let mut normals = Vec::with_capacity(profile.len());
    let rightward = profile
        .windows(2)
        .find(|w| (w[1][0] - w[0][0]).abs() > 1.0e-9)
        .is_none_or(|w| w[1][0] > w[0][0]);
    for w in profile.windows(2) {
        let (du, dz) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let l = du.hypot(dz);
        if l < types::MIN_WALL_LENGTH {
            return None;
        }
        let right = [dz / l, -du / l];
        normals.push(if rightward {
            right
        } else {
            [-right[0], -right[1]]
        });
    }
    let n = profile.len();
    (n >= 2).then(|| {
        (0..n)
            .map(|k| {
                let m = match (
                    k.checked_sub(1).and_then(|j| normals.get(j)),
                    normals.get(k),
                ) {
                    (Some(a), Some(b)) => miter(*a, *b),
                    (Some(a), None) => *a,
                    (None, Some(b)) => *b,
                    (None, None) => [0.0, 0.0],
                };
                [profile[k][0] + m[0] * t, profile[k][1] + m[1] * t]
            })
            .collect()
    })
}

impl Derived {
    /// Reads the roof `object` of `snapshot`.
    ///
    /// # Errors
    /// The [`Refusal`] that says why the roof has no body.
    pub fn of(snapshot: &Snapshot, object: &Object) -> std::result::Result<Self, Refusal> {
        let roof = RoofExtrusion::from_values(&object.values)
            .ok_or(Refusal::Malformed)?
            .on_work_plane(snapshot, &object.values);
        let level = object
            .header
            .owner
            .and_then(|s| crate::spatial::get(snapshot, s))
            .map_or(0.0, |s| crate::spatial::storey_elevation(snapshot, &s));
        let span = roof.end - roof.start;
        if !roof.revolved && (!span.is_finite() || !(MIN_SPAN..=MAX_SPAN).contains(&span)) {
            return Err(Refusal::Span);
        }
        if roof.profile.len() < 2
            || roof
                .profile
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > PROFILE_RANGE.1)
            || roof.revolved && roof.profile.iter().any(|p| p[0] < 0.0)
        {
            return Err(Refusal::Profile);
        }
        let thickness = thickness_of(snapshot, object, roof.thickness);
        let mut under = offset(&roof.profile, thickness).ok_or(Refusal::Profile)?;
        if roof.revolved {
            close_on_axis(&roof.profile, &mut under, thickness);
            if under.iter().any(|p| p[0] < 0.0) {
                return Err(Refusal::Section);
            }
        }
        let derived = Self {
            roof,
            level,
            thickness,
            under,
        };
        if Boundary::polygons(vec![derived.section()]).check().is_err() {
            return Err(Refusal::Section);
        }
        Ok(derived)
    }

    /// The closed section in `(u, z)`: the profile, then the underside back.
    #[must_use]
    pub fn section(&self) -> Vec<[f64; 2]> {
        self.roof
            .profile
            .iter()
            .chain(self.under.iter().rev())
            .copied()
            .collect()
    }

    /// The area of the section, in square meters.
    #[must_use]
    pub fn section_area(&self) -> f64 {
        signed_area(&self.section()).abs()
    }

    /// The length of the extrusion, in meters.
    #[must_use]
    pub fn span(&self) -> f64 {
        self.roof.end - self.roof.start
    }

    /// The flat sectors a revolved roof is made of: a multiple of four, more for a larger one.
    #[must_use]
    pub fn sectors(&self) -> usize {
        let far = self.roof.profile.iter().map(|p| p[0]).fold(0.0, f64::max);
        steps(far, std::f64::consts::FRAC_PI_2).clamp(6, 16) * 4
    }

    /// The number of sectors and half the angle of one.
    #[allow(clippy::cast_precision_loss, reason = "a small count")]
    fn turn(&self) -> (f64, f64) {
        let n = self.sectors() as f64;
        (n, std::f64::consts::PI / n)
    }

    /// The volume of the body: the section's area times the extrusion, or the section turned about
    /// the axis in flat sectors.
    #[must_use]
    pub fn volume(&self) -> f64 {
        if self.roof.revolved {
            // Each height of a sector is a triangle with two sides of the length `u`.
            let (n, half) = self.turn();
            let section = self.section();
            let moment: f64 = section
                .iter()
                .zip(section.iter().cycle().skip(1))
                .map(|(a, b)| (a[0] * a[0] + a[0] * b[0] + b[0] * b[0]) / 3.0 * (b[1] - a[1]))
                .sum();
            return moment.abs() * n / 2.0 * (2.0 * half).sin();
        }
        self.section_area() * self.span()
    }

    /// The area of the top surface, in square meters: the profile's length times the extrusion.
    #[must_use]
    pub fn surface_area(&self) -> f64 {
        let bands = self.roof.profile.windows(2);
        if self.roof.revolved {
            // A trapezoid for each band of each sector: its two chords and the height between.
            let (n, half) = self.turn();
            let (s, c) = half.sin_cos();
            return bands
                .map(|w| {
                    let high = ((w[1][0] - w[0][0]) * c).hypot(w[1][1] - w[0][1]);
                    n * (w[0][0] + w[1][0]) * s * high
                })
                .sum();
        }
        let length: f64 = bands
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum();
        length * self.span()
    }

    /// The point of the plane `(u, z)` at the distance `d` along the normal, in the world; `z` is
    /// relative to the level.
    #[must_use]
    pub fn world(&self, u: f64, z: f64, d: f64) -> Point3 {
        let (ax, nm) = self.roof.axes();
        Point3::new(
            self.roof.origin[0] + ax[0] * u + nm[0] * d,
            self.roof.origin[1] + ax[1] * u + nm[1] * d,
            self.level + z,
        )
    }

    /// The lowest and the highest elevation of the body.
    #[must_use]
    pub fn z_range(&self) -> (f64, f64) {
        let zs = self.section().into_iter().map(|p| self.level + p[1]);
        (
            zs.clone().fold(f64::MAX, f64::min),
            zs.fold(f64::MIN, f64::max),
        )
    }

    /// The body: the section extruded from the start to the end distance.
    ///
    /// # Errors
    /// The solid kernel's errors.
    pub fn solid(&self) -> Result<Polyhedron> {
        if self.roof.revolved {
            return self.revolved();
        }
        let section = self.section();
        let n = section.len();
        let mut vertices = Vec::with_capacity(2 * n);
        for d in [self.roof.start, self.roof.end] {
            vertices.extend(section.iter().map(|p| self.world(p[0], p[1], d)));
        }
        let at = |end: usize, k: usize| u32::try_from(end * n + k % n).unwrap_or(u32::MAX);
        let mut faces: Vec<Vec<u32>> = (0..n)
            .map(|k| vec![at(0, k), at(0, k + 1), at(1, k + 1), at(1, k)])
            .collect();
        faces.push((0..n).rev().map(|k| at(0, k)).collect());
        faces.push((0..n).map(|k| at(1, k)).collect());
        closed(&vertices, faces)
    }

    /// The point of the profile's plane `(u, z)` turned to the corner `k` of the sectors.
    fn turned(&self, u: f64, z: f64, k: usize) -> Point3 {
        let (_, half) = self.turn();
        #[allow(clippy::cast_precision_loss, reason = "a small count")]
        let angle = self.roof.direction + 2.0 * half * (k % self.sectors()) as f64;
        let (s, c) = angle.sin_cos();
        Point3::new(
            self.roof.origin[0] + c * u,
            self.roof.origin[1] + s * u,
            self.level + z,
        )
    }

    /// The section turned about the axis: a ring of points for each of its corners, one point
    /// for a corner on the axis.
    fn revolved(&self) -> Result<Polyhedron> {
        let section = self.section();
        let n = self.sectors();
        let mut vertices = Vec::with_capacity(section.len() * n);
        let mut rings = Vec::with_capacity(section.len());
        for p in &section {
            let axis = p[0] < ON_AXIS;
            rings.push((vertices.len(), axis));
            vertices.extend((0..if axis { 1 } else { n }).map(|k| self.turned(p[0], p[1], k)));
        }
        let at = |(first, axis): (usize, bool), k: usize| {
            u32::try_from(first + if axis { 0 } else { k % n }).unwrap_or(u32::MAX)
        };
        let mut faces = Vec::with_capacity(section.len() * n);
        for (a, b) in rings.iter().zip(rings.iter().cycle().skip(1)) {
            for k in 0..n {
                let mut face = vec![at(*a, k), at(*a, k + 1), at(*b, k + 1), at(*b, k)];
                face.dedup();
                if face.first() == face.last() {
                    face.pop();
                }
                // Between two corners on the axis there is no face.
                if face.len() > 2 {
                    faces.push(face);
                }
            }
        }
        closed(&vertices, faces)
    }

    /// The underside as convex pieces over the plan (a rectangle for each segment that is not
    /// vertical), each with its plane: what bounds a room under the roof. Heights are absolute.
    #[must_use]
    pub fn pieces(&self) -> Vec<Piece> {
        if self.roof.revolved {
            return self.revolved_pieces();
        }
        let (ax, _) = self.roof.axes();
        self.under
            .windows(2)
            .filter(|w| (w[1][0] - w[0][0]).abs() > 1.0e-6)
            .map(|w| {
                let corner = |u: f64, d: f64| {
                    let p = self.world(u, 0.0, d);
                    [p.x, p.y]
                };
                let mut points = vec![
                    corner(w[0][0], self.roof.start),
                    corner(w[1][0], self.roof.start),
                    corner(w[1][0], self.roof.end),
                    corner(w[0][0], self.roof.end),
                ];
                if crate::terrain::double_area(&points) < 0.0 {
                    points.reverse();
                }
                let slope = (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]);
                let at = corner(w[0][0], self.roof.start);
                Piece {
                    points,
                    plane: Plane {
                        at,
                        z: self.level + w[0][1],
                        grad: [slope * ax[0], slope * ax[1]],
                    },
                    upper: None,
                }
            })
            .collect()
    }
    /// The pieces of a revolved roof: a trapezoid (at the axis a triangle) for each band of each
    /// sector.
    fn revolved_pieces(&self) -> Vec<Piece> {
        let (_, half) = self.turn();
        let mut out = Vec::new();
        for w in self
            .under
            .windows(2)
            .filter(|w| (w[1][0] - w[0][0]).abs() > 1.0e-6)
        {
            // The slope along the middle of a sector, where the chords are square to it.
            let slope = (w[1][1] - w[0][1]) / ((w[1][0] - w[0][0]) * half.cos());
            for k in 0..self.sectors() {
                let corner = |p: [f64; 2], k: usize| {
                    let q = self.turned(p[0], 0.0, k);
                    [q.x, q.y]
                };
                let mut points = vec![corner(w[0], k), corner(w[0], k + 1)];
                if w[0][0] < ON_AXIS {
                    points.pop();
                }
                points.push(corner(w[1], k + 1));
                if w[1][0] >= ON_AXIS {
                    points.push(corner(w[1], k));
                }
                if crate::terrain::double_area(&points) < 0.0 {
                    points.reverse();
                }
                #[allow(clippy::cast_precision_loss, reason = "a small count")]
                let (s, c) = (self.roof.direction + half * (2 * k + 1) as f64).sin_cos();
                out.push(Piece {
                    points,
                    plane: Plane {
                        at: corner(w[0], k),
                        z: self.level + w[0][1],
                        grad: [slope * c, slope * s],
                    },
                    upper: None,
                });
            }
        }
        out
    }
}

/// Ends the underside `under` of a revolved `profile` on the axis where the profile ends on it:
/// the two sides of the turn meet there like two segments at a corner.
fn close_on_axis(profile: &[[f64; 2]], under: &mut [[f64; 2]], t: f64) {
    let last = profile.len().saturating_sub(1);
    for (at, next) in [(0, 1), (last, last.saturating_sub(1))] {
        let (Some(p), Some(q)) = (profile.get(at), profile.get(next)) else {
            continue;
        };
        let (du, dz) = ((q[0] - p[0]).abs(), q[1] - p[1]);
        if p[0] < ON_AXIS
            && du > ON_AXIS
            && let Some(u) = under.get_mut(at)
        {
            *u = [0.0, p[1] - t * du.hypot(dz) / du];
        }
    }
}

/// The solid of `faces`, turned inside out when it came out the wrong way round: the section may
/// run either way, and the axes may be mirrored.
fn closed(vertices: &[Point3], faces: Vec<Vec<u32>>) -> Result<Polyhedron> {
    let build = |faces: Vec<Vec<u32>>| {
        Polyhedron::new(
            vertices.to_vec(),
            faces.into_iter().map(PolyFace::new).collect(),
            &Tolerance::DEFAULT,
            &Limits::DEFAULT,
        )
    };
    let solid = build(faces.clone());
    if solid.as_ref().is_ok_and(|s| s.volume() < 0.0) || solid.is_err() {
        return build(
            faces
                .into_iter()
                .map(|f| f.into_iter().rev().collect())
                .collect(),
        );
    }
    solid
}
