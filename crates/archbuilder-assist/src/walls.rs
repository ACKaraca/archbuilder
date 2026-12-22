//! Walls from cells, and the places on them that are free for doors and windows.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::geom::{Mm, Side};
use crate::plan::{Balcony, Cell, Door, DoorKind, StoreyPlan, Use};

/// Nominal thickness of an outer wall; the wall lies inside the cell edge.
pub const EXTERIOR: Mm = 365;
/// Nominal thickness of a wall between dwellings or around a core, centered on the edge.
pub const PARTY: Mm = 200;
/// Nominal thickness of a wall inside a dwelling, centered on the edge.
pub const PARTITION: Mm = 100;
/// The distance kept between an opening and a corner or a wall that ends there.
const CORNER: Mm = 60;
/// The distance kept between two openings.
pub(crate) const BETWEEN: Mm = 50;

/// The kind of a wall. The order is the order of precedence at crossings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WallClass {
    /// Between rooms of one dwelling.
    Partition,
    /// Between dwellings, and around cores.
    Party,
    /// The facade.
    Exterior,
}

impl WallClass {
    /// How far the wall reaches into a cell from the cell's edge.
    #[must_use]
    pub fn reach(self) -> Mm {
        match self {
            Self::Exterior => EXTERIOR,
            Self::Party => PARTY / 2,
            Self::Partition => PARTITION / 2,
        }
    }
}

/// A straight wall. Outer walls run clockwise around the building, so outside is on their left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct WallRun {
    /// The kind.
    pub class: WallClass,
    /// The start.
    pub start: [Mm; 2],
    /// The end.
    pub end: [Mm; 2],
}

impl WallRun {
    /// Whether the wall runs along y.
    #[must_use]
    pub fn vertical(&self) -> bool {
        self.start[0] == self.end[0]
    }

    /// The fixed coordinate and the interval.
    #[must_use]
    pub fn span(&self) -> (Mm, Mm, Mm) {
        let i = usize::from(self.vertical());
        let (a, b) = if i == 1 {
            (self.start[1], self.end[1])
        } else {
            (self.start[0], self.end[0])
        };
        let fixed = if i == 1 { self.start[0] } else { self.start[1] };
        (fixed, a.min(b), a.max(b))
    }

    /// The distance from the start to the coordinate `c` along the wall.
    #[must_use]
    pub fn distance(&self, c: Mm) -> Mm {
        let s = if self.vertical() {
            self.start[1]
        } else {
            self.start[0]
        };
        (c - s).abs()
    }
}

/// Where in the free part of a wall something goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum At {
    /// At the lowest coordinate.
    #[default]
    Low,
    /// In the middle of the widest free part.
    Middle,
    /// At the highest coordinate.
    High,
    /// As near as possible to this coordinate.
    Near(Mm),
}

struct Segment {
    lo: Mm,
    hi: Mm,
    cell: usize,
    side: Side,
}

/// A run before crossings are split: its line, interval, class and outward side.
#[derive(Clone, Copy)]
struct Raw {
    vertical: bool,
    fixed: Mm,
    lo: Mm,
    hi: Mm,
    class: WallClass,
    side: Option<Side>,
}

/// The walls of a storey: one run per straight stretch of one kind, split where walls cross.
#[must_use]
pub fn walls(storey: &StoreyPlan) -> Vec<WallRun> {
    let mut lines: BTreeMap<(bool, Mm), Vec<Segment>> = BTreeMap::new();
    for (cell, c) in storey.cells.iter().enumerate() {
        for side in Side::ALL {
            let (fixed, lo, hi) = c.rect.side(side);
            lines
                .entry((side.vertical(), fixed))
                .or_default()
                .push(Segment { lo, hi, cell, side });
        }
    }
    let mut runs = Vec::new();
    for ((vertical, fixed), segments) in &lines {
        line_runs(&storey.cells, *vertical, *fixed, segments, &mut runs);
    }
    split_crossings(&mut runs);
    runs.iter().map(directed).collect()
}

