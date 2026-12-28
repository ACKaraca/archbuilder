//! Retaining walls, column capitals, slab ribs, lintels and holes through beams.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::structural::{self, Body};
use archbuilder_model::{framing, spatial};
use common::Env;
use serde_json::{Value, json};

fn id_of(v: &Value) -> ObjectId {
    v.as_str().unwrap().parse().unwrap()
}

fn body(env: &Env, id: ObjectId) -> Body {
    let s = env.snapshot();
    structural::body(&s, &spatial::get(&s, id).unwrap()).unwrap()
}

fn volume(body: &Body) -> f64 {
    body.solids.iter().map(arc_geom::Polyhedron::volume).sum()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-6
}

#[test]
fn a_retaining_wall_has_a_base_and_a_stem_that_thins() {
    let env = Env::new();
    let made = env
        .run(
            "archbuilder.retaining_wall.create",
            json!({"start": [0.0, 0.0], "end": [10.0, 0.0], "height": 4.0, "width": 2.4,
                   "thickness": 0.4, "stem_top": 0.2, "stem_bottom": 0.4, "toe": 0.6}),
        )
        .unwrap();
    let id = id_of(&made.value["members"][0]);
    let b = body(&env, id);
    // 2.4 x 0.4 and 0.3 x 4 over ten meters.
    assert!(
        near(b.volume, 9.6 + 12.0) && near(volume(&b), b.volume),
        "{}",
        b.volume
    );
    assert!(near(b.z.0, -0.4) && near(b.z.1, 4.0));
    // The front is 0.6 m behind the left edge of the base.
    let stem = b.solids[0].bounding_box();
    assert!(
        near(stem.max().y, 0.6) && near(stem.min().y, 0.2),
        "{stem:?}"
    );
    // Mirrored about the x axis, the front looks the other way.
    env.run(
        "archbuilder.modify.mirror",
        json!({"objects": [id.to_string()], "axis": [[0.0, 0.0], [1.0, 0.0]], "keep": false}),
    )
    .unwrap();
    let stem = body(&env, id).solids[0].bounding_box();
    assert!(near(stem.min().y, -0.6), "{stem:?}");
    let narrow = json!({"start": [0.0, 5.0], "end": [9.0, 5.0], "width": 0.5});
    assert!(
        env.run("archbuilder.retaining_wall.create", narrow)
            .is_err()
    );
}

#[test]
fn a_column_widens_under_the_slab() {
    let env = Env::new();
    let made = env
        .run(
            "archbuilder.column.create",
            json!({"at": [0.0, 0.0], "section": "40x40", "height": 3.0}),
        )
        .unwrap();
    let id = id_of(&made.value["member"]);
    let set = |p: Value| {
        let mut p = p;
        p["columns"] = json!([id.to_string()]);
        env.run("archbuilder.column.capital", p).map(|_| ())
    };
    set(json!({})).unwrap();
    let b = body(&env, id);
    // From 0.4 to 0.8 m over 0.2 m of height.
    let head = 0.2 / 3.0 * (0.16 + 0.64 + 0.32);
    assert!(near(b.volume, 0.16 * 2.8 + head), "{}", b.volume);
    set(json!({"size": 0, "drop_size": 1.2, "drop_depth": 0.2})).unwrap();
    let b = body(&env, id);
    assert!(near(b.volume, 0.16 * 2.8 + 1.44 * 0.2) && near(volume(&b), b.volume));
    assert!(set(json!({"size": 9.0})).is_err());
    set(json!({"drop_size": 0})).unwrap();
    assert!(near(body(&env, id).volume, 0.48));
}

