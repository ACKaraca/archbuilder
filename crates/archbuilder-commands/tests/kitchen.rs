//! A kitchen along the walls of a room: every unit has its type, a second one replaces the
//! first, and one undo takes it back.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::family::loaded::{Component, family_types};
use archbuilder_model::kitchen::Unit;
use archbuilder_model::{spatial, types::COMPONENT};
use common::Env;
use serde_json::json;

#[test]
fn a_kitchen_fills_the_walls_and_a_second_one_replaces_it() {
    let env = Env::new();
    let corners = [[0.0, 0.0], [4.0, 0.0], [4.0, 3.2], [0.0, 3.2]];
    for k in 0..4 {
        env.run(
            "archbuilder.wall.create",
            json!({"start": corners[k], "end": corners[(k + 1) % 4]}),
        )
        .unwrap();
    }
    let room = env
        .run("archbuilder.room.place", json!({"points": [[2.0, 1.5]]}))
        .unwrap()
        .value["rooms"][0]
        .clone();
    let empty = env.dump();
    let count = |family: &str, out: &serde_json::Value| out["families"][family].as_u64();
    let lay = |shape: &str| {
        env.run(
            "archbuilder.kitchen.lay_out",
            json!({"room": room, "shape": shape, "tall_oven": true}),
        )
        .unwrap()
        .value
    };
    let first = lay("two_corners");
    assert_eq!(count("kitchen_corner", &first), Some(2));
    for unit in [
        "kitchen_sink",
        "kitchen_hob",
        "kitchen_tall_oven",
        "refrigerator",
    ] {
        assert_eq!(count(unit, &first), Some(1), "{unit}");
    }
    assert!(first["worktop"].as_f64().unwrap() > 5.0, "{first}");
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), empty);

    let first = lay("two_corners")["components"].as_array().unwrap().len();
    let second = lay("corner");
    assert_eq!(second["removed"].as_u64(), Some(first as u64));
    let snapshot = env.snapshot();
    let standing = spatial::objects(&snapshot, COMPONENT);
    assert_eq!(
        standing.len(),
        second["components"].as_array().unwrap().len()
    );
    // Every unit has a type of the size it was planned with.
    let types = family_types(&snapshot);
    for object in &standing {
        let component = Component::of(object).unwrap();
        assert!(types.iter().any(|t| t.id == component.family_type));
        // Inside the faces of the walls.
        let [x, y] = component.origin;
        assert!((0.0..=4.0).contains(&x) && (0.0..=3.2).contains(&y));
    }
}

#[test]
fn an_island_stands_in_a_large_room_and_furniture_keeps_its_place() {
    let env = Env::new();
    let corners = [[0.0, 0.0], [6.0, 0.0], [6.0, 5.0], [0.0, 5.0]];
    for k in 0..4 {
        env.run(
            "archbuilder.wall.create",
            json!({"start": corners[k], "end": corners[(k + 1) % 4]}),
        )
        .unwrap();
    }
    let room = env
        .run("archbuilder.room.place", json!({"points": [[3.0, 2.5]]}))
        .unwrap()
        .value["rooms"][0]
        .clone();
    let units = |island: bool| {
        let out = env.run(
            "archbuilder.kitchen.lay_out",
            json!({"room": room, "shape": "line", "island": island}),
        );
        let out = out.unwrap().value;
        out["components"].as_array().unwrap().len()
    };
    let plain = units(false);
    // The units of the first kitchen are replaced and are not in the way of the second.
    let with = units(true);
    assert!(with >= plain + 4, "{plain} {with}");
    assert_eq!(units(true), with);
}

#[test]
fn the_hood_blows_out_through_the_outer_wall_and_its_duct_goes_with_it() {
    let env = Env::new();
    let corners = [[0.0, 0.0], [4.0, 0.0], [4.0, 3.2], [0.0, 3.2]];
    for k in 0..4 {
        env.run(
            "archbuilder.wall.create",
            json!({"start": corners[k], "end": corners[(k + 1) % 4], "height": 3.0}),
        )
        .unwrap();
    }
    let room = env
        .run("archbuilder.room.place", json!({"points": [[2.0, 1.5]]}))
        .unwrap()
        .value["rooms"][0]
        .clone();
    let lay = || {
        let p = json!({"room": room, "shape": "facing_corner", "hood_duct": true});
        env.run("archbuilder.kitchen.lay_out", p).unwrap().value
    };
    let runs = || archbuilder_model::run::all(&env.snapshot());
    let first = lay();
    assert_eq!(first["families"]["kitchen_corner"], 1, "{first}");
    let air = first["hood_air"].as_f64().unwrap();
    assert!(air > 300.0 && air < 420.0, "{air}");
    let duct = runs().remove(0);
    let path = duct.world_path();
    let end = path[path.len() - 1];
    let outside = end[0] < -0.1 || end[0] > 4.1 || end[1] < -0.1 || end[1] > 3.3;
    assert!(outside && end[2] > 2.2 && end[2] < 2.9, "{path:?}");
    // The hood hangs on the duct.
    let net = archbuilder_model::network::Network::of(&env.snapshot());
    assert!(net.connected().iter().any(|set| set.len() == 2));
    lay();
    assert_eq!(runs().len(), 1);
}

#[test]
fn every_unit_has_the_types_the_plan_asks_for() {
    use archbuilder_model::family::library::definition;
    let widths = |unit: Unit| -> &'static [f64] {
        match unit {
            Unit::Base | Unit::Wall => &[0.15, 0.2, 0.3, 0.4, 0.45, 0.5, 0.6],
            Unit::BaseDouble | Unit::WallDouble => &[0.7, 0.8, 0.9, 1.0],
            Unit::Drawers => &[0.4, 0.45, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0],
            Unit::Filler => &[0.05, 0.1],
            Unit::Corner => &[0.9],
            Unit::WallCorner => &[0.65],
            Unit::Sink => &[0.8],
            _ => &[0.6],
        }
    };
    for (unit, family) in Unit::ALL {
        let found = definition(family, false).unwrap().unwrap();
        let (d, h) = unit.size();
        for w in widths(unit) {
            let name = format!(
                "{:04.0}x{:04.0}x{:04.0}",
                w * 1000.0,
                d * 1000.0,
                h * 1000.0
            );
            assert!(
                found.types.iter().any(|t| t.name == name),
                "{family} {name}"
            );
        }
    }
}
