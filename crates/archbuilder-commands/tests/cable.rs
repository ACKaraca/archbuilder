//! Cables through a tray: the way they take, how full it is and the size it gets.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "tests"
)]

mod common;

use common::Env;
use serde_json::{Value as Json, json};

#[test]
fn circuits_fill_the_tray_over_them_and_give_it_its_size() {
    let env = Env::new();
    let loaded = env
        .run("archbuilder.family.load_services", json!({}))
        .unwrap()
        .value;
    let type_of = |key: &str| {
        let families = loaded["families"].as_array().unwrap();
        let family = families.iter().find(|f| f["key"] == key).unwrap();
        family["types"][0]["id"].clone()
    };
    let place = |key: &str, x: f64, offset: f64| {
        let at = json!({"type": type_of(key), "point": [x, 0.0], "offset": offset});
        let made = env.run("archbuilder.component.place", at).unwrap();
        made.value["component"].clone()
    };
    let panel = place("panel_board", 0.0, 1.5);
    // Two trays end to end over the way to the sockets.
    for path in [
        [[0.0, 0.0, 2.5], [10.0, 0.0, 2.5]],
        [[10.0, 0.0, 2.5], [20.0, 0.0, 2.5]],
    ] {
        let run = json!({"points": path, "width": 0.05, "height": 0.05});
        env.run("archbuilder.tray.create", run).unwrap();
    }
    for k in 0..12 {
        let socket = place("socket", 20.0 + f64::from(k) * 0.2, 0.3);
        env.run(
            "archbuilder.circuit.create",
            json!({"panel": panel, "objects": [socket]}),
        )
        .unwrap();
    }
    let report = env
        .run("archbuilder.cable.report", json!({}))
        .unwrap()
        .value;
    let cables = report["cables"].as_array().unwrap();
    assert_eq!(cables.len(), 12, "{report}");
    for cable in cables {
        assert_eq!(cable["kind"], "3×2.5 mm²");
        assert_eq!(cable["runs"].as_array().unwrap().len(), 2, "{cable}");
        let length = cable["length"].as_f64().unwrap();
        // 20 to 22 m along, up from the panel and down to the socket, and a tenth.
        assert!((23.0..30.0).contains(&length), "{cable}");
    }
    // Twelve of 13 mm in 50 by 50: 1593 of 2500 square millimeters.
    let trays_now = |report: &Json| report["trays"].as_array().unwrap().clone();
    for tray in trays_now(&report) {
        assert_eq!(tray["cables"], 12);
        assert!(
            (tray["fill"].as_f64().unwrap() - 63.7).abs() < 0.1,
            "{tray}"
        );
        // 1593 / 0.4 / 0.8 = 4977 square millimeters, just within 100 by 50.
        assert_eq!(tray["needed"], 0.1);
    }
    let sized = env
        .run("archbuilder.cable.size_trays", json!({}))
        .unwrap()
        .value;
    assert_eq!(sized["changed"].as_array().unwrap().len(), 2, "{sized}");
    let report = env
        .run("archbuilder.cable.report", json!({}))
        .unwrap()
        .value;
    assert!(
        trays_now(&report)
            .iter()
            .all(|t| t["fill"].as_f64() < Some(40.0))
    );
    let again = env
        .run("archbuilder.cable.size_trays", json!({}))
        .unwrap()
        .value;
    assert_eq!(again["changed"], json!([]));
}
