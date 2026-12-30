//! The building in a point cloud: storeys from the level surfaces, walls from pairs of upright
//! faces, columns from what stands alone from floor to ceiling, and a floor inside the walls of
//! each storey. It proposes; what is taken over goes through commands.
//!
//! What is seen from one side only gets an assumed thickness and says so.

use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A point or a direction on the plan.
type P = [f64; 2];

/// A storey: its floor and the room above it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Storey {
    /// The height of the floor, in meters.
    pub elevation: f64,
    /// The clear height up to the ceiling, in meters.
    pub clear: f64,
    /// The height up to the next floor; the clear height at the top.
    pub height: f64,
    /// The thickness of the slab under the floor, when both of its sides were seen.
    pub slab: Option<f64>,
}

/// An upright wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wall {
    /// The storey it stands on, by its place in [`Found::storeys`].
    pub storey: usize,
    /// The start of its center line.
    pub start: P,
    /// The end of its center line.
    pub end: P,
    /// Its thickness, in meters.
    pub thickness: f64,
    /// Whether only one side was seen, so that the thickness is assumed.
    pub assumed: bool,
}

/// A column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Column {
    /// The storey it stands on.
    pub storey: usize,
    /// Its middle.
    pub at: P,
    /// Its width and depth; of a round one its diameter, twice.
    pub size: P,
    /// How far its width is turned from the x axis, in radians.
    pub rotation: f64,
    /// Whether it is round.
    pub round: bool,
}

/// A floor.
#[derive(Debug, Clone, PartialEq)]
pub struct Floor {
    /// The storey it belongs to.
    pub storey: usize,
    /// Its outline.
    pub outline: Vec<P>,
    /// The thickness of the slab, in meters.
    pub thickness: f64,
    /// Whether the thickness is assumed.
    pub assumed: bool,
}

/// What stands in a point cloud.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Found {
    /// The storeys, from the lowest up.
    pub storeys: Vec<Storey>,
    /// The walls.
    pub walls: Vec<Wall>,
    /// The columns.
    pub columns: Vec<Column>,
    /// The floors.
    pub floors: Vec<Floor>,
}

/// The most elements of a kind proposed on one storey.
const MOST: usize = 1000;
/// The height of the bands level surfaces are looked for in, in meters.
const BAND: f64 = 0.05;
/// The size of the cells that say how much of the plan a level surface covers, in meters.
const COVER: f64 = 0.25;
/// The least share of the plan a floor or a ceiling covers.
const LEAST_COVER: f64 = 0.1;
/// The least clear height of a storey and the thickest slab with its hung ceiling, in meters.
const HEADROOM: f64 = 1.9;
const THICKEST_SLAB: f64 = 0.7;
/// The size of the cells of the upright faces, and of the bands of their height, in meters.
const CELL: f64 = 0.05;
const RISE: f64 = 0.2;
/// The share of its height a wall has to be seen in, and a column.
const WALL_SEEN: f64 = 0.6;
const COLUMN_SEEN: f64 = 0.8;
/// How far a point may be off the line of its face, in meters.
const OFF: f64 = 0.04;
/// The shortest face, in meters, and the widest gap in one.
const SHORTEST: f64 = 0.4;
const GAP: f64 = 0.25;
/// The least and the greatest thickness of a wall, in meters.
const THICKNESS: (f64, f64) = (0.05, 0.6);
/// The thickness of a wall or a slab seen from one side when nothing else tells, in meters.
const ASSUMED: f64 = 0.2;
/// The least and the greatest side of a column, in meters.
const COLUMN: (f64, f64) = (0.15, 1.3);
/// The size of the cells of the outline of a floor, in meters.
const OUTLINE: f64 = 0.1;
/// The smallest floor, in square meters.
const SMALLEST: f64 = 3.0;
/// The number of directions looked along: one for each degree of half a turn.
const TURNS: usize = 180;

#[allow(
    clippy::cast_possible_truncation,
    reason = "a cast of a float saturates"
)]
fn cell(v: f64, size: f64) -> i32 {
    (v / size).floor() as i32
}

