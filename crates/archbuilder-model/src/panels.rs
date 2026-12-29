//! Panels on the body of a mass: its sides, bent or turned, and its top are divided into a grid,
//! and every cell carries a flat or slightly warped panel of its own. The panels are derived from
//! the mass ([`crate::mass`]); the grid also lays the members that carry them ([`crate::timber`]).

use std::collections::BTreeMap;

use arc_base::math::Point3;
use arc_base::{Limits, ObjectId, Tolerance};
use arc_doc::{Object, Snapshot, Value};
use arc_geom::BooleanOp;
use arc_mesh::TriMesh;
use serde::{Deserialize, Serialize};

use crate::floor::{Boundary, signed_area};
use crate::mass::{self, Mass};
use crate::spatial;
use crate::types::MASS;

/// The most bytes of the stored panels.
pub const MAX_BYTES: u64 = 512;
/// The range of the size of a panel, in meters.
pub const SIZE_RANGE: (f64, f64) = (0.2, 30.0);
/// The range of the joint between panels, in meters.
pub const JOINT_RANGE: (f64, f64) = (0.0, 0.2);
/// The range of the depth of a panel, in meters.
pub const DEPTH_RANGE: (f64, f64) = (0.002, 1.0);
/// The most panels on one mass.
pub const MAX_PANELS: usize = 5000;
/// Sides that meet at less than this angle run on as one, in radians.
const SMOOTH: f64 = 0.55;
/// Two places nearer than this are the same, in meters.
const NEAR: f64 = 1.0e-4;

type P = [f64; 2];
type P3 = [f64; 3];

/// How the cells of the grid lie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    /// One over the other.
    #[default]
    Grid,
    /// Every second row moved by half a panel.
    Shifted,
    /// Standing on their corners.
    Diamond,
    /// Each cell cut into two triangles, which are always flat.
    Triangle,
}

/// The panels of a mass.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Panels {
    /// The most a panel is wide.
    pub width: f64,
    /// The most a panel is high.
    pub height: f64,
    /// How they lie.
    #[serde(default)]
    pub pattern: Pattern,
    /// The joint between two of them.
    pub joint: f64,
    /// How thick they are.
    pub depth: f64,
    /// The name of their material.
    pub material: String,
    /// Whether the top has panels too.
    #[serde(default)]
    pub top: bool,
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            width: 1.5,
            height: 1.5,
            pattern: Pattern::Grid,
            joint: 0.02,
            depth: 0.03,
            material: String::new(),
            top: true,
        }
    }
}

impl Panels {
    /// Whether every value is in its range.
    #[must_use]
    pub fn valid(&self) -> bool {
        let within = |v: f64, (lo, hi): (f64, f64)| (lo..=hi).contains(&v);
        within(self.width, SIZE_RANGE)
            && within(self.height, SIZE_RANGE)
            && within(self.joint, JOINT_RANGE)
            && within(self.depth, DEPTH_RANGE)
            && self.joint < self.width.min(self.height) / 2.0
            && self.material.len() <= 128
    }

    /// The stored text.
    #[must_use]
    pub fn value(&self) -> Option<Value> {
        serde_json::to_string(self).ok().map(Value::String)
    }
}

/// A panel or a cell: its corners, counterclockwise seen from outside.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// The corners.
    pub corners: Vec<P3>,
    /// Whether it lies on the top.
    pub top: bool,
}

