//! A linear elastic solver for space frames: prismatic Euler-Bernoulli members, forces at nodes,
//! uniform loads along members, fixed degrees of freedom at supports. Units are SI.

use arc_base::math::{Point3, Vector3};

/// The most nodes a solve takes.
pub const MAX_NODES: usize = 2000;

/// One member.
#[derive(Debug, Clone, Copy)]
pub struct Member {
    /// The start node.
    pub a: usize,
    /// The end node.
    pub b: usize,
    /// A direction across the axis: the section's width.
    pub across: Vector3,
    /// Axial stiffness, N.
    pub ea: f64,
    /// Bending stiffness in the depth of the section, N m².
    pub ei_depth: f64,
    /// Bending stiffness in the width of the section, N m².
    pub ei_width: f64,
    /// Torsional stiffness, N m².
    pub gj: f64,
    /// The uniform load along the member in global axes, N/m.
    pub load: Vector3,
}

/// A frame and its loads.
#[derive(Debug, Clone, Default)]
pub struct Frame {
    /// The nodes.
    pub nodes: Vec<Point3>,
    /// The members.
    pub members: Vec<Member>,
    /// Supported nodes: how many degrees of freedom are held, 3 (pinned) or 6 (fixed).
    pub supports: Vec<(usize, usize)>,
    /// Forces at nodes, N.
    pub forces: Vec<(usize, Vector3)>,
}

/// The forces in one member.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MemberForces {
    /// The largest axial force, N; positive in tension.
    pub axial: f64,
    /// The largest shear at an end, N.
    pub shear: f64,
    /// The largest bending moment at an end or the middle, N m.
    pub moment: f64,
    /// How far the middle sags from the straight line between the ends, m.
    pub deflection: f64,
}

/// The parts a member is divided in for [`Station`]s.
pub const PARTS: u8 = 10;

/// The forces and the displacement at one point of a member. In the two planes of the section: the
/// first along its width, the second along its depth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Station {
    /// The axial force, N; positive in tension.
    pub axial: f64,
    /// The shear along the width and the depth, N.
    pub shear: [f64; 2],
    /// The bending moment in the plane of the width and in that of the depth, N m; positive when
    /// the fibers on the negative side of the axis are in tension.
    pub moment: [f64; 2],
    /// How far the point moves, in global axes, m.
    pub moved: Vector3,
}

/// The stations of a member, from its start, and the directions of its width and depth.
#[derive(Debug, Clone)]
pub struct Along {
    /// [`PARTS`] and one stations.
    pub stations: Vec<Station>,
    /// The directions of the width and of the depth.
    pub planes: [Vector3; 2],
}

/// The result of a solve.
#[derive(Debug, Clone, Default)]
pub struct Solution {
    /// The translation of each node, m.
    pub displacements: Vec<Vector3>,
    /// The force each support exerts, N, in the order of the supports.
    pub reactions: Vec<Vector3>,
    /// The moment each support exerts, N m, in the order of the supports; none at pinned ones.
    pub moments: Vec<Vector3>,
    /// The forces of each member, in the order of the members.
    pub members: Vec<MemberForces>,
    /// The forces along each member, in the order of the members.
    pub along: Vec<Along>,
}

type Local = [[f64; 12]; 12];

struct Element {
    k: Local,
    /// Local x, y (width), z (depth).
    r: [Vector3; 3],
    length: f64,
    /// The equivalent nodal forces of the uniform load, local.
    q: [f64; 12],
    w: [f64; 3],
    dof: [usize; 12],
}

