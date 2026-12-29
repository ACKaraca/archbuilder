//! What the viewport draws for room separation lines and areas: the lines on their storey's
//! level and the outlines of the areas just above it ([`archbuilder_model::separation`],
//! [`archbuilder_model::area`]). Nothing is stored: walls, lines and levels extract them again
//! ([`dependents`]).

use arc_base::math::Point3;
use arc_base::{Cancel, Color, ObjectId, Result};
use arc_doc::events::Changes;
use arc_doc::{Object, Snapshot};
use arc_gpu::{
    Extraction, LineItem, LinePath, LineStyle, LineWidth, MeshInstance, MeshItem, RenderItem,
};
use archbuilder_model::mass::{self, Mass};
use archbuilder_model::separation::Separation;
use archbuilder_model::spatial;
use archbuilder_model::types::{
    AREA, AREA_SCHEME, LEVEL, MASS, SEPARATION, STOREY, WALL, WALL_TYPE,
};

const SEPARATION_COLOR: Color = Color {
    r: 0.2,
    g: 0.55,
    b: 0.85,
    a: 1.0,
};
const AREA_COLOR: Color = Color {
    r: 0.9,
    g: 0.55,
    b: 0.2,
    a: 1.0,
};

/// The height of the storey of `object`.
#[expect(clippy::cast_possible_truncation, reason = "display precision")]
fn level_of(snapshot: &Snapshot, object: &Object) -> f32 {
    object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s) as f32)
}

#[expect(clippy::cast_possible_truncation, reason = "display precision")]
fn lines(loops: Vec<Vec<[f64; 2]>>, z: f32, closed: bool, color: Color) -> Extraction {
    if loops.is_empty() {
        return Extraction::default();
    }
    Extraction {
        items: vec![RenderItem::Lines(LineItem {
            origin: Point3::new(0.0, 0.0, 0.0),
            paths: loops
                .into_iter()
                .map(|l| LinePath {
                    points: l.iter().map(|p| [p[0] as f32, p[1] as f32, z]).collect(),
                    closed,
                })
                .collect(),
            style: LineStyle::round(LineWidth::Screen(1.5)),
            color,
        })],
        ..Extraction::default()
    }
}

/// The line of a room separation line.
///
/// # Errors
/// None; the extractor interface returns a result.
pub fn extract_separation(
    snapshot: &Snapshot,
    object: &Object,
    _cancel: &Cancel,
) -> Result<Extraction> {
    let paths = Separation::from_values(&object.values)
        .map(|l| vec![vec![l.start, l.end]])
        .unwrap_or_default();
    Ok(lines(
        paths,
        level_of(snapshot, object) + 0.005,
        false,
        SEPARATION_COLOR,
    ))
}

/// The outline of an area.
///
/// # Errors
/// None; the extractor interface returns a result.
pub fn extract_area(snapshot: &Snapshot, object: &Object, _cancel: &Cancel) -> Result<Extraction> {
    let loops = archbuilder_model::area::entry(snapshot, object)
        .map(|e| e.loops)
        .unwrap_or_default();
    Ok(lines(
        loops,
        level_of(snapshot, object) + 0.01,
        true,
        AREA_COLOR,
    ))
}

const MASS_COLOR: Color = Color {
    r: 0.55,
    g: 0.4,
    b: 0.85,
    a: 1.0,
};

const MASS_FACE: Color = Color {
    r: 0.78,
    g: 0.76,
    b: 0.86,
    a: 1.0,
};
/// Panels without a material of the library.
const PANEL_FACE: Color = Color {
    r: 0.62,
    g: 0.68,
    b: 0.74,
    a: 1.0,
};
const VOID_COLOR: Color = Color {
    r: 0.85,
    g: 0.35,
    b: 0.3,
    a: 1.0,
};

/// A mass: its body without the voids that cut it, and a line around it on every storey that holds a
/// floor of it; as a frame its outlines and upright edges in place of the body. A void is a frame.
///
/// # Errors
/// None; the extractor interface returns a result.
#[expect(clippy::cast_possible_truncation, reason = "display precision")]
pub fn extract_mass(snapshot: &Snapshot, object: &Object, _cancel: &Cancel) -> Result<Extraction> {
    let mut out = Extraction::default();
    let Some(m) = Mass::from_values(&object.values) else {
        return Ok(out);
    };
    let base = mass::base(snapshot, object, &m);
    let point = |p: &[f64; 2], z: f64| [p[0] as f32, p[1] as f32, z as f32];
    let mut paths: Vec<LinePath> = Vec::new();
    if !m.void {
        for (_, z, plan) in mass::plans(snapshot, &[object]) {
            for (outer, holes) in archbuilder_model::cleanup::flatten_parts(&plan) {
                paths.extend(std::iter::once(outer).chain(holes).map(|l| LinePath {
                    points: l.iter().map(|p| point(p, z)).collect(),
                    closed: true,
                }));
            }
        }
    }
    if m.void || m.frame {
        let rings: Vec<Vec<[f64; 3]>> = m.levels().iter().map(|t| m.bent_ring(*t)).collect();
        let place = |[x, y, z]: &[f64; 3]| point(&[*x, *y], base + z);
        paths.extend(
            [m.bent_outline(0.0), m.bent_outline(1.0)]
                .iter()
                .map(|ring| LinePath {
                    points: ring.iter().map(place).collect(),
                    closed: true,
                }),
        );
        paths.extend((0..m.points.len()).map(|k| {
            LinePath {
                points: rings
                    .iter()
                    .filter_map(|ring| ring.get(k).map(place))
                    .collect(),
                closed: false,
            }
        }));
    } else if let Some((mesh, material)) = archbuilder_model::panels::mesh(snapshot, object) {
        let low = mesh.bounding_box().min();
        let origin = Point3::new(low.x, low.y, low.z);
        crate::material_panel::cover(
            &mut out,
            snapshot,
            &archbuilder_model::material::Library::of(snapshot),
            &material,
            PANEL_FACE,
            (mesh, origin),
        )?;
    } else if let Some((mesh, _)) =
        mass::body(snapshot, object).filter(|(b, _)| !b.triangles().is_empty())
    {
        let low = mesh.bounding_box().min();
        let origin = Point3::new(low.x, low.y, low.z);
        let geometry = out.add_geometry(mesh, origin);
        out.items.push(RenderItem::Mesh(MeshItem {
            geometry,
            origin,
            instances: vec![MeshInstance::new(MASS_FACE)],
        }));
    }
    out.items.push(RenderItem::Lines(LineItem {
        origin: Point3::new(0.0, 0.0, 0.0),
        paths,
        style: LineStyle::round(LineWidth::Screen(1.5)),
        color: if m.void { VOID_COLOR } else { MASS_COLOR },
    }));
    Ok(out)
}

/// The lines and areas to extract again after a commit: all of them when a wall, a wall type, a
/// line, a scheme, a storey or a level changed.
#[must_use]
pub fn dependents(snapshot: &Snapshot, changes: &Changes) -> Vec<ObjectId> {
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    let any = by_type.iter().any(|(key, group)| {
        matches!(
            key.as_str(),
            WALL | WALL_TYPE | SEPARATION | AREA | AREA_SCHEME | STOREY | LEVEL | MASS
        ) && (!group.created.is_empty()
            || !group.modified.is_empty()
            || !group.recreated.is_empty()
            || !group.deleted.is_empty())
    });
    if !any {
        return Vec::new();
    }
    [SEPARATION, AREA, MASS]
        .into_iter()
        .flat_map(|key| spatial::objects(snapshot, key))
        .map(|e| e.id)
        .collect()
}
