//! The need for protection against lightning and the conductors a building is given.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::spatial;
use archbuilder_model::types::{RUN, SYSTEM};
use common::Env;
use serde_json::json;

#[test]
fn a_roof_is_checked_and_its_conductors_are_replaced_and_taken_away() {
    let env = Env::new();
    let run = |command: &str, params| env.run(command, params).unwrap().value;
    assert!(env.run("archbuilder.lightning.place", json!({})).is_err());
    run(
        "archbuilder.roof.create",
        json!({"points": [[0, 0], [20, 0], [20, 12], [0, 12]], "slope": 0.5}),
    );
    let report = run(
        "archbuilder.lightning.check",
        json!({"strikes": 5.0, "around": 1.0}),
    );
    let row = &report["buildings"][0];
    assert_eq!(report["buildings"].as_array().unwrap().len(), 1, "{report}");
    assert!(row["takes"].as_f64() > row["may"].as_f64(), "{row}");
    assert!(row["level"].as_u64().is_some(), "{row}");
    let first = run("archbuilder.lightning.place", json!({"level": 2}));
    let count = first["elements"].as_array().unwrap().len();
    assert!(count > 10 && first["resistance"].as_f64().unwrap() > 0.0);
    // Placed again they take the place of the old ones, in the same system.
    let again = run("archbuilder.lightning.place", json!({"level": 2}));
    let s = env.snapshot();
    assert_eq!(again["elements"].as_array().unwrap().len(), count);
    assert_eq!(spatial::objects(&s, RUN).len(), count);
    assert_eq!(spatial::objects(&s, SYSTEM).len(), 1);
    run("archbuilder.lightning.place", json!({"remove": true}));
    assert!(spatial::objects(&env.snapshot(), RUN).is_empty());
}