fn element(m: &Member, nodes: &[Point3], order: &[usize]) -> Option<Element> {
    let axis = nodes.get(m.b)? - nodes.get(m.a)?;
    let l = axis.norm();
    if !(l > 1.0e-6 && l.is_finite()) {
        return None;
    }
    let x = axis / l;
    let mut y = m.across - x * m.across.dot(&x);
    if y.norm() < 1.0e-6 {
        let other = if x.z.abs() > 0.9 {
            Vector3::y()
        } else {
            Vector3::z()
        };
        y = other.cross(&x);
    }
    let y = y.normalize();
    let z = x.cross(&y);
    let mut k = [[0.0; 12]; 12];
    let mut add = |dofs: [usize; 4], v: [[f64; 4]; 4]| {
        for (i, row) in dofs.iter().zip(v) {
            for (j, value) in dofs.iter().zip(row) {
                if let Some(slot) = k.get_mut(*i).and_then(|r| r.get_mut(*j)) {
                    *slot += value;
                }
            }
        }
    };
    let bar = |dofs: [usize; 2], s: f64| {
        (
            [dofs[0], dofs[1], dofs[0], dofs[1]],
            [[s, -s, 0.0, 0.0], [-s, s, 0.0, 0.0], [0.0; 4], [0.0; 4]],
        )
    };
    for (dofs, v) in [bar([0, 6], m.ea / l), bar([3, 9], m.gj / l)] {
        add(dofs, v);
    }
    // `s` is the sense of the rotation against the slope in that plane.
    let bending = |ei: f64, s: f64| {
        let (a, b, c) = (12.0 * ei / (l * l * l), s * 6.0 * ei / (l * l), ei / l);
        [
            [a, b, -a, b],
            [b, 4.0 * c, -b, 2.0 * c],
            [-a, -b, a, -b],
            [b, 2.0 * c, -b, 4.0 * c],
        ]
    };
    add([1, 5, 7, 11], bending(m.ei_width, 1.0));
    add([2, 4, 8, 10], bending(m.ei_depth, -1.0));
    let w = [m.load.dot(&x), m.load.dot(&y), m.load.dot(&z)];
    let (half, twelfth) = (l / 2.0, l * l / 12.0);
    let [wx, wy, wz] = w;
    let q = [
        wx * half,
        wy * half,
        wz * half,
        0.0,
        -wz * twelfth,
        wy * twelfth,
        wx * half,
        wy * half,
        wz * half,
        0.0,
        wz * twelfth,
        -wy * twelfth,
    ];
    let mut dof = [0; 12];
    for (i, slot) in dof.iter_mut().enumerate() {
        let node = if i < 6 { m.a } else { m.b };
        *slot = order.get(node)? * 6 + i % 6;
    }
    Some(Element {
        k,
        r: [x, y, z],
        length: l,
        q,
        w,
        dof,
    })
}

/// The local vector `v` in global axes (`back`) or the global one in local axes.
fn turn(r: &[Vector3; 3], v: &[f64; 12], back: bool) -> [f64; 12] {
    let mut out = [0.0; 12];
    for (block, chunk) in out.chunks_mut(3).zip(v.chunks(3)) {
        let &[a, b, c] = chunk else { continue };
        let t = if back {
            r[0] * a + r[1] * b + r[2] * c
        } else {
            let g = Vector3::new(a, b, c);
            Vector3::new(r[0].dot(&g), r[1].dot(&g), r[2].dot(&g))
        };
        block.copy_from_slice(&[t.x, t.y, t.z]);
    }
    out
}

/// The element matrix in global axes.
fn global(e: &Element) -> Local {
    // k_global = T^T k T, a column at a time.
    let mut half = [[0.0; 12]; 12];
    for (out, row) in half.iter_mut().zip(&e.k) {
        *out = turn(&e.r, row, true);
    }
    let mut out = [[0.0; 12]; 12];
    for j in 0..12 {
        let mut column = [0.0; 12];
        for (slot, row) in column.iter_mut().zip(&half) {
            *slot = row[j];
        }
        for (row, value) in out.iter_mut().zip(turn(&e.r, &column, true)) {
            row[j] = value;
        }
    }
    out
}

/// A symmetric matrix stored by rows from the first nonzero column to the diagonal.
pub(crate) struct Skyline {
    first: Vec<usize>,
    rows: Vec<Vec<f64>>,
}

impl Skyline {
    /// A matrix whose rows are stored from the first column to the diagonal.
    pub(crate) fn full(rows: Vec<Vec<f64>>) -> Self {
        Self {
            first: vec![0; rows.len()],
            rows,
        }
    }

    fn get(&self, i: usize, j: usize) -> f64 {
        j.checked_sub(self.first[i])
            .and_then(|k| self.rows[i].get(k))
            .copied()
            .unwrap_or(0.0)
    }

    /// Factors in place after Cholesky; `None` when a pivot vanishes (a mechanism).
    pub(crate) fn factored(mut self) -> Option<Self> {
        let n = self.rows.len();
        for i in 0..n {
            let first = self.first[i];
            let diagonal = self.get(i, i);
            for j in first..=i {
                let from = first.max(self.first[j]);
                let done: f64 = (from..j).map(|k| self.get(i, k) * self.get(j, k)).sum();
                let value = self.get(i, j) - done;
                let value = if i == j {
                    if value <= diagonal.abs() * 1.0e-10 {
                        return None;
                    }
                    value.sqrt()
                } else {
                    value / self.get(j, j)
                };
                self.rows[i][j - first] = value;
            }
        }
        Some(self)
    }