#[allow(
    clippy::cast_precision_loss,
    reason = "counts of at most a million points"
)]
fn real(n: usize) -> f64 {
    n as f64
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn along(a: P, d: P, t: f64) -> P {
    [a[0] + d[0] * t, a[1] + d[1] * t]
}

/// How far around a place the points of a scan are looked at for a face, in meters.
pub const AROUND: f64 = 0.5;
/// The most points looked at there.
const LOOKED: usize = 3000;
/// The least points of a face near a place.
const LEAST_POINTS: usize = 15;
/// The width of the bands the points of a face are counted in, in meters.
const STRIPE: f64 = 0.02;

/// The straight faces of `points` (a level slice of a scan, seen in plan) around `at`, at most two
/// that cross: the lines the pointer snaps to.
#[must_use]
pub fn lines_near(points: &[P], at: P) -> Vec<[P; 2]> {
    let mut close: Vec<P> = points
        .iter()
        .map(|p| sub(*p, at))
        .filter(|p| dot(*p, *p) <= AROUND * AROUND)
        .collect();
    let step = close.len().div_ceil(LOOKED).max(1);
    close = close.into_iter().step_by(step).collect();
    let mut out: Vec<[P; 2]> = Vec::new();
    let mut first: Option<P> = None;
    while out.len() < 2 && close.len() >= LEAST_POINTS {
        // The direction and the distance with the most points in one stripe.
        let mut best = (0, [1.0, 0.0], 0);
        for turn in 0..TURNS {
            let (sin, cos) = (real(turn) * std::f64::consts::PI / real(TURNS)).sin_cos();
            let d = [cos, sin];
            // The second face crosses the first.
            if first.is_some_and(|f| cross(f, d).abs() < 0.5) {
                continue;
            }
            let mut bands = std::collections::HashMap::new();
            for p in &close {
                *bands.entry(cell(cross(d, *p), STRIPE)).or_insert(0_usize) += 1;
            }
            for (band, count) in &bands {
                let count = count + bands.get(&(band + 1)).unwrap_or(&0);
                if (count, *band) > (best.0, best.2) {
                    best = (count, d, *band);
                }
            }
        }
        let (count, mut d, band) = best;
        if count < LEAST_POINTS {
            break;
        }
        let mut off = f64::from(band + 1) * STRIPE;
        // Twice through the middle of the points on it, along their longest spread.
        for _ in 0..2 {
            let on: Vec<P> = close
                .iter()
                .filter(|p| (cross(d, **p) - off).abs() <= STRIPE)
                .copied()
                .collect();
            let n = real(on.len().max(1));
            let mid = on
                .iter()
                .fold([0.0; 2], |m, p| [m[0] + p[0] / n, m[1] + p[1] / n]);
            let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
            for q in on.iter().map(|p| sub(*p, mid)) {
                xx += q[0] * q[0];
                xy += q[0] * q[1];
                yy += q[1] * q[1];
            }
            let turn = 0.5 * (2.0 * xy).atan2(xx - yy);
            d = [turn.cos(), turn.sin()];
            off = cross(d, mid);
        }
        let (mut from, mut to) = (f64::INFINITY, f64::NEG_INFINITY);
        close.retain(|p| {
            let on = (cross(d, *p) - off).abs() <= STRIPE;
            if on {
                from = from.min(dot(d, *p));
                to = to.max(dot(d, *p));
            }
            !on
        });
        // A face near its corner ends at the corner, so both are carried a little further.
        if to - from >= AROUND / 2.0 {
            let foot = along(at, [-d[1], d[0]], off);
            out.push([along(foot, d, from - OFF), along(foot, d, to + OFF)]);
            first = first.or(Some(d));
        }
    }
    out
}

/// What stands in `points` (meters, project coordinates); `None` when `go_on` says to stop.
#[must_use]
pub fn find(points: &[[f64; 3]], go_on: &dyn Fn() -> bool) -> Option<Found> {
    let mut found = Found {
        storeys: storeys(points),
        ..Found::default()
    };
    for (k, storey) in found.storeys.clone().into_iter().enumerate() {
        let upright = Upright::new(points, &storey);
        let (alone, rest) = upright.split();
        let faces = faces(rest, go_on)?;
        let main = main_turn(&faces);
        let faces: Vec<Line> = faces.into_iter().map(|f| f.turned_to(main)).collect();
        let walls = walls(&faces, &upright);
        let columns = alone.iter().filter_map(|c| column(k, c, main));
        found.columns.extend(columns.take(MOST));
        let start = found.walls.len();
        found
            .walls
            .extend(walls.into_iter().take(MOST).map(|w| Wall {
                storey: k,
                start: round(w.line.a),
                end: round(w.line.b),
                thickness: (w.thickness * 200.0).round() / 200.0,
                assumed: w.assumed,
            }));
        if !go_on() {
            return None;
        }
        let walls = found.walls.get(start..).unwrap_or_default();
        let outlines = outlines(walls, &upright, main);
        found
            .floors
            .extend(outlines.into_iter().map(|outline| Floor {
                storey: k,
                outline,
                thickness: (storey.slab.unwrap_or(ASSUMED) * 100.0).round() / 100.0,
                assumed: storey.slab.is_none(),
            }));
    }
    Some(found)
}

fn round(p: P) -> P {
    p.map(|v| (v * 1000.0).round() / 1000.0)
}

/// The heights of the level surfaces that cover a good part of the plan, from the lowest up, each
/// with how many cells of the plan it covers.
fn levels(points: &[[f64; 3]]) -> Vec<(f64, usize)> {
    let mut seen: Vec<(i32, i32, i32)> = points
        .iter()
        .map(|p| (cell(p[2], BAND), cell(p[0], COVER), cell(p[1], COVER)))
        .collect();
    seen.sort_unstable();
    seen.dedup();
    let plan: BTreeSet<(i32, i32)> = seen.iter().map(|s| (s.1, s.2)).collect();
    let mut bands: BTreeMap<i32, usize> = BTreeMap::new();
    for s in &seen {
        *bands.entry(s.0).or_default() += 1;
    }
    // What the walls alone cover in every band.
    let mut usual: Vec<usize> = bands.values().copied().collect();
    usual.sort_unstable();
    let usual = usual.get(usual.len() / 2).copied().unwrap_or(0);
    let least = (real(plan.len()) * LEAST_COVER).max(real(usual) * 2.0);
    let mut out: Vec<(f64, usize)> = Vec::new();
    for (band, count) in &bands {
        let next = |k: i32| bands.get(&(band + k)).copied().unwrap_or(0);
        if real(*count) < least || next(-1) >= *count || next(1) > *count {
            continue;
        }
        let middle = (f64::from(*band) + 0.5) * BAND;
        let mut near: Vec<f64> = points
            .iter()
            .map(|p| p[2])
            .filter(|z| (z - middle).abs() <= BAND)
            .collect();
        near.sort_unstable_by(f64::total_cmp);
        if let Some(z) = near.get(near.len() / 2) {
            out.push((*z, *count));
        }
    }
    out
}

fn storeys(points: &[[f64; 3]]) -> Vec<Storey> {
    let levels = levels(points);
    let top = points
        .iter()
        .map(|p| p[2])
        .fold(f64::NEG_INFINITY, f64::max);
    let mut out: Vec<Storey> = Vec::new();
    let Some(mut floor) = levels.first().map(|l| l.0) else {
        return out;
    };
    let mut slab = None;
    loop {
        let above = |z: f64| levels.iter().filter(move |l| l.0 >= z);
        let Some(lowest) = above(floor + HEADROOM).next().map(|l| l.0) else {
            // No ceiling: a roof that is open or was not seen.
            if top >= floor + HEADROOM {
                let clear = top - floor;
                out.push(Storey {
                    elevation: floor,
                    clear,
                    height: clear,
                    slab,
                });
            }
            return out;
        };
        // The ceiling, a hung one under it and the floor above are close to each other.
        let group = || above(lowest).take_while(|l| l.0 <= lowest + THICKEST_SLAB);
        let next = group().last().map_or(lowest, |l| l.0);
        let ceiling = group()
            .filter(|l| l.0 < next)
            .max_by_key(|l| l.1)
            .map_or(lowest, |l| l.0);
        let storey = Storey {
            elevation: floor,
            clear: ceiling - floor,
            height: next - floor,
            slab,
        };
        out.push(storey);
        slab = Some(next - ceiling).filter(|t| *t > 0.0);
        floor = next;
        if out.len() >= 200 {
            return out;
        }
    }
}

/// The points of one cell of the plan between floor and ceiling.
#[derive(Debug, Clone, Copy, Default)]
struct Upward {
    /// The bands of height with points.
    seen: u64,
    sum: P,
    count: u32,
}

impl Upward {
    fn middle(&self) -> P {
        let n = f64::from(self.count.max(1));
        [self.sum[0] / n, self.sum[1] / n]
    }
}

/// What stands on a storey, by cells of the plan.
struct Upright {
    cells: HashMap<(i32, i32), Upward>,
    /// The cells of [`COVER`] whose floor was seen.
    ground: BTreeSet<(i32, i32)>,
    bands: f64,
}

/// What stands alone: the middles of its cells, and the least share of the height seen in them.
struct Alone {
    points: Vec<P>,
    seen: f64,
}

impl Upright {
    fn new(points: &[[f64; 3]], storey: &Storey) -> Self {
        let (low, high) = (
            storey.elevation + 0.1,
            storey.elevation + storey.clear - 0.06,
        );
        // The bands are as many as a cell can remember.
        let bands = ((high - low) / RISE).ceil().clamp(1.0, 64.0);
        let rise = (high - low) / bands;
        let mut cells: HashMap<(i32, i32), Upward> = HashMap::new();
        let mut ground = BTreeSet::new();
        for p in points {
            if (p[2] - storey.elevation).abs() < 0.06 {
                ground.insert((cell(p[0], COVER), cell(p[1], COVER)));
            }
            if p[2] < low || p[2] >= high {
                continue;
            }
            let at = cells
                .entry((cell(p[0], CELL), cell(p[1], CELL)))
                .or_default();
            at.seen |= 1 << cell(p[2] - low, rise).clamp(0, 63);
            at.sum = [at.sum[0] + p[0], at.sum[1] + p[1]];
            at.count += 1;
        }
        Self {
            cells,
            ground,
            bands,
        }
    }

    /// The share of the height seen in the cell `at` and the ones around it.
    fn seen(&self, at: (i32, i32)) -> f64 {
        let mut seen = 0;
        for x in -1..=1 {
            for y in -1..=1 {
                seen |= self.cells.get(&(at.0 + x, at.1 + y)).map_or(0, |c| c.seen);
            }
        }
        f64::from(seen.count_ones()) / self.bands
    }

    /// The cells with something upright in them: what is small and stands alone, and the middles
    /// of the rest.
    fn split(&self) -> (Vec<Alone>, Vec<P>) {
        let upright: BTreeMap<(i32, i32), (P, f64)> = self
            .cells
            .iter()
            .filter(|(_, c)| f64::from(c.seen.count_ones()) >= 0.2 * self.bands)
            .map(|(at, c)| (*at, (c.middle(), self.seen(*at))))
            .filter(|(_, (_, seen))| *seen >= WALL_SEEN)
            .collect();
        let mut left: BTreeSet<(i32, i32)> = upright.keys().copied().collect();
        let (mut alone, mut rest) = (Vec::new(), Vec::new());
        while let Some(first) = left.pop_first() {
            let (mut group, mut next) = (vec![first], 0);
            while let Some(at) = group.get(next).copied() {
                next += 1;
                for x in -2..=2 {
                    for y in -2..=2 {
                        let other = (at.0 + x, at.1 + y);
                        if left.remove(&other) {
                            group.push(other);
                        }
                    }
                }
            }
            let points: Vec<P> = group
                .iter()
                .filter_map(|c| upright.get(c).map(|u| u.0))
                .collect();
            let seen = group.iter().filter_map(|c| upright.get(c)).map(|u| u.1);
            let (low, high) = bounds(&points);
            // A square column that stands diagonally is wider than its sides.
            let small = (0..2).all(|k| high[k] - low[k] <= COLUMN.1 * 1.5);
            if small {
                alone.push(Alone {
                    seen: seen.sum::<f64>() / real(points.len().max(1)),
                    points,
                });
            } else {
                rest.extend(points);
            }
        }
        (alone, rest)
    }

    /// Whether something was seen at `p`, at any height.
    fn any(&self, p: P) -> bool {
        let at = (cell(p[0], CELL), cell(p[1], CELL));
        (-1..=1).any(|x| (-1..=1).any(|y| self.cells.contains_key(&(at.0 + x, at.1 + y))))
    }

    fn floor_at(&self, p: P) -> bool {
        self.ground
            .contains(&(cell(p[0], COVER), cell(p[1], COVER)))
    }
}

fn bounds(points: &[P]) -> (P, P) {
    points.iter().fold(
        ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
        |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        },
    )
}

