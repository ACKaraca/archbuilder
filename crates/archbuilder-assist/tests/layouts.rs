//! Plans of many sizes and seeds: they tile, keep the rules, and are the same for the same seed.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use arc_base::{ObjectId, id::Identifier};
use archbuilder_assist::plan::Severity;
use archbuilder_assist::walls::{self, WallClass};
use archbuilder_assist::{Brief, BuildingType, Plan, Rules, Target, emit, plan_with};
use archbuilder_model::room;
use archbuilder_model::wall::{JoinStyle, LocationLine, Wall};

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

/// The rooms of a plan that the walls of the model leave open or make another size.
fn open_rooms(plan: &Plan) -> Vec<String> {
    let line = |p: [i64; 2]| p.map(|v| f64::from(i32::try_from(v).unwrap()) / 1000.0);
    let mut out = Vec::new();
    for storey in plan.buildings.iter().flat_map(|b| &b.storeys) {
        let walls: Vec<(ObjectId, Wall)> = walls::walls(storey)
            .iter()
            .zip(1_u128..)
            .map(|(run, n)| {
                let (thickness, location) = match run.class {
                    WallClass::Exterior => (0.365, LocationLine::Exterior),
                    WallClass::Party => (0.2, LocationLine::Center),
                    WallClass::Partition => (0.1, LocationLine::Center),
                };
                let wall = Wall {
                    start: line(run.start),
                    end: line(run.end),
                    thickness,
                    core: [0.0; 2],
                    height: 3.0,
                    base_offset: 0.0,
                    location,
                    start_join: JoinStyle::Auto,
                    end_join: JoinStyle::Auto,
                    bulge: 0.0,
                    lean: [0.0; 2],
                };
                (ObjectId::from_u128(n), wall)
            })
            .collect();
        let mut rooms = std::collections::BTreeMap::new();
        for cell in storey.cells.iter().filter(|c| !c.number.is_empty()) {
            let r = walls::clear_rect(storey, cell);
            let middle = line([(r.x0 + r.x1) / 2, (r.y0 + r.y1) / 2]);
            let room = rooms
                .entry(cell.number.clone())
                .or_insert((middle, 0, cell));
            room.1 += r.area();
        }
        let points: Vec<_> = rooms.values().map(|(at, ..)| *at).collect();
        for ((_, planned, cell), print) in rooms.values().zip(room::footprints(&walls, &points)) {
            let planned = line([planned / 1000, 0])[0];
            let area = print.boundary().area();
            if (area - planned).abs() > 0.05 * planned + 0.3 {
                out.push(format!(
                    "open {} {:?} {area} {planned}",
                    cell.name, cell.rect
                ));
            }
        }
    }
    out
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
                        let mut found = errors(&plan);
                        found.extend(open_rooms(&plan));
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
        for area in [60.0, 90.0, 120.0, 150.0, 200.0, 260.0, 350.0, 400.0] {
            for bedrooms in 1..=6 {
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
    ]
    .into_iter()
    .chain((2..=8).flat_map(|storeys| [1, 2, 4, 7, 11, 16, 24].map(|units| (units, storeys))))
    {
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
fn buildings_from_a_room_list_keep_the_rules() {
    use BuildingType as T;
    let mut briefs = Vec::new();
    for building_type in [
        T::Office,
        T::School,
        T::Clinic,
        T::Public,
        T::Hotel,
        T::Dormitory,
    ] {
        let default = Brief {
            building_type,
            ..Brief::default()
        };
        briefs.push(default.clone());
        for (storeys, area) in [
            (1, 600.0),
            (2, 1200.0),
            (3, 2000.0),
            (4, 4000.0),
            (6, 6000.0),
        ] {
            briefs.push(Brief {
                storeys: Some(storeys),
                gross_area: Some(area),
                ..default.clone()
            });
        }
    }
    all_keep_the_rules(&briefs);
}

#[test]
fn a_school_has_a_classroom_for_every_thirty_pupils() {
    let brief: Brief =
        serde_json::from_str(r#"{"building_type":"school","occupants":360}"#).unwrap();
    let plan = archbuilder_assist::plan(&brief).unwrap();
    let rooms = plan.buildings[0].storeys.iter().flat_map(|s| &s.cells);
    let classrooms = rooms.filter(|c| c.name.starts_with("Classroom")).count();
    assert_eq!(classrooms, 12);
}

#[test]
fn the_blocks_of_an_estate_stand_apart() {
    let brief: Brief = serde_json::from_str(r#"{"building_type":"estate","buildings":5}"#).unwrap();
    let plan = archbuilder_assist::plan(&brief).unwrap();
    assert_eq!(plan.buildings.len(), 5);
    assert!(errors(&plan).is_empty());
    let site = |b: &archbuilder_assist::plan::BuildingPlan| {
        let (f, [x, y]) = (b.footprint, b.origin);
        [f.x0 + x, f.y0 + y, f.x1 + x, f.y1 + y]
    };
    for (i, a) in plan.buildings.iter().enumerate() {
        for b in &plan.buildings[i + 1..] {
            let (a, b) = (site(a), site(b));
            let apart = (b[0] - a[2])
                .max(a[0] - b[2])
                .max((b[1] - a[3]).max(a[1] - b[3]));
            assert!(apart >= 6000, "{a:?} {b:?}");
        }
    }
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
