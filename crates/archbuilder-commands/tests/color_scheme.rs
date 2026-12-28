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

    // By area in ranges, by themselves and given, with an own colour and a place on the sheet.
    let run = |params| env.run("archbuilder.view.color_rooms", params);
    let line = |params| run(params).unwrap().value["legend"][0].clone();
    let one = line(json!({"by": "area"}));
    assert!(one["value"].as_str().unwrap().ends_with(" m²"), "{one}");
    let ranged = line(json!({"bands": [10.0, 30.0]}));
    assert_eq!(ranged["value"], "10 – 30 m²");
    let key = &ranged["key"];
    let own = line(json!({"colors": [{"key": key, "color": "#ff0000"}], "legend": [12.0, 30.5]}));
    assert_eq!(own["color"], json!([1.0, 0.0, 0.0]));
    let scheme = archbuilder_model::color_scheme::of_view(&env.snapshot(), id).unwrap();
    assert_eq!(scheme.place, Some([12.0, 30.5]));
    let before = env.dump();
    for bad in [
        json!({"bands": [30.0, 10.0]}),
        json!({"legend": [1.0]}),
        json!({"colors": [{"key": "a", "color": "#12345g"}]}),
        json!({"by": "none", "legend": [1.0, 2.0]}),
    ] {
        assert!(run(bad).is_err());
    }
    assert_eq!(env.dump(), before);
    // Another value starts with its own ranges and colours; the legend stays where it is.
    run(json!({"by": "name"})).unwrap();
    let scheme = archbuilder_model::color_scheme::of_view(&env.snapshot(), id).unwrap();
    assert!(scheme.bands.is_empty() && scheme.colors.is_empty() && scheme.place.is_some());
}