    /// What the loads `b` give once the matrix is factored.
    pub(crate) fn solve(&self, mut b: Vec<f64>) -> Vec<f64> {
        let n = b.len();
        for i in 0..n {
            let done: f64 = (self.first[i]..i).map(|k| self.get(i, k) * b[k]).sum();
            b[i] = (b[i] - done) / self.get(i, i);
        }
        for i in (0..n).rev() {
            b[i] /= self.get(i, i);
            let x = b[i];
            for (k, value) in b.iter_mut().enumerate().take(i).skip(self.first[i]) {
                *value -= self.get(i, k) * x;
            }
        }
        b
    }
}

/// The stations of `e` from its end forces `f` and displacements `d`, both local.
fn along(e: &Element, f: &[f64; 12], d: &[f64; 12]) -> Along {
    let l = e.length;
    let stations = (0..=PARTS)
        .map(|k| {
            let t = f64::from(k) / f64::from(PARTS);
            let x = t * l;
            let half = x * x / 2.0;
            // The shape between the ends: of their displacements and rotations, and of the load
            // on the held member (load x²(l-x)²/24EI, and k = 12EI/l³).
            let ends = [
                1.0 - 3.0 * t * t + 2.0 * t * t * t,
                l * (t - 2.0 * t * t + t * t * t),
                3.0 * t * t - 2.0 * t * t * t,
                l * (t * t * t - t * t),
            ];
            let bent = |at: [usize; 4], sense: f64, load: f64, k: f64| {
                ends[0] * d[at[0]]
                    + sense * ends[1] * d[at[1]]
                    + ends[2] * d[at[2]]
                    + sense * ends[3] * d[at[3]]
                    + load * l * (t * (1.0 - t)).powi(2) / (2.0 * k)
            };
            let moved = e.r[0] * (d[0] * (1.0 - t) + d[6] * t)
                + e.r[1] * bent([1, 5, 7, 11], 1.0, e.w[1], e.k[1][1])
                + e.r[2] * bent([2, 4, 8, 10], -1.0, e.w[2], e.k[2][2]);
            Station {
                axial: -f[0] - e.w[0] * x,
                shear: [f[1] + e.w[1] * x, f[2] + e.w[2] * x],
                moment: [
                    -f[5] + f[1] * x + e.w[1] * half,
                    f[4] + f[2] * x + e.w[2] * half,
                ],
                moved,
            }
        })
        .collect();
    Along {
        stations,
        planes: [e.r[1], e.r[2]],
    }
}

/// The forces the members need at the degrees of freedom, the forces of each member and those
/// along it.
fn member_forces(
    elements: &[Element],
    u: &[f64],
    size: usize,
) -> (Vec<f64>, Vec<MemberForces>, Vec<Along>) {
    let mut lines = Vec::with_capacity(elements.len());
    let mut internal = vec![0.0; size];
    let mut members = Vec::with_capacity(elements.len());
    for e in elements {
        let mut d = [0.0; 12];
        for (slot, at) in d.iter_mut().zip(e.dof) {
            *slot = u[at];
        }
        let d = turn(&e.r, &d, false);
        let mut f = [0.0; 12];
        for ((slot, row), q) in f.iter_mut().zip(&e.k).zip(e.q) {
            *slot = row.iter().zip(d).map(|(k, d)| k * d).sum::<f64>() - q;
        }
        for (at, value) in e.dof.iter().zip(turn(&e.r, &f, true)) {
            internal[*at] += value;
        }
        lines.push(along(e, &f, &d));
        let largest = |a: f64, b: f64| if a.abs() >= b.abs() { a } else { b };
        // The moment halfway: that of the start end and the load on the half.
        let eighth = e.length * e.length / 8.0;
        let middle_y = -f[4] - f[2] * e.length / 2.0 - e.w[2] * eighth;
        let middle_z = -f[5] + f[1] * e.length / 2.0 + e.w[1] * eighth;
        let moment = [
            f[4].hypot(f[5]),
            f[10].hypot(f[11]),
            middle_y.hypot(middle_z),
        ];
        // Hermite shape of the end rotations, and the sag of the held member under its own load.
        let held = |load: f64, stiffness: f64| load * e.length / (32.0 * stiffness);
        let sag_y = e.length / 8.0 * (d[5] - d[11]) + held(e.w[1], e.k[1][1]);
        let sag_z = -e.length / 8.0 * (d[4] - d[10]) + held(e.w[2], e.k[2][2]);
        members.push(MemberForces {
            deflection: sag_y.hypot(sag_z),
            axial: largest(-f[0], f[6]),
            shear: f[1].hypot(f[2]).max(f[7].hypot(f[8])),
            moment: moment.into_iter().fold(0.0, f64::max),
        });
    }
    (internal, members, lines)
}

