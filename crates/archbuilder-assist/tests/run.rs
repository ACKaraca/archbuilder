//! A plan becomes a document in one undo step, and a refused step takes everything back.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::{Cancel, ObjectId};
use arc_command::{Permission, Registry, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_assist::agent::design::from_brief;
use archbuilder_assist::agent::sentence::read;
use archbuilder_assist::agent::tools::problems;
use archbuilder_assist::agent::{ApplyOptions, apply};
use archbuilder_assist::run::{RunOptions, preview, run};
use archbuilder_assist::steps::Step;
use archbuilder_assist::{Brief, Target, emit, plan, walls};
use archbuilder_model::types::{DOOR, ROOM, STAIR, STOREY, WALL, WINDOW};
use archbuilder_model::wall::Wall;
use archbuilder_model::{room, spatial};
use serde_json::json;

struct Env {
    document: Document,
    session: Session,
    registry: Registry,
}

fn env() -> Env {
    let document = Document::open(
        Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
        Arc::new(Evaluators::new()),
        DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        },
    )
    .unwrap();
    archbuilder_commands::install(&document);
    Env {
        document,
        session: Session::new(Surface::Automation, [Permission::Read, Permission::Edit]),
        registry: archbuilder_commands::registry().unwrap(),
    }
}

/// The steps of a small house without its drawings, which only cost time here.
fn house_steps() -> Vec<Step> {
    let plan = plan(&Brief::default()).unwrap();
    emit::steps(&plan, &Target::NewProject)
        .into_iter()
        .take_while(|s| !s.command.starts_with("archbuilder.view.create"))
        .collect()
}

#[test]
fn a_house_is_built_in_one_undo_step() {
    let env = env();
    let steps = house_steps();
    let options = RunOptions::new(1, "generate");
    let report = run(&env.registry, &env.document, &env.session, &steps, &options).unwrap();
    assert_eq!((report.steps, report.skipped.len()), (steps.len(), 0));
    let snapshot = env.document.snapshot();
    let count = |key: &str| spatial::objects(&snapshot, key).len();
    assert_eq!((count(STOREY), count(STAIR)), (3, 1));
    assert!(count(WALL) >= 16 && count(DOOR) >= 10 && count(WINDOW) >= 12);
    // Every room is closed by walls: it has an area.
    let rooms: Vec<_> = spatial::objects(&snapshot, STOREY)
        .iter()
        .flat_map(|s| room::of_storey(&snapshot, s.id))
        .collect();
    assert_eq!(rooms.len(), 11);
    for entry in rooms {
        assert!(entry.area().is_some_and(|a| a > 1.5), "{:?}", entry.room);
    }
    env.document.undo().wait().unwrap();
    let undone = env.document.snapshot();
    assert_eq!(spatial::objects(&undone, WALL).len(), 0);
    assert_eq!(spatial::objects(&undone, ROOM).len(), 0);
}

#[test]
fn a_refused_step_takes_everything_back_and_a_preview_leaves_the_document() {
    let env = env();
    let mut steps = house_steps();
    let options = RunOptions::new(1, "generate");
    let (report, copy) =
        preview(&env.registry, &env.document, &env.session, &steps, &options).unwrap();
    assert_eq!(report.steps, steps.len());
    assert!(!spatial::objects(&copy, WALL).is_empty());
    assert_eq!(env.document.snapshot().iter().count(), 0);
    let bad = json!({"start": [0.0, 0.0], "end": [0.0, 0.0]});
    steps.push(Step::new("archbuilder.wall.create", bad));
    let error = run(&env.registry, &env.document, &env.session, &steps, &options).unwrap_err();
    assert_eq!(error.code(), "ab.assist.step_failed");
    assert_eq!(spatial::objects(&env.document.snapshot(), WALL).len(), 0);
}

