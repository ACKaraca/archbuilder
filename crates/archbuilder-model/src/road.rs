//! Roads and paths by their axis: a site region ([`crate::site_region`]) with a width. The corners
//! of the axis are rounded, the road follows the ground along it with a limited slope and lies
//! level across, and the ground meets its edges by banks ([`crate::grading`]).

use arc_doc::Value;

use crate::grading::{self, Shape};
use crate::site_region::Region;
use crate::terrain::Piece;
use crate::topo::{self, through};
use crate::types::{self, site_region as field};

type P = [f64; 2];

/// The range of the width of the road and of a sidewalk, in meters.
pub const WIDTH_RANGE: (f64, f64) = (0.5, 60.0);
/// The range of the radius of the axis in its corners, in meters.
pub const RADIUS_RANGE: (f64, f64) = (0.0, 1000.0);
/// The range of the steepest slope along the road, as rise over run.
pub const GRADE_RANGE: (f64, f64) = (0.005, 0.5);
/// How far a sidewalk stands over the road, in meters.
pub const CURB: f64 = 0.12;
/// The longest stretch of a road with one slope, in meters.
const STRETCH: f64 = 4.0;
/// The most dashes along the middle of one road.
const MAX_DASHES: usize = 5000;
/// The most cross sections of one road.
const MAX_STATIONS: usize = 400;

/// What makes a site region a road.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Road {
    /// The width of the carriageway.
    pub width: f64,
    /// The width of the sidewalk on each side; 0 for none.
    pub walk: f64,
    /// The radius of the axis in its corners, as far as the sides are long enough.
    pub radius: f64,
    /// The steepest slope along the road.
    pub grade: f64,
    /// The run of the banks beside the road per meter of height.
    pub batter: f64,
}

impl Default for Road {
    fn default() -> Self {
        Self {
            width: 6.0,
            walk: 0.0,
            radius: 8.0,
            grade: 0.08,
            batter: 1.5,
        }
    }
}

/// One cross section: a point of the axis and the vector to its left that is one meter off the
/// axis on both sides of a corner.
#[derive(Debug, Clone, Copy)]
struct Station {
    at: P,
    left: P,
}

fn distance(a: P, b: P) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