fn line_runs(cells: &[Cell], vertical: bool, fixed: Mm, segments: &[Segment], out: &mut Vec<Raw>) {
    let mut breaks: Vec<Mm> = segments.iter().flat_map(|s| [s.lo, s.hi]).collect();
    breaks.sort_unstable();
    breaks.dedup();
    let mut current: Option<Raw> = None;
    for pair in breaks.windows(2) {
        let &[lo, hi] = pair else { continue };
        let covering: Vec<&Segment> = segments
            .iter()
            .filter(|s| s.lo <= lo && s.hi >= hi)
            .collect();
        let kind = match covering.as_slice() {
            [one] => Some((WallClass::Exterior, Some(one.side))),
            [a, b] => cells
                .get(a.cell)
                .zip(cells.get(b.cell))
                .and_then(|(a, b)| between(a, b))
                .map(|class| (class, None)),
            _ => None,
        };
        let joined = match (&mut current, kind) {
            (Some(run), Some(kind)) if run.hi == lo && (run.class, run.side) == kind => {
                run.hi = hi;
                true
            }
            _ => false,
        };
        if !joined {
            out.extend(current.take());
            current = kind.map(|(class, side)| Raw {
                vertical,
                fixed,
                lo,
                hi,
                class,
                side,
            });
        }
    }
    out.extend(current);
}

/// The wall between two cells; `None` for two parts of one room.
fn between(a: &Cell, b: &Cell) -> Option<WallClass> {
    if a.room == b.room {
        return None;
    }
    let corridor = |c: &Cell| c.use_ == Use::Corridor;
    // Inside one dwelling every wall is a light one, also beside its own stair.
    let party = a.unit != b.unit
        || (a.unit.is_none()
            && (a.use_.is_core() || b.use_.is_core() || corridor(a) != corridor(b)));
    Some(if party {
        WallClass::Party
    } else {
        WallClass::Partition
    })
}

/// Two walls that cross are not joined by the model: one of them is split, so that both halves
/// end on the other one.
fn split_crossings(runs: &mut Vec<Raw>) {
    let mut i = 0;
    while let Some(a) = runs.get(i).copied() {
        let crossing = runs.iter().enumerate().find(|(_, b)| {
            a.vertical != b.vertical
                && a.lo < b.fixed
                && b.fixed < a.hi
                && b.lo < a.fixed
                && a.fixed < b.hi
        });
        let Some((j, b)) = crossing.map(|(j, b)| (j, *b)) else {
            i += 1;
            continue;
        };
        // The one of lower class is split; of two equal ones, the vertical one.
        let split_a = (a.class, u8::from(!a.vertical)) < (b.class, u8::from(!b.vertical));
        let (k, at) = if split_a { (i, b.fixed) } else { (j, a.fixed) };
        if let Some(run) = runs.get_mut(k) {
            let rest = Raw { lo: at, ..*run };
            run.hi = at;
            runs.insert(k + 1, rest);
        }
        if k < i {
            i += 1;
        }
    }
}

fn directed(run: &Raw) -> WallRun {
    let point = |c: Mm| {
        if run.vertical {
            [run.fixed, c]
        } else {
            [c, run.fixed]
        }
    };
    let (start, end) = if matches!(run.side, Some(Side::East | Side::South)) {
        (point(run.hi), point(run.lo))
    } else {
        (point(run.lo), point(run.hi))
    };
    WallRun {
        class: run.class,
        start,
        end,
    }
}

/// The walls on the line `fixed` that touch the interval, as indices.
#[must_use]
pub fn on_line(walls: &[WallRun], vertical: bool, fixed: Mm, lo: Mm, hi: Mm) -> Vec<usize> {
    walls
        .iter()
        .enumerate()
        .filter(|(_, w)| {
            let (f, a, b) = w.span();
            w.vertical() == vertical && f == fixed && a < hi && b > lo
        })
        .map(|(i, _)| i)
        .collect()
}

/// The parts of a wall no other wall touches, as coordinates along the wall's axis, low first.
#[must_use]
pub fn free_intervals(walls: &[WallRun], wall: usize) -> Vec<(Mm, Mm)> {
    let Some(w) = walls.get(wall) else {
        return Vec::new();
    };
    let (fixed, lo, hi) = w.span();
    let mut blocked: Vec<(Mm, Mm)> = walls
        .iter()
        .filter(|o| o.vertical() != w.vertical())
        .filter_map(|o| {
            let (at, a, b) = o.span();
            (a <= fixed && fixed <= b && lo <= at && at <= hi).then(|| {
                let reach = o.class.reach() + CORNER;
                (at - reach, at + reach)
            })
        })
        .collect();
    blocked.sort_unstable();
    subtract((lo + CORNER, hi - CORNER), &blocked)
}

pub(crate) fn subtract(whole: (Mm, Mm), sorted: &[(Mm, Mm)]) -> Vec<(Mm, Mm)> {
    let mut free = Vec::new();
    let mut at = whole.0;
    for &(a, b) in sorted {
        if a > at {
            free.push((at, a.min(whole.1)));
        }
        at = at.max(b);
    }
    if at < whole.1 {
        free.push((at, whole.1));
    }
    free.retain(|(a, b)| a < b);
    free
}

