//! The plant room: its figures and its machines set out clear of the door.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use common::Env;
use serde_json::{Value, json};

#[test]
fn a_plant_room_takes_its_machines() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let mut walls = Vec::new();
    // A plant room of 8 by 5 m and a kitchen of 4 by 5 m.
    for [a, b] in [
        [[0.0, 0.0], [12.0, 0.0]],
        [[12.0, 0.0], [12.0, 5.0]],
        [[12.0, 5.0], [0.0, 5.0]],
        [[0.0, 5.0], [0.0, 0.0]],
        [[8.0, 0.0], [8.0, 5.0]],
    ] {
        let wall = json!({"start": a, "end": b, "height": 3.0, "thickness": 0.2});
        walls.push(run("archbuilder.wall.create", wall)["wall"].clone());
    }
    assert!(
        env.run("archbuilder.plant.place", json!({"people": 80}))
            .is_err()
    );
    let rooms = json!({"points": [[4.0, 2.0], [10.0, 2.0]]});
    let rooms = run("archbuilder.room.place", rooms)["rooms"].clone();
    for (k, name) in ["Kazan Dairesi", "Mutfak"].into_iter().enumerate() {
        run(
            "archbuilder.property.set",
            json!({"objects": [rooms[k]], "field": "name", "value": name}),
        );
    }
    run(
        "archbuilder.door.place",
        json!({"wall": walls[0], "distance": 4.0, "width": 1.0, "height": 2.1}),
    );
    let report = run("archbuilder.plant.report", json!({"people": 80}));
    assert_eq!(report["room"], rooms[0]);
    assert_eq!(report["water"]["store"], json!(12.0));
    assert!(report["heating"]["rooms"].as_f64().unwrap() > 1.0);
    // Colder outside, more heat.
    let cold = run(
        "archbuilder.plant.report",
        json!({"people": 80, "winter": -20}),
    );
    assert!(cold["heating"]["rooms"].as_f64() > report["heating"]["rooms"].as_f64());

    let made = run("archbuilder.plant.place", json!({"people": 80}));
    assert_eq!(made["left_out"], json!([]));
    assert!(made["placed"].as_array().unwrap().len() >= 5);
    // The tanks reach the pumps, the pumps the store and the boilers, and those each other.
    assert!(made["pipes"].as_array().unwrap().len() >= 5, "{made}");
    let net = archbuilder_model::network::Network::of(&env.snapshot());
    let placed: Vec<arc_base::ObjectId> = (made["placed"].as_array().unwrap().iter())
        .map(|id| id.as_str().unwrap().parse().unwrap())
        .collect();
    let together = net.connected();
    assert!(
        together
            .iter()
            .any(|set| placed.iter().all(|id| set.contains(id))),
        "{together:?}"
    );
    let twice = env.run("archbuilder.plant.place", json!({"people": -1}));
    assert!(twice.is_err());
}