#[test]
fn a_cancelled_run_leaves_nothing() {
    let env = env();
    let cancel = Cancel::new();
    let stop = |done: usize, _: usize| {
        if done == 20 {
            cancel.cancel();
        }
    };
    let options = RunOptions {
        cancel: cancel.clone(),
        progress: Some(&stop),
        ..RunOptions::new(1, "generate")
    };
    let steps = house_steps();
    assert!(run(&env.registry, &env.document, &env.session, &steps, &options).is_err());
    assert_eq!(spatial::objects(&env.document.snapshot(), WALL).len(), 0);
}

/// A second building stands beside the first, with sheets of its own.
#[test]
fn a_building_is_added_to_a_project_that_has_one() {
    let env = env();
    let options = RunOptions::new(1, "generate");
    for _ in 0..2 {
        let plan = plan(&Brief::default()).unwrap();
        let steps = emit::steps(&plan, &Target::of(&env.document.snapshot()));
        let report = run(&env.registry, &env.document, &env.session, &steps, &options)
            .unwrap_or_else(|e| panic!("{:?}", e.details()));
        assert_eq!(report.skipped, Vec::new());
    }
    let snapshot = env.document.snapshot();
    let buildings = spatial::buildings(&snapshot);
    assert_eq!(buildings.len(), 2);
    let ends = |b: ObjectId| {
        let storeys = spatial::storeys(&snapshot, b);
        let walls = storeys
            .iter()
            .flat_map(|s| spatial::walls(&snapshot, s.storey.id));
        let ends = walls.flat_map(|w| {
            let w = Wall::of(&snapshot, &w).unwrap();
            [w.start[0], w.end[0]]
        });
        ends.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)))
    };
    let mut spans = [ends(buildings[0].id), ends(buildings[1].id)];
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(spans[1].0 - spans[0].1 > 9.0, "{spans:?}");
}

/// Builds the plan of a brief without its drawings and checks that the document has every room of
/// the plan, closed by walls and of the planned size, and that people can walk through it.
fn rooms_are_as_planned(brief: &str) {
    let env = env();
    let plan = plan(&serde_json::from_str(brief).unwrap()).unwrap();
    let steps: Vec<Step> = emit::steps(&plan, &Target::NewProject)
        .into_iter()
        .filter(|s| {
            let c = s.command.trim_start_matches("archbuilder.");
            let drawn = ["annotation.", "sheet.", "schedule.", "view."];
            !drawn.iter().any(|d| c.starts_with(d))
        })
        .collect();
    let options = RunOptions::new(1, "generate");
    let report = run(&env.registry, &env.document, &env.session, &steps, &options)
        .unwrap_or_else(|e| panic!("{brief}: {:?}", e.details()));
    assert_eq!(report.skipped, Vec::new());
    let snapshot = env.document.snapshot();
    let found = problems(&snapshot, &snapshot).to_string();
    assert!(!found.contains("ab.assist."), "{brief}: {found}");
    for (b, building) in plan.buildings.iter().enumerate() {
        for (k, storey) in building.storeys.iter().enumerate() {
            let id = report.bound[&emit::storey_name(b, k)].parse().unwrap();
            for entry in room::of_storey(&snapshot, id) {
                let planned: i64 = storey
                    .cells
                    .iter()
                    .filter(|c| {
                        // The number of a building among several begins with its letter.
                        let number = entry.room.number.as_deref().unwrap_or("");
                        number.trim_start_matches(char::is_alphabetic) == c.number
                    })
                    .map(|c| walls::clear_rect(storey, c).area())
                    .sum();
                let planned = planned as f64 / 1e6;
                let area = entry.area().unwrap_or(0.0);
                assert!(
                    (area - planned).abs() < 0.05 * planned + 0.3,
                    "{brief} {:?} {:?}: {area} {planned}",
                    entry.room.number,
                    entry.room.name
                );
            }
        }
    }
}

