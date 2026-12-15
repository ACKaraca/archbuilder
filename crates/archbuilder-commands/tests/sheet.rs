//! Sheets and viewports: create, change, delete, place and remove views, and the undo of each.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::sheet;
use archbuilder_model::spatial;
use archbuilder_model::types::{PLAN_VIEW, SHEET, SHEET_VIEWPORT};
use common::Env;
use serde_json::json;

fn id(outcome: &arc_command::Outcome, key: &str) -> ObjectId {
    outcome.value[key].as_str().unwrap().parse().unwrap()
}

fn plan_view(env: &Env) -> ObjectId {
    spatial::objects(&env.snapshot(), PLAN_VIEW)[0].id
}

fn sheet_made(env: &Env, number: &str) -> ObjectId {
    id(
        &env.run(
            "archbuilder.sheet.create",
            json!({"number": number, "name": "Zemin Kat Planı"}),
        )
        .unwrap(),
        "sheet",
    )
}

fn undo(env: &Env) {
    assert!(env.document.undo().wait().unwrap().value);
}

#[test]
fn a_sheet_is_created_changed_and_deleted_each_in_one_undo_step() {
    let env = Env::new();
    let a1 = sheet_made(&env, "A-101");
    let s = env.snapshot();
    let object = spatial::get(&s, a1).unwrap();
    let value = sheet::Sheet::from_values(&object.values).unwrap();
    assert_eq!(
        (value.width, value.height, value.paper.as_str()),
        (841.0, 594.0, "A1")
    );
    assert_eq!(value.name, "Zemin Kat Planı");

    env.run(
        "archbuilder.sheet.set",
        json!({"sheet": a1.to_string(), "paper": "a3", "portrait": true, "date": "2026-03-04"}),
    )
    .unwrap();
    let s = env.snapshot();
    let value = sheet::Sheet::from_values(&spatial::get(&s, a1).unwrap().values).unwrap();
    assert_eq!(
        (value.width, value.height, value.paper.as_str()),
        (297.0, 420.0, "A3")
    );
    assert_eq!(value.date, "2026-03-04");
    env.run(
        "archbuilder.sheet.set",
        json!({"sheet": a1.to_string(), "width": 500.0, "height": 300.0}),
    )
    .unwrap();
    let s = env.snapshot();
    let value = sheet::Sheet::from_values(&spatial::get(&s, a1).unwrap().values).unwrap();
    assert_eq!(value.paper, "Custom");

    // A number in use (whatever the case), an unknown paper and half a custom size are refused.
    assert!(
        env.run("archbuilder.sheet.create", json!({"number": "a-101"}))
            .is_err()
    );
    assert!(
        env.run(
            "archbuilder.sheet.create",
            json!({"number": "B", "paper": "B5"})
        )
        .is_err()
    );
    assert!(
        env.run(
            "archbuilder.sheet.create",
            json!({"number": "B", "width": 300.0})
        )
        .is_err()
    );
    assert!(
        env.run(
            "archbuilder.sheet.create",
            json!({"number": "B", "width": 5.0, "height": 300.0})
        )
        .is_err()
    );
    assert_eq!(spatial::objects(&env.snapshot(), SHEET).len(), 1);

    env.run("archbuilder.sheet.delete", json!({"sheet": a1.to_string()}))
        .unwrap();
    assert!(spatial::objects(&env.snapshot(), SHEET).is_empty());
    undo(&env);
    assert_eq!(spatial::objects(&env.snapshot(), SHEET).len(), 1);
    undo(&env);
    undo(&env);
    let s = env.snapshot();
    let value = sheet::Sheet::from_values(&spatial::get(&s, a1).unwrap().values).unwrap();
    assert_eq!((value.width, value.height), (841.0, 594.0));
    undo(&env);
    assert!(spatial::objects(&env.snapshot(), SHEET).is_empty());
}