fn minus(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn crossed(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn along(p: P3, d: P3, t: f64) -> P3 {
    [p[0] + d[0] * t, p[1] + d[1] * t, p[2] + d[2] * t]
}

fn unit(a: P3) -> Option<P3> {
    let l = dot(a, a).sqrt();
    (l > 1.0e-12).then(|| a.map(|v| v / l))
}

impl Cell {
    /// The cell without corners that lie on each other; `None` when nothing is left of it.
    fn new(corners: Vec<P3>, top: bool) -> Option<Self> {
        let mut out: Vec<P3> = Vec::with_capacity(corners.len());
        for p in corners {
            let same = |q: &P3| dot(minus(p, *q), minus(p, *q)) < NEAR * NEAR;
            if !out.last().is_some_and(same) && !(out.len() > 2 && out.first().is_some_and(same)) {
                out.push(p);
            }
        }
        let cell = Self { corners: out, top };
        (cell.corners.len() > 2 && cell.area() > 1.0e-4).then_some(cell)
    }

    /// Twice its area along each axis.
    fn doubled(&self) -> P3 {
        let next = self.corners.iter().cycle().skip(1);
        let o = self.corners.first().copied().unwrap_or_default();
        self.corners
            .iter()
            .zip(next)
            .map(|(a, b)| crossed(minus(*a, o), minus(*b, o)))
            .fold([0.0; 3], |s, v| [s[0] + v[0], s[1] + v[1], s[2] + v[2]])
    }

    /// Its area, in square meters; of a warped one that of its flat picture.
    #[must_use]
    pub fn area(&self) -> f64 {
        let d = self.doubled();
        dot(d, d).sqrt() / 2.0
    }

    /// The direction it faces.
    #[must_use]
    pub fn normal(&self) -> P3 {
        unit(self.doubled()).unwrap_or([0.0, 0.0, 1.0])
    }

    fn middle(&self) -> P3 {
        #[expect(clippy::cast_precision_loss, reason = "a few corners")]
        let n = self.corners.len().max(1) as f64;
        self.corners
            .iter()
            .fold([0.0; 3], |s, p| along(s, *p, 1.0 / n))
    }

    /// How far a corner is off the plane of the panel, in meters: what it is warped by.
    #[must_use]
    pub fn warp(&self) -> f64 {
        let (n, m) = (self.normal(), self.middle());
        self.corners
            .iter()
            .map(|p| dot(minus(*p, m), n).abs())
            .fold(0.0, f64::max)
    }

    /// The lengths of its sides, in millimeters, the shortest first: what tells equal ones.
    #[must_use]
    pub fn sides(&self) -> Vec<i64> {
        let next = self.corners.iter().cycle().skip(1);
        #[expect(clippy::cast_possible_truncation, reason = "millimeters of a panel")]
        let mut out: Vec<i64> = self
            .corners
            .iter()
            .zip(next)
            .map(|(a, b)| {
                let d = minus(*b, *a);
                (dot(d, d).sqrt() * 1000.0).round() as i64
            })
            .collect();
        out.sort_unstable();
        out
    }

    /// The cell with its sides moved inward by `by`.
    fn inset(&self, by: f64) -> Option<Self> {
        let n = self.normal();
        let count = self.corners.len();
        let corners = (0..count)
            .map(|k| {
                let p = self.corners[k];
                let before = unit(minus(p, self.corners[(k + count - 1) % count]))?;
                let after = unit(minus(self.corners[(k + 1) % count], p))?;
                // Where the two moved sides meet.
                let (a, b) = (crossed(n, before), crossed(n, after));
                let sum = [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
                let half = (1.0 + dot(a, b)).max(0.2);
                Some(along(p, sum, by / half))
            })
            .collect::<Option<Vec<P3>>>()?;
        Self::new(corners, self.top).filter(|c| dot(c.normal(), n) > 0.0)
    }

    /// The triangles of its face, by its corners.
    fn triangles(&self) -> Vec<[u32; 3]> {
        if self.corners.len() <= 4 {
            return match self.corners.len() {
                4 => vec![[0, 1, 2], [0, 2, 3]],
                3 => vec![[0, 1, 2]],
                _ => Vec::new(),
            };
        }
        let flat: Vec<P> = self.corners.iter().map(|p| [p[0], p[1]]).collect();
        mass::caps(&flat).unwrap_or_default()
    }
}

/// The grid of a run of sides that go on smoothly: the places along the outline and up.
struct Run {
    /// Each side with where it begins along the run and how long it is.
    sides: Vec<(P, P, f64, f64)>,
    length: f64,
    /// Whether it goes around the whole mass.
    round: bool,
}

impl Run {
    /// The point of the outline `s` along the run.
    fn at(&self, s: f64) -> P {
        let s = if self.round {
            s.rem_euclid(self.length)
        } else {
            s.clamp(0.0, self.length)
        };
        let side = self
            .sides
            .iter()
            .rfind(|(_, _, from, _)| *from <= s + 1.0e-9)
            .or(self.sides.first());
        side.map_or([0.0; 2], |(a, b, from, length)| {
            let t = ((s - from) / length).clamp(0.0, 1.0);
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        })
    }
}

/// The sides of the outline `points` in runs without a corner.
fn runs(points: &[P]) -> Vec<Run> {
    let n = points.len();
    let way = |k: usize| {
        let (a, b) = (points[k % n], points[(k + 1) % n]);
        (b[1] - a[1]).atan2(b[0] - a[0])
    };
    let turn = |k: usize| {
        let d = way(k) - way(k + n - 1);
        let whole = std::f64::consts::TAU;
        (d + whole / 2.0).rem_euclid(whole) - whole / 2.0
    };
    let first = (0..n).find(|k| turn(*k).abs() > SMOOTH);
    let start = first.unwrap_or(0);
    let mut out: Vec<Run> = Vec::new();
    for k in start..start + n {
        let (a, b) = (points[k % n], points[(k + 1) % n]);
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length < NEAR {
            continue;
        }
        if out.is_empty() || (first.is_some() && turn(k % n).abs() > SMOOTH) {
            out.push(Run {
                sides: Vec::new(),
                length: 0.0,
                round: first.is_none(),
            });
        }
        if let Some(run) = out.last_mut() {
            run.sides.push((a, b, run.length, length));
            run.length += length;
        }
    }
    out
}

/// How many parts of at most `most` the length takes.
fn parts(length: f64, most: f64) -> i32 {
    #[expect(clippy::cast_possible_truncation, reason = "clamped to a small count")]
    let n = (length / most - 1.0e-6).ceil().clamp(1.0, 5000.0) as i32;
    n
}

/// A grid on the bent body of `mass` with its base at `base`.
struct Surface<'a> {
    mass: &'a Mass,
    base: f64,
}

impl Surface<'_> {
    fn point(&self, p: P, t: f64) -> P3 {
        let [x, y] = self.mass.at(t)(&p);
        let [x, y, z] = self.mass.bent([x, y, self.mass.height * t]);
        [x, y, z + self.base]
    }
}

/// The corners of the cells of a run, by half steps along and up, for `n` by `m` cells.
fn pattern(pattern: Pattern, n: i32, m: i32, round: bool) -> Vec<Vec<[i32; 2]>> {
    let mut out = Vec::new();
    match pattern {
        Pattern::Grid | Pattern::Triangle => {
            for j in 0..m {
                for i in 0..n {
                    let (a, b, c, d) = (2 * i, 2 * i + 2, 2 * j, 2 * j + 2);
                    if pattern == Pattern::Grid {
                        out.push(vec![[a, c], [b, c], [b, d], [a, d]]);
                    } else if (i + j) % 2 == 0 {
                        out.push(vec![[a, c], [b, c], [b, d]]);
                        out.push(vec![[a, c], [b, d], [a, d]]);
                    } else {
                        out.push(vec![[a, c], [b, c], [a, d]]);
                        out.push(vec![[b, c], [b, d], [a, d]]);
                    }
                }
            }
        }
        Pattern::Shifted => {
            for j in 0..m {
                let off = j % 2;
                for i in 0..=n {
                    let (mut a, mut b) = (2 * i - off, 2 * i + 2 - off);
                    if round {
                        if i == n {
                            continue;
                        }
                    } else {
                        (a, b) = (a.max(0), b.min(2 * n));
                    }
                    if b > a {
                        out.push(vec![[a, 2 * j], [b, 2 * j], [b, 2 * j + 2], [a, 2 * j + 2]]);
                    }
                }
            }
        }
        Pattern::Diamond => {
            let last = if round { 2 * n - 1 } else { 2 * n };
            for d in 0..=2 * m {
                for c in (0..=last).filter(|c| (c + d) % 2 == 1) {
                    let corners = [[c, d - 1], [c + 1, d], [c, d + 1], [c - 1, d]];
                    let inside = |p: &[i32; 2]| {
                        (round || (0..=2 * n).contains(&p[0])) && (0..=2 * m).contains(&p[1])
                    };
                    out.push(corners.into_iter().filter(inside).collect());
                }
            }
        }
    }
    out
}

/// The outline of `mass`, counterclockwise.
fn outline(mass: &Mass) -> Vec<P> {
    let mut points = mass.points.clone();
    if signed_area(&points) < 0.0 {
        points.reverse();
    }
    points
}

/// The top of `mass` in the direction of its longest side: the corners of the outline there, and
/// how to bring a point back.
struct Lid {
    /// The outline at the top before it is bent, in the axes of the lid.
    ring: Vec<P>,
    dir: P,
    low: P,
    high: P,
}

impl Lid {
    fn of(mass: &Mass) -> Option<Self> {
        let ring: Vec<P> = outline(mass).iter().map(mass.at(1.0)).collect();
        if signed_area(&ring) < 0.01 {
            return None;
        }
        let next = ring.iter().cycle().skip(1);
        let (length, d) = ring
            .iter()
            .zip(next)
            .map(|(a, b)| [b[0] - a[0], b[1] - a[1]])
            .map(|d| (d[0].hypot(d[1]), d))
            .max_by(|a, b| a.0.total_cmp(&b.0))?;
        let dir = [d[0] / length, d[1] / length];
        let ring: Vec<P> = ring
            .iter()
            .map(|p| [p[0] * dir[0] + p[1] * dir[1], p[1] * dir[0] - p[0] * dir[1]])
            .collect();
        let (low, high) = ring
            .iter()
            .fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
                (
                    [lo[0].min(p[0]), lo[1].min(p[1])],
                    [hi[0].max(p[0]), hi[1].max(p[1])],
                )
            });
        Some(Self {
            ring,
            dir,
            low,
            high,
        })
    }

    fn back(&self, mass: &Mass, base: f64, [u, v]: P) -> P3 {
        let p = [
            u * self.dir[0] - v * self.dir[1],
            u * self.dir[1] + v * self.dir[0],
        ];
        let [x, y, z] = mass.bent([p[0], p[1], mass.height]);
        [x, y, z + base]
    }

    /// The parts of the box from `lo` to `hi` that lie in the lid.
    fn within(&self, lo: P, hi: P) -> Vec<Vec<P>> {
        let corners = vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
        let next = self.ring.iter().cycle().skip(1);
        let touched = self.ring.iter().zip(next).any(|(a, b)| {
            (0..2).all(|k| a[k].min(b[k]) < hi[k] - NEAR && a[k].max(b[k]) > lo[k] + NEAR)
        });
        if !touched {
            let middle = [f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1])];
            return if crate::wall::inside_outline(&self.ring, middle) {
                vec![corners]
            } else {
                Vec::new()
            };
        }
        let region = |ring: Vec<P>| Boundary::polygons(vec![ring]).region().ok();
        let (Some(a), Some(b)) = (region(corners), region(self.ring.clone())) else {
            return Vec::new();
        };
        arc_geom::boolean(
            &a,
            &b,
            BooleanOp::Intersection,
            &Tolerance::DEFAULT,
            &Limits::DEFAULT,
        )
        .ok()
        .flatten()
        .map(|r| {
            crate::cleanup::flatten_parts(&r)
                .into_iter()
                .map(|(outer, _)| outer)
                .collect()
        })
        .unwrap_or_default()
    }
}

