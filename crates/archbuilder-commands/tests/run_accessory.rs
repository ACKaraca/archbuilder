//! Accessories in runs: a valve placed on a pipe cuts it and takes its size and direction, the
//! network stays one, and deleting the valve makes the pipe whole again.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker};
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::network::Network;
use archbuilder_model::{run, spatial};
use common::Env;
use serde_json::json;

fn family(env: &Env, key: &str) -> String {
    let loaded = env
        .run(
            "archbuilder.family.load_library",
            json!({"families": [key]}),
        )
        .unwrap();
    loaded.value["families"][0]["types"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn place(env: &Env, family: &str, point: [f64; 2]) -> arc_base::Result<ObjectId> {
    env.run(
        "archbuilder.component.place",
        json!({"type": family, "point": point}),
    )
    .map(|o| o.value["component"].as_str().unwrap().parse().unwrap())
}

fn delete(env: &Env, id: ObjectId) {
    let invocation = Invocation {
        selection: vec![id],
        ..Invocation::new("archbuilder.object.delete", json!({}))
    };
    Invoker::new(&env.registry)
        .invoke(&env.document, &env.session, invocation)
        .unwrap();
}

#[test]
fn a_valve_goes_into_its_pipe_and_the_pipe_is_whole_without_it() {
    let env = Env::new();
    env.run(
        "archbuilder.pipe.create",
        json!({"points": [[0.0, 0.0], [4.0, 3.0], [4.0, 6.0]], "elevation": 2.5, "diameter": 0.05}),
    )
    .unwrap();
    let before = run::all(&env.snapshot());
    let valve = family(&env, "check_valve");
    // Five centimeters beside the middle of the first part.
    let id = place(&env, &valve, [1.97, 1.54]).unwrap();
    let snapshot = env.snapshot();
    let runs = run::all(&snapshot);
    assert_eq!(runs.len(), 2);
    let component = Component::of(&spatial::get(&snapshot, id).unwrap()).unwrap();
    assert!((component.rotation - 3.0_f64.atan2(4.0)).abs() < 1.0e-9);
    let (ends, numbers) = loaded::connectors(&snapshot, &component);
    assert!((numbers["Depth"] - 0.05).abs() < 1.0e-9);
    assert!(ends.iter().all(|c| (c.size - 0.05).abs() < 1.0e-9));
    let net = Network::of(&snapshot);
    assert_eq!(net.links.len(), 2);
    assert_eq!(net.connected().len(), 1);

    // A second one in what is left, then both go.
    let other = place(&env, &valve, [4.0, 5.0]).unwrap();
    assert_eq!(run::all(&env.snapshot()).len(), 3);
    delete(&env, other);
    delete(&env, id);
    let after = run::all(&env.snapshot());
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].id, before[0].id);
    assert_eq!(after[0].run.path.len(), 3);
    for (a, b) in after[0].run.path.iter().zip(&before[0].run.path) {
        assert!(run::distance(*a, *b) < 1.0e-6, "{a:?} {b:?}");
    }
}

#[test]
fn an_accessory_needs_its_kind_of_run_and_room_in_it() {
    let env = Env::new();
    env.run(
        "archbuilder.duct.create",
        json!({"points": [[0.0, 0.0], [1.0, 0.0]], "width": 0.5, "height": 0.3}),
    )
    .unwrap();
    // A valve stands by itself beside a duct.
    let valve = family(&env, "valve");
    place(&env, &valve, [0.5, 0.0]).unwrap();
    assert_eq!(run::all(&env.snapshot()).len(), 1);
    let silencer = family(&env, "silencer");
    let error = place(&env, &silencer, [0.5, 0.0]).unwrap_err();
    assert_eq!(error.code(), "ab.cmd.accessory_no_room");
    let damper = family(&env, "fire_damper");
    let id = place(&env, &damper, [0.5, 0.2]).unwrap();
    let snapshot = env.snapshot();
    let component = Component::of(&spatial::get(&snapshot, id).unwrap()).unwrap();
    let (_, numbers) = loaded::connectors(&snapshot, &component);
    assert!((numbers["Depth"] - 0.5).abs() < 1.0e-9);
    assert!((numbers["Height"] - 0.3).abs() < 1.0e-9);
}
