//! The arrangements of a wall corner: the ways the walls whose ends meet at one point can be
//! joined there (`docs/product/editing-behavior.md`, section 7.1).
//!
//! A corner is derived: the wall ends of one storey that coincide within the join tolerance. What
//! is authored is the join style of each of those ends ([`JoinStyle`]), which belongs to that end
//! and so to that corner only. [`arrangements`] lists the combinations of styles that give
//! different footprints: the list is finite and has no repeats, and each entry is drawn exactly
//! as [`crate::join::footprints`] makes it, which is what the wall layers, the views and the
//! quantities derive from.
//!
//! For two walls the list holds the miter, each wall running through with the other stopped at
//! its face (butt, and cut square where that differs), and no join. For more walls it holds the
//! join of all, the join without each one of them, and no join.
// shortcut: with three or more walls the order in which they butt is not chosen (the walls that
// continue each other run through, else all meet in a star); upgrade with the join engine.

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::join::{self, JOIN_TOLERANCE};
use crate::spatial;
use crate::wall::{JoinStyle, Wall};

type P = [f64; 2];

/// The most wall ends one corner holds.
pub const MAX_ENDS: usize = 16;

/// One wall end of a corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct End {
    /// The wall.
    pub wall: ObjectId,
    /// Which end: 0 the start, 1 the end.
    pub end: usize,
}

/// A corner: the wall ends of one storey that meet at a point.
#[derive(Debug, Clone, PartialEq)]
pub struct Corner {
    /// The storey.
    pub storey: ObjectId,
    /// The point.
    pub at: P,
    /// The ends, in the order of the storey's walls.
    pub ends: Vec<End>,
}

/// What an arrangement does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// All walls join: two are mitered, more meet in a star or stop at the walls that run on.
    Joined,
    /// One wall stops at the face of the other, which runs through.
    Butt,
    /// One wall stops, cut square across, where it first touches the other.
    Square,
    /// One wall is left out and the others join.
    Without,
    /// No wall joins.
    Apart,
}

impl Kind {
    /// The stable name, for commands and messages.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Joined => "joined",
            Self::Butt => "butt",
            Self::Square => "square",
            Self::Without => "without",
            Self::Apart => "apart",
        }
    }
}

/// One way the walls of a corner meet.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrangement {
    /// What it does.
    pub kind: Kind,
    /// The wall it is about: the one that stops (butt, square) or is left out.
    pub wall: Option<ObjectId>,
    /// The join style of each end, in the order of [`Corner::ends`].
    pub styles: Vec<JoinStyle>,
    /// The footprints of the walls of the corner under it, in the order of [`Corner::ends`]: one
    /// per facet of the wall.
    pub footprints: Vec<Vec<[P; 4]>>,
}

fn end_of(wall: &Wall, end: usize) -> P {
    if end == 0 { wall.start } else { wall.end }
}