/// The cells of `panels` on `mass` with its base at `base`, before the joints are taken off.
#[must_use]
pub fn cells(mass: &Mass, base: f64, panels: &Panels) -> Vec<Cell> {
    if !panels.valid() {
        return Vec::new();
    }
    let surface = Surface { mass, base };
    let m = parts(mass.height, panels.height);
    let mut out = Vec::new();
    for run in runs(&outline(mass)) {
        let n = parts(run.length, panels.width).max(if run.round { 3 } else { 1 });
        for corners in pattern(panels.pattern, n, m, run.round) {
            if out.len() >= MAX_PANELS {
                return out;
            }
            let corners = corners
                .iter()
                .map(|[i, j]| {
                    let s = run.length * f64::from(*i) / f64::from(2 * n);
                    surface.point(run.at(s), f64::from(*j) / f64::from(2 * m))
                })
                .collect();
            out.extend(Cell::new(corners, false));
        }
    }
    if panels.top
        && let Some(lid) = Lid::of(mass)
    {
        lid_cells(&lid, mass, base, panels, &mut out);
    }
    out
}

fn lid_cells(lid: &Lid, mass: &Mass, base: f64, panels: &Panels, out: &mut Vec<Cell>) {
    let size = [lid.high[0] - lid.low[0], lid.high[1] - lid.low[1]];
    let count = [parts(size[0], panels.width), parts(size[1], panels.height)];
    let step = [0, 1].map(|k| size[k] / f64::from(count[k]));
    for j in 0..count[1] {
        for i in 0..count[0] {
            let lo = [
                lid.low[0] + f64::from(i) * step[0],
                lid.low[1] + f64::from(j) * step[1],
            ];
            for part in lid.within(lo, [lo[0] + step[0], lo[1] + step[1]]) {
                if out.len() >= MAX_PANELS {
                    return;
                }
                let corners: Vec<P3> = part.iter().map(|p| lid.back(mass, base, *p)).collect();
                if panels.pattern == Pattern::Triangle && corners.len() == 4 {
                    for t in [[0, 1, 2], [0, 2, 3]] {
                        out.extend(Cell::new(t.map(|k: usize| corners[k]).to_vec(), true));
                    }
                } else {
                    out.extend(Cell::new(corners, true));
                }
            }
        }
    }
}

