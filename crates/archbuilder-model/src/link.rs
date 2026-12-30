//! A link (`archbuilder.link`): another file placed in the model as reference geometry. The
//! record keeps the file's path and the mesh read from it, so the document opens without the
//! file; a reload reads the file again. A link is drawn, picked and moved like an element and is
//! part of no quantity.
//!
//! A scan (kind [`SCAN`]) is linked by its path alone: the points stay in the file, and the mesh is
//! a thin frame around what they span.
//!
//! A mesh file (kind [`MODEL`]) keeps its coordinates as the file has them, with a color per
//! vertex; the record says how long its unit is and which axis is up.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use arc_base::math::{Matrix4, Point3, Transform3};
use arc_base::{Limits, ObjectId};
use arc_doc::{GeometryBytes, Snapshot, Value};
use arc_mesh::{Quantization, TriMesh};

use crate::cleanup::{Store, cached};
use crate::transform::Xform;
use crate::types::{self, LINK, link as field};
use crate::{spatial, view};

/// The kind of a link to a scan file.
pub const SCAN: &str = "scan";
/// The kind of a link to a map file (GeoJSON).
pub const MAP: &str = "map";
/// The kind of a link to a mesh file (OBJ, STL, glTF).
pub const MODEL: &str = "model";

/// Whether the link holds a scan.
#[must_use]
pub fn is_scan(values: &[Option<Value>]) -> bool {
    types::text(values, field::KIND) == Some(SCAN)
}

/// The longitude and latitude the coordinates of a linked map are read against.
#[must_use]
pub fn map_place(values: &[Option<Value>]) -> Option<[f64; 2]> {
    if types::text(values, field::KIND) != Some(MAP) {
        return None;
    }
    let mut parts = types::text(values, field::HASH)?.split(' ');
    let mut next = || parts.next()?.parse().ok().filter(|v: &f64| v.is_finite());
    let [at, up] = [next()?, next()?];
    // A map in meters is read against a point of its system, which is no longitude.
    (at.abs() <= 180.0 && up.abs() <= 90.0).then_some([at, up])
}

/// The hash field of a scan of `count` points whose coordinates were read against `shift`.
#[must_use]
pub fn scan_mark(count: u64, shift: [f64; 2]) -> String {
    format!("{} {} {count:x}", shift[0], shift[1])
}

/// What the scan's coordinates are read against, `[x, y]` in meters.
#[must_use]
pub fn scan_shift(values: &[Option<Value>]) -> Option<[f64; 2]> {
    let mut parts = types::text(values, field::HASH)?.split(' ');
    let mut next = || parts.next()?.parse().ok().filter(|v: &f64| v.is_finite());
    Some([next()?, next()?])
}

/// The frame of a scan from `low` to `high`: its twelve edges as thin bars, so that what lies in
/// the scan is seen and picked through it.
#[must_use]
pub fn frame(low: [f64; 3], high: [f64; 3]) -> Option<TriMesh> {
    let size = [0, 1, 2].map(|i| high[i] - low[i]);
    let half = (size[0].max(size[1]).max(size[2]) * 0.001).clamp(0.005, 0.5);
    let (mut points, mut triangles) = (Vec::new(), Vec::new());
    for along in 0..3 {
        let (a, b) = ((along + 1) % 3, (along + 2) % 3);
        for side in 0..4 {
            let mut from = low;
            from[a] = if side & 1 == 0 { low[a] } else { high[a] };
            from[b] = if side & 2 == 0 { low[b] } else { high[b] };
            let mut to = from;
            to[along] = high[along];
            let first = u32::try_from(points.len()).ok()?;
            for corner in 0..8 {
                let at = |i: usize| {
                    let bit = usize::from(i == a) * 2 + usize::from(i == b) * 4;
                    let bit = bit.max(1);
                    if corner & bit == 0 {
                        from[i] - half
                    } else {
                        to[i] + half
                    }
                };
                points.push(Point3::new(at(0), at(1), at(2)));
            }
            // Bit 1 runs along the bar, 2 and 4 across it, right-handed in that order.
            for [p, q, r, s] in [
                [0, 4, 6, 2],
                [1, 3, 7, 5],
                [0, 1, 5, 4],
                [2, 6, 7, 3],
                [0, 2, 3, 1],
                [4, 5, 7, 6],
            ] {
                triangles.push([first + p, first + q, first + r]);
                triangles.push([first + p, first + r, first + s]);
            }
        }
    }
    TriMesh::new(points, triangles, &Limits::DEFAULT).ok()
}

