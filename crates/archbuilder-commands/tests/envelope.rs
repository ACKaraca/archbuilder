//! Build-ups against cold, damp and noise, and the walls and slabs between rooms.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use common::Env;
use serde_json::{Value, json};

#[test]
fn walls_between_dwellings_are_held_against_the_sound_wanted() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    for k in 0..4 {
        run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4], "height": 3.0, "thickness": 0.2}),
        );
    }
    let middle = run(
        "archbuilder.wall.create",
        json!({"start": [5.0, 0.0], "end": [5.0, 6.0], "height": 3.0, "thickness": 0.2}),
    )["wall"]
        .clone();
    let rooms = run(
        "archbuilder.room.place",
        json!({"points": [[2.5, 3.0], [7.5, 3.0]]}),
    )["rooms"]
        .clone();
    let generic = {
        let snapshot = env.snapshot();
        let wall = middle.as_str().unwrap().parse().unwrap();
        let wall = archbuilder_model::spatial::get(&snapshot, wall).unwrap();
        let kind = archbuilder_model::element_type::TypeKind::Wall;
        archbuilder_model::element_type::type_of(&snapshot, kind, &wall.values)
            .unwrap()
            .id
            .to_string()
    };
    run(
        "archbuilder.type.set",
        json!({"type": generic, "core": [0, 1], "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 0.2}]}),
    );
    run("archbuilder.material.create_missing", json!({}));
    let report = || run("archbuilder.envelope.report", json!({}));
    let first = report();
    let between = first["between"].as_array().unwrap();
    assert_eq!(between.len(), 1, "{first}");
    assert_eq!(between[0]["element"], middle);
    assert_eq!(between[0]["apart"], json!(false));
    let bare = between[0]["sound"].as_f64().unwrap();

    for (room, name) in rooms.as_array().unwrap().iter().zip(["Flat 1", "Flat 2"]) {
        run(
            "archbuilder.property.set",
            json!({"objects": [room], "field": "department", "value": name}),
        );
    }
    run("archbuilder.envelope.set", json!({"sound": bare}));
    let told = report()["between"][0].clone();
    assert_eq!(
        (&told["apart"], &told["enough"]),
        (&json!(true), &json!(true))
    );
    // A door lets more through than the wall.
    run(
        "archbuilder.door.place",
        json!({"wall": middle, "distance": 3.0, "width": 0.9, "height": 2.1}),
    );
    let told = report()["between"][0].clone();
    assert_eq!(told["enough"], json!(false), "{told}");
    assert!(told["sound"].as_f64().unwrap() < bare);
    assert!(
        env.run("archbuilder.envelope.set", json!({"humidity": 5}))
            .is_err()
    );
}

#[test]
fn a_building_is_held_against_the_values_of_its_climate_zone() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    for k in 0..4 {
        run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4]}),
        );
    }
    let check = || run("archbuilder.envelope.insulation", json!({}));
    assert_eq!(check()["zone"], Value::Null);
    run(
        "archbuilder.project.set_info",
        json!({"address": "Kadıköy, İstanbul"}),
    );
    assert_eq!(check()["zone"], json!(3));
    run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}));
    let first = check();
    let parts = first["parts"].as_array().unwrap();
    let wall = parts.iter().find(|p| p["part"] == "wall").unwrap();
    assert_eq!(wall["limit"], json!(0.4), "{first}");
    assert!(first["heating"].as_f64().unwrap() > 0.0, "{first}");
    assert_eq!(first["energy_limit"], json!(80.0));

    run(
        "archbuilder.envelope.set",
        json!({"zone": 5, "usage": "school"}),
    );
    let cold = check();
    assert_eq!(cold["energy_limit"], json!(60.0));
    let wall = cold["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["part"] == "wall")
        .unwrap();
    assert_eq!(wall["limit"], json!(0.25));
    // The thickness told is what brings the wall to the limit.
    if let (Some(u), Some(missing)) = (wall["u"].as_f64(), wall["missing"].as_f64()) {
        assert!((1.0 / (1.0 / u + missing / 0.035) - 0.25).abs() < 1.0e-9);
    }
    for wrong in [json!({"zone": 7}), json!({"usage": "castle"})] {
        assert!(env.run("archbuilder.envelope.set", wrong).is_err());
    }
}

