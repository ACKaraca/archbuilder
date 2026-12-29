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

// The findings of the review of joins and cuts follow: each test fails without its fix.

fn wall_of(env: &Env, start: [f64; 2], end: [f64; 2], thickness: f64) -> ObjectId {
    id(&run(
        env,
        "archbuilder.wall.create",
        json!({"start": start, "end": end, "thickness": thickness, "height": 3.0}),
    )["wall"])
}

fn column_at(env: &Env, at: [f64; 2]) -> ObjectId {
    id(&run(
        env,
        "archbuilder.column.create",
        json!({"at": at, "section": "40x40", "height": 3.0}),
    )["member"])
}

fn code_of(env: &Env, command: &str, params: Json) -> String {
    env.run(command, params).unwrap_err().code().to_owned()
}

fn records(env: &Env) -> (usize, usize) {
    let s = env.snapshot();
    (
        spatial::objects(&s, BODY_JOIN).len(),
        spatial::objects(&s, BODY_CUT).len(),
    )
}

type Line = ([f64; 2], [f64; 2], f64);

#[test]
fn joined_walls_count_the_volume_of_their_union_in_either_order() {
    // Two walls and the volume of their union; `None` when the corners of the storey give it
    // already, so that the join must change nothing.
    let cases: [(&str, Line, Line, Option<f64>); 5] = [
        (
            "a T",
            ([0.0, 0.0], [5.0, 0.0], 0.2),
            ([2.5, 0.0], [2.5, 3.0], 0.3),
            None,
        ),
        (
            "an L",
            ([0.0, 0.0], [5.0, 0.0], 0.2),
            ([5.0, 0.0], [5.0, 3.0], 0.3),
            None,
        ),
        (
            "a crossing",
            ([0.0, 0.0], [5.0, 0.0], 0.3),
            ([2.5, -2.4], [2.5, 2.4], 0.3),
            Some((5.0 * 0.3 + 4.8 * 0.3 - 0.3 * 0.3) * 3.0),
        ),
        (
            "side by side",
            ([0.0, 0.0], [5.0, 0.0], 0.3),
            ([0.0, 0.2], [5.0, 0.2], 0.2),
            Some(0.45 * 5.0 * 3.0),
        ),
        (
            "equal, side by side",
            ([0.0, 0.0], [5.0, 0.0], 0.2),
            ([0.0, 0.1], [5.0, 0.1], 0.2),
            Some(0.3 * 5.0 * 3.0),
        ),
    ];
    for (name, a, b, union) in cases {
        for swapped in [false, true] {
            let env = Env::new();
            let first = wall_of(&env, a.0, a.1, a.2);
            let second = wall_of(&env, b.0, b.1, b.2);
            let total = || common::volume(&env, first) + common::volume(&env, second);
            let before = total();
            let named = if swapped {
                pair(second, first)
            } else {
                pair(first, second)
            };
            run(&env, "archbuilder.body.join", named);
            let after = total();
            let expected = union.unwrap_or(before);
            assert!(
                (after - expected).abs() < 1e-6,
                "{name}, swapped {swapped}: {after} for {expected}, {before} before"
            );
        }
    }
}

#[test]
fn a_pair_has_one_relation_and_a_ring_of_takers_is_refused() {
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    let total = |env: &Env| common::volume(env, wall) + column_volume(env, column);
    run(&env, "archbuilder.body.join", pair(wall, column));
    close(total(&env), 3.24);
    // A cut replaces the join of its pair, and a cut the other way replaces the cut.
    run(&env, "archbuilder.body.cut", pair(wall, column));
    assert_eq!(records(&env), (0, 1));
    close(total(&env), 3.24);
    run(&env, "archbuilder.body.cut", pair(column, wall));
    assert_eq!(records(&env), (0, 1));
    close(common::volume(&env, wall), 3.0);
    close(total(&env), 3.24);
    // A join replaces the cut.
    run(&env, "archbuilder.body.join", pair(column, wall));
    assert_eq!(records(&env), (1, 0));
    close(common::volume(&env, wall), 2.76);
    // A second column that overlaps the wall and the first: three joins without a ring count
    // the union of the three.
    let other = column_at(&env, [2.8, 0.0]);
    run(&env, "archbuilder.body.join", pair(column, other));
    run(&env, "archbuilder.body.join", pair(other, wall));
    let all = |env: &Env| total(env) + column_volume(env, other);
    // The wall 5 x 0.2, the first column outside the wall, the second outside both.
    let union = (1.0 + 0.08 + 0.06) * 3.0;
    close(all(&env), union);
    // The wall through the first column would close a ring: wall, first, second, wall.
    let before = env.dump();
    assert_eq!(
        code_of(&env, "archbuilder.body.swap_priority", pair(wall, column)),
        "ab.cmd.body_ring"
    );
    assert_eq!(env.dump(), before);
    close(all(&env), union);
}

#[test]
fn a_join_or_cut_that_would_have_no_effect_is_refused_with_the_reason() {
    let env = Env::new();
    let wall = wall_of(&env, [0.0, 0.0], [5.0, 0.0], 0.2);
    // A turned beam on an arc cannot give way: not to a cut, and not to a wall that runs through it.
    let beam = id(&run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [2.5, -2.0], "end": [2.5, 2.0], "section": "30x50",
               "rotation": "30 deg"}),
    )["member"]);
    run(
        &env,
        "archbuilder.beam.bend",
        json!({"beams": [beam], "rise": 0.5}),
    );
    let before = env.dump();
    assert_eq!(
        code_of(&env, "archbuilder.body.cut", pair(beam, wall)),
        "ab.cmd.body_fixed"
    );
    run(&env, "archbuilder.body.join", pair(beam, wall));
    assert_eq!(
        code_of(&env, "archbuilder.body.swap_priority", pair(beam, wall)),
        "ab.cmd.body_fixed"
    );
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
    // A leaning wall gives nothing either: a join with a column is refused, and one made before
    // the wall leaned sleeps, with the overlap listed again.
    let column = column_at(&env, [1.0, 0.0]);
    run(&env, "archbuilder.body.join", pair(wall, column));
    close(common::volume(&env, wall), 3.0 - 0.24);
    run(
        &env,
        "archbuilder.wall.set_lean",
        json!({"walls": [wall], "degrees": 5.0}),
    );
    let listed = run(&env, "archbuilder.body.list", json!({}));
    assert_eq!(listed["joins"][0]["state"], "inactive", "{listed}");
    let again = listed["overlaps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| id(&o["bodies"][0]) == wall && id(&o["bodies"][1]) == column);
    assert!(again, "{listed}");
    run(&env, "archbuilder.body.separate", pair(wall, column));
    assert_eq!(
        code_of(&env, "archbuilder.body.join", pair(wall, column)),
        "ab.cmd.body_fixed"
    );
}

#[test]
fn a_door_and_a_slab_hole_are_no_part_of_the_bodies_that_meet() {
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    run(
        &env,
        "archbuilder.door.place",
        json!({"wall": wall, "distance": 2.5, "width": 1.0, "height": 2.1}),
    );
    // The column stands in the door: the two share only what is above it.
    let net = 3.0 - 1.0 * 2.1 * 0.2;
    close(common::volume(&env, wall), net);
    let listed = run(&env, "archbuilder.body.list", json!({}));
    close(listed["overlaps"][0]["volume"].as_f64().unwrap(), 0.072);
    run(&env, "archbuilder.body.join", pair(wall, column));
    close(common::volume(&env, wall), net - 0.072);
    close(column_volume(&env, column), 0.48);
    run(&env, "archbuilder.body.swap_priority", pair(wall, column));
    close(common::volume(&env, wall), net);
    close(column_volume(&env, column), 0.48 - 0.072);
    // A column in the hole of a slab that runs through it loses nothing.
    let env = Env::new();
    let column = column_at(&env, [5.0, 3.0]);
    let floor = id(&run(
        &env,
        "archbuilder.floor.create",
        json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]],
            "holes": [[[4.0, 2.0], [6.0, 2.0], [6.0, 4.0], [4.0, 4.0]]],
        }),
    )["floor"]);
    run(&env, "archbuilder.body.join", pair(floor, column));
    close(column_volume(&env, column), 0.48);
}

