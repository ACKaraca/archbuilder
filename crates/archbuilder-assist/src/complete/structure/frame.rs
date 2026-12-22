//! Where the columns of a frame stand. A building is made of wings; rows of columns run along
//! each wing on its facades and corridor walls, lines of columns cross it where most rows have a
//! wall junction or a pier to hide a column in. The rows and lines are the axes of the building,
//! and columns stand only where two of them cross.

use std::cell::RefCell;
use std::collections::HashMap;

use super::super::read::{Block, Level, P, Seg, dist, inside, rectangles};
use super::up;
use crate::plan::Use;

/// Walls closer than this are on one line.
const SAME_LINE: f64 = 0.35;
/// A column that stands is taken for the one this scheme would put within this distance.
const SAME_COLUMN: f64 = 1.5;
/// How far a column may stand out of its wall into a room.
const PROUD: f64 = 0.1;

/// The rules of thumb for the frame.
pub(super) struct Spec {
    /// The least, the best and the widest distance of columns.
    pub span: [f64; 3],
    /// The widest distance in the last bay of an axis, at the ends and corners of the building.
    pub last: f64,
    /// Square meters of concrete for each square meter of floor a column carries.
    pub concrete: f64,
    /// The least long side of a column.
    pub least: f64,
    /// The short side of a column with little load.
    pub slim: f64,
}

impl Spec {
    /// What a bay of the length `g` costs.
    fn bay(&self, g: f64) -> f64 {
        let [least, ideal, widest] = self.span;
        let over = if g > widest + 0.005 {
            100.0 + 50.0 * (g - widest)
        } else {
            0.0
        };
        let under = if g < least { 3.0 * (least - g) } else { 0.0 };
        // A constant for each bay, so that lines are not added for their own sake.
        (g - ideal).powi(2) / 4.0 + over + under + 2.0
    }
}

/// A line through columns: its place across, and the stretches it runs over.
pub(super) struct Axis {
    pub at: f64,
    pub reach: Vec<(f64, f64)>,
}

impl Axis {
    fn meets(&self, v: f64) -> bool {
        self.stretch(v).is_some()
    }

    fn crosses(&self, [from, to]: [f64; 2]) -> bool {
        self.reach.iter().any(|r| r.0 < to && r.1 > from)
    }

    fn stretch(&self, v: f64) -> Option<usize> {
        self.reach
            .iter()
            .position(|r| v > r.0 - SAME_LINE && v < r.1 + SAME_LINE)
    }
}

/// A column that stands before the scheme is made.
pub(super) struct Standing {
    pub at: P,
    /// The highest storey it reaches.
    pub top: usize,
}

/// A column of the scheme.
pub(super) struct Post {
    pub at: P,
    /// Where its axes cross, which is inside the column.
    pub cross: P,
    /// The upright and the level axis it is on.
    pub axis: [Option<usize>; 2],
    /// Whether its long side runs along y.
    pub along_y: bool,
    pub top: usize,
    /// The floor area whose load it carries on each storey.
    pub area: f64,
    /// Whether it has the section of the inner columns.
    pub inner: bool,
    /// The number of the column that stands, for one that does.
    pub stands: Option<usize>,
}

/// The sections of the building.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Sizes {
    /// The short side of the outer and the inner columns.
    short: [f64; 2],
    /// The long side: `[lower, upper storeys][outer, inner]`.
    long: [[f64; 2]; 2],
}

impl Sizes {
    /// The long and the short side on a storey.
    pub fn of(&self, upper: bool, inner: bool) -> [f64; 2] {
        let i = usize::from(inner);
        [self.long[usize::from(upper)][i], self.short[i]]
    }

    fn new(spec: &Spec, area: [f64; 2], storeys: usize) -> Self {
        #[allow(clippy::cast_precision_loss, reason = "a storey count")]
        let need = |a: f64, floors: usize| a * spec.concrete * floors as f64;
        let short = area.map(|a| {
            let mut short = spec.slim;
            while need(a, storeys) / short > 0.6 && short < 0.39 {
                short += 0.05;
            }
            up(short, 0.05)
        });
        let long = [storeys, storeys - storeys / 2].map(|floors| {
            [0, 1].map(|i| up(need(area[i], floors) / short[i], 0.05).clamp(spec.least, 1.2))
        });
        Self { short, long }
    }
}

/// The frame of a building.
pub(super) struct Frame {
    /// The upright axes (each at an x) from the left, and the level ones from below.
    pub axes: [Vec<Axis>; 2],
    pub posts: Vec<Post>,
    pub sizes: Sizes,
}

/// A row of columns along a wing.
struct Row {
    at: f64,
    reach: Vec<(f64, f64)>,
    corridor: bool,
}

/// A straight part of the building.
struct Wing {
    low: P,
    high: P,
    /// The direction it runs in: 0 for x, 1 for y.
    along: usize,
    rows: Vec<Row>,
    /// The wing it joins at either end; its own rows run to a row of that one.
    joins: [Option<usize>; 2],
    /// Where the lines across it begin and end.
    ends: [f64; 2],
}

/// Walls on one line.
struct Run {
    at: f64,
    /// The length on the storey where it is longest.
    length: f64,
    /// The part of it beside a corridor.
    corridor: f64,
    /// The stretches of it that are facade.
    facade: Vec<(f64, f64)>,
}

/// Where lines across a wing may run.
struct Places {
    at: Vec<f64>,
    /// The rows of the wings that join this one, which go on as lines of it.
    beside: Vec<f64>,
    walls: Vec<Run>,
    /// The axes that are there already.
    there: Vec<f64>,
}

struct Plan<'a> {
    block: &'a Block,
    spec: &'a Spec,
    /// The storeys that differ, from the ground up.
    kinds: Vec<&'a Level>,
    sizes: Sizes,
    standing: &'a [Standing],
    /// The axes the columns that stand were put on.
    grid: &'a [Vec<Axis>; 2],
    /// Whether no column is added where two of those cross.
    bare: bool,
    /// Whether to look at the building the other way round: the shorter wings go through, or a
    /// single one has its rows across.
    turned: bool,
    /// What `stand` found, by place and kind of column.
    known: RefCell<HashMap<(i64, i64), Option<Place>>>,
}

