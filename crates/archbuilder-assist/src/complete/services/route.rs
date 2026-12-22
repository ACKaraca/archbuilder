//! Where devices stand in a room and how a run gets from one point to another.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use super::super::read::{Area, Level, P, dist, inside};
use crate::plan::Use;

/// A cell of the search grid and the direction it was entered in.
type Node = ([i32; 2], usize);

/// A place and a turn for a component.
#[derive(Clone, Copy)]
pub(super) struct Spot {
    pub at: P,
    pub turn: f64,
}

/// The width and depth of a services family.
pub(super) fn footprint(family: &str) -> [f64; 2] {
    match family {
        "supply_diffuser" | "return_grille" | "luminaire" => [0.6, 0.6],
        "radiator" => [1.0, 0.1],
        "panel_board" => [0.5, 0.15],
        "boiler" => [0.6, 0.45],
        _ => [0.08, 0.04],
    }
}

/// What runs and devices keep out of on a storey.
pub(super) struct Obstacles {
    /// The middle and half sizes of each column.
    pub columns: Vec<(P, [f64; 2])>,
    /// Where no run goes: elevators, stairs and, while a dwelling is piped, the other dwellings.
    pub closed: Vec<Vec<P>>,
}

impl Obstacles {
    /// The same without the columns that `p` is in.
    pub(super) fn without(&self, p: P) -> Self {
        let columns = self.columns.iter().copied();
        Self {
            closed: self.closed.clone(),
            columns: columns
                .filter(|(c, half)| {
                    (p[0] - c[0]).abs() >= half[0] || (p[1] - c[1]).abs() >= half[1]
                })
                .collect(),
        }
    }

    /// Whether `p` is in, or within `by` of, what is closed to runs.
    pub(super) fn near_closed(&self, p: P, by: f64) -> bool {
        let around = [[0.0, 0.0], [by, 0.0], [-by, 0.0], [0.0, by], [0.0, -by]];
        around.iter().any(|d| {
            self.closed
                .iter()
                .any(|c| inside(c, [p[0] + d[0], p[1] + d[1]]))
        })
    }

    /// Whether something of radius `r` at `p` would be in a column.
    pub(super) fn hits(&self, p: P, r: f64) -> bool {
        self.columns
            .iter()
            .any(|(c, half)| (p[0] - c[0]).abs() < half[0] + r && (p[1] - c[1]).abs() < half[1] + r)
    }

