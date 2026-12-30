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
    // The first demolition makes the phases.
    env.run("archbuilder.element.demolish", demolish.clone())
        .unwrap();
    assert_eq!(phase::all(&env.snapshot()).len(), 2);
    assert!(phase::is_demolished(&env.snapshot(), a));
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), start);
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

/// The volume of the solid of a wall as `view` sees the model, or as the model is.
fn volume(env: &Env, view: Option<ObjectId>, wall: ObjectId) -> f64 {
    let s = env.snapshot();
    let seen = view.and_then(|v| archbuilder_model::design_option::seen_by(&s, v));
    let s = seen.as_ref().unwrap_or(&s);
    let object = spatial::get(s, wall).unwrap();
    archbuilder_model::insert::wall_solid(s, &object)
        .unwrap()
        .unwrap()
        .volume()
}

/// The joined corners of a wall as `view` sees the model, or as the model is.
fn corners(env: &Env, view: Option<ObjectId>, wall: ObjectId) -> [[f64; 2]; 4] {
    let s = env.snapshot();
    let seen = view.and_then(|v| archbuilder_model::design_option::seen_by(&s, v));
    let s = seen.as_ref().unwrap_or(&s);
    archbuilder_model::join::footprint_of(s, &spatial::get(s, wall).unwrap()).unwrap()
}

#[test]
fn each_plan_of_a_renovation_sees_the_walls_of_its_time() {
    let env = Env::new();
    let main = wall(&env, 0.0);
    // A partition that is taken down, met by the wall in front of it.
    let gone = wall(&env, 2.0);
    let side = id(&env
        .run(
            "archbuilder.wall.create",
            json!({"start": [4.0, 0.0], "end": [4.0, 2.0]}),
        )
        .unwrap()
        .value["wall"]);
    let door = |width: f64| {
        id(&env
            .run(
                "archbuilder.door.place",
                json!({"wall": main.to_string(), "distance": 2.0, "width": width}),
            )
            .unwrap()
            .value["insert"])
    };
    let old = door(0.9);
    let (holed, met) = (volume(&env, None, main), corners(&env, None, side));
    env.run(
        "archbuilder.element.demolish",
        json!({"elements": [old.to_string(), gone.to_string()]}),
    )
    .unwrap();
    // The hole is closed, and the wall that met the partition has a free end.
    let closed = volume(&env, None, main);
    assert!(closed > holed + 0.1, "{closed} {holed}");
    assert_ne!(corners(&env, None, side), met);
    // A wider door takes the place of the old one.
    let new = door(1.2);
    let wide = volume(&env, None, main);
    assert!(wide < holed, "{wide} {holed}");

    let made = env.run("archbuilder.phase.plans", json!({})).unwrap();
    let views: Vec<ObjectId> = made.value["views"]
        .as_array()
        .unwrap()
        .iter()
        .map(id)
        .collect();
    assert_eq!(views.len(), 3);
    for (view, expected) in views.iter().zip([holed, holed, wide]) {
        assert!((volume(&env, Some(*view), main) - expected).abs() < 1e-9);
    }
    for view in &views[..2] {
        assert_eq!(corners(&env, Some(*view), side), met);
    }
    let drawn = |view: usize, element| classes(&env, views[view], element);
    // Existing: the old door and the partition as they stand, the new door not at all.
    assert!(drawn(0, new).is_empty() && !drawn(0, old).is_empty());
    assert!(!drawn(0, gone).contains(&VisibilityClass::Overhead));
    // Demolition: both dashed.
    for element in [old, gone] {
        let lines = drawn(1, element);
        assert!(!lines.is_empty() && lines.iter().all(|c| *c == VisibilityClass::Overhead));
    }
    // New: what came down is gone.
    assert!(drawn(2, old).is_empty() && drawn(2, gone).is_empty());
    assert!(!drawn(2, new).is_empty());
    // Every plan keeps its rooms beside those of the others and of the model.
    let s = env.snapshot();
    let storey = spatial::get(&s, main).unwrap().header.owner.unwrap();
    let copies: Vec<_> = views
        .iter()
        .filter_map(|v| archbuilder_model::design_option::seen_by(&s, *v))
        .collect();
    assert_eq!(copies.len(), 2);
    for copy in copies.iter().chain([&s]) {
        let _ = archbuilder_model::room::of_storey(copy, storey);
    }
    for copy in copies.iter().chain([&s]) {
        assert!(archbuilder_model::room::of_storey_ready(copy, storey).is_some());
    }
    // Asked again, the same plans are set up, not three more.
    let again = env.run("archbuilder.phase.plans", json!({})).unwrap();
    assert_eq!(again.value["views"], made.value["views"]);
}

#[test]
fn schedules_leave_out_what_is_demolished_unless_they_ask() {
    use archbuilder_model::schedule::{self, Category, Field, Schedule};
    let env = Env::new();
    wall(&env, 0.0);
    let gone = wall(&env, 2.0);
    env.run(
        "archbuilder.element.demolish",
        json!({"elements": [gone.to_string()]}),
    )
    .unwrap();
    let s = env.snapshot();
    let mut list = Schedule::new("Walls", Category::Walls);
    assert_eq!(schedule::table(&s, &list).unwrap().rows.len(), 1);
    list.filter = Some("phase_status == \"Demolished\"".into());
    assert_eq!(schedule::table(&s, &list).unwrap().rows.len(), 1);
    list.filter = None;
    list.fields.push(Field::built_in(schedule::STATUS));
    assert_eq!(schedule::table(&s, &list).unwrap().rows.len(), 2);
}
