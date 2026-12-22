//! Generative building design: from a brief to a building, headless.
//!
//! A [`Brief`] says what is wanted; every field may be left out. The planner lays out storeys as
//! rectangular cells in integer millimetres ([`plan::Plan`]), checks them against a rule set
//! ([`Rules`]) and turns the plan into a list of ordinary document commands ([`steps::Step`]).
//! [`run::run`] runs the list as one undo step. The same brief, seed and rule set give the same
//! steps.
//!
//! [`provider`] speaks to a language model in one of two documented wire formats. No function in
//! this crate panics.

use arc_base::{Error, Result};

pub mod agent;
pub mod apartment;
pub mod brief;
pub mod catalog;
pub mod check;
pub mod complete;
pub mod core;
pub mod docs;
pub mod emit;
pub mod error;
pub mod estate;
pub mod furniture;
pub mod geom;
pub mod house;
pub mod names;
pub mod outside;
pub mod pair;
pub mod plan;
pub mod plot;
pub mod point;
pub mod program;
pub mod provider;
pub mod rules;
pub mod run;
pub mod shops;
pub mod spine;
pub mod stairs;
pub mod steps;
pub mod terrace;
pub mod units;
pub mod villa;
pub mod walls;
pub mod wings;

pub use brief::{Brief, BuildingType, FullBrief, Shape};
pub use emit::Target;
pub use plan::Plan;
pub use rules::Rules;

/// Designs a building for `brief` with the rule set it names.
///
/// # Errors
/// The errors of [`brief::complete`]; `ab.assist.no_layout` when nothing fits.
pub fn plan(brief: &Brief) -> Result<Plan> {
    let rules = Rules::named(brief.rules.as_deref().unwrap_or("default"))?;
    plan_with(brief, &rules)
}

/// How many seeds are tried for a plan that keeps every rule.
const TRIES: u64 = 12;

/// How many of the compact buildings for a small plot the seeds go through.
const COMPACT: u64 = 3;

/// Designs a building for `brief` with a given rule set. When the plan of the seed breaks a rule,
/// the next seeds are tried; when none keeps all rules, the plan with the fewest errors is
/// returned with its findings. When the plan is larger than the plot of the brief, a compact
/// building that fits is taken if there is one.
///
/// # Errors
/// As [`plan`].
pub fn plan_with(brief: &Brief, rules: &Rules) -> Result<Plan> {
    let full = brief::complete(brief, rules)?;
    let nth = usize::try_from(full.seed.saturating_sub(1) % COMPACT).unwrap_or(0);
    let compact = || {
        let mut found = plot::fitting(brief, rules, nth + 1);
        let last = found.len().checked_sub(1)?;
        Some(found.swap_remove(nth.min(last)))
    };
    if !plot::limits(&full) {
        return usual(full, rules);
    }
    if plot::compact_only(&full, rules) {
        return compact().map_or_else(|| usual(full, rules), Ok);
    }
    let plan = usual(full, rules);
    if plan.as_ref().is_ok_and(|p| plot::suits(brief, p)) {
        return plan;
    }
    compact().map_or(plan, Ok)
}

/// The first plan of a few seeds that breaks no rule.
pub(crate) fn usual(full: FullBrief, rules: &Rules) -> Result<Plan> {
    let mut best: Option<(usize, Plan)> = None;
    let mut refused = Error::new(error::codes::NO_LAYOUT);
    for i in 0..TRIES {
        let mut full = full.clone();
        full.seed = full.seed.wrapping_add(i.wrapping_mul(7919));
        // More rooms than the area takes: the last tries are for a house that is larger.
        let larger = f64::from(u32::try_from(i.saturating_sub(TRIES / 2)).unwrap_or(0));
        if full.building_type == BuildingType::House {
            full.gross_area *= 1.0 + 0.12 * larger;
        }
        // An office of an open size grows until everybody has a desk.
        let grows = full.building_type == BuildingType::Office && !full.area_asked;
        if grows && full.occupants > 0 {
            full.gross_area *= 1.0 + 0.08 * f64::from(u32::try_from(i).unwrap_or(0));
        }
        match design(full, rules) {
            Ok(plan) => {
                let errors = plan
                    .findings
                    .iter()
                    .filter(|f| {
                        f.severity == plan::Severity::Error || grows && f.rule == "brief.desks"
                    })
                    .count();
                if errors == 0 {
                    return Ok(plan);
                }
                if best.as_ref().is_none_or(|(n, _)| errors < *n) {
                    best = Some((errors, plan));
                }
            }
            Err(error) => refused = error,
        }
    }
    best.map(|(_, plan)| plan).ok_or(refused)
}

