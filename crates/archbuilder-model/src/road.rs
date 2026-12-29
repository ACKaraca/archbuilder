//! Roads and paths by their axis: a site region ([`crate::site_region`]) with a width. The corners
//! of the axis are rounded, the road follows the ground along it with a limited slope and falls
//! across as much as it is told, and the ground meets its edges by banks ([`crate::grading`]).
//! Roads that cross are one surface there ([`layouts`]).

use arc_base::{Limits, Tolerance};
use arc_doc::Value;
use arc_geom::BooleanOp;

use crate::floor::Boundary;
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
/// The range of the fall across the road, as rise over run.
pub const CROSS_RANGE: (f64, f64) = (0.0, 0.12);
/// The range of the radius of the vertical curves, in meters.
pub const CURVE_RANGE: (f64, f64) = (0.0, 100_000.0);
/// The most places along one road with a height of their own.
pub const MAX_HEIGHTS: usize = 200;
/// How far the line of a road with vertical curves may leave the ground made even, in meters, to
/// need fewer changes of its slope.
const PLAY: f64 = 0.15;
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
    /// The fall across, as rise over run: from the axis to both sides, or to the right only.
    pub cross: f64,
    /// Whether it falls to its right side only.
    pub one_sided: bool,
    /// The radius of the vertical curves where the slope along the road changes; 0 for none.
    pub curve: f64,
}

/// A place where the slope along a road changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Break {
    /// How far along the axis it lies.
    pub at: f64,
    /// The height where the two slopes meet; the road itself passes it on the curve.
    pub z: f64,
    /// Half the length of the curve.
    pub half: f64,
}

impl Default for Road {
    fn default() -> Self {
        Self {
            width: 6.0,
            walk: 0.0,
            radius: 8.0,
            grade: 0.08,
            batter: 1.5,
            cross: 0.0,
            one_sided: false,
            curve: 0.0,
        }
    }
}

/// One cross section: a point of the axis and the vector to its left that is one meter off the
/// axis on both sides of a corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Station {
    pub(crate) at: P,
    pub(crate) left: P,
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
            cross: number(field::CROSS).unwrap_or(default.cross),
            one_sided: matches!(values.get(field::ONE_SIDED), Some(Some(Value::Bool(true)))),
            curve: get(field::CURVE).unwrap_or(0.0),
        })
    }

    /// Writes the road into the record `values`.
    pub fn write(&self, values: &mut Vec<Option<Value>>) {
        if values.len() <= field::CURVE {
            values.resize(field::CURVE + 1, None);
        }
        for (at, value) in [
            (field::ROAD_WIDTH, types::length(self.width)),
            (field::WALK_WIDTH, types::length(self.walk)),
            (field::RADIUS, types::length(self.radius)),
            (field::GRADE, Value::F64(self.grade)),
            (field::BATTER, Value::F64(self.batter)),
            (field::CROSS, Value::F64(self.cross)),
            (field::ONE_SIDED, Value::Bool(self.one_sided)),
        ] {
            if let Some(slot) = values.get_mut(at) {
                *slot = Some(value);
            }
        }
        if self.curve > 0.0
            && let Some(slot) = values.get_mut(field::CURVE)
        {
            *slot = Some(types::length(self.curve));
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
            && within(self.cross, CROSS_RANGE)
            && within(self.curve, CURVE_RANGE)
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

    /// How far the surface lies over the axis at the distance `d` left of it.
    fn fall(&self, d: f64) -> f64 {
        let edge = self.width / 2.0;
        if self.one_sided {
            d.clamp(-edge, edge) * self.cross
        } else {
            -d.abs().min(edge) * self.cross
        }
    }

    /// The road laid on the ground: the bed at the height of the ground under the axis, made even
    /// so that no stretch is steeper than its slope, and at the height of the roads `before` where
    /// it meets them. `heights` are the places along the axis with a height of their own: between
    /// them it runs straight. `None` away from the ground.
    pub(crate) fn bed(
        &self,
        points: &[P],
        heights: &[P],
        ground: &[&[Piece]],
        before: &[Bed],
    ) -> Option<Bed> {
        let stations = with_places(self.stations(points), heights);
        let stations = with_edges(stations, before);
        let axis: Vec<P> = stations.iter().map(|s| s.at).collect();
        // Off the terrain there is nothing to lay the road into.
        let ground = grading::heights(ground, &axis)?;
        let mut run = 0.0;
        let along: Vec<f64> = axis
            .iter()
            .enumerate()
            .map(|(k, p)| {
                let last = k.checked_sub(1).and_then(|j| axis.get(j));
                run += last.map_or(0.0, |q| distance(*q, *p));
                run
            })
            .collect();
        let mut z = even(&axis, &ground, self.grade);
        let mut breaks = Vec::new();
        if self.curve > 0.0 || !heights.is_empty() {
            let line = if heights.is_empty() {
                straightened(&along, &z)
            } else {
                through_heights(heights, &along, &ground)
            };
            breaks = curved(&line, self.curve);
            z = along.iter().map(|s| height_at(&breaks, *s)).collect();
        }
        let met: Vec<(f64, f64)> = axis
            .iter()
            .zip(&along)
            .filter_map(|(p, at)| Some((*at, met(before, *p)?)))
            .collect();
        for (here, z) in along.iter().zip(&mut z) {
            for (at, height) in &met {
                let play = (here - at).abs() * self.grade;
                *z = z.clamp(height - play, height + play);
            }
        }
        Some(Bed {
            road: *self,
            stations,
            z,
            along,
            breaks,
        })
    }
}

/// A road at its heights.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bed {
    pub(crate) road: Road,
    pub(crate) stations: Vec<Station>,
    pub(crate) z: Vec<f64>,
    /// How far along the axis each station lies.
    pub(crate) along: Vec<f64>,
    /// The changes of the slope with the two ends; empty for a road that follows the ground.
    pub(crate) breaks: Vec<Break>,
}

