//! Wall joins, derived from the walls of one storey and never stored.
//!
//! Only the choice of each end ([`JoinStyle`]) is authored. [`footprints`] reads the baselines,
//! thicknesses, location lines and styles of the walls and returns, for each wall, the four
//! corners of its footprint with the ends closed against the walls they meet.
//!
//! The faces of a wall are the two lines parallel to its baseline at the offsets of
//! [`Wall::extent`]; every rule below uses those lines, never the baseline, so walls of different
//! thickness and location line close without a gap or an overlap.
//!
//! - Ends that coincide (within [`JOIN_TOLERANCE`]) form a node. Around a node the walls are taken
//!   in order of direction; between two neighbors the face of one that looks at the other meets
//!   the face of the other, and that point is the corner of both. Two walls therefore miter,
//!   three or four walls meet in a closed star, and two collinear walls of equal faces meet flush.
//! - An end that lies on the interior of another wall's baseline is a T: it stops at the face of
//!   that wall on its own side and never enters it.
//! - Two walls of the same build-up miter. Two walls of different build-ups, without a choice at
//!   either end, do not: the one with priority runs through to the far face of the other, which
//!   stops at its face ([`through_first`]). A miter that would reach too far falls back to this
//!   too, the longer wall running through.
//! - [`JoinStyle::Butt`] and [`JoinStyle::Square`] at a corner of two walls make this wall stop at
//!   the face of the other, which runs through to the far face of this one. Both ends butt is
//!   the miter by choice, whatever the build-ups.
//! - Where three or more ends meet, an end with a choice stops at the ends without one: those
//!   join among themselves first, or one alone runs through; then come the butt ends, the wall
//!   with priority before the other, and last the square ones.
//! - [`JoinStyle::Disallowed`] takes the end out of every join.
//! - A miter that would reach more than [`MITER_LIMIT`] times the larger thickness past the end
//!   falls back to a butt where the ends leave the choice. A corner that reaches farther than a
//!   stopping wall may ([`STOP_LIMIT`]), or past the middle of the wall (past the whole of a wall
//!   whose other end is free), is refused: that end stays square and the other ends of the node
//!   join without it; of two walls both stay square. This covers angles close to 0 and to 180
//!   degrees whose faces do not line up, and a wall so short that it lies within the others.
//!
//! The result of a node depends only on the walls that meet there, so a wall's footprint is the
//! same whichever wall's extraction computes it. Known limits: a wall that crosses another
//! without ending on it is not joined, and a through wall has no notch where it is crossed.

use std::collections::HashMap;

use crate::types::MIN_WALL_LENGTH;
use crate::wall::{JoinStyle, Wall};

/// Ends closer than this are one node, and an end this close to a baseline lies on it, in meters.
pub const JOIN_TOLERANCE: f64 = 1e-4;
/// The most a miter may reach past its end, in thicknesses of the thicker of the walls that
/// meet: a longer miter falls back to a butt.
pub const MITER_LIMIT: f64 = 3.0;
/// The most a wall that stops at another, or runs through to its far face, may reach past its
/// end, in sums of the two thicknesses.
pub const STOP_LIMIT: f64 = 2.0;
/// Ends of two walls closer than this, but not joined, are an open corner (see [`open_corners`]).
pub const OPEN_CORNER: f64 = 0.5;
/// The most walls [`open_corners`] compares.
const MAX_COMPARED: usize = 2000;
/// A corner must stay this share of the wall's length from the other end.
pub(crate) const MAX_REACH: f64 = 0.45;
/// That share for a wall whose other end is free: no corner comes from there to meet it.
const FREE_REACH: f64 = 0.95;
/// Two unit directions whose cross product is smaller are parallel.
pub(crate) const PARALLEL: f64 = 1e-9;
/// The edge of a cell of the grid that finds the baselines an end lies on, in meters.
const CELL: f64 = 4.0;
/// A baseline that would fill more cells goes to the list every query checks.
const MAX_CELLS: usize = 1024;
/// The most such long baselines that are checked; further ones are not considered for T joins.
const MAX_LONG: usize = 512;

type P = [f64; 2];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
pub(crate) fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub(crate) fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
/// The left normal of a unit direction.
pub(crate) fn left(d: P) -> P {
    [-d[1], d[0]]
}
/// `p` moved by `d * s`.
pub(crate) fn along(p: P, d: P, s: f64) -> P {
    [p[0] + d[0] * s, p[1] + d[1] * s]
}

/// A line through a point.
#[derive(Clone, Copy)]
pub(crate) struct Line {
    pub(crate) p: P,
    pub(crate) d: P,
}

impl Line {
    /// The point where two lines meet; `None` when they are parallel.
    pub(crate) fn hit(self, other: Self) -> Option<P> {
        let c = cross(self.d, other.d);
        if c.abs() < PARALLEL {
            return None;
        }
        let t = cross(sub(other.p, self.p), other.d) / c;
        Some(along(self.p, self.d, t))
    }
}

/// One end of a wall seen from its node: a ray into the wall.
#[derive(Clone, Copy)]
pub(crate) struct Ray {
    pub(crate) wall: usize,
    pub(crate) at_end: bool,
    /// The baseline's end point.
    pub(crate) point: P,
    /// The unit direction from the end into the wall.
    pub(crate) dir: P,
    /// The offsets of the right and left faces along the left normal of `dir`.
    pub(crate) lo: f64,
    pub(crate) hi: f64,
    pub(crate) length: f64,
    pub(crate) thickness: f64,
    /// The thickness of the layers outside the core, on the exterior and on the interior side.
    pub(crate) finish: [f64; 2],
    pub(crate) style: JoinStyle,
    /// The share of the length a corner may take: [`MAX_REACH`], or [`FREE_REACH`] when nothing
    /// is joined at the other end.
    pub(crate) reach: f64,
}

/// The two corners of a ray's end: the left one (on the face at `hi`) and the right one.
pub(crate) type Corners = [P; 2];

impl Ray {
    pub(crate) fn new(walls: &[Wall], wall: usize, at_end: bool) -> Option<Self> {
        let w = &walls[wall];
        let length = w.length();
        if length.is_nan() || length < MIN_WALL_LENGTH || !length.is_finite() {
            return None;
        }
        let u = [
            (w.end[0] - w.start[0]) / length,
            (w.end[1] - w.start[1]) / length,
        ];
        let (low, high) = w.extent();
        Some(if at_end {
            Self {
                wall,
                at_end,
                point: w.end,
                dir: [-u[0], -u[1]],
                lo: -high,
                hi: -low,
                length,
                thickness: w.thickness,
                finish: w.core,
                style: w.end_join,
                reach: MAX_REACH,
            }
        } else {
            Self {
                wall,
                at_end,
                point: w.start,
                dir: u,
                lo: low,
                hi: high,
                length,
                thickness: w.thickness,
                finish: w.core,
                style: w.start_join,
                reach: MAX_REACH,
            }
        })
    }

    pub(crate) fn face(&self, offset: f64) -> Line {
        Line {
            p: along(self.point, left(self.dir), offset),
            d: self.dir,
        }
    }

    /// The end cut square across at the baseline's end point.
    fn square(&self) -> Corners {
        [
            along(self.point, left(self.dir), self.hi),
            along(self.point, left(self.dir), self.lo),
        ]
    }

    /// The end cut along `cut`: the points where the two faces meet it.
    fn cut_along(&self, cut: Line) -> Option<Corners> {
        Some([self.face(self.hi).hit(cut)?, self.face(self.lo).hit(cut)?])
    }

    /// The end cut square across as far as the nearer corner of `cut_along`.
    fn square_at(&self, cut: Line) -> Option<Corners> {
        let [l, r] = self.cut_along(cut)?;
        let t = dot(sub(l, self.point), self.dir).max(dot(sub(r, self.point), self.dir));
        let at = along(self.point, self.dir, t);
        Some([
            along(at, left(self.dir), self.hi),
            along(at, left(self.dir), self.lo),
        ])
    }

    /// The four corners of the wall with this end at `corners` and the other end cut square.
    fn body(&self, corners: Corners) -> [P; 4] {
        let far = along(self.point, self.dir, self.length);
        let n = left(self.dir);
        [
            corners[0],
            corners[1],
            along(far, n, self.lo),
            along(far, n, self.hi),
        ]
    }

    /// Whether `corners` stay within the reach this wall allows and no more than `past` meters
    /// beyond its end.
    pub(crate) fn fits(&self, corners: Corners, past: f64) -> bool {
        corners.iter().all(|c| {
            let t = dot(sub(*c, self.point), self.dir);
            c[0].is_finite() && c[1].is_finite() && t <= self.reach * self.length && t >= -past
        })
    }
}