/// A frame ready to be solved for any loads.
struct Ready {
    /// The place of each node in the matrix.
    order: Vec<usize>,
    elements: Vec<Element>,
    fixed: Vec<bool>,
    matrix: Skyline,
    /// The loads of the members.
    load: Vec<f64>,
}

impl Ready {
    /// What the loads `right` move, with what is held left where it is.
    fn moved(&self, mut right: Vec<f64>) -> Vec<f64> {
        for (value, held) in right.iter_mut().zip(&self.fixed) {
            if *held {
                *value = 0.0;
            }
        }
        self.matrix.solve(right)
    }

    fn add(&self, load: &mut [f64], forces: &[(usize, Vector3)]) -> Option<()> {
        for (node, f) in forces {
            let base = self.order.get(*node)? * 6;
            for (value, f) in load.get_mut(base..base + 3)?.iter_mut().zip(f.iter()) {
                *value += f;
            }
        }
        Some(())
    }
}

fn ready(frame: &Frame) -> Option<Ready> {
    let n = frame.nodes.len();
    if n == 0 || n > MAX_NODES || frame.members.is_empty() {
        return None;
    }
    // Numbering storey by storey keeps the matrix narrow.
    let mut by_height: Vec<usize> = (0..n).collect();
    by_height.sort_by(|a, b| {
        let (p, q) = (frame.nodes[*a], frame.nodes[*b]);
        p.z.total_cmp(&q.z)
            .then(p.y.total_cmp(&q.y))
            .then(p.x.total_cmp(&q.x))
    });
    let mut order = vec![0; n];
    for (new, old) in by_height.iter().enumerate() {
        order[*old] = new;
    }
    let elements: Vec<Element> = frame
        .members
        .iter()
        .map(|m| element(m, &frame.nodes, &order))
        .collect::<Option<_>>()?;
    let size = 6 * n;
    let mut fixed = vec![false; size];
    for (node, held) in &frame.supports {
        let base = order.get(*node)? * 6;
        fixed[base..base + (*held).min(6)].fill(true);
    }
    let mut first: Vec<usize> = (0..size).collect();
    for e in &elements {
        let low = e.dof.iter().copied().min()?;
        for d in e.dof {
            first[d] = first[d].min(low);
        }
    }
    let rows = (0..size).map(|i| vec![0.0; i - first[i] + 1]).collect();
    let mut matrix = Skyline { first, rows };
    let mut load = vec![0.0; size];
    for e in &elements {
        let k = global(e);
        for (i, row) in e.dof.iter().zip(&k) {
            for (j, value) in e.dof.iter().zip(row) {
                if j <= i && !fixed[*i] && !fixed[*j] {
                    matrix.rows[*i][j - matrix.first[*i]] += value;
                }
            }
        }
        for (d, f) in e.dof.iter().zip(turn(&e.r, &e.q, true)) {
            load[*d] += f;
        }
    }
    // A held degree of freedom is an identity row; its load goes straight into the support.
    for (i, held) in fixed.iter().enumerate() {
        if *held {
            let k = i - matrix.first[i];
            matrix.rows[i][k] = 1.0;
        }
    }
    Some(Ready {
        order,
        elements,
        fixed,
        matrix: matrix.factored()?,
        load,
    })
}

/// How far the nodes `asked` of `frame` move under each of `cases` alone, without the loads of the
/// members and the forces of the frame.
pub(crate) fn displacements(
    frame: &Frame,
    cases: &[Vec<(usize, Vector3)>],
    asked: &[usize],
) -> Option<Vec<Vec<Vector3>>> {
    let ready = ready(frame)?;
    cases
        .iter()
        .map(|forces| {
            let mut load = vec![0.0; ready.load.len()];
            ready.add(&mut load, forces)?;
            let u = ready.moved(load);
            asked
                .iter()
                .map(|node| {
                    let base = ready.order.get(*node)? * 6;
                    let v = u.get(base..base + 3)?;
                    Some(Vector3::new(v[0], v[1], v[2]))
                })
                .collect()
        })
        .collect()
}