/// The fewest points of the line through `z` over `along` that stay within [`PLAY`] of it.
fn straightened(along: &[f64], z: &[f64]) -> Vec<P> {
    let line: Vec<P> = along.iter().zip(z).map(|(s, z)| [*s, *z]).collect();
    let mut keep = vec![false; line.len()];
    let mut open = vec![(0, line.len().saturating_sub(1))];
    while let Some((i, j)) = open.pop() {
        let (Some(&a), Some(&b)) = (line.get(i), line.get(j)) else {
            continue;
        };
        for k in [i, j] {
            if let Some(slot) = keep.get_mut(k) {
                *slot = true;
            }
        }
        let far = (i + 1..j)
            .filter_map(|k| {
                let p = line.get(k)?;
                let t = (p[0] - a[0]) / (b[0] - a[0]).max(1.0e-9);
                Some((k, (p[1] - a[1] - (b[1] - a[1]) * t).abs()))
            })
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((k, _)) = far.filter(|(_, d)| *d > PLAY) {
            open.extend([(i, k), (k, j)]);
        }
    }
    line.into_iter()
        .zip(keep)
        .filter_map(|(p, keep)| keep.then_some(p))
        .collect()
}

/// The line through `heights`, from the ground at an end of the road that has none.
fn through_heights(heights: &[P], along: &[f64], ground: &[f64]) -> Vec<P> {
    /// Closer to the end of the road than this, a height is that of the end.
    const END: f64 = 0.5;
    let length = along.last().copied().unwrap_or_default();
    let mut line: Vec<P> = heights
        .iter()
        .map(|h| [h[0].clamp(0.0, length), h[1]])
        .collect();
    line.sort_by(|a, b| a[0].total_cmp(&b[0]));
    line.dedup_by(|a, b| a[0] - b[0] < END);
    if let (Some(first), Some(z)) = (line.first_mut(), ground.first()) {
        if first[0] < END {
            first[0] = 0.0;
        } else {
            line.insert(0, [0.0, *z]);
        }
    }
    if let (Some(last), Some(z)) = (line.last_mut(), ground.last()) {
        if length - last[0] < END {
            last[0] = length;
        } else {
            line.push([length, *z]);
        }
    }
    line
}

fn slope(a: P, b: P) -> f64 {
    (b[1] - a[1]) / (b[0] - a[0]).max(1.0e-9)
}

/// The points of `line` with curves of `radius` as far as the stretches beside them are long
/// enough: two curves share the stretch between them.
fn curved(line: &[P], radius: f64) -> Vec<Break> {
    (0..line.len())
        .filter_map(|k| {
            let p = *line.get(k)?;
            let beside = k
                .checked_sub(1)
                .and_then(|j| line.get(j))
                .zip(line.get(k + 1));
            let half = beside.map_or(0.0, |(a, b)| {
                (radius * (slope(p, *b) - slope(*a, p)).abs() / 2.0)
                    .min((p[0] - a[0]) / 2.0)
                    .min((b[0] - p[0]) / 2.0)
            });
            Some(Break {
                at: p[0],
                z: p[1],
                half,
            })
        })
        .collect()
}

