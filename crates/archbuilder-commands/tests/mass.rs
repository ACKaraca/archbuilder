//! Concept masses through the registry: create, floor area, build, copy, undo and refusal.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_command::{Invocation, Invoker};
use archbuilder_model::spatial;
use archbuilder_model::types::{FLOOR, MASS, ROOF, WALL};
use common::Env;
use serde_json::json;

fn count(env: &Env, key: &str) -> usize {
    spatial::objects(&env.snapshot(), key).len()
}

#[test]
fn a_mass_measures_its_storeys_and_builds_walls_floors_and_a_roof() {
    let env = Env::new();
    let square = json!([[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]]);
    let before = env.dump();
    for params in [
        json!({"points": [[0.0, 0.0], [10.0, 0.0]]}),
        json!({"points": [[0.0, 0.0], [10.0, 6.0], [10.0, 0.0], [0.0, 6.0]]}),
        json!({"points": square, "height": 0.1}),
    ] {
        assert!(env.run("archbuilder.mass.create", params).is_err());
    }
    assert!(env.run("archbuilder.mass.build", json!({})).is_err());
    assert_eq!(env.dump(), before);

    let made = env
        .run(
            "archbuilder.mass.create",
            json!({"points": square, "height": 6.0}),
        )
        .unwrap()
        .value;
    assert_eq!(made["footprint"].as_f64(), Some(60.0));
    assert!(made["gross_floor_area"].as_f64().unwrap() >= 60.0);
    let with_mass = env.dump();
    let built = env
        .run("archbuilder.mass.build", json!({"mass": made["mass"]}))
        .unwrap()
        .value;
    let floors = built["floors"].as_array().unwrap().len();
    assert!(floors >= 1);
    assert_eq!(count(&env, FLOOR), floors);
    assert_eq!(count(&env, WALL), 4 * floors);
    assert_eq!(count(&env, ROOF), 1);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), with_mass);

    env.run(
        "archbuilder.modify.copy",
        json!({"objects": [made["mass"]], "displacement": [20.0, 0.0]}),
    )
    .unwrap();
    assert_eq!(count(&env, MASS), 2);
    env.document.undo().wait().unwrap();
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

fn square(x: f64, y: f64, w: f64, d: f64) -> serde_json::Value {
    json!([[x, y], [x + w, y], [x + w, y + d], [x, y + d]])
}

