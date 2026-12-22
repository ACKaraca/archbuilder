//! The plot as a limit: what may be built on it, which building fits, and what to say when what
//! was asked for does not.

use std::cmp::Reverse;

use arc_base::Error;
use serde_json::{Map, Value, json};

use crate::brief::{self, Attached, Brief, BuildingType, FullBrief, Shape, UnitShare};
use crate::core::Protection;
use crate::error::codes;
use crate::geom::{Mm, Rect, Side, mm, square_meters};
use crate::plan::{self, BuildingPlan, Plan, Severity};
use crate::point;
use crate::program::Compact;
use crate::rules::Rules;
use crate::shops;
use crate::terrace;
use crate::wings;

/// How many briefs a refusal proposes.
const PROPOSALS: usize = 3;

/// The least length and depth of a block with a corridor.
const BLOCK: [Mm; 2] = [17_000, 10_000];

/// The part of the plot a building may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lot {
    /// Along the street.
    pub width: Mm,
    /// Away from it.
    pub depth: Mm,
    /// At how many sides a neighbour's building is built against.
    pub borders: usize,
    /// Whether the brief gives a plot; without one the sizes are free.
    pub given: bool,
}

impl Lot {
    /// The lot of a brief for a building of its storeys.
    #[must_use]
    pub fn of(brief: &FullBrief, rules: &Rules) -> Self {
        let storeys = usize::try_from(brief.storeys).unwrap_or(1);
        let room = wings::room_on_site(brief, rules, storeys);
        let [width, depth] = room.unwrap_or([100_000; 2]);
        Self {
            width,
            depth,
            borders: brief.borders(),
            given: room.is_some(),
        }
    }

    /// The sizes to try up to `limit`: the wished one, the largest, one between, the least one.
    #[must_use]
    pub fn sizes(limit: Mm, [least, wish, most]: [Mm; 3]) -> Vec<Mm> {
        let limit = limit / 100 * 100;
        let between = (wish + least) / 200 * 100;
        let mut out = vec![wish.min(limit), most.min(limit), between, least];
        out.retain(|v| (least..=limit).contains(v));
        out.dedup();
        out
    }

    /// The widths to try; between two neighbours there is only one.
    #[must_use]
    pub fn widths(&self, [least, wish, most]: [Mm; 3]) -> Vec<Mm> {
        if self.borders < 2 || !self.given {
            return Self::sizes(self.width, [least, wish, most]);
        }
        let one = (least..=most).contains(&self.width);
        one.then_some(self.width).into_iter().collect()
    }
}

/// Whether the plot or the neighbours of a brief limit its building.
#[must_use]
pub fn limits(brief: &FullBrief) -> bool {
    brief.site.is_some() || brief.borders() > 0
}

/// Whether a plan is larger than its plot, or does not stand on it as the brief wants.
#[must_use]
pub fn exceeds(plan: &Plan) -> bool {
    let stands = |b: &BuildingPlan| b.blind.len() == plan.brief.borders();
    plan.brief.buildings == 1 && !plan.buildings.iter().all(stands)
        || plan.findings.iter().any(|f| f.rule.starts_with("site."))
}

/// Whether a plan keeps the rules, its plot and the number of storeys that was asked for.
#[must_use]
pub fn suits(asked: &Brief, plan: &Plan) -> bool {
    let broken = |f: &plan::Finding| {
        f.severity == Severity::Error
            || f.rule == "brief.storeys" && asked.storeys.is_some()
            || f.rule.starts_with("brief.shops")
    };
    !exceeds(plan) && !plan.findings.iter().any(broken)
}

/// Whether no building with wings or a long corridor can do, so that none is tried: the ground is
/// too small, or there is a neighbor, for whom only the compact ones have a closed wall.
#[must_use]
pub fn compact_only(brief: &FullBrief, rules: &Rules) -> bool {
    if brief.borders() > 0 {
        return true;
    }
    let lot = Lot::of(brief, rules);
    // The least of a dwelling with its share of the stair, by its bedrooms, square meters.
    let mix = brief.unit_mix.iter();
    let dwelling: f64 = mix
        .map(|m| m.share * (60.0 + 15.0 * f64::from(m.bedrooms)))
        .sum();
    let storeys = brief.storeys.max(1);
    let floor = f64::from(brief.units.div_ceil(storeys)) * dwelling;
    let ground = square_meters(lot.width * lot.depth);
    if !brief.building_type.residential() {
        // A usual building has the area that is asked for.
        return brief.gross_area / f64::from(storeys) > ground;
    }
    brief.building_type == BuildingType::Apartment
        && (lot.width.max(lot.depth) < BLOCK[0]
            || lot.width.min(lot.depth) < BLOCK[1]
            || ground < floor)
}

