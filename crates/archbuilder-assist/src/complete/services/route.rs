//! Where devices stand in a room and how a run gets from one point to another.

use super::super::read::{Area, Level, P, dist, inside};
use crate::plan::Use;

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
        _ => [0.08, 0.04],
    }
}

/// What runs and devices keep out of on a storey.
pub(super) struct Obstacles {
    /// The middle and half sizes of each column.
    pub columns: Vec<(P, [f64; 2])>,
}

impl Obstacles {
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
            (ends || !self.hits(p, 0.02))
                && (!(0.8..2.2).contains(&z)
                    || level.walls.iter().all(|w| {
                        let (along, across) = w.project(p);
                        across > w.thickness / 2.0 + 0.1
                            || !w
                                .holes
                                .iter()
                                .any(|h| h.window && along > h.from && along < h.to)
                    }))
        })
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
                        && level
                            .rooms
                            .iter()
                            .any(|r| r.use_ != Use::Corridor && inside(&r.polygon, p))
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
        let side = if inside(&room.polygon, mid) {
            1.0
        } else {
            -1.0
        };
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
                .find(|q| inside(&room.polygon, *q) && !obstacles.hits(*q, 0.3))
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
    .find(|p| inside(&room.polygon, *p) && !obstacles.hits(*p, 0.3))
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
            if inside(&room.polygon, at) {
                out.push(Spot {
                    at,
                    turn: d[1].atan2(d[0]),
                });
            }
        }
    }
    out
}

/// The line of the duct mains of a storey: along the longest corridor.
pub(super) struct Main {
    /// 0 when it runs along x.
    axis: usize,
    from: f64,
    to: f64,
    middle: f64,
}

impl Main {
    pub(super) fn of(level: &Level) -> Option<Self> {
        level
            .rooms
            .iter()
            .filter(|r| r.use_ == Use::Corridor)
            .map(|r| {
                let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
                for p in &r.polygon {
                    low = [low[0].min(p[0]), low[1].min(p[1])];
                    high = [high[0].max(p[0]), high[1].max(p[1])];
                }
                let axis = usize::from(high[1] - low[1] > high[0] - low[0]);
                Self {
                    axis,
                    from: low[axis],
                    to: high[axis],
                    middle: f64::midpoint(low[1 - axis], high[1 - axis]),
                }
            })
            .max_by(|a, b| (a.to - a.from).total_cmp(&(b.to - b.from)))
    }

    fn point(&self, along: f64, across: f64) -> P {
        let mut p = [0.0; 2];
        p[self.axis] = along;
        p[1 - self.axis] = self.middle + across;
        p
    }

    /// Where the riser of the building should be looked for.
    pub(super) fn start(&self) -> P {
        self.point(f64::midpoint(self.from, self.to), 0.0)
    }

    /// Where a branch from `p` meets the main: beside it, at a place no other branch has.
    pub(super) fn tee(&self, p: P, across: f64, taken: &mut Vec<f64>) -> P {
        let mut along = p[self.axis];
        while taken.iter().any(|t| (t - along).abs() < 0.25) {
            along += 0.25;
        }
        taken.push(along);
        self.point(along, across)
    }

    /// The ends of a main that serves the branches at `taken`.
    pub(super) fn ends(&self, taken: &[f64], across: f64) -> (P, P) {
        let low = taken.iter().copied().fold(f64::INFINITY, f64::min);
        let high = taken.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (self.point(low, across), self.point(high, across))
    }
}
