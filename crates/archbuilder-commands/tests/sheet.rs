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
    // Drawings placed without a position do not lie on top of each other.
    let s = env.snapshot();
    let at = |id| {
        let v = sheet::Viewport::from_values(&spatial::get(&s, id).unwrap().values).unwrap();
        (v.x, v.y)
    };
    assert_ne!(at(viewport), at(second));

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

fn item_ids(env: &Env, sheet: ObjectId) -> Vec<ObjectId> {
    sheet::items(&env.snapshot(), sheet)
        .iter()
        .map(|(o, _)| o.id)
        .collect()
}

#[test]
fn a_schedule_a_north_arrow_and_a_scale_bar_are_placed_changed_and_removed_with_undo() {
    let env = Env::new();
    let a1 = sheet_made(&env, "A-101");
    let view = plan_view(&env);
    let viewport = id(
        &env.run(
            "archbuilder.sheet.place_view",
            json!({"sheet": a1.to_string(), "view": view.to_string()}),
        )
        .unwrap(),
        "viewport",
    );
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Doors", "category": "doors"}),
    )
    .unwrap();
    let schedule = spatial::objects(&env.snapshot(), archbuilder_model::types::SCHEDULE)[0].id;
    let place = |params: serde_json::Value| {
        env.run("archbuilder.sheet.place_item", params)
            .map(|o| id(&o, "item"))
    };
    let table = place(json!({"sheet": a1.to_string(), "kind": "schedule",
        "schedule": schedule.to_string(), "x": 20.0, "y": 500.0, "size": 120.0}))
    .unwrap();
    let arrow = place(json!({"sheet": a1.to_string(), "kind": "north_arrow"})).unwrap();
    let bar = place(json!({"sheet": a1.to_string(), "kind": "scale_bar",
        "viewport": viewport.to_string(), "size": 10.0}))
    .unwrap();
    assert_eq!(item_ids(&env, a1), vec![table, arrow, bar]);

    // A schedule item needs a schedule, a scale bar a viewport, and the kind must be known.
    for bad in [
        json!({"sheet": a1.to_string(), "kind": "schedule"}),
        json!({"sheet": a1.to_string(), "kind": "scale_bar"}),
        json!({"sheet": a1.to_string(), "kind": "legend"}),
        json!({"sheet": a1.to_string(), "kind": "north_arrow", "size": -1.0}),
    ] {
        assert_eq!(place(bad).unwrap_err().code(), "ab.cmd.value_invalid");
    }
    // A scale bar measures a viewport of its own sheet.
    let a2 = sheet_made(&env, "A-102");
    assert_eq!(
        place(json!({"sheet": a2.to_string(), "kind": "scale_bar",
            "viewport": viewport.to_string()}))
        .unwrap_err()
        .code(),
        "ab.model.sheet_item_invalid"
    );

    env.run(
        "archbuilder.sheet.set_item",
        json!({"item": table.to_string(), "x": 55.0, "size": 90.0}),
    )
    .unwrap();
    let read = |env: &Env, item| {
        sheet::Item::from_values(&spatial::get(&env.snapshot(), item).unwrap().values).unwrap()
    };
    let moved = read(&env, table);
    assert_eq!((moved.x, moved.y, moved.size), (55.0, 500.0, 90.0));
    undo(&env);
    let back = read(&env, table);
    assert_eq!((back.x, back.size), (20.0, 120.0));

    // Removing the viewport takes the scale bar with it; undo brings it back.
    env.run(
        "archbuilder.sheet.remove_view",
        json!({"viewport": viewport.to_string()}),
    )
    .unwrap();
    assert_eq!(item_ids(&env, a1), vec![table, arrow]);
    undo(&env);
    assert_eq!(item_ids(&env, a1), vec![table, arrow, bar]);
    // Deleting the schedule takes its item.
    env.run(
        "archbuilder.schedule.delete",
        json!({"schedule": schedule.to_string()}),
    )
    .unwrap();
    assert_eq!(item_ids(&env, a1), vec![arrow, bar]);
    undo(&env);
    env.run(
        "archbuilder.sheet.remove_item",
        json!({"item": arrow.to_string()}),
    )
    .unwrap();
    assert_eq!(item_ids(&env, a1), vec![table, bar]);
    undo(&env);
    assert_eq!(item_ids(&env, a1).len(), 3);
    env.run("archbuilder.sheet.delete", json!({"sheet": a1.to_string()}))
        .unwrap();
    assert!(item_ids(&env, a1).is_empty());
    undo(&env);
    assert_eq!(item_ids(&env, a1).len(), 3);
}

