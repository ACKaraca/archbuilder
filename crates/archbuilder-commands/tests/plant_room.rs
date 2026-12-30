//! The plant room: its figures and its machines set out clear of the door.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use common::Env;
use serde_json::{Value, json};

#[test]
fn the_pump_finds_room_between_the_boiler_and_the_store() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[8.0, 0.0], [8.0, 4.0], [16.0, 4.0], [16.0, 0.0]];
    for i in 0..4 {
        let wall = json!({"start": c[i], "end": c[(i + 1) % 4], "height": 3.0, "thickness": 0.15});
        let wall = run("archbuilder.wall.create", wall)["wall"].clone();
        if i == 1 {
            let door = json!({"wall": wall, "distance": 2.0, "width": 0.9, "height": 2.1});
            run("archbuilder.door.place", door);
        }
    }
    let rooms = json!({"points": [[12.0, 2.0]], "name": "Kazan dairesi"});
    run("archbuilder.room.place", rooms);
    let made = run("archbuilder.plant.place", json!({"people": 60}));
    assert_eq!(made["left_out"], json!([]), "{made}");
    assert_eq!(made["fittings_left_out"], json!([]), "{made}");
}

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
    let count = |list: &str, family: &str| {
        let all = made[list].as_array().unwrap();
        let one = all.iter().find(|p| p["family"] == family);
        one.map_or(0, |p| p["count"].as_u64().unwrap())
    };
    let boilers = report["heating"]["boilers"].as_u64().unwrap();
    assert_eq!(count("fittings", "circulator"), boilers, "{made}");
    assert_eq!(count("fittings", "strainer"), boilers, "{made}");
    assert!(count("fittings", "ball_valve") >= 3, "{made}");
    // The chimney goes up outside and ends a meter over the building.
    let chimney = &made["chimney"];
    assert_eq!(chimney["shaft"], json!(false), "{made}");
    let id: arc_base::ObjectId = chimney["runs"][0].as_str().unwrap().parse().unwrap();
    let snapshot = env.snapshot();
    let run = archbuilder_model::spatial::get(&snapshot, id).unwrap();
    let path = archbuilder_model::run::derived(&snapshot, &run)
        .unwrap()
        .world_path();
    let end = path[path.len() - 1];
    assert!((end[2] - 4.0).abs() < 1.0e-6, "{path:?}");
    assert!(end[0] < -0.1 || end[1] < -0.1 || end[1] > 5.1, "{path:?}");
    let heat = archbuilder_model::run::all(&snapshot);
    let class = |r: &archbuilder_model::run::Derived| r.system.as_ref().map(|s| s.class);
    let supply = Some(archbuilder_model::run::Class::HeatingSupply);
    assert!(heat.iter().any(|r| class(r) == supply));
    assert!(
        heat.iter()
            .filter(|r| class(r) == supply)
            .all(|r| r.run.insulation > 0.0)
    );
    let twice = env.run("archbuilder.plant.place", json!({"people": -1}));
    assert!(twice.is_err());
}
