//! Macros taken from the history and run on other elements, storeys and projects.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use arc_command::invoke::Invoker;
use archbuilder_commands::macros::{Macro, Options, Taken, mark, take};
use archbuilder_model::spatial;
use archbuilder_model::types::{DOOR, STOREY, WALL};
use common::Env;
use serde_json::json;

fn play(env: &Env, m: &Macro, options: &Options<'_>) -> arc_base::Result<Vec<ObjectId>> {
    m.play(&env.document, options, &mut |i| {
        Invoker::new(&env.registry).invoke(&env.document, &env.session, i)
    })
}

fn count(env: &Env, kind: &str) -> usize {
    spatial::objects(&env.snapshot(), kind).len()
}

fn start(wall: &arc_doc::Object) -> [f64; 2] {
    archbuilder_model::wall::Wall::from_values(&wall.values)
        .unwrap()
        .start
}

fn wall(env: &Env, y: f64) -> String {
    let made = env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, y], "end": [6.0, y], "height": 3.0, "thickness": 0.2}),
    );
    made.unwrap().value["wall"].as_str().unwrap().to_owned()
}

fn door(env: &Env, wall: &str) {
    env.run(
        "archbuilder.door.place",
        json!({"wall": wall, "distance": 2.0, "width": 0.9, "height": 2.1}),
    )
    .unwrap();
}

#[test]
fn what_a_step_made_is_made_anew_and_the_steps_after_it_work_on_that() {
    let env = Env::new();
    wall(&env, -5.0);
    let before = mark(&env.document);
    let made = wall(&env, 0.0);
    door(&env, &made);
    let recorded = take(&env.document, "Wall with door", Taken::Since(before)).unwrap();
    assert_eq!(recorded.steps.len(), 2);
    assert_eq!(recorded.worked_on().count(), 0);
    let again = Macro::parse(&recorded.to_text()).unwrap();
    assert_eq!(again, recorded);
    let before = env.dump();
    let new = play(
        &env,
        &again,
        &Options {
            offset: [0.0, 4.0],
            times: 3,
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!((count(&env, WALL), count(&env, DOOR)), (5, 4));
    let snapshot = env.snapshot();
    let last = new
        .iter()
        .rev()
        .find(|id| spatial::type_of(&snapshot, **id).as_deref() == Some(DOOR))
        .unwrap();
    let host = spatial::get(&snapshot, *last)
        .unwrap()
        .header
        .owner
        .unwrap();
    assert!(new.contains(&host));
    let axis = start(&spatial::get(&snapshot, host).unwrap());
    assert!((axis[1] - 12.0).abs() < 1e-9, "{axis:?}");
    // One undo takes all of it back.
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn selected_elements_take_the_place_of_the_recorded_one() {
    let env = Env::new();
    let first = wall(&env, 0.0);
    door(&env, &first);
    let m = take(&env.document, "Door", Taken::Last(1)).unwrap();
    assert_eq!(m.worked_on().count(), 1);
    let others: Vec<ObjectId> = [4.0, 8.0]
        .iter()
        .map(|y| wall(&env, *y).parse().unwrap())
        .collect();
    let options = Options {
        selection: &others,
        ..Options::default()
    };
    play(&env, &m, &options).unwrap();
    let snapshot = env.snapshot();
    for id in &others {
        assert_eq!(spatial::children(&snapshot, DOOR, *id).len(), 1);
    }
    // A list of elements in one command becomes the selection, whatever its length.
    env.run(
        "archbuilder.modify.move",
        json!({"objects": others, "displacement": [0.0, 1.0]}),
    )
    .unwrap();
    let m = take(&env.document, "Move", Taken::Last(1)).unwrap();
    let one = [first.parse().unwrap()];
    let options = Options {
        selection: &one,
        ..Options::default()
    };
    play(&env, &m, &options).unwrap();
    let moved = spatial::get(&env.snapshot(), one[0]).unwrap();
    let axis = start(&moved);
    assert!((axis[1] - 1.0).abs() < 1e-9, "{axis:?}");
}

#[test]
fn a_macro_runs_in_another_project_and_a_failing_step_changes_nothing() {
    let env = Env::new();
    let storey = spatial::objects(&env.snapshot(), STOREY)[0].id;
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "height": 3.0, "thickness": 0.2,
               "storey": storey}),
    )
    .unwrap();
    let mut m = take(&env.document, "Wall", Taken::Last(1)).unwrap();
    assert_eq!(m.storey().unwrap().id, storey);
    let other = Env::new();
    play(&other, &m, &Options::default()).unwrap();
    assert_eq!(count(&other, WALL), 1);
    let mut bad = m.steps[0].clone();
    bad.params["height"] = json!(-1.0);
    m.steps.push(bad);
    let before = other.dump();
    assert!(play(&other, &m, &Options::default()).is_err());
    assert_eq!(other.dump(), before);
    let empty = Env::new();
    let e = take(&empty.document, "x", Taken::Since(mark(&empty.document))).unwrap_err();
    assert_eq!(e.code(), "ab.macro.empty");
}
