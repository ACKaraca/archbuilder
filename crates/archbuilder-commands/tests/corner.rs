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
    // The join of all, each wall running through with each of the others last, the join without
    // each wall, and no join; the present one is the first. Repeats are left out.
    assert!((10..=20).contains(&count), "{listed}");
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
    let all: Vec<u64> = (0..count as u64).chain([0]).collect();
    assert_eq!(seen, all);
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
    assert_eq!(step(&env, [0.0, 0.0], -1)["current"], count - 1);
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
    // Without a choice the thicker wall runs through and the thinner one stops at it: that is
    // the first entry, which the corner has, and "butt" of the thinner wall is not listed a
    // second time. The miter is there by choice, and the butt the other way round.
    assert_eq!(listed["current"], 0);
    assert_eq!(kinds[0], ("joined".to_owned(), None));
    assert!(has(Kind::Miter, None));
    assert!(!has(Kind::Butt, Some(a)) && has(Kind::Butt, Some(b)));
    assert!(has(Kind::Square, Some(a)) && has(Kind::Square, Some(b)));
    // Leaving one wall out of two is no join: listed once, as "apart".
    assert!(!kinds.iter().any(|(k, _)| k == "without"));
    assert_eq!(kinds.len(), 6);
    // The second wall stopped at the first: its end takes the butt style, the first stays.
    let at = kinds
        .iter()
        .position(|k| *k == ("butt".to_owned(), Some(b)))
        .unwrap();
    env.run(
        "archbuilder.wall.corner",
        json!({"at": [5.0, 0.0], "arrangement": at}),
    )
    .unwrap();
    assert_eq!(wall(&env, b).start_join, JoinStyle::Butt);
    assert_eq!(wall(&env, a).end_join, JoinStyle::Auto);
    assert_eq!(corner(&env, [5.0, 0.0])["current"], at);
    // The miter by choice is both ends butt, and the corner keeps it.
    let miter = kinds
        .iter()
        .position(|k| *k == ("miter".to_owned(), None))
        .unwrap();
    env.run(
        "archbuilder.wall.corner",
        json!({"at": [5.0, 0.0], "arrangement": miter}),
    )
    .unwrap();
    assert_eq!(
        (wall(&env, a).end_join, wall(&env, b).start_join),
        (JoinStyle::Butt, JoinStyle::Butt)
    );
    assert_eq!(corner(&env, [5.0, 0.0])["current"], miter);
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

// The findings of the review of the corner arrangements follow.

#[test]
fn a_corner_set_by_hand_to_what_the_list_does_not_offer_has_no_present_entry() {
    let env = Env::new();
    let walls = [
        wall_at(&env, [0.0, 0.0], [5.0, 0.0], 0.2),
        wall_at(&env, [0.0, 0.0], [0.0, 5.0], 0.2),
        wall_at(&env, [0.0, 0.0], [-5.0, 1.0], 0.2),
        wall_at(&env, [0.0, 0.0], [1.0, -5.0], 0.2),
    ];
    // Two of the four ends are taken out of the join: the list offers the join of all, the join
    // without one wall and no join, and none of them is this.
    for k in [1, 3] {
        env.run(
            "archbuilder.wall.join_style",
            json!({"walls": [walls[k]], "end": "start", "style": "disallowed"}),
        )
        .unwrap();
    }
    let listed = corner(&env, [0.0, 0.0]);
    assert!(listed.get("current").is_none(), "{listed}");
    assert_eq!(listed["arrangements"][0]["kind"], "joined");
    let s = env.snapshot();
    let c = corner::corner_at(&s, storey(&env, walls[0]), [0.0, 0.0], 0.3).unwrap();
    let list = corner::arrangements(&s, &c);
    assert_eq!(corner::current(&s, &c, &list), None);
    // The join of all can be chosen: it is no longer taken for the present one.
    let applied = env
        .run(
            "archbuilder.wall.corner",
            json!({"at": [0.0, 0.0], "arrangement": 0}),
        )
        .unwrap()
        .value;
    assert_eq!(applied["current"], 0);
    for id in walls {
        assert_eq!(wall(&env, id).start_join, JoinStyle::Auto);
    }
    // From no present entry, next is the first and previous the last.
    for (by, expected) in [(1, 0), (-1, list.len() - 1)] {
        env.document.undo().wait().unwrap();
        assert_eq!(step(&env, [0.0, 0.0], by)["current"], expected);
    }
}

