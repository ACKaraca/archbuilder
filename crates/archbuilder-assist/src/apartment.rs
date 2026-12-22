//! Apartment blocks. Floors with three or more dwellings have them on both sides of a corridor;
//! floors with two have them left and right of a stair hall, each with a facade to both sides.

use arc_base::{Error, Result};

use crate::brief::FullBrief;
use crate::check::longest_way;
use crate::core::Core;
use crate::error::codes;
use crate::geom::{Mm, Rect, Rng, Side, mm};
use crate::names;
use crate::plan::{BuildingPlan, DoorKind, StoreyPlan, Use};
use crate::rules::Rules;
use crate::spine::{Bay, fill};
use crate::units::{self, DEPTH, Row, apportion, dwelling};
use crate::walls::{At, PARTY};

/// From the gable to the middle of the stair: beyond it, a dwelling with its entrance beside the
/// living room at the gable is too far from the stair.
const FAR: Mm = 14_500;
/// The longest block with one corridor.
const MAX_LENGTH: Mm = 62_000;
/// The most dwellings on one floor.
const MAX_PER_FLOOR: u32 = 12;
/// Grid lines run in the inner leaf of the outer walls.
const GRID: Mm = 250;

/// The most storeys added when a storey cannot take its share of the dwellings.
const MORE_STOREYS: u32 = 4;

/// Lays out one block; with more storeys when the dwellings do not fit in those asked for.
///
/// # Errors
/// `ab.assist.program_too_large` when a storey cannot take its share of the dwellings.
pub fn block(brief: &FullBrief, rules: &Rules, rng: &mut Rng) -> Result<BuildingPlan> {
    let reverse = rng.flip();
    let plan = (0..=MORE_STOREYS)
        .find_map(|more| {
            let brief = FullBrief {
                storeys: brief.storeys + more,
                ..brief.clone()
            };
            fitted(&brief, rules, reverse)
        })
        .ok_or_else(|| too_large(brief))?;
    Ok(if rng.flip() {
        plan.mirrored(true)
    } else {
        plan
    })
}

/// A block of the storeys of the brief; `None` when the dwellings do not fit.
fn fitted(brief: &FullBrief, rules: &Rules, reverse: bool) -> Option<BuildingPlan> {
    let per_floor = brief.units.div_ceil(brief.storeys).max(2);
    let tall = mm(brief.storey_height) * i64::from(brief.storeys)
        > rules.mm("residential.one_stair.max_height");
    if per_floor > MAX_PER_FLOOR {
        return None;
    }
    if !tall {
        // With one stair the last doors of a long corridor are too far from it.
        let one = if per_floor == 2 {
            crate::pair::pair(brief, rules).ok()
        } else {
            corridor(brief, rules, per_floor, reverse, false)
                .ok()
                .filter(|p| longest_way(p) <= rules.mm("egress.residential.single"))
        };
        if one.is_some() {
            return one;
        }
    }
    // Two stairs need a corridor, and a corridor needs more than two dwellings.
    (per_floor.max(4)..=per_floor.max(6))
        .find_map(|n| corridor(brief, rules, n, reverse, true).ok())
}

fn too_large(brief: &FullBrief) -> Error {
    Error::new(codes::PROGRAM_TOO_LARGE)
        .with_detail("units", i64::from(brief.units))
        .with_detail("storeys", i64::from(brief.storeys))
}

/// The number of elevators a block needs.
#[must_use]
pub fn elevators(brief: &FullBrief, rules: &Rules) -> Mm {
    let storeys = f64::from(brief.storeys);
    if storeys < rules.num("elevator.min_storeys") {
        0
    } else if storeys >= rules.num("elevator.second.min_storeys")
        || f64::from(brief.units) >= rules.num("elevator.second.min_units")
    {
        2
    } else {
        1
    }
}

/// The dwellings of a floor in its three rows, as numbers of bedrooms from west to east.
struct Floor {
    south: Vec<u32>,
    west: Vec<u32>,
    east: Vec<u32>,
    length: Mm,
    south_widths: Vec<Mm>,
    west_widths: Vec<Mm>,
    east_widths: Vec<Mm>,
    /// What a row lacks to the length: a storage room at its east end.
    south_rest: Mm,
    north_rest: Mm,
}

