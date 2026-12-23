//! A mechanical and an electrical plan: symbols and wiring instead of boxes and straight lines,
//! the board and circuit at the home run, systems told apart by their line, sizes on pipes.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::{Cancel, ObjectId};
use arc_draft::display::Shape;
use arc_geom::Curve2;
use archbuilder_model::annotation;
use archbuilder_model::drawing::view_drawing;
use archbuilder_model::plan::legend::{self, Key};
use archbuilder_model::plan::symbols::Sign;
use archbuilder_model::sheet::{Item, Viewport};
use archbuilder_model::spatial;
use archbuilder_model::types::STOREY;
use common::Env;
use serde_json::{Value as Json, json};

fn id_of(value: &Json) -> String {
    value.as_str().unwrap().to_owned()
}

/// The strokes `source` draws in the view, as their vertices and whether one is an arc.
fn strokes(env: &Env, view: &str, source: &str) -> Vec<(usize, bool)> {
    let snapshot = env.snapshot();
    let view = spatial::get(&snapshot, view.parse().unwrap()).unwrap();
    let source: ObjectId = source.parse().unwrap();
    view_drawing(&snapshot, &view, &Cancel::new())
        .unwrap()
        .primitives
        .iter()
        .filter(|p| p.source == source)
        .filter_map(|p| match &p.shape {
            Shape::Stroke {
                curve: Curve2::Polyline(line),
                ..
            } => Some((
                line.vertices().len(),
                line.vertices().iter().any(|v| v.bulge != 0.0),
            )),
            Shape::Stroke { .. } => Some((2, false)),
            _ => None,
        })
        .collect()
}

fn texts(env: &Env, view: &str) -> Vec<String> {
    let snapshot = env.snapshot();
    let view = spatial::get(&snapshot, view.parse().unwrap()).unwrap();
    let mut out: Vec<String> = archbuilder_model::plan::service_labels(&snapshot, &view)
        .iter()
        .map(|t| t.name.clone())
        .collect();
    out.sort();
    out
}

fn set_up(env: &Env) -> (Json, String) {
    let loaded = env
        .run("archbuilder.family.load_services", json!({}))
        .unwrap()
        .value;
    let snapshot = env.snapshot();
    let storey = spatial::objects(&snapshot, STOREY)[0].id;
    let view = archbuilder_model::view::of_storey(&snapshot, storey)[0].id;
    (loaded, view.to_string())
}

fn place(env: &Env, loaded: &Json, key: &str, at: [f64; 2]) -> String {
    let family = loaded["families"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["key"] == key)
        .unwrap();
    let made = env
        .run(
            "archbuilder.component.place",
            json!({"type": id_of(&family["types"][0]["id"]), "point": at, "offset": 0.3}),
        )
        .unwrap();
    id_of(&made.value["component"])
}

fn discipline(env: &Env, view: &str, value: &str) {
    env.run(
        "archbuilder.view.set_setting",
        json!({"view": view, "key": "discipline", "value": value}),
    )
    .unwrap();
}

#[test]
fn an_electrical_plan_has_symbols_arcs_and_home_runs() {
    let env = Env::new();
    let (loaded, view) = set_up(&env);
    let panel = place(&env, &loaded, "panel_board", [0.0, 0.0]);
    let sockets: Vec<String> = [2.0, 4.0]
        .iter()
        .map(|x| place(&env, &loaded, "socket", [*x, 3.0]))
        .collect();
    let circuit = env
        .run(
            "archbuilder.circuit.create",
            json!({"panel": panel, "objects": sockets}),
        )
        .unwrap()
        .value;
    // Without the discipline a socket is its box.
    assert!(texts(&env, &view).is_empty());
    let boxed = strokes(&env, &view, &sockets[0]);

    discipline(&env, &view, "electrical");
    let symbol = strokes(&env, &view, &sockets[0]);
    assert!(symbol != boxed && symbol.iter().any(|s| s.1), "{symbol:?}");
    // One arc between the sockets, one for the home run and its arrow.
    let wires = strokes(&env, &view, &id_of(&circuit["circuit"]));
    assert_eq!(
        wires.iter().filter(|w| **w == (2, true)).count(),
        2,
        "{wires:?}"
    );
    assert_eq!(wires.len(), 3, "{wires:?}");
    assert_eq!(texts(&env, &view), ["1", "1", "P1", "P1/1"]);
}

