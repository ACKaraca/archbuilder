//! Walking paths, the way out of every room and the barriers for a wheelchair.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::travel::{self, Barrier, Rules};
use archbuilder_model::types::STOREY;
use archbuilder_model::{annotation, spatial};
use common::Env;
use serde_json::json;

/// Two rooms of 5 by 6 m side by side: a door between them at the far end of their wall, and a
/// door from the right one to the outside.
fn two_rooms(env: &Env, inner: f64) -> String {
    let mut walls = Vec::new();
    for (start, end) in [
        ([0.0, 0.0], [10.0, 0.0]),
        ([10.0, 0.0], [10.0, 6.0]),
        ([10.0, 6.0], [0.0, 6.0]),
        ([0.0, 6.0], [0.0, 0.0]),
        ([5.0, 0.0], [5.0, 6.0]),
    ] {
        let made = env.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": end}),
        );
        walls.push(made.unwrap().value["wall"].as_str().unwrap().to_owned());
    }
    for (wall, distance, width) in [(4, 5.0, inner), (1, 1.0, 1.0)] {
        env.run(
            "archbuilder.door.place",
            json!({"wall": walls[wall], "distance": distance, "width": width}),
        )
        .unwrap();
    }
    for at in [[2.0, 1.0], [8.0, 1.0]] {
        env.run("archbuilder.room.place", json!({"points": [at]}))
            .unwrap();
    }
    walls.remove(4)
}

#[test]
fn a_path_goes_through_the_doors() {
    let env = Env::new();
    two_rooms(&env, 0.9);
    let s = env.snapshot();
    let storey = spatial::objects(&s, STOREY)[0].id;
    let path = travel::path(&s, storey, [1.0, 1.0], [9.0, 1.0], 0.6).unwrap();
    // Up to the door at (5, 5) and down again: two legs of 4 by 4 m at least.
    let least = 2.0 * 4.0_f64.hypot(4.0);
    assert!(
        path.length > least - 0.5 && path.length < least + 0.6,
        "{path:?}"
    );
    assert!(path.points.len() < 8, "{path:?}");
    // A door of 0.9 m lets nobody through who needs 1.2 m.
    assert!(travel::path(&s, storey, [1.0, 1.0], [9.0, 1.0], 1.2).is_none());

    let ways = travel::escapes(&s, storey, 0.6);
    assert_eq!(ways.len(), 2);
    let lengths: Vec<f64> = ways
        .iter()
        .map(|w| w.path.as_ref().unwrap().length)
        .collect();
    // The left room is left through the right one: from its corner by the inner door to (10, 1).
    assert!(lengths[0] > 11.0 && lengths[0] < 13.5, "{lengths:?}");
    assert!(lengths[1] > 5.0 && lengths[1] < 8.0, "{lengths:?}");
}

#[test]
fn a_travel_path_is_an_annotation_that_follows_the_model() {
    let env = Env::new();
    let inner = two_rooms(&env, 0.9);
    let made = env
        .run(
            "archbuilder.travel.path",
            json!({"points": [[1.0, 1.0], [9.0, 1.0]]}),
        )
        .unwrap();
    assert!(made.value["length"].as_f64().unwrap() > 10.0);
    let text = || {
        let s = env.snapshot();
        let view = spatial::objects(&s, archbuilder_model::types::PLAN_VIEW)[0].id;
        annotation::drawing(&s, view, ',').texts[0].text.clone()
    };
    assert!(text().starts_with("11"), "{}", text());
    // Without the wall between the rooms the way is straight.
    env.run("archbuilder.wall.delete", json!({"walls": [inner]}))
        .unwrap();
    assert!(text().starts_with('8'), "{}", text());

    let escape = env.run("archbuilder.travel.escape", json!({"limit": 5.0}));
    let escape = escape.unwrap();
    assert!(!escape.value["over"].as_array().unwrap().is_empty());
}

#[test]
fn a_narrow_door_is_a_barrier() {
    let env = Env::new();
    two_rooms(&env, 0.7);
    let found = travel::barriers(&env.snapshot(), &Rules::default());
    let count = |b: Barrier| found.iter().filter(|o| o.barrier == b).count();
    assert_eq!(
        (count(Barrier::Door), count(Barrier::Way)),
        (1, 1),
        "{found:?}"
    );
    let env = Env::new();
    two_rooms(&env, 0.95);
    assert!(travel::barriers(&env.snapshot(), &Rules::default()).is_empty());
}

#[test]
fn an_escalator_climbs_to_the_next_level_and_cuts_its_floor() {
    use archbuilder_model::elevator::{derived, span, spans};
    use archbuilder_model::types::ELEVATOR;
    let env = Env::new();
    env.run("archbuilder.storey.add", json!({"elevation": 9.0}))
        .unwrap();
    let made = env
        .run(
            "archbuilder.escalator.create",
            json!({"start": [0.0, 0.0], "to": [1.0, 0.0]}),
        )
        .unwrap();
    let rise = made.value["rise"].as_f64().unwrap();
    let length = made.value["length"].as_f64().unwrap();
    let wanted = rise / 30.0_f64.to_radians().tan() + 2.4;
    assert!(rise > 2.0 && (length - wanted).abs() < 1.0e-6, "{made:?}");
    let s = env.snapshot();
    let object = spatial::objects(&s, ELEVATOR)[0].clone();
    let d = derived(&s, &object).unwrap();
    assert_eq!(d.stops.len(), 2);
    let solids = d.solids().unwrap();
    assert!(solids.len() == 3 && solids.iter().all(|s| s.volume() > 0.5));
    // The opening is shorter than the whole and ends at the upper landing.
    let opening = span(&s, &object).unwrap().outline;
    let far = opening.iter().map(|p| p[0]).fold(0.0, f64::max);
    assert!((far - (length - 1.2)).abs() < 1.0e-6, "{opening:?}");

    env.run(
        "archbuilder.moving_walk.create",
        json!({"start": [0.0, 5.0], "to": [20.0, 5.0]}),
    )
    .unwrap();
    let s = env.snapshot();
    let walk = spatial::objects(&s, ELEVATOR)[1].clone();
    let d = derived(&s, &walk).unwrap();
    assert!((d.elevator.car[1] - 20.0).abs() < 1.0e-9 && d.solids().unwrap().len() == 3);
    assert_eq!(spans(&s).len(), 1, "a level walk cuts nothing");
    let refused = env.run(
        "archbuilder.escalator.create",
        json!({"start": [0.0, 0.0], "to": [1.0, 0.0], "incline": "5"}),
    );
    assert!(refused.is_err());
}
