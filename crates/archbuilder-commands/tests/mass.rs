//! Concept masses through the registry: create, floor area, build, copy, undo and refusal.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::spatial;
use archbuilder_model::types::{FLOOR, MASS, ROOF, WALL};
use common::Env;
use serde_json::json;

fn count(env: &Env, key: &str) -> usize {
    spatial::objects(&env.snapshot(), key).len()
}

#[test]
fn a_mass_measures_its_storeys_and_builds_walls_floors_and_a_roof() {
    let env = Env::new();
    let square = json!([[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]]);
    let before = env.dump();
    for params in [
        json!({"points": [[0.0, 0.0], [10.0, 0.0]]}),
        json!({"points": [[0.0, 0.0], [10.0, 6.0], [10.0, 0.0], [0.0, 6.0]]}),
        json!({"points": square, "height": 0.1}),
    ] {
        assert!(env.run("archbuilder.mass.create", params).is_err());
    }
    assert!(env.run("archbuilder.mass.build", json!({})).is_err());
    assert_eq!(env.dump(), before);

    let made = env
        .run(
            "archbuilder.mass.create",
            json!({"points": square, "height": 6.0}),
        )
        .unwrap()
        .value;
    assert_eq!(made["footprint"].as_f64(), Some(60.0));
    assert!(made["gross_floor_area"].as_f64().unwrap() >= 60.0);
    let with_mass = env.dump();
    let built = env
        .run("archbuilder.mass.build", json!({"mass": made["mass"]}))
        .unwrap()
        .value;
    let floors = built["floors"].as_array().unwrap().len();
    assert!(floors >= 1);
    assert_eq!(count(&env, FLOOR), floors);
    assert_eq!(count(&env, WALL), 4 * floors);
    assert_eq!(count(&env, ROOF), 1);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), with_mass);

    env.run(
        "archbuilder.modify.copy",
        json!({"objects": [made["mass"]], "displacement": [20.0, 0.0]}),
    )
    .unwrap();
    assert_eq!(count(&env, MASS), 2);
    env.document.undo().wait().unwrap();
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}
