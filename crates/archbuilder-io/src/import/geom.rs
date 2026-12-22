//! Reading the bodies of an import as the shapes the model has: a mesh in world coordinates is
//! recognized as a vertical prism (a footprint with holes between two horizontal planes), and a
//! prism with a rectangular footprint as a wall body. Everything else stays a mesh.
//!
//! All work is on plain arrays and bounded by the mesh size; no function panics.

use std::collections::HashMap;

use arc_base::math::Point3;
use arc_base::{Limits, Result};
use arc_io_ifc::GeometryItem;
use arc_mesh::TriMesh;

/// Points closer than this are one point, in meters.
const SNAP: f64 = 1.0e-6;
/// How far a normal may deviate from the vertical (or the horizontal) for a face to count as
/// horizontal (or vertical): the cosine of the angle.
const FLAT: f64 = 1.0e-4;
/// The relative tolerance of the volume check and of the right angles of a rectangle.
const REL: f64 = 1.0e-3;

/// A triangle soup: positions and triangles by index.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Soup {
    /// The positions, in meters.
    pub p: Vec<[f64; 3]>,
    /// The triangles, counterclockwise seen from outside.
    pub t: Vec<[u32; 3]>,
}

impl Soup {
    /// The meshes of `items` in world coordinates, merged; empty for items without a mesh.
    ///
    /// # Errors
    /// The limits of the mesh the items are transformed into.
    pub fn of(items: &[&GeometryItem], limits: &Limits) -> Result<Self> {
        let mut soup = Self::default();
        for item in items {
            let Some(mesh) = item.world_mesh(limits)? else {
                continue;
            };
            let base = u32::try_from(soup.p.len()).unwrap_or(u32::MAX);
            soup.p
                .extend(mesh.positions().iter().map(|p| [p.x, p.y, p.z]));
            soup.t.extend(
                mesh.triangles()
                    .iter()
                    .map(|t| [t[0] + base, t[1] + base, t[2] + base]),
            );
        }
        Ok(soup)
    }

    /// Whether there are no triangles.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.t.is_empty()
    }

    /// The vertex `i`; the origin for an index out of range.
    fn at(&self, i: u32) -> [f64; 3] {
        self.p.get(i as usize).copied().unwrap_or([0.0; 3])
    }

    /// The signed volume: positive for a mesh wound counterclockwise seen from outside.
    #[must_use]
    pub fn volume(&self) -> f64 {
        self.t
            .iter()
            .map(|t| {
                let (a, b, c) = (self.at(t[0]), self.at(t[1]), self.at(t[2]));
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    }

    /// The bounding box, minimum then maximum; `None` without vertices.
    #[must_use]
    pub fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        let first = *self.p.first()?;
        let mut b = (first, first);
        for p in &self.p {
            b.0 = [b.0[0].min(p[0]), b.0[1].min(p[1]), b.0[2].min(p[2])];
            b.1 = [b.1[0].max(p[0]), b.1[1].max(p[1]), b.1[2].max(p[2])];
        }
        Some(b)
    }

    /// The mesh with the triangles that are not degenerate.
    ///
    /// # Errors
    /// The validation of the mesh.
    pub fn to_mesh(&self, limits: &Limits) -> Result<TriMesh> {
        let positions = self
            .p
            .iter()
            .map(|p| Point3::new(p[0], p[1], p[2]))
            .collect();
        TriMesh::new(positions, self.t.clone(), limits)
    }
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// A vertical prism: a footprint between two horizontal planes.
#[derive(Debug, Clone, PartialEq)]
pub struct Prism {
    /// The height of the bottom plane.
    pub z0: f64,
    /// The height of the top plane.
    pub z1: f64,
    /// The outer loop, counterclockwise, without repeated or collinear points.
    pub outer: Vec<[f64; 2]>,
    /// The holes, clockwise.
    pub holes: Vec<Vec<[f64; 2]>>,
}

/// The signed area of a loop, positive when counterclockwise.
#[must_use]
pub fn area(points: &[[f64; 2]]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a[0] * b[1] - a[1] * b[0]
        })
        .sum::<f64>()
        / 2.0
}