    /// Whether the straight piece stays out of columns and, at height `z`, from in front of
    /// windows.
    pub(super) fn clear(&self, level: &Level, a: P, b: P, z: f64) -> bool {
        let length = dist(a, b);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "bounded"
        )]
        let steps = (length / 0.1).ceil().min(2000.0) as u32;
        (0..=steps).all(|i| {
            let t = f64::from(i) / f64::from(steps.max(1));
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            // Runs may start and end at a column face; only crossing one counts.
            let ends = dist(p, a) < 0.05 || dist(p, b) < 0.05;
            (ends || !self.hits(p, 0.02)) && self.open(level, p, z)
        })
    }

    /// Whether a run at height `z` may pass `p`, columns aside: inside the building, out of what
    /// is closed to it and not in front of a window.
    fn open(&self, level: &Level, p: P, z: f64) -> bool {
        level.covers(p)
            && !self.closed.iter().any(|c| inside(c, p))
            && (!(0.8..2.2).contains(&z)
                || level.walls.iter().all(|w| {
                    let (along, across) = w.project(p);
                    across > w.thickness / 2.0 + 0.1
                        || !w
                            .holes
                            .iter()
                            .any(|h| h.window && along > h.from && along < h.to)
                }))
    }

    /// A path at height `z` of straight pieces along the axes from `a` to `b`.
    pub(super) fn way(&self, level: &Level, a: P, b: P, z: f64) -> Option<Vec<P>> {
        let mut tries = vec![vec![a, [b[0], a[1]], b], vec![a, [a[0], b[1]], b]];
        for step in [0.5, -0.5, 1.0, -1.0, 1.5, -1.5] {
            let x = f64::midpoint(a[0], b[0]) + step;
            let y = f64::midpoint(a[1], b[1]) + step;
            tries.push(vec![a, [x, a[1]], [x, b[1]], b]);
            tries.push(vec![a, [a[0], y], [b[0], y], b]);
            tries.push(vec![a, [a[0] + step, a[1]], [a[0] + step, b[1]], b]);
            tries.push(vec![a, [a[0], a[1] + step], [b[0], a[1] + step], b]);
        }
        tries
            .into_iter()
            .find(|path| path.windows(2).all(|p| self.clear(level, p[0], p[1], z)))
            .or_else(|| self.search(level, a, b, z))
    }

    /// The shortest way with few turns on a grid through `a`, for what no simple shape reaches.
    fn search(&self, level: &Level, a: P, b: P, z: f64) -> Option<Vec<P>> {
        const STEP: f64 = 0.2;
        const MOVES: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];
        let at = |c: [i32; 2]| [a[0] + f64::from(c[0]) * STEP, a[1] + f64::from(c[1]) * STEP];
        // The cost and where from, by cell and direction.
        let mut seen: HashMap<Node, (u32, Option<Node>)> = HashMap::new();
        let mut queue = BinaryHeap::new();
        for d in 0..4 {
            seen.insert(([0, 0], d), (0, None));
            queue.push(Reverse((0, [0, 0], d)));
        }
        while let Some(Reverse((cost, cell, dir))) = queue.pop() {
            let p = at(cell);
            if (p[0] - b[0]).abs() < STEP && (p[1] - b[1]).abs() < STEP {
                let corner = [b[0], p[1]];
                if self.clear(level, p, corner, z) && self.clear(level, corner, b, z) {
                    let mut cells = vec![(cell, dir)];
                    while let Some((_, Some(from))) = cells.last().and_then(|c| seen.get(c)) {
                        cells.push(*from);
                    }
                    let mut path = vec![a];
                    // Only where it turns.
                    path.extend(
                        cells
                            .windows(2)
                            .rev()
                            .filter(|w| w[0].1 != w[1].1)
                            .map(|w| at(w[1].0)),
                    );
                    path.extend([p, corner, b]);
                    return Some(path);
                }
            }
            if seen.get(&(cell, dir)).is_some_and(|s| s.0 < cost) || seen.len() > 400_000 {
                continue;
            }
            for (d, m) in MOVES.iter().enumerate() {
                let next = [cell[0] + m[0], cell[1] + m[1]];
                let q = at(next);
                if d == (dir + 2) % 4 || self.hits(q, 0.05) || !self.open(level, q, z) {
                    continue;
                }
                let total = cost + if d == dir { 2 } else { 7 };
                if seen.get(&(next, d)).is_none_or(|s| total < s.0) {
                    seen.insert((next, d), (total, Some((cell, dir))));
                    queue.push(Reverse((total, next, d)));
                }
            }
        }
        None
    }
}

pub(super) fn middle(polygon: &[P]) -> P {
    let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in polygon {
        low = [low[0].min(p[0]), low[1].min(p[1])];
        high = [high[0].max(p[0]), high[1].max(p[1])];
    }
    [
        f64::midpoint(low[0], high[0]),
        f64::midpoint(low[1], high[1]),
    ]
}

