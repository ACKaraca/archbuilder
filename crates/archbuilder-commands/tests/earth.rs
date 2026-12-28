//! Excavations with working space, banks and backfill, roads and the maps of the ground.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::{Cancel, ObjectId};
use archbuilder_model::drawing::view_drawing;
use archbuilder_model::types::{PAD, PLAN_VIEW, STOREY};
use archbuilder_model::{ground_map, spatial, topo};
use common::Env;
use serde_json::{Value as Json, json};

fn id(value: &Json) -> ObjectId {
    value.as_str().unwrap().parse().unwrap()
}

/// 60 by 60 m of ground at `z(x)` over the corners.
fn terrain(env: &Env, west: f64, east: f64) -> ObjectId {
    let made = env
        .run(
            "archbuilder.terrain.create",
            json!({"points": [[-20, -20, west], [40, -20, east], [40, 40, east], [-20, 40, west]]}),
        )
        .unwrap();
    id(&made.value["element"])
}

/// The volume of the terrain over the height 0; its bottom is 3 m under its lowest point.
fn volume(env: &Env, terrain: ObjectId, lowest: f64) -> f64 {
    let s = env.snapshot();
    let solid = topo::solid(&s, &spatial::get(&s, terrain).unwrap()).unwrap();
    solid.volume() + 3600.0 * (lowest - 3.0)
}

fn number(value: &Json, key: &str) -> f64 {
    value[key].as_f64().unwrap()
}

#[test]
fn a_pit_has_working_space_and_banks_and_is_filled_up_again() {
    let env = Env::new();
    let none = env.run("archbuilder.site.excavate", json!({}));
    assert_eq!(none.unwrap_err().code(), "ab.cmd.nothing_sunk");
    // A raft 10 x 8 m, its underside 2 m under level ground.
    let ground = terrain(&env, 0.0, 0.0);
    let whole = volume(&env, ground, 0.0);
    env.run(
        "archbuilder.pad.create",
        json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "elevation": -2.0,
               "space": 1.0, "batter": 0.5}),
    )
    .unwrap();
    let report = env.run("archbuilder.site.earthwork", json!({})).unwrap();
    // By Steiner's formula: the area of an outline moved out by d is A + P d + pi d^2, with the
    // round corners as facets a little under it.
    let area = |d: f64| 80.0 + 36.0 * d + std::f64::consts::PI * d * d;
    let wanted = 2.0 * (area(1.0) + 4.0 * area(1.5) + area(2.0)) / 6.0;
    let cut = number(&report.value, "cut");
    assert!((cut - wanted).abs() < 0.01 * wanted, "{cut} {wanted}");
    assert!(number(&report.value, "fill").abs() < 1.0e-9);
    let less = whole - volume(&env, ground, -2.0);
    assert!((less - cut).abs() < 1.0e-6, "{less} {cut}");
}

