//! Tags moved apart, views detached from the model, details placed from the library and keynotes.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::annotation::{self, Kind};
use archbuilder_model::types::{ANNOTATION, PLAN_VIEW};
use archbuilder_model::{crop, detail_library, detail_set, keynote, sheet, spatial};
use common::Env;
use serde_json::{Value as Json, json};

fn id(value: &Json, key: &str) -> ObjectId {
    value[key].as_str().unwrap().parse().unwrap()
}

/// A wall with `doors` doors 1.2 m apart, and the first plan.
fn plan(env: &Env, doors: u32) -> (ObjectId, ObjectId) {
    let wall = env
        .run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [10.0, 0.0]}),
        )
        .unwrap()
        .value;
    let wall = id(&wall, "wall");
    for k in 0..doors {
        env.run(
            "archbuilder.door.place",
            json!({"wall": wall, "distance": 1.0 + 1.2 * f64::from(k)}),
        )
        .unwrap();
    }
    (wall, spatial::objects(&env.snapshot(), PLAN_VIEW)[0].id)
}

fn undo(env: &Env) {
    assert!(env.document.undo().wait().unwrap().value);
}

/// How many texts of the view cover another one.
fn overlaps(env: &Env, view: ObjectId) -> usize {
    let texts = annotation::drawing(&env.snapshot(), view, '.').texts;
    let boxes: Vec<[f64; 4]> = texts
        .iter()
        .map(|t| {
            let w = t.text.lines().map(|l| l.chars().count()).max().unwrap() as f64;
            let (w, h) = (
                w * 0.3 * t.height,
                0.6 * t.height * t.text.lines().count() as f64,
            );
            [t.at[0] - w, t.at[1] - h, t.at[0] + w, t.at[1] + h]
        })
        .collect();
    let mut found = 0;
    for (k, a) in boxes.iter().enumerate() {
        found += boxes[k + 1..]
            .iter()
            .filter(|b| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3])
            .count();
    }
    found
}

#[test]
fn tags_that_cover_each_other_move_apart_and_one_undo_puts_them_back() {
    let env = Env::new();
    let (_, view) = plan(&env, 6);
    let tags = env
        .run("archbuilder.annotation.tag_all", json!({"view": view}))
        .unwrap()
        .value;
    let tags = tags["annotations"].as_array().unwrap().clone();
    assert_eq!(tags.len(), 6);
    assert_eq!(overlaps(&env, view), 0, "new tags stand apart");
    // All on one heap.
    for (k, tag) in tags.iter().enumerate() {
        let x = 4.0 - 1.2 * k as f64;
        env.run(
            "archbuilder.annotation.set",
            json!({"annotation": tag, "position": [x, 1.5]}),
        )
        .unwrap();
    }
    assert!(overlaps(&env, view) > 0);
    let before = env.dump();
    let moved = env
        .run("archbuilder.annotation.arrange", json!({"view": view}))
        .unwrap()
        .value;
    assert!(!moved["moved"].as_array().unwrap().is_empty());
    assert_eq!(overlaps(&env, view), 0);
    // What stands free stays.
    let again = env
        .run(
            "archbuilder.annotation.arrange",
            json!({"view": view, "lines": false}),
        )
        .unwrap()
        .value;
    assert!(again["moved"].as_array().unwrap().is_empty());
    undo(&env);
    assert_eq!(env.dump(), before);
}

#[test]
fn arrowheads_are_dark_on_paper() {
    let env = Env::new();
    let (_, view) = plan(&env, 0);
    env.run(
        "archbuilder.annotation.text",
        json!({"view": view, "at": [5.0, 3.0], "text": "wall", "leader_to": {"at": [5.0, 0.0]}}),
    )
    .unwrap();
    let drawn = annotation::drawing(&env.snapshot(), view, '.');
    let arrow = annotation::primitives(&drawn)
        .into_iter()
        .find(|p| matches!(p.shape, arc_draft::display::Shape::Fill(_)))
        .expect("an arrowhead");
    assert!(arrow.color.unwrap().value.rgba.r < 0.1);
}

#[test]
fn walls_around_a_room_stay_filled_in_a_detached_drawing() {
    let env = Env::new();
    let (_, view) = plan(&env, 0);
    for (start, end) in [
        ([0.0, 0.0], [0.0, 6.0]),
        ([0.0, 6.0], [10.0, 6.0]),
        ([10.0, 6.0], [10.0, 0.0]),
    ] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": start, "end": end}),
        )
        .unwrap();
    }
    let made = env
        .run("archbuilder.view.detach", json!({"view": view}))
        .unwrap()
        .value;
    assert_eq!(made["left_out"], 0);
    let area: f64 = annotation::of_view(&env.snapshot(), id(&made, "view"))
        .iter()
        .filter(|e| e.annotation.kind == Kind::Region)
        .map(|e| {
            let points: Vec<[f64; 2]> = e.annotation.anchors.iter().map(|a| a.at).collect();
            archbuilder_model::layered::area(&points)
        })
        .sum();
    // 32 m of wall.
    assert!(area > 32.0 * 0.05, "{area}");
}

