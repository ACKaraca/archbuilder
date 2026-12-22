//! Shops on the ground storey of a block, in the place of the dwellings toward the street. The
//! walls between the rooms of such a dwelling go; one of its wet rooms, which stands under those
//! of the storeys above, stays as the toilet. The door to the common corridor goes too: a shop is
//! entered from the street only.

use crate::brief::FullBrief;
use crate::geom::{Mm, Rect, Side};
use crate::names;
use crate::plan::{BuildingPlan, DoorKind, StoreyPlan, Use};
use crate::walls::{self, At};

/// The least width of a shop.
const LEAST: Mm = 4000;
/// The least width of a part of a room that a wall between two shops cuts.
const PART: Mm = 1200;
/// The width of the toilet that a kitchen or another inner room makes room for.
const TOILET: Mm = 1700;
/// The width of the entrance.
const ENTRANCE: Mm = 1800;
/// Up to this width the entrance of a shop is at the end of its front, and one window beside it.
const NARROW: Mm = 4800;
/// A shop gets an entrance for each such length of its front, so that none is far.
const PER_ENTRANCE: Mm = 10_000;

/// A shop that goes through a block of more than this depth has a door at the back too.
const DEEP: Mm = 12_000;

/// A dwelling on the street side: its number and the interval it takes there.
struct Slot {
    unit: u32,
    lo: Mm,
    hi: Mm,
}

impl Slot {
    /// The interval of part `i` of `n` of the same width, moved to a wall of the rooms where one
    /// is near.
    fn cut(&self, storey: &StoreyPlan, vertical: bool, i: Mm, n: Mm) -> Option<Mm> {
        let ideal = self.lo + (self.hi - self.lo) * i / n;
        let cells = || storey.cells.iter().filter(|c| c.unit == Some(self.unit));
        let free = |at: Mm| {
            cells().all(|c| {
                let (lo, hi) = across(&c.rect, vertical);
                at <= lo
                    || at >= hi
                    || !matches!(c.use_, Use::Wc | Use::Bath) && at - lo >= PART && hi - at >= PART
            })
        };
        let wall = |at: Mm| cells().any(|c| across(&c.rect, vertical).0 == at);
        // Two walls that meet the core side by side would overlap, and leave no closed room.
        let clear = |at: Mm| {
            let core = storey.cells.iter().filter(|c| c.unit.is_none());
            core.map(|c| across(&c.rect, vertical))
                .all(|(lo, hi)| [lo, hi].iter().all(|l| !(1..300).contains(&(at - l).abs())))
        };
        (-20..=20)
            .map(|k| ideal + k * 100)
            .chain(cells().map(|c| across(&c.rect, vertical).0))
            .filter(|at| free(*at) && clear(*at) && (at - ideal).abs() <= 2000)
            .min_by_key(|at| (at - ideal).abs() + if wall(*at) { 0 } else { 1000 })
    }
}

/// The interval of a rectangle along a facade that runs along y (`vertical`) or x.
fn across(r: &Rect, vertical: bool) -> (Mm, Mm) {
    if vertical { (r.y0, r.y1) } else { (r.x0, r.x1) }
}

/// The dwellings with a front on `side` of the footprint, in order.
fn slots(plan: &BuildingPlan, storey: &StoreyPlan, side: Side) -> Vec<Slot> {
    let line = plan.footprint.side(side).0;
    let mut out: Vec<Slot> = Vec::new();
    for cell in &storey.cells {
        let (Some(unit), (fixed, lo, hi)) = (cell.unit, cell.rect.side(side)) else {
            continue;
        };
        if fixed != line {
            continue;
        }
        match out.iter_mut().find(|s| s.unit == unit) {
            Some(slot) => (slot.lo, slot.hi) = (slot.lo.min(lo), slot.hi.max(hi)),
            None => out.push(Slot { unit, lo, hi }),
        }
    }
    out.sort_by_key(|s| s.lo);
    out
}