/// The corners of the rays of a node of two or more ends, in the order of `rays`; `None` when
/// the node cannot be joined without a spike or an overlap.
fn resolve_node(rays: &[Ray]) -> Option<Vec<Corners>> {
    if ordered(rays)
        && let Some(done) = in_order(rays)
    {
        return Some(done);
    }
    // Three or more ends with a straight run: the run passes flush and the others stop at it.
    if rays.len() >= 3
        && let Some((i, j, through)) = straight(rays)
    {
        return rays
            .iter()
            .enumerate()
            .map(|(k, r)| {
                if k == i || k == j {
                    Some(r.square())
                } else {
                    tee(r, through)
                }
            })
            .collect();
    }
    if let [a, b] = rays {
        if let Some(done) = butt(a, b) {
            return Some(done);
        }
        if let Some(mut done) = butt(b, a) {
            done.reverse();
            return Some(done);
        }
        // Without a choice, walls of different build-ups do not miter: the one with priority
        // runs through. Where that cannot be (a corner too sharp), the rules below decide.
        if unchosen(a, b)
            && let Some(first) = through_first(a, b)
            && let Some(done) = stops(a, b, first)
        {
            return Some(done);
        }
    }
    let corners = star(rays)?;
    let thickest = rays.iter().map(|r| r.thickness).fold(0.0, f64::max);
    let refused = rays
        .iter()
        .zip(&corners)
        .enumerate()
        .filter(|(_, (r, c))| !r.fits(**c, MITER_LIMIT * thickest))
        .min_by(|(_, (a, _)), (_, (b, _))| a.length.total_cmp(&b.length).then(b.wall.cmp(&a.wall)))
        .map(|(k, _)| k);
    let Some(k) = refused else {
        return Some(corners);
    };
    if let [a, b] = rays {
        // A miter that reaches too far falls back to a butt, where the ends leave the choice:
        // the longer wall runs through, and of two of one length the one from which the other
        // turns to the left, which is the same wall however the corner is turned.
        let same_length = (a.length - b.length).abs() <= JOIN_TOLERANCE;
        let first = if same_length {
            cross(a.dir, b.dir) > 0.0
        } else {
            a.length > b.length
        };
        return unchosen(a, b).then(|| stops(a, b, first)).flatten();
    }
    if rays.len() < 3 {
        return None;
    }
    // The shortest wall that does not fit stays square; the others close without it.
    let mut rest = rays.to_vec();
    let out = rest.remove(k);
    let mut corners = resolve_node(&rest)?;
    corners.insert(k, out.square());
    Some(corners)
}

/// Whether an end stops at the walls that go before it.
fn stopping(r: &Ray) -> bool {
    matches!(r.style, JoinStyle::Butt | JoinStyle::Square)
}

/// Whether the ends of a node of three or more walls say in which order they join: some stop and
/// some do not. A straight run without a choice passes as it always does, and the others stop.
pub(crate) fn ordered(rays: &[Ray]) -> bool {
    rays.len() >= 3
        && rays.iter().any(stopping)
        && !rays.iter().all(stopping)
        && straight(rays).is_none_or(|(i, j, _)| stopping(&rays[i]) || stopping(&rays[j]))
}

/// The corners of a node whose ends have an order: the ends without a choice join first (one
/// alone runs through to the far faces of the others), then the butt ends stop at what is there,
/// the one with priority before the other, and last the square ends, cut square across.
fn in_order(rays: &[Ray]) -> Option<Vec<Corners>> {
    let (mut last, first): (Vec<usize>, Vec<usize>) =
        (0..rays.len()).partition(|&k| stopping(&rays[k]));
    last.sort_by(|&i, &j| {
        let (a, b) = (&rays[i], &rays[j]);
        let square = |r: &Ray| r.style == JoinStyle::Square;
        square(a)
            .cmp(&square(b))
            .then_with(|| match through_first(a, b) {
                Some(true) => std::cmp::Ordering::Less,
                Some(false) => std::cmp::Ordering::Greater,
                None => b.length.total_cmp(&a.length).then(a.wall.cmp(&b.wall)),
            })
    });
    let mut done: Vec<Option<Corners>> = vec![None; rays.len()];
    if let [k] = first.as_slice() {
        done[*k] = Some(run_through(&rays[*k], rays));
    } else {
        let some: Vec<Ray> = first.iter().map(|&k| rays[k]).collect();
        for (k, corners) in first.iter().zip(resolve_node(&some)?) {
            done[*k] = Some(corners);
        }
    }
    for k in last {
        let before: Vec<[P; 4]> = rays
            .iter()
            .zip(&done)
            .filter_map(|(r, c)| c.map(|c| r.body(c)))
            .collect();
        done[k] = Some(stop_at(&rays[k], &before)?);
    }
    done.into_iter().collect()
}

/// The end of the wall that goes before all others of its node: it reaches the far faces of the
/// walls that stop at it, as far as it may.
fn run_through(first: &Ray, rays: &[Ray]) -> Corners {
    let back = |c: &Corners| {
        c.iter()
            .map(|p| dot(sub(*p, first.point), first.dir))
            .sum::<f64>()
    };
    rays.iter()
        .filter(|r| r.wall != first.wall)
        .filter_map(|r| {
            let turn = cross(first.dir, r.dir);
            if turn.abs() < PARALLEL {
                return None;
            }
            let corners = first.cut_along(r.face(if turn > 0.0 { r.hi } else { r.lo }))?;
            first
                .fits(corners, STOP_LIMIT * (first.thickness + r.thickness))
                .then_some(corners)
        })
        .chain([first.square()])
        .min_by(|a, b| back(a).total_cmp(&back(b)))
        .unwrap_or_else(|| first.square())
}

/// The end of `r` stopped at the bodies `before` it: cut along the edge of one of them that
/// leaves the least open, or square across where no edge clears them all.
fn stop_at(r: &Ray, before: &[[P; 4]]) -> Option<Corners> {
    let normal = left(r.dir);
    // The bodies as seen from the end: how far along the wall, and how far across.
    let seen = |p: P| [dot(sub(p, r.point), r.dir), dot(sub(p, r.point), normal)];
    // The points a cut must not pass: where the bodies meet the two faces, and their corners
    // between the faces.
    let mut keep: Vec<P> = Vec::new();
    let mut edges: Vec<(P, P)> = Vec::new();
    for body in before {
        for k in 0..4 {
            let (a, b) = (seen(body[k]), seen(body[(k + 1) % 4]));
            // A corner on a face counts: the first wall reaches exactly to the far face of another.
            if a[1] >= r.lo - PARALLEL && a[1] <= r.hi + PARALLEL {
                keep.push(a);
            }
            for face in [r.lo, r.hi] {
                if (a[1] - face) * (b[1] - face) < 0.0 {
                    let t = (face - a[1]) / (b[1] - a[1]);
                    keep.push([a[0] + (b[0] - a[0]) * t, face]);
                }
            }
            if (b[1] - a[1]).abs() > PARALLEL {
                edges.push((a, b));
            }
        }
    }
    let farthest = keep.iter().map(|p| p[0]).reduce(f64::max)?;
    let cut = edges
        .into_iter()
        .map(|(a, b)| {
            let at = |across: f64| a[0] + (b[0] - a[0]) * (across - a[1]) / (b[1] - a[1]);
            (
                at(r.hi),
                at(r.lo),
                keep.iter().all(|p| at(p[1]) >= p[0] - JOIN_TOLERANCE),
            )
        })
        .filter(|(_, _, clear)| *clear && r.style != JoinStyle::Square)
        .map(|(l, h, _)| (l, h))
        .chain([(farthest, farthest)])
        .min_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)))?;
    let corners = [
        along(along(r.point, r.dir, cut.0), normal, r.hi),
        along(along(r.point, r.dir, cut.1), normal, r.lo),
    ];
    r.fits(corners, STOP_LIMIT * r.thickness).then_some(corners)
}

/// Whether neither end of a corner of two walls says how it joins.
fn unchosen(a: &Ray, b: &Ray) -> bool {
    a.style == JoinStyle::Auto && b.style == JoinStyle::Auto
}

/// Which of two walls of different build-ups runs through at their corner: `Some(true)` the
/// first, `Some(false)` the second, `None` for walls of the same build-up, which miter. The
/// build-up of a wall is what its record holds of its type: the thickness, and the thickness of
/// the layers outside the core on each side. The wall with priority is the one with the
/// thicker core, its structure; then the thicker wall; then, of two with the same core and the
/// same thickness, the one with more outside its core on the exterior side. None of this
/// depends on which wall was made first or on an identifier.
// shortcut: two types that differ only in the materials or the functions of their layers are one
// build-up here, because the wall record holds thicknesses only; upgrade when the join reads types.
#[must_use]
pub(crate) fn through_first(a: &Ray, b: &Ray) -> Option<bool> {
    const SAME: f64 = 1.0e-9;
    let core = |r: &Ray| r.thickness - r.finish[0] - r.finish[1];
    [
        (core(a), core(b)),
        (a.thickness, b.thickness),
        (a.finish[0], b.finish[0]),
    ]
    .into_iter()
    .find(|(x, y)| (x - y).abs() > SAME)
    .map(|(x, y)| x > y)
}

