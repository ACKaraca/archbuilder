//! What the viewport draws for the site ([`archbuilder_model::topo`]): the terrain with its pads
//! laid in as one earth colored mesh, pads as an outline on their level and property lines on the
//! terrain datum. Nothing is stored: a pad change extracts the terrains again ([`dependents`]).

use arc_base::math::Point3;
use arc_base::{Cancel, Color, Limits, ObjectId, Result, Tolerance};
use arc_doc::events::Changes;
use arc_doc::{Object, Snapshot};
use arc_gpu::{
    Extraction, ImageItem, LineItem, LinePath, LineStyle, LineWidth, MeshInstance, MeshItem,
    RenderItem,
};
use arc_mesh::TriMesh;
use archbuilder_model::material::{Library, element_material};
use archbuilder_model::road::{self, CURB};
use archbuilder_model::site_region::{self, Region};
use archbuilder_model::spatial;
use archbuilder_model::terrain::Piece;
use archbuilder_model::topo;
use archbuilder_model::types::{MATERIAL, PAD, SITE_REGION, TERRAIN};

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
/// A region without a material, and the painted lines of a parking row.
const PAVING: Color = Color {
    r: 0.45,
    g: 0.46,
    b: 0.48,
    a: 1.0,
};
const PAINT: Color = Color {
    r: 0.95,
    g: 0.95,
    b: 0.95,
    a: 1.0,
};
/// How far a region lies above the terrain, so that it shows whole, in meters.
const LIFT: f64 = 0.02;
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
    crate::material_panel::cover(
        &mut extraction,
        snapshot,
        &Library::of(snapshot),
        &element_material(snapshot, TERRAIN, object),
        EARTH,
        (mesh, origin),
    )?;
    // Pavements and floors lie in its plane and show whole.
    for item in &mut extraction.items {
        let (RenderItem::Mesh(mesh) | RenderItem::Surface(ImageItem { mesh, .. })) = item else {
            continue;
        };
        for instance in &mut mesh.instances {
            instance.flags |= arc_gpu::draft::GROUND;
        }
    }
    Ok(extraction)
}

/// The mesh of a linked file, greyed as reference geometry, or in the colors of a mesh file; of a scan, its frame and its points.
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
    for (color, part) in archbuilder_model::link::by_color(&mesh) {
        let geometry = extraction.add_geometry(part, origin);
        let color = color.map_or(LINKED, |[r, g, b, a]| Color { r, g, b, a });
        extraction.items.push(RenderItem::Mesh(MeshItem {
            geometry,
            origin,
            instances: vec![MeshInstance::new(color)],
        }));
    }
    if archbuilder_model::link::is_scan(&object.values) {
        crate::cloud_view::draw(object, &mut extraction);
    }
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

type Mesh<'a> = (&'a mut Vec<Point3>, &'a mut Vec<[u32; 3]>);

/// Adds the polygon `outline` laid `lift` over the ground.
fn cover_ground(ground: &[Piece], outline: &[[f64; 2]], lift: f64, (points, triangles): Mesh<'_>) {
    for piece in site_region::laid(ground, outline) {
        let Ok(first) = u32::try_from(points.len()) else {
            break;
        };
        let mut corners = 0_u32;
        for &p in &piece.points {
            points.push(Point3::new(p[0], p[1], piece.plane.z(p) + lift));
            corners += 1;
        }
        triangles.extend((2..corners).map(|k| [first, first + k - 1, first + k]));
    }
}

/// Adds the upright faces around a raised sidewalk.
fn curbs(ground: &[Piece], walk: &[[f64; 2]], (points, triangles): Mesh<'_>) {
    let z: Vec<f64> = walk
        .iter()
        .map(|p| site_region::height(ground, *p))
        .collect();
    let next = walk.iter().zip(&z).cycle().skip(1);
    for (a, b) in walk.iter().zip(&z).zip(next) {
        let Ok(first) = u32::try_from(points.len()) else {
            return;
        };
        for (p, z) in [a, b] {
            points.push(Point3::new(p[0], p[1], *z));
            points.push(Point3::new(p[0], p[1], z + LIFT + CURB));
        }
        triangles.extend([[first, first + 2, first + 3], [first, first + 3, first + 1]]);
    }
}