/// Makes the shops of the brief on the ground storey of a block: as many as it asks for, else one
/// in the place of each dwelling toward the street. A wide dwelling makes two or more. Without a
/// side for the street it is where most dwellings look; with one, the shops that find no place
/// there take dwellings of the other sides. Gives how many there are.
pub fn on_the_ground(brief: &FullBrief, plan: &mut BuildingPlan, street: Option<Side>) -> usize {
    let Some(mut storey) = plan.storeys.first().cloned() else {
        return 0;
    };
    let front = |side: Side| -> Mm {
        let slots = slots(plan, &storey, side);
        slots.iter().map(|s| s.hi - s.lo).sum()
    };
    // The street is to the south unless hardly anything looks there.
    let sides = [Side::West, Side::East, Side::North, Side::South];
    let most = || sides.into_iter().max_by_key(|s| front(*s));
    let given = street.is_some();
    let Some(street) = street.or_else(most) else {
        return 0;
    };
    let slots = slots(plan, &storey, street);
    let wanted = match usize::try_from(brief.shop_count).unwrap_or(0) {
        0 => slots.len(),
        n => n,
    };
    let mut parts: Vec<Mm> = (0..slots.len()).map(|i| Mm::from(i < wanted)).collect();
    let mut made = slots.len().min(wanted);
    while made < wanted {
        let wide = |(slot, n): (&Slot, &Mm)| (slot.hi - slot.lo) / (n + 1);
        let next = (0..slots.len())
            .filter(|i| slots.iter().zip(&parts).nth(*i).map_or(0, wide) >= LEAST)
            .max_by_key(|i| slots.iter().zip(&parts).nth(*i).map_or(0, wide));
        let Some(n) = next.and_then(|i| parts.get_mut(i)) else {
            break;
        };
        *n += 1;
        made += 1;
    }
    let mut shops = 0;
    for (slot, most) in slots.iter().zip(parts) {
        for n in (1..=most).rev() {
            let mut now = storey.clone();
            if let Some(more) = shop(&mut now, slot, street, n) {
                storey = now;
                shops += more;
                break;
            }
        }
    }
    for side in sides.into_iter().filter(|s| given && *s != street) {
        for slot in self::slots(plan, &storey, side) {
            let mut now = storey.clone();
            let free = shops < wanted && !storey.shops().any(|s| s == slot.unit);
            if free && let Some(more) = shop(&mut now, &slot, side, 1) {
                storey = now;
                shops += more;
            }
        }
    }
    if shops > 0 {
        name(brief, &mut storey, shops);
        if let Some(ground) = plan.storeys.first_mut() {
            *ground = storey;
        }
        count_dwellings(plan);
    }
    shops
}

/// The number of dwellings above the ground storey, and on it.
pub(crate) fn dwellings(plan: &BuildingPlan) -> (u32, u32) {
    let count = |storeys: &[StoreyPlan]| {
        let on = storeys.iter().map(|s| s.dwellings().len()).sum::<usize>();
        u32::try_from(on).unwrap_or(0)
    };
    match plan.storeys.split_first() {
        Some((ground, above)) => (count(above), count(std::slice::from_ref(ground))),
        None => (0, 0),
    }
}

/// Makes storage rooms for all of the dwellings of the ground storey after the first `keep`.
pub(crate) fn store(brief: &FullBrief, plan: &mut BuildingPlan, keep: u32) {
    let keep = usize::try_from(keep).unwrap_or(usize::MAX);
    let Some(s) = plan.storeys.first_mut() else {
        return;
    };
    let units: Vec<u32> = s.dwellings().into_iter().skip(keep).collect();
    if units.is_empty() {
        return;
    }
    for (n, unit) in units.iter().enumerate() {
        let own = |s: &StoreyPlan, i: usize| s.cells.get(i).is_some_and(|c| c.unit == Some(*unit));
        let doors = std::mem::take(&mut s.doors);
        // Only the way in from the corridor stays.
        let stays = |s: &StoreyPlan, d: &crate::plan::Door| match d.to {
            Some(to) => !(own(s, d.from) && own(s, to)),
            None => !own(s, d.from),
        };
        s.doors = doors.into_iter().filter(|d| stays(s, d)).collect();
        let balconies = std::mem::take(&mut s.balconies);
        s.balconies = balconies.into_iter().filter(|b| !own(s, b.cell)).collect();
        let room = s.cells.iter().map(|c| c.room + 1).max().unwrap_or(0);
        let name = brief.text("Storage", "Depo");
        let name = if units.len() > 1 {
            names::numbered(name, n + 1)
        } else {
            name.to_owned()
        };
        for cell in s.cells.iter_mut().filter(|c| c.unit == Some(*unit)) {
            (cell.use_, cell.room, cell.unit) = (Use::Storage, room, None);
            cell.name.clone_from(&name);
        }
        unite(s, room, false);
    }
    s.number_rooms(101);
    count_dwellings(plan);
}

