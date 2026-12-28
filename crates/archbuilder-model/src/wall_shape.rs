//! The solids of the shapes a wall can take beyond the plain prism: leaning (slanted or tapered)
//! layers, a sketched elevation profile, and bands on a face. Nothing here is stored; every
//! solid derives from the wall record, its type's layers and the openings it hosts.
//!
//! - **Leaning.** A layer polygon at the base is moved sideways at each height by
//!   [`Wall::lean_shift`]: the faces lean by their own angles and the layers between follow in
//!   proportion, so a slant (equal angles) keeps the thickness and a taper changes it. Every side
//!   of the result is planar. Joined ends keep their vertical cut at the base and lean with the
//!   faces; an arc wall does not lean.
//! - **Profile.** The profile is extruded across each layer. Ends stay square: a wall with a
//!   profile has no cleaning of its joins, and no cut by slabs or roofs.
//! - **Bands.** A projecting band is united with the layer polygon it stands on over the heights
//!   it covers; a recessed band is cut out of the layers it meets. Both stop at doors and
//!   windows in the cut solids. Where the wall is joined, a projecting band goes on to the face, or
//!   to the band at the same height, of the wall that is next on its side of the corner.

use arc_base::math::Point3;
use arc_base::{Limits, ObjectId, Result, Tolerance};
use arc_doc::Snapshot;
use arc_geom::{FaceTag, PolyFace, Polyhedron};

use crate::cleanup::StoreyLayers;
use crate::insert::Insert;
use crate::join::{self, JOIN_TOLERANCE, Ray, STOP_LIMIT};
use crate::layered::Spec;
use crate::spatial;
use crate::wall::{Band, BandFace, JoinStyle, Profile, Wall};

type P = [f64; 2];

/// One solid of a shaped wall: the layer it belongs to (the layer of the face for a band), whether
/// that layer is in the core, whether it is a finish, and the solid.
pub struct Shaped {
    /// The layer, by index in the wall type's layers.
    pub layer: usize,
    /// Whether the layer is in the core.
    pub core: bool,
    /// Whether the layer is a finish.
    pub finish: bool,
    /// A part number, for the key of the piece.
    pub part: usize,
    /// The solid.
    pub solid: Polyhedron,
}

/// The prism over the polygon `points` of a leaning `wall` between the heights `z0` and `z1`
/// (elevations; `base` is the elevation of the wall's base): each corner moved sideways by
/// [`Wall::lean_shift`] at its height.
///
/// # Errors
/// The solid kernel's errors for a polygon that makes no solid.
pub fn leaning_prism(wall: &Wall, points: &[P], z0: f64, z1: f64, base: f64) -> Result<Polyhedron> {
    let mut pts: Vec<P> = points.to_vec();
    if crate::floor::signed_area(&pts) < 0.0 {
        pts.reverse();
    }
    let length = wall.length().max(f64::MIN_POSITIVE);
    let (ux, uy) = (
        (wall.end[0] - wall.start[0]) / length,
        (wall.end[1] - wall.start[1]) / length,
    );
    let (nx, ny) = (-uy, ux);
    let at = |p: P, z: f64| {
        let across = (p[0] - wall.start[0]) * nx + (p[1] - wall.start[1]) * ny;
        let s = wall.lean_shift(across, z - base);
        Point3::new(p[0] + nx * s, p[1] + ny * s, z)
    };
    let n = u32::try_from(pts.len())
        .map_err(|_| arc_base::Error::new(arc_geom::error::codes::SOLID_LIMIT_EXCEEDED))?;
    let mut vertices: Vec<Point3> = pts.iter().map(|p| at(*p, z0)).collect();
    vertices.extend(pts.iter().map(|p| at(*p, z1)));
    let mut faces = vec![
        PolyFace::new((0..n).rev().collect()).with_tag(FaceTag::Bottom),
        PolyFace::new((n..2 * n).collect()).with_tag(FaceTag::Top),
    ];
    for k in 0..n {
        let next = (k + 1) % n;
        faces.push(
            PolyFace::new(vec![k, next, next + n, k + n]).with_tag(FaceTag::Side {
                loop_index: 0,
                curve: k,
                facet: 0,
            }),
        );
    }
    Polyhedron::new(vertices, faces, &Tolerance::DEFAULT, &Limits::DEFAULT)
}

