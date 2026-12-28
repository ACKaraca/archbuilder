//! Lintels, the holes of layers and the openings around runs go with what they were made for.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker};
use archbuilder_model::insert::Insert;
use archbuilder_model::structural::Beam;
use archbuilder_model::{spatial, types};
use common::Env;
use serde_json::{Value, json};

fn made(env: &Env, command: &str, params: Value, field: &str) -> ObjectId {
    let value = env.run(command, params).unwrap().value;
    let field = &value[field];
    let id = if field.is_array() { &field[0] } else { field };
    id.as_str().unwrap().parse().unwrap()
}

fn insert(env: &Env, id: ObjectId) -> Insert {
    let snapshot = env.snapshot();
    Insert::of(&snapshot, &spatial::get(&snapshot, id).unwrap()).unwrap()
}

fn set(env: &Env, id: ObjectId, field: &str, value: f64) {
    env.run(
        "archbuilder.property.set",
        json!({"objects": [id.to_string()], "field": field, "value": value}),
    )
    .unwrap();
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-6
}

#[test]
fn a_lintel_and_the_holes_of_the_layers_follow_the_door() {
    let env = Env::new();
    let wall = |a: [f64; 2], b: [f64; 2]| {
        made(
            &env,
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "height": 3.0}),
            "wall",
        )
    };
    let core = wall([0.0, 0.0], [8.0, 0.0]);
    // A layer beside it, drawn the other way round and from another place.
    let layer = wall([9.0, 0.3], [-1.0, 0.3]);
    let door = made(
        &env,
        "archbuilder.door.place",
        json!({"wall": core.to_string(), "distance": 3.0, "width": 1.0, "height": 2.1}),
        "insert",
    );
    let opening = |distance: f64| {
        made(
            &env,
            "archbuilder.opening.place",
            json!({"wall": layer.to_string(), "distance": distance, "width": 1.0, "height": 2.1, "sill": 0.0}),
            "insert",
        )
    };
    let (hole, other) = (opening(6.0), opening(2.0));
    let lintel = made(
        &env,
        "archbuilder.lintel.create",
        json!({"openings": [door.to_string()]}),
        "members",
    );
    let beam = |env: &Env| {
        let snapshot = env.snapshot();
        Beam::from_values(&spatial::get(&snapshot, lintel).unwrap().values).unwrap()
    };
    assert!(near(beam(&env).start[0], 2.3), "{:?}", beam(&env));

    set(&env, door, "distance", 4.5);
    assert!(near(beam(&env).start[0], 3.8) && near(beam(&env).end[0], 5.2));
    assert!(near(insert(&env, hole).distance, 4.5));
    assert!(near(insert(&env, other).distance, 2.0));
    // The sizes of a door are those of its type.
    let kind = {
        let snapshot = env.snapshot();
        let record = spatial::get(&snapshot, door).unwrap();
        archbuilder_model::element_type::type_of(
            &snapshot,
            archbuilder_model::element_type::TypeKind::Door,
            &record.values,
        )
        .unwrap()
        .id
    };
    env.run(
        "archbuilder.type.set",
        json!({"type": kind.to_string(), "width": 1.2}),
    )
    .unwrap();
    env.run(
        "archbuilder.type.set",
        json!({"type": kind.to_string(), "height": 2.0}),
    )
    .unwrap();
    assert!(near(beam(&env).start[0], 3.7) && near(beam(&env).start_z, 2.0));
    assert!(near(insert(&env, hole).width, 1.2) && near(insert(&env, hole).height, 2.0));
    // One undo step takes back the door and what followed it.
    env.document.undo().wait().unwrap();
    assert!(near(insert(&env, hole).height, 2.1) && near(beam(&env).start_z, 2.1));

    // A hole that a person moved apart does not follow any more, nor does it lead the door.
    set(&env, hole, "distance", 6.5);
    assert!(near(insert(&env, door).distance, 4.5));
    set(&env, door, "distance", 3.0);
    assert!(near(insert(&env, hole).distance, 6.5));
    // The hole of a deleted door goes with it.
    set(&env, hole, "distance", 6.0);
    let invocation = Invocation {
        selection: vec![door],
        ..Invocation::new("archbuilder.object.delete", json!({}))
    };
    Invoker::new(&env.registry)
        .invoke(&env.document, &env.session, invocation)
        .unwrap();
    assert!(spatial::get(&env.snapshot(), hole).is_none());
    assert!(spatial::get(&env.snapshot(), other).is_some());
}

#[test]
fn the_openings_around_a_run_follow_it() {
    let env = Env::new();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "height": 3.0}),
    )
    .unwrap();
    env.run(
        "archbuilder.floor.create",
        json!({"points": [[0.0, -4.0], [6.0, -4.0], [6.0, -1.0], [0.0, -1.0]]}),
    )
    .unwrap();
    let duct = made(
        &env,
        "archbuilder.duct.create",
        json!({"points": [[3.0, -0.5], [3.0, 2.0]], "elevation": 2.4, "width": 0.4, "height": 0.2}),
        "run",
    );
    let pipe = made(
        &env,
        "archbuilder.pipe.create",
        json!({"points": [[2.0, -2.0, -1.0], [2.0, -2.0, 1.0]], "elevation": 0.0, "diameter": 0.1}),
        "run",
    );
    env.run("archbuilder.run.openings", json!({"clearance": 0.05}))
        .unwrap();
    let one = |key: &str| spatial::objects(&env.snapshot(), key)[0].clone();
    let sleeve = one(types::WALL_OPENING).id;
    let shift = |id: ObjectId, by: [f64; 2]| {
        env.run(
            "archbuilder.modify.move",
            json!({"objects": [id.to_string()], "displacement": by}),
        )
        .unwrap();
    };
    assert!(near(insert(&env, sleeve).distance, 3.0));
    shift(duct, [-1.0, 0.0]);
    let now = insert(&env, sleeve);
    assert!(near(now.distance, 2.0) && near(now.width, 0.5) && near(now.height, 0.3));
    set(&env, duct, "width", 0.6);
    assert!(near(insert(&env, sleeve).width, 0.7));
    let hole = |env: &Env| {
        let snapshot = env.snapshot();
        let record = &spatial::objects(&snapshot, types::VERTICAL_OPENING)[0];
        archbuilder_model::floor::Floor::read(
            &record.values,
            archbuilder_model::floor::VERTICAL_SLOTS,
        )
        .unwrap()
        .vertices[0]
            .point
    };
    let before = hole(&env);
    shift(pipe, [1.0, -0.5]);
    let after = hole(&env);
    assert!(near(after[0] - before[0], 1.0) && near(after[1] - before[1], -0.5));
    // Away from the wall it needs no opening there.
    shift(duct, [0.0, 3.0]);
    assert!(spatial::get(&env.snapshot(), sleeve).is_none());
}
