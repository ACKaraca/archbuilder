//! The bodies of family forms that are not straight extrusions, made from the extrusion of their
//! profile: a tapered one by scaling its far end, a turned one by turning its outline. Also the
//! body of a profile carried along a path, and the rounded corners of an outline.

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

/// The outline of `points` with the `bulges` of its edges, each corner rounded by its radius (0
/// is sharp); `None` where a radius does not fit between its neighbours or meets an arc. The ends
/// of an `open` outline stay.
pub(super) fn rounded(
    points: &[[f64; 2]],
    bulges: &[f64],
    radii: &[f64],
    open: bool,
) -> Option<(Vec<[f64; 2]>, Vec<f64>)> {
    let small = Tolerance::DEFAULT.linear;
    let n = points.len();
    let length = |i: usize| {
        let (a, b) = (points[i], points[(i + 1) % n]);
        (b[0] - a[0]).hypot(b[1] - a[1])
    };
    // How far each arc starts from its corner, and its bulge.
    let mut cuts = Vec::with_capacity(n);
    for (i, r) in radii.iter().enumerate() {
        let before = (i + n - 1) % n;
        if *r == 0.0 || (open && (i == 0 || i + 1 == n)) {
            cuts.push((0.0, 0.0));
            continue;
        }
        let (a, b, c) = (points[before], points[i], points[(i + 1) % n]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
        let cut = r * (turn.abs() / 2.0).tan();
        if *r < 0.0 || bulges[before] != 0.0 || bulges[i] != 0.0 || !cut.is_finite() {
            return None;
        }
        cuts.push((cut, (turn / 4.0).tan()));
    }
    if (0..n).any(|i| cuts[i].0 + cuts[(i + 1) % n].0 > length(i) + small) {
        return None;
    }
    let (mut out, mut arcs): (Vec<[f64; 2]>, Vec<f64>) = (Vec::new(), Vec::new());
    for (i, b) in points.iter().enumerate() {
        let (cut, bulge) = cuts[i];
        if cut <= small {
            out.push(*b);
            arcs.push(bulges[i]);
            continue;
        }
        let toward = |p: [f64; 2], length: f64| {
            let k = cut / length;
            [b[0] + (p[0] - b[0]) * k, b[1] + (p[1] - b[1]) * k]
        };
        let before = (i + n - 1) % n;
        let start = toward(points[before], length(before));
        // Two arcs that meet share the point.
        if out
            .last()
            .is_some_and(|p| (p[0] - start[0]).hypot(p[1] - start[1]) <= small)
        {
            out.pop();
            arcs.pop();
        }
        out.push(start);
        arcs.push(bulge);
        out.push(toward(points[(i + 1) % n], length(i)));
        arcs.push(0.0);
    }
    if let (Some(first), Some(last)) = (out.first(), out.last())
        && !open
        && out.len() > 2
        && (first[0] - last[0]).hypot(first[1] - last[1]) <= small
    {
        out.pop();
        arcs.pop();
    }
    Some((out, arcs))
}

/// The closed outline `section` carried along the `path` in the plane across `axis` at `level`,
/// mitred at its corners. Seen along the path, the first coordinate of the section goes to the
/// right (outward on a counter-clockwise ring) and the second along `axis`. `None` for a path
/// that turns back on itself or more sharply than the section allows.
pub(super) fn swept(
    section: &[[f64; 2]],
    (path, open): (&[[f64; 2]], bool),
    axis: Axis,
    level: f64,
) -> Option<Result<Polyhedron>> {
    /// The least of `1 + cos` of the turn at a corner: about 165 degrees.
    const SHARPEST: f64 = 0.035;
    let small = Tolerance::DEFAULT.linear;
    let mut section = section.to_vec();
    if crate::floor::signed_area(&section) < 0.0 {
        section.reverse();
    }
    let n = path.len();
    let legs = if open { n.checked_sub(1)? } else { n };
    let mut along = Vec::with_capacity(legs);
    for i in 0..legs {
        let (a, b) = (path[i], path[(i + 1) % n]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let length = d[0].hypot(d[1]);
        if length <= small {
            return None;
        }
        along.push([d[0] / length, d[1] / length]);
    }
    // Where a unit to the right of the path lies at each of its points.
    let mut across = Vec::with_capacity(n);
    for i in 0..n {
        let before = if i > 0 {
            along[i - 1]
        } else if open {
            *along.first()?
        } else {
            *along.last()?
        };
        let after = along.get(i).copied().unwrap_or(before);
        let k = 1.0 + before[0] * after[0] + before[1] * after[1];
        if k < SHARPEST {
            return None;
        }
        across.push([(before[1] + after[1]) / k, -(before[0] + after[0]) / k]);
    }
    let at = |i: usize, s: f64| [path[i][0] + across[i][0] * s, path[i][1] + across[i][1] * s];
    for (i, d) in along.iter().enumerate() {
        let next = (i + 1) % n;
        let folds = section.iter().any(|p| {
            let (a, b) = (at(i, p[0]), at(next, p[0]));
            (b[0] - a[0]) * d[0] + (b[1] - a[1]) * d[1] <= small
        });
        if folds {
            return None;
        }
    }
    let (u, v) = axis.plane_axes();
    let vertices = (0..n)
        .flat_map(|i| section.iter().map(move |p| (i, *p)))
        .map(|(i, p)| {
            let q = at(i, p[0]);
            let mut out = [0.0; 3];
            out[index(u)] = q[0];
            out[index(v)] = q[1];
            out[index(axis)] = level + p[1];
            Point3::new(out[0], out[1], out[2])
        })
        .collect();
    let m = section.len();
    let corner = |i: usize, j: usize| u32::try_from((i % n) * m + j % m).unwrap_or(u32::MAX);
    let mut faces = Vec::with_capacity(legs * m + 2);
    for i in 0..legs {
        for j in 0..m {
            faces.push(
                PolyFace::new(vec![
                    corner(i, j + 1),
                    corner(i, j),
                    corner(i + 1, j),
                    corner(i + 1, j + 1),
                ])
                .with_tag(FaceTag::Side {
                    loop_index: 0,
                    curve: u32::try_from(j).unwrap_or(u32::MAX),
                    facet: u32::try_from(i).unwrap_or(u32::MAX),
                }),
            );
        }
    }
    if open {
        let ring = |i: usize| (0..m).map(|j| corner(i, j)).collect::<Vec<_>>();
        faces.push(PolyFace::new(ring(0)).with_tag(FaceTag::Bottom));
        let mut end = ring(n - 1);
        end.reverse();
        faces.push(PolyFace::new(end).with_tag(FaceTag::Top));
    }
    Some(Polyhedron::new(
        vertices,
        faces,
        &Tolerance::DEFAULT,
        &Limits::DEFAULT,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_with_rounded_corners_and_a_circle_from_one() {
        let square = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
        let (points, bulges) = rounded(&square, &[0.0; 4], &[0.5, 0.0, 0.0, 0.0], false).unwrap();
        assert_eq!(points.len(), 5);
        assert!(
            bulges
                .iter()
                .any(|b| (b - (std::f64::consts::FRAC_PI_8).tan()).abs() < 1e-12)
        );
        // Radii of half the side leave the four quarter arcs only.
        let (points, bulges) = rounded(&square, &[0.0; 4], &[1.0; 4], false).unwrap();
        assert_eq!(points.len(), 4);
        assert!(bulges.iter().all(|b| *b > 0.4));
        assert!(rounded(&square, &[0.0; 4], &[1.1; 4], false).is_none());
    }

    #[test]
    fn a_section_goes_along_an_open_path_and_around_a_ring() {
        let section = [[-0.1, 0.0], [0.1, 0.0], [0.1, 0.3], [-0.1, 0.3]];
        let corner = [[0.0, 0.0], [2.0, 0.0], [2.0, 3.0]];
        for axis in Axis::ALL {
            let body = swept(&section, (&corner, true), axis, 1.0)
                .unwrap()
                .unwrap();
            assert!(
                (body.volume() - 5.0 * 0.06).abs() < 1e-9,
                "{}",
                body.volume()
            );
        }
        let square = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
        let ring = swept(&section, (&square, false), Axis::Z, 0.0)
            .unwrap()
            .unwrap();
        assert!((ring.volume() - 8.0 * 0.06).abs() < 1e-9);
        // A path that turns back, and one shorter than its mitres.
        assert!(
            swept(
                &section,
                (&[[0.0, 0.0], [1.0, 0.0], [0.0, 0.0]], true),
                Axis::Z,
                0.0
            )
            .is_none()
        );
        let tight = [[0.0, 0.0], [1.0, 0.0], [1.0, 0.05], [0.0, 0.05]];
        assert!(swept(&section, (&tight, false), Axis::Z, 0.0).is_none());
    }
}