#[test]
fn split_merge_copy_and_paste_keep_joins_and_cuts() {
    let env = Env::new();
    let wall = wall_of(&env, [0.0, 0.0], [5.0, 0.0], 0.2);
    let column = column_at(&env, [4.0, 0.0]);
    run(&env, "archbuilder.body.join", pair(wall, column));
    close(common::volume(&env, wall), 2.76);
    // Split at x = 2: the piece with the column still gives way to it.
    let split = run(&env, "archbuilder.wall.split", json!({"at": [2.0, 0.0]}));
    let second = id(&split["created"][0]);
    close(
        common::volume(&env, wall) + common::volume(&env, second),
        2.76,
    );
    assert_eq!(records(&env), (2, 0));
    // Merged again, one join is left and the wall is as before the split.
    run(
        &env,
        "archbuilder.wall.merge",
        json!({"first": [1.0, 0.0], "other": [3.0, 0.0]}),
    );
    assert_eq!(records(&env), (1, 0));
    let merged = common::walls(&env)[0].id;
    close(common::volume(&env, merged), 2.76);
    // The join was the second piece's: merged the other way round it is kept too.
    run(&env, "archbuilder.wall.split", json!({"at": [2.0, 0.0]}));
    run(
        &env,
        "archbuilder.wall.merge",
        json!({"first": [3.0, 0.0], "other": [1.0, 0.0]}),
    );
    assert_eq!(records(&env), (1, 0));
    let merged = common::walls(&env)[0].id;
    close(common::volume(&env, merged), 2.76);
    // A cut is carried the same way.
    run(&env, "archbuilder.body.cut", pair(merged, column));
    // Pasted, the copies are joined as the originals are.
    let pasted = run(
        &env,
        "archbuilder.clipboard.paste",
        json!({"objects": [merged, column], "displacement": [0.0, 10.0]}),
    );
    assert_eq!(records(&env), (0, 2));
    let copies: Vec<ObjectId> = pasted["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(id)
        .collect();
    let s = env.snapshot();
    let copy = copies
        .iter()
        .find(|c| spatial::type_of(&s, **c).as_deref() == Some("archbuilder.wall"))
        .unwrap();
    close(common::volume(&env, *copy), 2.76);
}

#[test]
fn a_wall_that_a_join_leaves_nothing_of_counts_nothing() {
    let env = Env::new();
    // A short wall wholly inside a column that runs through it.
    let wall = wall_of(&env, [0.05, 0.0], [0.35, 0.0], 0.2);
    let column = column_at(&env, [0.2, 0.0]);
    run(&env, "archbuilder.body.join", pair(wall, column));
    let s = env.snapshot();
    let object = spatial::get(&s, wall).unwrap();
    let pieces = archbuilder_model::cleanup::wall_pieces(&s, &object)
        .unwrap()
        .unwrap();
    assert!(pieces.is_empty());
    let q = archbuilder_model::quantity::of(&s, &object).unwrap();
    close(q.net_volume.unwrap(), 0.0);
    close(q.gross_volume.unwrap(), 0.0);
    close(column_volume(&env, column), 0.48);
}

#[test]
fn more_records_of_one_pair_count_once() {
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    run(&env, "archbuilder.body.join", pair(wall, column));
    // Content that names the pair twice, the second time with the other body through.
    let mut content =
        archbuilder_commands::clip::capture(&env.snapshot(), &[wall, column]).unwrap();
    let bonds = content["bonds"].as_array_mut().unwrap();
    assert_eq!(bonds.len(), 1);
    let mut again = bonds[0].clone();
    again["through"] = json!(2);
    (again["first"], again["second"]) = (bonds[0]["second"].clone(), bonds[0]["first"].clone());
    bonds.push(again);
    let storey = spatial::get(&env.snapshot(), wall).unwrap().header.owner;
    let pasted = run(
        &env,
        "archbuilder.clipboard.paste",
        json!({"content": content, "displacement": [0.0, 10.0], "storey": storey}),
    );
    // Both records are kept, and only the first counts.
    assert_eq!(records(&env), (3, 0));
    let s = env.snapshot();
    assert_eq!(bodies::joins(&s).len(), 2);
    let copies: Vec<ObjectId> = pasted["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(id)
        .collect();
    let is_wall = |c: &&ObjectId| spatial::type_of(&s, **c).as_deref() == Some("archbuilder.wall");
    let copy = *copies.iter().find(is_wall).unwrap();
    let other = *copies.iter().find(|c| !is_wall(c)).unwrap();
    close(common::volume(&env, copy), 2.76);
    close(column_volume(&env, other), 0.48);
}

#[test]
fn a_wall_under_a_roof_gives_way_to_the_column_it_is_joined_to() {
    let env = Env::new();
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    let walls: Vec<ObjectId> = (0..4)
        .map(|k| wall_of(&env, c[k], c[(k + 1) % 4], 0.2))
        .collect();
    run(
        &env,
        "archbuilder.roof.create",
        json!({"picks": [[5.0, 3.0]], "slope": 30.0_f64.to_radians()}),
    );
    run(
        &env,
        "archbuilder.wall.attach_top",
        json!({"walls": [walls[2]]}),
    );
    let column = column_at(&env, [5.0, 6.0]);
    let before = common::volume(&env, walls[2]);
    run(&env, "archbuilder.body.join", pair(walls[2], column));
    let after = common::volume(&env, walls[2]);
    // The column's plan in the wall, 0.4 by 0.2, over the height of the wall there.
    let taken = before - after;
    assert!((0.24..=0.25).contains(&taken), "{taken} of {before}");
    let listed = run(&env, "archbuilder.body.list", json!({}));
    assert_eq!(listed["joins"][0]["state"], "joined");
    assert!(
        listed["overlaps"].as_array().unwrap().is_empty(),
        "{listed}"
    );
}

#[test]
fn the_elements_a_group_generates_are_joined_as_its_members_are() {
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    run(&env, "archbuilder.body.join", pair(wall, column));
    let group = run(
        &env,
        "archbuilder.group.create",
        json!({"ids": [wall, column]}),
    );
    let walls_of = |env: &Env| -> Vec<f64> {
        common::walls(env)
            .iter()
            .map(|w| common::volume(env, w.id))
            .collect()
    };
    // The elements stay as they are; an instance placed generates a wall that gives way to its
    // column as the member does, and so does a second one.
    assert_eq!(walls_of(&env).len(), 1, "{group}");
    close(walls_of(&env)[0], 2.76);
    let storey = common::walls(&env)[0].header.owner;
    for (count, y) in [(2, 10.0), (3, 20.0)] {
        run(
            &env,
            "archbuilder.group.place",
            json!({"group": group["group"], "storey": storey, "origin": [0.0, y]}),
        );
        let volumes = walls_of(&env);
        assert_eq!(volumes.len(), count);
        for volume in volumes {
            close(volume, 2.76);
        }
    }
    // The records of the definition and of the instances are not listed twice.
    let listed = run(&env, "archbuilder.body.list", json!({}));
    assert_eq!(listed["joins"].as_array().unwrap().len(), 3, "{listed}");
    assert!(
        listed["overlaps"].as_array().unwrap().is_empty(),
        "{listed}"
    );
    // Undone and redone, the generated joins are as they were.
    let before = env.dump();
    env.document.undo().wait().unwrap();
    env.document.redo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
#[ignore = "a measurement"]
#[allow(clippy::print_stdout, reason = "a measurement")]
fn the_cost_of_the_plan_of_a_storey_with_200_joins() {
    // A 22 by 22 grid of rooms in wall pieces of one meter (1012 walls) and 200 columns, each in
    // the middle of a wall. Run in release:
    // `cargo test --release -p archbuilder-commands --test bodies -- --ignored --nocapture`.
    let env = Env::new();
    let mut walls = Vec::new();
    for i in 0..=22 {
        for k in 0..22 {
            let (a, b, c) = (f64::from(k), f64::from(k + 1), f64::from(i));
            for (start, end) in [([a, c], [b, c]), ([c, a], [c, b])] {
                walls.push(wall_of(&env, start, end, 0.2));
            }
        }
    }
    let pairs: Vec<(ObjectId, ObjectId)> = walls
        .iter()
        .step_by(5)
        .take(200)
        .map(|wall| {
            let s = env.snapshot();
            let line = archbuilder_model::wall::Wall::from_values(
                &spatial::get(&s, *wall).unwrap().values,
            )
            .unwrap();
            (*wall, column_at(&env, line.middle()))
        })
        .collect();
    let storey = common::walls(&env)[0].header.owner.unwrap();
    let build = |env: &Env| {
        let s = env.snapshot();
        let view = archbuilder_model::view::of_storey(&s, storey)
            .into_iter()
            .next()
            .unwrap();
        let started = std::time::Instant::now();
        let filter = archbuilder_model::plan::Filter::default();
        archbuilder_model::plan::build(&s, &view, &filter, &arc_base::Cancel::new()).unwrap();
        started.elapsed()
    };
    // The first build of a snapshot derives the layers of the storey; a wall is moved before
    // each so that every build starts from a new snapshot.
    let mut nudge = 0.0;
    let mut timed = |env: &Env| {
        let mut best = std::time::Duration::MAX;
        for _ in 0..5 {
            nudge += 0.001;
            run(
                env,
                "archbuilder.wall.create",
                json!({"start": [30.0 + nudge, 0.0], "end": [30.0 + nudge, 2.0], "height": 3.0}),
            );
            best = best.min(build(env));
        }
        best
    };
    println!("{} walls, {} columns", walls.len(), pairs.len());
    // The columns stand in their walls unjoined: the search for what shares space, on a
    // snapshot that has not been asked yet.
    run(
        &env,
        "archbuilder.wall.create",
        json!({"start": [40.0, 0.0], "end": [40.0, 2.0], "height": 3.0}),
    );
    let started = std::time::Instant::now();
    let found = bodies::marks(&env.snapshot()).len();
    println!(
        "the search for {found} overlaps by their prisms: {:?}",
        started.elapsed()
    );
    let started = std::time::Instant::now();
    let found = bodies::unjoined(&env.snapshot()).len();
    println!("their {found} exact volumes: {:?}", started.elapsed());
    let apart = timed(&env);
    println!("the plan without joins: {apart:?}");
    for (wall, column) in &pairs {
        run(&env, "archbuilder.body.join", pair(*wall, *column));
    }
    let joined = timed(&env);
    println!("the plan with {} joins: {joined:?}", pairs.len());
}

// The findings of the second review of joins and cuts follow.

/// The volumes of the walls of the building, in the order of their identifiers.
fn wall_volumes(env: &Env) -> Vec<f64> {
    let mut volumes: Vec<f64> = common::walls(env)
        .iter()
        .map(|w| common::volume(env, w.id))
        .collect();
    volumes.sort_by(f64::total_cmp);
    volumes
}

fn listed(env: &Env) -> Json {
    run(env, "archbuilder.body.list", json!({}))
}

#[test]
fn an_instance_that_is_separated_keeps_the_joins_of_its_elements() {
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    run(&env, "archbuilder.body.join", pair(wall, column));
    let group = run(
        &env,
        "archbuilder.group.create",
        json!({"ids": [wall, column]}),
    );
    let storey = common::walls(&env)[0].header.owner;
    let placed = run(
        &env,
        "archbuilder.group.place",
        json!({"group": group["group"], "storey": storey, "origin": [0.0, 10.0]}),
    );
    run(
        &env,
        "archbuilder.group.separate",
        json!({"instance": placed["instance"]}),
    );
    // The elements are ordinary now, and the wall still gives way to its column.
    let volumes = wall_volumes(&env);
    assert_eq!(volumes.len(), 2);
    close(volumes[0], 2.76);
    close(volumes[1], 2.76);
    let list = listed(&env);
    assert!(list["overlaps"].as_array().unwrap().is_empty(), "{list}");
    assert_eq!(list["joins"].as_array().unwrap().len(), 2, "{list}");
}

#[test]
fn an_edit_of_a_group_takes_the_joins_of_the_instance_to_every_instance() {
    let env = Env::new();
    // The group is made of a wall and a column that are not joined.
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    let group = run(
        &env,
        "archbuilder.group.create",
        json!({"ids": [wall, column]}),
    );
    let storey = common::walls(&env)[0].header.owner;
    let place = |y: f64, mirror: bool| {
        id(&run(
            &env,
            "archbuilder.group.place",
            json!({"group": group["group"], "storey": storey, "origin": [0.0, y], "mirror": mirror}),
        )["instance"])
    };
    let (first, second, mirrored) = (place(10.0, false), place(20.0, false), place(30.0, true));
    // The elements of an instance, found by where they stand.
    let at = |y: f64| -> (ObjectId, ObjectId) {
        let s = env.snapshot();
        let wall = common::walls(&env)
            .iter()
            .find(|w| {
                archbuilder_model::wall::Wall::from_values(&w.values)
                    .is_some_and(|l| (l.start[1] - y).abs() < 0.5)
            })
            .unwrap()
            .id;
        let column = spatial::objects(&s, "archbuilder.column")
            .iter()
            .find(|c| {
                structural::plain_body(&s, c).is_some_and(|b| (b.outlines[0][0][1] - y).abs() < 0.5)
            })
            .unwrap()
            .id;
        (wall, column)
    };
    for volume in wall_volumes(&env) {
        close(volume, 3.0);
    }
    // Joined in the first instance and taken over: every instance has the join, the elements
    // the group was made of keep what they had.
    let (w, c) = at(10.0);
    run(&env, "archbuilder.body.join", pair(w, c));
    run(&env, "archbuilder.group.edit", json!({"instance": first}));
    let volumes = wall_volumes(&env);
    close(volumes[0], 2.76);
    close(volumes[1], 2.76);
    close(volumes[2], 2.76);
    close(volumes[3], 3.0);
    // The wall runs through in the mirrored instance, taken over: it does in every instance.
    let (w, c) = at(30.0);
    run(&env, "archbuilder.body.swap_priority", pair(w, c));
    run(
        &env,
        "archbuilder.group.edit",
        json!({"instance": mirrored}),
    );
    for volume in wall_volumes(&env) {
        close(volume, 3.0);
    }
    let (_, c) = at(20.0);
    close(column_volume(&env, c), 0.24);
    // Separated in the second instance and taken over: left apart everywhere, listed once each.
    let (w, c) = at(20.0);
    run(&env, "archbuilder.body.separate", pair(w, c));
    run(&env, "archbuilder.group.edit", json!({"instance": second}));
    let (_, c) = at(10.0);
    close(column_volume(&env, c), 0.48);
    let list = listed(&env);
    let states: Vec<&str> = list["joins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| j["state"].as_str().unwrap())
        .collect();
    assert_eq!(states, ["left", "left", "left"], "{list}");
}

#[test]
fn a_partner_that_does_not_stand_in_the_model_takes_no_space() {
    // A column in a design option that is not shown.
    let env = Env::new();
    let wall = wall_of(&env, [0.0, 0.0], [5.0, 0.0], 0.2);
    let set = run(&env, "archbuilder.design_option.create_set", json!({}));
    let other = run(
        &env,
        "archbuilder.design_option.create",
        json!({"set": set["set"]}),
    )["option"]
        .clone();
    run(
        &env,
        "archbuilder.design_option.edit",
        json!({"option": other}),
    );
    let column = column_at(&env, [2.5, 0.0]);
    run(&env, "archbuilder.body.join", pair(wall, column));
    close(common::volume(&env, wall), 2.76);
    run(
        &env,
        "archbuilder.design_option.show",
        json!({"option": set["option"]}),
    );
    close(common::volume(&env, wall), 3.0);
    assert_eq!(listed(&env)["joins"][0]["state"], "inactive");
    run(
        &env,
        "archbuilder.design_option.show",
        json!({"option": other}),
    );
    close(common::volume(&env, wall), 2.76);
    // A column that is demolished in the phase the wall is built in never stands with it.
    let env = Env::new();
    let column = column_at(&env, [2.5, 0.0]);
    run(&env, "archbuilder.phase.create", json!({}));
    let wall = wall_of(&env, [0.0, 0.0], [5.0, 0.0], 0.2);
    run(&env, "archbuilder.body.join", pair(wall, column));
    close(common::volume(&env, wall), 2.76);
    run(
        &env,
        "archbuilder.element.demolish",
        json!({"elements": [column]}),
    );
    close(common::volume(&env, wall), 3.0);
    assert_eq!(listed(&env)["joins"][0]["state"], "inactive");
}

// The findings of the third review of joins and cuts in groups follow.

/// A group of the wall and its column, and three instances of it at y 10, 20 and 30; the
/// elements of the instance at `y` are found by where they stand.
fn three_instances(env: &Env, joined: bool) -> [ObjectId; 3] {
    let (wall, column) = wall_and_column(env, 3.0, 3.0);
    if joined {
        run(env, "archbuilder.body.join", pair(wall, column));
    }
    let group = run(
        env,
        "archbuilder.group.create",
        json!({"ids": [wall, column]}),
    );
    let storey = common::walls(env)[0].header.owner;
    [10.0, 20.0, 30.0].map(|y| {
        id(&run(
            env,
            "archbuilder.group.place",
            json!({"group": group["group"], "storey": storey, "origin": [0.0, y]}),
        )["instance"])
    })
}

fn elements_at(env: &Env, y: f64) -> (ObjectId, Option<ObjectId>) {
    let s = env.snapshot();
    let wall = common::walls(env)
        .iter()
        .find(|w| {
            archbuilder_model::wall::Wall::from_values(&w.values)
                .is_some_and(|l| (l.start[1] - y).abs() < 0.5)
        })
        .unwrap()
        .id;
    let column = spatial::objects(&s, "archbuilder.column")
        .iter()
        .find(|c| {
            structural::plain_body(&s, c).is_some_and(|b| (b.outlines[0][0][1] - y).abs() < 0.5)
        })
        .map(|c| c.id);
    (wall, column)
}

#[test]
fn an_edit_of_an_instance_that_leaves_a_member_out_keeps_the_joins_of_that_member() {
    let env = Env::new();
    let [first, _, _] = three_instances(&env, true);
    let (_, column) = elements_at(&env, 10.0);
    run(
        &env,
        "archbuilder.group.exclude",
        json!({"instance": first, "elements": [column.unwrap()]}),
    );
    run(&env, "archbuilder.group.edit", json!({"instance": first}));
    // The first instance has no column and a whole wall; the others keep their join.
    let (wall, column) = elements_at(&env, 10.0);
    assert!(column.is_none());
    close(common::volume(&env, wall), 3.0);
    for y in [20.0, 30.0] {
        close(common::volume(&env, elements_at(&env, y).0), 2.76);
    }
    let list = listed(&env);
    assert_eq!(list["joins"].as_array().unwrap().len(), 3, "{list}");
}

#[test]
fn a_join_made_by_hand_in_another_instance_refuses_the_edit_of_the_group() {
    let env = Env::new();
    let [_, second, _] = three_instances(&env, false);
    let (wall, column) = elements_at(&env, 10.0);
    run(&env, "archbuilder.body.join", pair(wall, column.unwrap()));
    let before = env.dump();
    // The second instance is edited: the join of the first would vanish without a word.
    let refused = env.run("archbuilder.group.edit", json!({"instance": second}));
    assert_eq!(refused.unwrap_err().code(), "ab.cmd.group_edited");
    assert_eq!(env.dump(), before);
    close(common::volume(&env, wall), 2.76);
}

#[test]
fn a_mirrored_instance_with_a_door_can_be_edited() {
    let env = Env::new();
    let wall = wall_of(&env, [0.0, 0.0], [5.0, 0.0], 0.2);
    run(
        &env,
        "archbuilder.door.place",
        json!({"wall": wall, "distance": 1.5}),
    );
    let group = run(&env, "archbuilder.group.create", json!({"ids": [wall]}));
    let storey = common::walls(&env)[0].header.owner;
    let mirrored = run(
        &env,
        "archbuilder.group.place",
        json!({"group": group["group"], "storey": storey, "origin": [0.0, 10.0], "mirror": true}),
    );
    run(
        &env,
        "archbuilder.group.edit",
        json!({"instance": mirrored["instance"]}),
    );
    assert_eq!(common::walls(&env).len(), 2);
}

#[test]
fn an_instance_whose_wall_was_split_is_not_taken_for_the_group() {
    let env = Env::new();
    let [first, _, _] = three_instances(&env, true);
    run(&env, "archbuilder.wall.split", json!({"at": [2.0, 10.0]}));
    let before = env.dump();
    // The piece split off is no element of the instance: the other instances would be left
    // with the first 2 m of their wall.
    let refused = env.run("archbuilder.group.edit", json!({"instance": first}));
    assert_eq!(refused.unwrap_err().code(), "ab.cmd.group_piece");
    assert_eq!(env.dump(), before);
}

#[test]
fn what_a_command_would_refuse_is_known_before_it_runs() {
    use archbuilder_commands::bodies::refusal;
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    let far = id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [2.5, 5.0], "section": "40x40", "height": 3.0}),
    )["member"]);
    let beam = id(&run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [2.5, -2.0], "end": [2.5, 2.0], "section": "30x50"}),
    )["member"]);
    // Each pair with each command: what the preview of a tool asks is what the command says,
    // and a pair that is said to be possible runs.
    let pairs = [
        (wall, column),
        (column, wall),
        (wall, far),
        (wall, beam),
        (beam, wall),
    ];
    for command in [
        "archbuilder.body.join",
        "archbuilder.body.swap_priority",
        "archbuilder.body.cut",
        "archbuilder.body.remove_cut",
    ] {
        for (first, second) in pairs {
            let said = refusal(&env.snapshot(), command, first, second);
            let before = env.dump();
            let done = env.run(command, pair(first, second));
            assert_eq!(
                said.as_ref().map(arc_base::Error::code),
                done.as_ref().err().map(arc_base::Error::code),
                "{command} {first} {second}"
            );
            // A refused command changes nothing; one that ran is taken back for the next pair.
            if done.is_ok() {
                env.document.undo().wait().unwrap();
            }
            assert_eq!(env.dump(), before, "{command}");
        }
    }
    // A cut of bodies that do not touch is refused and not stored.
    let apart = env.run("archbuilder.body.cut", pair(wall, far));
    assert_eq!(apart.unwrap_err().code(), "ab.cmd.bodies_apart");
    assert!(bodies::cuts(&env.snapshot()).is_empty());
}

