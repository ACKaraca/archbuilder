//! Solids taken out of and joined to each other: the arrangement of their surfaces as triangles
//! ([`arc_mesh::boolean`]), whose flat pieces become the faces of a solid again. A face keeps the
//! role of the face it is a part of.

use std::collections::{BTreeMap, HashMap};

use arc_base::math::{Point3, Vector3};
use arc_base::{Limits, Result, Tolerance};
use arc_geom::{FaceTag, PolyFace, Polyhedron};
use arc_mesh::TriMesh;
use arc_mesh::boolean::{BooleanOp, boolean};

/// How far a corner may lie off the plane of a face it belongs to, in meters.
const FLAT: f64 = 1.0e-7;

/// `a` with `b` joined to it or taken out of it; `None` when nothing is left.
///
/// # Errors
/// The errors of the arrangement and of the solid.
pub(super) fn combined(
    a: &Polyhedron,
    b: &Polyhedron,
    op: BooleanOp,
) -> Result<Option<Polyhedron>> {
    let (tolerance, limits) = (Tolerance::DEFAULT, Limits::DEFAULT);
    let mesh = |s: &Polyhedron| TriMesh::from_polyhedron(s, &tolerance, &limits);
    let result = boolean(&mesh(a)?, &mesh(b)?, op, &tolerance, &limits)?;
    if result.triangle_count() == 0 {
        return Ok(None);
    }
    solid(&result, &[a, b]).map(Some)
}

/// The plane of a face or a triangle: its normal and how far it lies from the origin.
type Plane = (Vector3, f64);

fn plane(points: &[Point3], t: [u32; 3]) -> Option<Plane> {
    let [a, b, c] = t.map(|i| points[i as usize]);
    let normal = (b - a).cross(&(c - a));
    let length = normal.norm();
    (length > 1.0e-16).then(|| {
        let n = normal / length;
        (n, n.dot(&a.coords))
    })
}

/// The solid of the closed `mesh`: its flat pieces as faces with the roles of `sources`, or its
/// triangles where they do not go together.
fn solid(mesh: &TriMesh, sources: &[&Polyhedron]) -> Result<Polyhedron> {
    let (tolerance, limits) = (Tolerance::DEFAULT, Limits::DEFAULT);
    let points = mesh.positions();
    let planes: Vec<Option<Plane>> = mesh.triangles().iter().map(|t| plane(points, *t)).collect();
    let known: Vec<(Plane, FaceTag)> = sources
        .iter()
        .enumerate()
        .flat_map(|(k, s)| {
            (0..s.faces().len()).filter_map(move |i| {
                let n = s.face_normal(i)?;
                let tag = s.face_tag(i)?;
                let first = *s.faces().get(i)?.outer.first()?;
                let at = s.vertices().get(usize::try_from(first).ok()?)?;
                // The faces of what is taken out look the other way in the result.
                let n = if k == 0 { n } else { -n };
                Some(((n, n.dot(&at.coords)), tag))
            })
        })
        .collect();
    let tag_of = |p: &Option<Plane>| -> FaceTag {
        let Some((n, d)) = p else {
            return FaceTag::Untagged;
        };
        known
            .iter()
            .find(|((m, e), _)| m.dot(n) > 1.0 - 1.0e-9 && (d - e).abs() < 1.0e-5)
            .map_or(FaceTag::Untagged, |(_, tag)| *tag)
    };
    if let Some(faces) = faces(mesh, &planes, &tag_of)
        && let Ok(made) = packed(points, faces, &tolerance, &limits)
    {
        return Ok(made);
    }
    let triangles = mesh
        .triangles()
        .iter()
        .zip(&planes)
        .map(|(t, p)| PolyFace::new(t.to_vec()).with_tag(tag_of(p)))
        .collect();
    packed(points, triangles, &tolerance, &limits)
}

/// The solid of `faces` with only the corners they use.
fn packed(
    points: &[Point3],
    mut faces: Vec<PolyFace>,
    tolerance: &Tolerance,
    limits: &Limits,
) -> Result<Polyhedron> {
    let mut used: HashMap<u32, u32> = HashMap::new();
    let mut vertices = Vec::new();
    for face in &mut faces {
        for v in face.outer.iter_mut().chain(face.holes.iter_mut().flatten()) {
            *v = *used.entry(*v).or_insert_with(|| {
                vertices.push(points[*v as usize]);
                u32::try_from(vertices.len() - 1).unwrap_or(u32::MAX)
            });
        }
    }
    Polyhedron::new(vertices, faces, tolerance, limits)
}

