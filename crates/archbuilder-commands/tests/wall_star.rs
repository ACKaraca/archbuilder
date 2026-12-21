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
