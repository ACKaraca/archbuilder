//! Housing estates: apartment blocks or houses on a lattice, with the distances the rules ask for.

use arc_base::Result;

use crate::apartment;
use crate::brief::{Attached, BuildingType, FullBrief, Layout, RoofKind, Shape};
use crate::geom::{Mm, Rng, Side, meters, mm};
use crate::house;
use crate::plan::{BuildingPlan, direction};
use crate::rules::Rules;
use crate::units::BALCONY;

/// The least distance between two blocks.
const LEAST_GAP: Mm = 6000;
/// The front gardens and the street between two rows of houses.
const STREET: Mm = 16_000;
/// The joint between two attached houses.
const JOINT: Mm = 50;
/// The most houses in one row.
const IN_A_ROW: usize = 6;

/// Lays out the blocks of an estate: two variants of one block in turn, so that the estate has
/// one structure and not one face.
///
/// # Errors
/// As [`apartment::block`].
pub fn estate(brief: &FullBrief, rules: &Rules, rng: &mut Rng) -> Result<Vec<BuildingPlan>> {
    // The site is for all blocks together.
    let one = FullBrief {
        site: None,
        ..brief.clone()
    };
    let first = apartment::block(&one, rules, rng)?;
    let variants = [first.clone(), first.mirrored(true)];
    let [length, depth] = variants
        .first()
        .map_or([0, 0], |v| [v.footprint.width(), v.footprint.depth()]);
    let gap = gap(brief, rules);
    // Balconies stand in the gap between rows.
    let [dx, dy] = [length + gap, depth + gap + 2 * BALCONY];
    let count = usize::try_from(brief.buildings).unwrap_or(1).max(1);
    let columns = columns(count, dx, dy);
    Ok((0..count)
        .zip(variants.iter().cycle())
        .map(|(i, variant)| {
            let mut block = variant.clone();
            block.name = named(brief.text("Block", "Blok"), i);
            block.origin = [at(i % columns, dx), at(i / columns, dy)];
            block
        })
        .collect())
}

fn at(n: usize, d: Mm) -> Mm {
    Mm::try_from(n).unwrap_or(0) * d
}

/// The name of building `i`: Block A to Block Z, then Block A2 and so on.
fn named(kind: &str, i: usize) -> String {
    let letter = u8::try_from(i % 26).map_or('A', |i| char::from(b'A' + i));
    match i / 26 {
        0 => format!("{kind} {letter}"),
        round => format!("{kind} {letter}{}", round + 1),
    }
}

/// Lays out one house, or several on a site: free, in pairs, or in rows. Two mirrored variants
/// take turns.
///
/// # Errors
/// As [`house::house`].
pub fn houses(brief: &FullBrief, rules: &Rules, rng: &mut Rng) -> Result<Vec<BuildingPlan>> {
    let count = usize::try_from(brief.buildings).unwrap_or(1).max(1);
    let one = FullBrief {
        // The site is for all houses together, and attached ones have no room for a wing.
        site: brief.site.filter(|_| count == 1),
        shape: if count > 1 && brief.attached != Attached::Detached {
            Shape::Bar
        } else {
            brief.shape
        },
        ..brief.clone()
    };
    let mut first = house::house(&one, rules, rng)?;
    if count == 1 {
        return Ok(vec![first]);
    }
    let in_group = in_group(brief);
    if in_group > 1 {
        // The roofs of attached houses may not reach over each other.
        first.roof = RoofKind::Flat;
    }
    let variants = [first.clone(), first.mirrored(true)];
    let [length, depth] = variants
        .first()
        .map_or([0, 0], |v| [v.footprint.width(), v.footprint.depth()]);
    let step = length + JOINT;
    let in_group = in_group.min(count);
    let dx = at(in_group, step) + gap(brief, rules);
    let dy = depth + STREET;
    let columns = columns(count.div_ceil(in_group), dx, dy);
    Ok((0..count)
        .zip(variants.iter().cycle())
        .map(|(i, variant)| {
            let mut house = variant.clone();
            let (group, place) = (i / in_group, i % in_group);
            house.name = named(brief.text("House", "Ev"), i);
            house.origin = [
                at(group % columns, dx) + at(place, step),
                at(group / columns, dy),
            ];
            if place > 0 {
                house.blind.push(Side::West);
            }
            if place + 1 < in_group && i + 1 < count {
                house.blind.push(Side::East);
            }
            house
        })
        .collect())
}

/// How many houses stand wall to wall.
fn in_group(brief: &FullBrief) -> usize {
    match brief.attached {
        _ if brief.building_type != BuildingType::House => 1,
        Attached::Detached => 1,
        Attached::Twin => 2,
        Attached::Row => IN_A_ROW,
    }
}

/// The turn of the blocks of a zigzag, to one side and the other.
const ZIGZAG: i32 = 20;
/// The least width of an open court.
const COURT: Mm = 20_000;
/// The least distance from the middle of an arc to its blocks, and the turn from one block to
/// the next with the widest arc.
const ARC: (Mm, i32, i32) = (15_000, 30, 180);