#[test]
fn a_balcony_is_a_thermal_bridge() {
    use archbuilder_model::{element_type, spatial, types};

    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let snapshot = env.snapshot();
    let storeys = spatial::storeys(&snapshot, spatial::buildings(&snapshot)[0].id);
    let storeys: Vec<String> = storeys.iter().map(|s| s.storey.id.to_string()).collect();
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    let mut walls = Vec::new();
    for storey in &storeys[..2] {
        for k in 0..4 {
            walls.push(
                run(
                    "archbuilder.wall.create",
                    json!({"start": c[k], "end": c[(k + 1) % 4], "storey": storey}),
                )["wall"]
                    .clone(),
            );
        }
        run(
            "archbuilder.room.place",
            json!({"points": [[5.0, 3.0]], "storey": storey}),
        );
    }
    // The upper floor goes three meters on beyond the wall at x = 10.
    run(
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [13.0, 0.0], [13.0, 6.0], [0.0, 6.0]], "storey": storeys[1]}),
    );
    run(
        "archbuilder.window.place",
        json!({"wall": walls[0], "distance": 3.0, "width": 1.5, "height": 1.4, "sill": 0.9}),
    );
    // The walls get their insulation outside, the floor is bare concrete.
    let concrete = json!({"function": "structure", "material": "Concrete", "thickness": 0.2});
    let wool = json!({"function": "thermal", "material": "Mineral wool", "thickness": 0.08});
    let snapshot = env.snapshot();
    for (kind, layers, core) in [
        (types::WALL, json!([wool, concrete]), [1, 2]),
        (types::FLOOR, json!([concrete]), [0, 1]),
    ] {
        let object = spatial::objects(&snapshot, kind)[0].clone();
        let of = element_type::type_of_object(&snapshot, &object)
            .unwrap()
            .1
            .id;
        run(
            "archbuilder.type.set",
            json!({"type": of.to_string(), "layers": layers, "core": core}),
        );
    }
    run("archbuilder.material.create_missing", json!({}));
    let found = run("archbuilder.analysis.bridges", json!({}));
    assert!(
        !found["junctions"].as_array().unwrap().is_empty(),
        "{found}"
    );
    let of = |kind: &str| {
        let all = found["junctions"].as_array().unwrap();
        all.iter()
            .find(|j| j["kind"] == kind)
            .unwrap_or(&Value::Null)
    };
    let number = |v: &Value| v.as_f64().unwrap_or_else(|| panic!("{found}"));
    let balcony = of("balcony");
    assert!((number(&balcony["length"]) - 5.8).abs() < 0.3, "{found}");
    assert!(
        (number(&of("floor_edge")["length"]) - 25.0).abs() < 1.0,
        "{found}"
    );
    assert!(number(&balcony["psi"]) > 0.0 && number(&balcony["surface"]) < 1.0);
    // Four corners through both storeys.
    assert!(number(&of("corner")["length"]) > 20.0, "{found}");
    assert!((number(&of("window")["length"]) - 5.8).abs() < 1.0e-6);
    let factor = number(&found["bridge_edge"]);
    run(
        "archbuilder.analysis.settings",
        json!({"bridge_edge": factor}),
    );
}

#[test]
fn a_wall_may_say_for_itself_that_it_bounds_no_room_and_stand_above_its_level() {
    let env = Env::new();
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    let wall = |k: usize, more: Value| {
        let mut p = json!({"start": c[k], "end": c[(k + 1) % 4], "thickness": 0.2});
        p.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        env.run("archbuilder.wall.create", p).unwrap().value["wall"].clone()
    };
    for k in 0..3 {
        wall(k, json!({}));
    }
    let open = wall(3, json!({"room_bounding": false, "top_offset": 0.25}));
    let rooms = |points: Value| env.run("archbuilder.room.place", json!({"points": points}));
    assert!(rooms(json!([[5.0, 3.0]])).is_err(), "the region is open");
    let snapshot = env.snapshot();
    let id = open.as_str().unwrap().parse().unwrap();
    let found = archbuilder_model::spatial::get(&snapshot, id).unwrap();
    assert!((archbuilder_model::wall::top_offset(&found.values) - 0.25).abs() < 1.0e-9);
    env.run(
        "archbuilder.property.set",
        json!({"objects": [open], "field": "room_bounding", "value": true}),
    )
    .unwrap();
    rooms(json!([[5.0, 3.0]])).unwrap();
}
