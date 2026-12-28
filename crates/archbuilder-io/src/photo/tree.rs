//! The tree of boxes that finds the first face on a ray. `arc_mesh::MeshBvh` answers exact
//! questions about a mesh; a picture asks hundreds of millions of rough ones, so this tree is cut
//! where it is cheapest to search and searched from the near side.

use arc_mesh::TriMesh;

use super::{V, cross, dot, sub};

/// The most triangles of a leaf, and the depth from which halves are cut without choice.
const LEAF: usize = 4;
const DEEP: u32 = 48;
/// The places tried for a cut along an axis.
const BINS: usize = 12;
/// The boxes that wait during a search: one for each level of the deepest tree.
const STACK: usize = 96;

#[derive(Debug, Clone, Copy)]
struct Bounds {
    lo: V,
    hi: V,
}

impl Bounds {
    const NONE: Self = Self {
        lo: [f64::INFINITY; 3],
        hi: [f64::NEG_INFINITY; 3],
    };

    fn with(self, other: Self) -> Self {
        Self {
            lo: [0, 1, 2].map(|k| self.lo[k].min(other.lo[k])),
            hi: [0, 1, 2].map(|k| self.hi[k].max(other.hi[k])),
        }
    }

    fn middle(&self, axis: usize) -> f64 {
        f64::midpoint(self.lo[axis], self.hi[axis])
    }

    /// Half the area of the box; nothing for one without content.
    fn area(&self) -> f64 {
        let d = sub(self.hi, self.lo);
        if d[0] < 0.0 {
            0.0
        } else {
            d[0] * d[1] + d[1] * d[2] + d[2] * d[0]
        }
    }

    /// Where the ray from `from` enters the box, when it does before `most`; `inverse` is one
    /// over its direction.
    fn enter(&self, from: V, inverse: V, most: f64) -> Option<f64> {
        let (mut near, mut far) = (0.0_f64, most);
        for k in 0..3 {
            let a = (self.lo[k] - from[k]) * inverse[k];
            let b = (self.hi[k] - from[k]) * inverse[k];
            // `min` and `max` pass over the undefined distance of a ray in the plane of a side.
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        (near <= far * (1.0 + 1.0e-12)).then_some(near)
    }
}

/// A box of the tree: a leaf with `count` faces from `link` on, or the parent of the next box and
/// the one at `link`.
#[derive(Debug, Clone, Copy)]
struct Node {
    bounds: Bounds,
    link: usize,
    count: usize,
}

/// A triangle: a corner, the edges from it and its place in the mesh.
#[derive(Debug, Clone, Copy)]
struct Face {
    corner: V,
    edges: [V; 2],
    triangle: usize,
}

impl Face {
    fn meet(&self, from: V, d: V) -> Option<f64> {
        let [e1, e2] = self.edges;
        let p = cross(d, e2);
        let across = dot(e1, p);
        if across.abs() < 1.0e-14 {
            return None;
        }
        let s = sub(from, self.corner);
        let u = dot(s, p) / across;
        // A hair wider than the triangle: no light comes in between two of them.
        if !(-1.0e-9..=1.0 + 1.0e-9).contains(&u) {
            return None;
        }
        let q = cross(s, e1);
        let v = dot(d, q) / across;
        (v >= -1.0e-9 && u + v <= 1.0 + 1.0e-9).then(|| dot(e2, q) / across)
    }
}

/// The tree over the triangles of a mesh.
pub(super) struct Tree {
    nodes: Vec<Node>,
    faces: Vec<Face>,
}

/// The cheapest cut of `items`: the axis and the middle up to which they go to the first half.
fn cut(items: &[(Bounds, Face)], whole: &Bounds) -> Option<(usize, f64)> {
    let mut middles = Bounds::NONE;
    for (b, _) in items {
        let m = [0, 1, 2].map(|k| b.middle(k));
        middles = middles.with(Bounds { lo: m, hi: m });
    }
    let mut best: Option<(f64, usize, f64)> = None;
    for axis in 0..3 {
        let (lo, wide) = (middles.lo[axis], middles.hi[axis] - middles.lo[axis]);
        if wide <= 1.0e-9 {
            continue;
        }
        let mut bins = [(Bounds::NONE, 0.0_f64); BINS];
        for (b, _) in items {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss,
                reason = "a small number"
            )]
            let at = ((b.middle(axis) - lo) / wide * BINS as f64) as usize;
            if let Some(bin) = bins.get_mut(at.min(BINS - 1)) {
                *bin = (bin.0.with(*b), bin.1 + 1.0);
            }
        }
        for (k, share) in (1..BINS).zip(1_u32..) {
            let half = |bins: &[(Bounds, f64)]| {
                let (b, n) = bins.iter().fold((Bounds::NONE, 0.0), |(b, n), bin| {
                    (b.with(bin.0), n + bin.1)
                });
                (b.area() * n, n)
            };
            let (first, second) = bins.split_at(k);
            let ((a, n), (b, m)) = (half(first), half(second));
            if n > 0.0 && m > 0.0 && best.is_none_or(|(cost, ..)| a + b < cost) {
                #[allow(clippy::cast_precision_loss, reason = "a small number")]
                let place = lo + wide * f64::from(share) / BINS as f64;
                best = Some((a + b, axis, place));
            }
        }
    }
    #[allow(clippy::cast_precision_loss, reason = "a count of triangles")]
    let uncut = whole.area() * items.len() as f64;
    best.filter(|(cost, ..)| items.len() > 4 * LEAF || *cost < uncut)
        .map(|(_, axis, place)| (axis, place))
}