#[test]
fn the_pit_of_a_basement_goes_around_its_walls() {
    let env = Env::new();
    let ground = terrain(&env, 0.0, 0.0);
    let whole = volume(&env, ground, 0.0);
    for (a, b) in [
        ([0, 0], [10, 0]),
        ([10, 0], [10, 8]),
        ([10, 8], [0, 8]),
        ([0, 8], [0, 0]),
    ] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "base_offset": -2.5, "height": 5.0}),
        )
        .unwrap();
    }
    let before = env.dump();
    let made = env
        .run("archbuilder.site.excavate", json!({"under": 0.0}))
        .unwrap()
        .value;
    assert_eq!(made["elements"].as_array().unwrap().len(), 1);
    let s = env.snapshot();
    let pad = topo::Pad::from_values(&spatial::get(&s, id(&made["elements"][0])).unwrap().values)
        .unwrap();
    assert!((pad.elevation + 2.5).abs() < 1.0e-9);
    // The building stands on all of it, not only on the strips of its walls.
    let inside = topo::area(&pad.boundary).abs();
    assert!((80.0..90.0).contains(&inside), "{inside}");
    // Around the building the ground is as it was; the pit counts whole.
    let less = whole - volume(&env, ground, -2.5);
    assert!((less - 2.5 * inside).abs() < 1.0e-6, "{less} {inside}");
    let (cut, back) = (number(&made, "cut"), number(&made, "back"));
    assert!((cut - back - 2.5 * inside).abs() < 1.0e-6, "{cut} {back}");
    assert!(back > 30.0);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn a_road_follows_the_ground_with_a_limited_slope() {
    let env = Env::new();
    // 20 % along x.
    let ground = terrain(&env, 0.0, 12.0);
    let road = env
        .run(
            "archbuilder.road.create",
            json!({"points": [[-15, 10], [35, 10]], "width": 5, "walk_width": 1.5, "grade": 10,
                   "material": "Asphalt"}),
        )
        .unwrap()
        .value;
    assert!((number(&road, "length") - 50.0).abs() < 1.0e-9);
    assert!(
        number(&road, "cut") > 10.0 && number(&road, "fill") > 10.0,
        "{road}"
    );
    let s = env.snapshot();
    let graded = topo::graded(&s, &spatial::get(&s, ground).unwrap()).unwrap();
    let on_axis = |x: f64| {
        let p = [x, 10.0];
        let piece = graded.pieces.iter().find(|g| topo::contains(&g.points, p));
        piece.unwrap().plane.z(p)
    };
    assert!((on_axis(30.01) - on_axis(-9.99) - 4.0).abs() < 0.05);
    // The faces cover the plan once.
    let area: f64 = graded.pieces.iter().map(|p| topo::area(&p.points)).sum();
    assert!((area - 3600.0).abs() < 1.0e-3, "{area}");
    for bad in [
        json!({"width": 0.1}),
        json!({"grade": 90}),
        json!({"radius": -1}),
    ] {
        let mut p = json!({"points": [[0, 0], [10, 0]]});
        p.as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        assert!(env.run("archbuilder.road.create", p).is_err());
    }
}

#[test]
fn a_map_of_the_ground_colors_the_plan() {
    let env = Env::new();
    terrain(&env, 0.0, 12.0);
    let s = env.snapshot();
    let storey = spatial::objects(&s, STOREY)[0].id;
    let view = spatial::children(&s, PLAN_VIEW, storey)
        .first()
        .map_or(storey, |v| v.id);
    let map = |params: Json| {
        let mut p = json!({"view": view.to_string()});
        p.as_object_mut()
            .unwrap()
            .extend(params.as_object().unwrap().clone());
        env.run("archbuilder.view.map_ground", p)
    };
    let slope = map(json!({})).unwrap().value;
    assert_eq!(slope["by"], "slope");
    assert_eq!(slope["legend"][0]["value"], "15 – 30 %");
    assert!((number(&slope["legend"][0], "area") - 3600.0).abs() < 1.0e-6);
    let made = id(&slope["view"]);
    let height = map(json!({"by": "height", "bands": [3, 6]})).unwrap().value;
    let areas: Vec<f64> = (0..3)
        .map(|k| number(&height["legend"][k], "area"))
        .collect();
    for (a, b) in areas.iter().zip([900.0, 900.0, 1800.0]) {
        assert!((a - b).abs() < 1.0e-6, "{areas:?}");
    }
    let s = env.snapshot();
    let object = spatial::get(&s, made).unwrap();
    let fills = ground_map::fills(&s, &object, ground_map::on_paper);
    assert!(fills.len() >= 3);
    let drawing = view_drawing(&s, &object, &Cancel::new()).unwrap();
    assert_eq!(drawing.primitives[..fills.len()], fills[..]);
    // Down to the west.
    let direction = map(json!({"by": "direction"})).unwrap().value;
    let named = direction["legend"][0]["value"].as_str().unwrap();
    assert!(named == "West" || named == "Batı", "{named}");
    assert_eq!(map(json!({})).unwrap().value["by"], "none");
    assert!(map(json!({"by": "wet"})).is_err());
    assert!(map(json!({"by": "slope", "bands": [6, 3]})).is_err());
    assert!(spatial::objects(&env.snapshot(), PAD).is_empty());
}