#[test]
fn an_overlap_marks_the_quantities_of_both_bodies_and_says_where_it_is() {
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    let far = wall_of(&env, [0.0, 10.0], [5.0, 10.0], 0.2);
    let shared = |id: ObjectId| {
        let s = env.snapshot();
        archbuilder_model::quantity::of(&s, &spatial::get(&s, id).unwrap())
            .unwrap()
            .shared_volume
    };
    // Not joined: nothing is reduced, and both say how much they share.
    close(common::volume(&env, wall), 3.0);
    close(shared(wall).unwrap(), 0.24);
    close(shared(column).unwrap(), 0.24);
    assert_eq!(shared(far), None);
    // The list says where the overlap is, and can be asked for the overlaps of one element: the
    // offer to join or leave stands there when an element is placed into another.
    let list = run(&env, "archbuilder.body.list", json!({}));
    let at = &list["overlaps"][0]["at"];
    close(at[0].as_f64().unwrap(), 2.5);
    close(at[1].as_f64().unwrap(), 0.0);
    let of = |id: ObjectId| {
        run(&env, "archbuilder.body.list", json!({"of": [id]}))["overlaps"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!((of(wall), of(column), of(far)), (1, 1, 0));
    // Left apart: not asked again, and the two still share what they share.
    run(&env, "archbuilder.body.leave", pair(wall, column));
    assert_eq!(of(wall), 0);
    close(shared(wall).unwrap(), 0.24);
    close(common::volume(&env, wall), 3.0);
    // Joined: counted once, and nothing is shared.
    run(&env, "archbuilder.body.join", pair(wall, column));
    assert_eq!(shared(wall), None);
    assert_eq!(shared(column), None);
    close(common::volume(&env, wall), 2.76);
}

// Beams, floors and roofs that give way (the table of section 7).

fn member_volume(env: &Env, member: ObjectId) -> f64 {
    column_volume(env, member)
}

fn floor_of(env: &Env, id: ObjectId) -> archbuilder_model::floor::Derived {
    let s = env.snapshot();
    archbuilder_model::floor::Derived::of(&s, &spatial::get(&s, id).unwrap()).unwrap()
}

#[test]
fn a_level_beam_gives_way_to_a_column_a_deeper_beam_and_a_cutter() {
    let env = Env::new();
    // A beam 30 by 50 over 4 m, and a column 40 by 40 it runs into at its middle.
    let beam = |from: [f64; 2], to: [f64; 2], section: &str| {
        id(&run(
            &env,
            "archbuilder.beam.create",
            json!({"start": from, "end": to, "section": section, "z": 3.0}),
        )["member"])
    };
    let long = beam([0.0, 0.0], [4.0, 0.0], "30x50");
    let column = column_at(&env, [2.0, 0.0]);
    let whole = member_volume(&env, long);
    assert!(whole > 0.5, "{whole}");
    // Column and beam: the column runs through, the beam loses the column's plan over the
    // height the two share.
    let joined = run(&env, "archbuilder.body.join", pair(long, column));
    assert_eq!(joined["through"], json!(column));
    // The column's 0.4 m along the beam, by the beam's section.
    let shared = 0.4 * 0.3 * 0.5;
    close(member_volume(&env, long), whole - shared);
    close(member_volume(&env, column), 0.48);
    // Beam and beam: the deeper one runs through; swapped, the other does.
    let cross = beam([1.0, -1.0], [1.0, 1.0], "30x70");
    let cross_whole = member_volume(&env, cross);
    let joined = run(&env, "archbuilder.body.join", pair(long, cross));
    assert_eq!(joined["through"], json!(cross));
    close(member_volume(&env, cross), cross_whole);
    let after_cross = member_volume(&env, long);
    assert!(after_cross < whole - shared - 0.01, "{after_cross}");
    run(&env, "archbuilder.body.swap_priority", pair(long, cross));
    close(member_volume(&env, long), whole - shared);
    assert!(member_volume(&env, cross) < cross_whole - 0.01);
    // A cut by a wall takes the wall's space from the beam.
    let wall = wall_of(&env, [3.0, -1.0], [3.0, 1.0], 0.2);
    let before = member_volume(&env, long);
    run(&env, "archbuilder.body.cut", pair(long, wall));
    close(member_volume(&env, long), before - 0.2 * 0.3 * 0.5);
    run(&env, "archbuilder.body.remove_cut", pair(long, wall));
    close(member_volume(&env, long), before);
}

#[test]
fn a_floor_gives_way_to_a_column_that_passes_through_it_and_to_no_wall() {
    let env = Env::new();
    let floor = id(&run(
        &env,
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]], "thickness": 0.2}),
    )["floor"]);
    close(floor_of(&env, floor).area(), 60.0);
    // A column from 1 m below the slab to 2 m above it, in its middle.
    let column = id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [5.0, 3.0], "section": "40x40", "height": 3.0, "base_offset": -1.0}),
    )["member"]);
    let whole = member_volume(&env, column);
    // Floor with column: the floor runs through, the column is cut where the slab is.
    let joined = run(&env, "archbuilder.body.join", pair(floor, column));
    assert_eq!(joined["through"], json!(floor));
    close(member_volume(&env, column), whole - 0.4 * 0.4 * 0.2);
    close(floor_of(&env, floor).area(), 60.0);
    // Swapped: the column runs through, and the slab has a hole of its plan, in its area and
    // its volume alike.
    run(&env, "archbuilder.body.swap_priority", pair(floor, column));
    close(member_volume(&env, column), whole);
    let holed = floor_of(&env, floor);
    close(holed.area(), 60.0 - 0.16);
    close(holed.volume(), (60.0 - 0.16) * 0.2);
    assert_eq!(holed.boundary.loops.len(), 2);
    let s = env.snapshot();
    let counted = archbuilder_model::quantity::of(&s, &spatial::get(&s, floor).unwrap()).unwrap();
    close(counted.net_area.unwrap(), 60.0 - 0.16);
    // A cut says the same without a join.
    run(&env, "archbuilder.body.separate", pair(floor, column));
    close(floor_of(&env, floor).area(), 60.0);
    run(&env, "archbuilder.body.cut", pair(floor, column));
    close(floor_of(&env, floor).area(), 60.0 - 0.16);
    env.document.undo().wait().unwrap();
    // A column that stands on the slab does not pass through it, and a wall is no body a slab
    // gives way to: both are refused with the reason, and nothing is stored.
    let standing = column_at(&env, [2.0, 2.0]);
    let wall = wall_of(&env, [1.0, 1.0], [9.0, 1.0], 0.2);
    let before = env.dump();
    assert_eq!(
        code_of(&env, "archbuilder.body.cut", pair(floor, standing)),
        "ab.cmd.body_fixed"
    );
    assert_eq!(
        code_of(&env, "archbuilder.body.cut", pair(floor, wall)),
        "ab.cmd.body_fixed"
    );
    assert_eq!(env.dump(), before);
    // The wall and the slab can be joined, with the slab running through as the table says.
    let joined = run(&env, "archbuilder.body.join", pair(floor, wall));
    assert_eq!(joined["through"], json!(floor));
    assert_eq!(
        code_of(&env, "archbuilder.body.swap_priority", pair(floor, wall)),
        "ab.cmd.body_fixed"
    );
    close(floor_of(&env, floor).area(), 60.0);
}