/// Where a column stands at a crossing, and how well: 0 is hidden in a junction of walls.
#[derive(Clone, Copy)]
struct Place {
    at: P,
    along_y: bool,
    /// Whether it is not in a facade.
    inner: bool,
    cost: f64,
}

/// The frame of `block` with the columns that stand in it.
pub(super) fn design(
    block: &Block,
    spec: &Spec,
    standing: &[Standing],
    grid: &[Vec<Axis>; 2],
) -> Frame {
    // By how much the beams are too long; on a later run also what is new.
    let faults = |f: &Frame| -> f64 {
        let levels = block.levels.iter().enumerate();
        let long: f64 = levels
            .flat_map(|(k, level)| f.spans(level, k))
            .map(|s| s.excess(spec))
            .sum();
        #[allow(clippy::cast_precision_loss, reason = "a count of columns")]
        let new = f.posts.iter().filter(|p| p.stands.is_none()).count() as f64;
        long + if standing.is_empty() { 0.0 } else { new }
    };
    let mut best: Option<(f64, Frame)> = None;
    // First with every crossing that was left empty before left empty again.
    for bare in [true, false]
        .into_iter()
        .skip(usize::from(standing.is_empty()))
    {
        for turned in [false, true] {
            let frame = attempt(block, spec, standing, grid, [bare, turned]);
            let faults = faults(&frame);
            if best.as_ref().is_none_or(|b| faults < b.0) {
                best = Some((faults, frame));
            }
            if faults <= 0.0 {
                break;
            }
        }
        if best.as_ref().is_some_and(|b| b.0 <= 0.0) {
            break;
        }
    }
    best.map_or_else(|| attempt(block, spec, standing, grid, [false; 2]), |b| b.1)
}

/// The frame with sections that are large enough for the floors its columns carry.
fn attempt(
    block: &Block,
    spec: &Spec,
    standing: &[Standing],
    grid: &[Vec<Axis>; 2],
    [bare, turned]: [bool; 2],
) -> Frame {
    let mut kinds: Vec<&Level> = Vec::new();
    for level in &block.levels {
        if !kinds.iter().any(|k| alike(k, level)) {
            kinds.push(level);
        }
    }
    let storeys = block.levels.len();
    let mut area = [spec.span[1] * 3.5, spec.span[1] * 4.5];
    let mut rounds = 0;
    loop {
        let sizes = Sizes::new(spec, area, storeys);
        let found = Plan {
            block,
            spec,
            kinds: kinds.clone(),
            sizes,
            standing,
            grid,
            bare,
            turned,
            known: RefCell::default(),
        }
        .frame();
        for p in &found.posts {
            let i = usize::from(p.inner);
            area[i] = area[i].max(p.area);
        }
        rounds += 1;
        if rounds == 3 || Sizes::new(spec, area, storeys) == sizes {
            return found;
        }
    }
}

/// Whether two storeys have the same walls, openings and rooms.
fn alike(a: &Level, b: &Level) -> bool {
    a.walls.len() == b.walls.len()
        && a.rooms.len() == b.rooms.len()
        && a.voids.len() == b.voids.len()
        && a.fixtures.len() == b.fixtures.len()
        && a.walls.iter().zip(&b.walls).all(|(v, w)| {
            dist(v.a, w.a) + dist(v.b, w.b) < 0.01
                && v.holes.len() == w.holes.len()
                && v.holes
                    .iter()
                    .zip(&w.holes)
                    .all(|(g, h)| (g.from - h.from).abs() + (g.to - h.to).abs() < 0.01)
        })
        && a.rooms.iter().zip(&b.rooms).all(|(r, s)| r.use_ == s.use_)
}

/// The distance along the wall and the signed distance to its left of `p`.
fn beside(w: &Seg, p: P) -> (f64, f64) {
    let d = w.dir();
    let v = [p[0] - w.a[0], p[1] - w.a[1]];
    (v[0] * d[0] + v[1] * d[1], d[0] * v[1] - d[1] * v[0])
}

/// Whether `p` is in the wall, or where it meets the next one.
fn within(w: &Seg, p: P) -> bool {
    let (along, side) = beside(w, p);
    let past = if w.inward.is_some() { 0.002 } else { 0.15 };
    side.abs() < w.thickness / 2.0 + 0.002 && along > -past && along < w.length() + past
}

/// Joins stretches that touch.
fn joined(mut list: Vec<(f64, f64)>, gap: f64) -> Vec<(f64, f64)> {
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for r in list {
        match out.last_mut() {
            Some(l) if r.0 < l.1 + gap => l.1 = l.1.max(r.1),
            _ => out.push(r),
        }
    }
    out
}