fn gap(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The corner of `storey` nearest to `at` within `reach`: the ends that meet at the nearest wall
/// end. `None` when no end is that near or only one end is there.
#[must_use]
pub fn corner_at(snapshot: &Snapshot, storey: ObjectId, at: P, reach: f64) -> Option<Corner> {
    let walls: Vec<(ObjectId, Wall)> = spatial::walls(snapshot, storey)
        .iter()
        .filter_map(|o| Wall::from_values(&o.values).map(|w| (o.id, w)))
        .collect();
    let node = walls
        .iter()
        .flat_map(|(_, w)| [w.start, w.end])
        .filter(|p| gap(*p, at) <= reach)
        .min_by(|a, b| gap(*a, at).total_cmp(&gap(*b, at)))?;
    let ends: Vec<End> = walls
        .iter()
        .flat_map(|(id, w)| {
            (0..2)
                .filter(|e| gap(end_of(w, *e), node) <= JOIN_TOLERANCE)
                .map(|end| End { wall: *id, end })
        })
        .take(MAX_ENDS)
        .collect();
    (ends.len() >= 2).then_some(Corner {
        storey,
        at: node,
        ends,
    })
}

/// The footprints of the walls of `corner` when its ends have the join styles `styles`.
fn footprints_with(snapshot: &Snapshot, corner: &Corner, styles: &[JoinStyle]) -> Vec<Vec<[P; 4]>> {
    let mut ids = Vec::new();
    let mut walls = Vec::new();
    for object in spatial::walls(snapshot, corner.storey) {
        if let Some(mut wall) = Wall::from_values(&object.values) {
            for (end, style) in corner.ends.iter().zip(styles) {
                if end.wall == object.id {
                    if end.end == 0 {
                        wall.start_join = *style;
                    } else {
                        wall.end_join = *style;
                    }
                }
            }
            ids.push(object.id);
            walls.push(wall);
        }
    }
    let (flat, ranges) = join::expand(&walls);
    let feet = join::footprints(&flat);
    corner
        .ends
        .iter()
        .map(|end| {
            ids.iter()
                .position(|id| *id == end.wall)
                .and_then(|k| ranges.get(k).cloned())
                .and_then(|r| feet.get(r).map(<[_]>::to_vec))
                .unwrap_or_default()
        })
        .collect()
}

fn same(a: &[Vec<[P; 4]>], b: &[Vec<[P; 4]>]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|(f, g)| f.iter().zip(g).all(|(p, q)| gap(*p, *q) <= 1.0e-7))
        })
}

/// The join styles the ends of `corner` have now.
#[must_use]
pub fn styles_of(snapshot: &Snapshot, corner: &Corner) -> Vec<JoinStyle> {
    corner
        .ends
        .iter()
        .map(|end| {
            spatial::get(snapshot, end.wall)
                .and_then(|o| Wall::from_values(&o.values))
                .map_or(JoinStyle::Auto, |w| {
                    if end.end == 0 {
                        w.start_join
                    } else {
                        w.end_join
                    }
                })
        })
        .collect()
}

/// The arrangements of `corner`, each with the footprints it gives: the join of all first, then
/// each wall stopped at the other (butt, then square), then no join, then the join without each
/// wall. Two that give the same footprints are listed once, so the list has no repeats.
#[must_use]
pub fn arrangements(snapshot: &Snapshot, corner: &Corner) -> Vec<Arrangement> {
    let n = corner.ends.len();
    let all = |style: JoinStyle| vec![style; n];
    let one = |k: usize, style: JoinStyle| {
        let mut styles = all(JoinStyle::Auto);
        styles[k] = style;
        styles
    };
    let mut candidates = vec![(Kind::Joined, None, all(JoinStyle::Auto))];
    for (kind, style) in [
        (Kind::Butt, JoinStyle::Butt),
        (Kind::Square, JoinStyle::Square),
    ] {
        for k in 0..n {
            candidates.push((kind, Some(corner.ends[k].wall), one(k, style)));
        }
    }
    candidates.push((Kind::Apart, None, all(JoinStyle::Disallowed)));
    for k in 0..n {
        let left_out = one(k, JoinStyle::Disallowed);
        candidates.push((Kind::Without, Some(corner.ends[k].wall), left_out));
    }
    let mut out: Vec<Arrangement> = Vec::new();
    for (kind, wall, styles) in candidates {
        let footprints = footprints_with(snapshot, corner, &styles);
        if !out.iter().any(|a| same(&a.footprints, &footprints)) {
            out.push(Arrangement {
                kind,
                wall,
                styles,
                footprints,
            });
        }
    }
    out
}

/// The arrangement of `list` the corner has now: the one that gives the footprints its ends'
/// present styles give. `None` only for a list that is not the corner's.
#[must_use]
pub fn current(snapshot: &Snapshot, corner: &Corner, list: &[Arrangement]) -> Option<usize> {
    let now = footprints_with(snapshot, corner, &styles_of(snapshot, corner));
    list.iter().position(|a| same(&a.footprints, &now))
}
