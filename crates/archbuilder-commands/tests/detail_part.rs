//! Detail components of the project, and detail items that go along with an element.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker};
use archbuilder_model::annotation::Annotation;
use archbuilder_model::types::{ANNOTATION, PLAN_VIEW};
use archbuilder_model::{detail_part, spatial};
use common::Env;
use serde_json::{Value, json};

fn plan(env: &Env) -> ObjectId {
    spatial::objects(&env.snapshot(), PLAN_VIEW)[0].id
}

fn insert(env: &Env, view: ObjectId, items: &Value, at: [f64; 2]) -> Vec<String> {
    let made = env
        .run(
            "archbuilder.detail.insert",
            json!({"view": view.to_string(), "items": items, "points": [at]}),
        )
        .unwrap()
        .value;
    let list = made["annotations"].as_array().unwrap();
    list.iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

fn note(env: &Env, id: &str) -> Annotation {
    let object = spatial::get(&env.snapshot(), id.parse().unwrap()).unwrap();
    Annotation::from_values(&object.values).unwrap()
}

fn remove(env: &Env, ids: &[&str]) {
    let invocation = Invocation {
        selection: ids.iter().map(|id| id.parse().unwrap()).collect(),
        ..Invocation::new("archbuilder.object.delete", json!({}))
    };
    Invoker::new(&env.registry)
        .invoke(&env.document, &env.session, invocation)
        .unwrap();
}

/// A line `width` wide and `height` high.
fn corner(width: f64, height: f64) -> Value {
    json!([{"kind": "detail_line", "points": [[0.0, 0.0], [width, 0.0], [width, height]], "offset": 0.25}])
}

#[test]
fn a_component_of_the_project_changes_in_every_place() {
    let env = Env::new();
    let view = plan(&env);
    let keep = |ids: &[String]| {
        env.run(
            "archbuilder.detail.keep_component",
            json!({"name": "Bracket", "annotations": ids}),
        )
    };
    keep(&insert(&env, view, &corner(0.2, 0.1), [5.0, 5.0])).unwrap();
    let placed = |params: Value| {
        env.run("archbuilder.detail.component", params)
            .unwrap()
            .value["annotation"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let one =
        placed(json!({"shape": "own:Bracket", "points": [[1.0, 1.0]], "view": view.to_string()}));
    let twice = placed(json!({
        "shape": "own:Bracket", "points": [[2.0, 1.0]], "size": 0.2, "view": view.to_string()
    }));
    assert!((note(&env, &one).offset - 0.1).abs() < 1.0e-9);

    // Another shape under the name: the places keep their scale.
    let kept = keep(&insert(&env, view, &corner(0.2, 0.3), [5.0, 5.0])).unwrap();
    assert_eq!(kept.value["places"], 2);
    assert!((note(&env, &one).offset - 0.3).abs() < 1.0e-9);
    assert!((note(&env, &twice).offset - 0.6).abs() < 1.0e-9);
    let snapshot = env.snapshot();
    assert_eq!(detail_part::all(&snapshot).len(), 1);
    let look = detail_part::look(&snapshot, "own:Bracket").unwrap();
    let top = look.at(0.3)[0].points[2];
    assert!((top[0] - 0.1).abs() < 1.0e-9 && (top[1] - 0.15).abs() < 1.0e-9);

    // A copy for another project is made of plain lines.
    let ids: Vec<ObjectId> = vec![one.parse().unwrap()];
    let copied = archbuilder_model::detail_set::copied(&snapshot, &ids);
    assert_eq!(copied[0].kind, "detail_line");

    let delete = || {
        env.run(
            "archbuilder.detail.delete_component",
            json!({"name": "Bracket"}),
        )
    };
    assert_eq!(delete().unwrap_err().code(), "ab.cmd.detail_part_used");
    remove(&env, &[&one, &twice]);
    delete().unwrap();
    assert!(detail_part::all(&env.snapshot()).is_empty());
    assert_eq!(delete().unwrap_err().code(), "ab.cmd.detail_part_not_found");
}

#[test]
fn details_go_along_with_their_wall_until_they_stay() {
    let env = Env::new();
    let view = plan(&env);
    let wall = env
        .run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [4.0, 0.0], "height": 3.0}),
        )
        .unwrap()
        .value["wall"]
        .as_str()
        .unwrap()
        .to_owned();
    let id = insert(&env, view, &corner(1.0, 1.0), [1.0, 0.0]).remove(0);
    let other = insert(&env, view, &corner(1.0, 1.0), [1.0, 0.0]).remove(0);
    let follow = |params: Value| env.run("archbuilder.detail.follow", params).unwrap();
    follow(json!({"annotations": [id], "element": wall}));
    let turn = || {
        env.run(
            "archbuilder.modify.move",
            json!({"objects": [wall], "displacement": [2.0, 1.0]}),
        )
        .unwrap();
        env.run(
            "archbuilder.modify.rotate",
            json!({"objects": [wall], "base": [2.0, 1.0], "angle": std::f64::consts::FRAC_PI_2}),
        )
        .unwrap();
    };
    let first = note(&env, &id).anchors[0].at;
    turn();
    // One meter along the wall, which now goes up from (2, 1).
    let now = note(&env, &id).anchors[0].at;
    let along = first[0];
    assert!((now[0] - (2.0 - first[1])).abs() < 1.0e-6, "{now:?}");
    assert!((now[1] - (1.0 + along)).abs() < 1.0e-6, "{now:?}");
    assert_eq!(note(&env, &other).anchors[0].at, first);

    follow(json!({"annotations": [id], "follow": false}));
    turn();
    assert_eq!(note(&env, &id).anchors[0].at, now);

    // Without its wall the detail stands where it was.
    follow(json!({"annotations": [id], "element": wall}));
    remove(&env, &[&wall]);
    assert_eq!(note(&env, &id).anchors[0].at, now);
    assert_eq!(spatial::objects(&env.snapshot(), ANNOTATION).len(), 2);
}
