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
const SECTORS_F: f64 = 48.0;
/// The least angle a form is turned over, in radians.
const LEAST_ANGLE: f64 = 1.0e-3;
/// The most a form is twisted: ten times around.
const MOST_TWIST: f64 = 20.0 * std::f64::consts::PI;
/// The twist of one step of a twisted form: four degrees.
const STEP_TWIST: f64 = std::f64::consts::PI / 45.0;
/// The least steps of a form with warped sides.
const LEAST_STEPS: usize = 12;
/// The pieces one side of a warped form is cut in, fewer when that would make more points around
/// than [`MOST_AROUND`].
const PIECES: usize = 6;
const MOST_AROUND: usize = 288;
/// The most points of one form.
const MAX_LOFT: usize = 60_000;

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

/// The outline of `solid`, extruded along the horizontal `axis`, turned about the vertical axis
/// from the angle `from` over `angle`, or once around without one; `None` when the outline crosses
/// that axis or the angle turns nothing.
pub(super) fn turned(
    solid: &Polyhedron,
    axis: Axis,
    from: f64,
    angle: Option<f64>,
) -> Option<Result<Polyhedron>> {
    let tolerance = Tolerance::DEFAULT;
    let full = std::f64::consts::TAU;
    // Turned the other way it is the same body from its other end.
    let from = from + angle.unwrap_or(0.0).min(0.0);
    let angle = angle
        .map(f64::abs)
        .filter(|a| *a < full - tolerance.angular);
    if angle.is_some_and(|a| a.is_nan() || a < LEAST_ANGLE) || !from.is_finite() {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between one and all sectors"
    )]
    let sectors = angle.map_or(SECTORS, |a| {
        (a / full * SECTORS_F).ceil().clamp(1.0, SECTORS_F) as usize
    });
    // How many places around the axis a point has: the last is not the first again in a part.
    let stops = sectors + usize::from(angle.is_some());
    // The horizontal direction in the plane of the outline.
    let out = 1 - index(axis).min(1);
    let cap = solid.faces().iter().find(|f| f.tag == FaceTag::Top)?;
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    let (mut start, mut end) = (Vec::new(), Vec::new());
    for (loop_index, indices) in cap.loops().enumerate() {
        let mut outline: Vec<[f64; 2]> = Vec::with_capacity(indices.len());
        for i in indices {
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
        // The outline runs counterclockwise and its holes the other way.
        if (crate::floor::signed_area(&outline) < 0.0) == (loop_index == 0) {
            outline.reverse();
        }
        // The vertex of each point of the outline at each stop; one for a point on the axis.
        let mut rings: Vec<Vec<u32>> = Vec::with_capacity(outline.len());
        for [r, z] in &outline {
            let count = if *r > 0.0 { stops } else { 1 };
            let first = u32::try_from(vertices.len()).ok()?;
            for k in 0..count {
                #[expect(clippy::cast_precision_loss, reason = "small counts")]
                let t = from + angle.unwrap_or(full) * k as f64 / sectors as f64;
                vertices.push(Point3::new(r * t.cos(), r * t.sin(), *z));
            }
            rings.push(
                (0..stops)
                    .map(|k| first + u32::try_from(k % count).unwrap_or(0))
                    .collect(),
            );
        }
        for (i, ring) in rings.iter().enumerate() {
            let next = &rings[(i + 1) % rings.len()];
            for k in 0..sectors {
                let l = (k + 1) % stops;
                let mut corners = vec![ring[k], ring[l], next[l], next[k]];
                corners.dedup();
                if corners.first() == corners.last() {
                    corners.pop();
                }
                if corners.len() > 2 {
                    faces.push(PolyFace::new(corners).with_tag(FaceTag::Side {
                        loop_index: u32::try_from(loop_index).unwrap_or(u32::MAX),
                        curve: u32::try_from(i).unwrap_or(u32::MAX),
                        facet: u32::try_from(k).unwrap_or(u32::MAX),
                    }));
                }
            }
        }
        start.push(rings.iter().map(|r| r[0]).collect::<Vec<_>>());
        end.push(rings.iter().rev().map(|r| r[stops - 1]).collect::<Vec<_>>());
    }
    if angle.is_some() {
        faces.push(cap_of(start, FaceTag::Bottom)?);
        faces.push(cap_of(end, FaceTag::Top)?);
    }
    Some(Polyhedron::new(
        vertices,
        faces,
        &tolerance,
        &Limits::DEFAULT,
    ))
}