/// The layers of a wall with a profile: for each layer of `spec` with a thickness the profile
/// extruded across it, with the openings `inserts` cut when `cut_openings`.
///
/// # Errors
/// The solid kernel's errors.
pub fn profile_solids(
    wall: &Wall,
    profile: &Profile,
    level: f64,
    spec: &Spec,
    inserts: &[Insert],
    cut_openings: bool,
) -> Result<Vec<Shaped>> {
    let (_, high) = wall.extent();
    let mut at = high;
    let mut out = Vec::new();
    for (k, layer) in spec.layers.iter().enumerate() {
        if layer.thickness <= 1.0e-9 {
            continue;
        }
        let (from, to) = (at - layer.thickness, at);
        at = from;
        let mut solid = profile.solid(wall, level, (from, to))?;
        if cut_openings {
            solid = crate::insert::cut(wall, level, solid, inserts)?;
        }
        out.push(Shaped {
            layer: k,
            core: layer.core,
            finish: layer.function == crate::element_type::Function::Finish,
            part: 0,
            solid,
        });
    }
    Ok(out)
}

/// The plan rectangle `[a, b]` along the baseline and `[v0, v1]` across it of a straight wall.
pub(crate) fn rect(wall: &Wall, a: f64, b: f64, v0: f64, v1: f64) -> Vec<P> {
    let l = wall.chord().max(f64::MIN_POSITIVE);
    let u = [
        (wall.end[0] - wall.start[0]) / l,
        (wall.end[1] - wall.start[1]) / l,
    ];
    let at = |x: f64, y: f64| {
        [
            wall.start[0] + u[0] * x - u[1] * y,
            wall.start[1] + u[1] * x + u[0] * y,
        ]
    };
    vec![at(a, v0), at(b, v0), at(b, v1), at(a, v1)]
}

/// The rectangles `(along, height)` left of `whole` when `holes` are taken out of it.
fn rects_minus(
    whole: (f64, f64, f64, f64),
    holes: &[(f64, f64, f64, f64)],
) -> Vec<(f64, f64, f64, f64)> {
    let mut pieces = vec![whole];
    for h in holes {
        let mut next = Vec::new();
        for (a0, a1, z0, z1) in pieces {
            if h.1 <= a0 || h.0 >= a1 || h.3 <= z0 || h.2 >= z1 {
                next.push((a0, a1, z0, z1));
                continue;
            }
            if h.0 > a0 {
                next.push((a0, h.0, z0, z1));
            }
            if h.1 < a1 {
                next.push((h.1, a1, z0, z1));
            }
            let (m0, m1) = (a0.max(h.0), a1.min(h.1));
            if h.2 > z0 {
                next.push((m0, m1, z0, h.2));
            }
            if h.3 < z1 {
                next.push((m0, m1, h.3, z1));
            }
        }
        pieces = next;
    }
    pieces
        .into_iter()
        .filter(|r| r.1 - r.0 > 1.0e-6 && r.3 - r.2 > 1.0e-6)
        .collect()
}

/// A wall that meets the end of a wall with bands, seen from that end.
pub(crate) struct Neighbor {
    ray: Ray,
    /// The heights it covers, above the base of the wall with the bands.
    range: (f64, f64),
    /// Its projecting horizontal bands: the face, the heights and the depth.
    bands: Vec<(BandFace, (f64, f64), f64)>,
}

