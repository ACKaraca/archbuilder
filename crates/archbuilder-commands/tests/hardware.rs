//! Door hardware: first sets by what each door is, changes, totals, and the list.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::{hardware, spatial};
use common::Env;
use serde_json::{Value, json};

#[test]
fn a_door_between_two_rooms_is_no_entrance() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [0.0, 4.0], [8.0, 4.0], [8.0, 0.0]];
    let mut lines: Vec<[[f64; 2]; 2]> = (0..4).map(|i| [c[i], c[(i + 1) % 4]]).collect();
    lines.push([[4.0, 0.0], [4.0, 4.0]]);
    let mut walls = Vec::new();
    for [a, b] in lines {
        let wall = json!({"start": a, "end": b, "height": 3.0, "thickness": 0.2});
        walls.push(run("archbuilder.wall.create", wall)["wall"].clone());
    }
    let rooms = json!({"points": [[2.0, 2.0], [6.0, 2.0]]});
    run("archbuilder.room.place", rooms);
    let need = |wall: &Value| {
        let door = json!({"wall": wall, "distance": 2.0});
        let door = run("archbuilder.door.place", door)["insert"].clone();
        let id = door.as_str().unwrap().parse().unwrap();
        let snapshot = env.snapshot();
        hardware::need(&snapshot, &spatial::get(&snapshot, id).unwrap())
    };
    assert_eq!(need(&walls[4]), hardware::Need::Inside);
    assert_eq!(need(&walls[1]), hardware::Need::Entrance);
}

#[test]
fn doors_get_sets_that_add_up_and_follow_a_new_name() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let wall = run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [12.0, 0.0]}),
    )["wall"]
        .clone();
    let doors: Vec<Value> = [2.0, 5.0, 8.0]
        .iter()
        .map(|d| {
            run(
                "archbuilder.door.place",
                json!({"wall": wall, "distance": d}),
            )["insert"]
                .clone()
        })
        .collect();
    run(
        "archbuilder.property.set",
        json!({"objects": [doors[2]], "field": "fire_rating", "value": 60}),
    );
    let made = run("archbuilder.hardware.draft", json!({}));
    assert_eq!(made["doors"], 3);
    assert_eq!(made["sets"].as_array().unwrap().len(), 2, "{made}");
    assert!(env.run("archbuilder.hardware.draft", json!({})).is_err());
    let id = doors[2].as_str().unwrap().parse().unwrap();
    let has = || {
        let o = spatial::get(&env.snapshot(), id).unwrap();
        hardware::of(&o).map(str::to_owned)
    };
    let fire = has().unwrap();
    // A set changes its name and its items, and its door goes along.
    let items = json!([{"kind": "closer", "count": 2, "product": "EN 1154"}]);
    let changed = run(
        "archbuilder.hardware.save",
        json!({"name": "F60", "replaces": fire, "items": items}),
    );
    assert_eq!(changed["doors"], 1);
    assert_eq!(has().as_deref(), Some("F60"));
    let wrong = json!([{"kind": "wing", "count": 1}]);
    let save = |p: Value| env.run("archbuilder.hardware.save", p);
    assert!(save(json!({"name": "X", "items": wrong})).is_err());
    let assign = |p: Value| env.run("archbuilder.hardware.assign", p);
    assert!(assign(json!({"objects": [doors[0]], "set": "Nothing"})).is_err());
    assert!(assign(json!({"objects": [wall], "set": "F60"})).is_err());
    assign(json!({"objects": doors, "set": "f60"})).unwrap();
    let report = hardware::report(&env.snapshot());
    assert_eq!(report.totals.len(), 1);
    assert_eq!(report.totals[0].count, 6);
    let table = hardware::table(&env.snapshot(), 0.0, "tr");
    assert!(table.texts.iter().any(|t| t.2 == "Kapı kapatıcı"));
    run("archbuilder.hardware.draw", json!({}));
    run("archbuilder.hardware.delete", json!({"name": "F60"}));
    assert_eq!(has(), None);
    env.document.undo().wait().unwrap();
    assert_eq!(has().as_deref(), Some("F60"));
}
