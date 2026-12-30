//! The fireplace leads its chimney through the floor and the roof; the pool holds its water.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::family::loaded::{Component, place};
use archbuilder_model::{spatial, types};
use common::Env;
use serde_json::{Value, json};

#[test]
fn a_chimney_goes_through_what_is_over_it() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let snapshot = env.snapshot();
    let building = spatial::buildings(&snapshot)[0].id;
    let storeys: Vec<String> = spatial::storeys(&snapshot, building)
        .iter()
        .map(|s| s.storey.id.to_string())
        .collect();
    let c = [[0.0, 0.0], [8.0, 0.0], [8.0, 6.0], [0.0, 6.0]];
    for storey in &storeys[..2] {
        for k in 0..4 {
            run(
                "archbuilder.wall.create",
                json!({"start": c[k], "end": c[(k + 1) % 4], "storey": storey, "height": 3.0,
                    "thickness": 0.2}),
            );
        }
    }
    let outside = env.run("archbuilder.fireplace.place", json!({"point": [4.0, 3.0]}));
    outside.unwrap_err();
    let on =
        |storey: &str| json!({"point": [4.0, 0.3], "storey": storey, "width": 0.8, "height": 0.7});
    run(
        "archbuilder.floor.create",
        json!({"points": c, "storey": storeys[1]}),
    );
    run(
        "archbuilder.roof.create",
        json!({"points": c, "storey": storeys[1]}),
    );
    let made = run("archbuilder.fireplace.place", on(&storeys[0]));
    assert_eq!(made["openings"].as_array().unwrap().len(), 2, "{made}");
    assert_eq!(made["low"], json!(false));
    let flue = [0, 1].map(|i| made["flue"][i].as_f64().unwrap());
    let area = flue[0] * flue[1];
    assert!((0.056..0.075).contains(&area), "{flue:?}");
    // 0.56 m² at 0.2 m/s.
    assert!((made["air"].as_f64().unwrap() - 403.2).abs() < 0.1);
    let top = made["top"].as_f64().unwrap();
    assert!(top > 4.6, "{top}");
    // Without a chimney nothing is cut.
    let mut plain = on(&storeys[1]);
    plain["no_chimney"] = json!(true);
    let made = run("archbuilder.fireplace.place", plain);
    assert!(made["openings"].as_array().unwrap().is_empty());
}

#[test]
fn a_pool_hangs_in_the_terrace_and_holds_its_water() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    run(
        "archbuilder.floor.create",
        json!({"points": [[-3.0, -3.0], [13.0, -3.0], [13.0, 8.0], [-3.0, 8.0]]}),
    );
    // The outline may run either way round.
    let outline = json!([[0.0, 0.0], [0.0, 5.0], [10.0, 5.0], [10.0, 0.0]]);
    let made = run(
        "archbuilder.pool.create",
        json!({"points": outline, "depth": 1.6}),
    );
    assert!((made["volume"].as_f64().unwrap() - 75.0).abs() < 1.0e-6);
    assert!((made["flow"].as_f64().unwrap() - 12.5).abs() < 1.0e-6);
    assert_eq!(made["openings"].as_array().unwrap().len(), 1);
    assert_eq!(made["elements"].as_array().unwrap().len(), 6);
    let snapshot = env.snapshot();
    assert_eq!(spatial::objects(&snapshot, types::WALL).len(), 4);
    let name = |o: &arc_doc::Object| types::text(&o.values, 0).map(str::to_owned);
    let materials = spatial::objects(&snapshot, types::MATERIAL);
    assert!(
        materials
            .iter()
            .any(|m| name(m).as_deref() == Some("Water"))
    );
    for refused in [
        json!({"points": [[0.0, 0.0], [0.5, 0.0], [0.5, 0.5]]}),
        json!({"points": outline, "depth": 0.0}),
        // No room for seven treads across half a meter.
        json!({"points": [[0.0, 0.0], [8.0, 0.0], [8.0, 0.5], [0.0, 0.5]], "steps": true}),
    ] {
        env.run("archbuilder.pool.create", refused).unwrap_err();
    }
    // Eight risers of 20 cm at the middle of the first side, whichever way the outline runs.
    let made = run(
        "archbuilder.pool.create",
        json!({"points": [[20.0, 0.0], [20.0, 5.0], [30.0, 5.0], [30.0, 0.0]], "depth": 1.6, "steps": true}),
    );
    let steps = made["elements"].as_array().unwrap().last().unwrap().clone();
    let id = steps.as_str().unwrap().parse().unwrap();
    let snapshot = env.snapshot();
    let component = Component::of(&spatial::get(&snapshot, id).unwrap()).unwrap();
    let solids = place(&snapshot, &component).unwrap().solids;
    assert_eq!(solids.len(), 7);
    let boxes = solids.iter().map(|s| s.solid.bounding_box());
    let far = boxes.clone().map(|b| b.max()[0]).fold(f64::MIN, f64::max);
    let top = boxes.clone().map(|b| b.max()[2]).fold(f64::MIN, f64::max);
    let low = boxes.map(|b| b.min()[1]).fold(f64::MAX, f64::min);
    assert!(
        (far - 22.105).abs() < 1.0e-6 && (top + 0.2).abs() < 1.0e-6,
        "{far} {top}"
    );
    assert!((low - 1.5).abs() < 1.0e-6, "{low}");
}
