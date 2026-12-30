//! Made-to-measure cabinets: against a wall, changed in place, and their cut list.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_commands::casework::design_of;
use archbuilder_model::family::loaded::{Component, families, place};
use archbuilder_model::spatial;
use common::Env;
use serde_json::{Value, json};

fn sizes(env: &Env, id: &Value) -> ([f64; 3], [f64; 3]) {
    let id: ObjectId = id.as_str().unwrap().parse().unwrap();
    let snapshot = env.snapshot();
    let component = Component::of(&spatial::get(&snapshot, id).unwrap()).unwrap();
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for s in &place(&snapshot, &component).unwrap().solids {
        let b = s.solid.bounding_box();
        for i in 0..3 {
            low[i] = low[i].min(b.min()[i]);
            high[i] = high[i].max(b.max()[i]);
        }
    }
    (low, high)
}

fn near(a: [f64; 3], b: [f64; 3]) {
    let same = a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.0e-6);
    assert!(same, "{a:?} {b:?}");
}

#[test]
fn a_cabinet_stands_at_the_wall_and_tells_its_panels() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "height": 3.0, "thickness": 0.2}),
    );
    let put = |p: Value| run("archbuilder.cabinet.place", p)["component"].clone();
    let first = put(json!({"point": [3.0, -0.4]}));
    let (low, high) = sizes(&env, &first);
    // The handles stand out in front.
    near(low, [2.1, -0.725, 0.0]);
    near(high, [3.9, -0.1, 2.2]);
    // The same design is the same family.
    let count = families(&env.snapshot()).len();
    let second = put(json!({"point": [3.0, 4.0]}));
    assert_eq!(families(&env.snapshot()).len(), count);
    let list = |ids: Value| run("archbuilder.cabinet.cut_list", json!({"objects": ids}));
    let (one, both) = (list(json!([first])), list(json!([first, second])));
    assert_eq!(
        (&one["cabinets"], &both["cabinets"]),
        (&json!(1), &json!(2))
    );
    assert_eq!((&one["runners"], &both["runners"]), (&json!(3), &json!(6)));
    env.run("archbuilder.cabinet.cut_list", json!({"objects": []}))
        .unwrap_err();
}

#[test]
fn a_change_keeps_the_back_and_bad_designs_are_refused() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let id = run("archbuilder.cabinet.place", json!({"point": [3.0, 4.0]}))["component"].clone();
    let (low, high) = sizes(&env, &id);
    let columns = json!([{"cells": [{"count": 4}]}, {"share": 2.0, "cells": [
        {"inside": "rail", "doors": 2}, {"inside": "drawers", "count": 2, "share": 0.5}]}]);
    run(
        "archbuilder.cabinet.change",
        json!({"component": id, "design": {"width": 2.4, "depth": 0.5, "columns": columns}}),
    );
    let (new_low, new_high) = sizes(&env, &id);
    near(new_low, [low[0] - 0.3, low[1] + 0.1, 0.0]);
    near(new_high, [high[0] + 0.3, high[1], high[2]]);
    let list = run("archbuilder.cabinet.cut_list", json!({}));
    assert_eq!((&list["handles"], &list["pins"]), (&json!(4), &json!(16)));
    let small = run(
        "archbuilder.cabinet.cut_list",
        json!({"length": 1.0, "width": 1.0}),
    );
    assert!(!small["too_large"].as_array().unwrap().is_empty());
    let object: ObjectId = id.as_str().unwrap().parse().unwrap();
    assert_eq!(design_of(&env.snapshot(), object).unwrap().columns.len(), 2);
    for refused in [
        json!({"width": 0.1}),
        json!({"columns": []}),
        json!({"width": 0.3, "columns": [{"cells": [{}]}, {"cells": [{}]}, {"cells": [{}]},
            {"cells": [{}]}, {"cells": [{}]}]}),
    ] {
        let p = json!({"component": id, "design": refused});
        env.run("archbuilder.cabinet.change", p).unwrap_err();
    }
}
