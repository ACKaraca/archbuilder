//! The shape of a room measured by tape: the lengths of its walls and of diagonals between its
//! corners are fitted together by least squares, and what does not fit is shown measure by
//! measure. Corners without a diagonal keep the angle they were typed with, a right angle as a
//! rule.

use std::f64::consts::{PI, TAU};

use crate::frame::Skyline;

type P = [f64; 2];

/// The most walls of a room.
pub const MAX_SIDES: usize = 60;
/// The most diagonals of a room.
pub const MAX_DIAGONALS: usize = 200;
/// The lengths a measure may have, in meters.
pub const LENGTH_RANGE: (f64, f64) = (0.03, 200.0);
/// The angles a corner may have inside the room, in radians.
pub const ANGLE_RANGE: (f64, f64) = (0.17, TAU - 0.17);
/// How far a measure may miss before it is pointed out, in meters.
pub const TOLERANCE: f64 = 0.02;
/// How exactly a length is measured, in meters.
const LENGTH_ERROR: f64 = 0.005;
/// How far a corner may be from the angle typed, in radians: measures come first.
const ANGLE_ERROR: f64 = 0.1;

/// A wall of the room, along its inner face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Side {
    /// The length measured, in meters.
    pub length: f64,
    /// The angle inside the room at its end, in radians.
    pub angle: f64,
}

/// A length measured between two corners; corner 0 is where the first side starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Diagonal {
    /// One corner.
    pub from: usize,
    /// The other one.
    pub to: usize,
    /// The length measured, in meters.
    pub length: f64,
}

/// What was measured, going once around the room.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Survey {
    /// The sides in order.
    pub sides: Vec<Side>,
    /// The diagonals.
    pub diagonals: Vec<Diagonal>,
}

/// The shape that fits the measures best.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitted {
    /// The corners, counterclockwise: the first at the origin, the second on the x axis.
    pub corners: Vec<P>,
    /// How much longer each measure is in the shape than on the tape, in meters: the sides, then
    /// the diagonals.
    pub misses: Vec<f64>,
    /// The diagonals still missing for a shape that does not lean on the angles typed.
    pub missing: usize,
    /// The measure that is likely wrong, counted like `misses`: without it the rest fits.
    pub wrong: Option<usize>,
}

impl Fitted {
    /// The angles inside the room at the ends of the sides, in radians.
    #[must_use]
    pub fn angles(&self) -> Vec<f64> {
        let n = self.corners.len();
        let way = |i: usize| minus(self.corners[(i + 1) % n], self.corners[i % n]);
        (0..n).map(|i| PI - turn(way(i), way(i + 1))).collect()
    }

    /// The area in square meters.
    #[must_use]
    pub fn area(&self) -> f64 {
        crate::floor::signed_area(&self.corners)
    }

    /// The largest miss, in meters.
    #[must_use]
    pub fn worst(&self) -> f64 {
        worst(&self.misses)
    }

    /// The center lines of walls outside the sides, `thickness` each.
    #[must_use]
    pub fn center_lines(&self, thickness: &[f64]) -> Vec<[P; 2]> {
        let n = self.corners.len();
        let of = |i: usize| {
            let (a, b) = (self.corners[i % n], self.corners[(i + 1) % n]);
            let d = unit(minus(b, a));
            let half = thickness.get(i % n).copied().unwrap_or_default() / 2.0;
            (a, b, d, [d[1] * half, -d[0] * half])
        };
        // Where the lines of side `i` and the next one meet, seen from `p` on the first of them.
        let meet = |i: usize, p: P| {
            let ((.., d, out), (q, _, e, next)) = (of(i), of(i + 1));
            let start = [p[0] + out[0], p[1] + out[1]];
            let across = cross(d, e);
            // Two sides in one line: each ends square to the corner.
            if across.abs() < 0.05 {
                return None;
            }
            let t = cross(minus([q[0] + next[0], q[1] + next[1]], start), e) / across;
            Some([start[0] + d[0] * t, start[1] + d[1] * t])
        };
        (0..n)
            .map(|i| {
                let (a, b, _, out) = of(i);
                let before = (i + n - 1) % n;
                let start = meet(before, self.corners[before]);
                [
                    start.unwrap_or([a[0] + out[0], a[1] + out[1]]),
                    meet(i, a).unwrap_or([b[0] + out[0], b[1] + out[1]]),
                ]
            })
            .collect()
    }
}

/// Where a shape is put in the plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// Where the first corner is.
    pub start: P,
    /// The direction of the first side, in radians.
    pub direction: f64,
    /// Whether the room was gone around clockwise.
    pub clockwise: bool,
}