/// A straight piece of a face or the center of a wall.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Line {
    a: P,
    b: P,
}

impl Line {
    fn length(&self) -> f64 {
        let d = sub(self.b, self.a);
        d[0].hypot(d[1])
    }

    /// The direction from `a` to `b`.
    fn way(&self) -> P {
        let d = sub(self.b, self.a);
        let n = d[0].hypot(d[1]).max(1e-9);
        [d[0] / n, d[1] / n]
    }

    fn turn(&self) -> f64 {
        let d = self.way();
        d[1].atan2(d[0])
    }

    /// The line turned about its middle to the nearest of the four directions of `main` when it is
    /// within three degrees of it.
    fn turned_to(self, main: f64) -> Self {
        let off = quarter(self.turn() - main);
        if off.abs() > 3_f64.to_radians() {
            return self;
        }
        let middle = [(self.a[0] + self.b[0]) / 2.0, (self.a[1] + self.b[1]) / 2.0];
        let (sin, cos) = (self.turn() - off).sin_cos();
        let half = self.length() / 2.0;
        Self {
            a: along(middle, [cos, sin], -half),
            b: along(middle, [cos, sin], half),
        }
    }
}

/// An angle taken to the nearest multiple of a right angle: from -45° to 45°.
fn quarter(turn: f64) -> f64 {
    use std::f64::consts::FRAC_PI_2;
    turn - (turn / FRAC_PI_2).round() * FRAC_PI_2
}

/// The direction most of the length of `faces` goes in, from 0° to 90°.
fn main_turn(faces: &[Line]) -> f64 {
    let near = |turn: f64| -> (f64, f64) {
        faces
            .iter()
            .map(|f| (quarter(f.turn() - turn), f.length()))
            .filter(|(off, _)| off.abs() < 3_f64.to_radians())
            .fold((0.0, 0.0), |(o, l), (off, length)| {
                (o + off * length, l + length)
            })
    };
    let best = faces
        .iter()
        .map(|f| (f.turn(), near(f.turn())))
        .max_by(|a, b| a.1.1.total_cmp(&b.1.1));
    best.map_or(0.0, |(turn, (off, length))| {
        quarter(turn + off / length.max(1e-9))
    })
}

/// How many points lie on each line of the plan: lines of one direction stand in a row.
struct Votes {
    ways: Vec<P>,
    middle: P,
    row: usize,
    counts: Vec<i32>,
}

