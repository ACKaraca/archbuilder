//! Walking through a storey: the shortest path between two points around walls, columns, stairs
//! and furniture with a clear width, the way from every room to the nearest exit, and what is in
//! the way of a person in a wheelchair. Everything is found on a grid laid over the storey
//! ([`Ground`]) and nothing of it is stored; an annotation keeps only the ends of its path.
//!
//! The results are a help for the designer and never a statement of compliance.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::{Arc, Mutex};

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::cleanup::{Deps, Store, cached};
use crate::family::loaded::{self, Component};
use crate::floor::Boundary;
use crate::insert::{self, Insert, Kind};
use crate::pick::segment_distance;
use crate::stair::Placed;
use crate::wall::Wall;
use crate::{elevator, room, spatial, topo, types};

type P = [f64; 2];

/// The clear width of a path when none is given, in meters.
pub const DEFAULT_WIDTH: f64 = 0.6;
/// The range of the clear width of a path, in meters.
pub const WIDTH_RANGE: (f64, f64) = (0.2, 3.0);
/// The distance between two points of the grid on a storey of a usual size, in meters.
const CELL: f64 = 0.1;
/// The most points of one grid; a larger storey gets a coarser one.
const MAX_CELLS: f64 = 1_500_000.0;
/// How far around the building a path may go, in meters.
const AROUND: f64 = 3.0;
/// What hangs higher than this is not in the way, in meters.
const HEAD: f64 = 1.9;
/// What is lower than this is stepped over, in meters.
const STEP_OVER: f64 = 0.1;
/// A storey deeper than this under the project's zero has no doors to the outside, in meters.
const BASEMENT: f64 = -1.5;

/// The points of a storey where one can walk with a clear width.
#[derive(Debug)]
pub struct Ground {
    low: P,
    cell: f64,
    columns: usize,
    rows: usize,
    free: Vec<bool>,
}

/// What stands in the way.
enum Block {
    /// A stretch of a wall: its middle line and half its thickness; its ends are flat.
    Wall(P, P, f64),
    /// The outline of a column, a piece of furniture or a stair.
    Outline(Vec<P>),
}

fn around(points: impl IntoIterator<Item = P>) -> Option<(P, P)> {
    points.into_iter().fold(None, |found, p| {
        let (low, high) = found.unwrap_or((p, p));
        Some((
            [low[0].min(p[0]), low[1].min(p[1])],
            [high[0].max(p[0]), high[1].max(p[1])],
        ))
    })
}