#[test]
fn a_marker_shows_detail_and_sheet_of_its_view_and_follows_the_viewport() {
    let env = Env::new();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [10.0, 0.0]}),
    )
    .unwrap();
    let plan = plan_view(&env);
    let section = id(
        &env.run(
            "archbuilder.view.create_section",
            json!({"start": [5.0, -2.0], "end": [5.0, 2.0]}),
        )
        .unwrap(),
        "view",
    );
    let labels = |env: &Env| -> Vec<String> {
        sheet::marker_labels(&env.snapshot(), plan)
            .into_iter()
            .map(|l| l.text)
            .collect()
    };
    assert!(labels(&env).is_empty(), "unplaced: no reference");
    let a1 = sheet_made(&env, "A-101");
    let a2 = sheet_made(&env, "A-102");
    let place = |sheet: ObjectId, view: ObjectId| {
        id(
            &env.run(
                "archbuilder.sheet.place_view",
                json!({"sheet": sheet.to_string(), "view": view.to_string()}),
            )
            .unwrap(),
            "viewport",
        )
    };
    place(a2, plan);
    let viewport = place(a2, section);
    assert_eq!(labels(&env), ["2/A-102", "2/A-102"]);
    // One label past each end of the line, none on it.
    let ends: Vec<_> = sheet::marker_labels(&env.snapshot(), plan)
        .into_iter()
        .map(|l| (l.at, l.away))
        .collect();
    assert_eq!(ends, [([5.0, -2.0], [0.0, -1.0]), ([5.0, 2.0], [0.0, 1.0])]);
    // Moving the viewport to another sheet changes the reference.
    env.run(
        "archbuilder.sheet.remove_view",
        json!({"viewport": viewport.to_string()}),
    )
    .unwrap();
    assert!(labels(&env).is_empty());
    place(a1, section);
    assert_eq!(labels(&env), ["1/A-101", "1/A-101"]);
    undo(&env);
    undo(&env);
    assert_eq!(labels(&env), ["2/A-102", "2/A-102"]);
}

#[test]
fn a_scale_bar_length_is_round_and_fits_the_page() {
    for scale in [1.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1250.0] {
        let length = sheet::round_length(scale);
        let mm = length * 1000.0 / scale;
        assert!((30.0..=150.0).contains(&mm), "1:{scale} gives {mm} mm");
    }
}

#[test]
fn an_item_never_leaves_the_frame_of_its_sheet() {
    let env = Env::new();
    let a1 = sheet_made(&env, "A-101");
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Doors", "category": "doors"}),
    )
    .unwrap();
    let schedule = spatial::objects(&env.snapshot(), archbuilder_model::types::SCHEDULE)[0].id;
    let read = |item| {
        sheet::Item::from_values(&spatial::get(&env.snapshot(), item).unwrap().values).unwrap()
    };
    let inside = |item| {
        let frame = archbuilder_model::sheet_layout::frame(841.0, 594.0);
        let e = archbuilder_model::sheet_layout::extent(&env.snapshot(), &read(item));
        e[0] >= frame[0] && e[1] >= frame[1] && e[2] <= frame[2] && e[3] <= frame[3]
    };
    // Its top 15 mm above the bottom edge: the table would run past the frame; it is moved up.
    let placed = env
        .run(
            "archbuilder.sheet.place_item",
            json!({"sheet": a1.to_string(), "kind": "schedule",
                "schedule": schedule.to_string(), "x": 20.0, "y": 15.0}),
        )
        .unwrap();
    assert_eq!(placed.value["fit"], "moved");
    let table = id(&placed, "item");
    assert!(inside(table));
    assert_eq!(read(table).x, 20.0);
    // Inside already: left as asked.
    let ok = env
        .run(
            "archbuilder.sheet.place_item",
            json!({"sheet": a1.to_string(), "kind": "schedule",
                "schedule": schedule.to_string(), "x": 20.0, "y": 570.0}),
        )
        .unwrap();
    assert_eq!(ok.value["fit"], "inside");
    assert_eq!(read(id(&ok, "item")).y, 570.0);
    // A move far off the sheet stops at the frame, on both axes.
    let set = env
        .run(
            "archbuilder.sheet.set_item",
            json!({"item": table.to_string(), "x": 5000.0, "y": -300.0}),
        )
        .unwrap();
    assert_eq!(set.value["fit"], "moved");
    assert!(inside(table));
    let arrow = id(
        &env.run(
            "archbuilder.sheet.place_item",
            json!({"sheet": a1.to_string(), "kind": "north_arrow", "x": -50.0, "y": 9000.0}),
        )
        .unwrap(),
        "item",
    );
    assert!(inside(arrow));
    // A north arrow taller than the frame keeps its top left corner in it and says so.
    let tall = env
        .run(
            "archbuilder.sheet.place_item",
            json!({"sheet": a1.to_string(), "kind": "north_arrow", "size": 2000.0}),
        )
        .unwrap();
    assert_eq!(tall.value["fit"], "too_large");
}

