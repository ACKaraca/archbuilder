//! Recentering takes every placed element along: elevators, and what group instances generate
//! with the instances themselves.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_doc::Snapshot;
use archbuilder_model::spatial;
use archbuilder_model::types::{self, ELEVATOR, GROUP_INSTANCE, WALL};
use common::{Env, walls};
use serde_json::json;

/// The x values of the field `at` of the objects of type `key`.
fn xs(snapshot: &Snapshot, key: &str, at: usize) -> Vec<f64> {
    let objects = if key == GROUP_INSTANCE {
        spatial::objects_raw(snapshot, key)
    } else {
        spatial::objects(snapshot, key)
    };
    objects
        .iter()
        .filter_map(|o| types::meters(&o.values, at))
        .collect()
}

#[test]
fn elevators_and_group_instances_move_with_the_recentered_project() {
    let env = Env::new();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0]}),
    )
    .unwrap();
    env.run("archbuilder.elevator.create", json!({"center": [8.0, 2.0]}))
        .unwrap();
    let wall = walls(&env)[0].id;
    let made = env
        .run(
            "archbuilder.group.create",
            json!({"ids": [wall.to_string()]}),
        )
        .unwrap();
    let group = made.value["group"].as_str().unwrap().to_owned();
    env.run(
        "archbuilder.group.place",
        json!({"group": group, "origin": [0.0, 10.0]}),
    )
    .unwrap();
    let kinds = [
        (ELEVATOR, types::elevator::X),
        (GROUP_INSTANCE, types::group_instance::ORIGIN_X),
        (WALL, types::wall::START_X),
    ];
    let before: Vec<Vec<f64>> = kinds
        .iter()
        .map(|(key, at)| xs(&env.snapshot(), key, *at))
        .collect();
    assert!(before.iter().all(|v| !v.is_empty()), "{before:?}");
    let dump = env.dump();
    env.run(
        "archbuilder.coordinates.recenter",
        json!({"offset": [100.0, 0.0]}),
    )
    .unwrap();
    for ((key, at), old) in kinds.iter().zip(&before) {
        let new = xs(&env.snapshot(), key, *at);
        assert_eq!(new.len(), old.len(), "{key}");
        for (a, b) in old.iter().zip(new) {
            assert!((b - a - 100.0).abs() < 1e-9, "{key}: {a} -> {b}");
        }
    }
    assert!(env.document.undo().wait().unwrap().value);
    assert_eq!(env.dump(), dump);
    // What the instance generated still counts as generated after the move.
    env.run(
        "archbuilder.coordinates.recenter",
        json!({"offset": [100.0, 0.0]}),
    )
    .unwrap();
    let instance = spatial::objects_raw(&env.snapshot(), GROUP_INSTANCE)[0].id;
    env.run(
        "archbuilder.group.edit",
        json!({"instance": instance.to_string()}),
    )
    .unwrap();
}