fn apart(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Block {
    fn bounds(&self) -> Option<(P, P)> {
        match self {
            Self::Wall(a, b, half) => around([*a, *b])
                .map(|(l, h)| ([l[0] - half, l[1] - half], [h[0] + half, h[1] + half])),
            Self::Outline(points) => around(points.iter().copied()),
        }
    }

    /// The distance of `p` from it; 0 inside.
    fn distance(&self, p: P) -> f64 {
        match self {
            Self::Wall(a, b, half) => {
                let length = apart(*a, *b).max(1.0e-9);
                let u = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
                let d = [p[0] - a[0], p[1] - a[1]];
                let along = d[0] * u[0] + d[1] * u[1];
                let across = (d[0] * u[1] - d[1] * u[0]).abs();
                (-along)
                    .max(along - length)
                    .max(0.0)
                    .hypot((across - half).max(0.0))
            }
            Self::Outline(points) => {
                if points.len() > 2 && topo::contains(points, p) {
                    return 0.0;
                }
                let next = points.iter().cycle().skip(1);
                points
                    .iter()
                    .zip(next)
                    .map(|(a, b)| segment_distance(*a, *b, p))
                    .fold(f64::INFINITY, f64::min)
            }
        }
    }
}

/// Whether one walks through the item: a door, or an opening from the floor up.
pub(crate) fn passes(item: &Insert) -> bool {
    match item.kind {
        Kind::Door => true,
        Kind::Opening => item.sill < 0.3 && item.height > HEAD,
        Kind::Window => false,
    }
}

/// The stretches of `wall` between its doors, as straight pieces.
fn wall_blocks(wall: &Wall, items: &[Insert], out: &mut Vec<Block>) {
    if wall.base_offset > HEAD || wall.base_offset + wall.height < STEP_OVER {
        return;
    }
    let length = wall.length();
    let mut gaps: Vec<(f64, f64)> = items
        .iter()
        .filter(|i| passes(i))
        .map(|i| (i.distance - i.width / 2.0, i.distance + i.width / 2.0))
        .collect();
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
    gaps.push((length, length));
    let mut from = 0.0;
    for (start, end) in gaps {
        let run = start.min(length) - from;
        if run > 1.0e-6 {
            // An arc is followed in short pieces, a straight wall in one.
            let pieces = if wall.is_arc() {
                (run / 0.25).ceil().max(1.0)
            } else {
                1.0
            };
            let mut k = 0.0;
            while k < pieces {
                let at = |k: f64| wall.point_at(from + run * k / pieces);
                out.push(Block::Wall(at(k), at(k + 1.0), wall.thickness / 2.0));
                k += 1.0;
            }
        }
        from = from.max(end);
    }
}

/// The components on the storey that are in the way of a person: not a lamp, not a rug.
fn furniture(snapshot: &Snapshot, storey: ObjectId, out: &mut Vec<Block>) {
    for object in spatial::children(snapshot, types::COMPONENT, storey) {
        let Some(component) = Component::of(&object) else {
            continue;
        };
        if let Some((corners, (low, high))) = loaded::standing(snapshot, &component)
            && low < HEAD
            && high > STEP_OVER
        {
            out.push(Block::Outline(corners));
        }
    }
}

/// The stairs that start on or arrive at the storey, with whether they arrive.
pub(crate) fn stairs(snapshot: &Snapshot, storey: ObjectId) -> Vec<(Placed, bool)> {
    let level = spatial::get(snapshot, storey)
        .and_then(|s| spatial::level_of(snapshot, &s))
        .map(|l| l.id);
    spatial::objects(snapshot, types::STAIR)
        .iter()
        .filter_map(|o| {
            let placed = Placed::of(snapshot, o)?;
            let arrives = placed.top_level.is_some() && placed.top_level == level;
            (arrives || o.header.owner == Some(storey)).then_some((placed, arrives))
        })
        .collect()
}

fn blocks(snapshot: &Snapshot, storey: ObjectId) -> Vec<Block> {
    let mut out = Vec::new();
    for object in spatial::walls(snapshot, storey) {
        if let Some(wall) = Wall::of(snapshot, &object) {
            let items: Vec<Insert> = insert::hosted(snapshot, object.id)
                .into_iter()
                .map(|(_, i)| i)
                .collect();
            wall_blocks(&wall, &items, &mut out);
        }
    }
    furniture(snapshot, storey, &mut out);
    for object in spatial::children(snapshot, types::COLUMN, storey) {
        if let Some(body) = crate::structural::body(snapshot, &object) {
            out.extend(body.outlines.into_iter().map(Block::Outline));
        }
    }
    for (placed, arrives) in stairs(snapshot, storey) {
        if let Ok(layout) = &placed.layout {
            out.push(Block::Outline(if arrives {
                layout.opening()
            } else {
                layout.footprint()
            }));
        }
    }
    let level =
        spatial::get(snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    for lift in spatial::objects(snapshot, types::ELEVATOR)
        .iter()
        .filter_map(|o| elevator::derived(snapshot, o))
    {
        let (low, high) = lift.z();
        if (low - level).abs() < 0.1 {
            out.push(Block::Outline(lift.elevator.shaft_outline()));
        } else if low < level && high > level - 0.1 {
            out.push(Block::Outline(lift.opening()));
        }
    }
    out
}

/// What stands on a storey in the way of a vehicle.
pub(crate) struct Standing(Vec<(Block, P, P)>);

impl Standing {
    /// What stands on `storey`.
    pub(crate) fn of(snapshot: &Snapshot, storey: ObjectId) -> Self {
        let blocks = blocks(snapshot, storey);
        Self(
            blocks
                .into_iter()
                .filter_map(|b| b.bounds().map(|(low, high)| (b, low, high)))
                .collect(),
        )
    }

    /// The distance of `p` from the nearest of it; 0 inside, and infinite over 2 m away.
    pub(crate) fn distance(&self, p: P) -> f64 {
        const NEAR: f64 = 2.0;
        let near =
            |low: &P, high: &P| (0..2).all(|k| p[k] > low[k] - NEAR && p[k] < high[k] + NEAR);
        self.0
            .iter()
            .filter(|(_, low, high)| near(low, high))
            .map(|(b, ..)| b.distance(p))
            .fold(f64::INFINITY, f64::min)
    }
}

/// What the walking on a storey depends on.
fn deps(snapshot: &Snapshot) -> Deps {
    [
        types::WALL,
        types::DOOR,
        types::WALL_OPENING,
        types::COLUMN,
        types::SECTION_TYPE,
        types::COMPONENT,
        types::FAMILY_TYPE,
        types::STAIR,
        types::ELEVATOR,
        types::FLOOR,
        types::STOREY,
        types::LEVEL,
    ]
    .iter()
    .flat_map(|key| spatial::objects(snapshot, key))
    .collect()
}

static GROUNDS: Store<Ground> = Mutex::new(Vec::new());

/// Where one can walk on `storey` with the clear width `width`; made again only when something
/// that stands there changed.
#[must_use]
pub fn ground(snapshot: &Snapshot, storey: ObjectId, width: f64) -> Arc<Ground> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a width of at most a few meters in millimeters"
    )]
    let millimeters = (width.clamp(WIDTH_RANGE.0, WIDTH_RANGE.1) * 1000.0).round() as u64;
    cached(&GROUNDS, storey, millimeters, deps(snapshot), || {
        Ground::new(snapshot, storey, width.clamp(WIDTH_RANGE.0, WIDTH_RANGE.1))
    })
}