/// The corner of two walls with one of them running through: the corners of `a` and of `b`,
/// `first` saying that `a` runs through and `b` stops at its face.
fn stops(a: &Ray, b: &Ray, first: bool) -> Option<Vec<Corners>> {
    if first {
        let mut done = stopped(b, a, false)?;
        done.reverse();
        Some(done)
    } else {
        stopped(a, b, false)
    }
}

/// A corner of two walls where exactly one end is butt or square: that one stops at the face of
/// the other, which is extended to the far face of the first.
fn butt(a: &Ray, b: &Ray) -> Option<Vec<Corners>> {
    let trimmed = |r: &Ray| matches!(r.style, JoinStyle::Butt | JoinStyle::Square);
    if !trimmed(a) || trimmed(b) {
        return None;
    }
    stopped(a, b, a.style == JoinStyle::Square)
}

/// `a` stopped at the face of `b` (cut square across when `square`), and `b` extended to the
/// far face of `a`; `None` when the walls are parallel or a corner would reach too far.
fn stopped(a: &Ray, b: &Ray, square: bool) -> Option<Vec<Corners>> {
    let turn = cross(b.dir, a.dir);
    if turn.abs() < PARALLEL {
        return None;
    }
    // The face of `b` that looks at `a`, and the face of `a` that looks away from `b`.
    let near = b.face(if turn > 0.0 { b.hi } else { b.lo });
    let far = a.face(if turn > 0.0 { a.hi } else { a.lo });
    let reference = STOP_LIMIT * (a.thickness + b.thickness);
    let ca = if square {
        a.square_at(near)?
    } else {
        a.cut_along(near)?
    };
    let cb = b.cut_along(far)?;
    (a.fits(ca, reference) && b.fits(cb, reference)).then(|| vec![ca, cb])
}

/// The closed star of two or more ends, taken in order of direction; see the module notes. Whether
/// each end allows its corners is for the caller to ask.
fn star(rays: &[Ray]) -> Option<Vec<Corners>> {
    let mut order: Vec<usize> = (0..rays.len()).collect();
    order.sort_by(|&i, &j| {
        let angle = |k: usize| rays[k].dir[1].atan2(rays[k].dir[0]);
        angle(i)
            .total_cmp(&angle(j))
            .then(rays[i].wall.cmp(&rays[j].wall))
    });
    let mut out = vec![[[0.0; 2]; 2]; rays.len()];
    for (k, &i) in order.iter().enumerate() {
        let j = order[(k + 1) % order.len()];
        let (a, b) = (&rays[i], &rays[j]);
        // The wedge between `a` and the next ray counterclockwise: the left face of `a` meets the
        // right face of `b`.
        let (ca, cb) = if cross(a.dir, b.dir).abs() < PARALLEL {
            if dot(a.dir, b.dir) > 0.0 {
                return None;
            }
            // Straight through: each keeps its own square corner.
            (
                along(a.point, left(a.dir), a.hi),
                along(b.point, left(b.dir), b.lo),
            )
        } else {
            let c = a.face(a.hi).hit(b.face(b.lo))?;
            (c, c)
        };
        out[i][0] = ca;
        out[j][1] = cb;
    }
    Some(out)
}

/// A wall as seen by an end that stops at its face: the unit direction of the baseline, the
/// offsets of its faces along the left normal, and its thickness.
#[derive(Clone, Copy)]
pub(crate) struct Through {
    pub(crate) dir: P,
    pub(crate) low: f64,
    pub(crate) high: f64,
    pub(crate) thickness: f64,
}

impl Through {
    pub(crate) fn of(wall: &Wall) -> Self {
        let length = wall.length();
        let (low, high) = wall.extent();
        Self {
            dir: [
                (wall.end[0] - wall.start[0]) / length,
                (wall.end[1] - wall.start[1]) / length,
            ],
            low,
            high,
            thickness: wall.thickness,
        }
    }
}

/// An end on the interior of a through wall: it stops at the face on its own side.
fn tee(a: &Ray, through: Through) -> Option<Corners> {
    let n = left(through.dir);
    let facing = dot(a.dir, n);
    if facing.abs() < PARALLEL {
        return None;
    }
    let cut = Line {
        p: along(
            a.point,
            n,
            if facing > 0.0 {
                through.high
            } else {
                through.low
            },
        ),
        d: through.dir,
    };
    let corners = if a.style == JoinStyle::Square {
        a.square_at(cut)?
    } else {
        a.cut_along(cut)?
    };
    a.fits(corners, STOP_LIMIT * (a.thickness + through.thickness))
        .then_some(corners)
}

/// Two ends of a node that continue each other with the same faces: a wall running straight
/// through the node, as `(first, second, the through wall)`.
pub(crate) fn straight(rays: &[Ray]) -> Option<(usize, usize, Through)> {
    for (i, a) in rays.iter().enumerate() {
        for (j, b) in rays.iter().enumerate().skip(i + 1) {
            if cross(a.dir, b.dir).abs() < PARALLEL
                && dot(a.dir, b.dir) < 0.0
                && (a.hi + b.lo).abs() <= JOIN_TOLERANCE
                && (a.lo + b.hi).abs() <= JOIN_TOLERANCE
            {
                let through = Through {
                    dir: a.dir,
                    low: a.lo,
                    high: a.hi,
                    thickness: a.thickness.max(b.thickness),
                };
                return Some((i, j, through));
            }
        }
    }
    None
}

/// The bucket of a coordinate for buckets of edge `size`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a float to integer cast saturates, so far-away and non-finite coordinates stay bounded"
)]
fn bucket(v: f64, size: f64) -> i64 {
    (v / size).floor() as i64
}

/// The cell of a point.
fn cell(p: P) -> (i64, i64) {
    (bucket(p[0], CELL), bucket(p[1], CELL))
}

/// The baselines of the walls by grid cell, to find the ones an end lies on.
pub(crate) struct Index {
    cells: HashMap<(i64, i64), Vec<usize>>,
    long: Vec<usize>,
}

impl Index {
    pub(crate) fn new(walls: &[Wall], valid: &[bool]) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        let mut long = Vec::new();
        for (i, w) in walls.iter().enumerate().filter(|(i, _)| valid[*i]) {
            let lo = cell([
                w.start[0].min(w.end[0]) - JOIN_TOLERANCE,
                w.start[1].min(w.end[1]) - JOIN_TOLERANCE,
            ]);
            let hi = cell([
                w.start[0].max(w.end[0]) + JOIN_TOLERANCE,
                w.start[1].max(w.end[1]) + JOIN_TOLERANCE,
            ]);
            let count = usize::try_from(hi.0.saturating_sub(lo.0).saturating_add(1))
                .unwrap_or(usize::MAX)
                .saturating_mul(
                    usize::try_from(hi.1.saturating_sub(lo.1).saturating_add(1))
                        .unwrap_or(usize::MAX),
                );
            if count > MAX_CELLS {
                // shortcut: only the first MAX_LONG very long walls are found as through walls.
                if long.len() < MAX_LONG {
                    long.push(i);
                }
                continue;
            }
            for x in lo.0..=hi.0 {
                for y in lo.1..=hi.1 {
                    cells.entry((x, y)).or_default().push(i);
                }
            }
        }
        Self { cells, long }
    }

    /// The wall whose baseline interior `p` lies on, other than `skip`: the nearest one, the
    /// first of equals.
    pub(crate) fn through(&self, walls: &[Wall], p: P, skip: &[usize]) -> Option<usize> {
        let near = self.cells.get(&cell(p)).map_or(&[][..], Vec::as_slice);
        let mut best: Option<(f64, usize)> = None;
        for &j in near.iter().chain(&self.long) {
            if skip.contains(&j) {
                continue;
            }
            let w = &walls[j];
            let length = w.length();
            let u = [
                (w.end[0] - w.start[0]) / length,
                (w.end[1] - w.start[1]) / length,
            ];
            let rel = sub(p, w.start);
            let (x, off) = (dot(rel, u), cross(u, rel).abs());
            if off <= JOIN_TOLERANCE
                && x > JOIN_TOLERANCE
                && x < length - JOIN_TOLERANCE
                && best.is_none_or(|(d, k)| off < d || (off == d && j < k))
            {
                best = Some((off, j));
            }
        }
        best.map(|(_, j)| j)
    }
}

