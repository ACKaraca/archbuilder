//! The upkeep of the equipment and the data sheet of a room.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use arc_base::Cancel;
use archbuilder_model::drawing::view_drawing;
use archbuilder_model::schedule;
use archbuilder_model::types::{GRID, PLAN_VIEW, ROOM, SHEET_VIEWPORT};
use archbuilder_model::{model_view, sheet, spatial};
use common::Env;
use serde_json::{Value as Json, json};

fn id(value: &Json) -> String {
    value.as_str().unwrap().to_owned()
}

/// An environment with a room of 5 by 4 m and a component in it and one outside.
fn room_with_equipment() -> (Env, String, [String; 2]) {
    let env = Env::new();
    for (a, b) in [
        ([0.0, 0.0], [5.0, 0.0]),
        ([5.0, 0.0], [5.0, 4.0]),
        ([5.0, 4.0], [0.0, 4.0]),
        ([0.0, 4.0], [0.0, 0.0]),
    ] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "height": 3.0}),
        )
        .unwrap();
    }
    env.run("archbuilder.room.place", json!({"points": [[2.0, 2.0]]}))
        .unwrap();
    let loaded = env
        .run("archbuilder.family.load_services", json!({}))
        .unwrap();
    let family = id(&loaded.value["families"][0]["types"][0]["id"]);
    let place = |x: f64| {
        let made = env
            .run(
                "archbuilder.component.place",
                json!({"point": [x, 2.0], "type": family}),
            )
            .unwrap();
        id(&made.value["component"])
    };
    let parts = [place(3.0), place(9.0)];
    let room = spatial::objects(&env.snapshot(), ROOM)[0].id.to_string();
    (env, room, parts)
}

#[test]
fn services_are_listed_by_the_day_they_are_due() {
    let (env, _, [inside, outside]) = room_with_equipment();
    let set = |component: &str, more: Json| {
        let mut params = more;
        params["components"] = json!([component]);
        env.run("archbuilder.maintenance.set", params)
    };
    set(&outside, json!({"installed": "2026-01-31", "months": 12})).unwrap();
    set(
        &inside,
        json!({"serial": "SN-1", "last": "2026-08-31", "months": 1, "note": "Filter"}),
    )
    .unwrap();
    assert!(set(&inside, json!({"last": "31.08.2026"})).is_err());

    let report = |p: Json| env.run("archbuilder.maintenance.report", p).unwrap().value;
    let all = report(json!({}));
    assert_eq!(all["components"][0]["component"], json!(inside));
    assert_eq!(all["components"][0]["next"], json!("2026-09-30"));
    assert_eq!(all["components"][0]["room"], json!("101 Room"));
    assert_eq!(all["components"][1]["next"], json!("2027-01-31"));
    assert_eq!(all["components"][1]["room"], Json::Null);
    let due = report(json!({"until": "2026-12-31"}));
    assert_eq!(due["components"].as_array().unwrap().len(), 1);

    // Nothing kept is nothing known.
    set(&outside, json!({"installed": "", "months": 0})).unwrap();
    let left = report(json!({}));
    assert_eq!(left["components"].as_array().unwrap().len(), 1);
}

#[test]
fn a_room_gets_a_sheet_with_its_drawings_and_lists() {
    let (env, room, _) = room_with_equipment();
    env.run(
        "archbuilder.grid.create",
        json!({"start": [2.5, -9.0], "end": [2.5, 9.0]}),
    )
    .unwrap();
    let made = env
        .run("archbuilder.room.draw_sheet", json!({"rooms": [room]}))
        .unwrap();
    let snapshot = env.snapshot();
    let first = made.value["sheets"][0].as_str().unwrap().parse().unwrap();
    // The plan and the four sides.
    assert_eq!(spatial::children(&snapshot, SHEET_VIEWPORT, first).len(), 5);
    let lists: Vec<_> = schedule::all(&snapshot)
        .iter()
        .map(|s| schedule::table(&snapshot, s).unwrap())
        .collect();
    assert_eq!(lists.len(), 3);
    assert!(lists.iter().all(|t| t.rows.len() == 1), "{lists:?}");
    // No line of a grid runs through the sides.
    let grid = spatial::objects(&snapshot, GRID)[0].id;
    for side in model_view::all(&snapshot) {
        let drawn = view_drawing(&snapshot, &side, &Cancel::new());
        assert!(drawn.is_none_or(|d| d.primitives.iter().all(|p| p.source != grid)));
    }
    // The plan marks the four sides, unless it is cut above the room.
    let plan = spatial::objects(&snapshot, PLAN_VIEW)
        .iter()
        .map(|v| v.id)
        .find(|v| sheet::viewport_of_view(&snapshot, *v).is_some())
        .unwrap();
    let building = spatial::buildings(&snapshot)[0].id;
    let marks = |env: &Env| model_view::markers(&env.snapshot(), building, Some(plan)).len();
    assert_eq!(marks(&env), 4);
    env.run(
        "archbuilder.view.set",
        json!({"view": plan.to_string(), "field": "cut", "value": 9.0}),
    )
    .unwrap();
    assert_eq!(marks(&env), 0);

    // Again: the sides stay on the first sheet.
    let again = env
        .run("archbuilder.room.draw_sheet", json!({"rooms": [room]}))
        .unwrap();
    let snapshot = env.snapshot();
    let second = again.value["sheets"][0].as_str().unwrap().parse().unwrap();
    assert_eq!(
        spatial::children(&snapshot, SHEET_VIEWPORT, second).len(),
        1
    );
    assert!(sheet::viewport_of_view(&snapshot, first).is_none());
}