impl Ground {
    fn new(snapshot: &Snapshot, storey: ObjectId, width: f64) -> Self {
        let blocks = blocks(snapshot, storey);
        let slabs: Vec<Boundary> = spatial::children(snapshot, types::FLOOR, storey)
            .iter()
            .filter_map(|f| crate::floor::Derived::of(snapshot, f))
            .map(|d| d.boundary)
            .collect();
        let bounds = around(
            blocks
                .iter()
                .filter_map(Block::bounds)
                .flat_map(|(a, b)| [a, b]),
        );
        let Some((low, high)) = bounds else {
            return Self {
                low: [0.0; 2],
                cell: CELL,
                columns: 0,
                rows: 0,
                free: Vec::new(),
            };
        };
        let low = [low[0] - AROUND, low[1] - AROUND];
        let size = [high[0] + AROUND - low[0], high[1] + AROUND - low[1]];
        let cell = CELL.max((size[0] * size[1] / MAX_CELLS).sqrt());
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "bounded by the number of cells"
        )]
        let count = |length: f64| (length / cell).ceil().max(1.0) as usize;
        let (columns, rows) = (count(size[0]), count(size[1]));
        let mut out = Self {
            low,
            cell,
            columns,
            rows,
            free: vec![true; columns * rows],
        };
        // Upstairs one walks on the floors; on the ground also around the house.
        if !slabs.is_empty() && !opens_out(snapshot, storey) {
            out.free.fill(false);
            for slab in &slabs {
                let Some((a, b)) = slab.loops.first().and_then(|l| around(l.iter().copied()))
                else {
                    continue;
                };
                for i in out.cells(a, b) {
                    if slab.contains(out.point(i))
                        && let Some(free) = out.free.get_mut(i)
                    {
                        *free = true;
                    }
                }
            }
        }
        // Half a cell less, so that a door as wide as the path lets it through.
        let reach = width / 2.0 - cell / 2.0;
        for block in &blocks {
            let Some((a, b)) = block.bounds() else {
                continue;
            };
            let (a, b) = ([a[0] - reach, a[1] - reach], [b[0] + reach, b[1] + reach]);
            for i in out.cells(a, b) {
                if block.distance(out.point(i)) < reach
                    && let Some(free) = out.free.get_mut(i)
                {
                    *free = false;
                }
            }
        }
        out
    }

    /// The column and row of `p`, which may lie outside the grid.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a building is smaller than i64 cells"
    )]
    fn place(&self, p: P) -> (i64, i64) {
        (
            ((p[0] - self.low[0]) / self.cell).floor() as i64,
            ((p[1] - self.low[1]) / self.cell).floor() as i64,
        )
    }

    fn index(&self, (x, y): (i64, i64)) -> Option<usize> {
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        (x < self.columns && y < self.rows).then(|| y * self.columns + x)
    }

    #[expect(clippy::cast_precision_loss, reason = "at most a few million cells")]
    fn point(&self, i: usize) -> P {
        let (x, y) = (i % self.columns, i / self.columns);
        [
            self.low[0] + (x as f64 + 0.5) * self.cell,
            self.low[1] + (y as f64 + 0.5) * self.cell,
        ]
    }

    /// The cells in the box from `a` to `b`.
    fn cells(&self, a: P, b: P) -> Vec<usize> {
        let ((x0, y0), (x1, y1)) = (self.place(a), self.place(b));
        let clip = |v: i64, n: usize| v.clamp(0, i64::try_from(n).unwrap_or(0));
        (clip(y0, self.rows)..clip(y1 + 1, self.rows))
            .flat_map(|y| {
                (clip(x0, self.columns)..clip(x1 + 1, self.columns))
                    .filter_map(move |x| self.index((x, y)))
            })
            .collect()
    }

    fn is_free(&self, i: usize) -> bool {
        self.free.get(i).copied().unwrap_or(false)
    }

    /// The free cell nearest to `p` within a meter.
    pub(crate) fn near(&self, p: P) -> Option<usize> {
        if let Some(i) = self.index(self.place(p)).filter(|i| self.is_free(*i)) {
            return Some(i);
        }
        self.cells([p[0] - 1.0, p[1] - 1.0], [p[0] + 1.0, p[1] + 1.0])
            .into_iter()
            .filter(|i| self.is_free(*i))
            .map(|i| (apart(self.point(i), p), i))
            .filter(|(d, _)| *d <= 1.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i)| i)
    }

    /// Whether one can walk straight from `a` to `b`.
    fn sees(&self, a: P, b: P) -> bool {
        let steps = (apart(a, b) / (self.cell / 2.0)).ceil().max(1.0);
        let mut k = 0.0;
        while k <= steps {
            let t = k / steps;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if !self.index(self.place(p)).is_some_and(|i| self.is_free(i)) {
                return false;
            }
            k += 1.0;
        }
        true
    }

    /// The way from every cell to the nearest of `targets`.
    fn field(&self, targets: &[P]) -> Field {
        let targets: Vec<(P, f64)> = targets.iter().map(|p| (*p, 0.0)).collect();
        self.field_from(&targets)
    }

    /// The way from every cell to the nearest of `targets`, each with the way that is left there.
    pub(crate) fn field_from(&self, targets: &[(P, f64)]) -> Field {
        let mut field = Field {
            far: vec![f32::INFINITY; self.free.len()],
            next: vec![usize::MAX; self.free.len()],
            target: vec![u16::MAX; self.free.len()],
        };
        // Distances as whole tenths of a millimeter, which order without surprises.
        let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::new();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the way across a building"
        )]
        let key = |d: f32| (f64::from(d) * 10_000.0) as u64;
        for (target, (p, left)) in (0_u16..).zip(targets) {
            let Some(i) = self.near(*p) else {
                continue;
            };
            #[expect(clippy::cast_possible_truncation, reason = "a way through a building")]
            let left = *left as f32;
            if let (Some(far), Some(to)) = (field.far.get_mut(i), field.target.get_mut(i))
                && left < *far
            {
                (*far, *to) = (left, target);
                heap.push(Reverse((key(left), i)));
            }
        }
        #[expect(clippy::cast_possible_truncation, reason = "a grid step in meters")]
        let (straight, skew) = (
            self.cell as f32,
            (self.cell * std::f64::consts::SQRT_2) as f32,
        );
        while let Some(Reverse((d, i))) = heap.pop() {
            let Some(&far) = field.far.get(i) else {
                continue;
            };
            if d > key(far) {
                continue;
            }
            let (Ok(x), Ok(y)) = (
                i64::try_from(i % self.columns),
                i64::try_from(i / self.columns),
            ) else {
                continue;
            };
            for (dx, dy) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ] {
                let Some(j) = self.index((x + dx, y + dy)).filter(|j| self.is_free(*j)) else {
                    continue;
                };
                let to = far + if dx == 0 || dy == 0 { straight } else { skew };
                let target = field.target.get(i).copied().unwrap_or(u16::MAX);
                if let (Some(old), Some(next), Some(end)) = (
                    field.far.get_mut(j),
                    field.next.get_mut(j),
                    field.target.get_mut(j),
                ) && to < *old - 1.0e-6
                {
                    (*old, *next, *end) = (to, i, target);
                    heap.push(Reverse((key(to), j)));
                }
            }
        }
        field
    }

    /// The path from the cell `from` along `field`, pulled straight where one can walk straight.
    fn walk(&self, field: &Field, from: usize) -> Option<Path> {
        if !field.far.get(from)?.is_finite() {
            return None;
        }
        let mut cells = vec![self.point(from)];
        let mut at = from;
        while let Some(&next) = field.next.get(at).filter(|n| **n != usize::MAX) {
            cells.push(self.point(next));
            at = next;
            if cells.len() > self.free.len() {
                return None;
            }
        }
        // From both ends in turn: a corner missed one way is found the other.
        let mut points = self.pulled(&cells);
        points.reverse();
        points = self.pulled(&points);
        points.reverse();
        Some(Path::of(points))
    }

    fn pulled(&self, cells: &[P]) -> Vec<P> {
        let Some(&first) = cells.first() else {
            return Vec::new();
        };
        let mut out = vec![first];
        let mut from = first;
        for pair in cells.windows(2) {
            let &[a, b] = pair else {
                continue;
            };
            if !self.sees(from, b) {
                out.push(a);
                from = a;
            }
        }
        if cells.len() > 1 {
            out.extend(cells.last().copied());
        }
        out
    }

    /// Whether there is a free point inside `boundary`.
    fn any_free(&self, boundary: &Boundary) -> bool {
        self.inside(boundary).next().is_some()
    }

    /// The free cells inside `boundary`.
    pub(crate) fn inside<'a>(&'a self, boundary: &'a Boundary) -> impl Iterator<Item = usize> + 'a {
        boundary
            .loops
            .first()
            .and_then(|l| around(l.iter().copied()))
            .map(|(a, b)| self.cells(a, b))
            .unwrap_or_default()
            .into_iter()
            .filter(|i| self.is_free(*i) && boundary.contains(self.point(*i)))
    }
}