/// The members under the grid of `mass`: each a line on the body with the direction it faces, the
/// uprights and those that go around told apart. `width` and `height` are the most they stand and
/// lie apart, which are those of the panels when they are to carry them.
pub(crate) fn lines(mass: &Mass, base: f64, width: f64, height: f64) -> Vec<(P3, P3, P3, bool)> {
    let grid = Panels {
        width,
        height,
        joint: 0.0,
        ..Panels::default()
    };
    let cells = cells(mass, base, &grid);
    // Every side of a cell once, facing between the two cells it parts.
    let mut sides: BTreeMap<[[i64; 3]; 2], (P3, P3, P3)> = BTreeMap::new();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a key of tenths of millimeters"
    )]
    let key = |p: P3| p.map(|v| (v * 1.0e4).round() as i64);
    for cell in &cells {
        let n = cell.normal();
        let next = cell.corners.iter().cycle().skip(1);
        for (a, b) in cell.corners.iter().zip(next) {
            let (k, l) = (key(*a), key(*b));
            let ends = if k < l { [k, l] } else { [l, k] };
            sides
                .entry(ends)
                .and_modify(|s| s.2 = along(s.2, n, 1.0))
                .or_insert((*a, *b, n));
        }
    }
    sides
        .into_values()
        .map(|(a, b, n)| {
            let d = minus(b, a);
            let upright = d[2].abs() > d[0].hypot(d[1]);
            // From the lower end up, so that all of them lie alike.
            let (a, b) = if d[2] < 0.0 { (b, a) } else { (a, b) };
            (a, b, unit(n).unwrap_or([0.0, 0.0, 1.0]), upright)
        })
        .collect()
}

