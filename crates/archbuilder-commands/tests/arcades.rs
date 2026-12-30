//! Arcades along a line and surrounds around doors and windows.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::family::loaded::{Component, place};
use archbuilder_model::insert::{Insert, Role, pieces};
use archbuilder_model::spatial;
use archbuilder_model::wall::Wall;
use common::Env;
use serde_json::{Value, json};

type Box3 = ([f64; 3], [f64; 3]);

fn id(v: &Value) -> ObjectId {
    v.as_str().unwrap().parse().unwrap()
}

fn around<'a>(solids: impl Iterator<Item = &'a arc_geom::Polyhedron>) -> Box3 {
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for s in solids {
        let b = s.bounding_box();
        for i in 0..3 {
            low[i] = low[i].min(b.min()[i]);
            high[i] = high[i].max(b.max()[i]);
        }
    }
    (low, high)
}

fn near(got: Box3, want: Box3) {
    let all = got.0.iter().chain(&got.1).zip(want.0.iter().chain(&want.1));
    assert!(
        all.into_iter().all(|(a, b)| (a - b).abs() < 1.0e-6),
        "{got:?}"
    );
}

#[test]
fn an_arcade_follows_its_line_and_keeps_it_when_changed() {
    let env = Env::new();
    let run = |c: &str, p: Value| env.run(c, p).unwrap().value;
    let size = |of: &Value| {
        let snapshot = env.snapshot();
        let component = Component::of(&spatial::get(&snapshot, id(of)).unwrap()).unwrap();
        around(
            place(&snapshot, &component)
                .unwrap()
                .solids
                .iter()
                .map(|s| &s.solid),
        )
    };
    // Along y: its left is toward -x.
    let made = run(
        "archbuilder.arcade.create",
        json!({"start": [5.0, 0.0], "end": [5.0, 9.0], "design": {"cover": 3.0}}),
    );
    let arcade = made["component"].clone();
    let height = 2.2 + 1.3 + 0.4;
    assert!((made["height"].as_f64().unwrap() - height).abs() < 1.0e-9);
    near(size(&arcade), ([1.8, -0.2, 0.0], [5.2, 9.2, height + 0.15]));
    // Wider columns without a roof stay on the line.
    run(
        "archbuilder.arcade.change",
        json!({"component": arcade, "design": {"size": 0.6, "cover": 0.0, "arch": "flat", "round": false}}),
    );
    near(size(&arcade), ([4.7, -0.3, 0.0], [5.3, 9.3, 2.6]));
    // The roof on the other side.
    let made = run(
        "archbuilder.arcade.create",
        json!({"start": [5.0, 20.0], "end": [5.0, 29.0], "flip": true, "design": {"cover": 3.0}}),
    );
    near(
        size(&made["component"]),
        ([4.8, 19.8, 0.0], [8.2, 29.2, height + 0.15]),
    );
    let tight = json!({"start": [0.0, 0.0], "end": [2.0, 0.0], "design": {"bays": 9}});
    let refused = env.run("archbuilder.arcade.create", tight).unwrap_err();
    assert!(format!("{refused:?}").contains("arcade_invalid"));
}

#[test]
fn a_surround_stands_out_around_the_window() {
    let env = Env::new();
    let run = |c: &str, p: Value| env.run(c, p).unwrap().value;
    let wall = run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "height": 3.0, "thickness": 0.2}),
    )["wall"]
        .clone();
    let put = |at: f64| {
        let p = json!({"wall": wall, "distance": at, "width": 1.0, "height": 1.2, "sill": 0.9});
        run("archbuilder.window.place", p)["insert"].clone()
    };
    let (first, second) = (put(1.5), put(4.0));
    let size = |of: &Value| {
        let snapshot = env.snapshot();
        let item = Insert::of(&snapshot, &spatial::get(&snapshot, id(of)).unwrap()).unwrap();
        let host = Wall::of(&snapshot, &spatial::get(&snapshot, id(&wall)).unwrap()).unwrap();
        let made = pieces(&host, 0.0, &item).unwrap();
        let mine: Vec<_> = made.iter().filter(|(r, _)| *r == Role::Surround).collect();
        (!mine.is_empty()).then(|| around(mine.iter().map(|(_, s)| s)))
    };
    let done = run(
        "archbuilder.insert.surround",
        json!({"objects": [first], "width": 0.1, "depth": 0.04, "same_type": true}),
    );
    assert_eq!(done["changed"].as_array().unwrap().len(), 2);
    // The sill stands out and to the sides by three more centimeters.
    near(
        size(&first).unwrap(),
        ([0.87, 0.1, 0.82], [2.13, 0.17, 2.2]),
    );
    near(
        size(&second).unwrap(),
        ([3.37, 0.1, 0.82], [4.63, 0.17, 2.2]),
    );
    run(
        "archbuilder.insert.surround",
        json!({"objects": [first], "sill": false, "top": "pediment", "keystone": true, "faces": "both"}),
    );
    let (low, high) = size(&first).unwrap();
    assert!(low[1] < -0.1 && high[1] > 0.1 && high[2] > 2.4);
    run(
        "archbuilder.insert.surround",
        json!({"objects": [first], "remove": true}),
    );
    assert!(size(&first).is_none() && size(&second).is_some());
    env.run("archbuilder.insert.surround", json!({"objects": [wall]}))
        .unwrap_err();
}
