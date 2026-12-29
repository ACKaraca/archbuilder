//! Where things of a given size stand along the walls of a room of any shape: with their backs to
//! a wall, clear of the doors, of what stands there already and of each other, and with free
//! space in front of them.

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::family::loaded::{self, Component};
use crate::floor::Boundary;
use crate::room::Entry;
use crate::types::COMPONENT;
use crate::wall::Wall;
use crate::{insert, phase, spatial};

type P = [f64; 2];
type Quad = [P; 4];

/// The free depth a door needs on both sides of its wall, in meters.
const DOOR_ROOM: f64 = 0.95;
/// The step along a wall that places are tried in, in meters.
const STEP: f64 = 0.05;
/// The most places tried for one thing.
const MOST_TRIED: usize = 20_000;
/// How far things stand off the wall, in meters.
const OFF: f64 = 0.02;

/// A thing that is to stand against a wall, in meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thing {
    /// Its width along the wall.
    pub width: f64,
    /// Its depth.
    pub depth: f64,
    /// The free space in front of it.
    pub front: f64,
    /// The free space on either side.
    pub side: f64,
}

/// Where a thing stands: a point on the wall behind its middle and the direction into the room.
pub type Seat = (P, P);

fn quad(at: P, along: P, inward: P, (from, to): (f64, f64), (near, far): (f64, f64)) -> Quad {
    [(from, near), (to, near), (to, far), (from, far)].map(|(u, v)| {
        [
            at[0] + along[0] * u + inward[0] * v,
            at[1] + along[1] * u + inward[1] * v,
        ]
    })
}

/// Whether two convex shapes share more than a hair.
fn overlap(a: &[P], b: &[P]) -> bool {
    let apart = |of: &[P]| {
        of.iter().zip(of.iter().cycle().skip(1)).any(|(p, q)| {
            let n = [q[1] - p[1], p[0] - q[0]];
            let long = n[0].hypot(n[1]);
            if long < 1.0e-9 {
                return false;
            }
            let span = |shape: &[P]| {
                shape
                    .iter()
                    .map(|c| (c[0] * n[0] + c[1] * n[1]) / long)
                    .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
            };
            let ((a0, a1), (b0, b1)) = (span(a), span(b));
            a1 - 1.0e-3 <= b0 || b1 - 1.0e-3 <= a0
        })
    };
    !apart(a) && !apart(b)
}

/// Whether `shape` lies in `room`: its corners inside, and no edge of the room through it.
fn within(room: &Boundary, shape: &Quad) -> bool {
    let middle = shape
        .iter()
        .fold([0.0; 2], |m, p| [m[0] + p[0] / 4.0, m[1] + p[1] / 4.0]);
    // A hair smaller, so that what touches a wall is inside.
    let small = shape.map(|p| {
        let d = [middle[0] - p[0], middle[1] - p[1]];
        let long = d[0].hypot(d[1]).max(1.0e-9);
        [p[0] + d[0] / long * 0.01, p[1] + d[1] / long * 0.01]
    });
    small.iter().all(|p| room.contains(*p))
        && room.loops.iter().all(|ring| {
            ring.iter()
                .zip(ring.iter().cycle().skip(1))
                .all(|(a, b)| !overlap(&[*a, *b], &small))
        })
}

/// What keeps places of a storey free: the ways of the doors and what stands on the floor.
/// Things that hang above `below` do not count.
fn taken(snapshot: &Snapshot, storey: ObjectId, below: f64) -> Vec<Quad> {
    let doors = spatial::walls(snapshot, storey);
    let doors = doors
        .iter()
        .filter(|o| !phase::is_demolished(snapshot, o.id))
        .filter_map(|o| Some((o.id, Wall::of(snapshot, o)?)))
        .flat_map(|(id, wall)| {
            insert::hosted(snapshot, id)
                .into_iter()
                .filter(|(_, i)| i.kind == insert::Kind::Door || i.sill < 0.1)
                .map(move |(_, i)| {
                    let (at, along) = (wall.point_at(i.distance), wall.tangent_at(i.distance));
                    let (half, far) = (i.width / 2.0, DOOR_ROOM + wall.thickness / 2.0);
                    quad(at, along, [-along[1], along[0]], (-half, half), (-far, far))
                })
        });
    let things = spatial::children(snapshot, COMPONENT, storey);
    let things = things
        .iter()
        .filter(|o| !phase::is_demolished(snapshot, o.id))
        .filter_map(|o| loaded::standing(snapshot, &Component::of(o)?))
        .filter(|(_, (low, high))| *low < below && *high > 0.02)
        .filter_map(|(corners, _)| Quad::try_from(corners).ok());
    doors.chain(things).collect()
}

