//! The range and the underlay of plan views, and the work plane a view keeps.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::{Cancel, ObjectId};
use arc_draft::display::Shape;
use archbuilder_model::plan::{self, Filter};
use archbuilder_model::plan_range;
use archbuilder_model::types::{STOREY, WORK_PLANE};
use archbuilder_model::{datum, face_pick, spatial, view};
use common::Env;
use serde_json::{Value as Json, json};

fn storeys(env: &Env) -> Vec<ObjectId> {
    let s = env.snapshot();
    let mut found: Vec<_> = spatial::objects(&s, STOREY)
        .iter()
        .map(|o| (spatial::storey_elevation(&s, o), o.id))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, id)| id).collect()
}

fn id_of(value: &Json, field: &str) -> ObjectId {
    value[field].as_str().unwrap().parse().unwrap()
}

fn wall(env: &Env, storey: ObjectId, y: f64, height: f64, base: f64) -> ObjectId {
    let made = env
        .run(
            "archbuilder.wall.create",
            json!({"storey": storey.to_string(), "start": [0.0, y], "end": [4.0, y],
                   "height": height, "base_offset": base}),
        )
        .unwrap();
    id_of(&made.value, "wall")
}

fn plan_of(env: &Env, storey: ObjectId) -> ObjectId {
    view::of_storey(&env.snapshot(), storey)[0].id
}

/// The line weights the view draws `element` with, and whether it is filled.
fn drawn(env: &Env, view: ObjectId, element: ObjectId) -> (Vec<f64>, bool) {
    let snapshot = env.snapshot();
    let object = spatial::get(&snapshot, view).unwrap();
    let built = plan::build(&snapshot, &object, &Filter::default(), &Cancel::new()).unwrap();
    let mut weights = Vec::new();
    let mut filled = false;
    for r in built.results() {
        for p in r.primitives_of(element) {
            let p = &r.list.primitives[p];
            if matches!(p.shape, Shape::Stroke { .. }) {
                weights.extend(p.lineweight.as_ref().and_then(|w| w.value));
            } else {
                filled = true;
            }
        }
    }
    weights.sort_by(f64::total_cmp);
    weights.dedup();
    (weights, filled)
}

fn set_range(
    env: &Env,
    view: ObjectId,
    top: &str,
    bottom: &str,
    depth: &str,
) -> arc_base::Result<()> {
    env.run(
        "archbuilder.view.set_range",
        json!({"view": view.to_string(), "cut": 1.2, "top": top, "bottom": bottom, "depth": depth}),
    )
    .map(|_| ())
}

fn heaviest(of: &(Vec<f64>, bool)) -> f64 {
    of.0.last().copied().unwrap_or(0.0)
}

#[test]
fn each_drawing_rule_of_a_set_range() {
    let env = Env::new();
    let storey = storeys(&env)[0];
    let full = wall(&env, storey, 0.0, 3.0, 0.0);
    let low = wall(&env, storey, 2.0, 1.5, 0.0);
    let above = wall(&env, storey, 4.0, 1.0, 1.5);
    let below = wall(&env, storey, 6.0, 0.5, -0.8);
    let deep = wall(&env, storey, 8.0, 0.5, -2.0);
    let under = wall(&env, storey, 10.0, 0.5, -5.0);
    let view = plan_of(&env, storey);
    // As before without a set range: the low wall is cut, the wall above the cut is overhead.
    let before = [drawn(&env, view, low), drawn(&env, view, above)];
    assert!(before[0].1 && !before[1].0.is_empty());

    set_range(&env, view, "above|0", "associated|0", "associated|-3").unwrap();
    let cut = drawn(&env, view, full);
    assert!(cut.1, "a wall through the cut is poched");
    let seen = drawn(&env, view, low);
    assert!(
        !seen.1 && heaviest(&seen) < heaviest(&cut),
        "a low wall is not cut"
    );
    assert!(
        drawn(&env, view, above).0.is_empty(),
        "walls above the cut are not drawn"
    );
    let beyond = drawn(&env, view, below);
    let deeper = drawn(&env, view, deep);
    assert!(
        heaviest(&beyond) < heaviest(&seen),
        "below the bottom: the beyond line"
    );
    assert_eq!(heaviest(&beyond), heaviest(&deeper));
    assert!(
        drawn(&env, view, under).0.is_empty(),
        "under the view depth"
    );

    assert!(env.document.undo().wait().unwrap().value);
    assert_eq!([drawn(&env, view, low), drawn(&env, view, above)], before);
}

