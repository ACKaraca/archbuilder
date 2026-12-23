//! Joins and cuts of bodies (`archbuilder.body.*`, `archbuilder_model::bodies`). The tests named
//! `aNN_…` are acceptance scenarios of `docs/product/editing-behavior.md`, section 10.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::types::{BODY_CUT, BODY_JOIN};
use archbuilder_model::{bodies, spatial, structural};
use common::Env;
use serde_json::{Value as Json, json};

fn id(v: &Json) -> ObjectId {
    v.as_str().unwrap().parse().unwrap()
}

fn run(env: &Env, command: &str, params: Json) -> Json {
    env.run(command, params).unwrap().value
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} vs {b}");
}

/// A20: a wall (0,0)-(5,0), 0.20 thick and `wall_height` high, and a column 0.40 x 0.40 of
/// `column_height` centered at (2.5, 0), not joined.
fn wall_and_column(env: &Env, wall_height: f64, column_height: f64) -> (ObjectId, ObjectId) {
    let wall = id(&run(
        env,
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": wall_height}),
    )["wall"]);
    let column = id(&run(
        env,
        "archbuilder.column.create",
        json!({"at": [2.5, 0.0], "section": "40x40", "height": column_height}),
    )["member"]);
    (wall, column)
}

fn column_volume(env: &Env, column: ObjectId) -> f64 {
    let s = env.snapshot();
    structural::body(&s, &spatial::get(&s, column).unwrap())
        .unwrap()
        .volume
}

fn pair(a: ObjectId, b: ObjectId) -> Json {
    json!({"first": a, "second": b})
}

#[test]
fn a20_an_overlap_is_listed_and_a_join_counts_the_shared_volume_once() {
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    // Not joined: both bodies are whole, and the overlap is listed with its volume.
    close(common::volume(&env, wall), 3.0);
    close(column_volume(&env, column), 0.48);
    let listed = run(&env, "archbuilder.body.list", json!({}));
    assert_eq!(listed["overlaps"].as_array().unwrap().len(), 1);
    close(listed["overlaps"][0]["volume"].as_f64().unwrap(), 0.24);
    let before = env.dump();
    // Joined: the column runs through, the wall gives way, and the overlap is gone.
    let joined = run(&env, "archbuilder.body.join", pair(wall, column));
    assert_eq!(id(&joined["through"]), column);
    assert_eq!(joined["active"], true);
    close(common::volume(&env, wall), 2.76);
    close(column_volume(&env, column), 0.48);
    let listed = run(&env, "archbuilder.body.list", json!({}));
    assert!(listed["overlaps"].as_array().unwrap().is_empty());
    assert_eq!(listed["joins"][0]["state"], "joined");
    // The quantity rule reads the same body.
    let s = env.snapshot();
    let q = archbuilder_model::quantity::of(&s, &spatial::get(&s, wall).unwrap()).unwrap();
    close(q.net_volume.unwrap(), 2.76);
    // One undo step; separating gives the whole wall back and remembers the pair as left.
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
    env.document.redo().wait().unwrap();
    run(&env, "archbuilder.body.separate", pair(column, wall));
    close(common::volume(&env, wall), 3.0);
    let listed = run(&env, "archbuilder.body.list", json!({}));
    assert_eq!(listed["joins"][0]["state"], "left");
    assert!(listed["overlaps"].as_array().unwrap().is_empty());
}

#[test]
fn swapping_the_priority_lets_the_wall_run_through_the_column() {
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    run(&env, "archbuilder.body.join", pair(wall, column));
    let swapped = run(&env, "archbuilder.body.swap_priority", pair(wall, column));
    assert_eq!(id(&swapped["through"]), wall);
    close(common::volume(&env, wall), 3.0);
    close(column_volume(&env, column), 0.48 - 0.24);
    // Swapped again, the table's choice is back.
    let again = run(&env, "archbuilder.body.swap_priority", pair(column, wall));
    assert_eq!(id(&again["through"]), column);
    close(common::volume(&env, wall), 2.76);
    // Bodies that are not joined have no priority to swap.
    run(&env, "archbuilder.body.separate", pair(wall, column));
    assert_eq!(
        env.run("archbuilder.body.swap_priority", pair(wall, column))
            .unwrap_err()
            .code(),
        "ab.cmd.not_joined"
    );
}