/// The way to the nearest target from every cell: how far, the next cell on it, and which target.
pub(crate) struct Field {
    far: Vec<f32>,
    next: Vec<usize>,
    target: Vec<u16>,
}

impl Field {
    /// How far it is from the cell, and to which target; `None` without a way.
    pub(crate) fn at(&self, cell: usize) -> Option<(f64, usize)> {
        let far = *self.far.get(cell)?;
        let target = *self.target.get(cell)?;
        far.is_finite()
            .then(|| (f64::from(far), usize::from(target)))
    }
}

/// The longest way from inside each of `rooms` to the nearest of `targets` on `storey`; infinite
/// when there is no way from most of it, `None` for a room without a free place.
#[must_use]
pub fn farthest(
    snapshot: &Snapshot,
    storey: ObjectId,
    width: f64,
    rooms: &[Boundary],
    targets: &[P],
) -> Vec<Option<f64>> {
    let ground = ground(snapshot, storey, width);
    let field = ground.field(targets);
    rooms
        .iter()
        .map(|room| {
            let ways: Vec<Option<f64>> = ground
                .inside(room)
                .map(|cell| field.at(cell).map(|(far, _)| far))
                .collect();
            let shut = ways.iter().filter(|w| w.is_none()).count();
            // A pocket behind a desk is no part of the room that people stand in.
            if shut * 2 > ways.len() {
                return Some(f64::INFINITY);
            }
            ways.into_iter().flatten().reduce(f64::max)
        })
        .collect()
}

