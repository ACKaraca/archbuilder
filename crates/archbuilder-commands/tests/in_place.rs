//! Bodies drawn in the project, components between points and the outlines of tags.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::annotation::{Annotation, TagShape};
use archbuilder_model::family::loaded::{Component, families, place};
use archbuilder_model::spatial;
use archbuilder_model::types::{ANNOTATION, COMPONENT};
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

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-6
}

#[test]
fn a_body_is_drawn_extended_and_cut_in_place() {
    let env = Env::new();
    let square = json!([[2.0, 3.0], [6.0, 3.0], [6.0, 5.0], [2.0, 5.0]]);
    let before = env.dump();
    for params in [
        json!({"points": square, "height": 0.0}),
        json!({"points": square, "top_size": 0.0}),
        json!({"points": square, "category": "profile"}),
        json!({"points": [[0.0, 0.0], [4.0, 4.0], [4.0, 0.0], [0.0, 4.0]]}),
    ] {
        assert!(
            env.run("archbuilder.family.draw", params.clone()).is_err(),
            "{params}"
        );
    }
    assert_eq!(env.dump(), before);
    let made = env
        .run(
            "archbuilder.family.draw",
            json!({"points": square, "height": 0.5}),
        )
        .unwrap()
        .value;
    let (volume, low, high) = placed(&env, &made["component"]);
    assert!(near(volume, 4.0), "{volume}");
    assert!(near(low[0], 2.0) && near(low[1], 3.0) && near(high[0], 6.0) && near(high[2], 0.5));

    // A smaller body on top, then a hole through both.
    let top = json!([[3.0, 3.5], [5.0, 3.5], [5.0, 4.5], [3.0, 4.5]]);
    let component = made["component"].clone();
    env.run(
        "archbuilder.family.draw_add",
        json!({"component": component, "points": top, "height": 1.0, "offset": 0.5}),
    )
    .unwrap();
    assert!(near(placed(&env, &component).0, 6.0));
    let hole = json!([[3.5, 3.75], [4.5, 3.75], [4.5, 4.25], [3.5, 4.25]]);
    env.run(
        "archbuilder.family.draw_cut",
        json!({"component": component, "points": hole}),
    )
    .unwrap();
    assert!(near(placed(&env, &component).0, 6.0 - 0.5 * 1.5));
    let family = families(&env.snapshot()).remove(0);
    let keys: Vec<String> = family
        .definition()
        .unwrap()
        .parameters
        .iter()
        .map(|p| p.key.clone())
        .collect();
    assert_eq!(keys, ["Height", "Height1"]);
}

#[test]
fn an_added_body_stays_where_it_is_drawn_on_a_turned_mirrored_component() {
    let env = Env::new();
    let square = json!([[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0]]);
    let made = env
        .run("archbuilder.family.draw", json!({"points": square}))
        .unwrap()
        .value;
    let ty = {
        let id: ObjectId = made["component"].as_str().unwrap().parse().unwrap();
        let object = spatial::get(&env.snapshot(), id).unwrap();
        Component::of(&object).unwrap().family_type
    };
    let other = env
        .run(
            "archbuilder.component.place",
            json!({"type": ty.to_string(), "point": [10.0, 10.0], "rotation": 1.0, "mirror": true}),
        )
        .unwrap()
        .value;
    env.run(
        "archbuilder.family.draw_add",
        json!({"component": other["component"], "offset": 3.0,
            "points": [[12.0, 10.0], [13.0, 10.0], [13.0, 11.0], [12.0, 11.0]]}),
    )
    .unwrap();
    let id: ObjectId = other["component"].as_str().unwrap().parse().unwrap();
    let snapshot = env.snapshot();
    let component = Component::of(&spatial::get(&snapshot, id).unwrap()).unwrap();
    let made = place(&snapshot, &component).unwrap();
    let added = made.solids.iter().find(|s| s.form == "body2").unwrap();
    let b = added.solid.bounding_box();
    assert!(near(b.min()[0], 12.0) && near(b.max()[0], 13.0));
    assert!(near(b.min()[1], 10.0) && near(b.max()[1], 11.0));
}