#[test]
fn a_roof_gives_way_to_a_column_that_passes_through_it() {
    let env = Env::new();
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    for k in 0..4 {
        wall_of(&env, c[k], c[(k + 1) % 4], 0.2);
    }
    let roof = id(&run(
        &env,
        "archbuilder.roof.create",
        json!({"picks": [[5.0, 3.0]], "slope": 30.0_f64.to_radians()}),
    )["roof"]);
    let volume = |env: &Env| {
        let s = env.snapshot();
        archbuilder_model::roof::Derived::of(&s, &spatial::get(&s, roof).unwrap())
            .unwrap()
            .solid()
            .unwrap()
            .volume()
    };
    let whole = volume(&env);
    // A column from the floor up through one slope of the roof.
    let column = id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [5.0, 1.5], "section": "40x40", "height": 8.0}),
    )["member"]);
    let column_whole = member_volume(&env, column);
    // Roof with column: the column runs through, the roof has a hole of its plan.
    let joined = run(&env, "archbuilder.body.join", pair(roof, column));
    assert_eq!(joined["through"], json!(column));
    let holed = volume(&env);
    assert!(
        holed < whole - 0.02 && holed > whole - 0.2,
        "{holed} of {whole}"
    );
    close(member_volume(&env, column), column_whole);
    // A roof takes no space: the pair cannot be swapped.
    assert_eq!(
        code_of(&env, "archbuilder.body.swap_priority", pair(roof, column)),
        "ab.cmd.body_fixed"
    );
    // Separated, the roof is whole again.
    run(&env, "archbuilder.body.separate", pair(roof, column));
    close(volume(&env), whole);
}