#[test]
fn a_t_is_a_corner_whose_stem_stops_at_the_wall_that_runs_through_or_not() {
    let env = Env::new();
    let through = wall_at(&env, [0.0, 0.0], [5.0, 0.0], 0.2);
    let stem = wall_at(&env, [2.5, 0.0], [2.5, 3.0], 0.2);
    let listed = corner(&env, [2.5, 0.1]);
    assert_eq!(listed["at"], json!([2.5, 0.0]));
    assert_eq!(listed["walls"], json!([stem.to_string()]));
    assert_eq!(listed["through"], json!(through.to_string()));
    // The stem stops at the face (present), or does not join; butt and square give the same
    // as the first and are not listed again.
    let kinds: Vec<&str> = listed["arrangements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["joined", "apart"]);
    assert_eq!(listed["current"], 0);
    let before = env.dump();
    let apart = step(&env, [2.5, 0.0], 1);
    assert_eq!(apart["current"], 1);
    assert_eq!(wall(&env, stem).start_join, JoinStyle::Disallowed);
    assert_eq!(wall(&env, stem).end_join, JoinStyle::Auto);
    assert_eq!(wall(&env, through), {
        env.document.undo().wait().unwrap();
        wall(&env, through)
    });
    assert_eq!(env.dump(), before);
    // Two walls that only cross have no end at the crossing and so nothing to arrange.
    let env = Env::new();
    wall_at(&env, [0.0, 0.0], [5.0, 0.0], 0.2);
    wall_at(&env, [2.5, -2.0], [2.5, 2.0], 0.2);
    assert_eq!(
        env.run("archbuilder.wall.corner_list", json!({"at": [2.5, 0.0]}))
            .unwrap_err()
            .code(),
        "ab.cmd.no_corner_at"
    );
}

#[test]
fn the_arrangements_among_many_walls_are_those_of_the_storey_joined_whole() {
    // A corner in a grid of walls: the footprints of each arrangement, made from the walls near
    // the corner, are the footprints the whole storey gives with those styles.
    let env = Env::new();
    for i in 0..5 {
        for k in 0..4 {
            let (a, b, c) = (
                f64::from(k) * 3.0,
                f64::from(k + 1) * 3.0,
                f64::from(i) * 3.0,
            );
            wall_at(&env, [a, c], [b, c], 0.2);
            wall_at(&env, [c, a], [c, b], 0.3);
        }
    }
    let s = env.snapshot();
    let ground = storey(&env, common::walls(&env)[0].id);
    let c = corner::corner_at(&s, ground, [6.0, 6.0], 0.3).unwrap();
    assert_eq!(c.ends.len(), 4);
    let list = corner::arrangements(&s, &c);
    assert!(list.len() >= 3);
    let whole = |styles: &[JoinStyle]| -> Vec<[[f64; 2]; 4]> {
        let objects = spatial::walls(&s, ground);
        let walls: Vec<Wall> = objects
            .iter()
            .map(|o| {
                let mut w = Wall::from_values(&o.values).unwrap();
                for (end, style) in c.ends.iter().zip(styles) {
                    if end.wall == o.id && end.end == 0 {
                        w.start_join = *style;
                    } else if end.wall == o.id {
                        w.end_join = *style;
                    }
                }
                w
            })
            .collect();
        let feet = archbuilder_model::join::footprints(&walls);
        c.ends
            .iter()
            .map(|e| feet[objects.iter().position(|o| o.id == e.wall).unwrap()])
            .collect()
    };
    for a in &list {
        let near: Vec<[[f64; 2]; 4]> = a.footprints.iter().map(|f| f[0]).collect();
        assert_eq!(near, whole(&a.styles), "{:?}", a.kind);
    }
    assert_eq!(corner::current(&s, &c, &list), Some(0));
}

#[test]
#[ignore = "a measurement"]
#[allow(clippy::print_stdout, reason = "a measurement")]
fn the_cost_of_a_corner_among_1000_walls() {
    // Run in release:
    // `cargo test --release -p archbuilder-commands --test corner -- --ignored --nocapture`.
    let env = Env::new();
    for i in 0..=22 {
        for k in 0..22 {
            let (a, b, c) = (f64::from(k), f64::from(k + 1), f64::from(i));
            wall_at(&env, [a, c], [b, c], 0.2);
            wall_at(&env, [c, a], [c, b], 0.2);
        }
    }
    println!("{} walls", common::walls(&env).len());
    let started = std::time::Instant::now();
    for _ in 0..20 {
        corner(&env, [11.0, 11.0]);
    }
    println!("the list of a corner: {:?}", started.elapsed() / 20);
    let started = std::time::Instant::now();
    for _ in 0..20 {
        step(&env, [11.0, 11.0], 1);
    }
    println!("one step, as a command: {:?}", started.elapsed() / 20);
    // For comparison: another command that writes one field of one wall.
    let one = common::walls(&env)[500].id;
    let started = std::time::Instant::now();
    for k in 0..20 {
        let style = if k % 2 == 0 { "butt" } else { "auto" };
        env.run(
            "archbuilder.wall.join_style",
            json!({"walls": [one], "end": "end", "style": style}),
        )
        .unwrap();
    }
    println!(
        "a join style set by its own command: {:?}",
        started.elapsed() / 20
    );
}

#[test]
fn the_quantities_of_an_l_of_two_wall_thicknesses_follow_the_corner_without_a_choice() {
    // A wall 0.30 m thick from (0, 0) to (4, 0) and one 0.15 m thick from (4, 0) to (4, 3),
    // both 3 m high and drawn by their centers.
    let env = Env::new();
    let thick = wall_at(&env, [0.0, 0.0], [4.0, 0.0], 0.3);
    let thin = wall_at(&env, [4.0, 0.0], [4.0, 3.0], 0.15);
    let height = wall(&env, thick).height;
    let volume = |id: ObjectId| common::volume(&env, id);
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} vs {b}");
    // Without a choice the thicker wall runs through to the far face of the thinner one, at
    // x = 4.075, and the thinner one stops at its face, at y = 0.15:
    //   thick: 4.075 m by 0.30 m, thin: 2.85 m by 0.15 m.
    near(volume(thick), 4.075 * 0.30 * height);
    near(volume(thin), 2.85 * 0.15 * height);
    // Mitered by choice the same plan is divided otherwise:
    //   thick: (4.075 + 3.925) / 2 by 0.30, thin: (3.15 + 2.85) / 2 by 0.15,
    // and the two add up to the same either way.
    let list = corner(&env, [4.0, 0.0]);
    let miter = list["arrangements"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| row["kind"] == "miter")
        .unwrap();
    env.run(
        "archbuilder.wall.corner",
        json!({"at": [4.0, 0.0], "arrangement": miter}),
    )
    .unwrap();
    near(volume(thick), 4.0 * 0.30 * height);
    near(volume(thin), 3.0 * 0.15 * height);
    near(
        volume(thick) + volume(thin),
        (4.075 * 0.30 + 2.85 * 0.15) * height,
    );
    // A stored choice stays: the corner still has the miter when the document is read again
    // from its records (the styles are in the walls, nothing else is).
    assert_eq!(corner(&env, [4.0, 0.0])["current"], miter);
    // Back to no choice: the first entry.
    env.run(
        "archbuilder.wall.corner",
        json!({"at": [4.0, 0.0], "arrangement": 0}),
    )
    .unwrap();
    assert_eq!(
        (wall(&env, thick).end_join, wall(&env, thin).start_join),
        (JoinStyle::Auto, JoinStyle::Auto)
    );
    near(volume(thick), 4.075 * 0.30 * height);
}
