//! The check of a masonry building and the ties and bond beams it is given.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::cleanup;
use archbuilder_model::spatial;
use archbuilder_model::types::{WALL, WALL_TYPE};
use common::Env;
use serde_json::{Value, json};

fn run(env: &Env, command: &str, params: Value) -> Value {
    env.run(command, params).unwrap().value
}

fn row<'a>(report: &'a Value, element: &Value, kind: &str) -> Option<&'a Value> {
    (report["rows"].as_array().unwrap().iter())
        .find(|r| (element.is_null() || r["element"] == *element) && r["kind"] == kind)
}

#[test]
fn a_masonry_house_is_checked_and_given_its_ties_and_bond_beams() {
    let env = Env::new();
    let corners = [[0.0, 0.0], [9.0, 0.0], [9.0, 5.0], [0.0, 5.0]];
    let walls: Vec<Value> = (0..4)
        .map(|k| {
            run(
                &env,
                "archbuilder.wall.create",
                json!({"start": corners[k], "end": corners[(k + 1) % 4], "height": 2.8}),
            )["wall"]
                .clone()
        })
        .collect();
    assert_eq!(
        run(&env, "archbuilder.masonry.check", json!({}))["walls"],
        0
    );
    let s = env.snapshot();
    let first = spatial::objects(&s, WALL)[0].clone();
    let ty = archbuilder_model::element_type::type_of(
        &s,
        archbuilder_model::element_type::TypeKind::Wall,
        &first.values,
    )
    .unwrap();
    assert_eq!(spatial::type_of(&s, ty.id).as_deref(), Some(WALL_TYPE));
    run(
        &env,
        "archbuilder.type.set",
        json!({"type": ty.id.to_string(), "load_bearing": true, "core": [0, 1], "layers": [
            {"function": "structure", "material": "Brick", "thickness": 0.24}]}),
    );
    run(
        &env,
        "archbuilder.window.place",
        json!({"wall": walls[0], "distance": 1.5, "width": 1.5, "height": 1.4}),
    );
    let report = run(&env, "archbuilder.masonry.check", json!({"build": "plain"}));
    assert_eq!(report["walls"], 4, "{report}");
    // The window starts 0.75 m from the corner, and the wall is 9 m long with nothing to hold it.
    let corner = row(&report, &walls[0], "corner").unwrap();
    assert!(
        (corner["value"].as_f64().unwrap() - 0.75).abs() < 0.05,
        "{corner}"
    );
    assert_eq!(corner["holds"], false);
    let free = row(&report, &walls[0], "free_length").unwrap();
    assert_eq!(
        (&free["limit"], &free["holds"]),
        (&json!(5.5), &json!(false))
    );
    assert_eq!(
        row(&report, &walls[1], "free_length").unwrap()["holds"],
        true
    );
    assert_eq!(row(&report, &walls[1], "load").unwrap()["holds"], true);
    assert_eq!(
        row(&report, &Value::Null, "shear_x").unwrap()["holds"],
        true,
        "{report}"
    );
    assert!(row(&report, &walls[0], "ties").is_none());
    let volume = |env: &Env| -> f64 {
        let s = env.snapshot();
        spatial::objects(&s, WALL)
            .iter()
            .filter_map(|w| cleanup::wall_net_volume(&s, w))
            .sum()
    };
    let before = volume(&env);
    let report = run(&env, "archbuilder.masonry.check", json!({}));
    let placed = run(&env, "archbuilder.masonry.place_ties", json!({}));
    let ties = placed["ties"].as_array().unwrap().len();
    // Four corners, both sides of the window, two in each long wall at most 4 m apart and one in
    // each short one.
    assert_eq!(json!(ties), report["ties"]);
    assert!((9..=11).contains(&ties), "{ties}");
    assert_eq!(placed["bond_beams"].as_array().unwrap().len(), 4);
    // The concrete takes the room of the bricks.
    let after = volume(&env);
    assert!(after < before - 2.0, "{before} {after}");
    let again = run(&env, "archbuilder.masonry.check", json!({}));
    assert_eq!(
        (&again["ties"], &again["bond_beams"]),
        (&json!(0), &json!(0)),
        "{again}"
    );
    env.document.undo().wait().unwrap();
    assert!((volume(&env) - before).abs() < 1.0e-6);
}
