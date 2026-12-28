//! Node graphs that make and change elements, run again and undone.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_command::invoke::Invoker;
use archbuilder_commands::graph::{self, CHANGES, MAKES, Results};
use archbuilder_model::graph::{COMMAND, Data, Graph, Want, Wire};
use archbuilder_model::spatial;
use archbuilder_model::types::{COLUMN, DOOR, WALL};
use common::Env;
use serde_json::json;

fn count(env: &Env, kind: &str) -> usize {
    spatial::objects(&env.snapshot(), kind).len()
}

fn set(g: &mut Graph, id: u32, name: &str, value: serde_json::Value) {
    let node = g.nodes.iter_mut().find(|n| n.id == id).unwrap();
    node.values.insert(name.to_owned(), value);
}

fn join(g: &mut Graph, (from, output): (u32, &str), (to, input): (u32, &str)) {
    g.connect(Wire {
        from,
        output: output.to_owned(),
        to,
        input: input.to_owned(),
    })
    .unwrap();
}

fn kept(env: &Env, g: &Graph) -> ObjectId {
    let made = env.run("archbuilder.graph.save", json!({"text": g.to_text()}));
    let made = made.unwrap().value["graph"].as_str().unwrap().to_owned();
    made.parse().unwrap()
}

fn run(env: &Env, id: ObjectId, g: &Graph) -> arc_base::Result<Results> {
    graph::run(&env.document, &env.registry, (id, g), None, &mut |i| {
        Invoker::new(&env.registry).invoke(&env.document, &env.session, i)
    })
}

/// Four walls around a rectangle, a door in each and columns on a grid inside.
fn house() -> (Graph, u32) {
    let mut g = Graph::new();
    let width = g.add("number", "", [0.0, 0.0]);
    set(&mut g, width, "value", json!(8.0));
    let outline = g.add("rectangle", "", [0.0, 0.0]);
    let sides = g.add("segments", "", [0.0, 0.0]);
    let walls = g.add(COMMAND, "archbuilder.wall.create", [0.0, 0.0]);
    set(&mut g, walls, "height", json!(3.0));
    let doors = g.add(COMMAND, "archbuilder.door.place", [0.0, 0.0]);
    set(&mut g, doors, "distance", json!("2 m"));
    let grid = g.add("grid", "", [0.0, 0.0]);
    let half = g.add("formula", "w / 4", [0.0, 0.0]);
    let columns = g.add(COMMAND, "archbuilder.column.create", [0.0, 0.0]);
    set(&mut g, columns, "rotation", json!(45.0));
    set(&mut g, grid, "origin", json!([1.5, 1.5]));
    set(&mut g, grid, "columns", json!(3));
    set(&mut g, grid, "rows", json!(2));
    join(&mut g, (width, "number"), (outline, "width"));
    join(&mut g, (width, "number"), (half, "w"));
    join(&mut g, (half, "value"), (grid, "x"));
    join(&mut g, (outline, "points"), (sides, "points"));
    join(&mut g, (sides, "starts"), (walls, "start"));
    join(&mut g, (sides, "ends"), (walls, "end"));
    join(&mut g, (walls, "elements"), (doors, "wall"));
    join(&mut g, (grid, "points"), (columns, "at"));
    (g, width)
}

#[test]
fn a_run_makes_elements_and_the_next_one_replaces_them() {
    let env = Env::new();
    let (mut g, width) = house();
    let id = kept(&env, &g);
    let empty = env.dump();
    let seen = graph::preview(
        &env.registry,
        &env.snapshot(),
        &g,
        &BTreeSet::new(),
        &BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(seen.calls.values().copied().collect::<Vec<_>>(), [4, 6]);
    assert_eq!(env.dump(), empty);
    run(&env, id, &g).unwrap();
    assert_eq!(
        (count(&env, WALL), count(&env, DOOR), count(&env, COLUMN)),
        (4, 4, 6)
    );
    let turned = spatial::objects(&env.snapshot(), COLUMN);
    let turned = archbuilder_model::structural::Column::from_values(&turned[0].values).unwrap();
    assert!((turned.rotation - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
    let first = env.dump();
    set(&mut g, width, "value", json!(12.0));
    run(&env, id, &g).unwrap();
    assert_eq!((count(&env, WALL), count(&env, COLUMN)), (4, 6));
    let longest = spatial::objects(&env.snapshot(), WALL)
        .iter()
        .map(|w| archbuilder_model::wall::Wall::from_values(&w.values).unwrap())
        .map(|w| w.length())
        .fold(0.0, f64::max);
    assert!((longest - 12.0).abs() < 1e-9);
    // One step back is the first run, one more an empty project.
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), first);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), empty);
}

#[test]
fn a_node_that_fails_changes_nothing_and_says_which_it_is() {
    let env = Env::new();
    let (mut g, _) = house();
    let bad = g.add(COMMAND, "archbuilder.column.create", [0.0, 0.0]);
    set(&mut g, bad, "at", json!([0.0, 0.0]));
    set(&mut g, bad, "section", json!("no such section"));
    let id = kept(&env, &g);
    let before = env.dump();
    let error = run(&env, id, &g).unwrap_err();
    assert_eq!(env.dump(), before);
    assert!(format!("{error:?}").contains("node"), "{error:?}");
}

#[test]
fn elements_are_read_filtered_and_changed_one_by_one() {
    let env = Env::new();
    for (y, length) in [(0.0, 4.0), (5.0, 6.0), (10.0, 9.0)] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, y], "end": [length, y], "height": 3.0, "thickness": 0.2}),
        )
        .unwrap();
    }
    let mut g = Graph::new();
    let long = g.add("category", "walls", [0.0, 0.0]);
    set(&mut g, long, "filter", json!("length > 5"));
    let length = g.add("value", "", [0.0, 0.0]);
    set(&mut g, length, "name", json!("Uzunluk"));
    let half = g.add("formula", "l / 2", [0.0, 0.0]);
    let change = g.add(COMMAND, "archbuilder.property.set", [0.0, 0.0]);
    set(&mut g, change, "field", json!("height"));
    let place = g.add("place", "", [0.0, 0.0]);
    join(&mut g, (long, "elements"), (length, "elements"));
    join(&mut g, (length, "values"), (half, "l"));
    join(&mut g, (long, "elements"), (change, "objects"));
    join(&mut g, (half, "value"), (change, "value"));
    join(&mut g, (long, "elements"), (place, "elements"));
    let id = kept(&env, &g);
    let results = run(&env, id, &g).unwrap();
    let places = results.given[&place].as_ref().unwrap()["points"].flat();
    assert_eq!(places.len(), 2);
    assert!(matches!(places[0], Data::Point([x, _]) if (x - 3.0).abs() < 1e-6));
    let mut heights: Vec<f64> = spatial::objects(&env.snapshot(), WALL)
        .iter()
        .map(|w| {
            archbuilder_model::wall::Wall::from_values(&w.values)
                .unwrap()
                .height
        })
        .collect();
    heights.sort_by(f64::total_cmp);
    assert_eq!(heights, [3.0, 3.0, 4.5]);
}

#[test]
fn every_command_of_a_node_is_there_and_its_required_inputs_can_be_given() {
    let env = Env::new();
    for id in MAKES.iter().chain(&CHANGES) {
        let spec = env.registry.get(id).unwrap_or_else(|| panic!("no {id}"));
        for p in graph::params(spec).iter().filter(|p| p.port.needed) {
            assert!(p.port.want != Want::Any, "{id}: {}", p.port.name);
        }
    }
}
