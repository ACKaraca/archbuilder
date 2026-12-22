//! Materials: a new project has one for every layer material, edits are one undo step, a rename
//! reaches the types, a used material is not deleted, and the plan hatches the layers.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::Cancel;
use archbuilder_model::element_type::{Layers, TypeKind};
use archbuilder_model::material::{self, Library, Pattern};
use archbuilder_model::spatial;
use archbuilder_model::types::{PLAN_VIEW, WALL_TYPE};
use common::Env;
use serde_json::{Value as Json, json};

fn run(env: &Env, command: &str, params: Json) -> Json {
    env.run(command, params)
        .unwrap_or_else(|e| panic!("{command}: {e}"))
        .value
}

fn layer_names(env: &Env) -> Vec<String> {
    spatial::objects(&env.snapshot(), WALL_TYPE)
        .iter()
        .filter_map(|t| Layers::from_values(&t.values))
        .flat_map(|l| l.layers.into_iter().map(|l| l.material))
        .collect()
}

#[test]
fn a_new_project_has_a_material_for_every_layer() {
    let env = Env::new();
    let snapshot = env.snapshot();
    let library = Library::of(&snapshot);
    for name in material::used_names(&snapshot) {
        assert!(library.get(&name).is_some(), "{name}");
    }
    assert_eq!(library.get("BRICK").unwrap().cut_pattern, Pattern::Brick);
    // Nothing is missing, so nothing is made.
    let made = run(&env, "archbuilder.material.create_missing", json!({}));
    assert_eq!(made["created"], 0);
}

#[test]
fn create_edit_rename_delete_and_undo() {
    let env = Env::new();
    let before = env.dump();
    let made = run(
        &env,
        "archbuilder.material.create",
        json!({"name": "Oak", "class": "wood", "color": "#8a5a2b", "density": 700}),
    );
    run(
        &env,
        "archbuilder.material.set",
        json!({"material": made["material"], "cut_pattern": "solid", "carbon_factor": 0.3}),
    );
    let oak = Library::of(&env.snapshot()).get("oak").unwrap().clone();
    assert_eq!(oak.cut_pattern, Pattern::Solid);
    assert!((oak.density - 700.0).abs() < 1e-9);
    assert!((oak.carbon_factor - 0.3).abs() < 1e-9);
    let listed = run(&env, "archbuilder.material.list", json!({}));
    let row = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Oak")
        .unwrap();
    assert_eq!(row["color"], "#8a5a2b");
    assert_eq!(row["used"], false);
    // A name is one material, a value has its range, a misspelled parameter is refused.
    for (command, params) in [
        ("archbuilder.material.create", json!({"name": "OAK"})),
        (
            "archbuilder.material.set",
            json!({"material": "Oak", "transparency": 2.0}),
        ),
        (
            "archbuilder.material.set",
            json!({"material": "Oak", "color": "brown"}),
        ),
        (
            "archbuilder.material.set",
            json!({"material": "Oak", "densty": 1.0}),
        ),
        ("archbuilder.material.delete", json!({"material": "Brick"})),
    ] {
        let state = env.dump();
        assert!(
            env.run(command, params.clone()).is_err(),
            "{command} {params}"
        );
        assert_eq!(env.dump(), state, "a refusal changes nothing");
    }
    run(
        &env,
        "archbuilder.material.delete",
        json!({"material": "Oak"}),
    );
    for _ in 0..3 {
        assert!(env.document.undo().wait().unwrap().value);
    }
    assert_eq!(env.dump(), before);
}

#[test]
fn a_rename_reaches_the_types() {
    let env = Env::new();
    assert!(layer_names(&env).iter().any(|n| n == "Brick"));
    run(
        &env,
        "archbuilder.material.set",
        json!({"material": "Brick", "name": "Clay brick"}),
    );
    let names = layer_names(&env);
    assert!(!names.iter().any(|n| n == "Brick"));
    assert!(names.iter().any(|n| n == "Clay brick"));
}

#[test]
fn the_plan_hatches_the_layers_of_an_insulated_wall() {
    let env = Env::new();
    let snapshot = env.snapshot();
    let cavity = archbuilder_model::element_type::of_kind(&snapshot, TypeKind::Wall)
        .into_iter()
        .find(|t| Layers::from_values(&t.values).is_some_and(|l| l.layers.len() == 6))
        .unwrap();
    run(
        &env,
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0], "type": cavity.id.to_string()}),
    );
    let patterns = |env: &Env| {
        let snapshot = env.snapshot();
        let view = spatial::objects(&snapshot, PLAN_VIEW)
            .into_iter()
            .next()
            .unwrap();
        let built = archbuilder_model::plan::build(
            &snapshot,
            &view,
            &archbuilder_model::plan::Filter::default(),
            &Cancel::new(),
        )
        .unwrap();
        built
            .geometry
            .links
            .iter()
            .filter(|l| l.kind == arc_view::PrimitiveKind::Pattern)
            .count()
    };
    run(&env, "archbuilder.view.ensure_defaults", json!({}));
    assert!(patterns(&env) > 40, "{}", patterns(&env));
}