#[test]
fn a_side_is_pushed_square_to_itself_and_never_through_the_mass() {
    let env = Env::new();
    let made = env
        .run(
            "archbuilder.mass.create",
            json!({"points": square(0.0, 0.0, 10.0, 6.0), "height": 6.0}),
        )
        .unwrap()
        .value;
    let before = env.dump();
    let push =
        |at: [f64; 2], to: [f64; 2]| env.run("archbuilder.mass.push", json!({"at": at, "to": to}));
    assert!(push([5.0, 3.0], [5.0, 9.0]).is_err(), "no side is near");
    assert!(
        push([10.0, 3.0], [-1.0, 3.0]).is_err(),
        "through the other side"
    );
    assert_eq!(env.dump(), before);
    let pushed = push([10.0, 3.0], [12.0, 4.0]).unwrap().value;
    assert_eq!(pushed["mass"], made["mass"]);
    assert!((pushed["distance"].as_f64().unwrap() - 2.0).abs() < 1.0e-9);
    assert!((pushed["footprint"].as_f64().unwrap() - 72.0).abs() < 1.0e-9);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn a_tapered_mass_builds_leaning_walls_and_a_void_cuts_the_floors() {
    let env = Env::new();
    let made = env
        .run(
            "archbuilder.mass.create",
            json!({"points": square(0.0, 0.0, 10.0, 10.0), "height": 3.0, "top_size": 0.8}),
        )
        .unwrap()
        .value;
    let side = env
        .run("archbuilder.mass.wall", json!({"at": [5.0, 0.0]}))
        .unwrap()
        .value;
    let walls = side["walls"].as_array().unwrap();
    assert!(!walls.is_empty());
    let snapshot = env.snapshot();
    let wall = spatial::objects(&snapshot, WALL).remove(0);
    let wall = archbuilder_model::wall::Wall::from_values(&wall.values).unwrap();
    assert!(wall.leans(), "{:?}", wall.lean);
    env.document.undo().wait().unwrap();

    let full = made["gross_floor_area"].as_f64().unwrap();
    env.run(
        "archbuilder.mass.create",
        json!({"points": square(3.0, 3.0, 2.0, 2.0), "height": 3.0, "void": true}),
    )
    .unwrap();
    let mass = spatial::objects(&env.snapshot(), MASS)
        .into_iter()
        .find(|o| made["mass"] == json!(o.id.to_string()))
        .unwrap();
    let cut = archbuilder_model::mass::gross_area(&env.snapshot(), &mass);
    assert!(cut < full - 3.9, "{cut} of {full}");
    let built = env
        .run("archbuilder.mass.build", json!({"mass": made["mass"]}))
        .unwrap()
        .value;
    // Four sides outside and four around the void.
    assert_eq!(built["walls"].as_array().unwrap().len() % 8, 0);
}

#[test]
fn masses_that_overlap_build_as_one_with_a_terrace_on_the_lower_top() {
    let env = Env::new();
    let mut ids = Vec::new();
    for (points, height) in [
        (square(0.0, 0.0, 10.0, 10.0), 3.0),
        (square(5.0, 0.0, 10.0, 10.0), 6.0),
    ] {
        let made = env
            .run(
                "archbuilder.mass.create",
                json!({"points": points, "height": height}),
            )
            .unwrap();
        ids.push(made.value["mass"].clone());
    }
    let selection = ids.iter().map(|id| id.as_str().unwrap().parse().unwrap());
    let invocation = Invocation {
        seed: 7,
        selection: selection.collect(),
        ..Invocation::new("archbuilder.mass.build", json!({}))
    };
    let built = Invoker::new(&env.registry)
        .invoke(&env.document, &env.session, invocation)
        .unwrap()
        .value;
    assert!(built["roof"].is_string());
    assert!(built["more_roofs"].as_array().unwrap().is_empty());
    let floors: Vec<f64> = spatial::objects(&env.snapshot(), FLOOR)
        .iter()
        .filter_map(|o| archbuilder_model::floor::Floor::from_values(&o.values))
        .map(|f| {
            let points: Vec<[f64; 2]> = f.vertices.iter().map(|v| v.point).collect();
            archbuilder_model::floor::signed_area(&points).abs()
        })
        .collect();
    assert!(
        floors.iter().any(|a| (a - 50.0).abs() < 1.0e-6),
        "{floors:?}"
    );
    assert!(
        floors.iter().any(|a| (a - 150.0).abs() < 1.0e-6),
        "{floors:?}"
    );
}

#[test]
fn a_top_with_a_narrow_notch_is_closed_by_a_level_slab() {
    let env = Env::new();
    let mut ids = Vec::new();
    for (points, height, void) in [
        (square(0.0, 0.0, 10.0, 12.0), 3.0, false),
        (square(2.0, -1.0, 1.0, 6.0), 9.0, true),
    ] {
        let made = env
            .run(
                "archbuilder.mass.create",
                json!({"points": points, "height": height, "void": void}),
            )
            .unwrap();
        ids.push(made.value["mass"].clone());
    }
    let built = env.run("archbuilder.mass.build", json!({"mass": ids[0]}));
    let built = built.unwrap().value;
    assert!(built["roof"].is_null());
    assert!(built["floors"].as_array().unwrap().len() >= 2);
}

#[test]
fn a_mass_is_pulled_paneled_framed_and_built() {
    let env = Env::new();
    let mass = env
        .run(
            "archbuilder.mass.create",
            json!({"points": [[0.0, 0.0], [12.0, 0.0], [12.0, 9.0], [0.0, 9.0]], "height": 6.0}),
        )
        .unwrap()
        .value["mass"]
        .clone();
    let volume = |params: serde_json::Value| {
        let made = env.run("archbuilder.mass.pull", params).unwrap().value;
        (
            made["pulls"].as_u64().unwrap(),
            made["volume"].as_f64().unwrap(),
        )
    };
    let at = [6.0, 0.0, 3.0];
    let out = volume(json!({"mass": mass, "at": at, "by": [0.0, -2.0, 0.0], "reach": 4.0}));
    assert_eq!(out.0, 1);
    assert!(out.1 > 648.0 + 10.0, "{out:?}");
    // At the same place the pull is replaced and keeps its reach.
    let less = volume(json!({"mass": mass, "at": at, "by": [0.0, -1.0, 0.0]}));
    assert!(less.0 == 1 && less.1 < out.1 && less.1 > 650.0, "{less:?}");
    // Through the other side is refused, and so is a pull without a place.
    for params in [
        json!({"mass": mass, "at": at, "by": [0.0, 60.0, 0.0], "reach": 60.0}),
        json!({"mass": mass}),
        json!({"mass": mass, "at": at, "by": [0.0, 1.0, 0.0], "reach": 0.0}),
    ] {
        assert!(env.run("archbuilder.mass.pull", params).is_err());
    }
    let laid = env
        .run(
            "archbuilder.mass.panels",
            json!({"mass": mass, "width": 1.5, "height": 1.5, "pattern": "triangle"}),
        )
        .unwrap()
        .value;
    assert!(laid["panels"].as_u64().unwrap() > 2 * 28 * 4, "{laid}");
    assert!(laid["warp"].as_f64().unwrap() < 1.0e-6, "{laid}");
    let laid = env
        .run(
            "archbuilder.mass.panels",
            json!({"mass": mass, "pattern": "grid"}),
        )
        .unwrap()
        .value;
    assert!(laid["warp"].as_f64().unwrap() > 1.0e-4, "{laid}");
    // The members lie on the grid of the panels, behind them.
    let framed = env
        .run("archbuilder.frame.set", json!({"hosts": [mass]}))
        .unwrap()
        .value;
    assert!(framed["members"].as_u64().unwrap() > 200, "{framed}");
    // The bent storeys get floors, and walls short enough to build.
    let built = env
        .run(
            "archbuilder.mass.build",
            json!({"mass": mass, "parts": ["walls", "floors"]}),
        )
        .unwrap()
        .value;
    let (walls, floors) = (
        built["walls"].as_array().unwrap().len(),
        built["floors"].as_array().unwrap().len(),
    );
    assert!(
        floors >= 1 && walls > 4 * floors && walls < 24 * floors,
        "{walls} {floors}"
    );
    let gone = volume(json!({"mass": mass, "clear": true}));
    assert!(gone.0 == 0 && (gone.1 - 648.0).abs() < 1.0e-6, "{gone:?}");
    let off = env
        .run(
            "archbuilder.mass.panels",
            json!({"mass": mass, "remove": true}),
        )
        .unwrap()
        .value;
    assert_eq!(off["panels"].as_u64(), Some(0));
}
