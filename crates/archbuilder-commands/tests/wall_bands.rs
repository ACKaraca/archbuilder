//! Bands on wall faces.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::too_many_lines,
    reason = "test code"
)]

mod common;

use arc_base::ObjectId;
use common::{Env, volume};
use serde_json::json;

#[test]
fn bands_project_and_recess_and_stop_at_a_door() {
    let env = Env::new();
    let made = env
        .run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "thickness": 0.2, "height": 3.0}),
        )
        .unwrap()
        .value;
    let id: ObjectId = made["wall"].as_str().unwrap().parse().unwrap();
    env.run(
        "archbuilder.door.place",
        json!({"wall": id, "distance": 3.0}),
    )
    .unwrap();
    let plain = volume(&env, id);
    // A projecting band 0.3 high and 0.05 deep along the whole exterior face at 1 m (the door's
    // 2.1 m head is above it: the band stops at the door's width).
    env.run(
        "archbuilder.wall.set_bands",
        json!({"walls": [id], "bands": [
            {"face": "exterior", "position": 1.0, "width": 0.3, "depth": 0.05}]}),
    )
    .unwrap();
    let with = volume(&env, id);
    assert!(
        (with - plain - (6.0 - 0.9) * 0.3 * 0.05).abs() < 1e-6,
        "{with} {plain}"
    );
    // A recess above the door's head (2.1 m) runs the whole length and takes its volume out.
    env.run(
        "archbuilder.wall.set_bands",
        json!({"walls": [id], "bands": [
            {"face": "exterior", "position": 2.5, "width": 0.2, "depth": -0.05}]}),
    )
    .unwrap();
    let recessed = volume(&env, id);
    assert!(
        (plain - recessed - 6.0 * 0.2 * 0.05).abs() < 1e-6,
        "{recessed} {plain}"
    );
    // A band outside the wall is refused.
    let error = env
        .run(
            "archbuilder.wall.set_bands",
            json!({"walls": [id], "bands": [{"face": "exterior", "position": 2.9, "width": 0.5, "depth": 0.05}]}),
        )
        .unwrap_err();
    assert_eq!(error.code(), "ab.model.wall_band_invalid");
}

#[test]
fn bands_close_the_corners_of_joined_walls() {
    let env = Env::new();
    // A room of 4 m by 3 m between baselines, drawn so that the exterior faces look outward.
    let corners = [[0.0, 0.0], [0.0, 3.0], [4.0, 3.0], [4.0, 0.0]];
    let walls: Vec<ObjectId> = (0..4)
        .map(|i| {
            env.run(
                "archbuilder.wall.create",
                json!({"start": corners[i], "end": corners[(i + 1) % 4],
                       "thickness": 0.2, "height": 3.0}),
            )
            .unwrap()
            .value["wall"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect();
    let total = |env: &Env| walls.iter().map(|id| volume(env, *id)).sum::<f64>();
    let plain = total(&env);
    let banded = |on: &[ObjectId], face: &str| {
        env.run(
            "archbuilder.wall.set_bands",
            json!({"walls": on, "bands": [
                {"face": face, "position": 0.0, "width": 0.5, "depth": 0.1}]}),
        )
        .unwrap();
        let now = total(&env) - plain;
        env.run("archbuilder.wall.set_bands", json!({"walls": on}))
            .unwrap();
        now / 0.5
    };
    let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} {b}");
    // Around the outside: the ring between 4.2 by 3.2 and 4.4 by 3.4.
    close(banded(&walls, "exterior"), 4.4 * 3.4 - 4.2 * 3.2);
    // Around the inside: the ring between 3.8 by 2.8 and 3.6 by 2.6.
    close(banded(&walls, "interior"), 3.8 * 2.8 - 3.6 * 2.6);
    // On one wall only it ends flush with the faces of the others.
    close(banded(&walls[..1], "exterior"), 3.2 * 0.1);
    close(banded(&walls[..1], "interior"), 2.8 * 0.1);
}

#[test]
fn a_skirting_stops_at_the_wall_it_runs_into() {
    let env = Env::new();
    let wall = |start: [f64; 2], end: [f64; 2]| -> ObjectId {
        env.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": end, "thickness": 0.2, "height": 3.0}),
        )
        .unwrap()
        .value["wall"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    };
    wall([0.0, 0.0], [6.0, 0.0]);
    let part = wall([3.0, 0.0], [3.0, 4.0]);
    let plain = volume(&env, part);
    env.run(
        "archbuilder.wall.set_bands",
        json!({"walls": [part], "bands": [
            {"face": "exterior", "position": 0.0, "width": 0.1, "depth": 0.02}]}),
    )
    .unwrap();
    let with = volume(&env, part) - plain;
    assert!((with - 3.9 * 0.1 * 0.02).abs() < 1e-6, "{with}");
}

#[test]
fn add_band_adds_the_usual_shapes_and_takes_them_off() {
    let env = Env::new();
    let id: ObjectId = env
        .run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}),
        )
        .unwrap()
        .value["wall"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let plain = volume(&env, id);
    let mut last = 0.0;
    let mut add = |params: serde_json::Value, expected: f64| {
        let mut all = json!({"walls": [id]});
        all.as_object_mut()
            .unwrap()
            .extend(params.as_object().unwrap().clone());
        env.run("archbuilder.wall.add_band", all).unwrap();
        let now = (volume(&env, id) - plain) / 5.0;
        assert!((now - last - expected).abs() < 1e-9, "{params}: {now}");
        last = now;
    };
    add(json!({"kind": "plinth"}), 0.3 * 0.03);
    // Three steps of 0.06 m that stand out 0.05, 0.1 and 0.15 m.
    add(json!({"kind": "cornice"}), 0.06 * 0.3);
    add(json!({"kind": "groove"}), -0.05 * 0.02);
    add(
        json!({"kind": "course", "face": "interior", "position": 2.0, "height": 0.1, "depth": 0.05}),
        0.1 * 0.05,
    );
    add(
        json!({"kind": "remove", "face": "exterior"}),
        0.05 * 0.02 - 0.3 * 0.03 - 0.06 * 0.3,
    );
    let error = env
        .run(
            "archbuilder.wall.add_band",
            json!({"walls": [id], "kind": "course", "position": 2.95}),
        )
        .unwrap_err();
    assert_eq!(error.code(), "ab.model.wall_band_invalid");
}
