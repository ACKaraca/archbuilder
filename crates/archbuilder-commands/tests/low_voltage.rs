//! Outlets, access points and the fire alarm: what is placed and what the report counts.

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
fn an_office_and_a_kitchen_get_their_devices_once() {
    let env = Env::new();
    for (a, b) in [
        ([0.0, 0.0], [14.0, 0.0]),
        ([14.0, 0.0], [14.0, 6.0]),
        ([14.0, 6.0], [0.0, 6.0]),
        ([0.0, 6.0], [0.0, 0.0]),
        ([10.0, 0.0], [10.0, 6.0]),
    ] {
        env.run("archbuilder.wall.create", json!({"start": a, "end": b}))
            .unwrap();
    }
    for (name, at) in [("Ofis", [5.0, 3.0]), ("Mutfak", [12.0, 3.0])] {
        env.run(
            "archbuilder.room.place",
            json!({"points": [at], "name": name}),
        )
        .unwrap();
    }
    let made = env
        .run("archbuilder.low_voltage.lay_out", json!({}))
        .unwrap()
        .value;
    let families = &made["families"];
    // Six places to work on 58 square meters, one detector of each kind, one access point.
    assert_eq!(families["data_outlet"], 6, "{made}");
    assert_eq!(families["data_cabinet"], 1, "{made}");
    assert_eq!(families["smoke_detector"], 1, "{made}");
    assert_eq!(families["heat_detector"], 1, "{made}");
    assert_eq!(families["access_point"], 1, "{made}");
    assert_eq!(families["fire_alarm_panel"], 1, "{made}");
    assert_eq!(families["fire_alarm_button"], families["siren"], "{made}");
    let report = env
        .run("archbuilder.low_voltage.report", json!({}))
        .unwrap()
        .value;
    let centers = report["centers"].as_array().unwrap();
    assert_eq!(centers.len(), 2, "{report}");
    let data = centers.iter().find(|c| c["kind"] == "data").unwrap();
    assert_eq!((&data["devices"], &data["units"]), (&json!(7), &json!(1)));
    let longest = data["longest"].as_f64().unwrap();
    assert!((3.0..40.0).contains(&longest), "{report}");
    let alarm = centers.iter().find(|c| c["kind"] == "alarm").unwrap();
    assert!(alarm["cable"].as_f64().unwrap() > 10.0, "{report}");
    let uncovered = |f: &&serde_json::Value| f["finding"] == "uncovered";
    assert_eq!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(uncovered)
            .count(),
        0,
        "{report}"
    );
    let again = env.run("archbuilder.low_voltage.lay_out", json!({}));
    assert_eq!(again.unwrap_err().code(), "ab.cmd.low_voltage_nothing");
}