impl Votes {
    fn new(points: &[P]) -> Self {
        let (low, high) = bounds(points);
        let middle = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
        let reach = ((high[0] - low[0]).hypot(high[1] - low[1]) / 2.0).min(1000.0);
        let row = usize::try_from(cell(2.0 * reach, OFF)).unwrap_or(0) + 3;
        let ways = (0..TURNS)
            .map(|k| {
                let (sin, cos) = real(k).to_radians().sin_cos();
                [cos, sin]
            })
            .collect();
        let mut votes = Self {
            ways,
            middle,
            row,
            counts: vec![0; row * TURNS],
        };
        for p in points {
            votes.add(*p, 1);
        }
        votes
    }

    /// The place of the line through `p` in the direction numbered `k`.
    fn at(&self, p: P, k: usize) -> usize {
        let off = self
            .ways
            .get(k)
            .map_or(0.0, |w| cross(*w, sub(p, self.middle)));
        let half = i32::try_from(self.row / 2).unwrap_or(0);
        let place = usize::try_from(cell(off, OFF) + half).unwrap_or(0);
        k * self.row + place.min(self.row - 1)
    }

    fn add(&mut self, p: P, by: i32) {
        for k in 0..TURNS {
            let at = self.at(p, k);
            if let Some(count) = self.counts.get_mut(at) {
                *count += by;
            }
        }
    }

    /// The line with the most points: its place, a point on it, its direction and the count. Two
    /// neighbors count together, for a line may run on the border between them.
    fn best(&self) -> Option<(usize, P, P, i32)> {
        let both = |k: usize| {
            let next = self
                .counts
                .get(k + 1)
                .filter(|_| !(k + 1).is_multiple_of(self.row));
            self.counts.get(k).copied().unwrap_or(0) + next.copied().unwrap_or(0)
        };
        let at = (0..self.counts.len()).max_by_key(|k| (both(*k), usize::MAX - k))?;
        let way = *self.ways.get(at / self.row)?;
        let half = real(self.row / 2);
        let off = (real(at % self.row) - half + 1.0) * OFF;
        let on = along(self.middle, [-way[1], way[0]], off);
        Some((at, on, way, both(at)))
    }
}

/// The straight upright faces in the middles `points` of the cells.
fn faces(points: Vec<P>, go_on: &dyn Fn() -> bool) -> Option<Vec<Line>> {
    let mut left = points;
    let mut out = Vec::new();
    if left.is_empty() {
        return Some(out);
    }
    let mut votes = Votes::new(&left);
    #[allow(clippy::cast_possible_truncation, reason = "a small constant")]
    let least = (SHORTEST / CELL) as i32;
    // Every turn takes points away or strikes a line, so it ends.
    for _ in 0..MOST * 8 {
        if !go_on() {
            return None;
        }
        let Some((at, on, way, count)) = votes.best() else {
            break;
        };
        if count < least || out.len() >= MOST {
            break;
        }
        let (on, way) = fitted(&left, on, way);
        let normal = [-way[1], way[0]];
        let mut near: Vec<(f64, P)> = left
            .iter()
            .filter(|p| dot(normal, sub(**p, on)).abs() <= OFF)
            .map(|p| (dot(way, sub(*p, on)), *p))
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut taken: Vec<(f64, f64)> = Vec::new();
        for run in near.chunk_by(|a, b| b.0 - a.0 <= GAP) {
            if let (Some(first), Some(last)) = (run.first(), run.last())
                && last.0 - first.0 >= SHORTEST
            {
                taken.push((first.0, last.0));
                out.push(Line {
                    a: along(on, way, first.0),
                    b: along(on, way, last.0),
                });
            }
        }
        if taken.is_empty() {
            // Only scattered points lie on it.
            for k in [at, at + 1] {
                if let Some(count) = votes.counts.get_mut(k) {
                    *count = i32::MIN / 4;
                }
            }
            continue;
        }
        left.retain(|p| {
            let t = dot(way, sub(*p, on));
            // The corners of a wall belong to both of its faces.
            let gone =
                dot(normal, sub(*p, on)).abs() <= OFF && taken.iter().any(|r| t >= r.0 && t <= r.1);
            if gone {
                votes.add(*p, -1);
            }
            !gone
        });
    }
    Some(out)
}

/// The line through `on` along `way` fitted to the points of `points` near it.
fn fitted(points: &[P], on: P, way: P) -> (P, P) {
    let (mut on, mut way) = (on, way);
    for reach in [OFF * 1.5, OFF] {
        let near = || {
            points
                .iter()
                .filter(move |p| cross(way, sub(**p, on)).abs() <= reach)
        };
        let n = real(near().count());
        if n < 2.0 {
            break;
        }
        let sum = near().fold([0.0; 2], |s, p| [s[0] + p[0], s[1] + p[1]]);
        let middle = [sum[0] / n, sum[1] / n];
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for p in near() {
            let d = sub(*p, middle);
            xx += d[0] * d[0];
            xy += d[0] * d[1];
            yy += d[1] * d[1];
        }
        let turn = 0.5 * (2.0 * xy).atan2(xx - yy);
        let fit = [turn.cos(), turn.sin()];
        // A short line may lie across the points of a thick one: it keeps its direction then.
        if dot(fit, way).abs() > 0.99 {
            way = if dot(fit, way) < 0.0 {
                [-fit[0], -fit[1]]
            } else {
                fit
            };
        }
        on = middle;
    }
    (on, way)
}

/// A wall while it is put together.
#[derive(Debug, Clone, Copy)]
struct Body {
    line: Line,
    thickness: f64,
    assumed: bool,
}

/// The parts of `from` that none of `taken` covers.
fn free(from: (f64, f64), taken: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = vec![from];
    for t in taken {
        out = out
            .into_iter()
            .flat_map(|p| [(p.0, p.1.min(t.0)), (p.0.max(t.1), p.1)])
            .filter(|p| p.1 > p.0)
            .collect();
    }
    out
}