#[test]
fn a_sloped_or_turned_beam_gives_and_takes_what_the_bodies_share() {
    let env = Env::new();
    let wall = wall_of(&env, [0.0, 0.0], [5.0, 0.0], 0.2);
    let whole = common::volume(&env, wall);
    // A beam that rises 1 m over 4 m passes the wall: what they share is a leaning block.
    let sloped = id(&run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [2.5, -2.0], "end": [2.5, 2.0], "section": "30x50",
               "start_z": 1.0, "end_z": 2.0}),
    )["member"]);
    let long = member_volume(&env, sloped);
    run(&env, "archbuilder.body.join", pair(sloped, wall));
    // The width by the upright height of the section by the thickness of the wall.
    let shared = 0.3 * (0.5 * 17.0_f64.sqrt() / 4.0) * 0.2;
    close(common::volume(&env, wall), whole - shared);
    close(member_volume(&env, sloped), long);
    // Swapped, the beam gives it, and the two count the same union.
    run(&env, "archbuilder.body.swap_priority", pair(sloped, wall));
    close(common::volume(&env, wall), whole);
    close(member_volume(&env, sloped), long - shared);
    // A level beam turned about its axis gives way to a column.
    let turned = id(&run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [0.0, 5.0], "end": [4.0, 5.0], "section": "30x50",
               "rotation": "30 deg", "cut_back": false}),
    )["member"]);
    let column = column_at(&env, [2.0, 5.0]);
    let before = member_volume(&env, turned) + member_volume(&env, column);
    run(&env, "archbuilder.body.join", pair(turned, column));
    let after = member_volume(&env, turned) + member_volume(&env, column);
    assert!(after < before - 1.0e-3, "{before} {after}");
}

#[test]
fn a_wall_that_rises_through_a_roof_gives_it_the_space_of_its_slab() {
    let env = Env::new();
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    for k in 0..4 {
        wall_of(&env, c[k], c[(k + 1) % 4], 0.2);
    }
    let roof = id(&run(
        &env,
        "archbuilder.roof.create",
        json!({"picks": [[5.0, 3.0]], "slope": 30.0_f64.to_radians()}),
    )["roof"]);
    // A fire wall across the house that stands out above the ridge.
    let fire = id(&run(
        &env,
        "archbuilder.wall.create",
        json!({"start": [5.0, 0.5], "end": [5.0, 5.5], "thickness": 0.2, "height": 8.0}),
    )["wall"]);
    let whole = common::volume(&env, fire);
    let joined = run(&env, "archbuilder.body.join", pair(fire, roof));
    assert_eq!(joined["through"], json!(roof));
    let left = common::volume(&env, fire);
    // The slab over the plan of the wall: its height there, read every 5 cm.
    let s = env.snapshot();
    let surface = archbuilder_model::roof::Derived::of(&s, &spatial::get(&s, roof).unwrap())
        .unwrap()
        .surface;
    let slab: f64 = (0..100)
        .map(|k| {
            let p = [5.0, 0.525 + 0.05 * f64::from(k)];
            (surface.top_at(p).unwrap() - surface.underside(p).unwrap()) * 0.05 * 0.2
        })
        .sum();
    assert!((whole - left - slab).abs() < 0.01, "{whole} {left} {slab}");
    // The wall goes on above the roof.
    let object = spatial::get(&s, fire).unwrap();
    let pieces = archbuilder_model::cleanup::wall_pieces(&s, &object)
        .unwrap()
        .unwrap();
    let ridge = surface.top();
    assert!(
        pieces
            .iter()
            .any(|p| p.solid.bounding_box().max().z > ridge + 0.5)
    );
    // The roof is cut by no wall, and a separated wall is whole again.
    assert_eq!(
        code_of(&env, "archbuilder.body.swap_priority", pair(fire, roof)),
        "ab.cmd.body_fixed"
    );
    run(&env, "archbuilder.body.separate", pair(fire, roof));
    close(common::volume(&env, fire), whole);
}

