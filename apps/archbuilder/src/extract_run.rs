//! What the viewport draws for ducts, pipes, trays and conduits: the swept solids in the color of
//! the run's system. Nothing is stored: each derives from its record, its storey's level and its
//! system, so a change of any of them extracts it again ([`dependents`]).

use arc_base::math::Point3;
use arc_base::{Cancel, Color, Limits, ObjectId, Result, Tolerance};
use arc_doc::events::Changes;
use arc_doc::{Object, Snapshot};
use arc_geom::Polyhedron;
use arc_gpu::{Extraction, MeshItem, RenderItem};
use arc_mesh::TriMesh;
use archbuilder_model::spatial;
use archbuilder_model::types::{FLOOR, LEVEL, RUN, STOREY, SYSTEM};

/// Adds `solid` to `extraction` in `color`.
///
/// # Errors
/// The solid kernel's errors for a body it cannot make a mesh of.
pub fn add(extraction: &mut Extraction, solid: &Polyhedron, color: Color) -> Result<()> {
    let b = solid.bounding_box();
    let origin = Point3::new(b.min().x, b.min().y, b.min().z);
    let mesh = TriMesh::from_polyhedron(solid, &Tolerance::DEFAULT, &Limits::DEFAULT)?;
    let geometry = extraction.add_geometry(mesh, origin);
    extraction.items.push(RenderItem::Mesh(MeshItem {
        geometry,
        origin,
        instances: vec![crate::finish::instance(
            color,
            archbuilder_model::material::Class::Metal,
        )],
    }));
    Ok(())
}

/// The swept body of a run.
///
/// # Errors
/// The solid kernel's errors for a body it cannot make a mesh of.
pub fn extract_run(snapshot: &Snapshot, object: &Object, _cancel: &Cancel) -> Result<Extraction> {
    let mut extraction = Extraction::default();
    let Some(d) = archbuilder_model::run::derived(snapshot, object) else {
        return Ok(extraction);
    };
    let extras = archbuilder_model::fabrication::extras(snapshot, d.id)?;
    for solid in d.run.solids(d.base)?.into_iter().chain(extras) {
        add(&mut extraction, &solid, d.color())?;
    }
    Ok(extraction)
}

/// The elements to extract again after a commit: every run when a storey, a level, a system, a
/// floor or a run changed, because the joints and the shared hangers of a run follow the others.
#[must_use]
pub fn dependents(snapshot: &Snapshot, changes: &Changes) -> Vec<ObjectId> {
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    let any = by_type.iter().any(|(key, group)| {
        matches!(key.as_str(), STOREY | LEVEL | SYSTEM | FLOOR | RUN)
            && (!group.created.is_empty()
                || !group.modified.is_empty()
                || !group.recreated.is_empty()
                || !group.deleted.is_empty())
    });
    if !any {
        return Vec::new();
    }
    spatial::objects(snapshot, RUN)
        .iter()
        .map(|o| o.id)
        .collect()
}