type Draw = Box<dyn Fn(&FullBrief, &Rules) -> Option<BuildingPlan>>;

/// A building that is drawn only when nothing better fits.
struct Candidate {
    /// How far it is from what is wished for.
    cost: Mm,
    brief: FullBrief,
    draw: Draw,
}

/// Compact buildings that fit the plot, the best first. What the brief leaves open is chosen so
/// that it fits; the brief of the plan says it.
#[must_use]
pub fn fitting(asked: &Brief, rules: &Rules, count: usize) -> Vec<Plan> {
    let Ok(full) = brief::complete(asked, rules) else {
        return Vec::new();
    };
    let form = matches!(full.shape, Shape::Automatic | Shape::Bar);
    if !limits(&full) || full.buildings > 1 || !form {
        return Vec::new();
    }
    let mut all = match full.building_type {
        BuildingType::Apartment => blocks(asked, &full, rules),
        BuildingType::House => houses(asked, &full, rules),
        BuildingType::Estate => Vec::new(),
        _ => bars(asked, &full, rules),
    };
    all.sort_by_key(|c| c.cost);
    let mut found: Vec<Plan> = Vec::new();
    for candidate in all {
        let Some(building) = (candidate.draw)(&candidate.brief, rules) else {
            continue;
        };
        let size = |b: &BuildingPlan| [b.footprint.width(), b.footprint.depth()];
        // A few steps more or less is not another design.
        let same = |p: &Plan| {
            let near = |b: &BuildingPlan| {
                let (a, b) = (size(b), size(&building));
                (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1000
            };
            p.buildings.iter().any(near)
                && p.brief.storeys == candidate.brief.storeys
                && p.brief.unit_mix == candidate.brief.unit_mix
        };
        if found.iter().any(same) || plan::check_tiling(&building).is_err() {
            continue;
        }
        let building = if full.seed.is_multiple_of(2) {
            building.mirrored(true)
        } else {
            building
        };
        let plot = lines(&candidate.brief, rules, &building);
        let mut plan = crate::finish(candidate.brief, rules, vec![building]);
        plan.plot = plot;
        let kept =
            suits(asked, &plan) && !plan.findings.iter().any(|f| f.rule.starts_with("brief."));
        if kept {
            found.push(plan);
            if found.len() >= count {
                break;
            }
        }
    }
    found
}

/// The plot around a building: the street at the front distance, the borders at blind sides.
fn lines(brief: &FullBrief, rules: &Rules, building: &BuildingPlan) -> Option<Rect> {
    let f = building.footprint;
    let site = brief.site?;
    let (width, depth) = (mm(site.width), mm(site.depth));
    let blind = |side| building.blind.contains(&side);
    let x0 = if blind(Side::West) {
        f.x0
    } else if blind(Side::East) {
        f.x1 - width
    } else {
        f.x0 - (width - f.width()) / 2
    };
    let y0 = f.y0 - rules.mm("setback.front");
    Some(Rect::new(x0, y0, x0 + width, y0 + depth))
}

/// The point blocks for a brief.
fn blocks(asked: &Brief, full: &FullBrief, rules: &Rules) -> Vec<Candidate> {
    // The area of a dwelling with its share of the stair, by its bedrooms.
    const WISH: [Mm; 5] = [45, 62, 95, 125, 150];
    let storeys: Vec<u32> = match (asked.storeys, asked.units) {
        (Some(n), _) => vec![n],
        (None, Some(_)) => (1 + u32::from(full.shops)..=8).collect(),
        (None, None) => vec![5, 4, 3, 2],
    };
    let mut mix = asked.unit_mix.clone();
    mix.sort_by(|a, b| b.share.total_cmp(&a.share));
    let beds: Vec<[u32; 2]> = match mix.as_slice() {
        [] => vec![[3, 3], [2, 2], [1, 1]],
        [one] => vec![[one.bedrooms; 2]],
        [a, b, ..] => vec![[a.bedrooms, b.bedrooms]],
    };
    let mut out = Vec::new();
    for n in storeys {
        let mut brief = FullBrief {
            storeys: n,
            ..full.clone()
        };
        let count = usize::try_from(n).unwrap_or(1);
        if Protection::of(&brief, rules, count).lobby {
            continue;
        }
        let lot = Lot::of(&brief, rules);
        for sketch in point::Sketch::all(&brief, rules, &lot, &beds) {
            let per_floor = sketch.per_floor();
            // The shops take the place of the dwellings toward the street.
            let shops = if full.shops {
                sketch.toward_street()
            } else {
                0
            };
            brief.units = per_floor * n - shops;
            // Beside the shops a dwelling more on the ground becomes a storage room.
            let more = asked.units.map_or(0, |u| brief.units.abs_diff(u));
            if more > 0 && (!full.shops || more > 1 || asked.units > Some(brief.units)) {
                continue;
            }
            brief.units = asked.units.unwrap_or(brief.units);
            brief.unit_mix = shares(sketch.beds());
            let area = sketch.area() / 1_000_000;
            let wish: Mm = sketch
                .beds()
                .iter()
                .filter_map(|b| WISH.get(usize::try_from(*b).ok()?))
                .sum();
            let mut cost = (area - wish).abs() * 100 / wish.max(1);
            if let Some(gross) = asked.gross_area {
                let gross = mm(gross).max(1);
                cost += 3 * (area * Mm::from(n) * 1000 - gross).abs() * 100 / gross;
            }
            // What is open: large dwellings, two on a floor, five storeys.
            cost += sketch
                .beds()
                .iter()
                .map(|b| [40, 25, 6, 0][*b as usize % 4])
                .max()
                .unwrap_or(0);
            cost += if per_floor == 1 { 60 } else { 0 };
            cost += 30 * Mm::from(more);
            cost += 10 * Mm::from(n.abs_diff(5));
            out.push(Candidate {
                cost,
                brief: brief.clone(),
                draw: Box::new(move |brief, rules| {
                    let mut plan = sketch.build(brief, rules)?;
                    if brief.shops {
                        shops::on_the_ground(brief, &mut plan, Some(Side::South));
                        let (above, _) = shops::dwellings(&plan);
                        shops::store(brief, &mut plan, brief.units.saturating_sub(above));
                    }
                    Some(plan)
                }),
            });
        }
    }
    out
}

/// The narrow houses for a brief.
fn houses(asked: &Brief, full: &FullBrief, rules: &Rules) -> Vec<Candidate> {
    let mut out = Vec::new();
    for storeys in asked.storeys.map_or_else(|| vec![2, 3], |n| vec![n]) {
        for bedrooms in asked.bedrooms.map_or_else(|| vec![3, 2, 4], |n| vec![n]) {
            let mut brief = FullBrief {
                storeys,
                bedrooms,
                ..full.clone()
            };
            if !full.area_asked {
                brief.gross_area = 60.0 + 30.0 * f64::from(bedrooms);
            }
            for sketch in terrace::Sketch::all(&Lot::of(&brief, rules)) {
                let gross = mm(brief.gross_area).max(1);
                let area = sketch.area() / 1000 * Mm::from(storeys);
                let off = if full.area_asked {
                    (area - gross).abs() * 100 / gross
                } else {
                    sketch.off()
                };
                out.push(Candidate {
                    cost: off
                        + 40 * Mm::from(storeys.abs_diff(2))
                        + 50 * Mm::from(bedrooms.abs_diff(3)),
                    brief: brief.clone(),
                    draw: Box::new(move |brief, rules| sketch.build(brief, rules)),
                });
            }
        }
    }
    out
}

/// The small buildings with one stair and a corridor for a brief.
fn bars(asked: &Brief, full: &FullBrief, rules: &Rules) -> Vec<Candidate> {
    let mut out = Vec::new();
    let storeys = match asked.storeys {
        Some(n) => vec![n],
        None => (1..=6).collect(),
    };
    for n in storeys {
        let brief = FullBrief {
            storeys: n,
            ..full.clone()
        };
        let lot = Lot::of(&brief, rules);
        for turned in [false, true] {
            // The gables stand against the neighbours.
            if turned && lot.borders > 0 {
                continue;
            }
            let (lengths, depths) = if turned {
                let lengths = Lot::sizes(lot.depth, [12_000, 21_000, 30_000]);
                (lengths, Lot::sizes(lot.width, [11_500, 14_000, 16_000]))
            } else {
                let depths = Lot::sizes(lot.depth, [11_500, 14_000, 16_000]);
                (lot.widths([12_000, 21_000, 30_000]), depths)
            };
            for &length in &lengths {
                for &depth in &depths {
                    let gross = length * depth / 1_000_000 * Mm::from(n);
                    let wish = (mm(full.gross_area) / 1000).max(1);
                    // An open area is as near to the usual one as the plot allows.
                    let mut brief = brief.clone();
                    if !full.area_asked {
                        brief.gross_area = f64::from(i32::try_from(gross).unwrap_or(0));
                    }
                    let compact = Compact {
                        length,
                        depth,
                        turned,
                        borders: lot.borders,
                    };
                    let usual = Mm::from(n.abs_diff(full.storeys));
                    out.push(Candidate {
                        cost: (gross - wish).abs() * 100 / wish + 15 * usual,
                        brief,
                        draw: Box::new(move |brief, rules| compact.build(brief, rules)),
                    });
                }
            }
        }
    }
    out
}

fn shares(beds: &[u32]) -> Vec<UnitShare> {
    let share = |b: u32| {
        let n = beds.iter().filter(|x| **x == b).count();
        f64::from(u32::try_from(n).unwrap_or(1)) / f64::from(u32::try_from(beds.len()).unwrap_or(1))
    };
    let mut kinds = beds.to_vec();
    kinds.sort_unstable_by_key(|b| Reverse(*b));
    kinds.dedup();
    kinds
        .into_iter()
        .map(|bedrooms| UnitShare {
            bedrooms,
            share: share(bedrooms),
        })
        .collect()
}

/// The plan of a brief when it fits its plot.
///
/// # Errors
/// As [`crate::plan`], and [`refusal`] when the building would be larger than its plot.
pub fn within(asked: &Brief, rules: &Rules) -> Result<Plan, Error> {
    if let Some((seen, side)) = asked.seen_from_street() {
        let plan = on_plot(&seen, rules, side.vertical());
        return plan.map(|p| p.facing(side));
    }
    on_plot(asked, rules, false)
}

/// [`within`] for a brief as seen from its street; `turned` when that swaps the sizes of the plot.
fn on_plot(asked: &Brief, rules: &Rules, turned: bool) -> Result<Plan, Error> {
    let full = brief::complete(asked, rules)?;
    // No usual building is drawn where the ground is too small for any.
    let hopeless =
        limits(&full) && compact_only(&full, rules) && fitting(asked, rules, 1).is_empty();
    let why = || refused(asked, rules, turned);
    if let Some(error) = hopeless.then(why).flatten() {
        return Err(error);
    }
    let plan = crate::plan_with(asked, rules);
    let too_large = plan.as_ref().map_or(true, exceeds);
    too_large.then(why).flatten().map_or(plan, Err)
}

/// Why nothing for the brief can stand on its plot, with briefs near it that can.
#[must_use]
pub fn refusal(asked: &Brief, rules: &Rules) -> Option<Error> {
    match asked.seen_from_street() {
        Some((seen, side)) => refused(&seen, rules, side.vertical()),
        None => refused(asked, rules, false),
    }
}

fn refused(asked: &Brief, rules: &Rules, turned: bool) -> Option<Error> {
    let full = brief::complete(asked, rules).ok()?;
    let site = full.site?;
    let room = Lot::of(&full, rules);
    let more = rules.num("setback.per_storey_above_4") * f64::from(full.storeys.saturating_sub(4));
    let side = rules.num("setback.side") + more;
    let sides: Vec<String> = (0..2)
        .map(|i| if i < full.borders() { 0.0 } else { side })
        .map(|v| format!("{v}"))
        .collect();
    let briefs = proposals(asked, rules);
    let size = |w: f64, d: f64| {
        if turned {
            format!("{d} x {w}")
        } else {
            format!("{w} x {d}")
        }
    };
    let shown = |v: Mm| f64::from(i32::try_from(v.max(0)).unwrap_or(i32::MAX)) / 1000.0;
    let code = if briefs.is_empty() {
        codes::PLOT_UNFIT
    } else {
        codes::PLOT_EXCEEDED
    };
    let text: Vec<String> = briefs
        .iter()
        .map(|b| Value::Object(b.clone()).to_string())
        .collect();
    Some(
        Error::new(code)
            .with_arg("plot", size(site.width, site.depth))
            .with_arg("room", size(shown(room.width), shown(room.depth)))
            .with_arg("storeys", i64::from(full.storeys))
            .with_arg("front", rules.num("setback.front"))
            .with_arg("rear", rules.num("setback.rear") + more)
            .with_arg("sides", sides.join(" + "))
            .with_arg("briefs", text.join(" ; ")),
    )
}

/// The fields to change in a brief so that its building fits: a few ways near what was asked
/// for, each of them tried.
#[must_use]
pub fn proposals(asked: &Brief, rules: &Rules) -> Vec<Map<String, Value>> {
    let mut out: Vec<Map<String, Value>> = Vec::new();
    for open in looser(asked) {
        let Some(plan) = fits(&open, rules) else {
            continue;
        };
        let (change, brief) = settled(asked, &open, &plan);
        if change.is_empty() || out.contains(&change) || fits(&brief, rules).is_none() {
            continue;
        }
        out.push(change);
        if out.len() == PROPOSALS {
            break;
        }
    }
    out
}

fn fits(brief: &Brief, rules: &Rules) -> Option<Plan> {
    if let Some(plan) = fitting(brief, rules, 1).pop() {
        return Some(plan);
    }
    let full = brief::complete(brief, rules).ok()?;
    if compact_only(&full, rules) {
        return None;
    }
    let plan = crate::usual(full, rules).ok()?;
    suits(brief, &plan).then_some(plan)
}

/// The brief with some of its wishes left open, the nearest first.
fn looser(asked: &Brief) -> Vec<Brief> {
    let base = asked.clone();
    let attached = |attached| Brief {
        attached: Some(attached),
        ..base.clone()
    };
    let mut out = vec![
        Brief {
            units: None,
            ..base.clone()
        },
        Brief {
            storeys: None,
            ..base.clone()
        },
        attached(Attached::Twin),
        attached(Attached::Row),
        Brief {
            storeys: Some(asked.storeys.unwrap_or(2) + 1),
            ..attached(Attached::Row)
        },
        Brief {
            unit_mix: Vec::new(),
            bedrooms: None,
            ..base.clone()
        },
        Brief {
            gross_area: None,
            shape: Shape::Automatic,
            ..base.clone()
        },
        Brief {
            units: None,
            unit_mix: Vec::new(),
            gross_area: None,
            shape: Shape::Automatic,
            ..base.clone()
        },
        Brief {
            storeys: None,
            units: None,
            unit_mix: Vec::new(),
            bedrooms: None,
            gross_area: None,
            main_rooms: None,
            occupants: None,
            shape: Shape::Automatic,
            ..base.clone()
        },
    ];
    // Fewer buildings.
    let count = base.buildings.unwrap_or(1);
    for part in [3 * count / 4, count / 2, count / 4, 1] {
        if (1..count).contains(&part) {
            out.push(Brief {
                buildings: Some(part),
                ..base.clone()
            });
        }
    }
    out.retain(|b| *b != base);
    out
}

/// What a plan has decided where `open` differs from `asked`, and the brief that says so.
fn settled(asked: &Brief, open: &Brief, plan: &Plan) -> (Map<String, Value>, Brief) {
    let mut change = Map::new();
    let mut brief = asked.clone();
    let made = &plan.brief;
    let storeys = plan.buildings.first().map_or(1, |b| b.storeys.len());
    let storeys = u32::try_from(storeys).unwrap_or(1);
    let kind = asked.building_type;
    if asked.storeys != open.storeys && asked.storeys != Some(storeys) {
        brief.storeys = Some(storeys);
        change.insert("storeys".into(), json!(storeys));
    }
    if kind == BuildingType::Apartment && asked.units.is_some_and(|n| n != plan.metrics.units) {
        brief.units = Some(plan.metrics.units);
        change.insert("units".into(), json!(plan.metrics.units));
    }
    if asked.unit_mix != open.unit_mix && kind == BuildingType::Apartment {
        brief.unit_mix.clone_from(&made.unit_mix);
        change.insert("unit_mix".into(), json!(made.unit_mix));
    }
    if asked.bedrooms.is_some_and(|n| n != made.bedrooms) && kind == BuildingType::House {
        brief.bedrooms = Some(made.bedrooms);
        change.insert("bedrooms".into(), json!(made.bedrooms));
    }
    if asked.gross_area != open.gross_area {
        let area = plan.metrics.gross_area / f64::from(made.buildings.max(1));
        brief.gross_area = Some(area.round());
        change.insert("gross_area".into(), json!(area.round()));
    }
    for (field, asked, made, to) in [
        (
            "main_rooms",
            asked.main_rooms,
            open.main_rooms,
            &mut brief.main_rooms,
        ),
        (
            "occupants",
            asked.occupants,
            open.occupants,
            &mut brief.occupants,
        ),
    ] {
        if asked != made {
            *to = None;
            change.insert(field.into(), Value::Null);
        }
    }
    if asked.shape != open.shape {
        brief.shape = open.shape;
        change.insert("shape".into(), json!(open.shape));
    }
    if asked.attached != open.attached {
        brief.attached = open.attached;
        change.insert("attached".into(), json!(open.attached));
    }
    if asked.buildings != open.buildings {
        brief.buildings = open.buildings;
        change.insert("buildings".into(), json!(open.buildings));
    }
    (change, brief)
}