/// A block, or a group of attached houses: where its middle is and how far it is turned.
type Spot = ([Mm; 2], i32);

fn turned([x, y]: [Mm; 2], degrees: i32) -> [Mm; 2] {
    let [cos, sin] = direction(degrees);
    let [x, y] = [meters(x), meters(y)];
    [mm(x * cos - y * sin), mm(x * sin + y * cos)]
}

/// Lays out `buildings`, which stand in rows, as the brief asks: in a zigzag, around a court or
/// along an arc, and all of them turned. Their distances stay at least those of rows.
pub fn lay(buildings: &mut [BuildingPlan], brief: &FullBrief, rules: &Rules) {
    let size = if buildings.len() > 1 {
        in_group(brief)
    } else {
        1
    };
    let groups = buildings.len().div_ceil(size);
    if groups > 1 && brief.layout != Layout::Rows {
        // All groups are as long as the first, which is whole.
        let (length, middle) = {
            let first = &buildings[..size];
            let Some(f) = first.first().map(|b| b.footprint) else {
                return;
            };
            let (from, to) = first.iter().fold((Mm::MAX, Mm::MIN), |(from, to), b| {
                let f = b.footprint;
                (from.min(b.origin[0] + f.x0), to.max(b.origin[0] + f.x1))
            });
            (
                [to - from, f.depth()],
                [(from + to) / 2, f.y0 + f.depth() / 2],
            )
        };
        let gap = gap(brief, rules)
            + if brief.building_type == BuildingType::House {
                0
            } else {
                2 * BALCONY
            };
        let spots = spots(groups, length, gap, brief.layout);
        for (group, (at, turn)) in buildings.chunks_mut(size).zip(spots) {
            // The place of the group in its row.
            let row = group.first().map_or([0; 2], |b| b.origin);
            for b in group {
                let from = [
                    b.origin[0] - row[0] - middle[0],
                    b.origin[1] - row[1] - middle[1],
                ];
                let [x, y] = turned(from, turn);
                b.origin = [at[0] + x, at[1] + y];
                b.turn = turn;
            }
        }
    }
    if brief.turn == 0 && brief.layout == Layout::Rows {
        return;
    }
    for b in &mut *buildings {
        b.origin = turned(b.origin, brief.turn);
        b.turn = (b.turn + brief.turn).rem_euclid(360);
    }
    // The site begins at the origin.
    let corners = buildings.iter().flat_map(BuildingPlan::corners);
    let low = corners.fold([f64::INFINITY; 2], |low, c| {
        [low[0].min(c[0]), low[1].min(c[1])]
    });
    for b in buildings {
        b.origin = [b.origin[0] - mm(low[0]), b.origin[1] - mm(low[1])];
    }
}

/// Where `count` blocks of the size `[length, depth]` stand with at least `gap` between them.
fn spots(count: usize, [length, depth]: [Mm; 2], gap: Mm, layout: Layout) -> Vec<Spot> {
    let whole = |n: usize| i32::try_from(n).unwrap_or(0);
    let columns = columns(count, length + gap, depth + gap);
    // The sides of a court in the order they are taken: far, right, left, near.
    let side_of = |i: usize| if count == 2 { i * 3 } else { i % 4 };
    let on_side = |side: usize| (0..count).filter(|i| side_of(*i) == side).count();
    let across = on_side(0).max(on_side(3)).max(1);
    let along = on_side(1).max(on_side(2)).max(1);
    let arc = (ARC.1 * (whole(count) - 1)).min(ARC.2);
    let try_with = |more: Mm| -> Vec<Spot> {
        (0..count)
            .map(|i| match layout {
                Layout::Rows | Layout::Zigzag => {
                    let (column, row) = (i % columns, i / columns);
                    let turn = if (column + row) % 2 == 0 {
                        ZIGZAG
                    } else {
                        -ZIGZAG
                    };
                    let turn = if layout == Layout::Rows { 0 } else { turn };
                    let x = at(column, length + gap + more);
                    ([x, at(row, depth + gap + more)], turn)
                }
                Layout::Court => {
                    let step = length + gap;
                    let wide = (at(across, step) - gap).max(COURT) + 2 * more;
                    let deep = (at(along, step) - gap).max(COURT) + 2 * more;
                    let side = side_of(i);
                    // From the middle of the side to both ends.
                    let place = 2 * at(i / 4, step) - at(on_side(side) - 1, step);
                    match side {
                        0 => ([place / 2, (deep + depth) / 2], 0),
                        1 => ([(wide + depth) / 2, place / 2], 270),
                        2 => ([-(wide + depth) / 2, place / 2], 90),
                        _ => ([place / 2, -(deep + depth) / 2], 180),
                    }
                }
                Layout::Arc => {
                    // From the left to the right, the middle of the arc straight behind.
                    let turn = arc / 2 - arc * whole(i) / (whole(count) - 1).max(1);
                    (turned([0, ARC.0 + more + depth / 2], turn), turn)
                }
            })
            .collect()
    };
    // Every step moves the blocks apart, so one of the first is wide enough.
    let mut more = 0;
    loop {
        let spots = try_with(more);
        let corners: Vec<_> = spots.iter().map(|s| corners(*s, [length, depth])).collect();
        let pairs = corners.iter().enumerate();
        let near = pairs
            .flat_map(|(i, a)| corners[i + 1..].iter().map(move |b| distance(a, b)))
            .fold(f64::INFINITY, f64::min);
        if near >= meters(gap) - 1.0e-3 || more > 2_000_000 {
            return spots;
        }
        more += 500;
    }
}