/// The height of the line with the curves `breaks` at `s` along the road.
pub(crate) fn height_at(breaks: &[Break], s: f64) -> f64 {
    let Some(k) = breaks
        .windows(2)
        .position(|w| s <= w[1].at)
        .or(breaks.len().checked_sub(2))
    else {
        return breaks.first().map_or(0.0, |b| b.z);
    };
    let point = |k: usize| breaks.get(k).map(|b| [b.at, b.z]);
    let (Some(a), Some(b)) = (point(k), point(k + 1)) else {
        return 0.0;
    };
    let straight = a[1] + slope(a, b) * (s - a[0]);
    // Inside a curve it is a parabola from the straight before it to the one after it.
    for j in [k, k + 1] {
        let Some(it) = breaks.get(j).filter(|b| (s - b.at).abs() < b.half) else {
            continue;
        };
        if let (Some(p), Some(q), Some(r)) =
            (j.checked_sub(1).and_then(point), point(j), point(j + 1))
        {
            let from = s - it.at + it.half;
            let turn = slope(q, r) - slope(p, q);
            return q[1] + slope(p, q) * (s - q[0]) + turn * from * from / (4.0 * it.half);
        }
    }
    straight
}

/// The height of the first of `beds` that `p` lies on.
fn met(beds: &[Bed], p: P) -> Option<f64> {
    beds.iter().find_map(|b| b.height(p))
}

/// The stations of an axis with one more at each of the places `heights` along it.
fn with_places(stations: Vec<Station>, heights: &[P]) -> Vec<Station> {
    let mut places: Vec<f64> = heights.iter().map(|h| h[0]).collect();
    places.sort_by(f64::total_cmp);
    let mut places = places.into_iter().peekable();
    let mut run = 0.0;
    let mut out: Vec<Station> = Vec::with_capacity(stations.len() + heights.len());
    for next in stations {
        if let Some(last) = out.last().copied() {
            let length = distance(last.at, next.at);
            while let Some(at) = places.next_if(|at| *at < run + length) {
                let t = (at - run) / length;
                if t * length > 1.0e-3 && (1.0 - t) * length > 1.0e-3 {
                    let between = |k: usize| last.at[k] + (next.at[k] - last.at[k]) * t;
                    out.push(Station {
                        at: [between(0), between(1)],
                        ..next
                    });
                }
            }
            run += length;
        }
        out.push(next);
    }
    out
}

/// The stations of an axis with one more at each place where it comes onto one of `beds` or leaves
/// it, so that the road starts from its edge.
fn with_edges(stations: Vec<Station>, beds: &[Bed]) -> Vec<Station> {
    let on = |p: P| met(beds, p).is_some();
    let mut out: Vec<Station> = Vec::with_capacity(stations.len());
    for next in stations {
        if let Some(last) = out.last().copied().filter(|l| on(l.at) != on(next.at)) {
            let at = |t: f64| {
                let between = |k: usize| last.at[k] + (next.at[k] - last.at[k]) * t;
                [between(0), between(1)]
            };
            // `here` stays on the side of the last station.
            let (mut here, mut there) = (0.0, 1.0);
            for _ in 0..12 {
                let middle = f64::midpoint(here, there);
                if on(at(middle)) == on(last.at) {
                    here = middle;
                } else {
                    there = middle;
                }
            }
            let t = if on(last.at) { here } else { there };
            if t > 0.0 && t < 1.0 {
                out.push(Station { at: at(t), ..last });
            }
        }
        out.push(next);
    }
    out
}