/// The mesh field of `mesh`, in the coordinates of its source file.
#[must_use]
pub fn mesh_value(mesh: &TriMesh) -> Option<Value> {
    let bytes = mesh.encode(&Quantization::default()).ok()?;
    Some(Value::Geometry(GeometryBytes(bytes)))
}

fn position(values: &[Option<Value>]) -> [f64; 3] {
    [field::X, field::Y, field::Z].map(|at| types::meters(values, at).unwrap_or(0.0))
}

/// The rotation about the vertical through the position, in radians.
#[must_use]
pub fn rotation(values: &[Option<Value>]) -> f64 {
    match values.get(field::ROTATION) {
        Some(Some(Value::Quantity(q))) => q.value(),
        _ => 0.0,
    }
}

/// The range of the meters one unit of a mesh file is.
pub const SCALE_RANGE: (f64, f64) = (1.0e-6, 1.0e4);

/// The meters one unit of the file is.
#[must_use]
pub fn scale(values: &[Option<Value>]) -> f64 {
    match values.get(field::SCALE) {
        Some(Some(Value::F64(k))) => *k,
        _ => 1.0,
    }
}

/// Whether the second axis of the file points up.
#[must_use]
pub fn y_up(values: &[Option<Value>]) -> bool {
    matches!(values.get(field::Y_UP), Some(Some(Value::Bool(true))))
}

/// The parts of `mesh` by the color of their triangles (red, green, blue and alpha), `None` for a
/// mesh without colors, which is one part. The colors of a mesh file are few: one per material.
#[must_use]
pub fn by_color(mesh: &TriMesh) -> Vec<(Option<[f32; 4]>, TriMesh)> {
    let Some(colors) = mesh.colors() else {
        return vec![(None, mesh.clone())];
    };
    type Part = (Vec<Point3>, Vec<[u32; 3]>, HashMap<u32, u32>);
    let mut parts: Vec<([f32; 4], Part)> = Vec::new();
    let mut at: HashMap<[u32; 4], usize> = HashMap::new();
    let color_of = |t: &[u32; 3]| colors.get(t[0] as usize).copied().unwrap_or([0.7; 4]);
    for t in mesh.triangles() {
        let color = color_of(t);
        let place = *at.entry(color.map(f32::to_bits)).or_insert_with(|| {
            parts.push((color, Part::default()));
            parts.len() - 1
        });
        let Some((_, (points, triangles, known))) = parts.get_mut(place) else {
            continue;
        };
        triangles.push(t.map(|i| {
            *known.entry(i).or_insert_with(|| {
                points.extend(mesh.positions().get(i as usize));
                u32::try_from(points.len() - 1).unwrap_or(0)
            })
        }));
    }
    parts
        .into_iter()
        .filter_map(|(color, (points, triangles, _))| {
            let part = TriMesh::new(points, triangles, &Limits::DEFAULT).ok()?;
            Some((Some(color), part))
        })
        .collect()
}

/// Where the link places its file.
#[must_use]
pub fn placement(values: &[Option<Value>]) -> Transform3 {
    let (s, c) = rotation(values).sin_cos();
    let [x, y, z] = position(values);
    let k = scale(values);
    let mut m = Matrix4::identity();
    m[(0, 0)] = c * k;
    m[(1, 0)] = s * k;
    // The second axis of the file goes to the north, or up, and then the third to the south.
    let (north, up, sign) = if y_up(values) { (2, 1, -k) } else { (1, 2, k) };
    m[(1, 1)] = 0.0;
    m[(2, 2)] = 0.0;
    m[(0, north)] = -s * sign;
    m[(1, north)] = c * sign;
    m[(2, up)] = k;
    m[(0, 3)] = x;
    m[(1, 3)] = y;
    m[(2, 3)] = z;
    Transform3::from_matrix_unchecked(m)
}