fn mm(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

impl Plan<'_> {
    fn frame(&self) -> Frame {
        let mut wings = self.wings();
        for i in 0..wings.len() {
            self.rows(&mut wings, i);
        }
        let mut axes: [Vec<Axis>; 2] = [Vec::new(), Vec::new()];
        for wing in &wings {
            for row in &wing.rows {
                add(&mut axes[1 - wing.along], row.at, row.reach.clone());
            }
        }
        for i in 0..wings.len() {
            let along = wings[i].along;
            for at in self.lines(&wings, i) {
                let met = wings[i]
                    .rows
                    .iter()
                    .filter(|r| r.reach.iter().any(|s| at > s.0 - 0.3 && at < s.1 + 0.3));
                let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
                for r in met {
                    low = low.min(r.at);
                    high = high.max(r.at);
                }
                if low < high {
                    add(&mut axes[along], at, vec![(low, high)]);
                }
            }
        }
        for list in &mut axes {
            list.sort_by(|a, b| a.at.total_cmp(&b.at));
        }
        let posts = self.posts(&axes);
        let mut frame = Frame {
            axes,
            posts,
            sizes: self.sizes,
        };
        // One more short axis wherever a beam would still be too long; a few do.
        for _ in 0..20 {
            if !self.split(&mut frame) {
                break;
            }
        }
        frame.trim();
        frame.load(&self.block.levels);
        frame
    }

    /// Puts a column into the first beam that is too long and has a place for one, on a new axis
    /// that ends at the next one beside.
    fn split(&self, frame: &mut Frame) -> bool {
        let Some(ground) = self.kinds.first() else {
            return false;
        };
        let widest = self.spec.span[2];
        let levels = self.block.levels.iter().enumerate();
        let long: Vec<Span> = levels
            .flat_map(|(k, level)| frame.spans(level, k))
            .filter(|s| s.excess(self.spec) > 0.0)
            .collect();
        for span in long {
            let dir = usize::from((span.from[0] - span.to[0]).abs() < 0.01);
            let (from, to, line) = (span.from[dir], span.to[dir], span.from[1 - dir]);
            let point = |v: f64, line: f64| {
                let mut p = [v; 2];
                p[1 - dir] = line;
                p
            };
            let ideal = from + (to - from) / ((to - from) / widest).ceil();
            let mut best: Option<(f64, f64)> = None;
            let mut v = mm(from + 1.0);
            while v < (to - 1.0).min(from + widest) {
                let near = |x: &Axis| (x.at - v).abs() < 0.5 && x.crosses([line - 1.0, line + 1.0]);
                if let Some(place) = self.stand(point(v, line))
                    && !frame.axes[dir].iter().any(near)
                {
                    let cost = place.cost + 0.3 * (v - ideal).abs();
                    if best.is_none_or(|b| cost < b.0) {
                        best = Some((cost, v));
                    }
                }
                v = mm(v + 0.1);
            }
            let Some((_, at)) = best else { continue };
            let next = frame.axes[1 - dir]
                .iter()
                .filter(|x| (x.at - line).abs() > 0.5 && x.meets(at))
                .map(|x| x.at)
                .filter(|v| {
                    let [a, b] = [point(at, line), point(at, *v)];
                    covered(ground, a, b) && !over_void(ground, a, b)
                })
                .min_by(|a, b| (a - line).abs().total_cmp(&(b - line).abs()));
            let other = next.unwrap_or(line);
            let reach = vec![(line.min(other), line.max(other))];
            frame.axes[dir].push(Axis { at, reach });
            frame.axes[dir].sort_by(|a, b| a.at.total_cmp(&b.at));
            frame.posts = self.posts(&frame.axes);
            return true;
        }
        false
    }

    /// The wings of the ground storey, the longest first. Where two cross, the longer one keeps
    /// the joint.
    fn wings(&self) -> Vec<Wing> {
        let Some(ground) = self.block.levels.first() else {
            return Vec::new();
        };
        let outer = ground.walls.iter().filter(|w| w.inward.is_some());
        let marks: Vec<P> = outer.flat_map(|w| [w.a, w.b]).collect();
        // The middle of a cell may be a wall, which no room covers.
        let mut found = rectangles(marks.iter(), |p| {
            [[0.0, 0.0], [0.4, 0.3], [-0.3, -0.4]]
                .iter()
                .any(|d| ground.covers([p[0] + d[0], p[1] + d[1]]))
        });
        // A sliver beside a step of the facade is no wing.
        let sliver = |low: P, high: P| (high[0] - low[0]).min(high[1] - low[1]) < 3.0;
        found.retain(|(low, high)| !sliver(*low, *high));
        if found.is_empty() {
            found.push(ground.bounds());
        }
        let single = found.len() == 1;
        if self.turned {
            found.reverse();
        }
        let mut wings: Vec<Wing> = Vec::new();
        for (mut low, mut high) in found {
            let tall = high[1] - low[1] > high[0] - low[0];
            let along = usize::from(tall != (single && self.turned));
            let mut ends = [None; 2];
            for (i, w) in wings.iter().enumerate() {
                for a in [along, 1 - along] {
                    let o = 1 - a;
                    let across = w.low[o] < low[o] + 0.5 && w.high[o] > high[o] - 0.5;
                    let meets = w.low[a] < high[a] + 0.5 && w.high[a] > low[a] - 0.5;
                    if !across || !meets {
                        continue;
                    }
                    if w.high[a] < high[a] - 0.5 && w.low[a] < low[a] + 0.5 {
                        low[a] = w.high[a];
                        ends[0] = (a == along && w.along != along).then_some(i);
                    } else if w.low[a] > low[a] + 0.5 && w.high[a] > high[a] - 0.5 {
                        high[a] = w.low[a];
                        ends[1] = (a == along && w.along != along).then_some(i);
                    }
                    break;
                }
            }
            if sliver(low, high) {
                continue;
            }
            wings.push(Wing {
                low,
                high,
                along,
                rows: Vec::new(),
                joins: ends,
                ends: [low[along], high[along]],
            });
        }
        wings
    }

    /// The walls that run in the direction `dir` between `low` and `high`, line by line.
    fn runs(&self, dir: usize, low: P, high: P) -> Vec<Run> {
        struct Piece<'a> {
            v: f64,
            kind: usize,
            from: f64,
            to: f64,
            wall: &'a Seg,
        }
        let o = 1 - dir;
        let mut pieces: Vec<Piece<'_>> = Vec::new();
        for (kind, level) in self.kinds.iter().enumerate() {
            for wall in &level.walls {
                let v = f64::midpoint(wall.a[o], wall.b[o]);
                let from = wall.a[dir].min(wall.b[dir]).max(low[dir] - 0.5);
                let to = wall.a[dir].max(wall.b[dir]).min(high[dir] + 0.5);
                if wall.dir()[o].abs() < 0.05
                    && to - from > 0.3
                    && v > low[o] - 0.6
                    && v < high[o] + 0.6
                {
                    pieces.push(Piece {
                        v,
                        kind,
                        from,
                        to,
                        wall,
                    });
                }
            }
        }
        pieces.sort_by(|a, b| a.v.total_cmp(&b.v));
        let mut groups: Vec<Vec<Piece<'_>>> = Vec::new();
        for p in pieces {
            match groups.last_mut() {
                Some(g) if g.first().is_some_and(|f| p.v - f.v < SAME_LINE) => g.push(p),
                _ => groups.push(vec![p]),
            }
        }
        groups
            .iter()
            .filter_map(|g| {
                let most = |of: &dyn Fn(&Piece<'_>) -> f64| {
                    (0..self.kinds.len())
                        .map(|k| g.iter().filter(|p| p.kind == k).map(of).sum::<f64>())
                        .fold(0.0, f64::max)
                };
                let length = most(&|p| p.to - p.from);
                let outer = most(&|p| {
                    if p.wall.inward.is_some() {
                        p.to - p.from
                    } else {
                        0.0
                    }
                });
                let corridor =
                    most(&|p| self.corridor(self.kinds[p.kind], p.wall, dir, p.from, p.to));
                let longest = g
                    .iter()
                    .filter(|p| p.wall.inward.is_some() == (outer > length / 2.0))
                    .max_by(|a, b| (a.to - a.from).total_cmp(&(b.to - b.from)))?;
                let w = longest.wall;
                let at = match w.inward {
                    // Flush with the inner face, or with the outer one of a thin wall.
                    Some(inward) => {
                        let half = self.sizes.short[0] / 2.0;
                        let deep = (w.thickness - half).max(half);
                        longest.v + inward[o] * (deep - w.thickness / 2.0)
                    }
                    None => longest.v,
                };
                Some(Run {
                    at: mm(at),
                    length,
                    corridor,
                    facade: joined(
                        g.iter()
                            .filter(|p| p.wall.inward.is_some())
                            .map(|p| (p.from, p.to))
                            .collect(),
                        1.0,
                    ),
                })
            })
            .collect()
    }

    /// How much of the wall between `from` and `to` is beside a corridor.
    fn corridor(&self, level: &Level, w: &Seg, dir: usize, from: f64, to: f64) -> f64 {
        let halls: Vec<_> = level
            .rooms
            .iter()
            .filter(|r| r.use_ == Use::Corridor)
            .collect();
        let mut found = 0.0;
        let mut t = from + 0.25;
        while t < to && !halls.is_empty() {
            let hit = [-1.0, 1.0].iter().any(|s| {
                let mut p = [t; 2];
                p[1 - dir] = w.a[1 - dir] + s * (w.thickness / 2.0 + 0.3);
                halls.iter().any(|r| r.contains(p))
            });
            found += if hit { 0.5 } else { 0.0 };
            t += 0.5;
        }
        found
    }

    /// Lets wing `i` begin and end at its gables, or at a row of the wing it joins, which goes on
    /// across it.
    fn ends(&self, wings: &mut [Wing], i: usize) {
        let Wing {
            low, high, along, ..
        } = wings[i];
        let across = 1 - along;
        for end in 0..2 {
            let Some(other) = wings[i].joins[end] else {
                let edge = [low, high][end][along];
                let gable = self.runs(across, low, high);
                let near = gable
                    .iter()
                    .filter(|r| (r.at - edge).abs() < 0.6)
                    .max_by(|a, b| a.length.total_cmp(&b.length));
                wings[i].ends[end] = near.map_or(edge, |r| r.at);
                continue;
            };
            let edge = [low, high][end][along];
            let nearest = |corridor: bool| {
                wings[other]
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.corridor || !corridor)
                    .min_by(|a, b| (a.1.at - edge).abs().total_cmp(&(b.1.at - edge).abs()))
                    .map(|(k, _)| k)
            };
            let Some(k) = nearest(true).or_else(|| nearest(false)) else {
                continue;
            };
            let row = &mut wings[other].rows[k];
            row.reach.push((low[across], high[across]));
            row.reach = joined(std::mem::take(&mut row.reach), 0.4);
            wings[i].ends[end] = row.at;
        }
    }

    /// Finds the rows of wing `i`: its facades and corridor walls, and one more on the best wall
    /// line wherever two of them are too far apart.
    fn rows(&self, wings: &mut [Wing], i: usize) {
        let Wing {
            low, high, along, ..
        } = wings[i];
        let across = 1 - along;
        let length = high[along] - low[along];
        let runs = self.runs(along, low, high);
        self.ends(wings, i);
        let whole = vec![(wings[i].ends[0], wings[i].ends[1])];
        let edge = |v: f64| {
            runs.iter()
                .filter(|r| (r.at - v).abs() < 0.6)
                .max_by(|a, b| a.length.total_cmp(&b.length))
        };
        let outer = [low, high].map(|p| edge(p[across]).map(|r| r.at));
        let mut rows: Vec<Row> = Vec::new();
        for r in &runs {
            let facade = outer.contains(&Some(r.at));
            let corridor = r.corridor > 0.35 * length;
            let inner = r.at > low[across] + 1.0 && r.at < high[across] - 1.0;
            if facade || corridor && inner {
                // A facade ends where another wing begins.
                let reach = if facade && !r.facade.is_empty() {
                    r.facade.clone()
                } else {
                    whole.clone()
                };
                rows.push(Row {
                    at: r.at,
                    reach,
                    corridor,
                });
            }
        }
        // The axis that is there already, for the columns that stand on it.
        let there = |at: f64| {
            let near = self.grid[across].iter().map(|x| x.at);
            near.into_iter().find(|v| (v - at).abs() < SAME_LINE)
        };
        for row in &mut rows {
            row.at = there(row.at).unwrap_or(row.at);
        }
        let widest = self.spec.span[2];
        let mut k = 0;
        while k + 1 < rows.len() {
            let (a, b) = (rows[k].at, rows[k + 1].at);
            k += 1;
            // A single bay from facade to facade may be as wide as the last one of an axis.
            let single = rows.len() == 2 && b - a <= self.spec.last;
            if b - a <= widest || single {
                continue;
            }
            let gables: Vec<f64> = (0..2)
                .filter(|e| wings[i].joins[*e].is_none())
                .map(|e| wings[i].ends[e])
                .collect();
            let score = |r: &Run| {
                let open = gables.iter().filter(|v| {
                    let mut p = [**v; 2];
                    p[across] = r.at;
                    self.stand(p).is_none()
                });
                let wide = (r.at - a).max(b - r.at);
                let over = if wide > widest {
                    1.0 + wide - widest
                } else {
                    0.0
                };
                #[allow(clippy::cast_precision_loss, reason = "two at most")]
                let open = open.count() as f64 / 2.0;
                let there = if there(r.at).is_some() { 5.0 } else { 0.0 };
                there + r.length / length
                    - (r.at - f64::midpoint(a, b)).abs() / (b - a)
                    - over
                    - open
            };
            let best = runs
                .iter()
                .filter(|r| r.at > a + 1.5 && r.at < b - 1.5)
                .max_by(|a, b| score(a).total_cmp(&score(b)));
            // Without a wall a hall can still take columns, half way.
            let at = best.map_or_else(|| mm(f64::midpoint(a, b)), |r| r.at);
            rows.insert(
                k,
                Row {
                    at,
                    reach: whole.clone(),
                    corridor: false,
                },
            );
            if b - a <= 2.0 * widest {
                k += 1;
            }
        }
        wings[i].rows = rows;
    }

    /// Where lines across a wing may run.
    fn places(&self, wings: &[Wing], wing: &Wing) -> Places {
        let [first, last] = wing.ends;
        let beside: Vec<f64> = wings
            .iter()
            .filter(|w| w.along != wing.along)
            .flat_map(|w| w.rows.iter().map(|r| r.at))
            .filter(|v| *v > first - 0.5 && *v < last + 0.5)
            .collect();
        let walls = self.runs(1 - wing.along, wing.low, wing.high);
        let mut at: Vec<f64> = walls
            .iter()
            .map(|r| r.at)
            .chain(beside.iter().copied())
            .collect();
        let mut v = first;
        while v < last && at.len() < 2000 {
            at.push(mm(v));
            v += 0.2;
        }
        let there = &self.grid[wing.along];
        let across = [wing.low, wing.high].map(|p| p[1 - wing.along]);
        let there = there.iter().filter(|x| x.crosses(across)).map(|x| x.at);
        let there: Vec<f64> = there.collect();
        at.extend(&there);
        at.retain(|v| *v > first + 1.0 && *v < last - 1.0);
        // Closer than this the two would be one axis.
        let next = |v: f64| beside.iter().any(|b| (0.01..0.5).contains(&(b - v).abs()));
        at.retain(|v| !next(*v));
        at.extend([first, last]);
        at.sort_by(f64::total_cmp);
        at.dedup();
        Places {
            at,
            beside,
            walls,
            there,
        }
    }

    /// Where each row of a wing is held up at one of its ends: by the first column on the rows of
    /// the wing it joins there.
    fn outside(&self, wings: &[Wing], wing: &Wing, end: usize) -> Vec<f64> {
        let v = wing.ends[end];
        let sign = if end == 0 { -1.0 } else { 1.0 };
        let other = wing.joins[end].map(|i| &wings[i]);
        let more = other.iter().flat_map(|w| &w.rows).map(|o| o.at);
        let mut more: Vec<f64> = more.filter(|o| (o - v) * sign > -0.01).collect();
        more.sort_by(|a, b| (a * sign).total_cmp(&(b * sign)));
        let held = |r: &Row| {
            let stands = |v: &&f64| {
                let mut p = [**v; 2];
                p[1 - wing.along] = r.at;
                self.stand(p).is_some()
            };
            more.iter().find(stands).copied().unwrap_or(v)
        };
        wing.rows.iter().map(held).collect()
    }

    /// What a line at `v` costs apart from its columns.
    fn extra(&self, wing: &Wing, places: &Places, v: f64) -> f64 {
        let width = wing.high[1 - wing.along] - wing.low[1 - wing.along];
        // Beams run best over a wall, and never over a stair.
        let wall = places
            .walls
            .iter()
            .filter(|r| (r.at - v).abs() < 0.12)
            .map(|r| r.length);
        let mut own = -1.5 * (wall.fold(0.0, f64::max) / width).min(1.0);
        own += 3.0 * self.over_stairs(wing, v);
        if places.there.contains(&v) {
            own -= 20.0;
        } else if !places.there.is_empty() {
            own += 15.0;
        }
        for b in &places.beside {
            let apart = (b - v).abs();
            own += if apart < 0.01 {
                -2.0
            } else if apart < 1.5 {
                4.0
            } else {
                0.0
            };
        }
        own
    }

    /// The lines across wing `i`: from one end to the other in bays, where most of the rows get a
    /// column that hides.
    fn lines(&self, wings: &[Wing], i: usize) -> Vec<f64> {
        /// How many ways to each place are kept: the cheapest one may leave a row held up badly.
        const KEPT: usize = 8;
        /// A way to a place, and where each row was last held up.
        struct Way {
            cost: f64,
            from: (usize, usize),
            held: Vec<f64>,
        }
        let wing = &wings[i];
        let [first, last] = wing.ends;
        let widest = self.spec.span[2];
        if last - first < 1.0 {
            return Vec::new();
        }
        let places = self.places(wings, wing);
        let at = &places.at;
        let stops = self.outside(wings, wing, 1);
        let mut ways: Vec<Vec<Way>> = Vec::new();
        for (j, &v) in at.iter().enumerate() {
            let here: Vec<Option<f64>> = wing
                .rows
                .iter()
                .map(|r| {
                    let mut p = [v; 2];
                    p[1 - wing.along] = r.at;
                    self.stand(p).map(|p| p.cost)
                })
                .collect();
            let reached = |r: &Row, v: f64| r.reach.iter().any(|s| v > s.0 - 0.3 && v < s.1 + 0.3);
            let own = here
                .iter()
                .zip(&wing.rows)
                .filter(|(_, r)| reached(r, v))
                .map(|(c, r)| c.unwrap_or(if r.corridor { 3.0 } else { 4.0 }))
                .sum::<f64>()
                + self.extra(wing, &places, v);
            if j == 0 {
                ways.push(vec![Way {
                    cost: 0.0,
                    from: (0, 0),
                    held: self.outside(wings, wing, 0),
                }]);
                continue;
            }
            let end = j + 1 == at.len();
            let wide = |span: f64| {
                if span > widest + 0.005 {
                    30.0 + 10.0 * (span - widest)
                } else {
                    0.0
                }
            };
            let mut found: Vec<Way> = Vec::new();
            for (k, from) in ways.iter().enumerate() {
                if v - at[k] > 1.5 * widest && k + 1 < j {
                    continue;
                }
                for (n, w) in from.iter().enumerate() {
                    let mut cost = w.cost + self.spec.bay(v - at[k]) + if end { 0.0 } else { own };
                    let mut held = w.held.clone();
                    for (((r, h), c), past) in
                        wing.rows.iter().zip(&mut held).zip(&here).zip(&stops)
                    {
                        // Paid for as it grows, or a way that ends badly looks cheap; from where
                        // the row begins, and to where it ends.
                        for s in r.reach.iter().filter(|s| s.1 > at[k] && s.0 < v) {
                            let begin = if s.0 < first + 0.6 { *h } else { h.max(s.0) };
                            let stop = if s.1 > last - 0.6 { f64::INFINITY } else { s.1 };
                            let to = if end { *past } else { v };
                            cost += wide(to.min(stop) - begin) - wide(at[k] - begin);
                        }
                        if c.is_some() || !reached(r, v) {
                            *h = v;
                        }
                    }
                    let from = (k, n);
                    found.push(Way { cost, from, held });
                }
            }
            found.sort_by(|a, b| a.cost.total_cmp(&b.cost));
            let mut kept: Vec<Way> = Vec::new();
            for way in found {
                if kept.len() < KEPT && kept.iter().all(|w| w.held != way.held) {
                    kept.push(way);
                }
            }
            ways.push(kept);
        }
        let mut out = Vec::new();
        let (mut k, mut n) = (at.len() - 1, 0);
        loop {
            // A joined end is a row of the other wing already.
            let end = usize::from(k > 0);
            if !((k == 0 || k + 1 == at.len()) && wing.joins[end].is_some()) {
                out.push(at[k]);
            }
            if k == 0 {
                break;
            }
            (k, n) = ways[k][n].from;
        }
        out
    }

    /// The share of the storeys on which the line across the wing at `v` runs over a stair or an
    /// elevator.
    fn over_stairs(&self, wing: &Wing, v: f64) -> f64 {
        let hit = self
            .kinds
            .iter()
            .filter(|level| {
                let mut from = wing.low;
                let mut to = wing.high;
                from[wing.along] = v;
                to[wing.along] = v;
                over_void(level, from, to)
            })
            .count();
        #[allow(clippy::cast_precision_loss, reason = "a storey count")]
        {
            hit as f64 / self.kinds.len().max(1) as f64
        }
    }

    /// The best place for a column at the crossing `cross`: in the wall that is there, moved
    /// along it by no more than the axes still go through the column, or turned into the wall
    /// that crosses.
    fn stand(&self, cross: P) -> Option<Place> {
        #[allow(clippy::cast_possible_truncation, reason = "millimeters of a building")]
        let [x, y] = cross.map(|v| (v * 1000.0).round() as i64);
        if let Some(found) = self.known.borrow().get(&(x, y)) {
            return *found;
        }
        let (along, inner) = self.wall_at(cross);
        let [long, short] = self.sizes.of(false, inner);
        let most = self.sizes.of(true, inner)[0] / 2.0 - 0.02;
        // No column is moved so far that walls farther away matter.
        let near: Vec<Vec<&Seg>> = self
            .kinds
            .iter()
            .map(|l| {
                let near = |w: &&Seg| dist(w.nearest(cross), cross) < 3.0;
                l.walls.iter().filter(near).collect()
            })
            .collect();
        let mut best: Option<Place> = None;
        for dir in [along, 1 - along] {
            let mut half = [short / 2.0; 2];
            half[dir] = long / 2.0;
            let mut step = 0.0;
            while step <= most {
                for sign in [1.0, -1.0] {
                    let mut at = cross;
                    at[dir] = mm(at[dir] + sign * step);
                    let extra = 0.3 * step + if dir == along { 0.0 } else { 0.15 };
                    if best.is_some_and(|b| b.cost <= extra) {
                        continue;
                    }
                    if let Some(cost) = self.fits(at, half, &near)
                        && best.is_none_or(|b| cost + extra < b.cost)
                    {
                        best = Some(Place {
                            at,
                            along_y: dir == 1,
                            inner,
                            cost: cost + extra,
                        });
                    }
                }
                step += 0.05;
            }
        }
        // What stands there already is the best place.
        if self.standing.iter().any(|s| dist(s.at, cross) < 0.5) {
            let cost = best.map_or(0.5, |b| b.cost) - 1.5;
            best = Some(best.map_or(
                Place {
                    at: cross,
                    along_y: false,
                    inner,
                    cost,
                },
                |b| Place { cost, ..b },
            ));
        }
        self.known.borrow_mut().insert((x, y), best);
        best
    }

    /// The direction of the thickest wall at `p`, and whether no facade is there.
    fn wall_at(&self, p: P) -> (usize, bool) {
        let walls: Vec<&Seg> = self
            .kinds
            .iter()
            .flat_map(|l| &l.walls)
            .filter(|w| within(w, p))
            .collect();
        let along = walls
            .iter()
            .max_by(|a, b| {
                let key = |w: &Seg| w.thickness + if w.length() > 3.0 { 0.05 } else { 0.0 };
                key(a).total_cmp(&key(b))
            })
            .map_or(0, |w| usize::from(w.dir()[1].abs() > 0.7));
        (along, !walls.iter().any(|w| w.inward.is_some()))
    }

    /// How well a column of the half sizes `half` hides at `at`, over the storeys it goes through;
    /// `None` when it is in the way on one of them.
    fn fits(&self, at: P, half: P, near: &[Vec<&Seg>]) -> Option<f64> {
        let mut cost = 0.0;
        let mut count = 0.0;
        for (k, (level, walls)) in self.kinds.iter().zip(near).enumerate() {
            if !level.covers(at) {
                break;
            }
            cost += clear(level, walls, k == 0, at, half)?;
            count += 1.0;
        }
        (count > 0.0).then(|| cost / count)
    }

    /// The highest storey a column at `at` reaches.
    fn top(&self, at: P) -> usize {
        let there = self.block.levels.iter().take_while(|l| l.covers(at));
        there.count().saturating_sub(1)
    }

    /// The columns that stand and a new one at every other crossing where one may.
    fn posts(&self, axes: &[Vec<Axis>; 2]) -> Vec<Post> {
        let mut posts: Vec<Post> = self
            .standing
            .iter()
            .enumerate()
            .map(|(n, s)| Post {
                at: s.at,
                cross: s.at,
                axis: [0, 1].map(|a| {
                    axes[a]
                        .iter()
                        .position(|x| (x.at - s.at[a]).abs() < SAME_LINE && x.meets(s.at[1 - a]))
                }),
                along_y: false,
                top: s.top,
                area: 0.0,
                inner: self.wall_at(s.at).1,
                stands: Some(n),
            })
            .collect();
        for post in &mut posts {
            for (a, list) in axes.iter().enumerate() {
                if let Some(i) = post.axis[a] {
                    post.cross[a] = list[i].at;
                }
            }
        }
        let had = posts.len();
        let known = |a: usize, x: &Axis| {
            let mut there = self.grid[a].iter();
            self.bare && there.any(|g| (g.at - x.at).abs() < SAME_LINE)
        };
        for (i, x) in axes[0].iter().enumerate() {
            for (j, y) in axes[1].iter().enumerate() {
                let cross = [x.at, y.at];
                if !x.meets(cross[1])
                    || !y.meets(cross[0])
                    || known(0, x) && known(1, y)
                    || posts
                        .iter()
                        .take(had)
                        .any(|p| dist(p.at, cross) < SAME_COLUMN)
                {
                    continue;
                }
                // Two axes that run close by share a column.
                let taken = |at: P| posts.iter().skip(had).any(|p| dist(p.at, at) < 0.9);
                if let Some(place) = self.stand(cross).filter(|p| !taken(p.at)) {
                    posts.push(Post {
                        at: place.at,
                        cross,
                        axis: [Some(i), Some(j)],
                        along_y: place.along_y,
                        top: self.top(place.at),
                        area: 0.0,
                        inner: place.inner,
                        stands: None,
                    });
                }
            }
        }
        posts
    }
}