/// The face of an outline and its holes.
fn cap_of(mut loops: Vec<Vec<u32>>, tag: FaceTag) -> Option<PolyFace> {
    if loops.is_empty() {
        return None;
    }
    let outer = loops.remove(0);
    Some(PolyFace {
        outer,
        holes: loops,
        tag,
    })
}

/// The body through `sections`, each the outline and its holes in the same number of points: the
/// outline counterclockwise and the holes clockwise seen against the way from one to the next.
/// Between the last and the first too when `ring`, else closed by the first and the last.
fn loft(sections: &[Vec<Vec<Point3>>], ring: bool) -> Option<Result<Polyhedron>> {
    let first = sections.first()?;
    let counts: Vec<usize> = first.iter().map(Vec::len).collect();
    let size: usize = counts.iter().sum();
    let vertices: Vec<Point3> = sections.iter().flatten().flatten().copied().collect();
    if vertices.len() != size * sections.len() || vertices.len() > MAX_LOFT {
        return None;
    }
    let mut faces = Vec::new();
    let legs = if ring {
        sections.len()
    } else {
        sections.len().checked_sub(1)?
    };
    let at = |k: usize, base: usize, j: usize| {
        u32::try_from((k % sections.len()) * size + base + j).unwrap_or(u32::MAX)
    };
    let place = |i: u32| vertices[usize::try_from(i).unwrap_or(0)];
    let number = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    for k in 0..legs {
        let mut base = 0;
        for (l, n) in counts.iter().enumerate() {
            for j in 0..*n {
                let (a, b) = (at(k, base, j), at(k, base, (j + 1) % n));
                let (c, d) = (at(k + 1, base, (j + 1) % n), at(k + 1, base, j));
                let tag = FaceTag::Side {
                    loop_index: number(l),
                    curve: number(j),
                    facet: number(k),
                };
                let (p, q, r, s) = (place(a), place(b), place(c), place(d));
                let normal = (r - p).cross(&(s - q));
                let length = normal.norm();
                let flat = length > 0.0
                    && ((q - p).dot(&normal) / length).abs() < Tolerance::DEFAULT.linear / 10.0;
                if flat {
                    faces.push(PolyFace::new(vec![a, b, c, d]).with_tag(tag));
                } else {
                    faces.push(PolyFace::new(vec![a, b, c]).with_tag(tag));
                    faces.push(PolyFace::new(vec![a, c, d]).with_tag(tag));
                }
            }
            base += n;
        }
    }
    if !ring {
        let loops = |k: usize, back: bool| {
            let mut base = 0;
            let mut out = Vec::with_capacity(counts.len());
            for n in &counts {
                let mut one: Vec<u32> = (0..*n).map(|j| at(k, base, j)).collect();
                if back {
                    one.reverse();
                }
                out.push(one);
                base += n;
            }
            out
        };
        faces.push(cap_of(loops(0, true), FaceTag::Bottom)?);
        faces.push(cap_of(loops(sections.len() - 1, false), FaceTag::Top)?);
    }
    Some(Polyhedron::new(
        vertices,
        faces,
        &Tolerance::DEFAULT,
        &Limits::DEFAULT,
    ))
}

type P = [f64; 2];

/// An outline counterclockwise, a hole clockwise.
fn wound(mut points: Vec<P>, hole: bool) -> Vec<P> {
    if (crate::floor::signed_area(&points) < 0.0) != hole {
        points.reverse();
    }
    points
}

fn center(points: &[P]) -> P {
    let (lo, hi) = points.iter().fold(
        ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
        |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        },
    );
    [f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1])]
}

