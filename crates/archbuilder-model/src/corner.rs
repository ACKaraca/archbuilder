//! The arrangements of a wall corner: the ways the walls whose ends meet at one point can be
//! joined there (`docs/product/editing-behavior.md`, section 7.1).
//!
//! A corner is derived: the wall ends of one storey that coincide within the join tolerance, and
//! the wall on whose body they lie when there is one (a T). What
//! is authored is the join style of each of those ends ([`JoinStyle`]), which belongs to that end
//! and so to that corner only. [`arrangements`] lists the combinations of styles that give
//! different footprints: the list is finite and has no repeats, and each entry is drawn exactly
//! as [`crate::join::footprints`] makes it, which is what the wall layers, the views and the
//! quantities derive from.
//!
//! For two walls the list holds the join without a choice (the miter for two of one build-up,
//! else the wall with priority running through), the miter by choice, each wall running through
//! with the other stopped at its face (butt, and cut square where that differs), and no join. For more walls it holds the
//! join of all, the orders in which one runs through and the others stop at it, the join without each one of them, and no join. At a T the wall that runs through
//! has no end there and nothing to choose: the list is about the ends that stop at it.
//!
//! The ends of a corner may have styles that no entry of the list gives (two of four ends taken
//! out of the join, by hand): then the corner has no present entry ([`current`] is `None`).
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
    /// At a T, the wall on whose body the ends lie; it runs through and has no end there.
    pub through: Option<ObjectId>,
}

/// What an arrangement does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// All walls join as they do without a choice: two of one build-up are mitered, of two of
    /// different build-ups the one with priority runs through, more meet in a star or stop at
    /// the walls that run on.
    Joined,
    /// Two walls are mitered by choice, whatever their build-ups.
    Miter,
    /// One wall stops at the face of the other, which runs through.
    Butt,
    /// One wall stops, cut square across, where it first touches the other.
    Square,
    /// Of three or more walls one runs through; the others stop at it, one after the other.
    First,
    /// As [`Self::First`], with one wall last, cut square across.
    Last,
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
            Self::Miter => "miter",
            Self::Butt => "butt",
            Self::Square => "square",
            Self::First => "first",
            Self::Last => "last",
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
    /// The wall it is about: the one that stops (butt, square, last), runs
    /// through (first) or is left out.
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
/// end, and the wall on whose body that point lies. `None` when no end is that near, or one end
/// is there alone.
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
    // A T: the point lies on the body of a wall that has no end there.
    let through = walls
        .iter()
        .find(|(id, w)| {
            !ends.iter().any(|e| e.wall == *id)
                && join::baseline_distance(w, node) <= JOIN_TOLERANCE
        })
        .map(|(id, _)| *id);
    (ends.len() >= 2 || (through.is_some() && !ends.is_empty())).then_some(Corner {
        storey,
        at: node,
        ends,
        through,
    })
}

/// The walls that decide the footprints of the walls of a corner, in the order of the storey:
/// the walls at their ends and at the far ends of those. The storey is read once for a corner,
/// and each arrangement joins these walls only.
struct Near {
    ids: Vec<ObjectId>,
    walls: Vec<Wall>,
}

impl Near {
    fn of(snapshot: &Snapshot, corner: &Corner) -> Self {
        let (ids, walls): (Vec<ObjectId>, Vec<Wall>) = spatial::walls(snapshot, corner.storey)
            .iter()
            .filter_map(|o| Wall::from_values(&o.values).map(|w| (o.id, w)))
            .unzip();
        let of: Vec<usize> = (0..ids.len())
            .filter(|&k| corner.ends.iter().any(|e| e.wall == ids[k]))
            .collect();
        let set = join::deciding_among(&walls, &of);
        Self {
            ids: set.iter().map(|&k| ids[k]).collect(),
            walls: set.iter().map(|&k| walls[k]).collect(),
        }
    }

    /// The footprints of the walls of `corner` when its ends have the join styles `styles`.
    fn footprints_with(&self, corner: &Corner, styles: &[JoinStyle]) -> Vec<Vec<[P; 4]>> {
        let mut walls = self.walls.clone();
        for (end, style) in corner.ends.iter().zip(styles) {
            if let Some(wall) = self
                .ids
                .iter()
                .position(|id| *id == end.wall)
                .and_then(|k| walls.get_mut(k))
            {
                if end.end == 0 {
                    wall.start_join = *style;
                } else {
                    wall.end_join = *style;
                }
            }
        }
        let (flat, ranges) = join::expand(&walls);
        let feet = join::footprints(&flat);
        corner
            .ends
            .iter()
            .map(|end| {
                self.ids
                    .iter()
                    .position(|id| *id == end.wall)
                    .and_then(|k| ranges.get(k).cloned())
                    .and_then(|r| feet.get(r).map(<[_]>::to_vec))
                    .unwrap_or_default()
            })
            .collect()
    }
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
    // Both ends butt is the miter by choice: for two walls of different build-ups, which do
    // not miter by themselves (for two of one build-up it is the entry above, and listed once).
    if n == 2 {
        candidates.push((Kind::Miter, None, all(JoinStyle::Butt)));
    }
    for (kind, style) in [
        (Kind::Butt, JoinStyle::Butt),
        (Kind::Square, JoinStyle::Square),
    ] {
        for k in 0..n {
            candidates.push((kind, Some(corner.ends[k].wall), one(k, style)));
        }
    }
    // The order of three or more: one wall runs through and the others stop at it, and of three
    // walls the last of them can be chosen too.
    if n > 2 {
        for k in 0..n {
            let mut styles = all(JoinStyle::Butt);
            styles[k] = JoinStyle::Auto;
            candidates.push((Kind::First, Some(corner.ends[k].wall), styles.clone()));
            for last in (0..n).filter(|j| n == 3 && *j != k) {
                let mut styles = styles.clone();
                styles[last] = JoinStyle::Square;
                candidates.push((Kind::Last, Some(corner.ends[last].wall), styles));
            }
        }
    }
    candidates.push((Kind::Apart, None, all(JoinStyle::Disallowed)));
    for k in 0..n {
        let left_out = one(k, JoinStyle::Disallowed);
        candidates.push((Kind::Without, Some(corner.ends[k].wall), left_out));
    }
    let near = Near::of(snapshot, corner);
    let mut out: Vec<Arrangement> = Vec::new();
    for (kind, wall, styles) in candidates {
        let footprints = near.footprints_with(corner, &styles);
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
/// present styles give. `None` when no entry does: the styles of the ends were set one by one to
/// something the list does not offer, or the list is not the corner's.
#[must_use]
pub fn current(snapshot: &Snapshot, corner: &Corner, list: &[Arrangement]) -> Option<usize> {
    let now = Near::of(snapshot, corner).footprints_with(corner, &styles_of(snapshot, corner));
    list.iter().position(|a| same(&a.footprints, &now))
}
