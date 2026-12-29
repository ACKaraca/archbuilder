//! The gas installation: what the check finds in a small flat, what it places, and the isometric.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use std::collections::BTreeSet;

use archbuilder_model::sheet;
use common::Env;
use serde_json::{Value, json};

fn findings(env: &Env) -> BTreeSet<String> {
    let found = env.run("archbuilder.gas.check", json!({})).unwrap().value;
    found["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["finding"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_small_flat_gets_its_flue_vents_and_detector() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    // A kitchen of 4 by 4 m and a bathroom of 2 by 4 m east of it.
    let mut walls = Vec::new();
    for [a, b] in [
        [[0.0, 0.0], [0.0, 4.0]],
        [[0.0, 4.0], [6.0, 4.0]],
        [[6.0, 4.0], [6.0, 0.0]],
        [[6.0, 0.0], [0.0, 0.0]],
        [[4.0, 0.0], [4.0, 4.0]],
    ] {
        let wall = json!({"start": a, "end": b, "height": 3.0, "thickness": 0.2});
        walls.push(run("archbuilder.wall.create", wall)["wall"].clone());
    }
    let rooms = json!({"points": [[2.0, 2.0], [5.0, 2.0]]});
    let rooms = run("archbuilder.room.place", rooms)["rooms"].clone();
    for (k, name) in ["Mutfak", "Banyo"].into_iter().enumerate() {
        run(
            "archbuilder.property.set",
            json!({"objects": [rooms[k]], "field": "name", "value": name}),
        );
    }
    // The window of the kitchen stands right behind the combi boiler.
    run(
        "archbuilder.window.place",
        json!({"wall": walls[3], "distance": 4.0, "width": 1.2, "height": 1.4, "sill": 0.9}),
    );
    let loaded = run("archbuilder.family.load_services", json!({}));
    let place = |key: &str, x: f64, y: f64, z: f64| {
        let families = loaded["families"].as_array().unwrap();
        let family = families.iter().find(|f| f["key"] == key).unwrap();
        run(
            "archbuilder.component.place",
            json!({"type": family["types"][0]["id"], "point": [x, y], "offset": z}),
        )
    };
    place("combi_boiler", 1.8, 0.1, 1.4);
    place("gas_hob", 0.2, 2.0, 0.85);
    assert_eq!(
        findings(&env),
        ["flue", "no_meter", "vent"].map(str::to_owned).into()
    );
    place("gas_water_heater", 5.0, 3.6, 1.4);
    let found = findings(&env);
    for wanted in ["place", "detector", "air", "flue"] {
        assert!(found.contains(wanted), "{wanted}: {found:?}");
    }

    let made = run("archbuilder.gas.complete", json!({}));
    let count = |key: &str| made[key].as_array().unwrap().len();
    assert_eq!(
        ["vents", "detectors", "terminals", "flues"].map(count),
        [2, 1, 1, 1]
    );
    // The open flue of the water heater, its room, the air there and the meters are left to a person.
    assert_eq!(
        findings(&env),
        ["air", "flue", "no_meter", "place"]
            .map(str::to_owned)
            .into()
    );
    let checked = run("archbuilder.gas.check", json!({}));
    let flues = checked["findings"].as_array().unwrap();
    let flues = flues.iter().filter(|f| f["finding"] == "flue");
    assert_eq!(
        flues.count(),
        1,
        "the combi boiler is joined to its terminal"
    );
    assert!(env.run("archbuilder.gas.complete", json!({})).is_err());

    // A gas pipe eight centimeters from a water pipe, without a valve against earthquakes.
    for (class, y) in [("gas", 2.0), ("cold_water", 2.1)] {
        let system = run("archbuilder.system.create", json!({"class": class}))["system"].clone();
        run(
            "archbuilder.pipe.create",
            json!({"points": [[1.0, y, 2.5], [3.0, y, 2.5]], "diameter": 0.02, "system": system}),
        );
    }
    let found = findings(&env);
    assert!(found.contains("gap") && found.contains("quake_valve"));
    let sheets = run("archbuilder.run.draw_isometric", json!({}))["sheets"].clone();
    assert_eq!(sheets.as_array().unwrap().len(), 2);
    let first = sheets[0].as_str().unwrap().parse().unwrap();
    let snapshot = env.snapshot();
    let item = sheet::items(&snapshot, first)[0].1.clone();
    let drawn = archbuilder_model::sheet_layout::diagram(&snapshot, &item);
    assert!(drawn.texts.iter().any(|(_, t)| t.ends_with("2.00 m")));
}