/// The flat pieces of the mesh, each with its holes; `None` where a piece has no clear outline.
fn faces(
    mesh: &TriMesh,
    planes: &[Option<Plane>],
    tag_of: &dyn Fn(&Option<Plane>) -> FaceTag,
) -> Option<Vec<PolyFace>> {
    let points = mesh.positions();
    let triangles = mesh.triangles();
    let mut beside: HashMap<(u32, u32), usize> = HashMap::with_capacity(triangles.len() * 3);
    for (k, t) in triangles.iter().enumerate() {
        for i in 0..3 {
            // An edge that four triangles share does not say which are beside each other.
            if beside.insert((t[i], t[(i + 1) % 3]), k).is_some() {
                return None;
            }
        }
    }
    let mut taken = vec![false; triangles.len()];
    let mut out = Vec::new();
    // The largest first: a sliver does not say well how it lies.
    let mut order: Vec<usize> = (0..triangles.len()).collect();
    let area = |k: &usize| {
        let [a, b, c] = triangles[*k].map(|i| points[i as usize]);
        (b - a).cross(&(c - a)).norm()
    };
    order.sort_by(|x, y| area(y).total_cmp(&area(x)));
    for seed in order {
        if taken[seed] {
            continue;
        }
        let own = planes[seed];
        let (normal, d) = own?;
        let mut piece = vec![seed];
        taken[seed] = true;
        let mut at = 0;
        while let Some(k) = piece.get(at).copied() {
            at += 1;
            let t = triangles[k];
            for i in 0..3 {
                let Some(&next) = beside.get(&(t[(i + 1) % 3], t[i])) else {
                    continue;
                };
                let lies = triangles[next]
                    .iter()
                    .all(|v| (normal.dot(&points[*v as usize].coords) - d).abs() < FLAT)
                    && planes[next].is_none_or(|(n, _)| n.dot(&normal) > 0.5);
                if !taken[next] && lies {
                    taken[next] = true;
                    piece.push(next);
                }
            }
        }
        out.push(outlined(points, triangles, &piece, normal, tag_of(&own))?);
    }
    Some(out)
}

/// The face the triangles `piece` make together.
fn outlined(
    points: &[Point3],
    triangles: &[[u32; 3]],
    piece: &[usize],
    normal: Vector3,
    tag: FaceTag,
) -> Option<PolyFace> {
    let mut edges: BTreeMap<u32, u32> = BTreeMap::new();
    let mut inner: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
    for k in piece {
        let t = triangles[*k];
        inner.extend((0..3).map(|i| (t[i], t[(i + 1) % 3])));
    }
    for (a, b) in &inner {
        // An edge walked both ways is inside; a corner left twice has no clear next one.
        if !inner.contains(&(*b, *a)) && edges.insert(*a, *b).is_some() {
            return None;
        }
    }
    let mut loops: Vec<(f64, Vec<u32>)> = Vec::new();
    while let Some((start, mut at)) = edges.pop_first() {
        let mut ring = vec![start];
        while at != start {
            ring.push(at);
            at = edges.remove(&at)?;
        }
        let first = points[ring[0] as usize];
        let area: Vector3 = ring
            .windows(2)
            .map(|w| (points[w[0] as usize] - first).cross(&(points[w[1] as usize] - first)))
            .sum();
        loops.push((area.dot(&normal), ring));
    }
    let outer = loops.iter().position(|(a, _)| *a > 0.0)?;
    let (_, outer) = loops.swap_remove(outer);
    if loops.iter().any(|(a, _)| *a > 0.0) {
        return None;
    }
    Some(PolyFace {
        outer,
        holes: loops.into_iter().map(|(_, l)| l).collect(),
        tag,
    })
}

/// The outlines of the flat face the triangle `at` of `mesh` belongs to, and the face's normal.
/// Corners at the same place are one, as the meshes that are drawn have them once for each face.
pub(super) fn face_of(mesh: &TriMesh, at: usize) -> Option<(Vec<Vec<[f64; 3]>>, Vector3)> {
    /// Corners nearer than this are one, in meters.
    const SAME: f64 = 1.0e-5;
    let mut places: HashMap<[i64; 3], u32> = HashMap::new();
    let mut points: Vec<Point3> = Vec::new();
    let mut one = |p: &Point3| -> u32 {
        #[expect(clippy::cast_possible_truncation, reason = "a cell of the project")]
        let cell = [p.x, p.y, p.z].map(|v| (v / SAME).round() as i64);
        *places.entry(cell).or_insert_with(|| {
            points.push(*p);
            u32::try_from(points.len() - 1).unwrap_or(u32::MAX)
        })
    };
    let all: Vec<[u32; 3]> = mesh
        .triangles()
        .iter()
        .map(|t| t.map(|v| mesh.positions().get(v as usize).map_or(0, &mut one)))
        .collect();
    let (normal, d) = plane(&points, *all.get(at)?)?;
    let flat: Vec<usize> = (0..all.len())
        .filter(|k| {
            all[*k]
                .iter()
                .all(|v| (normal.dot(&points[*v as usize].coords) - d).abs() < 10.0 * SAME)
                && plane(&points, all[*k]).is_some_and(|(n, _)| n.dot(&normal) > 0.999)
        })
        .collect();
    // Of the triangles in the plane those that hang together with the one that is meant.
    let mut piece = vec![at];
    let mut next = 0;
    while let Some(k) = piece.get(next).copied() {
        next += 1;
        for other in &flat {
            let shared = all[*other].iter().filter(|v| all[k].contains(v)).count();
            if shared >= 2 && !piece.contains(other) {
                piece.push(*other);
            }
        }
    }
    let face = outlined(&points, &all, &piece, normal, FaceTag::Untagged)?;
    let loops = face
        .loops()
        .map(|l| {
            l.iter()
                .map(|v| {
                    let p = points[*v as usize];
                    [p.x, p.y, p.z]
                })
                .collect()
        })
        .collect();
    Some((loops, normal))
}