fn corridor(
    brief: &FullBrief,
    rules: &Rules,
    per_floor: u32,
    reverse: bool,
    two: bool,
) -> Result<BuildingPlan> {
    let count = usize::try_from(brief.storeys).unwrap_or(1);
    let height = mm(brief.storey_height);
    let core = Core::new(
        brief,
        rules,
        rules.mm("stair.min_width.residential").max(1200),
        900,
        elevators(brief, rules),
    );
    let second = if two { core.stair.cell_width } else { 0 };
    let counts = apportion(per_floor, &brief.unit_mix);
    let mut sizes: Vec<u32> = counts
        .iter()
        .zip(&brief.unit_mix)
        .flat_map(|(n, share)| std::iter::repeat_n(share.bedrooms, *n as usize))
        .collect();
    if reverse {
        sizes.reverse();
    }
    let floor = split(&sizes, core.width() + second, two).ok_or_else(|| too_large(brief))?;
    if floor.length > MAX_LENGTH {
        return Err(too_large(brief));
    }
    let clear = rules.mm("corridor.min_width.residential").max(1500);
    let ya = DEPTH;
    let yb = ya + clear + PARTY;
    let depth = yb + DEPTH;
    let core_x = floor.west_widths.iter().sum::<Mm>();
    let second_x = floor.length - second;
    let storeys = (0..count)
        .map(|k| {
            let mut s = StoreyPlan {
                name: names::storey(brief, k),
                elevation: height * Mm::try_from(k).unwrap_or(0),
                height,
                ..StoreyPlan::default()
            };
            storey(brief, &floor, &core, &mut s, k, [ya, yb, depth], two);
            s
        })
        .collect();
    let mut stairs = core.stairs(count, core_x, [yb, depth]);
    if two {
        stairs.extend(core.stairs(count, second_x, [yb, depth]));
    }
    let mut grid_x = vec![GRID];
    let mut x = 0;
    for w in floor
        .south_widths
        .iter()
        .take(floor.south_widths.len().saturating_sub(1))
    {
        x += w;
        grid_x.push(x);
    }
    grid_x.push(floor.length - GRID);
    Ok(BuildingPlan {
        name: brief.name.clone(),
        origin: [0, 0],
        footprint: Rect::new(0, 0, floor.length, depth),
        storeys,
        stairs,
        elevators: core.elevators(core_x, yb),
        shafts: core.riser(core_x, yb).into_iter().collect(),
        roof: brief.roof,
        blind: Vec::new(),
        grid_x,
        grid_y: vec![GRID, ya, yb, depth - GRID],
    })
}

/// One storey of a block with a corridor.
fn storey(
    brief: &FullBrief,
    floor: &Floor,
    core: &Core,
    s: &mut StoreyPlan,
    k: usize,
    [ya, yb, depth]: [Mm; 3],
    two: bool,
) {
    let t = |en, tr| brief.text(en, tr);
    let corridor = s.add(
        Rect::new(0, ya, floor.length, yb),
        Use::Corridor,
        t("Corridor", "Koridor"),
        None,
        None,
    );
    if k == 0 {
        s.outer_door(corridor, Side::West, 1200, DoorKind::Single, At::Middle);
        s.outer_door(corridor, Side::East, 1000, DoorKind::Single, At::Middle);
    }
    let per_floor = floor.south.len() + floor.west.len() + floor.east.len();
    let mut unit = u32::try_from(k * per_floor).unwrap_or(0);
    // A long first dwelling has its entrance at the inner end, or its way to the one stair would
    // be too long.
    let to_core = floor.west_widths.iter().sum::<Mm>() + core.stair.cell_width / 2;
    let far = !two && to_core > FAR;
    let mut row = |s: &mut StoreyPlan, sizes: &[u32], widths: &[Mm], start: Mm, north: bool| {
        let mut x = start;
        for (bedrooms, &width) in sizes.iter().zip(widths) {
            // Living rooms at the ends of the block get windows to two sides.
            let last = x + width >= floor.length - 100;
            let first = x == 0;
            let mirrored = if first && !north && far {
                true
            } else if first || last {
                last && !first
            } else {
                unit % 2 == 1
            };
            let place = Row {
                x,
                width,
                y: if north { yb } else { ya },
                north,
                mirrored,
            };
            dwelling(brief, s, &place, *bedrooms, unit, corridor);
            unit += 1;
            x += width;
        }
        x
    };
    let end = row(s, &floor.south, &floor.south_widths, 0, false);
    let core_x = row(s, &floor.west, &floor.west_widths, 0, true);
    let east = row(
        s,
        &floor.east,
        &floor.east_widths,
        core_x + core.width(),
        true,
    );
    if floor.south_rest > 0 {
        storage(brief, s, corridor, Rect::new(end, 0, floor.length, ya));
    }
    if floor.north_rest > 0 {
        storage(
            brief,
            s,
            corridor,
            Rect::new(east, yb, east + floor.north_rest, depth),
        );
    }
    core.cells(brief, s, corridor, core_x, [yb, depth]);
    if two {
        let x = floor.length - core.stair.cell_width;
        Core {
            elevators: 0,
            ..*core
        }
        .cells(brief, s, corridor, x, [yb, depth]);
    }
    s.number_rooms(100 * u32::try_from(k + 1).unwrap_or(1) + 1);
}

fn storage(brief: &FullBrief, s: &mut StoreyPlan, corridor: usize, rect: Rect) {
    let name = brief.text("Shared storage", "Ortak depo");
    let cell = s.add(rect, Use::Storage, name, None, None);
    s.door(corridor, cell, 900, DoorKind::Single, At::Low);
}