/// How well a column hides on one storey, whose walls close by are `walls`; `None` when it is in
/// the way.
fn clear(level: &Level, walls: &[&Seg], ground: bool, at: P, half: P) -> Option<f64> {
    let mut touched: Vec<&Seg> = Vec::new();
    let mut cost = 0.35;
    let long = usize::from(half[1] > half[0]);
    for &w in walls {
        let d = w.dir().map(f64::abs);
        let (along, side) = beside(w, at);
        let length = d[0] * half[0] + d[1] * half[1];
        let depth = d[1] * half[0] + d[0] * half[1];
        let side = side.abs();
        if side > w.thickness / 2.0 + depth + 1.1 {
            continue;
        }
        for h in &w.holes {
            let (gap, reach) = if h.window {
                (0.02, 0.6)
            } else {
                (0.05, (h.to - h.from).min(1.0))
            };
            if along + length > h.from - gap
                && along - length < h.to + gap
                && side < w.thickness / 2.0 + depth + reach - 0.01
            {
                return None;
            }
        }
        if side < w.thickness / 2.0 + depth - 0.002
            && along > -length - 0.15
            && along < w.length() + length + 0.15
        {
            touched.push(w);
            // Hidden where another wall comes in.
            if d[long] < 0.1 && side < depth {
                cost = 0.0;
            }
        }
        // The insulation outside of the columns goes on.
        if let Some(inward) = w.inward
            && side < 0.6
            && along > 0.0
            && along < w.length()
        {
            let q = w.nearest(at);
            let inside = (at[0] - q[0]) * inward[0] + (at[1] - q[1]) * inward[1];
            let short = half[0].min(half[1]);
            let left = w.thickness / 2.0 + inside - depth;
            if left < (w.thickness - 2.0 * short).max(0.0) - 0.01 {
                cost += 0.1;
            }
        }
    }
    let steps = half.map(|h| (h / 0.05).ceil().max(1.0));
    let (mut out, mut all) = (0.0, 0.0);
    let mut x = -steps[0];
    while x <= steps[0] {
        let mut y = -steps[1];
        while y <= steps[1] {
            let p = [
                at[0] + (half[0] - 0.005) * x / steps[0],
                at[1] + (half[1] - 0.005) * y / steps[1],
            ];
            all += 1.0;
            y += 1.0;
            // Not in the walls either: the corner of a shaft may reach into them.
            if level.voids.iter().any(|v| inside(&v.1, p)) {
                return None;
            }
            if touched.iter().any(|w| within(w, p)) {
                continue;
            }
            out += 1.0;
            if level.rooms.is_empty() {
                continue;
            }
            let room = level.rooms.iter().find(|r| r.contains(p))?;
            let hall = matches!(
                room.use_,
                Use::Shop | Use::Lobby | Use::Hall | Use::Waiting | Use::MultiPurpose
            ) && ground
                && !(room.use_ == Use::Hall && room.unit.is_some());
            if !hall && level.wall_gap(p) > PROUD + 0.002 {
                return None;
            }
        }
        x += 1.0;
    }
    // Not through a sanitary object or its pipes.
    if level
        .fixtures
        .iter()
        .any(|f| (0..2).all(|a| (f[a] - at[a]).abs() < half[a] + 0.05))
    {
        return None;
    }
    Some(cost + out / all + if touched.is_empty() { 1.0 } else { 0.0 })
}

