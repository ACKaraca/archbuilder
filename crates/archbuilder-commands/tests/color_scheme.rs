//! Room colour schemes through the registry: stepped, named, refused and drawn.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use common::Env;
use serde_json::json;

#[test]
fn rooms_colour_by_name_then_department_then_not_at_all() {
    let env = Env::new();
    for (start, end) in [
        ([0.0, 0.0], [6.0, 0.0]),
        ([6.0, 0.0], [6.0, 4.0]),
        ([6.0, 4.0], [0.0, 4.0]),
        ([0.0, 4.0], [0.0, 0.0]),
    ] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": end}),
        )
        .unwrap();
    }
    env.run(
        "archbuilder.room.place",
        json!({"points": [[2.0, 2.0]], "name": "Office"}),
    )
    .unwrap();
    let before = env.dump();
    assert!(
        env.run("archbuilder.view.color_rooms", json!({"by": "smell"}))
            .is_err()
    );
    assert_eq!(env.dump(), before);

    let by_name = env
        .run("archbuilder.view.color_rooms", json!({}))
        .unwrap()
        .value;
    assert_eq!(by_name["by"], "name");
    assert_eq!(by_name["legend"][0]["value"], "Office");
    let snapshot = env.snapshot();
    let id = by_name["view"].as_str().unwrap().parse().unwrap();
    let view = archbuilder_model::spatial::get(&snapshot, id).unwrap();
    let filter = archbuilder_model::plan::Filter::default();
    let built = archbuilder_model::plan::build(&snapshot, &view, &filter, &arc_base::Cancel::new());
    // The tints are filled, not only built.
    let built = built.unwrap();
    let filled = built.results()[0]
        .list
        .primitives
        .iter()
        .zip(&built.results()[0].links);
    assert!(
        filled.into_iter().any(|(_, link)| {
            archbuilder_model::spatial::type_of(&snapshot, link.source).as_deref()
                == Some(archbuilder_model::types::ROOM)
        }),
        "the plan fills its colours"
    );

    let next = env
        .run("archbuilder.view.color_rooms", json!({}))
        .unwrap()
        .value;
    assert_eq!(next["by"], "department");
    // The room has no department, so nothing is coloured.
    assert_eq!(next["legend"], json!([]));
    let off = env
        .run("archbuilder.view.color_rooms", json!({}))
        .unwrap()
        .value;
    assert_eq!(off["by"], "none");
}