#[test]
fn only_a_piece_on_the_line_a_wall_lost_refuses_the_edit_of_its_group() {
    let edit = |env: &Env, instance: ObjectId| {
        env.run("archbuilder.group.edit", json!({"instance": instance}))
            .map(|_| ())
            .map_err(|e| e.code().to_owned())
    };
    // The wall of the first instance runs along x at y = 10, 5 m long: its start and its y.
    let placed = |env: &Env| -> (ObjectId, f64, f64) {
        let (wall, _) = elements_at(env, 10.0);
        let s = env.snapshot();
        let line =
            archbuilder_model::wall::Wall::from_values(&spatial::get(&s, wall).unwrap().values)
                .unwrap();
        assert!(
            (line.end[0] - line.start[0] - 5.0).abs() < 1e-9,
            "{:?} {:?}",
            line.start,
            line.end
        );
        (wall, line.start[0], line.start[1])
    };
    let shorten = |env: &Env, to: f64| {
        let (wall, x, y) = placed(env);
        run(
            env,
            "archbuilder.wall.move_end",
            json!({"wall": wall, "end": "end", "to": [x + to, y], "take_corner": false}),
        );
    };
    // Fine: the wall is shortened by 2 m, and a wall of 2 m starts square at its new end.
    let env = Env::new();
    let [first, _, _] = three_instances(&env, false);
    let (_, x, y) = placed(&env);
    shorten(&env, 3.0);
    wall_of(&env, [x + 3.0, y], [x + 3.0, y + 2.0], 0.2);
    assert_eq!(edit(&env, first), Ok(()));
    // Fine: walls of 2 m stand at the corner that was not touched, square and in line.
    let env = Env::new();
    let [first, _, _] = three_instances(&env, false);
    let (_, x, y) = placed(&env);
    shorten(&env, 3.0);
    wall_of(&env, [x, y], [x, y + 2.0], 0.2);
    wall_of(&env, [x - 2.0, y], [x, y], 0.2);
    assert_eq!(edit(&env, first), Ok(()));
    // Fine: another wall, of another thickness, is put into the gap.
    let env = Env::new();
    let [first, _, _] = three_instances(&env, false);
    let (_, x, y) = placed(&env);
    shorten(&env, 3.0);
    wall_of(&env, [x + 3.0, y], [x + 5.0, y], 0.3);
    assert_eq!(edit(&env, first), Ok(()));
    // Refused: split twice. The pieces are 1 m and 2 m, neither as long as what the wall lost.
    let env = Env::new();
    let [first, _, _] = three_instances(&env, false);
    let (_, x, y) = placed(&env);
    run(&env, "archbuilder.wall.split", json!({"at": [x + 2.0, y]}));
    run(&env, "archbuilder.wall.split", json!({"at": [x + 3.0, y]}));
    assert_eq!(edit(&env, first), Err("ab.cmd.group_piece".to_owned()));
    // Refused: split, and then the wall itself shortened.
    let env = Env::new();
    let [first, _, _] = three_instances(&env, false);
    let (wall, x, y) = placed(&env);
    run(&env, "archbuilder.wall.split", json!({"at": [x + 3.0, y]}));
    run(
        &env,
        "archbuilder.wall.move_end",
        json!({"wall": wall, "end": "end", "to": [x + 2.0, y], "take_corner": false}),
    );
    assert_eq!(edit(&env, first), Err("ab.cmd.group_piece".to_owned()));
}

// The findings of the review of unjoined bodies.

#[test]
fn a_column_in_the_middle_of_a_beam_is_an_overlap_and_one_at_its_end_is_not() {
    let env = Env::new();
    let beam = id(&run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [1.0, 0.0], "end": [4.0, 0.0], "section": "30x50", "z": 3.0}),
    )["member"]);
    // A column at the end of the beam: the beam is cut back at it and shares nothing.
    column_at(&env, [4.0, 0.0]);
    assert!(listed(&env)["overlaps"].as_array().unwrap().is_empty());
    // A column the beam runs through shares its 0.4 m of the beam's section.
    let middle = column_at(&env, [2.5, 0.0]);
    let list = listed(&env);
    let overlaps = list["overlaps"].as_array().unwrap();
    assert_eq!(overlaps.len(), 1, "{list}");
    close(overlaps[0]["volume"].as_f64().unwrap(), 0.4 * 0.3 * 0.5);
    let both = overlaps[0]["bodies"].as_array().unwrap();
    assert!(both.contains(&json!(beam)) && both.contains(&json!(middle)));
}

#[test]
fn an_element_never_shares_more_than_it_has_and_a_sliver_is_no_overlap() {
    let shared = |env: &Env, id: ObjectId| {
        let s = env.snapshot();
        archbuilder_model::quantity::of(&s, &spatial::get(&s, id).unwrap())
            .unwrap()
            .shared_volume
    };
    // A column in two walls as thick as it is, one over the other: each pair names the whole
    // column, 0.48 m3, so the pairs together name twice what the column has.
    let env = Env::new();
    wall_of(&env, [0.0, 0.0], [5.0, 0.0], 0.4);
    wall_of(&env, [0.0, 0.1], [5.0, 0.1], 0.4);
    let column = column_at(&env, [2.5, 0.05]);
    let own = column_volume(&env, column);
    close(own, 0.48);
    let listed_sum: f64 = listed(&env)["overlaps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["bodies"].as_array().unwrap().contains(&json!(column)))
        .map(|o| o["volume"].as_f64().unwrap())
        .sum();
    assert!(listed_sum > own, "{listed_sum}");
    close(shared(&env, column).unwrap(), own);
    // A column whose face lies half a millimeter inside a wall shares 0.0006 m3 by its size,
    // and is no overlap: the two share less than 1 mm of depth.
    let env = Env::new();
    let wall = wall_of(&env, [0.0, 0.0], [5.0, 0.0], 0.2);
    column_at(&env, [2.5, 0.2995]);
    assert!(listed(&env)["overlaps"].as_array().unwrap().is_empty());
    assert_eq!(shared(&env, wall), None);
    // Two millimeters inside, it is one.
    column_at(&env, [4.0, 0.298]);
    assert_eq!(listed(&env)["overlaps"].as_array().unwrap().len(), 1);
}

// The findings of the review of bodies that give way.

/// A house of 10 by 6 m with a hip roof of 30 degrees on it, and the volume of the roof.
fn roofed_house(env: &Env) -> ObjectId {
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    for k in 0..4 {
        wall_of(env, c[k], c[(k + 1) % 4], 0.2);
    }
    id(&run(
        env,
        "archbuilder.roof.create",
        json!({"picks": [[5.0, 3.0]], "slope": 30.0_f64.to_radians()}),
    )["roof"])
}

fn roof_volume(env: &Env, roof: ObjectId) -> f64 {
    let s = env.snapshot();
    archbuilder_model::roof::Derived::of(&s, &spatial::get(&s, roof).unwrap())
        .unwrap()
        .solid()
        .unwrap()
        .volume()
}

#[test]
fn a_member_that_does_not_reach_through_a_roof_leaves_no_hole_in_it() {
    let env = Env::new();
    let roof = roofed_house(&env);
    let whole = roof_volume(&env, roof);
    let before = env.dump();
    // A column 3 m high under the ridge ends below the underside of the slab; a beam along
    // the ridge under the slab does not reach it either. Both lie in the box around the roof.
    let column = column_at(&env, [5.0, 3.0]);
    let beam = id(&run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [1.0, 3.0], "end": [9.0, 3.0], "section": "30x50", "z": 3.4}),
    )["member"]);
    for member in [column, beam] {
        assert_eq!(
            code_of(&env, "archbuilder.body.join", pair(roof, member)),
            "ab.cmd.body_fixed"
        );
        assert_eq!(
            code_of(&env, "archbuilder.body.cut", pair(roof, member)),
            "ab.cmd.body_fixed"
        );
    }
    close(roof_volume(&env, roof), whole);
    let _ = before;
    // A column 4.2 m high reaches through the slope 1 m from the eave and is cut out of the
    // roof. Moved under the ridge, where the slab lies higher, it ends below the underside:
    // the cut has no effect any more and the roof is whole, without a word from the record.
    let through = id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [5.0, 1.0], "section": "40x40", "height": 4.2}),
    )["member"]);
    run(&env, "archbuilder.body.cut", pair(roof, through));
    assert!(roof_volume(&env, roof) < whole - 0.02);
    run(
        &env,
        "archbuilder.modify.move",
        json!({"objects": [through], "displacement": [2.0, 2.0]}),
    );
    close(roof_volume(&env, roof), whole);
}