/// Whether the straight way between two points runs over a stair or an elevator.
pub(super) fn over_void(level: &Level, a: P, b: P) -> bool {
    let n = (dist(a, b) / 0.25).ceil().max(1.0);
    let mut t = 1.0;
    while t < n {
        let p = [a[0] + (b[0] - a[0]) * t / n, a[1] + (b[1] - a[1]) * t / n];
        if level
            .voids
            .iter()
            .any(|(u, outline)| matches!(u, Use::Stair | Use::Elevator) && inside(outline, p))
        {
            return true;
        }
        t += 1.0;
    }
    false
}

/// Whether the storey reaches all the way from `a` to `b`: no beam crosses a court.
fn covered(level: &Level, a: P, b: P) -> bool {
    let n = (dist(a, b) / 0.5).ceil().max(1.0);
    let mut t = 1.0;
    while t < n {
        if !level.covers([a[0] + (b[0] - a[0]) * t / n, a[1] + (b[1] - a[1]) * t / n]) {
            return false;
        }
        t += 1.0;
    }
    true
}

/// A piece of an axis between two points that hold it up.
pub(super) struct Span {
    pub from: P,
    pub to: P,
    /// Whether it is the last one of its axis.
    pub last: bool,
}

impl Span {
    pub fn limit(&self, spec: &Spec) -> f64 {
        if self.last { spec.last } else { spec.span[2] }
    }

