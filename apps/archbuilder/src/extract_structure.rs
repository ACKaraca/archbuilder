//! What the viewport draws for structural elements: the solids of
//! [`archbuilder_model::structural::body`], coloured by material. Nothing is stored; a change of a
//! section, a column, a floor, a level or a storey extracts the members again ([`dependents`]).

use arc_base::math::Point3;
use arc_base::{Cancel, Color, Limits, ObjectId, Result, Tolerance};
use arc_doc::events::Changes;
use arc_doc::{Object, Snapshot};
use arc_gpu::Extraction;
use arc_mesh::TriMesh;
use archbuilder_model::material::{Library, element_material};
use archbuilder_model::profile::Material;
use archbuilder_model::spatial;
use archbuilder_model::structural::{self, KINDS};
use archbuilder_model::types::{
    BEAM, BEAM_SYSTEM, COLUMN, DOOR, DORMER, FAMILY_INSERT, FLOOR, LEVEL, ROOF, SECTION_TYPE,
    SHAFT, STOREY, VERTICAL_OPENING, WALL, WALL_OPENING, WINDOW,
};

const fn color(material: Material) -> Color {
    let (r, g, b) = match material {
        Material::Concrete => (0.55, 0.55, 0.53),
        Material::Steel => (0.35, 0.40, 0.48),
        Material::Timber => (0.60, 0.42, 0.22),
        Material::Aluminium => (0.62, 0.65, 0.68),
    };
    Color { r, g, b, a: 1.0 }
}

/// The solids of a column, beam or foundation.
///
/// # Errors
/// The mesh errors of a solid.
pub fn extract_structure(
    snapshot: &Snapshot,
    object: &Object,
    _cancel: &Cancel,
) -> Result<Extraction> {
    let mut extraction = Extraction::default();
    let Some(body) = structural::body(snapshot, object) else {
        return Ok(extraction);
    };
    let key = spatial::type_of(snapshot, object.id).unwrap_or_default();
    let material = element_material(snapshot, &key, object);
    let (library, fallback) = (Library::of(snapshot), color(body.section.class));
    for solid in &body.solids {
        let b = solid.bounding_box();
        let origin = Point3::new(b.min().x, b.min().y, b.min().z);
        let mesh = TriMesh::from_polyhedron(solid, &Tolerance::DEFAULT, &Limits::DEFAULT)?;
        crate::material_panel::cover(
            &mut extraction,
            snapshot,
            &library,
            &material,
            fallback,
            (mesh, origin),
        )?;
    }
    Ok(extraction)
}

/// The members to extract again after a commit: all of them when something they derive from
/// changed (a section, a column a beam is cut against, a floor a column reaches, a level or a
/// storey).
#[must_use]
pub fn dependents(snapshot: &Snapshot, changes: &Changes) -> Vec<ObjectId> {
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    let any = by_type.iter().any(|(key, group)| {
        matches!(
            key.as_str(),
            SECTION_TYPE
                | COLUMN
                | BEAM
                | FLOOR
                | WALL
                | STOREY
                | LEVEL
                | archbuilder_model::types::BODY_JOIN
                | archbuilder_model::types::BODY_CUT
        ) && (!group.created.is_empty()
            || !group.modified.is_empty()
            || !group.recreated.is_empty()
            || !group.deleted.is_empty())
    });
    if !any {
        // The frame of a roof or a wall follows its openings and the frames beside it too.
        let reads = [
            ROOF,
            DOOR,
            WINDOW,
            WALL_OPENING,
            FAMILY_INSERT,
            VERTICAL_OPENING,
            SHAFT,
            DORMER,
            BEAM_SYSTEM,
        ];
        if !by_type.keys().any(|key| reads.contains(&key.as_str())) {
            return Vec::new();
        }
        return spatial::objects(snapshot, BEAM_SYSTEM)
            .into_iter()
            .filter(|o| archbuilder_model::timber::of(&o.values).is_some())
            .map(|o| o.id)
            .collect();
    }
    KINDS
        .into_iter()
        .flat_map(|key| spatial::objects(snapshot, key))
        .map(|e| e.id)
        .collect()
}