/// Makes `n` shops of a dwelling; `None` when one of them would have no toilet.
fn shop(s: &mut StoreyPlan, slot: &Slot, street: Side, n: Mm) -> Option<usize> {
    let vertical = street.vertical();
    let own: Vec<usize> = (0..s.cells.len())
        .filter(|i| s.cells.get(*i).is_some_and(|c| c.unit == Some(slot.unit)))
        .collect();
    s.doors
        .retain(|d| !own.contains(&d.from) && !d.to.is_some_and(|to| own.contains(&to)));
    s.balconies.retain(|b| !own.contains(&b.cell));
    let cuts: Vec<Mm> = (1..n)
        .map(|i| slot.cut(s, vertical, i, n))
        .collect::<Option<_>>()?;
    let mut lines = vec![slot.lo];
    lines.extend(&cuts);
    lines.push(slot.hi);
    if lines.windows(2).any(|w| w[1] - w[0] < LEAST - 500) {
        return None;
    }
    for at in &cuts {
        split(s, slot.unit, vertical, *at);
    }
    let line = s
        .cells
        .iter()
        .filter(|c| c.unit == Some(slot.unit))
        .map(|c| c.rect.side(street).0);
    let line = if street.upward() {
        line.max()
    } else {
        line.min()
    }?;
    let first = s.cells.iter().filter_map(|c| c.unit).max()? + 1;
    for (unit, bay) in (first..).zip(lines.windows(2)) {
        let mine = |s: &StoreyPlan| -> Vec<usize> {
            let inside = |c: &crate::plan::Cell| {
                let (lo, hi) = across(&c.rect, vertical);
                // The dwelling can be wider behind the stair than toward the street.
                let from = lo >= bay[0] || bay[0] == slot.lo;
                let to = hi <= bay[1] || bay[1] == slot.hi;
                c.unit == Some(slot.unit) && from && to
            };
            (0..s.cells.len())
                .filter(|i| s.cells.get(*i).is_some_and(inside))
                .collect()
        };
        let wet = toilet(s, &mine(s), street, line)?;
        let cells = mine(s);
        let room = s.cells.iter().map(|c| c.room + 1).max()?;
        for &i in &cells {
            let cell = s.cells.get_mut(i)?;
            cell.unit = Some(unit);
            (cell.use_, cell.room) = if i == wet {
                (Use::Wc, room + 1)
            } else {
                (Use::Shop, room)
            };
        }
        unite(s, room, vertical);
        let cells: Vec<usize> = (0..s.cells.len())
            .filter(|i| s.cells.get(*i).is_some_and(|c| c.unit == Some(unit)))
            .collect();
        let wet = cells
            .iter()
            .copied()
            .find(|i| s.cells.get(*i).is_some_and(|c| c.use_ == Use::Wc))?;
        let fronts: Vec<(usize, Mm, Mm)> = cells
            .iter()
            .filter_map(|i| Some((*i, s.cells.get(*i)?.rect.side(street))))
            .filter(|(i, (fixed, lo, hi))| *i != wet && *fixed == line && hi - lo >= ENTRANCE + 200)
            .map(|(i, (_, lo, hi))| (i, lo, hi))
            .collect();
        let entrances = 1 + (bay[1] - bay[0]) / PER_ENTRANCE;
        for i in 0..entrances {
            let at = bay[0] + (bay[1] - bay[0]) * (2 * i + 1) / (2 * entrances);
            let (cell, ..) = fronts
                .iter()
                .min_by_key(|(_, lo, hi)| (at.clamp(*lo, *hi) - at).abs())?;
            let place = if bay[1] - bay[0] <= NARROW {
                At::Low
            } else {
                At::Near(at)
            };
            s.outer_door(*cell, street, ENTRANCE, DoorKind::Double, place);
        }
        back_door(s, &cells, wet, street, line);
        let rect = s.cells.get(wet)?.rect;
        let beside = |i: &usize| {
            let cell = s.cells.get(*i).filter(|c| c.use_ == Use::Shop)?;
            cell.rect.shared_edge(&rect).map(|(_, lo, hi)| hi - lo)
        };
        let back = cells.iter().copied().max_by_key(beside)?;
        beside(&back)?;
        s.door(back, wet, 800, DoorKind::Single, At::Middle);
    }
    usize::try_from(n).ok()
}

