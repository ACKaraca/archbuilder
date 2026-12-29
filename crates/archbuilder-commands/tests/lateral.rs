//! Earthquake and wind: the period of a plain frame, and what makes a building irregular.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use std::f64::consts::TAU;

use common::Env;
use serde_json::{Value, json};

#[test]
fn a_frame_sways_as_its_columns_bend_and_its_faults_are_told() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    assert!(env.run("archbuilder.lateral.report", json!({})).is_err());
    let report = || run("archbuilder.lateral.report", json!({}));
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    let slab = |top: f64| {
        run(
            "archbuilder.floor.create",
            json!({"points": c, "thickness": 0.2, "offset": top}),
        );
    };
    let column = |at: [f64; 2], base: f64| {
        run(
            "archbuilder.column.create",
            json!({"at": at, "section": "40x40", "height": 3.0, "base_offset": base}),
        )["column"]
            .clone()
    };
    slab(3.0);
    for at in c {
        column(at, 0.0);
    }
    run("archbuilder.lateral.set", json!({"cracked": false}));
    let one = report();
    let level = &one["levels"][0];
    // Nothing holds the heads of the columns from turning: 3EI/h³ each.
    let e = archbuilder_model::profile::Material::Concrete.elastic_modulus();
    let k = 4.0 * 3.0 * e * 0.4_f64.powi(4) / 12.0 / 27.0;
    let mass = one["weight"].as_f64().unwrap() * 1000.0 / 9.81;
    let period = one["period"][0].as_f64().unwrap();
    let wanted = TAU * (mass / k).sqrt();
    assert!((period - wanted).abs() < 0.01 * wanted, "{period} {wanted}");
    // Slab, finishes and a third of the live load, and half of the columns.
    let weight = 60.0 * (0.2 * 2500.0 * 9.81 + 1500.0 + 600.0) + 4.0 * 0.16 * 1.5 * 2500.0 * 9.81;
    assert!((mass * 9.81 - weight).abs() < 0.05 * weight, "{one}");
    // S_DS = 1 on the plateau, R = 8: an eighth of the weight, at the only floor.
    let share = one["quake"][0].as_f64().unwrap() / one["weight"].as_f64().unwrap();
    assert!((0.1..0.2).contains(&share), "{one}");
    assert_eq!(level["findings"], json!([]), "{one}");

    // Upstairs the columns stand on the slab alone and a stiff wall holds one side.
    slab(6.0);
    for at in [[3.0, 2.0], [7.0, 2.0], [3.0, 4.0], [7.0, 4.0]] {
        column(at, 3.0);
    }
    let two = report();
    assert_eq!(two["levels"].as_array().unwrap().len(), 2, "{two}");
    assert_eq!(two["levels"][0]["hanging"].as_array().unwrap().len(), 4);
    assert!(two["period"][0].as_f64().unwrap() > period);
    let wall = run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [0.0, 6.0], "height": 6.0, "thickness": 0.2}),
    )["wall"]
        .clone();
    assert_eq!(report()["walls"], json!(0));
    let kind = {
        let snapshot = env.snapshot();
        let wall = wall.as_str().unwrap().parse().unwrap();
        let wall = archbuilder_model::spatial::get(&snapshot, wall).unwrap();
        let kind = archbuilder_model::element_type::TypeKind::Wall;
        archbuilder_model::element_type::type_of(&snapshot, kind, &wall.values)
            .unwrap()
            .id
            .to_string()
    };
    run(
        "archbuilder.type.set",
        json!({"type": kind, "core": [0, 1], "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 0.2}]}),
    );
    let held = report();
    assert_eq!(held["walls"], json!(1), "{held}");
    // Along y the wall holds one end only: the floor turns about it.
    let turn = held["levels"][0]["torsion"][1].as_f64().unwrap();
    assert!(turn > 1.5, "{held}");
    let told = held["levels"][0]["findings"].as_array().unwrap();
    assert!(told.contains(&json!("torsion")), "{held}");
    assert!(told.contains(&json!("discontinuous")), "{held}");
}
