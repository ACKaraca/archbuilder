//! Emergency lights and exit signs hang where the ways out need them, and only there.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::family::loaded::Component;
use archbuilder_model::{spatial, types};
use common::Env;
use serde_json::{Value, json};

#[test]
fn the_way_out_is_lit_and_signed() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let wall = |a: [f64; 2], b: [f64; 2]| {
        run(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "height": 3.0, "thickness": 0.2}),
        )["wall"]
            .clone()
    };
    // Offices over a corridor of 24 m, whose door is in the south wall at its east end.
    let south = wall([24.0, 0.0], [0.0, 0.0]);
    wall([24.0, 7.0], [24.0, 0.0]);
    wall([0.0, 7.0], [24.0, 7.0]);
    wall([0.0, 0.0], [0.0, 7.0]);
    let along = wall([0.0, 2.0], [24.0, 2.0]);
    wall([12.0, 2.0], [12.0, 7.0]);
    for (host, distance) in [(&south, 1.5), (&along, 1.0), (&along, 13.0)] {
        run(
            "archbuilder.door.place",
            json!({"wall": host, "distance": distance, "width": 1.0, "height": 2.1}),
        );
    }
    for (name, p) in [
        ("Corridor", [6.0, 1.0]),
        ("Office", [6.0, 5.0]),
        ("Office", [18.0, 5.0]),
    ] {
        run(
            "archbuilder.room.place",
            json!({"points": [p], "name": name}),
        );
    }
    let report = || run("archbuilder.escape_lighting.report", json!({}))["storeys"][0].clone();
    let before = report();
    let lacks = |of: &Value, finding: &str, place: &str| {
        let all = of["findings"].as_array().unwrap();
        all.iter()
            .any(|f| f["finding"] == finding && f["place"] == place)
    };
    for place in ["exit", "way"] {
        assert!(lacks(&before, "dark", place), "{place} {before}");
    }
    assert!(lacks(&before, "no_sign", "exit"), "{before}");
    let made = run("archbuilder.escape_lighting.lay_out", json!({}));
    let (lights, signs) = (
        made["lights"].as_u64().unwrap(),
        made["signs"].as_u64().unwrap(),
    );
    // One at the door, two or three more along the corridor, none in the offices.
    assert!((3..=5).contains(&lights), "{made}");
    assert!((1..=3).contains(&signs), "{made}");
    let after = report();
    assert!(after["findings"].as_array().unwrap().is_empty(), "{after}");
    let snapshot = env.snapshot();
    let mut over_door = false;
    for object in spatial::objects(&snapshot, types::COMPONENT) {
        let c = Component::of(&object).unwrap();
        assert!(c.origin[1] < 2.0 && c.origin[1] > 0.0, "{:?}", c.origin);
        over_door |= (c.offset - 2.25).abs() < 1.0e-9 && (c.origin[0] - 22.5).abs() < 0.8;
    }
    assert!(over_door);
    // A second run adds nothing.
    env.run("archbuilder.escape_lighting.lay_out", json!({}))
        .unwrap_err();
}