/// A point just off the face of the wall nearest to `near`, clear of openings and columns.
pub(super) fn wall_side(level: &Level, near: P, obstacles: &Obstacles) -> Option<P> {
    let mut found: Option<(f64, P)> = None;
    for w in &level.walls {
        let d = w.dir();
        let off = w.thickness / 2.0 + 0.2;
        let t = w.project(near).0;
        for step in 0..8 {
            for shift in [-0.4, 0.4] {
                let along = (t + shift * f64::from(step)).clamp(0.3, (w.length() - 0.3).max(0.3));
                if w.holes
                    .iter()
                    .any(|h| along > h.from - 0.3 && along < h.to + 0.3)
                {
                    continue;
                }
                for side in [-1.0, 1.0] {
                    let q = w.at(along);
                    let p = [q[0] - d[1] * off * side, q[1] + d[0] * off * side];
                    let apart = dist(p, near);
                    if found.is_none_or(|f| apart < f.0)
                        && !obstacles.hits(p, 0.25)
                        && level.rooms.iter().any(|r| {
                            !matches!(r.use_, Use::Corridor | Use::Stair | Use::Elevator)
                                && r.contains(p)
                        })
                        && !obstacles.near_closed(p, 0.3)
                    {
                        found = Some((apart, p));
                    }
                }
            }
        }
    }
    found.map(|f| f.1)
}

/// Places along the walls of a room for something `depth` deep and `width` wide, in order round
/// the room, clear of doors, windows and columns.
pub(super) fn wall_spots(
    level: &Level,
    room: &Area,
    obstacles: &Obstacles,
    depth: f64,
    width: f64,
) -> Vec<Spot> {
    let mut out = Vec::new();
    let next = room.polygon.iter().cycle().skip(1);
    for (a, b) in room.polygon.iter().zip(next) {
        let length = dist(*a, *b);
        if length < width + 0.2 {
            continue;
        }
        let d = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
        let mid = [
            f64::midpoint(a[0], b[0]) - d[1] * 0.05,
            f64::midpoint(a[1], b[1]) + d[0] * 0.05,
        ];
        let side = if room.contains(mid) { 1.0 } else { -1.0 };
        let mut t = width / 2.0 + 0.1;
        while t <= length - width / 2.0 - 0.1 {
            let face = [a[0] + d[0] * t, a[1] + d[1] * t];
            let at = [
                face[0] - d[1] * side * depth / 2.0,
                face[1] + d[0] * side * depth / 2.0,
            ];
            let opening = level.walls.iter().any(|w| {
                let (along, across) = w.project(face);
                across < w.thickness / 2.0 + 0.05
                    && w.holes.iter().any(|h| {
                        along > h.from - width / 2.0 - 0.05 && along < h.to + width / 2.0 + 0.05
                    })
            });
            // Only where a wall is: not on a separation line.
            if !opening && level.wall_gap(face) < 0.05 && !obstacles.hits(at, width / 2.0) {
                out.push(Spot {
                    at,
                    turn: d[1].atan2(d[0]),
                });
            }
            t += 0.3;
        }
    }
    out
}

/// The spot nearest to a door of the room, beside it.
pub(super) fn by_door(level: &Level, room: &Area, spots: &[Spot]) -> Option<usize> {
    let doors: Vec<P> = level
        .walls
        .iter()
        .flat_map(|w| {
            w.holes
                .iter()
                .filter(|h| !h.window)
                .map(move |h| w.at(f64::midpoint(h.from, h.to)))
        })
        .filter(|p| {
            room.polygon
                .iter()
                .zip(room.polygon.iter().cycle().skip(1))
                .any(|(a, b)| near_segment(*a, *b, *p) < 0.3)
        })
        .collect();
    let gap = |s: &Spot| {
        doors
            .iter()
            .map(|d| dist(s.at, *d))
            .fold(f64::INFINITY, f64::min)
    };
    (0..spots.len()).min_by(|a, b| gap(&spots[*a]).total_cmp(&gap(&spots[*b])))
}

fn near_segment(a: P, b: P, p: P) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = (d[0] * d[0] + d[1] * d[1]).max(1.0e-12);
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0);
    dist(p, [a[0] + d[0] * t, a[1] + d[1] * t])
}

