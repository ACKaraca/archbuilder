//! The bodies of family forms that are not straight extrusions, made from the extrusion of their
//! profile: a tapered one by scaling its far end, a turned one by turning its outline.

use arc_base::math::Point3;
use arc_base::{Limits, Result, Tolerance};
use arc_geom::{FaceTag, PolyFace, Polyhedron};

use super::def::Axis;

/// The sizes the far end of a tapered form may have against its profile.
pub const TAPER_RANGE: (f64, f64) = (0.01, 100.0);
/// The flat sectors of a turned form.
const SECTORS: usize = 48;

const fn index(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    }
}

/// `solid` with the end at `end` along `axis` scaled by `size` about its middle; `None` for a
/// size out of [`TAPER_RANGE`].
pub(super) fn tapered(
    solid: &Polyhedron,
    axis: Axis,
    end: f64,
    size: f64,
) -> Option<Result<Polyhedron>> {
    if !(TAPER_RANGE.0..=TAPER_RANGE.1).contains(&size) {
        return None;
    }
    let tolerance = Tolerance::DEFAULT;
    let along = index(axis);
    let bounds = solid.bounding_box();
    let vertices = solid
        .vertices()
        .iter()
        .map(|p| {
            let mut q = *p;
            if (p[along] - end).abs() <= tolerance.linear {
                for i in (0..3).filter(|i| *i != along) {
                    let middle = (bounds.min()[i] + bounds.max()[i]) / 2.0;
                    q[i] = middle + (p[i] - middle) * size;
                }
            }
            q
        })
        .collect();
    Some(Polyhedron::new(
        vertices,
        solid.faces().to_vec(),
        &tolerance,
        &Limits::DEFAULT,
    ))
}

/// The outline of `solid`, extruded along the horizontal `axis`, turned once about the vertical
/// axis; `None` when the outline crosses that axis.
pub(super) fn turned(solid: &Polyhedron, axis: Axis) -> Option<Result<Polyhedron>> {
    let tolerance = Tolerance::DEFAULT;
    // The horizontal direction in the plane of the outline.
    let out = 1 - index(axis).min(1);
    let cap = solid.faces().iter().find(|f| f.tag == FaceTag::Top)?;
    let mut outline: Vec<[f64; 2]> = Vec::with_capacity(cap.outer.len());
    for i in &cap.outer {
        let p = solid.vertices().get(usize::try_from(*i).ok()?)?;
        if p[out] < -tolerance.linear {
            return None;
        }
        let r = if p[out] <= tolerance.linear {
            0.0
        } else {
            p[out]
        };
        outline.push([r, p.z]);
    }
    if crate::floor::signed_area(&outline) < 0.0 {
        outline.reverse();
    }
    let mut vertices = Vec::new();
    // The vertex of each point of the outline in each sector; one for a point on the axis.
    let mut rings: Vec<Vec<u32>> = Vec::with_capacity(outline.len());
    for [r, z] in &outline {
        let count = if *r > 0.0 { SECTORS } else { 1 };
        let first = u32::try_from(vertices.len()).ok()?;
        for k in 0..count {
            #[expect(clippy::cast_precision_loss, reason = "small counts")]
            let t = std::f64::consts::TAU * k as f64 / SECTORS as f64;
            vertices.push(Point3::new(r * t.cos(), r * t.sin(), *z));
        }
        rings.push(
            (0..SECTORS)
                .map(|k| first + u32::try_from(k % count).unwrap_or(0))
                .collect(),
        );
    }
    let mut faces = Vec::new();
    for (i, ring) in rings.iter().enumerate() {
        let next = &rings[(i + 1) % rings.len()];
        for k in 0..SECTORS {
            let l = (k + 1) % SECTORS;
            let mut corners = vec![ring[k], ring[l], next[l], next[k]];
            corners.dedup();
            if corners.first() == corners.last() {
                corners.pop();
            }
            if corners.len() > 2 {
                faces.push(PolyFace::new(corners).with_tag(FaceTag::Side {
                    loop_index: 0,
                    curve: u32::try_from(i).unwrap_or(u32::MAX),
                    facet: u32::try_from(k).unwrap_or(u32::MAX),
                }));
            }
        }
    }
    Some(Polyhedron::new(
        vertices,
        faces,
        &tolerance,
        &Limits::DEFAULT,
    ))
}