/// The loop without points that repeat the previous one or lie on the line of their neighbors.
fn simplify(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::new();
    for p in points {
        if out
            .last()
            .is_none_or(|q| (q[0] - p[0]).hypot(q[1] - p[1]) > SNAP)
        {
            out.push(*p);
        }
    }
    while out.len() > 1
        && out
            .first()
            .zip(out.last())
            .is_some_and(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) <= SNAP)
    {
        out.pop();
    }
    loop {
        let n = out.len();
        if n < 4 {
            return out;
        }
        let drop = (0..n).find(|&i| {
            let (a, b, c) = (out[(i + n - 1) % n], out[i], out[(i + 1) % n]);
            let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
            let reach = (c[0] - a[0]).hypot(c[1] - a[1]);
            cross.abs() <= 1.0e-7 * reach.max(1.0)
        });
        match drop {
            Some(i) => {
                out.remove(i);
            }
            None => return out,
        }
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a coordinate over 1e-6 m grid, within the model's range of 1e5 m"
)]
/// The boundary loops of the triangles `picked` seen in plan, oriented so that the outer loops
/// are counterclockwise.
fn loops(soup: &Soup, picked: &[usize], flip: bool) -> Option<Vec<Vec<[f64; 2]>>> {
    let mut ids: HashMap<(i64, i64), usize> = HashMap::new();
    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut id_of = |p: [f64; 3]| -> usize {
        let key = ((p[0] / SNAP).round() as i64, (p[1] / SNAP).round() as i64);
        *ids.entry(key).or_insert_with(|| {
            points.push([p[0], p[1]]);
            points.len() - 1
        })
    };
    let mut edges = Edges::new();
    for &k in picked {
        let t = soup.t.get(k)?;
        let v = [
            id_of(soup.at(t[0])),
            id_of(soup.at(t[1])),
            id_of(soup.at(t[2])),
        ];
        for (a, b) in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
            let (a, b) = if flip { (b, a) } else { (a, b) };
            add_edge(&mut edges, a, b);
        }
    }
    rings(&points, &edges)
}

/// Directed edges between points by index, with how often each remains after opposite ones cancel.
type Edges = HashMap<(usize, usize), i32>;

/// Adds the edge from `a` to `b`, which cancels one from `b` to `a`.
fn add_edge(edges: &mut Edges, a: usize, b: usize) {
    if a == b {
        return;
    }
    if let Some(count) = edges.get_mut(&(b, a)) {
        *count -= 1;
    } else {
        *edges.entry((a, b)).or_insert(0) += 1;
    }
}

/// The closed rings the remaining `edges` make; `None` when they do not close.
fn rings(points: &[[f64; 2]], edges: &Edges) -> Option<Vec<Vec<[f64; 2]>>> {
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    for ((a, b), count) in edges {
        if *count > 0 {
            next.entry(*a).or_default().push(*b);
        }
    }
    let mut out = Vec::new();
    let mut starts: Vec<usize> = next.keys().copied().collect();
    starts.sort_unstable();
    for start in starts {
        while let Some(first) = next.get_mut(&start).and_then(Vec::pop) {
            let mut ring = vec![start];
            let mut current = first;
            while current != start {
                ring.push(current);
                current = next.get_mut(&current).and_then(Vec::pop)?;
                if ring.len() > points.len() + 1 {
                    return None;
                }
            }
            let ring = simplify(&ring.iter().map(|&i| points[i]).collect::<Vec<_>>());
            if ring.len() >= 3 {
                out.push(ring);
            }
        }
    }
    Some(out)
}

