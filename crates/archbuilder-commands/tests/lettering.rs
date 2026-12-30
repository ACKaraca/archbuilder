//! Solid letters: on a wall and free, changed in place, and the signs beside the doors.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::family::loaded::{Component, place};
use archbuilder_model::spatial;
use common::Env;
use serde_json::{Value, json};

fn placed(env: &Env, id: &Value) -> (f64, [f64; 3], [f64; 3]) {
    let id: ObjectId = id.as_str().unwrap().parse().unwrap();
    let snapshot = env.snapshot();
    let component = Component::of(&spatial::get(&snapshot, id).unwrap()).unwrap();
    let made = place(&snapshot, &component).unwrap();
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for s in &made.solids {
        let b = s.solid.bounding_box();
        for i in 0..3 {
            low[i] = low[i].min(b.min()[i]);
            high[i] = high[i].max(b.max()[i]);
        }
    }
    let volume = made.solids.iter().map(|s| s.solid.volume()).sum();
    (volume, low, high)
}

#[test]
fn letters_stand_on_the_wall_and_change() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "height": 3.0, "thickness": 0.2}),
    );
    // An L is a rectangle without its upper right part: it reads from the south.
    let made = run(
        "archbuilder.lettering.place",
        json!({"text": "L", "point": [3.0, -0.4], "height": 0.5, "depth": 0.05}),
    );
    let id = &made["placed"][0];
    let (volume, low, high) = placed(&env, id);
    assert!((high[2] - low[2] - 0.5).abs() < 0.005, "{low:?} {high:?}");
    assert!((low[2] - 1.5).abs() < 0.005);
    assert!((high[1] + 0.1).abs() < 1.0e-6 && (low[1] + 0.15).abs() < 1.0e-6);
    assert!(volume > 0.0 && volume < 0.05 * 0.5 * 0.35);
    // Longer, thicker and with a hole in the O; the middle and the back stay.
    run(
        "archbuilder.lettering.change",
        json!({"component": id, "text": "OTEL ÇIĞŞ\n2. kat", "depth": 0.08, "board": true}),
    );
    let (_, low, high) = placed(&env, id);
    assert!((high[1] + 0.1).abs() < 1.0e-6, "{low:?} {high:?}");
    assert!((f64::midpoint(low[0], high[0]) - 3.0).abs() < 0.05);
    assert!(high[0] - low[0] > 2.0);
    let round = |text: &str| {
        let made = run(
            "archbuilder.lettering.place",
            json!({"text": text, "point": [3.0, 5.0], "height": 1.0, "depth": 0.1}),
        );
        placed(&env, &made["placed"][0])
    };
    // The hole of the O is cut: less than half of its box is solid.
    let (volume, low, high) = round("O");
    let full = (high[0] - low[0]) * (high[2] - low[2]) * 0.1;
    assert!(
        volume < full * 0.5 && volume > full * 0.2,
        "{volume} {full}"
    );
    assert!((high[1] - low[1] - 0.1).abs() < 1.0e-6);
    // Holes in several letters, and a letter of parts beside each other.
    round("%80 ABD\u{11e}Q&@");
    for refused in [
        json!({"text": " ", "point": [0.0, 5.0]}),
        json!({"text": "\u{4e2d}", "point": [0.0, 5.0]}),
        json!({"text": "A", "point": [0.0, 5.0], "height": 0.0}),
    ] {
        env.run("archbuilder.lettering.place", refused).unwrap_err();
    }
}

#[test]
fn rooms_get_signs_in_the_corridor() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let mut walls = Vec::new();
    // A corridor along the south and two rooms north of it.
    for [a, b] in [
        [[0.0, 0.0], [10.0, 0.0]],
        [[10.0, 0.0], [10.0, 6.0]],
        [[10.0, 6.0], [0.0, 6.0]],
        [[0.0, 6.0], [0.0, 0.0]],
        [[0.0, 2.0], [10.0, 2.0]],
        [[5.0, 2.0], [5.0, 6.0]],
    ] {
        let wall = json!({"start": a, "end": b, "height": 3.0, "thickness": 0.2});
        walls.push(run("archbuilder.wall.create", wall)["wall"].clone());
    }
    run(
        "archbuilder.room.place",
        json!({"points": [[2.0, 1.0], [2.0, 4.0], [8.0, 4.0]]}),
    );
    for distance in [2.5, 7.5] {
        run(
            "archbuilder.door.place",
            json!({"wall": walls[4], "distance": distance, "width": 0.9, "height": 2.1}),
        );
    }
    let made = run("archbuilder.sign.rooms", json!({}));
    assert_eq!(made["placed"].as_array().unwrap().len(), 2, "{made}");
    assert_eq!(made["left_out"].as_array().unwrap().len(), 1);
    for (id, door) in made["placed"].as_array().unwrap().iter().zip([2.5, 7.5]) {
        let (_, low, high) = placed(&env, id);
        // On the corridor's face of the wall, clear of the door.
        assert!((high[1] - 1.9).abs() < 1.0e-6, "{low:?} {high:?}");
        assert!(
            low[0] > door + 0.45 || high[0] < door - 0.45,
            "{low:?} {high:?}"
        );
        assert!((f64::midpoint(low[2], high[2]) - 1.5).abs() < 1.0e-6);
    }
}

#[test]
fn an_arrow_changes_and_the_signs_are_listed() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let put = |x: f64| {
        let p = json!({"text": "WC; =1", "point": [x, 5.0], "height": 0.1, "arrow": "left"});
        run("archbuilder.lettering.place", p)["placed"][0].clone()
    };
    let (first, _) = (put(1.0), put(3.0));
    let list = || archbuilder_commands::lettering::signs(&env.snapshot());
    assert_eq!((list().len(), list()[0].count), (1, 2));
    run(
        "archbuilder.lettering.change",
        json!({"component": first, "arrow": "none"}),
    );
    let rows = list();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r.arrow.is_none()) && rows.iter().any(|r| r.arrow.is_some()));
}