impl Tree {
    pub(super) fn new(mesh: &TriMesh) -> Self {
        let positions = mesh.positions();
        let mut items: Vec<(Bounds, Face)> = mesh
            .triangles()
            .iter()
            .enumerate()
            .filter_map(|(triangle, t)| {
                let corner = |i: u32| {
                    let p = positions.get(usize::try_from(i).ok()?)?;
                    Some([p.x, p.y, p.z])
                };
                let corners = [corner(t[0])?, corner(t[1])?, corner(t[2])?];
                let bounds = corners
                    .into_iter()
                    .fold(Bounds::NONE, |b, p| b.with(Bounds { lo: p, hi: p }));
                let [a, b, c] = corners;
                let face = Face {
                    corner: a,
                    edges: [sub(b, a), sub(c, a)],
                    triangle,
                };
                Some((bounds, face))
            })
            .collect();
        let mut nodes: Vec<Node> = Vec::new();
        // The items of a box, the parent whose second half it is, and its depth.
        let mut jobs = vec![(0, items.len(), None::<usize>, 0_u32)];
        while let Some((start, end, parent, depth)) = jobs.pop() {
            let here = nodes.len();
            if let Some(node) = parent.and_then(|p| nodes.get_mut(p)) {
                node.link = here;
            }
            let range = items.get_mut(start..end).unwrap_or_default();
            let bounds = range.iter().fold(Bounds::NONE, |b, i| b.with(i.0));
            let count = range.len();
            let place = if count <= LEAF {
                None
            } else if depth >= DEEP {
                Some(count / 2)
            } else {
                cut(range, &bounds).map(|(axis, place)| {
                    let mut first = 0;
                    for k in 0..count {
                        if range.get(k).is_some_and(|i| i.0.middle(axis) < place) {
                            range.swap(first, k);
                            first += 1;
                        }
                    }
                    first
                })
            };
            // Faces at one place cannot be cut apart: they stay together.
            let place = place.filter(|p| *p > 0 && *p < count);
            nodes.push(Node {
                bounds,
                link: start,
                count: if place.is_some() { 0 } else { count },
            });
            if let Some(place) = place {
                jobs.push((start + place, end, Some(here), depth + 1));
                jobs.push((start, start + place, None, depth + 1));
            }
        }
        Self {
            nodes,
            faces: items.into_iter().map(|(_, f)| f).collect(),
        }
    }

    /// The first triangle from `from` along the unit vector `d` before `most`, and how far it is.
    pub(super) fn first(&self, from: V, d: V, most: f64) -> Option<(usize, f64)> {
        let inverse = d.map(|v| 1.0 / v);
        let mut best = None;
        let mut reach = most;
        let mut stack = [(0_usize, 0.0_f64); STACK];
        let mut waiting = 0;
        let mut at = Some(0);
        self.nodes.first()?.bounds.enter(from, inverse, reach)?;
        loop {
            let Some(here) = at.take() else {
                if waiting == 0 {
                    return best;
                }
                waiting -= 1;
                let (node, near) = stack.get(waiting).copied()?;
                if near <= reach {
                    at = Some(node);
                }
                continue;
            };
            let node = self.nodes.get(here)?;
            if node.count > 0 {
                for face in self.faces.get(node.link..node.link + node.count)? {
                    if let Some(far) = face.meet(from, d).filter(|t| *t > 0.0 && *t < reach) {
                        reach = far;
                        best = Some((face.triangle, far));
                    }
                }
                continue;
            }
            let enter = |k: usize| {
                let near = self.nodes.get(k)?.bounds.enter(from, inverse, reach)?;
                Some((k, near))
            };
            let mut wait = |node| {
                if let Some(slot) = stack.get_mut(waiting) {
                    *slot = node;
                    waiting += 1;
                }
            };
            at = match (enter(here + 1), enter(node.link)) {
                (Some(a), Some(b)) => {
                    let (near, far) = if a.1 <= b.1 { (a, b) } else { (b, a) };
                    wait(far);
                    Some(near.0)
                }
                (a, b) => a.or(b).map(|n| n.0),
            };
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use arc_base::Limits;
    use arc_base::math::{Point3, Vector3};
    use arc_mesh::{MeshBvh, Ray};

    use super::*;
    use crate::photo::unit;

    #[test]
    fn it_finds_what_the_exact_tree_finds() {
        let mut z = 7_u64;
        let mut roll = || {
            z = z
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            f64::from(u32::try_from(z >> 33).unwrap()) / f64::from(1_u32 << 31)
        };
        let mut positions = Vec::new();
        for _ in 0..400 {
            let at = [roll() * 10.0, roll() * 10.0, roll() * 3.0];
            for _ in 0..3 {
                positions.push(Point3::new(at[0] + roll(), at[1] + roll(), at[2] + roll()));
            }
        }
        let triangles = (0..400).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect();
        let mesh = TriMesh::new(positions, triangles, &Limits::DEFAULT).unwrap();
        let (tree, exact) = (
            Tree::new(&mesh),
            MeshBvh::build(&mesh, &Limits::DEFAULT).unwrap(),
        );
        let mut found = 0;
        for k in 0..2000 {
            let from = [roll() * 12.0 - 1.0, roll() * 12.0 - 1.0, roll() * 5.0 - 1.0];
            let mut d = unit([roll() - 0.5, roll() - 0.5, roll() - 0.5]);
            if k % 5 == 0 {
                d = [0.0, 0.0, if d[2] > 0.0 { 1.0 } else { -1.0 }];
            }
            let ray = Ray::new(Point3::from(from), Vector3::from(d)).unwrap();
            let there = exact.first_hit(&ray).unwrap().map(|h| h.triangle as usize);
            let here = tree.first(from, d, f64::INFINITY).map(|h| h.0);
            assert_eq!(here, there, "{from:?} {d:?}");
            found += usize::from(here.is_some());
        }
        assert!(found > 100, "{found}");
    }
}