/// A path to walk.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    /// Its corners from start to end, in meters.
    pub points: Vec<P>,
    /// Its length, in meters.
    pub length: f64,
}

impl Path {
    fn of(points: Vec<P>) -> Self {
        let length = points.windows(2).map(|w| apart(w[0], w[1])).sum();
        Self { points, length }
    }
}

/// The shortest path from `a` to `b` on `storey` with the clear width `width`; `None` when there
/// is none.
#[must_use]
pub fn path(snapshot: &Snapshot, storey: ObjectId, a: P, b: P, width: f64) -> Option<Path> {
    let ground = ground(snapshot, storey, width);
    let field = ground.field(&[b]);
    let found = ground.walk(&field, ground.near(a)?)?;
    // The ends are where they were put, not the middle of a cell.
    let mut points = found.points;
    let near = |p: P, q: P| apart(p, q) <= ground.cell;
    match points.first_mut() {
        Some(p) if near(*p, a) => *p = a,
        _ => points.insert(0, a),
    }
    if points.len() > 1
        && let Some(p) = points.last_mut().filter(|p| near(**p, b))
    {
        *p = b;
    } else {
        points.push(b);
    }
    Some(Path::of(points))
}

/// The rooms of a storey that are enclosed.
pub(crate) fn rooms(snapshot: &Snapshot, storey: ObjectId) -> Vec<room::Entry> {
    room::of_storey(snapshot, storey)
        .into_iter()
        .filter(|e| e.state() == room::State::Enclosed)
        .collect()
}

