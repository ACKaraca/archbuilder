//! Apartment blocks. Floors with three or more dwellings have them on both sides of a corridor;
//! floors with two have them left and right of a stair hall, each with a facade to both sides. A
//! block with wings has the shared rooms and the elevators where two wings meet.

use std::collections::BTreeMap;

use arc_base::{Error, Result};

use crate::brief::{FullBrief, Shape};
use crate::check::{dead_end, egress_rules, longest_way};
use crate::core::Core;
use crate::error::codes;
use crate::geom::{Axes, Mm, Rect, Rng, Side, mm, round_up};
use crate::names;
use crate::plan::{BuildingPlan, DoorKind, StoreyPlan, Use};
use crate::program;
use crate::rules::Rules;
use crate::shops;
use crate::spine::{Bay, fill};
use crate::units::{self, DEPTH, Row, apportion, dwelling};
use crate::walls::{At, EXTERIOR, PARTY};
use crate::wings::{self, Section, Wings};

/// From the gable to the middle of the stair: beyond it, a dwelling with its entrance beside the
/// living room at the gable is too far from the stair.
const FAR: Mm = 14_500;
/// The longest block with one corridor.
const MAX_LENGTH: Mm = 62_000;
/// The most dwellings on one floor.
const MAX_PER_FLOOR: u32 = 12;
/// The same in a block with wings.
const MAX_IN_WINGS: u32 = 36;
/// The least and the largest width of a shared room that fills a row.
const SHARED: [Mm; 2] = [2400, 9000];
/// How much larger a floor may be, m², to do without such a room.
const SHARED_COST: Mm = 30;
/// Grid lines run in the inner leaf of the outer walls.
const GRID: Mm = 250;

/// The most storeys added when a storey cannot take its share of the dwellings.
const MORE_STOREYS: u32 = 4;

/// The most dwellings a storey gets more, for those that shops take on the ground.
const MORE_ON_A_FLOOR: u32 = 8;

/// Lays out one block; with more storeys when the dwellings do not fit in those asked for, and
/// with the shops of the brief on the ground storey.
///
/// # Errors
/// `ab.assist.program_too_large` when a storey cannot take its share of the dwellings.
pub fn block(brief: &FullBrief, rules: &Rules, rng: &mut Rng) -> Result<BuildingPlan> {
    if !brief.shops {
        return dwellings(brief, rules, rng);
    }
    let above = brief.storeys.saturating_sub(1).max(1);
    let (least, most) = if brief.units_asked {
        // The number that is just too small, or the next one.
        let least = (brief.units / above).max(2);
        (least, least + 1)
    } else {
        let least = brief.units.div_ceil(brief.storeys).max(2);
        (least, least + MORE_ON_A_FLOOR)
    };
    let mut refused = too_large(brief);
    let mut best: Option<((bool, bool, u32, u32), BuildingPlan)> = None;
    for on_floor in least..=most {
        let more = FullBrief {
            units: on_floor * brief.storeys,
            ..brief.clone()
        };
        let mut plan = match dwellings(&more, rules, rng) {
            Ok(plan) => plan,
            Err(error) => {
                refused = error;
                break;
            }
        };
        let shops = {
            // A plan is drawn with its street to the south.
            let street = brief.street_asked.then_some(Side::South);
            shops::on_the_ground(brief, &mut plan, street)
        };
        let (upper, ground) = shops::dwellings(&plan);
        let keep = if brief.units_asked {
            brief.units.saturating_sub(upper).min(ground)
        } else if brief.shop_count == 0 {
            0
        } else {
            ground
        };
        shops::store(brief, &mut plan, keep);
        let made = upper + keep;
        let key = if brief.units_asked {
            // Rather more dwellings than fewer, where the plot has the room.
            let room = wings::room_on_site(brief, rules, plan.storeys.len());
            let fits = wings::fits(&plan, room);
            (
                !fits,
                fits && made < brief.units,
                made.abs_diff(brief.units),
                ground - keep,
            )
        } else {
            let shops = u32::try_from(shops).unwrap_or(0);
            (
                false,
                false,
                brief.shop_count.saturating_sub(shops),
                on_floor,
            )
        };
        let done = key.2 == 0 && !key.0;
        if best.as_ref().is_none_or(|(k, _)| key < *k) {
            best = Some((key, plan));
        }
        if done {
            break;
        }
    }
    best.map(|(_, plan)| plan).ok_or(refused)
}

