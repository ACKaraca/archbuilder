//! A link (`archbuilder.link`): another file placed in the model as reference geometry. The
//! record keeps the file's path and the mesh read from it, so the document opens without the
//! file; a reload reads the file again. A link is drawn, picked and moved like an element and is
//! part of no quantity.

use arc_base::Limits;
use arc_base::math::{Matrix4, Transform3};
use arc_doc::{GeometryBytes, Value};
use arc_mesh::{Quantization, TriMesh};

use crate::transform::Xform;
use crate::types::{self, link as field};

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

/// The linked mesh where the link places it, in project coordinates.
#[must_use]
pub fn placed(values: &[Option<Value>]) -> Option<TriMesh> {
    let Some(Some(Value::Geometry(bytes))) = values.get(field::MESH) else {
        return None;
    };
    let mesh = TriMesh::decode(&bytes.0, &Limits::DEFAULT).ok()?;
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
    mesh.transformed(&Transform3::from_matrix_unchecked(m)).ok()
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
