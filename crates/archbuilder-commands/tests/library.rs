//! The starter library through the registry: a category, then the whole library, placing a
//! free family and a door, undo and refusal.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::family::library::FAMILIES;
use archbuilder_model::family::loaded;
use common::{Env, walls};
use serde_json::{Value as Json, json};

fn type_of<'a>(made: &'a Json, key: &str) -> &'a str {
    made["families"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["key"] == key)
        .unwrap()["types"][0]["id"]
        .as_str()
        .unwrap()
}

#[test]
fn a_category_and_then_the_library_load_once_and_place() {
    let env = Env::new();
    let empty = env.dump();
    for params in [
        json!({"category": "castle"}),
        json!({"families": ["throne"]}),
    ] {
        assert!(env.run("archbuilder.family.load_library", params).is_err());
    }
    assert_eq!(env.dump(), empty);

    let sanitary = env
        .run(
            "archbuilder.family.load_library",
            json!({"category": "sanitary"}),
        )
        .unwrap()
        .value;
    assert_eq!(sanitary["families"].as_array().unwrap().len(), 6);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), empty);

    env.run(
        "archbuilder.family.load_library",
        json!({"category": "sanitary"}),
    )
    .unwrap();
    let all = env
        .run("archbuilder.family.load_library", json!({}))
        .unwrap()
        .value;
    assert_eq!(all["families"].as_array().unwrap().len(), FAMILIES.len());
    assert_eq!(loaded::families(&env.snapshot()).len(), FAMILIES.len());
    let loaded_once = env.dump();
    env.run("archbuilder.family.load_library", json!({}))
        .unwrap();
    assert_eq!(env.dump(), loaded_once);

    env.run(
        "archbuilder.component.place",
        json!({"type": type_of(&all, "bed_double"), "point": [1.0, 1.0]}),
    )
    .unwrap();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0]}),
    )
    .unwrap();
    let wall = walls(&env)[0].id.to_string();
    for (key, distance) in [("door_single", 1.5), ("window_casement", 4.0)] {
        env.run(
            "archbuilder.family_insert.place",
            json!({"host": wall, "type": type_of(&all, key), "distance": distance}),
        )
        .unwrap_or_else(|e| panic!("{key}: {e:?}"));
    }
}
