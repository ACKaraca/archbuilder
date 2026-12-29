//! Build-ups against cold, damp and noise, and the walls and slabs between rooms.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use common::Env;
use serde_json::{Value, json};

#[test]
fn walls_between_dwellings_are_held_against_the_sound_wanted() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    for k in 0..4 {
        run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4], "height": 3.0, "thickness": 0.2}),
        );
    }
    let middle = run(
        "archbuilder.wall.create",
        json!({"start": [5.0, 0.0], "end": [5.0, 6.0], "height": 3.0, "thickness": 0.2}),
    )["wall"]
        .clone();
    let rooms = run(
        "archbuilder.room.place",
        json!({"points": [[2.5, 3.0], [7.5, 3.0]]}),
    )["rooms"]
        .clone();
    let generic = {
        let snapshot = env.snapshot();
        let wall = middle.as_str().unwrap().parse().unwrap();
        let wall = archbuilder_model::spatial::get(&snapshot, wall).unwrap();
        let kind = archbuilder_model::element_type::TypeKind::Wall;
        archbuilder_model::element_type::type_of(&snapshot, kind, &wall.values)
            .unwrap()
            .id
            .to_string()
    };
    run(
        "archbuilder.type.set",
        json!({"type": generic, "core": [0, 1], "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 0.2}]}),
    );
    run("archbuilder.material.create_missing", json!({}));
    let report = || run("archbuilder.envelope.report", json!({}));
    let first = report();
    let between = first["between"].as_array().unwrap();
    assert_eq!(between.len(), 1, "{first}");
    assert_eq!(between[0]["element"], middle);
    assert_eq!(between[0]["apart"], json!(false));
    let bare = between[0]["sound"].as_f64().unwrap();

    for (room, name) in rooms.as_array().unwrap().iter().zip(["Flat 1", "Flat 2"]) {
        run(
            "archbuilder.property.set",
            json!({"objects": [room], "field": "department", "value": name}),
        );
    }
    run("archbuilder.envelope.set", json!({"sound": bare}));
    let told = report()["between"][0].clone();
    assert_eq!(
        (&told["apart"], &told["enough"]),
        (&json!(true), &json!(true))
    );
    // A door lets more through than the wall.
    run(
        "archbuilder.door.place",
        json!({"wall": middle, "distance": 3.0, "width": 0.9, "height": 2.1}),
    );
    let told = report()["between"][0].clone();
    assert_eq!(told["enough"], json!(false), "{told}");
    assert!(told["sound"].as_f64().unwrap() < bare);
    assert!(
        env.run("archbuilder.envelope.set", json!({"humidity": 5}))
            .is_err()
    );
}