/// The panels of the mass `object` with their joints; empty when it has none.
#[must_use]
pub fn of(snapshot: &Snapshot, object: &Object) -> Vec<Cell> {
    let Some(mass) = Mass::from_values(&object.values).filter(|m| !m.void) else {
        return Vec::new();
    };
    let Some(panels) = &mass.panels else {
        return Vec::new();
    };
    cells(&mass, mass::base(snapshot, object, &mass), panels)
        .iter()
        .filter_map(|c| c.inset(panels.joint / 2.0))
        .collect()
}

/// The body of the panel `cell`, `depth` thick, inward from the body it lies on.
#[must_use]
pub fn solid(cell: &Cell, depth: f64) -> Option<TriMesh> {
    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    add(cell, depth, &mut positions, &mut triangles)?;
    TriMesh::new(positions, triangles, &Limits::DEFAULT).ok()
}

fn add(
    cell: &Cell,
    depth: f64,
    positions: &mut Vec<Point3>,
    triangles: &mut Vec<[u32; 3]>,
) -> Option<()> {
    let n = cell.normal();
    let first = u32::try_from(positions.len()).ok()?;
    let count = u32::try_from(cell.corners.len()).ok()?;
    let point = |p: P3| Point3::new(p[0], p[1], p[2]);
    positions.extend(cell.corners.iter().map(|p| point(*p)));
    positions.extend(cell.corners.iter().map(|p| point(along(*p, n, -depth))));
    for [a, b, c] in cell.triangles() {
        triangles.push([first + a, first + b, first + c]);
        triangles.push([first + count + c, first + count + b, first + count + a]);
    }
    for k in 0..count {
        let (a, b) = (first + k, first + (k + 1) % count);
        triangles.push([a, a + count, b + count]);
        triangles.push([a, b + count, b]);
    }
    Some(())
}

