//! Dimensions that are locked or keep equal distances.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::annotation::{Annotation, measured};
use archbuilder_model::{hold, spatial, validate};
use common::Env;
use serde_json::{Value, json};

struct Plan {
    env: Env,
    /// The walls across, at 0, 3, 5 and 12.
    walls: Vec<Value>,
    dimension: Value,
}

impl Plan {
    /// Four walls across a long one, with a dimension through where they cross it.
    fn new() -> Self {
        let env = Env::new();
        let wall = |from: [f64; 2], to: [f64; 2]| {
            env.run(
                "archbuilder.wall.create",
                json!({"start": from, "end": to, "thickness": 0.2}),
            )
            .unwrap()
            .value["wall"]
                .clone()
        };
        let long = wall([0.0, 0.0], [12.0, 0.0]);
        let walls: Vec<Value> = [0.0, 3.0, 5.0, 12.0]
            .map(|x| wall([x, 0.0], [x, 6.0]))
            .to_vec();
        let anchors: Vec<Value> = walls
            .iter()
            .map(|w| json!({"role": "crossing", "object": w, "other": long}))
            .collect();
        let dimension = env
            .run(
                "archbuilder.annotation.dimension",
                json!({"anchors": anchors}),
            )
            .unwrap()
            .value["annotation"]
            .clone();
        Self {
            env,
            walls,
            dimension,
        }
    }

    fn lengths(&self) -> Vec<f64> {
        let snapshot = self.env.document.snapshot();
        let id = self.dimension.as_str().unwrap().parse().unwrap();
        let object = spatial::get(&snapshot, id).unwrap();
        let a = Annotation::from_values(&object.values).unwrap();
        measured(&snapshot, &a)
            .into_iter()
            .map(|v| (v * 1000.0).round() / 1000.0)
            .collect()
    }

    fn hold(&self, hold: &str) {
        self.env
            .run(
                "archbuilder.annotation.set",
                json!({"annotation": self.dimension, "hold": hold}),
            )
            .unwrap();
    }

    fn move_wall(&self, at: usize, by: f64) {
        self.env
            .run(
                "archbuilder.modify.move",
                json!({"objects": [self.walls[at]], "displacement": [by, 0.0]}),
            )
            .unwrap();
    }

    fn warned(&self) -> bool {
        validate::register(&self.env.document.snapshot())
            .iter()
            .any(|w| w.error.code() == "ab.model.dimension_not_kept")
    }
}

#[test]
fn the_walls_of_a_locked_dimension_follow_the_one_that_moves() {
    let plan = Plan::new();
    assert_eq!(plan.lengths(), [3.0, 2.0, 7.0]);
    plan.move_wall(1, 0.5);
    assert_eq!(plan.lengths(), [3.5, 1.5, 7.0], "nothing is kept yet");
    plan.hold("locked");
    let before = plan.env.dump();
    plan.move_wall(1, 1.0);
    assert_eq!(plan.lengths(), [3.5, 1.5, 7.0]);
    let snapshot = plan.env.document.snapshot();
    let x = |at: usize| {
        let id = plan.walls[at].as_str().unwrap().parse().unwrap();
        archbuilder_model::wall::Wall::from_values(&spatial::get(&snapshot, id).unwrap().values)
            .unwrap()
            .start[0]
    };
    for (at, wanted) in [1.0, 4.5, 6.0, 13.0].into_iter().enumerate() {
        assert!((x(at) - wanted).abs() < 1.0e-6, "{at}: {}", x(at));
    }
    plan.env.document.undo().wait().unwrap();
    assert_eq!(plan.env.dump(), before, "one undo takes it all back");
    plan.hold("free");
    plan.move_wall(1, -0.5);
    assert_eq!(plan.lengths(), [3.0, 2.0, 7.0]);
}

#[test]
fn equal_distances_are_made_and_kept() {
    let plan = Plan::new();
    plan.hold("equal");
    assert_eq!(plan.lengths(), [4.0, 4.0, 4.0]);
    plan.move_wall(3, 3.0);
    assert_eq!(plan.lengths(), [5.0, 5.0, 5.0]);
    plan.move_wall(1, 1.0);
    assert_eq!(plan.lengths(), [5.0, 5.0, 5.0]);
}

#[test]
fn what_no_longer_holds_is_a_warning_until_it_is_restored() {
    let plan = Plan::new();
    plan.hold("locked");
    assert!(!plan.warned());
    // An end drawn elsewhere is no move: nothing follows.
    plan.env
        .run(
            "archbuilder.wall.move_end",
            json!({"wall": plan.walls[2], "end": "start", "to": [6.0, 0.0]}),
        )
        .unwrap();
    assert_eq!(plan.lengths(), [3.0, 3.0, 6.0]);
    assert!(plan.warned());
    assert_eq!(hold::broken(&plan.env.document.snapshot()).len(), 1);
    plan.env
        .run(
            "archbuilder.annotation.restore",
            json!({"annotations": [plan.dimension]}),
        )
        .unwrap();
    assert_eq!(plan.lengths(), [3.0, 2.0, 7.0]);
    assert!(!plan.warned());
}