#[test]
fn members_through_a_floor_are_taken_out_one_by_one_and_never_divide_it() {
    let env = Env::new();
    let floor = id(&run(
        &env,
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]], "thickness": 0.2}),
    )["floor"]);
    // Four beams 30 by 50 around the bay from (2, 1.5) to (8, 4.5), through the slab.
    let beam = |from: [f64; 2], to: [f64; 2]| {
        id(&run(
            &env,
            "archbuilder.beam.create",
            json!({"start": from, "end": to, "section": "30x50", "z": 0.1}),
        )["member"])
    };
    let ring = [
        beam([2.0, 1.5], [8.0, 1.5]),
        beam([8.0, 1.5], [8.0, 4.5]),
        beam([8.0, 4.5], [2.0, 4.5]),
        beam([2.0, 4.5], [2.0, 1.5]),
    ];
    let area = |env: &Env| floor_of(env, floor).area();
    // Three of them leave the slab one piece: each takes its own plan and no more, so the bay
    // between them stays slab.
    let mut taken = 0.0;
    for member in &ring[..3] {
        let before = area(&env);
        run(&env, "archbuilder.body.cut", pair(floor, *member));
        let lost = before - area(&env);
        assert!(lost > 0.5 && lost < 2.0, "{lost}");
        taken += lost;
    }
    close(area(&env), 60.0 - taken);
    assert!(area(&env) > 54.0, "{}", area(&env));
    // The fourth would close the ring and leave the bay as a piece of its own: refused with
    // the reason, nothing stored.
    let before = env.dump();
    assert_eq!(
        code_of(&env, "archbuilder.body.cut", pair(floor, ring[3])),
        "ab.cmd.body_divides"
    );
    assert_eq!(env.dump(), before);
    // A beam from edge to edge divides the slab by itself: known before anything is written.
    let across = beam([5.0, -1.0], [5.0, 7.0]);
    assert_eq!(
        code_of(&env, "archbuilder.body.cut", pair(floor, across)),
        "ab.cmd.body_fixed"
    );
    assert!(floor_of(&env, floor).unpassed.is_empty());
}

#[test]
fn a_floor_has_a_hole_for_each_of_eighty_columns() {
    let env = Env::new();
    let floor = id(&run(
        &env,
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]], "thickness": 0.2}),
    )["floor"]);
    for k in 0..80 {
        let at = [2.0 + 4.0 * f64::from(k % 10), 2.0 + 4.5 * f64::from(k / 10)];
        let column = id(&run(
            &env,
            "archbuilder.column.create",
            json!({"at": at, "section": "40x40", "height": 3.0, "base_offset": -1.0}),
        )["member"]);
        run(&env, "archbuilder.body.cut", pair(floor, column));
    }
    let derived = floor_of(&env, floor);
    assert_eq!(derived.boundary.loops.len(), 81);
    close(derived.area(), 1600.0 - 80.0 * 0.16);
}

#[test]
fn a_column_that_stands_wholly_in_a_door_shares_nothing_with_the_wall() {
    let env = Env::new();
    let wall = wall_of(&env, [0.0, 0.0], [5.0, 0.0], 0.2);
    run(
        &env,
        "archbuilder.door.place",
        json!({"wall": wall, "distance": 2.5, "width": 1.0, "height": 2.1}),
    );
    // A column 2 m high in the door, which is 2.1 m high: by the prisms around the two it
    // would be an overlap; the opening holds it, so nothing is marked or hatched.
    let low = id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [2.5, 0.0], "section": "40x40", "height": 2.0}),
    )["member"]);
    let s = env.snapshot();
    assert!(bodies::marks(&s).is_empty());
    assert!(bodies::unjoined(&s).is_empty());
    let _ = low;
    // A column 3 m high in the same door shares what is above the door, and is marked.
    let tall = column_at(&env, [2.3, 0.0]);
    let with_wall: Vec<ObjectId> = bodies::marks(&env.snapshot())
        .iter()
        .filter_map(|o| o.partner(wall))
        .collect();
    assert_eq!(with_wall, [tall]);
}

#[test]
fn a_slab_with_many_members_through_it_does_not_block_what_is_done_beside_it() {
    let env = Env::new();
    let floor = id(&run(
        &env,
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]], "thickness": 0.2}),
    )["floor"]);
    let through = |at: [f64; 2]| {
        let column = id(&run(
            &env,
            "archbuilder.column.create",
            json!({"at": at, "section": "40x40", "height": 3.0, "base_offset": -1.0}),
        )["member"]);
        run(&env, "archbuilder.body.cut", pair(floor, column));
        column
    };
    // 64 columns through the slab: more loops than a drawn boundary may have. The slab is
    // judged by what was drawn, so a wall elsewhere, a move of the slab and a change of its
    // boundary all go through.
    for k in 0..64 {
        through([2.0 + 4.0 * f64::from(k % 8), 2.0 + 4.5 * f64::from(k / 8)]);
    }
    assert_eq!(floor_of(&env, floor).boundary.loops.len(), 65);
    wall_of(&env, [50.0, 0.0], [55.0, 0.0], 0.2);
    run(
        &env,
        "archbuilder.modify.move",
        json!({"objects": [floor], "displacement": [0.1, 0.0]}),
    );
    run(
        &env,
        "archbuilder.floor.add_hole",
        json!({"floor": floor, "points": [[36.0, 36.0], [38.0, 36.0], [38.0, 38.0], [36.0, 38.0]]}),
    );
    let outline = [[0.1, 0.0], [40.1, 0.0], [40.1, 41.0], [0.1, 41.0]];
    let vertices: Vec<Json> = outline
        .iter()
        .map(|p| json!({"loop_index": 0, "point": p}))
        .collect();
    run(
        &env,
        "archbuilder.floor.edit_boundary",
        json!({"floor": floor, "vertices": vertices}),
    );
    // Two columns that touch corner to corner, and one whose face lies half a millimeter
    // inside the edge of the slab: derived holes that a drawn boundary would not be allowed.
    let env = Env::new();
    let floor = id(&run(
        &env,
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]], "thickness": 0.2}),
    )["floor"]);
    let through = |at: [f64; 2]| {
        let column = id(&run(
            &env,
            "archbuilder.column.create",
            json!({"at": at, "section": "40x40", "height": 3.0, "base_offset": -1.0}),
        )["member"]);
        run(&env, "archbuilder.body.cut", pair(floor, column));
    };
    through([3.0, 3.0]);
    through([3.4, 3.4]);
    through([0.2005, 1.0]);
    close(floor_of(&env, floor).area(), 60.0 - 3.0 * 0.16);
    wall_of(&env, [20.0, 0.0], [25.0, 0.0], 0.2);
}

#[test]
fn a_beam_must_reach_through_the_roof_along_its_whole_way_under_it() {
    let env = Env::new();
    let roof = roofed_house(&env);
    let whole = roof_volume(&env, roof);
    let beam = |from: [f64; 2], to: [f64; 2], section: &str, z: f64| {
        id(&run(
            &env,
            "archbuilder.beam.create",
            json!({"start": from, "end": to, "section": section, "z": z}),
        )["member"])
    };
    // A beam across the house under the ridge, its top at 3.5 m: at the eaves it reaches
    // through the slab, 1.2 m below the ridge it does not. Refused, the roof stays whole.
    let low = beam([5.0, 0.0], [5.0, 6.0], "30x50", 3.5);
    assert_eq!(
        code_of(&env, "archbuilder.body.cut", pair(roof, low)),
        "ab.cmd.body_fixed"
    );
    assert_eq!(
        code_of(&env, "archbuilder.body.join", pair(roof, low)),
        "ab.cmd.body_fixed"
    );
    close(roof_volume(&env, roof), whole);
    // A beam 4 m deep that reaches through the whole roof and sticks out past both eaves: what
    // lies under the roof counts, and it is cut out.
    let deep = beam([2.0, -2.0], [2.0, 8.0], "300x4000", 6.0);
    run(&env, "archbuilder.body.cut", pair(roof, deep));
    assert!(
        roof_volume(&env, roof) < whole - 0.3,
        "{}",
        roof_volume(&env, roof)
    );
}

