//! The face of an element under a ray, for setting a work plane by picking it.

use arc_base::ObjectId;
use arc_doc::{Snapshot, Value};
use arc_geom::Polyhedron;

use crate::datum::{self, FaceSide};
use crate::{spatial, types};

/// A face that was hit.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceHit {
    /// The element it belongs to.
    pub element: ObjectId,
    /// Its outer outline.
    pub outline: Vec<[f64; 3]>,
    /// Its outward unit normal.
    pub normal: [f64; 3],
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Whether `p`, on the plane of `ring`, lies inside it: the ring is projected along the axis the
/// normal is closest to.
fn inside(ring: &[[f64; 3]], normal: [f64; 3], p: [f64; 3]) -> bool {
    let n = normal.map(f64::abs);
    let (i, j) = if n[2] >= n[0] && n[2] >= n[1] {
        (0, 1)
    } else if n[0] >= n[1] {
        (1, 2)
    } else {
        (0, 2)
    };
    let mut odd = false;
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        if (a[j] > p[j]) != (b[j] > p[j])
            && p[i] < a[i] + (p[j] - a[j]) / (b[j] - a[j]) * (b[i] - a[i])
        {
            odd = !odd;
        }
    }
    odd
}

/// The nearest face of `solids` that the ray from `origin` along `direction` meets from outside.
#[must_use]
pub fn ray_face<'a>(
    solids: impl IntoIterator<Item = &'a (ObjectId, Polyhedron)>,
    origin: [f64; 3],
    direction: [f64; 3],
) -> Option<FaceHit> {
    let mut best: Option<(f64, FaceHit)> = None;
    for (element, solid) in solids {
        for (index, face) in solid.faces().iter().enumerate() {
            let Some(normal) = solid.face_normal(index) else {
                continue;
            };
            let normal = [normal.x, normal.y, normal.z];
            let along = dot(normal, direction);
            if along > -1.0e-9 {
                continue;
            }
            let rings: Vec<Vec<[f64; 3]>> = face
                .loops()
                .map(|ring| {
                    ring.iter()
                        .filter_map(|v| solid.vertices().get(*v as usize))
                        .map(|p| [p.x, p.y, p.z])
                        .collect()
                })
                .collect();
            let Some(first) = rings.first().and_then(|r| r.first()) else {
                continue;
            };
            let t = dot(sub(*first, origin), normal) / along;
            if t < 0.0 || best.as_ref().is_some_and(|b| b.0 <= t) {
                continue;
            }
            let p = [0, 1, 2].map(|k| origin[k] + direction[k] * t);
            // Inside the outer ring and no hole.
            if rings.iter().filter(|r| inside(r, normal, p)).count() % 2 == 1 {
                let hit = FaceHit {
                    element: *element,
                    outline: rings.first().cloned().unwrap_or_default(),
                    normal,
                };
                best = Some((t, hit));
            }
        }
    }
    best.map(|b| b.1)
}

/// The side of the element the face `hit` is, when a work plane can follow it.
#[must_use]
pub fn side_of(snapshot: &Snapshot, hit: &FaceHit) -> Option<FaceSide> {
    let element = spatial::get(snapshot, hit.element)?;
    let key = spatial::type_of(snapshot, hit.element)?;
    let at = *hit.outline.first()?;
    FaceSide::ALL
        .into_iter()
        .filter(|s| s.on(&key))
        .find(|side| {
            datum::face_plane(snapshot, &element, *side).is_some_and(|p| {
                dot(p.normal, hit.normal) > 1.0 - 1.0e-6
                    && dot(sub(at, p.origin), p.normal).abs() < 1.0e-5
            })
        })
}

/// Three corners of `outline` that span its plane, for a plane from points.
#[must_use]
pub fn three_points(outline: &[[f64; 3]]) -> Option<[[f64; 3]; 3]> {
    let (a, b) = (*outline.first()?, *outline.get(1)?);
    let u = sub(b, a);
    let off = |p: [f64; 3]| {
        let v = sub(p, a);
        let along = dot(u, v) / dot(u, u).max(1.0e-12);
        let w = [0, 1, 2].map(|k| v[k] - u[k] * along);
        dot(w, w)
    };
    let c = *outline
        .iter()
        .max_by(|p, q| off(**p).total_cmp(&off(**q)))?;
    (off(c) > 1.0e-8).then_some([a, b, c])
}

/// The work plane a sketched or placed element keeps, else the level of its storey.
#[must_use]
pub fn plane_of_element(snapshot: &Snapshot, element: ObjectId) -> Option<ObjectId> {
    let object = spatial::get(snapshot, element)?;
    let kept = object.values.iter().find_map(|v| match v {
        Some(Value::Reference(to))
            if spatial::type_of(snapshot, *to).as_deref() == Some(types::WORK_PLANE) =>
        {
            Some(*to)
        }
        _ => None,
    });
    kept.or_else(|| {
        // A door or window stands on its wall's storey.
        let mut owner = spatial::get(snapshot, object.header.owner?)?;
        if spatial::type_of(snapshot, owner.id).as_deref() != Some(types::STOREY) {
            owner = spatial::get(snapshot, owner.header.owner?)?;
        }
        spatial::level_of(snapshot, &owner).map(|l| l.id)
    })
}