#[test]
fn the_rooms_of_every_kind_of_building_are_closed() {
    for brief in [
        r#"{"building_type":"apartment","units":6,"storeys":3}"#,
        r#"{"building_type":"apartment","units":8,"storeys":4}"#,
        r#"{"building_type":"apartment","units":9,"storeys":3}"#,
        r#"{"building_type":"apartment","units":8,"storeys":2,"unit_mix":[{"bedrooms":0,"share":1},{"bedrooms":4,"share":1}]}"#,
        r#"{"building_type":"apartment","units":8,"storeys":4,"shops":true}"#,
        r#"{"building_type":"apartment","storeys":3,"shop_count":4}"#,
        r#"{"building_type":"apartment","rules":"tr","storeys":5,"shop_count":2,"site":{"width":24,"depth":28}}"#,
        r#"{"building_type":"office","storeys":2,"gross_area":900}"#,
        r#"{"building_type":"hotel","storeys":2,"gross_area":1200}"#,
        r#"{"building_type":"estate","buildings":2,"units":4,"storeys":2}"#,
        r#"{"building_type":"school","storeys":2,"gross_area":1200}"#,
        r#"{"building_type":"house","storeys":2,"gross_area":180}"#,
    ] {
        rooms_are_as_planned(brief);
    }
}

#[test]
fn turned_buildings_have_their_rooms_stand_apart_and_get_every_part() {
    for brief in [
        r#"{"building_type":"estate","buildings":4,"units":2,"storeys":2,"layout":"court","turn":15}"#,
        r#"{"building_type":"house","buildings":3,"storeys":1,"layout":"arc"}"#,
        r#"{"building_type":"house","buildings":4,"attached":"twin","storeys":1,"layout":"zigzag"}"#,
        r#"{"building_type":"office","storeys":2,"gross_area":600,"turn":-35}"#,
    ] {
        rooms_are_as_planned(brief);
    }
    let brief = r#"{"building_type":"house","buildings":2,"storeys":1,"layout":"zigzag"}"#;
    let brief = serde_json::from_str(brief).unwrap();
    let env = env();
    let rules = archbuilder_assist::Rules::named("default").unwrap();
    let plan = archbuilder_assist::plan_with(&brief, &rules).unwrap();
    let mut options = RunOptions::new(1, "generate");
    options.finish = Some(plan.brief.finish(&rules));
    let steps = emit::steps(&plan, &Target::NewProject);
    let report = run(&env.registry, &env.document, &env.session, &steps, &options)
        .unwrap_or_else(|e| panic!("{:?}", e.details()));
    assert_eq!(report.skipped, Vec::new());
    assert_eq!(report.parts.len(), 4, "{:?}", report.parts);
    let parts = serde_json::to_string(&report.parts).unwrap();
    assert!(!parts.contains("site.entrance_path"), "{parts}");
    let snapshot = env.document.snapshot();
    let found = problems(&snapshot, &snapshot).to_string();
    assert!(!found.contains("ab.assist."), "{found}");
}