/// The groups of ends within [`JOIN_TOLERANCE`] of each other; each group lists indexes into
/// `rays` in increasing order, and groups come in order of their first ray.
pub(crate) fn nodes(rays: &[Ray]) -> Vec<Vec<usize>> {
    let key = |p: P| {
        (
            bucket(p[0], JOIN_TOLERANCE * 4.0),
            bucket(p[1], JOIN_TOLERANCE * 4.0),
        )
    };
    let mut buckets: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (k, r) in rays.iter().enumerate() {
        buckets.entry(key(r.point)).or_default().push(k);
    }
    // Union by the smallest member.
    let mut root: Vec<usize> = (0..rays.len()).collect();
    fn find(root: &mut [usize], mut k: usize) -> usize {
        while root[k] != k {
            root[k] = root[root[k]];
            k = root[k];
        }
        k
    }
    for (k, r) in rays.iter().enumerate() {
        let (cx, cy) = key(r.point);
        for x in cx.saturating_sub(1)..=cx.saturating_add(1) {
            for y in cy.saturating_sub(1)..=cy.saturating_add(1) {
                for &m in buckets.get(&(x, y)).map_or(&[][..], Vec::as_slice) {
                    let d = sub(rays[m].point, r.point);
                    if m > k && d[0].abs() <= JOIN_TOLERANCE && d[1].abs() <= JOIN_TOLERANCE {
                        let (a, b) = (find(&mut root, k), find(&mut root, m));
                        root[a.max(b)] = a.min(b);
                    }
                }
            }
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut at: HashMap<usize, usize> = HashMap::new();
    for k in 0..rays.len() {
        let r = find(&mut root, k);
        let g = *at.entry(r).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(k);
    }
    groups
}

/// The ends of `walls` that take part in joins (a disallowed end takes part in none), and the nodes
/// they form.
pub(crate) fn joined_rays(walls: &[Wall], index: &Index) -> (Vec<Ray>, Vec<Vec<usize>>) {
    let mut rays: Vec<Ray> = (0..walls.len())
        .flat_map(|i| [(i, false), (i, true)])
        .filter_map(|(i, at_end)| Ray::new(walls, i, at_end))
        .filter(|r| r.style != JoinStyle::Disallowed)
        .collect();
    let groups = nodes(&rays);
    let mut joined = vec![[false; 2]; walls.len()];
    for group in &groups {
        let owners: Vec<usize> = group.iter().map(|&k| rays[k].wall).collect();
        if group.len() >= 2
            || index
                .through(walls, rays[group[0]].point, &owners)
                .is_some()
        {
            for &k in group {
                joined[rays[k].wall][usize::from(rays[k].at_end)] = true;
            }
        }
    }
    for r in &mut rays {
        if !joined[r.wall][usize::from(!r.at_end)] {
            r.reach = FREE_REACH;
        }
    }
    (rays, groups)
}

/// The footprints of `walls`, which are the walls of one storey: for each wall the four corners
/// in the order of [`Wall::plain_footprint`], with its joined ends. A wall without a length, and
/// every end that is not joined, keeps the square footprint.
#[must_use]
pub fn footprints(walls: &[Wall]) -> Vec<[P; 4]> {
    let mut out: Vec<[P; 4]> = walls.iter().map(Wall::plain_footprint).collect();
    let valid: Vec<bool> = walls
        .iter()
        .map(|w| w.length() >= MIN_WALL_LENGTH && w.length().is_finite())
        .collect();
    let index = Index::new(walls, &valid);
    let (rays, groups) = joined_rays(walls, &index);
    for group in groups {
        let members: Vec<Ray> = group.iter().map(|&k| rays[k]).collect();
        let owners: Vec<usize> = members.iter().map(|r| r.wall).collect();
        let point = members[0].point;
        let corners: Vec<Corners> = match index.through(walls, point, &owners) {
            // A T: every end of the node stops at the through wall, or stays square.
            Some(through) => members
                .iter()
                .map(|r| tee(r, Through::of(&walls[through])).unwrap_or_else(|| r.square()))
                .collect(),
            None if members.len() >= 2 => {
                resolve_node(&members).unwrap_or_else(|| members.iter().map(Ray::square).collect())
            }
            None => continue,
        };
        for (r, [l, rt]) in members.iter().zip(corners) {
            let f = &mut out[r.wall];
            // The footprint runs start right, end right, end left, start left; the left corner
            // of a start ray is on the left, that of an end ray on the right.
            if r.at_end {
                f[1] = l;
                f[2] = rt;
            } else {
                f[0] = rt;
                f[3] = l;
            }
        }
    }
    out
}

/// The straight walls of `walls` with every arc wall divided into its facets (see
/// [`Wall::facets`]), and for each wall of `walls` the range of the result that is its own.
#[must_use]
pub fn expand(walls: &[Wall]) -> (Vec<Wall>, Vec<std::ops::Range<usize>>) {
    let mut out = Vec::with_capacity(walls.len());
    let mut ranges = Vec::with_capacity(walls.len());
    for w in walls {
        let from = out.len();
        out.extend(w.facets());
        ranges.push(from..out.len());
    }
    (out, ranges)
}

/// The lowest and the highest corner of a box in plan.
type PlanBox = (P, P);

/// The footprints of the facets of one wall.
type Feet = Vec<[P; 4]>;

/// Whether two boxes come within `gap` of each other.
fn boxes_meet(a: &PlanBox, b: &PlanBox, gap: f64) -> bool {
    (0..2).all(|k| a.0[k] - gap <= b.1[k] && b.0[k] <= a.1[k] + gap)
}

/// The box of each baseline in plan, with the arc of a curved one.
fn boxes_of(walls: &[Wall]) -> Vec<PlanBox> {
    walls
        .iter()
        .map(|w| {
            // An arc lies within its sagitta of its chord.
            let pad = w.bulge.abs() * w.chord() / 2.0;
            (
                [
                    w.start[0].min(w.end[0]) - pad,
                    w.start[1].min(w.end[1]) - pad,
                ],
                [
                    w.start[0].max(w.end[0]) + pad,
                    w.start[1].max(w.end[1]) + pad,
                ],
            )
        })
        .collect()
}

/// The walls that can end at or run through one of `points`: those whose baseline box holds
/// one, in the order of `boxes`.
fn at_points(boxes: &[PlanBox], points: &[P]) -> Vec<usize> {
    let gap = 8.0 * JOIN_TOLERANCE;
    // One box around the points rejects most walls with one comparison.
    let around = points.iter().fold(
        ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
        |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        },
    );
    (0..boxes.len())
        .filter(|&k| {
            boxes_meet(&boxes[k], &around, gap)
                && points.iter().any(|p| boxes_meet(&boxes[k], &(*p, *p), gap))
        })
        .collect()
}

/// The walls that decide the joined footprints of the walls `of`, those included, in the order
/// of `walls`: the walls at their nodes (their ends, and between the facets of an arc) and the
/// walls at the far ends of those, since what meets the far end of a wall decides how far a
/// corner may reach. [`footprints`] of these gives the walls `of` the footprints the whole of
/// `walls` gives them.
fn deciding(walls: &[Wall], boxes: &[PlanBox], of: &[usize]) -> Vec<usize> {
    let own: Vec<P> = of
        .iter()
        .flat_map(|&i| walls[i].facets())
        .flat_map(|f| [f.start, f.end])
        .collect();
    let ends: Vec<P> = at_points(boxes, &own)
        .into_iter()
        .flat_map(|k| [walls[k].start, walls[k].end])
        .collect();
    at_points(boxes, &ends)
}

/// [`deciding`] for walls whose boxes are not known yet.
pub(crate) fn deciding_among(walls: &[Wall], of: &[usize]) -> Vec<usize> {
    deciding(walls, &boxes_of(walls), of)
}

/// The most walls of a storey at one snapshot that are joined with the walls around them only;
/// when more are asked for, the storey is joined in one pass.
const LOCAL_WALLS: usize = 48;

/// The walls of one storey at one snapshot and their joined footprints, by wall: one per facet.
///
/// The footprint of a wall depends on the walls at its ends and on what meets the far ends of
/// those (an end that nothing meets lets a corner reach farther), so a wall is joined with the
/// walls within two steps of it and has the footprint the pass over the storey gives it. A rule
/// that looks at a few walls of a new snapshot costs those walls; an extraction of the storey
/// costs one pass.
struct Storey {
    ids: Vec<arc_base::ObjectId>,
    at: HashMap<arc_base::ObjectId, usize>,
    walls: Vec<Wall>,
    /// The box of each baseline, with the arc of a curved one.
    boxes: Vec<PlanBox>,
    /// The thickest wall, in meters.
    thickest: f64,
    /// How many walls were joined on their own, and the footprints known.
    feet: std::sync::Mutex<(usize, Vec<Option<Feet>>)>,
}

impl Storey {
    fn read(snapshot: &arc_doc::Snapshot, storey: arc_base::ObjectId) -> Self {
        let mut ids = Vec::new();
        let mut walls = Vec::new();
        let [_, demolished, _] = crate::phase::slots(snapshot, crate::types::WALL);
        for w in crate::spatial::walls(snapshot, storey) {
            // A demolished wall no longer meets the others; it keeps its own plain ends.
            if demolished.is_some_and(|at| matches!(w.values.get(at), Some(Some(_)))) {
                continue;
            }
            if let Some(data) = Wall::from_values(&w.values) {
                ids.push(w.id);
                walls.push(data);
            }
        }
        Self::new(ids, walls)
    }

    fn new(ids: Vec<arc_base::ObjectId>, walls: Vec<Wall>) -> Self {
        let boxes = boxes_of(&walls);
        Self {
            at: ids.iter().enumerate().map(|(i, id)| (*id, i)).collect(),
            thickest: walls.iter().map(|w| w.thickness).fold(0.0, f64::max),
            feet: std::sync::Mutex::new((0, vec![None; walls.len()])),
            ids,
            walls,
            boxes,
        }
    }

    /// The footprints of every wall, in one pass.
    fn whole(&self) -> Vec<Vec<[P; 4]>> {
        let (flat, ranges) = expand(&self.walls);
        let feet = footprints(&flat);
        ranges
            .into_iter()
            .map(|r| feet.get(r).map(<[_]>::to_vec).unwrap_or_default())
            .collect()
    }

    /// The footprints of the wall `i` alone, joined with the walls within two steps of it.
    fn alone(&self, i: usize) -> Vec<[P; 4]> {
        // shortcut: the pass over the storey finds only the first MAX_LONG very long walls as
        // through walls and this one the first of those near; they differ on a storey with more.
        let set = deciding(&self.walls, &self.boxes, &[i]);
        let part: Vec<Wall> = set.iter().map(|&k| self.walls[k]).collect();
        let (flat, ranges) = expand(&part);
        let feet = footprints(&flat);
        set.binary_search(&i)
            .ok()
            .and_then(|at| ranges.get(at).cloned())
            .and_then(|r| feet.get(r).map(<[_]>::to_vec))
            .unwrap_or_default()
    }

    /// The footprints of the facets of the wall `i`.
    fn feet_of(&self, i: usize) -> Vec<[P; 4]> {
        let Ok(mut feet) = self.feet.lock() else {
            return self.alone(i);
        };
        if let Some(Some(known)) = feet.1.get(i) {
            return known.clone();
        }
        feet.0 += 1;
        if feet.0 > LOCAL_WALLS {
            feet.1 = self.whole().into_iter().map(Some).collect();
            return feet.1.get(i).cloned().flatten().unwrap_or_default();
        }
        let own = self.alone(i);
        if let Some(slot) = feet.1.get_mut(i) {
            *slot = Some(own.clone());
        }
        own
    }

    /// The storey of `storey` at `snapshot`: the one read last for that snapshot, or a new one.
    fn of(snapshot: &arc_doc::Snapshot, storey: arc_base::ObjectId) -> std::sync::Arc<Self> {
        let cached = CACHE.lock().ok().and_then(|cache| {
            cache
                .iter()
                .find(|(s, snap, _)| *s == storey && snap.ptr_eq(snapshot))
                .map(|(_, _, f)| std::sync::Arc::clone(f))
        });
        cached.unwrap_or_else(|| {
            let read = std::sync::Arc::new(Self::read(snapshot, storey));
            if let Ok(mut cache) = CACHE.lock() {
                // A newer snapshot of the storey replaces the older one.
                cache.retain(|(s, snap, _)| *s != storey || snap.ptr_eq(snapshot));
                if cache.len() >= CACHE_STOREYS {
                    cache.remove(0);
                }
                cache.push((storey, snapshot.clone(), std::sync::Arc::clone(&read)));
            }
            read
        })
    }
}

/// The most storeys whose footprints the cache keeps.
const CACHE_STOREYS: usize = 64;

/// The storeys read last, each with the snapshot it was read from: every wall of a storey at one
/// revision shares one reading of its walls.
static CACHE: std::sync::Mutex<
    Vec<(
        arc_base::ObjectId,
        arc_doc::Snapshot,
        std::sync::Arc<Storey>,
    )>,
> = std::sync::Mutex::new(Vec::new());

/// The joined footprints of the walls of `storey` that can reach into `area`, a convex outline
/// in plan, by wall and in the order of the storey. A wall that cannot reach it is not joined.
#[must_use]
pub fn footprints_in(
    snapshot: &arc_doc::Snapshot,
    storey: arc_base::ObjectId,
    area: &[P; 4],
) -> Vec<(arc_base::ObjectId, [P; 4])> {
    let read = Storey::of(snapshot, storey);
    let around = area.iter().fold((area[0], area[0]), |(lo, hi), p| {
        (
            [lo[0].min(p[0]), lo[1].min(p[1])],
            [hi[0].max(p[0]), hi[1].max(p[1])],
        )
    });
    // A footprint lies between the faces of its wall and no farther past an end than a miter
    // or a stopping wall may reach: the larger of the two limits, in the thickest wall.
    let past = MITER_LIMIT.max(2.0 * STOP_LIMIT) * read.thickest + JOIN_TOLERANCE;
    (0..read.walls.len())
        .filter(|&i| {
            let wall = &read.walls[i];
            if !boxes_meet(&read.boxes[i], &around, past + wall.thickness) {
                return false;
            }
            // A straight wall made longer by that much at both ends covers its footprint.
            let length = wall.length();
            wall.is_arc() || !length.is_finite() || length <= 0.0 || {
                let step = [
                    (wall.end[0] - wall.start[0]) / length * past,
                    (wall.end[1] - wall.start[1]) / length * past,
                ];
                let f = wall.plain_footprint();
                crate::insert::convex_overlap(
                    &[
                        sub(f[0], step),
                        along(f[1], step, 1.0),
                        along(f[2], step, 1.0),
                        sub(f[3], step),
                    ],
                    area,
                )
            }
        })
        .filter_map(|i| Some((read.ids[i], carrier(&read.walls[i], &read.feet_of(i))?)))
        .collect()
}

/// The ends of an arc wall's facet footprints as one footprint: an end that is joined has the
/// corners of its facet; an end that is free is cut radially, as [`Wall::plain_footprint`] has it.
/// A straight wall has its own footprint.
#[must_use]
pub fn carrier(own: &Wall, feet: &[[P; 4]]) -> Option<[P; 4]> {
    let (first, last) = (feet.first()?, feet.last()?);
    if !own.is_arc() {
        return Some(*first);
    }
    let facets = own.facets();
    let (f0, f1) = (
        facets.first()?.plain_footprint(),
        facets.last()?.plain_footprint(),
    );
    let plain = own.plain_footprint();
    let start_free = first[0] == f0[0] && first[3] == f0[3];
    let end_free = last[1] == f1[1] && last[2] == f1[2];
    Some([
        if start_free { plain[0] } else { first[0] },
        if end_free { plain[1] } else { last[1] },
        if end_free { plain[2] } else { last[2] },
        if start_free { plain[3] } else { first[3] },
    ])
}

/// The joined footprint of one wall record: the corners of [`footprints`] over the walls of its
/// storey, computed once per storey and snapshot and shared by the walls of the storey. `None`
/// when the record is not a readable wall.
#[must_use]
pub fn footprint_of(snapshot: &arc_doc::Snapshot, object: &arc_doc::Object) -> Option<[P; 4]> {
    let own = Wall::from_values(&object.values)?;
    let Some(storey) = object.header.owner else {
        return Some(own.plain_footprint());
    };
    let read = Storey::of(snapshot, storey);
    Some(
        read.at
            .get(&object.id)
            .and_then(|&i| carrier(&own, &read.feet_of(i)))
            .unwrap_or_else(|| own.plain_footprint()),
    )
}

/// The joined footprints of the facets of one wall record (one for a straight wall), in order
/// from the start of the baseline; see [`Wall::facets`]. `None` when the record is not a
/// readable wall.
#[must_use]
pub fn facet_footprints_of(
    snapshot: &arc_doc::Snapshot,
    object: &arc_doc::Object,
) -> Option<Vec<[P; 4]>> {
    let own = Wall::from_values(&object.values)?;
    let plain = || own.facets().iter().map(Wall::plain_footprint).collect();
    let Some(storey) = object.header.owner else {
        return Some(plain());
    };
    let read = Storey::of(snapshot, storey);
    Some(
        read.at
            .get(&object.id)
            .map_or_else(plain, |&i| read.feet_of(i)),
    )
}

/// [`footprint_of`] without the cache: every call joins the whole storey again.
#[must_use]
pub fn footprint_uncached(
    snapshot: &arc_doc::Snapshot,
    object: &arc_doc::Object,
) -> Option<[P; 4]> {
    let own = Wall::from_values(&object.values)?;
    let storey = object.header.owner?;
    let read = Storey::read(snapshot, storey);
    read.at
        .get(&object.id)
        .and_then(|&i| carrier(&own, read.whole().get(i)?))
        .or_else(|| Some(own.plain_footprint()))
}

/// The distance from `p` to the segment `a`-`b`.
#[must_use]
pub fn segment_distance(p: P, a: P, b: P) -> f64 {
    let ab = sub(b, a);
    let len2 = dot(ab, ab);
    let t = if len2 > 0.0 {
        (dot(sub(p, a), ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let q = along(a, ab, t);
    (p[0] - q[0]).hypot(p[1] - q[1])
}

/// The pairs of walls (by index, `i < j`) that have an open corner: an end of each lies within
/// [`OPEN_CORNER`] of the other but not within [`JOIN_TOLERANCE`], neither end lies on the other's
/// baseline, no third wall joins the two ends, not both ends already meet another wall (the corners
/// of two layers side by side), and the walls are not parallel. Such walls look joined and are not.
#[must_use]
pub fn open_corners(walls: &[Wall]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let n = walls.len().min(MAX_COMPARED);
    for i in 0..n {
        for j in i + 1..n {
            if open_corner(&walls[..n], i, j) {
                out.push((i, j));
            }
        }
    }
    out
}

/// The pairs of [`open_corners`] that hold one of the walls `of` (by index), in the same order:
/// what a change of those walls can have opened, at the cost of those walls and not of every
/// pair of the storey.
#[must_use]
pub fn open_corners_with(walls: &[Wall], of: &[usize]) -> Vec<(usize, usize)> {
    let n = walls.len().min(MAX_COMPARED);
    let mut out: Vec<(usize, usize)> = of
        .iter()
        .filter(|&&i| i < n)
        .flat_map(|&i| {
            (0..n)
                .filter(move |&j| j != i)
                .map(move |j| (i.min(j), i.max(j)))
        })
        .filter(|&(i, j)| open_corner(&walls[..n], i, j))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether the walls `i` and `j` of `walls` have an open corner; see [`open_corners`].
fn open_corner(walls: &[Wall], i: usize, j: usize) -> bool {
    let (a, b) = (&walls[i], &walls[j]);
    let (da, db) = (sub(a.end, a.start), sub(b.end, b.start));
    // Walls whose boxes are farther apart than an open corner is wide have none.
    let apart = |k: usize| {
        a.start[k].min(a.end[k]) - OPEN_CORNER > b.start[k].max(b.end[k])
            || b.start[k].min(b.end[k]) - OPEN_CORNER > a.start[k].max(a.end[k])
    };
    if apart(0) || apart(1) {
        return false;
    }
    let (la, lb) = (da[0].hypot(da[1]), db[0].hypot(db[1]));
    if la <= 0.0 || lb <= 0.0 || (cross(da, db) / (la * lb)).abs() < 1e-3 {
        return false;
    }
    let met = |p: P, own: usize| {
        walls
            .iter()
            .enumerate()
            .any(|(k, c)| k != own && segment_distance(p, c.start, c.end) <= JOIN_TOLERANCE)
    };
    [a.start, a.end].iter().any(|&pa| {
        [b.start, b.end].iter().any(|&pb| {
            let d = (pa[0] - pb[0]).hypot(pa[1] - pb[1]);
            d > JOIN_TOLERANCE
                && d <= OPEN_CORNER
                && segment_distance(pa, b.start, b.end) > JOIN_TOLERANCE
                && segment_distance(pb, a.start, a.end) > JOIN_TOLERANCE
                && !walls.iter().any(|c| {
                    [pa, pb]
                        .iter()
                        .all(|p| segment_distance(*p, c.start, c.end) <= JOIN_TOLERANCE)
                })
                && !(met(pa, i) && met(pb, j))
        })
    })
}

/// Where the line of a straight `wall` (its baseline run on without end) meets the infinite line
/// through `from` with direction `dir`: the point and its signed distance along `wall`'s direction
/// from `wall.start`; `None` when they are parallel. An arc wall is read by its chord here; use
/// [`baseline_hits`] for the arc itself.
#[must_use]
pub fn line_hit(wall: &Wall, from: P, dir: P) -> Option<(P, f64)> {
    let d = sub(wall.end, wall.start);
    let len = d[0].hypot(d[1]);
    if len <= 0.0 {
        return None;
    }
    let u = [d[0] / len, d[1] / len];
    let dl = dir[0].hypot(dir[1]);
    if dl <= 0.0 {
        return None;
    }
    let v = [dir[0] / dl, dir[1] / dl];
    let c = cross(u, v);
    if c.abs() < 1e-9 {
        return None;
    }
    // wall.start + u*s lies on the line: cross(start + u s - from, v) = 0.
    let s = cross(sub(from, wall.start), v) / c;
    Some((along(wall.start, u, s), s))
}

/// Where the infinite line through `from` with direction `dir` meets the baseline of `wall`: the
/// one point on the line of a straight wall (run on past its ends), and for an arc wall the
/// points on the arc itself, within [`JOIN_TOLERANCE`] of its ends. Empty when they do not meet.
#[must_use]
pub fn baseline_hits(wall: &Wall, from: P, dir: P) -> Vec<P> {
    let Some(a) = wall.arc() else {
        return line_hit(wall, from, dir)
            .map(|(q, _)| q)
            .into_iter()
            .collect();
    };
    let dl = dir[0].hypot(dir[1]);
    if dl <= 0.0 || !dl.is_finite() {
        return Vec::new();
    }
    let v = [dir[0] / dl, dir[1] / dl];
    // The foot of the center on the line, and half the chord the circle cuts from it.
    let t = dot(sub(a.center, from), v);
    let foot = along(from, v, t);
    let off = (a.center[0] - foot[0]).hypot(a.center[1] - foot[1]);
    if off > a.radius + JOIN_TOLERANCE {
        return Vec::new();
    }
    let half = (a.radius * a.radius - off * off).max(0.0).sqrt();
    [-half, half]
        .iter()
        .take(if half > 0.0 { 2 } else { 1 })
        .map(|h| along(foot, v, *h))
        .filter(|q| baseline_distance(wall, *q) <= JOIN_TOLERANCE)
        .collect()
}

/// The distance from `p` to the baseline of `wall`: to the arc itself for an arc wall.
#[must_use]
pub fn baseline_distance(wall: &Wall, p: P) -> f64 {
    if wall.is_arc() {
        wall.nearest(p).2
    } else {
        segment_distance(p, wall.start, wall.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wall::LocationLine;

    #[test]
    fn a_wall_joined_with_the_walls_around_it_has_the_footprint_of_the_whole_storey() {
        use LocationLine::{Center, Exterior};
        use arc_base::id::Identifier;
        let mut walls = Vec::new();
        // Rooms of 4 m in a grid of 6 by 5: corners, T joins, crossings of four and free ends;
        // every third wall is thicker and every fifth is drawn against its row.
        for i in 0..6_u32 {
            for j in 0..5_u32 {
                let (x, y) = (f64::from(i) * 4.0, f64::from(j) * 4.0);
                let thick = if (i + j) % 3 == 0 { 0.3 } else { 0.2 };
                let location = if (i + 2 * j) % 4 == 0 {
                    Exterior
                } else {
                    Center
                };
                let (a, b) = ([x, y], [x + 4.0, y]);
                let (a, b) = if (i + j) % 5 == 0 { (b, a) } else { (a, b) };
                walls.push(wall(a, b, thick, location));
                if (i * 7 + j) % 4 != 0 {
                    walls.push(wall([x, y], [x, y + 4.0], 0.2, Center));
                }
                if (i + j) % 6 == 1 {
                    // A stem on the middle of a wall, a short stub at its far end and a slanted
                    // wall into the corner.
                    walls.push(wall([x + 2.0, y], [x + 2.0, y + 2.5], 0.15, Center));
                    walls.push(wall([x + 2.0, y + 2.5], [x + 2.3, y + 2.5], 0.1, Center));
                    walls.push(wall([x + 4.0, y], [x + 3.0, y + 1.5], 0.2, Center));
                }
            }
        }
        // A long wall many walls end on, and a curved wall between two corners.
        walls.push(wall([-2.0, 20.0], [26.0, 20.0], 0.25, Center));
        let mut curved = wall([24.0, 0.0], [24.0, 4.0], 0.2, Center);
        curved.bulge = 0.6;
        walls.push(curved);
        let count = u128::try_from(walls.len()).unwrap_or(0);
        let ids = (1..=count).map(arc_base::ObjectId::from_u128).collect();
        let storey = Storey::new(ids, walls);
        let whole = storey.whole();
        assert!(whole.len() > 60);
        for (i, feet) in whole.iter().enumerate() {
            assert_eq!(&storey.alone(i), feet, "wall {i}");
        }
        // Asked for one by one, the walls end in the pass over the storey with the same result.
        for (i, feet) in whole.iter().enumerate() {
            assert_eq!(&storey.feet_of(i), feet, "wall {i}");
        }
    }

    fn wall(start: P, end: P, thickness: f64, location: LocationLine) -> Wall {
        Wall {
            start,
            end,
            thickness,
            core: [0.0, 0.0],
            height: 3.0,
            base_offset: 0.0,
            location,
            start_join: JoinStyle::Auto,
            end_join: JoinStyle::Auto,
            bulge: 0.0,
            lean: [0.0; 2],
        }
    }

    #[test]
    fn an_arc_is_met_on_the_arc_itself_not_on_its_chord() {
        // The half circle from (0, 0) to (4, 0) about (2, 0) through (2, -2).
        let arc = Wall {
            bulge: 1.0,
            ..wall([0.0, 0.0], [4.0, 0.0], 0.2, LocationLine::Center)
        };
        // A point of the chord is 2 m from the arc, and the lowest point of the arc is on it.
        assert!((baseline_distance(&arc, [2.0, 0.0]) - 2.0).abs() < 1e-9);
        assert!(baseline_distance(&arc, [2.0, -2.0]) < 1e-9);
        // A vertical line meets the arc once below the chord; a line above it does not.
        let hits = baseline_hits(&arc, [3.0, 5.0], [0.0, 1.0]);
        assert_eq!(hits.len(), 1);
        assert!((hits[0][0] - 3.0).abs() < 1e-9 && (hits[0][1] + 3.0_f64.sqrt()).abs() < 1e-9);
        assert!(baseline_hits(&arc, [0.0, 1.0], [1.0, 0.0]).is_empty());
        assert_eq!(baseline_hits(&arc, [0.0, -1.0], [1.0, 0.0]).len(), 2);
        // A straight wall is met on its line, also past its ends.
        let line = wall([0.0, 0.0], [4.0, 0.0], 0.2, LocationLine::Center);
        assert_eq!(baseline_hits(&line, [9.0, 5.0], [0.0, 1.0]), [[9.0, 0.0]]);
    }

    #[test]
    fn ends_on_one_wall_are_no_open_corner() {
        let line = LocationLine::Center;
        let left = wall([-3.0, 0.0], [0.0, 0.0], 0.2, line);
        let up = wall([0.2, 0.0], [0.2, 3.0], 0.2, line);
        assert_eq!(open_corners(&[left, up]), [(0, 1)]);
        let on = wall([0.0, 0.0], [4.0, 0.0], 0.2, line);
        assert_eq!(open_corners(&[left, up, on]), []);
    }

    fn volume(walls: &[Wall]) -> f64 {
        let feet = footprints(walls);
        walls
            .iter()
            .zip(feet)
            .map(|(w, f)| w.solid_in(f, 0.0).map_or(f64::NAN, |s| s.volume()))
            .sum()
    }

    fn area(points: &[P]) -> f64 {
        let n = points.len();
        (0..n)
            .map(|k| cross(points[k], points[(k + 1) % n]))
            .sum::<f64>()
            .abs()
            / 2.0
    }

    /// A closed counterclockwise chain of four walls on a 10 by 6 rectangle.
    fn house(thickness: [f64; 4], location: LocationLine) -> Vec<Wall> {
        let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
        (0..4)
            .map(|k| wall(c[k], c[(k + 1) % 4], thickness[k], location))
            .collect()
    }

    #[test]
    fn a_closed_chain_has_the_volume_of_the_ring_for_each_location_line() {
        // Center: the ring between the rectangles offset by half the thickness each way.
        let v = volume(&house([0.2; 4], LocationLine::Center));
        assert!((v - (10.2 * 6.2 - 9.8 * 5.8) * 3.0).abs() < 1e-9, "{v}");
        // Counterclockwise: the body of an exterior line is on the right, outside the baseline.
        let v = volume(&house([0.2; 4], LocationLine::Exterior));
        assert!((v - (10.4 * 6.4 - 10.0 * 6.0) * 3.0).abs() < 1e-9, "{v}");
        let v = volume(&house([0.2; 4], LocationLine::Interior));
        assert!((v - (10.0 * 6.0 - 9.6 * 5.6) * 3.0).abs() < 1e-9, "{v}");
        // Mixed thickness: 0.3 along x, 0.2 along y.
        let v = volume(&house([0.3, 0.2, 0.3, 0.2], LocationLine::Center));
        assert!((v - (10.2 * 6.3 - 9.8 * 5.7) * 3.0).abs() < 1e-9, "{v}");
    }

    #[test]
    fn mixed_location_lines_still_close() {
        let mut walls = house([0.2, 0.3, 0.2, 0.3], LocationLine::Center);
        walls[0].location = LocationLine::Exterior;
        walls[1].location = LocationLine::Interior;
        let total = |walls: &[Wall]| -> f64 { footprints(walls).iter().map(|f| area(f)).sum() };
        // Mitered by choice (both ends butt), the ends of neighbors share their two corners: no
        // gap and no overlap.
        let mut mitered = walls.clone();
        for w in &mut mitered {
            (w.start_join, w.end_join) = (JoinStyle::Butt, JoinStyle::Butt);
        }
        let feet = footprints(&mitered);
        for k in 0..4 {
            let (a, b) = (feet[k], feet[(k + 1) % 4]);
            let same = |p: P, q: P| (p[0] - q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9;
            let shared = [a[1], a[2]]
                .iter()
                .all(|p| [b[0], b[3]].iter().any(|q| same(*p, *q)));
            assert!(shared, "corner {k}");
        }
        // Without a choice the thicker walls run through and the thinner ones stop at them:
        // other footprints that tile the same ring, so the areas add up to the same.
        let through = footprints(&walls);
        assert!(through != feet);
        assert!((total(&walls) - total(&mitered)).abs() < 1e-9);
        assert!(total(&walls) > 0.0);
    }

    #[test]
    fn a_t_stops_at_the_near_face_and_does_not_enter_the_through_wall() {
        let walls = [
            wall([0.0, 0.0], [10.0, 0.0], 0.2, LocationLine::Center),
            wall([5.0, 0.0], [5.0, 4.0], 0.1, LocationLine::Center),
        ];
        let f = footprints(&walls);
        assert_eq!(f[0], walls[0].plain_footprint());
        assert!(f[1].iter().all(|p| p[1] >= 0.1 - 1e-12));
        assert!((volume(&walls) - (10.0 * 0.2 + 3.9 * 0.1) * 3.0).abs() < 1e-9);
        // From the other side: the near face is the one at -0.1.
        let below = [
            walls[0],
            wall([5.0, 0.0], [5.0, -4.0], 0.1, LocationLine::Center),
        ];
        assert!((volume(&below) - (10.0 * 0.2 + 3.9 * 0.1) * 3.0).abs() < 1e-9);
    }

    #[test]
    fn collinear_walls_of_equal_faces_meet_flush_and_a_step_stays_square() {
        let flush = [
            wall([0.0, 0.0], [4.0, 0.0], 0.2, LocationLine::Center),
            wall([4.0, 0.0], [9.0, 0.0], 0.2, LocationLine::Center),
        ];
        assert!((volume(&flush) - 9.0 * 0.2 * 3.0).abs() < 1e-9);
        let f = footprints(&flush);
        assert_eq!(f[0], flush[0].plain_footprint());
        // Different thickness: each ends square at the shared point.
        let step = [
            flush[0],
            wall([4.0, 0.0], [9.0, 0.0], 0.3, LocationLine::Center),
        ];
        assert!((volume(&step) - (4.0 * 0.2 + 5.0 * 0.3) * 3.0).abs() < 1e-9);
    }

    #[test]
    fn three_and_four_walls_close_a_star() {
        // A T of three walls at one point: the stem meets the two halves.
        let t = [
            wall([0.0, 0.0], [5.0, 0.0], 0.2, LocationLine::Center),
            wall([5.0, 0.0], [10.0, 0.0], 0.2, LocationLine::Center),
            wall([5.0, 0.0], [5.0, 4.0], 0.2, LocationLine::Center),
        ];
        assert!((volume(&t) - (10.0 * 0.2 + 3.9 * 0.2) * 3.0).abs() < 1e-9);
        let plus = [
            t[0],
            t[1],
            t[2],
            wall([5.0, 0.0], [5.0, -4.0], 0.2, LocationLine::Center),
        ];
        assert!((volume(&plus) - (10.0 * 0.2 + 2.0 * 3.9 * 0.2) * 3.0).abs() < 1e-9);
    }

    #[test]
    fn butt_runs_one_wall_through_in_either_order() {
        let base = [
            wall([0.0, 0.0], [4.0, 0.0], 0.2, LocationLine::Center),
            wall([4.0, 0.0], [4.0, 3.0], 0.2, LocationLine::Center),
        ];
        let ring = (4.1 * 0.2 + 2.9 * 0.2) * 3.0;
        // The first wall stops at the second, which reaches the first's far face.
        let mut a = base;
        a[0].end_join = JoinStyle::Butt;
        let f = footprints(&a);
        assert!((f[0][1][0] - 3.9).abs() < 1e-9 && (f[1][0][1] + 0.1).abs() < 1e-9);
        assert!((volume(&a) - ring).abs() < 1e-9, "{}", volume(&a));
        // The second stops at the first, which runs to the second's far face.
        let mut b = base;
        b[1].start_join = JoinStyle::Butt;
        let f = footprints(&b);
        assert!(
            (f[1][0][1] - 0.1).abs() < 1e-9 && (f[0][1][0] - 4.1).abs() < 1e-9,
            "{f:?}"
        );
        assert!((volume(&b) - ring).abs() < 1e-9);
        // Both butt: they cancel into the miter.
        let mut both = base;
        both[0].end_join = JoinStyle::Butt;
        both[1].start_join = JoinStyle::Butt;
        assert!((volume(&both) - ring).abs() < 1e-9);
        assert!((footprints(&both)[0][2][0] - 3.9).abs() < 1e-9);
    }

    #[test]
    fn walls_of_different_build_ups_do_not_miter_without_a_choice() {
        // An L of a wall 0.30 thick and one 0.15 thick, by their centers.
        let thick = wall([0.0, 0.0], [4.0, 0.0], 0.3, LocationLine::Center);
        let thin = wall([4.0, 0.0], [4.0, 3.0], 0.15, LocationLine::Center);
        let f = footprints(&[thick, thin]);
        // The thicker one runs through to the far face of the thinner one (x = 4.075), square;
        // the thinner one stops at its face (y = 0.15).
        assert!(
            (f[0][1][0] - 4.075).abs() < 1e-9 && (f[0][2][0] - 4.075).abs() < 1e-9,
            "{f:?}"
        );
        assert!(
            (f[1][0][1] - 0.15).abs() < 1e-9 && (f[1][3][1] - 0.15).abs() < 1e-9,
            "{f:?}"
        );
        // Whichever is listed first: the corner depends on the walls, not on their order.
        let g = footprints(&[thin, thick]);
        assert_eq!((g[0], g[1]), (f[1], f[0]));
        // The same thickness with a thicker core: the core decides before the thickness.
        let mut solid = wall([0.0, 0.0], [4.0, 0.0], 0.3, LocationLine::Center);
        let mut clad = wall([4.0, 0.0], [4.0, 3.0], 0.3, LocationLine::Center);
        clad.core = [0.05, 0.02];
        let f = footprints(&[solid, clad]);
        assert!((f[0][1][0] - 4.15).abs() < 1e-9, "{f:?}");
        // A thinner wall whose core is thicker runs through a thicker wall with less core.
        solid.thickness = 0.25;
        let f = footprints(&[solid, clad]);
        assert!((f[0][1][0] - 4.15).abs() < 1e-9, "{f:?}");
        // The same core and the same thickness: the one with more outside its core on the
        // exterior side.
        let mut other = clad;
        (other.start, other.end) = ([0.0, 0.0], [4.0, 0.0]);
        other.core = [0.02, 0.05];
        let f = footprints(&[other, clad]);
        assert!((f[1][0][1] + 0.15).abs() < 1e-9, "{f:?}");
        // The same build-up miters, as ever, and so do two walls whose ends both say butt.
        let same = [
            wall([0.0, 0.0], [4.0, 0.0], 0.3, LocationLine::Center),
            wall([4.0, 0.0], [4.0, 3.0], 0.3, LocationLine::Center),
        ];
        let f = footprints(&same);
        assert!((f[0][1][0] - 4.15).abs() < 1e-9 && (f[0][2][0] - 3.85).abs() < 1e-9);
        let mut chosen = [thick, thin];
        chosen[0].end_join = JoinStyle::Butt;
        chosen[1].start_join = JoinStyle::Butt;
        let f = footprints(&chosen);
        assert!(
            (f[0][1][0] - 4.075).abs() < 1e-9 && (f[0][2][0] - 3.925).abs() < 1e-9,
            "{f:?}"
        );
    }

    #[test]
    fn a_miter_that_is_too_long_falls_back_to_a_butt() {
        // Two walls of one build-up at 15 degrees: the miter would reach 0.76 m past the end,
        // more than three times the thickness of 0.2. The longer wall runs through.
        let long = wall([0.0, 0.0], [10.0, 0.0], 0.2, LocationLine::Center);
        let short = wall(
            [10.0, 0.0],
            [4.204_444_5, 1.552_914_3],
            0.2,
            LocationLine::Center,
        );
        let f = footprints(&[long, short]);
        assert!(
            f[0] != long.plain_footprint() && f[1] != short.plain_footprint(),
            "{f:?}"
        );
        // The shorter one stops at the face of the longer one (y = 0.1), which reaches past
        // its baseline's end to the far face of the shorter one.
        assert!(
            (f[1][0][1] - 0.1).abs() < 1e-9 && (f[1][3][1] - 0.1).abs() < 1e-9,
            "{f:?}"
        );
        assert!(f[0][1][0] > 10.0 && f[0][2][0] > 10.0, "{f:?}");
        // Two walls of one length: the same wall runs through however the corner is turned,
        // and whichever of the two is listed first.
        let through_of = |turn: f64| {
            let at = |angle: f64, length: f64| [length * angle.cos(), length * angle.sin()];
            let first = wall(at(turn, 6.0), [0.0, 0.0], 0.2, LocationLine::Center);
            let second = wall([0.0, 0.0], at(turn + 0.26, 6.0), 0.2, LocationLine::Center);
            let f = footprints(&[first, second]);
            let g = footprints(&[second, first]);
            // The wall that runs through reaches past the end of its baseline and covers more
            // than its plain footprint; the wall that stops covers less.
            let longer = |foot: &[P; 4], own: &Wall| area(foot) > own.length() * own.thickness;
            let first_through = longer(&f[0], &first);
            assert_eq!(first_through, longer(&g[1], &first));
            assert_ne!(first_through, longer(&f[1], &second));
            first_through
        };
        let reference = through_of(0.0);
        for turn in [0.5, 1.2, 2.0, std::f64::consts::PI, 4.0, 5.5] {
            assert_eq!(through_of(turn), reference, "turned by {turn}");
        }
        // At 60 degrees the miter is short enough, and stays.
        let a = wall([0.0, 0.0], [10.0, 0.0], 0.2, LocationLine::Center);
        let b = wall([10.0, 0.0], [7.0, 5.196_152_4], 0.2, LocationLine::Center);
        let f = footprints(&[a, b]);
        assert!((f[0][1][0] - f[0][2][0]).abs() > 0.1, "{f:?}");
    }

    #[test]
    fn a_disallowed_end_stays_square_and_may_overlap() {
        let mut walls = [
            wall([0.0, 0.0], [4.0, 0.0], 0.2, LocationLine::Center),
            wall([4.0, 0.0], [4.0, 3.0], 0.2, LocationLine::Center),
        ];
        walls[0].end_join = JoinStyle::Disallowed;
        let f = footprints(&walls);
        assert_eq!(f[0], walls[0].plain_footprint());
        // The other wall is not joined to it either: its end stays square, so they overlap.
        assert_eq!(f[1], walls[1].plain_footprint());
        assert!((volume(&walls) - (4.0 * 0.2 + 3.0 * 0.2) * 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_square_end_stops_where_its_nearer_corner_touches() {
        let mut walls = [
            wall([0.0, 0.0], [10.0, 0.0], 0.2, LocationLine::Center),
            wall([5.0, 0.0], [8.0, 4.0], 0.2, LocationLine::Center),
        ];
        walls[1].start_join = JoinStyle::Square;
        let f = footprints(&walls);
        // The two start corners are on one square cut, both outside the through wall.
        assert!((f[1][0][1] - f[1][3][1]).abs() > 0.0);
        assert!(f[1].iter().all(|p| p[1] >= 0.1 - 1e-9));
    }

    #[test]
    fn a_very_sharp_corner_falls_back_to_square_ends() {
        let walls = [
            wall([0.0, 0.0], [10.0, 0.0], 0.2, LocationLine::Center),
            wall([0.0, 0.0], [10.0, 0.3], 0.2, LocationLine::Center),
        ];
        let f = footprints(&walls);
        assert_eq!(f[0], walls[0].plain_footprint());
        assert_eq!(f[1], walls[1].plain_footprint());
        // A bend of about 20 degrees is within the limit and is mitered.
        let bent = [
            wall([0.0, 0.0], [10.0, 0.0], 0.2, LocationLine::Center),
            wall([10.0, 0.0], [20.0, 3.6], 0.2, LocationLine::Center),
        ];
        assert!(footprints(&bent)[0] != bent[0].plain_footprint());
        // Folded back onto itself: no spike either.
        let folded = [
            wall([0.0, 0.0], [5.0, 0.0], 0.2, LocationLine::Center),
            wall([5.0, 0.0], [0.0, 0.0], 0.2, LocationLine::Center),
        ];
        assert_eq!(footprints(&folded)[0], folded[0].plain_footprint());
    }

    #[test]
    fn a_nearly_straight_bend_with_equal_faces_has_no_spike() {
        let walls = [
            wall([0.0, 0.0], [5.0, 0.0], 0.2, LocationLine::Center),
            wall([5.0, 0.0], [10.0, 0.001], 0.2, LocationLine::Center),
        ];
        for foot in footprints(&walls) {
            assert!(foot.iter().all(|p| p[0].abs() < 10.1 && p[1].abs() < 0.2));
        }
    }

    #[test]
    fn hundreds_of_walls_join_through_the_grid() {
        // A 20 by 20 grid of unit cells: 21 horizontal and 21 vertical walls of 20 units, in
        // pieces of one unit, so every node is a corner, a T or a cross of walls.
        let mut walls = Vec::new();
        for i in 0..=20 {
            for k in 0..20 {
                let (a, b) = (f64::from(k), f64::from(k + 1));
                let c = f64::from(i);
                walls.push(wall([a, c], [b, c], 0.2, LocationLine::Center));
                walls.push(wall([c, a], [c, b], 0.2, LocationLine::Center));
            }
        }
        assert_eq!(walls.len(), 840);
        let v = volume(&walls);
        // Every junction is closed without overlap: the volume is that of the union of the bars.
        let union = (20.2 * 20.2 - 400.0 * 0.64) * 3.0;
        assert!((v - union).abs() < 1e-6, "{v} vs {union}");
    }
}
