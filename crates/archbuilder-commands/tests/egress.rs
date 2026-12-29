//! Leaving a building: ways over a stair, widths for the people, and fire zones.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::spatial;
use archbuilder_model::types::{STOREY, text};
use common::Env;
use serde_json::{Value, json};

/// A box of 10 by 6 m on `storey`, with its walls.
fn walls(env: &Env, storey: &str) -> Vec<String> {
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    (0..4)
        .map(|k| {
            let made = env.run(
                "archbuilder.wall.create",
                json!({"start": c[k], "end": c[(k + 1) % 4], "storey": storey}),
            );
            made.unwrap().value["wall"].as_str().unwrap().to_owned()
        })
        .collect()
}

fn storey(env: &Env, name: &str) -> String {
    let s = env.snapshot();
    let found = spatial::objects(&s, STOREY);
    let found = found.iter().find(|o| text(&o.values, 0) == Some(name));
    found.unwrap().id.to_string()
}

fn room(env: &Env, storey: &str, at: [f64; 2]) -> String {
    let made = env.run(
        "archbuilder.room.place",
        json!({"points": [at], "storey": storey}),
    );
    made.unwrap().value["rooms"][0].as_str().unwrap().to_owned()
}

fn door(env: &Env, wall: &str, distance: f64) -> String {
    let made = env.run(
        "archbuilder.door.place",
        json!({"wall": wall, "distance": distance, "width": 1.0}),
    );
    made.unwrap().value["insert"].as_str().unwrap().to_owned()
}

fn report(env: &Env, params: Value) -> Value {
    env.run("archbuilder.egress.report", params).unwrap().value
}

#[test]
fn the_way_out_of_the_upper_storey_leads_down_the_stair_to_the_door() {
    let env = Env::new();
    let (ground, upper) = (storey(&env, "Ground Floor"), storey(&env, "Floor 1"));
    let below = walls(&env, &ground);
    walls(&env, &upper);
    let (low, high) = (
        room(&env, &ground, [2.0, 1.0]),
        room(&env, &upper, [2.0, 1.0]),
    );
    env.run(
        "archbuilder.space.set",
        json!({"rooms": [&high], "people": 200}),
    )
    .unwrap();
    // Without a door to the outside nothing leads out.
    let found = report(&env, json!({}));
    assert!(found["rooms"][0]["length"].is_null(), "{found:#}");
    assert_eq!(found["storeys"][1]["exits"], 0);

    door(&env, &below[1], 1.0);
    env.run(
        "archbuilder.stair.create",
        json!({"storey": ground, "start": [2.0, 4.5], "to": [3.0, 4.5], "width": 1.2}),
    )
    .unwrap();
    let found = report(&env, json!({}));
    let rooms = found["rooms"].as_array().unwrap();
    assert_eq!(rooms[0]["room"], json!(high), "{found:#}");
    let length = |k: usize| rooms[k]["length"].as_f64().unwrap();
    // On the ground at most from the far corner to (10, 1). From above: to the head of the stair
    // near x = 7, down 5.5 m, and 9 m from its foot at x = 1.6 to the door.
    assert_eq!(rooms[1]["room"], json!(low));
    assert!(length(1) > 9.0 && length(1) < 12.5, "{found:#}");
    assert!(length(0) > 19.0 && length(0) < 27.0, "{found:#}");

    // 200 people need 1.6 m of stair and 1 m of door, and a second exit.
    let exits = found["exits"].as_array().unwrap();
    assert_eq!(exits.len(), 2);
    assert_eq!(exits[0]["stair"], true);
    assert!((exits[0]["needed"].as_f64().unwrap() - 1.6).abs() < 1.0e-9);
    assert!((exits[1]["people"].as_f64().unwrap() - 200.0).abs() < 1.0e-9);
    let storeys = found["storeys"].as_array().unwrap();
    assert_eq!(
        (&storeys[1]["exits"], &storeys[1]["needed"]),
        (&json!(1), &json!(2))
    );
    let short = report(&env, json!({"way": 15.0}));
    assert_eq!(
        (&short["rooms"][0]["over"], &short["rooms"][1]["over"]),
        (&json!(true), &json!(false))
    );
    assert!(
        env.run("archbuilder.egress.report", json!({"way": 0.0}))
            .is_err()
    );
}

#[test]
fn a_wall_and_a_door_between_two_zones_have_to_hold() {
    let env = Env::new();
    let ground = storey(&env, "Ground Floor");
    let outer = walls(&env, &ground);
    let made = env.run(
        "archbuilder.wall.create",
        json!({"start": [5.0, 0.0], "end": [5.0, 6.0], "storey": ground}),
    );
    let wall = made.unwrap().value["wall"].as_str().unwrap().to_owned();
    let inner = door(&env, &wall, 3.0);
    door(&env, &outer[1], 1.0);
    let (a, b) = (
        room(&env, &ground, [2.0, 1.0]),
        room(&env, &ground, [8.0, 1.0]),
    );
    assert!(
        report(&env, json!({}))["zones"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    for (room, zone) in [(&a, "A"), (&b, "B")] {
        env.run(
            "archbuilder.egress.set_zone",
            json!({"rooms": [room], "fire_zone": zone}),
        )
        .unwrap();
    }
    let found = report(&env, json!({}));
    let gaps = found["gaps"].as_array().unwrap();
    let objects: Vec<&str> = gaps.iter().filter_map(|g| g["object"].as_str()).collect();
    assert_eq!(objects, [wall.as_str(), inner.as_str()], "{found:#}");
    assert_eq!(found["zones"][0]["name"], "A");

    for (object, minutes) in [(&wall, 90), (&inner, 30)] {
        env.run(
            "archbuilder.property.set",
            json!({"objects": [object], "field": "fire_rating", "value": minutes}),
        )
        .unwrap();
    }
    let found = report(&env, json!({"zone_area": 20.0}));
    assert!(found["gaps"].as_array().unwrap().is_empty(), "{found:#}");
    assert_eq!(found["zones"][1]["over"], true);
    let strict = report(&env, json!({"wall_rating": 120}));
    assert_eq!(strict["gaps"][0]["rating"], 90);
}
