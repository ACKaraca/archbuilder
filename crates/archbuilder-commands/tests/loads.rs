//! A room of four walls: its heating and cooling load by hand, and its use data.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use common::Env;
use serde_json::json;

#[test]
fn a_single_room_loses_heat_through_its_walls_roof_and_floor() {
    let env = Env::new();
    let c = [[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]];
    for k in 0..4 {
        env.run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4], "thickness": 0.2, "height": 3.0}),
        )
        .unwrap();
    }
    let room = env
        .run("archbuilder.room.place", json!({"points": [[2.5, 2.0]]}))
        .unwrap()
        .value;
    let before = env.dump();
    let plain = env
        .run("archbuilder.space.loads", json!({"winter": -3.0}))
        .unwrap()
        .value;
    let row = &plain["rooms"][0];
    let (area, walls) = (
        row["area"].as_f64().unwrap(),
        row["wall_area"].as_f64().unwrap(),
    );
    // Inside faces: 4.8 by 3.8 meters.
    assert!((area - 18.24).abs() < 1e-6, "{row}");
    let height = walls / 17.2;
    // 23 K across walls at an assumed 1.5, roof 0.3, floor 0.5 and half an air change.
    let by_hand = 23.0 * (walls * 1.5 + area * (0.3 + 0.5) + 0.33 * 0.5 * area * height);
    assert!(
        (row["heating"].as_f64().unwrap() - by_hand).abs() < 1.0,
        "{row} {by_hand}"
    );
    assert_eq!(row["assumed"], true);

    let id = row["room"].as_str().unwrap().to_owned();
    assert!(
        env.run(
            "archbuilder.space.set",
            json!({"rooms": [id], "air_changes": -1.0})
        )
        .is_err()
    );
    assert_eq!(env.dump(), before, "{room}");
    env.run(
        "archbuilder.space.set",
        json!({"rooms": [id], "zone": "North", "people": 4}),
    )
    .unwrap();
    env.run(
        "archbuilder.space.set",
        json!({"rooms": [id], "air_changes": 1.0}),
    )
    .unwrap();
    let set = env.run("archbuilder.space.loads", json!({})).unwrap().value;
    assert_eq!(set["rooms"][0]["zone"], "North");
    assert!(set["zones"]["North"][0].as_f64().unwrap() > plain["heating"].as_f64().unwrap());
    assert!(set["cooling"].as_f64().unwrap() > 480.0);
    env.document.undo().wait().unwrap();
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn the_sun_comes_through_a_glass_roof() {
    let env = Env::new();
    let c = [[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]];
    for k in 0..4 {
        let wall = json!({"start": c[k], "end": c[(k + 1) % 4], "thickness": 0.2, "height": 3.0});
        env.run("archbuilder.wall.create", wall).unwrap();
    }
    let place = json!({"points": [[2.5, 2.0]]});
    env.run("archbuilder.room.place", place).unwrap();
    let roof = json!({"points": c, "overhang": 0.0, "slope": 0.1});
    let roof = env.run("archbuilder.roof.create", roof).unwrap().value["roof"].clone();
    let loads = || env.run("archbuilder.space.loads", json!({})).unwrap().value;
    let closed = loads()["rooms"][0].clone();
    env.run("archbuilder.skin.set", json!({"objects": [roof]}))
        .unwrap();
    let open = loads()["rooms"][0].clone();
    let more = |key: &str| open[key].as_f64().unwrap() - closed[key].as_f64().unwrap();
    // Some 20 square meters with 450 W each and little more by the way they face.
    assert!(
        (7000.0..11_000.0).contains(&more("cooling")),
        "{closed} {open}"
    );
    assert!(more("heating") > 0.0);
}
