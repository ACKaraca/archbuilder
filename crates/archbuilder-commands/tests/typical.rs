//! Typical storeys: what changes on the pattern changes on the storeys that follow it.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker, Outcome};
use archbuilder_model::types::{self, DOOR, ROOM, STAIR, STOREY, WALL};
use archbuilder_model::{spatial, wall::Wall};
use common::Env;
use serde_json::{Value, json};

fn storeys(env: &Env) -> Vec<(ObjectId, String, f64)> {
    let s = env.snapshot();
    let building = spatial::buildings(&s)[0].id;
    spatial::storeys(&s, building)
        .iter()
        .map(|l| {
            let name = types::text(&l.storey.values, 0).unwrap().to_owned();
            (l.storey.id, name, l.elevation())
        })
        .collect()
}

fn on(env: &Env, key: &str, storey: ObjectId) -> Vec<std::sync::Arc<arc_doc::Object>> {
    spatial::children(&env.snapshot(), key, storey)
}

fn doors(env: &Env, storey: ObjectId) -> usize {
    on(env, WALL, storey)
        .iter()
        .map(|w| spatial::children(&env.snapshot(), DOOR, w.id).len())
        .sum()
}

fn delete(env: &Env, id: ObjectId) -> arc_base::Result<Outcome> {
    let invocation = Invocation {
        seed: 7,
        selection: vec![id],
        ..Invocation::new("archbuilder.object.delete", json!({}))
    };
    Invoker::new(&env.registry).invoke(&env.document, &env.session, invocation)
}

/// A room of 8 by 6 with a door, a stair and a wall that reaches the storey above.
fn flat(env: &Env, storey: ObjectId) -> (Value, Value) {
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [8.0, 0.0], [8.0, 6.0], [0.0, 6.0]];
    let mut walls = Vec::new();
    for k in 0..4 {
        let made = run(
            "archbuilder.wall.create",
            json!({"storey": storey.to_string(), "start": c[k], "end": c[(k + 1) % 4], "thickness": 0.2}),
        );
        walls.push(made["wall"].clone());
    }
    let door = run(
        "archbuilder.door.place",
        json!({"wall": walls[0], "distance": 3.0, "width": 1.0, "height": 2.0}),
    )["insert"]
        .clone();
    run(
        "archbuilder.room.place",
        json!({"storey": storey.to_string(), "points": [[2.0, 3.0]]}),
    );
    run(
        "archbuilder.stair.create",
        json!({"storey": storey.to_string(), "start": [1.5, 1.0], "to": [1.5, 5.0]}),
    );
    (walls[0].clone(), door)
}

#[test]
fn storeys_added_from_a_typical_one_change_with_it() {
    let env = Env::new();
    env.run("archbuilder.storey.add", json!({})).unwrap();
    let before = storeys(&env);
    let of = before[0].0;
    let height = before[1].2 - before[0].2;
    let (wall, door) = flat(&env, of);
    env.run(
        "archbuilder.storey.add_typical",
        json!({"storey": of.to_string(), "count": 3}),
    )
    .unwrap();
    let all = storeys(&env);
    assert_eq!(all.len(), before.len() + 3);
    assert_eq!(all[4].0, before[1].0);
    assert!((all[4].2 - before[1].2 - 3.0 * height).abs() < 1.0e-9);
    let mut names: Vec<&String> = all.iter().map(|s| &s.1).collect();
    names.dedup();
    assert_eq!(names.len(), all.len(), "{names:?}");
    for (id, ..) in &all[1..4] {
        assert_eq!(on(&env, WALL, *id).len(), 4);
        assert_eq!(on(&env, ROOM, *id).len(), 1);
        assert_eq!(doors(&env, *id), 1);
        // Each stair rises to the storey above its own.
        let s = env.snapshot();
        let stair = &on(&env, STAIR, *id)[0];
        let top = archbuilder_model::stair::Placed::of(&s, stair)
            .unwrap()
            .top_level;
        let place = all.iter().position(|a| a.0 == *id).unwrap();
        let above = spatial::get(&s, all[place + 1].0).unwrap();
        assert_eq!(top, spatial::level_of(&s, &above).map(|l| l.id));
    }

    // A higher base, a new wall and a door less, each on every storey, and back in one step.
    let raised = |id: ObjectId| {
        on(&env, WALL, id)
            .iter()
            .filter(|w| Wall::from_values(&w.values).unwrap().base_offset > 0.25)
            .count()
    };
    env.run(
        "archbuilder.property.set",
        json!({"objects": [wall], "field": "base_offset", "value": 0.3}),
    )
    .unwrap();
    assert_eq!(raised(all[2].0), 1);
    env.document.undo().wait().unwrap();
    assert_eq!(raised(all[2].0), 0);
    let door: ObjectId = door.as_str().unwrap().parse().unwrap();
    delete(&env, door).unwrap();
    assert_eq!(doors(&env, all[3].0), 0);
    env.run(
        "archbuilder.wall.create",
        json!({"storey": of.to_string(), "start": [4.0, 0.0], "end": [4.0, 6.0], "thickness": 0.1}),
    )
    .unwrap();
    assert_eq!(on(&env, WALL, all[1].0).len(), 5);
}

