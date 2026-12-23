//! Wall corner arrangements (`archbuilder.wall.corner`, `archbuilder_model::corner`). The test
//! named `a22_…` is the acceptance scenario of `docs/product/editing-behavior.md`, section 10.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::corner::{self, Kind};
use archbuilder_model::spatial;
use archbuilder_model::wall::{JoinStyle, Wall};
use common::Env;
use serde_json::{Value as Json, json};

fn wall_at(env: &Env, a: [f64; 2], b: [f64; 2], thickness: f64) -> ObjectId {
    env.run(
        "archbuilder.wall.create",
        json!({"start": a, "end": b, "thickness": thickness}),
    )
    .unwrap()
    .value["wall"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

fn wall(env: &Env, id: ObjectId) -> Wall {
    let s = env.snapshot();
    Wall::from_values(&spatial::get(&s, id).unwrap().values).unwrap()
}

fn storey(env: &Env, id: ObjectId) -> ObjectId {
    spatial::get(&env.snapshot(), id)
        .unwrap()
        .header
        .owner
        .unwrap()
}

fn corner(env: &Env, at: [f64; 2]) -> Json {
    env.run("archbuilder.wall.corner_list", json!({"at": at}))
        .unwrap()
        .value
}

fn step(env: &Env, at: [f64; 2], by: i64) -> Json {
    env.run("archbuilder.wall.corner", json!({"at": at, "step": by}))
        .unwrap()
        .value
}

#[test]
fn a22_three_walls_at_a_node_step_through_a_finite_list_without_repeats() {
    let env = Env::new();
    // Three walls meeting at (0, 0), at angles that make no straight run.
    let walls = [
        wall_at(&env, [0.0, 0.0], [5.0, 0.0], 0.2),
        wall_at(&env, [0.0, 0.0], [-3.0, 4.0], 0.2),
        wall_at(&env, [0.0, 0.0], [-3.0, -4.0], 0.3),
    ];
    let far: Vec<JoinStyle> = walls.iter().map(|w| wall(&env, *w).end_join).collect();
    let listed = corner(&env, [0.1, 0.05]);
    assert_eq!(listed["at"], json!([0.0, 0.0]));
    assert_eq!(listed["walls"].as_array().unwrap().len(), 3);
    let count = listed["arrangements"].as_array().unwrap().len();
    // The join of all, the join without each wall, and no join; the present one is the first.
    assert_eq!(count, 5, "{listed}");
    assert_eq!(listed["current"], 0);
    // No two entries give the same footprints.
    let s = env.snapshot();
    let node = corner::corner_at(&s, storey(&env, walls[0]), [0.0, 0.0], 0.3).unwrap();
    let list = corner::arrangements(&s, &node);
    for (i, a) in list.iter().enumerate() {
        for b in &list[i + 1..] {
            assert_ne!(a.footprints, b.footprints);
        }
    }
    // "Next" walks the list once and returns to the first; each step is one undo step.
    let before = env.dump();
    let mut seen = vec![0];
    for _ in 0..count {
        let now = step(&env, [0.0, 0.0], 1)["current"].as_u64().unwrap();
        seen.push(now);
    }
    assert_eq!(seen, [0, 1, 2, 3, 4, 0]);
    assert_eq!(env.dump(), before);
    // Applying one stores it for this node only: the other ends of the three walls are as before.
    let applied = env
        .run(
            "archbuilder.wall.corner",
            json!({"at": [0.0, 0.0], "arrangement": 2}),
        )
        .unwrap()
        .value;
    assert_eq!(applied["current"], 2);
    let now: Vec<JoinStyle> = walls.iter().map(|w| wall(&env, *w).end_join).collect();
    assert_eq!(now, far);
    // What was applied is what the preview showed: the footprints of the entry.
    let s = env.snapshot();
    let after = corner::arrangements(&s, &node);
    assert_eq!(corner::current(&s, &node, &after), Some(2));
    assert_eq!(after[2].footprints, list[2].footprints);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
    // "Previous" from the first goes to the last.
    assert_eq!(step(&env, [0.0, 0.0], -1)["current"], 4);
}

#[test]
fn two_walls_offer_the_miter_each_wall_through_and_no_join() {
    let env = Env::new();
    // An L of different thicknesses at 60 degrees: butt and square differ.
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0], 0.2);
    let b = wall_at(&env, [5.0, 0.0], [7.0, 3.464_101_615], 0.3);
    let listed = corner(&env, [5.0, 0.0]);
    let kinds: Vec<(String, Option<ObjectId>)> = listed["arrangements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["kind"].as_str().unwrap().to_owned(),
                row["wall"].as_str().map(|w| w.parse().unwrap()),
            )
        })
        .collect();
    let has = |kind: Kind, wall: Option<ObjectId>| kinds.contains(&(kind.name().to_owned(), wall));
    assert!(has(Kind::Joined, None) && has(Kind::Apart, None));
    assert!(has(Kind::Butt, Some(a)) && has(Kind::Butt, Some(b)));
    assert!(has(Kind::Square, Some(a)) && has(Kind::Square, Some(b)));
    // Leaving one wall out of two is no join: listed once, as "apart".
    assert!(!kinds.iter().any(|(k, _)| k == "without"));
    assert_eq!(kinds.len(), 6);
    // The first wall stopped at the second: its end takes the butt style, the second stays.
    let at = kinds
        .iter()
        .position(|k| *k == ("butt".to_owned(), Some(a)))
        .unwrap();
    env.run(
        "archbuilder.wall.corner",
        json!({"at": [5.0, 0.0], "arrangement": at}),
    )
    .unwrap();
    assert_eq!(wall(&env, a).end_join, JoinStyle::Butt);
    assert_eq!(wall(&env, b).start_join, JoinStyle::Auto);
    assert_eq!(corner(&env, [5.0, 0.0])["current"], at);
    // At a right angle of equal walls a butt and a square end are the same shape: one entry.
    let c = wall_at(&env, [0.0, 10.0], [5.0, 10.0], 0.2);
    wall_at(&env, [5.0, 10.0], [5.0, 14.0], 0.2);
    let right = corner(&env, [5.0, 10.0]);
    assert_eq!(
        right["arrangements"].as_array().unwrap().len(),
        4,
        "{right}"
    );
    let _ = c;
    // A point without a corner, and a position past the list, are refused.
    assert_eq!(
        env.run("archbuilder.wall.corner_list", json!({"at": [2.5, 0.0]}))
            .unwrap_err()
            .code(),
        "ab.cmd.no_corner_at"
    );
    assert!(
        env.run(
            "archbuilder.wall.corner",
            json!({"at": [5.0, 0.0], "arrangement": 99})
        )
        .is_err()
    );
}