#[test]
fn a_view_is_on_one_sheet_and_viewports_are_numbered_in_placing_order() {
    let env = Env::new();
    let view = plan_view(&env);
    let a1 = sheet_made(&env, "A-101");
    let a2 = sheet_made(&env, "A-102");
    let placed = env
        .run(
            "archbuilder.sheet.place_view",
            json!({"sheet": a1.to_string(), "view": view.to_string(), "x": 400.0, "y": 300.0}),
        )
        .unwrap();
    assert_eq!(placed.value["detail"], 1);
    let viewport = id(&placed, "viewport");
    // The same view on another sheet, or twice on one, is refused.
    for target in [a1, a2] {
        let error = env
            .run(
                "archbuilder.sheet.place_view",
                json!({"sheet": target.to_string(), "view": view.to_string()}),
            )
            .unwrap_err();
        assert_eq!(error.code(), "ab.model.view_on_two_sheets");
    }
    // A 3D view has no drawing on paper.
    let three = id(
        &env.run("archbuilder.view.create_3d", json!({})).unwrap(),
        "view",
    );
    let error = env
        .run(
            "archbuilder.sheet.place_view",
            json!({"sheet": a1.to_string(), "view": three.to_string()}),
        )
        .unwrap_err();
    assert_eq!(error.code(), "ab.model.viewport_view_kind");

    let section = id(
        &env.run(
            "archbuilder.view.create_section",
            json!({"start": [0.0, 0.0], "end": [10.0, 0.0]}),
        )
        .unwrap(),
        "view",
    );
    let second = env
        .run(
            "archbuilder.sheet.place_view",
            json!({"sheet": a1.to_string(), "view": section.to_string(), "title": "Kesit A"}),
        )
        .unwrap();
    assert_eq!(second.value["detail"], 2);
    let second = id(&second, "viewport");

    // Removing the first renumbers the second; undo brings both numbers back.
    env.run(
        "archbuilder.sheet.remove_view",
        json!({"viewport": viewport.to_string()}),
    )
    .unwrap();
    let details = |env: &Env| -> Vec<(ObjectId, usize)> {
        sheet::viewports(&env.snapshot(), a1)
            .iter()
            .map(|p| (p.object.id, p.detail))
            .collect()
    };
    assert_eq!(details(&env), vec![(second, 1)]);
    undo(&env);
    assert_eq!(details(&env), vec![(viewport, 1), (second, 2)]);

    env.run(
        "archbuilder.sheet.set_view",
        json!({"viewport": viewport.to_string(), "x": 10.0, "title": "Plan"}),
    )
    .unwrap();
    let s = env.snapshot();
    let v = sheet::Viewport::from_values(&spatial::get(&s, viewport).unwrap().values).unwrap();
    assert_eq!((v.x, v.y, v.title.as_str()), (10.0, 300.0, "Plan"));
    undo(&env);
    let s = env.snapshot();
    let v = sheet::Viewport::from_values(&spatial::get(&s, viewport).unwrap().values).unwrap();
    assert_eq!((v.x, v.title.as_str()), (400.0, ""));

    // Deleting the sheet takes its viewports; undo restores them, the view is never deleted.
    env.run("archbuilder.sheet.delete", json!({"sheet": a1.to_string()}))
        .unwrap();
    assert!(spatial::objects(&env.snapshot(), SHEET_VIEWPORT).is_empty());
    assert!(spatial::get(&env.snapshot(), view).is_some());
    undo(&env);
    assert_eq!(spatial::objects(&env.snapshot(), SHEET_VIEWPORT).len(), 2);
}

#[test]
fn deleting_a_placed_view_takes_its_viewport_with_it() {
    let env = Env::new();
    let section = id(
        &env.run(
            "archbuilder.view.create_section",
            json!({"start": [0.0, 0.0], "end": [10.0, 0.0]}),
        )
        .unwrap(),
        "view",
    );
    let a1 = sheet_made(&env, "A-101");
    env.run(
        "archbuilder.sheet.place_view",
        json!({"sheet": a1.to_string(), "view": section.to_string()}),
    )
    .unwrap();
    env.run(
        "archbuilder.view.delete",
        json!({"view": section.to_string()}),
    )
    .unwrap();
    assert!(spatial::objects(&env.snapshot(), SHEET_VIEWPORT).is_empty());
    undo(&env);
    assert_eq!(spatial::objects(&env.snapshot(), SHEET_VIEWPORT).len(), 1);
}