/// Two counterclockwise outlines in the same number of points, which go over into each other:
/// each keeps its corners, and where one has a corner the other gets a point.
fn matched(a: &[P], b: &[P]) -> (Vec<P>, Vec<P>) {
    let (ca, cb) = (center(a), center(b));
    let from = |p: P, c: P| [p[0] - c[0], p[1] - c[1]];
    let turned = |points: &[P], by: usize| -> Vec<P> {
        points[by..].iter().chain(&points[..by]).copied().collect()
    };
    if a.len() == b.len() {
        let off = |by: usize| -> f64 {
            a.iter()
                .zip(b[by..].iter().chain(&b[..by]))
                .map(|(p, q)| {
                    let (p, q) = (from(*p, ca), from(*q, cb));
                    (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)
                })
                .sum()
        };
        let best = (0..b.len()).min_by(|x, y| off(*x).total_cmp(&off(*y)));
        return (a.to_vec(), turned(b, best.unwrap_or(0)));
    }
    // The other outline begins where it lies the same way from its middle.
    let first = from(a[0], ca);
    let aside = |p: &P| {
        let q = from(*p, cb);
        let cos = first[0] * q[0] + first[1] * q[1];
        let sin = first[0] * q[1] - first[1] * q[0];
        sin.atan2(cos).abs()
    };
    let best = (0..b.len()).min_by(|x, y| aside(&b[*x]).total_cmp(&aside(&b[*y])));
    let b = turned(b, best.unwrap_or(0));
    // How far around each corner lies, as a part of the whole way.
    let ways = |points: &[P]| -> Vec<f64> {
        let mut sum = 0.0;
        let mut out = vec![0.0];
        for (p, q) in points.iter().zip(points.iter().cycle().skip(1)) {
            sum += (q[0] - p[0]).hypot(q[1] - p[1]);
            out.push(sum);
        }
        out.iter().map(|v| v / sum).collect()
    };
    let (wa, wb) = (ways(a), ways(&b));
    let on = |points: &[P], i: usize, ways: &[f64], t: f64| -> P {
        let (p, q) = (points[i % points.len()], points[(i + 1) % points.len()]);
        let part = ((t - ways[i]) / (ways[i + 1] - ways[i])).clamp(0.0, 1.0);
        [p[0] + (q[0] - p[0]) * part, p[1] + (q[1] - p[1]) * part]
    };
    let (mut out_a, mut out_b) = (vec![a[0]], vec![b[0]]);
    let (mut i, mut j) = (0, 0);
    // Corners nearer than this part of the way are one.
    let near = 1.0e-6;
    loop {
        let (na, nb) = (wa[i + 1], wb[j + 1]);
        let last_a = i + 1 == a.len();
        let last_b = j + 1 == b.len();
        if last_a && last_b {
            break;
        }
        if (na - nb).abs() <= near && !last_a && !last_b {
            i += 1;
            j += 1;
            out_a.push(a[i]);
            out_b.push(b[j]);
        } else if (na < nb && !last_a) || last_b {
            out_b.push(on(&b, j, &wb, na.min(1.0 - near)));
            i += 1;
            out_a.push(a[i]);
        } else {
            out_a.push(on(a, i, &wa, nb.min(1.0 - near)));
            j += 1;
            out_b.push(b[j]);
        }
    }
    (out_a, out_b)
}

/// What an extrusion becomes on its way to the far end.
#[derive(Debug, Clone, Default)]
pub(super) struct Change {
    /// The size of the far end.
    pub(super) taper: Option<f64>,
    /// The angle the far end is turned by.
    pub(super) twist: f64,
    /// The outline of the far end.
    pub(super) end: Option<Vec<P>>,
}

/// Why a shape cannot be made.
pub(super) type Refused = &'static str;

/// Whether an outline encloses something and no two of its sides cross. Its corners may be as near
/// to each other as two outlines that go over into each other make them.
fn simple(points: &[P]) -> bool {
    let n = points.len();
    let side = |a: P, b: P, p: P| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let crossed = (0..n).any(|i| {
        let (a, b) = (points[i], points[(i + 1) % n]);
        (i + 2..n).any(|j| {
            let (c, d) = (points[j], points[(j + 1) % n]);
            side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
        })
    });
    !crossed && crate::floor::signed_area(points).abs() > Tolerance::DEFAULT.linear
}