/// Recognizes a closed vertical prism: every face horizontal or vertical, one bottom and one top
/// plane, and a volume equal to the footprint times the height.
#[must_use]
pub fn prism(soup: &Soup) -> Option<Prism> {
    let (mut bottom, mut top) = (Vec::new(), Vec::new());
    for (k, t) in soup.t.iter().enumerate() {
        let (a, b, c) = (soup.at(t[0]), soup.at(t[1]), soup.at(t[2]));
        let n = cross(sub(b, a), sub(c, a));
        let len = dot(n, n).sqrt();
        if len < 1.0e-12 {
            continue;
        }
        let nz = n[2] / len;
        if nz < -(1.0 - FLAT) {
            bottom.push(k);
        } else if nz > 1.0 - FLAT {
            top.push(k);
        } else if nz.abs() > FLAT {
            return None;
        }
    }
    let plane = |picked: &[usize]| -> Option<f64> {
        let zs: Vec<f64> = picked
            .iter()
            .flat_map(|&k| soup.t.get(k).into_iter().flatten().map(|&i| soup.at(i)[2]))
            .collect();
        let (lo, hi) = zs
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), z| (l.min(*z), h.max(*z)));
        (!zs.is_empty() && hi - lo <= 1.0e-5).then_some((lo + hi) / 2.0)
    };
    let (z0, z1) = (plane(&bottom)?, plane(&top)?);
    if z1 - z0 <= 1.0e-6 {
        return None;
    }
    // Seen from below a bottom face runs clockwise; flipped, the outer loop is counterclockwise.
    let mut rings = loops(soup, &bottom, true)?;
    rings.sort_by(|a, b| area(b).abs().total_cmp(&area(a).abs()));
    let outer = rings.first()?.clone();
    if area(&outer) <= 0.0 {
        return None;
    }
    let holes: Vec<Vec<[f64; 2]>> = rings.into_iter().skip(1).collect();
    if holes.iter().any(|h| area(h) >= 0.0) {
        return None;
    }
    let footprint = area(&outer) + holes.iter().map(|h| area(h)).sum::<f64>();
    let expected = footprint * (z1 - z0);
    let volume = soup.volume();
    if (volume - expected).abs() > REL * expected.abs().max(1.0e-9) {
        return None;
    }
    Some(Prism {
        z0,
        z1,
        outer,
        holes,
    })
}

/// The most triangles, and the most planes of horizontal faces, of a body read as a notched wall.
const MAX_NOTCHED: (usize, usize) = (4096, 64);

/// The share of the height of a wall that a slab may take whole.
const MAX_COVERED: f64 = 0.2;

/// The section of a body of vertical and horizontal faces at the height `z`, between its horizontal
/// planes. Faces shared by two parts of the body (the layers of a wall) cancel, also where one part
/// divides its face at other points than the other.
fn section(soup: &Soup, z: f64) -> Option<Vec<Vec<[f64; 2]>>> {
    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut id_of = |p: [f64; 2]| -> usize {
        let near = |q: &[f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]) <= SNAP;
        points.iter().position(near).unwrap_or_else(|| {
            points.push(p);
            points.len() - 1
        })
    };
    let mut segments: Vec<(usize, usize)> = Vec::new();
    for t in &soup.t {
        let v = [soup.at(t[0]), soup.at(t[1]), soup.at(t[2])];
        let n = cross(sub(v[1], v[0]), sub(v[2], v[0]));
        let crossings: Vec<[f64; 2]> = [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])]
            .into_iter()
            .filter(|(a, b)| (a[2] > z) != (b[2] > z))
            .map(|(a, b)| {
                let f = (z - a[2]) / (b[2] - a[2]);
                [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
            })
            .collect();
        let [p, q] = crossings[..] else { continue };
        // The body lies on the left: the outward normal points to the right of the edge.
        let forward = (q[0] - p[0]) * -n[1] + (q[1] - p[1]) * n[0] >= 0.0;
        let (p, q) = if forward { (p, q) } else { (q, p) };
        segments.push((id_of(p), id_of(q)));
    }
    let mut edges = Edges::new();
    for (a, b) in segments {
        let (p, q) = (*points.get(a)?, *points.get(b)?);
        let d = [q[0] - p[0], q[1] - p[1]];
        let length = d[0].hypot(d[1]);
        if length <= SNAP {
            continue;
        }
        let mut on: Vec<(f64, usize)> = points
            .iter()
            .enumerate()
            .filter(|(_, r)| ((r[0] - p[0]) * d[1] - (r[1] - p[1]) * d[0]).abs() <= SNAP * length)
            .map(|(i, r)| (((r[0] - p[0]) * d[0] + (r[1] - p[1]) * d[1]) / length, i))
            .filter(|(s, _)| *s > SNAP && *s < length - SNAP)
            .collect();
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut from = a;
        for (_, i) in on {
            add_edge(&mut edges, from, i);
            from = i;
        }
        add_edge(&mut edges, from, b);
    }
    rings(&points, &edges)
}