/// Whether one leaves the building from `storey` by a door: its lowest storey that is not deep
/// under the ground.
pub(crate) fn opens_out(snapshot: &Snapshot, storey: ObjectId) -> bool {
    let building = spatial::get(snapshot, storey).and_then(|s| s.header.owner);
    building.is_some_and(|b| {
        spatial::storeys(snapshot, b)
            .iter()
            .find(|s| s.elevation() > BASEMENT)
            .is_some_and(|s| s.storey.id == storey)
    })
}

/// The points one leaves `storey` by: the doors to the outside of the ground storey, else where
/// its stairs begin or arrive.
#[must_use]
pub fn exits(snapshot: &Snapshot, storey: ObjectId) -> Vec<P> {
    let mut out: Vec<P> = doors_out(snapshot, storey)
        .into_iter()
        .map(|(_, _, at)| at)
        .collect();
    if out.is_empty() {
        for (placed, arrives) in stairs(snapshot, storey) {
            if let Ok(layout) = &placed.layout {
                out.push(stair_end(layout, arrives));
            }
        }
    }
    out
}

/// Where one steps on the stair at its top, or at its foot.
pub(crate) fn stair_end(layout: &crate::stair::Layout, top: bool) -> P {
    let ((at, d), by) = if top {
        (layout.arrival(), 0.4)
    } else {
        (layout.foot(), -0.4)
    };
    [at[0] + d[0] * by, at[1] + d[1] * by]
}