/// The walls that meet `wall` at its start and at its end; none when no band of it projects
/// along the wall, or where the end is not joined.
pub(crate) fn meets(
    snapshot: &Snapshot,
    layers: &StoreyLayers,
    id: ObjectId,
    wall: &Wall,
    bands: &[Band],
) -> [Vec<Neighbor>; 2] {
    if !bands.iter().any(|b| b.depth > 0.0 && !b.vertical) {
        return [Vec::new(), Vec::new()];
    }
    let near =
        |p: P, q: P| (p[0] - q[0]).abs() <= JOIN_TOLERANCE && (p[1] - q[1]).abs() <= JOIN_TOLERANCE;
    let neighbor = |k: usize, at_end: bool| -> Option<Neighbor> {
        let ray = Ray::new(&layers.walls, k, at_end)?;
        let object = spatial::get(snapshot, layers.ids[k])?;
        let other = Wall::of(snapshot, &object)?;
        let up = other.base_offset - wall.base_offset;
        let bands = if other.is_arc() || other.leans() {
            Vec::new()
        } else {
            Band::of(&object.values)
                .into_iter()
                .filter(|b| b.depth > 0.0 && !b.vertical && b.fits(other.height))
                .map(|b| {
                    let (from, to) = b.range(other.height);
                    (b.face, (from + up, to + up), b.depth)
                })
                .collect()
        };
        Some(Neighbor {
            ray,
            range: (up, up + other.height),
            bands,
        })
    };
    [(wall.start, wall.start_join), (wall.end, wall.end_join)].map(|(p, style)| {
        let mut found = Vec::new();
        if style == JoinStyle::Disallowed {
            return found;
        }
        for (k, other) in layers.walls.iter().enumerate() {
            if layers.ids[k] == id {
                continue;
            }
            let ends = [
                (near(p, other.start), other.start_join),
                (near(p, other.end), other.end_join),
            ];
            if ends.iter().any(|e| e.0) {
                for (at_end, (here, style)) in [false, true].into_iter().zip(ends) {
                    if here && style != JoinStyle::Disallowed {
                        found.extend(neighbor(k, at_end));
                    }
                }
            } else if join::segment_distance(p, other.start, other.end) <= JOIN_TOLERANCE {
                // A wall that runs through is there on both sides of the end.
                found.extend([false, true].into_iter().filter_map(|e| neighbor(k, e)));
            }
        }
        found
    })
}

/// Where the lines at the offsets `face` and `outer` (along the left normal of `own`, the side of
/// `left`) of a band over the heights `z` end at a corner: at the face, or at the band at the
/// same height, of the next wall on that side. `None` where the band ends square.
fn band_end(
    own: &Ray,
    left: bool,
    (face, outer): (f64, f64),
    z: (f64, f64),
    near: &[Neighbor],
) -> Option<[P; 2]> {
    let eps = 1.0e-6;
    // Grows with the angle from `own` counterclockwise to the other wall.
    let turn = |n: &Neighbor| {
        let (c, d) = (
            join::cross(own.dir, n.ray.dir),
            join::dot(own.dir, n.ray.dir),
        );
        let t = if c >= 0.0 { 1.0 - d } else { 3.0 + d };
        if left { t } else { -t }
    };
    let next = near
        .iter()
        .filter(|n| n.range.0 <= z.0 + eps && n.range.1 >= z.1 - eps)
        .min_by(|a, b| turn(a).total_cmp(&turn(b)))?;
    // The side that looks at a left face is the right one of the next wall, and the other way.
    let r = &next.ray;
    let side = if left == r.at_end {
        BandFace::Exterior
    } else {
        BandFace::Interior
    };
    let depth = next
        .bands
        .iter()
        .filter(|(f, range, _)| *f == side && range.0 <= z.0 + eps && range.1 >= z.1 - eps)
        .map(|(_, _, depth)| *depth)
        .fold(0.0, f64::max);
    let (at, beyond) = if left {
        (r.lo, r.lo - depth)
    } else {
        (r.hi, r.hi + depth)
    };
    let points = [
        own.face(face).hit(r.face(at))?,
        own.face(outer).hit(r.face(beyond))?,
    ];
    let past = STOP_LIMIT * (own.thickness + r.thickness + (outer - face).abs() + depth);
    own.fits(points, past).then_some(points)
}