#[test]
fn a_half_section_is_turned_and_components_span_the_points() {
    let env = Env::new();
    let made = env
        .run(
            "archbuilder.family.turn",
            json!({"points": [[5.0, 1.0], [6.0, 1.0], [6.0, 3.0], [5.0, 3.0]]}),
        )
        .unwrap()
        .value;
    let (volume, low, high) = placed(&env, &made["component"]);
    assert!((6.2..6.3).contains(&volume), "{volume}");
    assert!(near(low[0], 4.0) && near(high[0], 6.0) && near(low[2], 0.0) && near(high[2], 2.0));

    let spans = env
        .run(
            "archbuilder.component.span",
            json!({"points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0]], "closed": true}),
        )
        .unwrap()
        .value;
    let ids = spans["components"].as_array().unwrap();
    assert_eq!(ids.len(), 3);
    let (_, low, high) = placed(&env, &ids[1]);
    assert!(near(high[1] - low[1], 3.0));
    // The family is loaded once, and one without a length cannot span.
    let again = json!({"points": [[0.0, 9.0], [4.0, 9.0]]});
    env.run("archbuilder.component.span", again).unwrap();
    assert_eq!(families(&env.snapshot()).len(), 2);
    assert_eq!(spatial::objects(&env.snapshot(), COMPONENT).len(), 5);
    let body = &families(&env.snapshot())
        .into_iter()
        .find(|f| f.name.starts_with("Body"))
        .unwrap();
    let wrong =
        json!({"points": [[0.0, 9.0], [4.0, 9.0]], "type": format!("{}: Standard", body.name)});
    assert!(env.run("archbuilder.component.span", wrong).is_err());
}

#[test]
fn a_tag_outline_goes_to_the_tags_on_the_same_kind() {
    let env = Env::new();
    let mut tags = Vec::new();
    for x in [0.0, 5.0] {
        let points = json!([[x, 0.0], [x + 1.0, 0.0], [x + 1.0, 1.0], [x, 1.0]]);
        let made = env
            .run("archbuilder.family.draw", json!({"points": points}))
            .unwrap()
            .value;
        let tag = json!({"element": made["component"]});
        tags.push(env.run("archbuilder.annotation.tag", tag).unwrap().value["annotation"].clone());
    }
    env.run(
        "archbuilder.annotation.set",
        json!({"annotation": tags[0], "shape": "hexagon", "text": "{mark}"}),
    )
    .unwrap();
    let matched = env
        .run(
            "archbuilder.annotation.tag_match",
            json!({"annotation": tags[0]}),
        )
        .unwrap();
    assert_eq!(matched.value["changed"], 1);
    let all: Vec<Annotation> = spatial::objects(&env.snapshot(), ANNOTATION)
        .iter()
        .filter_map(|o| Annotation::from_values(&o.values))
        .collect();
    assert_eq!(all.len(), 2);
    for a in all {
        assert_eq!(a.shape, TagShape::Hexagon);
        assert_eq!(a.text.as_deref(), Some("{mark}"));
    }
}

#[test]
fn a_section_goes_along_a_path_and_an_outline_takes_round_corners() {
    let env = Env::new();
    let corner = json!([[0.0, 0.0], [4.0, 0.0], [4.0, 3.0]]);
    let made = env
        .run(
            "archbuilder.family.sweep",
            json!({"points": corner, "width": 0.2, "height": 0.3, "offset": 1.0}),
        )
        .unwrap()
        .value;
    let (volume, low, high) = placed(&env, &made["component"]);
    assert!(near(volume, 7.0 * 0.06), "{volume}");
    assert!(near(low[1], -0.1) && near(high[0], 4.1) && near(high[2], 1.3));
    // A round handrail around a square, its corners bent.
    let square = json!([[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]);
    let ring = env
        .run(
            "archbuilder.family.sweep",
            json!({"points": square, "closed": true, "round": true, "width": 0.05,
                "corner_radius": 0.3}),
        )
        .unwrap()
        .value;
    let length = 8.0 - 0.6 * 4.0 + std::f64::consts::TAU * 0.3;
    let area = std::f64::consts::PI * 0.025 * 0.025;
    let volume = placed(&env, &ring["component"]).0;
    assert!((volume / (length * area) - 1.0).abs() < 0.12, "{volume}");
    let before = env.dump();
    // Corners rounder than the path is long, and a section wider than its corner is far.
    for params in [
        json!({"points": square, "corner_radius": 1.5}),
        json!({"points": [[0.0, 0.0], [1.0, 0.0], [1.0, 0.1], [0.0, 0.1]], "width": 0.5}),
    ] {
        assert!(env.run("archbuilder.family.sweep", params).is_err());
    }
    assert_eq!(env.dump(), before);
    let body = env
        .run(
            "archbuilder.family.draw",
            json!({"points": square, "height": 1.0, "corner_radius": 0.5}),
        )
        .unwrap()
        .value;
    let volume = placed(&env, &body["component"]).0;
    assert!(
        (volume - (4.0 - 0.25 * (4.0 - std::f64::consts::PI))).abs() < 0.01,
        "{volume}"
    );
}

#[test]
fn the_parts_of_a_component_take_their_own_materials() {
    let env = Env::new();
    env.run(
        "archbuilder.family.load_library",
        json!({"category": "furniture"}),
    )
    .unwrap();
    let ty = archbuilder_model::family::loaded::family_types(&env.snapshot())
        .into_iter()
        .find(|t| {
            let family = families(&env.snapshot())
                .into_iter()
                .find(|f| f.record == t.family);
            family.is_some_and(|f| f.name == "Dining table")
        })
        .unwrap();
    let made = env
        .run(
            "archbuilder.component.place",
            json!({"type": ty.id.to_string(), "point": [0.0, 0.0]}),
        )
        .unwrap()
        .value;
    let id: ObjectId = made["component"].as_str().unwrap().parse().unwrap();
    let material = |slot: &str| {
        let object = spatial::get(&env.snapshot(), id).unwrap();
        archbuilder_model::material::part_material(&object, slot)
    };
    let slots: std::collections::BTreeSet<String> = {
        let snapshot = env.snapshot();
        let component = Component::of(&spatial::get(&snapshot, id).unwrap()).unwrap();
        let made = place(&snapshot, &component).unwrap();
        made.solids.iter().map(|s| s.material.clone()).collect()
    };
    assert_eq!(slots.into_iter().collect::<Vec<_>>(), ["legs", "top"]);
    let set = |field: &str, value: &str| {
        env.run(
            "archbuilder.property.set",
            json!({"objects": [id.to_string()], "field": field, "value": value}),
        )
        .unwrap();
    };
    set("material", "Oak");
    set("part_materials", "legs: Steel");
    assert_eq!(
        (material("legs"), material("top")),
        ("Steel".into(), "Oak".into())
    );
    // A renamed material keeps its parts.
    env.run("archbuilder.material.create_missing", json!({}))
        .unwrap();
    env.run(
        "archbuilder.material.set",
        json!({"material": "Steel", "name": "Black steel"}),
    )
    .unwrap();
    assert_eq!(material("legs"), "Black steel");
}
