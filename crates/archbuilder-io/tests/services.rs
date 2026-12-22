//! A diffuser joined by a branch and a main to an air handling unit: one connected network, its
//! open ends reported, and IFC ports connected.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_io::{ExportOptions, export_ifc};
use archbuilder_model::network::Network;
use serde_json::{Value as Json, json};

fn run(document: &Document, registry: &arc_command::Registry, command: &str, params: Json) -> Json {
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    let invocation = Invocation {
        seed: 77,
        ..Invocation::new(command, params)
    };
    match Invoker::new(registry).invoke(document, &session, invocation) {
        Ok(o) => o.value,
        Err(e) => panic!("{command}: {e:?}"),
    }
}

#[test]
fn a_diffuser_reaches_the_air_handling_unit_through_branch_and_main() {
    let document = Document::open(
        Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
        Arc::new(Evaluators::new()),
        DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        },
    )
    .unwrap();
    archbuilder_commands::install(&document);
    let registry = archbuilder_commands::registry().unwrap();
    let r = |c: &str, p: Json| run(&document, &registry, c, p);
    r("archbuilder.project.new", json!({}));
    let loaded = r(
        "archbuilder.family.load_library",
        json!({"category": "services"}),
    );
    let type_of = |key: &str| {
        loaded["families"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["key"] == key)
            .unwrap()["types"][0]["id"]
            .clone()
    };
    r(
        "archbuilder.component.place",
        json!({"type": type_of("air_handling_unit"), "point": [0.0, 0.0]}),
    );
    r(
        "archbuilder.component.place",
        json!({"type": type_of("supply_diffuser"), "point": [4.0, 2.0], "offset": 2.7}),
    );
    r(
        "archbuilder.system.create",
        json!({"class": "supply", "name": "SA 1"}),
    );
    for points in [
        json!([[2.4, 0.6], [8.0, 0.6]]),
        json!([[4.3, 2.3], [4.3, 0.6, 2.6]]),
    ] {
        r(
            "archbuilder.duct.create",
            json!({"points": points, "elevation": 2.6, "width": 0.25, "height": 0.2, "system": "SA 1"}),
        );
    }

    let network = Network::of(&document.snapshot());
    assert_eq!(network.links.len(), 2, "{:?}", network.ports);
    assert_eq!(network.tees.len(), 1);
    assert!(
        network.connected().iter().any(|set| set.len() == 4),
        "{:?}",
        network.connected()
    );
    let checked = r("archbuilder.system.check", json!({}));
    // The far end of the main and the return of the unit.
    assert_eq!(checked["open_ends"], 2, "{checked}");
    assert_eq!(checked["unassigned"], 0);
    assert_eq!(checked["class_conflicts"], 0);
    assert_eq!(checked["tees"], 1);

    let out = export_ifc(&document.snapshot(), &ExportOptions::default()).unwrap();
    assert!(out.valid, "{:#?}", out.report.items);
    let text = String::from_utf8_lossy(&out.bytes);
    let count = |entity: &str| text.matches(&format!("={entity}(")).count();
    assert_eq!(count("IFCAIRTERMINAL"), 1);
    assert_eq!(count("IFCRELCONNECTSPORTS"), 3);
    assert_eq!(count("IFCDUCTFITTING"), network.fittings.len());
    assert_eq!(count("IFCDISTRIBUTIONSYSTEM"), 1);
}

#[test]
fn rooms_of_one_zone_are_an_ifc_zone() {
    let document = Document::open(
        Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
        Arc::new(Evaluators::new()),
        DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        },
    )
    .unwrap();
    archbuilder_commands::install(&document);
    let registry = archbuilder_commands::registry().unwrap();
    let r = |c: &str, p: Json| run(&document, &registry, c, p);
    r("archbuilder.project.new", json!({}));
    let c = [[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]];
    for k in 0..4 {
        r(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4]}),
        );
    }
    r("archbuilder.room.place", json!({"points": [[2.5, 2.0]]}));
    let loads = r("archbuilder.space.loads", json!({}));
    let room = loads["rooms"][0]["room"].clone();
    r(
        "archbuilder.space.set",
        json!({"rooms": [room], "zone": "North"}),
    );
    let out = export_ifc(&document.snapshot(), &ExportOptions::default()).unwrap();
    assert!(out.valid, "{:#?}", out.report.items);
    let text = String::from_utf8_lossy(&out.bytes);
    assert_eq!(text.matches("=IFCZONE(").count(), 1);
}