/// Where the lights of a room hang: one, or a row along the longer side of a large room.
pub(super) fn ceiling_spots(room: &Area, obstacles: &Obstacles) -> Vec<P> {
    let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in &room.polygon {
        low = [low[0].min(p[0]), low[1].min(p[1])];
        high = [high[0].max(p[0]), high[1].max(p[1])];
    }
    let size = [high[0] - low[0], high[1] - low[1]];
    let axis = usize::from(size[1] > size[0]);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "1 to 6"
    )]
    let n = (size[0] * size[1] / 16.0).round().clamp(1.0, 6.0) as u32;
    (0..n)
        .filter_map(|i| {
            let mut p = middle(&room.polygon);
            p[axis] = low[axis] + size[axis] * (f64::from(i) + 0.5) / f64::from(n);
            [0.0, 0.4, -0.4, 0.8, -0.8]
                .iter()
                .map(|s| [p[0] + s, p[1] + s])
                .find(|q| room.contains(*q) && !obstacles.hits(*q, 0.3))
        })
        .collect()
}

/// A point in the room for an air terminal, aside of the lights.
pub(super) fn within(room: &Area, obstacles: &Obstacles, aside: f64) -> Option<P> {
    let m = middle(&room.polygon);
    [
        [aside * 2.0, aside * 2.5],
        [aside, aside],
        [0.0, aside],
        [aside, 0.0],
        [0.0, 0.0],
    ]
    .iter()
    .map(|s| [m[0] + s[0], m[1] + s[1]])
    .find(|p| room.contains(*p) && !obstacles.hits(*p, 0.3))
}

/// The radiators of a room: one under each of its windows.
pub(super) fn under_windows(level: &Level, room: &Area) -> Vec<Spot> {
    let mut out = Vec::new();
    for w in &level.walls {
        let Some(inward) = w.inward else { continue };
        let d = w.dir();
        for h in w.holes.iter().filter(|h| h.window) {
            let q = w.at(f64::midpoint(h.from, h.to));
            let off = w.thickness / 2.0 + 0.08;
            let at = [q[0] + inward[0] * off, q[1] + inward[1] * off];
            if room.contains(at) {
                out.push(Spot {
                    at,
                    turn: d[1].atan2(d[0]),
                });
            }
        }
    }
    out
}

/// The rectangles a corridor of straight wings is made of, the longest first: each is as large as
/// it can be, and together they cover the outline.
fn wings(room: &Area) -> Vec<(P, P)> {
    let marks = |a: usize| {
        let corners = room.polygon.iter().chain(room.holes.iter().flatten());
        let mut v: Vec<f64> = corners.map(|p| p[a]).collect();
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < 0.05);
        v
    };
    let (x, y) = (marks(0), marks(1));
    if x.len() < 2 || y.len() < 2 || x.len() * y.len() > 900 {
        return Vec::new();
    }
    let cell = |i: usize, j: usize| {
        room.contains([f64::midpoint(x[i], x[i + 1]), f64::midpoint(y[j], y[j + 1])])
    };
    let full =
        |i: (usize, usize), j: (usize, usize)| (i.0..i.1).all(|a| (j.0..j.1).all(|b| cell(a, b)));
    let mut found = Vec::new();
    for i0 in 0..x.len() - 1 {
        for i1 in i0 + 1..x.len() {
            for j0 in 0..y.len() - 1 {
                for j1 in j0 + 1..y.len() {
                    let largest = full((i0, i1), (j0, j1))
                        && !(i0 > 0 && full((i0 - 1, i0), (j0, j1)))
                        && !(i1 + 1 < x.len() && full((i1, i1 + 1), (j0, j1)))
                        && !(j0 > 0 && full((i0, i1), (j0 - 1, j0)))
                        && !(j1 + 1 < y.len() && full((i0, i1), (j1, j1 + 1)));
                    if largest {
                        found.push((i0, i1, j0, j1));
                    }
                }
            }
        }
    }
    let long = |r: &(usize, usize, usize, usize)| (x[r.1] - x[r.0]).max(y[r.3] - y[r.2]);
    found.sort_by(|a, b| long(b).total_cmp(&long(a)));
    let mut covered = std::collections::BTreeSet::new();
    found
        .into_iter()
        .filter(|r| {
            let mut new = false;
            for a in r.0..r.1 {
                for b in r.2..r.3 {
                    new |= covered.insert((a, b));
                }
            }
            new
        })
        .map(|r| ([x[r.0], y[r.2]], [x[r.1], y[r.3]]))
        .collect()
}