/// The linked mesh where the link places it, in project coordinates.
#[must_use]
pub fn placed(values: &[Option<Value>]) -> Option<TriMesh> {
    let Some(Some(Value::Geometry(bytes))) = values.get(field::MESH) else {
        return None;
    };
    let mesh = TriMesh::decode(&bytes.0, &Limits::DEFAULT).ok()?;
    mesh.transformed(&placement(values)).ok()
}

/// The lowest and highest corner of the placed mesh.
#[must_use]
pub fn bounds(values: &[Option<Value>]) -> Option<([f64; 3], [f64; 3])> {
    let mesh = placed(values)?;
    let mut points = mesh.positions().iter().map(|p| [p.x, p.y, p.z]);
    let first = points.next()?;
    Some(points.fold((first, first), |(lo, hi), p| {
        (
            [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])],
            [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])],
        )
    }))
}

/// The record `values` moved in plan by `xf`: the position and heading change, the mesh stays.
/// `None` for a mirror.
#[must_use]
pub fn moved(values: &[Option<Value>], xf: &Xform) -> Option<Vec<Option<Value>>> {
    if matches!(xf, Xform::Mirror { .. }) {
        return None;
    }
    let [x, y, _] = position(values);
    let to = xf.point([x, y]);
    let turned = xf.point([x + rotation(values).cos(), y + rotation(values).sin()]);
    let mut out = values.to_vec();
    *out.get_mut(field::X)? = Some(types::length(to[0]));
    *out.get_mut(field::Y)? = Some(types::length(to[1]));
    *out.get_mut(field::ROTATION)? = Some(angle((turned[1] - to[1]).atan2(turned[0] - to[0])));
    Some(out)
}

/// An angle field of `radians`.
#[must_use]
pub fn angle(radians: f64) -> Value {
    Value::Quantity(arc_base::Quantity::new(radians, arc_base::Dimension::ANGLE))
}

/// How far below the level of a storey the edges of a link still attract, in meters.
const BELOW: f64 = 0.3;
/// The cosine of the angle from which two faces meet in an edge (about 20 degrees).
const SHARP: f64 = 0.94;
/// The shortest line of a link that attracts, in meters.
const SHORTEST: f64 = 0.01;
/// The size of the cells two corners of a mesh are the same in, in meters.
const WELD: f64 = 1.0e-4;

type Line = [[f64; 2]; 2];

static LINES: Store<Vec<Line>> = Mutex::new(Vec::new());

/// The lines of the links of `snapshot` within `reach` of `at`, at most `max`: what the pointer
/// snaps to on the storey whose level is at `level`. `unseen` (sorted) names what the view does
/// not show. The points of a scan are not among them.
#[must_use]
pub fn segments_near(
    snapshot: &Snapshot,
    level: f64,
    unseen: &[ObjectId],
    (at, reach): ([f64; 2], f64),
    max: usize,
) -> Vec<Line> {
    let mut out = Vec::new();
    for object in spatial::objects(snapshot, LINK) {
        if unseen.binary_search(&object.id).is_ok() || is_scan(&object.values) {
            continue;
        }
        let deps = vec![Arc::clone(&object)];
        let all = cached(&LINES, object.id, level.to_bits(), deps, || {
            placed(&object.values).map_or_else(Vec::new, |mesh| plan_lines(&mesh, level))
        });
        let close = |s: &&Line| {
            (0..2).all(|i| {
                s[0][i].min(s[1][i]) - reach <= at[i] && at[i] <= s[0][i].max(s[1][i]) + reach
            })
        };
        let left = max.saturating_sub(out.len());
        out.extend(all.iter().filter(close).take(left).copied());
    }
    out
}