/// Shares the dwellings of a floor out over the rows so that both rows are as equal in length as
/// they can be with the core in the north row.
fn split(sizes: &[u32], core: Mm, two: bool) -> Option<Floor> {
    let want = |list: &[u32]| list.iter().map(|b| units::widths(*b).want).sum::<Mm>();
    let mut best: Option<(Mm, u32)> = None;
    for mask in 1_u32..(1 << sizes.len()) {
        let part = |bit: u32| -> Vec<u32> {
            sizes
                .iter()
                .enumerate()
                .filter(|(i, _)| (mask >> i) & 1 == bit)
                .map(|(_, b)| *b)
                .collect()
        };
        let gap = (want(&part(1)) - want(&part(0)) - core).abs();
        if best.is_none_or(|(g, _)| gap < g) {
            best = Some((gap, mask));
        }
    }
    let (_, mask) = best?;
    let pick = |bit: u32| -> Vec<u32> {
        sizes
            .iter()
            .enumerate()
            .filter(|(i, _)| (mask >> i) & 1 == bit)
            .map(|(_, b)| *b)
            .collect()
    };
    let (south, north) = (pick(1), pick(0));
    // With one stair the core is between two groups of dwellings, near the middle.
    let cut = if two {
        0
    } else {
        (0..=north.len())
            .min_by_key(|&i| {
                let middle = want(&south).max(want(&north) + core) / 2;
                let (west, _) = north.split_at(i);
                (want(west) + core / 2 - middle).abs()
            })
            .unwrap_or(0)
    };
    let (west, east) = north.split_at(cut);
    let bays = |list: &[u32]| list.iter().map(|b| units::widths(*b)).collect::<Vec<_>>();
    let (south_bays, north_bays) = (bays(&south), bays(&north));
    let least = |list: &[Bay]| list.iter().map(|b| b.min).sum::<Mm>();
    let start = least(&south_bays).max(least(&north_bays) + core);
    let target = want(&south).max(want(&north) + core);
    let lengths = (0..400)
        .flat_map(|i| [target - i * 100, target + i * 100])
        .filter(|l| *l >= start);
    let with = |south: &[Bay], north: &[Bay], length: Mm| {
        Some((fill(south, length)?, fill(north, length - core)?))
    };
    let (length, (s, n), rests) = lengths
        .clone()
        .take(200)
        .find_map(|l| with(&south_bays, &north_bays, l).map(|w| (l, w, (0, 0))))
        .or_else(|| {
            // The shorter row gets a storage room of what its dwellings leave.
            let (min, max) = (2400, 9000);
            let short_south = want(&south) < want(&north) + core;
            let least = |list: &[Bay], short: bool| least(list) + if short { min } else { 0 };
            let start =
                least(&south_bays, short_south).max(least(&north_bays, !short_south) + core);
            (0..200).map(|i| start + i * 100).find_map(|l| {
                let left = if short_south {
                    l - want(&south)
                } else {
                    l - core - want(&north)
                };
                let room = Bay::new(Use::Storage, "", left.clamp(min, max), min, max);
                let (mut a, mut b) = (south_bays.clone(), north_bays.clone());
                if short_south { &mut a } else { &mut b }.push(room);
                let (mut s, mut n) = with(&a, &b, l)?;
                let rest = if short_south { s.pop() } else { n.pop() }?;
                let rests = if short_south { (rest, 0) } else { (0, rest) };
                Some((l, (s, n), rests))
            })
        })?;
    let (west_widths, east_widths) = n.split_at_checked(cut)?;
    Some(Floor {
        west: west.to_vec(),
        east: east.to_vec(),
        length,
        south_widths: s,
        west_widths: west_widths.to_vec(),
        east_widths: east_widths.to_vec(),
        south_rest: rests.0,
        north_rest: rests.1,
        south,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brief::{Brief, BuildingType, UnitShare};

    #[test]
    fn dwellings_that_divide_by_the_storeys_are_laid_out_as_asked() {
        for (units, storeys, bedrooms) in [(12, 4, 3), (12, 4, 2), (9, 3, 3), (15, 5, 2), (6, 2, 1)]
        {
            let brief = Brief {
                units: Some(units),
                storeys: Some(storeys),
                unit_mix: vec![UnitShare {
                    bedrooms,
                    share: 1.0,
                }],
                building_type: BuildingType::Apartment,
                ..Brief::default()
            };
            let rules = Rules::named("default").unwrap();
            let full = crate::brief::complete(&brief, &rules).unwrap();
            for reverse in [false, true] {
                let plan = fitted(&full, &rules, reverse).unwrap();
                let dwellings: std::collections::BTreeSet<_> = plan
                    .storeys
                    .iter()
                    .flat_map(|s| s.cells.iter().filter_map(|c| c.unit))
                    .collect();
                assert_eq!(dwellings.len(), units as usize, "{units} on {storeys}");
                assert_eq!(plan.stairs_on(0), 1);
            }
        }
    }
}