/// The walls between `faces`.
fn walls(faces: &[Line], upright: &Upright) -> Vec<Body> {
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, f) in faces.iter().enumerate() {
        for (j, g) in faces.iter().enumerate().skip(i + 1) {
            let way = f.way();
            if cross(way, g.way()).abs() > 2_f64.to_radians() {
                continue;
            }
            let middle = [(g.a[0] + g.b[0]) / 2.0, (g.a[1] + g.b[1]) / 2.0];
            let far = cross(way, sub(middle, f.a)).abs();
            if (THICKNESS.0..=THICKNESS.1).contains(&far) {
                pairs.push((far, i, j));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    // The parts of each face that are the side of a wall, along its own direction.
    let mut used: Vec<Vec<(f64, f64)>> = vec![Vec::new(); faces.len()];
    let mut out: Vec<Body> = Vec::new();
    for (far, i, j) in pairs {
        let (Some(f), Some(g)) = (faces.get(i), faces.get(j)) else {
            continue;
        };
        let way = f.way();
        let on_f = |p: P| dot(way, sub(p, f.a));
        let on_g = |t: f64| dot(g.way(), sub(along(f.a, way, t), g.a));
        let (s, e) = (on_f(g.a).min(on_f(g.b)), on_f(g.a).max(on_f(g.b)));
        let both = (s.max(0.0), e.min(f.length()));
        let mut taken = used.get(i).cloned().unwrap_or_default();
        for t in used.get(j).into_iter().flatten() {
            let (a, b) = (
                on_f(along(g.a, g.way(), t.0)),
                on_f(along(g.a, g.way(), t.1)),
            );
            taken.push((a.min(b), a.max(b)));
        }
        let side = cross(way, sub(g.a, f.a)).signum() * far / 2.0;
        let normal = [-way[1], way[0]];
        for part in free(both, &taken) {
            if part.1 - part.0 < SHORTEST {
                continue;
            }
            let (a, b) = (on_g(part.0), on_g(part.1));
            if let Some(u) = used.get_mut(i) {
                u.push(part);
            }
            if let Some(u) = used.get_mut(j) {
                u.push((a.min(b), a.max(b)));
            }
            let at = |t: f64| along(along(f.a, way, t), normal, side);
            out.push(Body {
                line: Line {
                    a: at(part.0),
                    b: at(part.1),
                },
                thickness: far,
                assumed: false,
            });
        }
    }
    one_sided(faces, &used, upright, &mut out);
    joined(&mut out, upright);
    cornered(&mut out);
    out
}

/// Adds the walls of which only one face was seen: the body stands on the side without a floor.
fn one_sided(faces: &[Line], used: &[Vec<(f64, f64)>], upright: &Upright, out: &mut Vec<Body>) {
    let mut known: Vec<f64> = out.iter().map(|w| w.thickness).collect();
    known.sort_by(f64::total_cmp);
    let thickness = known.get(known.len() / 2).copied().unwrap_or(ASSUMED);
    for (face, used) in faces.iter().zip(used) {
        let way = face.way();
        for part in free((0.0, face.length()), used) {
            if part.1 - part.0 < SHORTEST + 0.2 {
                continue;
            }
            let normal = [-way[1], way[0]];
            let floor = |side: f64| {
                (0..20)
                    .map(|k| part.0 + (part.1 - part.0) * (real(k) + 0.5) / 20.0)
                    .filter(|t| upright.floor_at(along(along(face.a, way, *t), normal, side)))
                    .count()
            };
            let side = if floor(0.45) > floor(-0.45) {
                -0.5
            } else {
                0.5
            } * thickness;
            let at = |t: f64| along(along(face.a, way, t), normal, side);
            out.push(Body {
                line: Line {
                    a: at(part.0),
                    b: at(part.1),
                },
                thickness,
                assumed: true,
            });
        }
    }
}

/// Makes one wall of the pieces before and after a door or a window: over a door and around a
/// window the wall was seen.
fn joined(walls: &mut Vec<Body>, upright: &Upright) {
    let mut i = 0;
    while let Some(w) = walls.get(i).copied() {
        let way = w.line.way();
        let normal = [-way[1], way[0]];
        let next = walls.iter().enumerate().find_map(|(j, o)| {
            if j == i
                || cross(way, o.line.way()).abs() > 1.5_f64.to_radians()
                || cross(way, sub(o.line.a, w.line.a)).abs() > 0.05
                || cross(way, sub(o.line.b, w.line.a)).abs() > 0.05
                || (o.thickness - w.thickness).abs() > 0.05
            {
                return None;
            }
            let on = |p: P| dot(way, sub(p, w.line.a));
            let (s, e) = (on(o.line.a), on(o.line.b));
            let (s, e) = (s.min(e), s.max(e));
            let gap = (w.line.length().min(e), s.max(0.0));
            let gap = if s >= w.line.length() {
                gap
            } else if e <= 0.0 {
                (e, 0.0)
            } else {
                (0.0, 0.0)
            };
            let steps = usize::try_from(cell(gap.1 - gap.0, 0.1)).unwrap_or(0);
            let seen = (0..steps)
                .filter(|k| {
                    let t = gap.0 + (real(*k) + 0.5) * 0.1;
                    [-0.5, 0.5].iter().any(|side| {
                        upright.any(along(along(w.line.a, way, t), normal, side * w.thickness))
                    })
                })
                .count();
            (gap.1 - gap.0 <= 0.3 || real(seen) >= 0.6 * real(steps)).then_some((
                j,
                s.min(0.0),
                e.max(w.line.length()),
            ))
        });
        let Some((j, s, e)) = next else {
            i += 1;
            continue;
        };
        let other = walls.remove(j);
        let at = if j < i { i - 1 } else { i };
        if let Some(w) = walls.get_mut(at) {
            w.line = Line {
                a: along(w.line.a, way, s),
                b: along(w.line.a, way, e),
            };
            if w.assumed {
                w.thickness = other.thickness;
            }
            w.assumed &= other.assumed;
        }
        // The longer wall may reach what the ones before it did not.
        i = 0;
    }
}

/// Brings the ends of the walls to the center lines of the walls they meet.
fn cornered(walls: &mut [Body]) {
    let before: Vec<Body> = walls.to_vec();
    for (i, wall) in walls.iter_mut().enumerate() {
        let way = wall.line.way();
        let length = wall.line.length();
        let meets = |end: f64| -> Option<f64> {
            before
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .filter_map(|(_, o)| {
                    let other = o.line.way();
                    let turn = cross(way, other);
                    if turn.abs() < 0.3 {
                        return None;
                    }
                    let d = sub(o.line.a, wall.line.a);
                    let (t, u) = (cross(d, other) / turn, cross(d, way) / turn);
                    let reach = (wall.thickness + o.thickness) / 2.0 + 0.15;
                    ((t - end).abs() <= reach / turn.abs()
                        && u >= -reach
                        && u <= o.line.length() + reach)
                        .then_some(t)
                })
                .min_by(|a, b| (a - end).abs().total_cmp(&(b - end).abs()))
        };
        let (s, e) = (meets(0.0).unwrap_or(0.0), meets(length).unwrap_or(length));
        if e - s >= SHORTEST {
            wall.line = Line {
                a: along(wall.line.a, way, s),
                b: along(wall.line.a, way, e),
            };
        }
    }
}

/// The column in what stands alone.
fn column(storey: usize, alone: &Alone, main: f64) -> Option<Column> {
    if alone.seen < COLUMN_SEEN {
        return None;
    }
    let (sin, cos) = main.sin_cos();
    let turned: Vec<P> = alone
        .points
        .iter()
        .map(|p| [dot([cos, sin], *p), dot([-sin, cos], *p)])
        .collect();
    let (low, high) = bounds(&turned);
    let size = sub(high, low);
    if size.iter().any(|s| !(COLUMN.0..=COLUMN.1).contains(s)) {
        return None;
    }
    let middle = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
    let far: Vec<f64> = turned
        .iter()
        .map(|p| (p[0] - middle[0]).hypot(p[1] - middle[1]))
        .collect();
    let mean = far.iter().sum::<f64>() / real(far.len());
    let off = far.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / real(far.len());
    let round_one = off.sqrt() < 0.06 * mean && (size[0] - size[1]).abs() < 0.05;
    let whole = |v: f64| (v * 50.0).round() / 50.0;
    Some(Column {
        storey,
        at: round([
            middle[0] * cos - middle[1] * sin,
            middle[0] * sin + middle[1] * cos,
        ]),
        size: if round_one {
            [whole(mean * 2.0); 2]
        } else {
            size.map(whole)
        },
        rotation: if round_one { 0.0 } else { main },
        round: round_one,
    })
}

/// A picture of the plan: which cells of [`OUTLINE`] are filled.
struct Picture {
    low: P,
    wide: usize,
    high: usize,
    filled: Vec<bool>,
}

impl Picture {
    fn new(low: P, high: P) -> Option<Self> {
        // An empty rim around everything.
        let low = low.map(|v| v - 10.0 * OUTLINE);
        let count = |k: usize| {
            usize::try_from(cell(high[k] - low[k], OUTLINE) + 11)
                .ok()
                .filter(|n| *n <= 5000)
        };
        let (wide, tall) = (count(0)?, count(1)?);
        Some(Self {
            low,
            wide,
            high: tall,
            filled: vec![false; wide * tall],
        })
    }

    fn center(&self, k: usize) -> P {
        [
            self.low[0] + (real(k % self.wide) + 0.5) * OUTLINE,
            self.low[1] + (real(k / self.wide) + 0.5) * OUTLINE,
        ]
    }

    /// Fills the body of a wall.
    fn wall(&mut self, wall: &Wall) {
        let line = Line {
            a: wall.start,
            b: wall.end,
        };
        let (way, half) = (line.way(), wall.thickness / 2.0);
        // Half a diagonal more closes the body against its neighbors.
        let reach = half.max(OUTLINE * 0.71);
        let (low, high) = bounds(&[line.a, line.b]);
        let at = |v: f64, k: usize, most: usize| {
            usize::try_from(cell(v - self.low[k], OUTLINE))
                .unwrap_or(0)
                .min(most - 1)
        };
        let (x0, x1) = (
            at(low[0] - reach, 0, self.wide),
            at(high[0] + reach, 0, self.wide),
        );
        let (y0, y1) = (
            at(low[1] - reach, 1, self.high),
            at(high[1] + reach, 1, self.high),
        );
        for y in y0..=y1 {
            for x in x0..=x1 {
                let k = y * self.wide + x;
                let d = sub(self.center(k), line.a);
                let t = dot(way, d);
                if cross(way, d).abs() <= reach && t >= -reach && t <= line.length() + reach {
                    self.filled[k] = true;
                }
            }
        }
    }

    /// The four neighbors of a cell.
    fn beside(&self, k: usize) -> impl Iterator<Item = usize> + use<> {
        let (x, wide, count) = (k % self.wide, self.wide, self.filled.len());
        [
            (x > 0).then(|| k - 1),
            (x + 1 < wide).then_some(k + 1),
            k.checked_sub(wide),
            Some(k + wide).filter(|n| *n < count),
        ]
        .into_iter()
        .flatten()
    }

    /// Fills everything the filled cells enclose.
    fn close(&mut self) {
        let mut outside = vec![false; self.filled.len()];
        let mut next = vec![0];
        while let Some(k) = next.pop() {
            if outside[k] || self.filled[k] {
                continue;
            }
            outside[k] = true;
            next.extend(self.beside(k));
        }
        self.filled = outside.into_iter().map(|o| !o).collect();
    }

    /// The connected parts of the filled cells of at least [`SMALLEST`].
    fn parts(&self) -> Vec<Vec<usize>> {
        let mut left = self.filled.clone();
        let mut out = Vec::new();
        for start in 0..left.len() {
            let (mut part, mut next) = (Vec::new(), vec![start]);
            while let Some(k) = next.pop() {
                if std::mem::take(&mut left[k]) {
                    part.push(k);
                    next.extend(self.beside(k));
                }
            }
            if real(part.len()) * OUTLINE * OUTLINE >= SMALLEST {
                out.push(part);
            }
        }
        out
    }

    /// The outer boundary of the cells `part`, counterclockwise: the corners of the cells.
    fn boundary(&self, part: &[usize]) -> Vec<P> {
        let inside: BTreeSet<usize> = part.iter().copied().collect();
        // Each open side of a cell is a step that keeps the cell on its left.
        let mut steps: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
        for k in part {
            let (x, y) = (k % self.wide, k / self.wide);
            let mut side = |open: bool, from, to| {
                if open {
                    steps.entry(from).or_default().push(to);
                }
            };
            side(
                !inside.contains(&k.wrapping_sub(self.wide)),
                (x, y),
                (x + 1, y),
            );
            side(!inside.contains(&(k + 1)), (x + 1, y), (x + 1, y + 1));
            side(
                !inside.contains(&(k + self.wide)),
                (x + 1, y + 1),
                (x, y + 1),
            );
            side(!inside.contains(&k.wrapping_sub(1)), (x, y + 1), (x, y));
        }
        let Some(start) = steps.keys().min_by_key(|(x, y)| (*y, *x)).copied() else {
            return Vec::new();
        };
        let (mut at, mut out) = (start, Vec::new());
        while let Some(to) = steps.get_mut(&at).and_then(Vec::pop) {
            out.push([
                self.low[0] + real(at.0) * OUTLINE,
                self.low[1] + real(at.1) * OUTLINE,
            ]);
            at = to;
            if at == start {
                break;
            }
        }
        out
    }
}

/// The outlines of the floors of a storey: inside its walls when those close, else what was seen
/// of the floor.
fn outlines(walls: &[Wall], upright: &Upright, main: f64) -> Vec<Vec<P>> {
    let ends: Vec<P> = walls.iter().flat_map(|w| [w.start, w.end]).collect();
    let mut parts = Vec::new();
    if let Some(mut picture) = Some(bounds(&ends))
        .filter(|_| !ends.is_empty())
        .and_then(|(low, high)| Picture::new(low, high))
    {
        for wall in walls {
            picture.wall(wall);
        }
        let bodies = picture.filled.iter().filter(|f| **f).count();
        picture.close();
        let all = picture.filled.iter().filter(|f| **f).count();
        if real(all - bodies) * OUTLINE * OUTLINE >= SMALLEST {
            parts.extend(picture.parts().iter().map(|p| picture.boundary(p)));
        }
    }
    if parts.is_empty() {
        let cells: Vec<P> = upright
            .ground
            .iter()
            .map(|c| [f64::from(c.0) * COVER, f64::from(c.1) * COVER])
            .collect();
        let (low, high) = bounds(&cells);
        if !cells.is_empty()
            && let Some(mut picture) = Picture::new(low, high)
        {
            for k in 0..picture.filled.len() {
                picture.filled[k] = upright.floor_at(picture.center(k));
            }
            picture.close();
            parts.extend(picture.parts().iter().map(|p| picture.boundary(p)));
        }
    }
    parts
        .into_iter()
        .filter_map(|ring| straightened(&ring, walls, main))
        .take(MOST)
        .collect()
}

/// The points of `ring` that keep it within `off` of itself.
fn simple(ring: &[P], off: f64) -> Vec<P> {
    let Some(first) = ring.first().copied() else {
        return Vec::new();
    };
    let far = |p: &P| (p[0] - first[0]).hypot(p[1] - first[1]);
    let half = (0..ring.len())
        .max_by(|a, b| far(&ring[*a]).total_cmp(&far(&ring[*b])))
        .unwrap_or(0);
    let mut closed = ring.to_vec();
    closed.push(first);
    let mut keep = vec![false; closed.len()];
    let mut next = vec![(0, half), (half, closed.len() - 1)];
    while let Some((s, e)) = next.pop() {
        keep[s] = true;
        if e <= s + 1 {
            continue;
        }
        let line = Line {
            a: closed[s],
            b: closed[e],
        };
        let away = |k: usize| cross(line.way(), sub(closed[k], line.a)).abs();
        if let Some(k) = (s + 1..e).max_by(|a, b| away(*a).total_cmp(&away(*b)))
            && away(k) > off
        {
            next.extend([(s, k), (k, e)]);
        }
    }
    closed
        .into_iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(p))
        .collect()
}

/// The outline of the steps `ring` with straight sides, on the outer faces of the walls where it
/// runs along one.
fn straightened(ring: &[P], walls: &[Wall], main: f64) -> Option<Vec<P>> {
    let corners = simple(ring, OUTLINE * 1.6);
    let mut sides: Vec<Line> = Vec::new();
    for (k, a) in corners.iter().enumerate() {
        let b = corners[(k + 1) % corners.len()];
        let side = Line { a: *a, b };
        if side.length() < 1e-6 {
            continue;
        }
        let side = match on_wall(side, walls) {
            Some(side) => side,
            None if quarter(side.turn() - main).abs() < 0.2 => snapped(side, main),
            // A corner the steps cut off.
            None if side.length() < 6.0 * OUTLINE => continue,
            None => side,
        };
        // Two sides on one line are one.
        if let Some(last) = sides.last_mut()
            && dot(last.way(), side.way()) > 0.999
            && cross(last.way(), sub(side.a, last.a)).abs() < 0.03
        {
            last.b = side.b;
            continue;
        }
        sides.push(side);
    }
    let mut out: Vec<P> = Vec::new();
    for (k, side) in sides.iter().enumerate() {
        let before = sides[(k + sides.len() - 1) % sides.len()];
        let turn = cross(before.way(), side.way());
        if turn.abs() < 0.1 {
            if dot(before.way(), side.way()) > 0.0
                && cross(before.way(), sub(side.a, before.a)).abs() < 0.03
            {
                continue;
            }
            out.extend([before.b, side.a]);
            continue;
        }
        let t = cross(sub(side.a, before.a), side.way()) / turn;
        out.push(along(before.a, before.way(), t));
    }
    let out: Vec<P> = out.into_iter().map(round).collect();
    (out.len() >= 3 && !crate::floor::loop_crosses(&out)).then_some(out)
}

/// The side turned about its middle to a direction of `main`.
fn snapped(side: Line, main: f64) -> Line {
    let turn = side.turn() - quarter(side.turn() - main);
    let middle = [(side.a[0] + side.b[0]) / 2.0, (side.a[1] + side.b[1]) / 2.0];
    let (sin, cos) = turn.sin_cos();
    let half = side.length() / 2.0;
    Line {
        a: along(middle, [cos, sin], -half),
        b: along(middle, [cos, sin], half),
    }
}

/// The part of the outer face of a wall the side runs along.
fn on_wall(side: Line, walls: &[Wall]) -> Option<Line> {
    let way = side.way();
    let middle = [(side.a[0] + side.b[0]) / 2.0, (side.a[1] + side.b[1]) / 2.0];
    walls
        .iter()
        .filter_map(|w| {
            let line = Line {
                a: w.start,
                b: w.end,
            };
            let mut along_wall = line.way();
            if dot(along_wall, way) < 0.0 {
                along_wall = [-along_wall[0], -along_wall[1]];
            }
            if cross(along_wall, way).abs() > 0.2 {
                return None;
            }
            let t = dot(line.way(), sub(middle, line.a));
            if t < -0.2 || t > line.length() + 0.2 {
                return None;
            }
            // The outline goes counterclockwise: the outside is on its right.
            let out = [along_wall[1], -along_wall[0]];
            let on = along(w.start, out, w.thickness / 2.0);
            let far = dot(out, sub(middle, on));
            (far.abs() <= 0.25).then_some((far.abs(), on, along_wall))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, on, way)| Line {
            a: along(on, way, dot(way, sub(side.a, on))),
            b: along(on, way, dot(way, sub(side.b, on))),
        })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn the_faces_at_a_corner_of_a_scan_are_lines_that_cross_there() {
        let mut scan = Scan {
            points: Vec::new(),
            turn: 0.3,
            noise: 7,
        };
        let turned = |x: f64, y: f64| {
            let (s, c) = 0.3_f64.sin_cos();
            [c * x - s * y, s * x + c * y]
        };
        let mut slice = Vec::new();
        for i in 0..200 {
            let t = f64::from(i) * 0.01;
            let off = scan.off();
            slice.push(turned(t, off));
            slice.push(turned(off, t));
        }
        let lines = lines_near(&slice, turned(0.05, 0.06));
        let [[a, b], [p, q]] = lines[..] else {
            assert_eq!(lines.len(), 2);
            return;
        };
        let (u, v) = (sub(b, a), sub(q, p));
        let t = cross(sub(p, a), v) / cross(u, v);
        let meet = along(a, u, t);
        assert!(meet[0].hypot(meet[1]) < 0.005, "{meet:?}");
        assert!((-1e-9..=1.0).contains(&t), "{t}");
        assert!(lines_near(&slice, [5.0, 5.0]).is_empty());
    }

    /// A scanner: fills rectangles with points that are up to a centimeter off.
    struct Scan {
        points: Vec<[f64; 3]>,
        turn: f64,
        noise: u64,
    }

    impl Scan {
        fn off(&mut self) -> f64 {
            // A small generator of its own, so that the test is the same every time.
            self.noise = self.noise.wrapping_mul(6_364_136_223_846_793_005) + 1_442_695_040;
            (f64::from(u32::try_from(self.noise >> 40).unwrap() % 2001) / 1000.0 - 1.0) * 0.008
        }

        /// The rectangle at `at` spanned by `u` and `v`, without what `hole` says.
        fn face(
            &mut self,
            at: [f64; 3],
            u: [f64; 3],
            v: [f64; 3],
            hole: impl Fn([f64; 3]) -> bool,
        ) {
            let size = |d: [f64; 3]| (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let step = 0.04;
            for i in 0..=cell(size(u), step) {
                for j in 0..=cell(size(v), step) {
                    let (s, t) = (f64::from(i) * step / size(u), f64::from(j) * step / size(v));
                    let p = [0, 1, 2].map(|k| at[k] + u[k] * s + v[k] * t);
                    if hole(p) {
                        continue;
                    }
                    let p = [p[0] + self.off(), p[1] + self.off(), p[2] + self.off()];
                    let (sin, cos) = self.turn.sin_cos();
                    self.points
                        .push([p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos, p[2]]);
                }
            }
        }

        /// The four inner faces of a room, its floor at `z` and its ceiling 2.7 m above.
        fn room(&mut self, low: P, high: P, z: f64, hole: impl Fn([f64; 3]) -> bool + Copy) {
            let (w, d) = (high[0] - low[0], high[1] - low[1]);
            let up = [0.0, 0.0, 2.7];
            self.face([low[0], low[1], z], [w, 0.0, 0.0], up, hole);
            self.face([low[0], high[1], z], [w, 0.0, 0.0], up, hole);
            self.face([low[0], low[1], z], [0.0, d, 0.0], up, hole);
            self.face([high[0], low[1], z], [0.0, d, 0.0], up, hole);
            for level in [z, z + 2.7] {
                self.face(
                    [low[0], low[1], level],
                    [w, 0.0, 0.0],
                    [0.0, d, 0.0],
                    |_| false,
                );
            }
        }
    }

    /// Two rooms of 5 by 4 m beside each other with a wall of 20 cm between them that has a door,
    /// a window in the south wall and a column of 40 cm, on two storeys.
    fn house(turn: f64) -> Scan {
        let mut scan = Scan {
            points: Vec::new(),
            turn,
            noise: 1,
        };
        for z in [0.0, 3.0] {
            let hole = |p: [f64; 3]| {
                let door = (4.9..5.3).contains(&p[0]) && (1.0..1.9).contains(&p[1]);
                let window = p[1] < 0.1 && (1.0..3.0).contains(&p[0]) && p[2] > z + 0.9;
                (door && p[2] < z + 2.1) || (window && p[2] < z + 2.3)
            };
            scan.room([0.0, 0.0], [5.0, 4.0], z, hole);
            scan.room([5.2, 0.0], [10.2, 4.0], z, hole);
            let up = [0.0, 0.0, 2.7];
            for (at, u) in [
                ([7.0, 2.0, z], [0.4, 0.0, 0.0]),
                ([7.0, 2.4, z], [0.4, 0.0, 0.0]),
                ([7.0, 2.0, z], [0.0, 0.4, 0.0]),
                ([7.4, 2.0, z], [0.0, 0.4, 0.0]),
            ] {
                scan.face(at, u, up, |_| false);
            }
        }
        scan
    }

    fn close(a: f64, b: f64, off: f64) -> bool {
        (a - b).abs() <= off
    }

    #[test]
    fn a_scanned_house_gives_its_storeys_walls_columns_and_floors() {
        for turn in [0.0, 0.4] {
            let found = find(&house(turn).points, &|| true).unwrap();
            assert_eq!(found.storeys.len(), 2, "{:?}", found.storeys);
            assert!(close(found.storeys[1].elevation, 3.0, 0.02));
            assert!(close(found.storeys[0].clear, 2.7, 0.02));
            assert!(close(found.storeys[1].slab.unwrap(), 0.3, 0.03));

            let walls: Vec<&Wall> = found.walls.iter().filter(|w| w.storey == 0).collect();
            // The four outside walls and the one between the rooms, whole over door and window.
            assert_eq!(walls.len(), 5, "{walls:#?}");
            let seen: Vec<_> = walls.iter().filter(|w| !w.assumed).collect();
            assert_eq!(seen.len(), 1);
            assert!(close(seen[0].thickness, 0.2, 0.011), "{seen:?}");
            let length = |w: &Wall| (w.end[0] - w.start[0]).hypot(w.end[1] - w.start[1]);
            assert!(close(length(seen[0]), 4.2, 0.05), "{seen:?}");

            let columns: Vec<_> = found.columns.iter().filter(|c| c.storey == 0).collect();
            assert_eq!(columns.len(), 1, "{columns:?}");
            assert!(columns[0].size.iter().all(|s| close(*s, 0.4, 0.021)));
            assert!(!columns[0].round);
            let (sin, cos) = turn.sin_cos();
            assert!(close(columns[0].at[0], 7.2 * cos - 2.2 * sin, 0.02));

            // Out to the faces of the outside walls.
            assert_eq!(found.floors.len(), 2, "{:?}", found.floors);
            let ring = &found.floors[0].outline;
            assert_eq!(ring.len(), 4, "{ring:?}");
            let area: f64 = (0..4)
                .map(|k| cross(ring[k], ring[(k + 1) % 4]))
                .sum::<f64>()
                / 2.0;
            assert!(close(area, 10.6 * 4.4, 0.5), "{area}");
        }
    }

    #[test]
    fn an_empty_or_a_flat_cloud_gives_nothing() {
        assert_eq!(find(&[], &|| true), Some(Found::default()));
        let flat: Vec<[f64; 3]> = (0..1000)
            .map(|k| [f64::from(k % 40), f64::from(k / 40), 0.0])
            .collect();
        assert_eq!(find(&flat, &|| true), Some(Found::default()));
        assert_eq!(find(&house(0.0).points, &|| false), None);
    }
}
