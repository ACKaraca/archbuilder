//! The way of a vehicle drawn in a plan and a ramp divided for one.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::ramp::Placed;
use archbuilder_model::vehicle::{Kind, climb};
use archbuilder_model::{spatial, types};
use common::Env;
use serde_json::{Value, json};

#[test]
fn a_way_is_drawn_with_what_stands_in_it() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    run(
        "archbuilder.wall.create",
        json!({"start": [10.0, -5.0], "end": [10.0, 5.0], "height": 3.0, "thickness": 0.2}),
    );
    let way = |points: Value, check: bool| {
        run(
            "archbuilder.vehicle.sweep",
            json!({"points": points, "check": check}),
        )
    };
    let blocked = way(json!([[0.0, 0.0], [20.0, 0.0]]), true);
    assert!(!blocked["hits"].as_array().unwrap().is_empty());
    assert!(blocked["annotations"].as_array().unwrap().is_empty());
    let free = way(json!([[0.0, 0.0], [0.0, 20.0]]), false);
    assert!(free["hits"].as_array().unwrap().is_empty());
    let drawn = free["annotations"].as_array().unwrap().len();
    assert!(drawn >= 8);
    let there = spatial::objects(&env.snapshot(), types::ANNOTATION).len();
    assert_eq!(there, drawn);
    let none = env.run("archbuilder.vehicle.sweep", json!({}));
    assert_eq!(none.err().unwrap().code(), "ab.cmd.vehicle_no_line");
}

#[test]
fn a_ramp_gets_gentle_ends_and_still_arrives() {
    let env = Env::new();
    let ramp = env
        .run(
            "archbuilder.ramp.create",
            json!({"start": [0.0, 0.0], "direction": 0.0, "length": 12.0, "rise": 3.0}),
        )
        .unwrap()
        .value["ramp"]
        .clone();
    let read = || {
        let snapshot = env.snapshot();
        let object = &spatial::objects(&snapshot, types::RAMP)[0];
        climb(&Placed::of(&snapshot, object).unwrap().layout.unwrap())
    };
    let car = Kind::Car.vehicle();
    assert!(read().crest > car.crest());
    let made = env
        .run(
            "archbuilder.ramp.fit_vehicle",
            json!({"ramp": ramp, "slope": 0.2, "width": 3.0}),
        )
        .unwrap()
        .value;
    assert!(
        (made["rise"].as_f64().unwrap() - 3.0).abs() < 1e-6,
        "{made}"
    );
    assert!(made["top_off"].as_f64().unwrap().abs() < 1e-6);
    let now = read();
    assert!(now.crest < car.crest() && now.dip < car.dip());
    assert!((now.slope - 0.2).abs() < 1e-9 && (now.width - 3.0).abs() < 1e-9);
}
