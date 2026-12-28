//! Six sockets on one circuit of a panel: load, voltage drop, the panel table and deletion.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_command::{Invocation, Invoker};
use archbuilder_model::circuit::{self, Circuit};
use common::Env;
use serde_json::{Value as Json, json};

fn id_of(value: &Json) -> String {
    value.as_str().unwrap().to_owned()
}

#[test]
fn six_sockets_on_a_circuit_add_up_and_follow_a_deleted_device() {
    let env = Env::new();
    let loaded = env
        .run("archbuilder.family.load_services", json!({}))
        .unwrap()
        .value;
    let type_of = |key: &str| {
        let family = loaded["families"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["key"] == key)
            .unwrap();
        id_of(&family["types"][0]["id"])
    };
    let place = |key: &str, x: f64, offset: f64| {
        let made = env
            .run(
                "archbuilder.component.place",
                json!({"type": type_of(key), "point": [x, 0.0], "offset": offset}),
            )
            .unwrap();
        id_of(&made.value["component"])
    };
    let panel = place("panel_board", 0.0, 1.0);
    let sockets: Vec<String> = (1..=6)
        .map(|k| place("socket", f64::from(k) * 2.0, 0.3))
        .collect();
    let before = env.dump();
    assert!(
        env.run(
            "archbuilder.circuit.create",
            json!({"panel": panel, "objects": sockets, "breaker": 0.0}),
        )
        .is_err()
    );
    assert_eq!(env.dump(), before);

    let made = env
        .run(
            "archbuilder.circuit.create",
            json!({"panel": panel, "objects": sockets}),
        )
        .unwrap()
        .value;
    assert_eq!(made["slot"], 1);
    assert!((made["load"].as_f64().unwrap() - 1200.0).abs() < 1e-9);
    // By hand: 3.165 m to the first socket and five spans of 2 m; 1200 VA at 230 V on 2.5 mm2.
    assert!(
        (made["length"].as_f64().unwrap() - 13.165).abs() < 1e-6,
        "{made}"
    );
    assert!(
        (made["drop_percent"].as_f64().unwrap() - 0.418_10).abs() < 1e-4,
        "{made}"
    );
    // The slot is taken.
    assert!(
        env.run(
            "archbuilder.circuit.set",
            json!({"circuit": "Circuit 1", "slot": 99}),
        )
        .is_err()
    );

    let table = env
        .run("archbuilder.panel.schedule", json!({"panel": panel}))
        .unwrap()
        .value;
    assert!((table["phase_load"][0].as_f64().unwrap() - 480.0).abs() < 1e-9);
    assert!((table["load"].as_f64().unwrap() - 1200.0).abs() < 1e-9);
    assert!(table["csv"].as_str().unwrap().contains("\"Circuit 1\""));

    let gone: arc_base::ObjectId = sockets[5].parse().unwrap();
    let delete = Invocation {
        selection: vec![gone],
        ..Invocation::new("archbuilder.object.delete", json!({}))
    };
    Invoker::new(&env.registry)
        .invoke(&env.document, &env.session, delete)
        .unwrap();
    let snapshot = env.snapshot();
    let only: Circuit = circuit::all(&snapshot).remove(0);
    assert!((circuit::totals(&snapshot, &only).va - 1000.0).abs() < 1e-9);
    env.document.undo().wait().unwrap();
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);

    drawn_on_a_sheet(&env, &panel, &sockets);
    env.run(
        "archbuilder.schedule.create",
        json!({"category": "circuits", "name": "Circuits"}),
    )
    .unwrap();
}

/// The circuit again, in the single-line diagram of a sheet.
fn drawn_on_a_sheet(env: &Env, panel: &str, sockets: &[String]) {
    env.run(
        "archbuilder.circuit.create",
        json!({"panel": panel, "objects": sockets}),
    )
    .unwrap();
    let diagram = circuit::diagram(&env.snapshot());
    assert!(diagram.texts.iter().any(|(_, t)| t.contains("1200 VA")));
    assert!(diagram.height > 0.0 && diagram.width > 0.0);
    let sheet = env
        .run(
            "archbuilder.sheet.create",
            json!({"number": "E-1", "name": "Panels"}),
        )
        .unwrap()
        .value;
    env.run(
        "archbuilder.sheet.place_item",
        json!({"sheet": sheet["sheet"], "kind": "single_line"}),
    )
    .unwrap();
}