/// Gives a shop that goes through a deep block a door on the side away from the street.
fn back_door(s: &mut StoreyPlan, cells: &[usize], wet: usize, street: Side, line: Mm) {
    let back = street.opposite();
    let edges = s.cells.iter().map(|c| c.rect.side(back).0);
    let Some(behind) = edges.max_by_key(|at| (at - line).abs()) else {
        return;
    };
    let wide = |i: &usize| {
        let edge = s.cells.get(*i).map(|c| c.rect.side(back));
        edge.is_some_and(|(at, lo, hi)| at == behind && hi - lo >= ENTRANCE)
    };
    let cell = cells.iter().copied().find(|i| *i != wet && wide(i));
    if let Some(cell) = cell.filter(|_| (behind - line).abs() > DEEP) {
        s.outer_door(cell, back, 1000, DoorKind::Single, At::Middle);
    }
}

/// Makes one cell of those of a room that make a rectangle together, first of those side by side
/// along y (`vertical`) or x, so that the rooms that were there leave no trace in the windows and
/// the furniture.
fn unite(s: &mut StoreyPlan, room: u32, vertical: bool) {
    let next = |s: &StoreyPlan| {
        let own: Vec<(usize, Rect)> = (s.cells.iter().enumerate())
            .filter(|(_, c)| c.room == room)
            .map(|(i, c)| (i, c.rect))
            .collect();
        [vertical, !vertical].into_iter().find_map(|v| {
            own.iter().find_map(|(a, one)| {
                let meets = |r: &Rect| {
                    across(one, !v) == across(r, !v) && across(one, v).1 == across(r, v).0
                };
                let (b, _) = own.iter().find(|(_, r)| meets(r))?;
                Some((*a, *b))
            })
        })
    };
    while let Some((a, b)) = next(s) {
        let gone = s.cells.remove(b);
        let kept = a - usize::from(a > b);
        let moved = |i: usize| {
            if i == b { kept } else { i - usize::from(i > b) }
        };
        if let Some(cell) = s.cells.get_mut(kept) {
            (cell.rect.x1, cell.rect.y1) = (gone.rect.x1, gone.rect.y1);
        }
        for door in &mut s.doors {
            door.from = moved(door.from);
            door.to = door.to.map(moved);
        }
        for balcony in &mut s.balconies {
            balcony.cell = moved(balcony.cell);
        }
    }
}

/// Cuts the rooms of a dwelling in two along a line.
fn split(s: &mut StoreyPlan, unit: u32, vertical: bool, at: Mm) {
    let mut rest = Vec::new();
    for cell in s.cells.iter_mut().filter(|c| c.unit == Some(unit)) {
        let (lo, hi) = across(&cell.rect, vertical);
        if lo < at && at < hi {
            let mut other = cell.clone();
            if vertical {
                (cell.rect.y1, other.rect.y0) = (at, at);
            } else {
                (cell.rect.x1, other.rect.x0) = (at, at);
            }
            rest.push(other);
        }
    }
    s.cells.extend(rest);
}

/// The cell that becomes the toilet of a shop: a toilet or a small bathroom away from the street,
/// else a part of the kitchen or of another room there.
fn toilet(s: &mut StoreyPlan, cells: &[usize], street: Side, line: Mm) -> Option<usize> {
    let inner = |use_: Use| {
        cells
            .iter()
            .filter_map(|i| Some((*i, s.cells.get(*i)?)))
            .filter(move |(_, c)| c.use_ == use_ && c.rect.side(street).0 != line)
            .min_by_key(|(_, c)| c.rect.area())
            .map(|(i, _)| i)
    };
    if let Some(found) = inner(Use::Wc).or_else(|| inner(Use::Bath)) {
        return Some(found);
    }
    let wide = |i: &usize| {
        let cell = s.cells.get(*i)?;
        let (lo, hi) = across(&cell.rect, street.vertical());
        let deep = cell.rect.area() / (hi - lo).max(1);
        (cell.rect.side(street).0 != line && hi - lo >= PART && deep >= PART).then_some(deep)
    };
    let given = inner(Use::Kitchen).filter(|i| wide(i).is_some());
    let given = given.or_else(|| {
        let inner = cells.iter().copied().filter(|i| wide(i).is_some());
        inner.min_by_key(wide)
    })?;
    let whole = s.cells.get(given)?.clone();
    let (lo, hi) = across(&whole.rect, street.vertical());
    if hi - lo > TOILET + PART {
        let mut rest = whole;
        let cell = s.cells.get_mut(given)?;
        if street.vertical() {
            (cell.rect.y1, rest.rect.y0) = (lo + TOILET, lo + TOILET);
        } else {
            (cell.rect.x1, rest.rect.x0) = (lo + TOILET, lo + TOILET);
        }
        s.cells.push(rest);
    }
    Some(given)
}