/// The extent of `points` along the direction `u`.
fn extent(points: &[[f64; 2]], u: [f64; 2]) -> (f64, f64) {
    points
        .iter()
        .map(|p| p[0] * u[0] + p[1] * u[1])
        .fold((f64::MAX, f64::MIN), |(l, h), s| (l.min(s), h.max(s)))
}

/// The direction of the longest edge of a loop.
fn main_direction(points: &[[f64; 2]]) -> Option<[f64; 2]> {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            ([b[0] - a[0], b[1] - a[1]], (b[0] - a[0]).hypot(b[1] - a[1]))
        })
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .filter(|(_, l)| *l > SNAP)
        .map(|(d, l)| [d[0] / l, d[1] / l])
}

/// The wall a body with notches along it was before slabs were let into it: every face vertical or
/// horizontal, and at every height one closed section that runs the whole length, so an opening
/// through the wall is not taken for a notch. Only at the very top or bottom, over at most
/// [`MAX_COVERED`] of the height, may less than that be left: a slab on both sides of a wall ends
/// all of it but what lies in the neighbors. The footprint is the largest section.
#[must_use]
pub fn notched(soup: &Soup) -> Option<Prism> {
    if soup.t.len() > MAX_NOTCHED.0 {
        return None;
    }
    let mut levels: Vec<f64> = Vec::new();
    for t in &soup.t {
        let (a, b, c) = (soup.at(t[0]), soup.at(t[1]), soup.at(t[2]));
        let n = cross(sub(b, a), sub(c, a));
        let len = dot(n, n).sqrt();
        if len < 1.0e-12 {
            continue;
        }
        let nz = (n[2] / len).abs();
        if nz > 1.0 - FLAT {
            levels.push(a[2]);
        } else if nz > FLAT {
            return None;
        }
    }
    levels.sort_by(f64::total_cmp);
    levels.dedup_by(|a, b| (*a - *b).abs() <= 1.0e-5);
    if levels.len() < 2 || levels.len() > MAX_NOTCHED.1 {
        return None;
    }
    let mut sections = Vec::new();
    let mut volume = 0.0;
    for pair in levels.windows(2) {
        let found = section(soup, f64::midpoint(pair[0], pair[1]))?;
        if found.iter().any(|r| area(r) <= 0.0) {
            return None;
        }
        volume += found.iter().map(|r| area(r)).sum::<f64>() * (pair[1] - pair[0]);
        sections.push(found);
    }
    if (volume - soup.volume()).abs() > REL * volume.abs().max(1.0e-9) {
        return None;
    }
    let outer = sections
        .iter()
        .flatten()
        .max_by(|a, b| area(a).total_cmp(&area(b)))?
        .clone();
    let u = main_direction(&outer)?;
    let (from, to) = extent(&outer, u);
    let (low, high) = extent(&outer, [-u[1], u[0]]);
    // At a corner the notch shortens the section by the thickness of the neighbor.
    let reach = 2.0 * (high - low);
    if to - from <= reach {
        return None;
    }
    let (z0, z1) = (*levels.first()?, *levels.last()?);
    for (rings, pair) in sections.iter().zip(levels.windows(2)) {
        let whole = matches!(&rings[..], [ring] if {
            let (a, b) = extent(ring, u);
            a - from <= reach && to - b <= reach
        });
        let at_end = pair[0] <= z0 || pair[1] >= z1;
        if !whole && !(at_end && pair[1] - pair[0] <= MAX_COVERED * (z1 - z0)) {
            return None;
        }
    }
    Some(Prism {
        z0,
        z1,
        outer,
        holes: Vec::new(),
    })
}

