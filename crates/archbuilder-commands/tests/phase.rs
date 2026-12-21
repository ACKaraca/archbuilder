//! Phases: what is drawn before them becomes existing work, new elements take the current phase,
//! demolition and the order of phases are checked, views draw by phase and every command is
//! undone and refused cleanly.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::{Cancel, ObjectId};
use arc_view::VisibilityClass;
use archbuilder_model::phase::{self, Display, Phasing};
use archbuilder_model::plan::{self, Filter};
use archbuilder_model::spatial;
use archbuilder_model::types::{PLAN_VIEW, WALL};
use common::Env;
use serde_json::{Value as Json, json};

fn id(value: &Json) -> ObjectId {
    value.as_str().unwrap().parse().unwrap()
}

fn wall(env: &Env, y: f64) -> ObjectId {
    let made = env
        .run(
            "archbuilder.wall.create",
            json!({"start": [0.0, y], "end": [4.0, y]}),
        )
        .unwrap();
    id(&made.value["wall"])
}

fn phases_of(env: &Env, element: ObjectId) -> (Option<ObjectId>, Option<ObjectId>) {
    let s = env.snapshot();
    phase::own(&s, &spatial::get(&s, element).unwrap())
}

fn ground_view(env: &Env) -> ObjectId {
    let s = env.snapshot();
    let storey = spatial::get(&s, spatial::objects(&s, WALL)[0].header.owner.unwrap()).unwrap();
    spatial::children(&s, PLAN_VIEW, storey.id)[0].id
}

/// The classes of the lines drawn for `element` in the view.
fn classes(env: &Env, view: ObjectId, element: ObjectId) -> Vec<VisibilityClass> {
    let s = env.snapshot();
    let object = spatial::get(&s, view).unwrap();
    let built = plan::build(&s, &object, &Filter::default(), &Cancel::new()).unwrap();
    let geometry = &built.geometry;
    geometry
        .primitives_of(element)
        .into_iter()
        .filter_map(|k| geometry.link(k).map(|l| l.class))
        .collect()
}

#[test]
fn a_renovation_draws_existing_demolished_and_new_work() {
    let env = Env::new();
    let old = wall(&env, 0.0);
    let gone = wall(&env, 2.0);
    let made = env.run("archbuilder.phase.create", json!({})).unwrap();
    let existing = id(&made.value["phases"][0]);
    let new = id(&made.value["phases"][1]);
    assert_eq!(id(&made.value["current"]), new);
    // What was drawn is existing work; what is drawn now is new.
    assert_eq!(phases_of(&env, old), (Some(existing), None));
    let added = wall(&env, 4.0);
    assert_eq!(phases_of(&env, added), (Some(new), None));

    env.run(
        "archbuilder.element.demolish",
        json!({"elements": [gone.to_string()]}),
    )
    .unwrap();
    assert_eq!(phases_of(&env, gone), (Some(existing), Some(new)));

    let view = ground_view(&env);
    let display = |element| {
        let s = env.snapshot();
        let object = spatial::get(&s, view).unwrap();
        Phasing::of_view(&s, &object).unwrap().display(&s, element)
    };
    assert_eq!(display(old), Display::Halftone);
    assert_eq!(display(gone), Display::Dashed);
    assert_eq!(display(added), Display::Normal);
    assert!(
        classes(&env, view, gone)
            .iter()
            .all(|c| *c == VisibilityClass::Overhead)
    );
    assert!(classes(&env, view, added).contains(&VisibilityClass::Cut));

    // The existing state: the new wall is not drawn.
    env.run(
        "archbuilder.view.set_phase",
        json!({"view": view.to_string(), "phase": existing.to_string()}),
    )
    .unwrap();
    assert_eq!(display(added), Display::Hidden);
    assert!(classes(&env, view, added).is_empty());
    // The finished state: the demolished wall is not drawn.
    env.run(
        "archbuilder.view.set_phase",
        json!({"view": view.to_string(), "latest": true, "filter": "complete"}),
    )
    .unwrap();
    assert!(classes(&env, view, gone).is_empty());
    assert_eq!(display(old), Display::Normal);
}

#[test]
fn a_door_follows_its_demolished_wall() {
    let env = Env::new();
    let host = wall(&env, 0.0);
    let made = env
        .run(
            "archbuilder.door.place",
            json!({"wall": host.to_string(), "distance": 2.0}),
        )
        .unwrap();
    let door = id(&made.value["insert"]);
    env.run("archbuilder.phase.create", json!({})).unwrap();
    env.run(
        "archbuilder.element.demolish",
        json!({"elements": [host.to_string()]}),
    )
    .unwrap();
    let view = ground_view(&env);
    let s = env.snapshot();
    let object = spatial::get(&s, view).unwrap();
    let phasing = Phasing::of_view(&s, &object).unwrap();
    assert_eq!(phasing.display(&s, door), Display::Dashed);
    assert!(phase::is_demolished(&s, door));
}

#[test]
fn refusals_change_nothing_and_every_command_is_undone() {
    let env = Env::new();
    let a = wall(&env, 0.0);
    let start = env.dump();
    let demolish = json!({"elements": [a.to_string()]});
    assert_eq!(
        env.run("archbuilder.element.demolish", demolish.clone())
            .unwrap_err()
            .code(),
        "ab.cmd.phase_unknown"
    );
    let made = env.run("archbuilder.phase.create", json!({})).unwrap();
    let existing = id(&made.value["phases"][0]);
    let new = id(&made.value["phases"][1]);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), start);
    env.document.redo().wait().unwrap();

    let before = env.dump();
    assert_eq!(
        env.run("archbuilder.phase.create", json!({"name": "Existing"}))
            .unwrap_err()
            .code(),
        "ab.cmd.phase_name"
    );
    assert_eq!(
        env.run(
            "archbuilder.element.set_phase",
            json!({"elements": [a.to_string()], "created": new.to_string(), "demolished": existing.to_string()}),
        )
        .unwrap_err()
        .code(),
        "ab.cmd.phase_order"
    );
    assert_eq!(env.dump(), before);

    // A third phase, moved before the second, renamed and deleted: its work goes to the first.
    let third = env
        .run("archbuilder.phase.create", json!({"name": "Fit-out"}))
        .unwrap();
    let third = id(&third.value["current"]);
    let b = wall(&env, 2.0);
    assert_eq!(phases_of(&env, b), (Some(third), None));
    let moved = env
        .run(
            "archbuilder.phase.set",
            json!({"phase": third.to_string(), "position": 2, "name": "Strip-out"}),
        )
        .unwrap();
    assert_eq!(id(&moved.value["phases"][1]), third);
    env.run(
        "archbuilder.phase.delete",
        json!({"phase": third.to_string()}),
    )
    .unwrap();
    assert_eq!(phases_of(&env, b), (Some(existing), None));
    assert_eq!(phase::current(&env.snapshot()), Some(existing));
    env.run(
        "archbuilder.phase.set_current",
        json!({"phase": new.to_string()}),
    )
    .unwrap();
    assert_eq!(phase::current(&env.snapshot()), Some(new));
    env.document.undo().wait().unwrap();
    assert_eq!(phase::current(&env.snapshot()), Some(existing));
}

#[test]
fn a_pinned_element_takes_phases() {
    let env = Env::new();
    let a = wall(&env, 0.0);
    env.run(
        "archbuilder.element.pin",
        json!({"objects": [a.to_string()]}),
    )
    .unwrap();
    env.run("archbuilder.phase.create", json!({})).unwrap();
    assert!(phases_of(&env, a).0.is_some());
}