/// The lines of `mesh` in the plan of the level at `level`: where the cut of a plan goes through
/// it, and its edges between the level and the cut.
fn plan_lines(mesh: &TriMesh, level: f64) -> Vec<Line> {
    let cut = level + view::DEFAULT_CUT;
    let points = mesh.positions();
    let mut out = Vec::new();
    let mut keep = |a: [f64; 2], b: [f64; 2]| {
        if (a[0] - b[0]).hypot(a[1] - b[1]) >= SHORTEST {
            out.push([a, b]);
        }
    };
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a cast of a float saturates"
    )]
    let place = |p: Point3| [p.x, p.y, p.z].map(|v| (v / WELD).round() as i64);
    // An edge by its two corners, with the normals of the faces that meet in it.
    let mut edges: HashMap<[[i64; 3]; 2], (Line, Vec<arc_base::math::Vector3>)> = HashMap::new();
    for t in mesh.triangles() {
        let corner = |i: usize| points.get(t[i] as usize).copied();
        let (Some(a), Some(b), Some(c)) = (corner(0), corner(1), corner(2)) else {
            continue;
        };
        let sides = [(a, b), (b, c), (c, a)];
        let through: Vec<[f64; 2]> = sides
            .iter()
            .filter(|(p, q)| (p.z > cut) != (q.z > cut))
            .map(|(p, q)| {
                let t = (cut - p.z) / (q.z - p.z);
                [p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t]
            })
            .collect();
        if let [from, to] = through[..] {
            keep(from, to);
        }
        let Some(normal) = (b - a).cross(&(c - a)).try_normalize(1.0e-12) else {
            continue;
        };
        for (p, q) in sides {
            if p.z.min(q.z) < level - BELOW || p.z.max(q.z) > cut {
                continue;
            }
            let mut key = [place(p), place(q)];
            key.sort_unstable();
            edges
                .entry(key)
                .or_insert_with(|| ([[p.x, p.y], [q.x, q.y]], Vec::new()))
                .1
                .push(normal);
        }
    }
    for (line, normals) in edges.into_values() {
        // Two faces in one plane have no edge between them.
        if !matches!(normals[..], [a, b] if a.dot(&b).abs() > SHARP) {
            keep(line[0], line[1]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn a_box_has_its_outline_in_the_plan_and_no_diagonals() {
        let mesh = |low: [f64; 3], high: [f64; 3]| {
            let points = (0..8)
                .map(|i| {
                    let at = |k: usize| if i >> k & 1 == 0 { low[k] } else { high[k] };
                    Point3::new(at(0), at(1), at(2))
                })
                .collect();
            let faces = [
                [0, 2, 3, 1],
                [4, 5, 7, 6],
                [0, 1, 5, 4],
                [2, 6, 7, 3],
                [0, 4, 6, 2],
                [1, 3, 7, 5],
            ];
            let triangles = faces
                .iter()
                .flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]])
                .collect();
            TriMesh::new(points, triangles, &Limits::DEFAULT).unwrap()
        };
        let along = |lines: &[Line]| {
            lines
                .iter()
                .all(|[a, b]| (a[0] - b[0]).abs() < 1e-9 || (a[1] - b[1]).abs() < 1e-9)
        };
        // A wall goes through the cut; its lower edges lie on the level.
        let tall = plan_lines(&mesh([1.0, 2.0, 0.0], [5.0, 2.2, 3.0]), 0.0);
        assert!(along(&tall), "{tall:?}");
        assert!(tall.iter().any(|l| l.contains(&[1.0, 2.0])));
        assert!(tall.iter().any(|l| l.contains(&[5.0, 2.2])));
        // A table under the cut has edges only; one storey up there is nothing of it.
        let low = plan_lines(&mesh([0.0, 0.0, 0.0], [1.0, 1.0, 0.7]), 0.0);
        assert_eq!(low.len(), 8, "{low:?}");
        assert!(along(&low));
        assert!(plan_lines(&mesh([0.0, 0.0, 0.0], [1.0, 1.0, 0.7]), 3.0).is_empty());
    }
}