/// Lays out a block of dwellings only.
fn dwellings(brief: &FullBrief, rules: &Rules, rng: &mut Rng) -> Result<BuildingPlan> {
    wings::choose(brief, rules, rng, |shape, limit, _, rng| {
        formed(brief, rules, shape, limit, rng)
    })
}

/// A block of one form that keeps to a width and depth.
fn formed(
    brief: &FullBrief,
    rules: &Rules,
    shape: Shape,
    limit: Option<[Mm; 2]>,
    rng: &mut Rng,
) -> Result<BuildingPlan> {
    let reverse = rng.flip();
    let across = rng.flip();
    // About as deep as wide.
    let ratio = 70 + 10 * Mm::try_from(rng.below(7)).unwrap_or(0);
    let plan = (0..=MORE_STOREYS)
        .find_map(|more| {
            let brief = FullBrief {
                storeys: brief.storeys + more,
                ..brief.clone()
            };
            let plan = if shape == Shape::Bar {
                fitted(&brief, rules, reverse)
            } else {
                winged(&brief, rules, shape, (limit, ratio), reverse)
            };
            plan.filter(|p| wings::fits(p, limit))
        })
        .ok_or_else(|| too_large(brief))?;
    Ok(if across { plan.mirrored(true) } else { plan })
}

/// A block of the storeys of the brief; `None` when the dwellings do not fit.
fn fitted(brief: &FullBrief, rules: &Rules, reverse: bool) -> Option<BuildingPlan> {
    let per_floor = brief.units.div_ceil(brief.storeys).max(2);
    let tall = tall(brief, rules);
    if per_floor > MAX_PER_FLOOR {
        return None;
    }
    if !tall {
        // With one stair the last doors of a long corridor are too far from it.
        let one = if per_floor == 2 {
            crate::pair::pair(brief, rules).ok()
        } else {
            let single = |brief: &FullBrief| {
                corridor(brief, rules, per_floor, reverse, false)
                    .ok()
                    .filter(|p| longest_way(p) <= rules.mm("egress.residential.single"))
            };
            // Two stairs want four dwellings on a floor: fewer keep their number, not their mix.
            let mut alike = brief.unit_mix.clone();
            alike.sort_by(|a, b| b.share.total_cmp(&a.share));
            alike.retain(|_| per_floor < 4);
            single(brief).or_else(|| {
                alike.into_iter().find_map(|share| {
                    single(&FullBrief {
                        unit_mix: vec![share],
                        ..brief.clone()
                    })
                })
            })
        };
        if one.is_some() {
            return one;
        }
    }
    // Two stairs need a corridor, and a corridor needs more than two dwellings.
    (per_floor.max(4)..=per_floor.max(6))
        .find_map(|n| corridor(brief, rules, n, reverse, true).ok())
}