impl Road {
    /// The road of the stored values of a site region; `None` for another region.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let default = Self::default();
        let get = |at| types::meters(values, at);
        let number = |at: usize| match values.get(at) {
            Some(Some(Value::F64(v))) => Some(*v),
            _ => None,
        };
        Some(Self {
            width: get(field::ROAD_WIDTH).filter(|w| *w > 0.0)?,
            walk: get(field::WALK_WIDTH).unwrap_or(0.0),
            radius: get(field::RADIUS).unwrap_or(default.radius),
            grade: number(field::GRADE).unwrap_or(default.grade),
            batter: number(field::BATTER).unwrap_or(default.batter),
        })
    }

    /// Writes the road into the record `values`.
    pub fn write(&self, values: &mut Vec<Option<Value>>) {
        if values.len() <= field::BATTER {
            values.resize(field::BATTER + 1, None);
        }
        for (at, value) in [
            (field::ROAD_WIDTH, types::length(self.width)),
            (field::WALK_WIDTH, types::length(self.walk)),
            (field::RADIUS, types::length(self.radius)),
            (field::GRADE, Value::F64(self.grade)),
            (field::BATTER, Value::F64(self.batter)),
        ] {
            if let Some(slot) = values.get_mut(at) {
                *slot = Some(value);
            }
        }
    }

    /// Whether every size is in its range.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let within = |v: f64, (lo, hi): (f64, f64)| (lo - 1.0e-9..=hi + 1.0e-9).contains(&v);
        within(self.width, WIDTH_RANGE)
            && (self.walk.abs() < 1.0e-9 || within(self.walk, WIDTH_RANGE))
            && within(self.radius, RADIUS_RANGE)
            && within(self.grade, GRADE_RANGE)
            && within(self.batter, grading::BATTER_RANGE)
    }

    /// Half of the whole width.
    #[must_use]
    pub fn half(&self) -> f64 {
        self.width / 2.0 + self.walk
    }

    /// The axis through `points` with its corners rounded.
    #[must_use]
    pub fn axis(&self, points: &[P]) -> Vec<P> {
        let mut out: Vec<P> = Vec::new();
        for (k, &p) in points.iter().enumerate() {
            let (Some(&a), Some(&b)) = (
                k.checked_sub(1).and_then(|j| points.get(j)),
                points.get(k + 1),
            ) else {
                out.push(p);
                continue;
            };
            let (la, lb) = (distance(p, a), distance(p, b));
            if la < 1.0e-6 || lb < 1.0e-6 {
                continue;
            }
            let (u, v) = (
                [(a[0] - p[0]) / la, (a[1] - p[1]) / la],
                [(b[0] - p[0]) / lb, (b[1] - p[1]) / lb],
            );
            let opening = (u[0] * v[0] + u[1] * v[1]).clamp(-1.0, 1.0).acos();
            let tan = (opening / 2.0).tan();
            // The tangents of two corners share the side between them.
            let tangent = (self.radius / tan).min(la.min(lb) / 2.0);
            let radius = tangent * tan;
            if radius < 0.05 || std::f64::consts::PI - opening < 0.01 {
                out.push(p);
                continue;
            }
            let start = [p[0] + u[0] * tangent, p[1] + u[1] * tangent];
            let to_center = radius / (opening / 2.0).sin();
            let m = [u[0] + v[0], u[1] + v[1]];
            let ml = m[0].hypot(m[1]);
            let c = [p[0] + m[0] / ml * to_center, p[1] + m[1] / ml * to_center];
            let side = if u[0] * v[1] - u[1] * v[0] > 0.0 {
                -1.0
            } else {
                1.0
            };
            let turn = side * (std::f64::consts::PI - opening);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "at most 24 parts"
            )]
            let parts = (turn.abs() / 0.15).ceil().clamp(2.0, 24.0) as u32;
            let r = [start[0] - c[0], start[1] - c[1]];
            for i in 0..=parts {
                let (sin, cos) = (turn * f64::from(i) / f64::from(parts)).sin_cos();
                out.push([
                    c[0] + r[0] * cos - r[1] * sin,
                    c[1] + r[0] * sin + r[1] * cos,
                ]);
            }
        }
        out.dedup_by(|a, b| distance(*a, *b) < 1.0e-6);
        out
    }

    fn stations(&self, points: &[P]) -> Vec<Station> {
        let axis = self.axis(points);
        let length: f64 = axis.windows(2).map(|w| distance(w[0], w[1])).sum();
        #[allow(clippy::cast_precision_loss, reason = "a small count")]
        let step = STRETCH.max(length / (MAX_STATIONS as f64 / 2.0));
        let mut line: Vec<P> = Vec::new();
        for w in axis.windows(2) {
            let (a, b) = (w[0], w[1]);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "bounded by the step"
            )]
            let parts = (distance(a, b) / step).ceil().clamp(1.0, 400.0) as u32;
            line.extend((0..parts).map(|i| {
                let t = f64::from(i) / f64::from(parts);
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            }));
        }
        line.extend(axis.last());
        let normal = |a: P, b: P| {
            let l = distance(a, b);
            [(a[1] - b[1]) / l, (b[0] - a[0]) / l]
        };
        (0..line.len())
            .filter_map(|k| {
                let at = *line.get(k)?;
                let before = k
                    .checked_sub(1)
                    .and_then(|j| line.get(j))
                    .map(|p| normal(*p, at));
                let after = line.get(k + 1).map(|p| normal(at, *p));
                let (m, n) = (before.or(after)?, after.or(before)?);
                let sum = [m[0] + n[0], m[1] + n[1]];
                // The miter of a sharp corner reaches no farther than three half widths.
                let scale = 2.0 / (sum[0] * sum[0] + sum[1] * sum[1]).max(0.45);
                Some(Station {
                    at,
                    left: [sum[0] * scale, sum[1] * scale],
                })
            })
            .collect()
    }

    /// The band between the distances `from` and `to` left of the axis (negative on the right) as
    /// one outline.
    #[must_use]
    pub fn band(&self, points: &[P], from: f64, to: f64) -> Vec<P> {
        let stations = self.stations(points);
        let at = |s: &Station, d: f64| [s.at[0] + s.left[0] * d, s.at[1] + s.left[1] * d];
        stations
            .iter()
            .map(|s| at(s, from))
            .chain(stations.iter().rev().map(|s| at(s, to)))
            .collect()
    }

    /// The line at the distance `d` left of the axis.
    #[must_use]
    pub fn beside(&self, points: &[P], d: f64) -> Vec<P> {
        self.stations(points)
            .iter()
            .map(|s| [s.at[0] + s.left[0] * d, s.at[1] + s.left[1] * d])
            .collect()
    }

    /// The carriageway and the sidewalks as outlines, each with how far it stands over the ground.
    #[must_use]
    pub fn surfaces(&self, points: &[P]) -> Vec<(Vec<P>, f64)> {
        let (edge, half) = (self.width / 2.0, self.half());
        let mut out = vec![(self.band(points, -edge, edge), 0.0)];
        if self.walk > 0.0 {
            out.push((self.band(points, edge, half), CURB));
            out.push((self.band(points, -half, -edge), CURB));
        }
        out
    }

    /// The painted dashes along the middle of a road wide enough for two lanes.
    #[must_use]
    pub fn center_dashes(&self, points: &[P]) -> Vec<[P; 2]> {
        const LANES: f64 = 4.5;
        const DASH: f64 = 3.0;
        const GAP: f64 = 4.5;
        if self.width < LANES {
            return Vec::new();
        }
        let mut out = Vec::new();
        // How far the pattern has come, from the start of a dash.
        let mut at = 0.0;
        for w in self.axis(points).windows(2) {
            let length = distance(w[0], w[1]);
            let point = |t: f64| {
                let f = t / length;
                [
                    w[0][0] + (w[1][0] - w[0][0]) * f,
                    w[0][1] + (w[1][1] - w[0][1]) * f,
                ]
            };
            let mut t = 0.0;
            while t < length && out.len() < MAX_DASHES {
                let dash = at < DASH;
                let step = (if dash { DASH } else { DASH + GAP } - at).min(length - t);
                if dash {
                    out.push([point(t), point(t + step)]);
                }
                t += step;
                at = (at + step) % (DASH + GAP);
                if step < 1.0e-9 {
                    break;
                }
            }
        }
        out
    }

    /// The outline of the road with its sidewalks, counterclockwise.
    #[must_use]
    pub fn outline(&self, points: &[P]) -> Vec<P> {
        self.band(points, -self.half(), self.half())
    }

    /// The road laid on the ground: the bed at the height of the ground under the axis, made even
    /// so that no stretch is steeper than its slope. `None` away from the ground.
    pub(crate) fn shape(&self, points: &[P], ground: &[&[Piece]]) -> Option<Shape> {
        let stations = self.stations(points);
        let axis: Vec<P> = stations.iter().map(|s| s.at).collect();
        // Off the terrain there is nothing to lay the road into.
        let z = even(&axis, &grading::heights(ground, &axis)?, self.grade);
        let half = self.half();
        let corner = |k: usize, d: f64| -> Option<[f64; 3]> {
            let s = stations.get(k)?;
            Some([s.at[0] + s.left[0] * d, s.at[1] + s.left[1] * d, *z.get(k)?])
        };
        let n = stations.len();
        let ring = (0..n)
            .filter_map(|k| corner(k, -half))
            .chain((0..n).rev().filter_map(|k| corner(k, half)))
            .collect();
        let mut faces = Vec::new();
        for k in 1..n {
            let (a, b, c, d) = (
                corner(k - 1, -half)?,
                corner(k, -half)?,
                corner(k, half)?,
                corner(k - 1, half)?,
            );
            for t in [[a, b, c], [a, c, d]] {
                let plan: Vec<P> = t.iter().map(|p| [p[0], p[1]]).collect();
                if topo::area(&plan) > topo::SLIVER {
                    faces.push((plan, through(t[0], t[1], t[2])));
                }
            }
        }
        Some(Shape {
            ring,
            faces,
            space: 0.0,
            batter: self.batter,
        })
    }
}

