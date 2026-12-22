//! Runs in model groups and through phases.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use common::Env;
use serde_json::json;

#[test]
fn a_grouped_run_is_placed_again_and_a_demolished_run_leaves_the_network() {
    let env = Env::new();
    let made = env
        .run(
            "archbuilder.duct.create",
            json!({"points": [[0.0, 0.0], [4.0, 0.0]], "elevation": 2.7}),
        )
        .unwrap()
        .value;
    let run = made["run"].as_str().unwrap().to_owned();
    let open = |env: &Env| {
        env.run("archbuilder.system.check", json!({}))
            .unwrap()
            .value["open_ends"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(open(&env), 2);

    let group = env
        .run("archbuilder.group.create", json!({"ids": [run]}))
        .unwrap()
        .value;
    let before = env.dump();
    let storey = archbuilder_model::spatial::lowest_storey(&env.snapshot())
        .unwrap()
        .id
        .to_string();
    env.run(
        "archbuilder.group.place",
        json!({"group": group["group"], "storey": storey, "origin": [0.0, 10.0]}),
    )
    .unwrap();
    let mut rows: Vec<f64> = archbuilder_model::run::all(&env.snapshot())
        .iter()
        .map(|d| d.run.path[0][1])
        .collect();
    rows.sort_by(f64::total_cmp);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!((rows[1] - rows[0] - 10.0).abs() < 1e-9, "{rows:?}");
    assert_eq!(open(&env), 4);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);

    let loose = env
        .run(
            "archbuilder.pipe.create",
            json!({"points": [[0.0, -5.0], [4.0, -5.0]], "elevation": 2.7}),
        )
        .unwrap()
        .value;
    assert_eq!(open(&env), 4);
    env.run("archbuilder.phase.create", json!({})).unwrap();
    env.run(
        "archbuilder.element.demolish",
        json!({"elements": [loose["run"]]}),
    )
    .unwrap();
    assert_eq!(open(&env), 2);
}

#[test]
fn a_run_is_mirrored_and_rotated_with_its_heights() {
    let env = Env::new();
    let made = env
        .run(
            "archbuilder.duct.create",
            json!({"points": [[1.0, 1.0], [3.0, 1.0], [3.0, 2.0, 3.0]], "elevation": 2.7}),
        )
        .unwrap()
        .value;
    let path = |env: &Env| {
        archbuilder_model::run::all(&env.snapshot())[0]
            .run
            .path
            .clone()
    };
    let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9);
    let start = path(&env);
    env.run(
        "archbuilder.modify.mirror",
        json!({"objects": [made["run"]], "axis": [[0.0, 0.0], [0.0, 1.0]], "keep": false}),
    )
    .unwrap();
    for (a, b) in path(&env).into_iter().zip(&start) {
        assert!(near(a, [-b[0], b[1], b[2]]), "{a:?} {b:?}");
    }
    env.document.undo().wait().unwrap();
    env.run(
        "archbuilder.modify.rotate",
        json!({"objects": [made["run"]], "base": [0.0, 0.0], "angle": "90 deg"}),
    )
    .unwrap();
    for (a, b) in path(&env).into_iter().zip(&start) {
        assert!(near(a, [-b[1], b[0], b[2]]), "{a:?} {b:?}");
    }
}