/// Several designs for one brief, the best first: plans of different seeds that keep every rule
/// and differ from each other.
///
/// # Errors
/// As [`plan`], when no seed gives a plan.
pub fn options(brief: &Brief, rules: &Rules, count: u32) -> Result<Vec<Plan>> {
    let full = brief::complete(brief, rules)?;
    let count = usize::try_from(count.clamp(1, 20)).unwrap_or(1);
    if plot::limits(&full)
        && (plot::compact_only(&full, rules)
            || !usual(full.clone(), rules).is_ok_and(|p| plot::suits(brief, &p)))
    {
        let compact = plot::fitting(brief, rules, count);
        if !compact.is_empty() {
            return Ok(compact);
        }
    }
    let mut found: Vec<(f64, Plan)> = Vec::new();
    for i in 0..u64::try_from(count).unwrap_or(1) * 4 {
        let mut full = full.clone();
        full.seed = full.seed.wrapping_add(i);
        let Ok(plan) = design(full, rules) else {
            continue;
        };
        let broken = plan
            .findings
            .iter()
            .any(|f| f.severity == plan::Severity::Error);
        if !broken && !found.iter().any(|(_, p)| p.buildings == plan.buildings) {
            found.push((check::score(&plan).total, plan));
        }
    }
    if found.is_empty() {
        return plan_with(brief, rules).map(|p| vec![p]);
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    if full.shape == Shape::Automatic && count > 1 {
        let others = other_forms(&full, rules, found.first().map(|(_, p)| p));
        found.splice(1..1, others);
    }
    found.truncate(count);
    Ok(found.into_iter().map(|(_, p)| p).collect())
}

/// A plan of each form that is not the one of `first`, the best one first; without those that
/// break a rule, miss the size by a quarter or leave the site when `first` does not.
fn other_forms(full: &FullBrief, rules: &Rules, first: Option<&Plan>) -> Vec<(f64, Plan)> {
    let Some(first) = first else {
        return Vec::new();
    };
    let worse = |plan: &Plan| {
        let new = |rule: &str| !first.findings.iter().any(|f| f.rule == rule);
        plan.metrics.gross_area > first.metrics.gross_area * 1.25
            || plan.findings.iter().any(|f| {
                f.severity == plan::Severity::Error || (f.rule.starts_with("site.") && new(&f.rule))
            })
    };
    let mut out: Vec<(f64, Plan)> = Shape::ALL
        .into_iter()
        .filter(|s| ![Shape::Automatic, first.metrics.shape].contains(s))
        .filter_map(|shape| {
            let full = FullBrief {
                shape,
                ..full.clone()
            };
            design(full, rules).ok()
        })
        .filter(|p| p.metrics.shape == p.brief.shape && !worse(p))
        .map(|p| (check::score(&p).total, p))
        .collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out
}

/// The plan of one seed, checked and measured.
fn design(full: FullBrief, rules: &Rules) -> Result<Plan> {
    let mut rng = geom::Rng::new(full.seed);
    let mut buildings = match full.building_type {
        BuildingType::House => estate::houses(&full, rules, &mut rng)?,
        BuildingType::Apartment => vec![apartment::block(&full, rules, &mut rng)?],
        BuildingType::Estate => estate::estate(&full, rules, &mut rng)?,
        _ => vec![program::building(&full, rules, &mut rng)?],
    };
    if let ([building], true) = (buildings.as_mut_slice(), full.street != geom::Side::South) {
        let doors = |side| {
            let ground = building.storeys.first().into_iter().flat_map(|s| &s.doors);
            let ways = [plan::DoorKind::Single, plan::DoorKind::Double];
            let mut ways = ground.filter(move |d| d.to.is_none() && ways.contains(&d.kind));
            ways.any(|d| d.side == Some(side))
        };
        let plan = if doors(geom::Side::North) && !doors(geom::Side::South) {
            building.clone().mirrored(false)
        } else {
            building.clone()
        };
        *building = plan.facing(full.street);
    }
    for building in &buildings {
        plan::check_tiling(building)?;
    }
    Ok(finish(full, rules, buildings))
}

/// The plan of buildings with its figures and what the checks find.
pub fn finish(full: FullBrief, rules: &Rules, buildings: Vec<plan::BuildingPlan>) -> Plan {
    let mut plan = Plan {
        seed: full.seed,
        rules: rules.id.clone(),
        brief: full,
        fire_door_minutes: rules.num("fire.door.minutes"),
        buildings,
        plot: None,
        metrics: plan::Metrics::default(),
        findings: Vec::new(),
    };
    plan.metrics = check::metrics(&plan, rules);
    plan.findings = check::check(&plan, rules);
    plan
}