/// The strip of a wall whose footprint has more than four corners, because its layers meet those of
/// its neighbors in steps or it ends in a point at a node of several walls: two long sides that
/// cover most of the length, and ends where the middle line leaves the footprint.
fn stepped_strip(points: &[[f64; 2]]) -> Option<Strip> {
    let u = main_direction(points)?;
    let v = [-u[1], u[0]];
    let (from, to) = extent(points, u);
    let (low, high) = extent(points, v);
    let (length, thickness) = (to - from, high - low);
    if thickness <= SNAP || length <= thickness || area(points) < 0.6 * length * thickness {
        return None;
    }
    let n = points.len();
    let edge = |i: usize| {
        let local = |p: [f64; 2]| [p[0] * u[0] + p[1] * u[1], p[0] * v[0] + p[1] * v[1]];
        (local(points[i]), local(points[(i + 1) % n]))
    };
    let side = |at: f64| -> f64 {
        (0..n)
            .map(edge)
            .filter(|(a, b)| (a[1] - at).abs() <= SNAP * 10.0 && (b[1] - at).abs() <= SNAP * 10.0)
            .map(|(a, b)| (a[0] - b[0]).abs())
            .sum()
    };
    if side(low) < 0.5 * length || side(high) < 0.5 * length {
        return None;
    }
    let middle = f64::midpoint(low, high);
    let mut ends: Vec<(f64, bool)> = (0..n)
        .map(edge)
        .filter(|(a, b)| (a[1] > middle) != (b[1] > middle))
        .map(|(a, b)| {
            let f = (middle - a[1]) / (b[1] - a[1]);
            // An end narrower than the wall is let into a neighbor: it joins, as a slanted one.
            let across = (b[1] - a[1]).abs();
            let square = (b[0] - a[0]).abs() <= REL * across && across >= 0.9 * thickness;
            (a[0] + (b[0] - a[0]) * f, square)
        })
        .collect();
    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ((s0, start_square), (s1, end_square)) = (*ends.first()?, *ends.last()?);
    let at = |s: f64| [u[0] * s + v[0] * middle, u[1] * s + v[1] * middle];
    Some(Strip {
        start: at(s0),
        end: at(s1),
        thickness,
        start_square,
        end_square,
    })
}

/// A strip footprint: two parallel long sides with an end across each, which may be slanted (a
/// wall mitered at its corners). The middle line runs between the middles of the two ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    /// The start of the middle line.
    pub start: [f64; 2],
    /// The end of the middle line.
    pub end: [f64; 2],
    /// The distance between the long sides.
    pub thickness: f64,
    /// Whether the start end is square to the long sides.
    pub start_square: bool,
    /// Whether the end end is square to the long sides.
    pub end_square: bool,
}