    fn excess(&self, spec: &Spec) -> f64 {
        (dist(self.from, self.to) - self.limit(spec) - 0.01).max(0.0)
    }
}

impl Frame {
    /// Takes out the axes no column is on and lets the others end at their last columns.
    fn trim(&mut self) {
        for a in 0..2 {
            let on = |i: usize| {
                self.posts
                    .iter()
                    .filter(move |p| p.axis[a] == Some(i))
                    .map(move |p| p.cross[1 - a])
            };
            let mut kept = Vec::new();
            let mut numbers = Vec::new();
            for (i, axis) in self.axes[a].iter().enumerate() {
                let reach: Vec<(f64, f64)> = axis
                    .reach
                    .iter()
                    .enumerate()
                    .filter_map(|(k, _)| {
                        let here = || on(i).filter(|v| axis.stretch(*v) == Some(k));
                        let low = here().reduce(f64::min)?;
                        Some((low, here().reduce(f64::max)?))
                    })
                    .collect();
                numbers.push((!reach.is_empty()).then_some(kept.len()));
                if !reach.is_empty() {
                    kept.push(Axis { at: axis.at, reach });
                }
            }
            self.axes[a] = kept;
            for p in &mut self.posts {
                p.axis[a] = p.axis[a].and_then(|i| numbers[i]);
            }
        }
    }