#[test]
fn a_member_moved_to_divide_a_floor_has_no_effect_and_blocks_no_other() {
    let env = Env::new();
    let floor = id(&run(
        &env,
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]], "thickness": 0.2}),
    )["floor"]);
    let beam = |from: [f64; 2], to: [f64; 2]| {
        id(&run(
            &env,
            "archbuilder.beam.create",
            json!({"start": from, "end": to, "section": "30x50", "z": 0.1}),
        )["member"])
    };
    // Three beams of a ring, and the fourth 1 m aside, where it divides nothing: all four cut.
    let ring = [
        beam([2.0, 1.5], [8.0, 1.5]),
        beam([8.0, 1.5], [8.0, 4.5]),
        beam([8.0, 4.5], [2.0, 4.5]),
    ];
    let fourth = beam([1.0, 4.5], [1.0, 1.5]);
    for member in ring.iter().chain([&fourth]) {
        run(&env, "archbuilder.body.cut", pair(floor, *member));
    }
    let before = floor_of(&env, floor).area();
    // The fourth moved to close the ring: its cut has no effect now. The slab keeps the plan
    // of the fourth (no beam is taken out twice, none removes the bay), the cut is listed as
    // inactive and the pair is an overlap again.
    run(
        &env,
        "archbuilder.modify.move",
        json!({"objects": [fourth], "displacement": [1.0, 0.0]}),
    );
    let derived = floor_of(&env, floor);
    assert_eq!(derived.unpassed, [fourth]);
    assert!(derived.area() > before, "{} {before}", derived.area());
    let list = listed(&env);
    let cut = list["cuts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["bodies"][1] == json!(fourth))
        .unwrap()
        .clone();
    assert_eq!(cut["active"], false, "{list}");
    assert!(
        list["overlaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["bodies"].as_array().unwrap().contains(&json!(fourth))),
        "{list}"
    );
    // A column elsewhere in the slab is cut as ever: the beam without effect blocks no other.
    let column = id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [9.0, 0.8], "section": "40x40", "height": 3.0, "base_offset": -1.0}),
    )["member"]);
    let with_beam = floor_of(&env, floor).area();
    run(&env, "archbuilder.body.cut", pair(floor, column));
    close(floor_of(&env, floor).area(), with_beam - 0.16);
}

#[test]
fn a_column_that_stands_wholly_in_a_door_of_a_curved_wall_shares_nothing_with_it() {
    let env = Env::new();
    // A quarter circle of radius 5 about the origin, and a door in its middle.
    let wall = common::arc(&env);
    let quarter = std::f64::consts::FRAC_PI_2 * 5.0;
    run(
        &env,
        "archbuilder.door.place",
        json!({"wall": wall, "distance": quarter / 2.0, "width": 1.2, "height": 2.1}),
    );
    // A column 2 m high where the door is, on the arc at 45 degrees.
    let at = 5.0 * std::f64::consts::FRAC_PI_4.cos();
    id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [at, at], "section": "30x30", "height": 2.0}),
    )["member"]);
    assert!(bodies::marks(&env.snapshot()).is_empty());
}

#[test]
fn the_member_that_closes_a_ring_is_refused_whatever_the_order_of_the_records() {
    // The members are taken out of a floor in the order of their records, cuts before joins,
    // and the records are in the order of their identifiers, which every command makes anew:
    // the one that cannot be taken out may be another than the member of the command. Eight
    // documents whose records get other identifiers each, with cuts alone, and with joins in
    // which the beam runs through and a cut at the end.
    for trial in 0..16_u64 {
        let env = Env::new();
        let seeded = |command: &str, params: Json, seed: u64| {
            let invocation = arc_command::Invocation {
                seed,
                ..arc_command::Invocation::new(command, params)
            };
            arc_command::Invoker::new(&env.registry).invoke(&env.document, &env.session, invocation)
        };
        let floor = id(&run(
            &env,
            "archbuilder.floor.create",
            json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]], "thickness": 0.2}),
        )["floor"]);
        let c = [[2.0, 1.5], [8.0, 1.5], [8.0, 4.5], [2.0, 4.5]];
        let ring: Vec<ObjectId> = (0..4)
            .map(|k| {
                id(&run(
                    &env,
                    "archbuilder.beam.create",
                    json!({"start": c[k], "end": c[(k + 1) % 4], "section": "30x50", "z": 0.1}),
                )["member"])
            })
            .collect();
        let joins = trial >= 8;
        for (k, member) in (0_u64..).zip(&ring[..3]) {
            let seed = 1000 * (trial + 1) + 17 * k * (trial + 3);
            if joins {
                seeded("archbuilder.body.join", pair(floor, *member), seed).unwrap();
                seeded(
                    "archbuilder.body.swap_priority",
                    pair(floor, *member),
                    seed + 1,
                )
                .unwrap();
            } else {
                seeded("archbuilder.body.cut", pair(floor, *member), seed).unwrap();
            }
        }
        let before = floor_of(&env, floor);
        assert!(before.area() < 59.9, "trial {trial}");
        let refused = seeded(
            "archbuilder.body.cut",
            pair(floor, ring[3]),
            5 + trial * 7919,
        )
        .map(|_| ())
        .unwrap_err();
        assert_eq!(refused.code(), "ab.cmd.body_divides", "trial {trial}");
        let after = floor_of(&env, floor);
        assert!(after.unpassed.is_empty(), "trial {trial}");
        close(after.area(), before.area());
    }
}

#[test]
fn a_member_just_below_the_ridge_or_the_tip_of_a_roof_does_not_pass_through_it() {
    let top_at = |env: &Env, roof: ObjectId, p: [f64; 2]| {
        let s = env.snapshot();
        archbuilder_model::roof::Derived::of(&s, &spatial::get(&s, roof).unwrap())
            .unwrap()
            .surface
            .top_at(p)
            .unwrap()
    };
    // A deep beam across the house that ends 20 mm below the top of the ridge, with its ends
    // so that no point read every 0.1 m along its sides falls on the ridge.
    let env = Env::new();
    let roof = roofed_house(&env);
    let whole = roof_volume(&env, roof);
    let ridge = top_at(&env, roof, [5.0, 3.0]);
    let beam = id(&run(
        &env,
        "archbuilder.beam.create",
        json!({"start": [5.0, 0.05], "end": [5.0, 5.95], "section": "300x3000", "z": ridge - 0.02}),
    )["member"]);
    assert_eq!(
        code_of(&env, "archbuilder.body.cut", pair(roof, beam)),
        "ab.cmd.body_fixed"
    );
    close(roof_volume(&env, roof), whole);
    // A column 2 m wide under the tip of a pyramid that ends 50 mm below the tip: every point
    // of its sides is above the roof, its middle is not.
    let env = Env::new();
    let c = [[0.0, 0.0], [6.0, 0.0], [6.0, 6.0], [0.0, 6.0]];
    for k in 0..4 {
        wall_of(&env, c[k], c[(k + 1) % 4], 0.2);
    }
    let roof = id(&run(
        &env,
        "archbuilder.roof.create",
        json!({"picks": [[3.0, 3.0]], "slope": 30.0_f64.to_radians()}),
    )["roof"]);
    let whole = roof_volume(&env, roof);
    let tip = top_at(&env, roof, [3.0, 3.0]);
    let column = id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [3.0, 3.0], "section": "2000x2000", "height": tip - 0.05}),
    )["member"]);
    assert_eq!(
        code_of(&env, "archbuilder.body.cut", pair(roof, column)),
        "ab.cmd.body_fixed"
    );
    close(roof_volume(&env, roof), whole);
}

#[test]
fn what_bodies_share_is_found_again_when_one_of_them_changes() {
    // What a pair shares, and the pieces of a wall under the column in front of it, are kept
    // from one revision to the next: a kept answer must go when one of the two bodies does.
    let env = Env::new();
    let (wall, column) = wall_and_column(&env, 3.0, 3.0);
    let shared = |env: &Env| {
        let listed = run(env, "archbuilder.body.list", json!({}));
        listed["overlaps"][0]["volume"].as_f64().unwrap()
    };
    // The wall as a plan draws it under the column that is not joined to it.
    let under = |env: &Env| -> f64 {
        let s = env.snapshot();
        let object = spatial::get(&s, wall).unwrap();
        let over = bodies::in_front(&s, &object);
        archbuilder_model::cleanup::wall_pieces_under(&s, &object, &over)
            .unwrap()
            .unwrap()
            .iter()
            .map(|piece| piece.solid.volume())
            .sum()
    };
    let moved = |by: f64| {
        run(
            &env,
            "archbuilder.modify.move",
            json!({"objects": [column], "displacement": [0.0, by]}),
        );
    };
    for _ in 0..2 {
        close(shared(&env), 0.24);
        close(under(&env), 3.0 - 0.24);
        // Half of the column's depth out of the wall: half of the shared space.
        moved(0.2);
        close(shared(&env), 0.12);
        close(under(&env), 3.0 - 0.12);
        moved(-0.2);
    }
    // An element elsewhere changes neither answer.
    wall_of(&env, [0.0, 9.0], [5.0, 9.0], 0.2);
    close(shared(&env), 0.24);
    close(under(&env), 3.0 - 0.24);
}
