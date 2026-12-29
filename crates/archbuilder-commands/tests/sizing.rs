//! Two diffusers on an air handling unit: flows add up toward the unit and size the ducts, and a
//! circuit gets its breaker and conductor.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use common::Env;
use serde_json::{Value as Json, json};

fn id_of(value: &Json) -> String {
    value.as_str().unwrap().to_owned()
}

fn families(env: &Env) -> Json {
    env.run("archbuilder.family.load_services", json!({}))
        .unwrap()
        .value
}

fn place(env: &Env, loaded: &Json, key: &str, x: f64, y: f64) -> String {
    let family = loaded["families"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["key"] == key)
        .unwrap();
    let made = env
        .run(
            "archbuilder.component.place",
            json!({"type": id_of(&family["types"][0]["id"]), "point": [x, y], "offset": 2.5}),
        )
        .unwrap();
    id_of(&made.value["component"])
}

#[test]
fn diffuser_flows_add_up_and_size_the_ducts() {
    let env = Env::new();
    let loaded = families(&env);
    place(&env, &loaded, "air_handling_unit", 0.0, 0.0);
    place(&env, &loaded, "supply_diffuser", 7.7, 0.3);
    place(&env, &loaded, "supply_diffuser", 4.0, 2.0);
    // The main leaves the unit and ends over the far diffuser; a branch tees off to the other.
    for points in [
        json!([[2.4, 0.6], [8.0, 0.6]]),
        json!([[4.3, 2.3], [4.3, 0.6, 2.8]]),
    ] {
        env.run(
            "archbuilder.duct.create",
            json!({"points": points, "elevation": 2.8}),
        )
        .unwrap();
    }
    let found = env
        .run("archbuilder.system.check", json!({}))
        .unwrap()
        .value;
    let before = env.dump();
    assert!(
        env.run("archbuilder.system.size", json!({"gradient": 0.0}))
            .is_err()
    );
    let preview = env
        .run(
            "archbuilder.system.size_preview",
            json!({"method": "velocity"}),
        )
        .unwrap()
        .value;
    assert_eq!(env.dump(), before);
    let mut flows: Vec<f64> = preview["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["flow"].as_f64().unwrap())
        .collect();
    flows.sort_by(f64::total_cmp);
    assert_eq!(flows, vec![50.0, 100.0], "{found} {preview}");

    let sized = env
        .run("archbuilder.system.size", json!({"method": "velocity"}))
        .unwrap()
        .value;
    assert_eq!(sized["changed"], 2);
    for run in sized["runs"].as_array().unwrap() {
        assert!(run["velocity"].as_f64().unwrap() <= 5.0 + 1e-9, "{run}");
    }
    assert!(sized["csv"].as_str().unwrap().lines().count() == 3);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

fn pressure(env: &Env, params: Json) -> Json {
    env.run("archbuilder.system.pressure", params)
        .unwrap()
        .value
}

#[test]
fn the_farther_diffuser_sets_the_fan_and_the_nearer_one_is_throttled() {
    let env = Env::new();
    let loaded = families(&env);
    let unit = place(&env, &loaded, "air_handling_unit", 0.0, 0.0);
    let far = place(&env, &loaded, "supply_diffuser", 7.7, 0.3);
    let close = place(&env, &loaded, "supply_diffuser", 4.0, 2.0);
    for points in [
        json!([[2.4, 0.6], [8.0, 0.6]]),
        json!([[4.3, 2.3], [4.3, 0.6, 2.8]]),
    ] {
        env.run(
            "archbuilder.duct.create",
            json!({"points": points, "elevation": 2.8, "shape": "round",
                   "diameter": 0.2}),
        )
        .unwrap();
    }
    let found = pressure(&env, json!({"margin": 0.0, "efficiency": 50.0}));
    let circuit = &found["circuits"][0];
    assert_eq!(circuit["source"], unit.as_str(), "{found}");
    let number = |v: &Json| v.as_f64().unwrap();
    assert!((number(&circuit["flow"]) - 100.0).abs() < 1e-9);
    let ways = circuit["ways"].as_array().unwrap();
    assert_eq!(ways.len(), 2);
    assert_ne!(ways[0]["name"], "");
    let way = |id: &str| ways.iter().find(|w| w["terminal"] == id).unwrap();
    // 1.9 m and the rise from the unit with both flows, 3.7 m with one.
    assert!(
        (number(&way(&far)["length"]) - 6.05).abs() < 0.01,
        "{found}"
    );
    let gradient = |flow: f64| {
        archbuilder_model::mep_calc::pressure_gradient(
            flow,
            0.2,
            9.0e-5,
            archbuilder_model::mep_calc::AIR,
        )
    };
    let friction = 2.3 * gradient(0.1) + 3.75 * gradient(0.05);
    assert!(
        (number(&way(&far)["friction"]) - friction).abs() < 0.02,
        "{found} {friction}"
    );
    let worst = ways.iter().map(|w| number(&w["total"])).fold(0.0, f64::max);
    for id in [&far, &close] {
        let w = way(id);
        assert!((number(&w["total"]) + number(&w["throttle"]) - worst).abs() < 1e-6);
        assert!((number(&w["needed"]) - 30.0).abs() < 1e-9);
    }
    assert!((number(&circuit["pressure"]) - worst).abs() < 1e-9);
    assert!((number(&circuit["power"]) - 0.1 * worst / 0.5).abs() < 1e-9);
    assert!(number(&circuit["motor"]) >= 60.0);
    assert_eq!(found["csv"].as_str().unwrap().lines().count(), 3);
    assert!(
        env.run("archbuilder.system.pressure", json!({"efficiency": 0.0}))
            .is_err()
    );
}

#[test]
fn a_circuit_gets_a_breaker_and_a_conductor() {
    let env = Env::new();
    let loaded = families(&env);
    let panel = place(&env, &loaded, "panel_board", 0.0, 0.0);
    let sockets: Vec<String> = (1..=6)
        .map(|k| place(&env, &loaded, "socket", f64::from(k) * 2.0, 0.0))
        .collect();
    env.run(
        "archbuilder.circuit.create",
        json!({"panel": panel, "objects": sockets}),
    )
    .unwrap();
    let sized = env
        .run("archbuilder.circuit.size", json!({"circuit": "Circuit 1"}))
        .unwrap()
        .value;
    // 5.2 A and a quarter more: a 10 A breaker, carried by 1.5 mm2.
    assert!((sized["breaker"].as_f64().unwrap() - 10.0).abs() < 1e-9);
    assert!((sized["wire_size"].as_f64().unwrap() - 1.5).abs() < 1e-9);
    assert!(
        env.run(
            "archbuilder.circuit.size",
            json!({"circuit": "Circuit 1", "max_drop": 0.0}),
        )
        .is_err()
    );
}
