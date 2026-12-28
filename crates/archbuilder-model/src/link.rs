//! A link (`archbuilder.link`): another file placed in the model as reference geometry. The
//! record keeps the file's path and the mesh read from it, so the document opens without the
//! file; a reload reads the file again. A link is drawn, picked and moved like an element and is
//! part of no quantity.
//!
//! A scan (kind [`SCAN`]) is linked by its path alone: the points stay in the file, and the mesh is
//! a thin frame around what they span.

use arc_base::Limits;
use arc_base::math::{Matrix4, Point3, Transform3};
use arc_doc::{GeometryBytes, Value};
use arc_mesh::{Quantization, TriMesh};

use crate::transform::Xform;
use crate::types::{self, link as field};

/// The kind of a link to a scan file.
pub const SCAN: &str = "scan";

/// Whether the link holds a scan.
#[must_use]
pub fn is_scan(values: &[Option<Value>]) -> bool {
    types::text(values, field::KIND) == Some(SCAN)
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

/// Where the link places its file.
#[must_use]
pub fn placement(values: &[Option<Value>]) -> Transform3 {
    let (s, c) = rotation(values).sin_cos();
    let [x, y, z] = position(values);
    let mut m = Matrix4::identity();
    m[(0, 0)] = c;
    m[(0, 1)] = -s;
    m[(1, 0)] = s;
    m[(1, 1)] = c;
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