/// The doors and openings to the outside of the ground storey, each with its width and place;
/// empty for another storey.
pub(crate) fn doors_out(snapshot: &Snapshot, storey: ObjectId) -> Vec<(ObjectId, f64, P)> {
    let mut out = Vec::new();
    if opens_out(snapshot, storey) {
        let rooms: Vec<Boundary> = rooms(snapshot, storey)
            .iter()
            .map(|e| e.footprint.boundary())
            .collect();
        for object in spatial::walls(snapshot, storey) {
            let Some(wall) = Wall::of(snapshot, &object) else {
                continue;
            };
            for (id, item) in insert::hosted(snapshot, object.id) {
                if !passes(&item) {
                    continue;
                }
                let at = wall.point_at(item.distance);
                let (a, b) = (
                    wall.point_at(item.distance - 0.01),
                    wall.point_at(item.distance + 0.01),
                );
                let length = apart(a, b).max(1.0e-9);
                let n = [(a[1] - b[1]) / length, (b[0] - a[0]) / length];
                let by = wall.thickness / 2.0 + 0.3;
                let inside = [by, -by].map(|d| {
                    let p = [at[0] + n[0] * d, at[1] + n[1] * d];
                    rooms.iter().any(|r| r.contains(p))
                });
                if inside[0] != inside[1] {
                    out.push((id.id, item.width, at));
                }
            }
        }
    }
    out
}

/// The way out of one room.
#[derive(Debug, Clone, PartialEq)]
pub struct Escape {
    /// The room.
    pub room: ObjectId,
    /// Its name and number.
    pub name: String,
    /// The path from its farthest point to the nearest exit; `None` when there is no way.
    pub path: Option<Path>,
}

/// The way from the farthest point of every enclosed room of `storey` to the nearest exit, the
/// longest first and the rooms without a way before them. Empty on a storey without an exit.
#[must_use]
pub fn escapes(snapshot: &Snapshot, storey: ObjectId, width: f64) -> Vec<Escape> {
    let exits = exits(snapshot, storey);
    if exits.is_empty() {
        return Vec::new();
    }
    let ground = ground(snapshot, storey, width);
    let field = ground.field(&exits);
    let mut out: Vec<Escape> = rooms(snapshot, storey)
        .iter()
        .map(|entry| {
            let boundary = entry.footprint.boundary();
            let far = |i: &usize| field.far.get(*i).copied().unwrap_or(f32::INFINITY);
            let farthest = ground
                .inside(&boundary)
                .filter(|i| far(i).is_finite())
                .max_by(|a, b| far(a).total_cmp(&far(b)));
            let number = entry.room.number.as_deref().unwrap_or_default();
            Escape {
                room: entry.id,
                name: format!("{number} {}", entry.room.name).trim().to_owned(),
                path: farthest.and_then(|i| ground.walk(&field, i)),
            }
        })
        .collect();
    let length = |e: &Escape| e.path.as_ref().map_or(f64::INFINITY, |p| p.length);
    out.sort_by(|a, b| length(b).total_cmp(&length(a)));
    out
}

/// What the accessibility check asks for, in meters. The values are the usual ones of the public
/// guidance on accessible buildings (ISO 21542); a project can ask for its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    /// The least width of a door.
    pub door: f64,
    /// The least clear width of the way to a room.
    pub way: f64,
    /// The turning circle in a bathroom, a WC and a hall.
    pub turning: f64,
    /// The steepest ramp, as rise over run.
    pub slope: f64,
    /// The least car of an elevator: width and depth.
    pub car: [f64; 2],
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            door: 0.9,
            way: 0.9,
            turning: 1.5,
            slope: 0.08,
            car: [1.1, 1.4],
        }
    }
}

/// What the check found wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Barrier {
    /// A door is too narrow.
    Door,
    /// No way of the asked width leads to the room.
    Way,
    /// The turning circle does not fit in the room.
    Turning,
    /// A ramp is too steep.
    Slope,
    /// The car of an elevator is too small.
    Car,
}

/// One finding of the accessibility check.
#[derive(Debug, Clone, PartialEq)]
pub struct Obstacle {
    /// What is wrong.
    pub barrier: Barrier,
    /// The element it is about.
    pub object: ObjectId,
    /// Its name.
    pub name: String,
    /// The value found, where there is one.
    pub value: Option<f64>,
    /// The value asked for.
    pub asked: f64,
    /// Where it is, in meters.
    pub at: [f64; 3],
}

/// The words of room names whose rooms need a turning circle, folded.
const TURNING: [&str; 9] = [
    "wc", "tuvalet", "toilet", "banyo", "bath", "antre", "hol", "hall", "lavabo",
];

