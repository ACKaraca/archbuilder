//! A duct through a wall and a riser through a floor get their openings once.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use common::Env;
use serde_json::json;

#[test]
fn runs_get_openings_in_walls_and_floors_once() {
    let env = Env::new();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "height": 3.0}),
    )
    .unwrap();
    env.run(
        "archbuilder.floor.create",
        json!({"points": [[0.0, -4.0], [6.0, -4.0], [6.0, -1.0], [0.0, -1.0]]}),
    )
    .unwrap();
    env.run(
        "archbuilder.duct.create",
        json!({"points": [[3.0, -2.0], [3.0, 2.0]], "elevation": 2.4, "width": 0.4, "height": 0.2}),
    )
    .unwrap();
    env.run(
        "archbuilder.pipe.create",
        json!({"points": [[2.0, -2.0, -1.0], [2.0, -2.0, 1.0]], "elevation": 0.0, "diameter": 0.1}),
    )
    .unwrap();
    let before = env.dump();
    assert!(
        env.run("archbuilder.run.openings", json!({"clearance": 2.0}))
            .is_err()
    );
    let made = env
        .run("archbuilder.run.openings", json!({}))
        .unwrap()
        .value;
    assert_eq!(made["openings"].as_array().unwrap().len(), 2, "{made}");
    assert!(made["blocked"].as_array().unwrap().is_empty());
    let again = env
        .run("archbuilder.run.openings", json!({}))
        .unwrap()
        .value;
    assert!(again["openings"].as_array().unwrap().is_empty(), "{again}");
    // The second run changed nothing, so it left no undo step.
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn a_duct_through_a_curved_wall_gets_an_opening_on_the_curve() {
    let env = Env::new();
    // A half circle of radius 3 around (3, 0), bulging to negative y; the duct passes it twice.
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "bulge": 1.0, "height": 3.0}),
    )
    .unwrap();
    env.run(
        "archbuilder.duct.create",
        json!({"points": [[-2.0, -1.5], [8.0, -1.5]], "elevation": 2.4, "width": 0.3, "height": 0.2}),
    )
    .unwrap();
    let made = env
        .run("archbuilder.run.openings", json!({}))
        .unwrap()
        .value;
    assert_eq!(made["openings"].as_array().unwrap().len(), 2, "{made}");
    // 30 degrees from each end of the arc.
    let s = env.snapshot();
    let mut at: Vec<f64> =
        archbuilder_model::spatial::objects(&s, archbuilder_model::types::WALL_OPENING)
            .iter()
            .map(|o| {
                archbuilder_model::insert::Insert::of(&s, o)
                    .unwrap()
                    .distance
            })
            .collect();
    at.sort_by(f64::total_cmp);
    let sixth = 3.0 * std::f64::consts::PI / 6.0;
    for (found, wanted) in at.iter().zip([sixth, 5.0 * sixth]) {
        assert!((found - wanted).abs() < 0.02, "{at:?}");
    }
    let again = env
        .run("archbuilder.run.openings", json!({}))
        .unwrap()
        .value;
    assert!(again["openings"].as_array().unwrap().is_empty(), "{again}");
}

#[test]
fn a_hung_pipe_lists_its_hangers_and_spools() {
    let env = Env::new();
    env.run(
        "archbuilder.pipe.create",
        json!({"points": [[0.0, 0.0], [10.0, 0.0]], "elevation": 2.5, "hanger_spacing": 2.0}),
    )
    .unwrap();
    assert!(
        env.run("archbuilder.run.fabrication", json!({"stock": 0.0}))
            .is_err()
    );
    let made = env
        .run("archbuilder.run.fabrication", json!({}))
        .unwrap()
        .value;
    assert_eq!(made["runs"][0]["hangers"], 5, "{made}");
    assert_eq!(made["runs"][0]["spools"], json!([6.0, 4.0]));
    assert_eq!(made["csv"].as_str().unwrap().lines().count(), 8);
}
