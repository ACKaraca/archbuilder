//! Room separation lines, area schemes, areas and area plans through the registry.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::area;
use archbuilder_model::room::{self, State};
use archbuilder_model::spatial;
use archbuilder_model::types::{AREA, SEPARATION};
use common::Env;
use serde_json::{Value as Json, json};

fn id(value: &Json) -> ObjectId {
    value.as_str().unwrap().parse().unwrap()
}

/// The 10 x 6 house of 0.2 m center-line walls.
fn house() -> Env {
    let env = Env::new();
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    for k in 0..4 {
        env.run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4], "thickness": 0.2}),
        )
        .unwrap();
    }
    env
}

fn room_areas(env: &Env) -> Vec<f64> {
    let snapshot = env.snapshot();
    let storey = spatial::lowest_storey(&snapshot).unwrap();
    let mut rooms = room::of_storey(&snapshot, storey.id);
    rooms.sort_by(|a, b| a.room.number.cmp(&b.room.number));
    rooms.iter().map(|r| r.area().unwrap_or(0.0)).collect()
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1.0e-6, "{a} != {b}");
}

#[test]
fn a_separation_line_splits_one_room_into_two() {
    let env = house();
    let before = env.dump();
    assert!(
        env.run(
            "archbuilder.separation.create",
            json!({"points": [[4.0, 0.0], [4.0, 0.01]]}),
        )
        .is_err()
    );
    assert_eq!(env.dump(), before);
    env.run(
        "archbuilder.separation.create",
        json!({"points": [[4.0, 0.1], [4.0, 5.9]]}),
    )
    .unwrap();
    env.run(
        "archbuilder.room.place",
        json!({"points": [[2.0, 3.0], [7.0, 3.0]]}),
    )
    .unwrap();
    let areas = room_areas(&env);
    close(areas[0], 3.9 * 5.8);
    close(areas[1], 5.9 * 5.8);
    env.document.undo().wait().unwrap();
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn a_separation_line_that_continues_a_wall_makes_a_step() {
    let env = house();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [4.0, 0.0], "end": [4.0, 3.0], "thickness": 0.2}),
    )
    .unwrap();
    env.run(
        "archbuilder.separation.create",
        json!({"points": [[4.0, 3.0], [4.0, 5.9]]}),
    )
    .unwrap();
    env.run(
        "archbuilder.room.place",
        json!({"points": [[2.0, 3.0], [7.0, 3.0]]}),
    )
    .unwrap();
    let areas = room_areas(&env);
    close(areas[0] + areas[1], 9.8 * 5.8 - 0.2 * 2.9);
    assert!(areas[0] > 22.0 && areas[0] < 23.0, "{areas:?}");
}

#[test]
fn areas_follow_the_rule_of_their_scheme() {
    let env = house();
    env.run(
        "archbuilder.separation.create",
        json!({"points": [[4.0, 0.0], [4.0, 6.0]]}),
    )
    .unwrap();
    let points = json!([[2.0, 3.0], [7.0, 3.0]]);
    for (rule, total) in [
        ("gross", 10.2 * 6.2),
        ("center", 10.0 * 6.0),
        ("net", 9.8 * 5.8),
    ] {
        env.run(
            "archbuilder.area_scheme.create",
            json!({"name": rule, "rule": rule}),
        )
        .unwrap();
        let made = env
            .run(
                "archbuilder.area.create",
                json!({"scheme": rule, "points": points}),
            )
            .unwrap()
            .value;
        let sizes: f64 = made["sizes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .sum();
        close(sizes, total);
    }
    // A point outside the walls, a second area in a region and a second scheme of a name are
    // refused and change nothing.
    let before = env.dump();
    for params in [
        json!({"scheme": "gross", "points": [[20.0, 3.0]]}),
        json!({"scheme": "gross", "points": [[1.0, 1.0]]}),
        json!({"scheme": "none", "points": [[1.0, 1.0]]}),
    ] {
        assert!(env.run("archbuilder.area.create", params).is_err());
    }
    assert!(
        env.run(
            "archbuilder.area_scheme.create",
            json!({"name": "Gross", "rule": "net"}),
        )
        .is_err()
    );
    assert_eq!(env.dump(), before);
}

#[test]
fn an_area_plan_shows_its_areas_and_marks_move_with_the_model() {
    let env = house();
    let plan = env
        .run("archbuilder.view.create_area_plan", json!({}))
        .unwrap()
        .value;
    let view = id(&plan["view"]);
    env.run("archbuilder.area.create", json!({"points": [[2.0, 3.0]]}))
        .unwrap();
    let snapshot = env.snapshot();
    assert_eq!(area::of_view(&snapshot, view), Some(id(&plan["scheme"])));
    let labels = archbuilder_model::room_labels::labels(&snapshot, view);
    assert_eq!(labels.len(), 1);
    close(labels[0].area.unwrap(), 10.2 * 6.2);

    env.run(
        "archbuilder.separation.create",
        json!({"points": [[4.0, 0.0], [4.0, 6.0]]}),
    )
    .unwrap();
    let marks: Vec<String> = [AREA, SEPARATION]
        .into_iter()
        .flat_map(|key| spatial::objects(&env.snapshot(), key))
        .map(|o| o.id.to_string())
        .collect();
    env.run(
        "archbuilder.modify.copy",
        json!({"objects": marks, "displacement": [20.0, 0.0]}),
    )
    .unwrap();
    assert_eq!(spatial::objects(&env.snapshot(), AREA).len(), 2);
    assert_eq!(spatial::objects(&env.snapshot(), SEPARATION).len(), 2);
    let storey = spatial::lowest_storey(&env.snapshot()).unwrap().id;
    let entries = area::of_storey(&env.snapshot(), storey, None);
    assert_eq!(
        entries
            .iter()
            .filter(|e| e.state == State::Unenclosed)
            .count(),
        1
    );
}

#[test]
fn an_area_bounded_by_curved_walls_is_enclosed() {
    let env = Env::new();
    for (a, b) in [([3.0, 0.0], [-3.0, 0.0]), ([-3.0, 0.0], [3.0, 0.0])] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "bulge": 1.0, "thickness": 0.2}),
        )
        .unwrap();
    }
    env.run(
        "archbuilder.area_scheme.create",
        json!({"name": "clear", "rule": "net"}),
    )
    .unwrap();
    let made = env
        .run(
            "archbuilder.area.create",
            json!({"scheme": "clear", "points": [[0.0, 0.0]]}),
        )
        .unwrap()
        .value;
    let size = made["sizes"][0].as_f64().unwrap();
    assert!(
        (size - std::f64::consts::PI * 2.9 * 2.9).abs() < 0.04,
        "{size}"
    );
}

