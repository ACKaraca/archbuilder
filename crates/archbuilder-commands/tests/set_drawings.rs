//! The shop drawing of a selection set: its views show the members and nothing else, and the
//! sheet carries them with a parts list.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::{Cancel, ObjectId};
use arc_command::{Invocation, Invoker};
use archbuilder_model::drawing::view_drawing;
use archbuilder_model::model_view::markers;
use archbuilder_model::schedule::{self, Cell};
use archbuilder_model::{sheet, spatial};
use common::Env;
use serde_json::{Value as Json, json};

fn wall(env: &Env, a: [f64; 2], b: [f64; 2]) -> ObjectId {
    let made = env
        .run(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "height": 3.0}),
        )
        .unwrap();
    made.value["wall"].as_str().unwrap().parse().unwrap()
}

fn draw(env: &Env, selection: &[ObjectId]) -> arc_base::Result<Json> {
    let invocation = Invocation {
        selection: selection.to_vec(),
        seed: 7,
        ..Invocation::new("archbuilder.set.draw", json!({}))
    };
    Invoker::new(&env.registry)
        .invoke(&env.document, &env.session, invocation)
        .map(|o| o.value)
}

#[test]
fn a_set_is_drawn_by_itself_on_a_sheet_with_its_parts() {
    let env = Env::new();
    // The panel stands at an angle; the other wall crosses its drawings.
    let panel = wall(&env, [0.0, 0.0], [4.0, 3.0]);
    let other = wall(&env, [0.0, 3.0], [4.0, 0.0]);
    env.run(
        "archbuilder.door.place",
        json!({"wall": panel.to_string(), "distance": 3.5}),
    )
    .unwrap();
    let made = draw(&env, &[panel]).unwrap();
    let snapshot = env.snapshot();
    let views: Vec<ObjectId> = made["views"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().parse().unwrap())
        .collect();
    assert_eq!(views.len(), 4);
    for (view, wide) in views.iter().zip([4.0, 5.0, 0.0]) {
        let object = spatial::get(&snapshot, *view).unwrap();
        let drawing = view_drawing(&snapshot, &object, &Cancel::new()).unwrap();
        assert!(drawing.primitives.iter().any(|p| p.source == panel));
        assert!(drawing.primitives.iter().all(|p| p.source != other));
        let (lo, hi) = drawing.bounds().unwrap();
        assert!(hi[0] - lo[0] >= wide - 1.0e-6, "{lo:?} {hi:?}");
        // The level heads stand beside it; the levels above are not drawn.
        assert!(hi[0] - lo[0] < wide + 6.0, "{lo:?} {hi:?}");
        assert!(hi[1] - lo[1] < 4.5, "{lo:?} {hi:?}");
    }
    // The length, the depth and the height, and in the plan the chain along the door.
    let measured = |view| archbuilder_model::annotation::of_view(&snapshot, view).len();
    assert_eq!([0, 1, 2].map(|k| measured(views[k])), [3, 2, 2]);
    // The section and the elevation are marked on the plan of the set, not on the storey's.
    let building = spatial::get(&snapshot, views[1]).unwrap().header.owner;
    let marked = |plan| markers(&snapshot, building.unwrap(), plan).len();
    assert_eq!((marked(Some(views[0])), marked(None)), (2, 0));
    let on: ObjectId = made["sheet"].as_str().unwrap().parse().unwrap();
    assert_eq!(sheet::viewports(&snapshot, on).len(), 4);
    let list: ObjectId = made["schedule"].as_str().unwrap().parse().unwrap();
    let list = schedule::all(&snapshot)
        .into_iter()
        .find(|s| s.id == list)
        .unwrap();
    let table = schedule::table(&snapshot, &list).unwrap();
    assert_eq!(table.rows.len(), 1);
    assert_eq!(table.rows[0].cells[1], Cell::Text("Wall".into()));

    // One step back takes it all away.
    env.document.undo().wait().unwrap();
    assert!(sheet::sheets(&env.snapshot()).is_empty());
}

#[test]
fn nothing_selected_draws_nothing() {
    let env = Env::new();
    let error = draw(&env, &[]).unwrap_err();
    assert_eq!(error.code(), "ab.cmd.nothing_selected");
    assert!(archbuilder_model::selection::all(&env.snapshot()).is_empty());
}
