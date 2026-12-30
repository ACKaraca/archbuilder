//! Radiators: what a small house of two storeys lacks, where they go, and their pipes.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::spatial;
use archbuilder_model::types::STOREY;
use common::Env;
use serde_json::{Value, json};

fn len(v: &Value) -> usize {
    v.as_array().unwrap().len()
}

/// Four walls of 8 by 5 m with one across, two rooms and a window in each on the south side.
fn floor(env: &Env, storey: &Value) -> Value {
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let mut walls = Vec::new();
    for [a, b] in [
        [[0.0, 0.0], [0.0, 5.0]],
        [[0.0, 5.0], [8.0, 5.0]],
        [[8.0, 5.0], [8.0, 0.0]],
        [[8.0, 0.0], [0.0, 0.0]],
        [[4.0, 0.0], [4.0, 5.0]],
    ] {
        let wall = json!({"start": a, "end": b, "height": 3.0, "thickness": 0.2, "storey": storey});
        walls.push(run("archbuilder.wall.create", wall)["wall"].clone());
    }
    for at in [2.0, 6.0] {
        let window =
            json!({"wall": walls[3], "distance": at, "width": 1.4, "height": 1.3, "sill": 0.9});
        run("archbuilder.window.place", window);
    }
    let rooms = json!({"points": [[2.0, 2.0], [6.0, 2.0]], "storey": storey});
    run("archbuilder.room.place", rooms)["rooms"].clone()
}

#[test]
fn a_house_gets_radiators_under_its_windows_and_pipes_from_the_boiler() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let first = json!(spatial::objects(&env.snapshot(), STOREY)[0].id.to_string());
    floor(&env, &first);
    let above = run("archbuilder.storey.add", json!({}))["storey"].clone();
    floor(&env, &above);

    let report = |p: Value| run("archbuilder.radiator.report", p)["rooms"].clone();
    let before = report(json!({}));
    assert_eq!(len(&before), 4);
    assert!(
        before
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["lacks"].as_f64().unwrap() > 80.0)
    );

    let made = run("archbuilder.radiator.lay_out", json!({}));
    assert_eq!(len(&made["left"]), 0);
    assert!(len(&made["radiators"]) >= 4);
    for room in report(json!({})).as_array().unwrap() {
        assert_eq!(room["lacks"], 0.0, "{room}");
        assert!(room["loose"].as_u64().unwrap() > 0);
    }
    // Colder water asks for more.
    let cold = report(json!({"flow": 40.0, "drop": 5.0}));
    assert!(
        cold.as_array()
            .unwrap()
            .iter()
            .any(|r| r["lacks"].as_f64().unwrap() > 0.0)
    );
    let again = env.run("archbuilder.radiator.lay_out", json!({}));
    assert!(format!("{:?}", again.unwrap_err()).contains("radiator_nothing"));

    // There is nothing to join them to yet.
    let none = env.run("archbuilder.radiator.connect", json!({}));
    assert!(format!("{:?}", none.unwrap_err()).contains("radiator_no_boiler"));
    let loaded = run("archbuilder.family.load_services", json!({}));
    let families = loaded["families"].as_array().unwrap();
    let boiler = families.iter().find(|f| f["key"] == "boiler").unwrap();
    run(
        "archbuilder.component.place",
        json!({"type": boiler["types"][0]["id"], "point": [1.5, 4.4], "offset": 1.2, "storey": first}),
    );
    let joined = run("archbuilder.radiator.connect", json!({}));
    assert_eq!(len(&joined["left"]), 0, "{joined}");
    assert_eq!(len(&joined["crossing"]), 0, "{joined}");
    for room in report(json!({})).as_array().unwrap() {
        assert_eq!(room["loose"], 0, "{room}");
    }
    let check = run("archbuilder.system.check", json!({}));
    assert_eq!(check["class_conflicts"], 0, "{check}");
}
