//! `archbuilder.survey.draw_room`: a room measured by tape becomes walls, a door, a window and a
//! room; a second one uses the wall that stands already; measures of no room change nothing.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::sync::Arc;

use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::spatial;
use archbuilder_model::types::WALL;
use serde_json::{Value as Json, json};

#[test]
fn a_measured_room_gets_its_walls_openings_and_room() {
    let config = DocumentConfig {
        workers: 0,
        ..DocumentConfig::default()
    };
    let types = Arc::new(archbuilder_commands::types().unwrap());
    let document =
        Document::open(Snapshot::empty(types), Arc::new(Evaluators::new()), config).unwrap();
    archbuilder_commands::install(&document);
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    let registry = archbuilder_commands::registry().unwrap();
    let run = |command: &str, params: Json| {
        let call = Invocation {
            seed: 7,
            ..Invocation::new(command, params)
        };
        Invoker::new(&registry).invoke(&document, &session, call)
    };
    run("archbuilder.project.new", json!({})).unwrap();
    let draw = "archbuilder.survey.draw_room";
    let made = run(
        draw,
        json!({
            "sides": [
                {"length": 4.0, "openings": [
                    {"kind": "door", "distance": 0.3, "width": 0.9},
                    {"kind": "window", "distance": 2.0, "width": 1.2, "height": 1.0, "sill": 1.0},
                ]},
                {"length": 3.0},
                {"length": 4.0},
                {"length": 3.0},
            ],
            "diagonals": [{"from": 1, "to": 3, "length": 5.0}],
            "start": [10.0, 5.0],
            "name": "Salon",
        }),
    )
    .unwrap()
    .value;
    assert_eq!(made["walls"].as_array().unwrap().len(), 4, "{made}");
    assert_eq!(made["inserts"].as_array().unwrap().len(), 2);
    assert_eq!(made["missing"], 0);
    assert!((made["area"].as_f64().unwrap() - 12.0).abs() < 1e-3);
    let id = made["room"].as_str().unwrap().parse().unwrap();
    let rooms = archbuilder_model::room::of_storey(
        &document.snapshot(),
        spatial::lowest_storey(&document.snapshot()).unwrap().id,
    );
    let room = rooms.iter().find(|r| r.id == id).unwrap();
    // The room is as large inside as measured.
    assert!((room.area().unwrap() - 12.0).abs() < 1e-3);
    // The door starts 30 cm from the inner corner, 10 cm more from the end of the wall.
    let door = made["inserts"][0].as_str().unwrap().parse().unwrap();
    let door = spatial::get(&document.snapshot(), door).unwrap();
    let at = archbuilder_model::insert::Insert::from_values(
        archbuilder_model::insert::Kind::Door,
        &door.values,
    )
    .unwrap();
    assert!((at.distance - 0.85).abs() < 1e-6, "{}", at.distance);

    // The room above it: its first side is the wall that stands.
    let made = run(
        draw,
        json!({
            "sides": [
                {"length": 4.0, "drawn": true},
                {"length": 3.0},
                {"length": 4.0},
                {"length": 3.0},
            ],
            "start": [10.0, 8.2],
        }),
    )
    .unwrap()
    .value;
    assert_eq!(made["walls"].as_array().unwrap().len(), 3);
    assert!(made["room"].is_string(), "{made}");
    assert_eq!(made["missing"], 1);
    let walls = || spatial::objects(&document.snapshot(), WALL).len();
    assert_eq!(walls(), 7);

    let refused = run(
        draw,
        json!({"sides": [{"length": 9.0}, {"length": 1.0}, {"length": 1.0}]}),
    );
    assert_eq!(refused.err().unwrap().code(), "ab.cmd.survey_no_room");
    assert_eq!(walls(), 7);
}