#[test]
fn ribs_run_under_a_floor_in_one_direction_or_both() {
    let env = Env::new();
    let floor = env
        .run(
            "archbuilder.floor.create",
            json!({"points": [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]]}),
        )
        .unwrap();
    let floor = floor.value["floor"].clone();
    let ribs = |both: bool| {
        let p = json!({"floors": [floor], "spacing": 1.0, "width": 0.2, "depth": 0.3,
                       "both_ways": both});
        let made = env.run("archbuilder.floor.ribs", p).unwrap();
        id_of(&made.value["members"][0])
    };
    let one = body(&env, ribs(false));
    // Five ribs of 4 m over the short way.
    assert_eq!(one.solids.len(), 5);
    assert!(near(one.volume, 5.0 * 4.0 * 0.06), "{}", one.volume);
    let id = ribs(true);
    let both = body(&env, id);
    // Three of 6 m across, less where they meet the five.
    assert_eq!(both.solids.len(), 5 + 3 * 6);
    assert!(
        near(both.volume, (20.0 + 18.0 - 15.0 * 0.2) * 0.06),
        "{}",
        both.volume
    );
    let s = env.snapshot();
    let system = spatial::get(&s, id).unwrap();
    assert_eq!(framing::pieces(&s, &system).len(), 23);
}

#[test]
fn a_lintel_rests_beside_its_opening_and_is_made_once() {
    let env = Env::new();
    let wall = env
        .run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [6.0, 0.0]}),
        )
        .unwrap();
    env.run(
        "archbuilder.door.place",
        json!({"wall": wall.value["wall"], "distance": 3.0, "width": 1.0, "height": 2.1}),
    )
    .unwrap();
    let made = env.run("archbuilder.lintel.create", json!({})).unwrap();
    let id = id_of(&made.value["members"][0]);
    let b = body(&env, id);
    assert!(
        near(b.length, 1.4) && near(b.z.0, 2.1) && near(b.z.1, 2.3),
        "{b:?}"
    );
    // It takes its space from the wall: nothing is counted twice.
    assert!(archbuilder_model::bodies::marks(&env.snapshot()).is_empty());
    assert!(env.run("archbuilder.lintel.create", json!({})).is_err());
    // It ends with the wall and does not reach into the storey above.
    let low = env
        .run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 9.0], "end": [6.0, 9.0], "height": 2.2}),
        )
        .unwrap();
    env.run(
        "archbuilder.door.place",
        json!({"wall": low.value["wall"], "distance": 3.0, "width": 1.0, "height": 2.1}),
    )
    .unwrap();
    let made = env.run("archbuilder.lintel.create", json!({})).unwrap();
    assert!(near(body(&env, id_of(&made.value["members"][0])).z.1, 2.2));
}

#[test]
fn a_hole_goes_through_the_nearest_beam() {
    let env = Env::new();
    for (y, section) in [(0.0, "30x60"), (4.0, "IPE300")] {
        env.run(
            "archbuilder.beam.create",
            json!({"start": [0.0, y], "end": [6.0, y], "z": 3.0, "section": section}),
        )
        .unwrap();
    }
    let hole = |p: Value| env.run("archbuilder.beam.hole", p);
    let made = hole(json!({"at": [2.0, 0.2], "width": 0.3, "height": 0.2})).unwrap();
    let b = body(&env, id_of(&made.value["members"][0]));
    assert!(near(b.volume, 1.08 - 0.3 * 0.2 * 0.3), "{}", b.volume);
    // Not over the first one, not out of the beam, not away from any.
    assert!(hole(json!({"at": [2.0, 0.0], "width": 0.2})).is_err());
    assert!(hole(json!({"at": [0.05, 0.0], "width": 0.2})).is_err());
    assert!(hole(json!({"at": [2.0, 2.0]})).is_err());
    // Through the web of a rolled section.
    let made = hole(json!({"at": [3.0, 4.0], "width": 0.1})).unwrap();
    let steel = id_of(&made.value["members"][0]);
    let before = b.section.properties().area;
    assert!(before > 0.0 && body(&env, steel).shaped);
    env.run(
        "archbuilder.beam.hole",
        json!({"beam": steel.to_string(), "remove": true}),
    )
    .unwrap();
    assert!(!body(&env, steel).shaped);
}
