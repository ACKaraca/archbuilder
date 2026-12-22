//! Housing estates: apartment blocks or houses on a lattice, with the distances the rules ask for.

use arc_base::Result;

use crate::apartment;
use crate::brief::{Attached, FullBrief, RoofKind, Shape};
use crate::geom::{Mm, Rng, Side, mm};
use crate::house;
use crate::plan::BuildingPlan;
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
    let in_group = match brief.attached {
        Attached::Detached => 1,
        Attached::Twin => 2,
        Attached::Row => IN_A_ROW,
    };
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
