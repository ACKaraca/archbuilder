//! Ducts, pipes, trays, conduits, their types and systems through the registry.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::run::{Domain, Run};
use archbuilder_model::spatial;
use archbuilder_model::types::{RUN, SYSTEM};
use common::Env;
use serde_json::{Value as Json, json};

fn created(env: &Env, command: &str, params: Json) -> ObjectId {
    let out = env.run(command, params).unwrap();
    out.value["run"].as_str().unwrap().parse().unwrap()
}

fn run_of(env: &Env, id: ObjectId) -> Run {
    Run::from_values(&spatial::get(&env.snapshot(), id).unwrap().values).unwrap()
}

#[test]
fn a_run_is_created_edited_copied_and_undone() {
    let env = Env::new();
    let empty = env.dump();
    let duct = created(
        &env,
        "archbuilder.duct.create",
        json!({ "points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0]], "width": "500 mm" }),
    );
    let run = run_of(&env, duct);
    assert_eq!(run.domain, Domain::Duct);
    assert_eq!(run.path.len(), 3);
    assert!((run.length() - 7.0).abs() < 1e-9);
    assert!((run.width - 0.5).abs() < 1e-9);

    env.run(
        "archbuilder.run.move_point",
        json!({ "run": duct.to_string(), "index": 2, "to": [4.0, 5.0] }),
    )
    .unwrap();
    assert!((run_of(&env, duct).length() - 9.0).abs() < 1e-9);

    env.run(
        "archbuilder.run.slope",
        json!({ "run": duct.to_string(), "percent": 1.0, "toward": "end" }),
    )
    .unwrap();
    let sloped = run_of(&env, duct);
    assert!(sloped.path[0][2] > sloped.path[2][2]);

    env.run(
        "archbuilder.modify.move",
        json!({ "objects": [duct.to_string()], "displacement": [1.0, 0.0] }),
    )
    .unwrap();
    assert!((run_of(&env, duct).path[0][0] - 1.0).abs() < 1e-9);
    env.run(
        "archbuilder.modify.copy",
        json!({ "objects": [duct.to_string()], "displacement": [0.0, 10.0] }),
    )
    .unwrap();
    assert_eq!(spatial::objects(&env.snapshot(), RUN).len(), 2);

    for _ in 0..5 {
        env.document.undo().wait().unwrap();
    }
    assert_eq!(env.dump(), empty);
}

#[test]
fn bad_input_is_refused_and_changes_nothing() {
    let env = Env::new();
    let before = env.dump();
    for (command, params) in [
        ("archbuilder.duct.create", json!({ "points": [[0.0, 0.0]] })),
        (
            "archbuilder.pipe.create",
            json!({ "points": [[0.0, 0.0], [1.0, 0.0]], "diameter": "50 m" }),
        ),
        (
            "archbuilder.pipe.create",
            json!({ "points": [[0.0, 0.0], [1.0, 0.0]], "shape": "rect" }),
        ),
        (
            "archbuilder.conduit.create",
            json!({ "points": [[0.0, 0.0], [1.0, 0.0]], "system": "nothing" }),
        ),
    ] {
        assert!(env.run(command, params).is_err(), "{command}");
        assert_eq!(env.dump(), before, "{command}");
    }
}

#[test]
fn systems_take_only_what_they_carry_and_leave_their_runs_when_deleted() {
    let env = Env::new();
    let pipe = created(
        &env,
        "archbuilder.pipe.create",
        json!({ "points": [[0.0, 0.0], [3.0, 0.0]] }),
    );
    let duct = created(
        &env,
        "archbuilder.duct.create",
        json!({ "points": [[0.0, 2.0], [3.0, 2.0]] }),
    );
    // Without a class it is the one of the runs given.
    let own = env
        .run(
            "archbuilder.system.create",
            json!({ "objects": [pipe.to_string()] }),
        )
        .unwrap();
    assert_eq!(own.value["runs"], 1);
    assert_eq!(
        env.run("archbuilder.system.create", json!({ "objects": [] }))
            .unwrap_err()
            .code(),
        "ab.cmd.nothing_selected"
    );
    env.run(
        "archbuilder.system.create",
        json!({ "class": "cold_water", "name": "CW 1" }),
    )
    .unwrap();
    env.run(
        "archbuilder.system.assign",
        json!({ "system": "CW 1", "objects": [pipe.to_string()] }),
    )
    .unwrap();
    let system = spatial::objects(&env.snapshot(), SYSTEM)[0].id;
    assert_eq!(run_of(&env, pipe).system, Some(system));
    let before = env.dump();
    assert!(
        env.run(
            "archbuilder.system.assign",
            json!({ "system": "CW 1", "objects": [duct.to_string()] }),
        )
        .is_err()
    );
    assert_eq!(env.dump(), before);
    env.run("archbuilder.system.delete", json!({ "system": "CW 1" }))
        .unwrap();
    assert_eq!(run_of(&env, pipe).system, None);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn a_run_type_is_defined_and_referred_to() {
    let env = Env::new();
    env.run(
        "archbuilder.run_type.define",
        json!({ "name": "Copper", "domain": "pipe", "material": "copper", "roughness": "0.0015 mm" }),
    )
    .unwrap();
    let pipe = created(
        &env,
        "archbuilder.pipe.create",
        json!({ "points": [[0.0, 0.0], [3.0, 0.0]], "run_type": "Copper" }),
    );
    assert!(run_of(&env, pipe).run_type.is_some());
}