/// Places for `things` in `room`, one after another along its walls; `None` for one that does not
/// fit.
#[must_use]
pub fn along_walls(
    snapshot: &Snapshot,
    storey: ObjectId,
    room: &Entry,
    things: &[Thing],
) -> Vec<Option<Seat>> {
    let boundary = room.footprint.boundary();
    let mut walls: Vec<(P, P, P, f64)> = Vec::new();
    for ring in &boundary.loops {
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let d = [b[0] - a[0], b[1] - a[1]];
            let long = d[0].hypot(d[1]);
            if long < 0.2 {
                continue;
            }
            let along = [d[0] / long, d[1] / long];
            let left = [-along[1], along[0]];
            let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
            let inside =
                boundary.contains([middle[0] + left[0] * 0.05, middle[1] + left[1] * 0.05]);
            let inward = if inside { left } else { [-left[0], -left[1]] };
            walls.push((*a, along, inward, long));
        }
    }
    // The longest wall takes the first things.
    walls.sort_by(|a, b| b.3.total_cmp(&a.3));
    place(&boundary, &walls, &taken(snapshot, storey, 1.9), things)
}

fn place(
    room: &Boundary,
    walls: &[(P, P, P, f64)],
    taken: &[Quad],
    things: &[Thing],
) -> Vec<Option<Seat>> {
    // What stands, and the free space in front, which others may share but not stand in.
    let mut solid: Vec<Quad> = taken.to_vec();
    let mut open: Vec<Quad> = Vec::new();
    things
        .iter()
        .map(|t| {
            let tried = walls.iter().flat_map(|(a, along, inward, long)| {
                let mut at = Vec::new();
                let mut u = t.width / 2.0 + t.side.max(OFF);
                while u <= long - t.width / 2.0 - t.side.max(OFF) + 1.0e-9 && at.len() < 2000 {
                    at.push(([a[0] + along[0] * u, a[1] + along[1] * u], *along, *inward));
                    u += STEP;
                }
                at
            });
            let half = t.width / 2.0;
            let (seat, body, front) = tried.take(MOST_TRIED).find_map(|(at, along, inward)| {
                let body = quad(at, along, inward, (-half, half), (OFF, OFF + t.depth));
                let wide = half + t.side;
                let around = quad(at, along, inward, (-wide, wide), (OFF, OFF + t.depth));
                let reach = OFF + t.depth + t.front;
                let front = quad(at, along, inward, (-half, half), (OFF + t.depth, reach));
                let free = within(room, &body)
                    && within(room, &front)
                    && solid
                        .iter()
                        .all(|s| !overlap(s, &around) && !overlap(s, &front))
                    && open.iter().all(|s| !overlap(s, &body));
                free.then_some(((at, inward), body, front))
            })?;
            solid.push(body);
            if t.front > 0.0 {
                open.push(front);
            }
            Some((
                [seat.0[0] + seat.1[0] * OFF, seat.0[1] + seat.1[1] * OFF],
                seat.1,
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_stand_clear_of_a_door_and_of_each_other() {
        // A room of 4 by 3 m with the way of a door in the middle of its south wall.
        let room = Boundary::polygons(vec![vec![[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]]]);
        let walls = [
            ([0.0, 0.0], [1.0, 0.0], [0.0, 1.0], 4.0),
            ([4.0, 3.0], [-1.0, 0.0], [0.0, -1.0], 4.0),
        ];
        let door = [[1.5, -0.2], [2.4, -0.2], [2.4, 0.95], [1.5, 0.95]];
        let thing = |width| Thing {
            width,
            depth: 0.6,
            front: 0.8,
            side: 0.1,
        };
        let seats = place(
            &room,
            &walls,
            &[door],
            &[thing(1.0), thing(1.2), thing(3.0), thing(3.0)],
        );
        // One on either side of the door, a long one across, and no room for the next.
        assert!(seats[0].is_some_and(|s| s.0[0] < 1.0 && s.0[1] < 0.1));
        assert!(seats[1].is_some_and(|s| s.0[0] > 3.0 && s.0[1] < 0.1));
        assert!(seats[2].is_some_and(|s| s.0[1] > 2.9));
        assert_eq!(seats[3], None);
    }
}
