//! Plans of many sizes and seeds: they tile, keep the rules, and are the same for the same seed.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use archbuilder_assist::plan::Severity;
use archbuilder_assist::{Brief, BuildingType, Plan, Rules, Target, emit, plan_with};

fn errors(plan: &Plan) -> Vec<String> {
    plan.findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .map(|f| {
            let storey = &plan.buildings[f.building].storeys[f.storey];
            let cell = f.cell.map(|c| storey.cells[c].name.clone());
            format!(
                "{} {:.2}/{:.2} s{} {cell:?}",
                f.rule, f.value, f.limit, f.storey
            )
        })
        .collect()
}

/// Plans every brief with both rule sets and three seeds; no plan may break a rule.
fn all_keep_the_rules(briefs: &[Brief]) {
    let mut bad = Vec::new();
    let mut kinds = std::collections::BTreeMap::<String, usize>::new();
    for name in Rules::NAMES {
        let rules = Rules::named(name).unwrap();
        for brief in briefs {
            for seed in 1..=3 {
                let brief = Brief {
                    seed: Some(seed),
                    ..brief.clone()
                };
                let what = format!(
                    "{:?} {name} seed {seed} storeys {:?} area {:?} units {:?} bedrooms {:?}",
                    brief.building_type,
                    brief.storeys,
                    brief.gross_area,
                    brief.units,
                    brief.bedrooms
                );
                match plan_with(&brief, &rules) {
                    Ok(plan) => {
                        let found = errors(&plan);
                        for f in &plan.findings {
                            let cell = f.cell.map(|c| {
                                let storey = &plan.buildings[f.building].storeys[f.storey];
                                storey.cells[c].name.clone()
                            });
                            let key = format!("{:?} {} {cell:?}", f.severity, f.rule);
                            *kinds.entry(key).or_default() += 1;
                        }
                        if !found.is_empty() {
                            bad.push(format!("{what}: {found:?}"));
                        }
                    }
                    Err(error) => bad.push(format!("{what}: {error:?}")),
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} bad\n{kinds:#?}\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn houses_of_every_size_keep_the_rules() {
    let mut briefs = Vec::new();
    for storeys in 1..=3 {
        for area in [90.0, 120.0, 150.0, 200.0, 260.0, 350.0] {
            for bedrooms in [2, 3, 4, 5] {
                briefs.push(Brief {
                    storeys: Some(storeys),
                    gross_area: Some(area),
                    bedrooms: Some(bedrooms),
                    ..Brief::default()
                });
            }
        }
    }
    all_keep_the_rules(&briefs);
}

#[test]
fn apartment_blocks_of_every_size_keep_the_rules() {
    let mut briefs = Vec::new();
    for (units, storeys) in [
        (6, 3),
        (8, 4),
        (10, 5),
        (12, 3),
        (20, 5),
        (24, 4),
        (30, 5),
        (40, 8),
        (48, 12),
        (60, 10),
    ] {
        briefs.push(Brief {
            building_type: BuildingType::Apartment,
            storeys: Some(storeys),
            units: Some(units),
            ..Brief::default()
        });
    }
    all_keep_the_rules(&briefs);
}

#[test]
fn the_same_seed_gives_the_same_steps_and_options_differ() {
    let rules = Rules::named("default").unwrap();
    let brief = Brief::default();
    let steps =
        |brief: &Brief| emit::steps(&plan_with(brief, &rules).unwrap(), &Target::NewProject);
    assert_eq!(steps(&brief), steps(&brief));
    let options = archbuilder_assist::options(&brief, &rules, 3).unwrap();
    assert!(options.len() > 1);
    assert_ne!(options[0].buildings, options[1].buildings);
    assert!(options.iter().all(|p| errors(p).is_empty()));
}