impl Place {
    /// The point `p` of the shape in the plan.
    #[must_use]
    pub fn put(&self, p: P) -> P {
        let y = if self.clockwise { -p[1] } else { p[1] };
        let (sin, cos) = self.direction.sin_cos();
        [
            self.start[0] + p[0] * cos - y * sin,
            self.start[1] + p[0] * sin + y * cos,
        ]
    }
}

fn minus(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn unit(v: P) -> P {
    let l = v[0].hypot(v[1]).max(f64::MIN_POSITIVE);
    [v[0] / l, v[1] / l]
}

/// How far the way turns to the left from `a` to `b`, from -π to π.
fn turn(a: P, b: P) -> f64 {
    cross(a, b).atan2(a[0] * b[0] + a[1] * b[1])
}

fn worst(misses: &[f64]) -> f64 {
    misses.iter().fold(0.0, |w, m| w.max(m.abs()))
}

impl Survey {
    /// Whether the measures can be fitted: enough sides, lengths and angles in their ranges, and
    /// diagonals between corners that no side joins.
    #[must_use]
    pub fn valid(&self) -> bool {
        let n = self.sides.len();
        let long = |l: f64| (LENGTH_RANGE.0..=LENGTH_RANGE.1).contains(&l);
        (3..=MAX_SIDES).contains(&n)
            && self.diagonals.len() <= MAX_DIAGONALS
            && self
                .sides
                .iter()
                .all(|s| long(s.length) && (ANGLE_RANGE.0..=ANGLE_RANGE.1).contains(&s.angle))
            && self.diagonals.iter().all(|d| {
                let apart = d.from.abs_diff(d.to);
                d.from < n && d.to < n && apart > 1 && apart < n - 1 && long(d.length)
            })
    }

    /// The shape that fits the measures best; `None` for measures that are not
    /// [`valid`](Self::valid) or fit no room at all.
    #[must_use]
    pub fn fit(&self) -> Option<Fitted> {
        if !self.valid() {
            return None;
        }
        let (corners, misses) = self.shape(None)?;
        let least = self.sides.len() - 3;
        let missing = least.saturating_sub(self.diagonals.len());
        let before = worst(&misses);
        // With a single diagonal too many each measure could be the wrong one.
        let wrong = (self.diagonals.len() > least + 1 && before > TOLERANCE)
            .then(|| {
                (0..misses.len())
                    .filter_map(|k| {
                        let (_, mut left) = self.shape(Some(k))?;
                        left[k] = 0.0;
                        Some((k, worst(&left)))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
            })
            .flatten()
            .filter(|(_, left)| *left < 0.4 * before)
            .map(|(k, _)| k);
        Some(Fitted {
            corners,
            misses,
            missing,
            wrong,
        })
    }

    /// The corners by the lengths and angles as typed, closed by moving each a little.
    fn typed(&self) -> (Vec<P>, Vec<f64>) {
        let count = |k: usize| f64::from(u32::try_from(k).unwrap_or(u32::MAX));
        let turns: Vec<f64> = self.sides.iter().map(|s| PI - s.angle).collect();
        let more = (TAU - turns.iter().sum::<f64>()) / count(turns.len());
        let turns: Vec<f64> = turns.iter().map(|t| t + more).collect();
        let mut corners = Vec::with_capacity(turns.len());
        let (mut at, mut way) = ([0.0, 0.0], 0.0_f64);
        for (side, turn) in self.sides.iter().zip(&turns) {
            corners.push(at);
            at = [
                at[0] + side.length * way.cos(),
                at[1] + side.length * way.sin(),
            ];
            way += turn;
        }
        let whole: f64 = self.sides.iter().map(|s| s.length).sum();
        let mut gone = 0.0;
        for (corner, side) in corners.iter_mut().zip(&self.sides) {
            for (c, off) in corner.iter_mut().zip(at) {
                *c -= off * gone / whole;
            }
            gone += side.length;
        }
        (corners, turns)
    }

    /// The best corners without the measure `but`, and by how much each measure misses.
    fn shape(&self, but: Option<usize>) -> Option<(Vec<P>, Vec<f64>)> {
        let n = self.sides.len();
        let (mut corners, turns) = self.typed();
        let lengths: Vec<(usize, usize, f64)> = self
            .sides
            .iter()
            .enumerate()
            .map(|(i, s)| (i, (i + 1) % n, s.length))
            .chain(self.diagonals.iter().map(|d| (d.from, d.to, d.length)))
            .collect();
        let misses = |at: &[P]| -> Vec<f64> {
            let far = |(a, b, l): &(usize, usize, f64)| {
                let v = minus(at[*b], at[*a]);
                v[0].hypot(v[1]) - l
            };
            lengths.iter().map(far).collect()
        };
        let bends = |at: &[P], i: usize| {
            let way = |i: usize| minus(at[(i + 1) % n], at[i % n]);
            let off = turn(way(i), way(i + 1)) - turns[i];
            off - TAU * (off / TAU).round()
        };
        let cost = |at: &[P]| -> f64 {
            let far = misses(at);
            let of = |(k, m): (usize, &f64)| (m / LENGTH_ERROR).powi(2) * used(but, k);
            far.iter().enumerate().map(of).sum::<f64>()
                + (0..n)
                    .map(|i| (bends(at, i) / ANGLE_ERROR).powi(2))
                    .sum::<f64>()
        };
        let (mut now, mut hold) = (cost(&corners), 1.0e-3 / LENGTH_ERROR.powi(2));
        for _ in 0..200 {
            let mut sums = Sums::new(2 * n, hold);
            for (k, ((a, b, _), miss)) in lengths.iter().zip(misses(&corners)).enumerate() {
                let d = unit(minus(corners[*b], corners[*a]));
                let row = [(*a, [-d[0], -d[1]]), (*b, d)];
                sums.add(&row, miss, used(but, k) / LENGTH_ERROR.powi(2));
            }
            for i in 0..n {
                let (a, b, c) = (i, (i + 1) % n, (i + 2) % n);
                // How the direction of a side changes when its end moves.
                let swing = |from: usize, to: usize| {
                    let v = minus(corners[to], corners[from]);
                    let l = (v[0] * v[0] + v[1] * v[1]).max(1.0e-9);
                    [-v[1] / l, v[0] / l]
                };
                let (p, q) = (swing(a, b), swing(b, c));
                let row = [(a, p), (b, [-p[0] - q[0], -p[1] - q[1]]), (c, q)];
                sums.add(&row, bends(&corners, i), ANGLE_ERROR.powi(-2));
            }
            let step = sums.step()?;
            let next: Vec<P> = corners
                .iter()
                .zip(step.chunks_exact(2))
                .map(|(c, s)| [c[0] - s[0], c[1] - s[1]])
                .collect();
            let then = cost(&next);
            if !then.is_finite() || then > now {
                hold *= 10.0;
                if hold > 1.0e12 {
                    break;
                }
                continue;
            }
            hold = (hold / 10.0).max(1.0e-3);
            corners = next;
            let done = step.iter().all(|s| s.abs() < 1.0e-7);
            now = then;
            if done {
                break;
            }
        }
        // A shape that crosses itself or has no width is no room.
        let whole: f64 = self.sides.iter().map(|s| s.length).sum();
        let least = 5.0e-4 * whole * whole;
        if crate::floor::loop_crosses(&corners) || crate::floor::signed_area(&corners) < least {
            return None;
        }
        let far = misses(&corners);
        let d = unit(minus(corners[1], corners[0]));
        let first = corners[0];
        let straight = corners
            .iter()
            .map(|c| {
                let v = minus(*c, first);
                [v[0] * d[0] + v[1] * d[1], cross(d, v)]
            })
            .collect();
        Some((straight, far))
    }
}

/// The weight of the measure `k` when the one at `but` is left out.
fn used(but: Option<usize>, k: usize) -> f64 {
    if but == Some(k) { 0.0 } else { 1.0 }
}

/// The normal equations of one step.
struct Sums {
    /// The lower half, row by row.
    rows: Vec<Vec<f64>>,
    right: Vec<f64>,
}

impl Sums {
    fn new(size: usize, hold: f64) -> Self {
        let row = |i: usize| {
            let mut row = vec![0.0; i + 1];
            row[i] = hold;
            row
        };
        Self {
            rows: (0..size).map(row).collect(),
            right: vec![0.0; size],
        }
    }

    /// Adds a measure that is off by `miss` and changes with the corners by `row`.
    fn add(&mut self, row: &[(usize, P)], miss: f64, weight: f64) {
        let parts: Vec<(usize, f64)> = row
            .iter()
            .flat_map(|(corner, d)| [(2 * corner, d[0]), (2 * corner + 1, d[1])])
            .collect();
        for (i, di) in &parts {
            self.right[*i] += weight * di * miss;
            for (j, dj) in parts.iter().filter(|(j, _)| j <= i) {
                self.rows[*i][*j] += weight * di * dj;
            }
        }
    }

    fn step(self) -> Option<Vec<f64>> {
        Some(Skyline::full(self.rows).factored()?.solve(self.right))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use super::*;

    const SQUARE: f64 = PI / 2.0;

    fn sides(lengths: &[f64]) -> Vec<Side> {
        let of = |l: &f64| Side {
            length: *l,
            angle: SQUARE,
        };
        lengths.iter().map(of).collect()
    }

    fn diagonal(from: usize, to: usize, length: f64) -> Diagonal {
        Diagonal { from, to, length }
    }

    fn close(a: f64, b: f64, by: f64) {
        assert!((a - b).abs() < by, "{a} is not {b}");
    }

    #[test]
    fn a_diagonal_turns_a_rectangle_into_the_leaning_room_it_is() {
        // Without one the corners stay square.
        let mut room = Survey {
            sides: sides(&[4.0, 3.0, 4.0, 3.0]),
            diagonals: Vec::new(),
        };
        let fitted = room.fit().unwrap();
        assert_eq!(fitted.missing, 1);
        close(fitted.area(), 12.0, 1.0e-4);
        // The law of cosines with 85° between the first two sides.
        let angle = 85_f64.to_radians();
        let across = (16.0 + 9.0 - 24.0 * angle.cos()).sqrt();
        room.diagonals.push(diagonal(0, 2, across));
        let fitted = room.fit().unwrap();
        assert_eq!((fitted.missing, fitted.wrong), (0, None));
        close(fitted.angles()[0], angle, 0.003);
        close(fitted.area(), 12.0 * angle.sin(), 0.01);
        assert!(fitted.worst() < 0.002);
        let walls = fitted.center_lines(&[0.2; 4]);
        close(walls[0][0][1], -0.1, 1.0e-9);
        for (wall, next) in walls.iter().zip(walls.iter().cycle().skip(1)) {
            close(wall[1][0], next[0][0], 1.0e-9);
            close(wall[1][1], next[0][1], 1.0e-9);
        }
    }

    #[test]
    fn the_wrong_measure_of_an_l_shaped_room_is_found() {
        // The corners of the room: 0,0 6,0 6,3 2.5,3 2.5,5 0,5.
        let at = [
            [0.0, 0.0],
            [6.0, 0.0],
            [6.0, 3.0],
            [2.5, 3.0],
            [2.5, 5.0],
            [0.0, 5.0],
        ];
        let far = |a: usize, b: usize| {
            let v = minus(at[b], at[a]);
            v[0].hypot(v[1])
        };
        let mut room = Survey {
            sides: sides(&[6.0, 3.0, 3.5, 2.0, 2.5, 5.0]),
            diagonals: [(0, 2), (0, 3), (0, 4), (1, 5), (1, 3), (3, 5)]
                .map(|(a, b)| diagonal(a, b, far(a, b)))
                .to_vec(),
        };
        room.sides[2].angle = 3.0 * SQUARE;
        let fitted = room.fit().unwrap();
        assert!(fitted.worst() < 1.0e-6 && fitted.wrong.is_none());
        close(fitted.area(), 23.0, 1.0e-4);
        close(fitted.angles()[2], 3.0 * SQUARE, 1.0e-4);
        // 20 cm misread on the tape.
        room.diagonals[1].length += 0.2;
        let fitted = room.fit().unwrap();
        assert!(fitted.worst() > TOLERANCE);
        assert_eq!(fitted.wrong, Some(7));
    }

    #[test]
    fn measures_of_no_room_are_refused() {
        let room = |lengths: &[f64], diagonals: Vec<Diagonal>| Survey {
            sides: sides(lengths),
            diagonals,
        };
        assert_eq!(room(&[4.0, 3.0], Vec::new()).fit(), None);
        assert_eq!(room(&[4.0, 3.0, f64::NAN, 3.0], Vec::new()).fit(), None);
        assert_eq!(room(&[9.0, 1.0, 1.0], Vec::new()).fit(), None);
        // A long corridor is one.
        assert!(room(&[60.0, 1.0, 60.0, 1.0], Vec::new()).fit().is_some());
        let next = vec![diagonal(0, 1, 3.0)];
        assert_eq!(room(&[4.0, 3.0, 4.0, 3.0], next).fit(), None);
        let far = vec![diagonal(0, 9, 3.0)];
        assert_eq!(room(&[4.0, 3.0, 4.0, 3.0], far).fit(), None);
    }

    #[test]
    fn a_clockwise_room_lies_to_the_right_of_its_first_side() {
        let place = Place {
            start: [1.0, 1.0],
            direction: SQUARE,
            clockwise: true,
        };
        let p = place.put([2.0, 1.0]);
        close(p[0], 2.0, 1.0e-9);
        close(p[1], 3.0, 1.0e-9);
    }
}