fn corners((at, turn): Spot, [length, depth]: [Mm; 2]) -> [[f64; 2]; 4] {
    [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(|[x, y]| {
        let [dx, dy] = turned([x * length / 2, y * depth / 2], turn);
        [meters(at[0] + dx), meters(at[1] + dy)]
    })
}

/// The distance between two rectangles given by their corners counterclockwise; 0 when they meet.
fn distance(a: &[[f64; 2]; 4], b: &[[f64; 2]; 4]) -> f64 {
    let sides = |r: &[[f64; 2]; 4]| std::array::from_fn::<_, 4, _>(|i| (r[i], r[(i + 1) % 4]));
    let beyond = |(p, q): ([f64; 2], [f64; 2]), c: [f64; 2]| {
        let (d, e) = ([q[0] - p[0], q[1] - p[1]], [c[0] - p[0], c[1] - p[1]]);
        d[0] * e[1] - d[1] * e[0] < 0.0
    };
    // Rectangles that do not meet lie on two sides of a line along one of their sides.
    let apart = |r: &[[f64; 2]; 4], other: &[[f64; 2]; 4]| {
        sides(r)
            .into_iter()
            .any(|side| other.iter().all(|c| beyond(side, *c)))
    };
    if !apart(a, b) && !apart(b, a) {
        return 0.0;
    }
    let near = |r: &[[f64; 2]; 4], other: &[[f64; 2]; 4]| {
        let to_side = |c: [f64; 2], (p, q): ([f64; 2], [f64; 2])| {
            let d = [q[0] - p[0], q[1] - p[1]];
            let along = ((c[0] - p[0]) * d[0] + (c[1] - p[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]);
            let t = along.clamp(0.0, 1.0);
            (c[0] - p[0] - d[0] * t).hypot(c[1] - p[1] - d[1] * t)
        };
        let all = sides(r).into_iter();
        all.flat_map(|s| other.iter().map(move |c| to_side(*c, s)))
            .fold(f64::INFINITY, f64::min)
    };
    near(a, b).min(near(b, a))
}

/// The distance between two blocks: the side distance of each.
#[must_use]
pub fn gap(brief: &FullBrief, rules: &Rules) -> Mm {
    let above = f64::from(brief.storeys.saturating_sub(4));
    let side = rules.num("setback.side") + above * rules.num("setback.per_storey_above_4");
    ((2 * mm(side) + 99) / 100 * 100).max(LEAST_GAP)
}

/// The number of columns that makes the site closest to a square.
fn columns(count: usize, dx: Mm, dy: Mm) -> usize {
    (1..=count)
        .min_by_key(|c| {
            let side = |n: usize, d: Mm| Mm::try_from(n).unwrap_or(1) * d;
            side(*c, dx).max(side(count.div_ceil(*c), dy))
        })
        .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_of_every_layout_stand_apart_and_look_to_the_middle() {
        for layout in [Layout::Zigzag, Layout::Court, Layout::Arc] {
            for count in 2..13 {
                let size = [24_000, 12_000];
                let spots = spots(count, size, 6000, layout);
                assert_eq!(spots.len(), count);
                let all: Vec<_> = spots.iter().map(|s| corners(*s, size)).collect();
                for (i, a) in all.iter().enumerate() {
                    for b in &all[i + 1..] {
                        assert!(distance(a, b) > 5.99, "{layout:?} {count}");
                    }
                }
                // No more room than needed: the next block is near.
                let near = all[1..].iter().map(|b| distance(&all[0], b));
                assert!(
                    near.fold(f64::INFINITY, f64::min) < 60.0,
                    "{layout:?} {count}"
                );
                if layout != Layout::Zigzag {
                    for (at, turn) in &spots {
                        let [x, y] = turned([0, -1000], *turn);
                        assert!(
                            at[0] * x + at[1] * y < 0,
                            "{layout:?} {count} {at:?} {turn}"
                        );
                    }
                }
            }
        }
        // Rectangles that cross have no distance.
        let cross = [([0, 0], 0), ([0, 0], 45)].map(|s| corners(s, [10_000, 2000]));
        assert!(distance(&cross[0], &cross[1]) < 1.0e-9);
    }
}