#[test]
fn a_follower_is_changed_on_its_pattern_until_it_stands_alone() {
    let env = Env::new();
    env.run("archbuilder.storey.add", json!({})).unwrap();
    let all = storeys(&env);
    let (of, storey) = (all[0].0, all[1].0);
    flat(&env, of);
    env.run(
        "archbuilder.wall.create",
        json!({"storey": storey.to_string(), "start": [0.0, 9.0], "end": [4.0, 9.0], "thickness": 0.2}),
    )
    .unwrap();
    let link = json!({"storey": storey.to_string(), "of": of.to_string()});
    let refused = env.run("archbuilder.storey.set_typical", link).unwrap_err();
    assert_eq!(refused.code(), "ab.cmd.typical_not_empty");
    env.run(
        "archbuilder.storey.set_typical",
        json!({"storey": storey.to_string(), "of": of.to_string(), "replace": true}),
    )
    .unwrap();
    assert_eq!(on(&env, WALL, storey).len(), 4);
    let chain = env
        .run(
            "archbuilder.storey.set_typical",
            json!({"storey": of.to_string(), "of": storey.to_string()}),
        )
        .unwrap_err();
    assert_eq!(chain.code(), "ab.cmd.typical_chain");

    let wall = on(&env, WALL, storey)[0].id.to_string();
    let edit = || {
        env.run(
            "archbuilder.property.set",
            json!({"objects": [wall], "field": "base_offset", "value": 0.3}),
        )
    };
    assert_eq!(edit().unwrap_err().code(), "ab.cmd.typical_edited");
    let gone = delete(&env, wall.parse().unwrap()).unwrap_err();
    assert_eq!(gone.code(), "ab.cmd.typical_edited");
    // A room has its own number on each storey, and a wall of its own stays its own.
    let room = on(&env, ROOM, storey)[0].id;
    env.run(
        "archbuilder.property.set",
        json!({"objects": [room.to_string()], "field": "number", "value": "201"}),
    )
    .unwrap();
    env.run(
        "archbuilder.wall.create",
        json!({"storey": storey.to_string(), "start": [0.0, 9.0], "end": [4.0, 9.0], "thickness": 0.2}),
    )
    .unwrap();
    let pattern = on(&env, ROOM, of)[0].id;
    env.run(
        "archbuilder.property.set",
        json!({"objects": [pattern.to_string()], "field": "name", "value": "Lounge"}),
    )
    .unwrap();
    let there = spatial::get(&env.snapshot(), room).unwrap();
    assert_eq!(types::text(&there.values, types::room::NUMBER), Some("201"));
    assert_eq!(
        types::text(&there.values, types::room::NAME),
        Some("Lounge")
    );
    assert_eq!(on(&env, WALL, storey).len(), 5);

    env.run(
        "archbuilder.storey.set_typical",
        json!({"storey": storey.to_string()}),
    )
    .unwrap();
    edit().unwrap();
    assert_eq!(on(&env, STOREY, of).len(), 0);
}