impl Bed {
    /// The height of the road at `p`; `None` beside it.
    pub(crate) fn height(&self, p: P) -> Option<f64> {
        const PLAY: f64 = 0.02;
        let (off, z, left) = self
            .stations
            .windows(2)
            .zip(self.z.windows(2))
            .filter_map(|(s, z)| {
                let (a, b) = (s[0].at, s[1].at);
                let u = [b[0] - a[0], b[1] - a[1]];
                let l = u[0].hypot(u[1]);
                let v = [p[0] - a[0], p[1] - a[1]];
                let t = (l > 1.0e-9).then(|| (v[0] * u[0] + v[1] * u[1]) / (l * l))?;
                let t = t.clamp(0.0, 1.0);
                let off = distance(p, [a[0] + u[0] * t, a[1] + u[1] * t]);
                let left = u[0] * v[1] - u[1] * v[0] >= 0.0;
                Some((off, z[0] + (z[1] - z[0]) * t, left))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        (off <= self.road.half() + PLAY).then(|| z + self.road.fall(if left { off } else { -off }))
    }

    /// How far along the axis the point next to `p` lies.
    pub(crate) fn way(&self, p: P) -> Option<f64> {
        self.stations
            .windows(2)
            .zip(self.along.windows(2))
            .map(|(s, along)| {
                let (a, b) = (s[0].at, s[1].at);
                let (t, l) = foot(a, b, p);
                let t = (t / l).clamp(0.0, 1.0);
                let on = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                (distance(p, on), along[0] + (along[1] - along[0]) * t)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, along)| along)
    }

    /// What the road lays into the ground beside the roads `before`.
    pub(crate) fn shape(&self, before: &[Self]) -> Option<Shape> {
        let (edge, half) = (self.road.width / 2.0, self.road.half());
        let mut across = vec![-half, half];
        if self.road.cross > 0.0 {
            across = vec![-half, -edge, 0.0, edge, half];
            if self.road.one_sided {
                across.remove(2);
            }
            across.dedup();
        }
        let corner = |k: usize, d: f64| -> Option<[f64; 3]> {
            let s = self.stations.get(k)?;
            let p = [s.at[0] + s.left[0] * d, s.at[1] + s.left[1] * d];
            let own = *self.z.get(k)? + self.road.fall(d);
            Some([p[0], p[1], met(before, p).unwrap_or(own)])
        };
        let n = self.stations.len();
        let ring = (0..n)
            .filter_map(|k| corner(k, -half))
            .chain((0..n).rev().filter_map(|k| corner(k, half)))
            .collect();
        let mut faces = Vec::new();
        for k in 1..n {
            for w in across.windows(2) {
                let (a, b, c, d) = (
                    corner(k - 1, w[0])?,
                    corner(k, w[0])?,
                    corner(k, w[1])?,
                    corner(k - 1, w[1])?,
                );
                for t in [[a, b, c], [a, c, d]] {
                    let plan: Vec<P> = t.iter().map(|p| [p[0], p[1]]).collect();
                    if topo::area(&plan) > topo::SLIVER {
                        faces.push((plan, through(t[0], t[1], t[2])));
                    }
                }
            }
        }
        Some(Shape {
            ring,
            faces,
            space: 0.0,
            batter: self.road.batter,
            bench: None,
        })
    }
}

/// The rounded corner `outline` between two of `beds`, in the plane through its three tips.
pub(crate) fn corner_shape(outline: &[P], beds: &[Bed]) -> Option<Shape> {
    let far = |from: &dyn Fn(P) -> f64| {
        outline
            .iter()
            .copied()
            .max_by(|a, b| from(*a).total_cmp(&from(*b)))
    };
    // The two ends of the arc lie farthest apart, the corner farthest from the line between them.
    let first = *outline.first()?;
    let a = far(&|p| distance(p, first))?;
    let b = far(&|p| distance(p, a))?;
    let a = far(&|p| distance(p, b))?;
    let c = far(&|p| topo::area(&[a, b, p]).abs())?;
    let tip = |p: P| Some([p[0], p[1], met(beds, p)?]);
    let (a, b, c) = (tip(a)?, tip(b)?, tip(c)?);
    let plane = if topo::area(&[[a[0], a[1]], [b[0], b[1]], [c[0], c[1]]]) > 0.0 {
        through(a, b, c)
    } else {
        through(b, a, c)
    };
    let pad = topo::Pad::flat(outline.to_vec(), 0.0);
    let mut ring: Vec<[f64; 3]> = outline.iter().map(|p| [p[0], p[1], plane.z(*p)]).collect();
    if topo::area(outline) < 0.0 {
        ring.reverse();
    }
    Some(Shape {
        ring,
        faces: pad
            .triangles()
            .ok()?
            .into_iter()
            .map(|t| (t, plane))
            .collect(),
        space: 0.0,
        batter: beds.last()?.road.batter,
        bench: None,
    })
}

/// What a road covers beside the other roads: where two meet, the carriageway of the later one
/// ends at that of the earlier one, the corners between them are rounded and the sidewalks go
/// around them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    /// The outlines of the carriageway.
    pub lane: Vec<Vec<P>>,
    /// The outlines of the sidewalks.
    pub walks: Vec<Vec<P>>,
    /// The rounded corners outside of both roads that the ground is made even for.
    pub(crate) corners: Vec<Vec<P>>,
}

type Area = Option<arc_geom::Region>;

fn region_of(outline: &[P]) -> Area {
    Boundary::polygons(vec![outline.to_vec()]).region().ok()
}

/// Two areas put together, or `None` for an empty one; what the kernel refuses stays as `a`.
fn put(a: &Area, b: &Area, op: BooleanOp) -> Area {
    match (a, b) {
        (Some(x), Some(y)) => {
            arc_geom::boolean(x, y, op, &Tolerance::DEFAULT, &Limits::DEFAULT).unwrap_or(a.clone())
        }
        (None, _) if op == BooleanOp::Union => b.clone(),
        (_, None) if op == BooleanOp::Intersection => None,
        _ => a.clone(),
    }
}

/// The outlines of `area` without slivers.
fn outlines(area: &Area) -> Vec<Vec<P>> {
    const LEAST: f64 = 0.01;
    area.as_ref()
        .map_or_else(Vec::new, |r| {
            crate::cleanup::flatten_parts(r)
                .into_iter()
                .map(|p| p.0)
                .collect()
        })
        .into_iter()
        .filter(|o| topo::area(o).abs() > LEAST)
        .collect()
}

/// Whether `p` lies in `outline` or within a centimeter of it.
fn covers(outline: &[P], p: P) -> bool {
    const PLAY: f64 = 0.01;
    topo::contains(outline, p)
        || edges(outline).any(|[a, b]| {
            let (t, l) = foot(a, b, p);
            let t = t.clamp(0.0, l);
            let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
            distance(p, [a[0] + u[0] * t, a[1] + u[1] * t]) < PLAY
        })
}

fn edges(outline: &[P]) -> impl Iterator<Item = [P; 2]> + '_ {
    let next = outline.iter().cycle().skip(1);
    outline
        .iter()
        .zip(next)
        .map(|(a, b)| [*a, *b])
        .filter(|[a, b]| distance(*a, *b) > 1.0e-9)
}