/// The bodies of all panels of the mass `object` as one mesh, with the name of their material.
#[must_use]
pub fn mesh(snapshot: &Snapshot, object: &Object) -> Option<(TriMesh, String)> {
    let panels = Mass::from_values(&object.values)?.panels?;
    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    for cell in of(snapshot, object) {
        add(&cell, panels.depth, &mut positions, &mut triangles)?;
    }
    if triangles.is_empty() {
        return None;
    }
    let mesh = TriMesh::new(positions, triangles, &Limits::DEFAULT).ok()?;
    Some((mesh, panels.material))
}

/// Equal panels of the project: a line of their schedule.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The mass they lie on.
    pub mass: ObjectId,
    /// The number of the kind on its mass, the most frequent first.
    pub number: usize,
    /// The lengths of the sides in millimeters, the shortest first.
    pub sides: Vec<i64>,
    /// The area of one, in square meters.
    pub area: f64,
    /// How much the most warped of them is warped, in meters.
    pub warp: f64,
    /// How many there are.
    pub count: usize,
    /// How thick they are, in meters.
    pub depth: f64,
    /// Their material.
    pub material: String,
}

/// The panels of the mass `object` in kinds of the same sides, the most frequent first.
#[must_use]
pub fn kinds(snapshot: &Snapshot, object: &Object) -> Vec<Row> {
    let Some(panels) = Mass::from_values(&object.values).and_then(|m| m.panels) else {
        return Vec::new();
    };
    let mut found: BTreeMap<(Vec<i64>, i64), Row> = BTreeMap::new();
    for cell in of(snapshot, object) {
        let (sides, area) = (cell.sides(), cell.area());
        // Mirrored and turned ones count as one kind; the area tells a leaning one apart.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "square centimeters of a panel"
        )]
        let key = (sides.clone(), (area * 1000.0).round() as i64);
        let row = found.entry(key).or_insert(Row {
            mass: object.id,
            number: 0,
            sides,
            area,
            warp: 0.0,
            count: 0,
            depth: panels.depth,
            material: panels.material.clone(),
        });
        row.count += 1;
        row.warp = row.warp.max(cell.warp());
    }
    let mut out: Vec<Row> = found.into_values().collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then(b.area.total_cmp(&a.area)));
    for (row, number) in out.iter_mut().zip(1..) {
        row.number = number;
    }
    out
}