/// Whether a block is too high for one stair.
fn tall(brief: &FullBrief, rules: &Rules) -> bool {
    mm(brief.storey_height) * i64::from(brief.storeys)
        > rules.mm("residential.one_stair.max_height")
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
    let core = core(brief, rules);
    let second = if two { core.stair.cell_width } else { 0 };
    let sizes = sizes(brief, per_floor, reverse);
    let floor = split(&sizes, core.width() + second, two).ok_or_else(|| too_large(brief))?;
    if floor.length > MAX_LENGTH {
        return Err(too_large(brief));
    }
    let clear = corridor_width(rules);
    let ya = DEPTH;
    let yb = ya + clear + PARTY;
    let depth = yb + DEPTH;
    let core_x = floor.west_widths.iter().sum::<Mm>();
    let second_x = floor.length - second;
    let storeys: Vec<StoreyPlan> = (0..count)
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
    let north = |x: Mm| Axes {
        at: [x, yb],
        along: Side::East,
        facade: Side::North,
    };
    let mut stairs = core.stairs(count, &north(core_x), DEPTH);
    if two {
        stairs.extend(core.stairs(count, &north(second_x), DEPTH));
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
    let shafts = core.riser(&north(core_x)).into_iter();
    let shafts = shafts.chain(crate::core::air(&storeys)).collect();
    Ok(BuildingPlan {
        name: brief.name.clone(),
        origin: [0, 0],
        turn: 0,
        footprint: Rect::new(0, 0, floor.length, depth),
        storeys,
        stairs,
        elevators: core.elevators(&north(core_x)),
        shafts,
        roof: brief.roof,
        shape: Shape::Bar,
        court: None,
        blind: Vec::new(),
        grid_x,
        grid_y: vec![GRID, ya, yb, depth - GRID],
    })
}

fn core(brief: &FullBrief, rules: &Rules) -> Core {
    let width = rules.mm("stair.min_width.residential").max(1200);
    let storeys = usize::try_from(brief.storeys).unwrap_or(1);
    Core::new(brief, rules, width, width, elevators(brief, rules)).guarded(
        brief,
        rules,
        storeys,
        (DEPTH, false),
    )
}

fn corridor_width(rules: &Rules) -> Mm {
    rules.mm("corridor.min_width.residential").max(1500)
}

/// The numbers of bedrooms of the dwellings of a floor.
fn sizes(brief: &FullBrief, per_floor: u32, reverse: bool) -> Vec<u32> {
    let counts = apportion(per_floor, &brief.unit_mix);
    let mut sizes: Vec<u32> = counts
        .iter()
        .zip(&brief.unit_mix)
        .flat_map(|(n, share)| std::iter::repeat_n(share.bedrooms, *n as usize))
        .collect();
    if reverse {
        sizes.reverse();
    }
    sizes
}

/// Where everything is on a floor of a block with wings.
struct Floors {
    wings: Wings,
    /// The core, and the row it is in.
    core: Axes,
    stairs: Vec<Axes>,
    /// Shared rooms where a row has no facade.
    dark: Vec<(Axes, Mm)>,
    free: Vec<(Axes, Mm)>,
}

/// A block with wings and the storeys of the brief; `None` when the dwellings do not fit.
fn winged(
    brief: &FullBrief,
    rules: &Rules,
    shape: Shape,
    (limit, ratio): (Option<[Mm; 2]>, Mm),
    reverse: bool,
) -> Option<BuildingPlan> {
    let per_floor = brief.units.div_ceil(brief.storeys);
    if per_floor > MAX_IN_WINGS {
        return None;
    }
    let core = core(brief, rules);
    let list = sizes(brief, per_floor, reverse);
    let height = mm(brief.storey_height) * i64::from(brief.storeys);
    let court = wings::court_width(rules, height);
    let deep = Section {
        outer: DEPTH,
        corridor: corridor_width(rules) + PARTY,
        inner: DEPTH,
    };
    let slim = Section {
        corridor: deep.corridor + EXTERIOR - PARTY / 2,
        inner: 0,
        ..deep
    };
    let sections = if shape == Shape::T {
        vec![deep]
    } else {
        vec![deep, slim]
    };
    let least = if tall(brief, rules) { 2 } else { 1 };
    wings::stair_sets(shape, least).iter().find_map(|stairs| {
        // The smaller of the two sections, a shared room counted as an area on top.
        let best = sections
            .iter()
            .filter_map(|section| {
                filled(
                    section,
                    (shape, court, ratio),
                    limit,
                    (&core, stairs),
                    &list,
                )
            })
            .min_by_key(|(cost, ..)| *cost);
        let (_, floors, rows) = best?;
        let plan = built(brief, &core, shape, &floors, &rows);
        let [single, two] = egress_rules(brief.building_type);
        let limit = rules.mm(if stairs.len() == 1 { single } else { two });
        let safe = longest_way(&plan) <= limit
            && (stairs.len() == 1 || dead_end(&plan) <= rules.mm("egress.dead_end"));
        safe.then_some(plan)
    })
}

/// The dwellings of a row, and the width of the shared room at its end.
type Filled = (Vec<(u32, Mm)>, Mm);

/// The smallest floor of a form that takes the dwellings, with what it costs in m².
fn filled(
    section: &Section,
    (shape, court, ratio): (Shape, Mm, Mm),
    limit: Option<[Mm; 2]>,
    (core, stairs): (&Core, &[usize]),
    list: &[u32],
) -> Option<(Mm, Floors, Vec<Filled>)> {
    const STEP: Mm = 300;
    let mut kinds: Vec<(Bay, u32, usize)> = Vec::new();
    for &bedrooms in list {
        match kinds.iter_mut().find(|(_, b, _)| *b == bedrooms) {
            Some((_, _, n)) => *n += 1,
            None => kinds.push((units::widths(bedrooms), bedrooms, 1)),
        }
    }
    let sum = |of: &dyn Fn(&Bay) -> Mm| -> Mm {
        let one = |(b, _, n): &(Bay, u32, usize)| of(b) * Mm::try_from(*n).unwrap_or(0);
        kinds.iter().map(one).sum()
    };
    let (min, max) = (sum(&|b| b.min), sum(&|b| b.max));
    let [w, d] = section.least(shape, court).map(|v| round_up(v, STEP));
    let mut best: Option<(Mm, Floors, Vec<Filled>)> = None;
    let mut last = Mm::MAX;
    // Larger and larger, and for each sum of the sides from one ratio to another.
    for k in 0..400 {
        if k > last {
            break;
        }
        for i in 0..=k {
            let size = [w + (k - i) * STEP, d + i * STEP];
            let off = (size[1] * 100 / size[0] - ratio).abs();
            // The least form of a building is as it is.
            if (off > 40 && k > 12) || limit.is_some_and(|[a, b]| size[0] > a || size[1] > b) {
                continue;
            }
            let Some(floors) = Floors::of(section.wings(shape, size), core, stairs) else {
                continue;
            };
            let free: Mm = floors.free.iter().map(|(_, l)| l).sum();
            let rows = Mm::try_from(floors.free.len()).unwrap_or(0);
            if free < min || free > max + rows * SHARED[1] {
                continue;
            }
            let area = size[0] * size[1] - section.open(shape, size);
            let area = area - floors.wings.court.map_or(0, |c| c.area());
            let base = area / 1_000_000 + off / 4;
            if best.as_ref().is_some_and(|(c, ..)| *c <= base) {
                continue;
            }
            let lengths: Vec<Mm> = floors.free.iter().map(|(_, l)| *l).collect();
            let Some((rooms, rows)) = share_out(&kinds, &lengths) else {
                continue;
            };
            let cost = base + rooms * SHARED_COST;
            if best.as_ref().is_none_or(|(c, ..)| cost < *c) {
                best = Some((cost, floors, rows));
                last = last.min(k + 6);
            }
        }
    }
    best
}

/// How many dwellings of each kind a row takes, and whether it has a shared room.
type Choice = (Vec<usize>, bool);

/// Shares dwellings out over rows of given lengths so that every row is full, with as few shared
/// rooms as possible; how many there are, and the rows.
fn share_out(kinds: &[(Bay, u32, usize)], lengths: &[Mm]) -> Option<(Mm, Vec<Filled>)> {
    /// Every choice of dwellings for a row of a length, and whether it needs a shared room.
    fn choices(
        kinds: &[(Bay, u32, usize)],
        length: Mm,
        chosen: &mut Vec<usize>,
        [min, max]: [Mm; 2],
        out: &mut Vec<(Vec<usize>, bool)>,
    ) {
        let Some((bay, _, most)) = kinds.get(chosen.len()) else {
            if (min..=max).contains(&length) {
                out.push((chosen.clone(), false));
            } else if (min + SHARED[0]..=max + SHARED[1]).contains(&length) {
                out.push((chosen.clone(), true));
            }
            return;
        };
        for n in 0..=*most {
            let times = Mm::try_from(n).unwrap_or(0);
            let (min, max) = (min + bay.min * times, max + bay.max * times);
            if min > length {
                break;
            }
            chosen.push(n);
            choices(kinds, length, chosen, [min, max], out);
            chosen.pop();
        }
    }
    // For each number of dwellings that are placed: the fewest shared rooms, and the choices.
    let mut done: BTreeMap<Vec<usize>, (Mm, Vec<Choice>)> = BTreeMap::new();
    done.insert(vec![0; kinds.len()], (0, Vec::new()));
    for (i, &length) in lengths.iter().enumerate() {
        let mut row = Vec::new();
        if length == 0 {
            row.push((vec![0; kinds.len()], false));
        }
        choices(kinds, length, &mut Vec::new(), [0, 0], &mut row);
        // What the rows after this one can take at most.
        let rest: Mm = lengths.iter().skip(i + 1).sum();
        let mut next: BTreeMap<Vec<usize>, (Mm, Vec<Choice>)> = BTreeMap::new();
        for (placed, (rooms, rows)) in &done {
            for (more, shared) in &row {
                let sum: Vec<usize> = placed.iter().zip(more).map(|(a, b)| a + b).collect();
                let open = kinds.iter().zip(&sum);
                if open.clone().any(|((.., n), have)| have > n) {
                    continue;
                }
                let open =
                    open.map(|((b, _, n), have)| b.min * Mm::try_from(n - have).unwrap_or(0));
                if open.sum::<Mm>() > rest {
                    continue;
                }
                let cost = rooms + Mm::from(*shared);
                if next.get(&sum).is_none_or(|(c, _)| cost < *c) {
                    let mut rows = rows.clone();
                    rows.push((more.clone(), *shared));
                    next.insert(sum, (cost, rows));
                }
            }
        }
        done = next;
    }
    let all: Vec<usize> = kinds.iter().map(|(.., n)| *n).collect();
    let (rooms, rows) = done.remove(&all)?;
    let widths = |((counts, shared), length): (&(Vec<usize>, bool), &Mm)| -> Option<Filled> {
        let mut bays: Vec<(Bay, u32)> = Vec::new();
        for ((bay, bedrooms, _), n) in kinds.iter().zip(counts) {
            bays.extend(std::iter::repeat_n((bay.clone(), *bedrooms), *n));
        }
        let mut list: Vec<Bay> = bays.iter().map(|(b, _)| b.clone()).collect();
        if *shared {
            let left = length - list.iter().map(|b| b.want).sum::<Mm>();
            let want = left.clamp(SHARED[0], SHARED[1]);
            list.push(Bay::new(Use::Storage, "", want, SHARED[0], SHARED[1]));
        }
        let mut widths = fill(&list, *length)?;
        let rest = if *shared { widths.pop()? } else { 0 };
        Some((bays.iter().map(|(_, b)| *b).zip(widths).collect(), rest))
    };
    let rows: Option<Vec<Filled>> = rows.iter().zip(lengths).map(widths).collect();
    Some((rooms, rows?))
}

impl Floors {
    /// `None` when a row is too short for the stairs in it.
    fn of(wings: Wings, core: &Core, stairs: &[usize]) -> Option<Self> {
        let mut taken = vec![[0; 2]; wings.strips.len()];
        let mut dark = Vec::new();
        let mut at = Vec::new();
        for (row, strip) in wings.strips.iter().enumerate() {
            for end in [false, true] {
                let place = wings.stairs.iter().position(|p| *p == (row, end));
                let place = place.filter(|p| stairs.contains(p));
                let (axes, unlit) = (strip.from(end), strip.dark_at(end));
                let mut u = unlit;
                if place == Some(0) {
                    // The elevators stand in the dark corner, and the stair at its edge.
                    let lifts = core.width() - core.stair.cell_width;
                    let start = (unlit - lifts).max(0);
                    dark.push((axes, start));
                    u = start + core.width();
                    let first = if unlit > 0 { axes.reversed(u) } else { axes };
                    at.push((0, first));
                } else {
                    dark.push((axes, unlit));
                    if let Some(place) = place {
                        at.push((place, axes.moved(u)));
                        u += core.stair.cell_width;
                    }
                }
                *taken.get_mut(row)?.get_mut(usize::from(end))? = u;
            }
        }
        at.sort_by_key(|(place, _)| *place);
        dark.retain(|(_, width)| *width > 0);
        let strips = wings.strips.iter().zip(&taken);
        let free: Vec<(Axes, Mm)> = strips
            .map(|(s, [a, b])| (s.axes.moved(*a), s.length - a - b))
            .collect();
        let mut at = at.into_iter().map(|(_, axes)| axes);
        Some(Self {
            core: at.next()?,
            stairs: at.collect(),
            dark,
            free,
            wings,
        })
        .filter(|f| f.free.iter().all(|(_, length)| *length >= 0))
    }

    /// Whether a point is outside the building.
    fn outside(&self, [x, y]: [Mm; 2]) -> bool {
        let strips = self.wings.strips.iter();
        let rows = strips.map(|s| s.axes.rect([0, s.length], [0, DEPTH]));
        !rows
            .chain(self.wings.corridors.iter().copied())
            .any(|r| (r.x0..r.x1).contains(&x) && (r.y0..r.y1).contains(&y))
    }
}

/// A block of floors that are all alike.
fn built(
    brief: &FullBrief,
    core: &Core,
    shape: Shape,
    floors: &Floors,
    rows: &[Filled],
) -> BuildingPlan {
    let count = usize::try_from(brief.storeys).unwrap_or(1);
    let height = mm(brief.storey_height);
    let mut unit = 0;
    let storeys: Vec<StoreyPlan> = (0..count)
        .map(|k| {
            let mut s = StoreyPlan {
                name: names::storey(brief, k),
                elevation: height * Mm::try_from(k).unwrap_or(0),
                height,
                ..StoreyPlan::default()
            };
            wing_storey(brief, core, floors, rows, &mut unit, &mut s);
            s
        })
        .collect();
    let [a, h] = floors.wings.size;
    let grid = |walls: &[Mm], length: Mm| {
        let mut lines = vec![GRID, length - GRID];
        lines.extend(walls);
        lines.sort_unstable();
        lines
    };
    let shafts = core.riser(&floors.core).into_iter();
    let shafts = shafts.chain(crate::core::air(&storeys)).collect();
    BuildingPlan {
        name: brief.name.clone(),
        origin: [0, 0],
        turn: 0,
        footprint: Rect::new(0, 0, a, h),
        storeys,
        stairs: std::iter::once(&floors.core)
            .chain(&floors.stairs)
            .flat_map(|axes| core.stairs(count, axes, DEPTH))
            .collect(),
        elevators: core.elevators(&floors.core),
        shafts,
        roof: brief.roof,
        shape,
        court: floors.wings.court,
        blind: Vec::new(),
        grid_x: grid(&floors.wings.lines[0], a),
        grid_y: grid(&floors.wings.lines[1], h),
    }
}

fn wing_storey(
    brief: &FullBrief,
    core: &Core,
    floors: &Floors,
    rows: &[Filled],
    unit: &mut u32,
    s: &mut StoreyPlan,
) {
    let rects = &floors.wings.corridors;
    let first = program::corridors(brief, s, rects);
    let from = |axes: &Axes| first + wings::corridor_at(rects, axes);
    if s.elevation == 0 {
        for (i, side) in &floors.wings.exits {
            s.outer_door(first + i, *side, 1200, DoorKind::Single, At::Middle);
        }
    }
    for ((axes, length), (dwellings, rest)) in floors.free.iter().zip(rows) {
        // Living rooms at the ends of a wing get windows to two sides.
        let ends = [axes.point(-1, DEPTH / 2), axes.point(length + 1, DEPTH / 2)];
        let [start, end] = ends.map(|p| floors.outside(p));
        let mut axes = *axes;
        let last = dwellings.len().saturating_sub(1);
        for (i, &(bedrooms, width)) in dwellings.iter().enumerate() {
            let mirrored = if i == 0 && start {
                false
            } else if i == last && end && *rest == 0 {
                true
            } else {
                *unit % 2 == 1
            };
            let row = Row {
                axes,
                width,
                mirrored,
            };
            dwelling(brief, s, &row, bedrooms, *unit, from(&axes));
            *unit += 1;
            axes = axes.moved(width);
        }
        if *rest > 0 {
            storage(brief, s, from(&axes), axes.rect([0, *rest], [0, DEPTH]));
        }
    }
    core.cells(brief, s, from(&floors.core), &floors.core, DEPTH);
    for axes in &floors.stairs {
        core.plain().cells(brief, s, from(axes), axes, DEPTH);
    }
    for (axes, width) in &floors.dark {
        // Half of a large corner is for the building services.
        let half = if *width >= 5000 { width / 2 } else { *width };
        storage(brief, s, from(axes), axes.rect([0, half], [0, DEPTH]));
        if half < *width {
            let name = brief.text("Technical room", "Teknik oda");
            let rect = axes.rect([half, *width], [0, DEPTH]);
            let cell = s.add(rect, Use::Technical, name, None, None);
            s.door(from(axes), cell, 900, DoorKind::Single, At::Low);
        }
    }
    if s.elevation == 0 {
        wings::court_door(s, floors.wings.court);
    }
    let floor = s.elevation / s.height.max(1) + 1;
    s.number_rooms(100 * u32::try_from(floor).unwrap_or(1) + 1);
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
                axes: Axes {
                    at: [x, if north { yb } else { ya }],
                    along: Side::East,
                    facade: if north { Side::North } else { Side::South },
                },
                width,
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
    let north = |x: Mm| Axes {
        at: [x, yb],
        along: Side::East,
        facade: Side::North,
    };
    core.cells(brief, s, corridor, &north(core_x), DEPTH);
    if two {
        let x = floor.length - core.stair.cell_width;
        core.plain().cells(brief, s, corridor, &north(x), DEPTH);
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
            let [min, max] = SHARED;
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