fn door_barriers(
    snapshot: &Snapshot,
    storey: ObjectId,
    level: f64,
    rules: &Rules,
    out: &mut Vec<Obstacle>,
) {
    for object in spatial::walls(snapshot, storey) {
        let Some(wall) = Wall::of(snapshot, &object) else {
            continue;
        };
        for (hosted, item) in insert::hosted(snapshot, object.id) {
            if passes(&item) && item.width < rules.door - 1.0e-6 {
                let [x, y] = wall.point_at(item.distance);
                out.push(Obstacle {
                    barrier: Barrier::Door,
                    object: hosted.id,
                    name: name_of(&hosted),
                    value: Some(item.width),
                    asked: rules.door,
                    at: [x, y, level],
                });
            }
        }
    }
}

fn name_of(object: &Object) -> String {
    types::text(&object.values, 0)
        .unwrap_or_default()
        .to_owned()
}

/// What is in the way of a person in a wheelchair on every storey of the document.
#[must_use]
pub fn barriers(snapshot: &Snapshot, rules: &Rules) -> Vec<Obstacle> {
    let mut out = Vec::new();
    for building in spatial::buildings(snapshot) {
        for storey in spatial::storeys(snapshot, building.id) {
            let (id, level) = (storey.storey.id, storey.elevation());
            door_barriers(snapshot, id, level, rules, &mut out);
            let exits = exits(snapshot, id);
            let wide = ground(snapshot, id, rules.way);
            let turning = ground(snapshot, id, rules.turning);
            let field = (!exits.is_empty()).then(|| wide.field(&exits));
            for entry in rooms(snapshot, id) {
                let boundary = entry.footprint.boundary();
                let finding = |barrier, asked| Obstacle {
                    barrier,
                    object: entry.id,
                    name: entry.room.name.clone(),
                    value: None,
                    asked,
                    at: [entry.room.point[0], entry.room.point[1], level],
                };
                let reached = field.as_ref().is_none_or(|f| {
                    wide.inside(&boundary)
                        .any(|i| f.far.get(i).is_some_and(|d| d.is_finite()))
                });
                if !reached {
                    out.push(finding(Barrier::Way, rules.way));
                }
                let name = crate::names::fold(&entry.room.name);
                let turns = name
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|w| TURNING.contains(&w));
                if turns && !turning.any_free(&boundary) {
                    out.push(finding(Barrier::Turning, rules.turning));
                }
            }
        }
    }
    for object in spatial::objects(snapshot, types::RAMP) {
        if let Some(Ok(layout)) = crate::ramp::Placed::of(snapshot, &object).map(|p| p.layout)
            && layout.slope() > rules.slope + 1.0e-6
        {
            out.push(Obstacle {
                barrier: Barrier::Slope,
                object: object.id,
                name: name_of(&object),
                value: Some(layout.slope()),
                asked: rules.slope,
                at: middle(snapshot, &object),
            });
        }
    }
    for object in spatial::objects(snapshot, types::ELEVATOR) {
        if let Some(lift) = elevator::derived(snapshot, &object)
            && lift.elevator.conveyor.is_none()
        {
            let car = lift.elevator.car;
            let short = [0, 1].into_iter().find(|&k| car[k] < rules.car[k] - 1.0e-6);
            if let Some(k) = short {
                let [x, y] = lift.elevator.center;
                out.push(Obstacle {
                    barrier: Barrier::Car,
                    object: object.id,
                    name: name_of(&object),
                    value: Some(car[k]),
                    asked: rules.car[k],
                    at: [x, y, lift.base],
                });
            }
        }
    }
    out
}

/// The middle of the box around an element.
fn middle(snapshot: &Snapshot, object: &Object) -> [f64; 3] {
    let points = crate::pick::outline(snapshot, &[], object.id).concat();
    let Some((low, high)) = around(points.iter().map(|p| [p[0], p[1]])) else {
        return [0.0; 3];
    };
    let z = points.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    [
        f64::midpoint(low[0], high[0]),
        f64::midpoint(low[1], high[1]),
        z,
    ]
}