/// The panels of every mass in kinds.
#[must_use]
pub fn rows(snapshot: &Snapshot) -> Vec<Row> {
    spatial::objects(snapshot, MASS)
        .iter()
        .flat_map(|o| kinds(snapshot, o))
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use super::*;
    use crate::mass::Pull;

    fn mass() -> Mass {
        let square = vec![[0.0, 0.0], [12.0, 0.0], [12.0, 9.0], [0.0, 9.0]];
        Mass::straight("m".to_owned(), square, 6.0, 0.0)
    }

    fn total(cells: &[Cell]) -> f64 {
        cells.iter().map(Cell::area).sum()
    }

    #[test]
    fn every_pattern_covers_the_whole_body_once() {
        let whole = 2.0 * (12.0 + 9.0) * 6.0 + 108.0;
        for pattern in [
            Pattern::Grid,
            Pattern::Shifted,
            Pattern::Diamond,
            Pattern::Triangle,
        ] {
            let panels = Panels {
                pattern,
                ..Panels::default()
            };
            let cells = cells(&mass(), 0.0, &panels);
            assert!((total(&cells) - whole).abs() < 1.0e-6, "{pattern:?}");
            assert!(cells.iter().all(|c| c.warp() < 1.0e-9));
            for c in &cells {
                let out = minus(c.middle(), [6.0, 4.5, 3.0]);
                assert!(dot(c.normal(), out) > 0.0, "{pattern:?} faces inward");
                let body = solid(&c.inset(0.01).unwrap(), 0.03).unwrap();
                let volume = arc_mesh::measure::volume(&body, &Limits::DEFAULT).unwrap();
                assert!(volume > 0.0, "{pattern:?}");
            }
        }
    }

    #[test]
    fn a_pulled_side_bends_its_panels_and_the_floors() {
        let mut m = mass();
        let plain = m.section(3.0).unwrap();
        m.pulls.push(Pull {
            at: [6.0, 0.0, 3.0],
            by: [0.0, -2.0, 0.0],
            reach: 4.0,
        });
        assert!(m.is_valid());
        let bent = m.section(3.0).unwrap();
        let low = |ring: &[P]| ring.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
        assert!((low(&bent) + 2.0).abs() < 0.02, "{}", low(&bent));
        assert!(signed_area(&bent) > signed_area(&plain) + 5.0);
        // Far from the pull nothing moved.
        assert!((low(&m.section(0.0).unwrap())).abs() < 0.9);
        let cells = cells(&m, 0.0, &Panels::default());
        assert!(cells.iter().any(|c| c.warp() > 0.001));
        assert!(total(&cells) > 2.0 * 21.0 * 6.0 + 108.0);
        // A pull through the other side turns the body inside out.
        m.pulls[0].by = [0.0, 60.0, 0.0];
        m.pulls[0].reach = 60.0;
        assert!(!m.is_valid());
    }

    #[test]
    fn the_top_is_pulled_into_a_dome_and_a_round_outline_is_one_run() {
        let mut m = mass();
        m.pulls.push(Pull {
            at: [6.0, 4.5, 6.0],
            by: [0.0, 0.0, 3.0],
            reach: 5.0,
        });
        assert!((m.extent().1 - 9.0).abs() < 0.1, "{:?}", m.extent());
        let ring = m.section(7.5).unwrap();
        assert!(signed_area(&ring) > 5.0 && signed_area(&ring) < 60.0);
        let circle: Vec<P> = (0..32)
            .map(|k| {
                let a = f64::from(k) / 32.0 * std::f64::consts::TAU;
                [5.0 * a.cos(), 5.0 * a.sin()]
            })
            .collect();
        assert_eq!(runs(&circle).len(), 1);
        assert_eq!(runs(&mass().points).len(), 4);
        let round = Mass::straight("r".to_owned(), circle, 3.0, 0.0);
        let side = Panels {
            top: false,
            ..Panels::default()
        };
        let made = cells(&round, 0.0, &side);
        // 31.4 m around in 21 panels, two rows.
        assert_eq!(made.len(), 42);
        assert!(!lines(&round, 0.0, 1.5, 1.5).is_empty());
    }
}