/// The body between the outline `loops[0]` with its holes on the plane across `axis` at `from`
/// and what `change` makes of it at `to`.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
pub(super) fn drawn_out(
    loops: Vec<Vec<P>>,
    axis: Axis,
    (from, to): (f64, f64),
    change: &Change,
) -> std::result::Result<Result<Polyhedron>, Refused> {
    let mut loops: Vec<Vec<P>> = loops
        .into_iter()
        .enumerate()
        .map(|(k, l)| wound(l, k > 0))
        .collect();
    // Refused before anything quadratic or a section is made: `loft` would be too late.
    let outlines: usize = loops.iter().map(Vec::len).sum();
    if outlines + change.end.as_ref().map_or(0, Vec::len) > MAX_LOFT / 2 {
        return Err("too_large");
    }
    let first = loops.first().ok_or("profile")?;
    let middle = center(first);
    if change
        .taper
        .is_some_and(|t| !(TAPER_RANGE.0..=TAPER_RANGE.1).contains(&t))
    {
        return Err("taper");
    }
    if !change.twist.is_finite() || change.twist.abs() > MOST_TWIST {
        return Err("twist");
    }
    let mut ends = None;
    if let Some(end) = &change.end {
        let (a, b) = matched(first, &wound(end.clone(), false));
        loops[0] = a;
        ends = Some(b);
    }
    // A twisted side is warped, and so may be one between two outlines: short pieces follow it.
    let warped = change.twist != 0.0
        || ends.as_ref().is_some_and(|b| {
            let a = &loops[0];
            (0..a.len()).any(|i| {
                let j = (i + 1) % a.len();
                let (u, v) = (
                    [a[j][0] - a[i][0], a[j][1] - a[i][1]],
                    [b[j][0] - b[i][0], b[j][1] - b[i][1]],
                );
                (u[0] * v[1] - u[1] * v[0]).abs() > 1.0e-9
            })
        });
    if warped {
        let count: usize = loops.iter().map(Vec::len).sum();
        let pieces = (MOST_AROUND / count.max(1)).clamp(1, PIECES);
        let cut = |points: &Vec<P>| -> Vec<P> {
            let next = points.iter().cycle().skip(1);
            points
                .iter()
                .zip(next)
                .flat_map(|(a, b)| {
                    (0..pieces).map(move |k| {
                        #[expect(clippy::cast_precision_loss, reason = "small counts")]
                        let t = k as f64 / pieces as f64;
                        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
                    })
                })
                .collect()
        };
        ends = ends.as_ref().map(cut);
        loops = loops.iter().map(cut).collect();
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounded by the most twist"
    )]
    let steps = if warped {
        ((change.twist.abs() / STEP_TWIST).ceil() as usize).max(LEAST_STEPS)
    } else {
        1
    };
    let points: usize = loops.iter().map(Vec::len).sum();
    if points.saturating_mul(steps + 1) > MAX_LOFT {
        return Err("too_large");
    }
    // The frame of the plane is right-handed along the axis: down from it the way is mirrored.
    let back = to < from;
    let (u, v) = axis.plane_axes();
    let mut sections = Vec::with_capacity(steps + 1);
    for k in 0..=steps {
        #[expect(clippy::cast_precision_loss, reason = "small counts")]
        let t = k as f64 / steps as f64;
        let (sin, cos) = (change.twist * t).sin_cos();
        let size = 1.0 + (change.taper.unwrap_or(1.0) - 1.0) * t;
        let level = from + (to - from) * t;
        let mut section = Vec::with_capacity(loops.len());
        for (l, points) in loops.iter().enumerate() {
            let mut ring: Vec<P> = points
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let q = match ends.as_ref().filter(|_| l == 0) {
                        Some(b) => [p[0] + (b[i][0] - p[0]) * t, p[1] + (b[i][1] - p[1]) * t],
                        None => *p,
                    };
                    let (x, y) = ((q[0] - middle[0]) * size, (q[1] - middle[1]) * size);
                    [middle[0] + x * cos - y * sin, middle[1] + x * sin + y * cos]
                })
                .collect();
            if ends.is_some() && !simple(&ring) {
                return Err("crosses");
            }
            if back {
                ring.reverse();
            }
            section.push(
                ring.into_iter()
                    .map(|q| {
                        let mut out = [0.0; 3];
                        out[index(u)] = q[0];
                        out[index(v)] = q[1];
                        out[index(axis)] = level;
                        Point3::new(out[0], out[1], out[2])
                    })
                    .collect(),
            );
        }
        sections.push(section);
    }
    loft(&sections, false).ok_or("too_large")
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

