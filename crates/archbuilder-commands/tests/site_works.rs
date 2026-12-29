//! The tower cranes of a building site, its fence and its place in the programme.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use common::Env;
use serde_json::json;

#[test]
fn cranes_are_checked_and_the_site_goes_in_the_programme() {
    let env = Env::new();
    let run = |command: &str, params| env.run(command, params).unwrap().value;
    run(
        "archbuilder.floor.create",
        json!({"points": [[0, 0], [20, 0], [20, 12], [0, 12]]}),
    );
    let loaded = run(
        "archbuilder.family.load_library",
        json!({"families": ["tower_crane", "site_office"]}),
    );
    let kind = |k: usize| loaded["families"][k]["types"][0]["id"].clone();
    // 60 m long: the mast stands 15 m from its corner and reaches 45 m.
    let crane = |x: f64| {
        let params = json!({"type": kind(0), "point": [x, -12.0]});
        run("archbuilder.component.place", params)
    };
    crane(0.0);
    let report = run("archbuilder.site.check_cranes", json!({}));
    let first = &report["cranes"][0];
    let near = |v: &serde_json::Value, to: f64| (v.as_f64().unwrap() - to).abs() < 0.01;
    assert!(
        near(&first["at"][0], 15.0) && near(&first["at"][1], -9.5),
        "{first}"
    );
    assert!(
        near(&first["reach"], 45.0) && near(&first["too_low"], 0.0),
        "{first}"
    );
    assert!(near(&report["covered"], 1.0), "{report}");
    crane(30.0);
    let report = run("archbuilder.site.check_cranes", json!({}));
    assert_eq!(report["cranes"][0]["meets"].as_array().unwrap().len(), 1);
    run(
        "archbuilder.component.place",
        json!({"type": kind(1), "point": [-20.0, 0.0]}),
    );
    let fence = run(
        "archbuilder.site.enclose",
        json!({"points": [[-30, -30], [60, -30], [60, 40]], "kind": "site"}),
    );
    assert_eq!(fence["elements"].as_array().unwrap().len(), 1);
    // Three components and the fence.
    let programme = run("archbuilder.site.programme", json!({"start": "2027-03-01"}));
    let tasks = programme["tasks"].as_array().unwrap();
    assert_eq!(tasks[0]["elements"], 4, "{programme}");
    assert_eq!(tasks.last().unwrap()["elements"], 0);
    let again = run("archbuilder.site.programme", json!({}));
    assert_eq!(again["tasks"].as_array().unwrap().len(), tasks.len());
}