/// A region of the site: its material laid on the terrain, and the painted lines of a parking
/// row.
///
/// # Errors
/// The errors of a mesh that is too large.
pub fn extract_region(
    snapshot: &Snapshot,
    object: &Object,
    _cancel: &Cancel,
) -> Result<Extraction> {
    let mut extraction = Extraction::default();
    let Some(region) = Region::from_values(&object.values) else {
        return Ok(extraction);
    };
    let ground = site_region::ground(snapshot);
    let (mut points, mut triangles) = (Vec::new(), Vec::new());
    let mut dashes = Vec::new();
    if let Some(road) = &region.road {
        let (own, others) = road::layout(snapshot, object.id);
        for outline in &own.lane {
            cover_ground(&ground, outline, LIFT, (&mut points, &mut triangles));
        }
        for walk in &own.walks {
            cover_ground(&ground, walk, LIFT + CURB, (&mut points, &mut triangles));
            curbs(&ground, walk, (&mut points, &mut triangles));
        }
        // The dashes of the road that ends at another one, or crosses it later, stop there.
        let lanes: Vec<&[[f64; 2]]> = others
            .iter()
            .flat_map(|o| &o.lane)
            .map(Vec::as_slice)
            .collect();
        dashes = road
            .center_dashes(&region.points)
            .into_iter()
            .flat_map(|dash| road::outside(dash, &lanes))
            .collect();
    } else {
        cover_ground(
            &ground,
            &region.outline(),
            LIFT,
            (&mut points, &mut triangles),
        );
    }
    let Some(&origin) = points.first() else {
        return Ok(extraction);
    };
    let mesh = TriMesh::new(points, triangles, &Limits::DEFAULT)?;
    crate::material_panel::cover(
        &mut extraction,
        snapshot,
        &Library::of(snapshot),
        &region.material,
        PAVING,
        (mesh, origin),
    )?;
    let mut paint = region.paint();
    paint.extend(dashes);
    if !paint.is_empty() {
        #[expect(clippy::cast_possible_truncation, reason = "display precision")]
        let paths = paint
            .iter()
            .map(|[a, b]| LinePath {
                // A point per quarter follows the slope of the ground.
                points: (0..=4)
                    .map(|k| {
                        let t = f64::from(k) / 4.0;
                        let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                        let z = site_region::height(&ground, p) + 2.0 * LIFT;
                        [
                            (p[0] - origin.x) as f32,
                            (p[1] - origin.y) as f32,
                            (z - origin.z) as f32,
                        ]
                    })
                    .collect(),
                closed: false,
            })
            .collect();
        extraction.items.push(RenderItem::Lines(LineItem {
            origin,
            paths,
            style: LineStyle::round(LineWidth::Screen(1.5)),
            color: PAINT,
        }));
    }
    Ok(extraction)
}

/// What to extract again after a commit: every terrain when a pad or a road changed, every region
/// when the ground under it or a material did.
#[must_use]
pub fn dependents(snapshot: &Snapshot, changes: &Changes) -> Vec<ObjectId> {
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    let changed = |keys: &[&str]| {
        by_type.iter().any(|(key, g)| {
            keys.contains(&key.as_str())
                && (!g.created.is_empty()
                    || !g.modified.is_empty()
                    || !g.recreated.is_empty()
                    || !g.deleted.is_empty())
        })
    };
    let terrains = changed(&[PAD, SITE_REGION]).then_some(TERRAIN);
    let regions = changed(&[PAD, SITE_REGION, TERRAIN, MATERIAL]).then_some(SITE_REGION);
    terrains
        .into_iter()
        .chain(regions)
        .flat_map(|key| spatial::objects(snapshot, key))
        .map(|o| o.id)
        .collect()
}
