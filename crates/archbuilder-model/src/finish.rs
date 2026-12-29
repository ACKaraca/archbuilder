//! What is laid, painted and fitted in a room, and the clear sizes of it: derived from the
//! boundary of the room and the doors, windows and openings in its walls, never stored.
//!
//! The walls count from the base of the room to its mean height, less the openings in them; the
//! base runs around the room and stops at doors. The reveals of openings are not added.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::insert::{self, HOSTED, Insert};
use crate::room::{self, Entry, State};
use crate::types::STOREY;
use crate::wall::Wall;
use crate::{quantity, spatial};

/// The most corners the clear width of a room is looked for in; a room with more is measured on
/// every nth of them.
const MAX_LINES: usize = 60;
/// How high above the floor of the room an opening may start and still break the base.
const THRESHOLD: f64 = 0.1;

/// The finish quantities and clear sizes of a room, in meters and square meters.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Finish {
    /// The floor, which is also the ceiling of a room with a flat one.
    pub floor: f64,
    /// The walls, less the openings.
    pub walls: f64,
    /// The openings taken off the walls.
    pub openings: f64,
    /// The base along the walls, doors left out.
    pub base: f64,
    /// The size across the main direction of the walls.
    pub width: f64,
    /// The size along the main direction, the longer of the two.
    pub depth: f64,
    /// The shorter side of the largest rectangle that fits in.
    pub clear: f64,
}

/// The direction most of the boundary runs in, a quarter turn being the same.
pub(crate) fn direction(loops: &[Vec<[f64; 2]>]) -> [f64; 2] {
    let mut lengths: Vec<(f64, f64)> = Vec::new();
    for ring in loops {
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let d = [b[0] - a[0], b[1] - a[1]];
            let angle = d[1].atan2(d[0]).rem_euclid(std::f64::consts::FRAC_PI_2);
            let length = d[0].hypot(d[1]);
            let near = |other: f64| {
                let gap = (angle - other).abs();
                gap.min(std::f64::consts::FRAC_PI_2 - gap) < 0.01
            };
            match lengths.iter_mut().find(|(at, _)| near(*at)) {
                Some((_, sum)) => *sum += length,
                None => lengths.push((angle, length)),
            }
        }
    }
    let angle = lengths
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0.0, |(angle, _)| *angle);
    [angle.cos(), angle.sin()]
}

/// The coordinates `values` without repeats, thinned to [`MAX_LINES`].
fn lines(mut values: Vec<f64>) -> Vec<f64> {
    values.sort_by(f64::total_cmp);
    values.dedup_by(|a, b| (*a - *b).abs() < 1.0e-6);
    let step = values.len().div_ceil(MAX_LINES).max(1);
    let last = values.last().copied();
    let mut out: Vec<f64> = values.into_iter().step_by(step).collect();
    if let Some(last) = last
        && out.last().is_none_or(|v| last - v > 1.0e-6)
    {
        out.push(last);
    }
    out
}

/// The shorter side of the largest rectangle along the axes that fits into `loops`.
///
/// The rectangle has its sides on the coordinates of the corners, which is exact for a room with
/// square corners and a little small for others.
fn largest(loops: &[Vec<[f64; 2]>]) -> f64 {
    let pick = |k: usize| lines(loops.iter().flatten().map(|p| p[k]).collect());
    let (xs, ys) = (pick(0), pick(1));
    let inside = |p: [f64; 2]| {
        let mut odd = false;
        for ring in loops {
            odd ^= crate::floor::inside(ring, p);
        }
        odd
    };
    let eps = 1.0e-4;
    // How many cells up from each column are free, row by row.
    let mut high = vec![0.0_f64; xs.len().saturating_sub(1)];
    let mut best = (0.0_f64, 0.0_f64);
    for row in ys.windows(2) {
        let [low, top] = row else { continue };
        for (cell, free) in xs.windows(2).zip(high.iter_mut()) {
            let [left, right] = cell else { continue };
            let whole = [
                [left + eps, low + eps],
                [right - eps, low + eps],
                [right - eps, top - eps],
                [left + eps, top - eps],
                [f64::midpoint(*left, *right), f64::midpoint(*low, *top)],
            ]
            .into_iter()
            .all(inside);
            *free = if whole { *free + top - low } else { 0.0 };
        }
        for from in 0..high.len() {
            let mut least = f64::MAX;
            for (to, free) in high.iter().enumerate().skip(from) {
                least = least.min(*free);
                if least <= 0.0 {
                    break;
                }
                let (Some(a), Some(b)) = (xs.get(from), xs.get(to + 1)) else {
                    break;
                };
                let area = (b - a) * least;
                if area > best.0 {
                    best = (area, least.min(b - a));
                }
            }
        }
    }
    best.1
}

/// The finish of `entry` with the `openings` in its walls: each with the elevation of its bottom.
fn measure(snapshot: &Snapshot, entry: &Entry, openings: &[(Insert, f64)]) -> Finish {
    let q = quantity::room(snapshot, entry);
    let around = q.perimeter.unwrap_or(0.0);
    let height = q.height.unwrap_or(0.0);
    let (mut holes, mut gaps) = (0.0, 0.0);
    for (item, bottom) in openings {
        let low = (bottom - entry.base).max(0.0);
        let top = (bottom + item.height - entry.base).min(height);
        holes += item.width * (top - low).max(0.0);
        if low <= THRESHOLD {
            gaps += item.width;
        }
    }
    let gross = around * height;
    let loops = entry.footprint.loops();
    let along = direction(&loops);
    let turned: Vec<Vec<[f64; 2]>> = loops
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|p| {
                    [
                        p[0] * along[0] + p[1] * along[1],
                        p[1] * along[0] - p[0] * along[1],
                    ]
                })
                .collect()
        })
        .collect();
    let size = |k: usize| {
        let of = turned.iter().flatten().map(|p| p[k]);
        let (low, high) = of.fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
        (high - low).max(0.0)
    };
    let (a, b) = (size(0), size(1));
    Finish {
        floor: q.net_area.unwrap_or(0.0),
        walls: (gross - holes).max(0.0),
        openings: holes.min(gross),
        base: (around - gaps).max(0.0),
        width: a.min(b),
        depth: a.max(b),
        clear: largest(&turned),
    }
}

