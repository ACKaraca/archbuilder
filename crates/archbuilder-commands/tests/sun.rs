//! Shadows of a plan view through the registry: on, changed, off, refused, and drawn.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::sun;
use common::Env;
use serde_json::json;

#[test]
fn shadows_turn_on_draw_and_turn_off() {
    let env = Env::new();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "height": 3.0}),
    )
    .unwrap();
    let before = env.dump();
    for params in [
        json!({"latitude": 120.0}),
        json!({"date": "2026-02-30"}),
        json!({"time": "25:00"}),
    ] {
        assert!(env.run("archbuilder.view.sun", params).is_err());
    }
    assert_eq!(env.dump(), before);

    let shown = env.run("archbuilder.view.sun", json!({})).unwrap().value;
    assert_eq!(shown["on"], true);
    assert!(shown["altitude"].as_f64().unwrap() > 60.0);
    let snapshot = env.snapshot();
    let id = shown["view"].as_str().unwrap().parse().unwrap();
    let setting = sun::of_view(&snapshot, id).unwrap();
    // At noon in the north the shadow falls to the north.
    let throw = sun::throw(&snapshot, &setting).unwrap();
    assert!(throw[1] > 0.0);
    let wall = common::walls(&env).remove(0);
    let outline = sun::shadow(&snapshot, &wall, 0.0, throw);
    assert!(outline.len() >= 4);
    let north = outline.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    assert!(north > 0.5, "{outline:?}");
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
                == Some(archbuilder_model::types::WALL)
        }),
        "the plan fills its shadows"
    );

    let night = env
        .run("archbuilder.view.sun", json!({"time": "02:00"}))
        .unwrap()
        .value;
    assert!(night["altitude"].as_f64().unwrap() < 0.0);
    let off = env.run("archbuilder.view.sun", json!({})).unwrap().value;
    assert_eq!(off["on"], false);
    assert!(sun::of_view(&env.snapshot(), id).is_none());
}

#[test]
fn a_study_is_a_sheet_with_a_plan_for_each_day_and_time() {
    use archbuilder_model::{sheet, spatial, types};
    let env = Env::new();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "height": 3.0}),
    )
    .unwrap();
    let bad = json!({"times": ["9"]});
    assert!(env.run("archbuilder.sun.study", bad).is_err());
    let made = env.run("archbuilder.sun.study", json!({})).unwrap().value;
    assert_eq!(made["views"].as_array().unwrap().len(), 9);
    let snapshot = env.snapshot();
    let placed = sheet::viewports(&snapshot, made["sheet"].as_str().unwrap().parse().unwrap());
    assert_eq!(placed.len(), 9);
    for v in made["views"].as_array().unwrap() {
        let view = v.as_str().unwrap().parse().unwrap();
        assert_eq!(
            spatial::type_of(&snapshot, view).as_deref(),
            Some(types::PLAN_VIEW)
        );
        let sun = sun::of_view(&snapshot, view).unwrap();
        assert!([3, 6, 12].contains(&sun.date.1));
    }
}