/// The straight line of a corridor wing that a duct main can follow.
pub(super) struct Main {
    /// 0 when it runs along x.
    pub axis: usize,
    from: f64,
    to: f64,
    middle: f64,
    width: f64,
}

impl Main {
    /// The mains of a storey, one for each wing of each corridor.
    pub(super) fn of(level: &Level) -> Vec<Self> {
        level
            .rooms
            .iter()
            .filter(|r| r.use_ == Use::Corridor)
            .flat_map(wings)
            .map(|(low, high)| {
                let axis = usize::from(high[1] - low[1] > high[0] - low[0]);
                Self {
                    axis,
                    from: low[axis],
                    to: high[axis],
                    middle: f64::midpoint(low[1 - axis], high[1 - axis]),
                    width: high[1 - axis] - low[1 - axis],
                }
            })
            // A stub as short as it is wide is part of the wing beside it.
            .filter(|m| m.to - m.from > 1.0)
            .collect()
    }

    /// The point of the line `across` from the middle, at `along`.
    pub(super) fn point(&self, along: f64, across: f64) -> P {
        let mut p = [0.0; 2];
        p[self.axis] = along;
        p[1 - self.axis] = self.middle + across;
        p
    }

    /// The outline of the wing's piece of corridor.
    pub(super) fn outline(&self) -> Vec<P> {
        let half = self.width / 2.0;
        vec![
            self.point(self.from, -half),
            self.point(self.to, -half),
            self.point(self.to, half),
            self.point(self.from, half),
        ]
    }

    pub(super) fn centre(&self) -> P {
        self.point(f64::midpoint(self.from, self.to), 0.0)
    }

    /// Where the lines of two mains `across` from their middles cross, when their wings meet.
    pub(super) fn meets(&self, other: &Self, across: f64) -> Option<P> {
        let near = |m: &Self, v: f64| v > m.from - 1.5 && v < m.to + 1.5;
        (self.axis != other.axis && near(self, other.middle) && near(other, self.middle))
            .then(|| self.point(other.middle + across, across))
    }

    /// How far from the line `p` is, counting what lies past its ends twice.
    pub(super) fn distance(&self, p: P) -> f64 {
        let past = (self.from - p[self.axis])
            .max(p[self.axis] - self.to)
            .max(0.0);
        (p[1 - self.axis] - self.middle).abs() + 2.0 * past
    }

    /// The path from `p` to the main that meets it at right angles, and where along the main it
    /// does so, at a place no other branch has.
    pub(super) fn branch(
        &self,
        obstacles: &Obstacles,
        level: &Level,
        p: P,
        z: f64,
        across: f64,
        taken: &[f64],
    ) -> Option<(Vec<P>, f64)> {
        let low = self.from + 0.4;
        let beside = p[self.axis].clamp(low, (self.to - 0.4).max(low));
        (0..80).find_map(|step| {
            let sign = if step % 2 == 0 { 1.0 } else { -1.0 };
            let along = beside + f64::from((step + 1) / 2) * 0.25 * sign;
            if along < self.from
                || along > self.to
                || taken.iter().any(|t| (t - along).abs() < 0.25)
            {
                return None;
            }
            let mut corner = p;
            corner[self.axis] = along;
            let path = vec![p, corner, self.point(along, across)];
            path.windows(2)
                .all(|w| obstacles.clear(level, w[0], w[1], z))
                .then_some((path, along))
        })
    }
}