/// The finishes of the enclosed rooms of `storey`.
#[must_use]
pub fn of_storey(snapshot: &Snapshot, storey: ObjectId) -> BTreeMap<ObjectId, Finish> {
    let entries = room::of_storey(snapshot, storey);
    if entries.is_empty() {
        return BTreeMap::new();
    }
    let Some(level) =
        spatial::get(snapshot, storey).map(|s| spatial::storey_elevation(snapshot, &s))
    else {
        return BTreeMap::new();
    };
    let mut openings: BTreeMap<ObjectId, Vec<(Insert, f64)>> = BTreeMap::new();
    for host in spatial::walls(snapshot, storey) {
        let Some(wall) = Wall::of(snapshot, &host) else {
            continue;
        };
        for key in HOSTED {
            for object in spatial::children(snapshot, key, host.id) {
                let (Some(item), Some(sides)) = (
                    Insert::of(snapshot, &object),
                    insert::relation(snapshot, &object),
                ) else {
                    continue;
                };
                let bottom = level + wall.base_offset + item.sill;
                // An opening within one room is in both faces of its wall.
                for room in [sides.from, sides.to].into_iter().flatten() {
                    openings.entry(room).or_default().push((item, bottom));
                }
            }
        }
    }
    entries
        .iter()
        .filter(|e| e.state() == State::Enclosed)
        .map(|e| {
            let holes = openings.get(&e.id).map_or(&[][..], Vec::as_slice);
            (e.id, measure(snapshot, e, holes))
        })
        .collect()
}

/// The finishes of every enclosed room of the document.
#[must_use]
pub fn all(snapshot: &Snapshot) -> BTreeMap<ObjectId, Finish> {
    spatial::objects(snapshot, STOREY)
        .iter()
        .flat_map(|s| of_storey(snapshot, s.id))
        .collect()
}

/// What a finish is laid on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Surface {
    /// The floor.
    Floor,
    /// The walls.
    Wall,
    /// The ceiling.
    Ceiling,
    /// The base along the walls.
    Base,
}

/// One finish of the project with how much of it there is.
#[derive(Debug, Clone, PartialEq)]
pub struct Total {
    /// Where it is laid.
    pub surface: Surface,
    /// Its name as the rooms give it; empty for the rooms that name none.
    pub name: String,
    /// Square meters; zero for a base.
    pub area: f64,
    /// Meters; zero but for a base.
    pub length: f64,
    /// The rooms.
    pub rooms: Vec<ObjectId>,
}

/// The finishes the rooms name, added up by surface and name.
#[must_use]
pub fn totals(snapshot: &Snapshot) -> Vec<Total> {
    let mut found: BTreeMap<(Surface, String), Total> = BTreeMap::new();
    let measured = all(snapshot);
    for object in spatial::objects(snapshot, crate::types::ROOM) {
        let (Some(finish), Some(room)) = (
            measured.get(&object.id),
            room::Room::from_values(&object.values),
        ) else {
            continue;
        };
        let surfaces = [
            Surface::Floor,
            Surface::Wall,
            Surface::Ceiling,
            Surface::Base,
        ];
        let amounts = [finish.floor, finish.walls, finish.floor, finish.base];
        for ((surface, name), amount) in surfaces.into_iter().zip(room.finishes).zip(amounts) {
            let name = name.unwrap_or_default();
            let total = found
                .entry((surface, crate::names::fold(&name)))
                .or_insert_with(|| Total {
                    surface,
                    name,
                    area: 0.0,
                    length: 0.0,
                    rooms: Vec::new(),
                });
            if surface == Surface::Base {
                total.length += amount;
            } else {
                total.area += amount;
            }
            total.rooms.push(object.id);
        }
    }
    found.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_rectangle_of_an_l_is_its_wide_leg() {
        // 6 by 2 with a leg 3 wide going up 4 more.
        let l = vec![vec![
            [0.0, 0.0],
            [6.0, 0.0],
            [6.0, 2.0],
            [3.0, 2.0],
            [3.0, 6.0],
            [0.0, 6.0],
        ]];
        assert!((largest(&l) - 3.0).abs() < 1.0e-9);
        // A column in the middle leaves the strips beside it.
        let holed = vec![
            vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]],
            vec![[1.5, 1.5], [1.5, 2.0], [2.0, 2.0], [2.0, 1.5]],
        ];
        assert!((largest(&holed) - 2.0).abs() < 1.0e-9);
    }

    #[test]
    fn the_direction_is_that_of_the_longest_walls() {
        let (c, s) = (0.3_f64.cos(), 0.3_f64.sin());
        let turn = |x: f64, y: f64| [x * c - y * s, x * s + y * c];
        let ring = vec![vec![
            turn(0.0, 0.0),
            turn(5.0, 0.0),
            turn(5.0, 3.0),
            turn(0.0, 3.0),
        ]];
        let d = direction(&ring);
        assert!((d[0] - c).abs() < 1.0e-9 && (d[1] - s).abs() < 1.0e-9);
    }
}