/// Heights along `axis` near `z` that rise and fall no steeper than `grade`: midway between the
/// lowest line of that kind over them and the highest one under them.
fn even(axis: &[P], z: &[f64], grade: f64) -> Vec<f64> {
    let runs: Vec<f64> = axis
        .windows(2)
        .map(|w| distance(w[0], w[1]) * grade)
        .collect();
    let sweep = |sign: f64| {
        let mut out: Vec<f64> = z.iter().map(|v| v * sign).collect();
        for k in 1..out.len() {
            out[k] = out[k].max(out[k - 1] - runs[k - 1]);
        }
        for k in (1..out.len()).rev() {
            out[k - 1] = out[k - 1].max(out[k] - runs[k - 1]);
        }
        out
    };
    sweep(1.0)
        .iter()
        .zip(sweep(-1.0))
        .map(|(over, under)| f64::midpoint(*over, -under))
        .collect()
}

/// The roads of the document that stand, with their axes.
#[must_use]
pub fn all(snapshot: &arc_doc::Snapshot) -> Vec<(arc_base::ObjectId, Region)> {
    crate::site_region::regions(snapshot)
        .into_iter()
        .filter(|(id, r)| r.road.is_some() && !crate::phase::is_demolished(snapshot, *id))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]
    use super::*;

    #[test]
    fn a_corner_is_rounded_with_the_radius_that_fits() {
        let road = Road {
            radius: 10.0,
            ..Road::default()
        };
        let axis = road.axis(&[[0.0, 0.0], [50.0, 0.0], [50.0, 50.0]]);
        // The arc starts and ends 10 m from the corner around (40, 10).
        assert!((axis[1][0] - 40.0).abs() < 1.0e-9);
        assert!(
            axis[1..axis.len() - 1]
                .iter()
                .all(|p| (distance(*p, [40.0, 10.0]) - 10.0).abs() < 1.0e-9)
        );
        // On short sides the arc takes half of the shorter one.
        let short = road.axis(&[[0.0, 0.0], [6.0, 0.0], [6.0, 6.0]]);
        assert!((short[1][0] - 3.0).abs() < 1.0e-9);
        let outline = road.outline(&[[0.0, 0.0], [50.0, 0.0], [50.0, 50.0]]);
        let length: f64 = axis.windows(2).map(|w| distance(w[0], w[1])).sum();
        assert!((topo::area(&outline) - 6.0 * length).abs() < 0.5);
    }

    #[test]
    fn heights_are_made_even_to_the_slope() {
        let axis: Vec<P> = (0..11).map(|k| [f64::from(k), 0.0]).collect();
        let mut z = vec![0.0; 11];
        z[5] = 2.0;
        let out = even(&axis, &z, 0.1);
        assert!(out.windows(2).all(|w| (w[1] - w[0]).abs() <= 0.1 + 1.0e-9));
        // Midway between the peak and a tenth over the ground beside it.
        assert!((out[5] - 1.05).abs() < 1.0e-9);
        // A slope within the limit stays as it is.
        let ramp: Vec<f64> = (0..11).map(|k| 0.05 * f64::from(k)).collect();
        for (a, b) in even(&axis, &ramp, 0.1).iter().zip(&ramp) {
            assert!((a - b).abs() < 1.0e-9);
        }
    }
}
