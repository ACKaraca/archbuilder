//! The services added to buildings that stand: every fixture and terminal is piped or ducted
//! without open ends but those of the risers, devices are on circuits, and nothing twice.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_assist::Brief;
use archbuilder_assist::brief::BuildingType;
use archbuilder_assist::complete::Part;
use archbuilder_model::family::library;
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::network::{Issue, Network};
use archbuilder_model::structural::{self, Column};
use archbuilder_model::types::{COLUMN, COMPONENT, LEVEL, SYSTEM};
use archbuilder_model::view::{self, Category, PlanView};
use archbuilder_model::wall::Wall;
use archbuilder_model::{circuit, room, run, spatial};
use common::*;
use std::collections::{BTreeMap, BTreeSet};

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
            let path = d.world_path();
            // A riser that goes over to a wall on the way down starts below the ground floor.
            path[0][2] < -0.5
                || path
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
fn every_storey_of_a_turkish_house_has_power() {
    // The names of the rooms tell their use: a "Hol" takes the panel of its storey.
    let report = services(&built(&Brief {
        storeys: Some(2),
        gross_area: Some(200.0),
        bedrooms: Some(4),
        language: Some("tr".to_owned()),
        ..Brief::default()
    }));
    assert_eq!(count(&report, "unconnected"), 0);
    assert_eq!(count(&report, "panels"), 2);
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

/// What a plumber looks for: nothing in a lift or a stair, a radiator in every heated room, a
/// boiler for every dwelling and none where people sleep or wash, the panel out of the living
/// rooms, and the heating of a dwelling in its own rooms.
#[allow(clippy::too_many_lines, reason = "one list of checks")]
fn sound(env: &Env) {
    let s = env.document.snapshot();
    let rooms: Vec<(ObjectId, room::Entry)> = spatial::buildings(&s)
        .iter()
        .flat_map(|b| spatial::storeys(&s, b.id))
        .flat_map(|l| {
            let id = l.storey.id;
            room::of_storey(&s, id).into_iter().map(move |r| (id, r))
        })
        .collect();
    let at = |storey: ObjectId, p: [f64; 2]| {
        rooms
            .iter()
            .find(|(k, r)| *k == storey && within(&r.footprint.polygon, p))
            .map(|(_, r)| &r.room)
    };
    let named = |r: &str, words: &[&str]| words.iter().any(|w| r.to_lowercase().contains(w));
    let mut placed: BTreeMap<&str, Vec<(ObjectId, [f64; 2])>> = BTreeMap::new();
    let keys: BTreeMap<ObjectId, &str> = library::FAMILIES
        .iter()
        .map(|f| (library::family_id(f.0), f.0))
        .collect();
    let families: BTreeMap<ObjectId, &str> = loaded::families(&s)
        .iter()
        .filter_map(|f| Some((f.record, *keys.get(&f.definition().ok()?.header.id)?)))
        .collect();
    let types: BTreeMap<ObjectId, &str> = loaded::family_types(&s)
        .iter()
        .filter_map(|t| Some((t.id, *families.get(&t.family)?)))
        .collect();
    for storey in rooms.iter().map(|r| r.0).collect::<BTreeSet<_>>() {
        for o in spatial::children(&s, COMPONENT, storey) {
            let c = Component::of(&o).unwrap();
            if let Some(key) = types.get(&c.family_type) {
                // The origin is a corner of the family.
                let [w, d] = match *key {
                    "radiator" => [1.0, 0.1],
                    "boiler" => [0.6, 0.45],
                    _ => [0.5, 0.15],
                };
                let (sin, cos) = c.rotation.sin_cos();
                let middle = [
                    c.origin[0] + (cos * w - sin * d) / 2.0,
                    c.origin[1] + (sin * w + cos * d) / 2.0,
                ];
                placed.entry(key).or_default().push((storey, middle));
            }
        }
    }
    // The outer faces of the walls bound the building; no run lies in the outer half of one.
    let corners: Vec<[f64; 2]> = rooms
        .iter()
        .map(|r| r.0)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .flat_map(|storey| spatial::walls(&s, storey))
        .filter_map(|o| Wall::of(&s, &o))
        .flat_map(|w| w.facets()[0].plain_footprint())
        .collect();
    let [low, high] = [f64::min, f64::max]
        .map(|pick| [0, 1].map(|a| corners.iter().map(|c| c[a]).reduce(pick).unwrap()));
    for d in run::all(&s) {
        for p in d.world_path() {
            assert!(
                (0..2).all(|a| p[a] > low[a] + 0.15 && p[a] < high[a] - 0.15),
                "a run outside the building: {p:?} of {low:?} {high:?}"
            );
        }
        let storey = spatial::get(&s, d.id).unwrap().header.owner.unwrap();
        let heating = d
            .system
            .as_ref()
            .is_some_and(|y| y.class.name().starts_with("heating"));
        let mut units = BTreeSet::new();
        for w in d.world_path().windows(2) {
            for i in 0..=40 {
                let t = f64::from(i) / 40.0;
                let p = [0, 1].map(|a| w[0][a] + (w[1][a] - w[0][a]) * t);
                if let Some(r) = at(storey, p) {
                    assert!(
                        !named(&r.name, &["elevator", "stair"]),
                        "a run in {}: {p:?}",
                        r.name
                    );
                    units.extend(r.department.clone());
                }
            }
        }
        assert!(!heating || units.len() <= 1, "heating through {units:?}");
        let soil = d.system.as_ref().is_some_and(|y| y.class.name() == "soil");
        let crossed = d.world_path().windows(2).any(|w| {
            let middle = [0, 1].map(|a| f64::midpoint(w[0][a], w[1][a]));
            at(storey, middle).is_some_and(|r| named(&r.name, &["corridor"]))
        });
        assert!(
            !(soil && crossed),
            "a drain crosses the corridor: {:?}",
            d.world_path()
        );
    }
    let centers = |key: &str| -> Vec<(&str, Option<&str>)> {
        placed
            .get(key)
            .into_iter()
            .flatten()
            .filter_map(|(k, p)| at(*k, *p))
            .map(|r| (r.name.as_str(), r.department.as_deref()))
            .collect()
    };
    for (name, _) in centers("panel_board") {
        assert!(
            !named(name, &["living", "bed", "bath", "stair"]),
            "panel in {name}"
        );
    }
    for (name, _) in centers("boiler") {
        assert!(!named(name, &["bed", "bath", "stair"]), "boiler in {name}");
    }
    let units: BTreeSet<&str> = rooms
        .iter()
        .filter_map(|r| r.1.room.department.as_deref())
        .collect();
    assert!(centers("boiler").len() >= units.len().max(1), "{units:?}");
    let radiators = placed.get("radiator").cloned().unwrap_or_default();
    for (storey, r) in &rooms {
        if named(&r.room.name, &["living", "bed", "bath", "kitchen"]) {
            assert!(
                radiators
                    .iter()
                    .any(|(k, p)| k == storey && within(&r.footprint.polygon, *p)),
                "no radiator in {}",
                r.room.name
            );
        }
    }
}

/// Whether the point is inside the outline.
fn within(polygon: &[[f64; 2]], p: [f64; 2]) -> bool {
    let next = polygon.iter().cycle().skip(1);
    let crossed = polygon.iter().zip(next).filter(|(a, b)| {
        (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
    });
    crossed.count() % 2 == 1
}

#[test]
fn houses_and_shop_blocks_are_piped_as_a_plumber_would() {
    for brief in [
        Brief {
            storeys: Some(2),
            ..Brief::default()
        },
        Brief {
            building_type: BuildingType::Apartment,
            storeys: Some(4),
            units: Some(12),
            shops: Some(true),
            ..Brief::default()
        },
    ] {
        let env = built(&brief);
        let report = services(&env);
        assert_eq!(count(&report, "unconnected"), 0, "{}", report);
        assert!(count(&report, "boilers") > 0);
        sound(&env);
    }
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
    // Each of the two rooms: one under its window, one on a wall of the room without.
    assert_eq!(count(&report, "radiators"), 2);
    assert_eq!(count(&report, "panels"), 1);
    // There is no sanitary object, so no water is piped to nothing; the boiler feeds the radiator
    // straight, with no riser between them.
    assert_eq!(count(&report, "boilers"), 1);
    assert_eq!(count(&report, "risers"), 0);
}