    /// The columns of an axis on storey `k`, in order.
    fn on(&self, a: usize, i: usize, k: usize) -> Vec<f64> {
        let mut on: Vec<f64> = self
            .posts
            .iter()
            .filter(|p| p.axis[a] == Some(i) && p.top >= k)
            .map(|p| p.cross[1 - a])
            .collect();
        on.sort_by(f64::total_cmp);
        on
    }

    /// The columns before and after `v` on the stretch of the axis there.
    fn around(&self, a: usize, i: usize, k: usize, v: f64) -> [Option<f64>; 2] {
        let axis = &self.axes[a][i];
        let Some(stretch) = axis.stretch(v) else {
            return [None; 2];
        };
        let on = self.on(a, i, k);
        let here = |p: &&f64| axis.stretch(**p) == Some(stretch);
        [
            on.iter()
                .filter(here)
                .rev()
                .find(|p| **p < v - 0.01)
                .copied(),
            on.iter().filter(here).find(|p| **p > v + 0.01).copied(),
        ]
    }

    /// The beams of storey `k`: along each axis from column to column, or to the beam of another
    /// axis that has columns closer by where a door or window leaves no place for one.
    pub(super) fn spans(&self, level: &Level, k: usize) -> Vec<Span> {
        let gap = |n: [Option<f64>; 2]| match n {
            [Some(a), Some(b)] => b - a,
            _ => f64::INFINITY,
        };
        let mut out = Vec::new();
        for a in [1, 0] {
            for (i, axis) in self.axes[a].iter().enumerate() {
                let mut held = self.on(a, i, k);
                for (j, other) in self.axes[1 - a].iter().enumerate() {
                    if held.iter().any(|v| (v - other.at).abs() < 0.01)
                        || !axis.meets(other.at)
                        || !other.meets(axis.at)
                    {
                        continue;
                    }
                    let carrier = gap(self.around(1 - a, j, k, axis.at));
                    if carrier < gap(self.around(a, i, k, other.at)) {
                        held.push(other.at);
                    }
                }
                held.sort_by(f64::total_cmp);
                for pair in held.windows(2) {
                    let [from, to] = [pair[0], pair[1]].map(|v| {
                        let mut p = [axis.at; 2];
                        p[1 - a] = v;
                        p
                    });
                    if pair[1] - pair[0] > 0.6
                        && axis.stretch(pair[0]) == axis.stretch(pair[1])
                        && covered(level, from, to)
                    {
                        let stretch = axis.stretch(pair[0]);
                        let mut here = held.iter().filter(|v| axis.stretch(**v) == stretch);
                        let last =
                            here.next() == Some(&pair[0]) || here.next_back() == Some(&pair[1]);
                        out.push(Span { from, to, last });
                    }
                }
            }
        }
        out
    }