#[test]
fn a_join_of_bodies_apart_sleeps_and_wakes_and_goes_with_a_deleted_partner() {
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    run(&env, "archbuilder.body.join", pair(wall, column));
    close(common::volume(&env, wall), 2.76);
    // The column moves away: the join sleeps, without a message, and the wall is whole.
    run(
        &env,
        "archbuilder.modify.move",
        json!({"objects": [column], "displacement": [0.0, 3.0]}),
    );
    close(common::volume(&env, wall), 3.0);
    let listed = run(&env, "archbuilder.body.list", json!({}));
    assert_eq!(listed["joins"][0]["state"], "inactive");
    // It comes back: the join works again.
    run(
        &env,
        "archbuilder.modify.move",
        json!({"objects": [column], "displacement": [0.0, -3.0]}),
    );
    close(common::volume(&env, wall), 2.76);
    // Bodies apart cannot be joined anew.
    let far = id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [2.5, 5.0], "section": "40x40", "height": 3.0}),
    )["member"]);
    assert_eq!(
        env.run("archbuilder.body.join", pair(wall, far))
            .unwrap_err()
            .code(),
        "ab.cmd.bodies_apart"
    );
    // Deleting a partner deletes the record, in the same undo step.
    let before = env.dump();
    run(&env, "archbuilder.wall.delete", json!({"walls": [wall]}));
    assert!(spatial::objects(&env.snapshot(), BODY_JOIN).is_empty());
    close(column_volume(&env, column), 0.48);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
    close(common::volume(&env, wall), 2.76);
}