#[test]
fn a_range_bound_to_a_level_follows_it_and_its_order_is_checked() {
    let env = Env::new();
    let storey = storeys(&env)[0];
    let upper = storeys(&env)[1];
    let high = wall(&env, storey, 0.0, 0.3, 2.5);
    let view = plan_of(&env, storey);
    let top = |env: &Env| {
        let s = env.snapshot();
        let o = spatial::get(&s, view).unwrap();
        plan::build(&s, &o, &Filter::default(), &Cancel::new())
            .unwrap()
            .range
            .2
            .unwrap()
    };
    set_range(&env, view, "above|-0.5", "associated|0", "associated|0").unwrap();
    assert!((top(&env) - 2.5).abs() < 1e-9);
    env.run(
        "archbuilder.level.set_elevation",
        json!({"level": upper.to_string(), "elevation": 4.0}),
    )
    .unwrap();
    assert!((top(&env) - 3.5).abs() < 1e-9);
    // A wall above the cut is not one of the categories seen there.
    assert!(drawn(&env, view, high).0.is_empty());
    for (bad, plane) in [
        (["associated|1", "associated|0", "associated|0"], "top"),
        (["above|0", "associated|1.3", "associated|0"], "bottom"),
        (["above|0", "associated|0", "associated|0.5"], "depth"),
    ] {
        let error = set_range(&env, view, bad[0], bad[1], bad[2]).unwrap_err();
        assert_eq!(error.code(), "ab.cmd.range_order");
        assert!(format!("{error:?}").contains(plane), "{error:?}");
    }
}

#[test]
fn an_underlay_draws_a_chosen_level_from_below_or_above() {
    let env = Env::new();
    let ground = storeys(&env)[0];
    let upper = storeys(&env)[1];
    let below = wall(&env, ground, 0.0, 3.0, 0.0);
    let above = wall(&env, upper, 2.0, 3.0, 0.0);
    let level = |storey| {
        let s = env.snapshot();
        let o = spatial::get(&s, storey).unwrap();
        spatial::level_of(&s, &o).unwrap().id
    };
    let under = |env: &Env, view: ObjectId| {
        let s = env.snapshot();
        let o = spatial::get(&s, view).unwrap();
        let on = view::settings_of(&s, &o).unwrap().underlay;
        let result = plan::underlay(&s, &o, &Cancel::new());
        let has = |id| {
            result
                .as_ref()
                .is_some_and(|r| !r.primitives_of(id).is_empty())
        };
        (on, has(below), has(above))
    };
    let set = |view: ObjectId, key: &str, value: String| {
        env.run(
            "archbuilder.view.set_setting",
            json!({"view": view.to_string(), "key": key, "value": value}),
        )
        .unwrap();
    };
    let (low_plan, high_plan) = (plan_of(&env, ground), plan_of(&env, upper));
    assert!(!under(&env, high_plan).0);
    set(high_plan, "underlay.base", level(ground).to_string());
    assert_eq!(under(&env, high_plan), (true, true, false));
    set(low_plan, "underlay.base", level(upper).to_string());
    set(low_plan, "underlay.look", "up".into());
    assert_eq!(under(&env, low_plan), (true, false, true));
    set(low_plan, "underlay.base", "none".into());
    assert!(!under(&env, low_plan).0);
}