/// The middle coordinate of a place `width` wide on the wall inside `within`, clear of corners,
/// of walls that end there and of `taken`; `None` when nothing is wide enough.
#[must_use]
pub fn place(
    walls: &[WallRun],
    wall: usize,
    within: (Mm, Mm),
    width: Mm,
    at: At,
    taken: &[(Mm, Mm)],
) -> Option<Mm> {
    let mut used: Vec<(Mm, Mm)> = taken
        .iter()
        .map(|(a, b)| (a - BETWEEN, b + BETWEEN))
        .collect();
    used.sort_unstable();
    let fits: Vec<(Mm, Mm)> = free_intervals(walls, wall)
        .into_iter()
        .map(|(a, b)| (a.max(within.0), b.min(within.1)))
        .filter(|(a, b)| a < b)
        .flat_map(|part| subtract(part, &used))
        .filter(|(a, b)| b - a >= width)
        .collect();
    match at {
        At::Low => fits.first().map(|(a, _)| a + width / 2),
        At::High => fits.last().map(|(_, b)| b - width / 2),
        At::Middle => fits
            .iter()
            .max_by_key(|(a, b)| b - a)
            .map(|(a, b)| a + (b - a) / 2),
        At::Near(c) => fits
            .iter()
            .map(|(a, b)| c.clamp(a + width / 2, b - width / 2))
            .min_by_key(|v| (v - c).abs()),
    }
}

/// The line a door is on: the side of its first cell, the fixed coordinate and the interval.
#[must_use]
pub fn door_edge(storey: &StoreyPlan, door: &Door) -> Option<(Side, Mm, Mm, Mm)> {
    let from = storey.cells.get(door.from)?;
    let (side, lo, hi) = match (door.to, door.side) {
        (Some(to), _) => from.rect.shared_edge(&storey.cells.get(to)?.rect)?,
        (None, side) => {
            let side = side?;
            let (_, lo, hi) = from.rect.side(side);
            (side, lo, hi)
        }
    };
    Some((side, from.rect.side(side).0, lo, hi))
}

/// Where a door goes: the wall, the middle coordinate and the width, which shrinks to no less
/// than 700 where the planned one does not fit.
#[must_use]
pub fn seat(
    runs: &[WallRun],
    taken: &[Vec<(Mm, Mm)>],
    (side, fixed, lo, hi): (Side, Mm, Mm, Mm),
    door: &Door,
) -> Option<(usize, Mm, Mm)> {
    let mut width = door.width;
    while width >= 700 {
        for wall in on_line(runs, side.vertical(), fixed, lo, hi) {
            let taken = taken.get(wall).map_or(&[][..], Vec::as_slice);
            if let Some(at) = place(runs, wall, (lo, hi), width, door.at, taken) {
                return Some((wall, at, width));
            }
        }
        width -= 100;
    }
    None
}

/// The door from its room to a balcony, in the middle of the slab.
#[must_use]
pub fn balcony_door(balcony: &Balcony) -> Door {
    let r = balcony.rect;
    let long = if balcony.side.vertical() {
        r.y0 + r.y1
    } else {
        r.x0 + r.x1
    };
    Door {
        from: balcony.cell,
        to: None,
        side: Some(balcony.side),
        width: 1800,
        kind: DoorKind::Sliding,
        at: At::Near(long / 2),
    }
}

/// The size of a cell between the faces of its walls: along x and along y. Sides without a wall
/// (another part of the same room) lose nothing.
#[must_use]
pub fn clear_size(storey: &StoreyPlan, index: usize) -> [Mm; 2] {
    let Some(cell) = storey.cells.get(index) else {
        return [0, 0];
    };
    let r = clear_rect(storey, cell);
    [r.width(), r.depth()]
}

/// The part of a cell between the faces of its walls.
#[must_use]
pub fn clear_rect(storey: &StoreyPlan, cell: &Cell) -> crate::geom::Rect {
    let reach = |side: Side| {
        let (_, lo, hi) = cell.rect.side(side);
        let mut covered = 0;
        let mut most = 0;
        for other in &storey.cells {
            if let Some((s, a, b)) = cell.rect.shared_edge(&other.rect)
                && s == side
            {
                covered += b - a;
                most = most.max(between(cell, other).map_or(0, WallClass::reach));
            }
        }
        if covered < hi - lo { EXTERIOR } else { most }
    };
    let mut r = cell.rect;
    r.x0 += reach(Side::West);
    r.x1 -= reach(Side::East);
    r.y0 += reach(Side::South);
    r.y1 -= reach(Side::North);
    r
}