/// The strip a loop is, if it is one: four points with a parallel pair of sides, or the footprint
/// of a wall that is stepped or pointed at its ends.
#[must_use]
pub fn strip(points: &[[f64; 2]]) -> Option<Strip> {
    let [a, b, c, d] = points else {
        return stepped_strip(points);
    };
    let edge = |p: [f64; 2], q: [f64; 2]| [q[0] - p[0], q[1] - p[1]];
    let len = |e: [f64; 2]| e[0].hypot(e[1]);
    let e = [edge(*a, *b), edge(*b, *c), edge(*c, *d), edge(*d, *a)];
    let l = [len(e[0]), len(e[1]), len(e[2]), len(e[3])];
    if l.iter().any(|x| *x <= SNAP) {
        return None;
    }
    let parallel =
        |i: usize, j: usize| (e[i][0] * e[j][1] - e[i][1] * e[j][0]).abs() / (l[i] * l[j]) <= REL;
    // The long sides are the parallel pair; when both pairs are parallel, the longer pair.
    let sides = match (parallel(0, 2), parallel(1, 3)) {
        (true, true) => {
            if l[0] + l[2] >= l[1] + l[3] {
                0
            } else {
                1
            }
        }
        (true, false) => 0,
        (false, true) => 1,
        (false, false) => return None,
    };
    let p = [*a, *b, *c, *d];
    // Side `sides` runs p[sides]->p[sides+1] and p[sides+2]->p[sides+3]; the ends are between.
    let s0 = [p[sides], p[(sides + 1) % 4]];
    let s1 = [p[(sides + 2) % 4], p[(sides + 3) % 4]];
    let dir = edge(s0[0], s0[1]);
    let dl = len(dir);
    let u = [dir[0] / dl, dir[1] / dl];
    // The distance of the second side from the first.
    let thickness = ((s1[0][0] - s0[0][0]) * -u[1] + (s1[0][1] - s0[0][1]) * u[0]).abs();
    if thickness <= SNAP {
        return None;
    }
    let mid = |p: [f64; 2], q: [f64; 2]| [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
    // The end across the near ends of the two sides, and the one across the far ends.
    let (near, far) = (mid(s0[0], s1[1]), mid(s0[1], s1[0]));
    let square = |x: [f64; 2], y: [f64; 2]| {
        let v = edge(x, y);
        let vl = len(v);
        vl > 0.0 && (v[0] * u[0] + v[1] * u[1]).abs() / vl <= REL
    };
    Some(Strip {
        start: near,
        end: far,
        thickness,
        start_square: square(s0[0], s1[1]),
        end_square: square(s0[1], s1[0]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box from (0,0,0) to (4,0.2,3) as twelve triangles, wound outward.
    pub(crate) fn cuboid(x: f64, y: f64, z: f64) -> Soup {
        let p = vec![
            [0.0, 0.0, 0.0],
            [x, 0.0, 0.0],
            [x, y, 0.0],
            [0.0, y, 0.0],
            [0.0, 0.0, z],
            [x, 0.0, z],
            [x, y, z],
            [0.0, y, z],
        ];
        let t = vec![
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ];
        Soup { p, t }
    }

    #[test]
    fn a_box_is_a_prism_with_a_rectangular_footprint() {
        let soup = cuboid(4.0, 0.2, 3.0);
        assert!((soup.volume() - 2.4).abs() < 1e-9);
        let prism = prism(&soup).expect("prism");
        assert!((prism.z0).abs() < 1e-9 && (prism.z1 - 3.0).abs() < 1e-9);
        assert_eq!(prism.outer.len(), 4);
        assert!(area(&prism.outer) > 0.0);
        let strip = strip(&prism.outer).expect("strip");
        assert!((strip.thickness - 0.2).abs() < 1e-9);
        let length = (strip.end[0] - strip.start[0]).hypot(strip.end[1] - strip.start[1]);
        assert!((length - 4.0).abs() < 1e-9);
        assert!(strip.start_square && strip.end_square);
    }

    #[test]
    fn a_mitered_wall_is_a_strip_with_slanted_ends() {
        // Long sides 0 and 0.2 from the axis, the start cut at 45 degrees.
        let outer = [[0.1, -0.1], [4.0, -0.1], [3.9, 0.1], [0.0, 0.1]];
        let strip = strip(&outer).expect("strip");
        assert!((strip.thickness - 0.2).abs() < 1e-9);
        assert!(!strip.start_square && !strip.end_square);
        assert!((strip.start[0] - 0.05).abs() < 1e-9 && strip.start[1].abs() < 1e-9);
    }

    #[test]
    fn a_wall_pointed_at_a_node_ends_where_its_middle_line_does() {
        let outer = [
            [0.06, -0.1],
            [4.0, -0.1],
            [4.0, 0.1],
            [0.06, 0.1],
            [0.0, 0.0],
        ];
        let strip = strip(&outer).expect("strip");
        assert!((strip.thickness - 0.2).abs() < 1e-9);
        // The line runs along the longer side, here against the x axis.
        assert!(strip.end[0].abs() < 1e-9 && (strip.start[0] - 4.0).abs() < 1e-9);
        assert!(strip.start_square && !strip.end_square);
        // An L is no wall.
        let l = [
            [0.0, 0.0],
            [4.0, 0.0],
            [4.0, 0.2],
            [0.2, 0.2],
            [0.2, 3.0],
            [0.0, 3.0],
        ];
        assert!(super::strip(&l).is_none());
    }

    #[test]
    fn a_slanted_top_is_not_a_prism() {
        let mut soup = cuboid(4.0, 0.2, 3.0);
        soup.p[6][2] = 4.0;
        soup.p[7][2] = 4.0;
        assert!(prism(&soup).is_none());
    }
}