/// The figures of a proposal are the figures of the document after it was applied, and both are
/// what the sentence asked for.
#[test]
fn what_the_sentence_asks_for_and_the_proposal_states_is_built() {
    // The storeys, the buildings, and a room name with how many there are of it.
    for (text, storeys, buildings, room, rooms) in [
        (
            "1 storey primary school with 4 classrooms",
            1,
            1,
            "Classroom",
            4,
        ),
        (
            "3 storey primary school with 12 classrooms",
            3,
            1,
            "Classroom",
            12,
        ),
        ("2 katlı 14 odalı otel", 2, 1, "Oda", 14),
        ("40 room hotel, 4 floors", 4, 1, "Guest room", 40),
        ("20 room hotel, 3 floors", 3, 1, "Guest room", 20),
        (
            "2 storey clinic with 9 consulting rooms",
            2,
            1,
            "Consulting room",
            9,
        ),
        ("2 storey office, 10 offices", 2, 1, "Office", 10),
        ("3 storey dormitory for 40 students", 3, 1, "Room", 20),
        ("1 storey public building with 6 offices", 1, 1, "Office", 6),
        ("3 villalık site", 2, 3, "Salon", 3),
        ("2 katlı ikiz ev", 2, 2, "Salon", 2),
        ("3 storeys, 6 flats", 3, 1, "Kitchen", 6),
        ("altı dükkan olan 4 katlı apartman", 4, 1, "Dükkan", 3),
    ] {
        let env = env();
        let reading = read(text, "en");
        assert!(reading.ignored.is_empty(), "{text}: {:?}", reading.ignored);
        let brief = Brief {
            furnished: Some(false),
            ..reading.brief
        };
        let before = env.document.snapshot();
        let outcome = from_brief(
            &env.registry,
            &before,
            &brief,
            "en",
            1,
            &Cancel::new(),
            None,
        )
        .unwrap_or_else(|e| panic!("{text}: {:?}", e.details()));
        let design = outcome.design.unwrap();
        let options = ApplyOptions {
            group: "assist",
            only: None,
            review_set: None,
            cancel: Cancel::new(),
        };
        let proposal = outcome.proposal.unwrap();
        apply(
            &env.registry,
            &env.document,
            &env.session,
            &proposal,
            &options,
        )
        .unwrap();
        let snapshot = env.document.snapshot();
        let storey_ids = spatial::objects(&snapshot, STOREY);
        let of = |id: ObjectId| room::of_storey(&snapshot, id);
        let used = storey_ids.iter().filter(|s| !of(s.id).is_empty()).count();
        let all: Vec<_> = storey_ids.iter().flat_map(|s| of(s.id)).collect();
        let named = |name: &str| {
            let rest = |n: &str| n.strip_prefix(name).map(str::trim).map(str::to_owned);
            all.iter()
                .filter_map(|e| rest(&e.room.name))
                .filter(|rest| rest.chars().all(|c| c.is_ascii_digit()))
                .count()
        };
        let m = &design.metrics;
        assert_eq!(
            (used, spatial::buildings(&snapshot).len(), named(room)),
            (storeys * buildings, buildings, rooms),
            "{text}"
        );
        assert_eq!(
            (m.storeys as usize, m.buildings as usize, m.rooms as usize),
            (storeys, buildings, all.len()),
            "{text}"
        );
        assert_eq!(design.skipped, Vec::new(), "{text}");
    }
}

/// Walls that somebody drew stay as they are, and the new building stands clear of them.
#[test]
fn a_building_stands_clear_of_walls_that_are_there() {
    let env = env();
    let mut steps = vec![Step::new("archbuilder.project.new", json!({"name": "Old"}))];
    for (start, end) in [
        ([0.0, 0.0], [8.0, 0.0]),
        ([8.0, 0.0], [8.0, 6.0]),
        ([20.0, 20.0], [26.0, 20.0]),
    ] {
        let wall = json!({"start": start, "end": end});
        steps.push(Step::new("archbuilder.wall.create", wall));
    }
    let options = RunOptions::new(1, "walls");
    run(&env.registry, &env.document, &env.session, &steps, &options)
        .unwrap_or_else(|e| panic!("{:?}", e.details()));
    let before = env.document.snapshot();
    let old = spatial::buildings(&before)[0].id;
    let storeys = spatial::storeys(&before, old).len();
    let outcome = from_brief(
        &env.registry,
        &before,
        &Brief::default(),
        "en",
        1,
        &Cancel::new(),
        None,
    )
    .unwrap();
    assert!(outcome.design.unwrap().beside);
    let after = outcome.preview.unwrap();
    assert_eq!(spatial::storeys(&after, old).len(), storeys);
    // No two storeys have one name.
    let mut names: Vec<String> = spatial::objects(&after, STOREY)
        .iter()
        .filter_map(|s| archbuilder_model::types::text(&s.values, 0))
        .map(str::to_lowercase)
        .collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), spatial::objects(&after, STOREY).len());
    let drawn = spatial::objects(&before, WALL);
    for wall in spatial::objects(&after, WALL) {
        let line = Wall::of(&after, &wall).unwrap();
        if let Some(was) = drawn.iter().find(|w| w.id == wall.id) {
            assert_eq!(was.values, wall.values);
        } else {
            assert!(line.start[0].min(line.end[0]) > 35.9, "{line:?}");
        }
    }
}