/// The plan polygons of the projecting bands of `wall` over the heights `z` above its base, each
/// with the face it stands on: the strip of a horizontal band that covers the whole stretch, or
/// of a vertical band, less the stretches where an opening in `gaps` (distances along the
/// baseline) lies. A band stops at doors and windows, and closes the corners with the walls of
/// `meets`.
#[must_use]
pub(crate) fn band_rects(
    wall: &Wall,
    bands: &[Band],
    (a, b): (f64, f64),
    gaps: &[(f64, f64)],
    meets: &[Vec<Neighbor>; 2],
) -> Vec<(BandFace, Vec<P>)> {
    let (low, high) = wall.extent();
    let length = wall.length();
    let walls = std::slice::from_ref(wall);
    let rays = [false, true].map(|at_end| Ray::new(walls, 0, at_end));
    let mut out = Vec::new();
    for band in bands.iter().filter(|band| band.depth > 0.0) {
        let along = if band.vertical {
            band.range(length)
        } else {
            let (s0, s1) = band.range(wall.height);
            if !(s0 <= a + 1.0e-9 && s1 >= b - 1.0e-9) {
                continue;
            }
            (0.0, length)
        };
        let exterior = band.face == BandFace::Exterior;
        let (face, outer) = if exterior {
            (high, high + band.depth)
        } else {
            (low, low - band.depth)
        };
        let holes: Vec<(f64, f64, f64, f64)> = gaps.iter().map(|g| (g.0, g.1, 0.0, 1.0)).collect();
        for (x0, x1, _, _) in rects_minus((along.0, along.1, 0.0, 1.0), &holes) {
            // The corners at the start on the face, at the end on the face, and out of it.
            let mut strip = rect(wall, x0, x1, face, outer);
            if !band.vertical {
                if x0 <= 0.0
                    && let Some(own) = &rays[0]
                    && let Some([p, q]) = band_end(own, exterior, (face, outer), (a, b), &meets[0])
                {
                    strip[0] = p;
                    strip[3] = q;
                }
                if x1 >= length
                    && let Some(own) = &rays[1]
                    && let Some([p, q]) =
                        band_end(own, !exterior, (-face, -outer), (a, b), &meets[1])
                {
                    strip[1] = p;
                    strip[2] = q;
                }
            }
            if !exterior {
                strip.reverse();
            }
            out.push((band.face, strip));
        }
    }
    out
}

/// The plan rectangles that the recessed bands of `wall` cut out of its layers over the heights
/// from `a` to `b` above the base: for a horizontal band covering the whole stretch, the strip
/// along the wall; for a vertical one, the strip over its width. The strip is as deep as the
/// band and reaches past the face.
#[must_use]
pub fn recess_cuts(wall: &Wall, bands: &[Band], a: f64, b: f64) -> Vec<Vec<P>> {
    let (low, high) = wall.extent();
    let length = wall.length();
    let pad = 1.0;
    bands
        .iter()
        .filter(|band| band.depth < 0.0)
        .filter_map(|band| {
            let d = -band.depth;
            let (v0, v1) = match band.face {
                BandFace::Exterior => (high - d, high + pad),
                BandFace::Interior => (low - pad, low + d),
            };
            if band.vertical {
                let (s0, s1) = band.range(length);
                Some(rect(wall, s0, s1, v0, v1))
            } else {
                let (s0, s1) = band.range(wall.height);
                (s0 <= a + 1.0e-9 && s1 >= b - 1.0e-9)
                    .then(|| rect(wall, -pad, length + pad, v0, v1))
            }
        })
        .collect()
}