    /// Gives each new column the floor it carries.
    fn load(&mut self, levels: &[Level]) {
        if levels.is_empty() {
            return;
        }
        let area: Vec<f64> = self
            .posts
            .iter()
            .map(|p| {
                let half = |a: usize| {
                    // Along the other axis, on which the neighbours to this side are.
                    let v = p.cross[a];
                    let [before, after] =
                        p.axis[1 - a].map_or([None; 2], |i| self.around(1 - a, i, 0, v));
                    let width = before.map_or(0.0, |b| v - b) + after.map_or(0.0, |b| b - v);
                    (width / 2.0).clamp(1.0, 8.0)
                };
                half(0) * half(1)
            })
            .collect();
        for (p, area) in self.posts.iter_mut().zip(area) {
            p.area = area;
        }
    }
}

fn add(axes: &mut Vec<Axis>, at: f64, reach: Vec<(f64, f64)>) {
    let near = axes.iter_mut().find(|x| {
        let apart = (x.at - at).abs();
        apart < 0.02
            || apart < SAME_LINE
                && reach
                    .iter()
                    .any(|r| x.reach.iter().any(|s| r.0 < s.1 + 0.5 && r.1 > s.0 - 0.5))
    });
    if let Some(x) = near {
        x.reach.extend(reach);
        x.reach = joined(std::mem::take(&mut x.reach), 0.4);
    } else {
        axes.push(Axis { at, reach });
    }
}
