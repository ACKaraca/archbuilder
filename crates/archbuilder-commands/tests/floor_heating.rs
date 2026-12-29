//! Warm water pipes in the floor of a room: kept, listed, taken out and undone.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::floor_heating::{Heating, of_room};
use archbuilder_model::schedule::Category;
use archbuilder_model::{room, spatial, types};
use common::Env;
use serde_json::{Value, json};

#[test]
fn a_heated_floor_is_kept_listed_and_taken_out() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    for k in 0..4 {
        run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4], "height": 3.0, "thickness": 0.2}),
        );
    }
    let id = run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}))["rooms"][0].clone();
    let set = |mut p: Value| {
        p["rooms"] = json!([id]);
        env.run("archbuilder.room.set_heating", p)
    };
    set(json!({"spacing": 0.2, "water": 38.0, "manifold": [0.2, 0.2]})).unwrap();
    let snapshot = env.snapshot();
    let object = &spatial::objects(&snapshot, types::ROOM)[0];
    let kept = Heating::of(object).unwrap();
    assert!((kept.spacing - 0.2).abs() < 1e-9 && kept.manifold == Some([0.2, 0.2]));
    let entries = room::of_storey(&snapshot, object.header.owner.unwrap());
    let laid = of_room(&snapshot, &entries[0]).unwrap();
    // 57 m² at 20 cm: some 270 m of pipe in circuits of at most 100 m.
    assert!((250.0..330.0).contains(&laid.length), "{}", laid.length);
    assert!(laid.circuits.len() >= 3, "{}", laid.circuits.len());
    let listed = archbuilder_model::schedule::column(Category::Rooms, "heating_circuits");
    assert!(listed.is_some());
    assert!(set(json!({"spacing": 3.0})).is_err());
    set(json!({})).unwrap();
    let object = &spatial::objects(&env.snapshot(), types::ROOM)[0];
    assert_eq!(Heating::of(object), None);
}
