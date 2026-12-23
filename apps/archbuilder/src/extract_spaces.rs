//! What the viewport draws for room separation lines and areas: the lines on their storey's
//! level and the outlines of the areas just above it ([`archbuilder_model::separation`],
//! [`archbuilder_model::area`]). Nothing is stored: walls, lines and levels extract them again
//! ([`dependents`]).

use arc_base::math::Point3;
use arc_base::{Cancel, Color, ObjectId, Result};
use arc_doc::events::Changes;
use arc_doc::{Object, Snapshot};
use arc_gpu::{Extraction, LineItem, LinePath, LineStyle, LineWidth, RenderItem};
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

/// The frame of a mass: its base and top outlines, the upright edges and a ring on every storey
/// that holds a floor of it.
///
/// # Errors
/// None; the extractor interface returns a result.
#[expect(clippy::cast_possible_truncation, reason = "display precision")]
pub fn extract_mass(snapshot: &Snapshot, object: &Object, _cancel: &Cancel) -> Result<Extraction> {
    let Some(m) = Mass::from_values(&object.values) else {
        return Ok(Extraction::default());
    };
    let base = mass::base(snapshot, object, &m);
    let ring = |z: f64| LinePath {
        points: m
            .points
            .iter()
            .map(|p| [p[0] as f32, p[1] as f32, z as f32])
            .collect(),
        closed: true,
    };
    let mut paths: Vec<LinePath> = mass::floors(snapshot, object)
        .iter()
        .map(|f| ring(f.1))
        .collect();
    paths.push(ring(base));
    paths.push(ring(base + m.height));
    paths.extend(m.points.iter().map(|p| {
        LinePath {
            points: [base, base + m.height]
                .iter()
                .map(|z| [p[0] as f32, p[1] as f32, *z as f32])
                .collect(),
            closed: false,
        }
    }));
    Ok(Extraction {
        items: vec![RenderItem::Lines(LineItem {
            origin: Point3::new(0.0, 0.0, 0.0),
            paths,
            style: LineStyle::round(LineWidth::Screen(1.5)),
            color: MASS_COLOR,
        })],
        ..Extraction::default()
    })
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
