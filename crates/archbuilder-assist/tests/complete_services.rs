//! The services added to buildings that stand: every fixture and terminal is piped or ducted
//! without open ends but those of the risers, devices are on circuits, and nothing twice.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_assist::Brief;
use archbuilder_assist::brief::BuildingType;
use archbuilder_assist::complete::Part;
use archbuilder_model::network::{Issue, Network};
use archbuilder_model::structural::{self, Column};
use archbuilder_model::types::{COLUMN, COMPONENT, LEVEL, SYSTEM};
use archbuilder_model::view::{self, Category, PlanView};
use archbuilder_model::{circuit, run, spatial};
use common::*;

/// The half sizes along x and y of a column, which may be turned a quarter.
fn half_sizes(c: &Column, width: f64, depth: f64) -> [f64; 2] {
    if c.rotation.sin().abs() > 0.7 {
        [depth / 2.0, width / 2.0]
    } else {
        [width / 2.0, depth / 2.0]
    }
}

/// Checks the systems and columns; the number of elements made. A connection counted as not made
/// may show as an open end.
fn check(env: &Env, unconnected: usize) -> usize {
    let s = env.document.snapshot();
    let runs = run::all(&s);
    let columns: Vec<([f64; 2], [f64; 2], f64)> = spatial::objects(&s, COLUMN)
        .iter()
        .map(|o| {
            let c = Column::from_values(&o.values).unwrap();
            let section = structural::section(&s, c.section).unwrap();
            let level = structural::level_of(&s, o).unwrap();
            (
                c.center(&section),
                half_sizes(&c, section.width, section.depth),
                level,
            )
        })
        .collect();
    for d in &runs {
        for w in d.world_path().windows(2) {
            // Level pieces stay out of the columns of their storey.
            if (w[0][2] - w[1][2]).abs() > 0.01 {
                continue;
            }
            for i in 1..50 {
                let t = f64::from(i) / 50.0;
                let p = [0, 1].map(|a| w[0][a] + (w[1][a] - w[0][a]) * t);
                let ends = [w[0], w[1]]
                    .iter()
                    .any(|e| (e[0] - p[0]).hypot(e[1] - p[1]) < 0.06);
                for (c, half, level) in &columns {
                    assert!(
                        ends || (w[0][2] - level - 1.5).abs() > 1.5
                            || (p[0] - c[0]).abs() > half[0]
                            || (p[1] - c[1]).abs() > half[1],
                        "a run through a column: {p:?} {c:?}"
                    );
                }
            }
        }
    }
    let network = Network::of(&s);
    let risers: Vec<_> = runs
        .iter()
        .filter(|d| {
            d.world_path()
                .windows(2)
                .all(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]) < 0.01)
        })
        .map(|d| d.id)
        .collect();
    let found = network.check();
    let loose: Vec<_> = found
        .iter()
        .filter(|(issue, id)| *issue != Issue::OpenEnd || !risers.contains(id))
        .collect();
    let shown: Vec<_> = loose
        .iter()
        .filter_map(|(issue, id)| {
            let d = runs.iter().find(|d| d.id == *id)?;
            Some((*issue, d.system.as_ref().map(|s| s.class), d.world_path()))
        })
        .collect();
    assert!(
        loose.iter().all(|l| l.0 == Issue::OpenEnd) && loose.len() <= unconnected,
        "{loose:?} {shown:?}"
    );
    let components = spatial::objects(&s, COMPONENT).len();
    components + runs.len() + spatial::objects(&s, SYSTEM).len() + circuit::all(&s).len()
}

fn services(env: &Env) -> serde_json::Value {
    let before = errors(env);
    let report = env.add(&[Part::Structure, Part::Services]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let done = &report.parts[1];
    let s = env.document.snapshot();
    for level in spatial::objects(&s, LEVEL) {
        for o in view::of_storey(&s, level.id) {
            let found = PlanView::from_values(&o.values).unwrap();
            assert!(!found.shows(Category::Pipe) && !found.shows(Category::Electrical));
        }
    }
    let unconnected = count(&done.report["buildings"][0], "unconnected");
    let unconnected = usize::try_from(unconnected).unwrap();
    let made = check(env, unconnected);
    assert_eq!(errors(env), before);
    let again = env.add(&[Part::Structure, Part::Services]);
    assert_eq!(again.steps, 0, "{:?}", again.parts);
    assert_eq!(check(env, unconnected), made);
    done.report["buildings"][0].clone()
}

fn count(report: &serde_json::Value, key: &str) -> u64 {
    report[key].as_u64().unwrap()
}

#[test]
fn a_house_gets_water_radiators_and_circuits() {
    let report = services(&built(&Brief {
        storeys: Some(2),
        ..Brief::default()
    }));
    assert_eq!(report["climate"], "radiators");
    assert_eq!(count(&report, "unconnected"), 0);
    for key in ["pipes", "radiators", "luminaires", "sockets", "circuits"] {
        assert!(count(&report, key) > 0, "{key}");
    }
}

#[test]
fn an_apartment_block_gets_a_panel_in_each_dwelling() {
    let report = services(&built(&Brief {
        building_type: BuildingType::Apartment,
        storeys: Some(5),
        ..Brief::default()
    }));
    assert_eq!(report["climate"], "radiators");
    assert!(count(&report, "panels") >= 15);
    assert!(count(&report, "risers") > 0);
}

#[test]
fn shops_get_a_panel_and_water_of_their_own() {
    let env = built(&Brief {
        building_type: BuildingType::Apartment,
        storeys: Some(4),
        units: Some(6),
        shops: Some(true),
        ..Brief::default()
    });
    let report = services(&env);
    assert_eq!(count(&report, "unconnected"), 0);
    // Six dwellings, two shops and the building.
    assert!(count(&report, "panels") >= 9, "{report}");
}

#[test]
fn an_office_is_ventilated_from_the_corridor() {
    let report = services(&built(&Brief {
        building_type: BuildingType::Office,
        storeys: Some(6),
        ..Brief::default()
    }));
    assert_eq!(report["climate"], "supply_and_exhaust_air");
    assert!(count(&report, "air_terminals") > 0 && count(&report, "ducts") > 0);
}

#[test]
fn a_school_is_ventilated() {
    let report = services(&built(&Brief {
        building_type: BuildingType::School,
        storeys: Some(3),
        ..Brief::default()
    }));
    assert_eq!(report["climate"], "supply_and_exhaust_air");
}

#[test]
fn two_rooms_drawn_by_hand_get_radiators_and_power() {
    let report = services(&drawn());
    assert_eq!(count(&report, "radiators"), 1);
    assert_eq!(count(&report, "panels"), 1);
    // There is no sanitary object, so no water is piped to nothing.
    assert_eq!(count(&report, "risers"), 2);
}
