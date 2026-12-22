//! Housing estates: apartment blocks on a lattice, with the distances the rules ask for.

use arc_base::Result;

use crate::apartment;
use crate::brief::FullBrief;
use crate::geom::{Mm, Rng, mm};
use crate::plan::BuildingPlan;
use crate::rules::Rules;
use crate::units::BALCONY;

/// The least distance between two blocks.
const LEAST_GAP: Mm = 6000;

/// Lays out the blocks of an estate: two variants of one block in turn, so that the estate has
/// one structure and not one face.
///
/// # Errors
/// As [`apartment::block`].
pub fn estate(brief: &FullBrief, rules: &Rules, rng: &mut Rng) -> Result<Vec<BuildingPlan>> {
    let first = apartment::block(brief, rules, rng)?;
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
            let letter = u8::try_from(i % 26).map_or('A', |i| char::from(b'A' + i));
            let round = if i < 26 {
                String::new()
            } else {
                (i / 26 + 1).to_string()
            };
            block.name = format!("{} {letter}{round}", brief.text("Block", "Blok"));
            let at = |n: usize, d: Mm| Mm::try_from(n).unwrap_or(0) * d;
            block.origin = [at(i % columns, dx), at(i / columns, dy)];
            block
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