#[test]
fn an_area_by_the_gross_rule_is_read_past_a_wall_too_short_for_an_edge() {
    // A room of 6 by 4 m with a bump into it whose top is 0.1 m long: on the outer faces, which
    // the gross rule follows, the sides of the bump meet before they reach the top.
    let env = Env::new();
    let c = [
        [0.0, 0.0],
        [2.5, 0.0],
        [3.0, 1.0],
        [3.1, 1.0],
        [3.6, 0.0],
        [6.0, 0.0],
        [6.0, 4.0],
        [0.0, 4.0],
    ];
    for k in 0..c.len() {
        env.run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % c.len()], "thickness": 0.2}),
        )
        .unwrap();
    }
    env.run(
        "archbuilder.area_scheme.create",
        json!({"name": "gross", "rule": "gross"}),
    )
    .unwrap();
    let made = env
        .run(
            "archbuilder.area.create",
            json!({"scheme": "gross", "points": [[1.0, 2.0]]}),
        )
        .unwrap()
        .value;
    // 6.2 by 4.2 m, less the triangle the outer faces of the bump's sides leave of it: they
    // meet 0.9764 m above the outer face of the wall the bump stands on, and are as far apart
    // there.
    let side = 0.1 * 1.25_f64.sqrt();
    let width = 1.1 + 2.0 * 0.05 - 2.0 * side;
    close(
        made["sizes"][0].as_f64().unwrap(),
        6.2 * 4.2 - width * width / 2.0,
    );
}

/// A house of 6.8 by 4 m with a partition that ends on its top wall, which is an arc to the
/// left of 2.98 m and straight from there: one piece of the arc lies in the room to the right.
fn house_with_a_piece_of_an_arc() -> Env {
    let env = Env::new();
    let (w, h, x) = (6.8147, 4.0345, 2.9836);
    for (start, end, thickness, bulge) in [
        ([x, h], [0.0, h], 0.3, -0.0802),
        ([x, h], [w, h], 0.2, 0.0),
        ([w, h], [w, 0.0], 0.3, 0.0),
        ([w, 0.0], [0.0, 0.0], 0.2, 0.0),
        ([0.0, 0.0], [0.0, h], 0.3, 0.0),
        ([2.6493, 0.0], [2.6493, 3.9867], 0.4, 0.0),
    ] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": end, "thickness": thickness, "bulge": bulge}),
        )
        .unwrap();
    }
    env
}

#[test]
fn a_gross_area_with_a_piece_of_an_arc_keeps_its_outline() {
    // The outer faces of the room to the right cross by millimeters in the corner where the
    // piece of the arc meets the straight wall. The outline lies along the center lines and
    // is taken as it comes.
    let env = house_with_a_piece_of_an_arc();
    env.run(
        "archbuilder.area_scheme.create",
        json!({"name": "gross", "rule": "gross"}),
    )
    .unwrap();
    let made = env
        .run(
            "archbuilder.area.create",
            json!({"scheme": "gross", "points": [[5.0, 2.0]]}),
        )
        .unwrap()
        .value;
    let size = made["sizes"][0].as_f64().unwrap();
    assert!((size - 18.273).abs() < 1.0e-3, "{size}");
}

#[test]
fn a_room_its_floor_and_its_ceiling_are_one_area_where_arcs_bound_them() {
    // A curved partition under a top wall that is an arc on one side: the room to the right is
    // bounded by the pieces of the partition and by one piece of the arc of the top wall.
    let env = Env::new();
    for (start, end, thickness, bulge) in [
        ([3.0, 0.0], [3.0, 3.4], 0.15, -0.1),
        ([3.0, 3.4], [0.0, 3.4], 0.4, 0.01),
        ([3.0, 3.4], [8.0, 3.4], 0.2, 0.0),
        ([0.0, 0.0], [0.0, 3.4], 0.25, 0.0),
        ([3.0, 0.0], [0.0, 0.0], 0.1, 0.0),
        ([3.0, 0.0], [8.0, 0.0], 0.1, 0.0),
        ([8.0, 0.0], [8.0, 3.4], 0.12, 0.0),
    ] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": end, "thickness": thickness, "bulge": bulge}),
        )
        .unwrap();
    }
    let at = json!([[5.5, 1.7]]);
    env.run("archbuilder.room.place", json!({"points": at}))
        .unwrap();
    let room = room_areas(&env)[0];
    assert!((room - 16.196).abs() < 1.0e-3, "{room}");
    let made = |command: &str| {
        env.run(command, json!({"picks": at})).unwrap().value["area"]
            .as_f64()
            .unwrap()
    };
    close(made("archbuilder.floor.create"), room);
    close(made("archbuilder.ceiling.create"), room);
}
