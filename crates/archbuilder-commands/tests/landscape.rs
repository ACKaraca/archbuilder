//! Pavers, watering, fences, garden walls and green roofs.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::spatial;
use archbuilder_model::types::{RAILING, RAILING_TYPE, SITE_REGION, WALL};
use common::Env;
use serde_json::json;

#[test]
fn a_fence_leaves_its_gates_open_and_goes_back_to_its_start() {
    let env = Env::new();
    let run = |params| env.run("archbuilder.site.enclose", params).unwrap().value;
    let ring = json!([[0, 0], [20, 0], [20, 10], [0, 10]]);
    let made = run(json!({"points": ring, "closed": true, "gates": [[4.0, 3.0]]}));
    assert!(
        (made["length"].as_f64().unwrap() - 57.0).abs() < 0.01,
        "{made}"
    );
    assert_eq!(spatial::objects(&env.snapshot(), RAILING).len(), 2);
    // Two leaves in the gate stand open inside, whichever way the line runs.
    for ring in [
        json!([[0, 40], [20, 40], [20, 50], [0, 50]]),
        json!([[0, 40], [0, 50], [20, 50], [20, 40]]),
    ] {
        let made = run(
            json!({"points": ring, "closed": true, "gates": [[4.0, 3.0]],
            "leaves": "hinged_double"}),
        );
        let s = env.snapshot();
        let leaves = made["leaves"].as_array().unwrap();
        assert_eq!(leaves.len(), 2);
        for leaf in leaves {
            let o = spatial::get(&s, leaf.as_str().unwrap().parse().unwrap()).unwrap();
            let c = archbuilder_model::family::loaded::Component::of(&o).unwrap();
            let corners = archbuilder_model::family::loaded::outline(&s, &c);
            let inside =
                |p: &[f64; 2]| p[0] > -0.06 && p[0] < 20.06 && p[1] > 39.94 && p[1] < 50.06;
            assert!(
                corners.len() == 4 && corners.iter().all(inside),
                "{corners:?}"
            );
        }
    }
    let types = spatial::objects(&env.snapshot(), RAILING_TYPE).len();
    // A second fence of the same sizes has the same type.
    run(json!({"points": [[0, 20], [10, 20]]}));
    assert_eq!(spatial::objects(&env.snapshot(), RAILING_TYPE).len(), types);
    let made = run(json!({"points": [[0, 30], [10, 30]], "kind": "wall", "height": 2.0}));
    assert!(
        (made["length"].as_f64().unwrap() - 10.0).abs() < 0.01,
        "{made}"
    );
    assert!(!spatial::objects(&env.snapshot(), WALL).is_empty());
    assert!(
        env.run(
            "archbuilder.site.enclose",
            json!({"points": [[0, 0], [1, 0]], "spacing": -1.0})
        )
        .is_err()
    );
}

#[test]
fn the_plant_list_holds_the_plants_alone() {
    let env = Env::new();
    let run = |command: &str, params| env.run(command, params).unwrap().value;
    let loaded = run(
        "archbuilder.family.load_library",
        json!({"families": ["shrub", "bollard"]}),
    );
    for (family, x) in [(0, 0.0), (0, 3.0), (1, 6.0)] {
        let kind = loaded["families"][family]["types"][0]["id"].clone();
        run(
            "archbuilder.component.place",
            json!({"type": kind, "point": [x, 0.0]}),
        );
    }
    run(
        "archbuilder.schedule.create",
        json!({"name": "Plants", "category": "components", "fields": ["type", "count"],
               "filter": "outdoor == \"Plant\"", "itemized": false}),
    );
    let snapshot = env.snapshot();
    let schedule = &archbuilder_model::schedule::all(&snapshot)[0];
    let table = archbuilder_model::schedule::table(&snapshot, schedule).unwrap();
    assert_eq!(table.rows.len(), 1, "{table:?}");
}

#[test]
fn a_region_keeps_its_works_and_a_roof_is_made_green_once() {
    let env = Env::new();
    let run = |command: &str, params| env.run(command, params).unwrap().value;
    run(
        "archbuilder.site_region.create",
        json!({"points": [[0, 0], [10, 0], [10, 5], [0, 5]], "material": "Grass"}),
    );
    let region = spatial::objects(&env.snapshot(), SITE_REGION)[0]
        .id
        .to_string();
    let works = || {
        let s = env.snapshot();
        let o = &spatial::objects(&s, SITE_REGION)[0];
        archbuilder_model::site_region::Region::from_values(&o.values)
            .unwrap()
            .works
    };
    run(
        "archbuilder.site.set_works",
        json!({"regions": [region], "paving": {"length": 0.2, "width": 0.1, "pattern": "half"},
               "watering": {"way": "drip"}}),
    );
    assert!(works().paving.is_some() && works().watering.is_some());
    run("archbuilder.site.set_works", json!({"regions": [region]}));
    assert!(works().paving.is_none() && works().watering.is_none());
    let floor = run(
        "archbuilder.floor.create",
        json!({"points": [[0, 0], [8, 0], [8, 6], [0, 6]]}),
    )["floor"]
        .clone();
    let green = |kind: &str| {
        run(
            "archbuilder.roof.make_green",
            json!({"objects": [floor], "kind": kind}),
        )
    };
    green("extensive");
    let types = env.snapshot().len();
    green("extensive");
    assert_eq!(env.snapshot().len(), types);
}