#[test]
fn a_detached_view_keeps_its_lines_and_knows_when_its_source_changes() {
    let env = Env::new();
    let (wall, view) = plan(&env, 2);
    env.run("archbuilder.annotation.tag_all", json!({"view": view}))
        .unwrap();
    let made = env
        .run("archbuilder.view.detach", json!({"view": view}))
        .unwrap()
        .value;
    let drawing = id(&made, "view");
    let s = env.snapshot();
    assert!(crop::is_drafting(&s, drawing));
    let items = annotation::of_view(&s, drawing);
    assert_eq!(items.len(), made["items"].as_u64().unwrap() as usize);
    let kinds = |kind: Kind| items.iter().filter(|e| e.annotation.kind == kind).count();
    assert!(kinds(Kind::Line) > 0);
    assert_eq!(kinds(Kind::Tag), 0, "nothing refers to the model");
    assert!(kinds(Kind::Text) >= 2, "the tags are texts");
    // Lines are in the same place: the wall ends at x = 10.
    let right = items
        .iter()
        .filter(|e| e.annotation.kind == Kind::Line)
        .flat_map(|e| e.annotation.anchors.iter().map(|a| a.at[0]))
        .fold(f64::MIN, f64::max);
    assert!((right - 10.0).abs() < 0.01, "{right}");
    let check = || {
        env.run("archbuilder.view.check_source", json!({"view": drawing}))
            .unwrap()
            .value
    };
    assert_eq!(check(), json!({"source": view, "changed": false}));
    let count = annotation::of_view(&env.snapshot(), drawing).len();
    env.run(
        "archbuilder.door.place",
        json!({"wall": wall, "distance": 7.0}),
    )
    .unwrap();
    assert_eq!(check()["changed"], true);
    assert_eq!(annotation::of_view(&env.snapshot(), drawing).len(), count);
    // A plan is no detached drawing.
    assert!(
        env.run("archbuilder.view.check_source", json!({"view": view}))
            .is_err()
    );
}

#[test]
fn a_ready_detail_is_placed_and_the_same_items_can_be_copied_out() {
    let env = Env::new();
    let (_, view) = plan(&env, 0);
    let detail = &detail_library::ready("en")[0];
    let made = env
        .run(
            "archbuilder.detail.insert",
            json!({"view": view, "points": [[20.0, 5.0]], "items": detail.items}),
        )
        .unwrap()
        .value;
    let ids: Vec<ObjectId> = made["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().parse().unwrap())
        .collect();
    assert_eq!(ids.len(), detail.items.len());
    let copied = detail_set::copied(&env.snapshot(), &ids);
    assert_eq!(copied.len(), detail.items.len());
    assert!(copied.iter().flat_map(|i| &i.points).all(|p| p[0] >= 0.0));
    let before = env.dump();
    for bad in [
        json!([{"kind": "tag", "points": [[0.0, 0.0]]}]),
        json!([{"kind": "detail_line", "points": [[0.0, 0.0]]}]),
        json!([{"kind": "detail_line", "points": [[0.0, 0.0], [1.0e9, 0.0]]}]),
        json!([]),
    ] {
        let p = json!({"view": view, "points": [[0.0, 0.0]], "items": bad});
        assert!(env.run("archbuilder.detail.insert", p).is_err());
    }
    assert_eq!(env.dump(), before);
}

#[test]
fn a_sheet_lists_the_keynotes_its_views_show() {
    let env = Env::new();
    let (_, view) = plan(&env, 0);
    for (key, text) in [("09.29", "Gypsum board"), ("07.21", "Mineral wool")] {
        env.run("archbuilder.keynote.set", json!({"key": key, "text": text}))
            .unwrap();
    }
    let keys: Vec<String> = keynote::all(&env.snapshot())
        .into_iter()
        .map(|n| n.key)
        .collect();
    assert_eq!(keys, ["07.21", "09.29"]);
    env.run(
        "archbuilder.annotation.text",
        json!({"view": view, "text": "{key:07.21}", "at": [1.0, 2.0]}),
    )
    .unwrap();
    let drawn = annotation::drawing(&env.snapshot(), view, '.');
    assert!(drawn.texts.iter().any(|t| t.text == "07.21"));
    let page = env
        .run(
            "archbuilder.sheet.create",
            json!({"number": "A-1", "name": "Plan"}),
        )
        .unwrap()
        .value;
    let placed = env
        .run(
            "archbuilder.sheet.place_view",
            json!({"sheet": page["sheet"], "view": view}),
        )
        .unwrap()
        .value;
    let item = env
        .run(
            "archbuilder.sheet.place_item",
            json!({"sheet": page["sheet"], "kind": "keynotes", "viewport": placed["viewport"]}),
        )
        .unwrap()
        .value;
    let s = env.snapshot();
    let object = spatial::get(&s, id(&item, "item")).unwrap();
    let viewport = sheet::Item::from_values(&object.values)
        .unwrap()
        .viewport
        .unwrap();
    let list = keynote::list(&s, viewport, 0.0, "en");
    let texts: Vec<&str> = list.texts.iter().map(|(_, t, _)| t.as_str()).collect();
    assert_eq!(texts, ["Keynotes", "07.21", "Mineral wool"]);
    // Renamed in one place, and gone from the project the key stays visible.
    env.run(
        "archbuilder.keynote.set",
        json!({"key": "07.21", "text": "Stone wool"}),
    )
    .unwrap();
    assert_eq!(
        keynote::of_sheet(&env.snapshot(), viewport)[0].text,
        "Stone wool"
    );
    env.run("archbuilder.keynote.delete", json!({"keys": ["07.21"]}))
        .unwrap();
    assert_eq!(keynote::of_sheet(&env.snapshot(), viewport)[0].text, "");
    assert_eq!(spatial::objects(&env.snapshot(), ANNOTATION).len(), 1);
}
