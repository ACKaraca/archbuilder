//! Plans of many sizes and seeds: they tile, keep the rules, and are the same for the same seed.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::collections::BTreeSet;

use arc_base::{ObjectId, id::Identifier};
use archbuilder_assist::brief::SiteBrief;
use archbuilder_assist::plan::{DoorKind, Severity, Use};
use archbuilder_assist::walls::{self, WallClass};
use archbuilder_assist::{Brief, BuildingType, Plan, Rules, Shape, Target, emit, plan_with};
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
    let mut before = Vec::new();
    for storey in plan.buildings.iter().flat_map(|b| &b.storeys) {
        let cells: Vec<_> = storey.cells.iter().map(|c| (c.rect, c.use_)).collect();
        // A storey like the one below it has the same walls.
        if cells == before {
            continue;
        }
        before = cells;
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
            // The thickest wall counts for a whole side of a cell; along the corridors of wings
            // that is the outer wall also where another corridor goes on.
            let parts = storey.cells.iter().filter(|c| c.number == cell.number);
            let wings = cell.use_ == Use::Corridor && parts.count() > 1;
            let share = if wings { 0.09 } else { 0.05 };
            if (area - planned).abs() > share * planned + 0.3 {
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
    all_with_seeds(briefs, 1..=3);
}

fn all_with_seeds(briefs: &[Brief], seeds: std::ops::RangeInclusive<u64>) {
    let mut bad = Vec::new();
    let mut kinds = std::collections::BTreeMap::<String, usize>::new();
    for name in Rules::NAMES {
        let rules = Rules::named(name).unwrap();
        for brief in briefs {
            for seed in seeds.clone() {
                let brief = Brief {
                    seed: Some(seed),
                    ..brief.clone()
                };
                let what = format!(
                    "{:?} {:?} {name} seed {seed} storeys {:?} area {:?} units {:?} bedrooms {:?}",
                    brief.building_type,
                    brief.shape,
                    brief.storeys,
                    brief.gross_area,
                    brief.units,
                    brief.bedrooms
                );
                match plan_with(&brief, &rules) {
                    Ok(plan) => {
                        let mut found = errors(&plan);
                        let shape = plan.buildings[0].shape;
                        if ![shape, Shape::Automatic, Shape::Bar].contains(&brief.shape) {
                            found.push(format!("made as {shape:?}"));
                        }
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
fn buildings_with_wings_keep_the_rules() {
    let mut briefs = Vec::new();
    let sizes = |kind| match kind {
        BuildingType::School => [(1, 1200.0), (2, 3000.0), (3, 6000.0)],
        BuildingType::Hotel => [(3, 2800.0), (5, 5000.0), (6, 9000.0)],
        BuildingType::Clinic => [(1, 900.0), (2, 2400.0), (3, 4500.0)],
        _ => [(2, 1400.0), (4, 4000.0), (6, 9000.0)],
    };
    for kind in [
        BuildingType::Office,
        BuildingType::School,
        BuildingType::Clinic,
        BuildingType::Public,
        BuildingType::Hotel,
        BuildingType::Dormitory,
    ] {
        for shape in [Shape::L, Shape::U, Shape::Courtyard, Shape::T] {
            for (storeys, area) in sizes(kind) {
                briefs.push(Brief {
                    building_type: kind,
                    shape,
                    storeys: Some(storeys),
                    gross_area: Some(area),
                    ..Brief::default()
                });
            }
        }
    }
    all_with_seeds(&briefs, 4..=4);
}

#[test]
fn houses_with_a_wing_keep_the_rules() {
    let mut briefs = Vec::new();
    for storeys in 1..=3 {
        for (area, bedrooms) in [(120.0, 2), (200.0, 4), (320.0, 6)] {
            briefs.push(Brief {
                shape: Shape::L,
                storeys: Some(storeys),
                gross_area: Some(area),
                bedrooms: Some(bedrooms),
                ..Brief::default()
            });
        }
    }
    all_keep_the_rules(&briefs);
}

#[test]
fn a_site_and_a_size_choose_the_form() {
    let rules = Rules::named("tr").unwrap();
    let plan = |shape, area, site: Option<(f64, f64)>| {
        let brief = Brief {
            building_type: BuildingType::Office,
            storeys: Some(4),
            gross_area: Some(area),
            shape,
            site: site.map(|(width, depth)| SiteBrief { width, depth }),
            ..Brief::default()
        };
        plan_with(&brief, &rules).unwrap()
    };
    let form = |p: &Plan| p.buildings[0].shape;
    let of_site = |p: &Plan| -> Vec<String> {
        let rules = p.findings.iter().map(|f| f.rule.clone());
        rules.filter(|r| r.starts_with("site.")).collect()
    };
    assert_eq!(form(&plan(Shape::Automatic, 2400.0, None)), Shape::Bar);
    // A bar would be 67 m long.
    let long = plan(Shape::Automatic, 4000.0, None);
    assert_ne!(form(&long), Shape::Bar);
    assert!(long.buildings[0].footprint.width() <= 60_000);
    // Of two sites a bar fits in, one is deep: the bar runs along its depth.
    let deep = plan(Shape::Automatic, 2400.0, Some((24.0, 60.0)));
    assert_eq!(form(&deep), Shape::Bar);
    let f = deep.buildings[0].footprint;
    assert!(f.depth() > f.width() && of_site(&deep).is_empty());
    let square = plan(Shape::Automatic, 2400.0, Some((42.0, 42.0)));
    assert_ne!(form(&square), Shape::Bar);
    assert!(of_site(&square).is_empty(), "{:?}", square.findings);
    let small = plan(Shape::Bar, 2400.0, Some((30.0, 30.0)));
    assert_eq!(of_site(&small), ["site.width"]);
}

#[test]
fn blocks_with_wings_keep_the_rules() {
    let mut briefs = Vec::new();
    for (shape, per_floor) in [
        (Shape::L, [4, 6, 9]),
        (Shape::U, [6, 9, 12]),
        (Shape::Courtyard, [8, 12, 16]),
        (Shape::T, [6, 8, 12]),
    ] {
        for (n, storeys) in per_floor.into_iter().zip([3, 5, 6]) {
            briefs.push(Brief {
                building_type: BuildingType::Apartment,
                shape,
                storeys: Some(storeys),
                units: Some(n * storeys),
                ..Brief::default()
            });
        }
    }
    all_with_seeds(&briefs, 4..=4);
}

/// What a plan has in front of its stairs: doors that withstand fire, lobbies, wells for their
/// air, and elevators that open to a lobby, on the storey above the ground.
fn protection(plan: &Plan) -> [usize; 4] {
    let storey = &plan.buildings[0].storeys[1];
    let count = |use_: Use| storey.cells.iter().filter(|c| c.use_ == use_).count();
    let fire = |c: usize| storey.cells[c].use_ == Use::FireLobby;
    let sliding = storey.doors.iter().filter(|d| d.kind == DoorKind::Sliding);
    [
        storey
            .doors
            .iter()
            .filter(|d| d.kind == DoorKind::Fire)
            .count(),
        count(Use::FireLobby),
        count(Use::AirShaft),
        sliding.filter(|d| fire(d.from)).count(),
    ]
}

#[test]
fn the_height_decides_how_the_stairs_are_protected() {
    let mut briefs = Vec::new();
    let shapes = [Shape::Bar, Shape::L, Shape::U, Shape::Courtyard];
    for storeys in [7, 8, 14, 18] {
        for building_type in [
            BuildingType::Apartment,
            BuildingType::Office,
            BuildingType::Hotel,
        ] {
            for shape in shapes {
                // The way out of such a hotel is too long in wings, and the court of a tall block
                // would be larger than its storeys.
                let hotel = building_type == BuildingType::Hotel
                    && (storeys == 18 || (storeys == 14 && shape == Shape::L));
                let block = building_type == BuildingType::Apartment && storeys > 8;
                if (hotel && shape != Shape::Bar) || (block && shape == Shape::Courtyard) {
                    continue;
                }
                // Storeys that need no third stair.
                let floor = if shape == Shape::Bar { 700 } else { 900 };
                let brief = Brief {
                    building_type,
                    shape,
                    storeys: Some(storeys),
                    storey_height: Some(3.0),
                    units: (building_type == BuildingType::Apartment).then_some(6 * storeys),
                    gross_area: (building_type != BuildingType::Apartment)
                        .then_some(f64::from(floor * storeys)),
                    seed: Some(2),
                    ..Brief::default()
                };
                let plan = plan_with(&brief, &Rules::named("tr").unwrap())
                    .unwrap_or_else(|e| panic!("{building_type:?} {shape:?} {storeys}: {e:?}"));
                let made = protection(&plan);
                let stairs = plan.buildings[0].stairs_on(1);
                // The doors and lobbies for each stair, and the elevators at a lobby; a building
                // can have more storeys than asked for.
                let [doors, lobbies, lifts] = match plan.buildings[0].storeys.len() {
                    ..=7 => [0, 0, 0],
                    8..=10 => [1, 0, 0],
                    11..=17 => [2, 1, 0],
                    _ => [2, 1, 1],
                };
                let wanted = [doors * stairs, lobbies * stairs, lobbies * stairs, lifts];
                assert_eq!(made, wanted, "{building_type:?} {shape:?} {storeys}");
                assert!(doors == 0 || stairs > 1);
                briefs.push(brief);
            }
        }
    }
    all_with_seeds(&briefs, 2..=2);
}

#[test]
fn protected_stairs_are_made_where_they_are_asked_for() {
    let rules = Rules::named("tr").unwrap();
    let mut brief = Brief {
        building_type: BuildingType::School,
        gross_area: Some(2000.0),
        storeys: Some(3),
        protected_stairs: Some(true),
        ..Brief::default()
    };
    let plan = plan_with(&brief, &rules).unwrap();
    let stairs = plan.buildings[0].stairs_on(1);
    assert_eq!(protection(&plan), [2 * stairs, stairs, stairs, 0]);
    assert_eq!(errors(&plan), Vec::<String>::new());
    // Two dwellings on a landing leave no place for a lobby, which a finding says.
    brief.building_type = BuildingType::Apartment;
    brief.gross_area = None;
    brief.units = Some(8);
    brief.storeys = Some(4);
    let plan = plan_with(&brief, &rules).unwrap();
    assert_eq!(protection(&plan), [1, 0, 0, 0]);
    assert_eq!(errors(&plan), Vec::<String>::new());
    assert!(plan.findings.iter().any(|f| f.rule == "fire.lobby.area"));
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

    // An open form gives options of different forms, and each can be made again from its brief.
    let brief = Brief {
        building_type: BuildingType::Office,
        storeys: Some(3),
        gross_area: Some(3000.0),
        ..Brief::default()
    };
    let options = archbuilder_assist::options(&brief, &rules, 3).unwrap();
    let forms: std::collections::BTreeSet<Shape> =
        options.iter().map(|p| p.buildings[0].shape).collect();
    assert_eq!(forms.len(), 3);
    for option in &options {
        assert!(errors(option).is_empty());
        let again = Brief {
            seed: Some(option.seed),
            shape: option.brief.shape,
            ..brief.clone()
        };
        let again = plan_with(&again, &rules).unwrap();
        assert_eq!(again.buildings, option.buildings);
    }
}

/// A shop has one room, one toilet and an entrance from the street, and no door to the block; the
/// dwellings asked for stand all the same.
fn shops_are_whole(brief: &Brief, plan: &Plan) -> Vec<String> {
    let mut bad = Vec::new();
    let ground = &plan.buildings[0].storeys[0];
    let shop = |i: usize| ground.cells[i].use_ == Use::Shop;
    let mut units: Vec<u32> = ground.cells.iter().filter_map(|c| c.unit).collect();
    units.sort_unstable();
    units.dedup();
    units.retain(|u| {
        let mut cells = ground.cells.iter();
        cells.any(|c| c.unit == Some(*u) && c.use_ == Use::Shop)
    });
    for unit in &units {
        let own: Vec<_> = ground
            .cells
            .iter()
            .filter(|c| c.unit == Some(*unit))
            .collect();
        let wet = own.iter().filter(|c| c.use_ == Use::Wc).count();
        if wet != 1 || own.iter().any(|c| ![Use::Shop, Use::Wc].contains(&c.use_)) {
            bad.push(format!("shop {unit}: {own:?}"));
        }
        let entrances = ground.doors.iter().filter(|d| d.to.is_none());
        if !entrances
            .into_iter()
            .any(|d| ground.cells[d.from].unit == Some(*unit))
        {
            bad.push(format!("shop {unit} has no entrance"));
        }
    }
    let through = ground.doors.iter().any(|d| {
        d.to.is_some_and(|to| ground.cells[to].unit != ground.cells[d.from].unit)
            && (shop(d.from) || d.to.is_some_and(shop))
    });
    let made = u32::try_from(units.len()).unwrap();
    if through || made == 0 || made != plan.metrics.shops {
        bad.push(format!("{made} shops, joined {through}"));
    }
    let low = |s: &archbuilder_assist::steps::Step| {
        s.command == "archbuilder.window.place" && s.params["sill"].as_f64() == Some(0.3)
    };
    let steps = emit::steps(plan, &Target::NewProject);
    if steps.iter().filter(|s| low(s)).count() < units.len() {
        bad.push("a shop without a shop window".to_owned());
    }
    let pieces = archbuilder_assist::furniture::pieces(ground);
    let inside = |cell: &archbuilder_assist::plan::Cell, r: &archbuilder_assist::geom::Rect| {
        cell.rect.contains(r.center())
    };
    for wet in ground.cells.iter().filter(|c| c.use_ == Use::Wc) {
        let has =
            |p: &&archbuilder_assist::furniture::Piece| p.family == "wc" && inside(wet, &p.rect);
        if !pieces.iter().any(|p| has(&p)) {
            bad.push(format!("{} has no toilet", wet.name));
        }
    }
    for door in ground.doors.iter().filter(|d| shop(d.from)) {
        let Some(side) = door.side else { continue };
        let line = ground.cells[door.from].rect.side(side).0;
        let near = |p: &&archbuilder_assist::furniture::Piece| {
            p.family == "desk" && (p.rect.side(side).0 - line).abs() < 1500
        };
        if let Some(p) = pieces.iter().find(near) {
            bad.push(format!("a counter at the shop window: {:?}", p.rect));
        }
    }
    // The number asked for, or one more; one less where no floor takes the last ones.
    let asked = brief.units.unwrap_or(0);
    if plan.metrics.units.abs_diff(asked) > 1 {
        bad.push(format!("{} dwellings for {asked}", plan.metrics.units));
    }
    bad
}

#[test]
fn the_storeys_above_the_shops_have_the_dwellings_asked_for() {
    for (storeys, units, made) in [(4, 8, 9), (4, 12, 12), (4, 22, 22), (2, 2, 2), (5, 20, 20)] {
        let brief = Brief {
            building_type: BuildingType::Apartment,
            storeys: Some(storeys),
            units: Some(units),
            shops: Some(true),
            ..Brief::default()
        };
        let plan = plan_with(&brief, &Rules::named("tr").unwrap()).unwrap();
        assert_eq!(plan.metrics.units, made, "{units} on {storeys}");
        assert_eq!(plan.metrics.storeys, storeys);
        let ground = &plan.buildings[0].storeys[0].cells;
        let homes = ground.iter().filter(|c| c.use_ == Use::Living).count();
        assert_eq!(homes > 0, units == 22, "{units} on {storeys}");
    }
    // Three on a floor without shops, too.
    let brief = Brief {
        building_type: BuildingType::Apartment,
        storeys: Some(3),
        units: Some(9),
        ..Brief::default()
    };
    let plan = plan_with(&brief, &Rules::named("tr").unwrap()).unwrap();
    assert_eq!(plan.metrics.units, 9);
}

#[test]
fn blocks_with_shops_keep_the_rules() {
    let mut briefs = Vec::new();
    for (units, storeys) in [(2, 2), (6, 4), (14, 3), (20, 5)] {
        for shape in [Shape::Automatic, Shape::L] {
            for shop_count in [None, Some(3)] {
                briefs.push(Brief {
                    building_type: BuildingType::Apartment,
                    storeys: Some(storeys),
                    units: Some(units),
                    shape,
                    shops: Some(true),
                    shop_count,
                    ..Brief::default()
                });
            }
        }
    }
    let mut bad = Vec::new();
    for brief in &briefs {
        let plan = plan_with(brief, &Rules::named("tr").unwrap()).unwrap();
        let found = shops_are_whole(brief, &plan);
        bad.extend(found);
    }
    assert!(bad.is_empty(), "{bad:#?}");
    all_keep_the_rules(&briefs);

    // Without a number of dwellings the floors are as large as the shops need.
    let many = Brief {
        units: None,
        shop_count: Some(6),
        ..briefs[2].clone()
    };
    let plan = plan_with(&many, &Rules::named("tr").unwrap()).unwrap();
    assert_eq!(plan.metrics.shops, 6);
    // Shops need a storey for the dwellings.
    let low = Brief {
        storeys: Some(1),
        ..many
    };
    assert!(plan_with(&low, &Rules::named("tr").unwrap()).is_err());
}

#[test]
fn a_room_list_is_kept_and_a_small_building_stays_small() {
    use archbuilder_assist::check::rooms;
    let brief: Brief = serde_json::from_value(serde_json::json!({
        "building_type": "school", "storeys": 2, "only_these_rooms": true,
        "rooms": [
            { "use": "classroom", "count": 8, "area": 50 },
            { "use": "office", "name": "Head's office", "area": 20 },
            { "use": "multi_purpose", "name": "Cafeteria", "area": 60, "storey": "ground" }
        ]
    }))
    .unwrap();
    let rules = Rules::named("default").unwrap();
    let list = rooms(&plan_with(&brief, &rules).unwrap());
    let has = |start: &str| list.iter().any(|line| line.starts_with(start));
    assert!(has("8 x Classroom:") && has("1 x Head's office:") && has("1 x Cafeteria:"));
    for other in [
        "Library",
        "Teachers' room",
        "Laboratory",
        "Workshop",
        "Store",
    ] {
        assert!(!list.iter().any(|line| line.contains(other)), "{list:?}");
    }

    for building_type in ["clinic", "office", "public"] {
        let brief: Brief = serde_json::from_value(serde_json::json!({
            "building_type": building_type, "storeys": 1, "gross_area": 150
        }))
        .unwrap();
        let plan = plan_with(&brief, &rules).unwrap();
        assert!(
            plan.metrics.gross_area < 180.0,
            "{building_type} {:?}",
            rooms(&plan)
        );
    }
}

#[test]
fn a_wish_takes_the_place_of_the_usual_room() {
    let brief: Brief = serde_json::from_value(serde_json::json!({
        "building_type": "school", "rooms": [
            { "use": "library", "name": "Book room" },
            { "use": "meeting", "name": "Head's Office" }
        ]
    }))
    .unwrap();
    let plan = plan_with(&brief, &Rules::named("default").unwrap()).unwrap();
    let list = archbuilder_assist::check::rooms(&plan);
    let lines = |name: &str| list.iter().filter(|line| line.contains(name)).count();
    assert_eq!(
        [
            lines("1 x Book room:"),
            lines("Library"),
            lines("1 x Head's Office:"),
            lines("Head's office")
        ],
        [1, 0, 1, 0],
        "{list:?}"
    );
}

#[test]
fn shops_look_to_the_street_wherever_it_is() {
    use archbuilder_assist::geom::Side;
    let rules = Rules::named("tr").unwrap();
    let brief = |street: Side, shops: u32| -> Brief {
        serde_json::from_value(serde_json::json!({
            "building_type": "apartment", "storeys": 5, "units": 8, "shop_count": shops,
            "site": {"width": 24, "depth": 30}, "street": street, "rules": "tr",
        }))
        .unwrap()
    };
    let off = |plan: &Plan| -> Vec<Option<String>> {
        let of = |f: &&archbuilder_assist::plan::Finding| f.rule.starts_with("brief.shops");
        let found = plan.findings.iter().filter(of);
        found.map(|f| f.room.clone()).collect()
    };
    for street in Side::ALL {
        for shops in [2, 3] {
            let plan = plan_with(&brief(street, shops), &rules).unwrap();
            let ground = &plan.buildings[0].storeys[0];
            let doors = ground.doors.iter().filter(|d| d.to.is_none());
            let shop = |i: usize| ground.cells[i].use_ == Use::Shop;
            let at: BTreeSet<_> = doors
                .filter(|d| shop(d.from) && d.side == Some(street))
                .map(|d| ground.cells[d.from].unit)
                .collect();
            assert_eq!(at.len(), shops as usize, "{street:?}");
            assert_eq!(plan.metrics.units, 8, "{street:?}");
            assert_eq!(off(&plan), [], "{street:?}");
            let site = plan.brief.site.unwrap();
            assert_eq!(
                (site.width, site.depth, plan.brief.street),
                (24.0, 30.0, Some(street))
            );
        }
    }
    // On the short side there is no room for four; the one that is elsewhere is named.
    let four = off(&plan_with(&brief(Side::South, 4), &rules).unwrap());
    assert!(
        four.iter().flatten().any(|room| room.starts_with("Dükkan")),
        "{four:?}"
    );
}
