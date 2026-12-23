//! Three or more walls that meet at their ends, through the commands.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use common::{Env, volume, walls};
use serde_json::json;

/// Three walls at 120 degrees meeting at (5, 5), each drawn to the node or from it.
fn total(to_the_node: [bool; 3]) -> f64 {
    let env = Env::new();
    for (angle, to_node) in [90.0_f64, 210.0, 330.0].into_iter().zip(to_the_node) {
        let a = angle.to_radians();
        let far = [4.0f64.mul_add(a.cos(), 5.0), 4.0f64.mul_add(a.sin(), 5.0)];
        let (start, end) = if to_node {
            (far, [5.0, 5.0])
        } else {
            ([5.0, 5.0], far)
        };
        env.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": end, "height": 3.0, "thickness": 0.2}),
        )
        .unwrap();
    }
    walls(&env).iter().map(|w| volume(&env, w.id)).sum()
}

#[test]
fn the_middle_of_a_star_of_walls_is_solid_whichever_way_they_are_drawn() {
    // Three strips of 4.0 by 0.2 that end on the node overlap nowhere past the closed middle:
    // each corner lies t / (2 sin 60) from the node, so the plan area is the strips' own area.
    let t = 0.2_f64;
    let area = 3.0 * 4.0 * t - 3.0 * (t / 2.0) * (t / 2.0) / 60.0_f64.to_radians().tan();
    for drawn in [
        [false; 3],
        [true; 3],
        [true, false, false],
        [false, true, true],
    ] {
        let found = total(drawn);
        assert!(
            (found - area * 3.0).abs() < 1e-3,
            "{drawn:?}: {found} instead of {}",
            area * 3.0
        );
    }
}

/// A wall barely longer than the corner it makes still joins: the run beside it stays closed, and
/// nothing stands out of the walls.
#[test]
fn a_short_arm_joins_the_node_of_two_longer_walls() {
    let run = |arm: f64| {
        let env = Env::new();
        let k = arm * std::f64::consts::FRAC_1_SQRT_2;
        let made: Vec<arc_base::ObjectId> = [([3.0, 0.0], 0.2), ([k, k], 0.2), ([-3.0, 0.0], 0.3)]
            .into_iter()
            .map(|(end, thickness)| {
                env.run(
                    "archbuilder.wall.create",
                    json!({"start": [0.0, 0.0], "end": end, "height": 3.0, "thickness": thickness}),
                )
                .unwrap()
                .value["wall"]
                    .as_str()
                    .unwrap()
                    .parse()
                    .unwrap()
            })
            .collect();
        let s = env.document.snapshot();
        made.iter()
            .map(|id| {
                let wall = archbuilder_model::spatial::get(&s, *id).unwrap();
                archbuilder_model::join::footprint_of(&s, &wall).unwrap()
            })
            .collect::<Vec<_>>()
    };
    for arm in [0.3, 0.6, 3.0] {
        let feet = run(arm);
        // The corner between the right wall and the arm is one point of both, on the upper face.
        let shared = |a: &[[f64; 2]; 4], b: &[[f64; 2]; 4]| {
            a.iter()
                .any(|p| b.iter().any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6))
        };
        assert!(shared(&feet[0], &feet[1]), "{arm}: {feet:?}");
        assert!(shared(&feet[1], &feet[2]), "{arm}: {feet:?}");
    }
    // An arm that ends within the others leaves their own join as it is without the arm.
    let feet = run(0.15);
    for p in &feet[0] {
        assert!(p[0] > -1e-6, "{feet:?}");
    }
}

/// Walls of different heights close their node to the top of the tallest.
#[test]
fn a_star_of_different_heights_is_closed_to_the_top_of_the_tallest() {
    let env = Env::new();
    for (end, height) in [
        ([0.0, 3.0], 3.0),
        ([-2.598_076, -1.5], 2.0),
        ([2.598_076, -1.5], 4.0),
    ] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": end, "height": height, "thickness": 0.3}),
        )
        .unwrap();
    }
    let s = env.document.snapshot();
    for z in [0.5, 2.5, 3.5] {
        // The middle of the node, at each height, is within a solid of some wall.
        let covered = walls(&env).iter().any(|w| {
            archbuilder_model::cleanup::wall_pieces(&s, w)
                .unwrap()
                .unwrap()
                .iter()
                .any(|p| {
                    let b = p.solid.bounding_box();
                    b.min().z < z
                        && b.max().z > z
                        && [b.min().x, b.min().y].iter().all(|v| *v < -0.01)
                        && [b.max().x, b.max().y].iter().all(|v| *v > 0.01)
                        && p.solid.volume() < 0.5
                })
        });
        assert!(covered, "open at {z}");
    }
}