/// Solves `frame`; `None` when it is empty, too large, or can move as a mechanism.
#[must_use]
pub fn solve(frame: &Frame) -> Option<Solution> {
    let n = frame.nodes.len();
    let ready = ready(frame)?;
    let mut load = ready.load.clone();
    ready.add(&mut load, &frame.forces)?;
    let u = ready.moved(load.clone());
    let (order, elements, size) = (&ready.order, &ready.elements, load.len());
    let (internal, members, along) = member_forces(elements, &u, size);
    let at = |v: &[f64], node: usize| {
        let base = order[node] * 6;
        Vector3::new(v[base], v[base + 1], v[base + 2])
    };
    // The nodal forces the members need, less what is applied, is what the support gives.
    let mut applied = vec![0.0; size];
    for (node, f) in &frame.forces {
        let base = order.get(*node)? * 6;
        applied[base] += f.x;
        applied[base + 1] += f.y;
        applied[base + 2] += f.z;
    }
    Some(Solution {
        displacements: (0..n).map(|i| at(&u, i)).collect(),
        reactions: frame
            .supports
            .iter()
            .map(|(node, _)| at(&internal, *node) - at(&applied, *node))
            .collect(),
        moments: frame
            .supports
            .iter()
            .map(|(node, held)| {
                let base = order[*node] * 6 + 3;
                if *held < 6 {
                    Vector3::zeros()
                } else {
                    Vector3::new(internal[base], internal[base + 1], internal[base + 2])
                }
            })
            .collect(),
        members,
        along,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(a: usize, b: usize, load: Vector3) -> Member {
        Member {
            a,
            b,
            across: Vector3::y(),
            ea: 1.0e9,
            ei_depth: 2.0e7,
            ei_width: 1.0e7,
            gj: 5.0e6,
            load,
        }
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1.0e-6 * b.abs().max(1.0), "{a} != {b}");
    }

    #[test]
    fn the_stations_of_a_simple_beam_match_the_textbook() {
        // 2 kN/m over 6 m on two pins, turning held at the start only: wL²/8 and 5wL⁴/384EI.
        let frame = Frame {
            nodes: vec![Point3::new(0.0, 0.0, 0.0), Point3::new(6.0, 0.0, 0.0)],
            members: vec![Member {
                gj: 5.0e6,
                ..member(0, 1, Vector3::new(0.0, 0.0, -2000.0))
            }],
            supports: vec![(0, 4), (1, 3)],
            forces: Vec::new(),
        };
        let s = solve(&frame).unwrap_or_default();
        let line = &s.along[0];
        let middle = line.stations[usize::from(PARTS / 2)];
        close(middle.moment[1], 9000.0);
        close(middle.moved.z, -5.0 * 2000.0 * 1296.0 / (384.0 * 2.0e7));
        close(line.stations[0].shear[1], 6000.0);
        close(line.stations[usize::from(PARTS)].shear[1], -6000.0);
        close(line.stations[usize::from(PARTS)].moment[1], 0.0);
        close(line.stations[0].moment[0], 0.0);
    }

    #[test]
    fn a_cantilever_and_a_fixed_beam_match_the_textbook() {
        // Tip load on a 3 m cantilever: PL³/3EI, and the moment PL at the root.
        let mut frame = Frame {
            nodes: vec![Point3::new(0.0, 0.0, 0.0), Point3::new(3.0, 0.0, 0.0)],
            members: vec![member(0, 1, Vector3::zeros())],
            supports: vec![(0, 6)],
            forces: vec![(1, Vector3::new(0.0, 0.0, -1000.0))],
        };
        let s = solve(&frame).unwrap_or_default();
        close(s.displacements[1].z, -1000.0 * 27.0 / (3.0 * 2.0e7));
        close(s.reactions[0].z, 1000.0);
        close(s.members[0].moment, 3000.0);
        // Fixed both ends, 2 kN/m over 6 m: half the load at each end, wL²/12 there.
        frame.nodes[1].x = 6.0;
        frame.members[0].load = Vector3::new(0.0, 0.0, -2000.0);
        frame.supports = vec![(0, 6), (1, 6)];
        frame.forces.clear();
        let s = solve(&frame).unwrap_or_default();
        close(s.reactions[0].z, 6000.0);
        close(s.reactions[1].z, 6000.0);
        close(s.members[0].moment, 6000.0);
        // wL⁴/384EI.
        close(s.members[0].deflection, 2000.0 * 1296.0 / (384.0 * 2.0e7));
        // Without supports it is a mechanism.
        frame.supports.clear();
        assert!(solve(&frame).is_none());
    }
}
