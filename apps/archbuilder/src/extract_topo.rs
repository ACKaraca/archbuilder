//! What the viewport draws for the site ([`archbuilder_model::topo`]): the terrain with its pads
//! laid in as one earth colored mesh, pads as an outline on their level and property lines on the
//! terrain datum. Nothing is stored: a pad change extracts the terrains again ([`dependents`]).

use arc_base::math::Point3;
use arc_base::{Cancel, Color, Limits, ObjectId, Result, Tolerance};
use arc_doc::events::Changes;
use arc_doc::{Object, Snapshot};
use arc_gpu::{
    Extraction, LineItem, LinePath, LineStyle, LineWidth, MeshInstance, MeshItem, RenderItem,
};
use arc_mesh::TriMesh;
use archbuilder_model::spatial;
use archbuilder_model::topo;
use archbuilder_model::types::{PAD, TERRAIN};

const EARTH: Color = Color {
    r: 0.52,
    g: 0.45,
    b: 0.32,
    a: 1.0,
};
const PAD_LINE: Color = Color {
    r: 0.35,
    g: 0.35,
    b: 0.38,
    a: 1.0,
};
const LINKED: Color = Color {
    r: 0.62,
    g: 0.66,
    b: 0.72,
    a: 1.0,
};
const PROPERTY: Color = Color {
    r: 0.6,
    g: 0.2,
    b: 0.4,
    a: 1.0,
};

/// The mesh of a terrain. One whose surface cannot be made draws nothing (only in a damaged
/// file).
///
/// # Errors
/// The solid kernel's errors for a body it cannot make a mesh of.
pub fn extract_terrain(
    snapshot: &Snapshot,
    object: &Object,
    _cancel: &Cancel,
) -> Result<Extraction> {
    let Ok(solid) = topo::solid(snapshot, object) else {
        return Ok(Extraction::default());
    };
    let origin = solid
        .vertices()
        .first()
        .copied()
        .unwrap_or_else(|| Point3::new(0.0, 0.0, 0.0));
    let mesh = TriMesh::from_polyhedron(&solid, &Tolerance::DEFAULT, &Limits::DEFAULT)?;
    let mut extraction = Extraction::default();
    let geometry = extraction.add_geometry(mesh, origin);
    let mut earth = MeshInstance::new(EARTH);
    // Pavements and floors lie in its plane and show whole.
    earth.flags |= arc_gpu::draft::GROUND;
    extraction.items.push(RenderItem::Mesh(MeshItem {
        geometry,
        origin,
        instances: vec![earth],
    }));
    Ok(extraction)
}

/// The mesh of a linked file, greyed as reference geometry.
///
/// # Errors
/// None; the extractor interface returns a result.
pub fn extract_link(_: &Snapshot, object: &Object, _cancel: &Cancel) -> Result<Extraction> {
    let Some(mesh) = archbuilder_model::link::placed(&object.values) else {
        return Ok(Extraction::default());
    };
    let origin = mesh
        .positions()
        .first()
        .copied()
        .unwrap_or_else(|| Point3::new(0.0, 0.0, 0.0));
    let mut extraction = Extraction::default();
    let geometry = extraction.add_geometry(mesh, origin);
    extraction.items.push(RenderItem::Mesh(MeshItem {
        geometry,
        origin,
        instances: vec![MeshInstance::new(LINKED)],
    }));
    Ok(extraction)
}

/// The outline of a pad or a property line.
///
/// # Errors
/// None; the extractor interface returns a result.
pub fn extract_line(snapshot: &Snapshot, object: &Object, _cancel: &Cancel) -> Result<Extraction> {
    let Some(key) = spatial::type_of(snapshot, object.id) else {
        return Ok(Extraction::default());
    };
    let points = topo::plan_points(&key, object);
    if points.len() < 2 {
        return Ok(Extraction::default());
    }
    let (z, closed, color) = if key == PAD {
        let pad = topo::Pad::from_values(&object.values);
        (pad.map_or(0.0, |p| p.elevation) + 0.01, true, PAD_LINE)
    } else {
        (0.01, false, PROPERTY)
    };
    // Points are kept relative to the first, so a site far from the origin stays precise.
    let origin = points
        .first()
        .map_or(Point3::new(0.0, 0.0, z), |p| Point3::new(p[0], p[1], z));
    #[expect(clippy::cast_possible_truncation, reason = "display precision")]
    let path = LinePath {
        points: points
            .iter()
            .map(|p| [(p[0] - origin.x) as f32, (p[1] - origin.y) as f32, 0.0])
            .collect(),
        closed,
    };
    Ok(Extraction {
        items: vec![RenderItem::Lines(LineItem {
            origin,
            paths: vec![path],
            style: LineStyle::round(LineWidth::Screen(1.5)),
            color,
        })],
        ..Extraction::default()
    })
}

/// The terrains to extract again after a commit: all of them when a pad changed.
#[must_use]
pub fn dependents(snapshot: &Snapshot, changes: &Changes) -> Vec<ObjectId> {
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    let any = by_type.iter().any(|(key, g)| {
        key.as_str() == PAD
            && (!g.created.is_empty()
                || !g.modified.is_empty()
                || !g.recreated.is_empty()
                || !g.deleted.is_empty())
    });
    if !any {
        return Vec::new();
    }
    spatial::objects(snapshot, TERRAIN)
        .into_iter()
        .map(|o| o.id)
        .collect()
}