#[test]
fn a_view_keeps_its_work_plane_also_on_a_sloped_face() {
    let env = Env::new();
    let storey = storeys(&env)[0];
    let floor = env
        .run(
            "archbuilder.floor.create",
            json!({"storey": storey.to_string(),
                   "points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]]}),
        )
        .unwrap();
    let floor = id_of(&floor.value, "floor");
    env.run(
        "archbuilder.floor.set_slope",
        json!({"floor": floor.to_string(), "from": [0.0, 0.0], "to": [4.0, 0.0], "slope": "10°"}),
    )
    .unwrap();
    let view = plan_of(&env, storey);
    let other = id_of(
        &env.run(
            "archbuilder.view.duplicate",
            json!({"view": view.to_string()}),
        )
        .unwrap()
        .value,
        "view",
    );
    let before = env.dump();
    env.run(
        "archbuilder.work_plane.set",
        json!({"element": floor.to_string(), "face": "top", "view": view.to_string()}),
    )
    .unwrap();
    let (_, plane) = datum::of_view(&env.snapshot(), view).unwrap();
    assert!(
        plane.normal[2] < 0.999 && plane.normal[2] > 0.9,
        "{plane:?}"
    );
    assert!(datum::of_view(&env.snapshot(), other).is_none());
    let building = spatial::buildings(&env.snapshot())[0].id;
    let shown = |env: &Env, view| datum::shown_in(&env.snapshot(), view, building).is_some();
    assert!(shown(&env, view) && !shown(&env, other));
    // Named again, the same plane is taken for the other view.
    let name = spatial::objects(&env.snapshot(), WORK_PLANE)[0]
        .id
        .to_string();
    env.run(
        "archbuilder.work_plane.set",
        json!({"target": name, "view": other.to_string()}),
    )
    .unwrap();
    assert_eq!(spatial::objects(&env.snapshot(), WORK_PLANE).len(), 1);
    assert!(datum::of_view(&env.snapshot(), other).is_some());
    assert!(env.document.undo().wait().unwrap().value);
    assert!(env.document.undo().wait().unwrap().value);
    assert_eq!(env.dump(), before);
}

#[test]
fn a_component_on_a_work_plane_follows_it_and_undo_takes_it_back() {
    let env = Env::new();
    let storey = storeys(&env)[0];
    let upper = storeys(&env)[1];
    env.run(
        "archbuilder.family.load_library",
        json!({"category": "furniture"}),
    )
    .unwrap();
    let snapshot = env.snapshot();
    let level = spatial::level_of(&snapshot, &spatial::get(&snapshot, upper).unwrap())
        .unwrap()
        .id;
    let plane = env
        .run(
            "archbuilder.work_plane.set",
            json!({"target": level.to_string()}),
        )
        .unwrap()
        .value["work_plane"]
        .clone();
    let kind = spatial::objects(&env.snapshot(), archbuilder_model::types::FAMILY_TYPE)[0].id;
    let placed = env
        .run(
            "archbuilder.component.place",
            json!({"storey": storey.to_string(), "type": kind.to_string(), "point": [1.0, 1.0],
                   "work_plane": plane}),
        )
        .unwrap();
    let placed = id_of(&placed.value, "component");
    let lowest = |env: &Env| {
        plan::element_solids(&env.snapshot())
            .iter()
            .filter(|(id, _)| *id == placed)
            .map(|(_, s)| s.bounding_box().min().z)
            .fold(f64::INFINITY, f64::min)
    };
    assert!((lowest(&env) - 3.0).abs() < 1e-6, "{}", lowest(&env));
    env.run(
        "archbuilder.level.set_elevation",
        json!({"level": upper.to_string(), "elevation": 4.0}),
    )
    .unwrap();
    assert!((lowest(&env) - 4.0).abs() < 1e-6, "{}", lowest(&env));
    assert!(env.document.undo().wait().unwrap().value);
    assert!((lowest(&env) - 3.0).abs() < 1e-6, "{}", lowest(&env));
}

#[test]
fn a_ray_picks_a_sloped_face() {
    let env = Env::new();
    let storey = storeys(&env)[0];
    let floor = env
        .run(
            "archbuilder.floor.create",
            json!({"storey": storey.to_string(),
                   "points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]]}),
        )
        .unwrap();
    let floor = id_of(&floor.value, "floor");
    env.run(
        "archbuilder.floor.set_slope",
        json!({"floor": floor.to_string(), "from": [0.0, 0.0], "to": [4.0, 0.0], "slope": "10°"}),
    )
    .unwrap();
    let snapshot = env.snapshot();
    let solids = plan::element_solids(&snapshot);
    let hit = face_pick::ray_face(&solids, [2.0, 1.5, 50.0], [0.0, 0.0, -1.0]).unwrap();
    assert_eq!(hit.element, floor);
    assert!(hit.normal[2] < 0.999 && hit.normal[2] > 0.9, "{hit:?}");
    assert_eq!(
        face_pick::side_of(&snapshot, &hit),
        Some(datum::FaceSide::Top)
    );
    assert!(face_pick::three_points(&hit.outline).is_some());
    assert!(face_pick::ray_face(&solids, [20.0, 1.5, 50.0], [0.0, 0.0, -1.0]).is_none());
}

#[test]
fn a_number_written_to_a_view_wins_over_a_range_set_before() {
    let env = Env::new();
    let view = plan_of(&env, storeys(&env)[1]);
    env.run(
        "archbuilder.view.set_range",
        json!({"view": view.to_string(), "cut": 1.2, "top": "above|0", "bottom": "associated|0",
               "depth": "associated|0", "underlay_base": "none"}),
    )
    .unwrap();
    let id = plan_of(&env, storeys(&env)[1]);
    let settings = |env: &Env| {
        let s = env.snapshot();
        view::settings_of(&s, &spatial::get(&s, id).unwrap()).unwrap()
    };
    env.run(
        "archbuilder.view.set",
        json!({"view": id.to_string(), "field": "top", "value": 2.0}),
    )
    .unwrap();
    let s = env.snapshot();
    let planes = plan_range::bounds(&spatial::get(&s, id).unwrap(), &settings(&env));
    assert_eq!(planes[0].text(), "associated|2");
}

#[test]
fn a_range_bound_to_a_level_that_is_gone_lies_three_meters_away() {
    let env = Env::new();
    let storey = storeys(&env)[1];
    let missing = arc_base::id::Identifier::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0001);
    let gone = plan_range::Bound {
        anchor: plan_range::Anchor::Level(missing),
        offset: 0.0,
    };
    let s = env.snapshot();
    let level = spatial::storey_elevation(&s, &spatial::get(&s, storey).unwrap());
    assert_eq!(plan_range::elevation(&s, storey, gone, false), level + 3.0);
    assert_eq!(plan_range::elevation(&s, storey, gone, true), level - 3.0);
}
