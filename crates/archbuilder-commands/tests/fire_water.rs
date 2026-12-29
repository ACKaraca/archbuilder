//! Sprinklers, hose cabinets and their pipes: what is placed, joined, sized and reported.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "tests"
)]

mod common;

use common::Env;
use serde_json::json;

#[test]
fn a_storey_gets_heads_cabinets_and_pipes_that_are_joined_and_sized() {
    let env = Env::new();
    // Two rooms of 10 by 7 m side by side.
    for (a, b) in [
        ([0.0, 0.0], [20.0, 0.0]),
        ([20.0, 0.0], [20.0, 7.0]),
        ([20.0, 7.0], [0.0, 7.0]),
        ([0.0, 7.0], [0.0, 0.0]),
        ([10.0, 0.0], [10.0, 7.0]),
    ] {
        env.run("archbuilder.wall.create", json!({"start": a, "end": b}))
            .unwrap();
    }
    let wall = env.run("archbuilder.room.place_all", json!({}));
    wall.unwrap();
    let before = env
        .run("archbuilder.fire_water.report", json!({}))
        .unwrap()
        .value;
    assert_eq!(before["store"], 0.0);
    let made = env
        .run("archbuilder.fire_water.lay_out", json!({}))
        .unwrap()
        .value;
    assert_eq!(made["heads"], 12, "{made}");
    assert!(made["cabinets"].as_u64().unwrap() >= 1, "{made}");
    let report = env
        .run("archbuilder.fire_water.report", json!({}))
        .unwrap()
        .value;
    // Six heads of 60 l/min and the hoses there are.
    assert_eq!(report["head_flow"], 360.0);
    assert_eq!(report["sources"].as_array().unwrap().len(), 1, "{report}");
    let source = &report["sources"][0];
    let hoses = report["hose_flow"].as_f64().unwrap();
    assert!(
        (source["flow"].as_f64().unwrap() - 360.0 - hoses).abs() < 10.0,
        "{source}"
    );
    // The hose needs 4 bar at its valve.
    let pressure = source["pressure"].as_f64().unwrap();
    assert!((4.0..=6.5).contains(&pressure), "{source}");
    assert_eq!(
        report["storeys"][0]["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["open"].as_f64().unwrap() > 2.0)
            .count(),
        0,
        "{report}"
    );
    // Every head and cabinet is joined: nothing is open but the lower end of the riser.
    let check = env
        .run("archbuilder.system.check", json!({}))
        .unwrap()
        .value;
    assert_eq!(check["open_ends"], 1, "{check}");
    // A second time there is nothing left to do.
    let again = env
        .run("archbuilder.fire_water.lay_out", json!({}))
        .unwrap_err();
    assert_eq!(again.code(), "ab.cmd.fire_water_nothing");
}