#[test]
fn a_cut_removes_the_space_of_the_cutter_and_heals_without_it() {
    let env = Env::new();
    // A column lower than the wall: the cut is a pocket, the wall stays whole above it.
    let (wall, column) = wall_and_column(&env, 3.0, 1.0);
    let before = env.dump();
    run(&env, "archbuilder.body.cut", pair(wall, column));
    close(common::volume(&env, wall), 3.0 - 0.4 * 0.2 * 1.0);
    close(column_volume(&env, column), 0.16);
    assert!(
        run(&env, "archbuilder.body.list", json!({}))["overlaps"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
    env.document.redo().wait().unwrap();
    run(&env, "archbuilder.body.remove_cut", pair(wall, column));
    close(common::volume(&env, wall), 3.0);
    assert!(spatial::objects(&env.snapshot(), BODY_CUT).is_empty());
    // The other way round the wall cuts the column.
    run(&env, "archbuilder.body.cut", pair(column, wall));
    close(column_volume(&env, column), 0.16 - 0.4 * 0.2 * 1.0);
    // A pair needs two different bodies.
    assert_eq!(
        env.run("archbuilder.body.cut", pair(wall, wall))
            .unwrap_err()
            .code(),
        "ab.cmd.body_pair"
    );
}

#[test]
fn the_table_decides_who_runs_through() {
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    let s = env.snapshot();
    let get = |id| spatial::get(&s, id).unwrap();
    assert_eq!(bodies::table(&s, &get(column), &get(wall)), Some(true));
    assert_eq!(bodies::table(&s, &get(wall), &get(column)), Some(false));
    // A thicker wall runs through a thinner one; equal walls leave it to the record.
    let thick = id(&run(
        &env,
        "archbuilder.wall.create",
        json!({"start": [0.0, 2.0], "end": [5.0, 2.0], "thickness": 0.3}),
    )["wall"]);
    let s = env.snapshot();
    let get = |id| spatial::get(&s, id).unwrap();
    assert_eq!(bodies::table(&s, &get(wall), &get(thick)), Some(false));
    assert_eq!(bodies::table(&s, &get(wall), &get(wall)), None);
}

#[test]
fn copying_both_partners_copies_the_join_and_copying_one_does_not() {
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    run(&env, "archbuilder.body.join", pair(wall, column));
    let made = run(
        &env,
        "archbuilder.modify.copy",
        json!({"objects": [wall, column], "displacement": [0.0, 5.0]}),
    );
    let copies: Vec<ObjectId> = made["created"].as_array().unwrap().iter().map(id).collect();
    let joins = bodies::joins(&env.snapshot());
    assert_eq!(joins.len(), 2);
    let copied = joins.iter().find(|j| !j.is_of(wall, column)).unwrap();
    assert!(copies.contains(&copied.first) && copies.contains(&copied.second));
    // The copy of the wall gives way to the copy of the column, as the original does.
    let new_wall = copies
        .iter()
        .copied()
        .find(|c| {
            bodies::prisms(&env.snapshot(), &spatial::get(&env.snapshot(), *c).unwrap())
                .is_some_and(|p| p[0].outline.len() == 4 && (p[0].outline[1][0] - 5.0).abs() < 0.2)
        })
        .unwrap();
    close(common::volume(&env, new_wall), 2.76);
    // One partner alone takes no join with it.
    run(
        &env,
        "archbuilder.modify.copy",
        json!({"objects": [column], "displacement": [1.0, 5.0]}),
    );
    assert_eq!(bodies::joins(&env.snapshot()).len(), 2);
}

#[test]
#[ignore = "a measurement"]
#[allow(clippy::print_stdout, reason = "a measurement")]
fn the_cost_of_joins_on_a_storey_of_840_walls_and_100_columns() {
    // A 20 by 20 grid of rooms in wall pieces of one meter, a column joined into every eighth
    // wall. Run in release:
    // `cargo test --release -p archbuilder-commands --test bodies -- --ignored --nocapture`.
    let env = Env::new();
    let mut walls = Vec::new();
    for i in 0..=20 {
        for k in 0..20 {
            let (a, b, c) = (f64::from(k), f64::from(k + 1), f64::from(i));
            for (start, end) in [([a, c], [b, c]), ([c, a], [c, b])] {
                walls.push(id(&run(
                    &env,
                    "archbuilder.wall.create",
                    json!({"start": start, "end": end, "thickness": 0.2, "height": 3.0}),
                )["wall"]));
            }
        }
    }
    let mut joined = Vec::new();
    for wall in walls.iter().step_by(8).take(100) {
        let s = env.snapshot();
        let line =
            archbuilder_model::wall::Wall::from_values(&spatial::get(&s, *wall).unwrap().values)
                .unwrap();
        let column = id(&run(
            &env,
            "archbuilder.column.create",
            json!({"at": line.middle(), "section": "40x40", "height": 3.0}),
        )["member"]);
        run(&env, "archbuilder.body.join", pair(*wall, column));
        joined.push((*wall, column));
    }
    let s = env.snapshot();
    let timed = |name: &str, rounds: u32, f: &dyn Fn()| {
        let started = std::time::Instant::now();
        for _ in 0..rounds {
            f();
        }
        println!("{name}: {:?}", started.elapsed() / rounds);
    };
    let (wall, column) = joined[50];
    timed("takers of one joined wall", 200, &|| {
        assert_eq!(bodies::takers(&s, wall).len(), 1);
    });
    timed("takers of a wall without a join", 200, &|| {
        assert!(bodies::takers(&s, walls[1]).is_empty());
    });
    timed("resolved body of one joined column", 200, &|| {
        let _ = structural::body(&s, &spatial::get(&s, column).unwrap());
    });
    timed(
        "the pieces of one joined wall, layers of the storey known",
        50,
        &|| {
            let object = spatial::get(&s, wall).unwrap();
            let _ = archbuilder_model::cleanup::wall_pieces_whole(&s, &object);
        },
    );
    timed("the list of joins, cuts and overlaps", 5, &|| {
        let _ = bodies::overlaps(&s);
    });
    // A join made or undone: the command, with its rules.
    let started = std::time::Instant::now();
    run(&env, "archbuilder.body.separate", pair(wall, column));
    println!("one separate command: {:?}", started.elapsed());
}