#[test]
fn a_mechanical_plan_dashes_a_system_and_writes_the_size() {
    let env = Env::new();
    let (_, view) = set_up(&env);
    let system = env
        .run(
            "archbuilder.system.create",
            json!({"class": "heating_return"}),
        )
        .unwrap()
        .value;
    let pipe = env
        .run(
            "archbuilder.pipe.create",
            json!({"points": [[0.0, 0.0, 0.3], [6.0, 0.0, 0.3]],
                   "diameter": 0.022, "system": system["system"]}),
        )
        .unwrap()
        .value;
    let pipe = id_of(&pipe["run"]);
    let solid = strokes(&env, &view, &pipe).len();
    discipline(&env, &view, "mechanical");
    assert!(strokes(&env, &view, &pipe).len() > 10 + solid);
    assert_eq!(texts(&env, &view), ["DN20"]);
}

#[test]
fn a_legend_lists_what_is_on_the_plan_and_stands_beside_it() {
    let env = Env::new();
    let (loaded, view) = set_up(&env);
    let panel = place(&env, &loaded, "panel_board", [0.0, 0.0]);
    let socket = place(&env, &loaded, "socket", [4.0, 3.0]);
    env.run(
        "archbuilder.circuit.create",
        json!({"panel": panel, "objects": [socket]}),
    )
    .unwrap();
    discipline(&env, &view, "electrical");
    let sheet = env
        .run(
            "archbuilder.sheet.create",
            json!({"number": "E-1", "name": "Power"}),
        )
        .unwrap()
        .value["sheet"]
        .clone();
    let viewport = env
        .run(
            "archbuilder.sheet.place_view",
            json!({"sheet": sheet, "view": view}),
        )
        .unwrap()
        .value["viewport"]
        .clone();
    let item = env
        .run(
            "archbuilder.sheet.place_item",
            json!({"sheet": sheet, "kind": "legend", "viewport": viewport}),
        )
        .unwrap()
        .value;
    let snapshot = env.snapshot();
    let keys = legend::keys(&snapshot, id_of(&viewport).parse().unwrap());
    // Only what is there: no switch, no luminaire.
    assert_eq!(
        keys.iter().map(|k| k.0).collect::<Vec<_>>(),
        [
            Key::Sign(Sign::Socket),
            Key::Sign(Sign::Board),
            Key::Wiring,
            Key::HomeRun
        ]
    );
    let names: Vec<_> = legend::legend(&keys, "tr")
        .texts
        .iter()
        .map(|t| t.1)
        .collect();
    assert_eq!(names[..2], ["Lejant", "Priz"]);
    // Right of the drawing, not over it.
    let item = spatial::get(&snapshot, id_of(&item["item"]).parse().unwrap()).unwrap();
    let item = Item::from_values(&item.values).unwrap();
    let viewport = spatial::get(&snapshot, id_of(&viewport).parse().unwrap()).unwrap();
    let viewport = Viewport::from_values(&viewport.values).unwrap();
    assert!(item.x > viewport.x, "{item:?} {viewport:?}");
}

#[test]
fn a_services_plan_names_its_rooms_and_dimensions_can_leave_their_unit_out() {
    let env = Env::new();
    let (_, view) = set_up(&env);
    let corners = [[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]];
    for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
        env.run("archbuilder.wall.create", json!({"start": a, "end": b}))
            .unwrap();
    }
    env.run(
        "archbuilder.room.place",
        json!({"points": [[2.0, 2.0]], "name": "Kitchen", "number": "105"}),
    )
    .unwrap();
    assert!(texts(&env, &view).is_empty());
    discipline(&env, &view, "electrical");
    assert_eq!(texts(&env, &view), ["Kitchen  105"]);
    env.run(
        "archbuilder.annotation.dimension",
        json!({"view": view, "style": "linear", "offset": 1.0, "anchors":
               [{"role": "free", "at": [0.0, 0.0]}, {"role": "free", "at": [4.885, 0.0]}]}),
    )
    .unwrap();
    let written = |env: &Env| {
        let id = view.parse().unwrap();
        annotation::drawing(&env.snapshot(), id, ',').texts[0]
            .text
            .clone()
    };
    assert_eq!(written(&env), "4,885 m");
    env.run(
        "archbuilder.view.set_setting",
        json!({"view": view, "key": annotation::DIMENSION_UNITS, "value": "hidden"}),
    )
    .unwrap();
    assert!(
        ["4,88", "4,89"].contains(&written(&env).as_str()),
        "{}",
        written(&env)
    );
}
