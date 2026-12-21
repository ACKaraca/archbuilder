//! The IFC status of the elements of a phased document.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::sync::Arc;

use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_io::{ExportOptions, export_ifc};
use serde_json::{Value as Json, json};

fn run(document: &Document, command: &str, params: Json) -> Json {
    let registry = archbuilder_commands::registry().unwrap();
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    Invoker::new(&registry)
        .invoke(document, &session, Invocation::new(command, params))
        .unwrap()
        .value
}

#[test]
fn walls_carry_their_status_and_an_unphased_document_none() {
    let config = DocumentConfig {
        workers: 0,
        ..DocumentConfig::default()
    };
    let document = Document::open(
        Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
        Arc::new(Evaluators::new()),
        config,
    )
    .unwrap();
    archbuilder_commands::install(&document);
    run(&document, "archbuilder.project.new", json!({}));
    let wall = |y: f64| {
        run(
            &document,
            "archbuilder.wall.create",
            json!({"start": [0.0, y], "end": [4.0, y]}),
        )["wall"]
            .clone()
    };
    wall(0.0);
    let gone = wall(2.0);
    let text = || {
        let export = export_ifc(&document.snapshot(), &ExportOptions::default()).unwrap();
        String::from_utf8(export.bytes).unwrap()
    };
    assert!(!text().contains("PEnum_ElementStatus"));
    run(&document, "archbuilder.phase.create", json!({}));
    run(
        &document,
        "archbuilder.element.demolish",
        json!({"elements": [gone]}),
    );
    wall(4.0);
    let file = text();
    for status in ["'NEW'", "'EXISTING'", "'DEMOLISH'"] {
        assert!(
            file.lines()
                .any(|l| l.contains("IFCPROPERTYENUMERATEDVALUE('Status'") && l.contains(status)),
            "{status}"
        );
    }
}
