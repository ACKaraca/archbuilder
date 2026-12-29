//! The design options side by side, and the volumes found for a site made as options.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::types::{MASS, STOREY};
use archbuilder_model::{design_option, spatial};
use common::Env;
use serde_json::{Value as Json, json};

fn near(value: &Json, wanted: f64, off: f64) -> bool {
    (value.as_f64().unwrap() - wanted).abs() <= off
}

#[test]
fn volumes_become_options_that_are_compared() {
    let env = Env::new();
    assert!(env.run("archbuilder.mass.explore", json!({})).is_err());
    let explored = env
        .run(
            "archbuilder.mass.explore",
            json!({
                "outline": [[0, 0], [50, 0], [50, 40], [0, 40]],
                "storeys": 5, "floor_area": 2400, "footprint": 800, "count": 4,
            }),
        )
        .unwrap()
        .value;
    assert!(explored["tried"].as_u64().unwrap() > 200, "{explored}");
    let found = explored["variants"].as_array().unwrap();
    assert_eq!(found.len(), 4);
    assert_eq!(spatial::objects(&env.snapshot(), MASS).len(), 0);

    let variants: Vec<Json> = found.iter().map(|f| f["variant"].clone()).collect();
    let before = env.snapshot();
    let made = env
        .run(
            "archbuilder.mass.add_variants",
            json!({"variants": variants, "set_name": "Volumes"}),
        )
        .unwrap()
        .value;
    assert_eq!(made["options"].as_array().unwrap().len(), 4);
    assert!(made["storeys"].as_u64().unwrap() > 0);
    // Only the volume of the option that is shown stands in the model.
    let now = env.snapshot();
    let shown = spatial::objects(&now, MASS).len();
    assert!(shown <= 2 && spatial::objects_raw(&now, MASS).len() >= 4);

    let table = env
        .run("archbuilder.design_option.compare", json!({}))
        .unwrap()
        .value;
    let rows = table["options"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    for (row, found) in rows.iter().zip(found) {
        assert_eq!(row["set"], "Volumes");
        assert_eq!(row["name"], found["variant"]["name"]);
        assert_eq!(row["storeys"], found["variant"]["storeys"]);
        assert!(
            near(&row["area"], found["area"].as_f64().unwrap(), 2.0),
            "{row} {found}"
        );
    }
    assert_eq!(table["csv"].as_str().unwrap().lines().count(), 5);
    // Comparing changes nothing, and one undo takes everything back.
    let still = design_option::visible(&env.snapshot());
    assert_eq!(still, design_option::visible(&now));
    env.document.undo().wait().unwrap();
    let after = env.snapshot();
    assert_eq!(design_option::sets(&after).len(), 0);
    let storeys = |s| spatial::objects(s, STOREY).len();
    assert_eq!(storeys(&after), storeys(&before));

    // One volume stands in the model without an option.
    let one = json!({"variants": [variants[0]]});
    let made = env.run("archbuilder.mass.add_variants", one).unwrap().value;
    assert_eq!(made["set"], Json::Null);
    let table = env
        .run("archbuilder.design_option.compare", json!({}))
        .unwrap()
        .value;
    assert_eq!(table["options"].as_array().unwrap().len(), 1);
    assert!(near(
        &table["options"][0]["area"],
        found[0]["area"].as_f64().unwrap(),
        2.0
    ));
}