/// Names and numbers the rooms of the shops, which have the highest dwelling numbers.
fn name(brief: &FullBrief, s: &mut StoreyPlan, shops: usize) {
    let mut units: Vec<u32> = s.shops().collect();
    units.sort_unstable();
    units.dedup();
    for (i, unit) in units.iter().enumerate() {
        let shop = brief.text("Shop", "Dükkan");
        let shop = if shops > 1 {
            names::numbered(shop, i + 1)
        } else {
            shop.to_owned()
        };
        for cell in s.cells.iter_mut().filter(|c| c.unit == Some(*unit)) {
            cell.name = if cell.use_ == Use::Shop {
                shop.clone()
            } else {
                "WC".to_owned()
            };
        }
    }
    s.number_rooms(101);
}

/// Numbers the dwellings from the ground up without gaps, and the shops after them.
fn count_dwellings(plan: &mut BuildingPlan) {
    let shops: Vec<u32> = plan.storeys.iter().flat_map(StoreyPlan::shops).collect();
    let mut units: Vec<(bool, usize, u32)> = Vec::new();
    for (k, storey) in plan.storeys.iter().enumerate() {
        for unit in storey.cells.iter().filter_map(|c| c.unit) {
            let shop = k == 0 && shops.contains(&unit);
            if !units.contains(&(shop, k, unit)) {
                units.push((shop, k, unit));
            }
        }
    }
    units.sort_unstable();
    for (k, storey) in plan.storeys.iter_mut().enumerate() {
        for cell in &mut storey.cells {
            let at = units
                .iter()
                .position(|(_, storey, unit)| *storey == k && Some(*unit) == cell.unit);
            cell.unit = at.and_then(|at| u32::try_from(at).ok());
        }
    }
}

impl StoreyPlan {
    /// The numbers of the shops, one for each cell of a shop.
    pub(crate) fn shops(&self) -> impl Iterator<Item = u32> {
        let shops = self.cells.iter().filter(|c| c.use_ == Use::Shop);
        shops.filter_map(|c| c.unit)
    }

    /// The numbers of the dwellings, in order.
    fn dwellings(&self) -> Vec<u32> {
        let shops: Vec<u32> = self.shops().collect();
        let units = self.cells.iter().filter_map(|c| c.unit);
        let units: std::collections::BTreeSet<u32> = units.filter(|u| !shops.contains(u)).collect();
        units.into_iter().collect()
    }

    /// The shops without an entrance on the side of the street, each by one of its cells.
    pub(crate) fn shops_off(&self, street: Side) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for (i, cell) in self.cells.iter().enumerate() {
            let entrance = |d: &crate::plan::Door| {
                d.side == Some(street) && d.to.is_none() && self.room_of(d.from) == cell.room
            };
            let known = |k: &usize| self.cells.get(*k).is_some_and(|c| c.unit == cell.unit);
            if cell.use_ == Use::Shop && !self.doors.iter().any(entrance) && !out.iter().any(known)
            {
                out.push(i);
            }
        }
        out
    }

    /// Whether the side `side` of a cell looks to the street of its shop: where its entrance is.
    pub(crate) fn shop_front(&self, cell: &crate::plan::Cell, side: Side) -> bool {
        cell.use_ == Use::Shop
            && self.doors.iter().any(|d| {
                d.side == Some(side) && d.to.is_none() && self.room_of(d.from) == cell.room
            })
            && !walls::facade(self, cell, side).is_empty()
    }
}
