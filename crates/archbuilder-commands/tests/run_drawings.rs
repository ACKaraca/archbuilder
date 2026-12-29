//! The shop drawings of runs: parts, flat patterns and cut list, all derived from the runs.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::fabrication::{self, PartKind};
use archbuilder_model::schedule::{Category, Cell, Schedule, table};
use common::Env;
use serde_json::json;

#[test]
fn runs_are_drawn_as_parts_that_follow_them() {
    let env = Env::new();
    assert!(env.run("archbuilder.run.draw_parts", json!({})).is_err());
    env.run(
        "archbuilder.duct.create",
        json!({"points": [[0.0, 0.0], [4.4, 0.0], [4.4, 3.4]], "elevation": 2.6,
                   "width": 0.4, "height": 0.2}),
    )
    .unwrap();
    env.run(
        "archbuilder.pipe.create",
        json!({"points": [[0.0, 5.0], [8.0, 5.0]], "elevation": 2.5, "diameter": 0.1}),
    )
    .unwrap();
    let before = env.dump();
    let made = env
        .run("archbuilder.run.draw_parts", json!({}))
        .unwrap()
        .value;
    // The runs, the flat patterns and the cut list.
    assert_eq!(made["sheets"].as_array().unwrap().len(), 3, "{made}");
    assert!(made["without_pattern"].as_array().unwrap().is_empty());
    let snapshot = env.document.snapshot();
    let parts = fabrication::parts(&snapshot, None);
    // 4 m and 3 m less the elbow's 0.4 m each: 1.5 + 1.5 + 1.0 and 1.5 + 1.5; the pipe 6 + 2.
    let said: Vec<(String, f64, usize)> = parts
        .iter()
        .map(|p| (p.mark.clone(), (p.length * 1000.0).round(), p.count))
        .collect();
    assert_eq!(
        said,
        [
            ("D1".to_owned(), 1500.0, 4),
            ("D2".to_owned(), 1000.0, 1),
            ("D3".to_owned(), 628.0, 1),
            ("P1".to_owned(), 6000.0, 1),
            ("P2".to_owned(), 2000.0, 1),
        ]
    );
    assert!(matches!(parts[2].kind, PartKind::Elbow { radius, .. } if (radius - 0.4).abs() < 1e-9));
    let rows = |category| {
        table(&snapshot, &Schedule::new("T", category))
            .unwrap()
            .rows
    };
    assert_eq!(rows(Category::RunParts).len(), 5);
    let cuts = rows(Category::CutList);
    assert_eq!(cuts.len(), 2);
    assert!(
        cuts[1]
            .cells
            .contains(&Cell::Text("P2 (2000 mm)".to_owned()))
    );

    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn runs_are_joined_by_tapers_collars_and_couplings() {
    let env = Env::new();
    let duct = |points: serde_json::Value, width: f64| {
        env.run(
            "archbuilder.duct.create",
            json!({"points": points, "width": width, "height": 0.2}),
        )
        .unwrap();
    };
    duct(json!([[0.0, 0.0, 2.6], [4.0, 0.0, 2.6]]), 0.4);
    duct(json!([[4.0, 0.0, 2.6], [7.0, 0.0, 2.6]]), 0.2);
    duct(json!([[2.0, 0.0, 2.6], [2.0, 2.0, 2.6]]), 0.2);
    duct(json!([[7.0, 0.0, 2.6], [9.0, 0.0, 2.6]]), 0.2);
    let snapshot = env.document.snapshot();
    let parts = fabrication::parts(&snapshot, None);
    let found = |test: fn(&PartKind) -> bool| parts.iter().find(|p| test(&p.kind)).cloned();
    let taper = found(|k| matches!(k, PartKind::Transition { .. })).unwrap();
    assert_eq!(taper.size_text(), "400 x 200 / 200 x 200");
    assert!((taper.length - 0.4).abs() < 1e-9);
    assert_eq!(fabrication::blanks(&taper).len(), 2);
    assert!(found(|k| matches!(k, PartKind::Tee { .. })).is_some());
    assert_eq!(found(|k| *k == PartKind::Coupling).unwrap().count, 1);
    // 2.6 m after the taper: 1.5 + 1.1. The branch starts at the side of the duct: 1.5 + 0.3.
    for length in [1.1, 0.3] {
        assert!(
            parts
                .iter()
                .any(|p| p.kind == PartKind::Straight && (p.length - length).abs() < 1e-6),
            "{length}: {parts:?}"
        );
    }
    let solids: usize = archbuilder_model::run::all(&snapshot)
        .iter()
        .map(|d| fabrication::extras(&snapshot, d.id).unwrap().len())
        .sum();
    assert_eq!(solids, 3);
}

#[test]
fn runs_beside_each_other_share_hangers_that_carry_their_weight() {
    let env = Env::new();
    let pipe = |y: f64, z: f64| {
        env.run(
            "archbuilder.pipe.create",
            json!({"points": [[0.0, y, z], [8.0, y, z]], "diameter": 0.1}),
        )
        .unwrap()
        .value["run"]
            .clone()
    };
    let runs = [pipe(0.0, 2.5), pipe(0.5, 2.5), pipe(9.0, 2.5)];
    assert!(
        env.run("archbuilder.run.share_hangers", json!({"runs": [runs[0]]}))
            .is_err()
    );
    let before = env.dump();
    let made = env
        .run("archbuilder.run.share_hangers", json!({"runs": runs}))
        .unwrap()
        .value;
    assert_eq!(made["shared"], 4, "{made}");
    let snapshot = env.document.snapshot();
    let hangers = archbuilder_model::hanger::hangers(&snapshot);
    // Four channels for the two pipes and four rods for the one far away.
    assert_eq!(hangers.len(), 8);
    let d = &archbuilder_model::run::all(&snapshot)[0];
    let weight = archbuilder_model::hanger::weight(&snapshot, d);
    // 4.5 mm of steel wall and water: 10.6 + 6.5 kg a meter.
    assert!((weight / 9.81 - 17.1).abs() < 0.3, "{weight}");
    let all: f64 = hangers.iter().map(|h| h.load).sum();
    assert!((all - 3.0 * 8.0 * weight).abs() < 1e-6);
    for h in hangers.iter().filter(|h| h.runs.len() == 2) {
        assert_eq!((h.rods.len(), h.bars.len()), (2, 1));
        assert!((h.rod_load - 2.0 * weight).abs() < 1e-6);
        assert_eq!(h.thread(), Some(8));
        assert_eq!(h.solids().unwrap().len(), 3);
    }
    let rows = table(&snapshot, &Schedule::new("H", Category::Hangers))
        .unwrap()
        .rows;
    assert_eq!(rows.len(), 2);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn a_riser_stands_on_the_floors_it_passes() {
    let env = Env::new();
    env.run(
        "archbuilder.floor.create",
        json!({"points": [[-2.0, -2.0], [2.0, -2.0], [2.0, 2.0], [-2.0, 2.0]]}),
    )
    .unwrap();
    env.run(
        "archbuilder.pipe.create",
        json!({"points": [[0.0, 0.0, -1.0], [0.0, 0.0, 2.0]], "diameter": 0.1,
               "hanger_spacing": 2.0}),
    )
    .unwrap();
    let snapshot = env.document.snapshot();
    let hangers = archbuilder_model::hanger::hangers(&snapshot);
    assert_eq!(hangers.len(), 1);
    assert_eq!(
        hangers[0].kind,
        archbuilder_model::hanger::HangerKind::Clamp
    );
    assert!(hangers[0].point[2].abs() < 1e-9);
    assert_eq!(hangers[0].solids().unwrap().len(), 2);
}

#[test]
fn runs_of_two_storeys_are_joined() {
    let env = Env::new();
    let above = env
        .run("archbuilder.storey.add", json!({"elevation": 9.0}))
        .unwrap()
        .value["storey"]
        .clone();
    env.run(
        "archbuilder.pipe.create",
        json!({"points": [[0.0, 0.0, 2.0], [0.0, 0.0, 9.0]], "diameter": 0.1}),
    )
    .unwrap();
    env.run(
        "archbuilder.pipe.create",
        json!({"points": [[0.0, 0.0, 0.0], [0.0, 0.0, 3.0]], "diameter": 0.1, "storey": above}),
    )
    .unwrap();
    let snapshot = env.document.snapshot();
    let joints = archbuilder_model::fitting::joints(&snapshot);
    assert_eq!(joints.len(), 1);
    assert_ne!(joints[0].run.storey, joints[0].other.storey);
    assert_eq!(joints[0].solids().unwrap().len(), 1);
}