/// Drawings placed without a position stay in the frame, clear of the title block and of each
/// other, as long as the sheet has the room.
#[test]
fn drawings_placed_one_after_the_other_find_free_places_in_the_frame() {
    use archbuilder_model::sheet_layout::{BLOCK_HEIGHT, BLOCK_WIDTH, frame};
    let env = Env::new();
    let a1 = sheet_made(&env, "A-101");
    let mut views = Vec::new();
    for y in [0.0, 1.0, 2.0] {
        let made = env
            .run(
                "archbuilder.view.create_section",
                json!({"start": [0.0, y], "end": [20.0, y]}),
            )
            .unwrap();
        views.push(id(&made, "view"));
    }
    let mut boxes = Vec::new();
    for view in views {
        let made = env
            .run(
                "archbuilder.sheet.place_view",
                json!({"sheet": a1.to_string(), "view": view.to_string()}),
            )
            .unwrap();
        let s = env.snapshot();
        let object = spatial::get(&s, id(&made, "viewport")).unwrap();
        let at = sheet::Viewport::from_values(&object.values).unwrap();
        let object = spatial::get(&s, view).unwrap();
        let drawing =
            archbuilder_model::drawing::view_drawing(&s, &object, &arc_base::Cancel::new())
                .unwrap();
        let (lo, hi) = drawing.bounds().unwrap();
        let half = |i: usize| (hi[i] - lo[i]) * 500.0 / drawing.scale;
        boxes.push([
            at.x - half(0),
            at.y - half(1),
            at.x + half(0),
            at.y + half(1),
        ]);
    }
    let [x0, y0, x1, y1] = frame(841.0, 594.0);
    let mut taken = vec![[x1 - BLOCK_WIDTH, y0, x1, y0 + BLOCK_HEIGHT]];
    for b in boxes {
        assert!(b[0] > x0 && b[1] > y0 && b[2] < x1 && b[3] < y1, "{b:?}");
        for t in &taken {
            assert!(
                b[2] <= t[0] || t[2] <= b[0] || b[3] <= t[1] || t[3] <= b[1],
                "{b:?} lies on {t:?}"
            );
        }
        taken.push(b);
    }
}

/// A drawing placed over the edge of the frame is listed until it is moved back in.
#[test]
fn a_viewport_over_the_frame_is_in_the_warnings_list() {
    let env = Env::new();
    let view = plan_view(&env);
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [10.0, 0.0]}),
    )
    .unwrap();
    let sheet = sheet_made(&env, "A-101");
    let placed = env
        .run(
            "archbuilder.sheet.place_view",
            json!({"sheet": sheet.to_string(), "view": view.to_string(), "x": 15.0, "y": 300.0}),
        )
        .unwrap();
    let viewport = id(&placed, "viewport");
    let listed = || {
        archbuilder_model::validate::register(&env.snapshot())
            .iter()
            .filter(|w| w.kind == archbuilder_model::validate::WarningKind::Sheet)
            .map(|w| w.objects.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(listed(), [vec![viewport]]);
    env.run(
        "archbuilder.sheet.set_view",
        json!({"viewport": viewport.to_string(), "x": 400.0}),
    )
    .unwrap();
    assert!(listed().is_empty());
}