/// How far along the line from `a` to `b` the foot of `p` lies, and the length of the line.
fn foot(a: P, b: P, p: P) -> (f64, f64) {
    let l = distance(a, b).max(1.0e-9);
    let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
    ((p[0] - a[0]) * u[0] + (p[1] - a[1]) * u[1], l)
}

/// The parts of the line from `a` to `b` outside of `others`.
#[must_use]
pub fn outside([a, b]: [P; 2], others: &[&[P]]) -> Vec<[P; 2]> {
    let length = distance(a, b);
    let mut cuts = vec![0.0, length];
    for [c, d] in others.iter().flat_map(|o| edges(o)) {
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
        let cross = u[0] * v[1] - u[1] * v[0];
        if cross.abs() > 1.0e-9 * length * distance(c, d) {
            let w = [c[0] - a[0], c[1] - a[1]];
            cuts.push((w[0] * v[1] - w[1] * v[0]) / cross * length);
        }
        // Where the two run on one line, the corners of the other part it.
        cuts.push(foot(a, b, c).0);
    }
    cuts.retain(|t| (0.0..=length).contains(t));
    cuts.sort_by(f64::total_cmp);
    let at = |t: f64| {
        let f = t / length.max(1.0e-9);
        [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
    };
    cuts.windows(2)
        .filter(|w| w[1] - w[0] > 1.0e-3)
        .filter(|w| {
            let middle = at(f64::midpoint(w[0], w[1]));
            !others.iter().any(|o| covers(o, middle))
        })
        .map(|w| [at(w[0]), at(w[1])])
        .collect()
}

/// The corners that rounding with `radius` adds between the outlines `a` and `b`.
fn rounded(a: &[P], b: &[P], radius: f64) -> Area {
    if radius < 0.1 {
        return None;
    }
    let both = put(&region_of(a), &region_of(b), BooleanOp::Union);
    let grow = |r: &arc_geom::Region, d: f64| {
        arc_geom::offset_region(
            r,
            d,
            arc_geom::JoinStyle::Round,
            &Tolerance::DEFAULT,
            &Limits::DEFAULT,
        )
        .ok()
        .flatten()
    };
    let closed = grow(&grow(both.as_ref()?, radius)?, -radius);
    closed.as_ref()?;
    // A bend of one road alone is no corner between two.
    let touches = |o: &[P], other: &[P]| o.iter().any(|p| covers(other, *p));
    let polygons: Vec<Vec<P>> = outlines(&put(&closed, &both, BooleanOp::Difference))
        .into_iter()
        .filter(|o| touches(o, a) && touches(o, b))
        .collect();
    polygons
        .iter()
        .fold(None, |sum, o| put(&sum, &region_of(o), BooleanOp::Union))
}

/// What each of `roads` covers.
#[must_use]
pub fn layouts(roads: &[(arc_base::ObjectId, Region)]) -> Vec<Layout> {
    let given: Vec<Option<(Road, &[P])>> = roads
        .iter()
        .map(|(_, r)| Some((r.road?, r.points.as_slice())))
        .collect();
    let lane =
        |(road, points): &(Road, &[P])| road.band(points, -road.width / 2.0, road.width / 2.0);
    let mut lanes: Vec<Vec<P>> = Vec::new();
    let mut out: Vec<Layout> = Vec::new();
    for (j, road) in given.iter().enumerate() {
        let Some(own) = road else {
            lanes.push(Vec::new());
            out.push(Layout::default());
            continue;
        };
        let (r, points) = own;
        let band = lane(own);
        let (edge, half) = (r.width / 2.0, r.half());
        let mut mine = Layout {
            lane: vec![band.clone()],
            ..Layout::default()
        };
        if r.walk > 0.0 {
            mine.walks = vec![r.band(points, edge, half), r.band(points, -half, -edge)];
        }
        for i in 0..j {
            let (Some(Some(other)), Some(before), Some(theirs)) =
                (given.get(i), lanes.get(i), out.get_mut(i))
            else {
                continue;
            };
            if !grading::near(before, &band) {
                continue;
            }
            join((own, &band), (other, before), &mut mine, theirs);
        }
        lanes.push(band);
        out.push(mine);
    }
    out
}

/// Lets the road `own` meet the earlier road `other`.
fn join(
    (own, band): (&(Road, &[P]), &[P]),
    (other, before): (&(Road, &[P]), &[P]),
    mine: &mut Layout,
    theirs: &mut Layout,
) {
    let (lane, old) = (region_of(band), region_of(before));
    if put(&lane, &old, BooleanOp::Intersection).is_none() || lane.is_none() || old.is_none() {
        return;
    }
    let sum = |list: &[Vec<P>]| {
        list.iter()
            .fold(None, |sum, o| put(&sum, &region_of(o), BooleanOp::Union))
    };
    let radius = (own.0.width.min(other.0.width) * 0.8).clamp(0.5, 6.0);
    let corner = rounded(band, before, radius);
    let own_lane = put(&sum(&mine.lane), &old, BooleanOp::Difference);
    mine.lane = outlines(&put(&own_lane, &corner, BooleanOp::Union));
    let walk = own.0.walk.min(other.0.walk);
    let around = if walk > 0.0 {
        let full = |r: &(Road, &[P])| r.0.outline(r.1);
        rounded(&full(own), &full(other), radius - walk)
    } else {
        corner.clone()
    };
    mine.corners.extend(outlines(&around));
    // A sidewalk ends at both carriageways and their corners; at a corner it belongs to one road.
    let free = |walks: &[Vec<P>], lane: &Area| {
        let left = put(&sum(walks), lane, BooleanOp::Difference);
        put(&left, &corner, BooleanOp::Difference)
    };
    let kept = free(&theirs.walks, &lane);
    theirs.walks = outlines(&kept);
    let mut walks = sum(&mine.walks);
    if walk > 0.0 {
        walks = put(&walks, &around, BooleanOp::Union);
    }
    let walks = free(&outlines(&walks), &old);
    mine.walks = outlines(&put(&walks, &kept, BooleanOp::Difference));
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

/// Where two roads meet.
#[derive(Debug, Clone, PartialEq)]
pub struct Crossing {
    /// The two roads.
    pub roads: [arc_base::ObjectId; 2],
    /// Where their axes cross, or where one ends on the other.
    pub center: P,
    /// Where the edges of their carriageways cross.
    pub corners: Vec<P>,
}

/// Where the lines `a` and `b` cross.
fn crossed(a: &[P], b: &[P]) -> Vec<P> {
    let mut out = Vec::new();
    for s in a.windows(2) {
        for t in b.windows(2) {
            let (u, v) = (
                [s[1][0] - s[0][0], s[1][1] - s[0][1]],
                [t[1][0] - t[0][0], t[1][1] - t[0][1]],
            );
            let turn = u[0] * v[1] - u[1] * v[0];
            if turn.abs() < 1.0e-9 {
                continue;
            }
            let w = [t[0][0] - s[0][0], t[0][1] - s[0][1]];
            let (i, j) = (
                (w[0] * v[1] - w[1] * v[0]) / turn,
                (w[0] * u[1] - w[1] * u[0]) / turn,
            );
            let within = -1.0e-9..=1.0 + 1.0e-9;
            if within.contains(&i) && within.contains(&j) {
                out.push([s[0][0] + u[0] * i, s[0][1] + u[1] * i]);
            }
        }
    }
    out.dedup_by(|a, b| distance(*a, *b) < 1.0e-6);
    out
}

/// The crossings of the roads of the document.
#[must_use]
pub fn crossings(snapshot: &arc_doc::Snapshot) -> Vec<Crossing> {
    let roads: Vec<(arc_base::ObjectId, Road, Vec<P>)> = all(snapshot)
        .into_iter()
        .filter_map(|(id, r)| Some((id, r.road?, r.points)))
        .collect();
    let mut out = Vec::new();
    for (j, (second, b, points)) in roads.iter().enumerate() {
        let (axis, lane) = (
            b.axis(points),
            b.band(points, -b.width / 2.0, b.width / 2.0),
        );
        for (first, a, others) in roads.iter().take(j) {
            let (before, theirs) = (
                a.axis(others),
                a.band(others, -a.width / 2.0, a.width / 2.0),
            );
            if !grading::near(&lane, &theirs) {
                continue;
            }
            let mut centers = crossed(&before, &axis);
            for (line, inside) in [(&axis, &theirs), (&before, &lane)] {
                for end in [line.first(), line.last()].into_iter().flatten() {
                    let known = centers
                        .iter()
                        .any(|c| distance(*c, *end) < a.width.max(b.width));
                    if !known && topo::contains(inside, *end) {
                        centers.push(*end);
                    }
                }
            }
            let sides = |r: &Road, points: &[P]| {
                [-r.width / 2.0, r.width / 2.0].map(|d| r.beside(points, d))
            };
            let mut corners = Vec::new();
            for one in &sides(a, others) {
                for two in &sides(b, points) {
                    corners.extend(crossed(one, two));
                }
            }
            let nearest = |p: &P| {
                centers
                    .iter()
                    .enumerate()
                    .min_by(|x, y| distance(*x.1, *p).total_cmp(&distance(*y.1, *p)))
                    .map(|(k, _)| k)
            };
            out.extend(centers.iter().enumerate().map(|(k, center)| {
                Crossing {
                    roads: [*first, *second],
                    center: *center,
                    corners: corners
                        .iter()
                        .filter(|p| nearest(p) == Some(k))
                        .copied()
                        .collect(),
                }
            }));
        }
    }
    out
}

/// The road `id` as it lies beside the others: what it covers and the lines of the other roads.
#[must_use]
pub fn layout(snapshot: &arc_doc::Snapshot, id: arc_base::ObjectId) -> (Layout, Vec<Layout>) {
    let roads = all(snapshot);
    let mut own = Layout::default();
    let mut others = Vec::new();
    for ((of, _), layout) in roads.iter().zip(layouts(&roads)) {
        if *of == id {
            own = layout;
        } else {
            others.push(layout);
        }
    }
    (own, others)
}

/// The lines of a road in a plan: the edges of what it covers, open where another road joins on.
#[must_use]
pub fn plan_lines(own: &Layout, others: &[Layout]) -> Vec<[P; 2]> {
    let lines = |own: &[Vec<P>], of: &dyn Fn(&Layout) -> &[Vec<P>]| -> Vec<[P; 2]> {
        let others: Vec<&[P]> = others.iter().flat_map(of).map(Vec::as_slice).collect();
        own.iter()
            .flat_map(|o| edges(o))
            .flat_map(|e| outside(e, &others))
            .collect()
    };
    let mut out = lines(&own.lane, &|l| &l.lane);
    out.extend(lines(&own.walks, &|l| &l.walks));
    out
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
    fn slopes_meet_in_curves_that_pass_their_break() {
        let breaks = curved(&[[0.0, 0.0], [50.0, 2.5], [100.0, 0.0]], 200.0);
        // Half of 200 m times the change of 10 percent.
        assert!((breaks[1].half - 10.0).abs() < 1.0e-9);
        // The road passes L² / 8R below the point where the slopes meet.
        assert!((height_at(&breaks, 50.0) - 2.25).abs() < 1.0e-9);
        assert!((height_at(&breaks, 40.0) - 2.0).abs() < 1.0e-9);
        assert!((height_at(&breaks, 60.0) - 2.0).abs() < 1.0e-9);
        assert!((height_at(&breaks, 90.0) - 0.5).abs() < 1.0e-9);
        // A curve does not reach over the middle of the stretch beside it.
        let long = curved(&[[0.0, 0.0], [50.0, 2.5], [100.0, 0.0]], 9000.0);
        assert!((long[1].half - 25.0).abs() < 1.0e-9);
        // An end without a height starts from the ground.
        let line = through_heights(&[[20.0, 3.0]], &[0.0, 50.0], &[1.0, 2.0]);
        assert_eq!(line, [[0.0, 1.0], [20.0, 3.0], [50.0, 2.0]]);
        let bumps: Vec<f64> = (0..11).map(|k| f64::from(k % 2) * 0.1).collect();
        let along: Vec<f64> = (0..11).map(f64::from).collect();
        assert_eq!(straightened(&along, &bumps).len(), 2);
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

    #[test]
    fn two_roads_that_cross_share_the_crossing_and_round_its_corners() {
        let road = Road {
            walk: 1.5,
            cross: 0.02,
            ..Road::default()
        };
        let id = <arc_base::ObjectId as arc_base::id::Identifier>::from_u128;
        let region = |points: Vec<P>, road: Road| Region {
            points,
            material: String::new(),
            stalls: None,
            road: Some(road),
            heights: Vec::new(),
            works: crate::landscape::Works::default(),
        };
        let roads = [
            (id(1), region(vec![[-30.0, 0.0], [30.0, 0.0]], road)),
            // It ends in the middle of the first one.
            (id(2), region(vec![[0.0, 30.0], [0.0, 0.0]], road)),
        ];
        let out = layouts(&roads);
        let size = |list: &[Vec<P>]| list.iter().map(|o| topo::area(o).abs()).sum::<f64>();
        assert!((size(&out[0].lane) - 360.0).abs() < 1.0e-6);
        // 27 m of the lane outside the first one and two corners of 4.8 m radius.
        let corner = |r: f64| r * r * (1.0 - std::f64::consts::FRAC_PI_4);
        assert!((size(&out[1].lane) - 27.0 * 6.0 - 2.0 * corner(4.8)).abs() < 0.2);
        assert!((size(&out[1].corners) - 2.0 * corner(3.3)).abs() < 0.2);
        // The sidewalks: both sides of both roads, open at the crossing and around its corners.
        let walks = size(&out[0].walks) + size(&out[1].walks);
        let straight = 1.5 * (60.0 + 60.0 - 6.0 + 2.0 * 25.5);
        assert!(
            (walks - straight - 2.0 * (corner(3.3) - corner(4.8))).abs() < 0.3,
            "{walks}"
        );
        // The near edge of the first road is open where the second joins on.
        let lines = plan_lines(&out[0], &out[1..]);
        assert!(!lines.iter().any(|[a, b]| {
            (a[1] - 3.0).abs() < 0.01
                && (b[1] - 3.0).abs() < 0.01
                && f64::midpoint(a[0], b[0]).abs() < 7.0
        }));
        assert!(
            lines
                .iter()
                .any(|[a, b]| (a[1] + 3.0).abs() < 0.01 && (b[1] + 3.0).abs() < 0.01)
        );
        // On a slope the second road takes the height of the first, which falls to both sides.
        let plane = through([-90.0, -90.0, -9.0], [90.0, -90.0, -9.0], [90.0, 90.0, 9.0]);
        let ground = Piece {
            points: vec![[-90.0, -90.0], [90.0, -90.0], [90.0, 90.0], [-90.0, 90.0]],
            plane,
            upper: None,
        };
        let pieces = topo::grade(vec![ground], &[], &roads).unwrap().pieces;
        let at = |p| crate::site_region::height(&pieces, p);
        assert!(at([-20.0, 0.01]).abs() < 0.01);
        assert!(
            (at([-20.0, 2.9]) + 0.058).abs() < 0.01,
            "{}",
            at([-20.0, 2.9])
        );
        // The second road rises from the edge of the first without a step.
        let step = at([0.0, 4.55]) - at([0.0, 4.45]);
        assert!(step.abs() < 0.05, "{step}");
        // It keeps to its slope of 8 percent on ground that rises by 10.
        assert!(
            at([0.0, 29.0]) < 2.5 && at([0.0, 29.0]) > 1.8,
            "{}",
            at([0.0, 29.0])
        );
    }
}