/// The parts of one side of a cell that are on the facade, as intervals.
#[must_use]
pub fn facade(storey: &StoreyPlan, cell: &Cell, side: Side) -> Vec<(Mm, Mm)> {
    let (_, lo, hi) = cell.rect.side(side);
    let mut inner: Vec<(Mm, Mm)> = storey
        .cells
        .iter()
        .filter_map(|o| cell.rect.shared_edge(&o.rect))
        .filter(|(s, _, _)| *s == side)
        .map(|(_, a, b)| (a, b))
        .collect();
    inner.sort_unstable();
    subtract((lo, hi), &inner)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::geom::Rect;

    pub(crate) fn cell(r: [Mm; 4], use_: Use, unit: u32, room: u32) -> Cell {
        Cell {
            rect: Rect::new(r[0], r[1], r[2], r[3]),
            use_,
            name: format!("{use_:?}"),
            number: room.to_string(),
            unit: Some(unit),
            room,
        }
    }

    fn storey(cells: Vec<Cell>) -> StoreyPlan {
        StoreyPlan {
            cells,
            ..StoreyPlan::default()
        }
    }

    fn count(runs: &[WallRun], class: WallClass) -> usize {
        runs.iter().filter(|w| w.class == class).count()
    }

    #[test]
    fn four_cells_give_four_outer_walls_and_a_split_crossing() {
        let s = storey(vec![
            cell([0, 0, 4000, 4000], Use::Living, 0, 0),
            cell([4000, 0, 8000, 4000], Use::Bedroom, 0, 1),
            cell([0, 4000, 4000, 8000], Use::Bedroom, 0, 2),
            cell([4000, 4000, 8000, 8000], Use::Bath, 0, 3),
        ]);
        let runs = walls(&s);
        assert_eq!(count(&runs, WallClass::Exterior), 4);
        assert_eq!(count(&runs, WallClass::Partition), 3);
        // Clockwise: outside is on the left of each outer wall.
        let mut twice = 0;
        for w in runs.iter().filter(|w| w.class == WallClass::Exterior) {
            twice += w.start[0] * w.end[1] - w.end[0] * w.start[1];
        }
        assert_eq!(twice, -2 * 64_000_000);
    }

    #[test]
    fn units_get_a_party_wall_and_one_room_none() {
        let two = |unit, room| {
            storey(vec![
                cell([0, 0, 4000, 4000], Use::Living, 0, 0),
                cell([4000, 0, 8000, 4000], Use::Living, unit, room),
            ])
        };
        assert_eq!(count(&walls(&two(1, 1)), WallClass::Party), 1);
        assert_eq!(walls(&two(0, 0)).len(), 4);
        assert_eq!(
            clear_size(&two(0, 0), 0),
            [4000 - EXTERIOR, 4000 - 2 * EXTERIOR]
        );
    }

    #[test]
    fn an_l_has_six_outer_walls() {
        let s = storey(vec![
            cell([0, 0, 10_000, 4000], Use::Living, 0, 0),
            cell([0, 4000, 4000, 10_000], Use::Bedroom, 0, 1),
        ]);
        assert_eq!(count(&walls(&s), WallClass::Exterior), 6);
    }

    #[test]
    fn places_keep_clear_of_walls_that_end_there() {
        let s = storey(vec![
            cell([0, 0, 4000, 4000], Use::Bedroom, 0, 0),
            cell([4000, 0, 8000, 4000], Use::Bedroom, 0, 1),
            cell([0, 4000, 8000, 5500], Use::Hall, 0, 2),
        ]);
        let runs = walls(&s);
        let hall = on_line(&runs, false, 4000, 0, 8000);
        assert_eq!(hall.len(), 1);
        let free = free_intervals(&runs, hall[0]);
        assert_eq!(free, vec![(425, 3890), (4110, 7575)]);
        assert_eq!(
            place(&runs, hall[0], (0, 4000), 900, At::Low, &[]),
            Some(875)
        );
        assert_eq!(
            place(&runs, hall[0], (0, 4000), 900, At::Low, &[(425, 1325)]),
            Some(1825)
        );
        assert_eq!(place(&runs, hall[0], (0, 4000), 3600, At::Low, &[]), None);
    }
}
