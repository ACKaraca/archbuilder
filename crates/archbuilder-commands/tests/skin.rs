//! Glass roofs and claddings: the panels and bars that a curtain wall type lays on roofs, vaults,
//! domes and walls, their measures, and the command with undo.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::curtain::Class;
use archbuilder_model::skin::{self, Skin};
use archbuilder_model::spatial;
use common::Env;
use serde_json::{Value as Json, json};

const SET: &str = "archbuilder.skin.set";

fn id(value: &Json) -> ObjectId {
    value.as_str().unwrap().parse().unwrap()
}

fn make(env: &Env, command: &str, params: Json, key: &str) -> ObjectId {
    id(&env.run(command, params).unwrap().value[key])
}

fn skin(env: &Env, id: ObjectId) -> Skin {
    let s = env.snapshot();
    let made = Skin::of(&s, &spatial::get(&s, id).unwrap()).unwrap();
    assert!(made.pieces.iter().all(|p| p.solid.volume() > 0.0));
    let ids: std::collections::BTreeSet<u128> = made.pieces.iter().map(|p| p.id).collect();
    assert_eq!(ids.len(), made.pieces.len());
    made
}

fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}

#[test]
fn a_roof_a_vault_and_a_dome_become_glass() {
    let env = Env::new();
    let roof = make(
        &env,
        "archbuilder.roof.create",
        json!({"points": [[0, 0], [10, 0], [10, 6], [0, 6]], "overhang": 0.0,
               "slope": std::f64::consts::FRAC_PI_4}),
        "roof",
    );
    let vault = make(
        &env,
        "archbuilder.vault.create",
        json!({"span": [[20.0, 0.0], [28.0, 0.0]], "to": [24.0, 6.0]}),
        "roof",
    );
    let dome = make(
        &env,
        "archbuilder.dome.create",
        json!({"center": [40.0, 0.0], "radius": 4.0, "height": 2.0, "rise": 3.0}),
        "roof",
    );
    let before = env.dump();
    let all = [roof, vault, dome].map(|i| i.to_string());
    let made = env.run(SET, json!({"objects": all})).unwrap();
    assert_eq!(made.value["changed"].as_array().unwrap().len(), 3);
    // One type serves all three.
    assert_eq!(
        archbuilder_commands::curtain::all_types(&env.snapshot()).len(),
        1
    );
    let s = env.snapshot();

    // A hip roof at 45 degrees: its plan over the cosine, all of it under glass.
    let glass = skin(&env, roof);
    near(glass.area, 60.0 * 2f64.sqrt(), 0.2);
    assert!(glass.pieces.iter().any(|p| p.class == Class::Mullion));
    let top = glass.pieces.iter().map(|p| p.solid.bounding_box().max().z);
    let body = archbuilder_model::roof::Derived::of(&s, &spatial::get(&s, roof).unwrap()).unwrap();
    near(top.fold(f64::MIN, f64::max), body.surface.top(), 0.05);
    near(
        body.surface.thickness,
        skin::thickness(&skin::type_of(&s, &spatial::get(&s, roof).unwrap()).unwrap()),
        1.0e-9,
    );

    for id in [vault, dome] {
        let d = archbuilder_model::roof_extrusion::Derived::of(&s, &spatial::get(&s, id).unwrap());
        near(skin(&env, id).area, d.unwrap().surface_area(), 0.05);
    }
    // Six meters by a half circle of four meters: six bays of one meter in nine rows.
    assert_eq!(skin(&env, vault).panels, 6 * 9);

    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn a_cladding_leaves_the_window_free_and_turns_the_corner() {
    let env = Env::new();
    // Clockwise, so that the exterior is outside.
    let wall = |a: [f64; 2], b: [f64; 2]| {
        make(
            &env,
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "height": 3.0}),
            "wall",
        )
    };
    let north = wall([0.0, 4.0], [6.0, 4.0]);
    let east = wall([6.0, 4.0], [6.0, 0.0]);
    let face = |id: ObjectId| {
        let s = env.snapshot();
        let object = spatial::get(&s, id).unwrap();
        let w = archbuilder_model::wall::Wall::of(&s, &object).unwrap();
        (w.length(), w.extent().1)
    };
    let set = |params| env.run(SET, params);
    set(json!({"objects": [north.to_string()], "gap": 0.1})).unwrap();
    // Alone the panels end with the wall's face, which runs to the outer corner; the joints of
    // eight millimeters stay open.
    let (length, out) = face(north);
    let alone = skin(&env, north);
    near(alone.area, (length + out) * 3.0, 0.4);
    env.run(
        "archbuilder.window.place",
        json!({"wall": north.to_string(), "distance": 3.0, "width": 1.5, "height": 1.2, "sill": 0.9}),
    )
    .unwrap();
    near(skin(&env, north).area, alone.area - 1.8, 0.05);
    // With the next wall clad too, the panels run on to the corner of the two claddings.
    set(json!({"objects": [east.to_string()], "gap": 0.1})).unwrap();
    let corner = |id: ObjectId, k: usize| {
        skin(&env, id)
            .pieces
            .iter()
            .filter(|p| p.class == Class::Solid)
            .map(|p| p.solid.bounding_box().max()[k])
            .fold(f64::MIN, f64::max)
    };
    near(corner(north, 0), 6.0 + out + 0.112, 0.002);
    near(corner(east, 1), 4.0 + out + 0.112, 0.002);
    // The type in use stays; without the claddings it can go.
    let ty = archbuilder_commands::curtain::all_types(&env.snapshot())[0].to_string();
    let delete = || env.run("archbuilder.type.delete", json!({"type": ty}));
    assert!(delete().is_err());
    let both = [north, east].map(|i| i.to_string());
    set(json!({"objects": both, "remove": true})).unwrap();
    let s = env.snapshot();
    assert!(Skin::of(&s, &spatial::get(&s, north).unwrap()).is_none());
    delete().unwrap();
    assert_eq!(
        set(json!({"objects": both, "remove": true}))
            .unwrap_err()
            .code(),
        "ab.cmd.nothing_to_skin"
    );
}

#[test]
fn a_cladding_follows_an_arc_wall() {
    let env = Env::new();
    let wall = make(
        &env,
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [8.0, 0.0], "through": [4.0, 3.0], "height": 3.0}),
        "wall",
    );
    env.run(SET, json!({"objects": [wall.to_string()], "gap": 0.1}))
        .unwrap();
    let s = env.snapshot();
    let w = archbuilder_model::wall::Wall::of(&s, &spatial::get(&s, wall).unwrap()).unwrap();
    let r = w.radius_at(w.extent().1).unwrap() / w.radius_at(0.0).unwrap();
    near(skin(&env, wall).area, w.length() * r * 3.0, 0.6);
}