/// Where a unit to the right of the `path` lies at each of its points, longer in its corners;
/// `None` for a path that turns back on itself.
fn beside(path: &[P], open: bool) -> Option<Vec<P>> {
    /// The least of `1 + cos` of the turn at a corner: about 165 degrees.
    const SHARPEST: f64 = 0.035;
    let small = Tolerance::DEFAULT.linear;
    let n = path.len();
    let legs = if open {
        n.checked_sub(1).filter(|l| *l > 0)?
    } else {
        n
    };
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
    Some(across)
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
    let small = Tolerance::DEFAULT.linear;
    let mut section = section.to_vec();
    if crate::floor::signed_area(&section) < 0.0 {
        section.reverse();
    }
    let n = path.len();
    let legs = if open { n.checked_sub(1)? } else { n };
    let across = beside(path, open)?;
    let at = |i: usize, s: f64| [path[i][0] + across[i][0] * s, path[i][1] + across[i][1] * s];
    for i in 0..legs {
        let next = (i + 1) % n;
        let d = [path[next][0] - path[i][0], path[next][1] - path[i][1]];
        let length = d[0].hypot(d[1]);
        let folds = section.iter().any(|p| {
            let (a, b) = (at(i, p[0]), at(next, p[0]));
            ((b[0] - a[0]) * d[0] + (b[1] - a[1]) * d[1]) / length <= small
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

/// What a carried section is beside the path: its holes, the section it goes over into, and how
/// far the path climbs.
#[derive(Debug, Clone, Default)]
pub(super) struct Carry {
    /// The holes.
    pub(super) holes: Vec<Vec<P>>,
    /// The section at the end of an open path.
    pub(super) end: Option<Vec<P>>,
    /// How far the path climbs.
    pub(super) rise: f64,
}

/// [`swept`] for a section with holes, one that changes on the way and a path that climbs evenly.
///
/// # Errors
/// Why the shape cannot be made.
pub(super) fn carried(
    section: &[P],
    (path, open): (&[P], bool),
    axis: Axis,
    level: f64,
    carry: &Carry,
) -> std::result::Result<Result<Polyhedron>, Refused> {
    let across = beside(path, open).ok_or("path")?;
    let n = path.len();
    let legs = if open { n - 1 } else { n };
    let mut ways = vec![0.0];
    for i in 0..legs {
        let (a, b) = (path[i], path[(i + 1) % n]);
        let sum = ways[i] + (b[0] - a[0]).hypot(b[1] - a[1]);
        ways.push(sum);
    }
    let whole = ways[legs];
    if !carry.rise.is_finite() || (!open && carry.rise != 0.0) {
        return Err("rise");
    }
    let points = section.len()
        + carry.end.as_ref().map_or(0, Vec::len)
        + carry.holes.iter().map(Vec::len).sum::<usize>();
    if points.saturating_mul(n) > MAX_LOFT {
        return Err("too_large");
    }
    let mut outer = wound(section.to_vec(), false);
    let mut end = None;
    if let Some(e) = &carry.end {
        let (a, b) = matched(&outer, &wound(e.clone(), false));
        outer = a;
        end = Some(b);
    }
    let holes: Vec<Vec<P>> = carry.holes.iter().map(|h| wound(h.clone(), true)).collect();
    // The loops of the section at the point `i` of the path.
    let loops_at = |i: usize| -> Vec<Vec<P>> {
        let t = ways[i] / whole;
        let first = match &end {
            Some(b) => outer
                .iter()
                .zip(b)
                .map(|(p, q)| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t])
                .collect(),
            None => outer.clone(),
        };
        std::iter::once(first)
            .chain(holes.iter().cloned())
            .collect()
    };
    let at = |i: usize, s: f64| [path[i][0] + across[i][0] * s, path[i][1] + across[i][1] * s];
    let (u, v) = axis.plane_axes();
    let mut sections = Vec::with_capacity(n);
    let mut spans = Vec::with_capacity(n);
    for (i, way) in ways.iter().take(n).enumerate() {
        let loops = loops_at(i);
        if end.is_some() && !simple(&loops[0]) {
            return Err("crosses");
        }
        let up = level + carry.rise * way / whole;
        let bounds = loops[0].iter().fold(
            [
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].max(p[0]),
                    b[2].min(p[1]),
                    b[3].max(p[1]),
                ]
            },
        );
        spans.push((
            at(i, bounds[0]),
            at(i, bounds[1]),
            [up + bounds[2], up + bounds[3]],
        ));
        sections.push(
            loops
                .into_iter()
                .map(|ring| {
                    // The section looks back along the path; the body wants it to look ahead.
                    ring.into_iter()
                        .rev()
                        .map(|p| {
                            let q = at(i, p[0]);
                            let mut out = [0.0; 3];
                            out[index(u)] = q[0];
                            out[index(v)] = q[1];
                            out[index(axis)] = up + p[1];
                            Point3::new(out[0], out[1], out[2])
                        })
                        .collect()
                })
                .collect::<Vec<Vec<Point3>>>(),
        );
    }
    if folds(path, open, &spans) {
        return Err("path");
    }
    if meets_itself(open, &spans) {
        return Err("crosses");
    }
    loft(&sections, !open).ok_or("too_large")
}

/// The left and the right end of a section in the plane of the path, and its lowest and highest
/// place.
type SpanAt = (P, P, [f64; 2]);

/// Whether a side of the body runs against the path in a leg.
fn folds(path: &[P], open: bool, spans: &[SpanAt]) -> bool {
    let n = path.len();
    let legs = if open { n - 1 } else { n };
    (0..legs).any(|i| {
        let j = (i + 1) % n;
        let d = [path[j][0] - path[i][0], path[j][1] - path[i][1]];
        let (a, b) = (spans[i], spans[j]);
        [(a.0, b.0), (a.1, b.1)].iter().any(|(p, q)| {
            (q[0] - p[0]) * d[0] + (q[1] - p[1]) * d[1]
                <= Tolerance::DEFAULT.linear * d[0].hypot(d[1])
        })
    })
}

/// Whether two legs that do not follow each other take the same space.
fn meets_itself(open: bool, spans: &[SpanAt]) -> bool {
    let n = spans.len();
    let legs = if open { n - 1 } else { n };
    let small = Tolerance::DEFAULT.linear;
    let leg = |i: usize| -> ([P; 4], [f64; 2], [f64; 4]) {
        let (a, b) = (spans[i], spans[(i + 1) % n]);
        let corners = [a.0, b.0, b.1, a.1];
        let z = [a.2[0].min(b.2[0]), a.2[1].max(b.2[1])];
        let x = corners.map(|p| p[0]);
        let y = corners.map(|p| p[1]);
        let low = |v: [f64; 4]| v.into_iter().fold(f64::INFINITY, f64::min);
        let high = |v: [f64; 4]| v.into_iter().fold(f64::NEG_INFINITY, f64::max);
        (corners, z, [low(x), high(x), low(y), high(y)])
    };
    let all: Vec<_> = (0..legs).map(leg).collect();
    (0..legs).any(|i| {
        (i + 2..legs).any(|j| {
            if !open && i == 0 && j + 1 == legs {
                return false;
            }
            let ((p, zp, bp), (q, zq, bq)) = (&all[i], &all[j]);
            let apart = zp[1] <= zq[0] + small
                || zq[1] <= zp[0] + small
                || bp[1] <= bq[0]
                || bq[1] <= bp[0]
                || bp[3] <= bq[2]
                || bq[3] <= bp[2];
            !apart && quads_meet(p, q, small)
        })
    })
}

/// Whether two convex quadrilaterals overlap by more than `small`: no side of either parts them.
fn quads_meet(p: &[P; 4], q: &[P; 4], small: f64) -> bool {
    let parted = |of: &[P; 4], other: &[P; 4]| {
        (0..4).any(|i| {
            let (a, b) = (of[i], of[(i + 1) % 4]);
            let normal = [b[1] - a[1], a[0] - b[0]];
            let length = normal[0].hypot(normal[1]);
            if length <= small {
                return false;
            }
            let along = |r: &P| (r[0] * normal[0] + r[1] * normal[1]) / length;
            let range = |points: &[P; 4]| {
                points
                    .iter()
                    .map(along)
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                        (lo.min(v), hi.max(v))
                    })
            };
            let (x, y) = (range(of), range(other));
            x.1 <= y.0 + small || y.1 <= x.0 + small
        })
    };
    !parted(p, q) && !parted(q, p)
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
